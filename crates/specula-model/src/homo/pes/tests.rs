//! The toes as numbers at nodes (FABRICA section 12, "The toes, placed"; build item 24).

use super::*;
use crate::homo::{facies, Homo, PlanRefused, SHAPING};
use crate::nervus::planum;
use crate::nervus::sectio::Skeleton;
use crate::nervus::vinculum::{self, Node, Twin, MAX_NODES};
use specula_corpus::{Body, Joint, Side};
use std::collections::BTreeMap;

/// The body's asked nodes on each median body, the face's and the hands' (manus's pins).
const BODY_NODES: usize = 353;
const FACE_NODES: usize = 52;
const FINGER_NODES: usize = 58;
/// The feet's: 13 a foot, 26 a person, 489 in all with the body's, the face's and the hands'
/// (part 6).
const TOE_NODES: usize = 26;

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

/// Part 3 to 7's printed table of one sex: bases along and across, breadths, tips, shares, tip
/// shares, heights, and `d` with the lateral point (mm or shares).
type Printed = ([f64; 5], [f64; 5], [f64; 5], [f64; 5], [f64; 5], [f64; 4], [f64; 4], [f64; 2]);
/// A node's numbers: name, label, range statement.
type Labels = Vec<(&'static str, &'static str, &'static str)>;
/// A range row: node, number, over the breadth, Seal's, [man, woman] [least, most].
type RangeRow = (&'static str, &'static str, bool, bool, [[f64; 2]; 2]);

fn near(what: &str, got: f64, want: f64, within: f64) {
    assert!((got - want).abs() <= within, "{what}: {got} against {want} (within {within})");
}

// The rows typed again here from FABRICA section 12, "The toes, placed", part 1 (cm; men, women).
const T_P8: [f64; 2] = [3.91, 3.59];
const T_P9: [f64; 2] = [2.20, 1.94];
const T_P10: [f64; 2] = [2.55, 2.30];
const T_P11: [f64; 2] = [2.93, 2.70];
const T_P24: [f64; 2] = [19.67, 17.75];
const T_P25: [f64; 2] = [26.96, 24.38];
const T_P26: [f64; 2] = [10.09, 9.14];
const T_P27: [f64; 2] = [16.66, 14.92];
const T_P33: [f64; 2] = [7.19, 6.44];
const T_SEAL: [[f64; 5]; 2] = [[23.13, 22.74, 21.93, 20.60, 18.99], [21.30, 20.85, 20.18, 19.02, 17.53]];
// Domínguez-Maldonado 2014's rows typed again here from section 12, "The toes' joints", part 1
// (mm, heads I to V against II; men, women), and row V's percentage of ray II.
const T_DOM: [[f64; 5]; 2] = [[0.58, 0.0, -4.87, -12.33, -21.93], [1.43, 0.0, -3.87, -9.60, -17.88]];
const T_DOM_V: [f64; 2] = [-17.05, -15.54];

/// The person's foot re-derived from the rows typed here by parts 2 to 5's words, and each joint by
/// section 12's part 3 (`R` = `P_V` over its percentage, `R_k` = `R` + `P_k`, `x_k` = `v_k` − `v_2`,
/// `a_k` = √(`R_k`² − `x_k`²), `α_k` = (`a_1` − `a_k`) / (`a_1` − `a_5`), `u_k` = `BL` − `drop` `α_k`,
/// all in metres), to 1e-9 m.
fn rows_hold(man: &Homo) -> Result<(), String> {
    let f = Foot::of(man).map_err(|e| e.to_string())?;
    let row = usize::from(man.body().sex() == Sex::Female);
    let d = |name: &str| man.body().dimension(name).unwrap() / 1000.0;
    let (fl, bl, b) = (d("foot_length"), d("ball_of_foot_length"), d("foot_breadth_horizontal"));
    let mut out = Vec::new();
    let mut close = |what: String, got: f64, want: f64| {
        if (got - want).abs().partial_cmp(&1e-9).is_none_or(|o| o == std::cmp::Ordering::Greater) {
            out.push(format!("{what}: {got} against {want}"));
        }
    };
    let drop = b * (T_P24[row] - T_P27[row]) / T_P26[row];
    close("d".into(), f.drop, drop);
    close("lateral".into(), f.lateral, bl - drop);
    close("medial".into(), f.medial, bl);
    let w = T_P33[row] / T_P26[row];
    let shares = [0.4 * w, 0.3 * w, 0.3 * w, (1.0 - w) * 0.8 / 1.5, (1.0 - w) * 0.7 / 1.5];
    let mut before = 0.0;
    let cs: [f64; 5] = std::array::from_fn(|k| {
        let c = before + shares[k] / 2.0;
        before += shares[k];
        c
    });
    let r = (T_DOM[row][4] / 1000.0) / (T_DOM_V[row] / 100.0);
    close("R".into(), f.ray_2, r);
    let a = |k: usize| {
        let (rk, xk) = (r + T_DOM[row][k] / 1000.0, b * (0.5 - cs[k]) - b * (0.5 - cs[1]));
        (rk * rk - xk * xk).sqrt()
    };
    for k in 0..5 {
        let c = cs[k];
        let t = &f.toes[k];
        let tip = fl * T_SEAL[row][k] / T_SEAL[row][0];
        let alpha = (a(0) - a(k)) / (a(0) - a(4));
        let joint = bl - drop * alpha;
        close(format!("{k} share"), t.share, shares[k]);
        close(format!("{k} ball line along"), t.ball_line[0], bl - drop * c);
        close(format!("{k} across"), t.ball_line[1], b * (0.5 - c));
        close(format!("{k} stagger"), t.stagger, alpha);
        close(format!("{k} joint"), t.joint, joint);
        close(format!("{k} tip"), t.tip, tip);
        close(format!("{k} free"), t.free, tip - joint);
    }
    for (k, h) in [T_P9, T_P10, T_P8, T_P11].into_iter().enumerate() {
        close(format!("height {k}"), f.heights[k], fl * h[row] / T_P25[row]);
    }
    if out.is_empty() { Ok(()) } else { Err(out.join("; ")) }
}

#[test]
fn the_toes_are_the_rows_on_the_median_two() {
    for sex in [Sex::Male, Sex::Female] {
        rows_hold(&person(sex)).unwrap();
    }
}

/// The median two against the text's tables as printed (parts 2 to 5 and 7; mm to two places, so
/// within half a printed digit and the corpus's four places, 0.006 mm; shares to six places).
#[test]
fn the_median_two_are_the_texts_table() {
    let mm = 1.0e-3;
    let table = PRINTED;
    let cs = [[0.142518, 0.391923, 0.605699, 0.789231, 0.932937], [0.140919, 0.387528, 0.598906, 0.783370, 0.931073]];
    let (frees, ahead) = (FREES, AHEAD);
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let f = Foot::of(&person(sex)).unwrap();
        let (along, across, breadth, tip, share, tip_share, heights, [d, lateral]) = table[row];
        let within = 0.006 * mm;
        for k in 0..5 {
            near(&format!("{sex:?} {k} along"), f.toes[k].joint, along[k] * mm, within);
            near(&format!("{sex:?} {k} ball line along"), f.toes[k].ball_line[0], BALL_LINE[row][k] * mm, within);
            near(&format!("{sex:?} {k} moved"), f.toes[k].joint - f.toes[k].ball_line[0], MOVED[row][k] * mm, within);
            // 1e-6, not 5e-7: the man's toe 3 is 0.13755548 printed 0.137555, 4.8e-7 from the pin
            // (review rev-digiti/2, finding 3), so a change of 2e-8 in the corpus would break it.
            near(&format!("{sex:?} {k} stagger"), f.toes[k].stagger, STAGGER[row][k], 1.0e-6);
            near(&format!("{sex:?} {k} free"), f.toes[k].free, frees[row][k] * mm, within);
            near(&format!("{sex:?} {k} across"), f.toes[k].ball_line[1], across[k] * mm, within);
            near(&format!("{sex:?} {k} breadth"), f.toes[k].share * f.breadth, breadth[k] * mm, within);
            near(&format!("{sex:?} {k} tip"), f.toes[k].tip, tip[k] * mm, within);
            near(&format!("{sex:?} {k} share"), f.toes[k].share, share[k], 5.0e-7);
            // `c` as printed is halved from the printed shares (the man's hallux: 0.285035 / 2 =
            // 0.1425175, printed 0.142518, where the exact 0.1425173 rounds to 0.142517): 1e-6.
            near(&format!("{sex:?} {k} c"), f.toes[k].c, cs[row][k], 1.0e-6);
            if k > 0 {
                near(&format!("{sex:?} {k} tip share"), f.toes[k].tip_share, tip_share[k - 1], 5.0e-7);
            }
        }
        for k in 0..4 {
            near(&format!("{sex:?} height {k}"), f.heights[k], heights[k] * mm, within);
        }
        near(&format!("{sex:?} d"), f.drop, d * mm, within);
        near(&format!("{sex:?} lateral"), f.lateral, lateral * mm, within);
        near(&format!("{sex:?} d share"), f.drop / f.breadth, [0.298315, 0.309628][row], 5.0e-7);
        near(&format!("{sex:?} scale"), f.scale, SCALE[row], 5.0e-7);
        near(&format!("{sex:?} fifth ahead of lateral"), f.toes[4].tip - f.lateral, ahead[row] * mm, within);
        // Section 12, part 3: ray II's length; toe 2's joint ahead of the hallux's (a printed
        // figure, not a relation); the hallux the longer from its joint, by 6.24; 5.97 (reported,
        // not refused: part 9).
        near(&format!("{sex:?} R"), f.ray_2, [128.62, 115.06][row] * mm, within);
        near(&format!("{sex:?} toe 2 ahead of the hallux"), f.toes[1].joint - f.toes[0].joint, [1.67, 0.77][row] * mm, within);
        assert!(f.toes[0].free > f.toes[1].free, "{sex:?}");
        near(&format!("{sex:?} the hallux the longer from its joint"), f.toes[0].free - f.toes[1].free, [6.24, 5.97][row] * mm, within);
        // Part 9: the first-to-fifth line's shares at toes 2 to 4 and each joint's margin ahead of it.
        let line = [[0.315535, 0.585994, 0.818189], [0.312102, 0.579618, 0.813071]];
        let margin = [[0.370521, 0.448439, 0.318303], [0.338949, 0.426239, 0.319809]];
        for k in 1..4 {
            let share = (f.toes[k].c - f.toes[0].c) / (f.toes[4].c - f.toes[0].c);
            near(&format!("{sex:?} {k} line share"), share, line[row][k - 1], 5.0e-7);
            // The margins as part 9 prints them, each the exact value rounded (the man's toe 2:
            // 0.3155354 less −0.0549852 is 0.3705206, printed 0.370521).
            near(&format!("{sex:?} {k} margin"), share - f.toes[k].stagger, margin[row][k - 1], 5.0e-7);
        }
        // Part 7: toes 2 to 4's joints off the line through the hallux's and the fifth's, measured
        // square to it, ahead.
        let (p1, p5) = ([f.toes[0].joint, f.toes[0].ball_line[1]], [f.toes[4].joint, f.toes[4].ball_line[1]]);
        let (du, dv) = (p5[0] - p1[0], p5[1] - p1[1]);
        for k in 1..4 {
            // Signed so that ahead of the line (toward +u) is positive.
            let off = ((f.toes[k].ball_line[1] - p1[1]) * du - (f.toes[k].joint - p1[0]) * dv) / (du * du + dv * dv).sqrt();
            near(&format!("{sex:?} {k} off the hinge's line"), off, OFF_THE_LINE[row][k - 1] * mm, within);
        }
    }
}

/// Section 12, part 3: the ball-line points' along (the old bases), the move to each joint, and
/// `α_k`; part 7: toes 2 to 4's joints off the hinge's line ([man, woman]; mm or shares).
const BALL_LINE: [[f64; 5]; 2] = [[196.60, 189.03, 182.53, 176.95, 172.59], [178.01, 170.93, 164.86, 159.56, 155.32]];
const MOVED: [[f64; 5]; 2] = [[4.33, 13.58, 14.23, 8.79, -2.04], [4.05, 11.90, 12.79, 8.33, -1.98]];
const STAGGER: [[f64; 5]; 2] = [[0.0, -0.054985, 0.137555, 0.499886, 1.0], [0.0, -0.026847, 0.153379, 0.493262, 1.0]];
const OFF_THE_LINE: [[f64; 3]; 2] = [[10.53, 12.75, 9.05], [9.06, 11.39, 8.55]];

/// Parts 2 to 5 and 7's printed tables, [man, woman] (mm or shares; `Printed`'s order).
const PRINTED: [Printed; 2] = [
        (
            [200.93, 202.61, 196.75, 185.75, 170.55],
            [36.41, 11.01, -10.77, -29.46, -44.10],
            [29.03, 21.77, 21.77, 15.61, 13.66],
            [271.18, 266.61, 257.11, 241.52, 222.64],
            [0.285035, 0.213776, 0.213776, 0.153287, 0.134126],
            [0.983139, 0.948119, 0.890618, 0.821012],
            [22.13, 25.65, 39.33, 29.47],
            [30.39, 170.55],
        ),
        (
            [182.05, 182.82, 177.65, 167.89, 153.34],
            [33.29, 10.43, -9.17, -26.27, -39.97],
            [26.13, 19.60, 19.60, 14.61, 12.78],
            [246.29, 241.09, 233.34, 219.93, 202.70],
            [0.281838, 0.211379, 0.211379, 0.157549, 0.137856],
            [0.978873, 0.947418, 0.892958, 0.823005],
            [19.60, 23.24, 36.27, 27.28],
            [28.71, 153.34],
        ),
    ];
/// Section 12, part 3's free lengths from each joint, and part 7's fifth tip ahead of the lateral
/// ball point, now one quantity with toe 5's free length (mm; [man, woman]).
const FREES: [[f64; 5]; 2] = [[70.24, 64.00, 60.35, 55.77, 52.09], [64.24, 58.27, 55.69, 52.04, 49.35]];
const AHEAD: [f64; 2] = [52.09, 49.35];
/// Part 5's `s_f`, and part 2's ball points (along, across; mm), [man, woman].
const SCALE: [f64; 2] = [1.005851, 1.010221];
const BALLS: [[[f64; 2]; 2]; 2] = [[[200.93, 50.93], [170.55, -50.93]], [[182.05, 46.36], [153.34, -46.36]]];

/// The 13 parts of a foot, in part 6's order.
fn foot_parts() -> Vec<String> {
    let toes = DIGITS.iter().flat_map(|d| JOINTS.map(|j| format!("{d}.{j}")));
    ["heel.pternion", "ball.medial", "ball.lateral"].map(str::to_owned).into_iter().chain(toes).collect()
}

/// Review 22, point 1: where every node of the foot lands. The world place of all 13 left-foot
/// nodes read from the pternion in part 2's frame (`u` = z − z_pternion forward, `v` = x_pternion −
/// x toward the medial side, `w` = y − y_heel up) against the `Foot`'s own fields (within 1 µm: the
/// offsets are f32) and the text's printed tables (parts 2 to 4: the ball's points, every base's
/// along and across, every tip; within half a printed digit and the f32 step, 0.006 mm); every
/// node on the heel's ground; the right foot's 13 the mirrors across X = 0.
#[test]
fn every_foot_node_lands_where_the_foot_and_the_text_put_it() {
    let mm = 1.0e-3;
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let f = Foot::of(&man).unwrap();
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let heel = man.frame.at(Joint::Heel(Side::Left));
        let p0 = at["foot_l.heel.pternion"];
        let uvw = |p: [f64; 3]| [p[2] - p0[2], p0[0] - p[0], p[1] - heel[1]];
        let (along, across, _, tips, ..) = PRINTED[row];
        // (part, the Foot's [u, v], the text's printed [u, v] in mm).
        let mut want: Vec<(String, [f64; 2], [f64; 2])> = vec![
            ("heel.pternion".into(), [0.0, 0.0], [0.0, 0.0]),
            ("ball.medial".into(), [f.medial, f.breadth / 2.0], BALLS[row][0]),
            ("ball.lateral".into(), [f.lateral, -f.breadth / 2.0], BALLS[row][1]),
        ];
        for (k, d) in DIGITS.iter().enumerate() {
            let t = &f.toes[k];
            // Section 12, part 3: each `mtp` at its joint; each tip still on the ground at its `u`.
            want.push((format!("{d}.mtp"), [t.joint, t.ball_line[1]], [along[k], across[k]]));
            want.push((format!("{d}.tip"), [t.tip, t.ball_line[1]], [tips[k], across[k]]));
        }
        assert_eq!(want.iter().map(|w| w.0.clone()).collect::<Vec<_>>(), foot_parts());
        assert_eq!(out.iter().filter(|n| n.name.starts_with("foot_l.")).count(), want.len(), "{sex:?}");
        for (part, fields, printed) in &want {
            let name = format!("foot_l.{part}");
            let [u, v, w] = uvw(*at.get(&name).unwrap_or_else(|| panic!("{name} not placed")));
            near(&format!("{sex:?} {name} u, the Foot's"), u, fields[0], 1.0e-6);
            near(&format!("{sex:?} {name} v, the Foot's"), v, fields[1], 1.0e-6);
            near(&format!("{sex:?} {name} u, printed"), u, printed[0] * mm, 0.006 * mm);
            near(&format!("{sex:?} {name} v, printed"), v, printed[1] * mm, 0.006 * mm);
            near(&format!("{sex:?} {name} w"), w, 0.0, 1.0e-6);
            let r = at[&format!("foot_r.{part}")];
            let l = at[&name];
            assert!((l[0] + r[0]).abs() <= 1.0e-9 && (l[1] - r[1]).abs() <= 1.0e-9 && (l[2] - r[2]).abs() <= 1.0e-9, "{sex:?} {part}: {l:?} against the right's {r:?}");
        }
    }
}

/// One node's numbers: name, the `Foot`'s value, and the printed figure with how near.
type Want = Vec<(&'static str, f64, Option<(f64, f64)>)>;

/// Review 22, point 2: every number each left-foot node carries, by value, against the `Foot` field
/// or filed row it is made from (to 1e-12) and, where the text prints it, the median two's printed
/// figure; and each node's ray, read back into the model through `foot_l`'s frame, as parts 2 and
/// 6 give it (backward, toward `+v`, toward `−v`, up at each `mtp`, along the toe at each tip).
#[test]
fn each_foot_number_and_ray_is_the_foots_and_the_texts() {
    let mm = 1.0e-3;
    let cm = |v: f64| v / 100.0;
    let p_mm = |v: f64| Some((v * mm, 0.006 * mm));
    let p_share = |v: f64| Some((v, 5.0e-7));
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let f = Foot::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        let (along, across, breadths, tips, shares, tip_shares, heights, [d, lateral]) = PRINTED[row];
        let b = f.breadth;
        // (part, its numbers, its ray in the model: (u, v, w) is (−v, w, u) on the left foot).
        let mut table: Vec<(String, Want, [f64; 3])> = vec![
            ("heel.pternion".into(), vec![("ankle_along", 0.245, None)], [0.0, 0.0, -1.0]),
            (
                "ball.medial".into(),
                vec![("along", f.ball, p_mm(BALLS[row][0][0])), ("across", b / 2.0, p_mm(BALLS[row][0][1])), ("height", f.heights[2], p_mm(heights[2])), ("height_filed", cm(T_P8[row]), None)],
                [-1.0, 0.0, 0.0],
            ),
            (
                "ball.lateral".into(),
                vec![
                    ("along", f.lateral, p_mm(lateral)),
                    ("drop", f.drop, p_mm(d)),
                    ("outside_ball_filed", cm(T_P27[row]), None),
                    ("ball_length_filed", cm(T_P24[row]), None),
                    ("across", -b / 2.0, p_mm(BALLS[row][1][1])),
                    ("height", f.heights[3], p_mm(heights[3])),
                    ("height_filed", cm(T_P11[row]), None),
                ],
                [1.0, 0.0, 0.0],
            ),
        ];
        for (k, name) in DIGITS.iter().enumerate() {
            let t = &f.toes[k];
            let mut mtp: Want = Vec::new();
            if k == 0 {
                mtp.extend([
                    ("foot_length", f.length, p_mm(tips[0])),
                    ("ball_length", f.ball, p_mm(BALLS[row][0][0])),
                    ("ball_breadth", b, None),
                    ("scale", f.scale, p_share(SCALE[row])),
                    ("foot_length_filed", cm(T_P25[row]), None),
                    ("ball_breadth_filed", cm(T_P26[row]), None),
                    ("toe_breadth_13", f.w * b, None),
                    ("toe_breadth_13_filed", cm(T_P33[row]), None),
                    // Section 12, part 4: Parham's row 10 on the chain's numbers, and ray II's length.
                    ("greatest_height", f.heights[1], p_mm(heights[1])),
                    ("greatest_height_filed", cm(T_P10[row]), None),
                    ("ray_2_length", f.ray_2, p_mm([128.62, 115.06][row])),
                ]);
            }
            mtp.extend([
                ("along", t.joint, p_mm(along[k])),
                ("across", t.ball_line[1], p_mm(across[k])),
                ("share", t.share, p_share(shares[k])),
                ("breadth", t.share * b, p_mm(breadths[k])),
                ("turn", 0.0, None),
                ("ball_line_along", t.ball_line[0], p_mm(BALL_LINE[row][k])),
                ("stagger", t.stagger, p_share(STAGGER[row][k])),
                ("stagger_filed", T_DOM[row][k] / 1000.0, None),
            ]);
            let free = p_mm(FREES[row][k]);
            let tip: Want = if k == 0 {
                // Parham's row 9 over the hallux's distal phalanx: on its tip (section 12, part 4).
                vec![("tip_from_heel", f.length, p_mm(tips[0])), ("free", t.free, free), ("height", f.heights[0], p_mm(heights[0])), ("height_filed", cm(T_P9[row]), None)]
            } else {
                vec![
                    ("tip_from_heel", t.tip, p_mm(tips[k])),
                    ("share", t.tip_share, p_share(tip_shares[k - 1])),
                    ("tip_filed", cm(T_SEAL[row][k]), None),
                    ("hallux_filed", cm(T_SEAL[row][0]), None),
                    ("free", t.free, free),
                ]
            };
            table.push((format!("{name}.mtp"), mtp, [0.0, 1.0, 0.0]));
            table.push((format!("{name}.tip"), tip, [0.0, 0.0, 1.0]));
        }
        let mut parts: Vec<String> = table.iter().map(|w| w.0.clone()).collect();
        parts.sort();
        let mut all = foot_parts();
        all.sort();
        assert_eq!(parts, all);
        for (part, want, model) in &table {
            let name = format!("foot_l.{part}");
            let n = out.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("{name}"));
            let got: Vec<&str> = n.numbers.iter().map(|x| x.name.as_str()).collect();
            let names: Vec<&str> = want.iter().map(|w| w.0).collect();
            assert_eq!(got, names, "{sex:?} {name}");
            for (x, (number, value, printed)) in n.numbers.iter().zip(want) {
                near(&format!("{sex:?} {name} {number}, the Foot's"), x.value, *value, 1.0e-12);
                if let Some((p, within)) = printed {
                    near(&format!("{sex:?} {name} {number}, printed"), x.value, *p, *within);
                }
            }
            // `toe_breadth_13` as a share of `B`: part 8's `W`.
            if let Some(x) = n.numbers.iter().find(|x| x.name == "toe_breadth_13") {
                near(&format!("{sex:?} toe_breadth_13 share"), x.value / b, [0.712587, 0.704595][row], 5.0e-7);
            }
            // The ray in the model: its components on `foot_l`'s axes summed back.
            let back = [0, 1, 2].map(|j| (0..3).map(|k| n.direction[k] * f.frame[k][j]).sum::<f64>());
            for j in 0..3 {
                near(&format!("{sex:?} {name} ray {j}"), back[j], model[j], 1.0e-6);
            }
        }
    }
}

/// Part 2's worked example: the bone's length and pitch read from the built `foot_l` (152.98 mm,
/// cos 0.879149, sin 0.476548; 136.93 mm, 27.27 degrees), the hallux's `mtp` and `tip` as `t` and
/// offset in its frame, and put back together the tip lands on the ground at `FL` from the
/// pternion, which lies at the frame's heel. Every node of the foot lies on the heel's ground.
#[test]
fn the_worked_example_lands_the_halluxs_tip_at_fl() {
    let mm = 1.0e-3;
    // [L, cos, sin], mtp [t, side, across], tip [t, side, across] (mm for lengths).
    let text = [
        ([152.98, 0.879149, 0.476548], [-0.024886, -36.41, -2.06], [0.428547, 0.0, 35.54]),
        ([136.93, 0.888858, 0.458184], [-0.026258, -33.29, -1.85], [0.443244, 0.0, 31.29]),
    ];
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let f = Foot::of(&man).unwrap();
        let ([l, cos, sin], mtp, tip) = text[row];
        let e = f.frame[0];
        near(&format!("{sex:?} L"), f.bone_length, l * mm, 0.006 * mm);
        // The woman's pitch is printed in degrees only (27.27): its cosine and sine to 1e-4.
        let within = if row == 0 { 5.0e-6 } else { 1.0e-4 };
        near(&format!("{sex:?} cos"), (e[0] * e[0] + e[2] * e[2]).sqrt(), cos, within);
        near(&format!("{sex:?} sin"), -e[1], sin, within);
        let (_, _, out) = emitted(&man);
        let node = |name: &str| out.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("{name}"));
        // The worked example converts the ball-line point and the tip from it (part 2, written
        // before section 12 moved the `mtp` to its joint): the printed `t` and offsets are the
        // conversion of those steps. The emitted nodes are the conversion of the joint's.
        let (h, step) = (&f.toes[0], f.toes[0].tip - f.toes[0].ball_line[0]);
        for (what, (got_t, got), [t, side, across]) in [("ball-line point", f.local([h.ball_line[0] - f.ball, h.ball_line[1], 0.0]), mtp), ("tip from it", f.local([step, 0.0, 0.0]), tip)] {
            near(&format!("{sex:?} {what} t"), got_t, t, 2.0e-6);
            near(&format!("{sex:?} {what} side"), got[0], side * mm, 0.006 * mm);
            near(&format!("{sex:?} {what} across"), got[1], across * mm, 0.006 * mm);
        }
        for (name, (t, offset)) in [("foot_l.hallux.mtp", f.local([h.joint - f.ball, h.ball_line[1], 0.0])), ("foot_l.hallux.tip", f.local([h.tip - h.joint, 0.0, 0.0]))] {
            let n = node(name);
            near(&format!("{sex:?} {name} t"), n.t, t, 1.0e-9);
            near(&format!("{sex:?} {name} side"), n.offset[0], offset[0], 1.0e-9);
            near(&format!("{sex:?} {name} across"), n.offset[1], offset[1], 1.0e-9);
            assert_eq!(n.parent.as_deref(), Some(if name.ends_with("tip") { "foot_l.hallux.mtp" } else { "foot_l.tail" }));
        }
        let (s, body, out) = emitted(&man);
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        let heel = man.frame.at(Joint::Heel(Side::Left));
        let pternion = at["foot_l.heel.pternion"];
        assert!(far(pternion, heel) < 1.0e-6, "{sex:?}: the pternion {pternion:?} against the frame's heel {heel:?}");
        let hallux = at["foot_l.hallux.tip"];
        // At `FL` along the foot's axis (+Z for the left foot) and at its base's across toward the
        // medial side (−X), on the ground: 271.18 along and 36.41 across on the median man.
        near(&format!("{sex:?} the tip along from the pternion"), hallux[2] - pternion[2], f.length, 1.0e-6);
        near(&format!("{sex:?} the tip across from the pternion"), pternion[0] - hallux[0], f.toes[0].ball_line[1], 1.0e-6);
        for (name, p) in at.iter().filter(|(n, _)| n.starts_with("foot_l.") && out.iter().any(|m| &m.name == *n)) {
            near(&format!("{sex:?} {name} on the ground"), p[1], heel[1], 1.0e-6);
        }
    }
}

/// The median two emit the feet in numbers only: 26 nodes more than the body, the face and the
/// hands (489 with the body's 353), each foot's 13, the right foot's the left's twins; every filed
/// number carries its sample, none takes a non-commercial source, and Alabi is compared on every
/// tip's `free`.
#[test]
fn the_median_two_emit_the_toes_in_numbers_only() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let row = usize::from(sex == Sex::Female);
        let (s, body, out) = emitted(&man);
        assert_eq!((body.len(), out.len()), (BODY_NODES, FACE_NODES + FINGER_NODES + TOE_NODES), "{sex:?}");
        assert_eq!(body.len() + out.len(), 489, "{sex:?}");
        assert!(body.len() + out.len() <= MAX_NODES);
        assert_eq!((FOOT_NODES, 2 * FOOT_NODES), (13, TOE_NODES));
        let feet: Vec<&Node> = out.iter().filter(|n| n.name.starts_with("foot_")).collect();
        assert_eq!(feet.len(), TOE_NODES);
        assert!(feet.iter().all(|n| n.numbers_only));
        let toes = DIGITS.iter().flat_map(|d| JOINTS.map(|j| format!("{d}.{j}")));
        let parts = ["heel.pternion", "ball.medial", "ball.lateral"].map(str::to_owned).into_iter().chain(toes);
        for part in parts {
            let (l, r) = (format!("foot_l.{part}"), format!("foot_r.{part}"));
            assert!(feet.iter().any(|n| n.name == l), "{l}");
            assert!(feet.iter().any(|n| n.name == r && n.twin == Twin::Of(l.clone())), "{r}");
        }
        for n in &feet {
            for x in &n.numbers {
                assert_eq!(x.non_commercial_source(), None, "{} {}", n.name, x.name);
                match &x.source {
                    Source::Filed(id) if id == A10_PARHAM => assert_eq!(x.sample.as_ref(), Some(&typed_parham(row)), "{} {}", n.name, x.name),
                    Source::Filed(id) if id == B10_SEAL => assert_eq!(x.sample.as_ref(), Some(&typed_seal(row)), "{} {}", n.name, x.name),
                    Source::Filed(id) if id == B11_DOMINGUEZ => assert_eq!(x.sample.as_ref(), Some(&typed_dominguez(row)), "{} {}", n.name, x.name),
                    Source::Filed(id) => panic!("{} {}: filed under {id}", n.name, x.name),
                    _ => assert_eq!(x.sample, None),
                }
            }
            if n.name.ends_with(".tip") {
                let free = n.numbers.iter().find(|x| x.name == "free").expect("free");
                assert_eq!(free.compared.len(), 1, "{}", n.name);
                let c = &free.compared[0];
                assert_eq!((c.source.as_str(), &c.sample, c.unit), (B10_SEAL, &typed_alabi(row), Unit::M), "{}", n.name);
                let k = DIGITS.iter().position(|d| n.name.contains(&format!(".{d}."))).unwrap();
                near(&n.name, c.reads, [[49.63, 36.92, 30.35, 25.55, 22.21], [45.73, 33.31, 26.63, 22.89, 19.77]][row][k] / 1000.0, 1e-12);
                assert_eq!(c.note.contains("stand-in"), (1..4).contains(&k), "{}: the stand-in label on toes 2 to 4", n.name);
            }
        }
        // The mirror across X = 0.
        let all: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let at = points(&s, &all);
        for d in DIGITS {
            let (l, r) = (at[&format!("foot_l.{d}.tip")], at[&format!("foot_r.{d}.tip")]);
            assert!((l[0] + r[0]).abs() < 1e-5 && (l[1] - r[1]).abs() < 1e-5 && (l[2] - r[2]).abs() < 1e-5, "{l:?} {r:?}");
        }
    }
}

/// Each number's label as part 6's table gives it, on the left foot of the median man: corpus
/// (its dimension), filed (A10 or B10 section 2.2) or the engine's own; and its range's statement.
#[test]
fn each_number_carries_the_texts_label() {
    let (_, _, out) = emitted(&person(Sex::Male));
    let label = |x: &Number| match &x.source {
        Source::Corpus(d) => format!("corpus {d}"),
        Source::Filed(id) if id == A10_PARHAM => "A10".to_owned(),
        Source::Filed(id) if id == B10_SEAL => "B10".to_owned(),
        Source::Filed(id) if id == B11_DOMINGUEZ => "B11".to_owned(),
        Source::Filed(id) => id.clone(),
        Source::Engine => "own".to_owned(),
    };
    let range = |x: &Number| match &x.range {
        SourceRange::Range(_) => "range".to_owned(),
        SourceRange::Owed { item } => format!("owed {item}"),
        SourceRange::Unresolved { item } => format!("unresolved {item}"),
        SourceRange::NotSourced => "-".to_owned(),
    };
    let mtp = |extra: &[(&'static str, &'static str, &'static str)]| {
        let mut v = vec![
            ("along", "own", "-"),
            ("across", "own", "-"),
            ("share", "own", "-"),
            ("breadth", "own", "owed fabrica.12.toe_sections"),
            ("turn", "own", "unresolved fabrica.12.toe_pose"),
            ("ball_line_along", "own", "-"),
            ("stagger", "own", "-"),
            ("stagger_filed", "B11", "-"),
        ];
        v.extend_from_slice(extra);
        v
    };
    let tip = vec![("tip_from_heel", "B10", "range"), ("share", "B10", "-"), ("tip_filed", "B10", "-"), ("hallux_filed", "B10", "-"), ("free", "own", "owed fabrica.12.toe_joints")];
    let mut hallux_mtp = vec![
        ("foot_length", "corpus foot_length", "-"),
        ("ball_length", "corpus ball_of_foot_length", "-"),
        ("ball_breadth", "corpus foot_breadth_horizontal", "-"),
        ("scale", "corpus foot_length", "-"),
        ("foot_length_filed", "A10", "-"),
        ("ball_breadth_filed", "A10", "-"),
        ("toe_breadth_13", "A10", "range"),
        ("toe_breadth_13_filed", "A10", "-"),
        ("greatest_height", "A10", "range"),
        ("greatest_height_filed", "A10", "-"),
        ("ray_2_length", "B11", "-"),
    ];
    hallux_mtp.extend(mtp(&[]));
    let table: Vec<(&str, Labels)> = vec![
        ("heel.pternion", vec![("ankle_along", "own", "-")]),
        ("ball.medial", vec![("along", "corpus ball_of_foot_length", "-"), ("across", "own", "-"), ("height", "A10", "range"), ("height_filed", "A10", "-")]),
        (
            "ball.lateral",
            vec![("along", "A10", "-"), ("drop", "A10", "-"), ("outside_ball_filed", "A10", "-"), ("ball_length_filed", "A10", "-"), ("across", "own", "-"), ("height", "A10", "range"), ("height_filed", "A10", "-")],
        ),
        ("hallux.mtp", hallux_mtp),
        ("hallux.tip", vec![("tip_from_heel", "corpus foot_length", "-"), ("free", "own", "owed fabrica.12.toe_joints"), ("height", "A10", "range"), ("height_filed", "A10", "-")]),
        ("toe_2.mtp", mtp(&[])),
        ("toe_3.mtp", mtp(&[])),
        ("toe_4.mtp", mtp(&[])),
        ("toe_5.mtp", mtp(&[])),
        ("toe_2.tip", tip.clone()),
        ("toe_3.tip", tip.clone()),
        ("toe_4.tip", tip.clone()),
        ("toe_5.tip", tip),
    ];
    for (node, want) in table {
        let n = out.iter().find(|n| n.name == format!("foot_l.{node}")).unwrap_or_else(|| panic!("{node}"));
        let got: Vec<(String, String, String)> = n.numbers.iter().map(|x| (x.name.clone(), label(x), range(x))).collect();
        let want: Vec<(String, String, String)> = want.into_iter().map(|(a, b, c)| (a.to_owned(), b.to_owned(), c.to_owned())).collect();
        assert_eq!(got, want, "{node}");
    }
    // Parham's fifth (28) compared on the fifth tip's `tip_from_heel`, scaled by FL: 218.47 mm.
    let t5 = out.iter().find(|n| n.name == "foot_l.toe_5.tip").unwrap();
    let c = &t5.numbers.iter().find(|x| x.name == "tip_from_heel").unwrap().compared;
    assert_eq!((c.len(), c[0].source.as_str(), &c[0].sample), (1, A10_PARHAM, &typed_parham(0)));
    near("Parham's fifth", c[0].reads, 218.47e-3, 0.006e-3);
}

/// Part 8's ranges: every range end as a share, as the text prints it (tips 2 to 5 of Seal's
/// sample, each end above 1 cut at 1; the heights and `toe_breadth_13` of Parham's), its kind,
/// source and sample. Every default is a fixed share of `FL` or `B` inside its share's range, so it
/// lies inside its range on every body: shown on the shares, and on the median two's numbers.
#[test]
fn the_ranges_are_part_8s() {
    use vinculum::SourceRange as R;
    // (node, number, over the breadth, seal, [man, woman] [least, most]).
    let table: [RangeRow; 9] = [
        ("toe_2.tip", "tip_from_heel", false, true, [[0.83942, 1.0], [0.77353, 1.0]]),
        ("toe_3.tip", "tip_from_heel", false, true, [[0.80052, 1.0], [0.73785, 1.0]]),
        ("toe_4.tip", "tip_from_heel", false, true, [[0.74044, 1.0], [0.68482, 1.0]]),
        ("toe_5.tip", "tip_from_heel", false, true, [[0.69030, 0.95178], [0.62474, 1.0]]),
        // Section 12, part 4: row 9 on the hallux's tip, row 10 on the chain's numbers (listed
        // under `hallux.mtp`), each range unchanged.
        ("hallux.tip", "height", false, false, [[0.057482, 0.105732], [0.054132, 0.105026]]),
        ("hallux.mtp", "greatest_height", false, false, [[0.064899, 0.124281], [0.066434, 0.122256]]),
        ("ball.medial", "height", false, false, [[0.113110, 0.176962], [0.116875, 0.177641]]),
        ("ball.lateral", "height", false, false, [[0.076766, 0.140605], [0.081608, 0.139897]]),
        ("hallux.mtp", "toe_breadth_13", true, false, [[0.552749, 0.872583], [0.560962, 0.848385]]),
    ];
    for sex in [Sex::Male, Sex::Female] {
        let row = usize::from(sex == Sex::Female);
        let man = person(sex);
        let foot = Foot::of(&man).unwrap();
        let (_, _, out) = emitted(&man);
        for side in ["foot_l", "foot_r"] {
            for (node, name, of_breadth, seal, ends) in table {
                let n = out.iter().find(|n| n.name == format!("{side}.{node}")).and_then(|n| n.numbers.iter().find(|x| x.name == name)).unwrap_or_else(|| panic!("no {name} on {node}"));
                let R::Range(r) = &n.range else { panic!("{sex:?} {side} {node} {name}: {:?}", n.range) };
                let (sample, source, typed) = if seal { (["seal-2025-men", "seal-2025-women"][row], B10_SEAL, typed_seal(row)) } else { (["parham-1992-men", "parham-1992-women"][row], A10_PARHAM, typed_parham(row)) };
                assert_eq!((&r.kind, r.source.as_str(), &r.sample, r.sum.as_ref()), (&vinculum::RangeKind::Human { sample: sample.into() }, source, &typed, None), "{node} {name}");
                let of = if of_breadth { foot.breadth } else { foot.length };
                let [least, most] = ends[row];
                // Printed to five places for the tips, six for the rest.
                let within = if seal { 5.0e-6 } else { 5.0e-7 };
                near(&format!("{sex:?} {node} {name} least"), r.least / of, least, within);
                near(&format!("{sex:?} {node} {name} most"), r.most / of, most, within);
                // The default's own share inside its share's range: a fixed share, so on every body.
                let share = n.value / of;
                assert!(r.least / of <= share && share <= r.most / of, "{sex:?} {node} {name}: {share}");
                assert!(n.outside().is_none());
            }
        }
    }
}

/// The forty bodies of `tests/homo_bodies.rs` (as `manus`'s tests draw them).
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

/// Every relation holds on the median two and the forty, the whole plan emits on each (twins
/// holding) and no foot number lies outside its source range.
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
        let outside: Vec<String> = facies::outside_sources(&plan).into_iter().filter(|o| ["toes", "heel", "ball"].contains(&o.feature.as_str())).map(|o| format!("{:?} {}", o.point, o.number)).collect();
        assert!(outside.is_empty(), "{name}: {outside:?}");
    }
}

/// Each relation of part 7 refuses, by name, a default seeded to break it, on the median man, and
/// the whole plan says it is the toes'.
#[test]
fn each_relation_refuses_by_name() {
    let man = person(Sex::Male);
    let d = Faults::default;
    for (fault, digit, relation) in [
        (Faults { drop_negative: true, ..d() }, "ball", "the ball line falls back to the lateral side"),
        (Faults { drop_tenfold: true, ..d() }, "ball", "the lateral ball point ahead of the pternion"),
        (Faults { shares_overfill: true, ..d() }, "ball", "the shares fill the ball"),
        (Faults { hallux_at_seal: true, ..d() }, "hallux", "the hallux's tip at FL"),
        (Faults { medial_at_parham: true, ..d() }, "ball", "the medial point at BL"),
        (Faults { hallux_short: true, ..d() }, "toe_2", "the hallux the longest"),
        (Faults { tips_swapped: true, ..d() }, "toe_4", "tips in order"),
        (Faults { tip_of_ball: true, ..d() }, "toe_5", "each tip ahead of its base"),
        (Faults { lateral_forward: true, ..d() }, "toe_5", "the fifth's tip ahead of the lateral ball point"),
        (Faults { toe_height_of_ball: true, ..d() }, "toe_2", "the toes below the ball"),
        (Faults { hallux_height_of_greatest: true, ..d() }, "hallux", "the hallux under the greatest toe height"),
        // Section 12, part 9: the joints placed by Domínguez's millimetres (toe 5 at BL − 22.51
        // against BL − 30.39); III and IV's protrusions swapped (toe 4's joint 192.56 ahead of toe
        // 3's 190.23); toes 2 to 4 on the first-to-fifth line (strict).
        (Faults { stagger_unshared: true, ..d() }, "toe_5", "the first and fifth joints at the protrusions"),
        (Faults { stagger_swapped: true, ..d() }, "toe_4", "the lesser toes' joints in order"),
        (Faults { joints_on_the_ball_line: true, ..d() }, "toe_2", "the middle joints ahead of the first-to-fifth line"),
    ] {
        match with_faults(fault, || crate::homo::plan_for(&man)) {
            Err(PlanRefused::Foot(Refused::Relation { digit: g, relation: r, .. })) => assert_eq!((g, r), (digit, relation)),
            other => panic!("{relation}: {other:?}"),
        }
    }
    // The figures part 9 prints for two of the faults (mm, the median man).
    let mm = 1.0e-3;
    let f = with_faults(Faults { stagger_unshared: true, ..d() }, || Foot::of(&man)).expect_err("refused");
    let Refused::Relation { left, right, .. } = f else { panic!("{f:?}") };
    let ball = man.body().dimension("ball_of_foot_length").unwrap() * mm;
    near("unshared: toe 5 behind BL", ball - left, 22.51 * mm, 0.006 * mm);
    near("unshared: BL − drop", ball - right, 30.39 * mm, 0.006 * mm);
    let f = with_faults(Faults { stagger_swapped: true, ..d() }, || Foot::of(&man)).expect_err("refused");
    let Refused::Relation { left, right, .. } = f else { panic!("{f:?}") };
    near("swapped: toe 4's joint", left, 192.56 * mm, 0.006 * mm);
    near("swapped: toe 3's joint", right, 190.23 * mm, 0.006 * mm);
    // `tip_of_ball`: its tip 164.97 behind `u_5` 170.55 (part 9).
    let f = with_faults(Faults { tip_of_ball: true, ..d() }, || Foot::of(&man)).expect_err("refused");
    let Refused::Relation { left, .. } = f else { panic!("{f:?}") };
    near("tip of ball: toe 5's free", left, (164.97 - 170.55) * mm, 0.012 * mm);
    let said = with_faults(Faults { tip_of_ball: true, ..d() }, || crate::homo::plan_for(&man)).expect_err("refused").to_string();
    assert!(said.starts_with("the person's toes: the relation 'each tip ahead of its base' fails at the toe_5"), "{said}");
    // "The hallux the longest" is strict: a share of exactly 1 is refused (part 8, the open end).
    let mut f = Foot::of(&man).unwrap();
    f.toes[1].tip_share = 1.0;
    assert_eq!(f.check(), Err(Refused::Relation { digit: "toe_2", relation: "the hallux the longest", left: 1.0, right: 1.0 }));
    // "The first and fifth joints at the protrusions" is a construction check at 1e-12 `BL`: the
    // fifth joint 1e-9 `BL` off `BL` − `drop` is refused (review rev-digiti/2, finding 7: the only
    // seeded fault that reached it was 7.88 mm off, so a tolerance of 1e-3 `BL` survived).
    let mut f = Foot::of(&man).unwrap();
    let fifth = f.ball - f.drop;
    f.toes[4].joint = fifth - 1.0e-9 * f.ball;
    assert_eq!(f.check(), Err(Refused::Relation { digit: "toe_5", relation: "the first and fifth joints at the protrusions", left: f.toes[4].joint, right: fifth }));
    // A foot with no bone is refused by name.
    let mut footless = man.clone();
    footless.bones.retain(|b| b.name != "foot_l");
    assert_eq!(Foot::of(&footless), Err(Refused::NoFoot { bone: "foot_l" }));
}

/// Point 7 of the item: placing the toes moves no node of the face or the hands. Every other node
/// the person's plan asks is bit for bit what the plan with the feet left out (a test-only fault)
/// asks, and that plan has the face's and the hands' nodes and no foot's.
#[test]
fn placing_the_toes_moves_no_hand_or_face_node() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let (s, body, out) = emitted(&man);
        let (_, _, before) = with_faults(Faults { omitted: true, ..Faults::default() }, || emitted(&man));
        assert_eq!(before.len(), FACE_NODES + FINGER_NODES, "{sex:?}");
        assert!(before.iter().all(|n| !n.name.starts_with("foot_")));
        let with: Vec<Node> = body.iter().chain(&out).cloned().collect();
        let without: Vec<Node> = body.iter().chain(&before).cloned().collect();
        let (now, then) = (points(&s, &with), points(&s, &without));
        for (name, p) in &then {
            assert_eq!(now[name].map(f64::to_bits), p.map(f64::to_bits), "{sex:?} {name}");
        }
        for n in &before {
            assert_eq!(out.iter().find(|m| m.name == n.name), Some(n), "{sex:?} {}", n.name);
        }
    }
}

/// The samples typed here from part 1 and part 6.
fn typed_parham(row: usize) -> Sample {
    Sample {
        study: "parham-1992".into(),
        population: "US Army recruits, Fort Jackson, 1985, standing, weight on both feet".into(),
        sex: [Sexes::Men, Sexes::Women][row],
        size: Size::BySex { men: Count::Of(293), women: Count::Of(491) },
        age: Age::NotGiven,
        statistic: Statistic::MeasuredMean,
        licence: Licence::PublicDomain,
    }
}

fn typed_seal(row: usize) -> Sample {
    Sample {
        study: "seal-2025".into(),
        population: "Rajasthan, North-west India".into(),
        sex: [Sexes::Men, Sexes::Women][row],
        size: Size::BySex { men: Count::Of(128), women: Count::Of(77) },
        age: Age::Years { least: 17, most: 26 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::UnclearUsed,
    }
}

fn typed_alabi(row: usize) -> Sample {
    Sample {
        study: "alabi-2016".into(),
        population: "Igbo, Nigeria".into(),
        sex: [Sexes::Men, Sexes::Women][row],
        size: Size::BySex { men: Count::Of(210), women: Count::Of(210) },
        age: Age::Years { least: 18, most: 65 },
        statistic: Statistic::MeasuredMean,
        licence: Licence::NonCommercial,
    }
}

/// Domínguez-Maldonado 2014's sample as section 12, part 4 gives it: the counts by sex are feet, so
/// the people of each sex are `NotGiven`, the feet in the population's words.
fn typed_dominguez(row: usize) -> Sample {
    Sample {
        study: "dominguez-maldonado-2014".into(),
        population: "Seville students, 169 feet (97 men's, 72 women's) of 105 people, weight-bearing radiographs".into(),
        sex: [Sexes::Men, Sexes::Women][row],
        size: Size::BySex { men: Count::NotGiven, women: Count::NotGiven },
        age: Age::Said("students, none under twenty".into()),
        statistic: Statistic::MeasuredMean,
        licence: Licence::CcBy,
    }
}

#[test]
fn the_samples_are_as_typed() {
    for row in [0, 1] {
        assert_eq!((parham_sample(row), seal_sample(row), alabi_sample(row)), (typed_parham(row), typed_seal(row), typed_alabi(row)));
        assert_eq!(dominguez_sample(row), typed_dominguez(row));
    }
}

/// Decision (i), and the thickness text's decision on A9: a number filed in A10 (or A9) with no
/// sample refuses the plan through `planum::emit` (`Bad::Unsampled`, with its id); the person's
/// plan as made emits.
#[test]
fn a_number_filed_in_a10_or_a9_carries_its_sample() {
    let man = person(Sex::Male);
    let s = Skeleton::of_body(&man.recipe(crate::homo::RESOLUTION)).expect("the skeleton");
    let (body, _) = vinculum::homo_nodes(&man, &s);
    let plan = crate::homo::plan_for(&man).expect("the plan");
    planum::emit(&plan, &s, &body).expect("the plan as made");
    for id in [A10_PARHAM, "A9-hand-dimensions.section1"] {
        let mut p = plan.clone();
        let toes = p.chains.iter_mut().find(|c| c.name == "toes").expect("the toes");
        let n = toes.numbers.iter_mut().find(|n| n.name == "foot_length_filed").expect("foot_length_filed");
        n.source = Source::Filed(id.into());
        n.sample = None;
        match planum::emit(&p, &s, &body) {
            Err(planum::Refused::Point { bad: vinculum::Bad::Unsampled { id: got, .. }, .. }) if got == id => {}
            other => panic!("{id} with no sample: {:?}", other.map(|n| n.len())),
        }
    }
}
