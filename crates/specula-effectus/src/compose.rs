//! An entry and its arguments composed into everything one play of it needs (a Scintilla effect
//! with its light, a decal, a sound recipe, a suggested shake, a behaviour named), and what that
//! costs, measured from what was composed.

use crate::args::{hex, hex_of, Args, Value};
use crate::edit::{self, Notes};
use crate::table::{Found, Kind};
use specula_core::Json;
use specula_scintilla::check::{self, particle_px, Limits};
use specula_scintilla::{eval, DecalSpec, Effect, Params};

/// What an entry's own code is given: the arguments and each role's colour, resolved.
pub struct Ctx<'a> {
    pub args: &'a Args,
    /// `(role, #rrggbb)`, in the entry's order.
    pub roles: Vec<(&'static str, String)>,
}

impl Ctx<'_> {
    /// A role's colour as `#rrggbb`.
    pub fn role(&self, name: &str) -> &str {
        self.roles.iter().find(|r| r.0 == name).map_or("#ffffff", |r| r.1.as_str())
    }
}

/// What an entry's own code makes: the effect's JSON with its own arguments applied, at its
/// natural size (the common arguments are applied after), and its other parts.
pub struct Made {
    pub effect: Json,
    pub decal: Option<DecalSpec>,
    /// The decal's texture is an atlas of variants: the engine picks one per instance from its
    /// seed at play time ([`DecalVariants`]).
    pub decal_variants: Option<DecalVariants>,
    /// A sound recipe (JSON as `specula-audio` reads it), at size 1.
    pub sound: Option<Box<dyn Fn(f64) -> Json>>,
    pub shake: Option<f32>,
    pub notes: Notes,
}

impl Made {
    pub fn of(effect: Json) -> Made {
        Made { effect, decal: None, decal_variants: None, sound: None, shake: None, notes: Notes::default() }
    }
}

/// A decal whose texture (its `uv` rect) is an atlas of `cols × rows` variants, `mirror`
/// doubling them by flipping in x. **The variant is chosen at play time, from the instance's
/// seed** (a composition is keyed without the seed, so it cannot be chosen when composed): the
/// engine takes `h = hash(instance seed, "decal")` through `specula_core::hash` (never a
/// `HashMap`'s), the cell `h mod (cols × rows)` (in reading order: row by row from the rect's
/// top-left) and the mirror from the next bit of the same hash, the same in the world, a preview
/// and a capture ([`DecalVariants::pick`]). With none, a decal is drawn whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecalVariants {
    pub cols: u32,
    pub rows: u32,
    pub mirror: bool,
}

impl DecalVariants {
    /// The most cells an atlas has.
    pub const MAX_CELLS: u32 = 256;

    /// The cell (in reading order) and whether it is mirrored, for an instance's seed.
    pub fn pick(&self, seed: u32) -> (u32, bool) {
        let mut h = specula_core::hash::StableHasher::with_seed(0xDEC4);
        h.write_u32(seed);
        h.write_str("decal");
        let v = h.finish();
        let cells = (self.cols.max(1) * self.rows.max(1)).min(Self::MAX_CELLS);
        let cell = (v % u64::from(cells)) as u32;
        (cell, self.mirror && (v >> 32) & 1 == 1)
    }

    /// The uv rect `[u0, v0, u1, v1]` of the cell an instance's seed picks, inside `uv` (the
    /// decal's whole rect); a mirrored cell has its u0 and u1 swapped.
    pub fn uv(&self, uv: [f32; 4], seed: u32) -> [f32; 4] {
        let (cell, mirror) = self.pick(seed);
        let (cols, rows) = (self.cols.max(1), self.rows.max(1));
        let (cx, cy) = (cell % cols, cell / cols);
        let (w, h) = ((uv[2] - uv[0]) / cols as f32, (uv[3] - uv[1]) / rows as f32);
        let (u0, v0) = (uv[0] + w * cx as f32, uv[1] + h * cy as f32);
        let (u0, u1) = if mirror { (u0 + w, u0) } else { (u0, u0 + w) };
        [u0, v0, u1, v0 + h]
    }
}

/// An entry's sound, as composed.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundPart {
    /// A recipe generated from the arguments.
    Recipe(Json),
    /// A project's own recipe by name (a project effect file's `sound`).
    Named(String),
}

/// The sound of one play: what, and the gain it plays at (the `volume` argument).
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub part: SoundPart,
    pub gain_db: f32,
    pub looping: bool,
}

/// An Elementa behaviour, named with its numbers: **not run** (Elementa is stage 5 and 6). An
/// entry names one only when its caller asked for it (`spread`, `blast`).
#[derive(Clone, Debug, PartialEq)]
pub struct BehaviourStart {
    pub name: &'static str,
    pub args: Vec<(&'static str, f64)>,
}

/// Everything one play of an entry needs: data the engine already takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Composite {
    /// The word it was asked by and the entry it is.
    pub name: &'static str,
    pub entry: &'static str,
    pub kind: Kind,
    /// Particles and the light, validated by `Effect::parse` (photosensitivity included), except
    /// a saturated red the caller gave that flashes: drawn as given, said by [`RED_GIVEN`] and
    /// refused by the caller's check.
    pub effect: Effect,
    pub decal: Option<DecalSpec>,
    /// The decal is an atlas of variants, one picked per instance at play time.
    pub decal_variants: Option<DecalVariants>,
    pub sound: Option<Sound>,
    /// Metres of camera shake it would suggest: data only (the camera is the game's).
    pub shake: Option<f32>,
    pub behaviour: Option<BehaviourStart>,
    /// Mixed into the instance's seed (0: as the component's params say).
    pub seed: u32,
    /// Blood or gore was left out because the project has not chosen its gore setting: the
    /// answer says [`GORE_UNSET`].
    pub gore_unset: bool,
    /// When every part was gore and is left out (gore off or unset): the end it has with them
    /// (`Some(None)`: it plays until removed). It ends then whatever the setting, so two players
    /// with different settings, who share a world, see it end at the same tick.
    pub gore_end: Option<Option<f32>>,
    /// What was held at a limit, and what this stage does not do yet.
    pub notes: Vec<String>,
}

impl Composite {
    /// Seconds after the start when every part has ended (`None`: a loop that plays until
    /// removed): its particles and light, its sound and its decal.
    pub fn ends_after(&self) -> Option<f32> {
        if let Some(end) = self.gore_end {
            return end;
        }
        let mut end = self.effect.finished_after()?;
        if let Some(l) = &self.effect.light {
            end = end.max(l.duration.unwrap_or(0.0));
        }
        if let Some(s) = &self.sound {
            if s.looping {
                return None;
            }
            if let SoundPart::Recipe(r) = &s.part {
                end = end.max(r.get("duration").and_then(Json::as_f64).unwrap_or(0.0) as f32);
            }
        }
        if let Some(d) = &self.decal {
            end = end.max(d.life? + d.fade_in);
        }
        Some(end)
    }
}

/// Why an entry could not be composed (a fault of the entry, or a project file's effect).
#[derive(Clone, Debug, PartialEq)]
pub struct ComposeError {
    pub code: String,
    pub field: String,
    pub message: String,
}

impl std::fmt::Display for ComposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "'{}': {} ({})", self.field, self.message, self.code)
    }
}

/// A project's colours by name (`style.json`'s `palette`), and its optional `effects` section
/// naming which palette colour each family's role takes (`{"magic": {"core": "rune_glow"}}`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    pub colours: Vec<(String, [f32; 3])>,
    /// `(family, role, palette colour's name)`.
    pub roles: Vec<(String, String, String)>,
    /// The project's gore setting (`style.json`'s `effects.gore`).
    pub gore: Gore,
}

/// A project's choice of blood and gore (the owner, 2026-11-24: "up to a project owner"),
/// `style.json`'s `"effects": {"gore": "on" | "off" | "#rrggbb"}`. Unset in a new project: the
/// engine does not choose, draws the safe form (as `off`) and says so ([`GORE_UNSET`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Gore {
    #[default]
    Unset,
    On,
    Off,
    /// Blood that is not red: every colour of a gore part takes this one at its own brightness.
    Recoloured([f32; 3]),
}

/// What an answer says, in the engine's own fixed words, while a project's gore is unset and
/// what was asked for has blood or gore.
pub const GORE_UNSET: &str = "This project has not chosen its gore setting, so blood and gore are left out. Ask the project's owner: on, off or recoloured (a colour); then set it with the call in gore_set.";
/// The one call that sets it.
pub const GORE_SET_CALL: &str = r##"project_patch {"path": "assets/style.json", "ops": [{"set": "effects.gore", "value": "on"}]} (or "off", or a colour "#rrggbb")"##;

impl Gore {
    /// From `effects.gore`: `"on"`, `"off"` or a colour `"#rrggbb"` (`null` or absent: unset).
    pub fn parse(v: Option<&Json>) -> Result<Gore, String> {
        match v {
            None | Some(Json::Null) => Ok(Gore::Unset),
            Some(Json::Str(s)) if s == "on" => Ok(Gore::On),
            Some(Json::Str(s)) if s == "off" => Ok(Gore::Off),
            Some(Json::Str(s)) if crate::args::hex(s).is_some() => Ok(Gore::Recoloured(crate::args::hex(s).expect("checked"))),
            Some(_) => Err("effects.gore is \"on\", \"off\" or a colour \"#rrggbb\" (recoloured): the project owner's choice".into()),
        }
    }

    /// One line: what the setting is.
    pub fn line(&self) -> String {
        match self {
            Gore::Unset => format!("gore: unset. {GORE_UNSET}"),
            Gore::On => "gore: on".into(),
            Gore::Off => "gore: off".into(),
            Gore::Recoloured(c) => format!("gore: recoloured {}", crate::args::hex_of(*c)),
        }
    }
}

/// Palette colours read at most.
pub const MAX_PALETTE: usize = 256;

impl Palette {
    /// From a `style.json` (only `palette` and `effects` are read; anything else is ignored).
    pub fn from_style(style: &Json) -> Palette {
        let mut p = Palette::default();
        if let Some(o) = style.get("palette").and_then(Json::as_object) {
            for (k, v) in o.iter().take(MAX_PALETTE) {
                if let Some(c) = crate::args::colour(v) {
                    p.colours.push((k.clone(), c));
                }
            }
        }
        if let Some(o) = style.get("effects").and_then(Json::as_object) {
            p.gore = Gore::parse(o.iter().find(|(k, _)| k == "gore").map(|(_, v)| v)).unwrap_or(Gore::Unset);
            for (family, map) in o.iter().filter(|(k, _)| k != "gore").take(64) {
                for (role, name) in map.as_object().unwrap_or(&[]).iter().take(16) {
                    if let Some(n) = name.as_str() {
                        p.roles.push((family.clone(), role.clone(), n.to_owned()));
                    }
                }
            }
        }
        p
    }

    fn named(&self, name: &str) -> Option<[f32; 3]> {
        self.colours.iter().find(|c| c.0 == name).map(|c| c.1)
    }

    /// A family's role: the `effects` section's colour, else the palette's `<family>_<role>`.
    pub fn role(&self, family: &str, role: &str) -> Option<[f32; 3]> {
        if let Some((_, _, n)) = self.roles.iter().find(|r| r.0 == family && r.1 == role) {
            if let Some(c) = self.named(n) {
                return Some(c);
            }
        }
        self.named(&format!("{family}_{role}"))
    }
}

/// Composes `found` with `args` (from [`Args::parse`]), colours by `palette` where the call gave
/// none.
pub fn compose(found: &Found, args: &Args, palette: Option<&Palette>) -> Result<Composite, ComposeError> {
    compose_with(found, args, palette, crate::table::gore_parts(found.entry.name), true)
}

/// [`compose`], with `parts` as the entry's blood and gore (tests hold the gore setting over
/// every entry with all its parts marked, through this same path).
#[cfg(test)]
pub(crate) fn compose_with_gore(found: &Found, args: &Args, palette: Option<&Palette>, parts: &[&str]) -> Result<Composite, ComposeError> {
    compose_with(found, args, palette, parts, true)
}

/// [`compose`] without the flash rule's repair: the effect as the entry made it, parsed without
/// the photosensitivity refusal, so that a test or a probe can measure what the entry itself
/// would flash and name the emitter. Never played: the engine composes with [`compose`].
#[doc(hidden)]
pub fn compose_unrepaired(found: &Found, args: &Args, palette: Option<&Palette>) -> Result<Composite, ComposeError> {
    compose_with(found, args, palette, crate::table::gore_parts(found.entry.name), false)
}

fn compose_with(found: &Found, args: &Args, palette: Option<&Palette>, parts: &[&str], repair: bool) -> Result<Composite, ComposeError> {
    let entry = found.entry;
    // Colours: given in the call, else the project's palette, else the entry's own.
    let roles: Vec<(&'static str, String)> = entry
        .roles
        .iter()
        .map(|r| {
            let given = args.given(r.name).then(|| args.get(r.name)).flatten();
            let c = match given {
                Some(Value::Colour(c)) => Some(c),
                _ => palette.and_then(|p| p.role(entry.family, r.name)),
            };
            let default = hex(r.default).expect("a role's default is #rrggbb");
            (r.name, match c {
                Some(c) if c != default => hex_of(c),
                _ => r.default.to_owned(),
            })
        })
        .collect();
    let ctx = Ctx { args, roles };
    let mut made = (entry.make)(&ctx);
    let mut notes = std::mem::take(&mut made.notes);
    let mut json = made.effect;
    for r in entry.roles {
        let to = ctx.role(r.name);
        if to != r.default {
            edit::recolour(&mut json, r.default, to);
        }
    }
    let size = args.changed("size");
    if let Some(s) = size {
        edit::froude(&mut json, s, &mut notes);
        if s > 1.0 {
            thin_clouds(&mut json, s);
        }
    }
    if let Some(k) = args.changed("intensity") {
        edit::intensity(&mut json, k, &mut notes);
    }
    if entry.parts.light && !args.flag("light") {
        edit::remove(&mut json, "light");
    }
    if entry.kind == Kind::Loop {
        if let Some(d) = args.opt("duration") {
            edit::duration(&mut json, d);
        }
    }
    if args.flag("plane") {
        edit::plane(&mut json);
        notes.add("2D variant: no soft edges and ground discs become lines; particles still move along Z until stage 3 (E7), and a decal is drawn only in 3D");
    }
    // Blood and gore as the project chose (unset: left out, and the answer says so).
    let gore = palette.map_or(Gore::Unset, |p| p.gore);
    let mut gore_unset = false;
    let mut gore_edit = edit::GoreEdit::default();
    if !parts.is_empty() {
        gore_edit = edit::gore(&mut json, parts, gore);
        gore_unset = gore == Gore::Unset;
        if gore_unset {
            notes.add(GORE_UNSET);
        }
    }
    // Saturated red over a large area is a red flash by itself. The library's own colours are
    // held at its edge (the entry's author keeps the rule by construction, so a default never
    // says anything); a colour given by the caller, the project's palette or its gore setting is
    // drawn as given, never moved: if it then breaks the rule, the composition says so with the
    // measured figure and the caller's check refuses it ([`RED_GIVEN`]).
    let own_colours = ctx.roles.iter().zip(entry.roles).all(|(c, r)| c.1 == r.default) && (parts.is_empty() || !matches!(gore, Gore::Recoloured(_)));
    let given = if own_colours { Vec::new() } else { given_colours(&ctx, found, &json) };
    hold_reds(&mut json, &given)?;
    let effect = if repair {
        parse_within_flash_rule(json, &given, &mut notes)?
    } else {
        parse_unrepaired(&json)?
    };
    let scale = size.unwrap_or(1.0);
    let decal = made.decal.map(|mut d| {
        if scale != 1.0 {
            for x in d.size.iter_mut() {
                *x = (*x * scale as f32).clamp(0.01, 1000.0);
            }
        }
        d
    });
    // A decal marked as gore (`"decal"` among the parts): left out or recoloured like the rest.
    let decal = match (decal, parts.contains(&"decal"), gore) {
        (Some(_), true, Gore::Off | Gore::Unset) => None,
        (Some(mut d), true, Gore::Recoloured(c)) => {
            // The setting's colour at the decal's own brightness, as the emitters' colours are.
            let v = d.color.iter().copied().fold(0.0f32, f32::max);
            let m = c.iter().copied().fold(0.0f32, f32::max).max(1e-3);
            d.color = c.map(|x| (x * v / m).clamp(0.0, 1.0));
            Some(d)
        }
        // Every part was gore and is left out: nothing of it is seen or heard.
        (_, _, Gore::Off | Gore::Unset) if gore_edit.all => None,
        (d, _, _) => d,
    };
    let sound = match (made.sound, entry.parts.sound && args.flag("sound") && !gore_edit.all) {
        (Some(f), true) => {
            let recipe = f(scale);
            let looping = recipe.get("loop").is_some();
            Some(Sound { part: SoundPart::Recipe(recipe), gain_db: args.num("volume") as f32, looping })
        }
        _ => None,
    };
    let behaviour = entry.behaviour.filter(|b| args.flag(b.arg)).map(|b| BehaviourStart {
        name: b.name,
        args: entry.args.iter().filter(|a| matches!(a.default, crate::table::Default::Num(_))).map(|a| (a.name, args.num(a.name) * if a.unit == crate::table::Unit::Metres { scale } else { 1.0 })).collect(),
    });
    Ok(Composite {
        name: found.name(),
        entry: entry.name,
        kind: entry.kind,
        effect,
        decal_variants: made.decal_variants.filter(|_| decal.is_some()),
        decal,
        sound,
        shake: made.shake.filter(|_| !gore_edit.all).map(|s| s * scale.sqrt() as f32),
        behaviour,
        seed: args.num("seed") as u32,
        gore_unset,
        gore_end: match gore_edit.all {
            // Everything was gore: the end it has with it (composed again with gore on: rare).
            true => Some(compose_with(found, args, Some(&Palette { gore: Gore::On, ..palette.cloned().unwrap_or_default() }), parts, repair)?.ends_after()),
            false => None,
        },
        notes: notes.0,
    })
}

/// An effect made `s` times larger by `size` is not `s²` times more smoke in front of the eye:
/// what a viewer sees of a cloud is its outline and its overall veil, so each puff of a cloud
/// (an alpha-blended, lit emitter: smoke, dust, steam) thins as 1/√s past the natural size. Its
/// fill grows as s^1.5 instead of s² (a compromise of look and cost, said in EFFECTUS.md);
/// flames, sparks and glows keep their opacity.
fn thin_clouds(json: &mut Json, s: f64) {
    let mut notes = Notes::default();
    for e in edit::emitters(json).iter_mut() {
        let cloud = e.get("lit").and_then(Json::as_bool).unwrap_or(false) && e.get("blend").and_then(Json::as_str) == Some("alpha");
        if cloud {
            edit::scale(e, "alpha", 1.0 / s.sqrt(), 0.0, 1.0, "alpha", &mut notes);
        }
    }
}

/// What a composition says when a colour it was given (by the caller, the project's palette or
/// its gore setting) is saturated red on a part large enough to flash by itself: the colour is
/// drawn as given and not moved, and the measured figure follows. `vfx_check`, `effectus_get`
/// and an agent's own spawn refuse such an effect with that figure.
pub const RED_GIVEN: &str = "a colour given is drawn as given and flashes as saturated red on a large part (WCAG 2.3.1, more than 3 a second); it is not moved: the check refuses it; a darker or less saturated red, or a smaller effect, keeps the rule";

/// Which emitters (by name) carry a colour that is not the library's own: with every role at
/// the entry's default, none; else each emitter whose `color` differs from the one the entry
/// makes at its default colours with the same numbers (a caller's, a palette's or the gore
/// setting's colour, or a gradient made from one).
fn given_colours(ctx: &Ctx, found: &Found, json: &Json) -> Vec<String> {
    let entry = found.entry;
    let mut json = json.clone();
    let list = edit::emitters(&mut json);
    let own_ctx = Ctx { args: ctx.args, roles: entry.roles.iter().map(|r| (r.name, r.default.to_owned())).collect() };
    let own = (entry.make)(&own_ctx).effect;
    differing(list, &own)
}

/// The names of `list`'s emitters whose `color` is not the same-named emitter's in `own`.
fn differing(list: &[Json], own: &Json) -> Vec<String> {
    let mut own = own.clone();
    let theirs = edit::emitters(&mut own);
    list.iter()
        .filter(|e| {
            let o = theirs.iter().find(|o| edit::name(o) == edit::name(e));
            o.is_none_or(|o| o.get("color").map(Json::to_string) != e.get("color").map(Json::to_string))
        })
        .map(|e| edit::name(e).to_owned())
        .collect()
}

/// Screen pixels per metre at the flash rule's reference view (3 m, 60°, 720 lines).
fn flash_px_per_m() -> f32 {
    720.0 / (2.0 * 3.0 * specula_core::dmath::tan(30f32.to_radians()))
}

/// Holds out of saturated red ([`crate::heat::hold_red`]) every colour of every emitter whose
/// particles together can cover the flash rule's significant area at its reference view
/// (`peak × the largest particle's area`): a small emitter (sparks, embers) keeps its reds, which
/// can never make a flash; nor does an emitter in `given` (a colour not the library's own, drawn as
/// given). Returns how many colours changed.
fn hold_reds(json: &mut Json, given: &[String]) -> Result<usize, ComposeError> {
    let effect = parse_unrepaired(json)?;
    let need = specula_scintilla::flash::significant_change();
    let px = flash_px_per_m();
    let mut changed = 0;
    for (m, e) in effect.emitters.iter().zip(edit::emitters(json).iter_mut()) {
        if given.iter().any(|g| g == edit::name(e)) {
            continue;
        }
        let size = m.size.keys.iter().map(|k| k[1]).fold(0.0f32, f32::max) * m.size_random[1];
        let area = m.peak() * (size * px) * (size * px);
        if area < need {
            continue;
        }
        // The gradient's keys as Scintilla read them (sRGB), held, written back as `#rrggbb`.
        let mut keys: Vec<(f32, [f32; 3])> = m.color.keys.clone();
        if crate::heat::hold_gradient(&mut keys, m.emissive) {
            changed += 1;
            let j = if keys.len() == 1 {
                Json::from(hex_of(keys[0].1))
            } else {
                Json::arr(keys.iter().map(|(u, c)| Json::arr([Json::from(specula_core::dmath::round_f64(f64::from(*u) * 1000.0) / 1000.0), Json::from(hex_of(*c))])))
            };
            e.set("color", j);
        }
    }
    Ok(changed)
}

/// The effect as written, with no flash refusal (Scintilla keeps its own unchecked parse to
/// itself): parsed with every particle a speck and the light dark, so the refusal cannot
/// trigger, then given back each emitter's size and the light's intensity. For measuring only.
fn parse_unrepaired(json: &Json) -> Result<Effect, ComposeError> {
    let err = |e: specula_scintilla::error::VfxError| ComposeError { code: e.code.to_owned(), field: e.field.clone(), message: e.message };
    let mut quiet = json.clone();
    let mut sizes = Vec::new();
    for e in edit::emitters(&mut quiet).iter_mut() {
        sizes.push(e.get("size").cloned());
        e.set("size", Json::from(1e-4));
    }
    let intensity = json.get("light").and_then(|l| l.get("intensity")).and_then(Json::as_f64).unwrap_or(1.0);
    if let Some(l) = edit::field(&mut quiet, "light") {
        l.set("intensity", Json::from(0.0));
    }
    let mut effect = Effect::parse(&quiet).map_err(err)?;
    for (k, (m, s)) in effect.emitters.iter_mut().zip(sizes).enumerate() {
        if let Some(s) = s {
            let at = specula_scintilla::error::Path::root(&format!("emitters[{k}].size"));
            m.size = specula_scintilla::curve::Curve::parse(&s, &at, 0.0, specula_scintilla::effect::MAX_SIZE).map_err(err)?;
        } else {
            m.size = specula_scintilla::curve::Curve::constant(0.2);
        }
    }
    if let Some(l) = effect.light.as_mut() {
        l.intensity = intensity as f32;
    }
    Ok(effect)
}

/// Steps a composition takes against flashing before it gives up.
pub const FLASH_STEPS: usize = 16;

/// Parses the composed effect; where Scintilla refuses it for flashing more than three times a
/// second (WCAG 2.3.1), the entry is built to the rule instead of refused, a step at a time on
/// what the refusal names: the particles fade in rather than appear at once; saturated red is
/// moved towards grey (red flashes) or the particles and light are dimmed (brightening and
/// darkening); a longer fade; and last, a part that still flashes is left out. The composite
/// says what was done. No numbers an agent can give make an entry that flashes
/// (docs/design/EFFECTUS.md, "Budgets and safety"). **A colour given is never moved:** where
/// the red that flashes is on an emitter in `given` (its colour the caller's, the palette's or
/// the gore setting's), nothing is greyed: the effect comes back as composed, the note
/// [`RED_GIVEN`] says so with Scintilla's measured figure, and the caller's check refuses it.
pub(crate) fn parse_within_flash_rule(mut json: Json, given: &[String], notes: &mut Notes) -> Result<Effect, ComposeError> {
    let mut done: Vec<&str> = Vec::new();
    for step in 0..=FLASH_STEPS {
        match Effect::parse(&json) {
            Ok(e) => {
                if !done.is_empty() {
                    done.dedup();
                    notes.add(format!("{} to stay within 3 flashes a second", done.join(", then ")));
                }
                return Ok(e);
            }
            Err(e) if e.code == "photosensitive" && step < FLASH_STEPS => {
                let red = e.message.starts_with("red");
                let on_given = match edit::named_of(&e.field) {
                    Some(i) => edit::emitters(&mut json).get(i).is_some_and(|m| given.iter().any(|g| g == edit::name(m))),
                    None => !given.is_empty(),
                };
                if red && on_given {
                    if !done.is_empty() {
                        done.dedup();
                        notes.add(format!("{} to stay within 3 flashes a second", done.join(", then ")));
                    }
                    notes.add(format!("{RED_GIVEN} ({}: {})", e.field, e.message));
                    return parse_unrepaired(&json);
                }
                match step {
                    0 => {
                        edit::soften(&mut json, &e.field, 0.15);
                        done.push("faded in");
                    }
                    4 => {
                        edit::soften(&mut json, &e.field, 0.4);
                        done.push("faded in longer");
                    }
                    _ if step >= 9 && edit::drop_named(&mut json, &e.field) => done.push("a part left out"),
                    _ if red => {
                        edit::desaturate(&mut json, &e.field, 0.5);
                        done.push("its reds greyed");
                    }
                    _ => {
                        edit::dim(&mut json, &e.field, 0.5);
                        done.push("dimmed");
                    }
                }
            }
            Err(e) => return Err(ComposeError { code: e.code.to_owned(), field: e.field.clone(), message: e.message }),
        }
    }
    unreachable!("the loop returns at its last step")
}

/// What one play costs, known before it is spawned (docs/design/EFFECTUS.md, "Counted before it
/// is built"): measured from the composed effect, by the same functions `vfx_check` and the
/// frame's budget use.
#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    /// Most particles alive at once (`Effect::peak`).
    pub particles: f32,
    /// CPU work at that peak (`work_per_particle` Ã— each emitter's peak).
    pub work: f32,
    /// Screens of particle pixels at `vfx_check`'s reference view (8 m away, 1280 Ã— 720, 50Â°),
    /// as its `overdraw` counts them: what the frame's fill cap is held against.
    pub fill: f32,
    /// The same at a view that frames the effect whole ([`Cost::view_m`] away): what a large
    /// effect costs when the camera stands back to see it.
    pub fill_framed: f32,
    /// The framing view's distance: 8 m, or two and a half times the effect's reach.
    pub view_m: f32,
    pub lights: u32,
    pub decals: u32,
    /// Draw calls added: 0 (every particle joins the one instanced draw).
    pub draw_calls: u32,
    /// Decal batches added (0 or 1).
    pub decal_batches: u32,
    /// Seconds of sound (0: none).
    pub sound_s: f32,
    pub looping_sound: bool,
    /// Flashes in the worst second (one instance at 3 m; at most 3).
    pub flash_hz: f32,
    /// Seconds until every part has ended (`None`: plays until removed).
    pub ends_s: Option<f32>,
    /// How far particles travel from the emitter (m).
    pub reach_m: f32,
}

/// The reference view's distance for an effect of this reach.
pub fn view_distance(reach: f32) -> f32 {
    (2.5 * reach).max(8.0)
}

impl Cost {
    pub fn of(c: &Composite) -> Cost {
        let e = &c.effect;
        let reach = e.reach();
        let view_m = view_distance(reach);
        let limits = Limits::default();
        let screen = (limits.width * limits.height) as f32;
        let fill_at = |d: f32| {
            let ppm = particle_px(1.0, d, limits.fov_y_deg, limits.height);
            e.emitters.iter().map(|m| m.fill_area(1.0) * ppm * ppm).sum::<f32>() / screen
        };
        let (fill, fill_framed) = (fill_at(limits.view_distance), fill_at(view_m));
        let sound_s = match &c.sound {
            Some(Sound { part: SoundPart::Recipe(r), .. }) => r.get("duration").and_then(Json::as_f64).unwrap_or(0.0) as f32,
            _ => 0.0,
        };
        Cost {
            particles: e.peak(),
            work: e.emitters.iter().map(|m| m.peak() * eval::work_per_particle(m)).sum(),
            fill,
            fill_framed,
            view_m,
            lights: u32::from(e.light.is_some()),
            decals: u32::from(c.decal.is_some()),
            draw_calls: 0,
            decal_batches: u32::from(c.decal.is_some()),
            sound_s,
            looping_sound: c.sound.as_ref().is_some_and(|s| s.looping),
            flash_hz: specula_scintilla::flash::flash(e, &Params::default()).hz,
            ends_s: c.ends_after(),
            reach_m: reach,
        }
    }

    /// The framing view (`vfx_check`'s limits at [`Cost::view_m`]), for this cost's `fill_framed`.
    pub fn framed(&self) -> Limits {
        Limits { view_distance: self.view_m, ..Limits::default() }
    }

    pub fn to_json(&self) -> Json {
        let r = |x: f32, p: f64| Json::from(specula_core::dmath::round_f64(f64::from(x) * p) / p);
        let mut f = vec![
            ("particles", r(self.particles, 1.0)),
            ("work", r(self.work, 1.0)),
            ("fill_screens", r(self.fill, 1000.0)),
            ("fill_screens_framed", r(self.fill_framed, 1000.0)),
            ("framed_at_m", r(self.view_m, 10.0)),
            ("lights", Json::from(self.lights)),
            ("decals", Json::from(self.decals)),
            ("draw_calls", Json::from(self.draw_calls)),
            ("flash_hz", r(self.flash_hz, 100.0)),
            ("reach_m", r(self.reach_m, 100.0)),
        ];
        if self.sound_s > 0.0 {
            f.push(("sound_s", r(self.sound_s, 100.0)));
            if self.looping_sound {
                f.push(("sound_loops", Json::from(true)));
            }
        }
        f.push(("ends_s", self.ends_s.map_or(Json::Null, |e| r(e, 100.0))));
        Json::obj(f)
    }
}

/// [`compose`] then [`Cost::of`].
pub fn cost(found: &Found, args: &Args, palette: Option<&Palette>) -> Result<Cost, ComposeError> {
    compose(found, args, palette).map(|c| Cost::of(&c))
}

/// The checks `vfx_check` runs, at its own reference view (`framed`: at the framing view).
pub fn checks(c: &Composite, cost: &Cost, framed: bool) -> Vec<check::Check> {
    check::check(&c.effect, &Params::default(), &if framed { cost.framed() } else { Limits::default() }, None)
}
