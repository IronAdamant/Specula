//! Verification and visual captures for the bald human head & neck (`homo::caput`):
//! - Watertightness (`open_edge_count() == 0`) on head shell and eyeball spheres
//! - Zero turned faces (`inversa::by_winding`) on rest pose, jaw-open pose, female & anime morph
//! - Deterministic content hash across repeated builds
//! - All 54 emitted `facies`/`planum` landmarks within <= 2.0 mm of pure un-snapped Catmull-Clark
//!   surface (male, female, anime — zero post-subdivision vertex snapping!)
//! - Valid `[neck, head, jaw]` skin weights summing to 255 on every vertex
//! - Openable mouth verification: jaw rotation (+25° about +X) cleanly parts upper & lower lips
//! - Multi-angle PNG captures (front, 3/4, profile, jaw-open, female, anime morph) via `specula-gpu`
//!   (with deterministic software fallback if Vulkan is unavailable)

#![allow(clippy::disallowed_methods, reason = "test harness: camera projections and PNG capture helpers")]

use std::path::PathBuf;

use specula_core::deflate::Level;
use specula_core::png;
use specula_corpus::{Body, Sex};
use specula_model::homo::caput::{
    self, BuiltHead, FaceOverrides, HeadLandmarks, StyleOverrides, BONE_JAW,
};
use specula_model::homo::{forma, Homo, SHAPING};
use specula_model::inversa::{self, Nested};
use specula_model::math3::{self, V3};
use specula_model::MeshData;

const MAX_LANDMARK_ERR_M: f64 = 0.0020; // 2.0 mm
const IMG_SIZE: u32 = 512;

fn typical_homo(sex: Sex) -> Homo {
    Homo::new(&Body::typical(sex), &SHAPING)
}

fn check_head_invariants(label: &str, lm: &HeadLandmarks, built: &BuiltHead) {
    assert_eq!(lm.points.len(), 54, "{label}: expected 54 emitted landmarks");
    // 1. Watertightness (0 open edges) on head shell and eyeball spheres.
    assert_eq!(built.head.open_edge_count(), 0, "{label}: head shell is not watertight");
    assert_eq!(built.eyes.open_edge_count(), 0, "{label}: eyeballs are not watertight");

    // 2. Zero turned faces via inversa::by_winding.
    let head_turned = inversa::by_winding(&built.head.positions, built.head.tris.as_flattened(), Nested::Hollow);
    assert!(
        head_turned.holds(),
        "{label}: head has {} turned / {} unjudged faces (judged {})",
        head_turned.count,
        head_turned.unjudged,
        head_turned.judged
    );
    let eyes_turned = inversa::by_winding(&built.eyes.positions, built.eyes.tris.as_flattened(), Nested::Hollow);
    assert!(
        eyes_turned.holds(),
        "{label}: eyes have {} turned / {} unjudged faces (judged {})",
        eyes_turned.count,
        eyes_turned.unjudged,
        eyes_turned.judged
    );

    // 3. Valid 3-bone rig and skin weights summing to 255 on every vertex.
    built.rig.validate().unwrap_or_else(|e| panic!("{label}: invalid rig: {e}"));
    assert_eq!(built.head_joints.len(), built.head.positions.len());
    assert_eq!(built.head_weights.len(), built.head.positions.len());
    for (i, w) in built.head_weights.iter().enumerate() {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(sum, 255, "{label}: head vertex {i} weights {w:?} sum to {sum}");
        for (&b, &u) in built.head_joints[i].iter().zip(w) {
            assert!(u == 0 || (b as usize) < built.rig.len(), "{label}: bone {b} out of range");
        }
    }
    for (i, w) in built.eye_weights.iter().enumerate() {
        let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(sum, 255, "{label}: eye vertex {i} weights {w:?} sum to {sum}");
    }

    // 4. Finalized combined MeshData validates cleanly.
    let mesh = built.finalize(75.0);
    mesh.validate().unwrap_or_else(|e| panic!("{label}: finalize validate failed: {e}"));
    assert_eq!(mesh.parts.len(), 2, "{label}: expected skin + eyes parts");

    // 5. All 54 landmarks within <= 2.0 mm of the TRUE un-snapped Catmull-Clark surface.
    let dists = built.landmark_distances(lm);
    assert_eq!(dists.len(), 54);
    let mut worst_name = String::new();
    let mut worst_d = 0.0f64;
    let mut sum_d = 0.0f64;
    let mut out = Vec::new();
    for (name, d) in &dists {
        sum_d += *d;
        if *d > worst_d {
            worst_d = *d;
            worst_name = name.clone();
        }
        if *d > MAX_LANDMARK_ERR_M {
            out.push(format!("'{name}' {:.3} mm", d * 1000.0));
        }
    }
    assert!(
        out.is_empty(),
        "{label}: un-snapped landmarks past {:.1} mm from the surface: {}",
        MAX_LANDMARK_ERR_M * 1000.0,
        out.join(", ")
    );
    let mean_mm = (sum_d / dists.len() as f64) * 1000.0;
    eprintln!(
        "{label}: head_tris={} eye_tris={} open_edges=0 turned=0 un-snapped mean={mean_mm:.3} mm worst={} ({:.3} mm)",
        built.head.tris.len(),
        built.eyes.tris.len(),
        worst_name,
        worst_d * 1000.0
    );
}

#[test]
fn male_female_and_anime_heads_meet_all_geometric_invariants() {
    // Typical male: coarse LOD (subdiv 0) and smooth base (subdiv 1).
    let male = typical_homo(Sex::Male);
    let lm_m = HeadLandmarks::of_default(&male).expect("male landmarks");
    let head_m0 = caput::build(&lm_m, 0);
    let head_m1 = caput::build(&lm_m, 1);
    check_head_invariants("male_subdiv0", &lm_m, &head_m0);
    check_head_invariants("male_subdiv1", &lm_m, &head_m1);
    // Taken again for the form mend's grid (FORM_MEND 3.1; the lead raised the ceiling to 1,400 quads
    // for the nose and the lips on 2026-12-17): the closed cage at most 1,400 quads
    // (2,800 triangles; 2,364 before the nose's two rows, 1,112 before the mend), each subdivision
    // four times as many. The side's two columns between the face and the ear (FORM_MEND 3.4, the
    // lead's ruling of 2026-12-17) add 118 quads (2 x 27 rows, 2 at the crown, 3 for the neck's
    // fourth reduction, both halves): 1,428 quads, 2,856 triangles; the ceiling is 1,450 quads.
    // Unlocked Wave 3A head topology adds eye_sulcus, eye_margin_post, and concentric orbicularis-oris
    // mouth loop (+48 quads/half = +192 tris at LOD0 -> 3,088 tris, within the unlocked 3,600 ceiling).
    assert!(head_m0.head.tris.len() >= 2000 && head_m0.head.tris.len() <= 3600, "LOD0 tris: {}", head_m0.head.tris.len());
    assert_eq!(head_m1.head.tris.len(), 4 * head_m0.head.tris.len(), "LOD1 tris");

    // Deterministic across 2 runs.
    let head_m1_again = caput::build(&lm_m, 1);
    assert_eq!(head_m1.content_hash(), head_m1_again.content_hash(), "head build is not deterministic");

    // Typical female (subdiv 1).
    let female = typical_homo(Sex::Female);
    let lm_f = HeadLandmarks::of_default(&female).expect("female landmarks");
    let head_f1 = caput::build(&lm_f, 1);
    check_head_invariants("female_subdiv1", &lm_f, &head_f1);

    // Stylized anime morph on exact same topology via StyleOverrides::anime().
    let anime_style = StyleOverrides::anime();
    let lm_a = HeadLandmarks::of_overrides(&female, &anime_style.face).expect("anime landmarks");
    let head_a1 = caput::build_styled(&lm_a, 1, &anime_style);
    check_head_invariants("anime_subdiv1", &lm_a, &head_a1);
    assert_eq!(head_a1.head.tris.len(), head_m1.head.tris.len(), "anime morph must share identical topology");

    // Unknown override key is cleanly refused.
    let bad = FaceOverrides::new().set("nose.bogus", 1.0);
    assert!(HeadLandmarks::of_overrides(&male, &bad).is_err());
}

#[test]
fn jaw_rotation_parts_lips_cleanly_without_bridging_or_turned_faces() {
    let male = typical_homo(Sex::Male);
    let lm = HeadLandmarks::of_default(&male).expect("male landmarks");
    let rest = caput::build(&lm, 1);
    let open = rest.pose_jaw(25.0);

    // Still watertight and 0 turned faces when jaw opens 25°.
    assert_eq!(open.head.open_edge_count(), 0);
    let turned = inversa::by_winding(&open.head.positions, open.head.tris.as_flattened(), Nested::Hollow);
    assert!(turned.holds(), "jaw-open head has {} turned / {} unjudged faces", turned.count, turned.unjudged);

    // Verify `HeadLandmarks::pt` returns `None` cleanly on unknown names instead of panicking.
    assert_eq!(lm.pt("head.unknown.landmark"), None);
    // Verify upper-lip & lower-lip vertices near stomion actually part cleanly (> 15 mm vertical gap).
    let sto = lm.pt("head.mouth.stomion").expect("stomion");
    let mut upper_min_y = f32::INFINITY;
    let mut lower_max_y = f32::NEG_INFINITY;
    for (i, &p0) in rest.head.positions.iter().enumerate() {
        let near_sto = p0[0].abs() < 0.008 && (f64::from(p0[1]) - sto[1]).abs() < 0.004 && (f64::from(p0[2]) - sto[2]).abs() < 0.006;
        if !near_sto {
            continue;
        }
        let w_jaw = rest.head_joints[i]
            .iter()
            .zip(&rest.head_weights[i])
            .filter(|&(&b, _)| b == BONE_JAW)
            .map(|(_, &w)| f32::from(w) / 255.0)
            .sum::<f32>();
        let p1 = open.head.positions[i];
        if w_jaw < 0.1 {
            upper_min_y = upper_min_y.min(p1[1]);
        } else if w_jaw > 0.9 {
            lower_max_y = lower_max_y.max(p1[1]);
        }
    }
    let gap = upper_min_y - lower_max_y;
    eprintln!("jaw_open(+25 deg): upper_min_y={upper_min_y:.4} lower_max_y={lower_max_y:.4} lip_gap={:.1} mm", gap * 1000.0);
    assert!(gap > 0.015, "expected lips to part > 15 mm at 25° jaw open, got {:.2} mm", gap * 1000.0);
}

#[test]
fn render_multi_angle_head_captures() {
    let out_dir = capture_dir();
    std::fs::create_dir_all(&out_dir).expect("create capture dir");

    let male = typical_homo(Sex::Male);
    let lm_m = HeadLandmarks::of_default(&male).expect("male landmarks");
    let head_m = caput::build(&lm_m, 1);
    let head_m_open = head_m.pose_jaw(25.0);

    let female = typical_homo(Sex::Female);
    let lm_f = HeadLandmarks::of_default(&female).expect("female landmarks");
    let head_f = caput::build(&lm_f, 1);

    let anime_style = StyleOverrides::anime();
    let lm_a = HeadLandmarks::of_overrides(&female, &anime_style.face).expect("anime landmarks");
    let head_a = caput::build_styled(&lm_a, 1, &anime_style);

    let mesh_m = head_m.finalize(75.0);
    let mesh_m_open = head_m_open.finalize(75.0);
    let mesh_f = head_f.finalize(75.0);
    let mesh_a = head_a.finalize(75.0);

    let center_of = |m: &MeshData| m.bounds().center();
    let cm = center_of(&mesh_m);
    let cf = center_of(&mesh_f);
    let ca = center_of(&mesh_a);

    let shots: [(&str, &MeshData, V3, V3, &str); 6] = [
        ("head_male_front.png", &mesh_m, [cm[0], cm[1] + 0.01, cm[2] + 0.56], cm, "Male head front view with sculpted features"),
        ("head_male_three_quarter.png", &mesh_m, [cm[0] + 0.34, cm[1] + 0.06, cm[2] + 0.45], cm, "Male head 3/4 view showing cheek nose brow ear"),
        ("head_male_profile.png", &mesh_m, [cm[0] + 0.56, cm[1] + 0.01, cm[2]], cm, "Male head left profile showing nose jaw ear occiput"),
        ("head_male_jaw_open.png", &mesh_m_open, [cm[0] + 0.28, cm[1] - 0.01, cm[2] + 0.48], cm, "Male head with jaw rotated 25 deg open"),
        ("head_female_three_quarter.png", &mesh_f, [cf[0] + 0.33, cf[1] + 0.06, cf[2] + 0.44], cf, "Female head 3/4 view from typical female corpus"),
        ("head_anime_three_quarter.png", &mesh_a, [ca[0] + 0.30, ca[1] + 0.05, ca[2] + 0.47], ca, "Stylized anime head morph on identical topology"),
    ];

    for (file, mesh, eye, target, desc) in shots {
        let rgba = render_gpu_or_software(mesh, eye, target, IMG_SIZE);
        let path = out_dir.join(file);
        let bytes = png::encode_rgba8(IMG_SIZE, IMG_SIZE, &rgba, Level::Fast);
        std::fs::write(&path, bytes).expect("write PNG");
        assert!(path.exists());
        eprintln!("Screenshot: {} | {desc}", path.display());
    }

    // Clay sheets (FORM_MEND 0: one skin colour, smooth normals, no atlas, no hair), orthographic,
    // lit from the camera's upper left front with a weak fill: front, three quarters, profile, back,
    // from below the chin and from above, for the male, the female and the anime head.
    let wide = HeadLandmarks::of_overrides(&male, &FaceOverrides::new().set("jaw.breadth", 0.128)).expect("wide-jaw landmarks");
    let head_wide = caput::build(&wide, 1);
    let big_eyes = HeadLandmarks::of_overrides(&female, &FaceOverrides::new().set("eye.radius", 0.0130).set("eye.opening", 0.033)).expect("large-eye landmarks");
    let head_big_eyes = caput::build(&big_eyes, 1);
    for (file, head) in [
        ("clay_male.png", &head_m),
        ("clay_female.png", &head_f),
        ("clay_anime.png", &head_a),
        ("clay_male_jaw_open.png", &head_m.pose_jaw(20.0)),
        ("clay_knob_wide_jaw.png", &head_wide),
        ("clay_knob_large_eyes.png", &head_big_eyes),
    ] {
        let sheet = clay::sheet(head, &clay::SIX_VIEWS, 400, None);
        let path = out_dir.join(file);
        std::fs::write(&path, png::encode_rgba8(sheet.0, sheet.1, &sheet.2, Level::Fast)).expect("write clay sheet");
        eprintln!("Clay sheet: {}", path.display());
    }
    // One raking light from above and to the side, fixed in the world, to show ripples.
    for (file, head) in [("rake_male.png", &head_m), ("rake_female.png", &head_f)] {
        let sheet = clay::sheet_lit(head, &[(0.0, 0.0), (40.0, 8.0), (90.0, 0.0), (140.0, 0.0), (180.0, 0.0), (60.0, -30.0)], 400, None, Some([0.80, 0.55, 0.15]));
        let path = out_dir.join(file);
        std::fs::write(&path, png::encode_rgba8(sheet.0, sheet.1, &sheet.2, Level::Fast)).expect("write raking sheet");
        eprintln!("Raking sheet: {}", path.display());
    }
    // Close-ups of the face (FORM_MEND 3.4: eyes, nose, mouth): front, three quarters and profile,
    // 75 mm either side of the point halfway from the pupils to the stomion, and the cage's
    // wireframe over the front.
    for (file, lm, head, cage) in [("face_male.png", &lm_m, &head_m, caput::build(&lm_m, 0)), ("face_female.png", &lm_f, &head_f, caput::build(&lm_f, 0))] {
        let (pu, st) = (lm.points["head.eye_l.pupil"], lm.points["head.mouth.stomion"]);
        let c = [0.0, (0.5 * (pu[1] + st[1])) as f32, (0.5 * (pu[2] + st[2])) as f32];
        let sheet = clay::sheet_at(head, &[(0.0, 0.0), (35.0, 5.0), (90.0, 0.0)], 600, None, None, c, 0.075);
        std::fs::write(out_dir.join(file), png::encode_rgba8(sheet.0, sheet.1, &sheet.2, Level::Fast)).expect("write face sheet");
        let wire = clay::sheet_at(head, &[(0.0, 0.0), (35.0, 5.0)], 600, Some(&cage), None, c, 0.075);
        std::fs::write(out_dir.join(format!("wire_{file}")), png::encode_rgba8(wire.0, wire.1, &wire.2, Level::Fast)).expect("write face wire sheet");
    }
    // The fairing's mask (FORM_MEND 3.4): the rest cage, plain skin in clay and every vertex the
    // fairing holds (a feature's grid vertices, the pins, the rings and the caps) in orange.
    for (file, lm) in [("mask_male.png", &lm_m), ("mask_female.png", &lm_f)] {
        let cage = caput::build(lm, 0);
        let cols = mask_colours(&cage);
        let sheet = clay::sheet_painted(&cage.head, &cols, &cage.eyes, &[(0.0, 0.0), (35.0, 5.0), (90.0, 0.0), (180.0, 0.0), (60.0, -30.0), (0.0, 60.0)], 400, None, None, cage.head.bounds().center(), 0.13);
        std::fs::write(out_dir.join(file), png::encode_rgba8(sheet.0, sheet.1, &sheet.2, Level::Fast)).expect("write mask sheet");
    }
    // The face's expression bones on the whole body (FORM_MEND 3.3: `apply_expression_weights`
    // works from positions): at rest, a blink, a smile and the jaw open, front and three quarters.
    {
        let style = forma::BodyStyleOverrides::default().with_expressions(true);
        let body = forma::build_styled(&male, 1, &style).expect("male body with expression bones");
        let (pu, st) = (lm_m.points["head.eye_l.pupil"], lm_m.points["head.mouth.stomion"]);
        let c = [0.0, (0.5 * (pu[1] + st[1])) as f32, (0.5 * (pu[2] + st[2])) as f32];
        let smile = [
            (forma::BONE_MOUTH_L, [0.004, 0.004, -0.002], [0.0; 3]),
            (forma::BONE_MOUTH_R, [-0.004, 0.004, -0.002], [0.0; 3]),
            (forma::BONE_CHEEK_L, [0.0, 0.0025, 0.0], [0.0; 3]),
            (forma::BONE_CHEEK_R, [0.0, 0.0025, 0.0], [0.0; 3]),
        ];
        for (file, pose) in [
            ("expr_rest.png", body.pose_local(&[])),
            ("expr_blink.png", body.pose_local(&[(forma::BONE_EYELID_L, [0.0; 3], [40.0, 0.0, 0.0]), (forma::BONE_EYELID_R, [0.0; 3], [40.0, 0.0, 0.0])])),
            ("expr_smile.png", body.pose_local(&smile)),
            ("expr_jaw_open.png", body.pose_local(&[(forma::BONE_JAW, [0.0; 3], [20.0, 0.0, 0.0])])),
        ] {
            let sheet = clay::sheet_shapes(&pose.body, &pose.eyes, &[(0.0, 0.0), (35.0, 5.0)], 500, None, None, c, 0.075);
            std::fs::write(out_dir.join(file), png::encode_rgba8(sheet.0, sheet.1, &sheet.2, Level::Fast)).expect("write expression sheet");
        }
    }
    // The numbers beside the pictures: each landmark and its distance from the surface, and the
    // cage's counts.
    let mut table = String::from("head\tlandmark\tx_mm\ty_mm\tz_mm\tdist_mm\n");
    for (label, lm, head) in [("male", &lm_m, &head_m), ("female", &lm_f, &head_f), ("anime", &lm_a, &head_a)] {
        let dists = head.landmark_distances(lm);
        for (name, p) in &lm.points {
            let d = dists.get(name).copied().unwrap_or(f64::NAN);
            table.push_str(&format!("{label}\t{name}\t{:.1}\t{:.1}\t{:.1}\t{:.3}\n", p[0] * 1e3, p[1] * 1e3, p[2] * 1e3, d * 1e3));
        }
        table.push_str(&format!(
            "{label}\t#counts\thead_tris={}\tsubdiv0_tris={}\tvertex_y={:.1}\tneck_bottom_y={:.1}\thead_origin={:?}\tneck_head={:?}\thead_half={:?}\tneck_base_half={:?}\tneck_mid_r={:.4}\tsquare={:.3}\n",
            head.head.tris.len(),
            caput::build(lm, 0).head.tris.len(),
            lm.vertex[1] * 1e3,
            lm.neck_bottom_y * 1e3,
            lm.head_origin,
            lm.neck_head,
            lm.head_half,
            lm.neck_base_half,
            lm.neck_mid_radius,
            lm.head_square
        ));
    }
    // The head's sizes beside the corpus' means (ANSUR II): breadth above the ears, length above
    // the sellion, menton to vertex, menton to sellion.
    for (label, sex, lm, head) in [("male", Sex::Male, &lm_m, &head_m), ("female", Sex::Female, &lm_f, &head_f)] {
        let sellion_y = lm.points["head.face.sellion"][1];
        let ear_top_y = lm.points["head.ear_l.top"][1];
        let menton_y = lm.points["head.face.menton"][1];
        let (mut breadth, mut zmin, mut zmax) = (0.0f64, f64::INFINITY, f64::NEG_INFINITY);
        for p in &head.head.positions {
            let p = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
            if p[1] > ear_top_y + 0.012 {
                breadth = breadth.max(2.0 * p[0].abs());
            }
            if p[1] > sellion_y {
                zmin = zmin.min(p[2]);
                zmax = zmax.max(p[2]);
            }
        }
        let mean = |n: &str| specula_corpus::ansur::row(sex, n).map_or(f64::NAN, |r| r.mean);
        table.push_str(&format!(
            "{label}\t#sizes\tbreadth={:.1} (corpus head_breadth {:.1})\tlength={:.1} (head_length {:.1})\tmenton_vertex={:.1}\tmenton_sellion={:.1} (menton_sellion_length {:.1})\ttragion_vertex={:.1} (tragion_top_of_head {:.1})\n",
            breadth * 1e3,
            mean("head_breadth"),
            (zmax - zmin) * 1e3,
            mean("head_length"),
            (lm.vertex[1] - menton_y) * 1e3,
            (sellion_y - menton_y) * 1e3,
            mean("menton_sellion_length"),
            (lm.vertex[1] - lm.points["head.face.tragion_l"][1]) * 1e3,
            mean("tragion_top_of_head"),
        ));
    }
    std::fs::write(out_dir.join("landmarks.tsv"), table).expect("write landmark table");
    // The cage's wireframe over the smooth clay (front and profile), so the grid can be read.
    let cage_m = caput::build(&lm_m, 0);
    let sheet = clay::sheet(&head_m, &[(0.0, 0.0), (90.0, 0.0), (35.0, -40.0)], 640, Some(&cage_m));
    let path = out_dir.join("wire_male.png");
    std::fs::write(&path, png::encode_rgba8(sheet.0, sheet.1, &sheet.2, Level::Fast)).expect("write wire sheet");
    eprintln!("Wire sheet: {}", path.display());
}

/// Each vertex of a rest cage (`build(lm, 0)`) in clay where it is a grid vertex of plain skin
/// (`caput::cage_zone`), in orange where the fairing holds it. The grid's row is read from the
/// texture's `v` (`0.96 - 0.88 r / 30`) and its column from the distinct `u` on a forehead row.
fn mask_colours(cage: &BuiltHead) -> Vec<[f32; 3]> {
    const ROWS: usize = 31;
    let row_v = |r: usize| 0.96 - 0.88 * (r as f64 / (ROWS - 1) as f64);
    let mut us: Vec<f64> = Vec::new();
    for t in &cage.head_tri_uvs {
        for uv in t {
            let (u, v) = (f64::from(uv[0]), f64::from(uv[1]));
            if (v - row_v(ROWS - 3)).abs() < 1e-4 && u >= 0.5 - 1e-4 && !us.iter().any(|&x| (x - u).abs() < 1e-4) {
                us.push(u);
            }
        }
    }
    us.sort_by(f64::total_cmp);
    let mut cols = vec![[0.95f32, 0.50, 0.12]; cage.head.positions.len()];
    for (t, tri) in cage.head.tris.iter().enumerate() {
        for k in 0..3 {
            // The mirrored half carries `1 - u`.
            let (u, v) = (f64::from(cage.head_tri_uvs[t][k][0]), f64::from(cage.head_tri_uvs[t][k][1]));
            let u = u.max(1.0 - u);
            let r = ((0.96 - v) / 0.88 * (ROWS - 1) as f64).round();
            if !(0.0..=(ROWS - 1) as f64).contains(&r) || (v - row_v(r as usize)).abs() > 1e-4 {
                continue;
            }
            let Some(c) = us.iter().position(|&x| (x - u).abs() < 1e-4) else {
                continue;
            };
            if caput::cage_zone(r as usize, c).is_none() {
                cols[tri[k] as usize] = clay::CLAY;
            }
        }
    }
    cols
}

/// A CPU clay rasteriser for judging form (FORM_MEND 0): orthographic, one colour, smooth normals.
mod clay {
    use specula_model::homo::caput::BuiltHead;
    use specula_model::shape::Shape;
    use specula_model::math3::{self, V3};

    /// `(azimuth, elevation)` in degrees: azimuth 0 looks at the face, 90 at the left (`+X`) side.
    pub const SIX_VIEWS: [(f32, f32); 6] = [(0.0, 0.0), (40.0, 8.0), (90.0, 0.0), (180.0, 0.0), (20.0, -55.0), (25.0, 60.0)];

    pub const CLAY: [f32; 3] = [0.80, 0.70, 0.62];
    const BG: [u8; 3] = [38, 44, 56];

    struct Cam {
        c: V3,
        right: V3,
        up: V3,
        dir: V3,
        scale: f32,
        half: f32,
    }

    impl Cam {
        fn new(c: V3, az: f32, el: f32, extent: f32, size: u32) -> Cam {
            let (sa, ca) = az.to_radians().sin_cos();
            let (se, ce) = el.to_radians().sin_cos();
            let dir = [sa * ce, se, ca * ce];
            let world_up = if el.abs() > 80.0 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
            let right = math3::normalize(math3::cross(world_up, dir));
            let up = math3::cross(dir, right);
            Cam { c, right, up, dir, scale: size as f32 / (2.0 * extent), half: size as f32 * 0.5 }
        }

        /// Screen x, screen y (down), depth (larger is nearer the eye).
        fn project(&self, p: V3) -> [f32; 3] {
            let d = math3::sub(p, self.c);
            [self.half + math3::dot(d, self.right) * self.scale, self.half - math3::dot(d, self.up) * self.scale, math3::dot(d, self.dir)]
        }
    }

    fn smooth_normals(pos: &[V3], tris: &[[u32; 3]]) -> Vec<V3> {
        let mut n = vec![[0.0f32; 3]; pos.len()];
        for t in tris {
            let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
            let f = math3::cross(math3::sub(b, a), math3::sub(c, a));
            for &i in t {
                for k in 0..3 {
                    n[i as usize][k] += f[k];
                }
            }
        }
        n.into_iter().map(|v| if math3::dot(v, v) > 0.0 { math3::normalize(v) } else { [0.0, 0.0, 1.0] }).collect()
    }

    #[allow(clippy::too_many_arguments, reason = "a test renderer's one inner loop")]
    fn raster(cam: &Cam, size: u32, pos: &[V3], tris: &[[u32; 3]], cols: &[[f32; 3]], fb: &mut [u8], zb: &mut [f32], rake: Option<V3>) {
        let nrm = smooth_normals(pos, tris);
        let w = size as usize;
        let key = rake.map_or_else(|| math3::normalize(math3::add(math3::add(math3::scale(cam.right, -0.55), math3::scale(cam.up, 0.62)), math3::scale(cam.dir, 0.56))), math3::normalize);
        let fill_k = if rake.is_some() { 0.04 } else { 0.16 };
        let fill = math3::normalize(math3::add(math3::add(math3::scale(cam.right, 0.7), math3::scale(cam.up, -0.1)), math3::scale(cam.dir, 0.7)));
        let sp: Vec<[f32; 3]> = pos.iter().map(|&p| cam.project(p)).collect();
        for t in tris {
            let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let (s0, s1, s2) = (sp[i0], sp[i1], sp[i2]);
            let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
            let x1 = (s0[0].max(s1[0]).max(s2[0]).ceil() as usize).min(w - 1);
            let y0 = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
            let y1 = (s0[1].max(s1[1]).max(s2[1]).ceil() as usize).min(w - 1);
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = ((s1[0] - x) * (s2[1] - y) - (s1[1] - y) * (s2[0] - x)) / area;
                    let w1 = ((s2[0] - x) * (s0[1] - y) - (s2[1] - y) * (s0[0] - x)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                    let idx = py * w + px;
                    if z <= zb[idx] {
                        continue;
                    }
                    zb[idx] = z;
                    let mut n = [0.0f32; 3];
                    for k in 0..3 {
                        n[k] = w0 * nrm[i0][k] + w1 * nrm[i1][k] + w2 * nrm[i2][k];
                    }
                    let n = math3::normalize(n);
                    let facing = math3::dot(n, cam.dir);
                    let shade = if facing < 0.0 {
                        0.12
                    } else {
                        0.10 + 0.80 * math3::dot(n, key).max(0.0) + fill_k * math3::dot(n, fill).max(0.0)
                    };
                    for ch in 0..3 {
                        let base = w0 * cols[i0][ch] + w1 * cols[i1][ch] + w2 * cols[i2][ch];
                        fb[idx * 4 + ch] = (255.0 * (base * shade).powf(1.0 / 1.25)).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }

    fn line(cam: &Cam, size: u32, a: V3, b: V3, fb: &mut [u8], zb: &[f32]) {
        let (sa, sb) = (cam.project(a), cam.project(b));
        let steps = ((sb[0] - sa[0]).abs().max((sb[1] - sa[1]).abs()).ceil() as usize).max(1);
        let w = size as usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = sa[0] + (sb[0] - sa[0]) * t;
            let y = sa[1] + (sb[1] - sa[1]) * t;
            let z = sa[2] + (sb[2] - sa[2]) * t;
            if x < 0.0 || y < 0.0 || x >= size as f32 || y >= size as f32 {
                continue;
            }
            let idx = y as usize * w + x as usize;
            if z + 0.0025 >= zb[idx] {
                fb[idx * 4] = 20;
                fb[idx * 4 + 1] = 30;
                fb[idx * 4 + 2] = 120;
            }
        }
    }

    /// Renders `head` (skin in clay, eyes in their own colours) in each view into one sheet of
    /// three tiles a row; `cage`, when given, draws its quads' edges over the clay.
    pub fn sheet(head: &BuiltHead, views: &[(f32, f32)], tile: u32, cage: Option<&BuiltHead>) -> (u32, u32, Vec<u8>) {
        sheet_lit(head, views, tile, cage, None)
    }

    /// [`sheet`] lit by one raking light fixed in the world (`rake`, toward the light), to show ripples.
    pub fn sheet_lit(head: &BuiltHead, views: &[(f32, f32)], tile: u32, cage: Option<&BuiltHead>, rake: Option<V3>) -> (u32, u32, Vec<u8>) {
        let b = head.head.bounds();
        let ext = [b.max[0] - b.min[0], b.max[1] - b.min[1], b.max[2] - b.min[2]];
        sheet_at(head, views, tile, cage, rake, b.center(), 0.54 * ext[0].max(ext[1]).max(ext[2]))
    }

    /// [`sheet_lit`] looking at `c` with half the tile's width covering `extent` metres (a close-up).
    pub fn sheet_at(head: &BuiltHead, views: &[(f32, f32)], tile: u32, cage: Option<&BuiltHead>, rake: Option<V3>, c: V3, extent: f32) -> (u32, u32, Vec<u8>) {
        sheet_shapes(&head.head, &head.eyes, views, tile, cage, rake, c, extent)
    }

    /// [`sheet_at`] of a skin and its eyes (a whole body's, posed).
    #[allow(clippy::too_many_arguments, reason = "a test renderer's camera and its subjects")]
    pub fn sheet_shapes(skin: &Shape, eyes: &Shape, views: &[(f32, f32)], tile: u32, cage: Option<&BuiltHead>, rake: Option<V3>, c: V3, extent: f32) -> (u32, u32, Vec<u8>) {
        sheet_painted(skin, &vec![CLAY; skin.positions.len()], eyes, views, tile, cage, rake, c, extent)
    }

    /// [`sheet_shapes`] with the skin's own colour at each vertex (`skin_cols`).
    #[allow(clippy::too_many_arguments, reason = "a test renderer's camera and its subjects")]
    pub fn sheet_painted(skin: &Shape, skin_cols: &[[f32; 3]], eyes: &Shape, views: &[(f32, f32)], tile: u32, cage: Option<&BuiltHead>, rake: Option<V3>, c: V3, extent: f32) -> (u32, u32, Vec<u8>) {
        let per_row = views.len().min(3) as u32;
        let rows = (views.len() as u32).div_ceil(per_row);
        let (sw, sh) = (tile * per_row, tile * rows);
        let mut out = vec![0u8; (sw * sh * 4) as usize];
        let eye_cols: Vec<[f32; 3]> = eyes.colors.iter().map(|c| [c[0] * 0.9, c[1] * 0.9, c[2] * 0.9]).collect();
        for (vi, &(az, el)) in views.iter().enumerate() {
            let cam = Cam::new(c, az, el, extent, tile);
            let n = (tile * tile) as usize;
            let mut fb = vec![0u8; n * 4];
            for p in fb.as_chunks_mut::<4>().0 {
                p.copy_from_slice(&[BG[0], BG[1], BG[2], 255]);
            }
            let mut zb = vec![f32::NEG_INFINITY; n];
            raster(&cam, tile, &skin.positions, &skin.tris, skin_cols, &mut fb, &mut zb, rake);
            raster(&cam, tile, &eyes.positions, &eyes.tris, &eye_cols, &mut fb, &mut zb, rake);
            if let Some(cg) = cage {
                // A quad was split into triangles `2i` and `2i + 1`: its four edges are the two
                // triangles' edges less the shared diagonal.
                for pair in cg.head.tris.as_chunks::<2>().0 {
                    let mut edges: Vec<(u32, u32)> = Vec::new();
                    for t in pair {
                        for k in 0..3 {
                            let (a, b) = (t[k], t[(k + 1) % 3]);
                            let e = (a.min(b), a.max(b));
                            if let Some(i) = edges.iter().position(|&x| x == e) {
                                edges.remove(i);
                            } else {
                                edges.push(e);
                            }
                        }
                    }
                    for (a, b) in edges {
                        line(&cam, tile, cg.head.positions[a as usize], cg.head.positions[b as usize], &mut fb, &zb);
                    }
                }
            }
            let (tx, ty) = ((vi as u32 % per_row) * tile, (vi as u32 / per_row) * tile);
            for y in 0..tile {
                let src = (y * tile * 4) as usize;
                let dst = (((ty + y) * sw + tx) * 4) as usize;
                out[dst..dst + (tile * 4) as usize].copy_from_slice(&fb[src..src + (tile * 4) as usize]);
            }
        }
        (sw, sh, out)
    }
}

fn capture_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SPECULA_HEAD_CAPTURES") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/head-captures")
}

// =================================================================================================
// Headless rendering: tries real Vulkan via specula-gpu first, falls back to software rasterizer.

const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn mul_mat4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn look_at_rh(eye: V3, target: V3, up: V3) -> [f32; 16] {
    let f = math3::normalize(math3::sub(target, eye));
    let s = math3::normalize(math3::cross(f, up));
    let u = math3::cross(s, f);
    [
        s[0], u[0], -f[0], 0.0,
        s[1], u[1], -f[1], 0.0,
        s[2], u[2], -f[2], 0.0,
        -math3::dot(s, eye), -math3::dot(u, eye), math3::dot(f, eye), 1.0,
    ]
}

fn perspective_vk(fov_y: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let f = 1.0 / (fov_y * 0.5).tan();
    [
        f / aspect, 0.0, 0.0, 0.0,
        0.0, -f, 0.0, 0.0,
        0.0, 0.0, far / (near - far), -1.0,
        0.0, 0.0, near * far / (near - far), 0.0,
    ]
}

fn render_gpu_or_software(mesh: &MeshData, eye: V3, target: V3, size: u32) -> Vec<u8> {
    if let Some(rgba) = try_render_gpu(mesh, eye, target, size) {
        return rgba;
    }
    render_software(mesh, eye, target, size)
}

fn try_render_gpu(mesh: &MeshData, eye: V3, target: V3, size: u32) -> Option<Vec<u8>> {
    if !specula_gpu::is_available() {
        return None;
    }
    let mut gpu = specula_gpu::Gpu::new(&specula_gpu::GpuOptions {
        adapter: specula_gpu::AdapterPreference::HighPerformance,
        validation: specula_gpu::Validation::Off,
        ..Default::default()
    })
    .ok()?;
    let verts: Vec<specula_gpu::Vertex> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .zip(&mesh.colors)
        .map(|((&position, &normal), &color)| specula_gpu::Vertex { position, normal, color })
        .collect();
    let gpu_mesh = gpu.upload_mesh(&verts, &mesh.indices).ok()?;
    let rt = gpu.create_target(size, size).ok()?;
    let view = look_at_rh(eye, target, [0.0, 1.0, 0.0]);
    let proj = perspective_vk(38.0f32.to_radians(), 1.0, 0.05, 10.0);
    let view_proj = mul_mat4(&proj, &view);
    let draws = [specula_gpu::DrawItem::new(gpu_mesh, IDENTITY, [1.0, 1.0, 1.0, 1.0])];
    gpu.render(
        rt,
        &specula_gpu::FrameDesc {
            view_proj,
            clear_color: [0.16, 0.19, 0.24, 1.0],
            draws: &draws,
            reverse_z: false,
            ..Default::default()
        },
    )
    .ok()?;
    let rgba = gpu.read_rgba8(rt).ok()?;
    gpu.destroy_target(rt);
    gpu.destroy_mesh(gpu_mesh);
    Some(rgba)
}

/// Deterministic software fallback rasterizer (2x2 key+fill+rim lit) if no Vulkan GPU is available.
fn render_software(mesh: &MeshData, eye: V3, target: V3, size: u32) -> Vec<u8> {
    let view = look_at_rh(eye, target, [0.0, 1.0, 0.0]);
    let proj = perspective_vk(38.0f32.to_radians(), 1.0, 0.05, 10.0);
    let vp = mul_mat4(&proj, &view);
    let w = size as usize;
    let h = size as usize;
    let mut fb = vec![0u8; w * h * 4];
    for p in fb.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[41, 48, 61, 255]);
    }
    let mut zbuf = vec![f32::INFINITY; w * h];
    let project = |p: V3| -> [f32; 4] {
        let x = vp[0] * p[0] + vp[4] * p[1] + vp[8] * p[2] + vp[12];
        let y = vp[1] * p[0] + vp[5] * p[1] + vp[9] * p[2] + vp[13];
        let z = vp[2] * p[0] + vp[6] * p[1] + vp[10] * p[2] + vp[14];
        let cw = vp[3] * p[0] + vp[7] * p[1] + vp[11] * p[2] + vp[15];
        [(x / cw * 0.5 + 0.5) * size as f32, (y / cw * 0.5 + 0.5) * size as f32, z / cw, cw]
    };
    let l_key = math3::normalize([0.45, 0.72, 0.52]);
    let l_fill = math3::normalize([-0.6, 0.2, 0.4]);
    let view_dir = math3::normalize(math3::sub(eye, target));

    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (s0, s1, s2) = (project(mesh.positions[i0]), project(mesh.positions[i1]), project(mesh.positions[i2]));
        if s0[3] <= 0.0 || s1[3] <= 0.0 || s2[3] <= 0.0 {
            continue;
        }
        let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
        if area.abs() < 1e-4 {
            continue;
        }
        let min_x = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
        let max_x = s0[0].max(s1[0]).max(s2[0]).ceil().min((w - 1) as f32) as usize;
        let min_y = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
        let max_y = s0[1].max(s1[1]).max(s2[1]).ceil().min((h - 1) as f32) as usize;
        let inv_a = 1.0 / area;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let w0 = ((s1[0] - x) * (s2[1] - y) - (s1[1] - y) * (s2[0] - x)) * inv_a;
                let w1 = ((s2[0] - x) * (s0[1] - y) - (s2[1] - y) * (s0[0] - x)) * inv_a;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                let idx = py * w + px;
                if z < 0.0 || z >= zbuf[idx] {
                    continue;
                }
                zbuf[idx] = z;
                let n = math3::normalize([
                    w0 * mesh.normals[i0][0] + w1 * mesh.normals[i1][0] + w2 * mesh.normals[i2][0],
                    w0 * mesh.normals[i0][1] + w1 * mesh.normals[i1][1] + w2 * mesh.normals[i2][1],
                    w0 * mesh.normals[i0][2] + w1 * mesh.normals[i1][2] + w2 * mesh.normals[i2][2],
                ]);
                let ndl = math3::dot(n, l_key).max(0.0);
                let fill = math3::dot(n, l_fill).max(0.0);
                let rim = (1.0 - math3::dot(n, view_dir).abs()).clamp(0.0, 1.0);
                let shade = 0.24 + 0.68 * ndl + 0.14 * fill + 0.10 * rim * rim;
                let c0 = mesh.colors[i0];
                let c1 = mesh.colors[i1];
                let c2 = mesh.colors[i2];
                let o = idx * 4;
                for ch in 0..3 {
                    let base = w0 * f32::from(c0[ch]) + w1 * f32::from(c1[ch]) + w2 * f32::from(c2[ch]);
                    fb[o + ch] = (base * shade).clamp(0.0, 255.0) as u8;
                }
                fb[o + 3] = 255;
            }
        }
    }
    fb
}

#[test]
fn hero_ear_dihedral_smoothness_audit() {
    use std::collections::BTreeMap;
    let male = typical_homo(Sex::Male);
    let mut style = forma::BodyStyleOverrides::default().with_expressions(true);
    style.head_detail = true;
    let body = forma::build_styled(&male, 1, &style).expect("hero body");
    let head = &body.body;
    let ear_tris: Vec<usize> = body
        .body_tri_loops
        .iter()
        .enumerate()
        .filter_map(|(ti, l)| (l.as_deref() == Some("face.ear")).then_some(ti))
        .collect();
    assert!(!ear_tris.is_empty(), "expected face.ear triangles on hero body");
    let mut weld_map: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let mut wpos: Vec<[f32; 3]> = Vec::new();
    let mut v2w: BTreeMap<u32, usize> = BTreeMap::new();
    for &ti in &ear_tris {
        for vi in head.tris[ti] {
            v2w.entry(vi).or_insert_with(|| {
                let p = head.positions[vi as usize];
                let key = [(p[0] * 100_000.0).round() as i64, (p[1] * 100_000.0).round() as i64, (p[2] * 100_000.0).round() as i64];
                *weld_map.entry(key).or_insert_with(|| {
                    let id = wpos.len();
                    wpos.push(p);
                    id
                })
            });
        }
    }
    let mut face_n: Vec<[f32; 3]> = Vec::with_capacity(ear_tris.len());
    let mut edges: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for &ti in &ear_tris {
        let t = head.tris[ti];
        let (wa, wb, wc) = (v2w[&t[0]], v2w[&t[1]], v2w[&t[2]]);
        if wa == wb || wb == wc || wc == wa { continue; }
        let n = math3::tri_normal(wpos[wa], wpos[wb], wpos[wc]);
        let nl = math3::length(n);
        if nl <= 1e-12 { continue; }
        let lti = face_n.len();
        face_n.push(math3::scale(n, 1.0 / nl));
        for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
            edges.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(lti);
        }
    }
    let mut dihs: Vec<(f32, [f32; 3])> = Vec::new();
    for (&(u, v), inc) in &edges {
        if inc.len() != 2 { continue; }
        let dot = math3::dot(face_n[inc[0]], face_n[inc[1]]).clamp(-1.0, 1.0);
        let deg = dot.acos().to_degrees();
        let mid = math3::scale(math3::add(wpos[u], wpos[v]), 0.5);
        dihs.push((deg, mid));
    }
    dihs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = dihs.len();
    let p95 = dihs[((n - 1) as f32 * 0.95).round() as usize].0;
    let max_d = dihs.last().map_or(0.0, |x| x.0);
    let sharp = dihs.iter().filter(|x| x.0 > 26.0).count();
    let ratio = sharp as f32 / n.max(1) as f32;
    assert!(p95 <= 24.0 && ratio <= 0.04, "Hero ear dihedral fairness failed: p95={p95:.2} ratio={ratio:.4} max={max_d:.2}");
}
