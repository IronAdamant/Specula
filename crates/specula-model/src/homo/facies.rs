//! The face's features as numbers at nodes (FABRICA, "Features at the nodes", section 5; build
//! item 5): eyes, nose, mouth, ears, jaw, brows, cheeks and chin, each a feature of the human plan
//! in numbers only (no field changes: the owner's decision, until the mesher is reopened), its
//! numbers from the person's own corpus dimensions, from filed sources scaled to the person by
//! section 3's rule, or the engine's own estimates, each labelled with its source.
//!
//! **Parents.** The text hangs each feature from a landmark of section 4 (`head.sellion`,
//! `head.subnasale`, ...), which no built node is yet: section 4 is not built. Until it is, those
//! landmarks are the points of one feature `face` on `head.face` (the head joint `T`, at the
//! tragion's height), placed by section 4's derivation (heights from the corpus and the filed
//! nose and lip, depths by the right triangle from the tragion, the menton by bisection), and
//! each feature hangs from the matching `head.face.<landmark>`.
//!
//! **Placement the text does not give** (the engine's own, for the asked points only, which in
//! numbers only are never read), each carried as a number with [`Source::Engine`] on the nodes it
//! places, so that a node's table names every estimate behind its asked point: the fissure's
//! corners at the eyeball's centre depth (`back`, 1 radius behind the pupil); the alae at the subnasale's height and depth
//! (`rise`, `back`, 0); the mouth's corners 10 mm behind the stomion and at its height (`back`,
//! `rise`); the ear's centre half its breadth behind the tragion (`centre_back`; its height is
//! P11's `centre_rise`, filed); the brow's ends at the peak's height (`end_drop`, 0) and its inner
//! end at the peak's depth (`end_back`, 0); the cheek's apex under the eye's outer corner (`out`, half the opening beyond
//! the pupil), 20 mm behind the sellion's depth plus its prominence (`back`); the glabella's depth
//! by P1's rule, Young's 2/204 of the head's length in front of the sellion's (`skull_forward`, in
//! front of half the head's length: derived, as `set` is). Section 4's own
//! estimates are labelled likewise: the zygion's depth 0.4 of the menton's (`f_c`: `depth`) at the
//! tragion's height (A3: `rise`); the tragion at the head joint's depth (A5: `depth`); the gonion
//! midway between the chin station and the stomion (`rise`); the chin's end
//! radius (`r_ch`: `end_radius`). The stomion the mouth's `cleft_depth` behind the rearmost of the
//! lips' middles (M3 below; the engine's own, 1.2 mm).
//!
//! **The lips in depth** (FABRICA section 11, M1 to M3; the lead's decisions of 2026-12-10 after
//! the text's re-review): the upper and lower lips' middles stand Celebi's distances in front of
//! the line from the subnasale to the pogonion, perpendicular to it, at their own heights, by sex
//! and not scaled (the mouth's `upper_protrusion` and `lower_protrusion`); the sublabiale his
//! sulcus's depth behind the line from the placed lower lip to the pogonion, likewise (the mouth's
//! `sulcus_depth`); each filed under [`B10_CELEBI`] with his sample and his human range. The
//! stomion (`cleft_depth`) and the mouth's corners follow the lips; the chin does not move (C1).
//!
//! **Scaled filed numbers** carry beside them the file's own value (`<name>_filed`, the file's id)
//! and the scale (`<name>_scale`, the ratio of the person's corpus dimension to the same table's
//! mean), so that a default can be traced to the file's number.
//!
//! **Source ranges** (FABRICA section 11, build item (a)): a number carries, beside the
//! generator's range ([`Face::check`], unchanged), the range its source gives, with its kind (a
//! human range of a named sample, or a spread of design points) and the source's id, rounding
//! applied (each printed value widened by half its last printed digit), and attached only where
//! today's default lies inside it on every body the corpus accepts: P13 on the gonion, F5 and F6
//! on the eye, and P5 on the sum `set + back` ([`corner_range`]; F4's is the same sum), on `set`
//! and on both corners' `back`; P6 on the nose tip's `rise`, P11 on the ear's `centre_rise` and
//! P12 on the gonion's `depth` (build item (c)); P1 on the glabella's `skull_forward`, read as
//! the glabella's depth less the sellion's (build item (L-a)); Celebi's human ranges on the mouth's
//! `upper_protrusion`, `lower_protrusion` and `sulcus_depth` (the lips in depth). P18 is a reading
//! (C2; one of build item (d)'s comparisons): the chin's `forward_of_glabella`, the pogonion in
//! front of the glabella's vertical, with Celebi's mean, his range by the rule
//! ([`pogonion_range`]) and how many of his SDs the reading lies from his mean beside it, not
//! attached: it refuses no body, and its own range is unresolved, naming the text item. Every other number is "not sourced" (F9, the ear's `tilt`, among them: the text
//! reads Acharya's printed 0.77° as a standard error). The person's defaults outside a source range refuse the plan by name
//! ([`Refused::Source`]); any other face's number outside is reported ([`outside_sources`]).
//!
//! **Item (c), the eye** (FABRICA section 11, build item (c) and "Item (c)'s text"): F5's
//! `height` and F6's `tilt` are Vasanthakumar's by sex (B10 section 1.3, one sample, the
//! person's own sex's row: neither is an extension of the man's), filed under [`B10_EYE`] with
//! their sample, the file's values beside them (`height_filed`, `fissure_width_filed`,
//! `tilt_filed`). The eye corner's depth behind the sellion, the sum `set + back`, is
//! [`corner_ratio`] of the person's head length; the eyeball's `radius` stays the filed value
//! (`back` 1 radius), so `set` is derived, the sum less the radius: the engine's own estimate.
//!
//! **Item (c), the nose tip and the gonion** (P6, P12): the tip's `rise` is Young's mid size by
//! heights, 13/53 of the nose's length ([`tip_rise`], filed under [`B10_YOUNG`]; the woman's is
//! the man's ratio on her nose, labelled [`MANS_RATIO`]), with Young's printed rows beside it
//! (`sellion_filed`, `pronasale_filed`, `subnasale_filed` on the nose; the woman's labelled
//! [`MANS_ROW`]). The gonion's `depth` is a share of `f_M` by sex, Robbins's levelled
//! specification ([`gonion_depth_ratio`], filed under [`B10_TABLE_A`]), with the specification's
//! tabulated and levelled depths and its pitch beside it on the jaw.
//!
//! **Item (c), the ear** (P11, F9): the ear's centre is Young's mid size, (#44 − #43/2)/#43 =
//! −4/66 of the ear's length below the tragion ([`ear_centre_rise`], filed under [`B10_YOUNG`];
//! the woman's is the man's ratio on her ear, labelled [`MANS_RATIO`]), with his printed rows
//! beside it (`length_filed`, `above_tragion_filed` on the ear; the woman's labelled
//! [`MANS_ROW`]); every one of the ear's five nodes hangs from that centre. Its `tilt` is
//! Acharya's, sides averaged and sexes pooled ([`ear_tilt`], filed under [`B10_ACHARYA`]), with
//! the two sides' printed means beside it (`tilt_right_filed`, `tilt_left_filed`).
//!
//! **The anchor** (FABRICA section 11, "The anchor after review 19", build item (L-a)): the
//! outer eye corner stands at `ρ_E` × `tragion_top_of_head` above the tragion
//! ([`eye_corner_ratio`], the sex's median body's), the pupil `k` = (`opening`/2) sin `tilt` under
//! it; with `V` the corner's depth under the vertex, the sellion (106.3/114.5) `V` and the
//! glabella (90.1/114.5) `V` under the vertex ([`anchor`], Kennedy's men of 1965,
//! [`KENNEDY_TO_TOP`], filed beside the face's numbers with [`kennedy_sample`]). The glabella
//! leaves the head bone's head-length station (only the node moves). The eye's `drop` is derived,
//! `y_S` − `y_C` + `k`. **F3 is a guard by construction** (L7): the sellion over the outer corner
//! is (8.2/114.5) `V` on every body, so it carries no source range; a test holds it.
//!
//! **The brow's own rule** (FABRICA section 11, "The brow's own rule", BR2 to BR5; build item
//! BR7): the brow's `peak` stands at the glabella's height less `drop` (default 0, its range −5 to
//! 5 mm, all the engine's own): A7's gloss of ANSUR II's landmarks calls the glabella the brow
//! ridge's midpoint, a definition in words read as a height, not a measurement. A fourth point
//! `orbit`, the skin over the orbit's upper margin above the pupil, stands `orbit_height` above
//! `T` (Scarlat 2026's bony orbit height by sex, not scaled, the orbitale at the tragion's height
//! by ANSUR II's Frankfurt definition under A6), at the peak's depth. The outer end's depth is
//! `rim_back` behind the sellion's (Young 1993's lateral orbital plane line by sex, not scaled).
//! Both measured numbers carry their human ranges, attached ([`scarlat_sample`],
//! [`young_1993_sample`]); the brow's order (R1: the margin above the eye's upper lid; R4: the
//! peak above the margin) is the plan's second.
//!
//! **Samples and comparisons** (FABRICA section 11, build item (b)): every source range carries
//! its sample (population, n by sex, age, statistic, licence: [`young_sample`],
//! [`robbins_table_a_sample`], [`vasanthakumar_sample`], [`acharya_sample`]); a design value or a dummy specification
//! is labelled as that, never as a measured mean. Gao 2025 (non-commercial) is on the eye's
//! `height` and `tilt` as "compared against" records only ([`gao_compared`]), read by nothing that
//! makes a value; a non-commercial study taken as a source refuses the plan by name
//! (`vinculum::Bad::NonCommercial`, through `planum::emit`). The filed numbers of B1 and B9 carry
//! no sample: section 11 gives samples for B10's sources only.

use super::Homo;
use crate::nervus::planum::{Feature, Order, Plan, Point};
use crate::nervus::vinculum::{Age, Compared, Count, Extension, Kind, Licence, Number, RangeKind, Ranged, Sample, Sexes, Size, Source, SourceRange, Statistic, Sum, Target};
use crate::dmath;
use specula_core::numerus::Unit;
use specula_corpus::Sex;
use std::fmt;

/// The chin's end radius `r_ch` (section 4, the engine's own).
const R_CHIN: f64 = 0.010;
/// The gonion's depth `f_go` in front of the tragion's before build item (c) of FABRICA section
/// 11 (section 4, the engine's own: a fixed 10 mm), now [`gonion_depth_ratio`] of `f_M`. Kept for
/// the pictures test's "before" only (`Faults::before_c`).
const F_GONION_BEFORE: f64 = 0.010;
/// The face column's line depth `f_c`, a share of the menton's (section 4, the engine's own);
/// the zygion is placed at it.
const F_C: f64 = 0.4;
/// The gonion's height as a share of the way from the chin station up to the stomion (section 4:
/// midway, the engine's own).
const GONION_RISE: f64 = 0.5;
/// The nose's tip above the subnasale before build item (c) of FABRICA section 11, a share of the
/// nose's length (the engine's own), now [`tip_rise`]. Kept for the pictures test's "before" only
/// (`Faults::before_c`).
const TIP_RISE_BEFORE: f64 = 0.15;
/// The mouth's corners behind the stomion's depth (the engine's own).
const CORNER_BACK: f64 = 0.010;
/// The nose's wing at its widest point (`nose.ala`) behind the subnasale's depth, a share of the
/// nose's projection (the form mend, FORM_MEND 3.2; ESTIMATE of ours, 7 mm on the typical man). The
/// library gives the nose's breadth and protrusion and the 3D Facial Norms' nasal ala length
/// (35.15 mm on men, B1 Table 3) but not that length's landmarks, so no depth for the wing; at the
/// subnasale's own depth the wing's widest point forced its base forward of the cheek.
const ALA_BACK: f64 = 0.33;
/// M3 (FABRICA section 11, "The lips in depth"): the mouth's `cleft_depth` by default, the stomion
/// behind the rearmost of the two lips' middles, metres (the engine's own figure: Celebi's means
/// rounded leave 1.29; 1.09 mm). The stomion stands exactly `cleft_depth` behind the rearmost lip,
/// so never in front of either, and strictly behind both where `cleft_depth` is above 0 (its
/// generator's range is 0 to 6 mm).
const CLEFT_DEPTH: f64 = 0.0012;
/// The cheek's apex behind the sellion's depth, before its prominence (the engine's own).
const CHEEK_BACK: f64 = 0.020;
/// The cheek's apex beyond the pupil, a share of the eye's opening (under its outer corner).
const CHEEK_OUT: f64 = 0.5;
/// The fissure's corners behind the pupil, in eyeball radii (at the ball's centre depth).
const EYE_CORNER_BACK: f64 = 1.0;
/// The inner corner in front of the outer, in eyeball radii (the form mend, FORM_MEND 3.2; the
/// engine's own estimate): B11 puts the sellion 12.87 mm in front of a line just medial of the
/// inner corners (Young 1993, Table 22, men) and 21.9 to 23.8 mm in front of the outer corner
/// (Kennedy 1986), so the skin beside the inner corner stands about 10 mm in front of the outer;
/// the corner itself lies in the recess behind that skin, ESTIMATE 0.4 radii (4.8 mm on a man).
const EYE_INNER_FORWARD: f64 = 0.4;
/// The ear's crest stands off its plane by this share of its thickness at the back (the grid's
/// fold, `caput::rete`).
pub(crate) const EAR_CREST: f64 = 0.45;

/// How far the ear lies back from the skull (radians), turning out about its front edge: so far
/// that the crest of its back rim stands the measured protrusion out from the skull behind it
/// (the lead's ruling of 2026-12-17, FORM_MEND 3.2): `back` is the rim's reach behind the front
/// edge in the ear's plane, `crest` the crest's height off the plane;
/// `back sin t + crest cos t = protrusion`. Held between 15 and 60 degrees.
pub(crate) fn ear_lie(back: f64, crest: f64, protrusion: f64) -> f64 {
    let r = (back * back + crest * crest).sqrt().max(1e-9);
    let t = dmath::asin_f64((protrusion / r).clamp(-1.0, 0.95)) - dmath::atan2_f64(crest, back);
    t.clamp(15f64.to_radians(), 60f64.to_radians())
}

/// The fissure's middle below the pupil, a share of the fissure's height (the form mend; the
/// engine's own estimate): the upper lid covers the top of the iris and the lower touches its
/// bottom, so the pupil sits above the fissure's middle.
const FISSURE_DROP: f64 = 0.10;
/// The ear's centre behind the tragion, a share of the ear's breadth (the engine's own).
const EAR_CENTRE_BACK: f64 = 0.5;
/// The ear's centre's rise above the tragion before build item (c) of FABRICA section 11 (the
/// engine's own: at the tragion's height), now [`ear_centre_rise`] of the ear's length. Kept for
/// the pictures test's "before" only (`Faults::before_c`; the old 15° tilt is a number of the
/// test's face).
const EAR_RISE_BEFORE: f64 = 0.0;
/// The brow's depth behind the sellion's, before its ridge (metres): the fixed 12 mm the eye's
/// `set` was before build item (c) of FABRICA section 11, so that every body's brow is where it
/// was when `set` became a share of the head's length (the engine's own; the lead's decision of
/// 2026-12-07: the text's pictures item 5 keeps every face node but the eye's where it was).
const BROW_BEHIND_SELLION: f64 = 0.012;

/// An engine's own placement number, as a node carries it.
fn own(name: &str, value: f64, unit: Unit) -> Number {
    Number::new(name, value, unit, Source::Engine)
}

// FABRICA section 11 ("The face's numbers re-sourced (B10)", build item (a)): the source ranges.
// The sources' ids as "Source ids" gives them.
/// Young 1988's design values (B10 section 1.2).
pub const B10_YOUNG: &str = "B10-measured-landmarks-hands-feet-trunk.section1_2";
/// Robbins 1983's head landmarks, Table A (B10 section 1.1).
pub const B10_TABLE_A: &str = "B10-measured-landmarks-hands-feet-trunk.table-a";
/// Vasanthakumar 2013 and Wu 2015 (B10 section 1.3).
pub const B10_EYE: &str = "B10-measured-landmarks-hands-feet-trunk.section1_3";
/// Kennedy 1986's ectocanthus and sellion to the top of the head (B11 section 15).
pub const B11_EYE: &str = "B11-eye-height-sellion-orbit-toes-fingers.section15";
/// Kennedy 1986's glabella to the top of the head (B11 section 13).
pub const B11_GLABELLA: &str = "B11-eye-height-sellion-orbit-toes-fingers.section13";
/// Kennedy 1986's menton to the top of the head (B11 section 17).
pub const B11_MENTON: &str = "B11-eye-height-sellion-orbit-toes-fingers.section17";
/// Scarlat 2026's bony orbit (B11 section 14): the brow's `orbit_height`.
pub const B11_ORBIT: &str = "B11-eye-height-sellion-orbit-toes-fingers.section14";
/// Young 1993's lateral orbital plane line (B11 section 15, Table 23, the id [`B11_EYE`] has):
/// the brow's `rim_back`.
pub const B11_RIM: &str = "B11-eye-height-sellion-orbit-toes-fingers.section15";
/// The text item that resolves P18 (the chin against Celebi).
pub const ITEM_CHIN: &str = "fabrica.11.g";
/// Acharya 2025's ear inclination, Table 2 (B10 section 1.7).
pub const B10_ACHARYA: &str = "B10-measured-landmarks-hands-feet-trunk.section1_7";
/// Celebi 2013's soft-tissue rows, Table 2 (B10 section 1.1; B12 section 5).
pub const B10_CELEBI: &str = "B10-measured-landmarks-hands-feet-trunk.section1_1";

// Celebi 2013, Table 2 (B10 section 1.1; B12 section 5), mm as printed (to 0.1), mean and SD,
// (man, woman). Filed as printed: the paper states a radiographic magnification of 1.09 and does
// not say its lengths were corrected for it (B12 section 3); uncorrected, each length would be up
// to 0.5 mm less (FABRICA section 11, "What research file B12 gives the chin and the lips").
/// M1: the upper lip (Ls) in front of the line from the subnasale to the soft pogonion.
const CELEBI_UPPER_LIP: [(f64, f64); 2] = [(3.9, 1.7), (2.8, 2.1)];
/// M1: the lower lip (Li) in front of the same line.
const CELEBI_LOWER_LIP: [(f64, f64); 2] = [(2.4, 1.9), (2.1, 1.6)];
/// M2: the mentolabial sulcus (Si) behind the line from the lower lip to the soft pogonion: the
/// depth, the magnitude of the printed −5.4; −5.9 (the minus sign is the paper's convention: B12).
const CELEBI_SULCUS: [(f64, f64); 2] = [(5.4, 1.6), (5.9, 1.6)];
/// C2 (P18): mandibular prognathism, the soft pogonion in front of the glabella's vertical, in his
/// frame (a horizontal 7 degrees from sella-nasion: B12).
const CELEBI_POGONION: [(f64, f64); 2] = [(-1.9, 7.6), (-3.5, 6.9)];
/// Half the last printed digit of a value printed to 0.1 (Celebi's values; Scarlat's means).
const HALF_TENTH: f64 = 0.05;
/// The samples, as a human range names them.
const CELEBI_SAMPLE: [&str; 2] = ["celebi-2013-turkish-men-n48", "celebi-2013-turkish-women-n48"];

/// Celebi 2013's measured means, the person's sex's row (0 men, 1 women): Turkish adults of an
/// orthodontic clinic, Class I occlusion, 48 men and 48 women, 20 to 27 years; CC BY 3.0.
pub fn celebi_sample(row: usize) -> Sample {
    Sample {
        study: "celebi-2013".into(),
        population: "Turkish adults, orthodontic clinic patients, Class I occlusion, lateral cephalograms, lips at rest".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(48), women: Count::Of(48) },
        age: Age::Years { least: 20, most: 27 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::CcBy,
    }
}

/// The range beside P18's reading (FABRICA section 11, C2; the lead's decision of 2026-12-10): the
/// rule's, Celebi's mean ± 3 SD, mean and SD each widened by half the last printed digit
/// ([`human`]), mm, in his frame as printed: −24.9 to 21.1 for the men, −24.4 to 17.4 for the
/// women. Reported beside the reading, never attached: it refuses no body.
pub fn pogonion_range(row: usize) -> (f64, f64) {
    let (mean, sd) = CELEBI_POGONION[row];
    human(mean, sd, HALF_TENTH)
}

/// How many of Celebi's SDs P18's reading (mm) lies from his mean, for the sex's row: signed, +
/// in front of it (in his frame as printed; B12's shift is not applied).
pub fn pogonion_sds(row: usize, reading: f64) -> f64 {
    let (mean, sd) = CELEBI_POGONION[row];
    (reading - mean) / sd
}

/// The point at height `y` standing `d` in front of the line through `a` and `b` (each `(height,
/// depth)`, `a` above `b`), `d` the perpendicular distance in the face's middle plane (FABRICA
/// section 11, M1 and M2: the depth is the line's at `y` plus `d` over the cosine of the line's
/// lean). Negative `d`: behind it.
fn off_line(a: (f64, f64), b: (f64, f64), y: f64, d: f64) -> f64 {
    let (dy, df) = (a.0 - b.0, a.1 - b.1);
    a.1 + (y - a.0) * df / dy + d * (dy * dy + df * df).sqrt() / dy
}

/// The rule a number made from the man's rows and given to the woman carries (FABRICA section 11,
/// "How a value is scaled to the person": Young has no women), as the text words it.
pub const MANS_RATIO: &str = "the man's ratio, her dimension: the engine's own extension";

/// The rule a filed value of the man's rows carries beside the woman's number (`<name>_filed`):
/// the file's value as printed, not scaled, and no value of hers (the lead's decision of
/// 2026-12-07; the text's [`MANS_RATIO`] describes a value made for her, not this).
pub const MANS_ROW: &str = "the man's row as filed, beside her number; not scaled";

/// The extension a woman's number made from the man's rows carries ([`MANS_RATIO`]); `None` for
/// the man, whose own rows they are.
fn mans_rows(sex: Sex, rule: &str) -> Option<Extension> {
    (sex == Sex::Female).then(|| Extension { rows: Sexes::Men, rule: rule.to_owned() })
}

/// The median man's `set` (metres), the old fixed default, by which [`corner_ratio`] is set so
/// that his `set` does not move (FABRICA section 11, "Item (c)'s text").
const MEDIAN_MAN_SET: f64 = 0.012;

/// `ρ`: the eye corner's depth behind the sellion, the sum `set + back`, as a share of the head's
/// length (FABRICA section 11, "Item (c)'s text"; the engine's own estimate, the lead's decision
/// of 2026-12-07): the median man's sum, his 12 mm `set` ([`MEDIAN_MAN_SET`]) and one eyeball
/// radius (B9's axial length halved, 12.01 mm), over **his head length as the code reads it**:
/// `Body::typical(Sex::Male)`'s `head_length`, the corpus row's regression at the survey's mean
/// stature and weight (199.504272 mm), not the row's printed mean (199.505, which would give
/// 0.120347861). Computed from that body, not typed: 0.120348300 to nine figures.
pub fn corner_ratio() -> Result<f64, Refused> {
    let head = specula_corpus::Body::typical(Sex::Male).dimension("head_length").ok_or(Refused::Dimension { name: "head_length" })?;
    Ok((MEDIAN_MAN_SET + EYE_CORNER_BACK * B9_AXIAL.0 / 2000.0) / (head / 1000.0))
}

/// Kennedy 1986's USAF men of 1965 (B11 sections 15, 13 and 17; printed in cm to 0.01, here mm),
/// each below the top of the head, the head in the Frankfort plane: the ectocanthus (the outer
/// eye corner), the sellion, the glabella and the menton (FABRICA section 11, "The anchor after
/// review 19"). Measured means of one sample (n 1,236), public domain.
pub const KENNEDY_TO_TOP: [f64; 4] = [114.5, 106.3, 90.1, 223.9];

/// Kennedy 1986's USAF men of 1965: the one measured sample that carries the upper face (FABRICA
/// section 11, "The anchor, as it stands").
pub fn kennedy_sample() -> Sample {
    Sample {
        study: "kennedy-1986".into(),
        population: "USAF nonrated officers and enlisted men, 1965, standing, Frankfort plane".into(),
        sex: Sexes::Men,
        size: Size::BySex { men: Count::Of(1236), women: Count::Absent },
        age: Age::NotGiven,
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

/// `ρ_E` (FABRICA section 11, L1): the outer eye corner's height above the tragion as a share of
/// `tragion_top_of_head`, the sex's median body's (`Body::typical`, as [`corner_ratio`] reads its
/// head) `y_E` = `tragion_top_of_head` − (`sitting_height` − `eye_height_sitting`) over its
/// `tragion_top_of_head`. Computed from that body, not typed: 0.132453; 0.138654 to six figures.
pub fn eye_corner_ratio(sex: Sex) -> Result<f64, Refused> {
    let body = specula_corpus::Body::typical(sex);
    let d = |name: &'static str| body.dimension(name).ok_or(Refused::Dimension { name });
    let tth = d("tragion_top_of_head")?;
    Ok((tth - (d("sitting_height")? - d("eye_height_sitting")?)) / tth)
}

/// The face's anchor (FABRICA section 11, "The anchor after review 19", L1 and L2), metres above
/// the tragion: the outer eye corner `y_C` = `ρ_E` × `tragion_top_of_head` ([`eye_corner_ratio`]),
/// and, with `V` = `tragion_top_of_head` − `y_C`, the sellion (106.3/114.5) `V` and the glabella
/// (90.1/114.5) `V` under the vertex ([`KENNEDY_TO_TOP`]): `(y_C, y_S, y_G)`.
pub fn anchor(man: &Homo) -> Result<(f64, f64, f64), Refused> {
    let tth = dim(man, "tragion_top_of_head")?;
    let y_c = eye_corner_ratio(man.body().sex())? * tth;
    let v = tth - y_c;
    let [corner, sellion, glabella, _] = KENNEDY_TO_TOP;
    Ok((y_c, tth - sellion / corner * v, tth - glabella / corner * v))
}

/// Young's glabella and sellion to the back of the head at his small, mid and large sizes, mm
/// (B10 section 1.2, design values printed to 1 mm): the glabella's is his head length (P1; FABRICA
/// section 11, item (f), 7).
const YOUNG_GLABELLA_SELLION: [[f64; 2]; 3] = [[200.0, 198.0], [204.0, 202.0], [208.0, 206.0]];

/// P1 (item (f), 7): the glabella's depth in front of the sellion's, a share of the head's length:
/// Young's mid size, 2/204.
pub fn glabella_forward() -> f64 {
    let [g, s] = YOUNG_GLABELLA_SELLION[YOUNG_MID];
    (g - s) / g
}

/// P1's source range, the same share: Young's three sizes, the difference ±1 and the length ±0.5
/// by the rounding rule: [1/208.5, 3/199.5] (a spread of three design points).
pub fn glabella_forward_spread() -> (f64, f64) {
    YOUNG_GLABELLA_SELLION.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), [g, s]| (lo.min((g - s - 1.0) / (g + 0.5)), hi.max((g - s + 1.0) / (g - 0.5))))
}

/// Young's ectocanthus behind his sellion (#112 − #47) at his small and large sizes, mm (P5),
/// and his head length (#59), by which it is scaled to the person's. Each a difference of two
/// values printed to 1 mm: ±1 by the rounding rule (the scale is section 3's, not widened: the
/// text's printed range).
const YOUNG_CORNER: (f64, f64) = (23.0, 25.0);
const YOUNG_HEAD_LENGTH: f64 = 204.0;
/// Young's nose (B10 section 1.2, design values printed in cm to 0.1, here mm), small, mid and
/// large: the sellion (#111), the pronasale (#106) and the subnasale (#120) below the top of the
/// head (P6).
const YOUNG_NOSE: [[f64; 3]; 3] = [[105.0, 145.0, 158.0], [108.0, 148.0, 161.0], [110.0, 150.0, 165.0]];
/// Young's mid size, the row P6's default is taken from (one table).
const YOUNG_MID: usize = 1;

/// Young's tip rise and nose height at one size (mm): the pronasale above the subnasale (#120 −
/// #106) and the sellion above it (#120 − #111), both heights (P6's same-denominator rule).
fn young_tip(size: usize) -> (f64, f64) {
    let [sellion, pronasale, subnasale] = YOUNG_NOSE[size];
    (subnasale - pronasale, subnasale - sellion)
}

/// P6: the nose tip's `rise` above the subnasale, a share of the nose's length (a height, sellion
/// to subnasale): Young's mid size, 13/53 = 0.245283 (FABRICA section 11, build item (c)).
pub fn tip_rise() -> f64 {
    let (rise, height) = young_tip(YOUNG_MID);
    rise / height
}

/// P6's source range, a share of the nose's length: Young's three sizes by heights, each a
/// difference of two values printed to 1 mm, so ±1 by the rounding rule: 12/54 to 16/54 (a spread
/// of three design points).
pub fn tip_rise_spread() -> (f64, f64) {
    (0..3).map(young_tip).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (rise, height)| (lo.min((rise - 1.0) / (height + 1.0)), hi.max((rise + 1.0) / (height - 1.0))))
}

/// Young's ear (B10 section 1.2, design values printed in cm to 0.1, here mm), small, mid and
/// large: the ear's length (#43) and its length above the tragion (#44) (P11).
const YOUNG_EAR: [[f64; 2]; 3] = [[64.0, 29.0], [66.0, 29.0], [69.0, 30.0]];

/// Young's ear centre above the tragion (#44 less half #43; negative: below) and the ear's
/// length (#43) at one size (mm).
fn young_ear(size: usize) -> (f64, f64) {
    let [length, above] = YOUNG_EAR[size];
    (above - length / 2.0, length)
}

/// P11: the ear's `centre_rise` above the tragion, a share of the ear's length: Young's mid size,
/// (29 − 66/2)/66 = −4/66 = −0.060606 (FABRICA section 11, build item (c)).
pub fn ear_centre_rise() -> f64 {
    let (centre, length) = young_ear(YOUNG_MID);
    centre / length
}

/// P11's source range, a share of the ear's length: Young's three sizes, the centre widened by
/// ±0.75 (#44 ±0.5 and half of #43 ±0.25, each printed to 1 mm) and the length by ±0.5, the
/// ratio's least and most over the four corners of each: −5.25/68.5 to −2.25/64.5 (a spread of
/// three design points).
pub fn ear_centre_rise_spread() -> (f64, f64) {
    let mut out = (f64::INFINITY, f64::NEG_INFINITY);
    for (centre, length) in (0..3).map(young_ear) {
        for (dc, dl) in [(-0.75, -0.5), (-0.75, 0.5), (0.75, -0.5), (0.75, 0.5)] {
            let r = (centre + dc) / (length + dl);
            out = (out.0.min(r), out.1.max(r));
        }
    }
    out
}

/// Acharya 2025's ear inclination to the vertical (B10 section 1.7, Table 2, degrees as
/// printed): right and left, sexes pooled (F9).
const ACHARYA_INCLINATION: [f64; 2] = [15.1, 14.6];

/// F9: the ear's `tilt`, Acharya's two sides averaged, (15.1 + 14.6)/2 = 14.85°, both sexes (FABRICA
/// section 11, build item (c)).
pub fn ear_tilt() -> f64 {
    (ACHARYA_INCLINATION[0] + ACHARYA_INCLINATION[1]) / 2.0
}

/// Robbins's specification for the sex (Table A's row: the mid male for the man, the small female
/// for the woman; size-matched, the lead's decision of 2026-12-07).
fn robbins_row(sex: Sex) -> usize {
    usize::from(sex == Sex::Female)
}

/// P12: the gonion's depth in front of the tragion, a share of `f_M`, by sex: the levelled
/// gonion's depth over the levelled gnathion's of one specification ([`robbins_row`]): the man's
/// 648/6858 = 0.094488, the woman's 696/6453 = 0.107857 (FABRICA section 11, build item (c)).
pub fn gonion_depth_ratio(sex: Sex) -> f64 {
    let l = robbins_levelled()[robbins_row(sex)];
    l[0] / l[1]
}

/// The pitch of Robbins's head in one specification (degrees): the Frankfurt line, tragion to
/// infraorbitale, above the level, by which [`robbins_levelled`] turns the table.
pub fn robbins_pitch(row: usize) -> f64 {
    let t = ROBBINS_TABLE_A[row];
    dmath::atan2_f64(t[7] - t[1], t[6] - t[0]).to_degrees()
}
/// Robbins's Table A (B10 section 1.1), mm, each printed to 1 mm, for the mid male, the small
/// female and the large male: the tragion, the gonion, the gnathion and the soft-tissue
/// infraorbitale, each (x forward, z up) in his H-point frame. Less the tragion they are the
/// derived table: the gonion in front and below, the gnathion in front and below, and the
/// Frankfurt line's run and rise.
const ROBBINS_TABLE_A: [[f64; 8]; 3] = [
    [-185.0, 614.0, -173.0, 544.0, -101.0, 511.0, -96.0, 620.0],
    [-180.0, 545.0, -167.0, 484.0, -91.0, 465.0, -103.0, 550.0],
    [-212.0, 646.0, -195.0, 576.0, -108.0, 555.0, -128.0, 650.0],
];
/// Vasanthakumar's fissure (B10 section 1.3), mm, man; woman: the height over the pupil, its
/// SD, the width (n 100 by sex, South Indian, 18 to 26).
const VASANTHAKUMAR_FISSURE: [(f64, f64, f64); 2] = [(11.30, 1.66, 31.08), (11.58, 1.65, 29.90)];
/// Vasanthakumar's fissure tilt, degrees, man; woman: mean and SD.
const VASANTHAKUMAR_TILT: [(f64, f64); 2] = [(5.05, 2.47), (6.10, 2.85)];
/// The samples, as a human range names them.
const VASANTHAKUMAR_SAMPLE: [&str; 2] = ["vasanthakumar-2013-south-indian-men-n100", "vasanthakumar-2013-south-indian-women-n100"];
/// Half the last printed digit of Vasanthakumar's values (printed to 0.01).
const HALF_CENTI: f64 = 0.005;

// The brow's own rule (FABRICA section 11, "The brow's own rule", BR3 to BR5), each typed against
// B11 as entered.
/// Scarlat 2026's bony orbit height, right side (OBH), mm, man; woman: mean and SD (B11 14a,
/// Table 4: 33.2 ± 2.16; 32.8 ± 2.08). The mean is printed to 0.1, the SD to 0.01.
pub const SCARLAT_OBH: [(f64, f64); 2] = [(33.2, 2.16), (32.8, 2.08)];
/// The samples, as a human range names them (78 men, 85 women).
const SCARLAT_SAMPLE: [&str; 2] = ["scarlat-2026-romanian-men-n78", "scarlat-2026-romanian-women-n85"];
/// Young 1993's sellion in front of the lateral orbital plane line (Table 23), mm, man; woman:
/// mean and SD (B11 15: 32.99 ± 3.44, n 38; 29.56 ± 3.80, n 58), both printed to 0.01.
pub const YOUNG_1993_RIM: [(f64, f64); 2] = [(32.99, 3.44), (29.56, 3.80)];
/// The samples, as a human range names them (this row's n).
const YOUNG_1993_SAMPLE: [&str; 2] = ["young-1993-us-civilian-men-n38", "young-1993-us-civilian-women-n58"];

// The samples (FABRICA section 11, "What each source is"; build item (b)), as B10 gives them.
/// Young 1988's design values: US male aviators, no women, n not given.
pub fn young_sample() -> Sample {
    Sample {
        study: "young-1988".into(),
        population: "US male aviators (1960s to 1980s surveys), standing, Frankfurt plane".into(),
        sex: Sexes::Men,
        size: Size::BySex { men: Count::NotGiven, women: Count::Absent },
        age: Age::NotGiven,
        statistic: Statistic::DesignValue,
        licence: Licence::PublicDomain,
    }
}

/// Robbins 1983's Table A: three dummy specifications, no people; levelled under A6 here.
pub fn robbins_table_a_sample() -> Sample {
    Sample {
        study: "robbins-1983".into(),
        population: "dummy specifications, seated: mid-size male, small female (151.1 cm), large male (186.4 cm); levelled under A6".into(),
        sex: Sexes::Both,
        size: Size::NoPeople,
        age: Age::NotGiven,
        statistic: if faults().table_a_as_clay { Statistic::ClayPoint } else { Statistic::DummySpecification },
        licence: Licence::UnclearUsed,
    }
}

/// Vasanthakumar 2013's measured means, the person's sex's row (0 men, 1 women).
pub fn vasanthakumar_sample(row: usize) -> Sample {
    Sample {
        study: "vasanthakumar-2013".into(),
        population: "South Indian".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(100), women: Count::Of(100) },
        age: Age::Years { least: 18, most: 26 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::UnclearUsed,
    }
}

/// Acharya 2025's measured means (B10 section 1.7, Table 2): South Indian, sexes pooled, n 40,
/// young adults; CC BY 4.0.
pub fn acharya_sample() -> Sample {
    Sample {
        study: "acharya-2025".into(),
        population: "South Indian".into(),
        sex: Sexes::Both,
        size: Size::Pooled { n: 40 },
        age: Age::Said("young adults".into()),
        statistic: Statistic::MeasuredMean,
        licence: Licence::CcBy,
    }
}

/// Scarlat 2026's measured means (B11 section 14a, Table 4), the person's sex's row (0 men, 1
/// women): contemporary Romanian adults, head CT (bone, not skin); 78 men (age 42.65 ± 14.67) and
/// 85 women (45.02 ± 16.24); CC BY 4.0.
pub fn scarlat_sample(row: usize) -> Sample {
    Sample {
        study: "scarlat-2026".into(),
        population: "Romanian adults, head CT, the bony orbit".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(78), women: Count::Of(85) },
        age: Age::Said("adults".into()),
        statistic: Statistic::MeasuredMean,
        licence: Licence::CcBy,
    }
}

/// Young 1993's measured means (B11 section 15, Table 23), the person's sex's row (0 men, 1
/// women): US civilians, 17 to 69, mostly white; this row 38 men, 58 women (not Young 1988's
/// design values, [`young_sample`]); public domain.
pub fn young_1993_sample(row: usize) -> Sample {
    Sample {
        study: "young-1993".into(),
        population: "US civilians, mostly white".into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(38), women: Count::Of(58) },
        age: Age::Years { least: 17, most: 69 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

/// Gao 2025's measured means (B10 section 1.3, Table 2), compared against only: the population
/// (0 Caucasian, 1 Chinese) and the person's sex's row (0 men, 1 women).
fn gao_sample(population: usize, row: usize) -> Sample {
    let (name, men, women) = [("Caucasian", 42, 59), ("Chinese", 19, 27)][population];
    Sample {
        study: "gao-2025".into(),
        population: name.into(),
        sex: if row == 0 { Sexes::Men } else { Sexes::Women },
        size: Size::BySex { men: Count::Of(men), women: Count::Of(women) },
        age: Age::Years { least: 18, most: 30 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::NonCommercial,
    }
}

/// Gao's PFH/PFW, Caucasian, men; women (Table 2, printed): F5's comparison.
const GAO_FISSURE_RATIO: [f64; 2] = [0.37, 0.39];
/// Gao's 2D canthal angle CT_2D, degrees, [Caucasian, Chinese] by [men, women] (Table 2,
/// printed): F6's comparison as B10 reads it, 180° less the angle.
const GAO_CANTHAL_2D: [[f64; 2]; 2] = [[179.22, 177.60], [175.11, 173.99]];

/// The "compared against" records of the eye's `height` (F5) and `tilt` (F6) for the person's
/// sex's row: Gao 2025, non-commercial, never a source.
pub fn gao_compared(row: usize) -> (Compared, [Compared; 2]) {
    let moved = if faults().gao_moved { 1.0 } else { 0.0 };
    let height = Compared { source: B10_EYE.to_owned(), sample: gao_sample(0, row), reads: GAO_FISSURE_RATIO[row] + moved, unit: Unit::Ratio, note: "PFH/PFW: the fissure's height over its width, against ours over the eye's opening".into() };
    let tilt = |population: usize| Compared { source: B10_EYE.to_owned(), sample: gao_sample(population, row), reads: 180.0 - GAO_CANTHAL_2D[population][row] + moved, unit: Unit::Deg, note: "B10's reading: 180 degrees less the 2D canthal angle (the paper states no sign convention)".into() };
    (height, [tilt(0), tilt(1)])
}

/// A human range of a ratio by the rounding rule: the numerator's mean ± 3 SD over the
/// denominator's mean, each printed value first widened by `half` the way that widens the range.
pub fn human_ratio(mean: f64, sd: f64, over: f64, half: f64) -> (f64, f64) {
    let reach = 3.0 * (sd + half);
    ((mean - half - reach) / (over + half), (mean + half + reach) / (over - half))
}

/// A human range by the rounding rule: the mean ± 3 SD, each widened by `half` (a source that
/// prints both to the same digit; else [`human_halves`]).
pub fn human(mean: f64, sd: f64, half: f64) -> (f64, f64) {
    human_halves(mean, sd, half, half)
}

/// A human range by the rounding rule when the source prints the mean and the SD to different
/// digits (FABRICA section 11, "The brow's own rule", BR5: Scarlat's mean to 0.1, his SD to 0.01):
/// the mean widened by `mean_half`, the SD by `sd_half`, then the mean ± 3 SD.
pub fn human_halves(mean: f64, sd: f64, mean_half: f64, sd_half: f64) -> (f64, f64) {
    let reach = 3.0 * (sd + sd_half);
    (mean - mean_half - reach, mean + mean_half + reach)
}

/// Robbins's three specifications levelled (FABRICA section 11, "Frames": turned about the
/// tragion so the Frankfurt line is level, `d' = d cos θ + h sin θ`, `h' = −d sin θ + h cos θ`),
/// mm: the gonion's depth, the gnathion's depth, the gonion above the gnathion, the gnathion
/// below the tragion.
pub fn robbins_levelled() -> [[f64; 4]; 3] {
    ROBBINS_TABLE_A.map(|t| level(&t))
}

/// One specification of Table A levelled (the order of [`robbins_levelled`]).
fn level(t: &[f64; 8]) -> [f64; 4] {
    // Less the tragion: in front, and below (the infraorbitale's below is minus its rise).
    let less = |k: usize| (t[k] - t[0], t[1] - t[k + 1]);
    let ((gd, gb), (nd, nb), (run, drop)) = (less(2), less(4), less(6));
    let rise = -drop;
    let r = (rise * rise + run * run).sqrt();
    let (c, s) = (run / r, rise / r);
    let turn = |d: f64, below: f64| (d * c - below * s, -d * s - below * c);
    let ((go_d, go_h), (gn_d, gn_h)) = (turn(gd, gb), turn(nd, nb));
    [go_d, gn_d, go_h - gn_h, -gn_h]
}

/// The spread of a ratio of levelled values over Robbins's three specifications, the rounding
/// rule by its letter: every printed Table A coordinate ±0.5 mm, the ratio taken at each of the
/// 2⁸ corners of that box (the rotation's angle included), least and most over all three.
fn robbins_spread(ratio: impl Fn(&[f64; 4]) -> (f64, f64)) -> (f64, f64) {
    let mut out = (f64::INFINITY, f64::NEG_INFINITY);
    for t in ROBBINS_TABLE_A {
        for corner in 0u32..256 {
            let at: [f64; 8] = std::array::from_fn(|k| t[k] + if corner >> k & 1 == 1 { 0.5 } else { -0.5 });
            let (a, b) = ratio(&level(&at));
            out = (out.0.min(a / b), out.1.max(a / b));
        }
    }
    out
}

/// P5's source range as the text gives it, on the sum `set + back` (metres): Young's three sizes,
/// 23 to 25 ±1, times the person's head length (metres) over his 204 (a spread of three design
/// points). Attached to the eye's `set` and both corners' `back` (build item (c)).
pub fn corner_range(face: &Face, head_length: f64) -> SourceRange {
    let scale = head_length / YOUNG_HEAD_LENGTH;
    let sum = Sum { name: "set_back".into(), terms: vec!["set".into(), "back".into()], value: face.eye_set + EYE_CORNER_BACK * face.eye_radius, unit: Unit::M };
    SourceRange::Range(Ranged { kind: RangeKind::Spread { points: 3 }, least: (YOUNG_CORNER.0 - 1.0) * scale, most: (YOUNG_CORNER.1 + 1.0) * scale, source: B10_YOUNG.to_owned(), sample: young_sample(), sum: Some(sum) })
}

/// P12's spread, the gonion's depth over the gnathion's (a share of `f_M`), rounding applied.
pub fn gonion_depth_spread() -> (f64, f64) {
    robbins_spread(|l| (l[0], l[1]))
}

/// P13's spread of `p`, the gonion above the gnathion over the tragion-to-gnathion height,
/// rounding applied.
pub fn gonion_share_spread() -> (f64, f64) {
    robbins_spread(|l| (l[2], l[3]))
}

/// Why the face's numbers made no plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A corpus dimension the face reads is not the body's.
    Dimension { name: &'static str },
    /// A number out of its range (FABRICA section 5's tables; every range the engine's own).
    Range { feature: &'static str, number: &'static str, value: f64, least: f64, most: f64 },
    /// A validity relation fails: which, and its two sides.
    Relation { feature: &'static str, relation: &'static str, left: f64, right: f64 },
    /// The menton's equation has no root on its interval (section 4): `h(y) = (y_S − y)² +
    /// (f_S − f_M(y))² − L²` on `[lo, hi]` (metres) must fall from above 0 (`h_lo`) to below 0
    /// (`h_hi`), `length` being `L`; `halvings` is how many the bisection made (0: the bracket
    /// failed; [`MENTON_HALVINGS`]: it did not narrow to 1e-9 m).
    Menton { length: f64, lo: f64, hi: f64, h_lo: f64, h_hi: f64, halvings: u32 },
    /// The person has no head bone.
    NoHead,
    /// A default outside its source range (FABRICA section 11, "Ranges"): the feature (with
    /// `.point` where a point carries the number), the number,
    /// what was read (its value, or its sum's), the range, its kind and its source's id. Only the
    /// person's defaults are refused so; any other face's number outside is reported on it
    /// ([`outside_sources`], which also gives the unit and the sum's name), never refused.
    Source { feature: String, number: String, value: f64, least: f64, most: f64, kind: RangeKind, source: String },
}

/// The most halvings of the menton's bisection (section 4: to 1e-9 m, at most 64).
pub const MENTON_HALVINGS: u32 = 64;

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Dimension { name } => write!(f, "the body has no corpus dimension '{name}', which the face reads"),
            Refused::Range { feature, number, value, least, most } => write!(f, "the {feature}'s '{number}' is {value}, outside {least} to {most}"),
            Refused::Relation { feature, relation, left, right } => write!(f, "the {feature}'s relation '{relation}' fails: {left} against {right}"),
            Refused::Menton { length, lo, hi, h_lo, h_hi, halvings } => write!(f, "the menton's equation has no root found on [{lo}, {hi}] m (L {length} m; h {h_lo} at the low end and {h_hi} at the high, a fall from above 0 to below needed; {halvings} halvings; FABRICA section 4)"),
            Refused::NoHead => write!(f, "the person has no head bone"),
            Refused::Source { feature, number, value, least, most, kind, source } => {
                write!(f, "the {feature}'s default '{number}' reads {value}, outside its source range {least} to {most} ({} of {source}; FABRICA section 11)", kind.code())
            }
        }
    }
}

/// The seeded faults (tests only): each `false` here.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The mouth's breadth taken as the filed mean, unscaled.
    unscaled: bool,
    /// A hand-mirrored pair's right point (the nose's `ala_r`) with its `x` sign flipped.
    twin_sign: bool,
    /// The default eye `tilt` 13° (inside the generator's range, outside the man's human range).
    tilt_outside: bool,
    /// The woman's F6 widened inward by the rounding rule (review 11's seed 2).
    f6_inward: bool,
    /// The woman's F5 from the men's row, still named the women's sample (seed 4).
    f5_mens_row: bool,
    /// Robbins's Table A labelled clay points, not dummy specifications (item (b)'s seed).
    table_a_as_clay: bool,
    /// The default eye `tilt` read from Gao's comparison, which must never feed a value (item
    /// (b)'s seed).
    gao_feeds: bool,
    /// Every Gao reading moved by 1 (not a fault: the variation the "never feeds" test makes).
    gao_moved: bool,
    /// P6's, P11's and P12's defaults as they were before build item (c) (the tip 0.15 of the
    /// nose's length, the ear's centre at the tragion's height, the gonion 10 mm in front of the
    /// tragion): the pictures test's "before".
    before_c: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const { std::cell::Cell::new(Faults { unscaled: false, twin_sign: false, tilt_outside: false, f6_inward: false, f5_mens_row: false, table_a_as_clay: false, gao_feeds: false, gao_moved: false, before_c: false }) };
    /// The last plan's `f_M` (metres), which P12's owed pin reads its range by.
    static F_M: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

fn faults() -> Faults {
    #[cfg(test)]
    {
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// The face's numbers (metres, `tilt`s in degrees, `scale` a ratio), FABRICA section 5.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub scale: f64,
    pub join: f64,
    pub eye_spacing: f64,
    pub eye_drop: f64,
    pub eye_radius: f64,
    pub eye_set: f64,
    pub eye_opening: f64,
    pub eye_height: f64,
    pub eye_tilt: f64,
    pub nose_length: f64,
    pub nose_projection: f64,
    pub nose_breadth: f64,
    pub nose_root: f64,
    pub mouth_breadth: f64,
    pub mouth_upper: f64,
    pub mouth_lower: f64,
    pub mouth_red_upper: f64,
    pub mouth_red_lower: f64,
    /// M1: the upper lip's middle in front of the subnasale-to-pogonion line (Celebi's, by sex).
    pub mouth_upper_protrusion: f64,
    /// M1: the lower lip's middle in front of the same line.
    pub mouth_lower_protrusion: f64,
    /// M2: the sublabiale behind the line from the placed lower lip to the pogonion.
    pub mouth_sulcus_depth: f64,
    /// M3: the stomion behind the rearmost of the two lips' middles (the engine's own).
    pub mouth_cleft_depth: f64,
    pub mouth_open: f64,
    pub ear_length: f64,
    pub ear_breadth: f64,
    pub ear_protrusion: f64,
    pub ear_tilt: f64,
    pub ear_thickness: f64,
    pub jaw_breadth: f64,
    pub brow_ridge: f64,
    pub brow_drop: f64,
    pub brow_length: f64,
    pub brow_orbit_height: f64,
    pub brow_rim_back: f64,
    pub cheek_prominence: f64,
    pub cheek_drop: f64,
    pub chin_breadth: f64,
}

/// A filed mean for the sex: (man, woman), millimetres.
fn by_sex(sex: Sex, (man, woman): (f64, f64)) -> f64 {
    match sex {
        Sex::Male => man,
        Sex::Female => woman,
    }
}

// The filed means (mm, man; woman), each checked against its file as typed.
/// B1 Table 2 (NIOSH): subnasale to sellion.
const NIOSH_NOSE_LENGTH: (f64, f64) = (52.0, 48.2);
/// B1 Table 2: nose protrusion.
const NIOSH_NOSE_PROTRUSION: (f64, f64) = (21.1, 19.8);
/// B1 Table 2: nose breadth (al to al).
const NIOSH_NOSE_BREADTH: (f64, f64) = (36.6, 33.2);
/// B1 Table 2: nasal root breadth.
const NIOSH_NASAL_ROOT: (f64, f64) = (16.6, 16.3);
/// B1 Table 2: lip length (ch to ch, the mouth's breadth).
const NIOSH_LIP_LENGTH: (f64, f64) = (51.1, 48.0);
/// B1 Table 2: bigonial breadth.
const NIOSH_BIGONIAL: (f64, f64) = (120.4, 110.1);
/// B1 Table 2: bizygomatic breadth (the population's mean, for scaling).
const NIOSH_BIZYGOMATIC: (f64, f64) = (143.5, 135.1);
/// B1 Table 3 (3D Facial Norms): palpebral fissure length.
const NORMS_FISSURE: (f64, f64) = (28.56, 27.70);
/// B1 Table 3: upper lip height (sn to sto).
const NORMS_UPPER_LIP: (f64, f64) = (22.03, 20.47);
/// B1 Table 3: lower lip height (sto to sl).
const NORMS_LOWER_LIP: (f64, f64) = (19.10, 17.69);
/// B1 Table 3: upper and lower vermilion heights.
const NORMS_RED_UPPER: (f64, f64) = (7.64, 7.56);
const NORMS_RED_LOWER: (f64, f64) = (8.99, 8.88);
/// B1 Table 3: morphological facial height (n to gn: the population's, for scaling).
const NORMS_FACE_HEIGHT: (f64, f64) = (126.58, 118.35);
/// B1 Table 3: maximum cranial length and width (for scaling the depths).
const NORMS_CRANIAL_LENGTH: (f64, f64) = (198.05, 187.00);
const NORMS_CRANIAL_WIDTH: (f64, f64) = (152.01, 145.72);
/// B1 Table 3: cranial base width (t to t).
const NORMS_BASE_WIDTH: (f64, f64) = (147.14, 138.48);
/// B1 Table 3: upper, middle and lower facial depths (tragion to n, sn, gn).
const NORMS_DEPTH_N: (f64, f64) = (125.87, 118.22);
const NORMS_DEPTH_SN: (f64, f64) = (131.68, 123.16);
const NORMS_DEPTH_GN: (f64, f64) = (150.80, 138.66);
/// B9 section 3: eyeball axial length (mm: male 24.02 -> 12.01 mm, female 23.44 -> 11.72 mm).
const B9_AXIAL: (f64, f64) = (24.02, 23.44);

// A filed source's id: the file's stem in `docs/research/library/`, then its table or section
// (the node type's id grammar has no '#': a '.' joins them).
const B1_T2: &str = "B1-face-measurements.table2";
const B1_T3: &str = "B1-face-measurements.table3";
const B9_S3: &str = "B9-face-teeth-eye-ear-dimensions.section3";

/// A corpus dimension of the body, metres.
fn dim(man: &Homo, name: &'static str) -> Result<f64, Refused> {
    man.body().dimension(name).map(|mm| mm / 1000.0).ok_or(Refused::Dimension { name })
}

/// The corpus's `interpupillary_breadth`, metres (the row is stored in millimetres: FABRICA build
/// item 2, held by `specula-corpus`'s plausibility test).
fn pupils(man: &Homo) -> Result<f64, Refused> {
    dim(man, "interpupillary_breadth")
}

impl Face {
    /// The person's defaults (section 5's tables).
    pub fn of(man: &Homo) -> Result<Face, Refused> {
        let sex = man.body().sex();
        let filed = |m: (f64, f64)| by_sex(sex, m) / 1000.0;
        let bizyg = dim(man, "bizygomatic_breadth")?;
        let by_zygion = |m: (f64, f64)| if faults().unscaled { filed(m) } else { filed(m) * bizyg / filed(NIOSH_BIZYGOMATIC) };
        let by_face = filed(NORMS_FACE_HEIGHT);
        let msl = dim(man, "menton_sellion_length")?;
        let opening = filed(NORMS_FISSURE);
        let jaw = filed(NIOSH_BIGONIAL) * bizyg / filed(NIOSH_BIZYGOMATIC);
        let radius = filed(B9_AXIAL) / 2.0;
        let row = usize::from(sex == Sex::Female);
        // F5: Vasanthakumar's height over width of one table and sex, on our opening.
        let (fissure_height, _, fissure_width) = VASANTHAKUMAR_FISSURE[row];
        // P5 and F4: the sum `set + back` is ρ times the head's length; `set` is the sum less
        // `back` (one radius).
        let corner = corner_ratio()? * dim(man, "head_length")?;
        let mut face = Face {
            scale: 1.0,
            join: 0.003,
            eye_spacing: pupils(man)?,
            eye_drop: 0.0,
            eye_radius: radius,
            eye_set: corner - EYE_CORNER_BACK * radius,
            eye_opening: opening,
            eye_height: fissure_height / fissure_width * opening,
            eye_tilt: if faults().tilt_outside {
                13.0
            } else if faults().gao_feeds {
                gao_compared(row).1[0].reads
            } else {
                VASANTHAKUMAR_TILT[row].0
            },
            nose_length: filed(NIOSH_NOSE_LENGTH),
            nose_projection: filed(NIOSH_NOSE_PROTRUSION),
            nose_breadth: by_zygion(NIOSH_NOSE_BREADTH),
            nose_root: filed(NIOSH_NASAL_ROOT),
            mouth_breadth: by_zygion(NIOSH_LIP_LENGTH),
            mouth_upper: filed(NORMS_UPPER_LIP) * msl / by_face,
            mouth_lower: filed(NORMS_LOWER_LIP) * msl / by_face,
            mouth_red_upper: filed(NORMS_RED_UPPER),
            mouth_red_lower: filed(NORMS_RED_LOWER),
            // M1 and M2 (FABRICA section 11, "The lips in depth"): Celebi's means by sex, not
            // scaled (the line they hang from scales with the face).
            mouth_upper_protrusion: CELEBI_UPPER_LIP[row].0 / 1000.0,
            mouth_lower_protrusion: CELEBI_LOWER_LIP[row].0 / 1000.0,
            mouth_sulcus_depth: CELEBI_SULCUS[row].0 / 1000.0,
            mouth_cleft_depth: CLEFT_DEPTH,
            mouth_open: 0.0,
            ear_length: dim(man, "ear_length")?,
            ear_breadth: dim(man, "ear_breadth")?,
            ear_protrusion: dim(man, "ear_protrusion")?,
            ear_tilt: ear_tilt(),
            ear_thickness: 0.006,
            jaw_breadth: jaw,
            brow_ridge: 0.012,
            // The brow's own rule (FABRICA section 11, BR2 and BR4): the peak at the glabella's
            // height (A7's gloss read as a height, the engine's own); the orbit's upper margin
            // Scarlat's OBH above T by sex, not scaled; the outer end Young 1993's rim line behind
            // the sellion by sex, not scaled.
            brow_drop: 0.0,
            brow_length: 1.6 * opening,
            brow_orbit_height: SCARLAT_OBH[row].0 / 1000.0,
            brow_rim_back: YOUNG_1993_RIM[row].0 / 1000.0,
            cheek_prominence: 0.008,
            cheek_drop: 0.025,
            chin_breadth: 0.30 * jaw,
        };
        // Item (f) on the anchor (FABRICA section 11, (L-a)): `drop`, the pupil below the sellion,
        // derived: `y_S` − `y_C` + `k`, the pupil `k` = (`opening`/2) sin `tilt` under the outer
        // corner ([`anchor`]).
        let (y_c, y_s, _) = anchor(man)?;
        let k = face.eye_opening / 2.0 * dmath::sin_cos_f64(face.eye_tilt.to_radians()).0;
        face.eye_drop = y_s - y_c + k;
        Ok(face)
    }

    /// Every number: its feature, name, value, unit, source and range (section 5's tables).
    pub fn table(&self) -> Vec<(&'static str, &'static str, f64, Unit, Source, f64, f64)> {
        let c = |d: &str| Source::Corpus(d.to_owned());
        let fl = |id: &str| Source::Filed(id.to_owned());
        let e = || Source::Engine;
        vec![
            ("face", "scale", self.scale, Unit::Ratio, e(), 0.5, 2.0),
            ("face", "join", self.join, Unit::M, e(), 0.001, 0.020),
            ("eye", "spacing", self.eye_spacing, Unit::M, c("interpupillary_breadth"), 0.040, 0.110),
            // Derived (FABRICA section 11, (L-a)): `y_S` − `y_C` + `k`, the engine's own on Kennedy's
            // proportions ([`anchor`]). F3 is a guard by construction (L7): no source range.
            ("eye", "drop", self.eye_drop, Unit::M, e(), -0.020, 0.060),
            ("eye", "radius", self.eye_radius, Unit::M, fl(B9_S3), 0.008, 0.030),
            // Derived (P5's sum less `back`, [`corner_ratio`]): the engine's own estimate.
            ("eye", "set", self.eye_set, Unit::M, e(), -0.005, 0.030),
            ("eye", "opening", self.eye_opening, Unit::M, fl(B1_T3), 0.015, 0.060),
            // F5 and F6 (section 11, build item (c)): Vasanthakumar's, by sex; their sample is
            // given in [`plan_with`].
            ("eye", "height", self.eye_height, Unit::M, fl(B10_EYE), 0.002, 0.040),
            ("eye", "tilt", self.eye_tilt, Unit::Deg, fl(B10_EYE), -15.0, 25.0),
            ("nose", "length", self.nose_length, Unit::M, fl(B1_T2), 0.020, 0.080),
            ("nose", "projection", self.nose_projection, Unit::M, fl(B1_T2), 0.0, 0.040),
            ("nose", "breadth", self.nose_breadth, Unit::M, fl(B1_T2), 0.010, 0.060),
            ("nose", "root", self.nose_root, Unit::M, fl(B1_T2), 0.008, 0.030),
            ("mouth", "breadth", self.mouth_breadth, Unit::M, fl(B1_T2), 0.020, 0.080),
            ("mouth", "upper", self.mouth_upper, Unit::M, fl(B1_T3), 0.008, 0.035),
            ("mouth", "lower", self.mouth_lower, Unit::M, fl(B1_T3), 0.008, 0.035),
            ("mouth", "red_upper", self.mouth_red_upper, Unit::M, fl(B1_T3), 0.0, 0.020),
            ("mouth", "red_lower", self.mouth_red_lower, Unit::M, fl(B1_T3), 0.0, 0.020),
            // M1 and M2: Celebi's, by sex; their sample and source ranges are given in
            // [`plan_with`]. The generator's ranges are the engine's own.
            ("mouth", "upper_protrusion", self.mouth_upper_protrusion, Unit::M, fl(B10_CELEBI), -0.010, 0.015),
            ("mouth", "lower_protrusion", self.mouth_lower_protrusion, Unit::M, fl(B10_CELEBI), -0.010, 0.015),
            ("mouth", "sulcus_depth", self.mouth_sulcus_depth, Unit::M, fl(B10_CELEBI), 0.0, 0.015),
            // M3: the engine's own (the lead's generator range, 2026-12-10).
            ("mouth", "cleft_depth", self.mouth_cleft_depth, Unit::M, e(), 0.0, 0.006),
            // The lead's choice (a closed mouth), refused above 0 until carving exists (G1).
            ("mouth", "open", self.mouth_open, Unit::M, e(), 0.0, 0.0),
            ("ear", "length", self.ear_length, Unit::M, c("ear_length"), 0.030, 0.090),
            ("ear", "breadth", self.ear_breadth, Unit::M, c("ear_breadth"), 0.015, 0.050),
            ("ear", "protrusion", self.ear_protrusion, Unit::M, c("ear_protrusion"), 0.005, 0.040),
            // F9 (section 11, build item (c)): Acharya's, sexes pooled; its sample is given in
            // [`plan_with`].
            ("ear", "tilt", self.ear_tilt, Unit::Deg, fl(B10_ACHARYA), -10.0, 35.0),
            ("ear", "thickness", self.ear_thickness, Unit::M, e(), 0.002, 0.015),
            ("jaw", "breadth", self.jaw_breadth, Unit::M, fl(B1_T2), 0.080, 0.160),
            ("brow", "ridge", self.brow_ridge, Unit::M, e(), 0.0, 0.025),
            // The brow's own rule (BR5): `drop` the engine's own, both ends of its range too (no
            // human range); `orbit_height` and `rim_back` measured, their generator ranges the two
            // sexes' human ranges joined and rounded out to the millimetre.
            ("brow", "drop", self.brow_drop, Unit::M, e(), -0.005, 0.005),
            ("brow", "length", self.brow_length, Unit::M, e(), 0.020, 0.070),
            ("brow", "orbit_height", self.brow_orbit_height, Unit::M, fl(B11_ORBIT), 0.026, 0.040),
            ("brow", "rim_back", self.brow_rim_back, Unit::M, fl(B11_RIM), 0.018, 0.044),
            ("cheek", "prominence", self.cheek_prominence, Unit::M, e(), 0.0, 0.020),
            ("cheek", "drop", self.cheek_drop, Unit::M, e(), 0.010, 0.050),
            ("chin", "breadth", self.chin_breadth, Unit::M, e(), 0.010, 0.060),
        ]
    }

    /// The ranges and the validity relations (section 5: the fissure lies on the eyeball).
    pub fn check(&self) -> Result<(), Refused> {
        for (feature, number, value, _, _, least, most) in self.table() {
            if !(value >= least && value <= most) {
                return Err(Refused::Range { feature, number, value, least, most });
            }
        }
        if self.eye_opening > 2.6 * self.eye_radius {
            return Err(Refused::Relation { feature: "eye", relation: "opening <= 1.3 x 2 radius", left: self.eye_opening, right: 2.6 * self.eye_radius });
        }
        if self.eye_height > 2.0 * self.eye_radius {
            return Err(Refused::Relation { feature: "eye", relation: "height <= 2 radius", left: self.eye_height, right: 2.0 * self.eye_radius });
        }
        // Each fissure on its own side (section 3's relation, section 5's rule): the inner
        // corner's `x` (half the spacing less half the opening across, at the tilt) is nearer the
        // middle than the outer's and above 0 (every number is finite here: the ranges hold).
        let (_, cos_e) = dmath::sin_cos_f64(self.eye_tilt.to_radians());
        let (inner, outer) = (self.eye_spacing / 2.0 - self.eye_opening / 2.0 * cos_e, self.eye_spacing / 2.0 + self.eye_opening / 2.0 * cos_e);
        if inner >= outer {
            return Err(Refused::Relation { feature: "eye", relation: "inner corner nearer the middle than the outer", left: inner, right: outer });
        }
        if inner <= 0.0 {
            return Err(Refused::Relation { feature: "eye", relation: "inner corner on its own side: spacing/2 - opening/2 cos(tilt) > 0", left: inner, right: 0.0 });
        }
        Ok(())
    }

    fn numbers(&self, feature: &str) -> Vec<Number> {
        self.table().into_iter().filter(|r| r.0 == feature).map(|(_, name, value, unit, source, _, _)| Number::new(name, value, unit, source)).collect()
    }
}

/// The human plan with the face (FABRICA, "Features at the nodes", sections 2 and 5): the
/// person's defaults ([`Face::of`]).
pub fn plan_for(man: &Homo) -> Result<Plan, Refused> {
    plan_with(man, &Face::of(man)?)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    a.map(|x| x / n)
}

/// The menton's height (section 4): the root of `h` on `[lo, hi]`, where `h` must fall from above
/// 0 to below it, by bisection to 1e-9 m in at most [`MENTON_HALVINGS`] halvings; `length` is the
/// equation's `L`, carried by the refusal.
fn menton_root(h: impl Fn(f64) -> f64, length: f64, lo: f64, hi: f64) -> Result<f64, Refused> {
    let refused = |halvings| Refused::Menton { length, lo, hi, h_lo: h(lo), h_hi: h(hi), halvings };
    if !(h(lo) > 0.0 && h(hi) < 0.0) {
        return Err(refused(0));
    }
    let (mut a, mut b) = (lo, hi);
    for halvings in 0..=MENTON_HALVINGS {
        if b - a <= 1.0e-9 {
            return Ok(0.5 * (a + b));
        }
        if halvings == MENTON_HALVINGS {
            break;
        }
        let mid = 0.5 * (a + b);
        if h(mid) > 0.0 { a = mid } else { b = mid }
    }
    Err(refused(MENTON_HALVINGS))
}

/// The human plan with `face`'s numbers on `man`, after [`Face::check`]: the face's landmarks
/// (section 4's derivation) and its features, their numbers, and the order of heights menton <
/// chin station < gonion < stomion < subnasale < zygion < sellion < glabella < vertex.
pub fn plan_with(man: &Homo, face: &Face) -> Result<Plan, Refused> {
    face.check()?;
    let sex = man.body().sex();
    let filed = |m: (f64, f64)| by_sex(sex, m) / 1000.0;
    let head = man.bones.iter().find(|b| b.name == "head").ok_or(Refused::NoHead)?;
    // The head bone's frame as the skeleton makes it (its ends in f32, no side: the fallback).
    let (o, tail) = (head.head.map(|v| f64::from(v as f32)), head.tail.map(|v| f64::from(v as f32)));
    let along = sub(tail, o);
    let length = dot(along, along).sqrt();
    let e = unit(along);
    let fallback = if e[0].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let s = unit(sub(fallback, e.map(|x| x * dot(fallback, e))));
    let w = [e[1] * s[2] - e[2] * s[1], e[2] * s[0] - e[0] * s[2], e[0] * s[1] - e[1] * s[0]];

    // Section 4's heights and depths above and in front of T, metres.
    let (head_length, head_breadth) = (dim(man, "head_length")?, dim(man, "head_breadth")?);
    // The anchor (section 11, L1 to L3): the sellion and the glabella at Kennedy's proportions
    // under the vertex; the glabella leaves the head-length station (the head's form is untouched).
    let (_, y_s, y_g) = anchor(man)?;
    let y_sn = y_s - face.nose_length;
    let y_sto = y_sn - face.mouth_upper;
    let w_t = filed(NORMS_BASE_WIDTH) / 2.0 * head_breadth / filed(NORMS_CRANIAL_WIDTH);
    let depth = |d: (f64, f64)| filed(d) * head_length / filed(NORMS_CRANIAL_LENGTH);
    let fp = |d: f64, y: f64| (d * d - w_t * w_t - y * y).max(0.0).sqrt();
    let (f_s, f_sn) = (fp(depth(NORMS_DEPTH_N), y_s), fp(depth(NORMS_DEPTH_SN), y_sn));
    let d_m = depth(NORMS_DEPTH_GN);
    let l = dim(man, "menton_sellion_length")?;
    let h = |y: f64| (y_s - y) * (y_s - y) + (f_s - fp(d_m, y)) * (f_s - fp(d_m, y)) - l * l;
    let y_m = menton_root(h, l, y_s - l, y_s - 0.9 * l)?;
    let f_m = fp(d_m, y_m);
    let y_1 = y_m + R_CHIN;
    let (bizyg, f_c) = (dim(man, "bizygomatic_breadth")?, F_C * f_m);
    // The lips in depth (FABRICA section 11, M1 to M3): each lip's middle Celebi's distance in
    // front of the line from the subnasale to the pogonion, at its own height (the vermilion's
    // border: the stomion plus and minus the filed red heights); the sublabiale his sulcus's depth
    // behind the line from the placed lower lip to the pogonion, at its own height; the stomion
    // the mouth's `cleft_depth` behind the rearmost of the two lips' middles.
    let (y_pg, f_pg) = (y_m + R_CHIN, f_m + R_CHIN);
    let (y_ls, y_li, y_sl) = (y_sto + face.mouth_red_upper, y_sto - face.mouth_red_lower, y_sto - face.mouth_lower);
    // Each line's upper end above its lower. A stomion at or under the pogonion (the chin station)
    // is refused by the plan's order, by name, as before (the subnasale is above the stomion by the
    // mouth's `upper`, at least 8 mm); a lower lip's middle under the pogonion with the stomion above
    // it is refused here.
    if y_sto > y_pg && y_li <= y_pg {
        return Err(Refused::Relation { feature: "mouth", relation: "lower lip's middle above the pogonion", left: y_li, right: y_pg });
    }
    let f_ls = off_line((y_sn, f_sn), (y_pg, f_pg), y_ls, face.mouth_upper_protrusion);
    let f_li = off_line((y_sn, f_sn), (y_pg, f_pg), y_li, face.mouth_lower_protrusion);
    let f_sl = off_line((y_li, f_li), (y_pg, f_pg), y_sl, -face.mouth_sulcus_depth);
    let f_sto = f_ls.min(f_li) - face.mouth_cleft_depth;
    let (x_p, y_p, f_p) = (face.eye_spacing / 2.0, y_s - face.eye_drop, f_s - face.eye_set);
    let (sin_e, cos_e) = dmath::sin_cos_f64(face.eye_tilt.to_radians());
    let (sin_a, cos_a) = dmath::sin_cos_f64(face.ear_tilt.to_radians());
    let half_open = face.eye_opening / 2.0;
    // P11 (build item (c)): the ear's centre a share of its length above the tragion
    // ([`ear_centre_rise`]); every one of its five nodes hangs from it.
    let before = faults().before_c;
    let ear_rise = if before { EAR_RISE_BEFORE } else { ear_centre_rise() };
    let ear_c = [w_t, ear_rise * face.ear_length, -EAR_CENTRE_BACK * face.ear_breadth];
    let ear_up = [0.0, face.ear_length / 2.0 * cos_a, -face.ear_length / 2.0 * sin_a];
    // The rim's outermost point: the crest of the back rim, on the ear as it lies back about its
    // front edge, the measured protrusion out from the skull (the lead's ruling of 2026-12-17).
    let ear_rim = {
        let (back, crest) = (face.ear_breadth * cos_a, EAR_CREST * face.ear_thickness);
        let (st, ct) = dmath::sin_cos_f64(ear_lie(back, crest, face.ear_protrusion));
        // The back rim lies level with the ear's centre, so up the ear's tilted axis by `up`.
        let (along, up) = (back * ct - crest * st, face.ear_breadth * sin_a);
        [w_t + back * st + crest * ct, ear_c[1] - along * sin_a + up * cos_a, -along * cos_a - up * sin_a]
    };

    // A point (x, y, f) above T in the body's frame, the head's scale about T.
    let at = |p: [f64; 3]| [0, 1, 2].map(|k| o[k] + face.scale * p[k]);
    let local = |d: [f64; 3]| [dot(d, e), dot(d, s), dot(d, w)];
    let point = |name: &str, kind: Kind, p: [f64; 3], parent: [f64; 3], dir: [f64; 3]| {
        let d = local(sub(at(p), at(parent)));
        Point { name: name.to_owned(), kind, t: d[0] / length, offset: [d[1], d[2]], direction: local(unit(dir)), numbers: Vec::new() }
    };
    let (fwd, side, down, up) = ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 1.0, 0.0]);
    let (left, back) = ([-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    let (pl, ex) = (Kind::Place, Kind::Extreme);

    let sellion = [0.0, y_s, f_s];
    let subnasale = [0.0, y_sn, f_sn];
    let menton = [0.0, y_m, f_m];
    // P1 (item (f), 7): the glabella's depth Young's 2/204 of the head's length in front of the
    // sellion's, carried as `skull_forward` (in front of half the head's length), derived.
    let skull_forward = f_s + glabella_forward() * head_length - head_length / 2.0;
    let glabella = [0.0, y_g, head_length / 2.0 + skull_forward];
    let (zygion, tragion) = ([bizyg / 2.0, 0.0, f_c], [w_t, 0.0, 0.0]);
    let mirror = |p: [f64; 3]| [-p[0], p[1], p[2]];
    let origin = [0.0; 3];
    let pupil = [x_p, y_p, f_p];
    let stomion = [0.0, y_sto, f_sto];
    // The brow's depth from the sellion's ([`BROW_BEHIND_SELLION`]), not the pupil's: the eye's
    // `set` moves the eye, never the brow. Its height the glabella's less `drop` (FABRICA section
    // 11, "The brow's own rule", BR4), no longer the pupil's plus a fixed length.
    let peak = [x_p, y_g - face.brow_drop, f_s - BROW_BEHIND_SELLION + face.brow_ridge];
    let x_go = face.jaw_breadth / 2.0;
    // P6 and P12 (build item (c)): the tip's rise a share of the nose's length ([`tip_rise`]), the
    // gonion's depth a share of `f_M` by sex ([`gonion_depth_ratio`]).
    let tip = if before { TIP_RISE_BEFORE } else { tip_rise() };
    let go_ratio = if before { F_GONION_BEFORE / f_m } else { gonion_depth_ratio(sex) };
    let f_go = go_ratio * f_m;
    let gonion = [x_go, (1.0 - GONION_RISE) * y_1 + GONION_RISE * y_sto, f_go];
    let b_chin = face.chin_breadth / 2.0;
    let pogonion = [0.0, y_pg, f_pg];
    let corner = [face.mouth_breadth / 2.0, y_sto, f_sto - CORNER_BACK];
    let ala_x = if faults().twin_sign { face.nose_breadth / 2.0 } else { -face.nose_breadth / 2.0 };

    let feature = |name: &str, parent: &str, points: Vec<Point>, numbers: Vec<Number>, twinned: bool| Feature { name: name.to_owned(), parent: parent.to_owned(), target: Target::Own, points, numbers, numbers_only: true, twinned };
    let with = |p: Point, numbers: Vec<Number>| Point { numbers, ..p };
    let (m, r) = (Unit::M, Unit::Ratio);
    // The source ranges (FABRICA section 11, "Ranges"; build item (a)), in each number's unit or
    // its sum's, rounding applied. Attached only where today's default lies inside the text's
    // range on every body the corpus accepts (P5's, P6's, P11's and P12's since item (c)
    // re-sourced their defaults).
    let range = |kind: RangeKind, (least, most): (f64, f64), source: &str, sample: Sample, sum: Option<Sum>| SourceRange::Range(Ranged { kind, least, most, source: source.to_owned(), sample, sum });
    let spread = || RangeKind::Spread { points: 3 };
    let unresolved = |item: &str| SourceRange::Unresolved { item: item.to_owned() };
    let sex_row = usize::from(sex == Sex::Female);
    // P5 (and F4, "the sum's"), attached with build item (c): the default sum is [`corner_ratio`]
    // of the head's length, and the range a share of it ("Item (c)'s text", (1)).
    let p5 = corner_range(face, head_length);
    // P6, attached with build item (c): a share of the nose's length ([`tip_rise_spread`]), Young's
    // three sizes (the woman: the man's ratio on her nose's length, labelled).
    let p6 = range(spread(), tip_rise_spread(), B10_YOUNG, young_sample(), None);
    // P11, attached with build item (c): a share of the ear's length ([`ear_centre_rise_spread`]),
    // Young's three sizes (the woman: the man's ratio on her ear's length, labelled).
    let p11 = range(spread(), ear_centre_rise_spread(), B10_YOUNG, young_sample(), None);
    // P12, attached with build item (c): the gonion's depth, a share of `f_M`
    // ([`gonion_depth_spread`]), as its default now is ([`gonion_depth_ratio`]).
    let p12 = range(spread(), gonion_depth_spread(), B10_TABLE_A, robbins_table_a_sample(), None);
    // P1, attached with item (f) on the anchor ((L-a)): on the reading "the glabella's depth less
    // the sellion's", Young's three sizes as a share of the head's length
    // ([`glabella_forward_spread`]; the woman: the man's ratio on her head's length, labelled).
    let p1 = {
        let (a, b) = glabella_forward_spread();
        let sum = Sum { name: "glabella_less_sellion".into(), terms: vec!["skull_forward".into(), "half_head_length".into(), "sellion_depth".into()], value: glabella[2] - f_s, unit: m };
        range(spread(), (a * head_length, b * head_length), B10_YOUNG, young_sample(), Some(sum))
    };
    #[cfg(test)]
    F_M.with(|c| c.set(f_m));
    // P13: the gonion's `rise` from the spread of `p` (y_go = y_M (1 − p); rise from y_1 to y_Sto).
    let rise_of = |p: f64| (y_m * (1.0 - p) - y_1) / (y_sto - y_1);
    // (Its ends in order: a face whose stomion is under the chin station turns them, and is
    // refused by the plan's order, not here.)
    let p13 = { let (a, b) = gonion_share_spread(); let (a, b) = (rise_of(a), rise_of(b)); range(spread(), (a.min(b), a.max(b)), B10_TABLE_A, robbins_table_a_sample(), None) };
    // F5 and F6: one South Indian sample by sex (a human range).
    let sample = || RangeKind::Human { sample: VASANTHAKUMAR_SAMPLE[sex_row].to_owned() };
    let fault = faults();
    let f5_row = if fault.f5_mens_row { 0 } else { sex_row };
    let f6_half = if fault.f6_inward && sex_row == 1 { -HALF_CENTI } else { HALF_CENTI };
    let f5 = { let (h, sd, w) = VASANTHAKUMAR_FISSURE[f5_row]; let (a, b) = human_ratio(h, sd, w, HALF_CENTI); range(sample(), (a * face.eye_opening, b * face.eye_opening), B10_EYE, vasanthakumar_sample(sex_row), None) };
    let f6 = { let (t, sd) = VASANTHAKUMAR_TILT[sex_row]; range(sample(), human(t, sd, f6_half), B10_EYE, vasanthakumar_sample(sex_row), None) };
    let attach = |numbers: &mut Vec<Number>, name: &str, range: SourceRange| {
        for n in numbers.iter_mut().filter(|n| n.name == name) {
            n.range = range.clone();
        }
    };
    // Section 4's estimates and the placements the text does not give (the module's doc).
    let zygion_own = || vec![own("depth", F_C, r), own("rise", 0.0, m)];
    let tragion_own = || vec![own("depth", 0.0, m)];
    // A number made from the man's rows and given to the woman says so (section 11, "Women").
    let hers = |n: Number| Number { extension: mans_rows(sex, MANS_RATIO), ..n };
    let eye_corner_own = || vec![hers(own("back", EYE_CORNER_BACK, r).with_range(p5.clone()))];
    let ala_own = || vec![own("rise", 0.0, m), own("back", ALA_BACK, r)];
    let corner_own = || vec![own("back", CORNER_BACK, m), own("rise", 0.0, m)];
    // P12's default (the person's own sex's specification: no extension) and P13's estimate.
    let table_a = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(B10_TABLE_A.to_owned())).with_sample(robbins_table_a_sample());
    let gonion_own = || vec![table_a("depth", go_ratio, r).with_range(p12.clone()), own("rise", GONION_RISE, r).with_range(p13.clone())];
    // P6's default, Young's (the man's ratio on the woman's nose: her extension).
    let young = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(B10_YOUNG.to_owned())).with_sample(young_sample());
    let tip_own = || vec![hers(young("rise", tip, r).with_range(p6.clone()))];
    // P11's default, Young's likewise (the man's ratio on the woman's ear), on every ear node; the
    // centre's depth, the engine's own, on those it places (not the front's, at the tragion's).
    let ear_rise_own = || hers(young("centre_rise", ear_rise, r).with_range(p11.clone()));
    let ear_own = || vec![own("centre_back", EAR_CENTRE_BACK, r), ear_rise_own()];
    let brow_own = || vec![own("end_drop", 0.0, m), own("end_back", 0.0, m), own("behind_sellion", BROW_BEHIND_SELLION, m)];
    // The brow's outer end (BR4): its depth is `rim_back` behind the sellion's, a number of its
    // feature, so it carries only `end_drop`; the peak and the orbit's margin their depth's
    // `behind_sellion`.
    let brow_outer_own = || vec![own("end_drop", 0.0, m)];
    let behind_sellion = || vec![own("behind_sellion", BROW_BEHIND_SELLION, m)];
    // `orbit_height` (Scarlat's OBH, BR3) and `rim_back` (Young 1993's rim line), each with its
    // human range by rule (1) (BR5), attached: the person's default (the sample's mean) lies
    // inside on every body. `orbit_height`'s range is the rule's whole and is not cut on any body:
    // R4 (the brow's order, below: `head.brow_l.orbit` under `head.brow_l.peak`) bounds its top on
    // each body by name. Scarlat prints the mean to 0.1 and the SD to 0.01, so each is widened by
    // its own half digit ([`human_halves`]); Young 1993 prints both to 0.01.
    let mut brow_numbers = face.numbers("brow");
    let orbit_range = {
        let (mean, sd) = SCARLAT_OBH[sex_row];
        let (a, b) = human_halves(mean, sd, HALF_TENTH, HALF_CENTI);
        range(RangeKind::Human { sample: SCARLAT_SAMPLE[sex_row].to_owned() }, (a / 1000.0, b / 1000.0), B11_ORBIT, scarlat_sample(sex_row), None)
    };
    let rim_range = {
        let (mean, sd) = YOUNG_1993_RIM[sex_row];
        let (a, b) = human(mean, sd, HALF_CENTI);
        range(RangeKind::Human { sample: YOUNG_1993_SAMPLE[sex_row].to_owned() }, (a / 1000.0, b / 1000.0), B11_RIM, young_1993_sample(sex_row), None)
    };
    attach(&mut brow_numbers, "orbit_height", orbit_range);
    attach(&mut brow_numbers, "rim_back", rim_range);
    for n in &mut brow_numbers {
        match n.name.as_str() {
            "orbit_height" => n.sample = Some(scarlat_sample(sex_row)),
            "rim_back" => n.sample = Some(young_1993_sample(sex_row)),
            _ => {}
        }
    }
    let chin_own = || vec![own("end_radius", R_CHIN, m)];
    // A scaled filed number's file value and scale (section 3's rule), beside the number.
    let (zyg_scale, face_scale) = (bizyg / filed(NIOSH_BIZYGOMATIC), l / filed(NORMS_FACE_HEIGHT));
    let scaled = |name: &str, mean: (f64, f64), id: &str, scale: f64, by: &str| {
        [Number::new(format!("{name}_filed"), filed(mean), m, Source::Filed(id.to_owned())), Number::new(format!("{name}_scale"), scale, r, Source::Corpus(by.to_owned()))]
    };
    let mut nose_numbers = face.numbers("nose");
    nose_numbers.extend(scaled("breadth", NIOSH_NOSE_BREADTH, B1_T2, zyg_scale, "bizygomatic_breadth"));
    let mut mouth_numbers = face.numbers("mouth");
    mouth_numbers.extend(scaled("breadth", NIOSH_LIP_LENGTH, B1_T2, zyg_scale, "bizygomatic_breadth"));
    mouth_numbers.extend(scaled("upper", NORMS_UPPER_LIP, B1_T3, face_scale, "menton_sellion_length"));
    mouth_numbers.extend(scaled("lower", NORMS_LOWER_LIP, B1_T3, face_scale, "menton_sellion_length"));
    // M1 and M2 (FABRICA section 11, "The lips in depth"): Celebi's sample, and his human range on
    // each by the one rounding rule (mean ± 3 SD, each printed value widened by half its last
    // digit), in metres. Each default is his mean, the same on every body, so inside it.
    let celebi_human = |(mean, sd): (f64, f64)| {
        let (a, b) = human(mean, sd, HALF_TENTH);
        range(RangeKind::Human { sample: CELEBI_SAMPLE[sex_row].to_owned() }, (a / 1000.0, b / 1000.0), B10_CELEBI, celebi_sample(sex_row), None)
    };
    for (name, row) in [("upper_protrusion", CELEBI_UPPER_LIP), ("lower_protrusion", CELEBI_LOWER_LIP), ("sulcus_depth", CELEBI_SULCUS)] {
        for n in mouth_numbers.iter_mut().filter(|n| n.name == name) {
            n.sample = Some(celebi_sample(sex_row));
            n.range = celebi_human(row[sex_row]);
        }
    }
    let mut jaw_numbers = face.numbers("jaw");
    jaw_numbers.extend(scaled("breadth", NIOSH_BIGONIAL, B1_T2, zyg_scale, "bizygomatic_breadth"));
    // P6's file values beside it (build item (c)): Young's mid size as printed, below the top of
    // the head (the man's rows: beside the woman's number, not scaled, labelled).
    let [y_sellion, y_pronasale, y_subnasale] = YOUNG_NOSE[YOUNG_MID];
    let mans_row = |n: Number| Number { extension: mans_rows(sex, MANS_ROW), ..n };
    nose_numbers.extend([("sellion_filed", y_sellion), ("pronasale_filed", y_pronasale), ("subnasale_filed", y_subnasale)].map(|(name, mm)| mans_row(young(name, mm / 1000.0, m))));
    // P11's and F9's (build item (c)): Young's mid ear as printed (#43, #44: the man's rows,
    // labelled on the woman), and F9's sample with Acharya's two sides as printed beside it.
    let mut ear_numbers = face.numbers("ear");
    let [y_ear, y_above] = YOUNG_EAR[YOUNG_MID];
    ear_numbers.extend([("length_filed", y_ear), ("above_tragion_filed", y_above)].map(|(name, mm)| mans_row(young(name, mm / 1000.0, m))));
    for n in ear_numbers.iter_mut().filter(|n| n.name == "tilt") {
        n.sample = Some(acharya_sample());
    }
    let acharya = |name: &str, value: f64| Number::new(name, value, Unit::Deg, Source::Filed(B10_ACHARYA.to_owned())).with_sample(acharya_sample());
    ear_numbers.extend([acharya("tilt_right_filed", ACHARYA_INCLINATION[0]), acharya("tilt_left_filed", ACHARYA_INCLINATION[1])]);
    // P12's file values beside it: the person's specification's gonion and gnathion in front of
    // the tragion, tabulated (pitched) and levelled, and the pitch.
    let (row, levelled) = (robbins_row(sex), robbins_levelled()[robbins_row(sex)]);
    let t = ROBBINS_TABLE_A[row];
    jaw_numbers.extend([
        table_a("gonion_depth_filed", (t[2] - t[0]) / 1000.0, m),
        table_a("gnathion_depth_filed", (t[4] - t[0]) / 1000.0, m),
        table_a("gonion_depth_levelled_filed", levelled[0] / 1000.0, m),
        table_a("gnathion_depth_levelled_filed", levelled[1] / 1000.0, m),
        table_a("pitch_filed", robbins_pitch(row), Unit::Deg),
    ]);
    let mut chin_numbers = face.numbers("chin");
    // P18 as a reading (FABRICA section 11, C2; the lead's decisions after the grid's count and of
    // 2026-12-10: one of build item (d)'s comparisons): the pogonion in front of the glabella's
    // vertical (on the asked points, the face's scale applied), reported with Celebi's printed mean,
    // his range by the rule ([`pogonion_range`]) and how many of his SDs the reading lies from his
    // mean ([`pogonion_sds`]) beside it, in his frame, and not attached: it refuses no body; its own
    // range stays unresolved, naming item (g). B12 puts his frame within 0.28; 1.06 degrees of ours
    // on average: 0.63; 2.19 mm at the pogonion, said here and not applied.
    let p18 = face.scale * (pogonion[2] - glabella[2]);
    let (p18_least, p18_most) = pogonion_range(sex_row);
    let celebi = |name: &str, mm: f64| Number::new(name, mm / 1000.0, m, Source::Filed(B10_CELEBI.to_owned())).with_sample(celebi_sample(sex_row));
    chin_numbers.extend([
        own("forward_of_glabella", p18, m).with_range(unresolved(ITEM_CHIN)),
        own("forward_of_glabella_sds", pogonion_sds(sex_row, p18 * 1000.0), r),
        celebi("forward_of_glabella_filed", CELEBI_POGONION[sex_row].0),
        celebi("forward_of_glabella_least", p18_least),
        celebi("forward_of_glabella_most", p18_most),
    ]);
    let mut eye_numbers = face.numbers("eye");
    attach(&mut eye_numbers, "set", p5.clone());
    for n in eye_numbers.iter_mut().filter(|n| n.name == "set") {
        n.extension = mans_rows(sex, MANS_RATIO);
    }
    attach(&mut eye_numbers, "height", f5);
    attach(&mut eye_numbers, "tilt", f6);
    // F5 and F6 (build item (c)): their sample, and the file's values beside them (mm and
    // degrees as Vasanthakumar prints them, in the numbers' units).
    for n in eye_numbers.iter_mut().filter(|n| n.name == "height" || n.name == "tilt") {
        n.sample = Some(vasanthakumar_sample(sex_row));
    }
    let (v_height, _, v_width) = VASANTHAKUMAR_FISSURE[sex_row];
    let b10 = |name: &str, value: f64, unit: Unit| Number::new(name, value, unit, Source::Filed(B10_EYE.to_owned())).with_sample(vasanthakumar_sample(sex_row));
    eye_numbers.extend([b10("height_filed", v_height / 1000.0, m), b10("fissure_width_filed", v_width / 1000.0, m), b10("tilt_filed", VASANTHAKUMAR_TILT[sex_row].0, Unit::Deg)]);
    // Gao 2025 (non-commercial) on F5 and F6, compared against only (section 11's table).
    let (gao_height, gao_tilt) = gao_compared(sex_row);
    for n in &mut eye_numbers {
        match n.name.as_str() {
            "height" => n.compared.push(gao_height.clone()),
            "tilt" => n.compared.extend(gao_tilt.iter().cloned()),
            _ => {}
        }
    }
    // Kennedy's four means (the anchor's sample), filed beside the face's numbers (the man's rows:
    // beside the woman's, not scaled, labelled).
    let mut face_numbers = face.numbers("face");
    let kennedy = |name: &str, mm: f64, id: &str| mans_row(Number::new(name, mm / 1000.0, m, Source::Filed(id.to_owned())).with_sample(kennedy_sample()));
    let [k_corner, k_sellion, k_glabella, k_menton] = KENNEDY_TO_TOP;
    face_numbers.extend([
        kennedy("ectocanthus_to_top_filed", k_corner, B11_EYE),
        kennedy("sellion_to_top_filed", k_sellion, B11_EYE),
        kennedy("glabella_to_top_filed", k_glabella, B11_GLABELLA),
        kennedy("menton_to_top_filed", k_menton, B11_MENTON),
    ]);
    let features = vec![
        feature("face", "head.face", vec![
            with(point("glabella", pl, glabella, origin, fwd), vec![hers(own("skull_forward", skull_forward, m).with_range(p1))]),
            point("sellion", pl, sellion, origin, fwd),
            point("subnasale", pl, subnasale, origin, fwd),
            point("menton", pl, menton, origin, down),
            with(point("zygion_l", pl, zygion, origin, side), zygion_own()),
            with(point("zygion_r", pl, mirror(zygion), origin, left), zygion_own()),
            with(point("tragion_l", pl, tragion, origin, side), tragion_own()),
            with(point("tragion_r", pl, mirror(tragion), origin, left), tragion_own()),
        ], face_numbers, false),
        feature("eye_l", "head.face.sellion", vec![
            point("pupil", ex, pupil, sellion, fwd),
            with(point("inner", ex, [x_p - half_open * cos_e, y_p - half_open * sin_e, f_p - (EYE_CORNER_BACK - EYE_INNER_FORWARD) * face.eye_radius], sellion, left), eye_corner_own()),
            with(point("outer", ex, [x_p + half_open * cos_e, y_p + half_open * sin_e, f_p - EYE_CORNER_BACK * face.eye_radius], sellion, side), eye_corner_own()),
            point("upper", pl, [x_p, y_p + (0.5 - FISSURE_DROP) * face.eye_height, f_p], sellion, fwd),
            point("lower", pl, [x_p, y_p - (0.5 + FISSURE_DROP) * face.eye_height, f_p], sellion, fwd),
        ], eye_numbers, true),
        feature("nose", "head.face.sellion", vec![
            point("root", pl, sellion, sellion, fwd),
            with(point("tip", pl, [0.0, y_sn + tip * face.nose_length, f_sn + face.nose_projection], sellion, fwd), tip_own()),
            point("base", pl, subnasale, sellion, fwd),
            with(point("ala_l", ex, [face.nose_breadth / 2.0, y_sn, f_sn - ALA_BACK * face.nose_projection], sellion, side), ala_own()),
            with(point("ala_r", ex, [ala_x, y_sn, f_sn - ALA_BACK * face.nose_projection], sellion, left), ala_own()),
        ], nose_numbers, false),
        feature("mouth", "head.face.subnasale", vec![
            point("stomion", pl, stomion, subnasale, fwd),
            with(point("corner_l", ex, corner, subnasale, side), corner_own()),
            with(point("corner_r", ex, mirror(corner), subnasale, left), corner_own()),
            point("upper_mid", pl, [0.0, y_ls, f_ls], subnasale, fwd),
            point("lower_mid", pl, [0.0, y_li, f_li], subnasale, fwd),
            point("sublabiale", pl, [0.0, y_sl, f_sl], subnasale, fwd),
        ], mouth_numbers, false),
        feature("ear_l", "head.face.tragion_l", vec![
            with(point("top", ex, [ear_c[0], ear_c[1] + ear_up[1], ear_c[2] + ear_up[2]], tragion, up), ear_own()),
            with(point("bottom", ex, [ear_c[0], ear_c[1] - ear_up[1], ear_c[2] - ear_up[2]], tragion, down), ear_own()),
            with(point("front", ex, [ear_c[0], ear_c[1], 0.0], tragion, fwd), vec![ear_rise_own()]),
            with(point("back", ex, [ear_c[0], ear_c[1], -face.ear_breadth], tragion, back), ear_own()),
            with(point("rim", ex, ear_rim, tragion, side), ear_own()),
        ], ear_numbers, true),
        feature("jaw", "head.face.menton", vec![
            with(point("gonion_l", ex, gonion, menton, [1.0, -1.0, 0.0]), gonion_own()),
            with(point("gonion_r", ex, mirror(gonion), menton, [-1.0, -1.0, 0.0]), gonion_own()),
        ], jaw_numbers, false),
        feature("brow_l", "head.face.glabella", vec![
            with(point("inner", ex, [x_p - face.brow_length / 2.0, peak[1], peak[2]], glabella, left), brow_own()),
            with(point("peak", ex, peak, glabella, fwd), behind_sellion()),
            with(point("outer", ex, [x_p + face.brow_length / 2.0, peak[1], f_s - face.brow_rim_back], glabella, side), brow_outer_own()),
            // The skin over the orbit's upper margin above the pupil (BR3, BR4): `orbit_height`
            // above T, at the peak's depth (the engine's own).
            with(point("orbit", pl, [x_p, face.brow_orbit_height, peak[2]], glabella, fwd), behind_sellion()),
        ], brow_numbers, true),
        feature("cheek_l", "head.face.zygion_l", vec![
            with(point("apex", ex, [x_p + CHEEK_OUT * face.eye_opening, y_p - face.cheek_drop, f_s - CHEEK_BACK + face.cheek_prominence], zygion, fwd), vec![own("out", CHEEK_OUT, r), own("back", CHEEK_BACK, m)]),
        ], face.numbers("cheek"), true),
        feature("chin", "head.face.menton", vec![
            with(point("pogonion", ex, pogonion, menton, fwd), chin_own()),
            with(point("side_l", ex, [b_chin, y_1, f_m], menton, side), chin_own()),
            with(point("side_r", ex, [-b_chin, y_1, f_m], menton, left), chin_own()),
        ], chin_numbers, false),
    ];
    let order = ["head.face.menton", "head.chin.side_l", "head.jaw.gonion_l", "head.mouth.stomion", "head.face.subnasale", "head.face.zygion_l", "head.face.sellion", "head.face.glabella", "head.tail"];
    let base = super::plan();
    // The person's rows: a sample of the other sex's is taken only with its extension.
    let rows = Some(if sex == Sex::Male { Sexes::Men } else { Sexes::Women });
    // The brow's order (BR5, order 1), after the face's: R1, the orbit's margin above the eye's
    // upper lid, and R4, the brow's peak above the margin, checked pair by pair.
    let brow_order = ["head.eye_l.upper", "head.brow_l.orbit", "head.brow_l.peak"];
    let orders = vec![Order { axis: up, names: order.map(str::to_owned).to_vec() }, Order { axis: up, names: brow_order.map(str::to_owned).to_vec() }];
    let plan = Plan { features, orders, rows, ..base };
    // A default outside its source range refuses the plan by name; any other face's is reported
    // on its number (section 11, "Ranges").
    if *face == Face::of(man)? {
        if let Some(o) = outside_sources(&plan).into_iter().next() {
            let feature = o.point.map_or(o.feature.clone(), |p| format!("{}.{p}", o.feature));
            return Err(Refused::Source { feature, number: o.number, value: o.read, least: o.range.least, most: o.range.most, kind: o.range.kind, source: o.range.source });
        }
    }
    Ok(plan)
}

/// A number outside its source range, as reported (FABRICA section 11, "Ranges").
#[derive(Clone, Debug, PartialEq)]
pub struct Outside {
    /// The feature, and the point (`None`: the feature's own numbers).
    pub feature: String,
    pub point: Option<String>,
    pub number: String,
    /// What the range is read against: the number's value, or its sum's; and its unit.
    pub read: f64,
    pub unit: Unit,
    pub range: Ranged,
}

/// Every number of a plan's features and chains outside its source range, in the plan's order
/// (a feature's own numbers first, then each point's; then each chain's own, then each joint's,
/// the point named `digit.joint`). Read on any face: the person's defaults are refused for one
/// ([`plan_with`]); any other face's are reported here and on the number.
pub fn outside_sources(plan: &Plan) -> Vec<Outside> {
    let mut out = Vec::new();
    let mut walk = |name: &str, numbers: Vec<(Option<String>, &Number)>| {
        for (point, n) in numbers {
            if let Some((read, range)) = n.outside() {
                let unit = range.sum.as_ref().map_or(n.unit, |s| s.unit);
                out.push(Outside { feature: name.to_owned(), point, number: n.name.clone(), read, unit, range: range.clone() });
            }
        }
    };
    for f in &plan.features {
        let points = f.points.iter().flat_map(|p| p.numbers.iter().map(move |n| (Some(p.name.clone()), n)));
        walk(&f.name, f.numbers.iter().map(|n| (None, n)).chain(points).collect());
    }
    for c in &plan.chains {
        let joints = c.digits.iter().flat_map(|d| d.joints.iter().flat_map(move |j| j.numbers.iter().map(move |n| (Some(format!("{}.{}", d.name, j.name)), n))));
        walk(&c.name, c.numbers.iter().map(|n| (None, n)).chain(joints).collect());
    }
    out
}

#[cfg(test)]
pub(crate) mod tests;
