//! A person's base surface from a measured body (`homo`): the bridge from
//! [`specula_corpus::Body`] to the shape `body` ([`crate::caro`]), in the order
//! docs/design/FABRICA.md sets: numbers, then the skeleton, then one surface grown round it.
//!
//! - **The skeleton is the body's frame**, posed as the old figure poses it
//!   ([`specula_corpus::Frame::spread`]: arms [`SHAPING`]`.arms` degrees out from hanging, legs
//!   [`SHAPING`]`.legs`), and its bones carry the old figure's rig names
//!   ([`crate::figure::BONES`], each between the same two joints), so a later slice binds skin
//!   to the bones it was grown round. Two pairs of bones carry flesh and are not in that rig: a
//!   collar bone (`clavicle_*`, from the top of the breastbone to the shoulder joint) and a sole
//!   (`sole_*`, heel to toe on the ground).
//! - **A station is put on its bone at the height the survey measured its dimension at**, and
//!   its section is fitted there: a breadth and a depth where the survey has them, with the
//!   squareness of a superellipse `|x/a|^p + |y/b|^p = 1` solved so that its perimeter is the
//!   measured girth (research A13's fit); a girth alone is a circle, or an ellipse as broad as the
//!   body leaves room for and as deep as its girth then needs. Every station says which
//!   dimensions it answers, or that it is the engine's own estimate ([`Station::from`]).
//! - [`Homo::recipe`] writes the shape as a recipe writes it (`{"op": "body", "bones": [...]}`);
//!   the recipe's shape `homo` asks for it by numbers, with the old figure's fields.
//! - [`Homo::marks`] says where its mesh is measured and against which dimension;
//!   [`measure`] measures a mesh there with the old figure's own measuring
//!   ([`crate::figure::measure`]).
//!
//! What the field cannot be asked for (one squareness per bone, sections centred on their
//! bone) is said where it shapes a choice, and in FABRICA.md ("The base surface from the
//! measured body").

use specula_core::Json;
use specula_corpus::{Body, Frame, Joint, Sex, Side};

use crate::dmath;
use crate::figure::{measure as tape, Shaping};

/// How a person stands unless its recipe says: arms 35 degrees out from hanging (an A-pose),
/// legs 7 degrees apart, joined with a width of 2 cm. The arms and legs are the old figure's
/// (`figure::Shaping::default`); the width is the `body` shape's own default.
pub const SHAPING: Shaping = Shaping { arms: 35.0, legs: 7.0, smooth: 0.02 };

/// The finest grid a person is meshed on unless its recipe says. Some bodies need more work at it
/// than a build may spend (the tallest heaviest woman; the median man joined with the widest
/// width): the recipe then finds the finest grid on steps of [`RESOLUTION_STEP`] that fits, from
/// the work counted on a coarser one (`MAX_PERSON_SEARCH_WORK`).
pub const RESOLUTION: u32 = 128;

/// The least grid a person is meshed on unless its recipe says.
pub const LEAST_RESOLUTION: u32 = 48;

/// How far the recipe lowers a person's grid at a time when the body needs more work than a
/// build may spend.
pub const RESOLUTION_STEP: u32 = 8;

/// The cell a person is meshed with unless its recipe says, metres: about 1.4 cm, which is 128
/// cells over the median man; a shorter body gets as fine a cell on fewer cells (and less work).
pub const CELL: f64 = 0.0137;

/// The grid a body is first meshed on unless its recipe says: its stature in cells of [`CELL`],
/// at most [`RESOLUTION`] (lowered by the recipe where the body's work needs it).
pub fn resolution_for(body: &Body) -> u32 {
    (dmath::ceil_f64(body.stature() / CELL) as u32).clamp(LEAST_RESOLUTION, RESOLUTION)
}

/// The least depth of the shoulder's section on its outer side, as a share of the flexed biceps'
/// radius (FABRICA.md, "At the corpus's limits"; the engine's own estimate). The least the
/// survey's deltoids reach past the acromion, over every stature and weight it accepts with no
/// trait set, is 0.233 of that radius (the tallest lightest man; 0.26 for the woman): the floor
/// is under it, so no body without traits moves. With `shoulders` +3 and `biceps` −3 the corpus
/// accepts a reach down to −1.09 cm (deltoids narrower than the acromions, which no shoulder
/// has), and a section must be at least half a millimetre deep.
pub const SHOULDER_OUTER_LEAST: f64 = 0.2;

/// How far each thigh's inner side lies off the middle line at the measured crotch, metres
/// (FABRICA.md, "The pelvis and the thighs, derived"): the shape's own join width, 0.02 m,
/// whatever `smooth` a recipe gives (review 4 of the person). The derivation's rule is one join
/// width, so it holds only at the shape's own join: at a wider join the thighs' field at the
/// crotch falls under a quarter of it and the legs do not part there (measured on the median man,
/// release, 2026-12-06: at `smooth` 0.1 `f/k` is 0.115 and the legs part 15.9 cm under the
/// crotch; at 0.2, 0.057 and 84.0 cm, the whole leg; the median woman 15.8 and 77.7 cm). So a
/// join wider than the body's widest ([`Homo::widest_join`]) and than 0.02 is refused at its
/// `smooth`. The range the measures are held over is at the shape's own pose and join
/// ([`HELD_INSIDE`]).
pub const THIGH_PARTING: f64 = SHAPING.smooth as f64;

/// The range of bodies over which a person's measures are held (FABRICA.md, "At the corpus's
/// limits"): what the forty bodies of the test cover (`forty_bodies_across_the_range_measure_
/// their_bodies`), each measure within its tolerance. Statures at least [`HELD_INSIDE`] inside the
/// survey's least and greatest; builds (standard errors from the usual weight for the stature)
/// from [`HELD_BUILDS`]`.0` to `.1`; at most one trait set (any trait, to its limit of ±3). The
/// pose and the join are the shape's own in every one ([`SHAPING`]). Outside it a body still
/// builds, and its answer says so ([`limits_note`]): the bodies at the corpus's limits read some
/// measures off ([`OUT_AT_THE_LIMITS`]).
pub const HELD_INSIDE: f64 = 0.005;
/// See [`HELD_INSIDE`].
pub const HELD_BUILDS: (f64, f64) = (-1.8, 2.2);

/// How a body at the corpus's limits is asked for: at a corner of its sex's statures (half a
/// millimetre inside) and of the weights for that stature (a fifth of a percent inside), or at
/// the median stature and the usual weight for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    Corner { tall: bool, heavy: bool },
    Median,
}

/// A body at the corpus's limits that the test builds and measures (`bodies_at_the_corpus_
/// limits_measure_their_bodies`).
#[derive(Clone, Copy, Debug)]
pub struct LimitBody {
    pub name: &'static str,
    pub sex: Sex,
    pub at: At,
    pub traits: &'static [(&'static str, f64)],
}

impl LimitBody {
    /// Its stature, metres, as asked.
    pub fn stature(&self) -> f64 {
        let [short, tall] = specula_corpus::ansur::statures(self.sex).map(|mm| mm / 1000.0);
        match self.at {
            At::Corner { tall: true, .. } => tall - 0.0005,
            At::Corner { tall: false, .. } => short + 0.0005,
            At::Median => Body::typical(self.sex).stature(),
        }
    }

    /// Its weight, kilograms, as asked (`None`: the usual weight for its stature, a build of 0).
    pub fn weight(&self) -> Option<f64> {
        let [lo, hi] = Body::weights(self.sex, f64::from(self.stature() as f32));
        match self.at {
            At::Corner { heavy: true, .. } => Some(hi * 0.998),
            At::Corner { heavy: false, .. } => Some(lo * 1.002),
            At::Median => None,
        }
    }

    /// The body, its numbers in single precision as a recipe reads them.
    pub fn body(&self) -> Result<Body, specula_corpus::BodyError> {
        let narrow = |x: f64| f64::from(x as f32);
        let body = match self.weight() {
            Some(w) => Body::new(self.sex, narrow(self.stature()), narrow(w)),
            None => Body::with_build(self.sex, narrow(self.stature()), 0.0),
        };
        body?.with_traits(&self.traits.iter().map(|(n, v)| (*n, narrow(*v))).collect::<Vec<_>>())
    }
}

/// The short room's worst body of review 4's grid (FABRICA.md, "The pelvis and the thighs,
/// derived"): of the six short-room bodies of the grid's corners measured on the mesh (the
/// heaviest at each sex's shortest and tallest, with `waist`, `legs` or `shoulders` at a limit),
/// the one that reads farthest off (thigh girth +58%: the spine's cap passes her crotch).
pub const SHORT_ROOM_WORST: &str = "female shortest heaviest, waist +3";

/// The bodies at the corpus's limits (review 2 of the person; two from review 3, one from review
/// 4): each sex at its shortest and tallest and its lightest and heaviest for that, two median
/// men with traits at their limits, the tallest lightest man and woman whose deltoids the corpus
/// gives narrower than their acromions, and the short room's worst (FABRICA.md, "The pelvis and
/// the thighs, derived"): the shortest heaviest woman with `waist` +3.
pub const LIMIT_BODIES: [LimitBody; 13] = {
    const fn c(name: &'static str, sex: Sex, tall: bool, heavy: bool) -> LimitBody {
        LimitBody { name, sex, at: At::Corner { tall, heavy }, traits: &[] }
    }
    [
        c("female shortest 1.409 m lightest 32.6 kg", Sex::Female, false, false),
        c("female shortest 1.409 m heaviest 80.9 kg", Sex::Female, false, true),
        c("female tallest 1.829 m lightest 54.8 kg", Sex::Female, true, false),
        c("female tallest 1.829 m heaviest 136.1 kg", Sex::Female, true, true),
        c("male shortest 1.492 m lightest 34.2 kg", Sex::Male, false, false),
        c("male shortest 1.492 m heaviest 96.5 kg", Sex::Male, false, true),
        c("male tallest 1.993 m lightest 61.1 kg", Sex::Male, true, false),
        c("male tallest 1.993 m heaviest 172.2 kg", Sex::Male, true, true),
        LimitBody { name: "median man, thighs +3 hips -3", sex: Sex::Male, at: At::Median, traits: &[("thighs", 3.0), ("hips", -3.0)] },
        LimitBody { name: "median man, legs -3 arms +3 hands +3", sex: Sex::Male, at: At::Median, traits: &[("legs", -3.0), ("arms", 3.0), ("hands", 3.0)] },
        LimitBody { name: "female tallest lightest, shoulders +3 biceps -3", sex: Sex::Female, at: At::Corner { tall: true, heavy: false }, traits: &[("shoulders", 3.0), ("biceps", -3.0)] },
        LimitBody { name: "male tallest lightest, shoulders +3 biceps -3", sex: Sex::Male, at: At::Corner { tall: true, heavy: false }, traits: &[("shoulders", 3.0), ("biceps", -3.0)] },
        LimitBody { name: SHORT_ROOM_WORST, sex: Sex::Female, at: At::Corner { tall: false, heavy: true }, traits: &[("waist", 3.0)] },
    ]
};

/// A measure a body at the corpus's limits reads off its tolerance, not mended (FABRICA.md, "At
/// the corpus's limits"): the body (a [`LIMIT_BODIES`] name), the measure (a mark's `what`),
/// the share off it reads, in a few words what is seen, and why.
#[derive(Clone, Copy, Debug)]
pub struct OffAtLimit {
    pub body: &'static str,
    pub measure: &'static str,
    pub off: f32,
    pub seen: &'static str,
    pub why: &'static str,
}

/// Every measure off its tolerance at the corpus's limits, what it reads and why. The test holds
/// each to what it reads (within a tenth of a point) and fails one that comes within its
/// tolerance; a build outside the held range ([`HELD_INSIDE`]) names them in its answer.
pub const OUT_AT_THE_LIMITS: [OffAtLimit; 19] = {
    const fn o(body: &'static str, measure: &'static str, off: f32, seen: &'static str, why: &'static str) -> OffAtLimit {
        OffAtLimit { body, measure, off, seen, why }
    }
    const SHOULDER: &str = "the arm as round as its biceps hangs under the acromion; the survey's deltoids reach 1 cm past it";
    const CHEST: &str = "research A13: no outline of the survey's chest breadth and depth is as far round";
    const ARM: &str = "not traced: the thinnest biceps under the broadest shoulder, the shoulder's section swelling the arm by the join";
    const NECK: &str = "not traced: the broadest collar bones' join swells the neck's foot";
    const ROOM_LIFT: &str = "short room: lifting the spine's lower cap cleanly above the crotch parts the legs while tapering the short torso";
    const ROOM_SEAT: &str = "short room: the shrunk low trunk and thighs' tops join at the seat";
    [
        o("female shortest 1.409 m heaviest 80.9 kg", "ankle girth", 0.1002, "wide", "the forty's ankle (7.3's 3g/2 charge), on the shortest shin"),
        o("female tallest 1.829 m lightest 54.8 kg", "shoulder breadth", 0.0651, "broad", SHOULDER),
        o("female tallest 1.829 m lightest 54.8 kg", "upper-arm girth", 0.0269, "thick", "the shoulder's section only as deep outside as the deltoids reach: the arm's field is weaker"),
        o("male tallest 1.993 m lightest 61.1 kg", "shoulder breadth", 0.0602, "broad", SHOULDER),
        o("male shortest 1.492 m heaviest 96.5 kg", "chest girth", -0.1744, "too square", CHEST),
        o("male tallest 1.993 m heaviest 172.2 kg", "chest girth", -0.1740, "too square", CHEST),
        o("female tallest lightest, shoulders +3 biceps -3", "shoulder breadth", 0.1017, "broad", "the corpus's deltoids are 0.9 cm narrower than its acromions (reach −0.43 cm); the shoulder's outer side is held to its floor and the arm hangs under the acromion"),
        o("female tallest lightest, shoulders +3 biceps -3", "upper-arm girth", 0.0819, "thick", ARM),
        o("female tallest lightest, shoulders +3 biceps -3", "neck girth", 0.0294, "thick", NECK),
        o("male tallest lightest, shoulders +3 biceps -3", "shoulder breadth", 0.0836, "broad", "the corpus's deltoids are 0.3 cm narrower than its acromions (reach −0.17 cm); the shoulder's outer side is held to its floor and the arm hangs under the acromion"),
        o("male tallest lightest, shoulders +3 biceps -3", "upper-arm girth", 0.0508, "thick", ARM),
        o("male tallest lightest, shoulders +3 biceps -3", "neck girth", 0.0224, "thick", NECK),
        o(SHORT_ROOM_WORST, "shoulder breadth", -0.0111, "narrow", ROOM_LIFT),
        o(SHORT_ROOM_WORST, "chest breadth", 0.0232, "broad", ROOM_LIFT),
        o(SHORT_ROOM_WORST, "waist depth", -0.0204, "shallow", ROOM_LIFT),
        o(SHORT_ROOM_WORST, "hip breadth", 0.0164, "wide", ROOM_SEAT),
        o(SHORT_ROOM_WORST, "buttock depth", 0.0345, "deep", ROOM_SEAT),
        o(SHORT_ROOM_WORST, "hip girth", 0.0332, "wide", ROOM_SEAT),
        o(SHORT_ROOM_WORST, "ankle girth", 0.1017, "wide", "the forty's ankle (7.3's 3g/2 charge), on the shortest shin"),
    ]
};

/// Whether a body lies in the range its measures are held over ([`HELD_INSIDE`]) and out of the
/// short room ([`in_short_room`]; none of review 4's grid in that range is in it).
pub fn held(body: &Body) -> bool {
    // (A micrometre and a millionth of a spread of slack: a recipe's numbers are single
    // precision, and the forty's statures and builds are asked at the range's very ends.)
    let [short, tall] = specula_corpus::ansur::statures(body.sex()).map(|mm| mm / 1000.0);
    let (s, b) = (body.stature(), body.build());
    let set = specula_corpus::ansur::traits().iter().filter(|(name, _)| body.trait_value(name).is_some_and(|v| v != 0.0)).count();
    s >= short + HELD_INSIDE - 1e-6 && s <= tall - HELD_INSIDE + 1e-6 && b >= HELD_BUILDS.0 - 1e-6 && b <= HELD_BUILDS.1 + 1e-6 && set <= 1 && !in_short_room(body)
}

/// The most bytes [`limits_note`] says.
pub const MAX_LIMITS_NOTE: usize = 640;

/// What a build of a body outside the held range ([`held`]) says in its answer: that it is
/// outside, the measures known to be off on the listed body at the corpus's limits nearest it
/// (by stature as a share of its sex's span, build over four spreads, and each trait over six),
/// the worst known miss on bodies like it (listed bodies of its sex on its side of its sex's
/// median stature and of build 0; where none is listed there, of its sex; review 4 of the
/// person: the worst over every row told a short heavy woman of a man's chest), and where it is
/// written. A body in the short room ([`in_short_room`]) is told so, and its nearest body and
/// worst miss are among the listed bodies of its sex in the short room (the shortest heaviest
/// woman with `waist` +3: her thigh girth); a body out of it is told only of bodies out of it.
/// Where none of its sex in the short room is listed, the rule above. `None` for a body in the range. At most
/// [`MAX_LIMITS_NOTE`] bytes.
pub fn limits_note(body: &Body) -> Option<String> {
    if held(body) {
        return None;
    }
    let span = {
        let [short, tall] = specula_corpus::ansur::statures(body.sex()).map(|mm| mm / 1000.0);
        tall - short
    };
    let traits = specula_corpus::ansur::traits();
    let apart = |other: &Body| {
        let d = |x: f64| x * x;
        d((body.stature() - other.stature()) / span) + d((body.build() - other.build()) / 4.0) + traits.iter().map(|(n, _)| d((body.trait_value(n).unwrap_or(0.0) - other.trait_value(n).unwrap_or(0.0)) / 6.0)).sum::<f64>()
    };
    let listed = |name: &str| OUT_AT_THE_LIMITS.iter().any(|o| o.body == name);
    // (A body in the short room is told of listed bodies in it, one out of it of those out of
    // it, where any of its sex is listed so; a body's own fault is not another's.)
    let room = in_short_room(body);
    let of_room = |l: &LimitBody| l.body().is_ok_and(|b| in_short_room(&b) == room);
    let room_listed = LIMIT_BODIES.iter().any(|l| l.sex == body.sex() && listed(l.name) && of_room(l));
    let in_room = |l: &LimitBody| !room_listed || of_room(l);
    let nearest = LIMIT_BODIES
        .iter()
        .filter(|l| l.sex == body.sex() && listed(l.name) && in_room(l))
        .filter_map(|l| l.body().ok().map(|b| (apart(&b), l.name)))
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, name)| name);
    // The worst known miss on bodies like it: in the short room, listed bodies of its sex in it;
    // otherwise listed bodies of its sex out of it on its side of its sex's median stature and
    // of the usual weight (build 0 counts as heavy); where none is listed there, of its sex.
    let typical = Body::typical(body.sex()).stature();
    let side = |b: &Body| (b.stature() >= typical, b.build() >= 0.0);
    let like = |name: &str, same_side: bool| LIMIT_BODIES.iter().find(|l| l.name == name).filter(|l| in_room(l)).and_then(|l| l.body().ok()).is_some_and(|b| b.sex() == body.sex() && (room || !same_side || side(&b) == side(body)));
    let worst_of = |same_side: bool| OUT_AT_THE_LIMITS.iter().filter(|o| like(o.body, same_side)).max_by(|x, y| x.off.abs().total_cmp(&y.off.abs()));
    let rule = if room && room_listed { "its sex, in the short room" } else { "its sex, as short or tall and as light or heavy" };
    let worst = worst_of(true).map(|w| (w, rule)).or_else(|| worst_of(false).map(|w| (w, "its sex")));
    // (Where it is written and the worst first, so that a cut at the bound takes only rows.)
    let mut text = format!(
        "this body (stature {:.3} m, build {:+.2}) is outside the range its measures are held over (statures {} mm inside the survey's, builds {} to {:+}, at most one trait set; FABRICA.md, \"At the corpus's limits\")",
        body.stature(),
        body.build(),
        HELD_INSIDE * 1000.0,
        HELD_BUILDS.0,
        HELD_BUILDS.1
    );
    if room {
        text += "; it is in the short room (the room under its waist shorter than the waist's least half size, so the low trunk is narrowed and the spine's lower cap is lifted above the crotch)";
    }
    if let Some((w, rule)) = worst {
        text += &format!("; the worst known on bodies like it ({rule}): {} {:+.1}% ({}) on the {}", w.measure, w.off * 100.0, w.seen, w.body);
    }
    if let Some(name) = nearest {
        let rows: Vec<String> = OUT_AT_THE_LIMITS.iter().filter(|o| o.body == name).map(|o| format!("{} {:+.1}% ({})", o.measure, o.off * 100.0, o.seen)).collect();
        text += &format!("; known off on the nearest body measured there ({name}): {}", rows.join(", "));
    }
    if text.len() > MAX_LIMITS_NOTE {
        let mut end = MAX_LIMITS_NOTE - 3;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text += "...";
    }
    Some(text)
}

/// The squareness a section may have (the field's own range, [`crate::caro::SQUARE`]).
const SQUARE: (f64, f64) = (2.0, 12.0);

/// The perimeter of the superellipse `|x/a|^p + |y/b|^p = 1` (half sizes `a`, `b`), from 2,000
/// steps a quadrant of `x = a cos^(2/p) θ, y = b sin^(2/p) θ` (research A13 counted it the same
/// way). Deterministic: [`dmath`] only.
pub fn perimeter(a: f64, b: f64, p: f64) -> f64 {
    const STEPS: usize = 2000;
    let power = |c: f64| if c <= 0.0 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(c) * 2.0 / p) };
    let point = |i: usize| {
        let (s, c) = dmath::sin_cos_f64(i as f64 / STEPS as f64 * dmath::PI / 2.0);
        [a * power(c), b * power(s)]
    };
    let mut total = 0.0;
    let mut last = point(0);
    for i in 1..=STEPS {
        let next = point(i);
        let (dx, dy) = (next[0] - last[0], next[1] - last[1]);
        total += (dx * dx + dy * dy).sqrt();
        last = next;
    }
    4.0 * total
}

/// The squareness whose perimeter is `girth` round a section `a` and `b` across (half sizes),
/// held to the field's range: 2 when even an ellipse is longer round (the girth then comes out
/// over), 12 when no shape within the range is long enough (it comes out short). By halving.
pub fn squareness(a: f64, b: f64, girth: f64) -> f64 {
    let (mut lo, mut hi) = SQUARE;
    if perimeter(a, b, lo) >= girth {
        return lo;
    }
    if perimeter(a, b, hi) <= girth {
        return hi;
    }
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if perimeter(a, b, mid) < girth {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// The tape round the seat's two thighs' tops (FABRICA.md, "The pelvis and the thighs, derived",
/// point 5): each reaches from `inner` off the middle line out to `out`, is `deep` deep (half
/// sizes) and of squareness `p`. The hull of two equal convex shapes side by side is one's
/// perimeter and twice the distance between their middles: `P((out − inner)/2, deep, p) + 2(out +
/// inner)`.
pub fn seat_hull(out: f64, inner: f64, deep: f64, p: f64) -> f64 {
    perimeter((out - inner) / 2.0, deep, p) + 2.0 * (out + inner)
}

/// By how much of the buttock girth the seat's tape reads over it (FABRICA.md, "The pelvis and the
/// thighs, derived", point 5): 0 where a squareness of the field's range makes the tops' hull the
/// girth, and where even an ellipse's is longer round, `(seat_hull(H, x, S, 2) − G_b)/G_b` (`H` half
/// the hip breadth, `x` the tops' inner side at the seat, `S` half the buttock depth). There the
/// girth gives, not the breadth or the depth: the hull is least at squareness 2 for a given
/// breadth and depth, and making it the girth by the breadth or the depth costs about 1.8 or 2.2
/// times the share in that measure, whose tolerance is half the girth's. Over review 4's grid it
/// is above 0 on 1,693 of 4,476 bodies, 462 of them held, and at most 1.904% held (a short heavy
/// man with `waist` +3), 2.302% outside.
pub fn seat_excess(body: &Body) -> f64 {
    let m = |name: &str| body.dimension(name).unwrap_or(0.0) / 1000.0;
    let inner = seat_inner(m("crotch_height"), m("buttock_height"), &SHAPING);
    let girth = m("buttock_circumference");
    ((seat_hull(m("hip_breadth") / 2.0, inner, m("buttock_depth") / 2.0, SQUARE.0) - girth) / girth).max(0.0)
}

/// The thighs' inner side at the seat, off the middle line (FABRICA.md, "The pelvis and the
/// thighs, derived", point 4): a line parallel to the thigh's bone, [`THIGH_PARTING`] off the
/// middle line at the measured crotch.
fn seat_inner(crotch: f64, seat: f64, shaping: &Shaping) -> f64 {
    THIGH_PARTING + (crotch - seat) * dmath::tan_f64(shaping.legs * dmath::PI / 180.0)
}

/// The other half size of an ellipse that is `girth` round and `a` across one way (by halving
/// over [`perimeter`]): what a limb is deep when it cannot be as broad as a circle of its girth.
pub fn other_half(a: f64, girth: f64) -> f64 {
    other_half_of(a, girth, 2.0)
}

/// The other half size of a superellipse of squareness `p` that is `girth` round and `a` across.
pub fn other_half_of(a: f64, girth: f64, p: f64) -> f64 {
    let (mut lo, mut hi) = (a * 0.05, a * 8.0);
    for _ in 0..50 {
        let mid = (lo + hi) / 2.0;
        if perimeter(a, mid, p) < girth {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// Where a station's sizes come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Fitted to these dimensions of the survey, at the height it measured them at.
    Measured(&'static [&'static str]),
    /// The engine's own estimate, with the rule that makes it.
    Estimate(&'static str),
}

/// One section on a bone: `t` along it (0 its head, 1 its tail), its half breadth (toward the
/// bone's side) and half depth (across), metres, and what they come from.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub what: &'static str,
    pub t: f64,
    pub half: [f64; 2],
    pub from: Source,
    /// What else the section says (DISTANCE_FIELDS.md 7.12): a depth behind unlike the one in
    /// front, a middle off the bone, a squareness of its own.
    pub form: Form,
}

/// A section's words past its breadth and depth (DISTANCE_FIELDS.md 7.12), as a person uses them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    /// The half depth behind, metres, when it is not the one in front.
    pub back: Option<f64>,
    /// Where the section's middle sits off the bone, metres: toward its side and across (front).
    pub offset: [f64; 2],
    /// Its own squareness, when it is not its bone's.
    pub square: Option<f64>,
}

impl Form {
    /// A section centred on its bone, as deep behind as in front, as square as its bone.
    pub const PLAIN: Form = Form { back: None, offset: [0.0, 0.0], square: None };
}

/// A named place a bone keeps through its meshing (an anchor for the detail of later slices).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: &'static str,
    pub at: f64,
    /// The direction across the bone: `[toward its side, across]`.
    pub side: [f64; 2],
}

/// One bone of a person, as the shape `body` takes it. A bone named `*_l` is mirrored to its
/// `*_r` twin across the middle line.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: &'static str,
    pub parent: Option<&'static str>,
    pub head: [f64; 3],
    pub tail: [f64; 3],
    pub side: Option<[f64; 3]>,
    /// The squareness of every section on it (the field takes one a bone).
    pub square: f64,
    /// Why that squareness.
    pub square_from: Source,
    pub stations: Vec<Station>,
    pub places: Vec<Place>,
}

/// What a mesh is measured as at a mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Read {
    Breadth,
    Depth,
    Girth,
    /// A length (a height, a reach).
    Length,
}

/// Where and how a mesh is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gauge {
    /// The curve across the middle line of the level cut at this height.
    Level(f32),
    /// The curve round the point `at` of the cut square to `axis` (a limb's girth).
    Across { at: [f32; 3], axis: [f32; 3], toward: [f32; 3] },
    /// The mesh's height from its lowest to its highest point.
    Stature,
    /// Where the legs part: the highest level from this one down at which nothing of the mesh
    /// crosses the middle line.
    Parting(f32),
    /// Genuine mesh-derived crotch parting height: sweeps all triangle intersections with the
    /// sagittal midline `x = 0` downward from `y_hi` (mid-trunk, stature-derived) without reading
    /// back `crotch_height`, returning the exact continuous lowest `y` of the contiguous trunk
    /// midline silhouette above `y_lo`.
    MeshCrotch { y_lo: f32, y_hi: f32 },
    /// The farthest the mesh reaches from `from` along `dir`.
    Reach { from: [f32; 3], dir: [f32; 3] },
    /// Genuine mesh-derived arm span from shoulder joint `from`: true 3D Euclidean distance to the
    /// farthest mesh vertex strictly lateral of the torso and flared lower-leg cone
    /// (`p[0] >= min_x + (y_hip - p[1]).max(0.0) * leg_flare`) and above `y_lo`, without reading
    /// back the rig's fingertip coordinates or direction.
    MeshArmSpan { from: [f32; 3], min_x: f32, y_lo: f32, y_hip: f32, leg_flare: f32 },
    /// The greatest of what is read off the curve across the middle line between two levels (the
    /// survey's hip breadth, head breadth and head length are each the greatest there is).
    Most { lo: f32, hi: f32 },
    /// The greatest of what is read off the curve across the middle line between two levels (its
    /// breadth for the shoulders' breadth, its girth for the shoulders' girth), on the same body
    /// built with its arms hanging, as the survey measured it.
    Hanging { lo: f32, hi: f32 },
    /// From `top` down a millimetre at a time: first to where the curve across the middle line is
    /// longer round than `girth`, then on to where it is again no longer round than that; read is
    /// `top` less that level (the head's height down to where the cut is only the neck again).
    Until { top: f32, girth: f32 },
    /// The length of the cut of the middle plane (x = 0) under the level `below`; `behind`, only
    /// of its part behind (−Z of) the cut's lowest point (the survey's crotch lengths are tapes
    /// in that plane from the front or the back of the waist down through the crotch).
    Sagittal { below: f32, behind: bool },
    /// The extent along `axis` (0 x, 1 y, 2 z) of the vertices inside the box `lo` to `hi`.
    Extent { lo: [f32; 3], hi: [f32; 3], axis: usize },
    /// How far the curve across the middle line at the level `at` reaches past the one at `from`:
    /// behind (−Z) when `back`, else in front (+Z). Negative when it reaches less far.
    Proud { at: f32, from: f32, back: bool },
}

/// One measure of a person's mesh: what, against which of the body's numbers (metres), how,
/// and the tolerance (least and most share off) it is held to.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub what: &'static str,
    pub dimension: &'static str,
    pub want: f32,
    pub read: Read,
    pub gauge: Gauge,
    pub tolerance: (f32, f32),
}

/// A length is held to 1%, a girth to 2% (the brief of 2026-11-28).
pub const LENGTH_TOLERANCE: f32 = 0.01;
/// A length is held to no less than this, metres: a sixth of the cell, which is how far inside a
/// curved surface the mesher puts its vertices at most (seen: 2.3 mm on a head of 19 cm).
pub const LENGTH_FLOOR: f32 = 0.0025;
pub const GIRTH_TOLERANCE: f32 = 0.02;
/// The chest's girth is held from 17% short to none over: research A13 found that no outline as
/// broad and as deep as the survey's chest is as far round as its chest girth for most men (the
/// tape bridges the shoulder blades and the muscles to the arms, and the calipers do not), and
/// says not to fit one; the old figure holds the same.
pub const CHEST_GIRTH_TOLERANCE: (f32, f32) = (-0.17, 0.0);
/// The shoulders' breadth across the deltoids (arms hanging) is held from 1% narrow to 4.5% wide: the
/// frame puts each shoulder joint straight under its acromion, and from there down the arm is as
/// round as its flexed biceps, so its outer side, not the shoulder's muscle, is the widest (2 to
/// 3.5% over on the four named bodies, 4.05% at most on forty).
pub const SHOULDER_TOLERANCE: (f32, f32) = (-0.01, 0.045);
/// The ankle's girth is held from 2% short to 9.5% over (it was 6% before the merge below): it is taken 3 cm above the joint with the
/// foot, which takes the body's whole join width (its bend is near a right angle), and the join
/// swells it there by 2 to 5.5% on the four named bodies, and by up to 7.4% on short bodies
/// of forty, whose shins are shorter while the join's width is not. The station is not moved to hide it.
/// Since the working line was merged (2026-12-05) it reads up to 9.04% on the forty: held to 9.5%
/// (9.28% since the draw builds its body 0, the shortest woman drawn again at build -1.30).
/// The cause, found by switching each merged change off alone (forty bodies each time): 7.3's
/// eased hold of the gauge charges the bone's divisor `L` with `3g/2` for `g` (`05dad4a1`, which
/// its proof needs), so a tapering shin's whole field is weaker and the foot's join reaches out
/// further; with `g` again the ankle reads 7.30%. The eased hold itself (9.22%), the seams' softer
/// widths (9.04%), the tapering joints' width (`f83ea6e6`, 9.04%) and the mesher's placement of
/// vertices (`5ab0e360`, 9.04%) do not move it; the normals (`b7b83118`) move no vertex.
pub const ANKLE_TOLERANCE: (f32, f32) = (-0.02, 0.095);
/// Where the legs part is held from 2.5% low to 1% high: a section is centred on its bone, and a
/// woman's thighs' tops, centred on hip joints nearer the middle than half her hip breadth,
/// overlap at the seat, so their join reaches a little under the trunk's end at the crotch.
/// Since the working line's merge (2026-12-05) one body of forty reads 2.62% low: held to 3%. The
/// cause is the ankle's (7.3's `L` charged `3g/2`): with `g` again it reads 1.96% low.
pub const CROTCH_TOLERANCE: (f32, f32) = (-0.03, 0.01);
/// The waist's and the chest's breadth and depth are held to 2%: each is taken at a joint where two
/// bones' ends are level, and the join's width rises from nothing there by 5 mm a centimetre, which
/// swelled them by up to 1.7% on forty bodies. After the working line's merge (2026-12-05) the
/// chest's depth read 2.27% (its cause not separated); with
/// DISTANCE_FIELDS.md 7.13's divisor local to a bone's pieces the most is 1.49% (the waist's
/// depth), so 2% holds again.
pub const JOINT_LENGTH_TOLERANCE: f32 = 0.02;
/// The chest breadth's tolerance on `forma` ([`Homo::forma_marks`]), against the breadth
/// FORM_MEND 2.2's rule computes for the body (`forma::chest_rule`), not the caliper's.
pub const CHEST_RULE_TOLERANCE: f32 = 0.03;
/// What the chest breadth's mark on `forma` is held to ([`CHEST_RULE_TOLERANCE`]).
pub const CHEST_RULE_DIMENSION: &str = "chest breadth by FORM_MEND 2.2's rule (from chest_depth, chest_circumference and the waist's exponent; never under chest_breadth)";
/// The arm to the fingertip is held from 1.5% short to 1% long: a station is at most twice its
/// bone's length out, so the mitten ends short of the fingertip on a hand long for its palm.
pub const ARM_TOLERANCE: (f32, f32) = (-0.015, 0.01);
/// The wrist's girth is held from 2% short to 3% over: it is taken at the joint with the hand, where
/// the two bones run straight on and the join's width rises from nothing by 5 mm a centimetre
/// (up to 2.7% over on forty bodies). The station is not moved to hide it.
pub const WRIST_TOLERANCE: (f32, f32) = (-0.02, 0.03);

/// A person: its bones with their stations, how it is posed, and its smoothing width.
#[derive(Clone, Debug)]
pub struct Homo {
    pub bones: Vec<Bone>,
    pub smooth: f64,
    /// The posed frame of joints, and how far the pose lowered it.
    pub frame: Frame,
    pub drop: f64,
    pub shaping: Shaping,
    body: Body,
}

/// The human plan's data (FABRICA, "Features at the nodes", section 2, "What the plan declares";
/// build item 3): a mirror across X = 0 whose names pair by the endings `_l` and `_r`. Its
/// features, digit chains and orders are empty here: the face's features, from a person's own
/// numbers, are [`facies::plan_for`]'s (build item 5); the fingers' are [`manus`]'s (build item
/// 23); the toes' are [`pes`]'s (build item 24).
pub fn plan() -> crate::nervus::planum::Plan {
    use crate::nervus::planum::{Plan, Symmetry};
    Plan { symmetry: Symmetry::Mirror { normal: [1.0, 0.0, 0.0], sides: ["_l".to_owned(), "_r".to_owned()] }, chains: Vec::new(), features: Vec::new(), orders: Vec::new(), rows: None }
}

pub mod caput;
pub mod facies;
pub mod forma;
pub mod hand_envelope;
pub mod junctura;
pub mod loop_control;
pub mod manus;
pub mod opt_sweep;
pub mod pes;
pub mod plan_data;
pub mod plausibility;
pub mod tier_lod;
pub mod topo_skin;
pub mod vestigium;

/// Why the person's plan was not made: the face's numbers, the fingers' or the toes'.
#[derive(Clone, Debug, PartialEq)]
pub enum PlanRefused {
    Face(facies::Refused),
    Hand(manus::Refused),
    Foot(pes::Refused),
}

impl std::fmt::Display for PlanRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanRefused::Face(r) => write!(f, "the person's face: {r}"),
            PlanRefused::Hand(r) => write!(f, "the person's fingers: {r}"),
            PlanRefused::Foot(r) => write!(f, "the person's toes: {r}"),
        }
    }
}

/// The human plan with the person's own face ([`facies::plan_for`]), fingers
/// ([`manus::Hand::of`]: the left hand's digit chain and webs, the right's their mirror twins;
/// the thumb and web 1 placed by section 12, the thickness stated as owed on each hand's numbers)
/// and toes ([`pes::Foot::of`]: the left foot's heel and ball features and toe chain, the right's
/// their mirror twins; section 12, "The toes, placed").
pub fn plan_for(man: &Homo) -> Result<crate::nervus::planum::Plan, PlanRefused> {
    let mut plan = facies::plan_for(man).map_err(PlanRefused::Face)?;
    let (chain, webs) = manus::Hand::of(man).map_err(PlanRefused::Hand)?.plan_parts();
    plan.features.push(webs);
    plan.chains.push(chain);
    if !pes::left_out() {
        let (toes, [heel, ball]) = pes::Foot::of(man).map_err(PlanRefused::Foot)?.plan_parts();
        plan.features.extend([heel, ball]);
        plan.chains.push(toes);
    }
    Ok(plan)
}

/// A point of a frame.
fn at(frame: &Frame, joint: Joint) -> [f64; 3] {
    frame.at(joint)
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn f3(p: [f64; 3]) -> [f32; 3] {
    p.map(|v| v as f32)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Gaps a station keeps from its neighbours, as a share of its bone.
const GAP: f64 = 0.02;

/// The share of the waist's section the trunk under the waist is given (FABRICA.md, "The pelvis
/// and the thighs, derived", the short room): the room from the waist down to the measured
/// crotch, less the stations' spacing, over the waist's least half size, at most 1. Under 1 the
/// column of the waist's section does not fit and the hips are a column of this share of it.
fn low_trunk_shrink(body: &Body, shaping: &Shaping) -> f64 {
    let straight = body.frame();
    let frame = straight.spread(shaping.arms, shaping.legs);
    let drop = straight.at(Joint::Pelvis)[1] - frame.at(Joint::Pelvis)[1];
    let m = |name: &str| body.dimension(name).unwrap_or(0.0) / 1000.0;
    let (pelvis, waist) = (at(&frame, Joint::Pelvis), at(&frame, Joint::Waist));
    let waist_m = (m("waist_breadth") / 2.0).min(m("waist_depth") / 2.0);
    let room_down = (waist[1] - (m("crotch_height") - drop)) - 4.0 * GAP * (waist[1] - pelvis[1]);
    (room_down / waist_m).min(1.0)
}

/// Whether a body is in the short room at the shape's own pose and join ([`SHAPING`]): the
/// room under its waist is shorter than the waist's least half size and the stations' spacing,
/// the same test the shaping makes (FABRICA.md, "The pelvis and the thighs, derived"). There the
/// spine's level cap can pass the crotch and the legs part lower than derived: a known fault, so
/// such a body is never [`held`], and its note names the short room's worst known miss.
pub fn in_short_room(body: &Body) -> bool {
    low_trunk_shrink(body, &SHAPING) < 1.0
}

impl Homo {
    /// The person a body makes, posed as `shaping` says.
    pub fn new(body: &Body, shaping: &Shaping) -> Homo {
        let straight = body.frame();
        let frame = straight.spread(shaping.arms, shaping.legs);
        let drop = straight.at(Joint::Pelvis)[1] - frame.at(Joint::Pelvis)[1];
        let m = |name: &str| body.dimension(name).unwrap_or(0.0) / 1000.0;
        let round = |name: &str| m(name) / (2.0 * dmath::PI);
        // A height the survey measured, on the posed figure.
        let h = |name: &str| m(name) - drop;
        let (l, s) = (Side::Left, &frame);
        let mut bones = Vec::new();
        // A share along a bone of the straight figure at a height the survey measured (a limb
        // keeps its shares when it is turned out).
        let share = |head: Joint, tail: Joint, y: f64| {
            let (a, b) = (straight.at(head)[1], straight.at(tail)[1]);
            (a - y) / (a - b)
        };
        // A share along a level bone of the posed figure.
        let up = |head: Joint, tail: Joint, y: f64| (y - at(s, head)[1]) / (at(s, tail)[1] - at(s, head)[1]);

        bones.push(Bone { name: "root", parent: None, head: [0.0; 3], tail: [0.0; 3], side: None, square: 2.0, square_from: Source::Estimate("no flesh"), stations: Vec::new(), places: Vec::new() });

        // The trunk: three bones up the spine's line, the sections of the hips, the waist and
        // the chest where the survey measured them.
        let (hip_a, seat_b) = (m("hip_breadth") / 2.0, m("buttock_depth") / 2.0);
        let (waist_a, waist_b) = (m("waist_breadth") / 2.0, m("waist_depth") / 2.0);
        let (chest_a, chest_b) = (m("chest_breadth") / 2.0, m("chest_depth") / 2.0);
        let p_waist = squareness(waist_a, waist_b, m("waist_circumference"));
        let (pelvis, waist, chest, neck) = (at(s, Joint::Pelvis), at(s, Joint::Waist), at(s, Joint::Chest), at(s, Joint::Neck));
        // Under the waist the trunk is a column as broad as the hips, whose rounded end (as long
        // as its least half size) reaches down to the measured crotch; at the seat the two thighs'
        // tops are the hips (below). (A section much smaller than its neighbour on a bone, or of
        // other proportions, makes that bone's field a weak bound of its distance, `L` large, which
        // the join of the parts reads as near: every surface round it swelled by up to the join's
        // width. So no bone here steps in size or in proportion: the crotch is not a station.)
        // (FABRICA.md, "The pelvis and the thighs, derived": the trunk under the waist is a
        // column of the waist's own section, so its divisor is 1, and its rounded end, as long as
        // the section's least half size, ends at the measured crotch on the middle line.)
        let shrink = low_trunk_shrink(body, shaping);
        let low = [waist_a * shrink, waist_b * shrink];
        let t_low = up(Joint::Pelvis, Joint::Waist, h("crotch_height") + low[0].min(low[1])).clamp(-1.0, 1.0 - 4.0 * GAP);
        // (The short room, FABRICA.md: where the room under the waist is shorter than the waist's
        // least half size, any section that is the waist's at the waist and ends at the crotch
        // steps, `L` over 1.8; so the hips are then a column of the smaller section all along,
        // and the waist's section is the spine's first station alone.)
        let top = if shrink < 1.0 {
            Station { what: "waist", t: 1.0, half: low, from: Source::Estimate("the low trunk's section: the room under the waist is shorter than its least half size"), form: Form::PLAIN }
        } else {
            Station { what: "waist", t: 1.0, half: [waist_a, waist_b], from: Source::Measured(&["waist_height_omphalion", "waist_breadth", "waist_depth", "waist_circumference"]), form: Form::PLAIN }
        };
        bones.push(Bone {
            name: "hips",
            parent: Some("root"),
            head: pelvis,
            tail: waist,
            side: None,
            square: p_waist,
            square_from: Source::Estimate("the waist's"),
            stations: vec![Station { what: "low trunk", t: t_low, half: low, from: Source::Measured(&["waist_breadth", "waist_depth", "crotch_height"]), form: Form::PLAIN }, top],
            places: Vec::new(),
        });
        // On short-room bodies (`shrink < 1.0`), lift the spine's waist station so its rounded
        // lower cap ends cleanly above `crotch_height` (by at least `1.25 * smooth` so the spine
        // never enters the pelvis-thigh smooth join below the crotch), and widen the lifted waist
        // station by the exact superellipsoid cap factor `s = (m_w^2 + h^2) / (2 m_w h)` so the
        // cross-section at `waist_height_omphalion` still hits `[waist_a, waist_b]` accurately.
        // Non-short-room bodies (`shrink == 1.0`) stay bit-for-bit unchanged.
        let (t_spine_waist, spine_waist_half) = if shrink < 1.0 {
            let waist_m = waist_a.min(waist_b);
            let clear = (4.0 * GAP * (waist[1] - pelvis[1])).max(f64::from(shaping.smooth) * 1.50);
            let y_cap = h("crotch_height") + clear;
            let room_h = (waist[1] - y_cap).max(0.35 * waist_m);
            let s_cap = if room_h < waist_m {
                ((waist_m * waist_m + room_h * room_h) / (2.0 * waist_m * room_h)).min(1.04)
            } else {
                1.0
            };
            let y_spine0 = (y_cap + waist_m * s_cap).max(waist[1]);
            let t0 = up(Joint::Waist, Joint::Chest, y_spine0).clamp(0.0, 1.0 - 4.0 * GAP);
            (t0, [waist_a * s_cap, waist_b * s_cap])
        } else {
            (0.0, [waist_a, waist_b])
        };
        bones.push(Bone {
            name: "spine",
            parent: Some("hips"),
            head: waist,
            tail: chest,
            side: None,
            square: p_waist,
            square_from: Source::Measured(&["waist_breadth", "waist_depth", "waist_circumference"]),
            stations: vec![
                Station { what: "waist", t: t_spine_waist, half: spine_waist_half, from: Source::Measured(&["waist_height_omphalion", "waist_breadth", "waist_depth", "waist_circumference"]), form: Form::PLAIN },
                Station { what: "chest", t: 1.0, half: [chest_a, chest_b], from: Source::Measured(&["chest_height", "chest_breadth", "chest_depth"]), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        let neck_base = round("neck_circumference_base");
        let shoulder = at(s, Joint::Shoulder(l));
        let mut upper = vec![Station { what: "chest", t: 0.0, half: [chest_a, chest_b], from: Source::Measured(&["chest_height", "chest_breadth", "chest_depth"]), form: Form::PLAIN }];
        let t_axilla = up(Joint::Chest, Joint::Neck, h("axilla_height"));
        let t_shoulder = up(Joint::Chest, Joint::Neck, shoulder[1]);
        if t_axilla > GAP && t_axilla < t_shoulder - GAP {
            upper.push(Station { what: "armpit", t: t_axilla, half: [chest_a, chest_b * 0.97], from: Source::Estimate("as broad as the chest and 0.97 as deep, at the measured axilla height"), form: Form::PLAIN });
        }
        upper.push(Station { what: "shoulders", t: t_shoulder.clamp(2.0 * GAP, 1.0 - 2.0 * GAP), half: [chest_a * 0.88, chest_b * 0.85], from: Source::Estimate("0.88 of the chest's breadth and 0.85 of its depth at the shoulder joints' height"), form: Form::PLAIN });
        upper.push(Station { what: "neck base", t: 1.0, half: [neck_base * 1.04, neck_base * 0.96], from: Source::Estimate("the base of the neck's girth as a circle, 1.04 across and 0.96 deep (the old figure's)"), form: Form::PLAIN });
        bones.push(Bone { name: "chest", parent: Some("spine"), head: chest, tail: neck, side: None, square: p_waist, square_from: Source::Estimate("the waist's: research A13 says no superellipse fits the survey's chest"), stations: upper, places: Vec::new() });

        // The neck and the head.
        let (head, vertex) = (at(s, Joint::Head), at(s, Joint::Vertex));
        let neck_r = round("neck_circumference");
        let t_neck = 0.3;
        bones.push(Bone {
            name: "neck",
            parent: Some("chest"),
            head: neck,
            tail: head,
            side: None,
            square: 2.0,
            square_from: Source::Estimate("round"),
            stations: vec![
                Station { what: "neck base", t: 0.0, half: [neck_base * 1.04, neck_base * 0.96], from: Source::Estimate("as the chest's last"), form: Form::PLAIN },
                Station { what: "neck", t: t_neck, half: [neck_r, neck_r], from: Source::Measured(&["neck_circumference"]), form: Form::PLAIN },
                Station { what: "under the skull", t: 1.0, half: [neck_r * 0.98, neck_r * 0.98], from: Source::Estimate("0.98 of the neck's girth (the old figure's)"), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        let (head_a, head_b) = (m("head_breadth") / 2.0, m("head_length") / 2.0);
        let p_head = squareness(head_a, head_b, m("head_circumference"));
        let head_length = vertex[1] - head[1];
        // The skull's rounded top is its last station's cap, as long as that section's least
        // half size: so the last station is that far under the vertex. Its widest is a quarter
        // of the way from the ear to the top (the engine's own), and under it the skull narrows
        // into the neck at the ear's height.
        let t_dome = 1.0 - head_a.min(head_b) / head_length;
        let t_widest = (0.25f64).min(t_dome - GAP);
        bones.push(Bone {
            name: "head",
            parent: Some("neck"),
            head,
            tail: vertex,
            side: None,
            square: p_head,
            square_from: Source::Measured(&["head_breadth", "head_length", "head_circumference"]),
            stations: vec![
                Station { what: "under the skull", t: 0.0, half: [neck_r * 0.9, neck_r * 0.9], from: Source::Estimate("0.9 of the neck's girth at the ear's height (the head's flesh, nearer the neck's measured girth, swelled it by the join)"), form: Form::PLAIN },
                Station { what: "head", t: t_widest, half: [head_a, head_b], from: Source::Measured(&["head_breadth", "head_length", "head_circumference"]), form: Form::PLAIN },
                Station { what: "crown", t: t_dome, half: [head_a * 0.995, head_b * 0.995], from: Source::Estimate("the widest again, its rounded end reaching the vertex"), form: Form::PLAIN },
            ],
            // The face, for the slice that sculpts one: forward of the ear's height.
            places: vec![Place { name: "face", at: 0.0, side: [0.0, -1.0] }],
        });

        // The collar bone, from the top of the breastbone to the shoulder joint: the top of the
        // shoulder over its joint is the measured acromion and a centimetre of skin.
        let notch = [neck_base * 0.4, h("suprasternale_height"), 0.0];
        let shoulder_top = (h("acromial_height") - shoulder[1] + 0.01).max(0.02);
        let biceps_r = round("biceps_circumference_flexed");
        let front_back = biceps_r * 1.12;
        // How far the shoulder's muscle reaches out past its joint: half the breadth across the
        // deltoids less half the breadth between the acromions, under which the frame puts the
        // joints.
        let reach = ((m("bideltoid_breadth") - m("biacromial_breadth")) / 2.0).max(0.0);
        let deltoid = reach.clamp(0.6 * biceps_r, 1.3 * biceps_r);
        // Nothing reaches out past the measured deltoids (review 2 of the person: on thin, tall
        // bodies the survey's deltoids reach a centimetre past the acromion, under the 0.6 of the
        // biceps the section above is held to, and the shoulders read 11% broad): the collar
        // bone's rounded end, as long as its end section's least half size, ends at that reach
        // (its last station moved in toward its head by what the cap would overrun), and the
        // shoulder's section is only that deep on its outer side (its depth behind).
        let collar_end = [front_back, shoulder_top.min(deltoid)];
        let collar_long = length(sub(shoulder, notch));
        let t_collar = (1.0 + (reach - collar_end[0].min(collar_end[1])) / collar_long).min(1.0);
        // (The outer side is never thinner than [`SHOULDER_OUTER_LEAST`] of the biceps' radius:
        // with traits at their limits the corpus accepts deltoids narrower than the acromions,
        // a reach of nothing or less, which no shoulder has and a section may not be.)
        let outer_depth = reach.max(SHOULDER_OUTER_LEAST * biceps_r);
        let outer = if outer_depth < deltoid { Form { back: Some(outer_depth), ..Form::PLAIN } } else { Form::PLAIN };
        bones.push(Bone {
            name: "clavicle_l",
            parent: Some("chest"),
            head: notch,
            tail: shoulder,
            side: None,
            square: 2.0,
            square_from: Source::Estimate("round"),
            stations: vec![
                Station { what: "collar", t: 0.0, half: [front_back * 0.8, (h("cervicale_height") - 0.02 - notch[1]).max(0.02)], from: Source::Estimate("its top 2 cm under the cervicale, 0.9 of the arm's depth front to back"), form: Form::PLAIN },
                Station { what: "shoulder", t: t_collar, half: collar_end, from: Source::Measured(&["acromial_height", "bideltoid_breadth", "biacromial_breadth"]), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });

        // The arm, the hand a mitten. Each limb's breadth is front to back (`side` +Z, the
        // thumb forward), its depth in the plane it is turned out in.
        let (elbow, wrist, knuckle) = (at(s, Joint::Elbow(l)), at(s, Joint::Wrist(l)), at(s, Joint::Knuckle(l)));
        let fore_r = round("forearm_circumference_flexed");
        let wrist_k = m("wrist_circumference") / perimeter(1.16, 0.84, 2.0);
        let elbow_r = fore_r * 0.92;
        let forward = Some([0.0, 0.0, 1.0]);
        bones.push(Bone {
            name: "upperarm_l",
            parent: Some("clavicle_l"),
            head: shoulder,
            tail: elbow,
            side: forward,
            square: 2.0,
            square_from: Source::Estimate("an ellipse"),
            stations: vec![
                Station { what: "shoulder", t: 0.0, half: [front_back, deltoid], from: Source::Measured(&["bideltoid_breadth", "biacromial_breadth"]), form: outer },
                Station { what: "upper arm", t: 0.45, half: [biceps_r, biceps_r], from: Source::Measured(&["biceps_circumference_flexed"]), form: Form::PLAIN },
                Station { what: "elbow", t: 1.0, half: [elbow_r, elbow_r], from: Source::Estimate("0.92 of the forearm's girth (the old figure's)"), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        bones.push(Bone {
            name: "forearm_l",
            parent: Some("upperarm_l"),
            head: elbow,
            tail: wrist,
            side: forward,
            square: 2.0,
            square_from: Source::Estimate("an ellipse"),
            stations: vec![
                Station { what: "elbow", t: 0.0, half: [elbow_r, elbow_r], from: Source::Estimate("as the upper arm's last"), form: Form::PLAIN },
                Station { what: "forearm", t: 0.25, half: [fore_r, fore_r], from: Source::Measured(&["forearm_circumference_flexed"]), form: Form::PLAIN },
                Station { what: "wrist, a little before", t: 0.85, half: [wrist_k * 1.16, wrist_k * 0.84], from: Source::Estimate("as the wrist: the wrist a short even neck, not a groove the mesher fills"), form: Form::PLAIN },
                Station { what: "wrist", t: 1.0, half: [wrist_k * 1.16, wrist_k * 0.84], from: Source::Measured(&["wrist_circumference"]), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        let hand_long = length(sub(knuckle, wrist));
        let (palm_a, hand_len) = (m("hand_breadth") / 2.0, m("hand_length"));
        let palm_b = other_half(palm_a, m("hand_circumference"));
        let (tip_a, tip_b) = (palm_a * 0.8, palm_b * 0.6);
        let t_tip = ((hand_len - tip_a.min(tip_b)) / hand_long).clamp(1.0 + GAP, 2.0);
        bones.push(Bone {
            name: "hand_l",
            parent: Some("forearm_l"),
            head: wrist,
            tail: knuckle,
            side: forward,
            square: 2.0,
            square_from: Source::Estimate("an ellipse"),
            stations: vec![
                Station { what: "wrist", t: 0.0, half: [wrist_k * 1.16, wrist_k * 0.84], from: Source::Measured(&["wrist_circumference"]), form: Form::PLAIN },
                Station { what: "wrist, a fifth on", t: 0.2, half: [wrist_k * 1.16, wrist_k * 0.84], from: Source::Estimate("as the wrist: a hand that widened from the wrist made a groove at the joint, which the mesher fills (2.5% over)"), form: Form::PLAIN },
                Station { what: "knuckles", t: 1.0, half: [palm_a, palm_b], from: Source::Measured(&["hand_breadth", "hand_circumference"]), form: Form::PLAIN },
                Station { what: "fingertips", t: t_tip, half: [tip_a, tip_b], from: Source::Estimate("0.8 of the palm across and 0.6 as thick, its end at the measured hand length (at most twice the palm's length out)"), form: Form::PLAIN },
            ],
            // (Across the hand is toward the body for an arm turned out, the palm's side.)
            places: vec![Place { name: "palm", at: 0.5, side: [0.0, 1.0] }, Place { name: "fingertip", at: t_tip, side: [1.0, 0.0] }],
        });

        // The leg. Two thighs lie side by side within the hips' breadth: where the survey took
        // the thigh's girth (the gluteal furrow, taken 1 cm under the crotch: the engine's own) each is as broad as the room from a finger's breadth off the middle line to
        // the hips' side leaves, centred on its bone, and as deep as its girth then needs.
        let (hip, knee, ankle) = (at(s, Joint::Hip(l)), at(s, Joint::Knee(l)), at(s, Joint::Ankle(l)));
        // At the seat the two thighs' tops are the hips: each reaches from its joint out to the
        // measured hip breadth and is as deep as the seat, and the tape round both (the hull of
        // two equal shapes side by side is one's perimeter and twice the distance between them)
        // is the measured buttock girth, which gives the thigh its squareness.
        let thigh_r = round("thigh_circumference");
        let (hip_x, hip_y) = (straight.at(Joint::Hip(l))[0], straight.at(Joint::Hip(l))[1]);
        // (The thigh leans out with the legs: at a height under its joint its bone is out from
        // the joint, and a section square to it reaches across by its half breadth over the
        // lean's cosine.)
        let lean = dmath::cos_f64(shaping.legs * dmath::PI / 180.0);
        let tan = dmath::tan_f64(shaping.legs * dmath::PI / 180.0);
        let bone_x = |y: f64| hip_x + (hip_y - y).max(0.0) * tan;
        // The thigh's inner side (FABRICA.md, "The pelvis and the thighs, derived"): a line
        // parallel to its bone, `THIGH_PARTING` off the middle line at the measured crotch.
        let inner = |y: f64| THIGH_PARTING + (m("crotch_height") - y) * tan;
        // At the seat each thigh's top reaches from its inner side out to the hips' side and is
        // as deep as the seat; the tape round both (the hull of two equal shapes side by side is
        // one's perimeter and twice the distance between their middles) is the buttock girth,
        // which gives the top its squareness.
        let y_seat = m("buttock_height");
        let (seat_in, seat_bone) = (inner(y_seat), bone_x(y_seat));
        let seat_half = (hip_a - seat_in) / 2.0;
        let seat_mid = (hip_a + seat_in) / 2.0;
        let top = [seat_half * lean, seat_b];
        let top_form = Form { back: None, offset: [(seat_mid - seat_bone) * lean, 0.0], square: None };
        let p_thigh = squareness(seat_half, seat_b, m("buttock_circumference") - 4.0 * seat_mid);
        // At the furrow each thigh lies in the room from its inner side to 0.985 of the hips'
        // side, as broad as that room (at most as broad as a circle of its girth, at least 0.6 of
        // it) and as deep as its girth then needs. (0.985 and 0.6 are not derived: the engine's
        // own estimates, carried over from the old figure's thighs, `figure.rs` of 2026-11-17,
        // set while its level cuts were brought within 3% in breadth and depth and 5% in girth;
        // what either was chosen against beyond that is not recorded. FABRICA.md, "The pelvis
        // and the thighs, derived", point 5.)
        let y_furrow = m("crotch_height") - 0.01;
        let furrow_in = inner(y_furrow);
        let across = ((hip_a * 0.985 - furrow_in) / 2.0 * lean).clamp(0.6 * thigh_r, thigh_r);
        let deep = other_half_of(across, m("thigh_circumference"), p_thigh);
        let furrow_form = Form { back: None, offset: [(furrow_in + across / lean - bone_x(y_furrow)) * lean, 0.0], square: None };
        let under_form = Form { back: None, offset: [(top_form.offset[0] + furrow_form.offset[0]) / 2.0, 0.0], square: None };
        let ring = |girth: f64| girth / perimeter(1.0, 1.0, p_thigh);
        let lower_r = ring(m("lower_thigh_circumference"));
        let knee_r = lower_r * 0.93;
        let t_seat = share(Joint::Hip(l), Joint::Knee(l), m("buttock_height"));
        let t_furrow = share(Joint::Hip(l), Joint::Knee(l), m("crotch_height") - 0.01);
        let t_lower = share(Joint::Hip(l), Joint::Knee(l), m("knee_height_midpatella") + 0.06).clamp(t_furrow + GAP, 1.0 - GAP);
        bones.push(Bone {
            name: "thigh_l",
            parent: Some("hips"),
            head: hip,
            tail: knee,
            side: None,
            square: p_thigh,
            // (Where even an ellipse's tops are longer round than the buttock girth, the girth
            // gives: it reads over by `seat_excess`, FABRICA.md, point 5.)
            square_from: if seat_hull(hip_a, seat_in, seat_b, SQUARE.0) > m("buttock_circumference") {
                Source::Estimate("an ellipse: even an ellipse's tops are longer round than the buttock girth, which reads over by homo::seat_excess")
            } else {
                Source::Measured(&["buttock_circumference", "hip_breadth", "buttock_depth", "hip_spacing"])
            },
            stations: vec![
                Station { what: "hip joint", t: 0.0, half: top, from: Source::Estimate("as at the seat"), form: top_form },
                Station { what: "seat", t: t_seat.clamp(GAP, t_furrow - GAP), half: top, from: Source::Measured(&["buttock_height", "hip_breadth", "buttock_depth", "buttock_circumference"]), form: top_form },
                Station { what: "under the seat", t: (t_seat.clamp(GAP, t_furrow - GAP) + t_furrow) / 2.0, half: [(top[0] + across) / 2.0, (top[1] + deep) / 2.0], from: Source::Estimate("halfway between the seat and the furrow: the field eases breadth and proportion each on its own, and the depth between two stations as unlike as these rose 7% over both"), form: under_form },
                Station { what: "thigh", t: t_furrow, half: [across, deep], from: Source::Measured(&["thigh_circumference", "crotch_height", "hip_breadth"]), form: furrow_form },
                Station { what: "knee (lower thigh)", t: t_lower, half: [lower_r, lower_r], from: Source::Measured(&["lower_thigh_circumference", "knee_height_midpatella"]), form: Form::PLAIN },
                Station { what: "knee", t: 1.0, half: [knee_r, knee_r], from: Source::Estimate("0.93 of the lower thigh's girth (the old figure's)"), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        let (calf_r, ankle_r) = (round("calf_circumference"), round("ankle_circumference"));
        let malleoli = m("bimalleolar_breadth") / 2.0;
        bones.push(Bone {
            name: "shin_l",
            parent: Some("thigh_l"),
            head: knee,
            tail: ankle,
            side: None,
            square: 2.0,
            square_from: Source::Estimate("an ellipse"),
            stations: vec![
                Station { what: "knee", t: 0.0, half: [knee_r, knee_r], from: Source::Estimate("as the thigh's last"), form: Form::PLAIN },
                Station { what: "calf", t: 0.30, half: [calf_r, calf_r], from: Source::Measured(&["calf_circumference"]), form: Form::PLAIN },
                Station { what: "ankle", t: 0.92, half: [ankle_r, ankle_r], from: Source::Measured(&["ankle_circumference"]), form: Form::PLAIN },
                Station { what: "malleoli", t: 1.0, half: [malleoli, ankle_r * 0.95], from: Source::Measured(&["bimalleolar_breadth"]), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        // The foot: the instep on the foot's bone (ankle to ball), and a sole under it, heel
        // to toe on the ground, as deep at each station as it stands high, so that it lies flat.
        let (heel, ball, toe) = (at(s, Joint::Heel(l)), at(s, Joint::Ball(l)), at(s, Joint::Toe(l)));
        let (heel_a, ball_a) = (m("heel_breadth") / 2.0, m("foot_breadth_horizontal") / 2.0);
        let (heel_h, ball_h, toe_h) = (0.9 * heel_a, 0.018 * m("foot_length") / 0.27, 0.011 * m("foot_length") / 0.27);
        let toe_a = ball_a * 0.8;
        let sole_head = [heel[0], heel_h, heel[2] + heel_h.min(heel_a)];
        let sole_tail = [toe[0], toe_h, toe[2] - toe_h.min(toe_a)];
        let sole_long = sole_tail[2] - sole_head[2];
        let t_ball = ((ball[2] - sole_head[2]) / sole_long).clamp(GAP, 1.0 - GAP);
        let height_at = |t: f64| heel_h + (toe_h - heel_h) * t;
        bones.push(Bone {
            name: "foot_l",
            parent: Some("shin_l"),
            head: ankle,
            tail: ball,
            side: None,
            square: 2.0,
            square_from: Source::Estimate("an ellipse"),
            stations: vec![
                Station { what: "ankle", t: 0.0, half: [malleoli * 0.95, ankle_r * 0.9], from: Source::Estimate("0.95 of the malleoli across, 0.9 of the ankle deep"), form: Form::PLAIN },
                Station { what: "instep", t: 0.5, half: [ball_a * 0.7, ball_h.max(0.012)], from: Source::Estimate("0.7 of the ball's breadth"), form: Form::PLAIN },
            ],
            places: Vec::new(),
        });
        bones.push(Bone {
            name: "sole_l",
            parent: Some("foot_l"),
            head: sole_head,
            tail: sole_tail,
            side: None,
            square: 2.0,
            square_from: Source::Estimate("an ellipse"),
            stations: vec![
                Station { what: "heel", t: 0.0, half: [heel_a, height_at(0.0)], from: Source::Measured(&["heel_breadth"]), form: Form::PLAIN },
                Station { what: "ball", t: t_ball, half: [ball_a, height_at(t_ball)], from: Source::Measured(&["foot_breadth_horizontal", "ball_of_foot_length"]), form: Form::PLAIN },
                Station { what: "toes", t: 1.0, half: [toe_a, height_at(1.0)], from: Source::Estimate("0.8 of the ball's breadth, its end at the measured foot length"), form: Form::PLAIN },
            ],
            places: vec![Place { name: "sole", at: t_ball, side: [0.0, -1.0] }],
        });
        Homo { bones, smooth: f64::from(shaping.smooth), frame, drop, shaping: *shaping, body: body.clone() }
    }

    /// The body it was made from.
    pub fn body(&self) -> &Body {
        &self.body
    }

    /// The shape as a recipe writes it: `{"op": "body", "bones": [...], "smooth", "resolution"}`.
    pub fn recipe(&self, resolution: u32) -> Json {
        let v3 = |p: [f64; 3]| Json::arr(p.iter().map(|&x| Json::from(round_to(x))));
        let bones = self.bones.iter().map(|b| {
            let mut fields = vec![("name", Json::from(b.name))];
            if let Some(p) = b.parent {
                fields.push(("parent", Json::from(p)));
            }
            fields.push(("head", v3(b.head)));
            fields.push(("tail", v3(b.tail)));
            if !b.stations.is_empty() {
                // A section is written with the fewest of its words that say it (3, 4, 6 or 7).
                let row = |s: &Station| {
                    let f = s.form;
                    let mut r = vec![s.t, s.half[0], s.half[1]];
                    if f != Form::PLAIN {
                        r.push(f.back.unwrap_or(s.half[1]));
                    }
                    if f.offset != [0.0, 0.0] || f.square.is_some() {
                        r.extend(f.offset);
                    }
                    if let Some(p) = f.square {
                        r.push(p);
                    }
                    Json::arr(r.iter().map(|&x| Json::from(round_to(x))))
                };
                fields.push(("sections", Json::arr(b.stations.iter().map(row))));
                if b.square != 2.0 {
                    fields.push(("square", Json::from(round_to(b.square))));
                }
            }
            if let Some(side) = b.side {
                fields.push(("side", v3(side)));
            }
            if b.name.ends_with("_l") {
                fields.push(("mirror", Json::from(true)));
            }
            if !b.places.is_empty() {
                fields.push(("places", Json::arr(b.places.iter().map(|p| Json::obj([("name", Json::from(p.name)), ("at", Json::from(round_to(p.at))), ("side", Json::arr(p.side.iter().map(|&x| Json::from(x))))])))));
            }
            Json::obj(fields)
        });
        Json::obj([("op", Json::from("body")), ("bones", Json::arr(bones)), ("smooth", Json::from(round_to(self.smooth))), ("resolution", Json::from(resolution))])
    }

    /// Where its mesh is measured, against which of its body's numbers, and how closely.
    pub fn marks(&self) -> Vec<Mark> {
        let body = &self.body;
        let m = |name: &str| (body.dimension(name).unwrap_or(0.0) / 1000.0) as f32;
        let h = |name: &str| (f64::from(m(name)) - self.drop) as f32;
        let bone = |name: &str| self.bones.iter().find(|b| b.name == name).expect("a person's own bone");
        let station = |b: &str, what: &str| bone(b).stations.iter().find(|s| s.what == what).map_or(0.0, |s| s.t);
        // Square to a bone at one of its stations; the breadth is read toward X (across the body).
        let across = |b: &str, what: &str| {
            let bb = bone(b);
            let t = station(b, what);
            Gauge::Across { at: f3(lerp(bb.head, bb.tail, t)), axis: f3(sub(bb.tail, bb.head)), toward: [1.0, 0.0, 0.0] }
        };
        let l = |what, dimension, want: f32, read, gauge| {
            let off = LENGTH_TOLERANCE.max(LENGTH_FLOOR / want);
            Mark { what, dimension, want, read, gauge, tolerance: (-off, off) }
        };
        let g = |what, dimension, gauge| Mark { what, dimension, want: m(dimension), read: Read::Girth, gauge, tolerance: (-GIRTH_TOLERANCE, GIRTH_TOLERANCE) };
        let head_y = {
            let b = bone("head");
            (b.head[1] as f32, (b.head[1] + station("head", "crown") * (b.tail[1] - b.head[1])) as f32)
        };
        let posed_stature = (f64::from(m("stature")) - self.drop) as f32;
        let shoulder = at(&self.frame, Joint::Shoulder(Side::Left));
        let fingertip = at(&self.frame, Joint::Fingertip(Side::Left));
        let arm = sub(fingertip, shoulder);
        let torso_lat_x = (m("hip_breadth") * 0.5).max(m("chest_breadth") * 0.5).max(shoulder[0] as f32) + 0.025;
        let (s_leg, c_leg) = dmath::sin_cos_deg(self.shaping.legs + 6.0);
        let leg_flare = (s_leg / c_leg.max(0.1)) as f32;
        vec![
            l("stature (as posed)", "stature", posed_stature, Read::Length, Gauge::Stature),
            Mark { tolerance: SHOULDER_TOLERANCE, ..l("shoulder breadth", "bideltoid_breadth", m("bideltoid_breadth"), Read::Breadth, Gauge::Hanging { lo: h("axilla_height"), hi: h("acromial_height") + 0.03 }) },
            Mark { tolerance: (-JOINT_LENGTH_TOLERANCE, JOINT_LENGTH_TOLERANCE), ..l("chest breadth", "chest_breadth", m("chest_breadth"), Read::Breadth, Gauge::Level(h("chest_height"))) },
            Mark { tolerance: (-JOINT_LENGTH_TOLERANCE, JOINT_LENGTH_TOLERANCE), ..l("chest depth", "chest_depth", m("chest_depth"), Read::Depth, Gauge::Level(h("chest_height"))) },
            Mark { tolerance: CHEST_GIRTH_TOLERANCE, ..g("chest girth", "chest_circumference", Gauge::Level(h("chest_height"))) },
            Mark { tolerance: (-JOINT_LENGTH_TOLERANCE, JOINT_LENGTH_TOLERANCE), ..l("waist breadth", "waist_breadth", m("waist_breadth"), Read::Breadth, Gauge::Level(h("waist_height_omphalion"))) },
            Mark { tolerance: (-JOINT_LENGTH_TOLERANCE, JOINT_LENGTH_TOLERANCE), ..l("waist depth", "waist_depth", m("waist_depth"), Read::Depth, Gauge::Level(h("waist_height_omphalion"))) },
            g("waist girth", "waist_circumference", Gauge::Level(h("waist_height_omphalion"))),
            l("hip breadth", "hip_breadth", m("hip_breadth"), Read::Breadth, Gauge::Most { lo: h("crotch_height"), hi: h("hip_height") }),
            l("buttock depth", "buttock_depth", m("buttock_depth"), Read::Depth, Gauge::Level(h("buttock_height"))),
            g("hip girth", "buttock_circumference", Gauge::Level(h("buttock_height"))),
            Mark { tolerance: CROTCH_TOLERANCE, ..l("leg length (crotch height)", "crotch_height", h("crotch_height"), Read::Length, Gauge::MeshCrotch { y_lo: 0.25 * posed_stature, y_hi: 0.62 * posed_stature }) },
            g("thigh girth", "thigh_circumference", across("thigh_l", "thigh")),
            g("knee girth (lower thigh)", "lower_thigh_circumference", across("thigh_l", "knee (lower thigh)")),
            g("calf girth", "calf_circumference", across("shin_l", "calf")),
            Mark { tolerance: ANKLE_TOLERANCE, ..g("ankle girth", "ankle_circumference", across("shin_l", "ankle")) },
            g("upper-arm girth", "biceps_circumference_flexed", across("upperarm_l", "upper arm")),
            g("forearm girth", "forearm_circumference_flexed", across("forearm_l", "forearm")),
            Mark { tolerance: WRIST_TOLERANCE, ..g("wrist girth", "wrist_circumference", across("forearm_l", "wrist")) },
            // On the jawless SDF (`op: "homo"`), the neck cylinder has no overhanging chin at
            // `neck.t = 0.3`; on sculpted `forma` heads with a mandible, use [`Homo::forma_marks`]
            // which slices mid-neck strictly below `head.face.menton`.
            g("neck girth", "neck_circumference", across("neck", "neck")),
            // On the earless/noseless SDF (`op: "homo"`), the cranial max over `[head.head.y, crown]`
            // matches `FABRICA.md`'s pinned ratios; on sculpted `forma` heads with ears and a nose,
            // use [`Homo::forma_marks`] which slices above `head.ear_l.top` and `head.face.glabella`.
            l("head breadth", "head_breadth", m("head_breadth"), Read::Breadth, Gauge::Most { lo: head_y.0, hi: head_y.1 }),
            l("head length", "head_length", m("head_length"), Read::Depth, Gauge::Most { lo: head_y.0, hi: head_y.1 }),
            g("head girth", "head_circumference", across("head", "head")),
            Mark { tolerance: ARM_TOLERANCE, ..l("arm, shoulder joint to fingertip", "upper_arm + forearm + hand", length(arm) as f32, Read::Length, Gauge::MeshArmSpan { from: f3(shoulder), min_x: torso_lat_x, y_lo: 0.25 * posed_stature, y_hip: h("hip_height"), leg_flare }) },
        ]
    }

    /// Reconciled measuring marks for the sculpted full-body mesh (`forma`), using `landmarks` for
    /// the three head/neck marks where a sculpted jaw, ears, and nose exist:
    /// - `neck girth`: horizontal mid-neck level strictly below `head.face.menton` (ANSUR II
    ///   `neck_circumference` below the laryngeal prominence; `marks()` slices `neck.t = 0.3`
    ///   which sits above the chin on a jawed head).
    /// - `head breadth`: maximum cranial breadth strictly above `head.ear_l.top` (ANSUR II
    ///   euryon-to-euryon above the auricles).
    /// - `head length`: maximum cranial depth from `head.face.glabella` upward (ANSUR II
    ///   glabella-to-opisthocranion, excluding the projecting nose).
    ///
    /// Every other mark — including `shoulder breadth` (`bideltoid_breadth`), `chest`, `waist`,
    /// `hip`, `leg length` (`MeshCrotch`), and `arm` (`MeshArmSpan`) — is identical to [`Homo::marks`].
    pub fn forma_marks(&self, landmarks: &caput::HeadLandmarks) -> Vec<Mark> {
        let mut marks = self.marks();
        let crown_y = landmarks.vertex[1] as f32;
        let neck_y = landmarks.neck_mid_y() as f32;
        let ear_top_y = landmarks.pt("head.ear_l.top").map_or(landmarks.head_origin[1], |p| p[1]) as f32;
        let glabella_y = landmarks.pt("head.face.glabella").map_or(landmarks.head_origin[1], |p| p[1]) as f32;
        // FORM_MEND 2.2: the chest's breadth on `forma` is a named exemption from the survey's
        // caliper (tissue compressed, p. 89 of Gordon et al. 2014): the skin's breadth at the chest
        // point is held within 3 per cent of the breadth the chest rule computes for the body
        // (`forma::chest_rule`: the waist's exponent through the MEASURED depth and girth), and
        // the audit holds it never under the caliper's. The girth's and the depth's rows stay.
        let rule = forma::chest_rule(&self.body);
        for mk in &mut marks {
            match mk.what {
                "chest breadth" => {
                    if let Some(r) = rule {
                        mk.dimension = CHEST_RULE_DIMENSION;
                        mk.want = r.breadth as f32;
                        mk.tolerance = (-CHEST_RULE_TOLERANCE, CHEST_RULE_TOLERANCE);
                    }
                }
                "neck girth" => mk.gauge = Gauge::Level(neck_y),
                "head breadth" => mk.gauge = Gauge::Most { lo: (ear_top_y + 0.002).min(crown_y - 0.004), hi: crown_y },
                "head length" => mk.gauge = Gauge::Most { lo: (glabella_y - 0.002).min(crown_y - 0.004), hi: crown_y },
                _ => {}
            }
        }
        marks
    }
}

impl Homo {
    /// Its field as its recipe builds it (no mesh): what a check of the derivation reads
    /// (FABRICA.md, "The pelvis and the thighs, derived"). Refused as the recipe would refuse it.
    pub fn field(&self) -> Result<Field, crate::error::RecipeError> {
        let (flesh, names) = crate::recipe::body_flesh(&self.recipe(RESOLUTION))?;
        Ok(Field { flesh, names })
    }
}

/// A person's field ([`Homo::field`]): its flesh, and which of its parts is which bone.
pub struct Field {
    flesh: crate::caro::Flesh,
    names: Vec<String>,
}

impl Field {
    /// Builds a `Field` from an already-constructed flesh and bone-name table.
    pub(crate) fn from_parts(flesh: crate::caro::Flesh, names: Vec<String>) -> Field {
        Field { flesh, names }
    }

    /// The flesh, as a build meshes it.
    pub fn flesh(&self) -> &crate::caro::Flesh {
        &self.flesh
    }

    /// The part (a [`crate::caro::Flesh`] part number) grown round the bone named `bone` (a
    /// mirrored bone's twin is `_r`), or `None` for a bone with no flesh or no such bone.
    pub fn part(&self, bone: &str) -> Option<usize> {
        part_named(&self.flesh, &self.names, bone)
    }
}

/// Why [`Homo::build_bound`] refused to build a person end-to-end.
#[derive(Clone, Debug)]
pub enum BuildPersonError {
    /// The rig failed validation.
    Rig(crate::rig::RigError),
    /// Building the field failed.
    Recipe(crate::error::RecipeError),
    /// Computing the joint skin widths failed.
    Widths(junctura::Refused),
    /// Building the feature plan failed.
    Plan(PlanRefused),
    /// Placing the person's nodes failed.
    Nodes(crate::nervus::vinculum::Refused),
    /// Meshing the distance field failed.
    Sdf(crate::sdf::SdfError),
    /// Binding the mesh vertices to the rig failed.
    Cutis(crate::cutis::CutisError),
    /// The assembled mesh failed validation.
    Mesh(crate::mesh::MeshError),
}

impl std::fmt::Display for BuildPersonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildPersonError::Rig(e) => write!(f, "homo rig: {e}"),
            BuildPersonError::Recipe(e) => write!(f, "homo field: {e}"),
            BuildPersonError::Widths(e) => write!(f, "homo widths: {e}"),
            BuildPersonError::Plan(e) => write!(f, "homo plan: {e}"),
            BuildPersonError::Nodes(e) => write!(f, "homo nodes: {e}"),
            BuildPersonError::Sdf(e) => write!(f, "homo mesh: {}", e.message),
            BuildPersonError::Cutis(e) => write!(f, "homo skin: {e}"),
            BuildPersonError::Mesh(e) => write!(f, "homo mesh invalid: {e}"),
        }
    }
}

impl std::error::Error for BuildPersonError {}

/// One person built end-to-end from a measured body ([`Homo::build_bound`], PART4_EXIT Row 1):
/// its skeleton rig, distance field, joint skin widths, placed nodes, bound triangle mesh with
/// field normals and `cutis` skinning weights, and a deterministic 64-bit hash over all of them.
pub struct BuiltPerson {
    pub rig: crate::rig::Rig,
    pub field: Field,
    pub widths: junctura::Widths,
    pub nodes: crate::nervus::vinculum::Nodes,
    pub mesh: crate::mesh::MeshData,
    pub hash: u64,
}

impl Homo {
    /// The person's 18-bone skeleton rig ([`crate::figure::BONES`]), reusing
    /// [`crate::figure::bones`] so every joint position matches `self.frame` bit-for-bit.
    pub fn rig(&self) -> crate::rig::Rig {
        crate::rig::Rig { bones: crate::figure::bones(&self.body, &self.shaping) }
    }

    /// One-call end-to-end person build (PART4_EXIT Row 1): skeleton rig, distance field,
    /// `junctura` skin widths, `vinculum` placed nodes, dual-contoured mesh shaded with field
    /// normals and bound via [`crate::cutis::bind_positions`], and a deterministic content hash.
    ///
    /// When `resolution` is `None`, uses [`resolution_for`] and steps down by [`RESOLUTION_STEP`]
    /// (never below [`LEAST_RESOLUTION`]) if meshing hits the build work budget.
    pub fn build_bound(&self, resolution: Option<u32>) -> Result<BuiltPerson, BuildPersonError> {
        let rig = self.rig();
        rig.validate().map_err(BuildPersonError::Rig)?;
        let field = self.field().map_err(BuildPersonError::Recipe)?;
        let widths = junctura::widths(self, &field).map_err(BuildPersonError::Widths)?;
        let tree = widths.tree().map_err(BuildPersonError::Widths)?;
        let plan = plan_for(self).map_err(BuildPersonError::Plan)?;
        let nodes = crate::nervus::vinculum::of_homo_planned(self, &plan, &crate::nervus::vinculum::BANDS).map_err(BuildPersonError::Nodes)?;

        let sdf_node = crate::sdf::SdfNode {
            kind: crate::sdf::Kind::Prim(crate::sdf::Prim::Body(crate::caro::Carnis::new(field.flesh.clone()))),
            m: crate::sdf::Modifiers::default(),
        };
        let mut res = resolution.unwrap_or_else(|| resolution_for(&self.body)).clamp(4, crate::sdf::MAX_RESOLUTION);
        let color = [0.78, 0.63, 0.54, 1.0];
        let shape = loop {
            let opts = crate::sdf::MeshOptions { resolution: res, bounds: None, seed: 0, max_triangles: 600_000, max_work: crate::work::MAX_BUILD, color };
            match crate::sdf::mesh(&sdf_node, &opts) {
                Ok((shape, _)) => break shape,
                Err(er) if resolution.is_none() && er.limit && res > LEAST_RESOLUTION => {
                    res = res.saturating_sub(RESOLUTION_STEP).max(LEAST_RESOLUTION);
                }
                Err(er) => return Err(BuildPersonError::Sdf(er)),
            }
        };

        let mut mesh = shape.finalize(30.0, "skin");
        // Shade vertices with the analytical field normals (DISTANCE_FIELDS.md 7.10).
        let mut near = Vec::new();
        for (i, p) in mesh.positions.iter().enumerate() {
            let x = p.map(f64::from);
            field.flesh.normal_near(x, &mut near);
            if let Some(g) = field.flesh.normal_among(x, &near) {
                mesh.normals[i] = g;
            }
        }
        let (joints, weights) = crate::cutis::bind_positions(&mesh.positions, field.flesh(), &widths.map, &tree).map_err(BuildPersonError::Cutis)?;
        mesh.joints = joints;
        mesh.weights = weights;
        mesh.validate().map_err(BuildPersonError::Mesh)?;

        let mut h = specula_core::hash::StableHasher::new();
        rig.hash_into(&mut h);
        h.write_u64(mesh.content_hash());
        h.write_u64(widths.nodes.len() as u64);
        for &w in &widths.nodes {
            h.write_u64(w.to_bits());
        }
        h.write_u64(widths.sibling.to_bits());
        h.write_u64(nodes.nodes.len() as u64);
        for p in &nodes.nodes {
            h.write_str(&p.node.name);
            match &p.got {
                crate::nervus::vinculum::Got::Surface(c) => {
                    h.write_u8(1);
                    for &v in &c.at {
                        h.write_u64(v.to_bits());
                    }
                }
                crate::nervus::vinculum::Got::Point(pt) => {
                    h.write_u8(2);
                    for r in pt {
                        match r {
                            Ok(m) => {
                                h.write_u8(1);
                                h.write_u64(m.value().to_bits());
                            }
                            Err(_) => h.write_u8(0),
                        }
                    }
                }
                crate::nervus::vinculum::Got::NotPlaced(_) => {
                    h.write_u8(3);
                }
            }
        }
        let hash = h.finish();
        Ok(BuiltPerson { rig, field, widths, nodes, mesh, hash })
    }
}

fn part_named(flesh: &crate::caro::Flesh, names: &[String], bone: &str) -> Option<usize> {
    (0..flesh.parts()).find(|&i| matches!(flesh.part_of(i), crate::caro::PartOf::Bone(b) if names.get(b).is_some_and(|n| n == bone)))
}

impl Homo {
    /// The widest join its legs part under where the derivation says (FABRICA.md, "The pelvis
    /// and the thighs, derived", point 4, the widest join): `f/φ`, with `f` the lesser of the two
    /// thighs' own fields at the measured crotch on the middle line and `φ` the floor
    /// [`THIGH_FIELD_FLOOR`]. The thighs' inner side is [`THIGH_PARTING`] whatever the join, so
    /// `f` does not depend on its width `k`: for `k` up to this, `f/k` is at least the floor and
    /// the legs part within `0.3 k` under the crotch; past it they part lower (not at all past
    /// `4f`). `None` where a thigh or the trunk has no part.
    pub fn widest_join(&self, field: &Field) -> Option<f64> {
        self.widest_join_on(&field.flesh, &field.names)
    }

    /// [`Homo::widest_join`] on a flesh as a build makes it, its parts named by its bones.
    pub(crate) fn widest_join_on(&self, flesh: &crate::caro::Flesh, names: &[String]) -> Option<f64> {
        let pelvis = self.bones.iter().find(|b| b.name == "hips")?.head;
        let crotch = [0.0, (self.body.dimension("crotch_height")? / 1000.0 - self.drop) as f32, pelvis[2] as f32];
        let f = ["thigh_l", "thigh_r"].iter().map(|t| part_named(flesh, names, t).map(|i| f64::from(flesh.part_field(i, crotch)))).collect::<Option<Vec<f64>>>()?;
        Some(f.into_iter().fold(f64::INFINITY, f64::min) / THIGH_FIELD_FLOOR)
    }
}

/// The least share of the join's width a thigh's field must read at the crotch for the legs to
/// part within 0.3 of that width under it: `1.3 − √0.9` (FABRICA.md, "The pelvis and the
/// thighs, derived", point 3, where [`parting`] is `0.3`).
/// It bounds a promise (the parting within 0.3 `k`), not the parting itself: down to a quarter
/// of the width the legs still part, lower (0.382 `k` at the least held `f/k` of review 4's
/// grid, 0.3115: 16 held men with `thighs` +3 read under the floor at the shape's own join,
/// their legs proved parted at their own depth, the worst three measured within tolerance).
pub const THIGH_FIELD_FLOOR: f64 = 0.351_316_701_9;

/// How far under the trunk's rounded end the legs part on the middle line (FABRICA.md, "The
/// pelvis and the thighs, derived", point 3): the root `δ*` of the join (7.9) of the trunk's
/// distance `δ` and the two thighs' equal field `f`, with the join's width `k`. With `u = k − f`:
/// 0 for `f ≥ k`; `[(3k − 2u) − √(9k² − 12ku)]/2` for `k/3 ≤ f < k`; `f + [k − √(12fk − 3k²)]/2`
/// for `k/4 < f < k/3`. `None` for `f ≤ k/4`: the thighs' own join then fills the middle line
/// (at `f = k/4` exactly it is 0 on a whole half-line: a limit, not a parting).
pub fn parting(f: f64, k: f64) -> Option<f64> {
    if f <= k / 4.0 {
        return None;
    }
    if f >= k {
        return Some(0.0);
    }
    let u = k - f;
    Some(if 3.0 * f >= k { ((3.0 * k - 2.0 * u) - (9.0 * k * k - 12.0 * k * u).sqrt()) / 2.0 } else { f + (k - (12.0 * f * k - 3.0 * k * k).sqrt()) / 2.0 })
}

/// A recipe's number: six decimals (a micrometre) are what it is written with.
fn round_to(x: f64) -> f64 {
    dmath::round_f64(x * 1e6) / 1e6
}

/// What a mark read on a mesh: the measure, its body's number, and the share off.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub mark: Mark,
    pub got: f32,
}

impl Measured {
    pub fn off(&self) -> f32 {
        self.got / self.mark.want - 1.0
    }
    pub fn holds(&self) -> bool {
        let off = self.off();
        off >= self.mark.tolerance.0 && off <= self.mark.tolerance.1
    }
}

/// A mesh's vertices and triangles (shared by place).
pub struct Surface {
    pub positions: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
}

impl Surface {
    /// A mesh's positions and its flat index list, its vertices shared by place.
    pub fn new(positions: &[[f32; 3]], indices: &[u32]) -> Surface {
        let (positions, tris) = tape::welded(positions, indices);
        Surface { positions, tris }
    }
}

/// Each mark measured on a person's mesh (`hanging`: the same body built with its arms hanging,
/// for the marks that ask for it; without it they are left out).
pub fn measure(marks: &[Mark], posed: &Surface, hanging: Option<&Surface>) -> Vec<Measured> {
    let none = tape::Ring { lo: [0.0; 2], hi: [0.0; 2], girth: 0.0 };
    let read = |r: tape::Ring, how: Read| match how {
        Read::Breadth => r.breadth(),
        Read::Depth => r.depth(),
        Read::Girth | Read::Length => r.girth,
    };
    let middle = |s: &Surface, y: f32| tape::middle(&tape::cut(&s.positions, &s.tris, y));
    let mut out = Vec::new();
    for mark in marks {
        let got = match mark.gauge {
            Gauge::Level(y) => read(middle(posed, y).unwrap_or(none), mark.read),
            Gauge::Across { at, axis, toward } => read(tape::cut_across(&posed.positions, &posed.tris, at, axis, toward).into_iter().find(|r| r.holds([0.0, 0.0])).unwrap_or(none), mark.read),
            Gauge::Stature => {
                let (lo, hi) = posed.positions.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
                hi - lo
            }
            Gauge::Parting(from) => {
                // Down a millimetre at a time from above the crotch until nothing crosses the
                // middle line.
                let mut y = from;
                let floor = from - 0.4;
                while y > floor && middle(posed, y).is_some() {
                    y -= 0.001;
                }
                y
            }
            Gauge::MeshCrotch { y_lo, y_hi } => mesh_crotch_height(posed, y_lo, y_hi),
            Gauge::Reach { from, dir } => {
                // (Of the mesh near the arm's line only: not the leg below it.)
                let d = crate::math3::normalize(dir);
                let near = |p: [f32; 3]| {
                    let v = crate::math3::sub(p, from);
                    let along = crate::math3::dot(v, d);
                    crate::math3::length(crate::math3::sub(v, crate::math3::scale(d, along))) < 0.12
                };
                posed.positions.iter().filter(|p| near(**p)).map(|p| crate::math3::dot(crate::math3::sub(*p, from), d)).fold(f32::MIN, f32::max)
            }
            Gauge::MeshArmSpan { from, min_x, y_lo, y_hip, leg_flare } => posed
                .positions
                .iter()
                .filter(|p| p[1] >= y_lo && p[0] >= min_x + (y_hip - p[1]).max(0.0) * leg_flare)
                .map(|p| crate::math3::length(crate::math3::sub(*p, from)))
                .fold(0.0, f32::max),
            Gauge::Most { lo, hi } => {
                let steps = 60;
                (0..=steps).map(|i| middle(posed, lo + (hi - lo) * i as f32 / steps as f32).map_or(0.0, |r| read(r, mark.read))).fold(0.0, f32::max)
            }
            Gauge::Hanging { lo, hi } => {
                let Some(hanging) = hanging else { continue };
                let steps = 60;
                (0..=steps).map(|i| middle(hanging, lo + (hi - lo) * i as f32 / steps as f32).map_or(0.0, |r| read(r, mark.read))).fold(0.0, f32::max)
            }
            Gauge::Until { top, girth } => {
                let floor = top - 0.6;
                let mut y = top - 0.001;
                while y > floor && middle(posed, y).is_none_or(|r| r.girth <= girth) {
                    y -= 0.001;
                }
                if y <= floor {
                    // No head was found: say 0, not the floor's 0.6 m.
                    0.0
                } else {
                while y > floor && middle(posed, y).is_some_and(|r| r.girth > girth) {
                    y -= 0.001;
                }
                top - y
                }
            }
            Gauge::Sagittal { below, behind } => sagittal(posed, below, behind),
            Gauge::Extent { lo, hi, axis } => {
                let inside = |p: &&[f32; 3]| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]);
                let (a, b) = posed.positions.iter().filter(inside).fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[axis]), b.max(p[axis])));
                if a <= b { b - a } else { 0.0 }
            }
            Gauge::Proud { at, from, back } => match (middle(posed, at), middle(posed, from)) {
                (Some(a), Some(b)) => if back { b.lo[1] - a.lo[1] } else { a.hi[1] - b.hi[1] },
                _ => 0.0,
            },
        };
        out.push(Measured { mark: mark.clone(), got });
    }
    out
}

/// Exact continuous crotch parting height directly from triangle intersections with the sagittal
/// midline `x = 0`: sweeps all midline-crossing triangle `[y_lo, y_hi]` spans downward from
/// `y_hi` (mid-trunk) to the lowest contiguous trunk crossing above `y_lo`.
fn mesh_crotch_height(posed: &Surface, y_lo: f32, y_hi: f32) -> f32 {
    let mut spans: Vec<(f32, f32)> = Vec::new();
    for &[i0, i1, i2] in &posed.tris {
        let p = [posed.positions[i0 as usize], posed.positions[i1 as usize], posed.positions[i2 as usize]];
        let has_neg = p[0][0] <= 0.0 || p[1][0] <= 0.0 || p[2][0] <= 0.0;
        let has_pos = p[0][0] >= 0.0 || p[1][0] >= 0.0 || p[2][0] >= 0.0;
        if !(has_neg && has_pos) {
            continue;
        }
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            if (a[0] <= 0.0 && b[0] >= 0.0) || (b[0] <= 0.0 && a[0] >= 0.0) {
                let dx = b[0] - a[0];
                if dx.abs() <= 1e-7 {
                    lo = lo.min(a[1]).min(b[1]);
                    hi = hi.max(a[1]).max(b[1]);
                } else {
                    let t = (-a[0] / dx).clamp(0.0, 1.0);
                    let yc = a[1] + t * (b[1] - a[1]);
                    lo = lo.min(yc);
                    hi = hi.max(yc);
                }
            }
        }
        if lo <= hi && hi >= y_lo {
            spans.push((lo, hi));
        }
    }
    if spans.is_empty() {
        return 0.0;
    }
    // Descending order by upper endpoint `hi`: one pass merges every span connected downward from `y_hi`.
    spans.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut cur_lo = y_hi;
    let mut started = false;
    for &(lo, hi) in &spans {
        if !started {
            if hi >= y_hi - 1e-4 && lo <= y_hi + 1e-4 {
                started = true;
                cur_lo = cur_lo.min(lo);
            }
        } else if hi >= cur_lo - 1e-4 {
            cur_lo = cur_lo.min(lo);
        } else {
            break;
        }
    }
    if started { cur_lo.max(y_lo) } else { 0.0 }
}

/// The length of the cut of the middle plane (x = 0) under `below`, all of it or (`behind`) only
/// its segments whose middles lie behind (−Z of) the cut's lowest point ([`Gauge::Sagittal`]).
fn sagittal(s: &Surface, below: f32, behind: bool) -> f32 {
    let mut segments = Vec::new();
    for t in &s.tris {
        let mut met = Vec::with_capacity(2);
        for k in 0..3 {
            let (a, b) = (s.positions[t[k] as usize], s.positions[t[(k + 1) % 3] as usize]);
            if (a[0] < 0.0) != (b[0] < 0.0) {
                let along = -a[0] / (b[0] - a[0]);
                met.push([a[1] + along * (b[1] - a[1]), a[2] + along * (b[2] - a[2])]);
            }
        }
        if let [a, b] = met[..] {
            segments.push((a, b));
        }
    }
    let low = segments.iter().flat_map(|(a, b)| [*a, *b]).filter(|p| p[0] < below).fold([f32::MAX, 0.0], |m, p| if p[0] < m[0] { p } else { m });
    segments
        .iter()
        .filter(|(a, b)| !behind || (a[1] + b[1]) / 2.0 < low[1])
        .map(|(a, b)| {
            let (a, b) = if a[0] <= b[0] { (*a, *b) } else { (*b, *a) };
            if a[0] >= below {
                return 0.0;
            }
            let b = if b[0] > below { let u = (below - a[0]) / (b[0] - a[0]); [below, a[1] + u * (b[1] - a[1])] } else { b };
            ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt()
        })
        .sum()
}

/// What an unheld measure is compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A dimension of the corpus (or one made of its dimensions, said in the mark's
    /// `dimension`): the mark's tolerance is what the person should meet and does not yet.
    Corpus,
    /// No dimension of the corpus is taken there: the mark's `want` is the nearest corpus
    /// dimension, a reference to read the number against, never a target.
    Reference,
    /// No corpus number at all: the reading alone, metres (its `want` is 0).
    Reading,
}

/// A measure of a person that no test holds it to (FABRICA.md, "What the person is held to,
/// and what it is not"): what it reads, how that matches the corpus's definition, and where it
/// cannot. Never part of [`Homo::marks`] nor of anything that says a body is held.
#[derive(Clone, Debug, PartialEq)]
pub struct Unheld {
    pub mark: Mark,
    pub kind: Kind,
    /// How it is taken, and where it cannot match the survey's definition.
    pub how: &'static str,
}

impl Homo {
    /// The measures a person is not held to, read as [`measure`] reads the marks (the shoulders'
    /// girth on the same body with its arms hanging).
    pub fn unheld(&self) -> Vec<Unheld> {
        let body = &self.body;
        let m = |name: &str| (body.dimension(name).unwrap_or(0.0) / 1000.0) as f32;
        let h = |name: &str| (f64::from(m(name)) - self.drop) as f32;
        let bone = |name: &str| self.bones.iter().find(|b| b.name == name).expect("a person's own bone");
        let station = |b: &str, what: &str| bone(b).stations.iter().find(|s| s.what == what).map_or(0.0, |s| s.t);
        let at_t = |b: &str, t: f64, toward: [f32; 3]| {
            let bb = bone(b);
            Gauge::Across { at: f3(lerp(bb.head, bb.tail, t)), axis: f3(sub(bb.tail, bb.head)), toward }
        };
        let across = |b: &str, what: &str, toward: [f32; 3]| at_t(b, station(b, what), toward);
        let (x, z) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let length = |what, dimension, want: f32, read, gauge| {
            let off = LENGTH_TOLERANCE.max(LENGTH_FLOOR / want);
            Mark { what, dimension, want, read, gauge, tolerance: (-off, off) }
        };
        let girth = |what, dimension, want: f32, gauge| Mark { what, dimension, want, read: Read::Girth, gauge, tolerance: (-GIRTH_TOLERANCE, GIRTH_TOLERANCE) };
        let corpus = |mark: Mark, how: &'static str| Unheld { mark, kind: Kind::Corpus, how };
        let reference = |mark: Mark, how: &'static str| Unheld { mark, kind: Kind::Reference, how };
        let reading = |what, read, gauge, how: &'static str| Unheld { mark: Mark { what, dimension: "none", want: 0.0, read, gauge, tolerance: (0.0, 0.0) }, kind: Kind::Reading, how };
        let vertex = bone("head").tail[1] as f32;
        let (wrist, knuckle) = (at(&self.frame, Joint::Wrist(Side::Left)), at(&self.frame, Joint::Knuckle(Side::Left)));
        let ankle = at(&self.frame, Joint::Ankle(Side::Left));
        let foot_box = |axis| Gauge::Extent { lo: [ankle[0] as f32 - 0.15, -0.01, -0.5], hi: [ankle[0] as f32 + 0.15, 0.05, 0.5], axis };
        let t_tip = station("hand_l", "fingertips");
        let waist_y = h("waist_height_omphalion");
        vec![
            // The head and the neck.
            corpus(
                length("head height, vertex to menton", "sitting_height - eye_height_sitting + menton_sellion_length", m("sitting_height") - m("eye_height_sitting") + m("menton_sellion_length"), Read::Length, Gauge::Until { top: vertex, girth: 1.1 * m("neck_circumference") }),
                "Mesh: from the vertex down to where the level cut through the middle, once longer round than 1.1 neck girths (the skull), is again no longer round than that (only the neck). Corpus: no dimension is the head's height; it is made of three: the vertex to the eye sitting (sitting height less eye height sitting) and the sellion to the menton. Caveats: the ectocanthus (the eye's outer corner, which eye height sitting is taken to) lies a little under the sellion, so the sum is a few millimetres long; sitting and standing hold the head alike (both in the Frankfort plane); under the chin a real cut also holds the soft tissue down to the neck, so a real person read so reads a little over the menton.",
            ),
            corpus(
                length("bizygomatic breadth (at the tragion's height)", "bizygomatic_breadth", m("bizygomatic_breadth"), Read::Breadth, Gauge::Level(h("tragion_height"))),
                "Mesh: the breadth of the level cut through the middle at the tragion's height (the frame's head joint). Corpus: the greatest breadth across the cheek bones (zygomatic arches), calipers, head in the Frankfort plane. Caveat: the zygia lie a little forward of the tragia and at about their height; a real cut there also holds the ears, which the calipers leave out (the mesh has none). Caveat: no face exists yet, so a cut at the tragion's height reads the neck-head join, not a cheek; its man-over-woman ratio follows the neck's.",
            ),
            corpus(
                girth("neck girth at its base", "neck_circumference_base", m("neck_circumference_base"), at_t("neck", 0.0, x)),
                "Mesh: the tight tape round the cut square to the neck's bone at its head (the cervicale's height). Corpus: a tape round the neck's base, over the cervicale behind and the top of the breastbone (suprasternale) in front. Caveat: the survey's tape falls forward (the suprasternale is 6 to 8 cm under the cervicale), the cut is near level.",
            ),
            // The hands.
            corpus(
                length("hand length (wrist centre to fingertip)", "hand", m("hand"), Read::Length, Gauge::Reach { from: f3(wrist), dir: f3(sub(knuckle, wrist)) }),
                "Mesh: the farthest the mesh reaches from the wrist's centre along the hand's bone (of the mesh within 12 cm of that line). Corpus: the link `hand`, the hand length (wrist crease to the middle finger's tip, hand flat and straight) less the wrist's 1.85 or 1.95 mm.",
            ),
            corpus(
                length("hand breadth (at the knuckles)", "hand_breadth", m("hand_breadth"), Read::Breadth, across("hand_l", "knuckles", z)),
                "Mesh: the breadth, thumb to little finger (Z, the hand's side), of the cut square to the hand's bone at its knuckles station. Corpus: the breadth across the metacarpal heads II to V, hand flat, calipers. Caveat: none in definition; the station is the frame's knuckle joint.",
            ),
            corpus(
                girth("hand girth (at the knuckles)", "hand_circumference", m("hand_circumference"), across("hand_l", "knuckles", z)),
                "Mesh: the tight tape round the same cut. Corpus: a tape round the metacarpal heads II to V, hand flat. Caveat: none in definition.",
            ),
            reference(
                length("fingers' breadth halfway from the knuckles to the tip", "hand_breadth", m("hand_breadth"), Read::Breadth, at_t("hand_l", (1.0 + t_tip) / 2.0, z)),
                "Mesh: the breadth (Z) of the cut square to the hand's bone halfway from its knuckles station to its fingertips station. No corpus dimension is the fingers' breadth: the hand's breadth is the reference (four fingers held together are a little narrower than the knuckles).",
            ),
            reference(
                length("fingers' thickness halfway from the knuckles to the tip", "hand_breadth", m("hand_breadth"), Read::Depth, at_t("hand_l", (1.0 + t_tip) / 2.0, z)),
                "Mesh: the depth (palm to back) of the same cut. No corpus dimension: the hand's breadth is the reference only to say what share of it the fingers are thick.",
            ),
            // The trunk.
            corpus(
                Mark { tolerance: (-GIRTH_TOLERANCE, GIRTH_TOLERANCE), ..length("shoulder girth (arms hanging)", "shoulder_circumference", m("shoulder_circumference"), Read::Girth, Gauge::Hanging { lo: h("axilla_height"), hi: h("acromial_height") + 0.03 }) },
                "Mesh: the greatest tight tape round the level cut through the middle between the axilla's height and 3 cm over the acromion's, on the body built with its arms hanging. Corpus: a level tape round the shoulders over the deltoids' greatest protrusion, arms hanging. Caveat: the greatest over the band stands for the survey's level at the deltoids.",
            ),
            corpus(
                length("crotch length, front of the waist to the back", "crotch_length_omphalion", m("crotch_length_omphalion"), Read::Length, Gauge::Sagittal { below: waist_y, behind: false }),
                "Mesh: the length of the middle plane's cut under the omphalion's height, front to back through the crotch. Corpus: a tape from the omphalion (navel) down through the crotch and up the back to the level of the omphalion. Caveat: the tape bridges the cleft between the buttocks, and the cut follows any groove in the middle plane; on the mesh the middle plane between the thighs' tops may lie in such a groove.",
            ),
            corpus(
                length("crotch length, behind", "crotch_length_posterior_omphalion", m("crotch_length_posterior_omphalion"), Read::Length, Gauge::Sagittal { below: waist_y, behind: true }),
                "Mesh: the same cut's part behind its lowest point. Corpus: the tape's part from the crotch to the back at the omphalion's level. Caveats: as the whole crotch length's; and the crotch point the survey takes is the tape's lowest point, as here.",
            ),
            reading("buttocks behind the small of the back", Read::Length, Gauge::Proud { at: h("buttock_height"), from: waist_y, back: true }, "Mesh: how far the level cut through the middle at the buttock's height reaches behind (−Z) the one at the omphalion's. No corpus dimension (the survey takes depths, not where front and back lie); nearest: the share of the crotch length behind."),
            reading("chest in front of the waist", Read::Length, Gauge::Proud { at: h("chest_height"), from: waist_y, back: false }, "Mesh: how far the level cut at the chest's height reaches in front (+Z) of the one at the omphalion's. No corpus dimension."),
            reading("shoulder blades behind the small of the back", Read::Length, Gauge::Proud { at: h("chest_height"), from: waist_y, back: true }, "Mesh: how far the level cut at the chest's height reaches behind the one at the omphalion's (the lumbar hollow, read from above). No corpus dimension."),
            // The limbs.
            reference(
                girth("upper arm girth under the shoulder (a fifth down the bone)", "biceps_circumference_flexed", m("biceps_circumference_flexed"), at_t("upperarm_l", 0.2, x)),
                "Mesh: the tight tape round the cut square to the upper arm's bone a fifth of the way from the shoulder's centre to the elbow's. No corpus dimension is taken there (the survey has no girth at the axilla); the flexed biceps' girth is the reference.",
            ),
            reference(
                girth("knee girth at the knee joint", "calf_circumference", m("calf_circumference"), at_t("thigh_l", 1.0, x)),
                "Mesh: the tight tape round the cut square to the thigh's bone at the knee's centre. No corpus dimension is the knee's girth (the survey's nearest are the lower thigh's, just over the kneecap, held, and the calf's); the calf's girth is the reference.",
            ),
            reference(
                length("calf depth (front to back) at the calf station", "calf_circumference", m("calf_circumference") / dmath::PI as f32, Read::Depth, across("shin_l", "calf", x)),
                "Mesh: the depth (front to back) of the cut square to the shin's bone at its calf station. No corpus dimension is a depth of the calf: the reference is the calf's girth over π (a round calf's diameter).",
            ),
            // The feet.
            corpus(
                length("foot length", "foot_length", m("foot_length"), Read::Length, foot_box(2)),
                "Mesh: the extent front to back (Z) of the left foot's vertices within 5 cm of the ground. Corpus: heel to the tip of the longest toe, standing, weight on both feet.",
            ),
            corpus(
                length("foot breadth", "foot_breadth_horizontal", m("foot_breadth_horizontal"), Read::Breadth, foot_box(0)),
                "Mesh: the extent across (X) of the same vertices. Corpus: the greatest breadth across the ball of the foot, square to its long axis, standing. Caveat: the frame's foot points straight ahead, so X is square to it.",
            ),
            corpus(
                length("ankle breadth (malleoli)", "bimalleolar_breadth", m("bimalleolar_breadth"), Read::Breadth, across("shin_l", "malleoli", x)),
                "Mesh: the breadth (X) of the cut square to the shin's bone at the ankle's centre. Corpus: the breadth across the two malleoli, calipers, standing.",
            ),
        ]
        .into_iter()
        .map(|mut u| {
            // A reference is no target: it has no tolerance.
            if u.kind == Kind::Reference {
                u.mark.tolerance = (0.0, 0.0);
            }
            u
        })
        .collect()
    }
}

/// The same person with its arms hanging (for the shoulders' breadth, which the survey measured
/// so).
pub fn hanging(body: &Body, shaping: &Shaping) -> Homo {
    Homo::new(body, &Shaping { arms: 0.0, ..*shaping })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every body at the corpus's limits is outside the held range and its note says so, within
    /// its bound, naming the nearest listed body's measures; the median man and woman are inside
    /// and say nothing. The worst known miss it is told is among bodies like it (review 4 of the
    /// person: the worst over every row told the short heavy woman of a man's chest): a heavy
    /// man's is the chest girth (research A13), and no note names a body of the other sex; the
    /// shortest heaviest man's thighs, which fused until the pelvis slice (FABRICA.md, "The
    /// pelvis and the thighs, derived"), are no longer named. A body in the short room is told
    /// so and of its own worst miss (the thigh girth); no other is told of the short room.
    #[test]
    fn a_body_outside_the_held_range_is_told_what_is_known_off() {
        let man_short_heavy = "the worst known on bodies like it (its sex, as short or tall and as light or heavy): chest girth -17.4% (too square) on the male shortest 1.492 m heaviest 96.5 kg";
        let woman_tall_light = "the worst known on bodies like it (its sex, as short or tall and as light or heavy): shoulder breadth +10.2% (broad) on the female tallest lightest, shoulders +3 biceps -3";
        for l in &LIMIT_BODIES {
            let body = l.body().unwrap();
            let note = limits_note(&body).unwrap_or_else(|| panic!("{}: no note", l.name));
            assert!(note.len() <= MAX_LIMITS_NOTE && note.contains("FABRICA.md") && note.contains("the worst known on bodies like it"), "{}: {note}", l.name);
            let other = if l.sex == Sex::Male { "on the female" } else { "on the male" };
            assert!(!note.contains(other), "{}: {note}", l.name);
            if l.sex == Sex::Male && l.at == (At::Corner { tall: false, heavy: true }) {
                assert!(note.contains(man_short_heavy), "{}: {note}", l.name);
            }
            if l.sex == Sex::Female && matches!(l.at, At::Corner { tall: true, heavy: false }) {
                assert!(note.contains(woman_tall_light), "{}: {note}", l.name);
            }
            if OUT_AT_THE_LIMITS.iter().any(|o| o.body == l.name) {
                assert!(note.contains(&format!("({})", l.name)), "{}: {note}", l.name);
            }
        }
        let short_heavy = LIMIT_BODIES.iter().find(|l| l.at == (At::Corner { tall: false, heavy: true }) && l.sex == Sex::Male).unwrap();
        let note = limits_note(&short_heavy.body().unwrap()).unwrap();
        assert!(!note.contains("thigh") && !note.contains("fuse"), "{note}");
        assert!(note.contains(&format!("({}): chest girth -17.4% (too square)", short_heavy.name)), "{note}");
        // The short room's worst is in it, the only listed body that is, and her note names her
        // own worst miss, the thigh girth; a body out of the short room is never told of it.
        for l in &LIMIT_BODIES {
            assert_eq!(in_short_room(&l.body().unwrap()), l.name == SHORT_ROOM_WORST, "{}", l.name);
        }
        let room = LIMIT_BODIES.iter().find(|l| l.name == SHORT_ROOM_WORST).unwrap();
        let note = limits_note(&room.body().unwrap()).unwrap();
        assert!(note.contains("in the short room") && note.contains(&format!("the worst known on bodies like it (its sex, in the short room): ankle girth +10.2% (wide) on the {SHORT_ROOM_WORST}")), "{note}");
        for l in LIMIT_BODIES.iter().filter(|l| l.name != SHORT_ROOM_WORST) {
            let note = limits_note(&l.body().unwrap()).unwrap();
            assert!(!note.contains("short room") && !note.contains(SHORT_ROOM_WORST), "{}: {note}", l.name);
        }
        for sex in Sex::BOTH {
            assert_eq!(limits_note(&Body::typical(sex)), None);
        }
        // (What a row adds is short, and the whole is cut at the bound in any case.)
        assert!(OUT_AT_THE_LIMITS.iter().all(|o| o.seen.len() <= 60 && o.measure.len() <= 40));
    }

    /// The perimeter is a circle's and an ellipse's where those are known, grows with the
    /// squareness toward the rectangle's, and the squareness solved from a perimeter gives it back.
    #[test]
    fn a_sections_squareness_gives_back_its_girth() {
        let circle = perimeter(0.1, 0.1, 2.0);
        assert!((circle - 2.0 * dmath::PI * 0.1).abs() < 1e-6, "{circle}");
        // Ramanujan's second approximation for an ellipse 2:1 (exact to about 1e-9 of it).
        let (a, b) = (0.2, 0.1);
        let hh = ((a - b) / (a + b)) * ((a - b) / (a + b));
        let ramanujan = dmath::PI * (a + b) * (1.0 + 3.0 * hh / (10.0 + (4.0 - 3.0 * hh).sqrt()));
        assert!((perimeter(a, b, 2.0) / ramanujan - 1.0).abs() < 1e-6);
        let mut last = 0.0;
        for p in [2.0, 2.5, 3.0, 4.0, 8.0, 12.0] {
            let here = perimeter(a, b, p);
            assert!(here > last && here < 2.0 * (2.0 * a + 2.0 * b), "{p}: {here}");
            last = here;
        }
        for p in [2.3, 2.8, 3.5, 6.0] {
            let solved = squareness(a, b, perimeter(a, b, p));
            assert!((solved - p).abs() < 1e-6, "{p}: {solved}");
        }
        assert_eq!(squareness(a, b, 0.5), 2.0);
        assert_eq!(squareness(a, b, 1.2), 12.0);
        let deep = other_half(0.08, 2.0 * dmath::PI * 0.1);
        assert!((perimeter(0.08, deep, 2.0) - 2.0 * dmath::PI * 0.1).abs() < 1e-7 && deep > 0.115 && deep < 0.125, "{deep}");
    }

    /// The seat's tape (FABRICA.md, "The pelvis and the thighs, derived", point 5): on the median
    /// man the thighs' squareness makes the tops' hull the buttock girth and nothing is over; where
    /// even an ellipse's is longer round the squareness is 2, said to be the engine's own, and the
    /// excess is the hull's over the girth.
    #[test]
    fn the_seats_hull_is_the_girth_or_its_excess_is_said() {
        let m = |body: &Body, name: &str| body.dimension(name).unwrap() / 1000.0;
        let seat = |body: &Body| {
            let homo = Homo::new(body, &SHAPING);
            let thigh = homo.bones.iter().find(|b| b.name == "thigh_l").unwrap().clone();
            let inner = seat_inner(m(body, "crotch_height"), m(body, "buttock_height"), &SHAPING);
            (seat_hull(m(body, "hip_breadth") / 2.0, inner, m(body, "buttock_depth") / 2.0, thigh.square), thigh)
        };
        let man = Body::typical(Sex::Male);
        let (hull, thigh) = seat(&man);
        assert!(seat_excess(&man) == 0.0 && (hull - m(&man, "buttock_circumference")).abs() < 1e-6 && thigh.square > 2.0 && matches!(thigh.square_from, Source::Measured(_)), "{hull} {:?}", thigh.square_from);
        let short = Body::new(Sex::Male, f64::from(1.554_f32), f64::from(87.8_f32)).unwrap().with_traits(&[("waist", 3.0)]).unwrap();
        let (hull, thigh) = seat(&short);
        let girth = m(&short, "buttock_circumference");
        assert!(thigh.square == 2.0 && matches!(thigh.square_from, Source::Estimate(_)), "{:?}", thigh.square_from);
        assert!(((hull - girth) / girth - seat_excess(&short)).abs() < 1e-12 && seat_excess(&short) > 0.018, "{}", seat_excess(&short));
    }

    /// The skeleton is the old figure's rig: each of its bones is a bone of the person, between
    /// the same two joints, under the same name.
    #[test]
    fn the_skeleton_is_the_figures_rig() {
        for sex in specula_corpus::Sex::BOTH {
            let body = Body::typical(sex);
            let homo = Homo::new(&body, &SHAPING);
            let rig = crate::figure::bones(&body, &SHAPING);
            for bone in &rig {
                let name = bone.name.as_str();
                // A `*_r` bone is its `*_l` twin's mirror.
                let (stem, mirrored) = match name.strip_suffix("_r") {
                    Some(stem) => (format!("{stem}_l"), true),
                    None => (name.to_string(), false),
                };
                let mine = homo.bones.iter().find(|b| b.name == stem).unwrap_or_else(|| panic!("no bone {name}"));
                let flip = |p: [f64; 3]| if mirrored { [-p[0], p[1], p[2]] } else { p };
                for (theirs, ours) in [(bone.head, flip(mine.head)), (bone.tail, flip(mine.tail))] {
                    let d = (0..3).map(|k| (f64::from(theirs[k]) - ours[k]).abs()).fold(0.0, f64::max);
                    assert!(d < 1e-6, "{name}: {theirs:?} against {ours:?}");
                }
            }
        }
    }

    /// [`parting`] is the root of FABRICA.md's join of `(δ, f, f)` (point 3's pieces, written
    /// out here as the page has them), gives the page's table, and 0.3 of the width at
    /// [`THIGH_FIELD_FLOOR`]; under a quarter of the width there is none.
    #[test]
    fn the_parting_is_the_joins_root() {
        let join = |d: f64, f: f64, k: f64| {
            if d <= f {
                let dd = f - d;
                if dd >= k {
                    return d;
                }
                let l = (k + 2.0 * dd) / 3.0;
                d + l - k / 2.0 - (l * l + 2.0 * (l - dd) * (l - dd)) / (2.0 * k)
            } else {
                let dd = d - f;
                if dd >= k / 2.0 {
                    return f - k / 4.0;
                }
                let l = (k + dd) / 3.0;
                f + l - k / 2.0 - (2.0 * l * l + (l - dd) * (l - dd)) / (2.0 * k)
            }
        };
        let k = 0.02;
        for i in 0..=300 {
            let f = k * (0.2501 + 0.9 * f64::from(i) / 300.0);
            let d = parting(f, k).unwrap();
            assert!(join(d, f, k).abs() < 1e-12 && join(d + 1e-6, f, k) > 0.0 && (d == 0.0 || join(d - 1e-6, f, k) < 0.0), "f/k {}: δ* {d}", f / k);
        }
        for (fk, want) in [(0.33, 0.340), (0.4, 0.229), (0.5, 0.134), (1.0, 0.0), (1.5, 0.0)] {
            assert!((parting(fk * k, k).unwrap() / k - want).abs() < 5e-4, "{fk}");
        }
        assert!((parting(THIGH_FIELD_FLOOR * k, k).unwrap() / k - 0.3).abs() < 1e-9);
        assert_eq!((parting(0.25 * k, k), parting(0.2 * k, k)), (None, None));
    }
}
