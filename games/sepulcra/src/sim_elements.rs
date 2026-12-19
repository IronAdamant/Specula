//! The elements in the rules (DESIGN.md, "Elemental stones"): fire on the dead and on the
//! slab's fuel, lightning's chain, frost's chill and freeze, the wind's shove and recharge, the
//! earth's spikes and rubble, and the exploding dead. Integers, ordered containers and id order,
//! as the rest of the tick; every part is inert on content without elements (the shipped maps),
//! so their runs, hashes and saves are as they were.
//!
//! **Two seams** keep what the engine may later own behind one door each:
//! - the shove ([`World::shove_back`]): how far back along its path a pushed enemy goes. Today
//!   the rules move it back along the lane graph, millimetre for millimetre; a physics body
//!   (a character controller taking the push as a velocity) can take this one function's place.
//! - the slab's fire ([`crate::blaze::Blaze`]): heat, fuel, cover, burning out, the wind's lean;
//!   Elementa's nodes can take its place.

use super::*;
use crate::blaze::{dir, BlazeEvent, Zone};
use crate::content::{TierEl, WAVE_HOUR_TICKS};

/// A rooted cell's fire state when `elements.roots_burn` is enabled (Map 3 Volcanic Rift).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RootFire {
    /// Burning: loses the 15% root slow and ignites ground enemies within `elements.cell_reach`.
    Burning { until: u32 },
    /// Charred soot: no slow and cannot re-ignite until `regrow_at`.
    Charred { regrow_at: u32 },
}

/// True when a target cell stands within `range` (3D) of a stone cell `c`, honouring
/// `edge_reach` across shared cube rims (Top↔Cliff and Cliff↔Bottom, never Top↔Bottom).
pub(super) fn cell_in_range(content: &Content, c: &Cell, range: i32, target: &Cell) -> bool {
    if c.pos.dist2(target.pos) > i64::from(range) * i64::from(range) {
        return false;
    }
    if target.face == c.face {
        return true;
    }
    content.map.rim_distance(c.pos, c.face, target.face).is_some_and(|d| d <= content.rules.edge_reach)
}

/// What the elements did to an enemy. All zero on the shipped maps. Ticks are absolute
/// (`0`: not set), so a save holds them as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct EnemyEl {
    /// Milli-HP per tick while `tick < burn_until`.
    pub burn: i32,
    pub burn_until: u32,
    /// Permille; at 1000 it freezes. Fades by `chill_fade` a tick.
    pub chill: i32,
    /// Frozen solid while `tick < frozen_until` (it stands, breaks no wall, cannot burst).
    pub frozen_until: u32,
    /// The bonus (permille) of the hit that shatters this freeze.
    pub shatter: i32,
    /// Wet while `tick < wet_until` (after a thaw): it does not catch fire, and lightning hurts it more.
    pub wet_until: u32,
    /// mm still to be shoved back along its path, at `shove_rate` mm a tick.
    pub shove: i32,
    pub shove_rate: i32,
    /// Shoves taken so far (each later one is weaker: `elements.shove_fade`).
    pub shoves: u16,
    /// Staggered by earth while `tick < stagger_until`: it stands, and it grounds a lightning chain.
    pub stagger_until: u32,
    /// An exploding enemy alight: it bursts at this tick (0: no fuse burning).
    pub fuse_at: u32,
    /// Periodic elemental shield HP (milli-HP; 0 on Maps 1–3).
    pub shield_hp: i32,
    /// Tick when the enemy's elemental shield recharges (0 when unused).
    pub next_shield: u32,
}

impl EnemyEl {
    pub fn burning(&self, tick: u32) -> bool {
        self.burn > 0 && tick < self.burn_until
    }
    pub fn frozen(&self, tick: u32) -> bool {
        tick < self.frozen_until
    }
    pub fn wet(&self, tick: u32) -> bool {
        tick < self.wet_until
    }
    pub fn staggered(&self, tick: u32) -> bool {
        tick < self.stagger_until
    }
}

/// In the air between two cells of a leap edge (a climber's jump): no shove reaches it.
fn mid_leap(e: &Enemy) -> bool {
    matches!(e.motion, Motion::Ground { progress, len, leap: true, .. } if len > 0 && progress > 0 && progress < len)
}

/// **The one rule of the elements on a hit:** what an element does to an enemy is decided from
/// the enemy's state *before* the hit, never from what the hit's own damage left. A hit on a
/// frozen enemy shatters the ice (its damage gains the frost's bonus), and the elements of that
/// same hit see the enemy as it was, frozen: fire thaws it with steam (no fire, no fuse), frost
/// adds no chill to the ice it has just broken, and a frozen exploder does not burst from that hit
/// (if the hit kills it, it dies whole). Every path that hurts an enemy reads this first, in
/// [`World::hurt`], and hands it on: a bolt or a lob (`hit`, then [`World::hit_elements`]), a
/// pulse, a strike, a heave, a blast, a burn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Before {
    pub frozen: bool,
}

fn blaze_event(e: BlazeEvent) -> Event {
    match e {
        BlazeEvent::Caught { cell } => Event::CellCaught { cell },
        BlazeEvent::Spent { cell } => Event::CellSpent { cell },
        BlazeEvent::Smothered { cell } => Event::CellSmothered { cell },
    }
}

impl World {
    // ---- Furor: one rule for every hold (DESIGN.md, "Furor"), in elemental content only ----

    /// The tick wave `wave` (1-based) reaches its hour: [`WAVE_HOUR_TICKS`] after its last entry
    /// (`None` before it begins). Its start is in every save and every hash, so furor needs no
    /// state of its own.
    pub(super) fn hour_of(&self, content: &Content, wave: u16) -> Option<u32> {
        let w = usize::from(wave).checked_sub(1)?;
        let start = self.wave_stats.get(w)?.started_at?;
        Some(start.saturating_add(content.waves.get(w)?.entry_span()).saturating_add(WAVE_HOUR_TICKS))
    }

    /// Is `e` in furor: has its wave's hour come with it still standing? Decided by ticks alone,
    /// and only in content that has the elements ([`Content::elemental`], one flag decided when
    /// the content loads: any elemental stone or tier, or any enemy with a mass, a sapper's
    /// charge or a burst, defined whether placed or not, or the elements' rules switched on).
    /// The shipped maps have none: there the rune pillar's slow, nature's roots and the
    /// colossus's summons act at any hour, as the Lex rules, which have no furor, play them.
    pub(super) fn in_furor(&self, content: &Content, e: &Enemy) -> bool {
        if !content.elemental() {
            return false;
        }
        #[cfg(test)]
        if self.no_furor {
            return false;
        }
        self.hour_of(content, e.wave).is_some_and(|h| self.tick >= h)
    }

    /// **The one question every writer of a hold asks:** may `e` be frozen, chilled, staggered,
    /// shoved, slowed or rooted now? Not once it is in furor. (Rubble, the one hold with health
    /// of its own, asks [`World::furor_anywhere`]: none stands or rises while any enemy is in
    /// furor.)
    pub(super) fn can_hold(&self, content: &Content, e: &Enemy) -> bool {
        !self.in_furor(content, e)
    }

    /// Is any of the dead in furor?
    pub(super) fn furor_anywhere(&self, content: &Content) -> bool {
        self.enemies.iter().any(|e| e.alive && self.in_furor(content, e))
    }

    /// An enemy in furor, at the start of its move: whatever holds or slows it ends at once (a
    /// freeze thaws, without the wet; a stagger, a shove and a slow end). On its wave's hour
    /// itself it is said ([`Event::Furor`]).
    pub(super) fn furor(&self, content: &Content, e: &mut Enemy, ev: &mut Vec<Event>) {
        let tick = self.tick;
        if self.hour_of(content, e.wave) == Some(tick) {
            ev.push(Event::Furor { enemy: e.id });
        }
        if e.el.frozen(tick) {
            ev.push(Event::Thawed { enemy: e.id, steam: false });
        }
        (e.slow, e.slow_until) = (0, 0);
        let x = &mut e.el;
        (x.chill, x.frozen_until, x.shatter, x.stagger_until, x.shove, x.shove_rate) = (0, 0, 0, 0, 0, 0);
    }

    /// Enemy `i` as the elements see it before a hit (see [`Before`]).
    pub(super) fn before(&self, i: usize) -> Before {
        Before { frozen: self.enemies[i].el.frozen(self.tick) }
    }

    /// Frozen or staggered, the enemy stands this tick; shoved, it goes back. True when the
    /// elements took its move.
    pub(super) fn held_by_elements(&self, content: &Content, e: &mut Enemy, def: &EnemyDef) -> bool {
        let tick = self.tick;
        if e.el.frozen(tick) || e.el.staggered(tick) {
            e.carry = 0;
            return true;
        }
        // A leaper in mid-air is not caught by a gust: it lands, and the shove waits for it
        // there (it is neither spent in the air nor lost).
        if e.el.shove > 0 && !mid_leap(e) {
            let d = e.el.shove_rate.max(1).min(e.el.shove);
            e.el.shove -= d;
            if e.el.shove == 0 {
                e.el.shove_rate = 0;
            }
            self.shove_back(content, e, def, d);
            return true;
        }
        false
    }

    /// **The push seam.** Moves `e` `d` mm back along its path: back along the edge it walks,
    /// then onto the cell it most likely came from (a neighbour upstream of it on the flow
    /// field, on a shortest route through it, ties to the lowest id), and so on. It never enters
    /// a wall, never leaves the lanes, is not pushed in mid-leap, and stops pinned where nothing
    /// is upstream (a spawn).
    pub(super) fn shove_back(&self, content: &Content, e: &mut Enemy, def: &EnemyDef, d: i32) {
        let map = &content.map;
        let class = class_of(def);
        let (open, breach) = (self.fields.open(class), self.fields.breach(class));
        let mut d = d;
        for _ in 0..8 {
            if mid_leap(e) {
                return;
            }
            let Motion::Ground { from, to, progress, len, leap } = e.motion else {
                if let Motion::Air { from, to, progress, len, ring, dir, hops_left, diving } = e.motion {
                    e.motion = Motion::Air { from, to, progress: progress.saturating_sub(d), len, ring, dir, hops_left, diving };
                }
                return;
            };
            if progress >= d {
                e.motion = Motion::Ground { from, to, progress: progress - d, len, leap };
                return;
            }
            d -= progress;
            let at = from;
            let field = if open[at.index()] != UNREACHABLE { open } else { breach };
            let here = field[at.index()];
            let mut best: Option<(i64, CellId, i32)> = None;
            for l in map.links(at) {
                let n = l.to;
                let fd = field[n.index()];
                if !map.cell(n).kind.walkable(class.climbs()) || self.blocked[n.index()] || fd == UNREACHABLE || fd <= here {
                    continue;
                }
                let Some(back) = map.links(n).iter().find(|b| b.to == at) else { continue };
                let off = (i64::from(fd) - i64::from(here) - i64::from(back.cost)).abs();
                if best.is_none_or(|(k, bn, _)| (off, n) < (k, bn)) {
                    best = Some((off, n, back.cost));
                }
            }
            let Some((_, n, cost)) = best else {
                e.motion = Motion::Ground { from: at, to: at, progress: 0, len: 0, leap: true };
                return;
            };
            e.motion = Motion::Ground { from: n, to: at, progress: cost, len: cost, leap: false };
        }
    }

    /// Gives enemy `i` a shove of `push` mm (mass 1) over `ticks`, if it is not being shoved
    /// already: **one shove at a time** (a cairn's gust or a blast does not reach an enemy whose
    /// last shove has not ended). Each shove an enemy takes is `shove_fade` weaker than the one
    /// before ([`crate::content::shove_mm`]), so what the wind can take from one enemy is a
    /// geometric series that ends; and none reaches an enemy in furor ([`World::can_hold`]).
    fn shove(&mut self, content: &Content, i: usize, push: i32, ticks: u32) {
        if !self.can_hold(content, &self.enemies[i]) {
            return;
        }
        let e = &mut self.enemies[i];
        if e.el.shove > 0 {
            return;
        }
        let keep = 1000 - content.rules.elements.shove_fade;
        let s = crate::content::shove_mm(push, content.enemy(e.kind).mass, keep, e.el.shoves);
        e.el.shoves = e.el.shoves.saturating_add(1);
        if s <= 0 {
            return;
        }
        e.el.shove = s;
        e.el.shove_rate = (s + ticks.max(1) as i32 - 1) / ticks.max(1) as i32;
    }

    /// The hit that shatters a frozen enemy: the freeze ends, the hit gains its bonus.
    pub(super) fn shatter(&mut self, i: usize, dmg: i32, ev: &mut Vec<Event>) -> i32 {
        let e = &mut self.enemies[i];
        let total = (i64::from(dmg) * (1000 + i64::from(e.el.shatter)) / 1000).min(i64::from(i32::MAX)) as i32;
        e.el.frozen_until = 0;
        e.el.shatter = 0;
        ev.push(Event::Shattered { enemy: e.id, damage: total });
        total
    }

    /// Sets enemy `i` alight (fire on a frozen enemy thaws it instead; the wet do not catch).
    fn ignite(&mut self, content: &Content, i: usize, burn: i32, ticks: u32, ev: &mut Vec<Event>) {
        let before = self.before(i);
        self.ignite_as(content, i, burn, ticks, before, ev);
    }

    /// [`World::ignite`], decided from the enemy as it was before the hit that carries the fire.
    fn ignite_as(&mut self, content: &Content, i: usize, burn: i32, ticks: u32, before: Before, ev: &mut Vec<Event>) {
        let tick = self.tick;
        let wet = content.rules.elements.wet_ticks;
        let e = &mut self.enemies[i];
        let def = content.enemy(e.kind);
        if !e.alive || def.flies() || burn <= 0 {
            return;
        }
        if before.frozen {
            e.el.frozen_until = 0;
            e.el.chill = 0;
            e.el.wet_until = tick.saturating_add(wet);
            ev.push(Event::Thawed { enemy: e.id, steam: true });
            return;
        }
        if e.el.wet(tick) {
            return;
        }
        if !e.el.burning(tick) {
            ev.push(Event::Ignited { enemy: e.id });
            if let Some(b) = def.burst {
                if e.el.fuse_at == 0 {
                    e.el.fuse_at = tick.saturating_add(b.fuse.max(1));
                }
            }
            e.el.burn = 0;
        }
        e.el.burn = e.el.burn.max(burn);
        e.el.burn_until = e.el.burn_until.max(tick.saturating_add(ticks));
    }

    fn extinguish(&mut self, i: usize, ev: &mut Vec<Event>) {
        let tick = self.tick;
        let e = &mut self.enemies[i];
        if e.el.burning(tick) {
            ev.push(Event::Extinguished { enemy: e.id });
        }
        e.el.burn = 0;
        e.el.burn_until = 0;
        e.el.fuse_at = 0;
    }

    /// Frost on enemy `i`: its fire goes out, its chill rises (÷ its mass), and at 1000 it freezes.
    /// (The rules chill only through a hit, [`World::chill_as`]; the tests chill directly.)
    #[cfg(test)]
    fn chill(&mut self, content: &Content, i: usize, el: &TierEl, ev: &mut Vec<Event>) {
        let before = self.before(i);
        self.chill_as(content, i, el, before, ev);
    }

    /// [`World::chill`], decided from the enemy as it was before the hit (no chill on ice the
    /// hit has just shattered).
    fn chill_as(&mut self, content: &Content, i: usize, el: &TierEl, before: Before, ev: &mut Vec<Event>) {
        let tick = self.tick;
        if !self.enemies[i].alive || before.frozen || self.enemies[i].el.frozen(tick) || !self.can_hold(content, &self.enemies[i]) {
            return;
        }
        if self.enemies[i].el.burning(tick) {
            self.extinguish(i, ev);
        }
        let e = &mut self.enemies[i];
        let mass = content.enemy(e.kind).mass.max(1);
        e.el.chill = e.el.chill.saturating_add((i64::from(el.chill) * 1000 / i64::from(mass)) as i32);
        if e.el.chill >= 1000 {
            e.el.chill = 0;
            e.el.frozen_until = tick.saturating_add(el.freeze_ticks);
            e.el.shatter = el.shatter;
            e.el.fuse_at = 0;
            ev.push(Event::Frozen { enemy: e.id });
        }
    }

    /// A projectile's elemental part, after its damage, decided from `before` (the enemy as it
    /// was before the hit: [`Before`]): fire catches (or thaws the frozen), frost chills and lays
    /// rime on the cell (fire does not cross it while it lasts).
    pub(super) fn hit_elements(&mut self, content: &Content, i: usize, el: &TierEl, before: Before, ev: &mut Vec<Event>) {
        if !self.enemies[i].alive {
            return;
        }
        if el.burn > 0 {
            self.ignite_as(content, i, el.burn, el.burn_ticks, before, ev);
        }
        if el.wet_ticks > 0 {
            if self.enemies[i].el.burning(self.tick) {
                self.extinguish(i, ev);
            }
            self.enemies[i].el.wet_until = self.enemies[i].el.wet_until.max(self.tick.saturating_add(el.wet_ticks));
        }
        if el.chill > 0 {
            self.chill_as(content, i, el, before, ev);
            if let Some(cell) = self.enemies[i].cell() {
                let until = self.tick.saturating_add(content.rules.elements.wet_ticks);
                self.cover(content, cell, until, ev);
            }
        }
    }

    fn cover(&mut self, content: &Content, cell: CellId, until: u32, ev: &mut Vec<Event>) {
        let mut out = Vec::new();
        self.blaze.cover(content, cell, until, self.tick, &mut out);
        ev.extend(out.into_iter().map(blaze_event));
        if content.rules.elements.roots_burn && matches!(self.root_fire.get(&cell), Some(RootFire::Burning { .. })) {
            self.root_fire.remove(&cell);
            ev.push(Event::RootExtinguished(cell));
        }
    }

    /// Ignites every un-immunized, un-charred, uncovered rooted cell within `radius` (mm) of `at`
    /// when `elements.roots_burn` is enabled.
    pub(super) fn ignite_roots_in(&mut self, content: &Content, at: Pos, radius: i32, ev: &mut Vec<Event>) {
        if !content.rules.elements.roots_burn {
            return;
        }
        let tick = self.tick;
        let burn_ticks = content.rules.elements.root_burn_ticks.max(1);
        let r2 = i64::from(radius) * i64::from(radius);
        for c in content.map.cells() {
            let idx = c.id.index();
            if !self.rooted[idx] || self.root_immune[idx] || self.root_fire.contains_key(&c.id) {
                continue;
            }
            if self.blaze.cell(content, c.id).is_some_and(|fc| tick < fc.covered_until) {
                continue;
            }
            if c.pos.dist2(at) <= r2 {
                self.root_fire.insert(c.id, RootFire::Burning { until: tick.saturating_add(burn_ticks) });
                ev.push(Event::RootIgnited(c.id));
            }
        }
    }

    /// Advances burning/charred roots: burning roots char when their timer expires, and charred
    /// roots regrow cleanly when their regrowth timer expires.
    fn step_root_fire(&mut self, content: &Content, ev: &mut Vec<Event>) {
        if !content.rules.elements.roots_burn || self.root_fire.is_empty() {
            return;
        }
        let tick = self.tick;
        let regrow_ticks = content.rules.elements.root_regrow_ticks.max(1);
        let mut to_char = Vec::new();
        let mut to_regrow = Vec::new();
        for (&cell, &rf) in &self.root_fire {
            match rf {
                RootFire::Burning { until } if tick >= until => to_char.push(cell),
                RootFire::Charred { regrow_at } if tick >= regrow_at => to_regrow.push(cell),
                _ => {}
            }
        }
        for cell in to_char {
            self.root_fire.insert(cell, RootFire::Charred { regrow_at: tick.saturating_add(regrow_ticks) });
            ev.push(Event::RootExtinguished(cell));
        }
        for cell in to_regrow {
            self.root_fire.remove(&cell);
        }
    }

    /// A fire lob landed: the fuel under its splash takes a full heat (it catches at the next
    /// spread step unless covered), and un-immunized roots under the splash catch fire when
    /// `elements.roots_burn` is enabled.
    pub(super) fn splash_fire(&mut self, content: &Content, at: Pos, radius: i32, ev: &mut Vec<Event>) {
        let r2 = i64::from(radius) * i64::from(radius);
        for &f in &content.fuel {
            if content.map.cell(f).pos.dist2(at) <= r2 {
                self.blaze.heat(content, f, 1000, self.tick);
            }
        }
        self.ignite_roots_in(content, at, radius, ev);
    }

    /// Maximum damage aura bonus (permille) granted to a stone at `cell` by neighbouring aura stones
    /// (e.g. Map 4 `reliquary_beacon`). Zero on Maps 1–3 (`!content.has_aura()`).
    pub(super) fn aura_boost_for(&self, content: &Content, cell: CellId) -> i32 {
        if !content.has_aura() {
            return 0;
        }
        let target = content.map.cell(cell);
        let mut best = 0i32;
        for (&bc, s) in &self.stones {
            if bc == cell {
                continue;
            }
            let bt = &content.stone(s.kind).tiers[usize::from(s.tier)];
            if bt.el.aura_boost > best && cell_in_range(content, content.map.cell(bc), bt.range, target) {
                best = bt.el.aura_boost;
            }
        }
        best
    }

    /// Maximum damage aura bonus (permille) for a projectile fired from `origin` (matches the
    /// stone cell whose muzzle is at `origin`). Zero on Maps 1–3.
    pub(super) fn aura_boost_at(&self, content: &Content, origin: Pos) -> i32 {
        if !content.has_aura() {
            return 0;
        }
        for &cell in self.stones.keys() {
            if muzzle(content.map.cell(cell)) == origin {
                return self.aura_boost_for(content, cell);
            }
        }
        0
    }

    /// Scales `dmg` by an aura bonus in permille (`0` leaves `dmg` untouched).
    pub(super) fn apply_aura(dmg: i32, boost: i32) -> i32 {
        if boost <= 0 || dmg <= 0 {
            dmg
        } else {
            (i64::from(dmg) * (1000 + i64::from(boost)) / 1000).min(i64::from(i32::MAX)) as i32
        }
    }

    /// Computes wave-scaled elemental shield HP for `def` on `wave` (1-based).
    pub(super) fn scaled_shield_hp(content: &Content, def: &EnemyDef, wave: u16) -> i32 {
        let Some(sh) = def.shield else { return 0 };
        let scale = content.waves.get(usize::from(wave).saturating_sub(1)).map_or(1000, |w| w.hp_scale);
        (i64::from(sh.hp) * i64::from(scale) / 1000).clamp(1, i64::from(i32::MAX)) as i32
    }

    /// Lightning: the target, then up to `chain` jumps to the nearest others not yet struck
    /// within `chain_m` of the last, each keeping `chain_keep` of the damage; the wet take
    /// `wet_bonus` more; a staggered (grounded) enemy ends the chain; an exploder struck bursts.
    pub(super) fn strike(&mut self, content: &Content, cell: CellId, c: &Cell, def: &StoneDef, t: &Tier, ev: &mut Vec<Event>) -> bool {
        let Some(first) = self.pick_target(content, c, def, t) else { return false };
        let (el, tick) = (t.el, self.tick);
        let r2 = i64::from(el.chain_range) * i64::from(el.chain_range);
        let mut struck: Vec<usize> = Vec::with_capacity(usize::from(el.chain) + 1);
        let boost = self.aura_boost_for(content, cell);
        let (mut idx, mut from, mut dmg) = (first, muzzle(c), Self::apply_aura(t.damage, boost));
        for link in 0..=el.chain {
            let e = self.enemies[idx];
            let d = if e.el.wet(tick) { (i64::from(dmg) * (1000 + i64::from(el.wet_bonus)) / 1000).min(i64::from(i32::MAX)) as i32 } else { dmg };
            ev.push(Event::Struck { stone: cell, enemy: e.id, from, damage: d, link });
            struck.push(idx);
            // Frozen when the strike lands, it cannot burst ([`Before`]: the hit shatters the
            // ice, and if it dies of it, it dies whole).
            let before = self.hurt(content, idx, d, ev);
            if self.enemies[idx].alive && content.enemy(e.kind).burst.is_some() && !before.frozen {
                self.kill(content, idx, true, ev);
            }
            dmg = (i64::from(dmg) * i64::from(el.chain_keep) / 1000) as i32;
            if e.el.staggered(tick) || link == el.chain || dmg <= 0 {
                break;
            }
            from = e.pos;
            let mut best: Option<(i64, usize)> = None;
            for (j, o) in self.enemies.iter().enumerate() {
                if !o.alive || struck.contains(&j) || !def.targets.hits(content.enemy(o.kind).flies()) {
                    continue;
                }
                let d2 = o.pos.dist2(from);
                if d2 <= r2 && best.is_none_or(|(b, _)| d2 < b) {
                    best = Some((d2, j));
                }
            }
            let Some((_, j)) = best else { break };
            idx = j;
        }
        true
    }

    /// Wind: no damage. When any enemy in range can be shoved (one alone too: the owner's words
    /// are that the enemy "gets pushed back in their lane"; one still being shoved cannot), every
    /// such one is shoved back along its path (÷ its mass), a burning one is fanned (its fire
    /// renewed), the wind lingers over the area and leans the slab's fire, and the stone's charge
    /// is spent. With only enemies it cannot move in range (still being shoved, in furor, or with
    /// their series run out), the cairn keeps its charge.
    pub(super) fn gust(&mut self, content: &Content, cell: CellId, c: &Cell, def: &StoneDef, t: &Tier, ev: &mut Vec<Event>) -> bool {
        let el = t.el;
        let keep = 1000 - content.rules.elements.shove_fade;
        // Only those this gust can move: not being shoved, not in furor, and with their series not
        // run out (their next shove from this push is more than nothing).
        let movable = |e: &Enemy| e.el.shove == 0 && self.can_hold(content, e) && crate::content::shove_mm(el.push, content.enemy(e.kind).mass, keep, e.el.shoves) > 0;
        let idx: Vec<usize> = (0..self.enemies.len()).filter(|&i| movable(&self.enemies[i]) && self.eligible(content, c, def, t, &self.enemies[i])).collect();
        if idx.is_empty() {
            return false;
        }
        let Some(first) = self.pick_target(content, c, def, t) else { return false };
        let tick = self.tick;
        let els = content.rules.elements;
        let wind = dir(c.pos, self.enemies[first].pos);
        for &i in &idx {
            self.shove(content, i, el.push, el.push_ticks);
            let e = &mut self.enemies[i];
            if e.el.burning(tick) {
                e.el.burn_until = e.el.burn_until.max(tick.saturating_add(els.catch_ticks));
            }
        }
        self.blaze.add_zone(Zone { at: c.pos, radius: t.range, dir: wind, until: tick.saturating_add(els.gust_ticks) });
        ev.push(Event::Gusted { stone: cell, affected: idx.len().min(usize::from(u16::MAX)) as u16, dir: wind });
        true
    }

    /// Earth: spikes erupt along `line` lane cells from the target's cell down its route; every
    /// ground enemy on them is hurt and staggered and its fire smothered, the fuel on them is
    /// covered, and (from tier II) rubble rises on the farthest of them a wall can stand on.
    pub(super) fn heave(&mut self, content: &Content, cell: CellId, c: &Cell, def: &StoneDef, t: &Tier, ev: &mut Vec<Event>) -> bool {
        let Some(first) = self.pick_target(content, c, def, t) else { return false };
        let target = self.enemies[first];
        let Some(start) = target.cell() else { return false };
        let (el, tick, map) = (t.el, self.tick, &content.map);
        let class = class_of(content.enemy(target.kind));
        let mut line = vec![start];
        let mut at = start;
        while line.len() < usize::from(el.line) {
            match self.fields.route(map, class, false, &self.blocked, at) {
                Route::Step(n) if !line.contains(&n) && map.cell(n).kind != CellKind::Graveyard => {
                    line.push(n);
                    at = n;
                }
                _ => break,
            }
        }
        let boost = self.aura_boost_for(content, cell);
        let dmg = Self::apply_aura(t.damage, boost);
        let mut n = 0u16;
        for i in 0..self.enemies.len() {
            let o = self.enemies[i];
            if !o.alive || content.enemy(o.kind).flies() || !line.iter().any(|&l| o.touches(l)) {
                continue;
            }
            n = n.saturating_add(1);
            self.extinguish(i, ev);
            if self.can_hold(content, &self.enemies[i]) {
                self.enemies[i].el.stagger_until = self.enemies[i].el.stagger_until.max(tick.saturating_add(el.stagger_ticks));
            }
            self.hurt(content, i, dmg, ev);
        }
        let until = tick.saturating_add(content.rules.elements.wet_ticks);
        for &l in &line {
            self.cover(content, l, until, ev);
        }
        // Rubble is temporary: it rises only on a cell with no wall (so a heave never restores a
        // standing rubble's health or life) and none of the dead on it, and never again on a cell
        // whose rubble has gone while one of the dead living then still stands ([`World::barred`]).
        // And none while any of the dead is in furor (the backstop).
        if el.rubble_hp > 0 && !self.furor_anywhere(content) {
            let spot = line.iter().rev().copied().find(|&l| {
                map.cell(l).kind.wallable() && !self.walls.contains_key(&l) && !self.enemies.iter().any(|e| e.alive && e.touches(l)) && !self.barred(l)
            });
            if let Some(l) = spot {
                self.walls.insert(l, Wall { hp: el.rubble_hp, max_hp: el.rubble_hp, cost: 0 });
                self.rubble.insert(l, (tick, tick.saturating_add(el.rubble_ticks)));
                self.set_blocked(content, l, true);
                ev.push(Event::RubbleRaised { cell: l });
            }
        }
        ev.push(Event::Heaved { stone: cell, at: start, cells: line.len() as u8, affected: n });
        true
    }

    /// The rubble on `cell` has gone (broken, blasted, crumbled, or taken down as a wall): the
    /// cell is spent, and takes no rubble again while any enemy living now still stands
    /// ([`World::barred`]). No rubble there: nothing happens (the player's walls).
    pub(super) fn rubble_gone(&mut self, cell: CellId) {
        if self.rubble.remove(&cell).is_some() {
            self.spent.insert(cell, self.next_enemy);
        }
    }

    /// May no rubble rise on `cell`? True while one of the dead that lived when its last rubble
    /// went still stands: whoever that rubble stopped or held up is among them, so rubble never
    /// stands twice on a cell in front of the same enemy, and rubble by itself holds nobody for
    /// ever (each cell at most once in an enemy's life, each at most its life).
    pub(super) fn barred(&self, cell: CellId) -> bool {
        self.spent.get(&cell).is_some_and(|&bar| self.enemies.iter().any(|e| e.alive && e.id < bar))
    }

    /// An exploding sapper reached a wall: it bursts (no dust: it was not killed).
    pub(super) fn burst_on_wall(&mut self, e: &mut Enemy) {
        e.alive = false;
        let s = &mut self.wave_stats[usize::from(e.wave) - 1];
        s.alive -= 1;
        self.bursts.push(e.id);
    }

    /// Every burst queued this tick, in order (a blast that kills another exploder queues it):
    /// walls and rubble within the radius are destroyed (no refund) and the fields rebuilt once,
    /// ground enemies in it are hurt and shoved, and the fuel in it takes a full heat.
    pub(super) fn run_bursts(&mut self, content: &Content, ev: &mut Vec<Event>) {
        let mut k = 0;
        while k < self.bursts.len() {
            let id = self.bursts[k];
            k += 1;
            let Some(i) = self.enemy_index(id) else { continue };
            let e = self.enemies[i];
            let Some(b) = content.enemy(e.kind).burst else { continue };
            let r2 = i64::from(b.radius) * i64::from(b.radius);
            let gone: Vec<CellId> = self.walls.keys().copied().filter(|c| content.map.cell(*c).pos.dist2(e.pos) <= r2).collect();
            let hit: Vec<usize> = (0..self.enemies.len())
                .filter(|&j| {
                    let o = &self.enemies[j];
                    o.alive && !content.enemy(o.kind).flies() && o.pos.dist2(e.pos) <= r2
                })
                .collect();
            ev.push(Event::Detonated { enemy: id, pos: e.pos, walls: gone.len() as u16, hit: hit.len().min(usize::from(u16::MAX)) as u16 });
            // "Detonated" counts a burst that went off (on a wall or where it was killed), here
            // and nowhere else, so it is never counted after a loss (no burst goes off then).
            self.wave_stats[usize::from(e.wave) - 1].detonated += 1;
            for c in &gone {
                self.walls.remove(c);
                self.rubble_gone(*c);
                self.blocked[c.index()] = false;
                ev.push(Event::WallBroken { cell: *c });
            }
            if !gone.is_empty() {
                self.fields = Fields::build(&content.map, &self.blocked, content.rules.wall.breach_penalty);
            }
            for j in hit {
                self.hurt(content, j, b.damage, ev);
                if self.enemies[j].alive && b.push > 0 {
                    self.shove(content, j, b.push, 6);
                }
            }
            for &f in &content.fuel {
                if content.map.cell(f).pos.dist2(e.pos) <= r2 {
                    self.blaze.heat(content, f, 1000, self.tick);
                }
            }
            self.ignite_roots_in(content, e.pos, b.radius, ev);
        }
        self.bursts.clear();
    }

    /// The elements' part of the tick, after the stones and projectiles: burning hurts, chill
    /// fades, freezes thaw (wet after), fuses burst, rubble crumbles, and on a spread step fire
    /// moves between the dead and the fuel; then the slab's fire steps.
    pub(super) fn elements_tick(&mut self, content: &Content, ev: &mut Vec<Event>) {
        let tick = self.tick;
        let els = content.rules.elements;
        for i in 0..self.enemies.len() {
            let e = &mut self.enemies[i];
            if !e.alive || e.el == EnemyEl::default() {
                continue;
            }
            if e.el.chill > 0 {
                e.el.chill = (e.el.chill - els.chill_fade).max(0);
            }
            if e.el.frozen_until != 0 && tick >= e.el.frozen_until {
                e.el.frozen_until = 0;
                e.el.shatter = 0;
                e.el.wet_until = tick.saturating_add(els.wet_ticks);
                ev.push(Event::Thawed { enemy: e.id, steam: false });
            }
            if e.el.burn != 0 {
                if tick >= e.el.burn_until {
                    // Burnt out: the fire is gone, and a fuse with it.
                    e.el.burn = 0;
                    e.el.burn_until = 0;
                    e.el.fuse_at = 0;
                } else {
                    let b = e.el.burn;
                    self.hurt(content, i, b, ev);
                }
            }
            let e = &mut self.enemies[i];
            if e.alive && e.el.fuse_at != 0 && e.el.frozen(tick) {
                // Ice puts a fuse out (a freeze clears it; this holds it whatever set it).
                e.el.fuse_at = 0;
            }
            if e.alive && e.el.fuse_at != 0 && tick >= e.el.fuse_at {
                e.el.fuse_at = 0;
                self.kill(content, i, true, ev);
            }
        }
        // Periodic elemental shield recharge (Map 4 Ossuary Archon; skipped on Maps 1–3).
        if content.has_shields() {
            for i in 0..self.enemies.len() {
                let e = self.enemies[i];
                if !e.alive || e.el.frozen(tick) || self.in_furor(content, &e) {
                    continue;
                }
                let def = content.enemy(e.kind);
                if let Some(sh) = def.shield {
                    if tick >= e.el.next_shield {
                        self.enemies[i].el.shield_hp = Self::scaled_shield_hp(content, def, e.wave);
                        self.enemies[i].el.next_shield = tick.saturating_add(sh.every);
                    }
                }
            }
        }
        // Rubble crumbles at the end of its life, and all of it while any of the dead is in furor.
        let all = !self.rubble.is_empty() && self.furor_anywhere(content);
        let crumbled: Vec<CellId> = self.rubble.iter().filter(|(_, &(_, until))| all || tick >= until).map(|(c, _)| *c).collect();
        for c in crumbled {
            self.rubble_gone(c);
            if self.walls.remove(&c).is_some() {
                ev.push(Event::WallCrumbled { cell: c });
                self.set_blocked(content, c, false);
            }
        }
        // A spent cell whose last living witness has gone takes rubble again: forget it.
        if !self.spent.is_empty() {
            let oldest = self.enemies.iter().filter(|e| e.alive).map(|e| e.id).min();
            self.spent.retain(|_, bar| oldest.is_some_and(|o| o < *bar));
        }
        if els.roots_burn {
            self.step_root_fire(content, ev);
        }
        if els.on && tick.is_multiple_of(els.spread_ticks.max(1)) {
            self.spread_on_the_dead(content, ev);
        }
        let mut out = Vec::new();
        self.blaze.step(content, tick, &mut out);
        ev.extend(out.into_iter().map(blaze_event));
    }

    /// A spread step's part for the dead: a burning enemy heats the fuel (and un-immunized roots,
    /// when `roots_burn` is enabled) near it, and an enemy near a burning one (`mob_reach`) or a
    /// burning fuel/root cell (`cell_reach`) catches. Decided from the state before the step
    /// (collected first, then applied), so order changes nothing.
    fn spread_on_the_dead(&mut self, content: &Content, ev: &mut Vec<Event>) {
        let (tick, els, map) = (self.tick, content.rules.elements, &content.map);
        let burning: Vec<(usize, Pos)> = self.enemies.iter().enumerate().filter(|(_, e)| e.alive && e.el.burning(tick)).map(|(i, e)| (i, e.pos)).collect();
        let mut cells: Vec<Pos> = self.blaze.burning(content).map(|c| map.cell(c).pos).collect();
        if els.roots_burn {
            cells.extend(
                self.root_fire
                    .iter()
                    .filter(|(_, rf)| matches!(rf, RootFire::Burning { .. }))
                    .map(|(&c, _)| map.cell(c).pos),
            );
        }
        if burning.is_empty() && cells.is_empty() {
            return;
        }
        let rc = i64::from(els.cell_reach) * i64::from(els.cell_reach);
        let rm = i64::from(els.mob_reach) * i64::from(els.mob_reach);
        for &(_, p) in &burning {
            for &f in &content.fuel {
                if map.cell(f).pos.dist2(p) <= rc {
                    self.blaze.heat(content, f, els.cell_heat, tick);
                }
            }
            self.ignite_roots_in(content, p, els.cell_reach, ev);
        }
        let catch: Vec<usize> = (0..self.enemies.len())
            .filter(|&j| {
                let o = &self.enemies[j];
                o.alive
                    && !o.el.burning(tick)
                    && !content.enemy(o.kind).flies()
                    && (burning.iter().any(|&(k, p)| k != j && p.dist2(o.pos) <= rm) || cells.iter().any(|p| p.dist2(o.pos) <= rc))
            })
            .collect();
        for j in catch {
            self.ignite(content, j, els.cell_burn, els.catch_ticks, ev);
        }
    }

    pub(super) fn hash_elements(&self, content: &Content, h: &mut StableHasher) {
        h.write_str("elements");
        for e in &self.enemies {
            let x = &e.el;
            for v in [x.burn, x.chill, x.shatter, x.shove, x.shove_rate] {
                h.write_i64(i64::from(v));
            }
            for v in [x.burn_until, x.frozen_until, x.wet_until, x.stagger_until, x.fuse_at] {
                h.write_u32(v);
            }
            h.write_u32(u32::from(x.shoves));
            if content.has_shields() {
                h.write_i64(i64::from(x.shield_hp));
                h.write_u32(x.next_shield);
            }
        }
        h.write_u64(self.rubble.len() as u64);
        for (c, &(raised, until)) in &self.rubble {
            h.write_u32(u32::from(c.0));
            h.write_u32(raised);
            h.write_u32(until);
        }
        h.write_u64(self.spent.len() as u64);
        for (c, bar) in &self.spent {
            h.write_u32(u32::from(c.0));
            h.write_u32(*bar);
        }
        for s in &self.wave_stats {
            h.write_u32(s.detonated);
        }
        self.blaze.hash_into(h);
        if content.rules.elements.roots_burn {
            h.write_str("root_fire");
            h.write_u64(self.root_fire.len() as u64);
            for (c, rf) in &self.root_fire {
                h.write_u32(u32::from(c.0));
                match *rf {
                    RootFire::Burning { until } => {
                        h.write_u8(1);
                        h.write_u32(until);
                    }
                    RootFire::Charred { regrow_at } => {
                        h.write_u8(2);
                        h.write_u32(regrow_at);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "sim_elements_tests.rs"]
mod tests;
