//! The head-height gauge, asked layer (FABRICA section 11, HG3 to HG5 and (L-b)).

use super::*;
use crate::homo::{Homo, SHAPING};
use specula_corpus::Body;

fn person(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

fn mm(g: &Gauge, row: &str) -> f64 {
    let r = g.row(row).unwrap_or_else(|| panic!("no row {row}"));
    let x = r.reading.as_ref().unwrap_or_else(|e| panic!("{row}: {}", e.why()));
    x.value() * if x.unit() == Unit::M { 1000.0 } else { 1.0 }
}

/// This module's instruments, run as the gate runs every crate's list.
#[test]
fn every_instrument_here_holds_its_calibration() {
    let mut failures = Vec::new();
    for entry in calibrated() {
        let run = entry.run();
        assert!(run.stress.is_some(), "{}: no case stresses its bound", run.name);
        failures.extend(run.failures);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What a row is read against, as literals: the number's name, its value (mm; a ratio as itself),
/// its kind's code, `held`, and its sample's study and n (`None` where the sample gives none).
type Want = (&'static str, f64, &'static str, Option<f64>, Option<(&'static str, Option<u32>)>);

const G: &str = "guard_by_construction";
const R: &str = "reference";
const K65: Option<(&str, Option<u32>)> = Some(("kennedy-1986", Some(1236)));
const K67: Option<(&str, Option<u32>)> = Some(("kennedy-1986", Some(2420)));
const K50: Option<(&str, Option<u32>)> = Some(("kennedy-1986", Some(4000)));
const W68: Option<(&str, Option<u32>)> = Some(("kennedy-1986", Some(1905)));
const W68R: Option<(&str, Option<u32>)> = Some(("kennedy-1986", Some(455)));
const SNYDER: Option<(&str, Option<u32>)> = Some(("snyder-1977", Some(38)));
const YOUNG: Option<(&str, Option<u32>)> = Some(("young-1988", None));

/// Every row of the median man's (`Male`) or woman's gauge as literals: its name, its reading (mm,
/// to 0.01; a ratio to 0.001), and every number it is read against ([`Want`]).
fn want(sex: Sex) -> Vec<(&'static str, f64, Vec<Want>)> {
    let m = sex == Sex::Male;
    let s = |man: f64, woman: f64| if m { man } else { woman };
    let her = |rows: Vec<Want>| if m { Vec::new() } else { rows };
    let his = |rows: Vec<Want>| if m { rows } else { Vec::new() };
    let corner = || {
        let mut a = vec![("sitting_less_eye_sitting", s(113.775912, 108.938927), "reported", None, None), ("ectocanthus_to_top_1965", 114.5, R, None, K65), ("ectocanthus_to_top_1967", 119.5, R, None, K67)];
        a.extend(her(vec![("ectocanthus_to_top_women_1968", 117.6, R, None, W68), ("ectocanthus_to_top_rated_women_1968", 119.6, R, None, W68R)]));
        a
    };
    let mut h4 = vec![("menton_to_top_1965", 223.9, R, None, K65), ("menton_to_top_1967", 227.7, R, None, K67), ("young_scaled", s(221.492187, 213.602695), R, None, YOUNG), ("composite_a1", s(236.420146, 222.033624), R, None, None)];
    h4.extend(his(vec![("snyder_17", 218.0, R, None, SNYDER)]));
    h4.extend(her(vec![("menton_to_top_women_1968", 219.1, R, None, W68), ("menton_to_top_rated_women_1968", 223.1, R, None, W68R)]));
    let mut under = vec![("menton_under_ectocanthus_1965", 109.4, R, None, K65), ("menton_under_ectocanthus_1967", 108.2, R, None, K67)];
    under.extend(her(vec![("menton_under_ectocanthus_women_1968", 101.5, R, None, W68), ("menton_under_ectocanthus_rated_women_1968", 103.5, R, None, W68R)]));
    // The guard's share as a literal, not the module's constant (review 23, finding 3).
    let g = Some(1.0e-4);
    vec![
        ("head.tragion_to_vertex", s(131.147, 126.475), vec![("tragion_top_of_head", s(131.146690, 126.475280), G, Some(0.01), None)]),
        ("head.sellion_to_menton", s(122.645, 113.095), vec![("menton_sellion_length", s(122.644234, 113.094697), G, Some(0.01), None)]),
        ("head.vertex_to_corner_l", s(113.776, 108.939), corner()),
        ("head.vertex_to_corner_r", s(113.776, 108.939), corner()),
        ("head.vertex_to_menton", s(227.937, 213.884), h4),
        ("head.sellion_over_inner_corner", s(10.662, 10.745), vec![("sellion_over_endocanthion_1950", 6.6, R, None, K50)]),
        ("head.sellion_before_corner", s(24.010, 22.844), vec![("sellion_before_ectocanthus_1965", 21.9, R, None, K65), ("sellion_before_ectocanthus_1967", 23.8, R, None, K67)]),
        ("head.corner_to_menton", s(114.161, 104.945), under),
        ("head.sellion_to_menton_over_v", s(1.075, 1.035), vec![("sellion_to_menton_over_v_1965", 1.027074236, R, None, K65), ("sellion_to_menton_over_v_1967", 1.005857741, R, None, K67)]),
        ("head.vertex_to_sellion_over_v", 0.928, vec![("sellion_to_top_over_v_1965", 0.928384279, G, g, K65)]),
        ("head.vertex_to_glabella_over_v", 0.787, vec![("glabella_to_top_over_v_1965", 0.786899563, G, g, K65)]),
        ("head.sellion_over_corner_over_v", 0.072, vec![("sellion_over_ectocanthus_over_v_1965", 0.071615721, G, g, K65)]),
        ("head.glabella_over_sellion_over_v", 0.141, vec![("glabella_over_sellion_over_v_1965", 0.141484716, G, g, K65)]),
        ("head.glabella_over_station", s(8.830, 9.132), Vec::new()),
    ]
}

/// A sample's study and its n for the sex it has (`None` where it gives none).
fn study_n(s: &Sample) -> (&str, Option<u32>) {
    let n = match s.size {
        Size::BySex { men: Count::Of(n), .. } | Size::BySex { women: Count::Of(n), .. } | Size::Pooled { n } => Some(n),
        _ => None,
    };
    (s.study.as_str(), n)
}

/// Every row of the median two as literals ([`want`]): names in order, readings, and each number's
/// value, kind, `held` and sample; a guard is never evidence and holds; one signed departure each.
#[test]
fn every_row_of_the_median_two_as_literals() {
    for sex in [Sex::Male, Sex::Female] {
        let g = gauge(&person(sex)).unwrap();
        let want = want(sex);
        assert_eq!(g.rows.iter().map(|r| r.name).collect::<Vec<_>>(), want.iter().map(|w| w.0).collect::<Vec<_>>(), "{sex:?}");
        for (r, (name, reading, against)) in g.rows.iter().zip(&want) {
            let got = mm(&g, name);
            let ratio = r.reading.as_ref().unwrap().unit() == Unit::Ratio;
            assert!((got - reading).abs() <= if ratio { 0.001 } else { 0.01 }, "{sex:?} {name}: {got} against {reading}");
            assert_eq!(r.against.len(), against.len(), "{sex:?} {name}");
            for (a, (number, value, kind, held, sample)) in r.against.iter().zip(against) {
                let k = if a.number.unit == Unit::M { 1000.0 } else { 1.0 };
                assert_eq!((a.number.name.as_str(), a.kind.code(), a.held, a.number.sample.as_ref().map(study_n)), (*number, *kind, *held, *sample), "{sex:?} {name}");
                assert!((a.number.value * k - value).abs() <= 1e-6 * value.abs().max(1.0), "{sex:?} {name} {number}: {} against {value}", a.number.value * k);
                assert_eq!(a.evidence(), a.kind != Kind::Guard);
                if a.kind == Kind::Guard {
                    assert_eq!(a.holds(&r.reading), Some(true), "{sex:?} {name}");
                }
            }
        }
        // One signed departure a sex: the vertex over the left outer corner against Kennedy's 1965
        // men's 114.5.
        let corner = g.row("head.vertex_to_corner_l").unwrap();
        let dep = corner.against[1].departure(&corner.reading).unwrap() * 1000.0;
        let at = if sex == Sex::Male { -0.72 } else { -5.56 };
        assert!((dep - at).abs() <= 0.01, "{sex:?}: departs {dep} against {at}");
        // The four guards read their filed shares to the f32 frames.
        for name in ["head.vertex_to_sellion_over_v", "head.vertex_to_glabella_over_v", "head.sellion_over_corner_over_v", "head.glabella_over_sellion_over_v"] {
            let r = g.row(name).unwrap();
            assert!(r.against[0].departure(&r.reading).unwrap().abs() < 2e-6, "{sex:?} {name}");
            let rule = r.against[0].number.extension.as_ref().map(|e| (e.rows, e.rule.as_str()));
            assert_eq!(rule, if sex == Sex::Male { None } else { Some((Sexes::Men, MANS_RATIO)) }, "{sex:?} {name}");
        }
        // A number made of two of B11's sections cites both; H3's reported number names both
        // dimensions.
        let source = |row: &str, k: usize| g.row(row).unwrap().against[k].number.source.clone();
        for (row, k) in [("head.corner_to_menton", 0), ("head.corner_to_menton", 1), ("head.sellion_to_menton_over_v", 0), ("head.sellion_to_menton_over_v", 1)] {
            assert_eq!(source(row, k), Source::Filed(B11_EYE_MENTON.into()), "{row} {k}");
        }
        assert_eq!(source("head.vertex_to_glabella_over_v", 0), Source::Filed(B11_GLABELLA_EYE.into()));
        assert_eq!(source("head.vertex_to_corner_l", 0), Source::Corpus("sitting_height-eye_height_sitting".into()));
        // The left and right rows read different nodes.
        let from = |name: &str| g.row(name).unwrap().reading.as_ref().unwrap().from();
        let (l, r) = (from("head.vertex_to_corner_l"), from("head.vertex_to_corner_r"));
        assert!(l.contains("head.eye_l.outer") && !l.contains("head.eye_r.outer"), "{l}");
        assert!(r.contains("head.eye_r.outer") && !r.contains("head.eye_l.outer"), "{r}");
        // The woman's gauge says a row is the man's.
        if sex == Sex::Female {
            assert!(g.lines().contains("the men's rows: the man's row as filed, beside her number; not scaled"));
        }
    }
}

/// The right corner's row reads the right corner's own point (review 23, finding 1): with
/// `head.eye_r.outer` moved 3 mm down in the point map (the face mirrors the two corners, so only a
/// moved point tells them apart), the right row reads the vertex over that point and no longer the
/// left row's value.
#[test]
fn the_right_corner_row_reads_the_right_corner() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let mut at = asked_points(&man).unwrap();
        at.get_mut("head.eye_r.outer").unwrap()[1] -= 0.003;
        let g = gauge_on(&man, &at).unwrap();
        let want = (at["head.tail"][1] - at["head.eye_r.outer"][1]) * 1000.0;
        let (r, l) = (mm(&g, "head.vertex_to_corner_r"), mm(&g, "head.vertex_to_corner_l"));
        assert!((r - want).abs() < 1e-9, "{sex:?}: the right row {r} mm against the vertex over head.eye_r.outer {want}");
        assert!((r - l - 3.0).abs() < 1e-9, "{sex:?}: right {r}, left {l}");
    }
}

/// The text's seeds s2 and s3 (FABRICA section 11, HG4) on `gauge_on`, each a guard that fails
/// (review 23, finding 2): (s2) the vertex at 0.98 `tth` above the tragion: H1 departs −2.623;
/// −2.530 mm and H3 and H4 move by the same; (s3) the menton 2.5 mm lower: H4 +2.5, and H2
/// departs by the moved points' own straight distance less `menton_sellion_length` (the text's
/// +2.471; +2.469 move the menton along the face's profile, `f_M`, which the plan keeps to itself;
/// moved straight down in the point map it reads about +2.494 on the man). Each guard held at 1%
/// says `Some(false)` and its row's lines "FAILS"; the row it does not touch still holds.
#[test]
fn the_texts_seeds_s2_and_s3_fail_their_guards() {
    for sex in [Sex::Male, Sex::Female] {
        let man = person(sex);
        let at = asked_points(&man).unwrap();
        let base = gauge_on(&man, &at).unwrap();
        let tth = man.body().dimension("tragion_top_of_head").unwrap() / 1000.0;
        let row = |g: &Gauge, name: &str| g.row(name).unwrap().clone();
        let h1 = if sex == Sex::Male { -2.623 } else { -2.530 };

        let mut s2 = at.clone();
        s2.get_mut("head.tail").unwrap()[1] = at["head.face.tragion_l"][1] + 0.98 * tth;
        let g = gauge_on(&man, &s2).unwrap();
        let r = row(&g, "head.tragion_to_vertex");
        let dep = r.against[0].departure(&r.reading).unwrap() * 1000.0;
        assert!((dep - h1).abs() <= 0.001, "{sex:?} s2: H1 departs {dep} against {h1}");
        assert_eq!(r.against[0].holds(&r.reading), Some(false), "{sex:?} s2");
        assert!(r.lines().contains("held at 1%: FAILS"), "{sex:?} s2: {}", r.lines());
        for name in ["head.vertex_to_corner_l", "head.vertex_to_menton"] {
            let moved = mm(&g, name) - mm(&base, name);
            // The same to the guard's own departure on the median (about 1e-4 mm, the f32 frames).
            assert!((moved - dep).abs() <= 0.001, "{sex:?} s2: {name} moved {moved} against {dep}");
        }
        assert_eq!(row(&g, "head.sellion_to_menton").against[0].holds(&row(&g, "head.sellion_to_menton").reading), Some(true), "{sex:?} s2: H2");

        let mut s3 = at.clone();
        s3.get_mut("head.face.menton").unwrap()[1] -= 0.0025;
        let g = gauge_on(&man, &s3).unwrap();
        let r = row(&g, "head.sellion_to_menton");
        let dep = r.against[0].departure(&r.reading).unwrap() * 1000.0;
        let [a, b] = [s3["head.face.sellion"], s3["head.face.menton"]];
        let h2 = ((0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f64>().sqrt() - man.body().dimension("menton_sellion_length").unwrap() / 1000.0) * 1000.0;
        assert!((dep - h2).abs() <= 1e-6 && dep > 2.4, "{sex:?} s3: H2 departs {dep} against {h2}");
        assert_eq!(r.against[0].holds(&r.reading), Some(false), "{sex:?} s3");
        assert!(r.lines().contains("held at 1%: FAILS"), "{sex:?} s3: {}", r.lines());
        let moved = mm(&g, "head.vertex_to_menton") - mm(&base, "head.vertex_to_menton");
        assert!((moved - 2.5).abs() <= 1e-6, "{sex:?} s3: H4 moved {moved}");
        assert_eq!(row(&g, "head.tragion_to_vertex").against[0].holds(&row(&g, "head.tragion_to_vertex").reading), Some(true), "{sex:?} s3: H1");
    }
}

/// H3 over the forty, reported and held on none (FABRICA section 11, (L-b)): the least and the
/// most of the vertex over the left outer corner, mm, and the body each is, pinned as references
/// for what the anchor gives, not as tolerances.
#[test]
fn h3_over_the_forty_least_and_most() {
    let mut h3 = Vec::new();
    for (k, (_, man)) in crate::homo::facies::tests::forty().into_iter().enumerate() {
        h3.push((mm(&gauge(&man).unwrap(), "head.vertex_to_corner_l"), k));
    }
    let least = h3.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    let most = h3.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    assert_eq!((least.1, most.1), (0, 29), "{least:?} {most:?}");
    assert!((least.0 - 103.804).abs() <= 0.01 && (most.0 - 117.231).abs() <= 0.01, "{least:?} {most:?}");
}

/// The median two's readings as (L-b) and L5 give them (man; woman, mm; the ratio as itself), to
/// 0.01 (0.001 for the ratio), and every row's kinds as literals: a guard is never evidence.
#[test]
fn the_median_two_read_as_l5_gives_them() {
    let want: [(&str, f64, f64, f64); 8] = [
        ("head.vertex_to_menton", 227.94, 213.88, 0.01),
        ("head.vertex_to_corner_l", 113.78, 108.94, 0.01),
        ("head.vertex_to_corner_r", 113.78, 108.94, 0.01),
        ("head.sellion_over_inner_corner", 10.66, 10.74, 0.01),
        ("head.sellion_before_corner", 24.01, 22.84, 0.01),
        ("head.corner_to_menton", 114.16, 104.94, 0.01),
        ("head.sellion_to_menton_over_v", 1.075, 1.035, 0.001),
        ("head.glabella_over_station", 8.83, 9.13, 0.01),
    ];
    for sex in [Sex::Male, Sex::Female] {
        let g = gauge(&person(sex)).unwrap();
        for (row, m, w, tol) in want {
            let (got, at) = (mm(&g, row), if sex == Sex::Male { m } else { w });
            assert!((got - at).abs() <= tol, "{sex:?} {row}: {got} against {at}");
        }
        // H1 and H2: held at 1% (guards); they read 0 to the f32 frames.
        for row in ["head.tragion_to_vertex", "head.sellion_to_menton"] {
            let r = g.row(row).unwrap();
            assert_eq!(r.against.iter().map(|a| (a.kind.code(), a.held, a.evidence())).collect::<Vec<_>>(), vec![("guard_by_construction", Some(0.01), false)], "{row}");
            assert_eq!(r.against[0].holds(&r.reading), Some(true));
            assert!(r.against[0].departure(&r.reading).unwrap().abs() < 1e-6, "{row}");
        }
        let kinds = |row: &str| g.row(row).unwrap().against.iter().map(|a| a.kind.code()).collect::<Vec<_>>();
        for row in ["head.vertex_to_sellion_over_v", "head.vertex_to_glabella_over_v", "head.sellion_over_corner_over_v", "head.glabella_over_sellion_over_v"] {
            assert_eq!(kinds(row), ["guard_by_construction"], "{row}");
        }
        assert_eq!(kinds("head.vertex_to_corner_l")[0], "reported");
        for row in ["head.vertex_to_menton", "head.sellion_over_inner_corner", "head.sellion_before_corner", "head.corner_to_menton", "head.sellion_to_menton_over_v"] {
            assert!(kinds(row).iter().all(|k| *k == "reference"), "{row}: {:?}", kinds(row));
        }
        assert!(g.row("head.glabella_over_station").unwrap().against.is_empty());
    }
}

/// The references' values as B11 prints them (cm there), each with its sample, as literals.
#[test]
fn the_references_are_b11s_as_printed() {
    assert_eq!(KENNEDY_1967_TO_TOP, [119.5, 107.5, 227.7]);
    assert_eq!(KENNEDY_TO_BACK, [[175.8, 197.7], [177.9, 201.7]]);
    assert_eq!(KENNEDY_1950_STANDING, [1650.0, 1643.4]);
    assert_eq!(KENNEDY_WOMEN_TO_TOP, [[117.6, 219.1], [119.6, 223.1]]);
    let pin = |s: Sample, sex: Sexes, size: Size, population: &str| {
        assert_eq!((s.study.as_str(), s.sex, s.size, s.age, s.statistic, s.licence), ("kennedy-1986", sex, size, Age::NotGiven, Statistic::MeasuredMean, Licence::PublicDomain));
        assert!(s.population.starts_with(population), "{}", s.population);
    };
    pin(kennedy_1967_sample(), Sexes::Men, Size::BySex { men: Count::Of(2420), women: Count::Absent }, "USAF rated officers and cadets, 1967");
    pin(kennedy_1950_sample(), Sexes::Men, Size::BySex { men: Count::Of(4000), women: Count::Absent }, "USAF rated men, 1950");
    pin(kennedy_1968_women_sample(), Sexes::Women, Size::BySex { men: Count::Absent, women: Count::Of(1905) }, "USAF women, 1968");
    pin(kennedy_1968_rated_women_sample(), Sexes::Women, Size::BySex { men: Count::Absent, women: Count::Of(455) }, "USAF women of 1968 meeting");
    assert_eq!(B11_DEPTHS, "B11-eye-height-sellion-orbit-toes-fingers.section12");
    // Each filed reference carries its sample; with it stripped the gauge is refused.
    let g = gauge(&person(Sex::Female)).unwrap();
    for r in &g.rows {
        for a in &r.against {
            if let Source::Filed(id) = &a.number.source {
                assert!(a.number.sample.is_some(), "{} {id}", r.name);
            }
        }
    }
    let mut n = g.row("head.corner_to_menton").unwrap().against[0].number.clone();
    n.sample = None;
    assert!(matches!(vinculum::numbers_ok(&[n], Some(Sexes::Women)), Err(Bad::Unsampled { .. })));
}

/// (t4) The brow's readings over the forty (FABRICA section 11, "The brow's own rule", BR5's
/// table), mm, at the defaults, from the asked points: L6's reading ([`brow_margin`], retired as a
/// relation: 1 − `drop`) 1.000 on all forty; the least of R1 (the orbit's margin over the eye's
/// upper lid), R4 (the peak over the margin), R2 (the peak over the sellion) and R3 (the brow's
/// outer end behind the eye's outer corner) per sex, with its body, as BR5 prints them to 0.01
/// and pinned here to 0.001. And the table's rows at the ends of the ranges on the forty (the
/// bracketed figures), as R4's reading at another `orbit_height` and `drop`: the peak at the
/// default less `drop` (by construction, BR5) over the margin typed at the range's end; the rows
/// at `drop` 0.005, "not recounted" in the text, counted here (by the coder, 2026-12-10).
#[test]
fn the_brows_readings_over_the_forty() {
    // Per sex (0 women, 1 men): the least and its body, for each reading.
    let mut least = [[(f64::INFINITY, 0usize); 2]; 9];
    let mut fails = [[0usize; 2]; 9];
    let mut l6 = Vec::new();
    for (name, man) in crate::homo::facies::tests::forty() {
        let k: usize = name.split(':').next().unwrap().parse().unwrap();
        let row = usize::from(man.body().sex() == Sex::Male);
        let at = asked_points(&man).unwrap();
        let t = f64::from(man.bones.iter().find(|b| b.name == "head").unwrap().head[1] as f32);
        let y = |n: &str| (at[n][1] - t) * 1000.0;
        let f = |n: &str| at[n][2] * 1000.0;
        l6.push(format!("{:.3}", brow_margin(&at).unwrap() * 1000.0));
        let peak = y("head.brow_l.peak");
        let (top, generator) = ([39.105, 39.745][row], 40.0);
        let readings = [
            y("head.brow_l.orbit") - y("head.eye_l.upper"),
            peak - y("head.brow_l.orbit"),
            peak - y("head.face.sellion"),
            f("head.eye_l.outer") - f("head.brow_l.outer"),
            // R4 at the ends (BR5's second table).
            peak - top,
            peak - 5.0 - top,
            peak - generator,
            peak - 5.0 - generator,
            peak - 5.0 - y("head.brow_l.orbit"),
        ];
        for (j, r) in readings.into_iter().enumerate() {
            if r < least[j][row].0 {
                least[j][row] = (r, k);
            }
            fails[j][row] += usize::from(r <= 0.0);
        }
    }
    assert!(l6.iter().all(|r| r == "1.000"), "L6's reading: {l6:?}");
    let got: Vec<String> = (0..9).map(|j| format!("{} {:.3} ({}); {} {:.3} ({})", fails[j][1], least[j][1].0, least[j][1].1, fails[j][0], least[j][0].0, least[j][0].1)).collect();
    // Men; women: fails, least (body). The first four as BR5 prints them (to 0.01): R1 11.37 (29),
    // 10.77 (28); R4 6.66 (1), 6.03 (0); R2 15.42 (1), 14.69 (0); R3 7.99 (35), 5.79 (34). At the
    // ends: R4 at the human top, `drop` 0, (0; 0.11) and (1; −0.27); at the human top, `drop`
    // 0.005, least −4.89 and −5.27; at 40, `drop` 0, (1; −0.14) and (5; −1.17); at 40, `drop`
    // 0.005, least −5.14 and −6.17; at the default margin, `drop` 0.005, (0; 1.66) and (0; 1.03).
    // Each rounds to the text's figure; the counts at `drop` 0.005 at the two tops (20; 20: every
    // body of the forty) are the coder's, 2026-12-10. R1 taken again (form mend, `FISSURE_DROP`: the
    // upper lid a tenth of the fissure lower): 12.405 (29), 11.846 (28), where BR5 prints 11.37, 10.77.
    let want = [
        "0 12.405 (29); 0 11.846 (28)",
        "0 6.656 (1); 0 6.031 (0)",
        "0 15.417 (1); 0 14.687 (0)",
        "0 7.992 (35); 0 5.793 (34)",
        "0 0.111 (1); 1 -0.274 (0)",
        "20 -4.889 (1); 20 -5.274 (0)",
        "1 -0.144 (1); 5 -1.169 (0)",
        "20 -5.144 (1); 20 -6.169 (0)",
        "0 1.656 (1); 0 1.031 (0)",
    ];
    assert_eq!(got, want, "the brow's readings over the forty");
}
