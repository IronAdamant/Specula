//! Drinking vessels on the research's numbers (R8-D3): a tumbler, a beaker, a mug, a cup and a
//! goblet, and the machinery they share.
//!
//! - **The wall.** A vessel is a solid of revolution with a wall and an inside, closed (one
//!   profile from the axis to the axis, as stage 4's vessels are). Its outside is chosen by
//!   `profile` from the pottery guide's named profiles (MPRG 1998, section 4), each a short list
//!   of lines and arcs through stated points: the base `(b, y0)`, the greatest diameter `(m, ym)`
//!   and the rim `(r, h)` ([`outer`]). Every piece rises (runs upward, turning at most a quarter),
//!   so the inside is the outside moved `wall` across ([`super::supellex::El::inset`]: a line
//!   along its normal, an arc about its own centre), cut level at the floor and at the rim
//!   ([`body`]). A profile whose numbers contradict it is refused by name with the number to
//!   change.
//! - **The handle** is a part of its own (the lead's decision of 2026-11-28): a closed strap (an
//!   oval section, wider than thick) or rod (a round one) swept along two biarcs from an upper
//!   point on the wall out to a grip and back to a lower one, its two ends sunk into the wall by
//!   [`SINK`] of its thickness, as the sample library's joined parts overlap. It is never stitched
//!   into the body: a vessel with handles builds each as `part` 1 or 2, in the body's own frame,
//!   so that the parts placed together unmoved make the vessel.
//! - **The classes** are the guide's proportion rules (MPRG section 3): a refusal names what the
//!   numbers have become ("this is a mug: use `mug`").
//!
//! Absolute sizes are the engine's own: the guide gives none, and the research's only measured
//! sizes are the ISO tasting glass's (the goblet's defaults).

use super::supellex::{arc_to, biarc, sample, turned_els, unit, El};
use crate::anchor::{at3, out3, Anchor, On};
use crate::detail::segments;
use crate::error::{refuse, Refusal};
use crate::geom::{Geom, Seg};
use crate::maths::*;
use crate::mesh::{Face, Mesh, SolidFault, Surface};
use crate::solid::Gen;
use crate::spec::Args;
use crate::table::{count, deg, len, ratio, Alias, Form, Param};
use crate::Measures;
use std::rc::Rc;

const O: Pt = [0.0, 0.0];

/// The numbers a refusal carries.
type Nums = Vec<(&'static str, f64)>;

// ---------------------------------------------------------------- the profiles

/// The guide's profiles that its written definitions make buildable from a few numbers (MPRG
/// 1998, section 4), numbered as `profile` takes them in every vessel. A neck ([`Neck`]) gives
/// shouldered and necked; a round base gives globular and hemispherical. Left out:
/// concave-sided (the waisted's curve without its constriction's height), biconical (the
/// carinated's two cones, which the guide tells apart only by size and period: a jar or a jug
/// takes the carinated with its neck for it), pear-shaped and baluster jugs (the guide gives
/// where the widest is and no more), inturned (a wall sloping in from its base: the dish's one
/// exception to its rim over its base, and the jar's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Profile {
    /// "Straight vertical sides; rim and base diameters about equal" (jugs, p. 18; mugs, p. 93).
    Cylindrical,
    /// "Straight sides flaring from the rim to a wider base" (mugs, p. 92).
    Conical,
    /// "Straight sides turned outward, obtuse angle to the base: an inverted truncated cone"
    /// (bowls, p. 62; cups, p. 85; mugs, p. 94).
    Flared,
    /// "Convex body walls" (beakers, p. 82; cups, p. 86); "evenly rounded; a basal angle exists;
    /// widest point near the middle" (jugs, p. 20).
    Rounded,
    /// "Little or no neck; evenly convex profile from rim to base; rim and base about equal"
    /// (jugs, p. 16; mugs, p. 91).
    Barrel,
    /// "A sharp change of wall angle, generally at the maximum diameter; the carination may be in
    /// the upper or lower half" (bowls, p. 60; cups, p. 85).
    Carinated,
    /// "A constriction above the base; the body above may be flared, rounded or cylindrical"
    /// (beakers, p. 83); "a constriction between upper and lower body" (jugs, p. 21).
    Waisted,
    /// "Roughly cylindrical or slightly flaring lower body, pronounced inward-sloping shoulder,
    /// marked neck-to-body angle" (jugs, p. 21); "rounded inward-sloping shoulder" (jars, p. 44).
    Shouldered,
    /// "A rounded body under a deep neck" (cups and mugs): the rounded wall with a neck.
    Necked,
    /// "Rounded all over with a round base: no basal angle" (jugs, p. 18); "rounded body merging
    /// into a rounded base, no basal angle" (jars, p. 41).
    Globular,
    /// "No base angle; wall and base form one continuous curve" (bowls, p. 62).
    Hemispherical,
}

const PROFILES: [(Profile, &str); 11] = [
    (Profile::Cylindrical, "cylindrical"),
    (Profile::Conical, "conical"),
    (Profile::Flared, "flared"),
    (Profile::Rounded, "rounded"),
    (Profile::Barrel, "barrel-shaped"),
    (Profile::Carinated, "carinated"),
    (Profile::Waisted, "waisted"),
    (Profile::Shouldered, "shouldered"),
    (Profile::Necked, "necked"),
    (Profile::Globular, "globular"),
    (Profile::Hemispherical, "hemispherical"),
];

impl Profile {
    fn number(self) -> usize {
        PROFILES.iter().position(|p| p.0 == self).unwrap_or(0) + 1
    }
    fn name(self) -> &'static str {
        PROFILES[self.number() - 1].1
    }
    /// The profiles a neck can stand on: their wall reaches the neck rising.
    fn takes_neck(self) -> bool {
        !matches!(self, Profile::Flared | Profile::Waisted | Profile::Hemispherical)
    }
    /// The profiles with a round base: the wall leaves the base level, with no basal angle.
    fn round_base(self) -> bool {
        matches!(self, Profile::Globular | Profile::Hemispherical)
    }
    /// Whether the wall meets its girth (or waist) upright, so its exact outward normal at `ym`
    /// is `[1.0, 0.0]`: computing it from the lower arc through [`normal_at`] carries that arc's
    /// rounding (from `base_ratio`) into the normal.
    fn upright_at_girth(self) -> bool {
        matches!(self, Profile::Cylindrical | Profile::Rounded | Profile::Necked | Profile::Globular | Profile::Waisted)
    }
}

/// A neck: a constriction above the shoulder, narrowest (radius `n`, upright) at `yn`, and the
/// rim above it, turned out (`angle` over 0: everted), upright (0) or in (under 0: inturned) by
/// `angle` radians from upright at the rim's height (MPRG 11.7: "everted: wall turns outward";
/// "upright: wall roughly vertical"; "inturned: wall turned inward").
#[derive(Clone, Copy, Debug)]
pub(super) struct Neck {
    pub n: f64,
    pub yn: f64,
    pub angle: f64,
}

/// The neck's marked angle (shouldered, carinated, conical: where a straight shoulder meets the
/// upright neck) is rounded by an arc of this many walls' thickness, as the carination is (the
/// engine's own).
const NECK_ROUND: f64 = 2.0;
/// A shouldered wall's shoulder is rounded where it leaves the body: the round's tangent runs
/// this share of the shorter side it joins (the engine's own: "rounded inward-sloping shoulder").
const SHOULDER_ROUND: f64 = 0.4;
/// The steepest S a shoulder takes from the girth in to the neck: its rise this many times its
/// step in (the S's own bound, [`super::supellex::s_join`]); steeper, the wall rises upright first.
const SHOULDER_STEEPEST: f64 = 50.0;

/// The carination's round: an arc of this many walls' thickness at the corner (the engine's own:
/// the inside of a sharp corner moved across would cross itself, and the round keeps the corner
/// sharp to the eye).
const CARINA_ROUND: f64 = 2.0;
/// The barrel's rim and base are "about equal": within this share of the greatest diameter (the
/// engine's own reading; the guide gives no tolerance).
const BARREL_EQUAL: f64 = 0.15;

/// A vessel's wall as numbers: radii (half the diameters) and heights from the ground. `y0` is
/// where the wall starts (0, or the top of a pedestal or a stem); `ym` the height of the greatest
/// diameter (rounded and carinated) or of the waist (waisted); `w` the waist's radius. With a
/// `neck`, the wall's body runs up to the neck's narrowest point and the rim `(r, h)` is where
/// the neck's rim ends: `r` follows from the neck ([`outer`]).
#[derive(Clone, Copy)]
pub(super) struct Wall {
    pub p: Profile,
    pub r: f64,
    pub m: f64,
    pub ym: f64,
    pub b: f64,
    pub y0: f64,
    pub h: f64,
    pub w: f64,
    pub t: f64,
    pub floor: f64,
    pub neck: Option<Neck>,
}

/// The arc from `p` (along the unit direction `t`) to `q`, refused when it would turn past a
/// quarter (fold back past level).
fn quarter(p: Pt, t: Pt, q: Pt, rule: &'static str, what: &str, nums: &Nums) -> Result<El, Refusal> {
    let e = arc_to(p, t, q);
    let d = sub(q, p);
    // The turn of an arc leaving along t to q is twice the angle between t and the chord.
    let cos_half = dot(t, d) / crate::maths::len(d);
    if cos_half < cos(0.25 * PI) - 1e-12 {
        return Err(refuse(rule, &format!("{what}: it would turn past level (more than a quarter turn); bring its ends nearer upright: a larger height_ratio, a turn_ratio nearer the middle, or the ratio of that end nearer the other's"), nums));
    }
    Ok(e)
}

fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The unit direction a rising piece runs in at its end.
fn end_dir(e: El) -> Pt {
    match e {
        El::Line(a, b) => unit(sub(b, a)),
        El::Arc { c, b, ccw, .. } => {
            let q = unit(sub(b, c));
            if ccw {
                [-q[1], q[0]]
            } else {
                [q[1], -q[0]]
            }
        }
    }
}

/// From `p` straight to the corner `c`, rounded there by an arc of radius `rho` that leaves
/// along the unit direction `u2`: the line and the arc (the line alone where there is no turn),
/// and the round's tangent length.
fn corner(p: Pt, c: Pt, u2: Pt, rho: f64) -> (Vec<El>, f64) {
    let u1 = unit(sub(c, p));
    let turn = atan2(u1[0] * u2[1] - u1[1] * u2[0], dot(u1, u2));
    if turn.abs() <= 1e-12 {
        return (vec![El::Line(p, c)], 0.0);
    }
    let l = rho * tan(0.5 * turn.abs());
    let (t1, t2) = (sub(c, scale(u1, l)), add(c, scale(u2, l)));
    let s = if turn > 0.0 { 1.0 } else { -1.0 };
    let cc = add(t1, scale([-u1[1] * s, u1[0] * s], rho));
    (vec![El::Line(p, t1), El::Arc { c: cc, r: rho, a: t1, b: t2, ccw: turn > 0.0 }], l)
}

/// A round at a marked angle reaches at most this share of the shorter side it joins (the
/// engine's own): where its walls' radius would reach further, its radius is cut to fit.
const ROUND_REACH: f64 = 0.45;

/// The neck's marked angle: from `p` straight to the neck's narrowest point `c`, rounded into
/// the upright neck ([`NECK_ROUND`] walls, or less where that reaches past [`ROUND_REACH`] of the
/// shoulder or of the neck's `rise`).
fn neck_corner(p: Pt, c: Pt, t: f64, rise: f64) -> Vec<El> {
    let (e, l) = corner(p, c, [0.0, 1.0], NECK_ROUND * t);
    let most = ROUND_REACH * dist(p, c).min(rise);
    if l <= most {
        return e;
    }
    // (The round's tangent length is in proportion to its radius.)
    corner(p, c, [0.0, 1.0], NECK_ROUND * t * most / l).0
}

/// The shoulder of a rounded or globular wall under a neck: an S of two arcs of one radius from
/// the girth (upright) in to the neck's narrowest point (upright).
fn shoulder(g: Pt, top: Pt, nums: &Nums) -> Result<Vec<El>, Refusal> {
    // Past fifty times its step in, the S's arcs are so wide that the measures' digits go: the
    // wall rises upright from the girth until the S's rise is 49.5 steps (inside the bound by
    // half a step, whatever the rounding; the engine's own).
    let step = (g[0] - top[0]).abs();
    if top[1] - g[1] > SHOULDER_STEEPEST * step && step > 0.0 {
        let up = [g[0], top[1] - (SHOULDER_STEEPEST - 0.5) * step];
        let s = super::supellex::s_join(up, top).map_err(|_| refuse("shoulder_turns_past_level", "the shoulder's S could not be made", nums))?;
        return Ok(vec![El::Line(g, up), s[0], s[1]]);
    }
    super::supellex::s_join(g, top).map(|s| s.to_vec()).map_err(|(dy, dx)| {
        let mut n = nums.clone();
        n.push(("rise", dy));
        n.push(("across", dx));
        refuse("shoulder_turns_past_level", "the shoulder, an S from the girth in to the neck, upright at both, must rise from one to fifty times its step in (each of its arcs at most a quarter turn): the girth lower or higher (turn_ratio), or the neck_ratio or the neck_height_ratio nearer the middle", &n)
    })
}

/// The neck's rim: from `p` (the neck's narrowest point, or a barrel's top), leaving along the
/// unit direction `tin`, one arc to the rim's height `h`, where it runs at `angle` from upright
/// (outward over 0). Along an arc of radius ρ turning from α₁ to α₂ (each from upright), the
/// rise is ρ |sin α₂ − sin α₁| and the step out ρ (cos α₁ − cos α₂), signed by the turn's sense:
/// so ρ follows from the rise, and the rim's radius from ρ.
fn rim(p: Pt, tin: Pt, h: f64, angle: f64) -> El {
    let dy = h - p[1];
    let a1 = atan2(tin[0], tin[1]);
    let ((s1, c1), (s2, c2)) = (sin_cos(a1), sin_cos(angle));
    if (angle - a1).abs() <= 1e-12 {
        return El::Line(p, [p[0] + dy * s2 / c2, h]);
    }
    let rho = dy / (s2 - s1).abs();
    let dx = rho * (angle - a1).signum() * (c1 - c2);
    arc_to(p, tin, [p[0] + dx, h])
}

/// The outside of a vessel's wall, from the base `(b, y0)` up to the rim `(r, h)`: every piece
/// rising. With a neck, the body runs up to the neck's narrowest point `(n, yn)`, upright there,
/// and the neck's rim ([`rim`]) from it to the rim's height: the rim's radius is where it ends.
pub(super) fn outer(v: &Wall, nums: &Nums) -> Result<Vec<El>, Refusal> {
    let neck = v.neck.filter(|_| v.p.takes_neck());
    let Some(k) = neck else { return lower(v, None, nums) };
    // (The neck is narrower than the girth by its range: neck_ratio is at most 0.98.)
    let mut els = lower(&Wall { r: k.n, h: k.yn, ..*v }, Some(v.h - k.yn), nums)?;
    let last = els[els.len() - 1];
    let e = rim(last.end(), end_dir(last), v.h, k.angle);
    if !positive(e.end()[0]) {
        return Err(refuse("rim_closes_the_mouth", "an inturned rim this far in closes the mouth: a rim_angle nearer 0, a wider neck_ratio or a smaller neck_height_ratio", nums));
    }
    els.push(e);
    Ok(els)
}

/// The wall from its base to `(r, h)`: the rim, or (`neck` the neck's rise above it) the neck's
/// narrowest point, which the wall reaches upright.
fn lower(v: &Wall, neck: Option<f64>, nums: &Nums) -> Result<Vec<El>, Refusal> {
    let (bp, g, rp) = ([v.b, v.y0], [v.m, v.ym], [v.r, v.h]);
    let name = v.p.name();
    match v.p {
        // (An end a profile makes the greatest is the greatest by construction: [`ends`].)
        Profile::Cylindrical => {
            if neck.is_some() {
                let mut e = vec![El::Line(bp, g)];
                e.extend(shoulder(g, rp, nums)?);
                return Ok(e);
            }
            Ok(vec![El::Line(bp, rp)])
        }
        Profile::Conical => {
            if let Some(rise) = neck {
                return Ok(neck_corner(bp, rp, v.t, rise));
            }
            Ok(vec![El::Line(bp, rp)])
        }
        Profile::Hemispherical => {
            // From the base level to the rim upright: a biarc, which turns a quarter in all.
            Ok(biarc(bp, [1.0, 0.0], rp, [0.0, 1.0]).to_vec())
        }
        Profile::Shouldered => {
            // The lower body up to the shoulder, rounded where it turns in, and the shoulder
            // straight to the neck (or the rim).
            let l = SHOULDER_ROUND * dist(g, bp).min(dist(rp, g));
            let (u1, u2) = (unit(sub(g, bp)), unit(sub(rp, g)));
            let turn = atan2(u1[0] * u2[1] - u1[1] * u2[0], dot(u1, u2)).abs();
            let (mut e, _) = corner(bp, g, u2, if turn > 1e-12 { l / tan(0.5 * turn) } else { 0.0 });
            let from = e[e.len() - 1].end();
            match neck {
                Some(rise) => e.extend(neck_corner(from, rp, v.t, rise)),
                None => e.push(El::Line(from, rp)),
            }
            Ok(e)
        }
        Profile::Flared => Ok(vec![El::Line(bp, rp)]),
        // An open form's rounded wall whose rim is its greatest diameter (a bowl's, a dish's:
        // "convex walls"): one arc from the base up to the rim, upright there.
        Profile::Rounded if neck.is_none() && v.r == v.m && v.ym == v.h && v.b < v.m => {
            Ok(vec![quarter(rp, [0.0, -1.0], bp, "turns_past_level", "the rounded wall's arc, from its rim down to its base", nums)?.rev()])
        }
        Profile::Rounded | Profile::Necked | Profile::Carinated | Profile::Globular if v.r >= v.m || v.b >= v.m => Err(refuse("girth_not_widest", &format!("a {name} wall is widest between its base and its rim: a rim_ratio and a base_ratio under 1"), nums)),
        Profile::Barrel if v.r >= v.m || v.b >= v.m => Err(refuse("girth_not_widest", "a barrel-shaped wall is widest between its base and its rim: a rim_ratio and a base_ratio under 1", nums)),
        Profile::Rounded | Profile::Necked | Profile::Globular => {
            // Two arcs meeting upright at the greatest diameter (a globular wall's lower one a
            // biarc from the base level, a round base with no basal angle); under a neck the
            // upper one is the shoulder's S.
            let lower = if v.p == Profile::Globular {
                biarc(bp, [1.0, 0.0], g, [0.0, 1.0]).to_vec()
            } else {
                vec![quarter(g, [0.0, -1.0], bp, "turns_past_level", &format!("the {name} wall's lower arc, from its girth down to its base"), nums)?.rev()]
            };
            let mut e = lower;
            match neck {
                Some(_) => e.extend(shoulder(g, rp, nums)?),
                None => e.push(quarter(g, [0.0, 1.0], rp, "turns_past_level", &format!("the {name} wall's upper arc, from its girth up to its rim"), nums)?),
            }
            Ok(e)
        }
        Profile::Barrel => {
            if (v.r - v.b).abs() > BARREL_EQUAL * v.m {
                return Err(refuse("barrel_rim_and_base_unequal", &format!("a barrel-shaped wall's rim and base are about equal (within {BARREL_EQUAL} of the greatest diameter, the engine's own reading of the guide): a base_ratio nearer the rim_ratio"), nums));
            }
            // One arc from the base to the rim, widest at the greatest diameter: its centre at
            // `m − ρ`, its rises above and below the widest `√(2ρ δ − δ²)` for the steps in `δ`
            // to the rim and to the base, which grow with ρ; ρ at least the larger step (each
            // side turns at most a quarter).
            let (dr, db, hh) = (v.m - v.r, v.m - v.b, v.h - v.y0);
            let rise = |rho: f64| (2.0 * rho * dr - dr * dr).max(0.0).sqrt() + (2.0 * rho * db - db * db).max(0.0).sqrt();
            let lo0 = dr.max(db);
            if rise(lo0) > hh {
                return Err(refuse("barrel_too_squat", "a barrel-shaped wall this low would turn past level at its rim or its base: a larger height_ratio, or a rim_ratio and a base_ratio nearer 1", nums));
            }
            let (mut lo, mut hi) = (lo0, lo0.max(hh));
            while rise(hi) < hh {
                hi *= 2.0;
            }
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if rise(mid) < hh {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let rho = 0.5 * (lo + hi);
            let cy = v.y0 + (2.0 * rho * db - db * db).max(0.0).sqrt();
            Ok(vec![El::Arc { c: [v.m - rho, cy], r: rho, a: bp, b: rp, ccw: true }])
        }
        Profile::Carinated => {
            // Two lines meeting at the corner, rounded by an arc tangent to both.
            let (u1, u2) = (unit(sub(g, bp)), unit(sub(rp, g)));
            let turn = atan2(u1[0] * u2[1] - u1[1] * u2[0], dot(u1, u2));
            // (Its radius is cut to fit where it would reach past ROUND_REACH of a side.)
            let most = ROUND_REACH * dist(g, bp).min(dist(rp, g));
            let mut rho = CARINA_ROUND * v.t;
            let mut l = rho * tan(0.5 * turn);
            if l > most {
                (rho, l) = (rho * most / l, most);
            }
            let (t1, t2) = (sub(g, scale(u1, l)), add(g, scale(u2, l)));
            let c = add(t1, scale([-u1[1], u1[0]], rho));
            let mut e = vec![El::Line(bp, t1), El::Arc { c, r: rho, a: t1, b: t2, ccw: true }];
            match neck {
                Some(rise) => e.extend(neck_corner(t2, rp, v.t, rise)),
                None => e.push(El::Line(t2, rp)),
            }
            Ok(e)
        }
        Profile::Waisted => {
            if v.w >= v.r || v.w >= v.b {
                return Err(refuse("waisted_with_no_waist", "a waisted wall narrows between its base and its rim: a waist_ratio under both the rim_ratio and the base_ratio", nums));
            }
            let wp = [v.w, v.ym];
            let lower = quarter(wp, [0.0, -1.0], bp, "turns_past_level", "the waisted wall's lower curve, from its waist down to its base", nums)?;
            let upper = quarter(wp, [0.0, 1.0], rp, "turns_past_level", "the waisted wall's upper curve, from its waist up to its rim", nums)?;
            Ok(vec![lower.rev(), upper])
        }
    }
}

fn start(e: El) -> Pt {
    match e {
        El::Line(a, _) | El::Arc { a, .. } => a,
    }
}

/// The point at the height `y` on a rising piece: within it, or (`before`) on its line or
/// circle just before its start. `None` where there is none.
fn at_height(e: El, y: f64, before: bool) -> Option<Pt> {
    let (a, b) = (start(e), e.end());
    if y == a[1] {
        return Some(a);
    }
    if y == b[1] {
        return Some(b);
    }
    match e {
        El::Line(a, b) => {
            let k = (y - a[1]) / (b[1] - a[1]);
            ((0.0..=1.0).contains(&k) || (before && k < 0.0)).then(|| [a[0] + k * (b[0] - a[0]), y])
        }
        El::Arc { c, r, ccw, .. } => {
            let q = r * r - (y - c[1]) * (y - c[1]);
            if q < 0.0 {
                return None;
            }
            let (a0, sweep) = match e.seg() {
                Seg::Arc { a0, sweep, .. } => (a0, sweep),
                _ => return None,
            };
            let s = if ccw { 1.0 } else { -1.0 };
            let mut best: Option<(f64, Pt)> = None;
            for x in [c[0] + q.sqrt(), c[0] - q.sqrt()] {
                let mut d = s * (atan2(y - c[1], x - c[0]) - a0);
                while d > PI {
                    d -= TAU;
                }
                while d <= -PI {
                    d += TAU;
                }
                let ok = if before { (-0.5 * PI..0.0).contains(&d) } else { (0.0..=sweep.abs()).contains(&d) };
                if ok && best.is_none_or(|(bd, _)| d.abs() < bd.abs()) {
                    best = Some((d, [x, y]));
                }
            }
            best.map(|b| b.1)
        }
    }
}

/// The piece from `p` (a point on it, or on its line or circle before it) to its end.
fn from(e: El, p: Pt) -> El {
    match e {
        El::Line(_, b) => El::Line(p, b),
        El::Arc { c, r, b, ccw, .. } => El::Arc { c, r, a: p, b, ccw },
    }
}

/// The piece from its start to `p`, a point on it.
fn to(e: El, p: Pt) -> El {
    match e {
        El::Line(a, _) => El::Line(a, p),
        El::Arc { c, r, a, ccw, .. } => El::Arc { c, r, a, b: p, ccw },
    }
}

/// A vessel's body laid out: its profile from the axis to the axis, and its sides.
pub(super) struct Body {
    pub els: Vec<(El, &'static str)>,
    /// The outside's pieces, rising from the base to the rim.
    pub outer: Vec<El>,
    /// The inside's pieces, rising from the floor to the rim.
    pub inner: Vec<El>,
    /// The floor's height inside.
    pub yf: f64,
    pub r: f64,
    pub h: f64,
    /// Where the rim's cut meets the inside.
    pub rim_in: Pt,
}

/// A vessel's body: `under` the pieces from the axis to the wall's foot `(b, y0)` (a base, a
/// pedestal, a stem), the wall's outside ([`outer`]), the rim, the inside (the outside moved
/// `wall` across, cut level at the floor `y0 + floor` and, where it rises past the rim, at the
/// rim's height; where it ends under it, the rim is cut square across the wall) and the floor.
pub(super) fn body(v: &Wall, under: Vec<(El, &'static str)>, nums: &Nums) -> Result<Body, Refusal> {
    let out = outer(v, nums)?;
    let mut ins = Vec::with_capacity(out.len());
    for e in &out {
        match e.inset(v.t) {
            Some(i) => ins.push(i),
            None => {
                let mut n = nums.clone();
                if let El::Arc { r, .. } = e {
                    n.push(("arc_radius", *r));
                }
                return Err(refuse("wall_past_a_curve", "the wall must be thinner than the radius of every arc of the outside that turns toward the inside: a thinner wall", &n));
            }
        }
    }
    let yf = v.y0 + v.floor;
    let full = || {
        let mut n = nums.clone();
        n.push(("floor_height", yf));
        refuse("wall_fills_the_vessel", "the wall and the floor leave no hollow inside: a thinner wall or floor, or a wider vessel", &n)
    };
    if yf >= v.h {
        return Err(refuse("floor_over_the_rim", "the floor must be thinner than the vessel is tall above its foot: a thinner floor", nums));
    }
    // The floor's cut: on the first piece that reaches its height (or before the first).
    let (i0, pf) = if yf < start(ins[0])[1] {
        (0, at_height(ins[0], yf, true).ok_or_else(full)?)
    } else {
        let i = ins.iter().position(|e| e.end()[1] >= yf).ok_or_else(full)?;
        (i, at_height(ins[i], yf, false).ok_or_else(full)?)
    };
    if !positive(pf[0]) {
        return Err(full());
    }
    let mut inner: Vec<El> = Vec::new();
    for (k, e) in ins.iter().enumerate().skip(i0) {
        let e = if k == i0 { from(*e, pf) } else { *e };
        if dist(start(e), e.end()) > 0.0 {
            inner.push(e);
        }
    }
    // The rim's cut.
    let top = inner.last().map_or(pf, |e| e.end());
    let rim_in = if top[1] > v.h {
        let i = inner.iter().position(|e| e.end()[1] >= v.h).ok_or_else(full)?;
        let p = at_height(inner[i], v.h, false).ok_or_else(full)?;
        inner.truncate(i + 1);
        inner[i] = to(inner[i], p);
        if dist(start(inner[i]), p) == 0.0 {
            inner.pop();
        }
        p
    } else {
        top
    };
    if inner.is_empty() || !positive(rim_in[0]) || rim_in[1] <= yf {
        return Err(full());
    }
    let mut els = under;
    let wall = match v.p {
        Profile::Carinated => ["wall", "carination", "wall"],
        _ => ["wall", "wall", "wall"],
    };
    for (k, e) in out.iter().enumerate() {
        els.push((*e, wall[k.min(2)]));
    }
    els.push((El::Line([v.r, v.h], rim_in), "rim"));
    for e in inner.iter().rev() {
        els.push((e.rev(), "inside"));
    }
    els.push((El::Line(pf, [0.0, yf]), "floor"));
    // The inside must not cross the axis or the outside (sampled; the build's own check proves
    // the profile simple at each detail).
    // Each piece's samples end where the next one's start, the two computed apart: a joint
    // kept twice, a rounding apart, could cross the next segment by its rounding (found at one
    // jug seven times as large as one that built), so a point within 1e-9 of the height of the
    // last is kept once.
    let mut ring: Vec<Pt> = Vec::new();
    for p in sample(&els.iter().map(|e| e.0).collect::<Vec<_>>(), 16) {
        if ring.last().is_none_or(|q| dist(*q, p) > 1e-9 * v.h) {
            ring.push(p);
        }
    }
    if sample(&inner, 16).iter().any(|p| !positive(p[0])) || super::supellex::self_crossing(&ring) {
        return Err(full());
    }
    Ok(Body { els, outer: out, inner, yf, r: v.r, h: v.h, rim_in })
}

/// The greatest x a chain of pieces reaches: an end's, or an arc's rightmost point where the arc
/// passes it (exact: no sampling).
fn widest(chain: &[El]) -> f64 {
    chain
        .iter()
        .map(|e| {
            let ends = start(*e)[0].max(e.end()[0]);
            match e.seg() {
                Seg::Arc { c, r, a0, sweep, .. } => {
                    let (lo, hi) = if sweep >= 0.0 { (a0, a0 + sweep) } else { (a0 + sweep, a0) };
                    // (The rightmost point is at the angle 0 and every whole turn from it.)
                    if ceil(lo / TAU) * TAU <= hi {
                        ends.max(c[0] + r)
                    } else {
                        ends
                    }
                }
                _ => ends,
            }
        })
        .fold(0.0, f64::max)
}

/// The x of a rising chain at the height `y`, if it reaches it.
fn x_at(chain: &[El], y: f64) -> Option<f64> {
    chain.iter().find(|e| start(**e)[1] <= y && e.end()[1] >= y).and_then(|e| at_height(*e, y, false)).map(|p| p[0])
}

/// The outward unit normal of a rising chain at the height `y` (the right of the way it runs).
fn normal_at(chain: &[El], y: f64) -> Option<Pt> {
    let e = chain.iter().find(|e| start(**e)[1] <= y && e.end()[1] >= y)?;
    let p = at_height(*e, y, false)?;
    let t = match *e {
        El::Line(a, b) => unit(sub(b, a)),
        El::Arc { c, ccw, .. } => {
            let q = unit(sub(p, c));
            if ccw {
                [-q[1], q[0]]
            } else {
                [q[1], -q[0]]
            }
        }
    };
    Some([t[1], -t[0]])
}

// ---------------------------------------------------------------- the handle

/// How deep a handle's ends sink into the wall, as a share of the wall's thickness (the engine's
/// own: half, so that the end is hidden in the wall and never reaches the inside).
pub(super) const SINK: f64 = 0.5;
/// A finger's room (the lead's decision of 2026-11-28: a hand does not grow with the cup): the
/// clear gap between a handle's inside and the wall, given as `finger_room` in metres. Its
/// defaults come from the measured hand (research A9: Greiner 1991, the US Army's men, n = 1,003), which
/// gives a finger's breadth and its circumference at each joint and not its depth (research A9:
/// "hand thickness ... not measured"): the depth is read from the two as an ellipse's axis (Ramanujan's perimeter; the engine's own reading), and
/// a margin of twice the breadth's standard deviation is added for the spread of hands.
/// The middle finger at its middle joint (D3 PIP: breadth 22.5 mm, SD 1.6, circumference 69.6
/// mm) is 21.8 mm deep: with 3.2 mm, 25 mm, a mug's (its fingers go through).
pub(super) const ROOM_MUG: f64 = 0.025;
/// The index finger at its end joint (D2 DIP: breadth 20.1 mm, SD 1.5, circumference 57.4 mm) is
/// 16.3 mm deep: with 3 mm, 19 mm, a cup's (it takes a finger to its last joint).
pub(super) const ROOM_CUP: f64 = 0.019;
/// The handle's top stands this share of the body's height under the rim ("commonly set just
/// below the rim", MPRG p. 90), its foot this share over the base (the engine's own).
const HANDLE_GAP: f64 = 0.04;
const HANDLE_FOOT: f64 = 0.2;
/// A strap's section is an oval this many times as wide as it is thick (the engine's own; the
/// guide: "a flat strip, wider than thick").
const STRAP_WIDTH: f64 = 2.5;

/// A handle laid out in the plane z = 0 (on +x; the second is turned half a turn about the axis):
/// its middle line (two biarcs: from the upper end out to the grip and back to the lower end),
/// its section's half thickness in the plane `a` and half width across it `c`, its ends on the
/// wall's outside and its grip.
pub(super) struct Handle {
    pub line: Vec<El>,
    pub a: f64,
    pub c: f64,
    pub top: Pt,
    pub foot: Pt,
    pub grip: Pt,
}

/// Where a drinking vessel's handle meets its wall: the middle line's two heights, the top just
/// under the rim and the foot over the base, for a section `thickness` thick.
fn cup_ends(bd: &Body, y0: f64, thickness: f64) -> (f64, f64) {
    let (a, hh) = (0.5 * thickness, bd.h - y0);
    (bd.h - a - HANDLE_GAP * hh, y0 + HANDLE_FOOT * hh + a)
}

/// Where a handle meets the wall: the heights of its top and foot, and the exact outward normal
/// at the foot when the wall's construction fixes it (upright `[1.0, 0.0]` at the girth of a
/// rounded, globular or cylindrical wall: reading the lower arc through [`normal_at`] would carry
/// that arc's rounding from `base_ratio` into the handle).
pub(super) struct HandleEnds {
    pub top: f64,
    pub foot: f64,
    pub foot_normal: Option<Pt>,
}

/// A handle on a body, or its refusal: `ends` the heights of its middle line's top and foot on
/// the wall (with the exact foot normal where the wall's construction fixes it), `room` the clear
/// gap between its inside and the wall at the grip (out from the farthest of the wall there and
/// the two ends), `thickness` the section's thickness, `strap` an oval section (else round).
pub(super) fn handle(bd: &Body, ends: HandleEnds, t: f64, room: f64, thickness: f64, strap: bool, nums: &Nums) -> Result<Handle, Refusal> {
    let a = 0.5 * thickness;
    let c = if strap { STRAP_WIDTH * a } else { a };
    let (yu, yl) = (ends.top, ends.foot);
    let reach = room + a;
    let tight = || refuse("handle_bends_too_tight", "the handle's loop bends tighter than half its thickness (its ends overlap, or its inside would fold): a thinner handle_thickness or a larger finger_room", nums);
    if yu - yl <= 2.0 * a {
        return Err(tight());
    }
    let top = [x_at(&bd.outer, yu).ok_or_else(tight)?, yu];
    let nu = normal_at(&bd.outer, yu).ok_or_else(tight)?;
    let foot = [x_at(&bd.outer, yl).ok_or_else(tight)?, yl];
    let nl = match ends.foot_normal {
        Some(n) => n,
        None => normal_at(&bd.outer, yl).ok_or_else(tight)?,
    };
    let yg = 0.5 * (yu + yl);
    let grip = [x_at(&bd.outer, yg).unwrap_or(bd.r).max(top[0]).max(foot[0]) + reach, yg];
    let d = SINK * t;
    let (su, sl) = (sub(top, scale(nu, d)), sub(foot, scale(nl, d)));
    let mut line = biarc(su, nu, grip, [0.0, -1.0]).to_vec();
    line.extend(biarc(grip, [0.0, -1.0], sl, scale(nl, -1.0)));
    if line.iter().any(|e| matches!(e, El::Arc { r, .. } if *r <= a)) {
        return Err(tight());
    }
    // Between the ends, the handle stays off the body by its own half thickness: walk in from
    // each end past where it leaves the wall, and hold the rest.
    let off = sample(&bd.outer, 32);
    let clear = |p: Pt| {
        let inside = x_at(&bd.outer, p[1]).is_some_and(|x| p[0] < x);
        !inside && off.windows(2).map(|w| dist_to_segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min) > a
    };
    let mid = sample(&line, 32);
    let i0 = mid.iter().position(|p| clear(*p));
    let i1 = mid.iter().rposition(|p| clear(*p));
    let through = match (i0, i1) {
        (Some(i), Some(j)) => !mid[i..=j].iter().all(|p| clear(*p)),
        _ => true,
    };
    if through {
        return Err(refuse("handle_through_the_body", "the handle's loop comes within half its thickness of the body between its ends: a larger finger_room", nums));
    }
    if yu - yl - 2.0 * a < room {
        return Err(refuse("handle_without_a_fingers_room", "the handle's loop must leave a finger's room (finger_room) between its ends: a smaller finger_room, a thinner handle_thickness, or a taller vessel", nums));
    }
    // Each end's section lies in the wall: off the outside and off the inside.
    for (s, n) in [(su, nu), (sl, nl)] {
        let tw = [-n[1], n[0]];
        for j in 0..32 {
            let (si, co) = sin_cos(TAU * j as f64 / 32.0);
            let p = add(s, scale(tw, a * co));
            let (rho, y) = ((p[0] * p[0] + c * si * c * si).sqrt(), p[1]);
            let outside = x_at(&bd.outer, y).is_none_or(|x| rho >= x);
            let into = y > bd.yf && x_at(&bd.inner, y).is_some_and(|x| rho <= x);
            if outside || into {
                return Err(refuse("handle_end_out_of_the_wall", &format!("an end of the handle (sunk {SINK} of the wall into it) would stand out of the wall or into the vessel: a thinner handle_thickness, or a thicker wall"), nums));
            }
        }
    }
    Ok(Handle { line, a, c, top, foot, grip })
}

/// The handle's sections along its middle line, at `detail`: each piece's own count of steps.
fn handle_steps(line: &[El], detail: u32) -> u64 {
    line.iter().map(|e| e.seg().k(detail)).sum::<u64>()
}

/// A handle's build: sections of `segments(1, detail)` points round its oval, one at each step of
/// each piece of its middle line (the pieces' ends shared), neighbours joined by quads and each
/// end closed by one flat face. Every section lies in a plane through its arc's axis (it is
/// across the middle line, which runs in the plane z = 0), so two neighbouring sections on an arc
/// are one turned about that axis and each quad is a planar trapezoid. `side` −1 turns it half a
/// turn about the vessel's axis.
fn handle_mesh(h: &Handle, side: f64, detail: u32) -> Mesh {
    let mc = segments(1.0, detail) as usize;
    let mut sec: Vec<(Pt, Pt)> = Vec::new();
    for (k, e) in h.line.iter().enumerate() {
        let s = e.seg();
        let n = s.k(detail);
        for i in 0..=n {
            if i == 0 && k > 0 {
                continue;
            }
            let p = s.at(i, n);
            let t = match *e {
                El::Line(a, b) => unit(sub(b, a)),
                El::Arc { c, ccw, .. } => {
                    let q = unit(sub(p, c));
                    if ccw {
                        [-q[1], q[0]]
                    } else {
                        [q[1], -q[0]]
                    }
                }
            };
            sec.push((p, t));
        }
    }
    let mut points = Vec::with_capacity(sec.len() * mc);
    let mut normals = Vec::with_capacity(sec.len() * mc);
    for (p, t) in &sec {
        let nn = [-t[1], t[0]];
        for j in 0..mc {
            let (s, co) = sin_cos(TAU * j as f64 / mc as f64);
            let q = [p[0] + h.a * co * nn[0], p[1] + h.a * co * nn[1], h.c * s];
            let nv = norm3([co / h.a * nn[0], co / h.a * nn[1], s / h.c]);
            points.push([side * q[0], q[1], side * q[2]]);
            normals.push([side * nv[0], nv[1], side * nv[2]]);
        }
    }
    let ns = sec.len();
    let mut faces = Vec::with_capacity((ns - 1) * mc + 2);
    for i in 0..ns - 1 {
        for j in 0..mc {
            let j2 = (j + 1) % mc;
            let v = vec![(i * mc + j) as u32, (i * mc + j2) as u32, ((i + 1) * mc + j2) as u32, ((i + 1) * mc + j) as u32];
            let nv = v.iter().map(|&x| normals[x as usize]).collect();
            faces.push(Face { verts: v, surface: 0, normals: Some(nv) });
        }
    }
    faces.push(Face { verts: (0..mc as u32).rev().collect(), surface: 1, normals: None });
    faces.push(Face { verts: ((ns - 1) * mc..ns * mc).map(|x| x as u32).collect(), surface: 1, normals: None });
    let surfaces = vec![Surface { name: "handle".into(), smooth: true, radius: (h.a == h.c).then_some(h.a) }, Surface { name: "handle_ends".into(), smooth: false, radius: None }];
    Mesh { points, faces, surfaces, chord_error: handle_error(h, detail) }
}

/// A bound on how far a handle's build is from the handle: its section's chord sag (an oval
/// stepped evenly in its parameter: at most `max(a, c) (π/m)² / 2`) and its middle line's on each
/// arc, with the section's reach.
fn handle_error(h: &Handle, detail: u32) -> f64 {
    let mc = segments(1.0, detail) as f64;
    let along = h.line.iter().map(|e| match (e, e.seg()) {
        (El::Arc { r, .. }, Seg::Arc { sweep, .. }) => (r + h.a) * versin(0.5 * sweep.abs() / e.seg().k(detail) as f64),
        _ => 0.0,
    });
    h.a.max(h.c) * 0.5 * (PI / mc) * (PI / mc) + along.fold(0.0, f64::max)
}

/// A handle as a solid of its own: its count, build, exact measures (a section swept along a
/// plane curve: its area times the line's length, its perimeter times it and the two ends) and
/// error.
fn handle_geom(h: Handle, side: f64, wall: Option<Rc<dyn crate::solid::Make>>) -> Geom {
    let length: f64 = h.line.iter().map(|e| match (e, e.seg()) {
        (El::Arc { r, .. }, Seg::Arc { sweep, .. }) => r * sweep.abs(),
        (El::Line(a, b), _) => dist(*a, *b),
        _ => 0.0,
    }).sum();
    let exact = Measures { size: Some(PI * h.a * h.c * length), boundary: Some(ellipse_perimeter(h.a, h.c) * length + 2.0 * PI * h.a * h.c), centroid: None, bounds: None, series: None };
    let h = Rc::new(h);
    let (hc, hb, he) = (h.clone(), h.clone(), h);
    Geom::Solid(Rc::new(Gen {
        count: Rc::new(move |d| {
            let mc = segments(1.0, d);
            let rings = handle_steps(&hc.line, d) + 1;
            (rings * mc, (rings - 1) * mc + 2)
        }),
        build: Rc::new(move |d| (handle_mesh(&hb, side, d), None)),
        exact,
        error: Rc::new(move |d| Some(handle_error(&he, d))),
        genus: 0,
        // (A vessel's handle: its end faces in the wall as the wall is built at the detail.)
        check: wall.map(|body| -> crate::solid::Check { Rc::new(move |m: &Mesh, d: u32| ends_out_of(m, &body.build(d).0)) }),
        field: None,
    }))
}

/// The first point of a handle's end faces (its surface 1) that is not inside `body` as built
/// (its winding number), if any.
fn ends_out_of(handle: &Mesh, body: &Mesh) -> Option<SolidFault> {
    let mut seen = vec![false; handle.points.len()];
    for f in handle.faces.iter().filter(|f| f.surface == 1) {
        for &v in &f.verts {
            if !std::mem::replace(&mut seen[v as usize], true) && !body.contains(handle.points[v as usize]) {
                return Some(SolidFault::EndOutOfWall { point: v as usize });
            }
        }
    }
    None
}

// ---------------------------------------------------------------- the handle as a form

const HANDLE_NAMES: &[&str] = &["span", "finger_room", "thickness", "shape", "sink_ratio"];

/// A handle of its own (the lead's decision of 2026-11-28: a lid, a drawer or a door can use it):
/// a strap or rod whose middle line is one arc between two points on a surface, the plane y = 0,
/// `span` apart along x and standing up along +y, its inside `finger_room` clear of the surface
/// at the middle. The arc runs on under the surface until its middle line is `sink_ratio` of the
/// thickness deep, where each end is closed flat. Through the two points and the top
/// `(0, g)`, `g` the room and half the thickness, the circle's centre is at `(g² − s²) / 2g` on
/// the axis (`s` half the span) and its radius `g` less that.
fn handle_form(a: &Args) -> Result<(Handle, f64), Refusal> {
    let nums = nums_of(a, HANDLE_NAMES);
    let (s, half) = (0.5 * a.f("span"), 0.5 * a.f("thickness"));
    let c = if a.f("shape") == 1.0 { STRAP_WIDTH * half } else { half };
    let g = a.f("finger_room") + half;
    let d = a.f("sink_ratio") * a.f("thickness");
    let cy = (g * g - s * s) / (2.0 * g);
    let r = g - cy;
    if r <= half {
        return Err(refuse("handle_bends_too_tight", "the handle's arc bends tighter than half its thickness: a wider span, a larger finger_room or a thinner thickness", &nums));
    }
    // The circle's lowest point is at −s²/g: under the depth the ends sink to, or the arc comes
    // round under itself first.
    if s * s / g <= d {
        return Err(refuse("handle_cannot_sink", "this handle's arc comes round under itself before its ends are sunk: a wider span, a smaller finger_room or a smaller sink_ratio", &nums));
    }
    // Where the circle meets y = −d: x² = r² − (d + cy)², taken as its two factors, (r − cy − d)
    // = s²/g − d and (r + cy + d) = g + d, so that a wide span over a small room (a circle whose
    // centre is far under the surface) loses no digits and the handle scales as one shape.
    let xe = ((s * s / g - d) * (g + d)).sqrt();
    let (e0, e1) = ([-xe, -d], [xe, -d]);
    // Each end's flat face lies under the surface, and the two do not meet.
    let n = unit(sub(e1, [0.0, cy]));
    if -d + half * n[1].abs() >= 0.0 {
        return Err(refuse("handle_end_out_of_the_surface", "an end's flat face stands out of the surface: a larger sink_ratio or a thinner thickness", &nums));
    }
    if xe <= half {
        return Err(refuse("handle_ends_meet", "the handle's two ends come within its thickness of each other under the surface: a wider span, a smaller finger_room or a smaller sink_ratio", &nums));
    }
    let line = vec![El::Arc { c: [0.0, cy], r, a: e0, b: e1, ccw: false }];
    Ok((Handle { line, a: half, c, top: [-s, 0.0], foot: [s, 0.0], grip: [0.0, g] }, s))
}

fn handle_form_geom(a: &Args) -> Result<Geom, Refusal> {
    Ok(handle_geom(handle_form(a)?.0, 1.0, None))
}

fn handle_form_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((h, _)) = handle_form(a) else { return Vec::new() };
    vec![
        at3("end_1", [h.top[0], 0.0, 0.0], On::Inside),
        at3("end_2", [h.foot[0], 0.0, 0.0], On::Inside),
        at3("grip", [h.grip[0], h.grip[1], 0.0], On::Inside),
        at3("surface", [0.0; 3], On::Free),
    ]
}

const P_HANDLE: &[Param] = &[
    len("span", "the distance between the two points where the middle line meets the surface (the engine's own: 96 mm)", 0.096),
    len("finger_room", "the clear gap between the handle's inside and the surface at its middle: 25 mm, the middle finger at its middle joint (research A9, as the mug's)", ROOM_MUG),
    len("thickness", "the section's thickness (a strap's width is 2.5 times it; the engine's own: 10 mm)", 0.01),
    count("shape", "the section: 1 a strap (an oval, wider than thick), 2 a rod (round; MPRG 11.4)", 2.0, 1.0, 2.0),
    ratio("sink_ratio", "how deep the ends' middle line sinks under the surface, a share of the thickness (the engine's own: one)", 1.0, 0.1, 5.0),
];

// ---------------------------------------------------------------- the forms' numbers

/// What a vessel's arguments make: its wall, the pieces under it, and its handles' numbers.
struct Vessel {
    wall: Wall,
    under: Vec<(El, &'static str)>,
    nums: Nums,
    handles: usize,
    part: usize,
    /// The finger's room, the handle's thickness, and whether it is a strap.
    grip: (f64, f64, bool),
}

/// The forms whose every profile has a neck (MPRG 3.1, 4.1: a jug's neck, a jar's "short neck
/// with a marked constriction").
fn necked_form(form: &str) -> bool {
    matches!(form, "jug" | "jar")
}

/// The open forms: their rim is their greatest diameter unless a profile turns it in.
fn open_form(form: &str) -> bool {
    matches!(form, "bowl" | "dish")
}

/// The common numbers: the greatest outside diameter, the height, rim, base, turn and waist, and
/// a neck where the form or the profile has one.
fn wall_of(a: &Args, p: Profile, (r, b): (f64, f64), h: f64, y0: f64, necked: bool) -> Wall {
    let m = 0.5 * a.f("diameter");
    let opt = |n: &str, or: f64| if a.has(n) { a.f(n) } else { or };
    let turn = opt("turn_ratio", 0.5);
    let neck = (necked && p.takes_neck() && a.has("neck_ratio")).then(|| Neck { n: a.f("neck_ratio") * m, yn: h - a.f("neck_height_ratio") * (h - y0), angle: rad(a.f("rim_angle")) });
    let top = neck.map_or(h, |k| k.yn);
    Wall { p, r, m, ym: y0 + turn * (top - y0), b, y0, h, w: opt("waist_ratio", 1.0) * m, t: a.f("wall"), floor: opt("floor", a.f("wall")), neck }
}

/// The rim's and the base's radii. An end the profile makes the greatest diameter is the greatest
/// by construction, its ratio not read: a cylindrical wall's rim and base, a conical one's base,
/// a flared or hemispherical one's rim, a waisted one's wider end (MPRG section 4; a tall
/// hemispherical wall's biarc swells past its rim below it: 1.034 of it at a bowl's height_ratio
/// of 1, so its rim is the greatest diameter laid out, not the greatest built). An open
/// form's base is a share of its rim's diameter (its rule: the rim wider than the base).
fn ends(a: &Args, p: Profile, m: f64, open: bool) -> (f64, f64) {
    let opt = |n: &str| if a.has(n) { a.f(n) } else { 1.0 };
    let (mut r, mut b) = (opt("rim_ratio") * m, opt("base_ratio") * m);
    match p {
        Profile::Cylindrical => (r, b) = (m, m),
        Profile::Conical => b = m,
        Profile::Flared | Profile::Hemispherical => r = m,
        Profile::Waisted if r >= b => r = m,
        Profile::Waisted => b = m,
        _ => {}
    }
    if open && p != Profile::Cylindrical {
        b = opt("base_ratio") * r;
    }
    (r, b)
}

fn nums_of(a: &Args, names: &[&'static str]) -> Nums {
    names.iter().filter(|n| a.has(n)).map(|n| (*n, a.f(n))).collect()
}

/// The profile asked for, refused where the form does not take it.
fn profile_of(a: &Args, takes: &[Profile], form: &str, nums: &Nums) -> Result<Profile, Refusal> {
    let n = a.f("profile") as usize;
    match takes.iter().find(|p| p.number() == n) {
        Some(p) => Ok(*p),
        None => {
            let list: Vec<String> = takes.iter().map(|p| format!("{} {}", p.number(), p.name())).collect();
            Err(refuse("profile_not_of_this_form", &format!("a {form} takes the profiles {}", list.join(", ")), nums))
        }
    }
}

const NAMES: &[&str] = &["diameter", "height_ratio", "rim_ratio", "base_ratio", "turn_ratio", "waist_ratio", "pedestal_ratio", "neck_ratio", "neck_height_ratio", "rim_angle", "wall", "floor", "profile", "stand", "handles", "part", "finger_room", "handle_thickness", "handle_shape"];

/// A bowl's deep class reaches up to this many times its rim's diameter (the engine's reading of
/// the guide's "about equal to the diameter", MPRG p. 58); taller, it is a beaker.
const DEEP_BOWL: f64 = 1.25;
/// A jar's medium class ("m equal to h", MPRG p. 35, no tolerance given) is taken within this
/// share of the greatest diameter (the engine's own).
const JAR_MEDIUM: f64 = 0.1;
/// A proportion class's comparisons carry this allowance, relative to the boundary: the layout's
/// rounding of a number an agent types as a round value (a rounded jug at a `height_ratio` of
/// exactly 2 is built 1.9999… times as tall as wide), so that a value the guide names as a
/// boundary falls in the class the guide names for it (the lead's decision on review 1 of stage
/// 5, finding 6).
const CLASS_ROUNDING: f64 = 1e-9;

/// `k` is at least `b`, to [`CLASS_ROUNDING`] (a class that starts at its boundary).
fn at_least(k: f64, b: f64) -> bool {
    k >= b * (1.0 - CLASS_ROUNDING)
}

/// `k` is over `b` past [`CLASS_ROUNDING`] (a class that starts past its boundary).
fn over(k: f64, b: f64) -> bool {
    k > b * (1.0 + CLASS_ROUNDING)
}

/// `k` is under `b` past [`CLASS_ROUNDING`] (a class that ends before its boundary).
fn under(k: f64, b: f64) -> bool {
    k < b * (1.0 - CLASS_ROUNDING)
}

/// The profiles each form takes.
fn takes(form: &str) -> &'static [Profile] {
    use Profile::*;
    match form {
        "tumbler" => &[Cylindrical, Flared],
        "beaker" => &[Cylindrical, Conical, Flared, Rounded, Barrel, Carinated, Waisted],
        "mug" => &[Cylindrical, Conical, Flared, Rounded, Barrel, Necked],
        "bowl" => &[Cylindrical, Flared, Rounded, Carinated, Hemispherical],
        "dish" => &[Cylindrical, Flared, Rounded, Carinated, Hemispherical],
        "jug" => &[Cylindrical, Conical, Rounded, Barrel, Carinated, Shouldered, Globular],
        "jar" => &[Rounded, Carinated, Shouldered, Globular],
        _ => &[Flared, Rounded, Carinated, Necked],
    }
}

fn vessel(a: &Args, form: &'static str) -> Result<Vessel, Refusal> {
    let nums = nums_of(a, NAMES);
    let d = a.f("diameter");
    let m = 0.5 * d;
    let p = profile_of(a, takes(form), form, &nums)?;
    let rb = ends(a, p, m, open_form(form));
    // An open form's height is a share of its rim's diameter: its class by construction (MPRG
    // 5.1, 5.3: a bowl at least a third, a dish from a seventh to a third).
    let h = a.f("height_ratio") * if open_form(form) { 2.0 * rb.0 } else { d };
    let hp = if a.has("pedestal_ratio") { a.f("pedestal_ratio") * h } else { 0.0 };
    let t = a.f("wall");
    let ring = a.has("stand") && a.f("stand") == 2.0;
    let y0 = if ring { t } else { hp };
    let mut wall = wall_of(a, p, rb, h, y0, necked_form(form) || p == Profile::Necked);
    // An open form's rounded wall with its rim the greatest is one arc, widest at the rim.
    if open_form(form) && p == Profile::Rounded && wall.r == wall.m {
        wall.ym = wall.h;
    }
    // A neck's rim is where its arc ends.
    if wall.neck.is_some() {
        let o = outer(&wall, &nums)?;
        wall.r = o[o.len() - 1].end()[0];
    }
    let (r, b) = (wall.r, wall.b);
    // The guide's classes (MPRG section 3).
    match form {
        "tumbler" | "beaker" if h <= 2.0 * m => {
            return Err(refuse("lower_than_wide", &format!("a {form} is taller than its greatest diameter (MPRG 6.1); lower, by the guide it is a bowl or a jar: a height_ratio over 1"), &nums));
        }
        // (A mug's and a cup's heights cannot meet: a mug's height_ratio is over 1, a cup's at
        // most 1; a bowl's and a dish's bands are their height_ratio's ranges.)
        "mug" if h <= 2.0 * m => return Err(refuse("lower_than_wide", "a mug is taller than every diameter (MPRG 6.3); lower, with its rim wider than its height, by the guide it is a cup (`cup`): a height_ratio over 1", &nums)),
        "cup" if 2.0 * r <= h => return Err(refuse("taller_than_its_rim", "a cup's rim is wider than its height (MPRG 6.2): a height_ratio under the rim_ratio", &nums)),
        "cup" if r <= b => return Err(refuse("base_past_the_rim", "a cup's rim is wider than its base (MPRG 6.2): a base_ratio under the rim_ratio", &nums)),
        // A straight-sided bowl or dish is "roughly cylindrical": its rim is its base, the one
        // the rule r > b leaves out.
        "bowl" | "dish" if r <= b && p != Profile::Cylindrical => return Err(refuse("base_past_the_rim", &format!("a {form}'s rim is wider than its base (MPRG 5.1, 5.3): a base_ratio under 1"), &nums)),
        "jug" if 2.0 * r >= h => return Err(refuse("mouth_wider_than_tall", "a jug is taller than its mouth is wide (MPRG 3.1): a larger height_ratio, or a smaller neck_ratio or rim_angle", &nums)),
        "jar" if r >= m => return Err(refuse("is_a_bowl", "a jar's mouth is narrower than its girth (MPRG 4.1); as wide, by the guide it is open, a bowl: use `bowl`, or a smaller neck_ratio or rim_angle", &nums)),
        "jar" if b >= m => return Err(refuse("base_as_wide_as_the_girth", "a jar's base is narrower than its girth (MPRG 4.1): a base_ratio under 1", &nums)),
        _ => {}
    }
    // A round base runs into the wall on one curve, so its floor is at least the wall (by
    // construction: a thinner floor given is the wall's).
    if p.round_base() {
        wall.floor = wall.floor.max(t);
    }
    let mut under = vec![(El::Line(O, [b, 0.0]), if hp > 0.0 { "pedestal_under" } else { "base" })];
    if ring {
        // A foot-ring one wall wide and one wall high under the base's edge (the engine's own
        // size; MPRG 11.1: "band of clay around the edge or underside").
        if b <= t {
            return Err(refuse("foot_ring_past_the_axis", "a foot-ring one wall wide leaves no hollow under the base: a larger base_ratio or a thinner wall", &nums));
        }
        under = vec![(El::Line([0.0, t], [b - t, t]), "base"), (El::Line([b - t, t], [b - t, 0.0]), "foot_ring"), (El::Line([b - t, 0.0], [b, 0.0]), "foot_ring"), (El::Line([b, 0.0], [b, t]), "foot_ring")];
    } else if hp > 0.0 {
        let pn = PEDESTAL_NECK * b;
        under.push((El::Line([b, 0.0], [pn, hp]), "pedestal"));
        under.push((El::Line([pn, hp], [b, hp]), "pedestal_top"));
    }
    let handles = if a.has("handles") { a.f("handles") as usize } else { usize::from(form == "jug") };
    let part = if a.has("part") { a.f("part") as usize } else { 0 };
    if part > handles {
        let mut n = nums.clone();
        n.push(("handles", handles as f64));
        return Err(refuse("no_such_part", &format!("part {part} is a handle, and this {form} has {handles}: part 0 is the body, 1 to {handles} its handles (or more handles)"), &n));
    }
    let grip = if a.has("finger_room") { (a.f("finger_room"), a.f("handle_thickness"), a.f("handle_shape") == 1.0) } else { (0.0, 0.0, false) };
    Ok(Vessel { wall, under, nums, handles, part, grip })
}

/// The numbers a vessel's build does not read at these arguments, each with the choice that makes
/// it so (review 1 of stage 5, finding 5: a number given and not used is said). From the code
/// above, by profile and part: an end a profile makes the greatest reads no ratio ([`ends`]); a
/// neck sets the rim ([`outer`]); a wall with no turn reads no `turn_ratio` ([`lower`]) unless
/// the handle's foot stands at the girth ([`ends_of`]); a waist only on a waisted wall; the
/// handle's numbers only on a handle, the floor only on the body. The choices themselves
/// (`profile`, `part`, `handles`) are never listed. Where a number's use turns on its value (a
/// waisted wall's wider end; a round base's floor, never under the wall) it is listed at the
/// values where it is not read, with that condition in its reason. `tests_mend` holds the list against the build: moved alone, a listed number changes nothing
/// and an unlisted one changes the shape.
fn vessel_unused(a: &Args, form: &'static str) -> Vec<(&'static str, String)> {
    use Profile::*;
    let Some(p) = takes(form).iter().copied().find(|p| p.number() == a.f("profile") as usize) else { return Vec::new() };
    let open = open_form(form);
    let necked = (necked_form(form) || p == Necked) && p.takes_neck() && a.has("neck_ratio");
    let part = if a.has("part") { a.f("part") as usize } else { 0 };
    let handles = if a.has("handles") { a.f("handles") as usize } else { usize::from(form == "jug") };
    let profile = format!("profile {} ({})", p.number(), p.name());
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut not = |n: &'static str, why: String| {
        if a.has(n) {
            out.push((n, why));
        }
    };
    if matches!(p, Cylindrical | Flared | Hemispherical) {
        not("rim_ratio", format!("{profile} makes the rim the greatest diameter"));
    } else if necked {
        not("rim_ratio", "the neck sets the rim (neck_ratio, neck_height_ratio, rim_angle)".to_string());
    }
    if p == Cylindrical || (p == Conical && !open) {
        not("base_ratio", format!("{profile} makes the base the greatest diameter"));
    }
    if p == Waisted && a.has("rim_ratio") && a.has("base_ratio") {
        // (As [`ends`] compares them: the wider end is the greatest.)
        let m = 0.5 * a.f("diameter");
        if a.f("rim_ratio") * m >= a.f("base_ratio") * m {
            not("rim_ratio", format!("{profile} with its rim_ratio at least its base_ratio makes the rim the greatest diameter"));
        } else {
            not("base_ratio", format!("{profile} with its base_ratio over its rim_ratio makes the base the greatest diameter"));
        }
    }
    if p.round_base() && part == 0 && a.has("floor") && a.f("floor") < a.f("wall") {
        not("floor", format!("{profile} has a round base, whose floor is at least the wall: a thinner floor is the wall's"));
    }
    let straight = matches!(p, Conical | Flared | Hemispherical | Barrel) || (p == Cylindrical && !necked);
    let one_arc = open && p == Rounded && a.has("rim_ratio") && a.f("rim_ratio") == 1.0;
    let handle_at_girth = part > 0 && necked && p != Necked;
    if handle_at_girth && matches!(p, Rounded | Globular) {
        // (Its lower arc, from the girth down to the base, meets the upper one upright at the
        // girth: the handle, from the neck down to the girth, never reaches it.)
        not("base_ratio", format!("part {part} is a handle from the neck to the girth, and {profile} reads its base only below the girth"));
    }
    if (straight || one_arc) && !handle_at_girth {
        let why = if one_arc { format!("{profile} with its rim the greatest is one arc, widest at the rim") } else { format!("{profile} has no turn") };
        not("turn_ratio", why);
    }
    if p != Waisted {
        not("waist_ratio", format!("{profile} has no waist (profile 7)"));
    }
    if !necked {
        let why = format!("{profile} has no neck");
        not("neck_ratio", why.clone());
        not("neck_height_ratio", why.clone());
        not("rim_angle", why);
    }
    if part == 0 || handles == 0 {
        let why = if handles == 0 { "no handles (handles 0)".to_string() } else { "part 0 is the body; the handle's numbers shape its handles (part 1 or 2)".to_string() };
        not("finger_room", why.clone());
        not("handle_thickness", why.clone());
        not("handle_shape", why);
    }
    if part > 0 {
        not("floor", format!("part {part} is a handle; the floor is the body's (part 0)"));
    }
    out
}

/// A pedestal's column narrows to this share of the base's radius under the body (the engine's
/// own; the guide: "a constricted column below the body", p. 175).
const PEDESTAL_NECK: f64 = 0.55;

/// Where a vessel's handles meet its wall: a drinking vessel's just under the rim and over the
/// base; a jug's or a jar's "from the rim or neck to the shoulder" (MPRG 3.1): its top at the
/// middle of the neck's rise, its foot at the girth (the engine's reading). Where the wall meets
/// its girth upright, the exact outward normal `[1.0, 0.0]` is given directly so the lower arc's
/// rounding (from `base_ratio`) never reaches the handle.
fn ends_of(v: &Vessel, bd: &Body) -> HandleEnds {
    match v.wall.neck {
        Some(k) if v.wall.p.takes_neck() && v.wall.p != Profile::Necked => HandleEnds {
            top: 0.5 * (k.yn + v.wall.h),
            foot: v.wall.ym,
            foot_normal: v.wall.p.upright_at_girth().then_some([1.0, 0.0]),
        },
        _ => {
            let (top, foot) = cup_ends(bd, v.wall.y0, v.grip.1);
            HandleEnds { top, foot, foot_normal: None }
        }
    }
}

fn handles_of(v: &Vessel, bd: &Body) -> Result<Vec<Handle>, Refusal> {
    (1..=v.handles).map(|_| handle(bd, ends_of(v, bd), v.wall.t, v.grip.0, v.grip.1, v.grip.2, &v.nums)).collect()
}

fn vessel_geom(a: &Args, form: &'static str) -> Result<Geom, Refusal> {
    let v = vessel(a, form)?;
    let bd = body(&v.wall, v.under.clone(), &v.nums)?;
    let hs = handles_of(&v, &bd)?;
    match hs.into_iter().nth(v.part.wrapping_sub(1)) {
        Some(h) if v.part > 0 => {
            let Geom::Solid(body) = turned_els(&bd.els)? else { unreachable!("a turned body is a solid") };
            Ok(handle_geom(h, if v.part == 2 { -1.0 } else { 1.0 }, Some(body)))
        }
        _ => turned_els(&bd.els),
    }
}

fn vessel_anchors(a: &Args, form: &'static str) -> Vec<Anchor> {
    let Ok(v) = vessel(a, form) else { return Vec::new() };
    let Ok(bd) = body(&v.wall, v.under.clone(), &v.nums) else { return Vec::new() };
    let mut out = Vec::new();
    let handles: Vec<Handle> = handles_of(&v, &bd).unwrap_or_default();
    if v.part == 0 {
        // The middle of the underside (a foot-ring's recess, over y = 0).
        out.push(out3("base", [0.0, start(bd.els[0].0)[1], 0.0], [0.0, -1.0, 0.0], On::Boundary));
        out.push(at3("top", [0.0, bd.h, 0.0], On::Free));
        out.push(out3("rim", [0.5 * (bd.r + bd.rim_in[0]), 0.5 * (bd.h + bd.rim_in[1]), 0.0], [0.0, 1.0, 0.0], On::Boundary));
        out.push(out3("inside_floor", [0.0, bd.yf, 0.0], [0.0, 1.0, 0.0], On::Boundary));
        let ym = v.wall.ym;
        if let Some(x) = x_at(&bd.outer, ym) {
            if let Some(n) = v.wall.p.upright_at_girth().then_some([1.0, 0.0]).or_else(|| normal_at(&bd.outer, ym)) {
                out.push(out3("side", [x, ym, 0.0], [n[0], n[1], 0.0], On::Boundary));
            }
        }
        // The neck's narrowest point, where its rim leaves it.
        if v.wall.neck.is_some() && v.wall.p.takes_neck() {
            let s = start(bd.outer[bd.outer.len() - 1]);
            out.push(out3("neck", [s[0], s[1], 0.0], [1.0, 0.0, 0.0], On::Boundary));
        }
    }
    for (i, h) in handles.iter().enumerate() {
        let s = if i == 1 { -1.0 } else { 1.0 };
        let on = if v.part == 0 { On::Boundary } else { On::Inside };
        if v.part == 0 || v.part == i + 1 {
            let nm = |w: &str| if v.handles == 1 { format!("handle_{w}") } else { format!("handle_{}_{w}", i + 1) };
            out.push(at3(&nm("top"), [s * h.top[0], h.top[1], 0.0], on));
            out.push(at3(&nm("foot"), [s * h.foot[0], h.foot[1], 0.0], on));
            if v.part > 0 {
                out.push(at3("grip", [s * h.grip[0], h.grip[1], 0.0], On::Inside));
            }
        }
    }
    out
}

/// The proportion class of a vessel **as it is built**, by the guide's sheets (MPRG section 3): a
/// jug slender (at least twice as tall as its greatest diameter), medium or squat (lower than it;
/// the guide puts a height equal to it in neither, the engine in medium); a jar narrow, medium
/// (within a tenth, the engine's own) or wide; a bowl shallow (under two thirds of its rim's
/// diameter tall), medium or deep (at least its rim's diameter: the guide's depth sheet as the
/// research reads it, its printed wording being garbled). A jug's and a jar's class is read from
/// the profile laid out (its height over its greatest breadth), not from the numbers given: a
/// globular profile's round base swells past the `diameter` given (a jug at a height_ratio of 2
/// is built 1.82 times as tall as wide, a medium one), and a shouldered one's round at the girth
/// falls short of it. A bowl's rule is on its rim, which the numbers give. `None` for every
/// other form, and for numbers the form refuses.
pub fn proportion(s: &crate::Spec) -> Option<&'static str> {
    let a = &s.args;
    let form = s.form.name;
    if !matches!(form, "jug" | "jar" | "bowl") {
        return None;
    }
    let v = vessel(a, form).ok()?;
    let k = if form == "bowl" {
        // (Not read: the bowl's rule is on its rim, below.)
        0.0
    } else {
        let bd = body(&v.wall, v.under.clone(), &v.nums).ok()?;
        bd.h / (2.0 * widest(&bd.outer))
    };
    Some(match form {
        "jug" if at_least(k, 2.0) => "slender",
        "jug" if at_least(k, 1.0) => "medium",
        "jug" => "squat",
        "jar" if over(k, 1.0 + JAR_MEDIUM) => "narrow",
        "jar" if under(k, 1.0 - JAR_MEDIUM) => "wide",
        "jar" => "medium",
        _ => {
            let q = v.wall.h / (2.0 * v.wall.r);
            if under(q, 2.0 / 3.0) {
                "shallow"
            } else if under(q, 1.0) {
                "medium"
            } else {
                "deep"
            }
        }
    })
}

// ---------------------------------------------------------------- the goblet

/// A goblet's foot is this share of its diameter thick (the engine's own; the ISO glass's is
/// not given).
const FOOT_THICK: f64 = 0.05;
/// The bowl's floor inside stands this many walls over the stem's top (the engine's own: a
/// glass's bowl is thickest where it meets the stem).
const BOWL_FLOOR: f64 = 2.0;

const GOBLET_NAMES: &[&str] = &["diameter", "bowl_ratio", "rim_ratio", "turn_ratio", "stem_ratio", "stem_diameter_ratio", "foot_ratio", "wall"];

/// A goblet (R8-D3: the ISO tasting glass and five measured tulip bowls): a rounded bowl on a
/// straight stem and a flat round foot.
fn goblet_body(a: &Args) -> Result<(Body, f64), Refusal> {
    let nums = nums_of(a, GOBLET_NAMES);
    let d = a.f("diameter");
    let m = 0.5 * d;
    let hb = a.f("bowl_ratio") * d;
    let share = a.f("stem_ratio");
    let total = hb / (1.0 - share);
    let y0 = total - hb;
    let (s, rf) = (0.5 * a.f("stem_diameter_ratio") * d, 0.5 * a.f("foot_ratio") * d);
    let tf = FOOT_THICK * 2.0 * rf;
    if s >= rf {
        return Err(refuse("stem_wider_than_cup_or_foot", "the stem must be narrower than the foot: a smaller stem_diameter_ratio or a larger foot_ratio", &nums));
    }
    if tf >= y0 {
        return Err(refuse("foot_past_the_stem", &format!("the foot ({FOOT_THICK} of its diameter thick, the engine's own) leaves no stem: a larger stem_ratio or a smaller foot_ratio"), &nums));
    }
    let wall = Wall { p: Profile::Rounded, r: a.f("rim_ratio") * m, m, ym: y0 + a.f("turn_ratio") * hb, b: s, y0, h: total, w: 0.0, t: a.f("wall"), floor: BOWL_FLOOR * a.f("wall"), neck: None };
    let under = vec![(El::Line(O, [rf, 0.0]), "foot_under"), (El::Line([rf, 0.0], [rf, tf]), "foot_edge"), (El::Line([rf, tf], [s, tf]), "foot_top"), (El::Line([s, tf], [s, y0]), "stem")];
    Ok((body(&wall, under, &nums)?, rf))
}

fn goblet_geom(a: &Args) -> Result<Geom, Refusal> {
    turned_els(&goblet_body(a)?.0.els)
}

fn goblet_anchors(a: &Args) -> Vec<Anchor> {
    let Ok((bd, rf)) = goblet_body(a) else { return Vec::new() };
    vec![
        out3("base", [0.0; 3], [0.0, -1.0, 0.0], On::Boundary),
        out3("rim", [0.5 * (bd.r + bd.rim_in[0]), 0.5 * (bd.h + bd.rim_in[1]), 0.0], [0.0, 1.0, 0.0], On::Boundary),
        out3("bowl_bottom", [0.0, bd.yf, 0.0], [0.0, 1.0, 0.0], On::Boundary),
        at3("mouth", [0.0, bd.h, 0.0], On::Free),
        at3("foot_edge", [rf, 0.0, 0.0], On::Vertex),
    ]
}

// ---------------------------------------------------------------- the tables

const PROFILE_ABOUT: &str = "the wall's outline (MPRG 1998, section 4): 1 cylindrical (upright: rim and base the greatest), 2 conical (narrowing straight from the base, the greatest, to the rim), 3 flared (widening straight from the base to the rim, the greatest), 4 rounded (two arcs, upright at the greatest diameter), 5 barrel-shaped (one arc from base to rim, widest between; rim and base about equal), 6 carinated (two straight sides meeting at the greatest diameter in a sharp angle), 7 waisted (curving in from the base to a waist and out to the rim), 8 shouldered (a straight shoulder, a marked angle at the neck), 9 necked (rounded, under a neck), 10 globular (a round base, no basal angle), 11 hemispherical (one curve from a round base to the rim); each form takes the ones its about names";
/// The closed forms' profiles, said shortly (an answer's ceiling): the jug takes 1, 2, 4, 5, 6, 8
/// and 10, the jar 4, 6, 8 and 10.
const CLOSED_ABOUT: &str = "the wall's outline (MPRG section 4), under a neck: 1 cylindrical, 2 conical, 4 rounded, 5 barrel-shaped, 6 carinated (biconical), 8 shouldered, 10 globular (a round base); each form takes the ones its about names";

/// A vessel's numbers: its height and its base as the form states them (each range what the
/// form's class allows), the rim's ratio from `$rim_lo`, and the profiles from `$plo` to `$phi`
/// (the least and the greatest the form takes; between them, the ones its about names).
macro_rules! vessel_params {
    ($d:expr, $height:expr, ($rim:expr, $rim_lo:expr), $base:expr, $wall:expr, $floor:expr, ($profile:expr, $plo:expr, $phi:expr)) => {
        [
            len("diameter", "the greatest outside diameter (the engine's own size: the guide gives none)", $d),
            $height,
            ratio("rim_ratio", "the rim's outside diameter over the greatest", $rim, $rim_lo, 1.0),
            $base,
            len("wall", "the wall's thickness, measured across the wall", $wall),
            len("floor", "the floor's thickness", $floor),
            count("profile", PROFILE_ABOUT, $profile, $plo, $phi),
        ]
    };
}
/// The height over the greatest diameter, from `lo` (a rule of the form's class, said in `about`).
const fn height(about: &'static str, default: f64, lo: f64, hi: f64) -> Param {
    ratio("height_ratio", about, default, lo, hi)
}
/// Taller than the greatest diameter: a tumbler, a beaker, a mug (MPRG 6.1, 6.3).
const TALL: &str = "the height over the greatest diameter (over 1)";
const fn base(default: f64) -> Param {
    ratio("base_ratio", "the base's outside diameter over the greatest", default, 0.05, 1.0)
}

const TURN: Param = ratio("turn_ratio", "where the wall turns, a share of the wall's height above its foot: the greatest diameter's height (rounded, carinated) or the waist's (waisted)", 0.5, 0.02, 0.98);
const WAIST: Param = ratio("waist_ratio", "the waist's outside diameter over the greatest (waisted only)", 0.7, 0.05, 1.0);
const HANDLES: [Param; 5] = [
    count("handles", "how many loop handles (two stand opposed)", 1.0, 1.0, 2.0),
    count("part", "which part to build: 0 the body, 1 or 2 a handle (a closed part of its own in the body's frame, its ends sunk into the wall: build each and set them together unmoved)", 0.0, 0.0, 2.0),
    len("finger_room", "the clear gap from the handle to the wall (m): a measured finger (research A9)", ROOM_MUG),
    len("handle_thickness", "the handle's thickness (a strap's width is 2.5 times it)", 0.007),
    count("handle_shape", "the handle's section: 1 a strap (an oval, wider than thick), 2 a rod (round)", 1.0, 1.0, 2.0),
];

const fn cat<const A: usize, const B: usize, const C: usize>(a: [Param; A], b: [Param; B]) -> [Param; C] {
    let mut out = [a[0]; C];
    let mut i = 0;
    while i < A {
        out[i] = a[i];
        i += 1;
    }
    while i < C {
        out[i] = b[i - A];
        i += 1;
    }
    out
}

/// The tumbler (R8-D3: the Met's eight, median height over diameter 1.21): cylindrical or a
/// little flared. Its base's share and its sizes are the engine's own.
/// It takes no `rim_ratio`: both its profiles make the rim the greatest (review 1 of stage 5,
/// finding 5: a number that can never change a word's shape is not one of its numbers).
const P_TUMBLER: [Param; 6] = without_rim(vessel_params!(0.075, height(TALL, 1.21, 1.0, 10.0), (1.0, 0.05), base(0.8), 0.003, 0.006, (3.0, 1.0, 3.0)));

/// A vessel's numbers less its `rim_ratio` (the third).
const fn without_rim(a: [Param; 7]) -> [Param; 6] {
    [a[0], a[1], a[3], a[4], a[5], a[6]]
}
/// The beaker (R8-D3: the Met's 63, median 1.27): any of the seven profiles, on a pedestal if
/// asked. Its base's share and its sizes are the engine's own.
const P_BEAKER: [Param; 10] = cat::<7, 3, 10>(vessel_params!(0.08, height(TALL, 1.27, 1.0, 10.0), (1.0, 0.05), base(0.75), 0.003, 0.005, (3.0, 1.0, 7.0)), [TURN, WAIST, ratio("pedestal_ratio", "a pedestal's height (a solid column narrowing up to the body), a share of the whole height; 0 none", 0.0, 0.0, 0.6)]);
/// A neck's numbers (the engine's own: the guide gives no neck's proportions, research 8).
/// Each range is where the form builds with its other numbers at their defaults.
const fn neck(n: (f64, f64, f64), nh: (f64, f64, f64), angle: f64) -> [Param; 3] {
    [
        ratio("neck_ratio", "the neck's least diameter over the greatest", n.0, n.1, n.2),
        ratio("neck_height_ratio", "the neck's height, narrowest point to rim, a share of the height", nh.0, nh.1, nh.2),
        deg("rim_angle", "the rim's angle from upright: over 0 everted, under 0 inturned (MPRG 11.7)", angle, -60.0, 60.0),
    ]
}
const STAND: Param = count("stand", "1 a flat base, 2 a foot-ring (MPRG 11.1)", 1.0, 1.0, 2.0);
const THICK: Param = len("handle_thickness", "the handle's thickness (a strap's width is 2.5 times it)", 0.007);
const SHAPE: Param = HANDLES[4];

/// The mug (R8-D3: the Met's nine, median 1.25), cylindrical at its defaults, one loop handle;
/// necked by profile 9 (its neck's numbers the engine's own).
const P_MUG: [Param; 16] = cat::<11, 5, 16>(cat::<8, 3, 11>(cat::<7, 1, 8>(vessel_params!(0.08, height(TALL, 1.25, 1.0, 10.0), (1.0, 0.05), base(1.0), 0.004, 0.006, (1.0, 1.0, 9.0)), [TURN]), neck((0.8, 0.05, 0.98), (0.3, 0.02, 0.6), 10.0)), HANDLES);
/// The cup: the guide has its rule (rim over base and height) and the research no measure (the
/// Met's search found none): flared, its height 0.6 of its rim, the engine's own.
const P_CUP: [Param; 16] = cat::<11, 5, 16>(cat::<8, 3, 11>(cat::<7, 1, 8>(vessel_params!(0.1, height(CUP_HEIGHT, 0.6, 0.41, 1.0), (1.0, 0.6), base(0.5), 0.003, 0.005, (3.0, 3.0, 9.0)), [TURN]), neck((0.85, 0.05, 0.98), (0.3, 0.02, 0.6), 15.0)), [HANDLES[0], HANDLES[1], len("finger_room", "the clear gap from the handle to the wall (m): a measured finger (research A9)", ROOM_CUP), len("handle_thickness", "the handle's thickness (a strap's width is 2.5 times it)", 0.006), HANDLES[4]]);

/// A cup's height: under its rim's diameter (MPRG 6.2), so over the greatest at most 1 and under
/// the rim_ratio; the rim_ratio's range is what that allows at the height's default.
const CUP_HEIGHT: &str = "the height over the greatest diameter, under the rim_ratio (MPRG 6.2)";
/// The open forms' numbers: the greatest diameter is the rim's unless a profile turns it in; the
/// height and the base are shares of the rim's diameter, the height's range the form's band.
macro_rules! open_params {
    ($d:expr, $height:expr, $base:expr, $wall:expr, $profile:expr) => {
        cat::<7, 2, 9>(vessel_params!($d, $height, (1.0, 0.05), ratio("base_ratio", "the base's outside diameter over the rim's (not read for a cylindrical wall)", $base, 0.05, 1.0), $wall, $wall, ($profile, 1.0, 11.0)), [TURN, STAND])
    };
}
/// The bowl (MPRG 5.1): its height at least a third of its rim's diameter (half here, the middle
/// of the guide's shallow band, its first), its base 0.4 of its rim, hemispherical; its size the
/// engine's own.
const P_BOWL: [Param; 9] = {
    let mut p = open_params!(0.16, height("the height over the rim's diameter: from a third (MPRG 5.1; lower, a dish) to 1.25 (the engine's reading of the deep bowl; taller, a beaker)", 0.5, 1.0 / 3.0, DEEP_BOWL), 0.4, 0.005, 11.0);
    // (A tall hemispherical wall swells past its rim: the probe of 2026-12-11 read its greatest
    // breadth 1.034 of its rim at a height_ratio of 1 and 1.127 at 1.25, the rim the greatest
    // at 0.75 and under.)
    p[0] = len("diameter", "the greatest outside diameter as laid out, the rim's unless a profile turns it in (a tall hemispherical wall swells past it: 3.4% at a height_ratio of 1; the engine's own size)", p[0].default);
    p
};
/// The dish (MPRG 5.3): its height between a seventh and a third of its rim's diameter (0.24, the
/// band's middle), its base 0.6 of its rim, flared; its size the engine's own.
const P_DISH: [Param; 9] = open_params!(0.24, height("the height over the rim's diameter: from a seventh to a third (MPRG 5.3; taller, a bowl)", 0.24, 1.0 / 7.0, 1.0 / 3.0), 0.6, 0.006, 3.0);

/// A closed form's numbers: no rim_ratio (the neck's rim sets the mouth).
macro_rules! closed_params {
    ($d:expr, ($hr:expr, $hlo:expr, $hhi:expr), $base:expr, $wall:expr, $floor:expr, ($profile:expr, $plo:expr, $phi:expr), ($turn:expr, $tlo:expr, $thi:expr)) => {
        [
            len("diameter", "the girth's outside diameter as the profile is laid out (a globular base swells past it, a shouldered round falls short: the class reads the built; the engine's own size)", $d),
            ratio("height_ratio", "the height over the greatest diameter", $hr, $hlo, $hhi),
            ratio("base_ratio", "the base's outside diameter over the greatest", $base, 0.05, 1.0),
            len("wall", "the wall's thickness, measured across the wall", $wall),
            len("floor", "the floor's thickness", $floor),
            count("profile", CLOSED_ABOUT, $profile, $plo, $phi),
            ratio("turn_ratio", "where the girth is, a share of the height from the wall's foot up to the neck", $turn, $tlo, $thi),
        ]
    };
}
/// The jug (MPRG 3.1): a neck and one handle; 1.5 times as tall as wide, the middle of the
/// guide's medium band (one to two); rounded, its girth under the middle; its neck, its base and
/// its size the engine's own.
const P_JUG: [Param; 15] = cat::<11, 4, 15>(
    cat::<10, 1, 11>(cat::<7, 3, 10>(closed_params!(0.14, (1.5, 0.57, 10.0), 0.7, 0.005, 0.006, (4.0, 1.0, 10.0), (0.45, 0.13, 0.78)), neck((0.5, 0.28, 0.97), (0.2, 0.042, 0.6), 20.0)), [STAND]),
    [count("part", "which part to build: 0 the body, 1 the handle (a closed part of its own in the body's frame, its ends sunk into the wall: build both and set them together unmoved)", 0.0, 0.0, 1.0), HANDLES[2], len("handle_thickness", "the handle's thickness (a strap's width is 2.5 times it)", 0.008), SHAPE],
);
/// The jar (MPRG 4.1): a wide mouth, a short neck, a base under its girth; as tall as wide (the
/// guide's medium); no handle unless asked; its neck, its base and its size the engine's own.
const P_JAR: [Param; 16] = cat::<11, 5, 16>(
    cat::<10, 1, 11>(cat::<7, 3, 10>(closed_params!(0.2, (1.0, 0.4, 5.8), 0.6, 0.006, 0.008, (4.0, 4.0, 10.0), (0.55, 0.22, 0.86)), neck((0.75, 0.18, 0.95), (0.08, 0.02, 0.46), 30.0)), [STAND]),
    [count("handles", "loop handles, neck to shoulder (MPRG 4.2)", 0.0, 0.0, 2.0), HANDLES[1], HANDLES[2], THICK, SHAPE],
);
const P_GOBLET: &[Param] = &[
    len("diameter", "the bowl's greatest outside diameter (65 mm: the ISO tasting glass)", 0.065),
    ratio("bowl_ratio", "the bowl's height over its greatest diameter: 1.48 the measured tulip bowls' median (the ISO glass nominal 1.54)", 1.48, 0.3, 4.0),
    ratio("rim_ratio", "the rim's outside diameter over the bowl's greatest: 0.71 the ISO glass's", 0.71, 0.2, 1.0),
    ratio("turn_ratio", "where the bowl is widest, a share of its height (the engine's own: an elongated egg)", 0.35, 0.05, 0.95),
    ratio("stem_ratio", "the stem and the foot's height, a share of the whole height: 0.35 the ISO glass's", 0.35, 0.05, 0.8),
    ratio("stem_diameter_ratio", "the stem's diameter over the bowl's greatest: 0.14 (the ISO glass's 9 mm, WEAK in the research)", 0.14, 0.02, 0.9),
    ratio("foot_ratio", "the foot's diameter over the bowl's greatest: 1 the ISO glass's", 1.0, 0.2, 3.0),
    len("wall", "the bowl's wall, measured across it (the engine's own: 2.5 mm, which a build at the least detail keeps apart)", 0.0025),
];

fn tumbler_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "tumbler")
}
fn tumbler_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "tumbler")
}
fn tumbler_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "tumbler")
}
fn beaker_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "beaker")
}
fn beaker_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "beaker")
}
fn beaker_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "beaker")
}
fn mug_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "mug")
}
fn mug_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "mug")
}
fn mug_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "mug")
}
fn cup_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "cup")
}
fn cup_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "cup")
}
fn cup_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "cup")
}
fn bowl_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "bowl")
}
fn bowl_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "bowl")
}
fn bowl_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "bowl")
}
fn dish_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "dish")
}
fn dish_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "dish")
}
fn dish_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "dish")
}
fn jug_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "jug")
}
fn jug_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "jug")
}
fn jug_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "jug")
}
fn jar_geom(a: &Args) -> Result<Geom, Refusal> {
    vessel_geom(a, "jar")
}
fn jar_anchors(a: &Args) -> Vec<Anchor> {
    vessel_anchors(a, "jar")
}
fn jar_unused(a: &Args) -> Vec<(&'static str, String)> {
    vessel_unused(a, "jar")
}

const STANDS: &str = "the middle of its base, on y = 0";

pub(crate) const FORMS: &[Form] = &[
    solid!("tumbler", Vessel, "a tumbler: a drinking vessel with no handle, taller than wide (the Met's median 1.21), cylindrical or a little flared, a flat floor; hollow, its wall one thickness", STANDS, &P_TUMBLER, curved: true, kin: &[], tumbler_geom, super::none, tumbler_anchors, unused: tumbler_unused),
    solid!("beaker", Vessel, "a beaker: a drinking vessel with no handle, taller than its greatest diameter (MPRG 6.1; the Met's median 1.27); any of the guide's seven profiles, waisted by profile, on a pedestal by pedestal_ratio; hollow, its wall one thickness", STANDS, &P_BEAKER, curved: true, kin: &[], beaker_geom, super::none, beaker_anchors, unused: beaker_unused),
    solid!("mug", Vessel, "a mug: taller than its rim, base and greatest diameter (MPRG 6.3; the Met's median 1.25), one or two loop handles, the top just below the rim; the body and each handle are parts of their own (part)", STANDS, &P_MUG, curved: true, kin: &[], mug_geom, super::none, mug_anchors, unused: mug_unused),
    solid!("cup", Vessel, "a cup: its rim wider than its base and its height (MPRG 6.2), flared, rounded or carinated, one or two loop handles; the body and each handle are parts of their own (part)", STANDS, &P_CUP, curved: true, kin: &["u_section"], cup_geom, super::none, cup_anchors, unused: cup_unused),
    solid!("goblet", Vessel, "a goblet: a rounded bowl (an elongated egg, its rim narrower than its girth) on a straight stem and a flat round foot, on the ISO tasting glass's numbers (R8-D3)", STANDS, P_GOBLET, curved: true, kin: &[], goblet_geom, super::none, goblet_anchors),
    solid!("bowl", Vessel, "a bowl: open, its rim wider than its base and its height at least a third of its rim's diameter (MPRG 5.1); straight-sided (1), flared, rounded, carinated or hemispherical (a round base); shallow, medium or deep by its numbers; on a flat or a foot-ring (stand)", STANDS, &P_BOWL, curved: true, kin: &[], bowl_geom, super::none, bowl_anchors, unused: bowl_unused),
    solid!("dish", Vessel, "a dish: open, its height between a seventh and a third of its rim's diameter, its rim wider than its base (MPRG 5.3); straight-sided (1), flared, rounded, carinated or hemispherical; on a flat or a foot-ring (stand)", STANDS, &P_DISH, curved: true, kin: &[], dish_geom, super::none, dish_anchors, unused: dish_unused),
    solid!("jug", Vessel, "a jug: closed, taller than its mouth is wide, with a neck (its rim everted, upright or inturned by rim_angle) and one loop handle from the neck to the shoulder, a part of its own (MPRG 3.1); slender, medium or squat by its numbers, never refused for its proportion; no lip or spout", STANDS, &P_JUG, curved: true, kin: &[], jug_geom, super::none, jug_anchors, unused: jug_unused),
    solid!("jar", Vessel, "a jar: closed, a wide mouth over a short neck with a marked constriction, its base narrower than its girth (MPRG 4.1); rounded, carinated (biconical), shouldered or globular; narrow, medium or wide by its numbers; no handle unless asked (handles)", STANDS, &P_JAR, curved: true, kin: &[], jar_geom, super::none, jar_anchors, unused: jar_unused),
    solid!("handle", Sweep, "a loop handle of its own: a strap or a rod along one arc between two points on a surface (the plane y = 0), its inside a finger's room clear of it, its ends sunk under it and closed flat (MPRG 11.4: a loop handle, fixed at both ends), for a lid, a drawer or a door", "the middle between its two ends, on the surface y = 0", P_HANDLE, curved: true, kin: &[], handle_form_geom, super::none, handle_form_anchors),
];

pub(crate) const ALIASES: &[Alias] = &[
    alias!("tankard", Solid, "mug", "a tall conical mug (MPRG p. 92: tankard is used for tall ones)", &[crate::table::Set::Fixed("profile", 2.0), crate::table::Set::Fixed("base_ratio", 1.0), crate::table::Set::Fixed("rim_ratio", 0.85), crate::table::Set::NotTaken("turn_ratio"), crate::table::Set::NotTaken("neck_ratio"), crate::table::Set::NotTaken("neck_height_ratio"), crate::table::Set::NotTaken("rim_angle")]),
    alias!("tyg", Solid, "mug", "a flared mug with two handles (MPRG p. 94)", &[crate::table::Set::Fixed("profile", 3.0), crate::table::Set::Fixed("rim_ratio", 1.0), crate::table::Set::Fixed("base_ratio", 0.75), crate::table::Set::Fixed("handles", 2.0), crate::table::Set::NotTaken("turn_ratio"), crate::table::Set::NotTaken("neck_ratio"), crate::table::Set::NotTaken("neck_height_ratio"), crate::table::Set::NotTaken("rim_angle")]),
    alias!("double_cup", Solid, "cup", "a cup with two handles (MPRG p. 84)", &[crate::table::Set::Fixed("handles", 2.0)]),
    alias!("bucket", Solid, "beaker", "a flared beaker", &[]),
    alias!("pail", Solid, "beaker", "a flared beaker", &[]),
    alias!("flowerpot", Solid, "beaker", "a flared beaker", &[]),
    alias!("chalice", Solid, "goblet", "a goblet", &[]),
    alias!("wine_glass", Solid, "goblet", "a goblet", &[]),
    alias!("pitcher", Solid, "jug", "a jug (MPRG 3.1: the spouted and tripod pitchers are jugs)", &[]),
    alias!("lighthouse_jug", Solid, "jug", "a conical jug (MPRG p. 17)", &[crate::table::Set::Fixed("profile", 2.0), crate::table::Set::Fixed("base_ratio", 1.0)]),
    alias!("ginger_jar", Solid, "jar", "a globular jar with an inturned rim (MPRG p. 41)", &[crate::table::Set::Fixed("profile", 10.0), crate::table::Set::Fixed("rim_angle", -15.0)]),
    alias!("handled_jar", Solid, "jar", "a jar with two loop handles (MPRG 4.2)", &[crate::table::Set::Fixed("handles", 2.0)]),
    // The guide's plate (p. 78): a dish under a fifth of its rim's diameter tall with its upper
    // wall everted, a word it keeps for post-medieval vessels. Redirected to the dish at a sixth
    // (the middle of the plate's band within the dish's, from a seventh to a fifth), flared: a
    // wall turned out from its base is the everted wall the machinery builds. A flared wall's
    // rim is its greatest and it has no turn, so the plate takes no rim_ratio or turn_ratio (as
    // the tyg and the tankard take no turn, neck or rim angle, which their profiles never read).
    alias!("plate", Solid, "dish", "a flared dish a sixth of its rim's diameter tall (MPRG p. 78: under a fifth, its upper wall everted)", &[crate::table::Set::Fixed("height_ratio", 1.0 / 6.0), crate::table::Set::Fixed("profile", 3.0), crate::table::Set::NotTaken("rim_ratio"), crate::table::Set::NotTaken("turn_ratio")]),
];

/// Whether `x` is over 0 (and not NaN).
fn positive(x: f64) -> bool {
    x > 0.0
}
