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

#[test]
fn print_the_median_two() {
    for sex in [Sex::Male, Sex::Female] {
        let g = gauge(&person(sex)).unwrap();
        println!("{sex:?}\n{}", g.lines());
    }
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
        for row in ["head.vertex_to_sellion", "head.vertex_to_glabella", "head.sellion_over_corner", "head.glabella_over_sellion"] {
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

/// L6 over the forty: the brow's peak no lower than the glabella less 1 mm. Reported (the count
/// and the worst body); attached only if every body holds it.
#[test]
fn l6_over_the_forty() {
    let mut fail = Vec::new();
    let mut worst = (f64::INFINITY, String::new());
    for (name, man) in crate::homo::facies::tests::forty() {
        let m = brow_margin(&asked_points(&man).unwrap()).unwrap();
        if m < worst.0 {
            worst = (m, name.clone());
        }
        if m < 0.0 {
            fail.push(name);
        }
    }
    println!("L6: {} of 40 fail; worst margin {:.3} mm, {}", fail.len(), worst.0 * 1000.0, worst.1);
    // Not every body holds it: L6 is not attached to the plan (FABRICA section 11, (L-b)).
    assert_eq!((fail.len(), format!("{:.3}", worst.0 * 1000.0)), (4, "-0.239".to_owned()), "{fail:?}");
}
