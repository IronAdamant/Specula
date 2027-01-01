use std::collections::BTreeMap;

use specula_core::math::{Mat4, Vec3};
use specula_core::{dmath, Json};

use crate::passes::semantic_optical::{classify_part, SemanticClass};
use super::*;

fn put4(buf: &mut [u8], w: u32, x: u32, y: u32, col: [u8; 4]) {
    let o = ((y * w + x) * 4) as usize;
    buf[o..o + 4].copy_from_slice(&col);
}

struct SceneBufs {
    spec: Vec<u8>, orm: Vec<u8>, nrm: Vec<u8>, dep: Vec<f32>, did: Vec<u32>,
    classes: BTreeMap<u32, SemanticClass>, inv: [[f32; 4]; 4],
}
impl SceneBufs {
    fn frame<'a>(&'a self, label: &'a str) -> SpecularCraftFrame<'a> {
        SpecularCraftFrame { label, width: 64, height: 64, specular_rgba: &self.spec, orm_rgba: &self.orm, normals_rgba: &self.nrm, depth: &self.dep, draw_ids: &self.did, inv_view_proj: self.inv }
    }
}

fn make_scene(
    skin_rough: f32, skin_spec_peak: f32,
    hair_rough: f32, hair_ribbon_amp: f32,
    beard_rough: f32, beard_flare: f32,
) -> SceneBufs {
    let (w, h) = (64u32, 64u32);
    let n = (w * h) as usize;
    let (mut spec, mut orm, mut nrm) = (vec![0u8; n * 4], vec![255u8; n * 4], vec![128u8; n * 4]);
    let (mut dep, mut did) = (vec![0.4f32; n], vec![0u32; n]);
    let inv = (Mat4::perspective_vk_reverse_z(35.0f32.to_radians(), 1.0, 0.05)
        * Mat4::look_at_rh(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO, Vec3::Y))
        .inverse().expect("inv").cols;

    let mut classes = BTreeMap::new();
    classes.insert(1, classify_part("body", "skin_warrior"));
    classes.insert(2, classify_part("__pilus_cards_hair", "hair_dark"));
    classes.insert(3, classify_part("__pilus_cards_beard", "beard_dark"));
    classes.insert(4, classify_part("loincloth", "linen_loincloth"));

    let u8f = |v: f32| dmath::round(v.clamp(0.0, 1.0) * 255.0) as u8;
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if y < 20 {
                // Scalp hair with optional horizontal anisotropic highlight ribbon at y = 8..11
                did[i] = 2;
                let rib = dmath::exp(-0.5 * ((y as f32 - 9.5) / 1.8) * ((y as f32 - 9.5) / 1.8));
                let sp = u8f(0.05 + hair_ribbon_amp * rib);
                put4(&mut spec, w, x, y, [sp, sp, sp, 255]);
                put4(&mut orm, w, x, y, [220, u8f(hair_rough), 0, 255]);
                let nx = u8f(0.5 + 0.3 * dmath::sin(x as f32 * 0.35));
                put4(&mut nrm, w, x, y, [nx, 150, 220, 255]);
            } else if y < 44 {
                // Skin across forehead/cheek with specular highlight over x in 20..44
                did[i] = 1;
                let (gx, gy) = ((x as f32 - 32.0) / 7.0, (y as f32 - 32.0) / 5.0);
                let g = dmath::exp(-0.5 * (gx * gx + gy * gy));
                let sp = u8f(0.03 + (skin_spec_peak - 0.03).max(0.0) * g);
                put4(&mut spec, w, x, y, [sp, sp, sp, 255]);
                put4(&mut orm, w, x, y, [220, u8f(skin_rough), 0, 255]);
                put4(&mut nrm, w, x, y, [128, 128, 255, 255]);
            } else if x < 32 {
                // Beard patch (with optional grazing cheek-beard flare on x in 10..20, y in 48..54)
                did[i] = 3;
                let sp_v = if (10..20).contains(&x) && (48..54).contains(&y) { beard_flare } else { 0.08 };
                let sp = u8f(sp_v);
                put4(&mut spec, w, x, y, [sp, sp, sp, 255]);
                put4(&mut orm, w, x, y, [210, u8f(beard_rough), 0, 255]);
                put4(&mut nrm, w, x, y, [160, 120, 210, 255]);
            } else {
                // Garment
                did[i] = 4;
                let sp = u8f(0.05);
                put4(&mut spec, w, x, y, [sp, sp, sp, 255]);
                put4(&mut orm, w, x, y, [210, u8f(0.84), 0, 255]);
                put4(&mut nrm, w, x, y, [128, 128, 255, 255]);
            }
            dep[i] = 0.4;
        }
    }
    SceneBufs { spec, orm, nrm, dep, did, classes, inv }
}

#[test]
fn healthy_realistic_pbr_materials_pass_two_sided_specular_craft() {
    let s = make_scene(0.66, 0.22, 0.38, 0.24, 0.52, 0.14);
    let rep = audit_specular_craft(&s.frame("key"), &s.classes, &SpecularCraftConfig::default());
    assert!(rep.passed, "realistic skin+hair+beard+linen must PASS: {:?}", rep.failures);
    assert!(rep.hair_aniso_ribbon_contrast.unwrap_or(0.0) >= 0.08);
    assert!(rep.skin_roughness_median.unwrap_or(1.0) <= 0.78);
    assert!(rep.skin_spec_p95.unwrap_or(0.0) >= 0.08);
    assert_eq!(rep.to_json().get("passed").and_then(Json::as_bool), Some(true));
}

#[test]
fn chalky_spearman_skin_playdoh_hair_and_grazing_beard_flare_all_fail_with_hotspots() {
    // 1. Current Spearman chalky skin (roughness=0.98, dead specular=0.03) + Play-Doh hair (roughness=0.72, flat ribbon)
    let s1 = make_scene(0.98, 0.03, 0.72, 0.01, 0.76, 0.10);
    let rep = audit_specular_craft(&s1.frame("key"), &s1.classes, &SpecularCraftConfig::default());
    assert!(!rep.passed, "chalky 0.98 skin + 0.72 Play-Doh hair must FAIL");
    assert!(rep.hotspots.iter().any(|h| h.gate == "skin_chalk_roughness" && h.delta > 0.15));
    assert!(rep.hotspots.iter().any(|h| h.gate == "skin_chalk_spec" && h.delta < 0.0));
    assert!(rep.hotspots.iter().any(|h| h.gate == "hair_playdoh_roughness" && h.delta > 0.15));
    assert!(rep.hotspots.iter().any(|h| h.gate == "hair_playdoh_aniso" && h.delta < 0.0));

    // 2. Wide-shout cheek-beard grazing flare (spec_luma = 0.85 > 0.65) + glossy plastic skin (roughness = 0.25)
    let s2 = make_scene(0.25, 0.85, 0.38, 0.24, 0.20, 0.85);
    let rep2 = audit_specular_craft(&s2.frame("grazing"), &s2.classes, &SpecularCraftConfig::default());
    assert!(!rep2.passed, "grazing beard flare + plastic skin must FAIL");
    assert!(rep2.fibrous_flare_px >= 50 && rep2.fibrous_spec_max > 0.80);
    assert!(rep2.hotspots.iter().any(|h| h.gate == "fibrous_spec_flare" && h.px.is_some()));
    assert!(rep2.hotspots.iter().any(|h| h.gate == "skin_plastic_roughness"));
    assert!(rep2.hotspots.iter().any(|h| h.gate == "beard_plastic_roughness"));

    // 3. Multi-light: key passes + grazing flares -> combined MUST FAIL!
    let sk = make_scene(0.66, 0.22, 0.38, 0.24, 0.52, 0.14);
    let sg = make_scene(0.66, 0.12, 0.38, 0.04, 0.52, 0.82);
    let rep_m = audit_specular_craft_multi(&[sk.frame("key"), sg.frame("grazing")], &sk.classes, &SpecularCraftConfig::default());
    assert!(!rep_m.passed && rep_m.fibrous_flare_px > 3, "grazing flare must fail multi-light: {:?}", rep_m.failures);
}

#[test]
fn multi_light_roughness_retains_both_extremes_and_their_source_views() {
    let healthy = make_scene(0.66, 0.22, 0.38, 0.24, 0.52, 0.14);
    let glossy = make_scene(0.30, 0.22, 0.10, 0.24, 0.52, 0.14);
    let matte = make_scene(0.90, 0.22, 0.70, 0.24, 0.52, 0.14);
    let cfg = SpecularCraftConfig::default();
    let key = healthy.frame("key");
    let low = glossy.frame("low");
    let high = matte.frame("high");
    let audit = |frames: &[_]| audit_specular_craft_multi(frames, &healthy.classes, &cfg);
    let hair_only = make_scene(0.66, 0.22, 0.10, 0.24, 0.52, 0.14);
    let report = audit(&[key, hair_only.frame("grazing")]);
    assert!(!report.passed);
    assert_eq!(report.hotspots.len(), 1);
    assert_eq!(report.hotspots[0].gate, "hair_plastic_roughness");
    assert_eq!(report.hotspots[0].view.as_deref(), Some("grazing"));
    let json = report.to_json();
    assert!(json.get("min_hair_roughness_median").unwrap().as_f64().unwrap() < 0.18);
    assert!(json.get("hair_roughness_median").unwrap().as_f64().unwrap() > 0.37);
    for frames in [[key, low], [low, key], [low, high], [high, low]] {
        let report = audit(&frames);
        assert!(!report.passed);
        for (view, single) in [("low", low), ("high", high)] {
            if !frames.iter().any(|f| f.label == view) { continue; }
            let expected = audit(&[single]);
            assert_eq!(expected.hotspots.len(), 2);
            for spot in &expected.hotspots {
                assert_eq!(spot.view.as_deref(), Some(view));
                assert!(spot.px.is_some() && (spot.delta < 0.0) == (view == "low"));
                assert!(report.hotspots.contains(spot), "{view}: {report:?}");
                assert!(report.failures.iter().any(|f| f.starts_with(&spot.gate)));
            }
        }
    }

    // Low vibrancy can be a consequence of lighting, unlike a material's roughness.
    let dim = make_scene(0.66, 0.03, 0.38, 0.01, 0.52, 0.14);
    assert!(!audit(&[dim.frame("dim")]).passed);
    let recovered = audit(&[dim.frame("dim"), key]);
    assert!(recovered.passed && recovered.hotspots.is_empty());
}

#[test]
fn specular_craft_fails_closed_on_empty_or_non_finite_inputs() {
    let empty = SpecularCraftFrame { label: "empty", width: 0, height: 0, specular_rgba: &[], orm_rgba: &[], normals_rgba: &[], depth: &[], draw_ids: &[], inv_view_proj: Mat4::IDENTITY.cols };
    assert!(!audit_specular_craft(&empty, &BTreeMap::new(), &SpecularCraftConfig::default()).passed);
    let s = make_scene(0.66, 0.22, 0.38, 0.24, 0.52, 0.14);
    assert!(!audit_specular_craft(&s.frame("nan"), &s.classes, &SpecularCraftConfig { max_fibrous_spec_luma: f32::NAN, ..Default::default() }).passed);
}
