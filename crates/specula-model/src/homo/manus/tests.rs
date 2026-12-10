//! The fingers as numbers at nodes (FABRICA, "Features at the nodes", sections 6 and 12; build
//! item 23).

use super::*;
use crate::homo::{facies, Homo, SHAPING};
use crate::nervus::planum;
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum::{self, Node, Twin, MAX_NODES};
use specula_corpus::Body;
use std::collections::BTreeMap;

/// The body's asked nodes on each median body (329 placed and 24 buried: vinculum's pin) and the
/// face's (facies' pin).
const BODY_NODES: usize = 353;
const FACE_NODES: usize = 54;
/// The hands' nodes on two hands: 2 x (5 digits x 5 joints + 4 webs), as section 12, "The thumb,
/// placed", part 6 counts them (29 a hand; 463 with the body's 353 on a median body then, 465
/// since the brow's orbits, FABRICA section 11, BR7).
const FINGER_NODES: usize = 58;
/// The feet's nodes on two feet (section 12, "The toes, placed", part 6: 13 a foot; 491 in all
/// since the brow's own rule added the two orbits, FABRICA section 11, BR7).
const TOE_NODES: usize = 2 * crate::homo::pes::FOOT_NODES;

fn person(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

fn with_faults<T>(f: Faults, run: impl FnOnce() -> T) -> T {
    FAULTS.with(|c| c.set(f));
    let out = run();
    FAULTS.with(|c| c.set(Faults::default()));
    out
}

/// The body's nodes and the person's whole plan's, emitted on the person's skeleton.
fn emitted(man: &Homo) -> (Skeleton, Vec<Node>, Vec<Node>) {
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
    let (body, _) = vinculum::homo_nodes(man, &s);
    let plan = crate::homo::plan_for(man).expect("the plan");
    let out = planum::emit(&plan, &s, &body).expect("the plan emits");
    (s, body, out)
}

fn points(s: &Skeleton, nodes: &[Node]) -> BTreeMap<String, [f64; 3]> {
    let mut at = BTreeMap::new();
    for n in nodes {
        let base = n.parent.as_ref().map(|p| at[p]);
        if let Ok(p) = vinculum::asked_at(s, n, base) {
            at.insert(n.name.clone(), p);
        }
    }
    at
}

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f64>().sqrt()
}

// Greiner 1991 as B10 section 2.1 prints it, typed again here from the file (cm; men's row then
// women's; index, middle, ring, little). The index's distal is never typed: section 12, flag (a).
const T_MC: [[f64; 4]; 2] = [[7.68, 8.46, 7.81, 7.39], [6.96, 7.81, 7.16, 6.79]];
const T_P: [[f64; 4]; 2] = [[6.08, 5.48, 5.29, 4.15], [5.65, 4.97, 4.84, 3.78]];
const T_M: [[f64; 4]; 2] = [[2.26, 2.64, 2.43, 1.75], [2.11, 2.51, 2.28, 1.63]];
const T_Q: [[f64; 3]; 2] = [[2.84, 2.96, 2.73], [2.55, 2.61, 2.37]];
const T_INDEX_LINK: [f64; 2] = [10.83, 10.02];
const T_H: [[f64; 4]; 2] = [[18.00, 19.41, 18.02, 14.54], [16.51, 17.79, 16.46, 13.21]];
const T_PIP: [[f64; 4]; 2] = [[2.30, 2.25, 2.14, 1.92], [1.99, 1.93, 1.84, 1.65]];
const T_DIP: [[f64; 4]; 2] = [[2.01, 1.98, 1.85, 1.74], [1.73, 1.71, 1.58, 1.47]];
const T_CROTCH: [[f64; 3]; 2] = [[11.04, 10.99, 9.66], [10.05, 10.03, 8.79]];
const T_D3_TIP_WRIST: [f64; 2] = [19.45, 17.84];
const T_BREADTH: [f64; 2] = [9.04, 7.95];

/// The person's fingers against Greiner's rows as typed here, re-derived by section 6's words,
/// to 1e-6 m (and the index's derived distal exactly as section 12 prints it, 2.49; 2.26 cm).
fn rows_hold(man: &Homo) -> Result<(), String> {
    let h = Hand::of(man).map_err(|e| e.to_string())?;
    let row = usize::from(man.body().sex() == Sex::Female);
    let d = |name: &str| man.body().dimension(name).unwrap() / 1000.0;
    let (link, breadth) = (d("hand"), d("hand_breadth"));
    let s = link / (T_D3_TIP_WRIST[row] / 100.0);
    let b = breadth / (T_BREADTH[row] / 100.0);
    let index_q = T_INDEX_LINK[row] - T_P[row][0] - T_M[row][0];
    if (index_q - [2.49, 2.26][row]).abs() > 1e-9 {
        return Err(format!("the index's derived distal {index_q} cm"));
    }
    let q = [index_q, T_Q[row][0], T_Q[row][1], T_Q[row][2]];
    let mut out = Vec::new();
    let mut near = |what: String, got: f64, want: f64| {
        if (got - want).abs().partial_cmp(&1e-6).is_none_or(|o| o == std::cmp::Ordering::Greater) {
            out.push(format!("{what}: {got} against {want}"));
        }
    };
    let pip = |k: usize| b * T_PIP[row][k] / 100.0;
    let (first, last) = (breadth / 2.0 - pip(0) / 2.0, -breadth / 2.0 + pip(3) / 2.0);
    // Section 6, "Lengths" (2026-12-08): c = (L - kb) / (s x the middle's link sum); each chain
    // c x s x its link sum, each segment c x s x its link, the tip the MCP plus the chain along
    // the finger's axis (6 degrees: index +, middle 0, ring and little -).
    let sums: [f64; 4] = std::array::from_fn(|k| T_P[row][k] + T_M[row][k] + q[k]);
    let c = (link - h.knuckle) / (s * sums[1] / 100.0);
    near("the factor c".into(), h.factor, c);
    for k in 0..4 {
        let f = &h.fingers[k];
        let mcp = h.knuckle - s * (T_MC[row][1] - T_MC[row][k]) / 100.0;
        let chain = c * s * sums[k] / 100.0;
        let (_, cos) = dmath::sin_cos_deg([6.0, 0.0, -6.0, -6.0][k]);
        let name = DIGITS[k];
        near(format!("{name} MCP from the wrist"), f.from_wrist, mcp);
        near(format!("{name} chain"), f.length, chain);
        near(format!("{name} tip from the wrist"), f.tip_from_wrist, mcp + chain * cos);
        for (j, l) in [T_P[row][k], T_M[row][k], q[k]].into_iter().enumerate() {
            near(format!("{name} segment {j}"), f.segments[j], c * s * l / 100.0);
        }
        near(format!("{name} PIP breadth"), f.breadths[0], pip(k));
        near(format!("{name} DIP breadth"), f.breadths[1], b * T_DIP[row][k] / 100.0);
        near(format!("{name} across"), f.across, first + (last - first) * k as f64 / 3.0);
    }
    for k in 0..3 {
        near(format!("web {} height", k + 2), h.webs[k][0], link * T_CROTCH[row][k] / T_H[row][1]);
    }
    if out.is_empty() { Ok(()) } else { Err(out.join("; ")) }
}

#[test]
fn the_fingers_are_greiners_rows_on_the_median_two() {
    for sex in [Sex::Male, Sex::Female] {
        rows_hold(&person(sex)).unwrap();
    }
}

/// Section 6's two tables as corrected on 2026-12-08 (mm, typed from the text to three decimals,
/// so held to 1e-6 m): on the median man and woman, `c` (0.960513; 0.963051, to 1e-6: the f32
/// knuckle moves it by about 4e-7), each finger's MCP (height, across), chain and split, and every
/// PIP, DIP, nail and tip on the emitted nodes: along from its MCP, height above the wrist and
/// across from the hand bone's axis; each nail's `length` number (0.5 of the distal).
#[test]
fn the_middle_finger_is_section_6s_table() {
    // (sex, c, per digit: MCP (height, across), [proximal, medial, distal], nail length, and per
    // node pip, dip, nail, tip: (along, height, across)).
    type Digit = ([f64; 2], [f64; 3], f64, [[f64; 3]; 4]);
    let table: [(Sex, f64, [Digit; 4]); 2] = [
        (Sex::Male, 0.960513, [
            ([80.092, 32.903], [57.441, 21.352, 23.525], 11.762, [[57.441, 137.219, 38.907], [78.793, 158.454, 41.139], [92.908, 172.491, 42.614], [102.318, 181.850, 43.598]]),
            ([87.765, 10.349], [51.773, 24.942, 26.831], 13.416, [[51.773, 139.537, 10.349], [76.715, 164.479, 10.349], [92.813, 180.578, 10.349], [103.546, 191.310, 10.349]]),
            ([81.371, -12.204], [49.978, 22.958, 27.965], 13.982, [[49.978, 131.075, -17.428], [72.936, 153.907, -19.828], [89.715, 170.594, -21.582], [100.900, 181.719, -22.751]]),
            ([77.240, -34.758], [39.208, 16.533, 25.792], 12.896, [[39.208, 116.233, -38.856], [55.741, 132.676, -40.584], [71.216, 148.066, -42.202], [81.533, 158.326, -43.280]]),
        ]),
        (Sex::Female, 0.963051, [
            ([73.695, 29.295], [54.701, 20.428, 21.880], 10.940, [[54.701, 128.096, 35.013], [75.129, 148.412, 37.149], [88.257, 161.469, 38.521], [97.010, 170.173, 39.436]]),
            ([82.240, 9.208], [48.118, 24.301, 24.688], 12.344, [[48.118, 130.357, 9.208], [72.418, 154.658, 9.208], [87.231, 169.471, 9.208], [97.106, 179.346, 9.208]]),
            ([75.705, -10.879], [46.859, 22.074, 25.269], 12.634, [[46.859, 122.308, -15.777], [68.933, 144.261, -18.085], [84.094, 159.339, -19.670], [94.202, 169.391, -20.726]]),
            ([71.986, -30.967], [36.596, 15.781, 22.945], 11.473, [[36.596, 108.382, -34.792], [52.377, 124.076, -36.442], [66.145, 137.768, -37.881], [75.323, 146.896, -38.840]]),
        ]),
    ];
    for (sex, c, digits) in table {
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let place = in_the_hand(&at, "hand_l");
        let mm = |x: f64| x * 1000.0;
        let mut bad = Vec::new();
        let mut near = |what: String, got: f64, want: f64, within: f64| {
            if (got - want).abs().partial_cmp(&within) != Some(std::cmp::Ordering::Less) {
                bad.push(format!("{what}: {got} against the text's {want}"));
            }
        };
        near("c".into(), hand.factor, c, 1.0e-6);
        for (k, (mcp, split, nail, nodes)) in digits.into_iter().enumerate() {
            let (digit, f) = (DIGITS[k], &hand.fingers[k]);
            let [h, a] = place(&format!("{digit}.mcp"));
            near(format!("{digit} mcp height"), mm(h), mcp[0], 1.0e-3);
            near(format!("{digit} mcp across"), mm(a), mcp[1], 1.0e-3);
            near(format!("{digit} chain"), mm(f.length), split.iter().sum(), 2.0e-3);
            for j in 0..3 {
                near(format!("{digit} segment {j}"), mm(f.segments[j]), split[j], 1.0e-3);
            }
            let length = out.iter().find(|n| n.name == format!("hand_l.{digit}.nail")).and_then(|n| n.numbers.iter().find(|x| x.name == "length")).expect("the nail's length").value;
            near(format!("{digit} nail length"), mm(length), nail, 1.0e-3);
            let base = at[&format!("hand_l.{digit}.mcp")];
            for (j, [along, height, across]) in nodes.into_iter().enumerate() {
                let name = format!("{digit}.{}", ["pip", "dip", "nail", "tip"][j]);
                let [gh, ga] = place(&name);
                near(format!("{name} along"), mm(far(base, at[&format!("hand_l.{name}")])), along, 1.0e-3);
                near(format!("{name} height"), mm(gh), height, 1.0e-3);
                near(format!("{name} across"), mm(ga), across, 1.0e-3);
            }
            near(format!("{digit} tip_from_wrist"), mm(f.tip_from_wrist), nodes[3][1], 1.0e-3);
        }
        assert!(bad.is_empty(), "{sex:?}:\n{}", bad.join("\n"));
    }
}

#[test]
fn the_printed_index_distal_is_caught() {
    let caught = with_faults(Faults { printed_distal: true, ..Faults::default() }, || rows_hold(&person(Sex::Male)));
    assert!(caught.is_err(), "the printed index distal passed");
}

#[test]
fn unscaled_breadths_are_caught() {
    let caught = with_faults(Faults { breadth_unscaled: true, ..Faults::default() }, || rows_hold(&person(Sex::Female)));
    assert!(caught.is_err(), "unscaled breadths passed");
}

/// The median two emit the hands in numbers only: 58 nodes more than the body and the face (465
/// with the body's 353 and the face's 54), each hand's 29, the right hand's the left's twins,
/// every number sourced and filed ones sampled; no thickness (owed by name).
#[test]
fn the_median_two_emit_the_fingers_in_numbers_only() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let (s, body, out) = emitted(&man);
        assert_eq!((body.len(), out.len()), (BODY_NODES, FACE_NODES + FINGER_NODES + TOE_NODES), "{sex:?}");
        assert_eq!(body.len() + out.len(), 491, "{sex:?}");
        assert!(body.len() + out.len() <= MAX_NODES);
        let hands: Vec<&Node> = out.iter().filter(|n| n.name.starts_with("hand_")).collect();
        assert_eq!(hands.len(), FINGER_NODES);
        assert_eq!((HAND_NODES, 2 * HAND_NODES), (29, FINGER_NODES));
        assert!(hands.iter().all(|n| n.numbers_only));
        let joints = ["cmc", "mcp", "ip", "tip", "nail"].map(|j| format!("thumb.{j}"));
        let webs = ["1", "2", "3", "4"].map(|w| format!("web.{w}"));
        let fingers = DIGITS.iter().flat_map(|d| JOINTS.map(|j| format!("{d}.{j}")));
        for part in joints.into_iter().chain(fingers).chain(webs) {
            let (l, r) = (format!("hand_l.{part}"), format!("hand_r.{part}"));
            assert!(hands.iter().any(|n| n.name == l), "{l}");
            assert!(hands.iter().any(|n| n.name == r && n.twin == Twin::Of(l.clone())), "{r}");
        }
        // A girth and a depth at the nine joints of each hand that have both rows, and nowhere else.
        let mut thick: Vec<String> = hands.iter().filter(|n| n.numbers.iter().any(|x| x.name == "depth")).map(|n| n.name.clone()).collect();
        let mut nine: Vec<String> = ["hand_l", "hand_r"].iter().flat_map(|h| std::iter::once(format!("{h}.thumb.ip")).chain(DIGITS.iter().flat_map(move |d| ["pip", "dip"].map(|j| format!("{h}.{d}.{j}"))))).collect();
        thick.sort();
        nine.sort();
        assert_eq!(thick, nine, "{sex:?}");
        assert!(hands.iter().all(|n| n.numbers.iter().all(|x| !x.name.contains("thick"))));
        assert!(hands.iter().all(|n| n.numbers.iter().any(|x| x.name == "depth") == n.numbers.iter().any(|x| x.name == "girth")));
        let row = usize::from(sex == Sex::Female);
        for n in &hands {
            for x in &n.numbers {
                if let Source::Filed(id) = &x.source {
                    // The thickness's numbers are A9's (the lead's decisions of 2026-12-08), every
                    // other filed number B10's.
                    let want = if matches!(x.name.as_str(), "girth" | "girth_filed" | "depth") { A9_GREINER } else { B10_GREINER };
                    assert_eq!((id.as_str(), x.sample.as_ref()), (want, Some(&typed_sample(row))), "{} {}", n.name, x.name);
                }
                // The unresolved statements are `the_thumb_the_thickness_and_the_pose_are_stated`'s
                // and `the_thickness_is_labelled_as_the_decisions_say`'s; the thumb's and web 1's
                // ranges `the_thumbs_ranges_are_part_9s`, the breadths' `the_breadths_carry_part_9s_ranges`.
                let ranged = n.name.contains(".thumb.") || n.name.ends_with(".web.1");
                if !matches!(x.name.as_str(), "turn" | "breadth" | "girth" | "depth") && !ranged {
                    assert_eq!(x.range, vinculum::SourceRange::NotSourced, "{} {}", n.name, x.name);
                }
            }
        }
        // The asked points: each segment's length between its joints, the mirror across X = 0.
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let hand = Hand::of(&man).unwrap();
        for (k, digit) in DIGITS.iter().enumerate() {
            let p = |j: &str| at[&format!("hand_l.{digit}.{j}")];
            let f = &hand.fingers[k];
            for (j, (a, b)) in [("mcp", "pip"), ("pip", "dip"), ("dip", "tip")].into_iter().enumerate() {
                assert!((far(p(a), p(b)) - f.segments[j]).abs() < 1e-6, "{digit} {a}-{b}");
            }
            assert!((far(p("dip"), p("nail")) - NAIL_AT * f.segments[2]).abs() < 1e-6);
            let (l, r) = (p("tip"), at[&format!("hand_r.{digit}.tip")]);
            assert!((l[0] + r[0]).abs() < 1e-5 && (l[1] - r[1]).abs() < 1e-5 && (l[2] - r[2]).abs() < 1e-5, "{l:?} {r:?}");
        }
        // The middle's MCP at the frame's knuckle's distance from the wrist along the hand, its
        // tip at the link; across, both lie beside the axis by the middle's `across` (10.35; 9.21
        // mm toward the thumb: the row is centred on the hand bone, not on the middle; pinned by
        // `the_knuckle_row_is_centred_on_the_hand_bone`).
        let (wrist, across) = (at["hand_l.head"], hand.fingers[1].across);
        let beside = |along: f64| (along * along + across * across).sqrt();
        assert!((far(wrist, at["hand_l.middle.mcp"]) - beside(hand.knuckle)).abs() < 1e-6);
        assert!((far(wrist, at["hand_l.middle.tip"]) - beside(hand.link)).abs() < 1e-6);
    }
}

/// The forty bodies of `tests/homo_bodies.rs` (as `facies`'s tests draw them).
fn forty() -> Vec<(String, Homo)> {
    let traits = ["legs", "shoulders", "hips", "waist", "chest", "thighs", "arms", "neck"];
    let narrow = |x: f64| f64::from(x as f32);
    (0..40)
        .map(|k| {
            let sex = Sex::BOTH[k % 2];
            let [short, tall] = specula_corpus::ansur::statures(sex).map(|mm| mm / 1000.0);
            let i = k / 2;
            let stature = short + 0.005 + (tall - short - 0.01) * ((i * 7) % 20) as f64 / 19.0;
            let mut build = -1.8 + 4.0 * ((i * 11) % 20) as f64 / 19.0;
            let set: Vec<(&str, f64)> = if i % 5 == 4 { vec![(traits[(i / 5) % traits.len()], if i % 2 == 0 { 3.0 } else { -3.0 })] } else { Vec::new() };
            let body = |build: f64| Body::with_build(sex, narrow(stature), narrow(build)).and_then(|b| b.with_traits(&set.iter().map(|(n, v)| (*n, narrow(*v))).collect::<Vec<_>>()));
            while body(build).is_err() {
                build += 0.5;
                assert!(build < 3.0, "{k}: no build of {stature} m is a body");
            }
            (format!("{k}: {} {stature:.3} m build {build:+.2} {set:?}", sex.name()), Homo::new(&body(build).unwrap(), &SHAPING))
        })
        .collect()
}

/// Every relation holds on the median two and the forty, and the whole plan emits on each (the
/// face's included: its refusals are its own).
#[test]
fn the_relations_hold_on_the_forty() {
    let mut bodies = forty();
    bodies.extend([Sex::Male, Sex::Female].map(|sex| (format!("median {sex:?}"), person(sex))));
    for (name, man) in &bodies {
        rows_hold(man).unwrap_or_else(|e| panic!("{name}: {e}"));
        let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
        let (body, _) = vinculum::homo_nodes(man, &s);
        let plan = crate::homo::plan_for(man).unwrap_or_else(|e| panic!("{name}: {e}"));
        let out = planum::emit(&plan, &s, &body).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(out.len(), FACE_NODES + FINGER_NODES + TOE_NODES, "{name}");
    }
}

fn thumb(fault: ThumbFault) -> Faults {
    Faults { thumb: Some(fault), ..Faults::default() }
}

fn girth(fault: GirthFault) -> Faults {
    Faults { girth: Some(fault), ..Faults::default() }
}

/// Each relation refuses, by name, a default seeded to break it, on the median man; and the whole
/// plan says it is the fingers'.
#[test]
fn each_relation_refuses_by_name() {
    let man = person(Sex::Male);
    for (fault, digit, relation) in [
        (Faults { medial_negative: true, ..Faults::default() }, "ring", "links positive"),
        (Faults { unsplit: true, ..Faults::default() }, "index", "segments sum to the chain"),
        // Section 6, "Lengths" (2026-12-08): the factor without the knuckle sends the index's tip
        // past the hand's length; the first construction breaks the chains' proportions.
        (Faults { factor_from_wrist: true, ..Faults::default() }, "index", "tip within the hand's length (hand_length)"),
        (Faults { length_from_height: true, ..Faults::default() }, "index", "chains in Greiner's proportions"),
        (Faults { spread_wide: true, ..Faults::default() }, "index", "knuckle within the hand's breadth (hand_breadth / 2)"),
        // Review 19: the fifth relation, and the breadth on the little finger's side (an offset
        // away from the thumb is negative: the relation reads its size).
        (Faults { mcp_behind_wrist: true, ..Faults::default() }, "little", "tip beyond the knuckle, the knuckle beyond the wrist"),
        (Faults { little_out: true, ..Faults::default() }, "little", "knuckle within the hand's breadth (hand_breadth / 2)"),
        // The thumb's relations (section 12, "The thumb, placed", part 8), the names typed from
        // the text.
        (thumb(ThumbFault::SpacingNegative), "thumb", "links positive"),
        (thumb(ThumbFault::HeightOfTheMiddle), "thumb", "the chain reaches the tip's height"),
        (thumb(ThumbFault::AlongTheIndex), "thumb", "the thumb clear of the index above web 1"),
        (thumb(ThumbFault::MetacarpalWhole), "thumb", "segments sum to the link"),
        (thumb(ThumbFault::GreinersRatio), "thumb", "the tip at its measured height"),
        // Part 8 as corrected (2026-12-08): the index's PIP lowered below the thumb's tip, its
        // chain, sum, proportion and tip unchanged, so no finger's relation refuses it first.
        (thumb(ThumbFault::IndexPipLow), "thumb", "the thumb's tip below the index's PIP"),
        // Web 1's relation is three checks, each seeded (review 21, finding 5): web 1 above the
        // thumb's ip, below its mcp, and above the index's MCP.
        (thumb(ThumbFault::CrotchOfTheIndex), "thumb", "web 1 between the thumb's mcp and ip, and below the index's MCP"),
        (thumb(ThumbFault::CrotchLow), "thumb", "web 1 between the thumb's mcp and ip, and below the index's MCP"),
        (thumb(ThumbFault::IndexMcpLow), "thumb", "web 1 between the thumb's mcp and ip, and below the index's MCP"),
        (thumb(ThumbFault::Out), "thumb", "the thumb's base within the hand's breadth"),
        // Section 12, "The fingers' thickness, derived", part 5, the names typed from the text:
        // the existence relation and the engine's own guard (each end), checked before
        // `other_half` is called; the DIP no deeper than the PIP.
        (girth(GirthFault::IndexPipAsBreadth), "index", "girth more than twice the breadth"),
        (girth(GirthFault::ThumbAsBreadth), "thumb", "girth more than twice the breadth"),
        (girth(GirthFault::MiddleDipShallow), "middle", "depth between half and twice the breadth (the engine's own guard)"),
        (girth(GirthFault::LittleDipTenfold), "little", "depth between half and twice the breadth (the engine's own guard)"),
        (girth(GirthFault::RingDipOfPip), "ring", "DIP no deeper than PIP"),
    ] {
        let got = with_faults(fault, || crate::homo::plan_for(&man));
        match got {
            Err(crate::homo::PlanRefused::Hand(Refused::Relation { digit: d, relation: r, .. })) => assert_eq!((d, r), (digit, relation)),
            other => panic!("{relation}: {other:?}"),
        }
    }
    // Each of web 1's three checks is the one that refused: its two sides as the check orders them.
    let hand = Hand::of(&man).unwrap();
    let t = &hand.thumb;
    let [mcp, _] = t.at(t.along + t.segments[0]);
    let [ip, _] = t.at(t.along + t.segments[0] + t.segments[1]);
    for (fault, which) in [(ThumbFault::CrotchOfTheIndex, "above the ip"), (ThumbFault::CrotchLow, "below the mcp"), (ThumbFault::IndexMcpLow, "above the index's MCP")] {
        let Err(Refused::Relation { left, right, .. }) = with_faults(thumb(fault), || Hand::of(&man)) else { panic!("{which}: not refused") };
        match fault {
            ThumbFault::CrotchOfTheIndex => assert!((right - ip).abs() < 1e-12 && left > right, "{which}: {left} {right}"),
            ThumbFault::CrotchLow => assert!((left - mcp).abs() < 1e-12 && left > right, "{which}: {left} {right}"),
            _ => assert!((right - 0.6 * hand.fingers[0].from_wrist).abs() < 1e-12 && left > right, "{which}: {left} {right}"),
        }
    }
    // The thumb's refusal reads as the thumb's, a finger's as the finger's.
    let said = |f: Faults| with_faults(f, || Hand::of(&man)).expect_err("refused").to_string();
    assert!(said(thumb(ThumbFault::Out)).starts_with("the thumb's relation 'the thumb's base within the hand's breadth' fails"), "{}", said(thumb(ThumbFault::Out)));
    assert!(said(Faults { medial_negative: true, ..Faults::default() }).starts_with("the ring finger's relation"));
    // The face's refusals stay the face's.
    assert!(facies::plan_for(&man).is_ok());
}

/// The DIP-no-deeper refusal's two sides (review 23, finding 2): with the ring's DIP given its
/// PIP's girth, `left` is the DIP's depth (the ellipse of the DIP's breadth and that girth) and
/// `right` the PIP's (as the unseeded hand has it), the left the deeper; on both sexes.
#[test]
fn the_dip_refusal_names_the_dip_left_and_the_pip_right() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let ring = &Hand::of(&man).unwrap().fingers[2];
        let dip = 2.0 * crate::homo::other_half(ring.breadths[1] / 2.0, ring.girths[0]);
        let Err(Refused::Relation { digit, relation, left, right }) = with_faults(girth(GirthFault::RingDipOfPip), || Hand::of(&man)) else { panic!("{sex:?}: not refused") };
        assert_eq!((digit, relation), ("ring", DIP_NOT_DEEPER), "{sex:?}");
        assert_eq!((left.to_bits(), right.to_bits()), (dip.to_bits(), ring.depths[0].to_bits()), "{sex:?}: left {left}, right {right}; the DIP {dip}, the PIP {}", ring.depths[0]);
        assert!(left > right, "{sex:?}: {left} {right}");
    }
}

/// Greiner 1991's sample typed here from FABRICA section 12 and B10 section 2.1 (and A9's "Who
/// was measured"): the 1987-88 ANSUR survey, 1,003 men and 1,304 women, measured means, public
/// domain, ages not given.
fn typed_sample(row: usize) -> Sample {
    Sample {
        study: "greiner-1991".into(),
        population: "US Army personnel, the 1987-88 ANSUR survey, hands digitised from photographs".into(),
        sex: [Sexes::Men, Sexes::Women][row],
        size: Size::BySex { men: Count::Of(1003), women: Count::Of(1304) },
        age: Age::NotGiven,
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

#[test]
fn greiners_sample_is_the_survey_as_typed() {
    for row in [0, 1] {
        assert_eq!(greiner_sample(row), typed_sample(row));
    }
}

/// Each knuckle's offset from the hand bone's axis toward the thumb, by section 6's words from
/// `hand_breadth` and Greiner's PIP breadths typed here (the row centred on the bone: index at the
/// thumb's edge less half its PIP breadth, little at the other edge less half its own, middle and
/// ring evenly between).
fn across_typed(man: &Homo) -> [f64; 4] {
    let row = usize::from(man.body().sex() == Sex::Female);
    let breadth = man.body().dimension("hand_breadth").unwrap() / 1000.0;
    let pip = |k: usize| breadth * T_PIP[row][k] / T_BREADTH[row];
    let (first, last) = (breadth / 2.0 - pip(0) / 2.0, -breadth / 2.0 + pip(3) / 2.0);
    std::array::from_fn(|k| first + (last - first) * k as f64 / 3.0)
}

/// Review 19, finding 1, with the lead's decision (2026-12-07): the knuckle row stays centred on
/// the hand bone, so the frame's knuckle gives the row's place along the hand and, across, the
/// middle's MCP lies 10.35; 9.21 mm toward the thumb on the median man; woman (the engine's own).
/// The figures are this test's own derivation, held to the code at 1e-9 m and to the two printed
/// figures at half their last digit.
#[test]
fn the_knuckle_row_is_centred_on_the_hand_bone() {
    for (sex, printed) in [(Sex::Male, 10.35), (Sex::Female, 9.21)] {
        let man = person(sex);
        let (hand, want) = (Hand::of(&man).unwrap(), across_typed(&man));
        for k in 0..4 {
            assert!((hand.fingers[k].across - want[k]).abs() < 1e-9, "{sex:?} {}: {} against {}", DIGITS[k], hand.fingers[k].across, want[k]);
        }
        assert!((want[1] * 1000.0 - printed).abs() < 0.005, "{sex:?}: the middle's MCP {} mm toward the thumb, the text's {printed}", want[1] * 1000.0);
        // The row's middle is the bone's axis: index and little equally far from it, less their
        // own half breadths.
        let row = usize::from(sex == Sex::Female);
        let breadth = man.body().dimension("hand_breadth").unwrap() / 1000.0;
        let half = |k: usize| breadth * T_PIP[row][k] / T_BREADTH[row] / 2.0;
        assert!((want[0] + half(0) - breadth / 2.0).abs() < 1e-12 && (want[3] - half(3) + breadth / 2.0).abs() < 1e-12);
    }
}

/// Review 19, finding 2, and the pose, after the thumb was placed and the thickness derived: no
/// number on either hand is owed (`fabrica.12.thickness` built: the chain's `breadth_scale`, on the
/// thumb's `cmc`, carries no source range, as `scale`), the thumb's mark (`fabrica.6.thumb`) is
/// gone from every node, and every finger's turn is unresolved (`fabrica.12.pose`). The items are
/// typed here, not read from the module.
#[test]
fn the_thumb_the_thickness_and_the_pose_are_stated() {
    use vinculum::SourceRange as R;
    for sex in [Sex::Male, Sex::Female] {
        let (_, _, out) = emitted(&person(sex));
        let number = |node: &str, name: &str| {
            let n = out.iter().find(|n| n.name == node).unwrap_or_else(|| panic!("no node {node}"));
            n.numbers.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("no number {name} on {node}")).clone()
        };
        let owed: Vec<String> = out.iter().flat_map(|n| n.numbers.iter().filter_map(move |x| match &x.range {
            R::Owed { item } if n.name.starts_with("hand_") => Some(format!("{} {} {item}", n.name, x.name)),
            _ => None,
        })).collect();
        assert!(owed.is_empty(), "{sex:?}: {owed:?}");
        for hand in ["hand_l", "hand_r"] {
            let mcp = format!("{hand}.index.mcp");
            assert_eq!(number(&mcp, "across").range, R::NotSourced, "{sex:?} {hand}");
            assert!(out.iter().find(|n| n.name == mcp).unwrap().numbers.iter().all(|x| x.name != "breadth_scale"), "{sex:?} {hand}: the chain's numbers left on the index");
            assert_eq!(number(&format!("{hand}.thumb.cmc"), "breadth_scale").range, R::NotSourced, "{sex:?} {hand}");
            for digit in DIGITS {
                assert_eq!(number(&format!("{hand}.{digit}.mcp"), "turn").range, R::Unresolved { item: "fabrica.12.pose".into() }, "{sex:?} {hand} {digit}");
            }
        }
    }
}

/// Review 19, findings 4 and 5: the rest pose's turn and the webs, read off the emitted nodes'
/// asked points across the hand. Each tip lies off its MCP by its chain's length times the sine of
/// its turn (6 degrees: the index toward the thumb, the ring and little away, the middle straight),
/// and webs 2 to 4 midway between their two digits' axes at Greiner's crotch heights; each nail's
/// width 0.8 of its DIP breadth. Expected values are derived here from the typed rows.
#[test]
fn the_turn_the_webs_and_the_nails_are_held_on_the_nodes() {
    let turn = [6.0, 0.0, -6.0, -6.0];
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let row = usize::from(sex == Sex::Female);
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let hand = Hand::of(&man).unwrap();
        let link = man.body().dimension("hand").unwrap() / 1000.0;
        let breadth = man.body().dimension("hand_breadth").unwrap() / 1000.0;
        let scale = link / (T_D3_TIP_WRIST[row] / 100.0);
        let across = across_typed(&man);
        // The hand's frame: along the bone, and across toward the thumb (the middle's MCP lies
        // across from the tail, by the test above).
        let (head, tail) = (at["hand_l.head"], at["hand_l.tail"]);
        let unit = |v: [f64; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            v.map(|x| x / l)
        };
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (along, side) = (unit(sub(tail, head)), unit(sub(at["hand_l.middle.mcp"], tail)));
        assert!(dot(along, side).abs() < 1e-6, "{sex:?}: the middle's MCP is not square across from the tail");
        let off = |name: &str| dot(sub(at[name], tail), side);
        let mut from_wrist = [0.0; 4];
        // The tips' across as section 6 prints them after the correction of 2026-12-08 (mm, man;
        // woman): index, middle, ring, little.
        let printed = [[43.598, 10.349, -22.751, -43.280], [39.436, 9.208, -20.726, -38.840]][row];
        for (k, digit) in DIGITS.iter().enumerate() {
            from_wrist[k] = hand.knuckle - scale * (T_MC[row][1] - T_MC[row][k]) / 100.0;
            // The chain as built (section 6, "Lengths": c x s x the link sum), read from the hand.
            let length = hand.fingers[k].length;
            let (sin, _) = dmath::sin_cos_deg(turn[k]);
            let (mcp, tip) = (off(&format!("hand_l.{digit}.mcp")), off(&format!("hand_l.{digit}.tip")));
            assert!((mcp - across[k]).abs() < 1e-6, "{sex:?} {digit} MCP across {mcp} against {}", across[k]);
            assert!((tip - (across[k] + length * sin)).abs() < 1e-6, "{sex:?} {digit} tip across {tip} against {}", across[k] + length * sin);
            assert!((tip * 1000.0 - printed[k]).abs() < 1e-3, "{sex:?} {digit} tip across {} mm against the text's {}", tip * 1000.0, printed[k]);
            // The sign alone: the index's tip toward the thumb, the ring's and little's away.
            let swing = tip - mcp;
            match k {
                0 => assert!(swing > 0.005, "{sex:?} index swing {swing}"),
                1 => assert!(swing.abs() < 1e-6, "{sex:?} middle swing {swing}"),
                _ => assert!(swing < -0.005, "{sex:?} {digit} swing {swing}"),
            }
            // The nail's width.
            let nail = out.iter().find(|n| n.name == format!("hand_l.{digit}.nail")).unwrap();
            let width = nail.numbers.iter().find(|x| x.name == "width").unwrap().value;
            let dip = breadth * T_DIP[row][k] / T_BREADTH[row];
            assert!((width - 0.8 * dip).abs() < 1e-12, "{sex:?} {digit} nail width {width} against {}", 0.8 * dip);
        }
        for (k, crotch) in T_CROTCH[row].iter().enumerate() {
            let y = link * crotch / T_H[row][1];
            let axis = |d: usize| {
                let (sin, cos) = dmath::sin_cos_deg(turn[d]);
                across[d] + (y - from_wrist[d]) * sin / cos
            };
            let want = (axis(k) + axis(k + 1)) / 2.0;
            let got = off(&format!("hand_l.web.{}", k + 2));
            assert!((got - want).abs() < 1e-6, "{sex:?} web {} across {got} against {want}", k + 2);
        }
    }
}

/// A node's height above the wrist along the hand bone and its offset across from the bone's
/// axis toward the thumb, from the emitted nodes' asked points (the middle's MCP lies square
/// across from the tail, toward the thumb: `the_turn_the_webs_and_the_nails_are_held_on_the_nodes`).
fn in_the_hand(at: &BTreeMap<String, [f64; 3]>, hand: &str) -> impl Fn(&str) -> [f64; 2] {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = move |v: [f64; 3]| {
        let l = dot(v, v).sqrt();
        v.map(|x| x / l)
    };
    let (head, tail) = (at[&format!("{hand}.head")], at[&format!("{hand}.tail")]);
    let (along, side) = (unit(sub(tail, head)), unit(sub(at[&format!("{hand}.middle.mcp")], tail)));
    let at = at.clone();
    let hand = hand.to_owned();
    move |name: &str| {
        let p = at[&format!("{hand}.{name}")];
        [dot(sub(p, head), along), dot(sub(p, tail), side)]
    }
}

/// Section 12, "The thumb, placed": the median man's and woman's thumb and web 1 against the
/// text's table (mm, typed from the text and the text fixer's table of the same figures to three
/// decimals, so held to 1e-6 m): each node's height and across on the emitted nodes, the segments,
/// the link, the IP breadth, landmark 41's place along and the axis at the wrist; θ to the
/// printed 1e-4 degrees and its cosine to the printed 1e-6.
#[test]
fn the_thumb_is_the_texts_table() {
    // (sex, cos θ, θ, 41 along, x0, [cmc, mcp, ip, tip, nail] (height, across), segments, link,
    // IP breadth, web 1 (height, across)).
    type Row = (Sex, f64, f64, f64, f64, [[f64; 2]; 5], [f64; 3], f64, f64, [f64; 2]);
    let table: [Row; 2] = [
        (Sex::Male, 0.728838, 43.2110, 14.262, -4.973, [[10.395, 4.792], [59.000, 50.452], [74.126, 64.662], [98.858, 87.897], [88.965, 78.603]], [66.688, 20.754, 33.934], 121.376, 23.432, [68.107, 42.933]),
        (Sex::Female, 0.738745, 42.3754, 15.281, -6.015, [[11.288, 4.284], [56.220, 45.277], [70.479, 58.286], [93.353, 79.155], [84.203, 70.807]], [60.821, 19.302, 30.963], 111.086, 20.251, [63.311, 38.039]),
    ];
    for (sex, cos, theta, along, x0, nodes, segments, link, breadth, web1) in table {
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let t = &hand.thumb;
        let mm = |x: f64| x * 1000.0;
        let mut bad = Vec::new();
        let mut near = |what: &str, got: f64, want: f64, within: f64| {
            if (got - want).abs().partial_cmp(&within) != Some(std::cmp::Ordering::Less) {
                bad.push(format!("{what}: {got} against the text's {want}"));
            }
        };
        near("cos θ", t.cos, cos, 5.0e-7);
        near("θ", t.turn, theta, 5.0e-5);
        near("41 along", mm(t.along), along, 1.0e-3);
        near("x0", mm(t.axis_at_wrist), x0, 1.0e-3);
        for (k, s) in segments.iter().enumerate() {
            near(&format!("segment {k}"), mm(t.segments[k]), *s, 1.0e-3);
        }
        near("link", mm(t.link), link, 1.0e-3);
        near("IP breadth", mm(t.breadth), breadth, 1.0e-3);
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let place = in_the_hand(&at, "hand_l");
        for (j, [h, a]) in nodes.iter().enumerate() {
            let name = format!("thumb.{}", ["cmc", "mcp", "ip", "tip", "nail"][j]);
            let [gh, ga] = place(&name);
            near(&format!("{name} height"), mm(gh), *h, 1.0e-3);
            near(&format!("{name} across"), mm(ga), *a, 1.0e-3);
        }
        let [gh, ga] = place("web.1");
        near("web 1 height", mm(gh), web1[0], 1.0e-3);
        near("web 1 across", mm(ga), web1[1], 1.0e-3);
        // The right hand's thumb is the left's mirror: its asked points across X = 0.
        for j in ["cmc", "mcp", "ip", "tip", "nail"] {
            let (l, r) = (at[&format!("hand_l.thumb.{j}")], at[&format!("hand_r.thumb.{j}")]);
            if !((l[0] + r[0]).abs() < 1e-5 && (l[1] - r[1]).abs() < 1e-5 && (l[2] - r[2]).abs() < 1e-5) {
                bad.push(format!("thumb.{j}: {l:?} and {r:?} are not mirrored"));
            }
        }
        assert!(bad.is_empty(), "{sex:?}:\n{}", bad.join("\n"));
    }
}

/// Review 21, finding 6: the thumb tip's ray points along the thumb, `[cos θ, sin θ, 0]` in the
/// hand's frame (along the hand bone, and across toward the thumb), on the left hand; on the right
/// its mirror across X = 0. Read off the emitted nodes' rays in the body's frame, so θ's sign
/// flipped (the tip's ray toward the little finger) fails here.
#[test]
fn the_thumbs_tip_points_along_the_thumb() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let ray = |name: &str| {
            let n = all.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no node {name}"));
            let base = n.parent.as_ref().map(|p| at[p]);
            vinculum::ray_of(&s, n, base).unwrap_or_else(|e| panic!("{name}: {e:?}")).2
        };
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let unit = |v: [f64; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            v.map(|x| x / l)
        };
        let (head, tail) = (at["hand_l.head"], at["hand_l.tail"]);
        let (along, side) = (unit(sub(tail, head)), unit(sub(at["hand_l.middle.mcp"], tail)));
        let (sin, cos) = dmath::sin_cos_deg(hand.thumb.turn);
        // θ typed from the text's table: 43.2110; 42.3754 degrees, toward the thumb.
        assert!((hand.thumb.turn - [43.2110, 42.3754][usize::from(sex == Sex::Female)]).abs() < 5.0e-5, "{sex:?}");
        let want = [0, 1, 2].map(|k| cos * along[k] + sin * side[k]);
        // Held to 1e-5: the bones are stored in f32 (4e-6 seen); θ's sign flipped moves the ray by
        // 2 sin θ, about 1.4.
        let (l, r) = (ray("hand_l.thumb.tip"), ray("hand_r.thumb.tip"));
        assert!((0..3).all(|k| (l[k] - want[k]).abs() < 1e-5), "{sex:?}: the left tip's ray {l:?} against {want:?}");
        assert!((r[0] + l[0]).abs() < 1e-5 && (r[1] - l[1]).abs() < 1e-5 && (r[2] - l[2]).abs() < 1e-5, "{sex:?}: the right tip's ray {r:?} is not the mirror of {l:?}");
    }
}

/// The thumb's `cmc` stands in for Greiner's landmark 41 and its `mcp` for landmark 40, as numbers
/// `greiner_landmark` of the engine's own on each hand (the name typed here); the thumb's
/// `link_filed` sits on its tip beside its `link`, and the hand link's `link` on `cmc` has no
/// `link_filed` beside it; the nail's width is 0.8 of the IP breadth and its length 0.5 of the
/// distal (section 6's rule).
#[test]
fn the_thumbs_joints_say_what_they_stand_for() {
    let man = person(Sex::Male);
    let (_, _, out) = emitted(&man);
    let hand = Hand::of(&man).unwrap();
    let find = |node: &str, name: &str| out.iter().find(|n| n.name == node).and_then(|n| n.numbers.iter().find(|x| x.name == name)).cloned();
    let number = |node: &str, name: &str| find(node, name).unwrap_or_else(|| panic!("no number {name} on {node}"));
    for side in ["hand_l", "hand_r"] {
        for (joint, landmark) in [("cmc", 41.0), ("mcp", 40.0)] {
            let n = number(&format!("{side}.thumb.{joint}"), "greiner_landmark");
            assert_eq!((n.value, n.unit, n.source), (landmark, Unit::Count, Source::Engine), "{side} {joint}");
            assert!(find(&format!("{side}.thumb.{joint}"), "stands_for").is_none(), "{side} {joint}");
        }
        let (cmc, tip) = (format!("{side}.thumb.cmc"), format!("{side}.thumb.tip"));
        assert!((number(&cmc, "link").value - hand.link).abs() < 1e-12, "{side}: the chain's link on cmc");
        assert!(find(&cmc, "link_filed").is_none(), "{side}: the thumb's link_filed left on cmc");
        assert!((number(&tip, "link").value - hand.thumb.link).abs() < 1e-12, "{side}");
        assert!((number(&tip, "link_filed").value - 0.1234).abs() < 1e-12, "{side}");
        assert!((number(&format!("{side}.thumb.nail"), "width").value - 0.8 * hand.thumb.breadth).abs() < 1e-12);
        assert!((number(&format!("{side}.thumb.nail"), "length").value - 0.5 * hand.thumb.segments[2]).abs() < 1e-12);
    }
}

/// Part 9's source ranges, the shares typed from the text's table (man; woman), times the
/// person's own hand link (or `hand_breadth` for the IP breadth), each held to the printed sixth
/// decimal of its share (section 11's rounding rule: the SD widened too); every default inside its
/// range on the median two and the forty. θ carries none: it is unresolved until request 5, the
/// angle of Greiner's own ratio compared beside it (43.336; 42.551 degrees, typed from the text).
#[test]
fn the_thumbs_ranges_are_part_9s() {
    use vinculum::SourceRange as R;
    // (node, number, of the breadth, [man, woman] [least, most]).
    let table: [(&str, &str, bool, [[f64; 2]; 2]); 6] = [
        ("thumb.cmc", "tip_from_wrist", false, [[0.401236, 0.632311], [0.396179, 0.644925]]),
        ("thumb.tip", "link", false, [[0.522231, 0.746722], [0.502101, 0.736754]]),
        ("thumb.ip", "proximal", false, [[0.061167, 0.155824], [0.057719, 0.157555]]),
        ("thumb.tip", "distal", false, [[0.136212, 0.218565], [0.131129, 0.214186]]),
        ("thumb.ip", "breadth", true, [[0.220011, 0.311013], [0.207417, 0.310887]]),
        ("web.1", "height", false, [[0.282256, 0.429786], [0.274234, 0.431825]]),
    ];
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        for side in ["hand_l", "hand_r"] {
            for (node, name, of_breadth, ends) in table {
                let n = out.iter().find(|n| n.name == format!("{side}.{node}")).and_then(|n| n.numbers.iter().find(|x| x.name == name)).unwrap_or_else(|| panic!("no {name} on {node}"));
                let R::Range(r) = &n.range else { panic!("{sex:?} {side} {node} {name}: {:?}", n.range) };
                assert_eq!((&r.kind, r.source.as_str(), &r.sample, r.sum.as_ref()), (&vinculum::RangeKind::Human { sample: ["greiner-1991-men", "greiner-1991-women"][row].into() }, B10_GREINER, &typed_sample(row), None), "{node} {name}");
                let (of, within) = if of_breadth { (hand.breadth, 5.0e-7) } else { (hand.link, 5.0e-7) };
                let [least, most] = ends[row];
                assert!((r.least / of - least).abs() <= within && (r.most / of - most).abs() <= within, "{sex:?} {node} {name}: [{}, {}] against [{least}, {most}]", r.least / of, r.most / of);
                assert!(n.outside().is_none(), "{sex:?} {node} {name} {} outside", n.value);
            }
            // θ: the engine's, unresolved until request 5, Greiner's own ratio's angle beside it.
            let turn = out.iter().find(|n| n.name == format!("{side}.thumb.cmc")).and_then(|n| n.numbers.iter().find(|x| x.name == "turn")).expect("the thumb's turn");
            assert_eq!((&turn.source, &turn.range, turn.sample.as_ref()), (&Source::Engine, &R::Unresolved { item: "fabrica.12.request5".into() }, None), "{sex:?} {side}");
            assert_eq!(turn.compared.len(), 1, "{sex:?} {side}");
            let c = &turn.compared[0];
            assert_eq!((c.source.as_str(), &c.sample, c.unit), (B10_GREINER, &typed_sample(row), Unit::Deg), "{sex:?} {side}");
            assert!((c.reads - [43.336, 42.551][row]).abs() < 5.0e-4, "{sex:?} {side}: Greiner's angle {}", c.reads);
        }
    }
    for (name, man) in forty() {
        let plan = crate::homo::plan_for(&man).unwrap();
        let outside: Vec<String> = facies::outside_sources(&plan).into_iter().filter(|o| o.feature == "fingers" || o.feature == "web").map(|o| format!("{:?} {}", o.point, o.number)).collect();
        assert!(outside.is_empty(), "{name}: {outside:?}");
    }
}

/// Point 8 of the slice: placing the thumb moves no finger. Every finger's and webs 2 to 4's asked
/// point, on both hands, is bit for bit what the plan with the thumb and web 1 left out (the plan
/// before the thumb was placed, by a test-only fault) asks; that plan has the fingers' 46 nodes.
#[test]
fn placing_the_thumb_moves_no_finger() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let (s, body, out) = emitted(&man);
        let (_, _, before) = with_faults(thumb(ThumbFault::Omitted), || emitted(&man));
        assert_eq!(before.iter().filter(|n| n.name.starts_with("hand_")).count(), 46, "{sex:?}");
        let with: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let without: Vec<Node> = body.iter().chain(&before).cloned().collect();
        let (now, then) = (points(&s, &with), points(&s, &without));
        let mut compared = 0;
        for (name, p) in &then {
            if name.starts_with("hand_") && name.contains(".web.") || DIGITS.iter().any(|d| name.contains(&format!(".{d}."))) {
                assert_eq!(now[name].map(f64::to_bits), p.map(f64::to_bits), "{sex:?} {name}");
                compared += 1;
            }
        }
        assert_eq!(compared, 46, "{sex:?}");
    }
}

/// Section 6, "What each number's source label is now" (2026-12-08), on every finger's `mcp` of
/// both hands of the median two: `chain_factor`, `c`, the engine's own ratio with no source range,
/// the same on the four; `length` filed (Greiner's, his sample), equal to `c` x `s` x the link
/// sum typed here; `tip_from_wrist` the engine's own (it depends on the 6 degree pose), with one
/// comparison record, Greiner's height share times L in metres, his sample; `height_filed` as
/// printed.
#[test]
fn the_fingers_lengths_say_what_they_are() {
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        let link = man.body().dimension("hand").unwrap() / 1000.0;
        let q = [T_INDEX_LINK[row] - T_P[row][0] - T_M[row][0], T_Q[row][0], T_Q[row][1], T_Q[row][2]];
        for side in ["hand_l", "hand_r"] {
            for (k, digit) in DIGITS.iter().enumerate() {
                let node = out.iter().find(|n| n.name == format!("{side}.{digit}.mcp")).unwrap();
                let number = |name: &str| node.numbers.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("{sex:?} {side} {digit}: no {name}")).clone();
                let c = number("chain_factor");
                assert_eq!((c.unit, &c.source, &c.range, c.sample.as_ref()), (Unit::Ratio, &Source::Engine, &vinculum::SourceRange::NotSourced, None), "{sex:?} {side} {digit}");
                assert!((c.value - [0.960513, 0.963051][row]).abs() < 1e-6, "{sex:?} {side} {digit}: c {}", c.value);
                assert_eq!(c.value.to_bits(), hand.factor.to_bits());
                let length = number("length");
                assert_eq!((&length.source, length.sample.as_ref()), (&Source::Filed(B10_GREINER.into()), Some(&typed_sample(row))), "{sex:?} {side} {digit}");
                let sum = T_P[row][k] + T_M[row][k] + q[k];
                assert!((length.value - c.value * hand.scale * sum / 100.0).abs() < 1e-12, "{sex:?} {side} {digit}: length {}", length.value);
                let tip = number("tip_from_wrist");
                assert_eq!((tip.unit, &tip.source, tip.sample.as_ref(), tip.compared.len()), (Unit::M, &Source::Engine, None, 1), "{sex:?} {side} {digit}");
                let compared = &tip.compared[0];
                assert_eq!((compared.source.as_str(), &compared.sample, compared.unit), (B10_GREINER, &typed_sample(row), Unit::M), "{sex:?} {side} {digit}");
                assert!((compared.reads - link * T_H[row][k] / T_H[row][1]).abs() < 1e-12, "{sex:?} {side} {digit}: compared {}", compared.reads);
                assert!((number("height_filed").value - T_H[row][k] / 100.0).abs() < 1e-12);
            }
        }
    }
}

/// The nine joints with a breadth and a circumference (section 12, "The fingers' thickness,
/// derived", part 1), the node under each hand, and A9's rows typed again here (cm, [man, woman]:
/// the breadth, its SD, the circumference; A9 prints women first).
const T_JOINTS: [(&str, [[f64; 3]; 2]); 9] = [
    ("thumb.ip", [[2.40, 0.13, 7.23], [2.06, 0.13, 6.30]]),
    ("index.pip", [[2.30, 0.16, 6.84], [1.99, 0.13, 6.12]]),
    ("index.dip", [[2.01, 0.15, 5.74], [1.73, 0.12, 5.08]]),
    ("middle.pip", [[2.25, 0.16, 6.96], [1.93, 0.13, 6.13]]),
    ("middle.dip", [[1.98, 0.14, 5.78], [1.71, 0.11, 5.09]]),
    ("ring.pip", [[2.14, 0.15, 6.49], [1.84, 0.12, 5.74]]),
    ("ring.dip", [[1.85, 0.14, 5.38], [1.58, 0.11, 4.68]]),
    ("little.pip", [[1.92, 0.13, 5.78], [1.65, 0.11, 5.06]]),
    ("little.dip", [[1.74, 0.13, 4.92], [1.47, 0.11, 4.25]]),
];

/// The text's table (part 1), typed: the depth at Greiner's means (cm, six decimals) and, on the
/// median two, the breadth, the girth and the depth (mm, three decimals), [man, woman].
const T_DEPTHS: [([f64; 2], [[f64; 3]; 2]); 9] = [
    ([2.200600, 1.949949], [[23.432, 70.590, 21.485], [20.251, 61.933, 19.169]]),
    ([2.050914, 1.905656], [[22.456, 66.782, 20.024], [19.563, 60.164, 18.734]]),
    ([1.634520, 1.499930], [[19.624, 56.042, 15.959], [17.007, 49.940, 14.745]]),
    ([2.180602, 1.972364], [[21.968, 67.953, 21.290], [18.973, 60.262, 19.390]]),
    ([1.694098, 1.527832], [[19.332, 56.433, 16.540], [16.811, 50.038, 15.020]]),
    ([1.990306, 1.814152], [[20.894, 63.365, 19.432], [18.088, 56.428, 17.834]]),
    ([1.569249, 1.396553], [[18.062, 52.527, 15.321], [15.533, 46.008, 13.729]]),
    ([1.757875, 1.570809], [[18.746, 56.433, 17.163], [16.221, 49.743, 15.442]]),
    ([1.381891, 1.230313], [[16.988, 48.036, 13.492], [14.451, 41.780, 12.095]]),
];

/// A number on a node of the emitted plan.
fn number_on(out: &[Node], node: &str, name: &str) -> vinculum::Number {
    let n = out.iter().find(|n| n.name == node).unwrap_or_else(|| panic!("no node {node}"));
    n.numbers.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("no number {name} on {node}")).clone()
}

/// The person's breadth, girth and depth at each of the nine joints, from [`Hand`] (metres).
fn joints_of(hand: &Hand) -> [[f64; 3]; 9] {
    let f = &hand.fingers;
    let t = &hand.thumb;
    let at = |d: usize, k: usize| [f[d].breadths[k], f[d].girths[k], f[d].depths[k]];
    [[t.breadth, t.girth, t.depth], at(0, 0), at(0, 1), at(1, 0), at(1, 1), at(2, 0), at(2, 1), at(3, 0), at(3, 1)]
}

/// Part 1's table on the median two, on both hands' nodes: each girth `σ` times A9's circumference
/// typed here, each depth `σ` times the table at Greiner's means ("One scale", bit for bit) and the
/// ellipse's by the engine's `other_half` on the person's own breadth and girth to 1e-15 m (the two
/// differ by rounding only: at most 3.5e-16 m, 1.7e-14 of the depth, measured over `σ` 0.75 to
/// 1.245 on all eighteen rows when the table replaced the solver), within 0.001 mm of the text's
/// median column (and the breadth and girth columns too), and the depth over `σ` within 1e-6 cm of
/// the text's depth at Greiner's means.
#[test]
fn the_depths_are_the_texts_table() {
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        let sigma = hand.breadth_scale;
        let table = [THUMB_IP_MEAN_DEPTH[row], MEAN_DEPTH[row][0][0], MEAN_DEPTH[row][0][1], MEAN_DEPTH[row][1][0], MEAN_DEPTH[row][1][1], MEAN_DEPTH[row][2][0], MEAN_DEPTH[row][2][1], MEAN_DEPTH[row][3][0], MEAN_DEPTH[row][3][1]];
        for (j, &[b, g, d]) in joints_of(&hand).iter().enumerate() {
            let (node, rows) = T_JOINTS[j];
            let (means, median) = T_DEPTHS[j];
            let [tb, _, tc] = rows[row];
            assert!((g - sigma * tc / 100.0).abs() <= 1e-15, "{sex:?} {node}: girth {g} against sigma x {tc} cm");
            assert!((b - sigma * tb / 100.0).abs() <= 1e-15, "{sex:?} {node}: breadth {b}");
            assert_eq!(d.to_bits(), (sigma * table[j]).to_bits(), "{sex:?} {node}: the depth not sigma times the table's");
            let solved = 2.0 * crate::homo::other_half(b / 2.0, g);
            assert!((d - solved).abs() <= 1e-15, "{sex:?} {node}: the depth {d} against other_half's {solved}");
            for (k, what) in ["breadth", "girth", "depth"].into_iter().enumerate() {
                let got = [b, g, d][k] * 1000.0;
                assert!((got - median[row][k]).abs() <= 0.001, "{sex:?} {node} {what}: {got} mm against the text's {}", median[row][k]);
            }
            assert!((d / sigma * 100.0 - means[row]).abs() <= 1e-6, "{sex:?} {node}: {} cm at Greiner's means against {}", d / sigma * 100.0, means[row]);
            for side in ["hand_l", "hand_r"] {
                let at = format!("{side}.{node}");
                for (name, value) in [("breadth", b), ("girth", g), ("depth", d), ("girth_filed", tc / 100.0), ("breadth_filed", tb / 100.0)] {
                    assert_eq!(number_on(&out, &at, name).value.to_bits(), value.to_bits(), "{sex:?} {at} {name}");
                }
            }
        }
    }
}

/// The table of depths at Greiner's means (`MEAN_DEPTH`, `THUMB_IP_MEAN_DEPTH`; review 23's
/// first finding) against the solver: each of the eighteen recomputed here by `homo::other_half` from the rows'
/// printed breadth and circumference (metres), and equal within 1e-12 m. Not bit for bit: the table
/// was printed from these very results to 17 significant digits and reads back to the same bits
/// today, but what it must hold is the depth, not `dmath`'s last bit; 1e-12 m is a millionth of the
/// 0.001 mm the text gives the depths to and under the polygon's own 4e-6 mm, while a digit
/// mistyped in the table or a row moves a depth by far more (0.01 cm on a girth: about 1.6e-5 m).
/// The text's column at the means (cm, six decimals) is held too, within 1e-6 cm.
#[test]
fn the_mean_depths_are_other_halfs() {
    let solve = |b: f64, c: f64| 2.0 * crate::homo::other_half(b / 100.0 / 2.0, c / 100.0);
    for row in 0..2 {
        let mut joints = vec![("thumb.ip", THUMB_IP_MEAN_DEPTH[row], THUMB_IP_BREADTH[row].0, THUMB_IP_GIRTH[row])];
        for (d, digit) in DIGITS.iter().enumerate() {
            joints.push((digit, MEAN_DEPTH[row][d][0], PIP_BREADTH[row][d], PIP_GIRTH[row][d]));
            joints.push((digit, MEAN_DEPTH[row][d][1], DIP_BREADTH[row][d], DIP_GIRTH[row][d]));
        }
        assert_eq!(joints.len(), 9);
        for (j, (name, table, b, c)) in joints.into_iter().enumerate() {
            let solved = solve(b, c);
            assert!((table - solved).abs() <= 1e-12, "row {row} {name} ({j}): the table {table:e} against other_half's {solved:e}");
            assert!((table * 100.0 - T_DEPTHS[j].0[row]).abs() <= 1e-6, "row {row} {name}: {} cm against the text's {}", table * 100.0, T_DEPTHS[j].0[row]);
        }
    }
}

/// Part 2: the woman's middle PIP is deeper than broad (`D`/`B` 1.0220 at Greiner's means and on
/// every body), and is emitted as it is: no clamp and no swap (`breadth` the across size, `depth`
/// the depth). The only one of the eighteen on the means.
#[test]
fn the_womans_middle_pip_is_deeper_than_broad_as_it_is() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        let deeper: Vec<&str> = joints_of(&hand).iter().zip(T_JOINTS).filter(|([b, _, d], _)| d > b).map(|(_, (node, _))| node).collect();
        if sex == Sex::Female {
            assert_eq!(deeper, ["middle.pip"]);
            let [b, _, d] = joints_of(&hand)[3];
            assert!((d / b - 1.0220).abs() < 5.0e-5, "{}", d / b);
            for side in ["hand_l", "hand_r"] {
                let at = format!("{side}.middle.pip");
                let (nb, nd) = (number_on(&out, &at, "breadth").value, number_on(&out, &at, "depth").value);
                assert_eq!((nb.to_bits(), nd.to_bits()), (b.to_bits(), d.to_bits()), "{at}");
                assert!(nd > nb, "{at}: {nd} against {nb}");
            }
        } else {
            assert!(deeper.is_empty(), "{deeper:?}");
        }
    }
}

/// The lead's decisions (2026-12-08): `girth`, `girth_filed` and `depth` filed under A9's id
/// (`A9-hand-dimensions.section1`, typed here), metres, Greiner's sample; `girth` and `depth`
/// unresolved until request 6 (`fabrica.12.request6`, typed here), the text's computed depth ranges
/// not attached; `girth_filed` with none.
#[test]
fn the_thickness_is_labelled_as_the_decisions_say() {
    use vinculum::SourceRange as R;
    assert_eq!((A9_GREINER, GIRTH_UNRESOLVED), ("A9-hand-dimensions.section1", "fabrica.12.request6"));
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let (_, _, out) = emitted(&person(sex));
        for side in ["hand_l", "hand_r"] {
            for (node, _) in T_JOINTS {
                let at = format!("{side}.{node}");
                for (name, range) in [("girth", R::Unresolved { item: "fabrica.12.request6".into() }), ("depth", R::Unresolved { item: "fabrica.12.request6".into() }), ("girth_filed", R::NotSourced)] {
                    let x = number_on(&out, &at, name);
                    assert_eq!((x.unit, &x.source, x.sample.as_ref(), &x.range), (Unit::M, &Source::Filed("A9-hand-dimensions.section1".into()), Some(&typed_sample(row)), &range), "{sex:?} {at} {name}");
                    assert!(x.compared.is_empty() && x.extension.is_none(), "{sex:?} {at} {name}");
                }
            }
        }
    }
}

/// Part 5 and the lead's decisions: each finger's PIP and DIP breadth carries a human range of
/// Greiner's sample on its share of `hand_breadth` by part 9's rule (`facies::human_ratio`'s
/// arithmetic, recomputed here: every printed value, the SD included, widened by 0.005 cm), times
/// the person's own `hand_breadth`. The text's printed shares (part 5; index PIP, man: 0.19900 is
/// (2.30 − 0.005 − 3 × (0.16 + 0.005)) / 9.045) are typed here and held to that arithmetic.
#[test]
fn the_breadths_carry_part_9s_ranges() {
    use vinculum::SourceRange as R;
    // The text's printed shares, [man, woman] [least, most], joints in T_JOINTS' order but the thumb.
    let printed: [[[f64; 2]; 2]; 8] = [
        [[0.19900, 0.30991], [0.19862, 0.30208]],
        [[0.17026, 0.27449], [0.16970, 0.26558]],
        [[0.19348, 0.30437], [0.19107, 0.29452]],
        [[0.17026, 0.26785], [0.17096, 0.25928]],
        [[0.18463, 0.28888], [0.18353, 0.27942]],
        [[0.15589, 0.25346], [0.15462, 0.24292]],
        [[0.16694, 0.25789], [0.16342, 0.25173]],
        [[0.14704, 0.23796], [0.14079, 0.22907]],
    ];
    let h = 0.005;
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let hand = Hand::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        let over = T_BREADTH[row];
        for (j, (node, rows)) in T_JOINTS.iter().enumerate().skip(1) {
            let [b, sd, _] = rows[row];
            let (least, most) = ((b - h - 3.0 * (sd + h)) / (over + h), (b + h + 3.0 * (sd + h)) / (over - h));
            let [pl, pm] = printed[j - 1][row];
            assert!((least - pl).abs() < 5.0e-6 && (most - pm).abs() < 5.0e-6, "{sex:?} {node}: the text's printed shares");
            for side in ["hand_l", "hand_r"] {
                let x = number_on(&out, &format!("{side}.{node}"), "breadth");
                let R::Range(r) = &x.range else { panic!("{sex:?} {side} {node}: {:?}", x.range) };
                assert_eq!((&r.kind, r.source.as_str(), &r.sample, r.sum.as_ref()), (&vinculum::RangeKind::Human { sample: ["greiner-1991-men", "greiner-1991-women"][row].into() }, B10_GREINER, &typed_sample(row), None), "{sex:?} {node}");
                assert!((r.least - least * hand.breadth).abs() < 1e-15 && (r.most - most * hand.breadth).abs() < 1e-15, "{sex:?} {node}: [{}, {}]", r.least / hand.breadth, r.most / hand.breadth);
                assert!(x.outside().is_none(), "{sex:?} {side} {node} {} outside", x.value);
            }
        }
    }
}

/// The perimeter of the ellipse of half sizes `a` and `b` by the Gauss–Kummer series (part 1),
/// thirty terms: independent of `homo::perimeter`.
fn series_perimeter(a: f64, b: f64) -> f64 {
    let q = (a - b) / (a + b);
    let h = q * q;
    let (mut sum, mut c, mut hn) = (0.0, 1.0, 1.0);
    for n in 0..30 {
        sum += c * c * hn;
        c *= (0.5 - n as f64) / (n as f64 + 1.0);
        hn *= h;
    }
    dmath::PI * (a + b) * sum
}

/// The full depth of the ellipse of full breadth `breadth` and perimeter `girth` by the series, by
/// halving within part 1's bracket.
fn series_depth(breadth: f64, girth: f64) -> f64 {
    let a = breadth / 2.0;
    let pi2 = dmath::PI * dmath::PI;
    let (mut lo, mut hi) = ((girth * girth / (2.0 * pi2) - a * a).max(0.0).sqrt(), (girth * girth / 16.0 - a * a).sqrt());
    assert!(series_perimeter(a, lo) <= girth && series_perimeter(a, hi) >= girth, "the bracket");
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if series_perimeter(a, mid) < girth { lo = mid } else { hi = mid }
    }
    lo + hi
}

/// Part 1's bound measured on the engine's own `homo::other_half` (the text measured a replica):
/// against the series' depth, the engine's is long (the polygon is short) by at most 3.0e-6 mm on
/// the median two (the text's bound for each row) and 4e-6 mm at the grid's largest `σ`
/// (1.180868; 1.162134, part 6).
#[test]
fn other_halfs_error_is_within_the_texts_bound() {
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let hand = Hand::of(&person(sex)).unwrap();
        let largest = [1.180868, 1.162134][row];
        for (j, &[b, g, d]) in joints_of(&hand).iter().enumerate() {
            let over = d - series_depth(b, g);
            assert!(over > 0.0 && over <= 3.0e-9, "{sex:?} {}: the engine's depth {over} m off the series'", T_JOINTS[j].0);
            let [tb, _, tc] = T_JOINTS[j].1[row];
            let (b, g) = (largest * tb / 100.0, largest * tc / 100.0);
            let over = 2.0 * crate::homo::other_half(b / 2.0, g) - series_depth(b, g);
            assert!(over > 0.0 && over <= 4.0e-9, "{sex:?} {} at the largest sigma: {over} m", T_JOINTS[j].0);
        }
    }
}

/// Why the two relations come first: `other_half` returns a value pinned at its bracket's end with
/// no error (part 1), so each seeded input it would have answered silently is refused instead,
/// with the girth and the bound as its two sides.
#[test]
fn the_depths_relations_come_before_other_half() {
    let man = person(Sex::Male);
    let hand = Hand::of(&man).unwrap();
    let guard = depth_guard();
    assert!((guard[0] - 2.422112).abs() < 5.0e-7 && (guard[1] - 4.844224).abs() < 5.0e-7, "{guard:?}");
    let [b, g] = [hand.fingers[3].breadths[1], hand.fingers[3].girths[1]];
    // Ten times the girth: other_half pins at 8 half breadths; the guard refuses.
    assert!((2.0 * crate::homo::other_half(b / 2.0, 10.0 * g) - 8.0 * b).abs() < 1e-12, "not pinned");
    assert_eq!(depth_of("little", b, 10.0 * g, guard), Err(Refused::Relation { digit: "little", relation: DEPTH_GUARD, left: 10.0 * g, right: guard[1] * b }));
    // The girth as the breadth: no ellipse; other_half pins at 0.05 half breadths.
    assert!((2.0 * crate::homo::other_half(b / 2.0, b) - 0.05 * b).abs() < 1e-12, "not pinned");
    assert_eq!(depth_of("little", b, b, guard), Err(Refused::Relation { digit: "little", relation: GIRTH_EXISTS, left: b, right: 2.0 * b }));
    assert_eq!(depth_of("little", b, 2.2 * b, guard), Err(Refused::Relation { digit: "little", relation: DEPTH_GUARD, left: 2.2 * b, right: guard[0] * b }));
    assert!(depth_of("little", b, g, guard).is_ok());
}
