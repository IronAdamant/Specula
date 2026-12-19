//! Integration verification tests for M6 Part 11b:
//! 1. Species-agnostic separated creature jaws + watertight closed oral pockets (`+35 deg` open,
//!    edge-stretch `<= 1.45x`, `0` open edges, `0` non-manifold edges, `0` turned faces under
//!    `Nested::Hollow`, clear non-zero oral aperture).
//! 2. `BodyPlanData` C11 musculature contours, deterministic UVs & analytic tangents, and
//!    `plan_inspect_data` visible nodes + proportion calipers + ray-parity bone-inside-mesh
//!    containment.
//! 3. Landmark-anchored parametric hair & fur (`pilus`) across all 19 presets (14 human + 5
//!    creature), Loussouarn I–VIII curl classes, morphs, Chiang melanin absorption, LOD0..3
//!    triangle ceilings (`<= 4,800 / 1,800 / 650 / 220` human; `<= 2,800 / 1,200 / 500 / 200`
//!    creature), `<= 24` secondary chain bones, strand-flow tangents, and `"op": "pilus"` recipes.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use specula_core::Json;
use specula_corpus::{Body, Sex};
use specula_model::homo::{self, caput::HeadLandmarks, Homo};
use specula_model::inversa::{self, Nested};
use specula_model::math3;
use specula_model::mesh::MeshData;
use specula_model::nervus::planum_data::{self, BodyPlanData, BuiltPlanBody};
use specula_model::pilus::{
    self, CurlClass, FurTuftParams, HairAnchorSet, HairMorph, HairParams, HairPart, HairStyle,
    WhorlDir, CREATURE_LOD_TRIS, HUMAN_LOD_TRIS, MAX_HAIR_CHAIN_BONES,
};
use specula_model::recipe::{
    build, schema as recipe_schema, BuildParams, SCHEMA_PILUS_EXAMPLE,
};
use specula_model::{ErrorCode, Style};

fn wolf_plan_text() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../exemplaria/plans/wolf.plan.json");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn test_style() -> Style {
    Style::parse(
        r##"{
          "style": "pilus_test",
          "palette": {
            "chestnut": "#5c331c",
            "golden": "#c9963a",
            "charcoal": "#222020"
          },
          "materials": {
            "painted": { "color": "#888078", "roughness": 0.7 },
            "fur": { "color": "#807a72", "roughness": 0.85 },
            "hair": { "color": "#422b1d", "roughness": 0.55 }
          }
        }"##,
    )
    .expect("test style")
}

/// Counts open & non-manifold edges on `mesh` by exact canonical position bits.
fn count_non_manifold_edges(mesh: &MeshData) -> usize {
    let mut ids: BTreeMap<[u32; 3], u32> = BTreeMap::new();
    let weld: Vec<u32> = mesh
        .positions
        .iter()
        .map(|p| {
            let c = [p[0] + 0.0, p[1] + 0.0, p[2] + 0.0];
            let k = [c[0].to_bits(), c[1].to_bits(), c[2].to_bits()];
            let next = ids.len() as u32;
            *ids.entry(k).or_insert(next)
        })
        .collect();
    let mut dir_edges: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for tri in mesh.indices.as_chunks::<3>().0 {
        for k in 0..3 {
            let a = weld[tri[k] as usize];
            let b = weld[tri[(k + 1) % 3] as usize];
            *dir_edges.entry((a, b)).or_insert(0) += 1;
        }
    }
    let mut bad = 0usize;
    for (&(a, b), &n) in &dir_edges {
        let rev = dir_edges.get(&(b, a)).copied().unwrap_or(0);
        if n != 1 || rev != 1 {
            bad += 1;
        }
    }
    bad
}

fn assert_creature_jaw_and_inspect(label: &str, data: &BodyPlanData, built: &BuiltPlanBody) {
    // 1. Rest topology & finalized UVs/tangents.
    assert_eq!(built.body.open_edge_count(), 0, "{label}: rest body open edges");
    let bw_rest = inversa::by_winding(&built.body.positions, built.body.tris.as_flattened(), Nested::Hollow);
    assert!(bw_rest.holds(), "{label}: rest turned={}, unjudged={}", bw_rest.count, bw_rest.unjudged);

    let mesh = built.finalize(75.0);
    mesh.validate().unwrap_or_else(|e| panic!("{label}: finalized rest mesh invalid: {e}"));
    assert_eq!(count_non_manifold_edges(&mesh), 0, "{label}: rest non-manifold edges");
    assert_eq!(mesh.uvs.len(), mesh.positions.len(), "{label}: missing UVs");
    assert!(mesh.has_tangents(), "{label}: missing analytic tangents");
    for (i, t) in mesh.tangents.iter().enumerate() {
        let len = math3::length([t[0], t[1], t[2]]);
        assert!((len - 1.0).abs() < 1e-3 && (t[3].abs() - 1.0).abs() < 1e-6, "{label} v{i}: bad tangent {t:?}");
    }

    // 2. Posed +35 deg jaw open: watertight, 0 non-manifold, 0 turned, stretch <= 1.45x, clear open aperture!
    let m = data.mouth.as_ref().expect("mouth");
    let posed35 = built.pose(&[(m.jaw_bone.as_str(), [35.0, 0.0, 0.0])]).expect("pose +35 deg");
    assert_eq!(posed35.body.open_edge_count(), 0, "{label} +35 deg: open edges");
    let bw_open = inversa::by_winding(&posed35.body.positions, posed35.body.tris.as_flattened(), Nested::Hollow);
    assert!(bw_open.holds(), "{label} +35 deg: turned={}, unjudged={}", bw_open.count, bw_open.unjudged);
    let open_mesh = posed35.finalize(75.0);
    open_mesh.validate().unwrap_or_else(|e| panic!("{label} +35 deg: invalid mesh: {e}"));
    assert_eq!(count_non_manifold_edges(&open_mesh), 0, "{label} +35 deg: non-manifold edges");

    // 3. `plan_inspect_data` visible nodes, calipers, jaw stretch & bone-inside-mesh containment!
    let rest_ins = planum_data::plan_inspect_data(data, built, None);
    let open_ins = planum_data::plan_inspect_data(data, built, Some(35.0));

    for req_node in [
        "trunk.withers",
        "trunk.croup",
        "trunk.chest_keel",
        "trunk.waist",
        "mouth.hinge",
        "mouth.upper_lip",
        "mouth.lower_lip",
        "mouth.oral_back",
        "anchor.mane_collar",
        "anchor.dorsal_ridge",
    ] {
        assert!(open_ins.node(req_node).is_some(), "{label}: missing inspect node '{req_node}'");
    }
    assert!(!open_ins.skeleton_links.is_empty(), "{label}: missing skeleton links");
    let ins_json = open_ins.to_json();
    assert!(ins_json.get("nodes").is_some() && ins_json.get("calipers").is_some() && ins_json.get("containment").is_some());

    let stretch = open_ins.calipers.jaw_max_edge_stretch.expect("jaw_max_edge_stretch");
    if stretch > 1.45 {
        let jbi = built.rig.find(&m.jaw_bone).unwrap() as u8;
        let mut worst = (0.0f64, 0usize, 0usize);
        for &[ia, ib, ic] in &built.body.tris {
            for (u, v) in [(ia as usize, ib as usize), (ib as usize, ic as usize), (ic as usize, ia as usize)] {
                let r0 = math3::length(math3::sub(built.body.positions[u], built.body.positions[v])) as f64;
                let r1 = math3::length(math3::sub(posed35.body.positions[u], posed35.body.positions[v])) as f64;
                if r0 > 1e-6 && r1 / r0 > worst.0 {
                    worst = (r1 / r0, u, v);
                }
            }
        }
        let (_, u, v) = worst;
        panic!(
            "{label} +35 deg jaw edge stretch {stretch:.4}x exceeds 1.45x (jbi={jbi}, u={u} pos={:?} j={:?} w={:?}, v={v} pos={:?} j={:?} w={:?})",
            built.body.positions[u], built.body_joints[u], built.body_weights[u],
            built.body.positions[v], built.body_joints[v], built.body_weights[v],
        );
    }
    let u_rest = rest_ins.node("mouth.upper_lip").unwrap().pos;
    let l_rest = rest_ins.node("mouth.lower_lip").unwrap().pos;
    let dx = u_rest[0] - l_rest[0];
    let dy = u_rest[1] - l_rest[1];
    let dz = u_rest[2] - l_rest[2];
    let rest_ap = (dx * dx + dy * dy + dz * dz).sqrt();
    let open_ap = open_ins.calipers.jaw_aperture_m.expect("jaw_aperture_m");
    assert!(
        open_ap > rest_ap + 0.015,
        "{label} +35 deg jaw aperture {open_ap:.4} m did not clearly open beyond rest {rest_ap:.4} m"
    );

    // 4. Ray-parity bone-inside-mesh containment: EVERY non-root bone inside mesh volume!
    assert_eq!(
        open_ins.containment.outside_bones,
        Vec::<String>::new(),
        "{label}: bones outside mesh: {:?}",
        open_ins.containment.outside_bones
    );
    assert_eq!(open_ins.containment.bones_inside, open_ins.containment.bones_checked);
    assert!(
        open_ins.calipers.ground_min_y_m >= -0.0005 && open_ins.calipers.ground_min_y_m <= 0.015,
        "{label}: unexpected ground_min_y_m = {:.5}",
        open_ins.calipers.ground_min_y_m
    );

    eprintln!(
        "[{label}] +35 deg stretch={stretch:.3}x, aperture={open_ap:.4} m (rest {rest_ap:.4} m), bones_inside={}/{}, min_y={:.5} m",
        open_ins.containment.bones_inside,
        open_ins.containment.bones_checked,
        open_ins.calipers.ground_min_y_m
    );
}

#[test]
fn wolf_and_contoured_variants_open_jaw_35_deg_watertight_with_bones_inside() {
    let wolf_text = wolf_plan_text();
    let wolf_data = BodyPlanData::from_json_str(&wolf_text).expect("parse wolf");
    let wolf_built = planum_data::build_body(&wolf_data, Some(1)).expect("build wolf");
    assert_creature_jaw_and_inspect("wolf_c11", &wolf_data, &wolf_built);

    // Felid contour variant (stronger haunch swell, blunt snout, split_col=5) + narrow-beak variant (split_col=4).
    let mut felid = wolf_data.clone();
    felid.name = "felid_variant".into();
    felid.scales.insert("snout_length".into(), 0.72);
    felid.trunk[1].haunch_swell = 0.28;
    felid.trunk[2].haunch_swell = 0.26;
    felid.trunk[4].flank_tuck = 0.26;
    felid.trunk[6].shoulder_flare = 0.16;
    let felid_built = planum_data::build_body(&felid, Some(1)).expect("build felid");
    assert_creature_jaw_and_inspect("felid_c11", &felid, &felid_built);

    let mut beak_like = wolf_data.clone();
    beak_like.name = "beak_split_col4".into();
    if let Some(m) = &mut beak_like.mouth {
        m.split_col = 4;
    }
    let beak_built = planum_data::build_body(&beak_like, Some(1)).expect("build beak_col4");
    assert_creature_jaw_and_inspect("beak_col4", &beak_like, &beak_built);
}

#[test]
fn all_19_pilus_presets_are_watertight_within_lod_budgets_and_landmark_anchored() {
    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &homo::SHAPING);
    let lm = HeadLandmarks::of_default(&man).expect("human landmarks");
    let human_anchors = HairAnchorSet::from_head_landmarks(&lm);

    let wolf_data = BodyPlanData::from_json_str(&wolf_plan_text()).expect("wolf");
    let wolf_built = planum_data::build_body(&wolf_data, Some(0)).expect("wolf built");
    let creature_anchors = HairAnchorSet::from_body_plan(&wolf_data, &wolf_built);

    for &style in HairStyle::ALL {
        let anchors = if style.is_creature() { &creature_anchors } else { &human_anchors };
        let params = HairParams::for_style(style);
        let built = pilus::build_hair(&params, anchors)
            .unwrap_or_else(|e| panic!("style '{}': build failed: {e}", style.as_str()));
        let built_b = pilus::build_hair(&params, anchors).expect("repeat build");

        // Bit-exact determinism.
        assert_eq!(built.content_hash(), built_b.content_hash(), "style '{}' not deterministic", style.as_str());
        assert!(
            built.chain_bones.len() <= MAX_HAIR_CHAIN_BONES,
            "style '{}': {} chain bones > {MAX_HAIR_CHAIN_BONES}",
            style.as_str(),
            built.chain_bones.len()
        );

        let budgets = if style.is_creature() { CREATURE_LOD_TRIS } else { HUMAN_LOD_TRIS };
        let mut prev_tris = usize::MAX;
        for (lod, &budget) in budgets.iter().enumerate() {
            let m = built.lod(lod);
            m.validate().unwrap_or_else(|e| panic!("style '{}' LOD{lod} invalid: {e}", style.as_str()));
            let tc = m.triangle_count();
            assert!(tc > 0 && tc <= budget, "style '{}' LOD{lod}: {tc} tris outside 1..={budget}", style.as_str());
            assert!(tc <= prev_tris, "style '{}' LOD{lod}: tris {tc} > previous LOD {prev_tris}", style.as_str());
            prev_tris = tc;

            assert_eq!(m.open_edge_count(), 0, "style '{}' LOD{lod}: open edges", style.as_str());
            assert_eq!(count_non_manifold_edges(m), 0, "style '{}' LOD{lod}: non-manifold edges", style.as_str());
            // Layered overlapping hair locks are separate solid shells (not hollow cavities): verify
            // 0 turned faces via `Nested::Unknown` AND positive signed volume of the whole mesh!
            let inv = inversa::by_winding(&m.positions, &m.indices, Nested::Unknown);
            assert_eq!(inv.count, 0, "style '{}' LOD{lod}: turned={}", style.as_str(), inv.count);
            assert!(m.signed_volume() > 0.0, "style '{}' LOD{lod}: non-positive signed volume {}", style.as_str(), m.signed_volume());

            // Unit root-to-tip strand-flow tangents & finite UVs on every vertex.
            assert_eq!(m.uvs.len(), m.positions.len(), "style '{}' LOD{lod}: missing UVs", style.as_str());
            assert!(m.has_tangents(), "style '{}' LOD{lod}: missing strand-flow tangents", style.as_str());
            for (vi, t) in m.tangents.iter().enumerate() {
                let len = math3::length([t[0], t[1], t[2]]);
                assert!((len - 1.0).abs() < 1e-3, "style '{}' LOD{lod} v{vi}: non-unit tangent {t:?}", style.as_str());
            }

            // Bounds sanity: anchored tightly near head/body with zero explosions or NaNs.
            let b = m.bounds();
            let sz = b.size();
            assert!(
                sz[0] > 0.005 && sz[0] < 1.8 && sz[1] > 0.003 && sz[1] < 1.8 && sz[2] > 0.003 && sz[2] < 1.8,
                "style '{}' LOD{lod}: suspicious bounds size {sz:?}",
                style.as_str()
            );
        }

        // Scalp cap clearance verification on human scalp styles: vertex crown sits +2..4 mm above skull vertex.
        if style.is_scalp() {
            let max_y = f64::from(built.lod(0).bounds().max[1]);
            assert!(
                max_y >= lm.vertex[1] + 0.0018,
                "style '{}': scalp clearance too low (max_y={max_y:.4} vs vertex={:.4})",
                style.as_str(),
                lm.vertex[1]
            );
        }

        eprintln!(
            "[pilus {:16}] LOD0..3 tris = [{:4}, {:4}, {:3}, {:3}], chain_bones={:2}",
            style.as_str(),
            built.lod(0).triangle_count(),
            built.lod(1).triangle_count(),
            built.lod(2).triangle_count(),
            built.lod(3).triangle_count(),
            built.chain_bones.len()
        );
    }
}

/// The default man's head anchors, which the curl classes' and the morphs' tests build on.
fn male_head_anchors() -> HairAnchorSet {
    let body = Body::typical(Sex::Male);
    let man = Homo::new(&body, &homo::SHAPING);
    let lm = HeadLandmarks::of_default(&man).expect("male landmarks");
    HairAnchorSet::from_head_landmarks(&lm)
}

#[test]
fn pilus_curl_classes_have_decreasing_diameters_and_distinct_watertight_geometry() {
    let anchors = male_head_anchors();

    // Loussouarn I–VIII curl classes produce distinct deterministic outputs & monotonic curve diameters.
    let mut hashes = BTreeSet::new();
    let mut prev_diam = f64::INFINITY;
    for &cc in CurlClass::ALL {
        let d = cc.curve_diameter_m();
        assert!(d < prev_diam, "curl class {cc:?} diameter {d} should decrease monotonically");
        prev_diam = d;
        let mut p = HairParams::for_style(HairStyle::LongLayered);
        p.curl_class = cc;
        p.part = HairPart::Left;
        p.whorl = WhorlDir::Ccw;
        let built = pilus::build_hair(&p, &anchors).expect("build curl");
        assert_eq!(built.lod(0).open_edge_count(), 0);
        hashes.insert(built.content_hash());
    }
    assert_eq!(hashes.len(), CurlClass::ALL.len(), "each curl class should produce unique geometry");
}

#[test]
fn pilus_morphs_are_watertight_and_distinct() {
    let anchors = male_head_anchors();

    // Morph variants (realistic / anime / stylised) all watertight & distinct.
    let mut morph_hashes = BTreeSet::new();
    let mut by_morph = Vec::new();
    for m in [HairMorph::Realistic, HairMorph::Anime, HairMorph::Stylised] {
        let mut p = HairParams::for_style(HairStyle::ShoulderLayered);
        p.morph = m;
        let built = pilus::build_hair(&p, &anchors).expect("build morph");
        assert_eq!(built.lod(0).open_edge_count(), 0);
        morph_hashes.insert(built.content_hash());
        by_morph.push(format!("{m:?} {}", &format!("{:016x}", built.content_hash())[..8]));
    }
    assert_eq!(morph_hashes.len(), 3, "distinct morphs {} of 3: {}", morph_hashes.len(), by_morph.join(", "));
}

#[test]
fn pilus_melanin_darkens_black_brown_blonde_silver_in_order() {
    // Melanin absorption gradient: black < brown < blonde < silver luminance.
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let l_black = lum(pilus::melanin_srgb(6.0, 0.1, None));
    let l_dark_brown = lum(pilus::melanin_srgb(1.9, 0.15, None));
    let l_brown = lum(pilus::melanin_srgb(1.5, 0.2, None));
    let l_blonde = lum(pilus::melanin_srgb(0.25, 0.15, None));
    let l_silver = lum(pilus::melanin_srgb(0.02, 0.01, None));
    assert!(l_black < l_dark_brown && l_dark_brown < l_brown && l_brown < l_blonde && l_blonde < l_silver);
    // Regression: eumelanin=1.9, pheomelanin=0.15 must render as dark brown/ebony (not honey-blonde).
    assert!(l_dark_brown < 0.22, "eumelanin=1.9, pheomelanin=0.15 should be dark brown, got lum={l_dark_brown:.3}");
    assert!(l_black < 0.08, "eumelanin=6.0 should be ebony/black, got lum={l_black:.3}");
}

#[test]
fn pilus_auburn_is_warm_red() {
    // Auburn (high pheomelanin) is visibly red-shifted (`r > g > b`).
    let auburn = pilus::melanin_srgb(0.6, 1.8, None);
    assert!(auburn[0] > auburn[1] && auburn[1] > auburn[2], "auburn should be warm red: {auburn:?}");
}

#[test]
fn pilus_fur_tuft_wrapper_builds_a_watertight_mane_within_the_creature_budget() {
    // `FurTuftParams` convenience wrapper.
    let wolf_data = BodyPlanData::from_json_str(&wolf_plan_text()).expect("wolf");
    let wolf_built = planum_data::build_body(&wolf_data, Some(0)).expect("wolf built");
    let ca = HairAnchorSet::from_body_plan(&wolf_data, &wolf_built);
    let tuft = FurTuftParams::for_style(HairStyle::LionMane);
    let built_tuft = pilus::build_fur_tuft(&tuft, &ca).expect("build_fur_tuft");
    assert_eq!(built_tuft.lod(0).open_edge_count(), 0);
    assert!(built_tuft.lod(0).triangle_count() <= CREATURE_LOD_TRIS[0]);
}

#[test]
fn pilus_recipe_op_builds_watertight_skinned_with_tangents_and_schema() {
    let s = test_style();

    // 1. Schema example & `schema(Some("pilus"))`.
    let sch = recipe_schema(Some("pilus")).expect("pilus schema");
    assert_eq!(sch.get("kind").and_then(Json::as_str), Some("shape"));
    assert!(sch.get("styles").and_then(Json::as_array).is_some_and(|a| a.len() == HairStyle::ALL.len()));
    let ex_model = build(SCHEMA_PILUS_EXAMPLE, &BuildParams::new(&s)).expect("SCHEMA_PILUS_EXAMPLE builds");
    assert_eq!(ex_model.open_edges, 0);
    assert!(ex_model.lods[0].has_tangents(), "pilus recipe must emit strand-flow tangents");

    // 2. Rigged human (`homo_body` + `pilus` scalp hair + `pilus` brows) with analytic skinning.
    let human_recipe = r##"{
      "recipe": 1,
      "name": "person_with_hair",
      "smooth_angle": 65,
      "lods": [0.5, 0.25],
      "rig": { "homo": { "sex": "female", "stature": 1.66, "weight": 60, "jaw": true, "expressions": true } },
      "parts": [
        { "name": "body", "material": "painted", "shape": { "op": "homo_body", "sex": "female", "stature": 1.66, "weight": 60, "expressions": true } },
        { "name": "hair", "material": "hair", "shape": { "op": "pilus", "style": "long_layered", "sex": "female", "stature": 1.66, "weight": 60, "curl": "II", "part": "left", "eumelanin": 1.4, "pheomelanin": 0.4 } },
        { "name": "brows", "material": "hair", "shape": { "op": "pilus", "style": "brows", "sex": "female", "stature": 1.66, "weight": 60, "eumelanin": 2.0 } }
      ]
    }"##;
    let hm = build(human_recipe, &BuildParams::new(&s)).expect("build rigged human + pilus");
    assert_eq!(hm.open_edges, 0);
    assert!(hm.lods[0].is_skinned());
    assert!(!hm.lods[0].tangents.is_empty());

    // 3. Rigged creature (`body_plan` + `pilus` lion mane) anchored to `plans/wolf.plan.json`.
    let creature_recipe = r##"{
      "recipe": 1,
      "name": "maned_wolf",
      "smooth_angle": 75,
      "lods": [0.5, 0.25],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json" } },
      "parts": [
        { "name": "body", "material": "fur", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 1 } },
        { "name": "mane", "material": "hair", "shape": { "op": "pilus", "style": "lion_mane", "file": "plans/wolf.plan.json", "length": 0.18, "dye": "chestnut" } }
      ]
    }"##;
    let cm = build(creature_recipe, &BuildParams::new(&s)).expect("build creature + pilus mane");
    assert_eq!(cm.open_edges, 0);
    assert!(cm.lods[0].is_skinned());
    assert!(cm.lods[0].triangle_count() < 12_000, "body + mane should stay under 12k tris, got {}", cm.lods[0].triangle_count());

    // 4. Invalid pilus style & conflicting plan/file are refused cleanly.
    let bad_style = r##"{
      "name": "bad",
      "parts": [{ "name": "h", "material": "hair", "shape": { "op": "pilus", "style": "mohawk_xyz" } }]
    }"##;
    let err = build(bad_style, &BuildParams::new(&s)).expect_err("unknown style must fail");
    assert_eq!(err.code, ErrorCode::UnknownName);

    let bad_len = r##"{
      "name": "bad_len",
      "parts": [{ "name": "h", "material": "hair", "shape": { "op": "pilus", "style": "bob", "length": 9.9 } }]
    }"##;
    let err2 = build(bad_len, &BuildParams::new(&s)).expect_err("length out of range must fail");
    assert_eq!(err2.code, ErrorCode::OutOfRange);
}

#[test]
fn pilus_layered_strand_cards_uvs_tangents_anime_and_coat_fringe() {
    use specula_model::pilus::{PART_CAP, PART_CARDS};
    use specula_model::texgraph::{CardKind, CARD_ALPHA_CUTOFF};

    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &homo::SHAPING);
    let lm = HeadLandmarks::of_default(&man).expect("human landmarks");
    let human_anchors = HairAnchorSet::from_head_landmarks(&lm);

    let wolf_data = BodyPlanData::from_json_str(&wolf_plan_text()).expect("wolf");
    let wolf_built = planum_data::build_body(&wolf_data, Some(0)).expect("wolf built");
    let creature_anchors = HairAnchorSet::from_body_plan(&wolf_data, &wolf_built);

    // 1. Every realistic human scalp style has a cap (and cards with their texture's metadata
    //    unless it is grown as a mass), valid UVs in [0, 1], unit tangents with |w| == 1, LOD0..3
    //    budgets, and is deterministic.
    let realistic_scalp = [
        HairStyle::ShortCrop,
        HairStyle::Bob,
        HairStyle::ShoulderLayered,
        HairStyle::LongLayered,
        HairStyle::Ponytail,
        HairStyle::Bun,
        HairStyle::CurlyAfro,
    ];
    for style in realistic_scalp {
        let p = HairParams::for_style(style);
        let built = pilus::build_hair(&p, &human_anchors).expect("build realistic scalp");
        let built2 = pilus::build_hair(&p, &human_anchors).expect("repeat build");
        assert_eq!(built.content_hash(), built2.content_hash(), "{} hash not deterministic", style.as_str());
        // The scalp styles grown as one mass (crop, bob, shoulder-length, long) ask for no cards
        // at any level of detail (FORM_MEND 4, third ruling and the lead's after it): no card part,
        // and their mass carries its own opaque strand texture instead. The others keep cards.
        let base_mass = matches!(style, HairStyle::ShortCrop | HairStyle::Bob | HairStyle::ShoulderLayered | HairStyle::LongLayered);
        if base_mass {
            assert!(built.card_texture.is_none(), "{} asks for no cards", style.as_str());
            assert!(built.mass_texture.is_some(), "{} must carry its mass texture", style.as_str());
        } else {
            let spec = built.card_texture.expect("realistic scalp must carry CardTextureSpec");
            assert_eq!(spec.alpha_cutoff, CARD_ALPHA_CUTOFF);
        }

        for (lod, &budget) in HUMAN_LOD_TRIS.iter().enumerate() {
            let m = built.lod(lod);
            assert!(m.triangle_count() <= budget, "{} LOD{lod} exceeded budget", style.as_str());
            let has_cap = m.parts.iter().any(|pt| pt.material == PART_CAP && pt.index_count > 0);
            let has_cards = m.parts.iter().any(|pt| pt.material == PART_CARDS && pt.index_count > 0);
            assert!(has_cap, "{} LOD{lod} missing opaque scalp cap part '{PART_CAP}'", style.as_str());
            assert!(has_cards != base_mass, "{} LOD{lod}: strand card part '{PART_CARDS}' present: {has_cards}", style.as_str());
            for (vi, uv) in m.uvs.iter().enumerate() {
                assert!(
                    (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]),
                    "{} LOD{lod} v{vi}: UV {uv:?} outside [0,1]",
                    style.as_str()
                );
            }
            for (vi, t) in m.tangents.iter().enumerate() {
                let len = math3::length([t[0], t[1], t[2]]);
                assert!(
                    (len - 1.0).abs() < 1e-3 && (t[3].abs() - 1.0).abs() < 1e-6,
                    "{} LOD{lod} v{vi}: bad tangent {t:?}",
                    style.as_str()
                );
            }
        }
    }

    // 2. Realistic facial styles (beard, brows, lashes, mustache, stubble) emit cards + metadata.
    for style in [
        HairStyle::Stubble,
        HairStyle::ShortBeard,
        HairStyle::FullBeard,
        HairStyle::Mustache,
        HairStyle::Brows,
        HairStyle::Lashes,
    ] {
        let built = pilus::build_hair(&HairParams::for_style(style), &human_anchors).expect("facial");
        assert!(built.card_texture.is_some(), "{} must carry card_texture", style.as_str());
        assert!(
            built.lod(0).parts.iter().any(|pt| pt.material == PART_CARDS && pt.index_count > 0),
            "{} LOD0 missing '{PART_CARDS}'",
            style.as_str()
        );
    }

    // 3. Anime style stays cleanly stylised (NO cards, card_texture == None).
    let anime = pilus::build_hair(&HairParams::for_style(HairStyle::AnimeLayered), &human_anchors).expect("anime");
    assert!(anime.card_texture.is_none(), "anime_layered must have no card_texture");
    for lod in 0..4 {
        assert!(
            !anime.lod(lod).parts.iter().any(|pt| pt.material == PART_CARDS),
            "anime_layered LOD{lod} must not emit '{PART_CARDS}'"
        );
    }

    // 4. Creature CoatFringe builds on wolf body plan with FurTuft cards, LOD0..3 budgets, and determinism.
    assert_eq!(HairStyle::parse("coat_fringe"), Some(HairStyle::CoatFringe));
    let fringe_p = HairParams::for_style(HairStyle::CoatFringe);
    let fringe_a = pilus::build_hair(&fringe_p, &creature_anchors).expect("wolf coat_fringe");
    let fringe_b = pilus::build_hair(&fringe_p, &creature_anchors).expect("wolf coat_fringe repeat");
    assert_eq!(fringe_a.content_hash(), fringe_b.content_hash(), "coat_fringe not deterministic");
    let fringe_spec = fringe_a.card_texture.expect("coat_fringe must carry card_texture");
    assert_eq!(fringe_spec.kind, CardKind::FurTuft);
    let baked = fringe_spec.bake();
    assert_eq!(baked.alpha_cutoff, CARD_ALPHA_CUTOFF);
    assert_eq!(baked.size, fringe_spec.size);
    for (lod, &budget) in CREATURE_LOD_TRIS.iter().enumerate() {
        let m = fringe_a.lod(lod);
        assert!(m.triangle_count() > 0 && m.triangle_count() <= budget);
        assert!(m.parts.iter().any(|pt| pt.material == PART_CARDS && pt.index_count > 0));
    }
}
