//! The table: every form and every alias, and finding them by the words people use.

use crate::anchor::Anchor;
use crate::error::{Error, Refusal};
use crate::geom::Geom;
use crate::spec::Args;
use crate::Measures;
use std::sync::OnceLock;

/// What a form builds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A plane figure: an outline of closed rings (the first the outer boundary,
    /// counter-clockwise; any further rings holes, clockwise).
    Plane,
    /// A curve: a run of points, open or closed, that bounds no area of its own (an arc, a
    /// spiral; a figure eight is a closed curve).
    Curve,
    /// A solid: a closed polygon mesh (stage 1b).
    Solid,
}

impl Kind {
    /// The kind's name in the table: `plane`, `curve` or `solid`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Plane => "plane",
            Kind::Curve => "curve",
            Kind::Solid => "solid",
        }
    }
}

/// A form's family: what it is grouped with in the catalogue.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    /// Triangles.
    Triangle,
    /// Four-sided figures.
    Quadrilateral,
    /// Regular polygons.
    Polygon,
    /// Stars and star polygons.
    Star,
    /// Crosses, arrows, chevrons and shields.
    Symbol,
    /// The letter sections of structural steel (L, T, U, H, Z).
    Section,
    /// Figures with a hole: frames and rings.
    Frame,
    /// Gears.
    Gear,
    /// Strips with a pattern on one edge, and curves given a width.
    Band,
    /// Figures made of circles: circle, sectors, segments, rings, lunes, lenses, stadiums.
    Circle,
    /// Ovals, ellipses, eggs, drops and hearts.
    Oval,
    /// Arches, as the shape of the opening.
    Arch,
    /// Tracery: foils, Reuleaux polygons, keyholes, flowers.
    Tracery,
    /// Curves traced by a rolling circle, and polar curves: cycloids, limaçons, the
    /// superformula.
    Roulette,
    /// Straight curves: a segment, a zigzag.
    Line,
    /// Arcs of circles and ellipses, and the graphs of a parabola, a catenary and a sine.
    Arc,
    /// Spirals and the involute.
    Spiral,
    /// Closed curves that cross or touch themselves (a figure eight, a rose).
    Loop,
    /// Boxes and wedges.
    Block,
    /// The five Platonic solids.
    Platonic,
    /// The thirteen Archimedean solids.
    Archimedean,
    /// The thirteen Catalan solids (the Archimedean solids' duals).
    Catalan,
    /// Prisms, antiprisms, pyramids, bipyramids, trapezohedra and their frusta.
    Prismatoid,
    /// Stars in space: solids with pyramids raised on a core's faces.
    Stellated,
    /// Spheres, ellipsoids and their parts.
    Sphere,
    /// Cylinders, cones, tubes and capsules.
    Cylinder,
    /// Tori and their parts.
    Torus,
    /// Other solids of revolution: lenses, spindles, barrels, eggs, paraboloids.
    Revolution,
    /// Rounded blocks: superellipsoids, rounded boxes.
    Rounded,
    /// Shells with a thickness: domes and bowls.
    Shell,
    /// Tubes swept along a curve: springs, knots, the Möbius band.
    Sweep,
    /// Solids from other solids: the intersection of cylinders, an arrow.
    Compound,
    /// Moulding profiles: the cavetto and the two cymas, to sweep along a wall.
    Moulding,
    /// Stairs: a flight's side as a figure, and the flight as a solid.
    Stair,
    /// Leaves and petals.
    Leaf,
    /// Fractals of a bounded depth: the Koch snowflake, the Sierpinski carpet.
    Fractal,
    /// Hollow vessels with a wall: cups, bells, goblets.
    Vessel,
    /// Turned props: bottles, vases, balusters, mushrooms.
    Lathe,
    /// Crystals and cut stones.
    Crystal,
}

impl Family {
    /// The family's name in the table (snake_case).
    pub fn name(self) -> &'static str {
        match self {
            Family::Triangle => "triangle",
            Family::Quadrilateral => "quadrilateral",
            Family::Polygon => "polygon",
            Family::Star => "star",
            Family::Symbol => "symbol",
            Family::Section => "section",
            Family::Frame => "frame",
            Family::Gear => "gear",
            Family::Band => "band",
            Family::Circle => "circle",
            Family::Oval => "oval",
            Family::Arch => "arch",
            Family::Tracery => "tracery",
            Family::Roulette => "roulette",
            Family::Line => "line",
            Family::Arc => "arc",
            Family::Spiral => "spiral",
            Family::Loop => "loop",
            Family::Block => "block",
            Family::Platonic => "platonic",
            Family::Archimedean => "archimedean",
            Family::Catalan => "catalan",
            Family::Prismatoid => "prismatoid",
            Family::Stellated => "stellated",
            Family::Sphere => "sphere",
            Family::Cylinder => "cylinder",
            Family::Torus => "torus",
            Family::Revolution => "revolution",
            Family::Rounded => "rounded",
            Family::Shell => "shell",
            Family::Sweep => "sweep",
            Family::Compound => "compound",
            Family::Moulding => "moulding",
            Family::Stair => "stair",
            Family::Leaf => "leaf",
            Family::Fractal => "fractal",
            Family::Vessel => "vessel",
            Family::Lathe => "lathe",
            Family::Crystal => "crystal",
        }
    }
}

/// What a parameter's number is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Metres.
    Metres,
    /// Degrees.
    Degrees,
    /// A count (always a whole number).
    Count,
    /// A ratio (no unit).
    Ratio,
}

impl Unit {
    /// The unit's name: `m`, `deg`, `count` or `ratio`.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Metres => "m",
            Unit::Degrees => "deg",
            Unit::Count => "count",
            Unit::Ratio => "ratio",
        }
    }
}

/// One parameter of a form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    /// Its name (snake_case ASCII).
    pub name: &'static str,
    /// What it is, in a few words.
    pub about: &'static str,
    /// What its number is in.
    pub unit: Unit,
    /// Its value when not given.
    pub default: f64,
    /// Its least value.
    pub min: f64,
    /// Its greatest value.
    pub max: f64,
    /// Whether it must be a whole number.
    pub integer: bool,
}

/// The least length a parameter takes: a tenth of a millimetre.
pub const LEN_MIN: f64 = 1e-4;
/// The greatest length a parameter takes: ten kilometres.
pub const LEN_MAX: f64 = 1e4;

/// A length in metres, from [`LEN_MIN`] to [`LEN_MAX`].
pub(crate) const fn len(name: &'static str, about: &'static str, default: f64) -> Param {
    Param { name, about, unit: Unit::Metres, default, min: LEN_MIN, max: LEN_MAX, integer: false }
}
/// A whole count.
pub(crate) const fn count(name: &'static str, about: &'static str, default: f64, min: f64, max: f64) -> Param {
    Param { name, about, unit: Unit::Count, default, min, max, integer: true }
}
/// An angle in degrees.
pub(crate) const fn deg(name: &'static str, about: &'static str, default: f64, min: f64, max: f64) -> Param {
    Param { name, about, unit: Unit::Degrees, default, min, max, integer: false }
}
/// A ratio.
pub(crate) const fn ratio(name: &'static str, about: &'static str, default: f64, min: f64, max: f64) -> Param {
    Param { name, about, unit: Unit::Ratio, default, min, max, integer: false }
}

/// What an alias does to one of its form's parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Set {
    /// The parameter is fixed at this value (`hexagon`: `sides` is 6).
    Fixed(&'static str, f64),
    /// One new parameter gives all these parameters the same value (`cube`: `size` is each of
    /// `x`, `y`, `z`). Its range and default are the first target's.
    Tie {
        /// The new parameter's name.
        name: &'static str,
        /// What it is.
        about: &'static str,
        /// The form's parameters it sets.
        targets: &'static [&'static str],
    },
    /// The word does not take this parameter of its form: what the alias fixes makes it change
    /// nothing at any value (the tyg's flared wall reads no `turn_ratio`). It is not one of the
    /// word's numbers, and giving it is refused as any number the word does not take is
    /// ([`crate::Error::UnknownParam`], naming the word); the form keeps its default.
    NotTaken(&'static str),
}

/// A number given that the build does not read at the arguments given: moved alone, it changes
/// nothing in the shape built ([`crate::Spec::not_used`]). It does change the shape at another
/// choice (another profile, another part), or it would not be one of the word's numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct NotUsed {
    /// The number, by the word's own name for it.
    pub name: &'static str,
    /// Which choice makes it unused ("profile 3 (flared) makes the rim the greatest").
    pub why: String,
}

/// Another word for a form, perhaps with preset numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alias {
    /// The word (snake_case ASCII). A word names at most one thing of each kind.
    pub name: &'static str,
    /// The kind of form it names (the same word may name a plane figure and a solid).
    pub kind: Kind,
    /// The form it names.
    pub of: &'static str,
    /// What it is, in a few words.
    pub about: &'static str,
    /// What it presets.
    pub set: &'static [Set],
}

/// A form's own functions. Crate-internal: a new form gives these, and the library derives the
/// count, the build, the measures and the error from what `geom` returns.
#[derive(Clone, Copy)]
pub(crate) struct Imp {
    /// The exact geometry (lines, arcs and parametric pieces), or why the arguments do not
    /// make the figure. Cheap: no sampling.
    pub geom: fn(&Args) -> Result<Geom, Refusal>,
    /// Closed-form measures typed for this form (the textbook formula), where there is one.
    pub closed: fn(&Args) -> Measures,
    /// Named points for placing and joining.
    pub anchors: fn(&Args) -> Vec<Anchor>,
    /// The form's parameters the build does not read at these arguments, each with the choice
    /// that makes it so ([`crate::Spec::not_used`]). Cheap: no build.
    pub unused: fn(&Args) -> Vec<(&'static str, String)>,
}

/// One form of the table.
#[derive(Clone, Copy)]
pub struct Form {
    /// Its name (snake_case ASCII, unique over every form).
    pub name: &'static str,
    /// What it builds to.
    pub kind: Kind,
    /// Its family.
    pub family: Family,
    /// One line of what it is.
    pub about: &'static str,
    /// Where its origin is.
    pub origin: &'static str,
    /// Its parameters.
    pub params: &'static [Param],
    /// Whether it has curved parts (so that `detail` changes it).
    pub curved: bool,
    /// Its relatives of the other kinds, by name (a circle's are the cylinder, the cone and the
    /// sphere). A plane figure whose only solid is a raised one names that form ([`crate::raise::RAISED`]:
    /// a frame's is the slab).
    pub kin: &'static [&'static str],
    /// For a curve, the plane form that is the curve given a width, if there is one.
    pub band: Option<&'static str>,
    pub(crate) imp: Imp,
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Form").field("name", &self.name).field("kind", &self.kind).finish()
    }
}

impl Form {
    /// The parameter of this name.
    pub fn param(&self, name: &str) -> Option<&'static Param> {
        self.params.iter().find(|p| p.name == name)
    }

    /// Whether the form is **faceted**: a solid whose flat faces are the point of it, so that the
    /// modeller shades each face flat, with a hard edge against every face not within a degree
    /// of its plane, whatever the recipe's default smooth angle (a part's own `smooth_angle`
    /// still wins). The Platonic, Archimedean, Catalan and stellated solids, the chamfered box,
    /// the crystal and the cut stone ([`FACETED_NAMES`]). Every other form follows the smooth
    /// angle: a prism or a pyramid of many sides, a rounded form's flat patches, and every
    /// plane figure raised.
    pub fn faceted(&self) -> bool {
        self.kind == Kind::Solid && (matches!(self.family, Family::Platonic | Family::Archimedean | Family::Catalan | Family::Stellated) || FACETED_NAMES.contains(&self.name))
    }
}

/// The faceted forms outside the four families of polyhedra ([`Form::faceted`]).
pub const FACETED_NAMES: &[&str] = &["chamfered_box", "crystal", "gem"];

/// A parameter a form took before stage 4's remake (2026-11-24) and takes no longer: the name
/// that took its place, or what to give instead where nothing did. A refusal of the old name
/// ([`crate::Error::UnknownParam`]) says it ([`renamed`]), so a recipe written before is mended
/// by its error and not by a search.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Renamed {
    /// The form.
    pub form: &'static str,
    /// The name it took.
    pub old: &'static str,
    /// The parameter that took its place, if one did (its unit may differ: `instead` says).
    pub new: Option<&'static str>,
    /// What to give instead, in a sentence.
    pub instead: &'static str,
}

const fn rn(form: &'static str, old: &'static str, new: Option<&'static str>, instead: &'static str) -> Renamed {
    Renamed { form, old, new, instead }
}

/// The parameters of stage 4's forms renamed or gone at its remake (review 1 of stage 4, finding
/// 3: one unit for one name; review 2, finding 3: say the new name).
pub const RENAMED: &[Renamed] = &[
    rn("bell", "height", Some("crown_ratio"), "the height on the axis as a share of the mouth's diameter (a bell 0.6 m tall with a 1 m mouth is 0.6)"),
    rn("bell", "crown", None, "the crown is an arc about the mouth's middle: crown_ratio (its radius, a share of the mouth's diameter) sets it"),
    rn("bell", "curve", None, "the inside is Grimthorpe's quarter ellipse: sweep_ratio (its height) and shoulder_diameter_ratio (the inside's diameter at its top) set it"),
    // The research's bell (R8-D2, 2026-11-28): every parameter whose meaning moved has a new name.
    rn("bell", "radius", Some("diameter"), "the mouth's diameter across the lip, twice the old radius"),
    rn("bell", "height_ratio", Some("crown_ratio"), "the height on the axis as a share of the mouth's diameter, not its radius (1.5 was 0.75)"),
    rn("bell", "waist_ratio", Some("waist_thickness_ratio"), "the waist is a thickness now, a share of the mouth's diameter (1/39); the inside's breadth at the shoulder is shoulder_diameter_ratio"),
    rn("bell", "flare_ratio", Some("sweep_ratio"), "the flare is Grimthorpe's inside sweep: its height as a share of the mouth's diameter (14/24)"),
    rn("bell", "shoulder_ratio", Some("shoulder_diameter_ratio"), "the inside's diameter at the shoulder as a share of the mouth's (a half), not a round's radius"),
    rn("bell", "wall", Some("sound_bow_ratio"), "the wall is thickest at the sound bow (sound_bow_ratio, 1/13 of the diameter) and thinnest at the waist (waist_thickness_ratio, 1/39)"),
    rn("bottle", "height", Some("height_ratio"), "the height as a share of the body's radius"),
    rn("bottle", "neck", Some("neck_ratio"), "the neck's radius as a share of the body's"),
    rn("bottle", "neck_length", Some("neck_length_ratio"), "the neck's length, with its lip, as a share of the height"),
    rn("bottle", "shoulder", Some("shoulder_ratio"), "the shoulder's height as a multiple of the step in from the body to the neck"),
    rn("vase", "foot", Some("foot_ratio"), "the foot's radius as a share of the belly's"),
    rn("vase", "neck", Some("neck_ratio"), "the neck's radius as a share of the belly's"),
    rn("vase", "mouth", Some("mouth_ratio"), "the mouth's radius as a share of the neck's (over 1: a flared lip)"),
    rn("vase", "neck_length", None, "the neck stands at a fixed share of the height: height_ratio (the height, a share of the belly's radius) sets it"),
    rn("baluster", "base", None, "the baluster's size is its height (m) and its breadth breadth_ratio of it (1/4, Gibbs's)"),
    rn("baluster", "thickness", None, "the plinth and the cap are moulded bands of the height, Gibbs's or Ware's: pattern chooses them"),
    rn("baluster", "neck", Some("neck_ratio"), "the neck's breadth as a share of the belly's"),
    rn("baluster", "neck_length", None, "the neck runs between bands of the height, Gibbs's or Ware's: pattern chooses them"),
    // The research's cavetto (R8-D1, 2026-11-28).
    rn("cavetto", "radius", None, "the cove's radius follows from its width and height, (width² + height²) / 2 width, Gibbs's six fifths of the width at the default height"),
    // The research's baluster (R8-D1, 2026-11-28).
    rn("baluster", "radius", Some("height"), "the baluster's height in metres (0.54 at the old defaults, 9 radii of 0.06), its breadth breadth_ratio of it"),
    rn("baluster", "height_ratio", Some("breadth_ratio"), "the breadth (the belly's, the plinth's) as a share of the height, not the height as a share of the radius: 9 was 0.22"),
    rn("baluster", "bulb_ratio", None, "the belly is the plinth's full breadth, as Gibbs and Ware draw it: breadth_ratio sets both"),
    // The research's drinking vessels (R8-D3, 2026-11-28). The old cup, taller than wide and with
    // no handle, is a tumbler or a beaker by the guide (`tumbler`, `beaker`).
    rn("cup", "radius", Some("base_ratio"), "the base's outside diameter as a share of the greatest (the old radius was the base's, in metres)"),
    rn("cup", "top", Some("diameter"), "the greatest outside diameter in metres (a flared cup's is its rim's: twice the old top); a cup taller than its rim is a mug (`mug`), one with no handle a tumbler or a beaker"),
    rn("cup", "height", Some("height_ratio"), "the height as a share of the greatest diameter, under the rim's share (MPRG 6.2: a cup's rim is wider than its height)"),
    rn("goblet", "radius", Some("diameter"), "the bowl's greatest outside diameter, twice the old radius"),
    rn("goblet", "stem", Some("stem_diameter_ratio"), "the stem's diameter as a share of the bowl's greatest (0.14)"),
    rn("goblet", "length", Some("stem_ratio"), "the stem and the foot's height as a share of the whole height (0.35)"),
    rn("goblet", "foot", Some("foot_ratio"), "the foot's diameter as a share of the bowl's greatest (1)"),
    rn("goblet", "base", None, "the foot is a twentieth of its diameter thick (the engine's own)"),
    // A finger's room is a size (the lead's decision of 2026-11-28).
    rn("mug", "handle_ratio", Some("finger_room"), "the clear gap between the handle's inside and the wall at its grip, in metres (25 mm), not the grip's reach as a share of the body's height"),
    rn("cup", "handle_ratio", Some("finger_room"), "the clear gap between the handle's inside and the wall at its grip, in metres (19 mm), not the grip's reach as a share of the body's height"),
    // The pottery guide's bowl took the name (R8-D3, 2026-11-28); the hemispherical shell is `bowl_shell`.
    rn("bowl", "radius", Some("diameter"), "the bowl is the pottery guide's vessel now, its rim's outside diameter in metres; the old hemispherical shell (radius, thickness) is `bowl_shell`"),
    rn("bowl", "thickness", Some("wall"), "the wall's thickness; the old hemispherical shell (radius, thickness) is `bowl_shell`"),
    rn("gem", "table", Some("table_ratio"), "the table's circumradius as a share of the girdle's"),
    rn("leaf", "width", Some("width_ratio"), "the blade's width at its widest, as a share of its length"),
    rn("leaf", "widest", Some("widest_ratio"), "how far up the blade it is widest, as a share of its length"),
];

/// What became of the parameter `param` of the form or alias `word`, if it is one [`RENAMED`]
/// lists.
pub fn renamed(word: &str, param: &str) -> Option<&'static Renamed> {
    let name = form(word).map(|f| f.name).or_else(|| aliases().iter().find(|a| a.name == word).map(|a| a.of))?;
    RENAMED.iter().find(|r| r.form == name && r.old == param)
}

/// The families' own lists, in catalogue order. A new family adds its list here; a new form in
/// a family is one entry in that family's file.
fn lists() -> [&'static [Form]; 8] {
    [crate::forms::polygons::FORMS, crate::forms::round::FORMS, crate::forms::ornamenta::FORMS, crate::forms::curves::FORMS, crate::forms::flat::FORMS, crate::forms::curved::FORMS, crate::forms::supellex::FORMS, crate::forms::vasa::FORMS]
}
fn alias_lists() -> [&'static [Alias]; 8] {
    [crate::forms::polygons::ALIASES, crate::forms::round::ALIASES, crate::forms::ornamenta::ALIASES, crate::forms::curves::ALIASES, crate::forms::flat::ALIASES, crate::forms::curved::ALIASES, crate::forms::supellex::ALIASES, crate::forms::vasa::ALIASES]
}

/// Every form, in catalogue order.
pub fn forms() -> &'static [Form] {
    static ALL: OnceLock<Vec<Form>> = OnceLock::new();
    ALL.get_or_init(|| lists().iter().flat_map(|l| l.iter().copied()).collect())
}

/// Every alias.
pub fn aliases() -> &'static [Alias] {
    static ALL: OnceLock<Vec<Alias>> = OnceLock::new();
    ALL.get_or_init(|| alias_lists().iter().flat_map(|l| l.iter().copied()).collect())
}

/// The form of this exact name (no aliases).
pub fn form(name: &str) -> Option<&'static Form> {
    forms().iter().find(|f| f.name == name)
}

/// What a word found: a form, and the alias it was reached by, if any.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    /// The form.
    pub form: &'static Form,
    /// The alias the word was, if it was one.
    pub alias: Option<&'static Alias>,
}

impl Found {
    /// The word it was found by: the alias's name, or the form's.
    pub fn name(&self) -> &'static str {
        self.alias.map(|a| a.name).unwrap_or(self.form.name)
    }
}

/// Finds a form by a name or an alias. A word that names forms of two kinds (`pill`: the
/// stadium and the capsule) needs `kind`; without it the answer is [`Error::Ambiguous`].
pub fn find(name: &str, kind: Option<Kind>) -> Result<Found, Error> {
    let mut hits: Vec<Found> = Vec::new();
    if let Some(f) = form(name) {
        hits.push(Found { form: f, alias: None });
    }
    for a in aliases().iter().filter(|a| a.name == name) {
        if let Some(f) = form(a.of) {
            hits.push(Found { form: f, alias: Some(a) });
        }
    }
    if let Some(k) = kind {
        hits.retain(|h| h.form.kind == k);
    }
    match hits.len() {
        0 => Err(Error::UnknownForm { name: name.to_string(), kind, nearest: nearest(name, kind) }),
        1 => Ok(hits[0]),
        _ => {
            let mut kinds: Vec<Kind> = hits.iter().map(|h| h.form.kind).collect();
            kinds.sort();
            kinds.dedup();
            Err(Error::Ambiguous { name: name.to_string(), kinds })
        }
    }
}

/// The words nearest to `name` (by edit distance), closest first, at most five.
pub fn nearest(name: &str, kind: Option<Kind>) -> Vec<&'static str> {
    let words = forms().iter().filter(|f| kind.is_none_or(|k| f.kind == k)).map(|f| f.name).chain(
        aliases().iter().filter(|a| kind.is_none_or(|k| a.kind == k)).map(|a| a.name),
    );
    let name: Vec<u8> = name.bytes().take(64).collect();
    let mut scored: Vec<(usize, &'static str)> = words
        .map(|w| (edit_distance(&name, w.as_bytes()), w))
        .filter(|(d, w)| *d <= (w.len() / 2).max(2) || w.as_bytes().windows(name.len().max(1)).any(|x| x == name.as_slice()))
        .collect();
    scored.sort();
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(5).map(|(_, w)| w).collect()
}

fn edit_distance(a: &[u8], b: &[u8]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}
