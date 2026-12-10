//! Build item 2's tests (FABRICA.md, "The skin bound to the bones, derived", section 5): the
//! map; the median man's and woman's widths read beside the probe's and pinned as measured, with
//! each direction's C2 margin; the joints not read named with reason and estimate; the forty
//! bodies pinned; the influence count of section 2 (6) on the median two and the forty, pinned;
//! the item's two seeded faults seen failing.
//!
//! Pins are the measured values in micrometres (widths) and millionths (`τ`, denominators): the
//! reading is a deterministic function of the body (fixed samples, `f64`, the field's `f32`
//! from `dmath`). A pin that moves fails until it is moved on purpose; a read width more than
//! 0.5 mm from the probe's is reported to the lead (FABRICA section 5, item 2), never tuned.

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

/// Every read joint read, every other named as an estimate with its reason.
fn assert_named(label: &str, w: &Widths) {
    for name in READ {
        let j = w.joint(name).unwrap();
        assert!(j.read(), "{label}: {name} not read: {:?}", j.status);
        for (k, parent, child) in j.c2_margins() {
            assert!(parent >= 0.0 && child >= 0.0, "{label}: {name} direction {k}: C2's margin {parent} / {child}");
        }
    }
    for name in ESTIMATED {
        let j = w.joint(name).unwrap();
        let Status::Estimate { why, refused, radius, from } = &j.status else { panic!("{label}: {name} read") };
        assert!(why.starts_with("not read") && !from.is_empty() && refused.is_none(), "{label}: {name}: {why} / {from}");
        assert_eq!(j.width, rho(j.def.bend_deg).unwrap() * radius, "{label}: {name}: rho(theta) r");
    }
    assert_eq!(w.joints.len(), READ.len() + ESTIMATED.len());
}

fn print_widths(label: &str, w: &Widths) -> String {
    let mut s = format!("== {label}\n");
    for j in &w.joints {
        match &j.status {
            Status::Read { directions, greatest, chord, lips } => {
                s += &format!("{:<12} read {:7.3} mm (greatest of eight {:7.3}, chord margin {:6.3}, L_U {:.2} L_V {:.2})\n", j.def.name, j.width * 1e3, greatest * 1e3, chord * 1e3, lips.0, lips.1);
                for d in directions {
                    s += &format!(
                        "   k{} r {:6.1} crossing {:+7.2}/{:+7.2} C2 {:6.2}/{:6.2} width {:6.2} delta {:.3} samples {} | C2 margin {:6.2}/{:6.2}\n",
                        d.k,
                        d.radius * 1e3,
                        d.crossing.0 * 1e3,
                        d.crossing.1 * 1e3,
                        d.c2.0 * 1e3,
                        d.c2.1 * 1e3,
                        d.width * 1e3,
                        d.delta * 1e3,
                        d.samples,
                        (j.width - d.c2.0) * 1e3,
                        (j.width - d.c2.1) * 1e3
                    );
                }
            }
            Status::Estimate { why, radius, from, .. } => {
                s += &format!("{:<12} estimate {:7.3} mm = rho({}) x {:.2} mm ({from}); {why}\n", j.def.name, j.width * 1e3, j.def.bend_deg, radius * 1e3);
            }
        }
    }
    s
}

/// The median man's and woman's pins: the read joints' greatest of eight (before the chord
/// margin, the probe's measure) and chord margins, µm; then [`Row`].
/// Measured 2026-12-10: every read width within 0.05 mm of the probe's before the chord margin
/// (man 29.675, 22.037, 7.729; woman 30.298, 18.577, 6.795 mm), and no vertex of either mesh with
/// five or more weights before reduction (at most four; nothing reduced, no `0/0`).
const MEDIAN: [([i64; 6], [i64; 6], Row); 2] = [
    (
        [29675, 29675, 22037, 22037, 7729, 7729],
        [1632, 1632, 1344, 1344, 1300, 1300],
        ([31307, 31307, 23382, 23382, 9029, 9029], [41212, 41212, 23610, 23610, 14200, 12591, 6258, 5396, 7067, 7067], [10558, 0, 4, 0, -1, 0]),
    ),
    (
        [30298, 30298, 18577, 18577, 6795, 6795],
        [1685, 1685, 1297, 1297, 1285, 1285],
        ([31984, 31984, 19874, 19874, 8080, 8080], [40619, 40619, 20145, 20145, 13045, 11716, 5345, 4475, 6336, 6336], [9012, 0, 4, 0, -1, 0]),
    ),
];

/// [`MEDIAN`]'s index of each of the median two.
const MEDIAN_TWO: [(usize, Sex); 2] = [(0, Sex::Male), (1, Sex::Female)];

fn median_pins(sex: Sex, at: usize) {
    let man = median(sex);
    let (w, row) = row_of(&man);
    let label = sex.name();
    println!("{}", print_widths(label, &w));
    assert_named(label, &w);
    let part = |name: &str| match &w.joint(name).unwrap().status {
        Status::Read { greatest, chord, .. } => (um(*greatest), um(*chord)),
        Status::Estimate { .. } => (-1, -1),
    };
    let greatest = READ.map(|n| part(n).0);
    let chord = READ.map(|n| part(n).1);
    for (i, joint) in ["knee", "elbow", "wrist"].iter().enumerate() {
        let read = greatest[2 * i] as f64 / 1e3;
        let probe = PROBE[at][i];
        let off = read - probe;
        let far = if off.abs() > 0.5 { " MORE THAN 0.5 mm FROM THE PROBE: report it" } else { "" };
        println!("{label} {joint}: read {read:.3} mm (greatest of eight), probe {probe} mm, {off:+.3}{far}; with the chord margin {:.3} mm", w.joint(READ[2 * i]).unwrap().width * 1e3);
    }
    println!("{label}: nodes {:?} mm; C = {:?} a metre", w.nodes.iter().map(|x| dmath::round_f64(x * 1e4) / 10.0).collect::<Vec<_>>(), w.tree().unwrap().values_bound(&w.map).unwrap());
    println!("{label}: influences {:?}", row.2);
    let got = (greatest, chord, row);
    println!("{label} pins: {got:?}");
    assert_eq!(got, MEDIAN[at], "{label}: the pins moved");
    // Jumps (measured 2026-12-10): none on the man; on the woman each wrist's line jumps in two
    // directions, outside the reading's window (their chord margins are of 0.5 mm steps).
    let field = man.field().unwrap();
    for name in READ {
        let j = w.joint(name).unwrap();
        if let Status::Read { directions, .. } = &j.status {
            if directions.iter().any(|d| d.longest_anywhere > JUMP) {
                print_jumps(label, &man, &field, &j.def);
            }
        }
    }
    assert_eq!(jumps(&w), [[0; 6], [0, 0, 0, 0, 2, 2]][at], "{label}: the jumps moved");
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
/// first direction (section 2's table: "no crossing on one"), and is named so.
#[test]
fn a_joint_the_reading_cannot_read_is_named_with_its_refusal() {
    let man = median(Sex::Male);
    let field = man.field().unwrap();
    let map = rig_map(&field).unwrap();
    let rig = figure::bones(man.body(), &man.shaping);
    let hip = JointDef { how: How::Read, why_not: "", ..JOINTS[6] };
    let j = joint_width(&man, field.flesh(), &map, &rig, &hip).unwrap();
    let Status::Estimate { why, refused, radius, .. } = &j.status else { panic!("the hip read: {:?}", j.status) };
    println!("{why}; estimate {:.3} mm", j.width * 1e3);
    assert_eq!(refused, &Some(NotRead::NoCrossing { k: 0 }));
    assert!(why.starts_with("not read: no crossing in direction 0"), "{why}");
    assert_eq!(j.width, rho(90.0).unwrap() * radius);
}

/// The answer names every joint, read or estimate, with its width; bounded.
#[test]
fn the_answer_names_the_estimates() {
    let man = median(Sex::Male);
    let w = widths(&man, &man.field().unwrap()).unwrap();
    let a = w.answer();
    let text = a.to_string();
    assert!(text.len() < 16_384, "{} bytes", text.len());
    let joints = a.get("joints").and_then(|j| j.as_array()).unwrap();
    assert_eq!(joints.len(), 16);
    for j in joints {
        let name = j.get("joint").and_then(|n| n.as_str()).unwrap();
        let read = j.get("read").and_then(|r| r.as_bool()).unwrap();
        assert_eq!(read, READ.contains(&name), "{name}");
        if !read {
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
        let pinned = (MEDIAN[at].0[0], MEDIAN[at].2.0[0]);
        assert_eq!(knee_under(sex, Faults::default()), pinned, "{}: the knee unseeded", sex.name());
        let seeded = knee_under(sex, Faults { crossing_r_tan: true, ..Faults::default() });
        println!("{}: knee pinned {pinned:?}, crossing at r tan(theta/2) {seeded:?}", sex.name());
        assert_ne!(seeded.1, pinned.1, "{}: the seed was not seen", sex.name());
    }
}

/// Seeded fault (FABRICA section 5, item 2): C2 on one side only (the child's): the knee's width
/// falls below the probe's.
#[test]
fn seed_one_side_of_c2_drops_the_knee_below_the_probe() {
    for (at, sex) in MEDIAN_TWO {
        let (greatest, _) = knee_under(sex, Faults { c2_one_side: true, ..Faults::default() });
        println!("{}: knee with C2 on one side {greatest} um, probe {} mm", sex.name(), PROBE[at][0]);
        assert!((greatest as f64) < PROBE[at][0] * 1e3 - 50.0, "{}: {greatest}", sex.name());
        assert_ne!(greatest, MEDIAN[at].0[0]);
    }
}

/// The forty bodies' pins ([`Row`]), by body (`facies::tests::forty`'s draw).
/// Measured 2026-12-10. Body 18's elbows (401.562 mm) are a finding, not a width: see
/// [`body_18s_elbow_line_jumps_to_another_surface`]. No body has a vertex with five or more
/// weights before reduction.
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
    ([35467, 35467, 401562, 401562, 7951, 7951], [45178, 45178, 22907, 22907, 14804, 12407, 5346, 4639, 6221, 6221], [8570, 0, 4, 0, -1, 0]),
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

/// What the jump count takes as a jump: two consecutive samples of a read joint's line (one step
/// of 0.5 mm apart in `y`, neither dropped) whose surface points are more than 5 mm apart, ten
/// times the samples' step. A line that stays on one surface steps 0.50 to 1.13 mm on the median
/// two and the forty; body 18's elbow steps about 111 mm.
const JUMP: f64 = 0.005;

/// Per read joint ([`READ`]'s order), how many of its eight directions have a jump ([`JUMP`]).
fn jumps(w: &Widths) -> [i64; 6] {
    READ.map(|n| match &w.joint(n).unwrap().status {
        Status::Read { directions, .. } => directions.iter().filter(|d| d.longest_anywhere > JUMP).count() as i64,
        Status::Estimate { .. } => -1,
    })
}

/// The forty's jump counts ([`jumps`]), by body, measured 2026-12-10: body 18's elbows (two
/// directions each, inside the reading's window: [`body_18s_elbow_reads_401_562_mm_a_known_fault`]),
/// and the wrists of fifteen bodies (two directions each, outside the window: their widths'
/// chord margins are of 0.5 mm steps). Pinned: a count that moves fails.
const FORTY_JUMPS: [[i64; 6]; 40] = {
    let mut j = [[0; 6]; 40];
    let wrists = [1, 7, 8, 15, 21, 22, 24, 25, 26, 30, 32, 34, 36, 37, 39];
    let mut i = 0;
    while i < wrists.len() {
        j[wrists[i]] = [0, 0, 0, 0, 2, 2];
        i += 1;
    }
    j[18] = [0, 0, 2, 2, 0, 0];
    j
};

fn forty_from(first: usize) {
    let bodies = crate::homo::facies::tests::forty();
    let mut moved = Vec::new();
    for (k, (name, man)) in bodies.iter().enumerate().skip(first).take(5) {
        let (w, row) = row_of(man);
        assert_named(name, &w);
        for pair in READ.chunks(2) {
            println!("{name}: {} {:.3} / {} {:.3} mm", pair[0], w.joint(pair[0]).unwrap().width * 1e3, pair[1], w.joint(pair[1]).unwrap().width * 1e3);
        }
        if row != FORTY[k] {
            moved.push(format!("    {row:?}, // {k}"));
        }
        let jumped = jumps(&w);
        println!("{name}: directions with a jump, by read joint {jumped:?}");
        // Only body 18's elbows jump inside the window the reading uses.
        for n in READ {
            if let Status::Read { directions, .. } = &w.joint(n).unwrap().status {
                for d in directions {
                    assert_eq!(d.delta > JUMP, k == 18 && n.starts_with("elbow") && d.longest_anywhere > JUMP, "{name}: {n} direction {}: a jump in the window", d.k);
                }
            }
        }
        if jumped != FORTY_JUMPS[k] {
            moved.push(format!("    jumps {jumped:?}, // {k}"));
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

/// Every jump ([`JUMP`]) on a joint's eight lines: the direction and the two samples either side,
/// each with whose surface it is on (`nervus::cujus` with the child bone's rule, the part it names,
/// and the part read least by `F`), printed.
fn print_jumps(label: &str, man: &Homo, field: &Field, def: &JointDef) -> Vec<usize> {
    let flesh = field.flesh();
    let map = rig_map(field).unwrap();
    let rig = figure::bones(man.body(), &man.shaping);
    let (line, _) = line_of(flesh, &map, def);
    let (p, d, dirs) = line_frame(&rig, def);
    let child = field.names.iter().position(|n| n == def.child).unwrap();
    let mut rule = crate::nervus::cujus::Rule::of(flesh, child).unwrap();
    let bone_of = |i: usize| field.names[flesh.part_data(i).bone].clone();
    let least = |x: D3| {
        let v = flesh.part_values(f32s(x));
        bone_of(v.iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0)
    };
    let mut jumped = Vec::new();
    for (k, &n) in dirs.iter().enumerate() {
        let samples = line.samples(p, d, n);
        for q in samples.windows(2).filter(|q| q[1].j - q[0].j == 1 && norm(sub(q[1].x, q[0].x)) > JUMP) {
            jumped.push(k);
            println!("{label}: {} direction {k}: a step of {:.1} mm", def.name, norm(sub(q[1].x, q[0].x)) * 1e3);
            for s in q {
                let l = rule.label(f32s(s.x), 1e-6);
                println!(
                    "    y {:+.1} mm, a {:.2} mm, at ({:.2}, {:.2}, {:.2}) mm: cujus ({}'s rule) {:?} naming {}; least part {}",
                    s.y() * 1e3,
                    s.a * 1e3,
                    s.x[0] * 1e3,
                    s.x[1] * 1e3,
                    s.x[2] * 1e3,
                    def.child,
                    l.whose,
                    bone_of(l.part),
                    least(s.x)
                );
            }
        }
    }
    jumped
}

/// **A known fault, held by a test** (the lead's decision of 2026-12-10: no rule is added; a jump
/// of the read line to another surface is a text item of the lead's, reviewed before it is
/// coded). Body 18 of the forty (a woman of 1.479 m, build +2.20, shoulders −3): in directions 1
/// and 7 of the left elbow's line (3 and 5 of the right's, its mirror: left `k` is right `4 − k`)
/// the surface point passes to another surface between two consecutive samples (a step of about
/// 111 mm), inside the window the reading uses. FABRICA section 2's step 1 names only dropped
/// samples as gaps, so the reading goes on: C1 asks 117.1 mm on that step, and the chord margin
/// `(L_U + L_V) δ` with δ the step adds 284.4 mm, for a width of **401.562 mm**, pinned exactly:
/// the test fails when it moves, up or down. Every other direction reads 20.6 mm, as the other
/// bodies' elbows do. It prints the samples either side of each jump and whose surface each is on.
#[test]
fn body_18s_elbow_reads_401_562_mm_a_known_fault() {
    let bodies = crate::homo::facies::tests::forty();
    let (name, man) = &bodies[18];
    let field = man.field().unwrap();
    let flesh = field.flesh();
    let map = rig_map(&field).unwrap();
    let rig = figure::bones(man.body(), &man.shaping);
    for (at, elbow, jumping) in [(2, &JOINTS[2], [1, 7]), (3, &JOINTS[3], [3, 5])] {
        let j = joint_width(man, flesh, &map, &rig, elbow).unwrap();
        let Status::Read { directions, greatest, chord, .. } = &j.status else { panic!("{name}: {} not read", elbow.name) };
        println!("{name}: {} {:.3} mm, greatest of eight {:.3}, chord margin {:.3}", elbow.name, j.width * 1e3, greatest * 1e3, chord * 1e3);
        assert_eq!((um(j.width), um(*greatest), um(*chord)), (401_562, 117_147, 284_415), "{name}: {}: the known fault moved", elbow.name);
        assert_eq!(um(j.width), FORTY[18].0[at]);
        for d in directions {
            println!("  k{} width {:.2} mm delta {:.3} mm longest step {:.3} mm", d.k, d.width * 1e3, d.delta * 1e3, d.longest_anywhere * 1e3);
            assert_eq!(d.longest_anywhere > JUMP, jumping.contains(&d.k), "{name}: {} direction {}", elbow.name, d.k);
            assert_eq!(d.delta > JUMP, jumping.contains(&d.k), "{name}: {} direction {}: the jump in the window", elbow.name, d.k);
        }
        assert_eq!(print_jumps(name, man, &field, elbow), jumping.to_vec());
    }
}
