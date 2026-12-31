use super::*;
use specula_asset_ir::{GeometryIR, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SubmeshIR};

fn make_sphere_asset(stacks: usize, slices: usize, r: f32, split_uv_seam: bool) -> AssetIR {
    let mut g = GeometryIR::default();
    for i in 0..=stacks {
        let (sp, cp) = dmath::sin_cos((i as f32 / stacks as f32) * PI);
        for j in 0..=slices {
            let theta = if split_uv_seam && j == slices { 0.0 } else { (j as f32 / slices as f32) * 2.0 * PI };
            let (st, ct) = dmath::sin_cos(theta);
            let n = [sp * st, cp, sp * ct];
            g.positions.push([r * n[0], r * n[1], r * n[2]]);
            g.normals.push(n);
        }
    }
    let s = (slices + 1) as u32;
    for i in 0..stacks as u32 {
        for j in 0..slices as u32 {
            let a = i * s + j;
            if i > 0 { g.indices.extend_from_slice(&[a, a + s, a + 1]); }
            if (i as usize) + 1 < stacks { g.indices.extend_from_slice(&[a + 1, a + s, a + s + 1]); }
        }
    }
    g.submeshes.push(SubmeshIR { name: "skin:head".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
    let mut a = AssetIR::new("sphere");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a
}

fn make_beveled_hard_surface_box() -> AssetIR {
    // 6 faces with authored split normals (90 deg creases between faces), each face split into smooth coplanar tris.
    let mut g = GeometryIR::default();
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-0.1, -0.1, 0.1], [0.1, -0.1, 0.1], [0.1, 0.1, 0.1], [-0.1, 0.1, 0.1]]),
        ([0.0, 0.0, -1.0], [[0.1, -0.1, -0.1], [-0.1, -0.1, -0.1], [-0.1, 0.1, -0.1], [0.1, 0.1, -0.1]]),
        ([1.0, 0.0, 0.0], [[0.1, -0.1, 0.1], [0.1, -0.1, -0.1], [0.1, 0.1, -0.1], [0.1, 0.1, 0.1]]),
        ([-1.0, 0.0, 0.0], [[-0.1, -0.1, -0.1], [-0.1, -0.1, 0.1], [-0.1, 0.1, 0.1], [-0.1, 0.1, -0.1]]),
        ([0.0, 1.0, 0.0], [[-0.1, 0.1, 0.1], [0.1, 0.1, 0.1], [0.1, 0.1, -0.1], [-0.1, 0.1, -0.1]]),
        ([0.0, -1.0, 0.0], [[-0.1, -0.1, -0.1], [0.1, -0.1, -0.1], [0.1, -0.1, 0.1], [-0.1, -0.1, 0.1]]),
    ];
    for (n, quad) in faces {
        let base = g.positions.len() as u32;
        for p in quad { g.positions.push(p); g.normals.push(n); }
        g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    g.submeshes.push(SubmeshIR { name: "armor_plate".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
    let mut a = AssetIR::new("hard_box");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "steel".into(), ..Default::default() });
    a
}

fn append_hair_ribbon(g: &mut GeometryIR, x0: f32, y_base: f32, width_m: f32, len_m: f32, n_w: usize, arch_rad: f32) {
    let base = g.positions.len() as u32;
    let n_l = 6usize;
    for il in 0..=n_l {
        let z = (il as f32 / n_l as f32) * len_m;
        for iw in 0..=n_w {
            let u = (iw as f32 / n_w as f32) - 0.5;
            let (dx, dy) = if arch_rad.abs() > 1e-4 {
                let rad = width_m / arch_rad;
                let (s, c) = dmath::sin_cos(u * arch_rad);
                (rad * s, rad * (c - 1.0))
            } else {
                (u * width_m, 0.0)
            };
            g.positions.push([x0 + dx, y_base + dy, z]);
        }
    }
    let cols = (n_w + 1) as u32;
    for il in 0..n_l as u32 {
        for iw in 0..n_w as u32 {
            let v = base + il * cols + iw;
            g.indices.extend_from_slice(&[v, v + 1, v + cols + 1, v, v + cols + 1, v + cols]);
        }
    }
}

#[test]
fn organic_smooth_sphere_passes_and_face_ear_crease_is_not_exempt() {
    let smooth = make_sphere_asset(20, 32, 0.10, true);
    let rep = audit_dihedral_fairness(&smooth, &smooth.geometry.positions, None, &DihedralFairnessConfig::default());
    assert!(rep.passed, "smooth welded UV-seam sphere must pass: {:?}", rep.failures);
    assert_eq!(rep.non_manifold_edge_count, 0);
    assert!(rep.p95_dihedral_deg < 16.0, "p95={}", rep.p95_dihedral_deg);

    // Coarse 5-slice ear loop with sharp > 35 deg smooth-shaded dihedrals: must NOT be exempted!
    let mut ear = make_sphere_asset(5, 6, 0.04, false);
    let n_tris = ear.geometry.triangle_count() as u32;
    ear.provenance = Some(ProvenanceTableIR {
        entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("loop::face.ear".into()),
            triangle_ranges: vec![(0, n_tris)], vertex_ranges: vec![], triangle_count: n_tris as usize, vertex_count: 0,
        }],
    });
    let cfg = DihedralFairnessConfig { loop_filter: Some("face.ear".into()), ..Default::default() };
    let erep = audit_dihedral_fairness(&ear, &ear.geometry.positions, None, &cfg);
    assert!(!erep.passed, "coarse face.ear must FAIL with zero face.ear exemption");
    assert!(erep.p95_dihedral_deg > 26.0 && erep.sharp_edge_ratio > 0.25);
}

#[test]
fn per_submesh_welding_never_welds_distinct_parts_and_handles_nan_and_non_manifold() {
    // Two coincident quads in distinct submeshes (eyelid vs eyeball) at 90 deg: must NOT weld across parts.
    let mut g = GeometryIR::default();
    g.positions.extend_from_slice(&[
        [0.0, 0.0, 0.0], [0.02, 0.0, 0.0], [0.02, 0.02, 0.0], [0.0, 0.02, 0.0],
        [0.0, 0.0, 0.0], [0.02, 0.0, 0.0], [0.02, 0.0, 0.02], [0.0, 0.0, 0.02],
        [f32::NAN, 0.0, 0.0], [0.0, f32::INFINITY, 0.0],
    ]);
    g.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 0]);
    g.submeshes.push(SubmeshIR { name: "eyelid".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    g.submeshes.push(SubmeshIR { name: "eyeball".into(), material_index: 1, first_index: 6, index_count: 6, zone_bit: None });
    let mut a = AssetIR::new("two_parts");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a.materials.push(MaterialSlotIR { name: "eye".into(), ..Default::default() });
    let rep = audit_dihedral_fairness(&a, &a.geometry.positions, None, &DihedralFairnessConfig { submesh_filter: Some(vec!["eye".into()]), ..Default::default() });
    assert!(rep.passed && rep.max_dihedral_deg < 0.01, "distinct parts must never weld together: max={}", rep.max_dihedral_deg);
    assert_eq!(rep.non_finite_vertex_count, 2);

    // Non-manifold T-junction: 3 triangles sharing edge (0, 1) must be counted separately, never evaluated as dihedral.
    let mut nm = AssetIR::new("non_manifold");
    nm.geometry.positions = vec![[0.0, 0.0, 0.0], [0.05, 0.0, 0.0], [0.025, 0.05, 0.0], [0.025, -0.05, 0.0], [0.025, 0.0, 0.05]];
    nm.geometry.indices = vec![0, 1, 2, 1, 0, 3, 0, 1, 4];
    let nrep = audit_dihedral_fairness(&nm, &nm.geometry.positions, None, &DihedralFairnessConfig::default());
    assert_eq!(nrep.non_manifold_edge_count, 1);
    assert_eq!(nrep.manifold_edge_count, 0);
}

#[test]
fn hard_surface_splits_authored_creases_and_flags_interior_dents() {
    let mut box_a = make_beveled_hard_surface_box();
    let cfg = DihedralFairnessConfig { mode: FairnessMode::HardSurface, ..Default::default() };
    let clean = audit_dihedral_fairness(&box_a, &box_a.geometry.positions, None, &cfg);
    assert!(clean.passed, "clean split-normal hard-surface box must pass: {:?}", clean.failures);
    assert_eq!(clean.authored_crease_edge_count, 12);
    assert_eq!(clean.smooth_patch_count, 6);
    assert!(clean.max_dihedral_deg < 0.01);

    // Inject a 40 deg dent inside the +Z face while keeping its vertex normals smooth/shared.
    box_a.geometry.positions[2][2] += 0.14;
    let dented = audit_dihedral_fairness(&box_a, &box_a.geometry.positions, None, &cfg);
    assert!(!dented.passed, "interior dent inside hard-surface smooth patch must FAIL");
    assert!(dented.max_dihedral_deg > 30.0 && dented.sharp_edge_count >= 1);
}

#[test]
fn hair_card_plank_audit_excludes_pilus_mass_and_catches_wide_or_floating_cards() {
    let mut a = AssetIR::new("hair_test");
    // Host scalp plane at y = 0.0.
    a.geometry.positions.extend_from_slice(&[[-0.2, 0.0, -0.2], [0.2, 0.0, -0.2], [0.2, 0.0, 0.2], [-0.2, 0.0, 0.2]]);
    a.geometry.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    a.geometry.submeshes.push(SubmeshIR { name: "skin_scalp".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });

    // Wide 60 mm solid `__pilus_mass_` cap: MUST BE EXCLUDED by plank audit!
    let mass_start = a.geometry.indices.len() as u32;
    append_hair_ribbon(&mut a.geometry, 0.0, 0.002, 0.060, 0.080, 2, 0.0);
    a.geometry.submeshes.push(SubmeshIR { name: "hair_cap".into(), material_index: 1, first_index: mass_start, index_count: a.geometry.indices.len() as u32 - mass_start, zone_bit: None });

    // Two narrow curved 8 mm U-profile cards hugging scalp at 3 mm: must PASS!
    let cards_start = a.geometry.indices.len() as u32;
    append_hair_ribbon(&mut a.geometry, -0.04, 0.003, 0.008, 0.050, 4, 0.85);
    append_hair_ribbon(&mut a.geometry, 0.04, 0.003, 0.008, 0.050, 4, 0.85);
    a.geometry.submeshes.push(SubmeshIR { name: "crown".into(), material_index: 2, first_index: cards_start, index_count: a.geometry.indices.len() as u32 - cards_start, zone_bit: None });

    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a.materials.push(MaterialSlotIR { name: "hair+__pilus_mass_scalp_01".into(), ..Default::default() });
    a.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crown_01".into(), ..Default::default() });

    let rep = audit_hair_card_planks(&a, &a.geometry.positions, &HairCardPlankConfig::default());
    assert!(rep.passed, "narrow curved U-cards must pass while __pilus_mass_ is ignored: {:?}", rep.failures);
    assert_eq!(rep.card_count, 2);
    assert_eq!(rep.excluded_mass_submeshes, 1);
    assert!(rep.max_card_width_mm <= 9.0, "w={}", rep.max_card_width_mm);
    assert!(rep.mean_cross_section_curve_deg > 25.0, "curve={}", rep.mean_cross_section_curve_deg);
    assert!(rep.max_scalp_float_mm <= 4.0, "float={}", rep.max_scalp_float_mm);

    // Inject a wide 22 mm flat plank floating 11 mm above the solid `__pilus_mass_` cap (`y = 0.013`).
    let bad_start = a.geometry.indices.len() as u32;
    append_hair_ribbon(&mut a.geometry, 0.0, 0.013, 0.022, 0.060, 1, 0.0);
    a.geometry.submeshes[2].index_count = a.geometry.indices.len() as u32 - cards_start;
    let _ = bad_start;
    let bad = audit_hair_card_planks(&a, &a.geometry.positions, &HairCardPlankConfig::default());
    assert!(!bad.passed, "22 mm floating flat plank must FAIL");
    assert!(bad.max_card_width_mm > 20.0, "w={}", bad.max_card_width_mm);
    assert!(bad.max_scalp_float_mm > 10.0, "float={}", bad.max_scalp_float_mm);
}

#[test]
fn multi_angle_silhouette_passes_smooth_sphere_and_fails_sharp_box_deterministically() {
    let sphere = make_sphere_asset(20, 32, 0.08, false);
    let cfg = MultiAngleSilhouetteConfig::default();
    let s1 = audit_multi_angle_silhouette_3d(&sphere, &sphere.geometry.positions, [0.0; 3], 0.08, &cfg);
    let s2 = audit_multi_angle_silhouette_3d(&sphere, &sphere.geometry.positions, [0.0; 3], 0.08, &cfg);
    assert_eq!(s1, s2);
    assert_eq!(s1.views.len(), 4);
    assert!(s1.passed, "smooth sphere 4-angle silhouette must pass: {:?}", s1.failures);
    assert!(s1.max_corner_deg <= 24.0, "max={}", s1.max_corner_deg);

    let box_a = make_beveled_hard_surface_box();
    let brep = audit_multi_angle_silhouette_3d(&box_a, &box_a.geometry.positions, [0.0; 3], 0.14, &cfg);
    assert!(!brep.passed, "sharp 90 deg box silhouette must FAIL at chord_px=4.0");
    assert!(brep.max_corner_deg > 45.0 && brep.sharp_vertex_count > 0);
}

#[test]
fn uv_seam_crease_is_welded_and_longitudinally_arched_hair_ribbon_keeps_true_width() {
    // Two triangles in ONE submesh meeting at 40 deg across duplicated UV-seam vertices with agreeing smooth normals.
    let mut g = GeometryIR::default();
    let (s40, c40) = dmath::sin_cos(40.0f32.to_radians());
    let avg_n = math3::normalize([0.0, s40, 1.0 + c40]);
    g.positions.extend_from_slice(&[
        [0.0, 0.0, 0.0], [0.05, 0.0, 0.0], [0.025, -0.05, 0.0],
        [0.0, 0.0, 0.000002], [0.05, 0.0, 0.000002], [0.025, 0.05 * c40, -0.05 * s40],
    ]);
    g.normals = vec![avg_n; 6];
    g.indices = vec![0, 1, 2, 4, 3, 5];
    g.submeshes.push(SubmeshIR { name: "skin:torso".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    let mut a = AssetIR::new("uv_seam_crease");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    let rep = audit_dihedral_fairness(&a, &a.geometry.positions, None, &DihedralFairnessConfig::default());
    assert!(!rep.passed && rep.manifold_edge_count == 1 && rep.sharp_edge_count == 1, "welded UV-seam 40 deg crease must fail");
    assert!((rep.max_dihedral_deg - 40.0).abs() < 1.0);

    // Narrow 8 mm ribbon longitudinally arched 70 deg over a 90 mm cranium sphere (hugging at 3 mm).
    let mut skull = make_sphere_asset(18, 28, 0.090, false);
    let card_start = skull.geometry.indices.len() as u32;
    let base = skull.geometry.positions.len() as u32;
    let (r_card, n_l, n_w) = (0.093f32, 10usize, 4usize);
    for il in 0..=n_l {
        let phi = ((il as f32 / n_l as f32) - 0.5) * 70.0f32.to_radians();
        let (sp, cp) = dmath::sin_cos(phi);
        for iw in 0..=n_w {
            let x = ((iw as f32 / n_w as f32) - 0.5) * 0.008;
            skull.geometry.positions.push([x, r_card * cp, r_card * sp]);
            skull.geometry.normals.push([0.0, cp, sp]);
        }
    }
    let cols = (n_w + 1) as u32;
    for il in 0..n_l as u32 { for iw in 0..n_w as u32 { let v = base + il * cols + iw; skull.geometry.indices.extend_from_slice(&[v, v + 1, v + cols + 1, v, v + cols + 1, v + cols]); } }
    skull.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crown_99".into(), ..Default::default() });
    skull.geometry.submeshes.push(SubmeshIR { name: "crown".into(), material_index: 1, first_index: card_start, index_count: skull.geometry.indices.len() as u32 - card_start, zone_bit: None });
    let hrep = audit_hair_card_planks(&skull, &skull.geometry.positions, &HairCardPlankConfig::default());
    assert!(hrep.passed, "longitudinally arched 8 mm ribbon must keep true 8 mm width: {:?}", hrep.failures);
    assert!(hrep.max_card_width_mm <= 9.0, "arched width must not inflate: {}", hrep.max_card_width_mm);
    assert!(hrep.max_scalp_float_mm <= 5.0, "float={}", hrep.max_scalp_float_mm);
}

#[test]
fn large_host_triangles_in_overflow_and_nan_hair_card_config_are_handled_cleanly() {
    let mut a = AssetIR::new("overflow_scalp");
    // Huge 0.6 m x 0.6 m scalp triangle at y = 0 (> 64 grid cells -> overflow) + tiny distant skin tri at y = -12 mm.
    a.geometry.positions.extend_from_slice(&[
        [-0.3, 0.0, -0.3], [0.3, 0.0, -0.3], [0.3, 0.0, 0.3], [-0.3, 0.0, 0.3],
        [-0.002, -0.012, 0.01], [0.002, -0.012, 0.01], [0.0, -0.012, 0.014],
    ]);
    a.geometry.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3, 4, 5, 6]);
    a.geometry.submeshes.push(SubmeshIR { name: "skin_scalp".into(), material_index: 0, first_index: 0, index_count: 9, zone_bit: None });
    let c0 = a.geometry.indices.len() as u32;
    append_hair_ribbon(&mut a.geometry, 0.0, 0.002, 0.008, 0.040, 3, 0.75);
    a.geometry.submeshes.push(SubmeshIR { name: "crown".into(), material_index: 1, first_index: c0, index_count: a.geometry.indices.len() as u32 - c0, zone_bit: None });
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crown_02".into(), ..Default::default() });

    let ok = audit_hair_card_planks(&a, &a.geometry.positions, &HairCardPlankConfig::default());
    assert!(ok.passed && ok.max_scalp_float_mm <= 2.5, "large overflow scalp tri must not be ignored: float={}", ok.max_scalp_float_mm);

    let nan1 = audit_hair_card_planks(&a, &a.geometry.positions, &HairCardPlankConfig { max_card_width_mm_limit: f32::NAN, ..Default::default() });
    let nan2 = audit_hair_card_planks(&a, &a.geometry.positions, &HairCardPlankConfig { min_cross_section_curve_deg: Some(f32::NAN), ..Default::default() });
    assert!(!nan1.passed && nan1.failures.iter().any(|f| f == "non_finite_config"));
    assert!(!nan2.passed && nan2.failures.iter().any(|f| f == "non_finite_config"));
}

#[test]
fn hair_cards_measure_float_to_skin_or_pilus_mass_and_silhouette_excludes_alpha_hair_cards() {
    // 1. Sculpted 15 mm `__pilus_mass_` hair dome over `y = 0` scalp: card hugging dome at `y = 18 mm`
    //    (3 mm off dome) PASSES, while card floating at `y = 24 mm` (9 mm off dome) FAILS.
    let mut h = AssetIR::new("voluminous_crop");
    h.geometry.positions.extend_from_slice(&[[-0.2, 0.0, -0.2], [0.2, 0.0, -0.2], [0.2, 0.0, 0.2], [-0.2, 0.0, 0.2]]);
    h.geometry.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    h.geometry.submeshes.push(SubmeshIR { name: "skin_scalp".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    let m0 = h.geometry.indices.len() as u32;
    append_hair_ribbon(&mut h.geometry, 0.0, 0.015, 0.080, 0.090, 2, 0.0);
    h.geometry.submeshes.push(SubmeshIR { name: "hair_dome".into(), material_index: 1, first_index: m0, index_count: h.geometry.indices.len() as u32 - m0, zone_bit: None });
    let c0 = h.geometry.indices.len() as u32;
    append_hair_ribbon(&mut h.geometry, 0.0, 0.018, 0.008, 0.050, 4, 0.85);
    h.geometry.submeshes.push(SubmeshIR { name: "crown".into(), material_index: 2, first_index: c0, index_count: h.geometry.indices.len() as u32 - c0, zone_bit: None });
    h.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    h.materials.push(MaterialSlotIR { name: "hair+__pilus_mass_crop_01".into(), ..Default::default() });
    h.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crop_01".into(), ..Default::default() });
    let ok = audit_hair_card_planks(&h, &h.geometry.positions, &HairCardPlankConfig::default());
    assert!(ok.passed && ok.excluded_mass_submeshes == 1 && ok.max_scalp_float_mm <= 4.0, "hugged dome card must pass: {:?}", ok.failures);
    append_hair_ribbon(&mut h.geometry, 0.0, 0.024, 0.008, 0.050, 4, 0.85);
    h.geometry.submeshes[2].index_count = h.geometry.indices.len() as u32 - c0;
    let bad = audit_hair_card_planks(&h, &h.geometry.positions, &HairCardPlankConfig::default());
    assert!(!bad.passed && bad.max_scalp_float_mm > 8.0, "card floating 9 mm off dome must FAIL: float={}", bad.max_scalp_float_mm);

    // 2. `audit_multi_angle_silhouette_3d` excludes un-alpha-tested `__pilus_cards_` hulls so
    //    alpha-feathered hair cards beside an ear do not spoof sharp solid corners, while a real
    //    solid `skin` spike still FAILS!
    let mut ear = make_sphere_asset(20, 32, 0.08, false);
    let card_i0 = ear.geometry.indices.len() as u32;
    let b = ear.geometry.positions.len() as u32;
    ear.geometry.positions.extend_from_slice(&[[0.075, -0.02, -0.01], [0.115, 0.0, 0.0], [0.075, 0.02, 0.01]]);
    ear.geometry.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 3]);
    ear.geometry.indices.extend_from_slice(&[b, b + 1, b + 2]);
    ear.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_temple_01".into(), ..Default::default() });
    ear.geometry.submeshes.push(SubmeshIR { name: "temple_cards".into(), material_index: 1, first_index: card_i0, index_count: 3, zone_bit: None });
    let cfg = MultiAngleSilhouetteConfig::default();
    let s_card = audit_multi_angle_silhouette_3d(&ear, &ear.geometry.positions, [0.0; 3], 0.08, &cfg);
    assert!(s_card.passed, "un-alpha-tested __pilus_cards_ hull beside smooth ear must be excluded: {:?}", s_card.failures);
    ear.materials[1].name = "skin".into();
    let s_skin = audit_multi_angle_silhouette_3d(&ear, &ear.geometry.positions, [0.0; 3], 0.08, &cfg);
    assert!(!s_skin.passed, "solid skin spike beside smooth ear must still FAIL silhouette audit");
}

#[test]
fn multi_angle_silhouette_loop_filter_isolates_target_and_catches_faceted_target() {
    // 1. Smooth `face.ear` loop beside a jagged sharp occluder (`draw_id = 2`) and solid hair mass (`draw_id = 3`): PASSES.
    let mut a = make_sphere_asset(20, 32, 0.04, false);
    let ear_tris = a.geometry.triangle_count() as u32;
    let occ_box = make_beveled_hard_surface_box();
    let b_occ = a.geometry.positions.len() as u32;
    let occ_i0 = a.geometry.indices.len() as u32;
    for &p in &occ_box.geometry.positions { a.geometry.positions.push([p[0] * 0.35 - 0.062, p[1] * 0.35, p[2] * 0.35]); }
    a.geometry.normals.extend_from_slice(&occ_box.geometry.normals);
    for &idx in &occ_box.geometry.indices { a.geometry.indices.push(b_occ + idx); }
    a.geometry.submeshes[0].index_count = a.geometry.indices.len() as u32;
    let _ = occ_i0;
    let hair_i0 = a.geometry.indices.len() as u32;
    let b_h = a.geometry.positions.len() as u32;
    for &p in &occ_box.geometry.positions { a.geometry.positions.push([p[0] * 0.25 - 0.02, p[1] * 0.25 + 0.055, p[2] * 0.25]); }
    a.geometry.normals.extend_from_slice(&occ_box.geometry.normals);
    for &idx in &occ_box.geometry.indices { a.geometry.indices.push(b_h + idx); }
    a.materials.push(MaterialSlotIR { name: "hair+__pilus_mass_crop_01".into(), ..Default::default() });
    a.geometry.submeshes.push(SubmeshIR { name: "hair_cap".into(), material_index: 1, first_index: hair_i0, index_count: a.geometry.indices.len() as u32 - hair_i0, zone_bit: None });
    a.provenance = Some(ProvenanceTableIR {
        entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("loop::face.ear".into()),
            triangle_ranges: vec![(0, ear_tris)], vertex_ranges: vec![], triangle_count: ear_tris as usize, vertex_count: 0,
        }],
    });
    let cfg = MultiAngleSilhouetteConfig { loop_filter: Some("face.ear".into()), ..Default::default() };
    let ok = audit_multi_angle_silhouette_3d(&a, &a.geometry.positions, [0.0; 3], 0.04, &cfg);
    assert!(ok.passed, "smooth target loop beside jagged occluder & hair mass must pass: {:?}", ok.failures);
    assert!(ok.views.iter().any(|v| v.evaluated_vertices >= 20));

    // 2. Blocky faceted `face.ear` target loop: must FAIL loudly!
    let mut blocky = make_beveled_hard_surface_box();
    for p in &mut blocky.geometry.positions { for c in p { *c *= 0.4; } }
    let bt = blocky.geometry.triangle_count() as u32;
    blocky.provenance = Some(ProvenanceTableIR {
        entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("loop::face.ear".into()),
            triangle_ranges: vec![(0, bt)], vertex_ranges: vec![], triangle_count: bt as usize, vertex_count: 0,
        }],
    });
    let bad = audit_multi_angle_silhouette_3d(&blocky, &blocky.geometry.positions, [0.0; 3], 0.05, &cfg);
    assert!(!bad.passed && bad.max_corner_deg > 45.0 && bad.sharp_vertex_count > 0, "blocky target loop must fail: max={}", bad.max_corner_deg);

    // 3. Zero-triangle C^inf human ear-rim circles (R=12px / R=14px at 0.288 mm/px) PASS under
    //    4x smooth_2d without Manhattan staircase false failures, while a 12-gon (30 deg) FAILS!
    let eval_2d = |pred: &dyn Fn(f32, f32) -> bool| {
        let (sz, mut ids, mut dep) = (160u32, vec![0u32; 160 * 160], vec![0.0f32; 160 * 160]);
        for py in 0..sz { for px in 0..sz { if pred(px as f32 + 0.5 - 80.0, py as f32 + 0.5 - 80.0) { let i = (py * sz + px) as usize; ids[i] = 1; dep[i] = 0.5; } } }
        audit_silhouette_views(&[SilhouetteViewInput { label: "s", width: sz, height: sz, draw_ids: &ids, depth: &dep, target_draw_ids: &[1], roi: None }], &MultiAngleSilhouetteConfig::default())
    };
    assert!(eval_2d(&|x, y| x * x + y * y <= 14.0 * 14.0).passed, "C^inf R=14px ear-rim circle must pass");
    assert!(eval_2d(&|x, y| x * x + y * y <= 12.0 * 12.0).passed, "C^inf R=12px ear-rim circle must pass");
    let ngon12 = eval_2d(&|x, y| (0..12).all(|j| { let (s, c) = dmath::sin_cos((j as f32 + 0.37) * core::f32::consts::TAU / 12.0); x * c + y * s <= 52.0 }));
    assert!(!ngon12.passed && ngon12.max_corner_deg > 24.0, "faceted 12-gon (30 deg) must still fail: max={}", ngon12.max_corner_deg);

    // 4. 3D supersampled ear-scale ellipsoid (16x62x32 mm, shifted off-grid) passes all 4 views,
    //    while a 3D ear-scale 12-gon cylinder (30 deg facets) FAILS loudly (> 24 deg)!
    let mut smooth_3d = make_sphere_asset(36, 44, 1.0, false);
    for p in &mut smooth_3d.geometry.positions {
        *p = [0.00037 + p[0] * 0.009, 0.00052 + p[1] * 0.031, 0.00029 + p[2] * 0.016];
    }
    let rep_ok3 = audit_multi_angle_silhouette_3d_in_frame(&smooth_3d, &smooth_3d.geometry.positions, [0.0; 3], 0.034, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], &MultiAngleSilhouetteConfig::default());
    assert!(rep_ok3.passed, "smooth ear-scale 3D ellipsoid must pass all 4 views without 1-bit row-grazing failure: {:?}", rep_ok3.failures);
    let mut facet_3d = AssetIR::new("ear_12gon");
    for side in [-0.008f32, 0.008] {
        let c_idx = facet_3d.geometry.positions.len() as u32;
        facet_3d.geometry.positions.push([side, 0.0, 0.0]);
        for i in 0..12u32 {
            let (s, c) = dmath::sin_cos((i as f32 + 0.37) * core::f32::consts::TAU / 12.0);
            facet_3d.geometry.positions.push([side, 0.030 * s, 0.022 * c]);
        }
        for i in 0..12u32 {
            let (a, b) = (c_idx + 1 + i, c_idx + 1 + (i + 1) % 12);
            if side > 0.0 { facet_3d.geometry.indices.extend_from_slice(&[c_idx, a, b]); } else { facet_3d.geometry.indices.extend_from_slice(&[c_idx, b, a]); }
        }
    }
    for i in 0..12u32 {
        let (a0, b0, a1, b1) = (1 + i, 1 + (i + 1) % 12, 14 + i, 14 + (i + 1) % 12);
        facet_3d.geometry.indices.extend_from_slice(&[a0, b0, b1, a0, b1, a1]);
    }
    let rep_bad3 = audit_multi_angle_silhouette_3d_in_frame(&facet_3d, &facet_3d.geometry.positions, [0.0; 3], 0.034, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], &MultiAngleSilhouetteConfig::default());
    assert!(!rep_bad3.passed && rep_bad3.max_corner_deg > 24.0, "faceted 12-gon ear-scale 3D prism must still fail: max={}", rep_bad3.max_corner_deg);
}

#[test]
fn exempt_crease_loops_allow_intentional_creases_and_volumetric_hair_rejects_flat_strips() {
    // 1. Intentional crease exemption: sharp 40 deg dihedral on `body.sternal_valley` is exempt
    //    when configured, while remaining a failure with default empty exemptions.
    let mut g = GeometryIR::default();
    let (s40, c40) = dmath::sin_cos(40.0f32.to_radians());
    let avg_n = math3::normalize([0.0, s40, 1.0 + c40]);
    g.positions.extend_from_slice(&[
        [0.0, 0.0, 0.0], [0.05, 0.0, 0.0], [0.025, -0.05, 0.0], [0.025, 0.05 * c40, -0.05 * s40],
        [0.0, 0.0, 0.08], [0.05, 0.0, 0.08], [0.025, -0.05, 0.08], [0.025, 0.05, 0.08],
    ]);
    g.normals = vec![avg_n; 8];
    g.indices = vec![0, 1, 2, 1, 0, 3, 4, 5, 6, 5, 4, 7];
    g.submeshes.push(SubmeshIR { name: "skin:torso".into(), material_index: 0, first_index: 0, index_count: 12, zone_bit: None });
    let mut a = AssetIR::new("crease_exempt");
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    a.provenance = Some(ProvenanceTableIR {
        entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("loop::body.sternal_valley".into()),
            triangle_ranges: vec![(0, 2)], vertex_ranges: vec![], triangle_count: 2, vertex_count: 0,
        }],
    });
    assert!(!audit_dihedral_fairness(&a, &a.geometry.positions, None, &DihedralFairnessConfig::default()).passed);
    let ex_cfg = DihedralFairnessConfig { exempt_crease_loops: vec!["body.sternal_valley".into()], ..Default::default() };
    let ex_rep = audit_dihedral_fairness(&a, &a.geometry.positions, None, &ex_cfg);
    assert!(ex_rep.passed && ex_rep.authored_crease_edge_count >= 1, "exempt crease must pass: {:?}", ex_rep.failures);

    // 2. Sight-Next G7 volumetric hair gate: flat pasted ribbons FAIL; curved U-cards with anchored
    //    roots (<= 2.5 mm) + lofted tips (6..16 mm) + silhouette breakup PASS.
    let mut flat = AssetIR::new("flat_hair");
    flat.geometry.positions.extend_from_slice(&[[-0.2, 0.0, -0.2], [0.2, 0.0, -0.2], [0.2, 0.0, 0.2], [-0.2, 0.0, 0.2]]);
    flat.geometry.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    flat.geometry.submeshes.push(SubmeshIR { name: "skin_scalp".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    let c0 = flat.geometry.indices.len() as u32;
    append_hair_ribbon(&mut flat.geometry, 0.0, 0.002, 0.008, 0.050, 2, 0.0);
    flat.geometry.submeshes.push(SubmeshIR { name: "crown".into(), material_index: 1, first_index: c0, index_count: flat.geometry.indices.len() as u32 - c0, zone_bit: None });
    flat.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    flat.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crown".into(), ..Default::default() });
    let r_flat = audit_hair_card_planks(&flat, &flat.geometry.positions, &HairCardPlankConfig::sight_next_volumetric());
    assert!(!r_flat.passed && r_flat.mean_cross_section_curve_deg > 175.0 && r_flat.p90_tip_loft_mm < 6.0, "flat pasted strip must FAIL volumetric G7: {:?}", r_flat.failures);

    // Build curved U-cards anchored at y=1.2 mm at root (`z=0`) rising to y=11.0 mm at tip (`z=50 mm`).
    let mut vol = AssetIR::new("vol_hair");
    vol.geometry.positions.extend_from_slice(&[[-0.2, 0.0, -0.2], [0.2, 0.0, -0.2], [0.2, 0.0, 0.2], [-0.2, 0.0, 0.2]]);
    vol.geometry.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    vol.geometry.submeshes.push(SubmeshIR { name: "skin_scalp".into(), material_index: 0, first_index: 0, index_count: 6, zone_bit: None });
    let vc0 = vol.geometry.indices.len() as u32;
    for k in 0..8usize {
        let base = vol.geometry.positions.len() as u32;
        let x0 = -0.07 + 0.02 * k as f32;
        for il in 0..=6usize {
            let f = il as f32 / 6.0;
            let z = f * 0.050;
            let lift = 0.0012 + 0.0105 * f;
            for iw in 0..=4usize {
                let u = (iw as f32 / 4.0) - 0.5;
                let (s, c) = dmath::sin_cos(u * 1.45);
                let rad = 0.008 / 1.45;
                vol.geometry.positions.push([x0 + rad * s, lift + rad * (c - 1.0) + 0.0014, z]);
            }
        }
        for il in 0..6u32 { for iw in 0..4u32 { let v = base + il * 5 + iw; vol.geometry.indices.extend_from_slice(&[v, v + 1, v + 6, v, v + 6, v + 5]); } }
    }
    vol.geometry.submeshes.push(SubmeshIR { name: "crown".into(), material_index: 1, first_index: vc0, index_count: vol.geometry.indices.len() as u32 - vc0, zone_bit: None });
    vol.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
    vol.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crown".into(), ..Default::default() });
    let mut vcfg = HairCardPlankConfig::sight_next_volumetric();
    vcfg.min_silhouette_strand_breakup = None; // breakup tested separately on full crown dome in anatomy_gates_tests
    let r_vol = audit_hair_card_planks(&vol, &vol.geometry.positions, &vcfg);
    assert!(r_vol.passed, "anchored curved volumetric locks must PASS G7: {:?}", r_vol.failures);
    assert!(r_vol.max_root_anchor_float_mm <= 2.5 && r_vol.p90_tip_loft_mm >= 6.0 && r_vol.max_tip_loft_mm <= 16.0 && r_vol.mean_cross_section_curve_deg <= 160.0);
}
