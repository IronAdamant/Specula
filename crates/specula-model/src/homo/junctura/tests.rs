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

/// Every read joint read but those `flagged` (marked suspect, [`Suspect`], and fallen back to
/// the estimate), every other named as an estimate with its reason.
fn assert_named(label: &str, w: &Widths, flagged: &[&str]) {
    for name in READ {
        let j = w.joint(name).unwrap();
        if flagged.contains(&name) {
            let Status::Estimate { why, refused, suspect: Some(s), radius, .. } = &j.status else { panic!("{label}: {name} not marked: {:?}", j.status) };
            assert!(!j.read() && refused.is_none() && !s.flags.is_empty(), "{label}: {name}");
            assert!(why.starts_with("not read: the reading is suspect: "), "{label}: {name}: {why}");
            assert_eq!(j.width, rho(j.def.bend_deg).unwrap() * radius, "{label}: {name}: the fallback, rho(theta) r");
            continue;
        }
        assert!(j.read(), "{label}: {name} not read: {:?}", j.status);
        for (k, parent, child) in j.c2_margins() {
            assert!(parent >= 0.0 && child >= 0.0, "{label}: {name} direction {k}: C2's margin {parent} / {child}");
        }
    }
    for name in ESTIMATED {
        let j = w.joint(name).unwrap();
        let Status::Estimate { why, refused, suspect, radius, from } = &j.status else { panic!("{label}: {name} read") };
        assert!(why.starts_with("not read") && !from.is_empty() && refused.is_none() && suspect.is_none(), "{label}: {name}: {why} / {from}");
        assert_eq!(j.width, rho(j.def.bend_deg).unwrap() * radius, "{label}: {name}: rho(theta) r");
    }
    assert_eq!(w.joints.len(), READ.len() + ESTIMATED.len());
}

/// A flag as the pins write it: its name, its direction or −1, its two numbers in µm.
type Flag = (&'static str, i64, i64, i64);

/// The joints whose reading completed and was marked suspect, each with its flags ([`Flag`]).
fn flagged(w: &Widths) -> Vec<(&'static str, Vec<Flag>)> {
    w.joints
        .iter()
        .filter_map(|j| {
            j.suspect().map(|s| {
                let flags = s
                    .flags
                    .iter()
                    .map(|f| match f {
                        Suspect::PastCap { width, cap } => (f.name(), -1, um(*width), um(*cap)),
                        Suspect::NotLeast { k, found, least } => (f.name(), *k as i64, um(*found), um(*least)),
                    })
                    .collect();
                (j.def.name, flags)
            })
        })
        .collect()
}

fn print_widths(label: &str, w: &Widths) -> String {
    let mut s = format!("== {label}\n");
    for j in &w.joints {
        match &j.status {
            Status::Read { directions, greatest, chord, lips, delta } => {
                s += &format!("{:<12} read {:7.3} mm (greatest of eight {:7.3}, chord margin {:6.3}, delta {:.4}, L_U {:.2} L_V {:.2})\n", j.def.name, j.width * 1e3, greatest * 1e3, chord * 1e3, delta * 1e3, lips.0, lips.1);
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
                if let Some(sus) = j.suspect() {
                    s += &format!("   suspect reading: {:.3} mm (greatest {:.3}, chord {:.3}, delta {:.4})\n", sus.width * 1e3, sus.greatest * 1e3, sus.chord * 1e3, sus.delta * 1e3);
                }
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
    println!("{label}: flagged {:?}", flagged(&w));
    assert_named(label, &w, &[]);
    assert_eq!(flagged(&w), [], "{label}: a reading marked suspect");
    assert_mirrored(label, &w);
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
    // Jumps (measured 2026-12-10): none at the knees and the elbows of either; the wrists' longest
    // step is pinned as a value ([`JUMP`]: no threshold there is a property of the bodies).
    let field = man.field().unwrap();
    for name in &READ[..4] {
        let j = w.joint(name).unwrap();
        if j.directions().unwrap().iter().any(|d| d.longest_anywhere > JUMP) {
            print_jumps(label, &man, &field, &j.def);
        }
    }
    println!("{label}: the wrists' longest step {} um", wrist_step(&w));
    assert_eq!(jumps(&w), [0; 4], "{label}: the jumps moved");
    assert_eq!(wrist_step(&w), MEDIAN_WRIST_STEP[at], "{label}: the wrists' longest step moved");
}

/// The median two's wrists' longest step anywhere on their lines ([`wrist_step`]), µm.
const MEDIAN_WRIST_STEP: [i64; 2] = [4228, 6963];

/// The right side's readings under the mirror (FABRICA section 2, step 1): the right's direction
/// `k` reads what the left's `4 − k` does, direction by direction (each direction's width and its
/// radius `a(0)`, µm). This does not hold the right's labels: the limbs' readings of the median
/// two are symmetric under `k → −k` and `k → k + 4` (measured 2026-12-10: their sections are
/// centred on the axis and symmetric both ways), so a right frame with `s₂` turned reads the same
/// numbers. The labels are held on the frame itself
/// ([`the_right_sides_directions_are_the_lefts_mirrored`]).
fn assert_mirrored(label: &str, w: &Widths) {
    let at = |ds: &[Direction], k: usize| {
        let d = ds.iter().find(|d| d.k == k % DIRECTIONS).unwrap();
        (um(d.width), um(d.radius))
    };
    for pair in READ.chunks(2) {
        let (l, r) = (w.joint(pair[0]).unwrap().directions().unwrap(), w.joint(pair[1]).unwrap().directions().unwrap());
        for k in 0..DIRECTIONS {
            assert_eq!(at(r, k), at(l, 12 - k), "{label}: {} direction {k} is not the mirror of {}'s {}", pair[1], pair[0], (12 - k) % 8);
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
        assert_eq!(j.get("delta_mm").and_then(|d| d.as_f64()).is_some(), read, "{name}: delta in a read joint's answer");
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
/// Measured 2026-12-10. Body 18's elbows (16.757 mm) are the estimate `ρ(90°) r`: their reading
/// (401.562 mm) is marked suspect and not used ([`body_18s_elbows_are_marked_suspect_and_take_the_estimate`]).
/// No body has a vertex with five or more weights before reduction.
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
    ([35467, 35467, 16757, 16757, 7951, 7951], [45178, 45178, 22907, 22907, 14804, 12407, 5346, 4639, 6221, 6221], [8570, 0, 4, 0, -1, 0]),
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

/// What the knees' and elbows' jump count takes as a jump: two consecutive samples of a read
/// joint's line (one step of 0.5 mm apart in `y`, neither dropped) whose surface points are more
/// than 5 mm apart, ten times the samples' step. At the knees and the elbows of the median two
/// and the forty the longest step is under 5 mm but on body 18's elbows, which step 110.657 mm
/// (the line passes to the chest between two samples). **Not used at the wrists:** their longest
/// steps (at the fingertip's end, outside the reading's window) run from 0.661 to 7.861 mm over
/// the forty (the median man's 4.228 mm), with no break at 5 mm (body 31's 4.996 mm and body 1's
/// 5.001 mm fall either side of it), so a threshold there is not a property of the bodies, and
/// the wrists' longest step is pinned as a value ([`FORTY_WRIST_STEP`],
/// [`the_wrists_longest_steps_have_no_break_at_the_jump_threshold`]).
const JUMP: f64 = 0.005;

/// Per read knee and elbow ([`READ`]'s first four), how many of its eight directions have a jump
/// ([`JUMP`]), on the joint's reading (read, or marked suspect); −1 for a reading not kept.
fn jumps(w: &Widths) -> [i64; 4] {
    [READ[0], READ[1], READ[2], READ[3]].map(|n| w.joint(n).unwrap().directions().map_or(-1, |ds| ds.iter().filter(|d| d.longest_anywhere > JUMP).count() as i64))
}

/// The wrists' longest step between consecutive surface points anywhere on their lines (the
/// greater of the two wrists' eight directions), µm.
fn wrist_step(w: &Widths) -> i64 {
    um([READ[4], READ[5]].iter().flat_map(|n| w.joint(n).unwrap().directions().unwrap()).map(|d| d.longest_anywhere).fold(0.0, f64::max))
}

/// The forty's knee and elbow jump counts ([`jumps`]), by body, measured 2026-12-10: body 18's
/// elbows only (two directions each, inside the reading's window:
/// [`body_18s_elbows_are_marked_suspect_and_take_the_estimate`]). Pinned: a count that moves fails.
const FORTY_JUMPS: [[i64; 4]; 40] = {
    let mut j = [[0; 4]; 40];
    j[18] = [0, 0, 2, 2];
    j
};

/// The forty's wrists' longest steps ([`wrist_step`]), by body, µm, measured 2026-12-10.
const FORTY_WRIST_STEP: [i64; 40] = [
    4430, 5001, 3859, 4275, 4203, 4690, 3962, 5473, 5002, 4246, 4142, 2001, 4509, 4237, 4269, 7399, 4681, 1891, 3727, 3805, 4898, 5002, 5548, 1791, 5224, 7861, 6026, 4077, 4295, 840,
    6898, 4996, 5761, 4321, 6800, 661, 6422, 5443, 4230, 5505,
];

/// The forty's marked readings ([`flagged`]): body 18's two elbows, and no other joint of the
/// forty (measured 2026-12-10).
fn forty_flagged(k: usize) -> &'static [&'static str] {
    if k == 18 { &["elbow_l", "elbow_r"] } else { &[] }
}

fn forty_from(first: usize) {
    let bodies = crate::homo::facies::tests::forty();
    let mut moved = Vec::new();
    for (k, (name, man)) in bodies.iter().enumerate().skip(first).take(5) {
        let (w, row) = row_of(man);
        let marked = flagged(&w);
        println!("{name}: flagged {marked:?}");
        let names: Vec<&str> = marked.iter().map(|m| m.0).collect();
        if names != forty_flagged(k) {
            moved.push(format!("    flagged {marked:?}, // {k}"));
        }
        assert_named(name, &w, &names);
        for pair in READ.chunks(2) {
            println!("{name}: {} {:.3} / {} {:.3} mm", pair[0], w.joint(pair[0]).unwrap().width * 1e3, pair[1], w.joint(pair[1]).unwrap().width * 1e3);
        }
        if row != FORTY[k] {
            moved.push(format!("    {row:?}, // {k}"));
        }
        let jumped = jumps(&w);
        println!("{name}: directions with a jump, knees and elbows {jumped:?}; the wrists' longest step {} um", wrist_step(&w));
        // Only body 18's elbows jump inside the window the reading uses.
        for n in READ {
            for d in w.joint(n).unwrap().directions().unwrap() {
                assert_eq!(d.delta > JUMP, k == 18 && n.starts_with("elbow") && d.longest_anywhere > JUMP, "{name}: {n} direction {}: a jump in the window", d.k);
            }
        }
        if jumped != FORTY_JUMPS[k] {
            moved.push(format!("    jumps {jumped:?}, // {k}"));
        }
        if wrist_step(&w) != FORTY_WRIST_STEP[k] {
            moved.push(format!("    wrist step {}, // {k}", wrist_step(&w)));
        }
    }
    assert!(moved.is_empty(), "the forty's pins moved from {first}:\n{}", moved.join("\n"));
}

/// The forty's wrists' longest steps ([`FORTY_WRIST_STEP`], measured 2026-12-10): from 0.661 mm
/// (body 35) to 7.861 mm (body 25), and **no break at 5 mm**: [`JUMP`]'s threshold falls between
/// body 31's 4.996 mm and body 1's 5.001 mm, 5 µm apart, with 5.002 mm twice beside them. The one
/// wide gap of the forty (2.001 to 3.727 mm) is far from it. No field is read.
#[test]
fn the_wrists_longest_steps_have_no_break_at_the_jump_threshold() {
    let mut steps = FORTY_WRIST_STEP;
    steps.sort_unstable();
    let gap = steps.windows(2).map(|p| (p[1] - p[0], p[0], p[1])).max().unwrap();
    let over = steps.iter().position(|&s| s as f64 > JUMP * 1e6).unwrap();
    let either_side = (steps[over - 1], steps[over]);
    println!("the wrists' longest steps: {steps:?}; the greatest gap {gap:?}; either side of 5 mm {either_side:?}");
    assert_eq!((steps[0], steps[39]), (661, 7861), "the wrists' least and greatest longest step moved");
    assert_eq!(gap, (1726, 2001, 3727), "the greatest gap moved");
    assert_eq!(either_side, (4996, 5001), "the steps either side of 5 mm moved");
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

/// What body 18's elbows' marked readings carry ([`flagged`]), the left's then the right's,
/// measured 2026-12-10: past the cap at 401.562 mm, and in each of the two directions whose line
/// jumps, the bisection's 117.147 mm against the least grid width at which C1 holds.
const BODY_18_FLAGS: [[Flag; 3]; 2] = [
    [("past_cap", -1, 401_562, 400_000), ("not_least", 1, 117_147, 20_636), ("not_least", 7, 117_147, 20_636)],
    [("past_cap", -1, 401_562, 400_000), ("not_least", 3, 117_147, 20_636), ("not_least", 5, 117_147, 20_636)],
];

/// **A known fault, marked and not mended** (the lead's decisions of 2026-12-10: no rule is
/// added; the reading is marked suspect and its width is not used). Body 18 of the forty (a woman
/// of 1.479 m, build +2.20, shoulders −3): in directions 1 and 7 of the left elbow's line (3 and
/// 5 of the right's, its mirror: left `k` is right `4 − k`) the surface point passes to another
/// surface (the chest) between two consecutive samples, a step of 110.657 mm, inside the window
/// the reading uses. On those lines C1 is **not monotone in `κ`**: it holds at 20.636 mm (as in
/// the other six directions, and as every other body's elbows read), fails just under 117.147 mm
/// and holds again there, and the 40 bisections in `[κ_C2, 0.4 m]` land on the upper width. So
/// the result depends on the cap (review rev-cutis/2's seed 6: with a cap of 0.8 m the same
/// lines read 20.636 mm and the joint 21.930 mm), and the jump enters the chord margin's window
/// only because the width landed high: the ramp at 117.147 mm reaches the jump, and `δ` the step
/// makes the margin `(L_U + L_V) δ` 284.415 mm, for 401.562 mm in all. FABRICA section 2's step 1
/// names only dropped samples as gaps and its step 4 does not show C1 monotone; the rule for a
/// line that jumps and for a C1 that is not monotone is a text item being written (the lead's),
/// and this lane marks and does not mend: both elbows carry [`Suspect::PastCap`] and
/// [`Suspect::NotLeast`] in the jumping directions ([`BODY_18_FLAGS`]), are not read, and take
/// the estimate a failed reading takes (`ρ(90°) r` of the upper arm's last station), in `nodes`,
/// in the tree and in the answer. It prints the samples either side of each jump and whose
/// surface each is on.
#[test]
fn body_18s_elbows_are_marked_suspect_and_take_the_estimate() {
    let bodies = crate::homo::facies::tests::forty();
    let (name, man) = &bodies[18];
    let field = man.field().unwrap();
    let w = widths(man, &field).unwrap();
    let marked = flagged(&w);
    println!("{name}: flagged {marked:?}");
    assert_eq!(marked.iter().map(|m| m.0).collect::<Vec<_>>(), ["elbow_l", "elbow_r"], "{name}: the joints marked");
    let answer = w.answer();
    let joints = answer.get("joints").and_then(|j| j.as_array()).unwrap();
    for (at, (side, jumping)) in [("l", [1, 7]), ("r", [3, 5])].into_iter().enumerate() {
        let elbow = format!("elbow_{side}");
        let j = w.joint(&elbow).unwrap();
        let Status::Estimate { why, refused, suspect: Some(s), radius, from } = &j.status else { panic!("{name}: {elbow} not marked: {:?}", j.status) };
        println!("{name}: {elbow}: {why}; estimate {:.3} mm (rho(90) x {:.3} mm, {from})", j.width * 1e3, radius * 1e3);
        println!("{name}: {elbow}: the reading {:.3} mm, greatest of eight {:.3}, chord margin {:.3}, delta {:.3}", s.width * 1e3, s.greatest * 1e3, s.chord * 1e3, s.delta * 1e3);
        assert!(!j.read() && refused.is_none(), "{name}: {elbow}");
        assert_eq!((um(s.width), um(s.greatest), um(s.chord), um(s.delta)), (401_562, 117_147, 284_415, 110_657), "{name}: {elbow}: the reading moved");
        assert_eq!(marked[at].1, BODY_18_FLAGS[at], "{name}: {elbow}: the flags moved");
        // The fallback: the same estimate a failed reading takes, in the joint, the node and the tree.
        assert_eq!(j.width, rho(90.0).unwrap() * radius, "{name}: {elbow}: rho(theta) r");
        assert!(from.starts_with("the greater half size of upperarm_l's station"), "{from}");
        assert!(why.starts_with("not read: the reading is suspect: past the cap: the width read, 401.562 mm"), "{why}");
        assert_eq!(um(j.width), FORTY[18].0[2 + at]);
        assert_eq!(w.nodes[rig_index(&format!("upperarm_{side}")).unwrap()], j.width, "{name}: {elbow}: the node's width");
        assert!(w.tree().is_ok());
        // The answer: not read, the flags by name with their numbers.
        let a = joints.iter().find(|a| a.get("joint").and_then(|n| n.as_str()) == Some(elbow.as_str())).unwrap();
        assert_eq!(a.get("read").and_then(|r| r.as_bool()), Some(false));
        let flags: Vec<&str> = a.get("suspect").and_then(|f| f.as_array()).unwrap().iter().map(|f| f.get("flag").and_then(|n| n.as_str()).unwrap()).collect();
        assert_eq!(flags, ["past_cap", "not_least", "not_least"]);
        assert_eq!(a.get("read_width_mm").and_then(|r| r.as_f64()), Some(401.6));
        assert_eq!(a.get("width_mm").and_then(|r| r.as_f64()), Some(dmath::round_f64(j.width * 1e4) / 10.0));
        for d in &s.directions {
            println!("  k{} width {:.3} mm least {:?} delta {:.3} mm longest step {:.3} mm", d.k, d.width * 1e3, d.least.map(|l| l * 1e3), d.delta * 1e3, d.longest_anywhere * 1e3);
            assert_eq!(d.longest_anywhere > JUMP, jumping.contains(&d.k), "{name}: {elbow} direction {}", d.k);
            assert_eq!(d.delta > JUMP, jumping.contains(&d.k), "{name}: {elbow} direction {}: the jump in the window", d.k);
        }
        assert_eq!(print_jumps(name, man, &field, &j.def), jumping.to_vec());
    }
}

/// A sample of a hand-made line: its index, its distance `a` from the axis, and `U − V` (`V` = 0);
/// the surface point at `(a, y, 0)`.
fn sample(j: i32, a: f64, u: f64) -> Sample {
    Sample { j, a, x: [a, f64::from(j) * STEP, 0.0], u, v: 0.0 }
}

/// A right-angle bend (`θ` = 90°), exactly.
const RIGHT: (f64, f64) = (1.0, 0.0);

/// One direction of a hand-made line, as the reading leaves it before the final width.
fn partial(samples: Vec<Sample>, crossing: (f64, f64), c2: f64, width: f64) -> Partial {
    let n = samples.len();
    Partial { dir: Direction { k: 0, radius: 0.0, crossing, c2: (c2, c2), width, least: None, delta: 0.0, longest_anywhere: 0.0, samples: n }, samples }
}

/// C5 (FABRICA section 2, step 1): a dropped sample inside `[y_p, y_c]` makes the direction not
/// read. A round limb of radius 2.25 mm at a right angle (the crossing at `∓ r tan 45°` =
/// ∓2.25 mm, inside segments), `U − V = y`: read whole, the direction reads; with the sample at
/// `y` = −1 mm dropped (inside the crossing's interval), it is `Gap` at the sample before it.
#[test]
fn a_gap_inside_the_crossing_makes_the_direction_not_read() {
    let line = |drop: Option<i32>| (-10..=10).filter(|&j| Some(j) != drop).map(|j| sample(j, 0.00225, f64::from(j) * STEP)).collect::<Vec<_>>();
    let whole = read_samples(line(None), 0, RIGHT, 1.0).map(|p| p.dir).unwrap();
    println!("whole: crossing {:?}, width {} mm", whole.crossing, whole.width * 1e3);
    assert!((whole.crossing.0 + 0.00225).abs() < 1e-12 && (whole.crossing.1 - 0.00225).abs() < 1e-12, "{:?}", whole.crossing);
    let gapped = read_samples(line(Some(-2)), 0, RIGHT, 1.0).map(|p| p.dir);
    assert_eq!(gapped, Err(NotRead::Gap { k: 0, y: f64::from(-3) * STEP }));
}

/// C5 and C6 at the final width: a dropped sample outside the crossing's interval, inside the
/// ramp only once the chord margin has widened it, makes the joint `GapAtFinal`; the same line
/// whole reads, and a gap the ramp does not reach is not judged. `a` = 0 and `U − V = y`, so C1
/// holds at every width; the direction's width 1 mm, `L_U + L_V` = 10 and `δ` = 0.5 mm make the
/// final width 6 mm, whose ramp (`|y| < 6 mm`) reaches the gap at 5 mm.
#[test]
fn a_gap_in_the_ramp_at_the_final_width_makes_the_joint_not_read() {
    let line = |drop: Option<i32>| (-20..=20).filter(|&j| Some(j) != drop).map(|j| sample(j, 0.0, f64::from(j) * STEP)).collect::<Vec<_>>();
    let finish = |drop| finish_joint(vec![partial(line(drop), (-0.001, 0.001), 0.0, 0.001)], (5.0, 5.0), RIGHT);
    let whole = finish(None).unwrap();
    println!("whole: {} mm", whole.0 * 1e3);
    assert_eq!(um(whole.0), 6000);
    assert_eq!(finish(Some(10)).map(|r| r.0), Err(NotRead::GapAtFinal { k: 0, y: f64::from(9) * STEP }));
    assert_eq!(um(finish(Some(-15)).unwrap().0), 6000, "a gap at -7.5 mm, outside the ramp");
}

/// A line on which C1 is not monotone in `κ`: `U − V` = 1 mm a sample, the surface on the axis
/// within 1 mm of the joint and 50 mm out beyond it. At a narrow width the ramp stays on the axis
/// and C1 holds; at 21 mm it reaches the samples 50 mm out with a steep share and fails; toward
/// the cap the share is shallow and it holds again (from about 100 mm).
fn not_monotone() -> Vec<Sample> {
    (-10..=10).map(|j| sample(j, if j.abs() <= 2 { 0.0 } else { 0.05 }, f64::from(j) * 0.001)).collect()
}

/// C6 (FABRICA section 2, step 5): C1 checked again at the final width. Each direction's width
/// (1 mm) holds C1, the chord margin (`L_U + L_V` = 40, `δ` = 0.5 mm) raises it to 21 mm, where
/// C1 fails: the joint is `C1AtFinal`, not read.
#[test]
fn c1_failing_at_the_final_width_makes_the_joint_not_read() {
    let samples = not_monotone();
    assert!(c1_holds(&samples, 0.001, RIGHT) && !c1_holds(&samples, 0.021, RIGHT) && c1_holds(&samples, CAP, RIGHT));
    let got = finish_joint(vec![partial(samples, (-0.0005, 0.0005), 0.0005, 0.001)], (20.0, 20.0), RIGHT);
    assert_eq!(got.map(|r| r.0), Err(NotRead::C1AtFinal { k: 0 }));
}

/// The scan for a lesser width ([`least_c1`]) and the marks ([`suspects`]): on the line where C1
/// is not monotone the bisection lands on the upper branch and the scan finds C1 holding at the
/// grid's first width, so the direction is marked `NotLeast`; on a line where C1 holds at every
/// width the bisection finds the least and nothing is marked. A final width past the cap is
/// marked `PastCap`, one at the cap is not.
#[test]
fn a_width_that_is_not_the_least_or_past_the_cap_is_marked() {
    let samples = not_monotone();
    let found = c1_width(&samples, 0.0005, RIGHT);
    let least = least_c1(&samples, 0.0005, found, RIGHT);
    println!("not monotone: the bisection {} mm, the least grid width {least:?}", found * 1e3);
    assert!(found > 0.05, "{found}");
    assert_eq!(least, Some(0.0005));
    let monotone: Vec<Sample> = (-20..=20).map(|j| sample(j, 0.0, f64::from(j) * STEP)).collect();
    let found_m = c1_width(&monotone, 0.0005, RIGHT);
    assert!(found_m < 0.0005 + 1e-9, "{found_m}");
    assert_eq!(least_c1(&monotone, 0.0005, found_m, RIGHT), None);
    let dir = Direction { least, ..partial(samples, (0.0, 0.0), 0.0005, found).dir };
    assert_eq!(suspects(found, std::slice::from_ref(&dir)), [Suspect::NotLeast { k: 0, found, least: 0.0005 }]);
    assert_eq!(suspects(0.401, &[]), [Suspect::PastCap { width: 0.401, cap: CAP }]);
    assert_eq!(suspects(CAP, &[]), []);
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
    println!("crossing {} / {} mm", yp * 1e3, yc * 1e3);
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
    println!("251 mm: {found:?}");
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
