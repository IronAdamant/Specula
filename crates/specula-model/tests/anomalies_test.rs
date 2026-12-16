//! Pure-CPU numeric anomaly detector tests (`specula_model::nervus::anomalies`).
//! Covers all 8 detectors, including the synthetic buried-eye (Part 11b buried-lion-eye) case,
//! hair_scalp_gap buried/floating, organic_sharp_crease, determinism, and MAX_ANOMALIES sorting.

use specula_corpus::{Body, Sex};
use specula_model::homo::caput::{self, HeadLandmarks};
use specula_model::homo::forma::{self, BodyStyleOverrides};
use specula_model::homo::{self, Homo};
use specula_model::nervus::anomalies::{
    self, detect_body_plan, detect_eyeball_occluded_sphere, detect_homo_body, detect_homo_head,
    hair_scalp_gap, Anomaly, AnomalyCamera, Severity, MAX_ANOMALIES,
};
use specula_model::nervus::inspect::{inspect_homo_body, inspect_homo_head};
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::{MeshData, Rig, Shape};

fn make_box_shape(lo: [f32; 3], hi: [f32; 3]) -> Shape {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let positions = vec![
        [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
        [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
    ];
    let tris = vec![
        [0, 2, 1], [0, 3, 2], // -Z
        [4, 5, 6], [4, 6, 7], // +Z
        [0, 1, 5], [0, 5, 4], // -Y
        [3, 7, 6], [3, 6, 2], // +Y
        [0, 4, 7], [0, 7, 3], // -X
        [1, 2, 6], [1, 6, 5], // +X
    ];
    let n_v = positions.len();
    let n_t = tris.len();
    Shape {
        positions,
        colors: vec![[1.0; 4]; n_v],
        tris,
        tags: vec![0; n_t],
        bevel_tint: None,
        owners: Vec::new(),
        zones: Vec::new(),
    }
}

#[test]
fn synthetic_buried_eye_catches_part11b_buried_lion_eye_failure_mode() {
    // Skin box enclosing [-0.15..0.15]^3: an eye buried inside at z = 0.05 looking +Z is 100% occluded.
    let skin = make_box_shape([-0.15, -0.15, -0.15], [0.15, 0.15, 0.15]);
    let buried = detect_eyeball_occluded_sphere(&skin, "l", "head_snout", [0.04, 0.02, 0.05], 0.015, [0.0, 0.0, 1.0])
        .expect("buried eyeball must trigger eyeball_occluded");
    assert_eq!(buried.code, "eyeball_occluded");
    assert_eq!(buried.severity, Severity::Error);
    assert_eq!(buried.metric, "eyeball_occluded_pct_l");
    assert!(buried.value > 95.0, "expected ~100% occlusion for buried eye, got {}", buried.value);

    // An eye seated proudly outside the front face at z = 0.155 looking +Z has 0% occlusion.
    let exposed = detect_eyeball_occluded_sphere(&skin, "l", "head_snout", [0.04, 0.02, 0.155], 0.015, [0.0, 0.0, 1.0]);
    assert!(exposed.is_none(), "exposed eyeball should not be flagged: {exposed:?}");
}

#[test]
fn hair_scalp_gap_detects_buried_and_floating_hair() {
    let host_shape = make_box_shape([-0.10, 1.50, -0.10], [0.10, 1.70, 0.10]);
    let host = MeshData {
        positions: host_shape.positions.clone(),
        indices: host_shape.tris.as_flattened().to_vec(),
        ..MeshData::default()
    };

    // Buried hair root 20 mm inside the host box.
    let buried_hair = MeshData {
        positions: vec![[0.0, 1.60, 0.0], [0.01, 1.60, 0.0], [0.0, 1.61, 0.0]],
        indices: vec![0, 1, 2],
        uvs: vec![[0.5, 0.0], [0.5, 0.05], [0.5, 0.1]],
        ..MeshData::default()
    };
    let res_buried = hair_scalp_gap(&buried_hair, &host, "hair");
    assert!(
        res_buried.iter().any(|a| a.code == "hair_scalp_gap" && a.severity == Severity::Error && a.value < -3.0),
        "expected buried hair_scalp_gap Error, got {res_buried:?}"
    );

    // Floating hair root 30 mm above the host box top (y = 1.73 vs 1.70).
    let float_hair = MeshData {
        positions: vec![[0.0, 1.73, 0.0], [0.01, 1.73, 0.0], [0.0, 1.73, 0.01]],
        indices: vec![0, 1, 2],
        uvs: vec![[0.5, 0.0], [0.5, 0.05], [0.5, 0.1]],
        ..MeshData::default()
    };
    let res_float = hair_scalp_gap(&float_hair, &host, "hair");
    assert!(
        res_float.iter().any(|a| a.code == "hair_scalp_gap" && a.severity == Severity::Warn && a.value > 12.0),
        "expected floating hair_scalp_gap Warn, got {res_float:?}"
    );
}

#[test]
fn organic_sharp_crease_flags_box_dihedrals() {
    // Subdivide a box grid enough to have >20 shared edges, all 90 deg on faces.
    // A cube has 12 tris -> 18 shared edges; merge two cubes side-by-side for >= 24 shared edges.
    let mut s = make_box_shape([0.0, 0.0, 0.0], [0.2, 0.2, 0.2]);
    let s2 = make_box_shape([0.3, 0.0, 0.0], [0.5, 0.2, 0.2]);
    s.merge(&s2);
    let joints = vec![[0, 0, 0, 0]; s.positions.len()];
    let weights = vec![[255, 0, 0, 0]; s.positions.len()];
    let rig = Rig {
        bones: vec![specula_model::Bone {
            name: "chest".into(),
            parent: None,
            head: [0.0, 0.1, 0.0],
            tail: [0.0, 0.2, 0.0],
        }],
    };
    let mut out = Vec::new();
    anomalies::check_organic_sharp_crease(&s, &joints, &weights, &rig, &[], false, &mut out);
    assert!(
        out.iter().any(|a| a.code == "organic_sharp_crease" && a.region == "torso" && a.value > 50.0),
        "expected sharp crease anomaly on 90-deg box mesh, got {out:?}"
    );
}

#[test]
fn homo_body_head_and_wolf_detectors_are_deterministic_and_well_formed() {
    let man = Homo::new(&Body::typical(Sex::Female), &homo::SHAPING);
    let style = BodyStyleOverrides::default().with_expressions(true);
    let built = forma::build_styled(&man, 1, &style).expect("build homo_body");
    let report = inspect_homo_body(&man, &built, None);
    let a1 = detect_homo_body(&built, &report);
    let a2 = detect_homo_body(&built, &report);
    assert_eq!(a1, a2, "detect_homo_body must be bit-identical across runs");
    assert!(a1.len() <= MAX_ANOMALIES);
    // Clean baseline P50 female should have zero eyeball_occluded or orbital_clearance or bone_outside_mesh errors.
    for a in &a1 {
        assert_ne!(a.code, "eyeball_occluded", "baseline female eye occluded: {a:?}");
        assert_ne!(a.code, "orbital_clearance", "baseline female orbital clearance failed: {a:?}");
        assert_ne!(a.code, "bone_outside_mesh", "baseline female bone outside mesh: {a:?}");
        let j = a.to_json();
        assert!(j.get("code").is_some() && j.get("camera").is_some() && j.get("bounds").is_some());
    }

    // Standalone head
    let lm = HeadLandmarks::of_default(&man).unwrap();
    let head = caput::build(&lm, 1);
    let hrep = inspect_homo_head(&man, &head, None);
    let ha = detect_homo_head(&head, &hrep);
    assert!(ha.len() <= MAX_ANOMALIES);
    assert!(!ha.iter().any(|a| a.code == "orbital_clearance"), "head orbital clearance: {ha:?}");

    // Creature body_plan (wolf)
    let wolf_txt = planum_data::builtin_plan("wolf").expect("builtin wolf");
    let wolf_data = BodyPlanData::from_json_str(wolf_txt).expect("parse wolf");
    let wolf_built = planum_data::build_body(&wolf_data, Some(0)).expect("build wolf");
    let wolf_insp = planum_data::plan_inspect_data(&wolf_data, &wolf_built, Some(35.0));
    let wa1 = detect_body_plan(&wolf_data, &wolf_built, &wolf_insp);
    let wa2 = detect_body_plan(&wolf_data, &wolf_built, &wolf_insp);
    assert_eq!(wa1, wa2, "detect_body_plan must be deterministic");
    assert!(wa1.len() <= MAX_ANOMALIES);
}

#[test]
fn finish_sorts_worst_first_and_caps_at_max_anomalies() {
    let mut list = Vec::new();
    for i in 0..24 {
        let sev = if i % 3 == 0 { Severity::Error } else { Severity::Warn };
        let val = 10.0 + i as f64;
        list.push(Anomaly {
            code: "test_code",
            severity: sev,
            region: "face".into(),
            metric: format!("m_{i:02}"),
            value: val,
            threshold: 5.0,
            unit: "mm",
            at: [0.0; 3],
            bounds: [[-0.05; 3], [0.05; 3]],
            camera: AnomalyCamera { eye: [0.0, 0.0, 0.5], target: [0.0; 3], fov_y_deg: 30.0 },
            driven_by: Vec::new(),
        });
    }
    let out = anomalies::finish(list);
    assert_eq!(out.len(), MAX_ANOMALIES);
    assert_eq!(out[0].severity, Severity::Error);
    for w in out.windows(2) {
        assert!(
            w[0].severity > w[1].severity
                || (w[0].severity == w[1].severity && w[0].magnitude() >= w[1].magnitude()),
            "anomalies must be sorted worst-first: {:?} before {:?}",
            w[0],
            w[1]
        );
    }
}
