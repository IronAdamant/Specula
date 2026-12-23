//! Adversarial negative-control unit tests for [`super::seam_cone`].

use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};

use super::{audit_seam_cone, render_seam_cone_sheet, SeamConeOptions, SeamExpectation};

#[allow(clippy::too_many_arguments)]
fn push_quad(
    g: &mut GeometryIR,
    name: &str,
    mat_idx: usize,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    z: f32,
) {
    let base = g.positions.len() as u32;
    let first = g.indices.len() as u32;
    g.positions.extend_from_slice(&[
        [x0, y0, z],
        [x1, y0, z],
        [x1, y1, z],
        [x0, y1, z],
    ]);
    g.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 4]);
    g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    g.submeshes.push(SubmeshIR {
        name: name.to_owned(),
        material_index: mat_idx,
        first_index: first,
        index_count: 6,
        zone_bit: None,
    });
}

fn push_box(g: &mut GeometryIR, name: &str, mat_idx: usize, min: [f32; 3], max: [f32; 3]) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let first = g.indices.len() as u32;
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0]),
        ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0]),
        ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0]),
        ([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
    ];
    for (q, n) in faces {
        let base = g.positions.len() as u32;
        g.positions.extend_from_slice(&q);
        g.normals.extend_from_slice(&[n; 4]);
        g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    g.submeshes.push(SubmeshIR {
        name: name.to_owned(),
        material_index: mat_idx,
        first_index: first,
        index_count: 36,
        zone_bit: None,
    });
}

fn mat_rgb(name: &str, rgb: [f32; 3]) -> MaterialSlotIR {
    MaterialSlotIR {
        name: name.to_owned(),
        base_color_factor: [rgb[0], rgb[1], rgb[2], 1.0],
        ..MaterialSlotIR::default()
    }
}

fn sealed_exp() -> SeamExpectation {
    SeamExpectation::SealedOccluder {
        occluder_a: "upper_lip".to_owned(),
        occluder_b: "lower_lip".to_owned(),
        interior_target: "oral_cavity".to_owned(),
        min_target_area_px: 100,
    }
}

#[test]
fn thin_overlap_passing_center_view_must_fail_oblique_cone() {
    // Upper lip at z=+2.5mm covers y=[0..+20mm]; lower lip at z=0 covers y=[-20..+0.08mm].
    // Center 0 deg view is 100% covered (+0.08mm overlap), but -10 deg pitch peers under the step
    // (2.5mm * tan(10 deg) = 0.44mm > 0.08mm) and exposes oral_cavity.
    let mut a = AssetIR::new("thin_overlap");
    a.materials = vec![mat_rgb("skin", [0.8, 0.6, 0.5]), mat_rgb("cavity", [0.4, 0.05, 0.05])];
    push_quad(&mut a.geometry, "upper_lip", 0, -0.02, 0.02, 0.0, 0.02, 0.0025);
    push_quad(&mut a.geometry, "lower_lip", 0, -0.02, 0.02, -0.02, 0.00008, 0.0);
    push_quad(&mut a.geometry, "oral_cavity", 1, -0.018, 0.018, -0.012, 0.012, -0.006);

    let opts = SeamConeOptions { tile_size: 256, ..SeamConeOptions::default() };
    let (sheet, rep) = render_seam_cone_sheet(&a, &a.geometry.positions, &sealed_exp(), &opts);
    assert_eq!(rep.views.len(), 9);
    assert!(!rep.under_resolved && rep.px_per_mm >= 2.0, "px/mm={}", rep.px_per_mm);
    let center = rep.views.iter().find(|v| v.label == "CENTER_0_0").unwrap();
    assert_eq!(center.leak_px, 0, "center 0 deg view should see 0 leak px on +0.08mm overlap");
    assert!(rep.worst_leak_px > 0, "oblique pitch/yaw MUST catch leak: {}", rep.to_json().to_pretty());
    assert!(!rep.passed, "thin overlap cheating 0 deg view must fail");
    assert_eq!(sheet.width, 256 * 3);
}

#[test]
fn painted_same_rgb_interior_target_still_fails_via_semantic_id() {
    // Exact identical RGB material color for occluders and interior target, with a 1.5mm slit.
    let same_rgb = [0.76, 0.58, 0.49];
    let mut a = AssetIR::new("camouflage_leak");
    a.materials = vec![mat_rgb("lip_mat", same_rgb), mat_rgb("camo_cavity", same_rgb)];
    push_quad(&mut a.geometry, "upper_lip", 0, -0.02, 0.02, 0.00075, 0.02, 0.0);
    push_quad(&mut a.geometry, "lower_lip", 0, -0.02, 0.02, -0.02, -0.00075, 0.0);
    push_quad(&mut a.geometry, "oral_cavity", 1, -0.018, 0.018, -0.012, 0.012, -0.005);

    let rep = audit_seam_cone(&a, &a.geometry.positions, &sealed_exp(), &SeamConeOptions::default());
    assert!(!rep.under_resolved);
    assert!(rep.worst_leak_px > 20, "semantic ID buffer must catch same-RGB leak: {}", rep.worst_leak_px);
    assert!(!rep.passed);
}

#[test]
fn hidden_internal_baffle_behind_gapped_rim_fails_3d_clearance_check() {
    // Front lips have a 4mm gap (y=+2mm vs y=-2mm at z=0), while a hidden rear baffle at z=-3mm
    // blocks the oral_cavity. Both as a separate submesh AND merged inside upper_lip it must FAIL.
    let mut a_sep = AssetIR::new("baffle_separate");
    a_sep.materials = vec![mat_rgb("skin", [0.8, 0.6, 0.5]), mat_rgb("cavity", [0.3, 0.05, 0.05])];
    push_quad(&mut a_sep.geometry, "upper_lip", 0, -0.02, 0.02, 0.002, 0.02, 0.0);
    push_quad(&mut a_sep.geometry, "lower_lip", 0, -0.02, 0.02, -0.02, -0.002, 0.0);
    push_quad(&mut a_sep.geometry, "hidden_baffle", 0, -0.02, 0.02, -0.01, 0.01, -0.003);
    push_quad(&mut a_sep.geometry, "oral_cavity", 1, -0.018, 0.018, -0.012, 0.012, -0.008);

    let rep_sep = audit_seam_cone(&a_sep, &a_sep.geometry.positions, &sealed_exp(), &SeamConeOptions::default());
    assert!(!rep_sep.passed && rep_sep.rim_gap_mm >= 3.5, "separate baffle must fail: {}", rep_sep.to_json().to_pretty());

    // Baffle merged directly into upper_lip so 9-view cone sees 0 leak of oral_cavity.
    let mut a_merged = AssetIR::new("baffle_merged");
    a_merged.materials = vec![mat_rgb("skin", [0.8, 0.6, 0.5]), mat_rgb("cavity", [0.3, 0.05, 0.05])];
    let first = 0u32;
    a_merged.geometry.positions.extend_from_slice(&[
        // Front upper lip (z=0, y=[+2..+20mm])
        [-0.02, 0.002, 0.0], [0.02, 0.002, 0.0], [0.02, 0.02, 0.0], [-0.02, 0.02, 0.0],
        // Hidden rear baffle (z=-3mm, y=[-10..+10mm]) inside upper_lip!
        [-0.02, -0.01, -0.003], [0.02, -0.01, -0.003], [0.02, 0.01, -0.003], [-0.02, 0.01, -0.003],
    ]);
    a_merged.geometry.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 8]);
    a_merged.geometry.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
    a_merged.geometry.submeshes.push(SubmeshIR {
        name: "upper_lip".to_owned(),
        material_index: 0,
        first_index: first,
        index_count: 12,
        zone_bit: None,
    });
    push_quad(&mut a_merged.geometry, "lower_lip", 0, -0.02, 0.02, -0.02, -0.002, 0.0);
    push_quad(&mut a_merged.geometry, "oral_cavity", 1, -0.018, 0.018, -0.012, 0.012, -0.008);

    let rep_m = audit_seam_cone(&a_merged, &a_merged.geometry.positions, &sealed_exp(), &SeamConeOptions::default());
    assert_eq!(rep_m.worst_leak_px, 0, "baffle blocks rays in merged case");
    assert!(rep_m.rim_gap_mm >= 3.5, "3D front-rim gap must still measure ~4mm, got {}", rep_m.rim_gap_mm);
    assert!(rep_m.border_depth_step_mm >= 2.5, "border depth step must catch 3mm recessed baffle");
    assert!(!rep_m.passed, "merged hidden baffle must fail 3D rim check: {}", rep_m.to_json().to_pretty());
}

#[test]
fn cleanly_wrapped_non_crossing_seal_passes_all_9_views_with_zero_leak() {
    // Upper and lower lips meet cleanly along y=0, z=0 with zero crossing and zero gap.
    let mut a = AssetIR::new("clean_seal");
    a.materials = vec![mat_rgb("skin", [0.8, 0.6, 0.5]), mat_rgb("cavity", [0.3, 0.05, 0.05])];
    push_quad(&mut a.geometry, "upper_lip", 0, -0.02, 0.02, 0.0, 0.02, 0.0);
    push_quad(&mut a.geometry, "lower_lip", 0, -0.02, 0.02, -0.02, 0.0, 0.0);
    push_quad(&mut a.geometry, "oral_cavity", 1, -0.016, 0.016, -0.010, 0.010, -0.006);

    let (s1, rep) = render_seam_cone_sheet(&a, &a.geometry.positions, &sealed_exp(), &SeamConeOptions::default());
    let (s2, rep2) = render_seam_cone_sheet(&a, &a.geometry.positions, &sealed_exp(), &SeamConeOptions::default());
    assert_eq!(s1.rgba, s2.rgba, "seam cone sheet must be bit-identical");
    assert_eq!(rep, rep2);
    assert!(rep.passed, "clean seal must pass: {}", rep.to_json().to_pretty());
    assert_eq!(rep.worst_leak_px, 0);
    assert!(rep.rim_gap_mm < 0.05 && rep.rim_max_pen_mm < 0.01);
    assert!(rep.min_unoccluded_target_area_px >= 100);

    // Under-resolved resolution floor check: tiny tile must fail explicitly, never false-pass.
    let low_res = SeamConeOptions { tile_size: 48, ..SeamConeOptions::default() };
    let rep_low = audit_seam_cone(&a, &a.geometry.positions, &sealed_exp(), &low_res);
    assert!(rep_low.under_resolved && !rep_low.passed, "under-resolved must fail explicitly");
}

#[test]
fn contact_band_and_gap_band_positive_and_negative_controls() {
    // Car door shutline: 3.0mm gap between door and fender boxes (passes GapBand 2..5mm).
    let make_door_pair = |gap_m: f32| -> AssetIR {
        let mut a = AssetIR::new("door_shutline");
        a.materials = vec![mat_rgb("paint", [0.15, 0.25, 0.45])];
        let half = gap_m * 0.5;
        push_box(&mut a.geometry, "door_panel", 0, [-0.035, -0.025, -0.004], [-half, 0.025, 0.0]);
        push_box(&mut a.geometry, "fender_panel", 0, [half, -0.025, -0.004], [0.035, 0.025, 0.0]);
        a
    };
    let opts = SeamConeOptions {
        tile_size: 256,
        seam_normal: Some([0.0, 0.0, 1.0]),
        ..SeamConeOptions::default()
    };
    let gap_exp = SeamExpectation::GapBand {
        part_a: "door_panel".to_owned(),
        part_b: "fender_panel".to_owned(),
        min_gap_mm: 2.0,
        max_gap_mm: 5.0,
    };

    let door_3mm = make_door_pair(0.003);
    let r_3mm = audit_seam_cone(&door_3mm, &door_3mm.geometry.positions, &gap_exp, &opts);
    assert!(r_3mm.passed, "3mm shutline must pass 2..5mm GapBand: {}", r_3mm.to_json().to_pretty());
    assert!((r_3mm.rim_gap_mm - 3.0).abs() < 0.15);

    let door_05mm = make_door_pair(0.0005);
    let r_05mm = audit_seam_cone(&door_05mm, &door_05mm.geometry.positions, &gap_exp, &opts);
    assert!(!r_05mm.passed && r_05mm.rim_min_gap_mm < 1.0, "0.5mm shutline must fail 2..5mm GapBand");

    // ContactBand: tight 0.2mm contact passes; 2.5mm gap fails; 2.0mm crossing fails.
    let contact_exp = SeamExpectation::ContactBand {
        part_a: "door_panel".to_owned(),
        part_b: "fender_panel".to_owned(),
        max_gap_mm: 0.5,
        max_pen_mm: 0.5,
    };
    let tight = make_door_pair(0.0002);
    let r_tight = audit_seam_cone(&tight, &tight.geometry.positions, &contact_exp, &opts);
    assert!(r_tight.passed, "0.2mm contact must pass ContactBand: {}", r_tight.to_json().to_pretty());

    let gapped = make_door_pair(0.0025);
    let r_gap = audit_seam_cone(&gapped, &gapped.geometry.positions, &contact_exp, &opts);
    assert!(!r_gap.passed, "2.5mm gap must fail 0.5mm ContactBand");

    let mut crossing = AssetIR::new("crossing_contact");
    crossing.materials = vec![mat_rgb("paint", [0.2, 0.3, 0.4])];
    push_box(&mut crossing.geometry, "door_panel", 0, [-0.035, -0.025, -0.004], [0.002, 0.025, 0.0]);
    push_box(&mut crossing.geometry, "fender_panel", 0, [-0.002, -0.025, -0.002], [0.035, 0.025, 0.002]);
    let r_cross = audit_seam_cone(&crossing, &crossing.geometry.positions, &contact_exp, &opts);
    assert!(!r_cross.passed && r_cross.rim_max_pen_mm > 0.5, "crossing panels must fail ContactBand: {}", r_cross.to_json().to_pretty());
    assert!(r_cross.rim_min_gap_mm < -1.0, "crossing rims must report negative signed gap, got {}", r_cross.rim_min_gap_mm);
}

#[test]
fn oblique_border_depth_step_fails_even_when_center_view_is_flush() {
    // Upper lip at z=+3mm overlaps lower lip at z=0 by 2mm (y=[-2..+20mm] vs y=[-20..0mm]),
    // and an extended flush apron at z=0 hides the step straight-on on the left/right edges while
    // oblique pitch/yaw views still expose the 3mm cliff border_depth_step_mm across the 9-view cone.
    let mut a = AssetIR::new("oblique_step");
    a.materials = vec![mat_rgb("skin", [0.8, 0.6, 0.5]), mat_rgb("cavity", [0.3, 0.05, 0.05])];
    push_quad(&mut a.geometry, "upper_lip", 0, -0.02, 0.02, -0.002, 0.02, 0.003);
    push_quad(&mut a.geometry, "lower_lip", 0, -0.02, 0.02, -0.02, 0.0, 0.0);
    push_quad(&mut a.geometry, "oral_cavity", 1, -0.016, 0.016, -0.010, 0.010, -0.006);

    let rep = audit_seam_cone(&a, &a.geometry.positions, &sealed_exp(), &SeamConeOptions::default());
    assert_eq!(rep.worst_leak_px, 0, "overlapped lips block oral_cavity rays");
    assert!(rep.border_depth_step_mm >= 2.5, "all-9-views border_depth_step_mm must detect 3mm cliff: {}", rep.border_depth_step_mm);
    assert!(rep.rim_min_gap_mm < -1.0, "crossed rims must report negative signed gap: {}", rep.rim_min_gap_mm);
    assert!(!rep.passed, "oblique depth cliff + crossed rims must fail SealedOccluder: {}", rep.to_json().to_pretty());
}
