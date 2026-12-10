//! Build items 2 and 2c-1's tests (FABRICA.md, "The skin bound to the bones, derived", section 5):
//! the map; the median man's and woman's widths read beside the probe's and pinned as measured,
//! with each direction's C2 margin, `δ` and the field readings counted; the joints not read named
//! with reason and estimate; the forty bodies pinned; the influence count of section 2 (6) on the
//! median two and the forty, pinned; J1's exact set against the code's own test; J1's rule, its
//! order and J4's fallback on hand-made lines; the seeded faults the items name. Item 2c-2's: J2's
//! labels (the bones of `S` and their order; `L` cut at another's surface, tests (v) to (viii) and
//! (xi)) and the joint's four counts.
//!
//! Pins are the measured values in micrometres (widths) and millionths (`τ`, denominators): the
//! reading is a deterministic function of the body (fixed samples, `f64`, the field's `f32`
//! from `dmath`). A pin that moves fails until it is moved on purpose; a read width more than
//! 0.5 mm from the probe's fails, to be reported to the lead (FABRICA section 5, item 2), never
//! tuned. No test prints (`print_guard`): a figure a test wants seen is in its assertion's
//! message.

use super::*;
use crate::homo::{resolution_for, Surface, SHAPING};
use specula_corpus::{Body, Sex};

fn median(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

fn um(m: f64) -> i64 {
    dmath::round_f64(m * 1e6) as i64
}

fn millionths(x: f64) -> i64 {
    dmath::round_f64(x * 1e6) as i64
}

/// The joints in the order the pins list them.
const READ: [&str; 6] = ["knee_l", "knee_r", "elbow_l", "elbow_r", "wrist_l", "wrist_r"];
const ESTIMATED: [&str; 10] = ["hip_l", "hip_r", "shoulder_l", "shoulder_r", "lumbar", "thorax", "neck root", "neck to head", "ankle_l", "ankle_r"];

/// The probe's readings (FABRICA section 2's table, `skin_probe.rs`; the chord margin not
/// included): knee, elbow, wrist, millimetres, man then woman.
const PROBE: [[f64; 3]; 2] = [[29.7, 22.0, 7.7], [30.3, 18.6, 6.8]];

fn style() -> crate::Style {
    crate::Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "skin": { "color": "#c8a08a", "roughness": 0.7 } } }"##).unwrap()
}

/// The person's mesh as a build makes it (finest level, its vertices welded by place: a weight is
/// a function of the place), in the person's own frame.
fn vertices(man: &Homo) -> Vec<[f32; 3]> {
    let shape = man.recipe(resolution_for(man.body()));
    let text = format!(r#"{{ "name": "homo", "lods": [], "parts": [ {{ "name": "flesh", "material": "skin", "shape": {shape} }} ] }}"#);
    let s = style();
    let lib = std::collections::BTreeMap::new();
    let model = crate::build(&text, &crate::BuildParams { library: Some(&lib), ..crate::BuildParams::new(&s) }).unwrap();
    Surface::new(&model.lods[0].positions, &model.lods[0].indices).positions
}

/// What a body's pins hold: the read joints' widths (µm, [`READ`]'s order), the estimates' (µm,
/// [`ESTIMATED`]'s), and the influence count (points, five or more, most, greatest `τ` and least
/// denominator in millionths (−1 for none), points at `0/0`).
type Row = ([i64; 6], [i64; 10], [i64; 6]);

fn row_of(man: &Homo) -> (Widths, Row) {
    let field = man.field().unwrap();
    let w = widths(man, &field).unwrap();
    let width = |n: &str| um(w.joint(n).unwrap().width);
    let inf = influences(&w, &field, &vertices(man)).unwrap();
    let row = (
        READ.map(width),
        ESTIMATED.map(width),
        [inf.points as i64, inf.five_or_more as i64, inf.most as i64, millionths(inf.greatest_tau), inf.least_denominator.map_or(-1, millionths), inf.five_way as i64],
    );
    (w, row)
}

/// Every read joint read (none of the 42 bodies is refused under J1: J4), with C2's margins
/// non-negative, its counts and its field readings within the module's bound (the undivided
/// values one a kept sample); every other named as an estimate with its reason.
fn assert_named(label: &str, w: &Widths) {
    for name in READ {
        let j = w.joint(name).unwrap();
        assert!(j.read(), "{label}: {name} not read: {:?}", j.status);
        for (k, parent, child) in j.c2_margins() {
            assert!(parent >= 0.0 && child >= 0.0, "{label}: {name} direction {k}: C2's margin {parent} / {child}");
        }
        assert!(j.counts.is_some(), "{label}: {name}: no counts");
        let kept: usize = j.directions().unwrap().iter().map(|d| d.samples).sum();
        assert_eq!(j.evals.undivided, kept as u64, "{label}: {name}: one reading of the undivided values a kept sample");
        // A kept sample costs its axis point, at least one march step and the 40 bisections.
        assert!(j.evals.whole <= 8 * 801 * 241 && j.evals.whole >= 42 * kept as u64, "{label}: {name}: {:?} for {kept} kept samples", j.evals);
        // And at least one label, at most one a bone of `S` (J2's cost).
        let s = s_of(name).len() as u64;
        assert!(j.evals.labels >= kept as u64 && j.evals.labels <= s * kept as u64, "{label}: {name}: {:?} for {kept} kept samples, |S| {s}", j.evals);
    }
    for name in ESTIMATED {
        let j = w.joint(name).unwrap();
        let Status::Estimate { why, refused, radius, from, c2 } = &j.status else { panic!("{label}: {name} read") };
        assert!(why.starts_with("not read") && !from.is_empty() && refused.is_none() && c2.is_none(), "{label}: {name}: {why} / {from}");
        assert_eq!(j.width, rho(j.def.bend_deg).unwrap() * radius, "{label}: {name}: rho(theta) r");
        assert_eq!((j.counts, j.evals), (None, Evals::default()), "{label}: {name}: not read, so nothing counted");
    }
    assert_eq!(w.joints.len(), READ.len() + ESTIMATED.len());
}

/// One median body's pins, as [`MEDIAN`] lists them.
type MedianPins = ([i64; 6], [i64; 6], [i64; 6], Row);

/// The median man's and woman's pins: the read joints' greatest of eight (before the chord
/// margin, the probe's measure), chord margins and `δ`, µm; then [`Row`].
/// Measured 2026-12-10: every read width within 0.05 mm of the probe's before the chord margin
/// (man 29.675, 22.037, 7.729; woman 30.298, 18.577, 6.795 mm), and no vertex of either mesh with
/// five or more weights before reduction (at most four; nothing reduced, no `0/0`). `δ` measured
/// 2026-12-11 (item 2c-1; the review rev-cutis/3's probe read the same, 505, 502, 500 and 518,
/// 502, 500 µm).
const MEDIAN: [MedianPins; 2] = [
    (
        [29675, 29675, 22037, 22037, 7729, 7729],
        [1632, 1632, 1344, 1344, 1300, 1300],
        [505, 505, 502, 502, 500, 500],
        ([31307, 31307, 23382, 23382, 9029, 9029], [41212, 41212, 23610, 23610, 14200, 12591, 6258, 5396, 7067, 7067], [10558, 0, 4, 0, -1, 0]),
    ),
    (
        [30298, 30298, 18577, 18577, 6795, 6795],
        [1685, 1685, 1297, 1297, 1285, 1285],
        [518, 518, 502, 502, 500, 500],
        ([31984, 31984, 19874, 19874, 8080, 8080], [40619, 40619, 20145, 20145, 13045, 11716, 5345, 4475, 6336, 6336], [9012, 0, 4, 0, -1, 0]),
    ),
];

/// [`MEDIAN`]'s index of each of the median two.
const MEDIAN_TWO: [(usize, Sex); 2] = [(0, Sex::Male), (1, Sex::Female)];

fn median_pins(sex: Sex, at: usize) {
    let man = median(sex);
    let (w, row) = row_of(&man);
    let label = sex.name();
    assert_named(label, &w);
    assert_mirrored(label, &w);
    let part = |name: &str| match &w.joint(name).unwrap().status {
        Status::Read { greatest, chord, delta, .. } => (um(*greatest), um(*chord), um(*delta)),
        Status::Estimate { .. } => (-1, -1, -1),
    };
    let greatest = READ.map(|n| part(n).0);
    let chord = READ.map(|n| part(n).1);
    let delta = READ.map(|n| part(n).2);
    for (i, joint) in ["knee", "elbow", "wrist"].iter().enumerate() {
        let read = greatest[2 * i] as f64 / 1e3;
        let probe = PROBE[at][i];
        assert!((read - probe).abs() <= 0.5, "{label} {joint}: read {read:.3} mm (greatest of eight), the probe's {probe} mm: more than 0.5 mm from the probe, report it to the lead");
    }
    let got = (greatest, chord, delta, row);
    assert_eq!(got, MEDIAN[at], "{label}: the pins moved (greatest, chord, delta, row)");
    assert_eq!(wrist_step(&w), MEDIAN_WRIST_STEP[at], "{label}: the wrists' longest step moved");
    if at == 0 {
        let knee = w.joint("knee_l").unwrap().evals;
        assert_eq!((knee.whole, knee.undivided), MAN_KNEE_EVALS, "{label}: knee_l's field readings moved");
        assert_eq!(knee.labels, MAN_KNEE_LABELS, "{label}: knee_l's labels moved (J2's cost)");
    }
}

/// The median man's `knee_l`: its field readings ([`Evals`]: whole, undivided), as the code
/// counts them (FABRICA build row 2c-1, test (xii): 476,334 whole and 6,408 undivided, measured
/// 2026-12-11 at `ed88ad24` and read the same by the review rev-cutis/4, which splits the whole
/// as the axis points, about 33 march steps and 40 bisections a sample; the code counts the sum
/// only). Review rev-cutis/4, finding 5 (seed: the march and the bisections uncounted).
const MAN_KNEE_EVALS: (u64, u64) = (476_334, 6_408);

/// The median man's `knee_l`: its labels ([`Evals::labels`], item 2c-2), at most `|S|` = 4 a kept
/// sample, stopped at the first bone of `S` whose label is not `Another` (seed: not stopped).
/// Measured 2026-12-11: 8,644 for its 6,408 kept samples, about 1.35 a sample.
const MAN_KNEE_LABELS: u64 = 8_644;

/// The median two's wrists' longest step anywhere on their lines ([`wrist_step`]), µm.
const MEDIAN_WRIST_STEP: [i64; 2] = [4228, 6963];

/// The right side's readings under the mirror (FABRICA section 2, step 1): the right's direction
/// `k` reads what the left's `4 − k` does, direction by direction (each direction's width, its
/// radius `a(0)` and its longest step anywhere, µm). This does not hold the right's labels: the
/// limbs' readings of the median two are symmetric under `k → −k` (measured 2026-12-10: their
/// sections are symmetric about the plane of `s₁`; not under `k → k + 4`: the median man's knee
/// reads 29.675 mm in direction 1 and 29.648 in direction 5, the review rev-cutis/3), so a right
/// frame with `s₂` turned reads the same numbers. The labels are held on the frame itself
/// ([`the_right_sides_directions_are_the_lefts_mirrored`]).
fn assert_mirrored(label: &str, w: &Widths) {
    let at = |ds: &[Direction], k: usize| {
        let d = ds.iter().find(|d| d.k == k % DIRECTIONS).unwrap();
        (um(d.width), um(d.radius), um(d.longest_anywhere))
    };
    for pair in READ.chunks(2) {
        let (l, r) = (w.joint(pair[0]).unwrap().directions().unwrap(), w.joint(pair[1]).unwrap().directions().unwrap());
        for k in 0..DIRECTIONS {
            assert_eq!(at(r, k), at(l, 12 - k), "{label}: {} direction {k} is not the mirror of {}'s {} (width, radius, longest step)", pair[1], pair[0], (12 - k) % 8);
        }
    }
}

/// The right side's labels (FABRICA section 2, step 1): each read joint's right frame is its
/// left's mirrored (`x → −x`), the joint, the line and the directions, with the right's direction
/// `k` the left's `4 − k` (`s₁ = d × z` turns over under a mirror, `s₂ = s₁ × d` does not). Not
/// the left's `k + 4`, which a right frame with `s₂` turned would give (review rev-cutis/2's seed
/// 3): the two differ in every direction but 0 and 4, asserted. On the median man's rig; no field
/// is read.
#[test]
fn the_right_sides_directions_are_the_lefts_mirrored() {
    let man = median(Sex::Male);
    let rig = figure::bones(man.body(), &man.shaping);
    let mirror = |v: D3| [-v[0], v[1], v[2]];
    let near = |a: D3, b: D3| norm(sub(a, b)) < 1e-6;
    for pair in JOINTS[..6].chunks(2) {
        let (pl, dl, nl) = line_frame(&rig, &pair[0]);
        let (pr, dr, nr) = line_frame(&rig, &pair[1]);
        assert!(near(pr, mirror(pl)) && near(dr, mirror(dl)), "{}: the joint or the line is not the mirror", pair[1].name);
        for k in 0..DIRECTIONS {
            assert!(near(nr[k], mirror(nl[(12 - k) % 8])), "{}: direction {k} {:?} is not the left's {} mirrored", pair[1].name, nr[k], (12 - k) % 8);
            assert_eq!(near(nr[k], mirror(nl[(k + 4) % 8])), k % 4 == 0, "{}: direction {k}", pair[1].name);
        }
    }
}

#[test]
fn the_median_man_reads_his_knees_elbows_and_wrists() {
    median_pins(Sex::Male, 0);
}

#[test]
fn the_median_woman_reads_her_knees_elbows_and_wrists() {
    median_pins(Sex::Female, 1);
}

/// The map (FABRICA section 1): every part of the median two to a rig bone, none to the root;
/// the collar bones to the chest, the soles to their feet, every other bone's flesh to its own
/// name; every rig bone but the root has flesh.
#[test]
fn the_map_sends_every_part_to_its_rig_bone() {
    assert_eq!(RIG.len(), 18);
    assert_eq!(rig_bone_of("clavicle_l"), rig_index("chest"));
    assert_eq!(rig_bone_of("clavicle_r"), rig_index("chest"));
    assert_eq!(rig_bone_of("sole_l"), rig_index("foot_l"));
    assert_eq!(rig_bone_of("sole_r"), rig_index("foot_r"));
    assert_eq!(rig_bone_of("thigh_r"), rig_index("thigh_r"));
    assert_eq!(rig_bone_of("root"), None, "the root has no flesh");
    assert_eq!(rig_bone_of("tail"), None);
    for sex in Sex::BOTH {
        let man = median(sex);
        let field = man.field().unwrap();
        let map = rig_map(&field).unwrap();
        assert_eq!(map.len(), field.flesh().parts());
        let mut has = [false; 18];
        for (i, &b) in map.iter().enumerate() {
            let name = &field.names[field.flesh().part_data(i).bone];
            let want = match name.as_str() {
                n if n.starts_with("clavicle_") => "chest".to_owned(),
                n if n.starts_with("sole_") => n.replacen("sole_", "foot_", 1),
                n => n.to_owned(),
            };
            assert_eq!(RIG[b].0, want, "part {i} on {name}");
            has[b] = true;
        }
        assert_eq!(has.iter().filter(|h| !**h).count(), 1, "only the root has no flesh: {has:?}");
        assert!(!has[0]);
    }
}

/// A joint the reading was asked for and could not read falls to its estimate, named with the
/// reading's refusal: the median man's hip read as if it were a knee meets no crossing in its
/// first direction (section 2's table: "no crossing on one"), stops there, and is `ρ(θ) r` alone,
/// a possible C2 miss (J4), with no counts.
#[test]
fn a_joint_the_reading_cannot_read_is_named_with_its_refusal() {
    let man = median(Sex::Male);
    let field = man.field().unwrap();
    let map = rig_map(&field).unwrap();
    let rig = figure::bones(man.body(), &man.shaping);
    let hip = JointDef { how: How::Read, why_not: "", ..JOINTS[6] };
    let j = joint_width(&man, field.flesh(), &map, &rig, &hip).unwrap();
    let Status::Estimate { why, refused, radius, c2, .. } = &j.status else { panic!("the hip read: {:?}", j.status) };
    assert_eq!(refused, &Some(NotRead::NoCrossing { k: 0 }), "{why}");
    assert!(why.starts_with("not read: no crossing in direction 0") && why.ends_with("a possible C2 miss"), "{why}");
    assert_eq!((j.width, *c2, j.counts), (rho(90.0).unwrap() * radius, None, None), "{why}");
    assert!(j.possible_c2_miss());
    assert!(j.evals.whole > 0 && j.evals.whole <= 801 * 241, "one direction read: {:?}", j.evals);
}

/// The answer names every joint, read or estimate, with its width and, where the reading reached
/// `κ_j`, its four counts (item 2c-2), as the joint has them; each read joint's
/// eight directions with at most [`HOLDS_IN_ANSWER`] intervals of `H_k` each; bounded.
#[test]
fn the_answer_names_the_estimates() {
    let man = median(Sex::Male);
    let w = widths(&man, &man.field().unwrap()).unwrap();
    let a = w.answer();
    let text = a.to_string();
    assert!(text.len() <= ANSWER_CEILING, "{} bytes", text.len());
    let joints = a.get("joints").and_then(|j| j.as_array()).unwrap();
    assert_eq!(joints.len(), 16);
    for j in joints {
        let name = j.get("joint").and_then(|n| n.as_str()).unwrap();
        let read = j.get("read").and_then(|r| r.as_bool()).unwrap();
        assert_eq!(read, READ.contains(&name), "{name}");
        assert_eq!(j.get("delta_mm").and_then(|d| d.as_f64()).is_some(), read, "{name}: delta in a read joint's answer");
        let counts = j.get("counts");
        assert_eq!(counts.is_some(), read, "{name}: a read joint's counts are written, none for an estimate the text names: {j}");
        if let Some(c) = counts {
            let n = |f: &str| c.get(f).and_then(|v| v.as_f64());
            let want = w.joint(name).and_then(|j| j.counts).unwrap();
            let got = (n("c1_split_directions"), n("another_in_window"), n("joined_least_outside_in_window"), c.get("fallback_by_c2").and_then(|v| v.as_bool()));
            assert_eq!(got, (Some(f64::from(want.c1_split_directions)), Some(f64::from(want.another_in_window)), Some(f64::from(want.joined_least_outside_in_window)), Some(want.fallback_by_c2)), "{name}: {c}");
        }
        if read {
            let dirs = j.get("directions").and_then(|d| d.as_array()).unwrap();
            assert_eq!(dirs.len(), 8, "{name}");
            for d in dirs {
                let holds = d.get("holds_mm").and_then(|h| h.as_array()).unwrap();
                assert!(!holds.is_empty() && holds.len() <= HOLDS_IN_ANSWER, "{name}: {d}");
                assert_eq!(d.get("ends").and_then(|e| e.as_array()).map(|e| e.len()), Some(2), "{name}: {d}");
            }
        } else {
            assert!(j.get("estimate").and_then(|e| e.as_str()).is_some_and(|e| e.starts_with("rho(")), "{name}");
            assert!(j.get("why").and_then(|e| e.as_str()).is_some_and(|e| e.starts_with("not read")), "{name}");
        }
    }
    assert!(a.get("values_bound_per_m").and_then(|c| c.as_f64()).is_some_and(|c| c > 0.0));
}

/// The knee alone, read under a fault: (greatest of eight, width), µm.
fn knee_under(sex: Sex, faults: Faults) -> (i64, i64) {
    let man = median(sex);
    let field = man.field().unwrap();
    let map = rig_map(&field).unwrap();
    let rig = figure::bones(man.body(), &man.shaping);
    with_faults(faults, || {
        let j = joint_width(&man, field.flesh(), &map, &rig, &JOINTS[0]).unwrap();
        match j.status {
            Status::Read { greatest, .. } => (um(greatest), um(j.width)),
            Status::Estimate { .. } => (-1, um(j.width)),
        }
    })
}

/// Seeded fault (FABRICA section 5, item 2): the crossing taken at `∓ r tan(θ/2)`, the round
/// limb's, in place of the read polylines: the knee's width moves off its pin.
#[test]
fn seed_the_crossing_of_a_round_limb_moves_the_knee() {
    for (at, sex) in MEDIAN_TWO {
        let pinned = (MEDIAN[at].0[0], MEDIAN[at].3.0[0]);
        assert_eq!(knee_under(sex, Faults::default()), pinned, "{}: the knee unseeded", sex.name());
        let seeded = knee_under(sex, Faults { crossing_r_tan: true, ..Faults::default() });
        assert_ne!(seeded.1, pinned.1, "{}: the seed was not seen: pinned {pinned:?}, crossing at r tan(theta/2) {seeded:?}", sex.name());
    }
}

/// Seeded fault (FABRICA section 5, item 2): C2 on one side only (the child's): the knee's width
/// falls below the probe's.
#[test]
fn seed_one_side_of_c2_drops_the_knee_below_the_probe() {
    for (at, sex) in MEDIAN_TWO {
        let (greatest, _) = knee_under(sex, Faults { c2_one_side: true, ..Faults::default() });
        assert!((greatest as f64) < PROBE[at][0] * 1e3 - 50.0, "{}: knee with C2 on one side {greatest} um, probe {} mm", sex.name(), PROBE[at][0]);
        assert_ne!(greatest, MEDIAN[at].0[0]);
    }
}

/// The forty bodies' pins ([`Row`]), by body (`facies::tests::forty`'s draw).
/// Measured 2026-12-10; body 18's elbows (21.930 mm by J1, item 2c-1; 16.757 mm, the estimate,
/// before it) and its influence row measured again 2026-12-11. No body has a vertex with five or
/// more weights before reduction.
const FORTY: [Row; 40] = [
    ([26993, 26993, 16803, 16803, 7255, 7255], [32633, 32633, 16210, 16210, 10260, 10131, 4734, 3976, 5634, 5634], [6350, 0, 4, 0, -1, 0]),
    ([25782, 25782, 19385, 19385, 7914, 7914], [31328, 31328, 18590, 18590, 10450, 10674, 5390, 4637, 6130, 6130], [7106, 0, 3, 0, -1, 0]),
    ([31833, 31833, 20119, 20119, 7997, 7997], [41094, 41094, 20544, 20544, 13238, 11698, 5318, 4496, 6206, 6206], [8688, 0, 4, 0, -1, 0]),
    ([31833, 31833, 23962, 23962, 8928, 8928], [41841, 41841, 24068, 24068, 14431, 12531, 6278, 5461, 6902, 6902], [10186, 0, 4, 0, -1, 0]),
    ([31035, 31035, 18729, 18729, 8087, 8087], [37864, 37864, 18437, 18437, 12026, 11407, 5267, 4323, 6458, 6458], [9174, 0, 4, 0, -1, 0]),
    ([30356, 30356, 21856, 21856, 8995, 8995], [37969, 37969, 21690, 21690, 12984, 12318, 6044, 5115, 7201, 7201], [9550, 0, 3, 0, -1, 0]),
    ([30535, 30535, 19960, 19960, 7710, 7710], [40072, 40072, 20261, 20261, 12919, 11344, 5156, 4419, 5889, 5889], [7522, 0, 4, 0, -1, 0]),
    ([31267, 31267, 23963, 23963, 8611, 8611], [41050, 41050, 23862, 23862, 14121, 12123, 6157, 5423, 6511, 6511], [8957, 0, 4, 0, -1, 0]),
    ([28296, 28296, 18221, 18221, 7719, 7719], [37069, 37069, 18287, 18287, 11365, 10708, 5062, 4234, 6076, 6076], [8216, 0, 4, 0, -1, 0]),
    ([28778, 28778, 21783, 21783, 8618, 8618], [37356, 37356, 21800, 21800, 12277, 11680, 5905, 5097, 6781, 6781], [9582, 0, 4, 0, -1, 0]),
    ([35569, 35569, 22343, 22343, 8625, 8625], [46878, 46878, 23357, 23357, 15250, 12871, 5775, 4859, 6754, 6754], [10976, 0, 4, 0, -1, 0]),
    ([35695, 35695, 26355, 26355, 9685, 9685], [47691, 47691, 26962, 26962, 16655, 13767, 6812, 5901, 7582, 7582], [11302, 0, 4, 0, -1, 0]),
    ([28761, 28761, 18096, 18096, 7510, 7510], [35820, 35820, 17872, 17872, 11387, 10701, 4943, 4170, 5818, 5818], [7176, 0, 4, 0, -1, 0]),
    ([28235, 28235, 21678, 21678, 8340, 8340], [36387, 36387, 21278, 21278, 12363, 11500, 5804, 5039, 6418, 6418], [8168, 0, 4, 0, -1, 0]),
    ([35048, 35048, 22100, 22100, 8336, 8336], [45856, 45856, 23074, 23074, 14930, 12518, 5613, 4783, 6485, 6485], [9882, 0, 4, 0, -1, 0]),
    ([35424, 35424, 26474, 26474, 9360, 9360], [46900, 46900, 26756, 26756, 16344, 13358, 6691, 5863, 7191, 7191], [11694, 0, 4, 0, -1, 0]),
    ([34013, 34013, 20490, 20490, 8433, 8433], [42627, 42627, 20968, 20968, 13718, 12228, 5562, 4610, 6686, 6686], [10268, 0, 4, 0, -1, 0]),
    ([32915, 32915, 24158, 24158, 9419, 9419], [43028, 43028, 24377, 24377, 14897, 13145, 6458, 5517, 7489, 7489], [10308, 0, 3, 0, -1, 0]),
    ([35467, 35467, 21930, 21930, 7951, 7951], [45178, 45178, 22907, 22907, 14804, 12407, 5346, 4639, 6221, 6221], [8570, 0, 4, 0, -1, 0]),
    ([34728, 34728, 26082, 26082, 8931, 8931], [46640, 46640, 26164, 26164, 16324, 12749, 6410, 5724, 6735, 6735], [9992, 0, 4, 0, -1, 0]),
    ([32679, 32679, 20233, 20233, 8139, 8139], [41605, 41605, 20685, 20685, 13398, 11874, 5400, 4534, 6366, 6366], [9138, 0, 4, 0, -1, 0]),
    ([32134, 32134, 23998, 23998, 9095, 9095], [42237, 42237, 24171, 24171, 14587, 12736, 6338, 5479, 7098, 7098], [10746, 0, 4, 0, -1, 0]),
    ([31892, 31892, 18910, 18910, 8237, 8237], [38375, 38375, 18579, 18579, 12186, 11584, 5348, 4361, 6618, 6618], [9332, 0, 4, 0, -1, 0]),
    ([30810, 30810, 22002, 22002, 9155, 9155], [38365, 38365, 21793, 21793, 13139, 12522, 6104, 5134, 7396, 7396], [9366, 0, 3, 0, -1, 0]),
    ([31365, 31365, 20119, 20119, 7850, 7850], [40583, 40583, 20403, 20403, 13078, 11521, 5237, 4457, 6046, 6046], [8154, 0, 4, 0, -1, 0]),
    ([31497, 31497, 23999, 23999, 8770, 8770], [41445, 41445, 23965, 23965, 14276, 12327, 6218, 5442, 6707, 6707], [9497, 0, 4, 0, -1, 0]),
    ([30549, 30549, 18551, 18551, 7946, 7946], [37353, 37353, 18296, 18296, 11867, 11231, 5186, 4285, 6298, 6298], [8514, 0, 4, 0, -1, 0]),
    ([29906, 29906, 21714, 21714, 8828, 8828], [37574, 37574, 21587, 21587, 12829, 12114, 5984, 5096, 7005, 7005], [9716, 0, 3, 0, -1, 0]),
    ([37492, 37492, 21897, 21897, 8632, 8632], [49326, 49326, 23084, 23084, 16011, 12964, 5739, 4757, 6827, 6827], [11128, 0, 4, 0, -1, 0]),
    ([36470, 36470, 25449, 25449, 9786, 9786], [49518, 49518, 26307, 26307, 17664, 14065, 6747, 5790, 7727, 7727], [11166, 0, 4, 0, -1, 0]),
    ([29227, 29227, 18230, 18230, 7654, 7654], [36331, 36331, 18014, 18014, 11547, 10877, 5024, 4208, 5978, 5978], [7678, 0, 4, 0, -1, 0]),
    ([28653, 28653, 21450, 21450, 8505, 8505], [36782, 36782, 21381, 21381, 12519, 11705, 5864, 5058, 6614, 6614], [8820, 0, 4, 0, -1, 0]),
    ([34932, 34932, 22182, 22182, 8484, 8484], [46367, 46367, 23215, 23215, 15090, 12695, 5694, 4821, 6599, 6599], [10562, 0, 4, 0, -1, 0]),
    ([35550, 35550, 26225, 26225, 9521, 9521], [47295, 47295, 26859, 26859, 16500, 13562, 6752, 5882, 7386, 7386], [11522, 0, 4, 0, -1, 0]),
    ([34507, 34507, 20630, 20630, 8578, 8578], [43138, 43138, 21109, 21109, 13878, 12405, 5643, 4648, 6846, 6846], [10124, 0, 4, 0, -1, 0]),
    ([33382, 33382, 24298, 24298, 9587, 9587], [43424, 43424, 24480, 24480, 15052, 13349, 6518, 5536, 7685, 7685], [10044, 0, 4, 0, -1, 0]),
    ([34819, 34819, 22258, 22258, 8195, 8195], [45345, 45345, 22933, 22933, 14770, 12341, 5532, 4745, 6370, 6370], [9240, 0, 4, 0, -1, 0]),
    ([35165, 35165, 26348, 26348, 9197, 9197], [46504, 46504, 26653, 26653, 16189, 13154, 6631, 5844, 6995, 6995], [10905, 0, 4, 0, -1, 0]),
    ([35433, 35433, 20607, 20607, 8363, 8363], [42486, 42486, 21029, 21029, 11828, 11963, 5472, 4542, 6626, 6626], [9836, 0, 4, 0, -1, 0]),
    ([35069, 35069, 25574, 25574, 9411, 9411], [43033, 43033, 25813, 25813, 13424, 12889, 6397, 5508, 7494, 7494], [10556, 0, 4, 0, -1, 0]),
];

/// The wrists' longest step between consecutive surface points anywhere on their lines (the
/// greater of the two wrists' eight directions), µm.
fn wrist_step(w: &Widths) -> i64 {
    um([READ[4], READ[5]].iter().flat_map(|n| w.joint(n).unwrap().directions().unwrap()).map(|d| d.longest_anywhere).fold(0.0, f64::max))
}

/// The forty's wrists' longest steps ([`wrist_step`]), by body, µm, measured 2026-12-10: from
/// 0.661 mm (body 35) to 7.861 mm (body 25), at the fingertip's end, outside the reading's window;
/// a value each, with no threshold on them (FABRICA J2: no step length certifies a change of
/// surface).
const FORTY_WRIST_STEP: [i64; 40] = [
    4430, 5001, 3859, 4275, 4203, 4690, 3962, 5473, 5002, 4246, 4142, 2001, 4509, 4237, 4269, 7399, 4681, 1891, 3727, 3805, 4898, 5002, 5548, 1791, 5224, 7861, 6026, 4077, 4295, 840,
    6898, 4996, 5761, 4321, 6800, 661, 6422, 5443, 4230, 5505,
];

fn forty_from(first: usize) {
    let bodies = crate::homo::facies::tests::forty();
    let mut moved = Vec::new();
    for (k, (name, man)) in bodies.iter().enumerate().skip(first).take(5) {
        let (w, row) = row_of(man);
        assert_named(name, &w);
        assert_mirrored(name, &w);
        if row != FORTY[k] {
            moved.push(format!("    {row:?}, // {k}"));
        }
        if wrist_step(&w) != FORTY_WRIST_STEP[k] {
            moved.push(format!("    wrist step {}, // {k}", wrist_step(&w)));
        }
    }
    assert!(moved.is_empty(), "the forty's pins moved from {first}:\n{}", moved.join("\n"));
}

#[test]
fn forty_bodies_0_to_4() {
    forty_from(0);
}
#[test]
fn forty_bodies_5_to_9() {
    forty_from(5);
}
#[test]
fn forty_bodies_10_to_14() {
    forty_from(10);
}
#[test]
fn forty_bodies_15_to_19() {
    forty_from(15);
}
#[test]
fn forty_bodies_20_to_24() {
    forty_from(20);
}
#[test]
fn forty_bodies_25_to_29() {
    forty_from(25);
}
#[test]
fn forty_bodies_30_to_34() {
    forty_from(30);
}
#[test]
fn forty_bodies_35_to_39() {
    forty_from(35);
}

/// A joint's eight lines as the reading reads them from the field.
fn lines_of(man: &Homo, def: &JointDef) -> Vec<Vec<Sample>> {
    let field = man.field().unwrap();
    let map = rig_map(&field).unwrap();
    let rig = figure::bones(man.body(), &man.shaping);
    let (line, _) = line_of(field.flesh(), &map, def);
    let (p, d, dirs) = line_frame(&rig, def);
    dirs.iter().map(|&n| line.samples(p, d, n)).collect()
}

/// Test (i) of item 2c-1 (FABRICA J1): the exact set against the code's own test on a 1 mm grid
/// from 1 to 400 mm, in every direction of the median two's six read joints and of body 18's
/// elbows: a width lies in a failing band exactly where the code's test fails, 0 disagreements.
#[test]
fn the_exact_set_agrees_with_the_codes_test_on_a_grid() {
    let bodies = crate::homo::facies::tests::forty();
    let mut cases: Vec<(String, &Homo, &JointDef)> = Vec::new();
    let (man, woman) = (median(Sex::Male), median(Sex::Female));
    for def in &JOINTS[..6] {
        cases.push((format!("man {}", def.name), &man, def));
        cases.push((format!("woman {}", def.name), &woman, def));
    }
    for def in &JOINTS[2..4] {
        cases.push((format!("{} {}", bodies[18].0, def.name), &bodies[18].1, def));
    }
    let mut disagree = Vec::new();
    let mut tested = 0usize;
    for (label, man, def) in &cases {
        let bend = dmath::sin_cos_f64(def.bend_deg.to_radians());
        for (k, samples) in lines_of(man, def).iter().enumerate() {
            let fails = failing_bands(samples, bend);
            for mm in 1..=400 {
                let kappa = f64::from(mm) * 1e-3;
                tested += 1;
                if band_at(&fails, kappa).is_some() == c1_holds(samples, kappa, bend) {
                    disagree.push(format!("{label} k{k} at {mm} mm"));
                }
            }
        }
    }
    assert_eq!(tested, 14 * 8 * 400);
    assert!(disagree.is_empty(), "{} disagreements of {tested}: {:?}", disagree.len(), &disagree[..disagree.len().min(20)]);
}

/// A sample of a hand-made line: its index, its distance `a` from the axis, and `U − V` (`V` = 0);
/// the surface point at `(a, y, 0)`; the joint's (unlabelled).
fn sample(j: i32, a: f64, u: f64) -> Sample {
    Sample { j, a, x: [a, f64::from(j) * STEP, 0.0], u, v: 0.0, mark: UNLABELLED }
}

/// The labels given by hand (item 2c-2): each sample's own [`Mark`], as the hand-made line sets
/// it.
fn by_hand(_: usize, s: &Sample) -> Mark {
    s.mark
}

/// `line` with the samples at `another` marked another's surface.
fn marked(mut line: Vec<Sample>, another: &[i32]) -> Vec<Sample> {
    for s in &mut line {
        if another.contains(&s.j) {
            s.mark = Mark::Another;
        }
    }
    line
}

/// A right-angle bend (`θ` = 90°), exactly.
const RIGHT: (f64, f64) = (1.0, 0.0);

/// A round limb of radius `r` at a right angle, `U − V = y`, for `j` in `range` but `dropped`.
fn limb(r: f64, range: std::ops::RangeInclusive<i32>, dropped: &[i32]) -> Vec<Sample> {
    range.filter(|j| !dropped.contains(j)).map(|j| sample(j, r, f64::from(j) * STEP)).collect()
}

/// A line on which C1 holds on two intervals above `κ_C2`: a round limb of 2 mm within 4 mm of
/// the joint and 50 mm out beyond (to ±20 mm), `U − V = y`. Near the joint it reads as the 2 mm
/// limb, from about 2 mm; once the ramp reaches the samples 50 mm out (`|y|` = 4.5 mm) their
/// steep share fails C1, and toward wide widths the share is shallow and it holds again.
fn two_intervals(dropped: &[i32]) -> Vec<Sample> {
    (-40..=40).filter(|j| !dropped.contains(j)).map(|j| sample(j, if j.abs() <= 8 { 0.002 } else { 0.05 }, f64::from(j) * STEP)).collect()
}

/// One hand-made direction as the reading leaves it before the joint's width (bend `RIGHT`).
fn direction(samples: Vec<Sample>, cap: f64) -> Partial {
    read_samples(samples, 0, RIGHT, 1.0, cap).unwrap()
}

/// Test (ii) of item 2c-1 (FABRICA J1): where C1 holds on two intervals above `κ_C2`, the
/// direction's width is the lower interval's start, the same with the cap at 0.4 m and at 0.8 m
/// (the bisection as built depended on the cap: body 18).
#[test]
fn where_c1_holds_on_two_intervals_the_width_is_the_lower_ones_start() {
    let mut got = Vec::new();
    for cap in [0.4, 0.8] {
        let q = direction(two_intervals(&[]), cap);
        let d = &q.dir;
        let c2 = d.c2.0.max(d.c2.1);
        assert!(d.holds.len() >= 2 && d.holds[0].1 < 0.01 && d.holds[1].0 > 0.02, "cap {cap}: H_k above C2 {c2}: {:?}", d.holds);
        assert_eq!(d.width, d.holds[0].0, "cap {cap}: the width is not the lower interval's start: {:?}", d.holds);
        assert!(d.width >= c2 && d.width < 0.005, "cap {cap}: {} against C2's {c2}", d.width);
        // The start is where C1 begins to hold: it holds just above, and fails just below unless
        // it is C2's own width.
        assert!(c1_holds(&q.samples, d.width * (1.0 + 1e-6), RIGHT), "cap {cap}: C1 above {}", d.width);
        assert!(d.width == c2 || !c1_holds(&q.samples, d.width * (1.0 - 1e-6), RIGHT), "cap {cap}: C1 below {}", d.width);
        got.push(um(d.width));
    }
    assert_eq!(got[0], got[1], "the width moved with the cap: {got:?}");
}

/// Test (iii) of item 2c-1 (FABRICA J1's rule, check (2)): the joint's width falls in a failing
/// band of a direction: `C1AtFinal` naming that band, the band between the first two intervals of
/// the direction's `H_k`. The two-interval line reads about 2 mm; the chord margin (`L_U + L_V` =
/// 16, `δ` 0.5 mm) raises it by 8 mm, into the band.
#[test]
fn a_joint_width_in_a_failing_band_is_refused_naming_the_band() {
    let q = direction(two_intervals(&[]), CAP);
    let holds = q.dir.holds.clone();
    let reading = finish_joint(vec![q], (8.0, 8.0), RIGHT, CAP);
    let Err(NotRead::C1AtFinal { k: 0, band: Some(band) }) = reading.result else { panic!("not C1AtFinal with a band: {:?} (H_k {holds:?})", reading.result.map(|r| r.0)) };
    assert_eq!(band, (holds[0].1, holds[1].0), "the band is not the one between H_k's first two intervals: {holds:?}");
    assert!(reading.counts.is_some() && reading.c2.is_some());
}

/// A joint's [`Counts`] at their longest as the answer writes them (item 2c-2): eight split
/// directions, 6,408 samples (8 × 801) in each window count, and `false` (five characters).
const WORST_COUNTS: Counts = Counts { c1_split_directions: 8, another_in_window: 6408, joined_least_outside_in_window: 6408, fallback_by_c2: false };

/// A hand-made person's widths for the answer's tests: the six read joints of [`JOINTS`] read, each
/// in eight directions with these intervals of `H_k` and this clearance, every other length at
/// 399.9 mm (199.9 mm for `L`'s ends, the C2 margins 9,999.9 mm); the ten others named as
/// estimates with their reasons, each read joint's [`Counts`] at their longest ([`WORST_COUNTS`]).
/// Not a consistent reading: a shape for the answer.
fn synthetic(holds: &[(f64, f64)], clearance: (f64, f64)) -> Widths {
    let near = 0.3999;
    let dir = |k| Direction { k, radius: near, crossing: (-near, near), c2: (near - 9.9999, near - 9.9999), width: near, holds: holds.to_vec(), ends: [(-0.1999, Why::SamplesEnd), (0.1999, Why::SamplesEnd)], clearance, delta: 0.399_999, longest_anywhere: 0.399_999, samples: 801 };
    let joints = JOINTS
        .iter()
        .map(|def| {
            let status = if def.how == How::Read {
                Status::Read { directions: (0..DIRECTIONS).map(dir).collect(), greatest: near, chord: near, lips: (1.0, 1.0), delta: 0.399_999 }
            } else {
                Status::Estimate { why: def.why_not.to_owned(), refused: None, radius: near, from: "the greater half size of upperarm_l's station `elbow`".to_owned(), c2: None }
            };
            JointWidth { def: *def, width: near, status, counts: (def.how == How::Read).then_some(WORST_COUNTS), evals: Evals::default() }
        })
        .collect();
    Widths { joints, nodes: vec![near; RIG.len()], sibling: near, map: Vec::new() }
}

/// The answer writes a direction's first [`HOLDS_IN_ANSWER`] intervals of `H_k` and counts the
/// rest (`holds_more`): six intervals written as four, and two more (review rev-cutis/4, finding
/// 4; seed: `holds_more` always 0).
#[test]
fn the_answer_writes_four_intervals_and_counts_the_rest() {
    let holds: Vec<(f64, f64)> = (0..6).map(|i| (0.001 * f64::from(2 * i + 1), if i == 5 { f64::INFINITY } else { 0.001 * f64::from(2 * i + 2) })).collect();
    let a = synthetic(&holds, (0.001, 0.002)).answer();
    let joints = a.get("joints").and_then(|j| j.as_array()).unwrap();
    let mut read = 0;
    for d in joints.iter().filter_map(|j| j.get("directions").and_then(|d| d.as_array())).flatten() {
        read += 1;
        let written: Vec<Vec<Option<f64>>> = d.get("holds_mm").and_then(|h| h.as_array()).unwrap().iter().map(|i| i.as_array().unwrap().iter().map(|v| v.as_f64()).collect()).collect();
        assert_eq!(written, (0..4).map(|i| vec![Some(f64::from(2 * i + 1)), Some(f64::from(2 * i + 2))]).collect::<Vec<_>>(), "{d}");
        assert_eq!(d.get("holds_more").and_then(|m| m.as_f64()), Some(2.0), "{d}");
    }
    assert_eq!(read, 6 * DIRECTIONS);
}

/// The one number of the answer that is not a length in tenths of a micrometre, the values'
/// bound, is written in at most 13 characters whatever its value, and what is written is still
/// a bound (never under the value). Found by the fix round of review rev-cutis/5: the JSON
/// writer prints a number in full, and the least positive `f64` took the answer past its
/// ceiling. Seed: `bound_json` writing its argument as it is.
#[test]
fn the_values_bound_is_written_short_and_never_under() {
    for c in [0.0, f64::MIN_POSITIVE, 5e-324, 1e-9, 0.000_999, 0.001, 0.123_456_78, 41.0, 123.456_789_1, 999_999_999.999_4] {
        let j = bound_json(c);
        let text = j.to_string();
        let written = j.as_f64().unwrap_or_else(|| panic!("{c:e} is written {text}"));
        assert!(text.len() <= 13 && written >= c && written - c <= 0.001_000_1, "{c:e} is written {text}");
    }
    for c in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e-9, -2.225_073_858_507_201_4e-308, 1e9, 1e300] {
        assert!(matches!(bound_json(c), Json::Null), "{c:e}");
    }
}

/// The answer's ceiling ([`ANSWER_CEILING`], rule 15; review rev-cutis/4, finding 10) on two
/// hand-made persons: the worst case below the cap (six read joints, eight directions each, four
/// intervals of `H_k` written with every end a number of five characters, 4,796 more counted,
/// every other length at its longest) and one whose intervals and clearance reach far past the
/// cap (ends of 1e300 m: written `null`, the intervals past the cap counted). Seed: the cut at
/// the cap removed (the second writes numbers of some 300 digits and passes the ceiling).
#[test]
fn the_answer_keeps_under_its_ceiling() {
    let mut worst: Vec<(f64, f64)> = vec![(0.1001, 0.1002), (0.2001, 0.2002), (0.3001, 0.3002), (0.3991, 0.3992)];
    worst.extend((0..4796).map(|i| (0.5 + f64::from(i), if i == 4795 { f64::INFINITY } else { 0.6 + f64::from(i) })));
    let far = [(0.0011, 1e300), (2e300, 3e300), (4e300, f64::INFINITY)];
    for (case, holds, clearance, written) in [("below the cap", worst.as_slice(), (0.3999, 0.000_09), 4), ("far past the cap", far.as_slice(), (0.0, 1e300), 1)] {
        let a = synthetic(holds, clearance).answer();
        let text = a.to_string();
        assert!(text.len() <= ANSWER_CEILING, "{case}: {} bytes", text.len());
        let d = a.get("joints").and_then(|j| j.as_array()).and_then(|j| j[0].get("directions")).and_then(|d| d.as_array()).map(|d| d[0].clone()).unwrap();
        let got = (d.get("holds_mm").and_then(|h| h.as_array()).map(<[_]>::len), d.get("holds_more").and_then(|m| m.as_f64()));
        assert_eq!(got, (Some(written), Some((holds.len() - written) as f64)), "{case}: {d}");
    }
}

/// Each direction's clearance at the joint's width (J1: reported, not required), set by the
/// reading: on the two-interval line read at about 3 mm (a chord margin of 1 mm), the distance
/// down to the nearest failing band below the width and up to the band that ends `H_k`'s first
/// interval (review rev-cutis/4, finding 4; seed: the clearance never set, left infinite).
#[test]
fn the_clearance_at_the_joints_width_is_set() {
    let q = direction(two_intervals(&[]), CAP);
    let (fails, first) = (q.fails.clone(), q.dir.holds[0]);
    let reading = finish_joint(vec![q], (1.0, 1.0), RIGHT, CAP);
    let Ok((width, Status::Read { directions, .. })) = reading.result else { panic!("not read: {:?}", reading.result.map(|r| r.0)) };
    assert!(width > first.0 && width < first.1, "the width {width} is not in H_k's first interval {first:?}");
    let below = fails.iter().filter(|b| b.1 < width).map(|b| width - b.1).fold(f64::INFINITY, f64::min);
    assert_eq!(directions[0].clearance, (below, first.1 - width), "the failing bands {fails:?}");
}

/// Test (iv) of item 2c-1 (FABRICA J1's rule, check (1)): a joint's width past the cap is refused
/// `PastCap` with the width, before any direction's check: the two-interval line with a chord
/// margin of 1 m (`L_U + L_V` = 2,000, `δ` 0.5 mm).
#[test]
fn a_joint_width_past_the_cap_is_refused() {
    let q = direction(two_intervals(&[]), CAP);
    let greatest = q.dir.width;
    let reading = finish_joint(vec![q], (1000.0, 1000.0), RIGHT, CAP);
    assert_eq!(reading.result.map(|r| r.0), Err(NotRead::PastCap { width: greatest + 2000.0 * 0.0005 }));
}

/// The cap's boundary (FABRICA J1's rule, check (1): `κ_j` at most the cap is accepted): the
/// plain 2 mm limb with a chord margin of 8 mm reads about 10 mm; with the cap at exactly that
/// width it reads the same, and with the cap one `f64` below it, `PastCap` (review rev-cutis/4,
/// finding 7; seed: a width equal to the cap refused).
#[test]
fn a_joint_width_at_the_cap_is_accepted() {
    let read = |cap: f64| finish_joint(vec![direction(limb(0.002, -40..=40, &[]), CAP)], (8.0, 8.0), RIGHT, cap).result.map(|r| r.0);
    let width = read(CAP).unwrap();
    assert!(width > 0.009 && width < 0.011, "{width}");
    assert_eq!(read(width), Ok(width));
    assert_eq!(read(width.next_down()), Err(NotRead::PastCap { width }));
}

/// Test (vii) of item 2c-1 (FABRICA J1, *Recomputed*): body 18 of the forty (a woman of 1.479 m,
/// build +2.20, shoulders −3), whose elbows the bisection as built read at 401.562 mm (C1 holding
/// at 20.636 mm, failing from 71.420 to 117.147 mm in two directions of each, the bisection landing
/// on the upper branch): both elbows read **21.930 mm** (the greatest of eight 20.636, the chord
/// margin 1.294), C1 holding at that width in every direction. **No line has a gap** (measured
/// 2026-12-11; the row of item 2c-1 once said one on each, from the text's J2 *Recomputed*, which
/// was reasoned and not run; a gap would now refuse the elbow): in elbow_l's direction 0 and
/// elbow_r's direction 4 every sample from
/// −200 to −167 mm is dropped and the first kept sample is at −166.5 mm, so the drops have no
/// kept sample beyond them, are not a gap, and `L`'s parent end there is `samples_end`; no line of
/// either elbow has a gap. In the node, the tree and the answer. **Continued (item 2c-2):** with
/// J2's labels, `L` of k1 and k7 (left) and k3 and k5 (right) ends at another's surface at
/// −199.0 mm, the width still 21.930 mm (seed: `why` named by the end sample alone, never
/// `another`).
#[test]
fn body_18s_elbows_read_the_least_width() {
    let bodies = crate::homo::facies::tests::forty();
    let (name, man) = &bodies[18];
    let field = man.field().unwrap();
    let w = widths(man, &field).unwrap();
    let answer = w.answer();
    let joints = answer.get("joints").and_then(|j| j.as_array()).unwrap();
    for (side, gapped) in [("l", 0), ("r", 4)] {
        let elbow = format!("elbow_{side}");
        let j = w.joint(&elbow).unwrap();
        let Status::Read { greatest, chord, directions, .. } = &j.status else { panic!("{name}: {elbow} not read: {:?}", j.status) };
        assert_eq!((um(j.width), um(*greatest), um(*chord)), (21_930, 20_636, 1_294), "{name}: {elbow}");
        assert_eq!(um(j.width), FORTY[18].0[if side == "l" { 2 } else { 3 }]);
        // Item 2c-2's counts, all 0: on the whole line C1 holds on two intervals above C2 in k1
        // and k7 (left), k3 and k5 (right), the 4 of J1's *Recomputed*, but on `L`, cut at the
        // chest's samples, on one ("on the stretch ... none", as the text reads it); and no sample
        // of another's surface, nor one joined with a part outside `S`, lies in the window at
        // 21.930 mm (J2's *Recomputed*). (Seed: `L` not cut: the split directions are counted.)
        assert_eq!(j.counts, Some(Counts::default()), "{name}: {elbow}");
        let bend = dmath::sin_cos_f64(90f64.to_radians());
        let lines = lines_of(man, &j.def);
        for d in directions {
            assert!(c1_holds(&lines[d.k], j.width, bend) && band_at(&failing_bands(&lines[d.k], bend), j.width).is_none(), "{name}: {elbow} direction {}: C1 at the joint's width", d.k);
            let l = &lines[d.k];
            let gaps = l.windows(2).filter(|p| p[1].j - p[0].j > 1).count();
            let (first, last) = (l[0].j, l[l.len() - 1].j);
            // Test (vii), continued (item 2c-2): `L` of k1 and k7 (left), k3 and k5 (right) ends at
            // another's surface at −199.0 mm (the samples at −200.0 and −199.5 mm are the chest's).
            let cut = if side == "l" { [1, 7] } else { [3, 5] };
            let want = if d.k == gapped { (734, -333, (-0.1665, Why::SamplesEnd)) } else if cut.contains(&d.k) { (801, -400, (-0.199, Why::Another)) } else { (801, -400, (-0.2, Why::LineEnd)) };
            let ends = d.ends.map(|(y, why)| (um(y), why));
            assert_eq!((gaps, l.len(), first, last, ends), (0, want.0, want.1, 400, [(um(want.2 .0), want.2 .1), (200_000, Why::LineEnd)]), "{name}: {elbow} direction {}: its line and L's ends", d.k);
        }
        assert_eq!(w.nodes[rig_index(&format!("upperarm_{side}")).unwrap()], j.width, "{name}: {elbow}: the node's width");
        let a = joints.iter().find(|a| a.get("joint").and_then(|n| n.as_str()) == Some(elbow.as_str())).unwrap();
        assert_eq!(a.get("read").and_then(|r| r.as_bool()), Some(true), "{a}");
        assert_eq!(a.get("width_mm").and_then(|r| r.as_f64()), Some(21.9), "{a}");
    }
    assert!(w.tree().is_ok());
}

/// Test (ix) of item 2c-1 (FABRICA J4): a read joint refused at its width (`C1AtFinal`, the
/// two-interval line of test (iii)) is an estimate named with its refusal, the greater of `ρ(θ) r`
/// and the greatest C2 need, here the second (`r` = 1 mm: `ρ(90°) r` = 0.414 mm, C2's 2 mm); one
/// refused `NoCrossing` (no sample on the parent's side) and one refused `C2PastCap` (`U − V` =
/// 300 `y`: C2 asks 0.6 m) are `ρ(θ) r` alone, possible C2 misses, with no counts.
#[test]
fn a_refused_joint_falls_back_as_j4_says() {
    let def = JOINTS[0];
    let est = || Ok((0.001, "a hand-made radius".to_owned()));
    let rho_r = rho(90.0).unwrap() * 0.001;
    let at_width = finish_joint(vec![direction(two_intervals(&[]), CAP)], (8.0, 8.0), RIGHT, CAP);
    let c2 = at_width.c2.unwrap();
    assert!(c2 > rho_r, "{c2}");
    let j = settle(&def, Some(at_width), Evals::default(), est).unwrap();
    assert_eq!(j.width, c2, "the greater of rho(theta) r and C2's greatest need: {:?}", j.status);
    let Status::Estimate { refused: Some(NotRead::C1AtFinal { .. }), c2: Some(_), why, .. } = &j.status else { panic!("{:?}", j.status) };
    assert!(!j.possible_c2_miss() && j.counts.is_some(), "{why}");
    // Item 2c-2: the joint fell back and the greatest C2 need was the greater.
    assert!(j.counts.is_some_and(|c| c.fallback_by_c2), "{:?}", j.counts);
    let rho_wins = settle(&def, Some(finish_joint(vec![direction(two_intervals(&[]), CAP)], (8.0, 8.0), RIGHT, CAP)), Evals::default(), || Ok((0.1, "a wide hand-made radius".to_owned()))).unwrap();
    assert!(rho_wins.counts.is_some_and(|c| !c.fallback_by_c2) && rho_wins.width > c2, "rho(theta) r the greater: {:?} {:?}", rho_wins.counts, rho_wins.status);
    // `PastCap` is read at the joint's width, after all eight: not early, no possible C2 miss
    // (review rev-cutis/4, finding 6; seed: `early()` counting `PastCap`).
    let past = finish_joint(vec![direction(two_intervals(&[]), CAP)], (1000.0, 1000.0), RIGHT, CAP);
    assert!(past.result.as_ref().is_err_and(|e| matches!(e, NotRead::PastCap { .. }) && !e.early()), "{:?}", past.result.as_ref().map(|r| r.0));
    let j = settle(&def, Some(past), Evals::default(), est).unwrap();
    assert!(!j.possible_c2_miss() && j.counts.is_some(), "{:?}", j.status);
    let early =[(limb(0.002, 0..=20, &[]), "no crossing"), ((-20..=20).map(|j| sample(j, 0.002, 300.0 * f64::from(j) * STEP)).collect(), "C2 past the cap")];
    for (line, case) in early {
        let reading = read_lines([line], by_hand, (1.0, 1.0), RIGHT, 1.0, CAP);
        assert!(reading.result.as_ref().is_err_and(NotRead::early), "{case}: {:?}", reading.result.map(|r| r.0));
        let j = settle(&def, Some(reading), Evals::default(), est).unwrap();
        assert_eq!((j.width, j.counts), (rho_r, None), "{case}: rho(theta) r alone: {:?}", j.status);
        let Status::Estimate { why, c2: None, .. } = &j.status else { panic!("{case}: {:?}", j.status) };
        assert!(j.possible_c2_miss() && why.ends_with("a possible C2 miss"), "{case}: {why}");
    }
}

/// Test (xiii) of item 2c-1 (FABRICA J1's rule): the checks at the joint's width run direction by
/// direction, k = 0 to 7, and in a direction C1 before the gap test. Eight directions, six of them
/// the plain 2 mm limb; the joint's width about 10 mm (the limb's 2 mm and a chord margin of 8).
/// With C1 failing in direction 1 (the two-interval line) and the gap test in direction 0 (the
/// limb with the sample at 5 mm dropped, in the ramp): `RunEnds { k: 0, dropped }` at 4.5 mm.
/// With both failures in direction 0 (the two-interval line with the sample at −5 mm dropped):
/// `C1AtFinal { k: 0 }`.
#[test]
fn the_checks_at_the_joints_width_run_direction_by_direction() {
    let plain = || limb(0.002, -40..=40, &[]);
    let joint = |first: Vec<Sample>, second: Vec<Sample>| {
        let mut lines = vec![first, second];
        lines.extend((2..8).map(|_| plain()));
        read_lines(lines, by_hand, (8.0, 8.0), RIGHT, 1.0, CAP).result.map(|r| r.0)
    };
    assert!(joint(plain(), plain()).is_ok_and(|w| w > 0.009 && w < 0.011), "the plain joint: {:?}", joint(plain(), plain()));
    assert_eq!(joint(limb(0.002, -40..=40, &[10]), two_intervals(&[])), Err(NotRead::RunEnds { k: 0, y: 9.0 * STEP, why: Why::Dropped }));
    let both = joint(two_intervals(&[-10]), plain());
    assert!(matches!(both, Err(NotRead::C1AtFinal { k: 0, band: Some(_) })), "{both:?}");
}

/// Test (xiv) of item 2c-1 (FABRICA J1's rule, check (2)), as rewritten after review
/// rev-cutis/4, finding 8: where no failing band of the set holds the joint's width and the
/// code's own test fails a pair, the direction is refused `C1AtFinal { band: None }`. Taken
/// directly: the pair of the two-interval line at `j` = 9 and 10 (`a` 50 mm, `U − V = y`) fails
/// the code's test at 10 mm, and the direction is given no failing band (`fails` empty), so only
/// the code's test can refuse it. (The case first written here found its width by scanning for
/// a rounding of one discriminant beside a double root, which an arithmetic change could move;
/// the double root is held by [`a_zero_discriminant_gives_the_double_root`].)
#[test]
fn c1_failing_by_the_codes_test_alone_names_no_band() {
    let samples = vec![sample(9, 0.05, 9.0 * STEP), sample(10, 0.05, 10.0 * STEP)];
    let width = 0.01;
    assert!(!pair_holds(&samples[0], &samples[1], width, RIGHT), "the pair holds at {width}");
    let n = samples.len();
    let dir = Direction { k: 0, radius: 0.05, crossing: (-0.001, 0.001), c2: (0.0, 0.0), width: 0.0, holds: vec![], ends: [(0.0, Why::SamplesEnd); 2], clearance: (0.0, 0.0), delta: 0.0, longest_anywhere: 0.0, samples: n };
    assert_eq!(check_at(&Partial { dir, line: samples.clone(), samples, fails: Vec::new() }, width, RIGHT), Err(NotRead::C1AtFinal { k: 0, band: None }));
}

/// J1's degenerate case of a discriminant of exactly zero: `s² − 2s + 1` has the double root 1,
/// kept, not dropped (review rev-cutis/4, finding 8; seed: the exact-zero root dropped); beside
/// it the other cases J1 names, no real root, two, linear and constant.
#[test]
fn a_zero_discriminant_gives_the_double_root() {
    assert_eq!(roots(1.0, -2.0, 1.0), vec![1.0]);
    assert_eq!(roots(1.0, 0.0, 1.0), Vec::<f64>::new());
    assert_eq!(roots(1.0, -3.0, 2.0), vec![2.0, 1.0]);
    assert_eq!(roots(0.0, 2.0, -1.0), vec![0.5]);
    assert_eq!(roots(0.0, 0.0, 1.0), Vec::<f64>::new());
}

/// Test (xv) of item 2c-1 (FABRICA J2 (b)): what lies beyond an end of `L` inside the ramp at the
/// joint's width. A limb of 1 mm, `U − V = y` on the parent's side and `0.01 y` on the child's (the
/// child's end in the ramp at about 6 mm, the parent's not): samples stopping at `y` = +10 mm are
/// `RunEnds { samples_end }` there; with the samples to +20 mm and those past +10 mm dropped, the
/// same (the list keeps no trace of a drop with no kept sample beyond it: not a gap); kept to
/// +0.2 m, `RunEnds { line_end }` at 200 mm.
#[test]
fn an_end_of_the_line_is_named_by_what_lies_beyond_it() {
    let line = |last: i32, dropped: &[i32]| (-SAMPLES_EACH_SIDE..=last).filter(|j| !dropped.contains(j)).map(|j| sample(j, 0.001, (if j <= 0 { 1.0 } else { 0.01 }) * f64::from(j) * STEP)).collect::<Vec<_>>();
    let read = |samples: Vec<Sample>| read_lines([samples], by_hand, (5.0, 5.0), RIGHT, 1.0, CAP).result.map(|r| r.0);
    assert_eq!(read(line(20, &[])), Err(NotRead::RunEnds { k: 0, y: 20.0 * STEP, why: Why::SamplesEnd }));
    assert_eq!(read(line(40, &(21..=40).collect::<Vec<_>>())), Err(NotRead::RunEnds { k: 0, y: 20.0 * STEP, why: Why::SamplesEnd }));
    assert_eq!(read(line(SAMPLES_EACH_SIDE, &[])), Err(NotRead::RunEnds { k: 0, y: 0.2, why: Why::LineEnd }));
}

/// Test (xvi) of item 2c-1 (FABRICA J2, "What a dropped sample can hide"; the review's control,
/// `c5_vs_run.py`): a limb of 4 mm at 90 degrees, `U − V` = 4 `y` near the joint (held within
/// ±0.2 m), one sample dropped at −10.5 mm, the far side at `U − V` = −50 mm (shares alike across
/// the gap, nothing in the ramp): **refused** `RunEnds { dropped }` at the sample before the gap
/// (−11.0 mm), with counts (the reading reached `κ_j`). Every gap of `L` is refused (the lead's
/// decision of 2026-12-11): with the sample kept the line reads 17.000 mm (C2's 16 mm and a chord
/// margin of 1 mm), which the gap test once passed.
#[test]
fn a_gap_with_shares_alike_and_nothing_in_the_ramp_is_refused() {
    let t = |y: f64| if y > -0.0105 { (4.0 * y).clamp(-0.2, 0.2) } else { -0.05 };
    let line = |dropped: i32| (-SAMPLES_EACH_SIDE..=SAMPLES_EACH_SIDE).filter(|&j| j != dropped).map(|j| sample(j, 0.004, t(f64::from(j) * STEP))).collect::<Vec<_>>();
    let whole = read_lines([line(SAMPLES_EACH_SIDE + 1)], by_hand, (1.0, 1.0), RIGHT, 1.0, CAP);
    assert_eq!(whole.result.as_ref().map(|r| um(r.0)), Ok(17_000), "{:?}", whole.result);
    let reading = read_lines([line(-21)], by_hand, (1.0, 1.0), RIGHT, 1.0, CAP);
    assert_eq!((reading.result.map(|r| r.0), reading.counts), (Err(NotRead::RunEnds { k: 0, y: -22.0 * STEP, why: Why::Dropped }), Some(Counts::default())));
}

/// FABRICA J2, "What a dropped sample can hide": a lone dropped sample **anywhere** on `L` refuses
/// the direction, far from the crossing and with both sides held. The plain limb of 2 mm, `U − V
/// = y`, chord margin 8 mm (`κ_j` about 10 mm: the crossing at ∓2 mm, the ramp to about ±10 mm):
/// with the sample at −17.5 mm dropped (both neighbours held at share 0, outside the crossing and
/// the ramp), `RunEnds { dropped }` at −18.0 mm; at +17.5 mm (held at 1), at +17.0 mm. Trailing
/// drops alone (every sample from −20 to −18 mm dropped, none kept beyond them) are not a gap:
/// read, as the whole line is.
#[test]
fn a_lone_dropped_sample_anywhere_on_the_line_is_refused() {
    let read = |dropped: &[i32]| read_lines([limb(0.002, -40..=40, dropped)], by_hand, (8.0, 8.0), RIGHT, 1.0, CAP).result.map(|r| r.0);
    let whole = read(&[]);
    assert!(whole.as_ref().is_ok_and(|w| *w > 0.009 && *w < 0.011), "{whole:?}");
    assert_eq!(read(&[-35]), Err(NotRead::RunEnds { k: 0, y: -36.0 * STEP, why: Why::Dropped }));
    assert_eq!(read(&[35]), Err(NotRead::RunEnds { k: 0, y: 34.0 * STEP, why: Why::Dropped }));
    assert_eq!(read(&(-40..=-36).collect::<Vec<_>>()), whole, "trailing drops are not a gap");
}

/// FABRICA J2 (a): a dropped sample inside `[y_p, y_c]` is refused by the gap test at the joint's
/// width. A round limb of radius 2.25 mm at a right angle (the crossing at `∓ r tan 45°` =
/// ∓2.25 mm, inside segments), `U − V = y`: read whole, the joint reads; with the sample at
/// `y` = −1 mm dropped (inside the crossing's interval), it is `RunEnds { dropped }` at the sample
/// before it.
#[test]
fn a_gap_inside_the_crossing_is_refused() {
    let whole = direction(limb(0.00225, -10..=10, &[]), CAP);
    assert!((whole.dir.crossing.0 + 0.00225).abs() < 1e-12 && (whole.dir.crossing.1 - 0.00225).abs() < 1e-12, "{:?}", whole.dir.crossing);
    let read = |dropped: &[i32]| read_lines([limb(0.00225, -10..=10, dropped)], by_hand, (1.0, 1.0), RIGHT, 1.0, CAP).result.map(|r| r.0);
    assert!(read(&[]).is_ok(), "{:?}", read(&[]));
    assert_eq!(read(&[-2]), Err(NotRead::RunEnds { k: 0, y: -3.0 * STEP, why: Why::Dropped }));
}

/// FABRICA J2 (a), the ramp: a limb of 1 mm, `U − V = y`, reads about 1 mm, and a chord margin of
/// 5 mm (`L_U + L_V` = 10, `δ` 0.5 mm) widens the ramp to about 6 mm: a dropped sample at 5 mm,
/// in it, is refused at the sample before it; one at −7.5 mm, outside it, is refused too (every
/// gap of `L` is refused, the lead's decision of 2026-12-11; it was passed and counted before), at
/// −8.0 mm.
#[test]
fn a_gap_in_the_ramp_at_the_joints_width_is_refused() {
    let read = |dropped: &[i32]| read_lines([limb(0.001, -20..=20, dropped)], by_hand, (5.0, 5.0), RIGHT, 1.0, CAP);
    let whole = read(&[]);
    assert_eq!((whole.result.as_ref().map(|r| r.0 > 0.0059 && r.0 < 0.0061), whole.counts), (Ok(true), Some(Counts::default())), "{:?}", whole.result);
    assert_eq!(read(&[10]).result.map(|r| r.0), Err(NotRead::RunEnds { k: 0, y: 9.0 * STEP, why: Why::Dropped }));
    let outside = read(&[-15]);
    assert_eq!((outside.result.map(|r| r.0), outside.counts), (Err(NotRead::RunEnds { k: 0, y: -16.0 * STEP, why: Why::Dropped }), Some(Counts::default())));
}

/// C8's tie rule (FABRICA section 2, step 2): for the first child segment that crosses, the
/// parent's segment nearest the joint. The child's first segment, turned by 90°, runs from
/// `(−10, 0)` to `(−20, 0.5)` mm; the parent's outline sits 1 mm out but dips to the axis at
/// `y` = −12 and −18 mm, crossing it four times. The nearest the joint is on the segment from −12
/// to −11.5 mm, at `y_p` = −0.0245 / 2.05 m (−11.951 mm), `y_c` = 0.5 mm × 0.19512; the farthest
/// (taken farthest-first) would be at −18.205 mm.
#[test]
fn the_crossing_takes_the_parents_segment_nearest_the_joint() {
    let a = |j: i32| match j {
        0 => 0.01,
        1 => 0.02,
        -24 | -36 => 0.0,
        _ => 0.001,
    };
    let samples: Vec<Sample> = (-40..=1).map(|j| sample(j, a(j), 0.0)).collect();
    let (yp, yc) = first_crossing(&samples, RIGHT).unwrap();
    let want = -0.0245 / 2.05;
    assert!((yp - want).abs() < 1e-12, "y_p {yp}, want {want}");
    assert!((yc - STEP * (-0.01 - want) / 0.01).abs() < 1e-12, "y_c {yc}");
}

/// The march's cap (FABRICA section 2, step 1: at most 200 steps of 2 mm, 0.4 m): a surface
/// 251 mm out is found (past 125 steps, so a cap of 120 would drop it), within the bisection's
/// 2 mm / 2^40; one 410 mm out is past the cap and the sample is dropped.
#[test]
fn the_march_finds_a_surface_up_to_its_cap() {
    let ball = |r: f64| move |q: D3| norm(q) < r;
    let found = march(&ball(0.251), [0.0; 3], [1.0, 0.0, 0.0]);
    assert!(found.is_some_and(|a| (a - 0.251).abs() < 1e-9), "{found:?}");
    assert_eq!(march(&ball(0.41), [0.0; 3], [1.0, 0.0, 0.0]), None);
}

/// A girth the body does not have refuses the joint's estimate, naming the dimension (review
/// rev-cutis/2, finding 5: it read as 0).
#[test]
fn a_missing_girth_refuses_naming_the_dimension() {
    let man = median(Sex::Male);
    let hip = JointDef { how: How::Girth("no_such_girth"), ..JOINTS[6] };
    assert_eq!(estimate(&man, &hip), Err(Refused::NoDimension("no_such_girth")));
    assert!(estimate(&man, &JOINTS[6]).is_ok());
    assert_eq!(Refused::NoDimension("no_such_girth").to_string(), "junctura: the body has no dimension `no_such_girth`");
}

/// `S` of each read joint as FABRICA J2 names it: the person's bones that carry a part of the
/// parent rig bone or of the child's subtree.
fn s_of(joint: &str) -> Vec<String> {
    let (kind, side) = joint.split_at(joint.len() - 2);
    let bones: &[&str] = match kind {
        "knee" => &["thigh", "shin", "foot", "sole"],
        "elbow" => &["upperarm", "forearm", "hand"],
        "wrist" => &["forearm", "hand"],
        _ => &[],
    };
    bones.iter().map(|b| format!("{b}{side}")).collect()
}

/// J2's labels (item 2c-2): a read joint's samples are labelled with the rule of each bone of `S`
/// (the thigh, shin, foot and sole at the knee; the upper arm, forearm and hand at the elbow; the
/// forearm and hand at the wrist), one rule a bone, in the order of the bones' indices. Seed:
/// `S` taken from the parent's own parts alone (the child's subtree left out).
#[test]
fn the_labels_read_the_bones_of_s_in_their_order() {
    for sex in Sex::BOTH {
        let man = median(sex);
        let field = man.field().unwrap();
        let map = rig_map(&field).unwrap();
        for def in &JOINTS[..6] {
            let (line, _) = line_of(field.flesh(), &map, def);
            let lab = Labeller::of(field.flesh(), &line).unwrap();
            let mut names: Vec<String> = lab.bones.iter().map(|&b| field.names[b].clone()).collect();
            let order: Vec<usize> = lab.rules.iter().map(|r| field.flesh().part_bone(r.bone_part())).collect();
            assert_eq!(order, lab.bones, "{} {}: one rule a bone of S, in the bones' order", sex.name(), def.name);
            assert!(lab.bones.windows(2).all(|p| p[0] < p[1]), "{} {}: {:?}", sex.name(), def.name, lab.bones);
            names.sort();
            let mut want = s_of(def.name);
            want.sort();
            assert_eq!(names, want, "{} {}: S", sex.name(), def.name);
        }
    }
}

/// Test (v) of item 2c-2 (FABRICA J2 (b)): a sample of another's surface cuts `L`. The plain limb
/// of 2 mm, `U − V = y`, chord margin 8 mm (`κ_j` about 10 mm, the ramp to about ±10 mm): with the
/// sample at −7.5 mm another's (inside the ramp), `RunEnds { another }` at the sample before it,
/// −7.0 mm, and that sample counted in the window; with the sample at −15.0 mm another's (outside
/// the ramp), read, at the width of the list without that sample and those beyond it, nothing
/// counted. The review rev-cutx/3's list (the round limb of 40 mm, `U − V` = 0.5 `y`, chord margin
/// 1 mm: `κ_j` 21.000 mm), the samples at −42.0 to −44.5 mm dropped and the one at −45.0 mm
/// another's: `RunEnds { another }` at −41.5 mm, the drops between being trailing drops of `L`, not
/// a gap. Seed: the sample of another's surface skipped and the line read on past it (with every
/// gap refused the skipped sample is a gap: the first two cases are refused `RunEnds { dropped }`,
/// the third at −45.5 mm).
#[test]
fn a_sample_of_anothers_surface_cuts_the_line() {
    let read = |line: Vec<Sample>, lips: f64| read_lines([line], by_hand, (lips, lips), RIGHT, 1.0, CAP);
    let inside = read(marked(limb(0.002, -40..=40, &[]), &[-15]), 8.0);
    assert_eq!(inside.result.map(|r| r.0), Err(NotRead::RunEnds { k: 0, y: -14.0 * STEP, why: Why::Another }));
    assert_eq!(inside.counts.map(|c| c.another_in_window), Some(1), "{:?}", inside.counts);
    let outside = read(marked(limb(0.002, -40..=40, &[]), &[-30]), 8.0);
    let without = read(limb(0.002, -29..=40, &[]), 8.0);
    assert!(without.result.is_ok(), "{:?}", without.result.map(|r| r.0));
    assert_eq!(outside.result.as_ref().map(|r| r.0), without.result.as_ref().map(|r| r.0));
    assert_eq!(outside.counts.map(|c| c.another_in_window), Some(0), "{:?}", outside.counts);
    let round = |j: i32| sample(j, 0.04, 0.5 * f64::from(j) * STEP);
    let review: Vec<Sample> = (-SAMPLES_EACH_SIDE..=SAMPLES_EACH_SIDE).filter(|j| !(-89..=-84).contains(j)).map(round).collect();
    let cut = read(marked(review, &[-90]), 1.0);
    assert_eq!(cut.result.map(|r| r.0), Err(NotRead::RunEnds { k: 0, y: -83.0 * STEP, why: Why::Another }));
}

/// Test (vi) of item 2c-2 (FABRICA J2; the review's `crossing_on_run.py` and `c5_vs_run.py`): the
/// round limb of 40 mm at 90 degrees, `U − V` = 0.5 `y`, whose whole line crosses at
/// `(y_p, y_c)` = (−40, 40) mm, with the sample at −30 mm dropped: the crossing is found on `L`,
/// joining the kept samples across the gap, at (−40, 40) mm, and the direction is refused
/// `RunEnds { dropped }` by J2 (a), at −30.5 mm. The limb of 4 mm (`U − V` = 4 `y` near the joint)
/// with the sample at −10.5 mm dropped: the far side at −5 mm (in the ramp, case A), at +50 mm
/// (shares 0 and 1 across the gap, case B) and at −50 mm (shares alike and nothing in the ramp):
/// each refused `RunEnds { dropped }` at −11.0 mm. Seed: the crossing read on the run of
/// consecutive samples about the joint, as J2 was first written (the round limb then has no
/// crossing: `NoCrossing`).
#[test]
fn a_gap_is_refused_with_the_crossing_found_across_it() {
    let read = |line: Vec<Sample>| read_lines([line], by_hand, (1.0, 1.0), RIGHT, 1.0, CAP).result.map(|r| r.0);
    let round: Vec<Sample> = (-SAMPLES_EACH_SIDE..=SAMPLES_EACH_SIDE).filter(|&j| j != -60).map(|j| sample(j, 0.04, 0.5 * f64::from(j) * STEP)).collect();
    let q = read_samples(round.clone(), 0, RIGHT, 1.0, CAP).unwrap();
    assert!((q.dir.crossing.0 + 0.04).abs() < 1e-12 && (q.dir.crossing.1 - 0.04).abs() < 1e-12, "{:?}", q.dir.crossing);
    assert_eq!(read(round), Err(NotRead::RunEnds { k: 0, y: -61.0 * STEP, why: Why::Dropped }));
    for far in [-0.005, 0.05, -0.05] {
        let t = |y: f64| if y > -0.0105 { (4.0 * y).clamp(-0.2, 0.2) } else { far };
        let line = (-SAMPLES_EACH_SIDE..=SAMPLES_EACH_SIDE).filter(|&j| j != -21).map(|j| sample(j, 0.004, t(f64::from(j) * STEP))).collect();
        assert_eq!(read(line), Err(NotRead::RunEnds { k: 0, y: -22.0 * STEP, why: Why::Dropped }), "the far side at {far} m");
    }
}

/// Test (viii) of item 2c-2 (FABRICA J2, *Recomputed*): the neck to the head, read by J1 and J2
/// here only (the build does not read it: the lead's decision), is not read on the median two:
/// refused `RunEnds` at another's surface, in direction 0, with its [`Counts`] pinned (the review
/// rev-cutis/5, finding 1; measured 2026-12-11, the review's probe read the same): the man's
/// `another_in_window` 194, `joined_least_outside_in_window` 1,808; the woman's 324 and 1,660;
/// both `fallback_by_c2` true (each falls back to the greatest `κ_C2,k`, 9.674 and 7.843 mm). The
/// median two's neck is the one place on the median bodies where the labeller's join with a part
/// outside `S` is not 0, and the one body of the tests on which `fallback_by_c2` is true: this
/// pin holds both (seed: `joined_outside` never set). Seed: J2 off (no sample labelled
/// another's): both medians are refused `RunEnds { k: 0, y: −200.0 mm, why: line_end }`, not
/// `another`, and fall back to the same widths.
#[test]
fn the_neck_to_the_head_ends_at_anothers_surface() {
    for (sex, counts, width) in [(Sex::Male, (194, 1_808), 9_674), (Sex::Female, (324, 1_660), 7_843)] {
        let man = median(sex);
        let field = man.field().unwrap();
        let map = rig_map(&field).unwrap();
        let rig = figure::bones(man.body(), &man.shaping);
        let neck = JointDef { how: How::Read, why_not: "", ..JOINTS[13] };
        let j = joint_width(&man, field.flesh(), &map, &rig, &neck).unwrap();
        let refused = match &j.status {
            Status::Estimate { refused, .. } => refused.clone(),
            Status::Read { .. } => None,
        };
        assert!(matches!(refused, Some(NotRead::RunEnds { k: 0, why: Why::Another, .. })), "{}: the neck to the head: {:?} (width {:.3} mm, {:?})", sex.name(), j.status, j.width * 1e3, j.counts);
        let want = Counts { c1_split_directions: 0, another_in_window: counts.0, joined_least_outside_in_window: counts.1, fallback_by_c2: true };
        assert_eq!((j.counts, um(j.width)), (Some(want), width), "{}: the neck to the head's counts and fallback width (µm)", sex.name());
    }
}

/// The grid's heavy-short corner (the shortest stature of the sex plus 0.5 mm, at 0.998 of the
/// greatest weight there, each narrowed to `f32`, as review 4's grid makes it) with `traits`.
fn heavy_short(sex: Sex, traits: &[(&str, f64)]) -> Homo {
    let narrow = |x: f64| f64::from(x as f32);
    let [short, _] = specula_corpus::ansur::statures(sex).map(|mm| mm / 1000.0);
    let stature = short + 0.0005;
    let [_, heaviest] = Body::weights(sex, stature);
    let body = Body::new(sex, narrow(stature), narrow(heaviest * 0.998)).and_then(|b| b.with_traits(traits)).unwrap();
    Homo::new(&body, &SHAPING)
}

/// Item 2c-2's fix round (the review rev-cutis/5, findings 1, 3, 5 and 6): the grid's heavy-short
/// female corner with thighs +3, every read joint read, its widths (µm) and [`Counts`] pinned
/// (measured 2026-12-11; the review's probe read the same). At each knee, 40.278 mm, 31 samples
/// inside the window are joined with a part outside `S` (FABRICA J2, "A join with a part outside
/// `S`": the width stands as read and is labelled by that count); at each elbow C1 holds on two
/// intervals above C2 in one direction of `L` (`c1_split_directions` 1, the joint still read).
/// Its answer, `values_bound_per_m` a number, keeps under [`ANSWER_CEILING`]. Seed: `joined_outside`
/// never set (the knees' 31 read 0).
#[test]
fn the_thick_thigh_corner_reads_joined_outside_s_at_its_knees() {
    let man = heavy_short(Sex::Female, &[("thighs", 3.0)]);
    let field = man.field().unwrap();
    let w = widths(&man, &field).unwrap();
    let counts = |split: u16, outside: u16| Some(Counts { c1_split_directions: split, another_in_window: 0, joined_least_outside_in_window: outside, fallback_by_c2: false });
    let want = [(40_278, counts(0, 31)), (24_179, counts(1, 0)), (7_989, counts(0, 0))];
    for (i, name) in READ.iter().enumerate() {
        let j = w.joint(name).unwrap();
        assert!(j.read(), "{name}: {:?}", j.status);
        assert_eq!((um(j.width), j.counts), want[i / 2], "{name}: the width (µm) and the counts");
    }
    let answer = w.answer();
    let text = answer.to_string();
    assert!(answer.get("values_bound_per_m").and_then(|v| v.as_f64()).is_some(), "values_bound_per_m is not a number: {text}");
    assert!(text.len() <= ANSWER_CEILING, "{} bytes", text.len());
}

/// A label's outcome under J2's `δ` of 1 µm (the review rev-cutis/5, finding 7): on the grid's
/// heavy-short female corner with thighs +3, `knee_l`'s direction 1, the sample at
/// `y` = −127.0 mm (`j` = −254) is the joint's and not joined with a part outside `S` (its kept
/// label is `Own`), while read with `δ` = 1 mm its kept label is `Joined`, naming a part outside
/// `S` (found 2026-12-11 by a probe that read every sample of six heavy-short corners' read joints
/// at both `δ`: no sample of the median two's reads to another mark, and on this corner this
/// sample is the first of six in a row in that direction). Seed: `δ` = 1 mm in the labeller.
#[test]
fn a_label_is_read_within_one_micrometre_of_the_surface() {
    use crate::nervus::cujus::Whose;
    let man = heavy_short(Sex::Female, &[("thighs", 3.0)]);
    let field = man.field().unwrap();
    let map = rig_map(&field).unwrap();
    let def = JOINTS.iter().find(|d| d.name == "knee_l").unwrap();
    let lines = lines_of(&man, def);
    let s = *lines[1].iter().find(|s| s.j == -254).unwrap();
    let (line, _) = line_of(field.flesh(), &map, def);
    let mut lab = Labeller::of(field.flesh(), &line).unwrap();
    assert_eq!(lab.mark(&s), Mark::Joint { joined_outside: false }, "knee_l k1 at −127.0 mm");
    let x = f32s(s.x);
    let mut kept = |delta: f64| lab.rules.iter_mut().map(|r| r.label(x, delta)).find(|l| l.whose != Whose::Another).unwrap();
    let (fine, coarse) = (kept(LABEL_DELTA), kept(1e-3));
    let outside = lab.bones.binary_search(&field.flesh().part_bone(coarse.part)).is_err();
    assert_eq!((fine.whose, coarse.whose, outside), (Whose::Own, Whose::Joined, true), "the kept labels at 1 µm and at 1 mm");
}

/// A bone of `S` with no label rule (item 2c-2's fix round; the coder's doubt, the review
/// rev-cutis/5): a body made through `caro`'s public builder, a thigh with flesh of its own and a
/// shin with no sections carrying only a swell, mapped to `thigh_l` and `shin_l` and read at
/// `knee_l` on the median man's rig, is refused `NoRule` naming the shin (bone 1) before any
/// sample is read; never read on the thigh's rule alone. (`widths` needs a person, and no person
/// has such a bone: the joint's reading is called directly.) Seed: the bone skipped (the joint
/// reads on).
#[test]
fn a_bone_of_s_with_no_label_rule_refuses_the_joint() {
    let rod = |head: [f32; 3], tail: [f32; 3], sections: Vec<[f32; 3]>| crate::caro::Bone { head, tail, side: None, square: 2.0, sections, forms: Vec::new() };
    let man = median(Sex::Male);
    let rig = figure::bones(man.body(), &man.shaping);
    let def = JOINTS.iter().find(|d| d.name == "knee_l").unwrap();
    let bones = [rod([0.1, 0.9, 0.0], [0.1, 0.5, 0.0], vec![[0.0, 0.07, 0.07], [1.0, 0.05, 0.05]]), rod([0.1, 0.5, 0.0], [0.1, 0.1, 0.0], Vec::new())];
    let swells = [crate::caro::Swell { bone: 1, at: [0.5, 0.0, 0.0], radii: [0.2, 0.05, 0.05] }];
    let flesh = Flesh::new(&bones, &swells, 0.02, 0.05).unwrap();
    let map = [rig_index("thigh_l").unwrap(), rig_index("shin_l").unwrap()];
    let refused = Refused::NoRule { joint: "knee_l", bone: 1 };
    assert_eq!(read_joint(&flesh, &map, &rig, def).err(), Some(refused.clone()));
    assert_eq!(joint_width(&man, &flesh, &map, &rig, def).err(), Some(refused.clone()));
    assert_eq!(refused.to_string(), "junctura: knee_l: bone 1 of S has no flesh of its own (no label rule), so the joint's samples cannot be labelled");
}

/// Test (xi) of item 2c-2 (the review rev-cutx/2's finding 1; FABRICA J2): the round limb of 40 mm
/// at 90 degrees, `U − V = max(0.5 y, −30 mm)` but −8 and +8 mm at −95.0 and −94.5 mm, with the
/// sample at −60 mm dropped: C1 on `L` fails at the pair at −94.75 mm up past the cap, so the
/// direction is refused `PastCap`, as is the same line with nothing dropped. Seed: C1, `H_k` and
/// `δ` read on the consecutive samples about the joint only (the dropped line's `κ_j` is then
/// 21.000 mm, and the gap refuses it `RunEnds { dropped }`, not `PastCap`).
#[test]
fn a_dropped_sample_does_not_hide_the_pairs_beyond_it() {
    let t = |j: i32| match j {
        -190 => -0.008,
        -189 => 0.008,
        _ => (0.5 * f64::from(j) * STEP).max(-0.03),
    };
    let line = |dropped: &[i32]| (-SAMPLES_EACH_SIDE..=SAMPLES_EACH_SIDE).filter(|j| !dropped.contains(j)).map(|j| sample(j, 0.04, t(j))).collect::<Vec<_>>();
    for dropped in [&[-120][..], &[]] {
        let r = read_lines([line(dropped)], by_hand, (1.0, 1.0), RIGHT, 1.0, CAP).result.map(|r| r.0);
        assert!(matches!(r, Err(NotRead::PastCap { .. })), "dropped {dropped:?}: {r:?}");
    }
}

/// The joint's counts (item 2c-2), taken in its window at `κ_j` on each whole line and summed over
/// its directions. Two directions, chord margin 8 mm (`κ_j` about 10 mm): the plain limb of 2 mm
/// with the samples at −5.0 mm (in the ramp) and +15.0 mm (outside the window) joined with a part
/// outside `S`, and the sample at +9.0 mm another's (in the ramp: it cuts `L` and refuses the
/// joint, and is counted); and the two-interval line, whose `H_k` above C2 has more than one
/// interval. Seeds: another's never counted; the window left out (every sample counted); the
/// split directions never counted.
#[test]
fn the_joints_counts_are_taken_in_its_window() {
    let mut plain = marked(limb(0.002, -40..=40, &[]), &[18]);
    for s in plain.iter_mut().filter(|s| [-10, 30].contains(&s.j)) {
        s.mark = Mark::Joint { joined_outside: true };
    }
    let r = read_lines([plain, two_intervals(&[])], by_hand, (8.0, 8.0), RIGHT, 1.0, CAP);
    assert_eq!(r.result.as_ref().map(|r| r.0), Err(&NotRead::RunEnds { k: 0, y: 17.0 * STEP, why: Why::Another }));
    assert_eq!(r.counts, Some(Counts { c1_split_directions: 1, another_in_window: 1, joined_least_outside_in_window: 1, fallback_by_c2: false }));
}
