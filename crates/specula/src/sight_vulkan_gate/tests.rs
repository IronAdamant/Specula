use super::*;
use crate::sight::Camera;
use specula_core::math::Vec3;
use std::collections::BTreeMap;
use std::sync::Arc;

fn mk_prov(idx: usize, part: &str, mat: &str) -> DrawProvenance {
    DrawProvenance {
        draw_index: idx, entity_id: 1, entity_path: "/hero".into(), part_idx: idx,
        part_name: part.into(), material_name: mat.into(), provenance_prefix: "recipe".into(), world_xform: Mat4::IDENTITY,
    }
}

fn base_snap(w: u32, h: u32, draw_ids: Vec<u32>, provs: Vec<DrawProvenance>) -> StreamSnapshot {
    let n = (w * h) as usize;
    StreamSnapshot {
        seq: 1, world_revision: 1, tick: 1, state_hash: 1, camera_version: 1,
        camera: Camera::new(Vec3::new(0.0, 1.5, 1.5), Vec3::new(0.0, 1.5, 0.0), 40.0),
        width: w, height: h, pbr_rgba: Arc::new(vec![160u8; n * 4]), draw_ids: Arc::new(draw_ids),
        depth: Arc::new(vec![0.25f32; n]), draw_provenances: Arc::new(provs),
        aovs: BTreeMap::new(), numbers: Json::Null, nodes: Json::Null,
    }
}

fn req(preset: &str) -> AutoAuditRequest {
    AutoAuditRequest { preset: preset.into(), auto_pin: true, ..Default::default() }
}

fn enc_normal(nx: f32, ny: f32, nz: f32) -> [u8; 4] {
    let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
    [
        (((nx / len) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
        (((ny / len) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
        (((nz / len) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
        255,
    ]
}

#[test]
fn missing_channel_reports_structured_error() {
    let snap = base_snap(32, 32, vec![1; 32 * 32], vec![mk_prov(0, "skin", "skin")]);
    let r = run_stream_auto_audit(&snap, &req("hairline"));
    assert!(!r.passed && r.missing_channel.as_deref() == Some("albedo_no_alpha"));
}

#[test]
fn all_eight_presets_fail_closed_on_empty_subject_coverage() {
    let (w, h) = (32u32, 32u32);
    let n = (w * h) as usize;
    let mut snap = base_snap(w, h, vec![0u32; n], vec![mk_prov(0, "skin", "skin")]);
    snap.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
    snap.aovs.insert("albedo_no_alpha".into(), Arc::new([150, 130, 120, 255].repeat(n)));
    for preset in ["general", "back_trap", "eye_macro", "viseme_oo", "chin_beard", "hairline", "crown_shingle", "wrist_grip"] {
        let r = run_stream_auto_audit(&snap, &req(preset));
        assert!(!r.passed, "preset '{preset}' must NEVER vacuously pass on empty coverage");
        assert!(r.failures.iter().any(|f| f.contains("insufficient_subject_coverage")), "preset '{preset}' failures={:?}", r.failures);
    }
}

#[test]
fn viseme_oo_catches_real_zoned_teeth_provenance_and_missing_teeth_provenance() {
    let (w, h) = (64u32, 64u32);
    let n = (w * h) as usize;
    let provs = vec![
        mk_prov(0, "skin:head", "skin+__atlas_skin"),
        mk_prov(1, "__specula_teeth:oral", "__specula_teeth+__atlas_teeth"),
        mk_prov(2, "oral_cavity:oral", "__specula_oral"),
    ];
    let mut ids = vec![1u32; n];
    for y in 26..38 { for x in 26..38 { ids[(y * w + x) as usize] = if y < 29 { 2 } else { 3 }; } }
    let mut snap = base_snap(w, h, ids.clone(), provs);
    snap.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
    let res = run_stream_auto_audit(&snap, &req("viseme_oo"));
    assert!(!res.passed, "real __specula_teeth:oral provenance must be caught");
    assert_eq!(res.metrics.get("live_viseme_oo_teeth_px").and_then(Json::as_u64), Some(36));
    assert!(res.candidate_pins.iter().any(|p| p.defect_class == "viseme_oo_teeth_visible"));

    // Missing teeth provenance alongside oral cavity fails closed with missing_provenance:teeth.
    let provs_no_teeth = vec![mk_prov(0, "skin:head", "skin"), mk_prov(1, "oral_cavity:oral", "__specula_oral")];
    let mut ids2 = vec![1u32; n];
    for y in 26..38 { for x in 26..38 { ids2[(y * w + x) as usize] = 2; } }
    let mut snap2 = base_snap(w, h, ids2, provs_no_teeth);
    snap2.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
    let res2 = run_stream_auto_audit(&snap2, &req("viseme_oo"));
    assert!(!res2.passed && res2.failures.iter().any(|f| f == "missing_provenance:teeth"));
}

#[test]
fn chin_beard_catches_lateral_skin_and_upper_beard_enclosure() {
    let (w, h) = (48u32, 48u32);
    let provs = vec![
        mk_prov(0, "skin", "skin"),
        mk_prov(1, "beard_dark", "beard_dark"),
        mk_prov(2, "__specula_oral", "__specula_oral"),
    ];
    let mut ids = vec![1u32; (w * h) as usize];
    for y in 12..40 { for x in 8..40 { ids[(y * w + x) as usize] = 2; } }
    // Mouth opening above chin (y_cut = 18) with beard bridging across upper lip & sides.
    for y in 14..17 { for x in 20..28 { ids[(y * w + x) as usize] = 3; } }
    // Lateral chin skin bleed at x = 11..15 (far outside old 42% crop!) and right below y_cut.
    for y in 20..24 { for x in 11..15 { ids[(y * w + x) as usize] = 1; } }
    let bad = run_stream_auto_audit(&base_snap(w, h, ids.clone(), provs.clone()), &req("chin_beard"));
    assert!(!bad.passed, "lateral chin skin patch must be caught: {:?}", bad.metrics);
    assert_eq!(bad.metrics.get("enclosed_skin_px").and_then(Json::as_u64), Some(16));
    assert_eq!(bad.metrics.get("raw_enclosed_px").and_then(Json::as_u64), Some(16));
    assert_eq!(bad.candidate_pins.len(), 1);

    for y in 20..24 { for x in 11..15 { ids[(y * w + x) as usize] = 2; } }
    let ok = run_stream_auto_audit(&base_snap(w, h, ids, provs), &req("chin_beard"));
    assert!(ok.passed && ok.metrics.get("enclosed_skin_px").and_then(Json::as_u64) == Some(0));
}

#[test]
fn hairline_uses_scalp_hair_only_and_excludes_mustache() {
    let (w, h) = (64u32, 64u32);
    let provs = vec![
        mk_prov(0, "skin", "skin"),
        mk_prov(1, "hair_cards", "hair_dark+__pilus_cards_scalp_01"),
        mk_prov(2, "mustache_cards", "hair_dark+__pilus_cards_mustache_01"),
    ];
    let mut ids = vec![1u32; (w * h) as usize];
    for y in 0..14 { for x in 8..56 { ids[(y * w + x) as usize] = 2; } }
    for y in 42..48 { for x in 22..42 { ids[(y * w + x) as usize] = 3; } }
    let mut alb = [180, 150, 130, 255].repeat((w * h) as usize);
    // Darken skin only right under the mustache (lower face) — must NOT fail forehead hairline!
    for y in 48..54 {
        for x in 20..44 {
            let o = ((y * w + x) * 4) as usize;
            alb[o..o + 4].copy_from_slice(&[60, 45, 40, 255]);
        }
    }
    let mut snap = base_snap(w, h, ids, provs);
    snap.aovs.insert("albedo_no_alpha".into(), Arc::new(alb));
    let res = run_stream_auto_audit(&snap, &req("hairline"));
    assert!(res.passed, "mustache darkening must not pollute forehead hairline: {:?}", res.failures);
}

#[test]
fn back_trap_catches_horizontal_ridge_even_below_p99_threshold() {
    let (w, h) = (96u32, 96u32);
    let n = (w * h) as usize;
    let mut gn = Vec::with_capacity(n * 4);
    for y in 0..h {
        for x in 0..w {
            // Smooth gentle curve across back + one crisp horizontal crease band along y = 48.
            let nx = (x as f32 - 48.0) * 0.002;
            let base_ny = (y as f32 - 48.0) * 0.002;
            let step = if y >= 48 { 0.14 } else { -0.14 };
            let ny = if (46..=50).contains(&y) { base_ny + step * ((y as f32 - 48.0).clamp(-1.0, 1.0)) } else { base_ny + step };
            gn.extend_from_slice(&enc_normal(nx, ny, 1.0));
        }
    }
    let mut snap = base_snap(w, h, vec![1u32; n], vec![mk_prov(0, "skin", "skin")]);
    snap.aovs.insert("geo_normals".into(), Arc::new(gn));
    let res = run_stream_auto_audit(&snap, &req("back_trap"));
    assert!(!res.passed, "horizontal back_trap bar must honestly FAIL: {:?}", res.metrics);
    assert!(res.failures.iter().any(|f| f.contains("band") || f.contains("ridge_jump")), "failures={:?}", res.failures);
}

#[test]
fn wrist_grip_detects_pbr_dark_crease_line_on_skin_only() {
    let (w, h) = (48u32, 48u32);
    let n = (w * h) as usize;
    let provs = vec![mk_prov(0, "skin", "skin"), mk_prov(1, "spear_shaft", "wood_ash")];
    let mut ids = vec![1u32; n];
    for y in 0..h { for x in 36..w { ids[(y * w + x) as usize] = 2; } }
    let mut pbr = [180, 150, 130, 255].repeat(n);
    // Dark prop pixels on non-skin draw_id=2 must be ignored.
    for y in 0..h { for x in 36..w { let o = ((y * w + x) * 4) as usize; pbr[o..o + 4].copy_from_slice(&[10, 10, 10, 255]); } }
    let mut snap = base_snap(w, h, ids, provs);
    snap.pbr_rgba = Arc::new(pbr.clone());
    snap.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
    snap.aovs.insert("geo_clay".into(), Arc::new([180, 180, 180, 255].repeat(n)));
    let clean = run_stream_auto_audit(&snap, &req("wrist_grip"));
    assert!(clean.passed, "dark non-skin prop must not fail wrist_grip: {:?}", clean.failures);

    // Broad smooth 3D shadow gradient on the underside of the limb must NOT false-fail as a crease line.
    let mut shaded = pbr.clone();
    for y in 0..h {
        let t = (y as f32 / (h - 1) as f32).clamp(0.0, 1.0);
        let v = (180.0 * (1.0 - 0.85 * t)) as u8;
        for x in 0..36 {
            let o = ((y * w + x) * 4) as usize;
            shaded[o..o + 4].copy_from_slice(&[v, (v as f32 * 0.85) as u8, (v as f32 * 0.75) as u8, 255]);
        }
    }
    snap.pbr_rgba = Arc::new(shaded);
    let shadow_ok = run_stream_auto_audit(&snap, &req("wrist_grip"));
    assert!(shadow_ok.passed, "smooth 3D limb shadow must not false-fail wrist_grip: {:?}", shadow_ok.failures);

    // Paint a thin 12-px dark crease line on skin in pbr_rgba (while geo_clay stays flat!).
    for x in 10..22 {
        let o = ((24 * w + x) * 4) as usize;
        pbr[o..o + 4].copy_from_slice(&[30, 25, 20, 255]);
    }
    snap.pbr_rgba = Arc::new(pbr);
    let bad = run_stream_auto_audit(&snap, &req("wrist_grip"));
    assert!(!bad.passed, "12-px dark PBR crease line on skin must FAIL wrist_grip: {:?}", bad.metrics);
    assert_eq!(bad.metrics.get("max_dark_component_px").and_then(Json::as_u64), Some(12));
    assert!(bad.candidate_pins.iter().any(|p| p.defect_class == "wrist_grip_dark_crease"));
}

#[test]
fn viseme_oo_audits_upper_cheek_above_beard_and_catches_trench() {
    let (w, h) = (128u32, 128u32);
    let n = (w * h) as usize;
    let provs = vec![
        mk_prov(0, "skin:head", "skin+__atlas_skin"),
        mk_prov(1, "__specula_teeth:oral", "__specula_teeth"),
        mk_prov(2, "oral_cavity:oral", "__specula_oral"),
        mk_prov(3, "beard_dark+__pilus_mass_beard", "beard_dark"),
    ];
    let mut ids = vec![1u32; n];
    // Full beard + mustache covering lower face (`y >= 60`), leaving bare upper cheeks above.
    for y in 60..124 { for x in 10..118 { ids[(y * w + x) as usize] = 4; } }
    // Clean round oral aperture (`16x16`) with 0 teeth visible.
    for y in 66..82 { for x in 56..72 { ids[(y * w + x) as usize] = 3; } }
    let mut snap = base_snap(w, h, ids.clone(), provs);
    snap.aovs.insert("geo_normals".into(), Arc::new([128, 128, 255, 255].repeat(n)));
    let ok = run_stream_auto_audit(&snap, &req("viseme_oo"));
    assert!(ok.passed, "bearded viseme_oo with smooth bare cheeks must PASS: {:?}", ok.failures);
    let eval_px = ok.metrics.get("cheek_continuity").and_then(|c| c.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0);
    assert!(eval_px >= 150, "bearded viseme_oo must evaluate >= 150 bare upper-cheek px, got {eval_px}");

    // Carve a realistic 35-degree organic diagonal cheek trench (`~18°` smooth normal step, well
    // below the 45° hard-edge crease cutoff) in the bare upper cheek above the mustache.
    let mut gn = Vec::with_capacity(n * 4);
    for y in 0..h {
        for x in 0..w {
            let signed = (x as f32 - 24.0) * 0.57 - (y as f32 - 38.0) * 0.82;
            let s = (signed / 2.0).clamp(-1.0, 1.0);
            let nx = (x as f32 - 64.0) * 0.002 + 0.14 * 0.57 * s;
            let ny = (y as f32 - 64.0) * 0.002 - 0.14 * 0.82 * s;
            gn.extend_from_slice(&enc_normal(nx, ny, 1.0));
        }
    }
    snap.aovs.insert("geo_normals".into(), Arc::new(gn));
    let bad = run_stream_auto_audit(&snap, &req("viseme_oo"));
    assert!(!bad.passed, "diagonal trench on bare upper cheek of bearded face must FAIL: {:?}", bad.metrics);
    assert!(bad.candidate_pins.iter().any(|p| p.defect_class == "viseme_oo_cheek_trench"));
}

#[test]
fn eye_macro_masks_pass2_brow_fringe_but_still_catches_horizontal_eyelid_crease() {
    let (w, h) = (96u32, 96u32);
    let n = (w * h) as usize;
    let provs = vec![
        mk_prov(0, "skin:head", "skin+__atlas_skin"),
        mk_prov(1, "brows_dark", "brow_dark+__pilus_cards_brow"),
        mk_prov(2, "lashes_dark", "lash_dark"),
        mk_prov(3, "__specula_eyes", "__specula_eyes"),
    ];
    let mut ids = vec![1u32; n];
    // Horizontal brow band at y = 16..22 (did=2), lash line y = 66..68 (did=3), eyeball y = 68..74 (did=4).
    for y in 16..22 { for x in 14..82 { ids[(y * w + x) as usize] = 2; } }
    for y in 66..68 { for x in 24..72 { ids[(y * w + x) as usize] = 3; } }
    for y in 68..74 { for x in 26..70 { ids[(y * w + x) as usize] = 4; } }

    // (a) Clean forehead/eyelid skin with Pass-2 brow-card fringe (3 px around brow) AND 3-px
    //     anatomical tarsal roll-in rim around the lash/eye opening (`y = 63..66` and `74..77`).
    let mut gn_halo = Vec::with_capacity(n * 4);
    for y in 0..h {
        for x in 0..w {
            let nx = (x as f32 - 48.0) * 0.002;
            let mut ny = (y as f32 - 48.0) * 0.002;
            if (14..82).contains(&x) && ((13..16).contains(&y) || (22..25).contains(&y)) {
                ny += if y < 16 { -0.22 } else { 0.22 };
            }
            if (24..72).contains(&x) && ((63..66).contains(&y) || (74..77).contains(&y)) {
                ny += if y < 66 { -0.26 } else { 0.26 };
            }
            gn_halo.extend_from_slice(&enc_normal(nx, ny, 1.0));
        }
    }
    let mut snap = base_snap(w, h, ids, provs);
    snap.aovs.insert("geo_normals".into(), Arc::new(gn_halo));
    let clean = run_stream_auto_audit(&snap, &req("eye_macro"));
    assert!(clean.passed, "4px Pass-2 brow fringe + 3px tarsal lash rim must not false-positive on clean skin: {:?}", clean.failures);

    // (b) Real horizontal eyelid crease >= 4 px above the lash/eye opening (`y = 54..58`)
    //     MUST still FAIL with `forbidden_band_energy_ratio > 0.55`!
    let mut gn_crease = Vec::with_capacity(n * 4);
    for y in 0..h {
        for x in 0..w {
            let nx = (x as f32 - 48.0) * 0.002;
            let base_ny = (y as f32 - 48.0) * 0.002;
            let step = if y >= 56 { 0.16 } else { -0.16 };
            let ny = if (54..=58).contains(&y) { base_ny + step * ((y as f32 - 56.0).clamp(-1.0, 1.0)) } else { base_ny + step };
            gn_crease.extend_from_slice(&enc_normal(nx, ny, 1.0));
        }
    }
    snap.aovs.insert("geo_normals".into(), Arc::new(gn_crease));
    let bad = run_stream_auto_audit(&snap, &req("eye_macro"));
    let forb = bad.metrics.get("forbidden_band_energy_ratio").and_then(Json::as_f64).unwrap_or(0.0);
    assert!(!bad.passed && forb > 0.55, "horizontal eyelid crease >=4px above lash must FAIL (>0.55), got passed={} forb={forb:.3} {:?}", bad.passed, bad.failures);
}

#[test]
fn unmasked_gates_propagate_max_ridge_jump_forbidden_band_fringe_tears_and_ala_free_cheek_roi() {
    // 1. `eye_macro` & `wrist_grip` catch isolated `max_ridge_jump > 4.50` point spikes AND
    //    `wrist_grip` honors `req.forbidden_angle_band_deg`.
    let ((w, h), n) = ((96u32, 96u32), 96 * 96);
    let mut gn = Vec::with_capacity(n * 4);
    for y in 0..h {
        for x in 0..w {
            let (mut nx, mut ny) = ((x as f32 - 48.0) * 0.002, (y as f32 - 48.0) * 0.002);
            if x == 48 && y == 48 { nx += 0.34; ny += 0.34; }
            gn.extend_from_slice(&enc_normal(nx, ny, 1.0));
        }
    }
    let mut snap = base_snap(w, h, vec![1u32; n], vec![mk_prov(0, "skin:head", "skin")]);
    snap.aovs.insert("geo_normals".into(), Arc::new(gn));
    let eye_spike = run_stream_auto_audit(&snap, &req("eye_macro"));
    assert!(!eye_spike.passed && eye_spike.failures.iter().any(|f| f.contains("max_ridge_jump")), "eye_macro must fail max_ridge_jump>4.50: {:?}", eye_spike.failures);
    let wrist_spike = run_stream_auto_audit(&snap, &req("wrist_grip"));
    assert!(!wrist_spike.passed && wrist_spike.failures.iter().any(|f| f.contains("max_ridge_jump")), "wrist_grip must fail max_ridge_jump>4.50: {:?}", wrist_spike.failures);

    // `wrist_grip` forbidden_angle_band_deg + restored `max_jump > 2.5` dir_active catches a subtle
    // horizontal ridge (`max_ridge_jump ~ 3.4` in `(2.5, 4.2)`, `p99 < 2.2`).
    let mut gn_band = Vec::with_capacity(n * 4);
    for y in 0..h {
        let step = if y >= 48 { 0.042 } else { -0.042 };
        let ridge_ny = if (47..=49).contains(&y) { step * (y as f32 - 48.0).clamp(-1.0, 1.0) } else { step };
        for x in 0..w {
            let ny = (y as f32 - 48.0) * 0.002 + if (24..72).contains(&x) { ridge_ny } else { 0.0 };
            gn_band.extend_from_slice(&enc_normal((x as f32 - 48.0) * 0.002, ny, 1.0));
        }
    }
    snap.aovs.insert("geo_normals".into(), Arc::new(gn_band));
    let band_req = AutoAuditRequest { preset: "wrist_grip".into(), forbidden_angle_band_deg: Some([0.0, 18.0]), auto_pin: true, ..Default::default() };
    let wrist_band = run_stream_auto_audit(&snap, &band_req);
    assert!(!wrist_band.passed && wrist_band.failures.iter().any(|f| f.contains("forbidden_band_energy_ratio")), "wrist_grip must honor forbidden_angle_band_deg: {:?}", wrist_band.failures);
    let band_90 = run_stream_auto_audit(&snap, &AutoAuditRequest { forbidden_angle_band_deg: Some([90.0, 18.0]), ..band_req });
    assert!(!band_90.failures.iter().any(|f| f.contains("forbidden_band_energy_ratio")), "orthogonal forbidden_angle_band_deg must not trigger: {:?}", band_90.failures);

    // 2. `viseme_oo` cheek ROI is decoupled from 2 px mouth-width jitter (never walks onto nasal ala)
    //    AND `enrich_viseme_oo` / `enrich_chin_beard` propagate `perioral_tears` & `aperture_tears` failures!
    let ((vw, vh), vn) = ((128u32, 128u32), 128 * 128);
    let provs = vec![
        mk_prov(0, "skin:head", "skin"),
        mk_prov(1, "__specula_teeth:oral", "__specula_teeth"),
        mk_prov(2, "oral_cavity:oral", "__specula_oral"),
        mk_prov(3, "beard_dark+__pilus_cards_beard", "beard_dark"),
    ];
    let mut gn_ala = Vec::with_capacity(vn * 4);
    for y in 0..vh {
        for x in 0..vw {
            let ala = if (46..=50).contains(&x) && (24..60).contains(&y) { 0.45 } else { 0.0 };
            gn_ala.extend_from_slice(&enc_normal((x as f32 - 64.0) * 0.002 + ala, (y as f32 - 64.0) * 0.002, 1.0));
        }
    }
    let mut eval_pxs = Vec::new();
    for (ox0, ox1) in [(56u32, 72u32), (55, 73)] {
        let mut ids = vec![1u32; vn];
        for y in 66..82 { for x in ox0..ox1 { ids[(y * vw + x) as usize] = 3; } }
        let mut s_oo = base_snap(vw, vh, ids, provs.clone());
        s_oo.aovs.insert("geo_normals".into(), Arc::new(gn_ala.clone()));
        let r_oo = run_stream_auto_audit(&s_oo, &req("viseme_oo"));
        assert!(r_oo.passed, "2px mouth width shift [{ox0}..{ox1}] must not walk onto nasal ala: {:?}", r_oo.failures);
        eval_pxs.push(r_oo.metrics.get("cheek_continuity").and_then(|c| c.get("evaluated_px")).and_then(Json::as_u64).unwrap_or(0));
    }
    assert_eq!(eval_pxs[0], eval_pxs[1], "cheek evaluated_px must be invariant to 2px mouth width shift");

    let mut ids_tear = vec![1u32; vn];
    for y in 84..122 { for x in 20..108 { ids_tear[(y * vw + x) as usize] = 4; } }
    for y in 64..84 { for x in 52..76 { ids_tear[(y * vw + x) as usize] = 3; } }
    for y in 68..78 { for x in 62..66 { ids_tear[(y * vw + x) as usize] = 4; } }
    let mut s_tear = base_snap(vw, vh, ids_tear, provs);
    let mut dep = vec![0.25f32; vn];
    for y in 68..78 { for x in 62..66 { dep[(y * vw + x) as usize] = 0.30; } }
    s_tear.depth = Arc::new(dep);
    s_tear.aovs.insert("geo_normals".into(), Arc::new([128u8, 128, 255, 255].repeat(vn)));
    let mut alb = [30u8, 22, 18, 255].repeat(vn);
    for i in 0..vn { if s_tear.draw_ids[i] == 1 { alb[i * 4..i * 4 + 4].copy_from_slice(&[210, 180, 165, 255]); } }
    s_tear.aovs.insert("albedo".into(), Arc::new(alb.clone()));
    s_tear.aovs.insert("albedo_no_alpha".into(), Arc::new(alb));
    let oo_tear = run_stream_auto_audit(&s_tear, &req("viseme_oo"));
    assert!(!oo_tear.passed && oo_tear.failures.iter().any(|f| f.starts_with("perioral_tears:")), "enrich_viseme_oo must propagate perioral_tears failure: {:?}", oo_tear.failures);
    let cb_tear = run_stream_auto_audit(&s_tear, &req("chin_beard"));
    assert!(!cb_tear.passed && cb_tear.failures.iter().any(|f| f.starts_with("aperture_tears:")), "enrich_chin_beard must propagate aperture_tears failure: {:?}", cb_tear.failures);
}
