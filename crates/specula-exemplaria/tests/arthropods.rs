#![forbid(unsafe_code)]

//! Stage A integration tests for the `arthropod` plan and all 4 verified species kinds:
//! - Insects (6 legs): `ant`, `beetle`
//! - Arachnid (8 legs): `spider`
//! - Decapod-style crab (8 walking legs + 2 front claws): `crab`
//!
//! Verifies resolution, seed uniqueness, out-of-range and option refusals, watertight `0` open
//! edges & `0` turned faces across LOD0/LOD1/LOD2, exact `y = 0` grounding (`|low| < 1 mm`),
//! analytic skinning across 32-42 bones, `specula-anim` motion checks (`foot_sliding`,
//! `ground_penetration`, `floating`, `loop_seam`, `footfalls`, `stride`) across all 4 arthropod
//! gait patterns (`tripod`, `tetrapod`, `wave`, `spider`) at smallest, mean, and largest seeds,
//! determinism, and env-gated (`SPECULA_P5_CAPTURES`) CPU PNG contact-sheet capture.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use specula_anim::checks::{check_clip, MotionRules};
use specula_anim::{measure, skin_mesh, AnimSet, Animator, Playback, Skeleton};
use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::png::encode_rgba8_threads;
use specula_exemplaria::kind::Kind;
use specula_exemplaria::plan::resolve;
use specula_exemplaria::{expand, library, Resolved, Roles};
use specula_model::inversa::{self, Nested};
use specula_model::{build, BuildParams, MeshData, Style};

const ALL_SPECIES: &[&str] = &["ant", "beetle", "spider", "crab"];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

/// Builds a species-faithful `Style` directly from the kind's own role hint colours.
fn style_for(r: &Resolved) -> Style {
    let col = |role: &str, fallback: &'static str| -> &str {
        r.kind.roles.get(role).map_or(fallback, String::as_str)
    };
    let coat = col("coat", "#4a382c");
    let underside = col("underside", "#7c6450");
    let eye = col("eye", "#161414");
    let claw = col("claw", "#261e1a");
    let text = format!(
        r##"{{
          "style": "arthropod_species",
          "materials": {{
            "coat": {{ "color": "{coat}", "roughness": 0.42 }},
            "underside": {{ "color": "{underside}", "roughness": 0.68 }},
            "eye": {{ "color": "{eye}", "roughness": 0.12 }},
            "claw": {{ "color": "{claw}", "roughness": 0.35 }}
          }},
          "roles": {{
            "coat": "coat",
            "underside": "underside",
            "eye": "eye",
            "claw": "claw"
          }}
        }}"##
    );
    Style::parse(&text).unwrap_or_else(|e| panic!("species style parse: {e}"))
}

/// Picks `(smallest_seed, mean=None, largest_seed)` across 64 deterministic candidate seeds.
fn size_extremes(r: &Resolved) -> [Option<u64>; 3] {
    let mut min_s = (f64::INFINITY, 1u64);
    let mut max_s = (f64::NEG_INFINITY, 1u64);
    for i in 1..=64u64 {
        let seed = i * 997 + 13;
        let v = r.draw(Some(seed)).size.value;
        if v < min_s.0 {
            min_s = (v, seed);
        }
        if v > max_s.0 {
            max_s = (v, seed);
        }
    }
    [Some(min_s.1), None, Some(max_s.1)]
}

#[test]
fn all_4_arthropod_kinds_resolve_vary_and_refuse_invalid() {
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing library kind '{name}'"));
        assert!(
            !entry.text.contains("Unverified") && !entry.text.contains("UNVERIFIABLE"),
            "{name}: must not cite unverified/unverifiable rows"
        );
        let resolved = entry.resolved().unwrap_or_else(|e| panic!("{name} failed resolve: {e}"));
        assert_eq!(resolved.plan.name(), "arthropod");

        // 32 seeds produce 32 unique specimens and repeat deterministically.
        let mut drawn_sigs = BTreeSet::new();
        for i in 0..32u64 {
            let seed = i * 7_919 + 1;
            let a = resolved.draw(Some(seed));
            let b = resolved.draw(Some(seed));
            assert_eq!(a, b, "{name} seed {seed}: draw not deterministic");
            let sig: Vec<u64> = std::iter::once(a.size.value.to_bits())
                .chain(a.numbers.iter().map(|n| n.value.to_bits()))
                .collect();
            assert!(drawn_sigs.insert(sig), "{name} seed {seed}: duplicate specimen draw");
        }
    }

    // Out-of-range sizes, broken relations, and invalid options must be refused cleanly.
    let too_tiny = r#"{ "kind": 1, "name": "tiny_a", "plan": "arthropod", "about": "bad", "size": { "body_length": { "mean": 0.002, "sd": 0.0002, "range": [0.001, 0.003], "unit": "m", "own": "test" } } }"#;
    let err_tiny = resolve(&Kind::parse(too_tiny).unwrap(), None).unwrap_err();
    assert_eq!(err_tiny.code, "outside_plan", "tiny arthropod: {err_tiny}");

    let too_huge = r#"{ "kind": 1, "name": "huge_a", "plan": "arthropod", "about": "bad", "size": { "body_length": { "mean": 50.0, "sd": 2.0, "range": [40.0, 60.0], "unit": "m", "own": "test" } } }"#;
    let err_huge = resolve(&Kind::parse(too_huge).unwrap(), None).unwrap_err();
    assert_eq!(err_huge.code, "outside_plan", "huge arthropod: {err_huge}");

    let stubby_legs = r#"{ "kind": 1, "name": "stubby_a", "plan": "arthropod", "about": "bad", "size": { "body_length": { "mean": 0.10, "sd": 0.005, "range": [0.09, 0.11], "unit": "m", "own": "test" } }, "numbers": { "leg_length": { "share": 0.40, "own": "test" }, "body_clearance": { "share": 0.40, "own": "test" } } }"#;
    let err_rel = resolve(&Kind::parse(stubby_legs).unwrap(), None).unwrap_err();
    assert_eq!(err_rel.code, "outside_plan", "stubby legs: {err_rel}");
    assert!(err_rel.message.contains("legs_clear_body"), "expected relation name in: {err_rel}");

    let bad_plan = r#"{ "kind": 1, "name": "bad_bp", "plan": "arthropod", "about": "bad", "body_plan": "centipede", "size": { "body_length": { "mean": 0.08, "sd": 0.004, "range": [0.07, 0.09], "unit": "m", "own": "test" } } }"#;
    assert_eq!(resolve(&Kind::parse(bad_plan).unwrap(), None).unwrap_err().code, "unknown_name");

    let bad_pairs = r#"{ "kind": 1, "name": "bad_lp", "plan": "arthropod", "about": "bad", "leg_pairs": "five", "size": { "body_length": { "mean": 0.08, "sd": 0.004, "range": [0.07, 0.09], "unit": "m", "own": "test" } } }"#;
    assert_eq!(resolve(&Kind::parse(bad_pairs).unwrap(), None).unwrap_err().code, "unknown_name");
}

#[test]
fn all_4_arthropods_build_watertight_zero_turned_across_lods() {
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);
        let expected_bones = match name {
            "ant" => 32,
            "beetle" => 33,
            "spider" => 40,
            "crab" => 42,
            _ => 32,
        };

        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from())
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} expand: {e}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}\n{}", x.recipe));

            assert_eq!(model.open_edges, 0, "{name} seed {seed:?}: open edges");
            assert!(model.lods.len() >= 3, "{name} seed {seed:?}: expected 3 LODs, got {}", model.lods.len());
            let near = resolved.kind.levels["near"];
            assert!(
                model.lods[0].triangle_count() as u32 <= near,
                "{name} seed {seed:?}: {} tris exceeds near budget {near}",
                model.lods[0].triangle_count()
            );

            let low = f64::from(model.bounds.min[1]);
            if low.abs() >= 1e-3 {
                problems.push(format!("{name} seed {seed:?}: low={low:.5} m"));
            }

            let rig = model.rig.as_ref().unwrap_or_else(|| panic!("{name}: missing rig"));
            let bone_count = rig.bones.len();
            assert_eq!(bone_count, expected_bones, "{name}: unexpected bone count {bone_count}");

            for (li, lod) in model.lods.iter().enumerate() {
                lod.validate().unwrap_or_else(|e| panic!("{name} LOD {li}: {e}"));
                assert_eq!(lod.open_edge_count(), 0, "{name} seed {seed:?} LOD {li}: open edges");
                assert!(lod.is_skinned(), "{name} seed {seed:?} LOD {li}: not skinned");
                let inv = inversa::by_winding(&lod.positions, &lod.indices, Nested::Unknown);
                if inv.count != 0 {
                    problems.push(format!("{name} seed {seed:?} LOD {li}: {} turned faces", inv.count));
                }
                for (vi, (j, w)) in lod.joints.iter().zip(&lod.weights).enumerate() {
                    let sum: u32 = w.iter().map(|&u| u32::from(u)).sum();
                    assert_eq!(sum, 255, "{name} LOD {li} v{vi}: weights {w:?} sum {sum}");
                    for (&b, &wt) in j.iter().zip(w) {
                        if wt > 0 {
                            assert!((b as usize) < bone_count, "{name} LOD {li} v{vi}: bone {b} >= {bone_count}");
                            assert_ne!(b, 0, "{name} LOD {li} v{vi}: dummy root weighted");
                        }
                    }
                }
            }

            let used_bones: BTreeSet<u8> = model.lods[0]
                .joints
                .iter()
                .zip(&model.lods[0].weights)
                .flat_map(|(j, w)| j.iter().zip(w).filter(|&(_, &wt)| wt > 0).map(|(&b, _)| b))
                .collect();
            assert!(used_bones.len() >= 24, "{name}: only {} bones weighted", used_bones.len());

            if seed.is_none() {
                let repeat = build(&x.recipe, &BuildParams::new(&style)).unwrap();
                assert_eq!(model.hash, repeat.hash, "{name}: build hash not deterministic");
            }
        }
    }
    assert!(problems.is_empty(), "arthropod build problems:\n  {}", problems.join("\n  "));
}

/// Verifies that every built Stage A arthropod specimen's actual rig bone lengths and per-segment
/// shares match its drawn `.kind.json` numbers (`leg_length`, `femur_share`, `tibia_share`,
/// `tarsus_share`, `thorax_length`, `abdomen_length`, `head_length`) within <= 1.0% across
/// smallest, mean, and largest seeds.
#[test]
fn all_4_arthropods_match_drawn_bone_lengths_within_1_0_pct() {
    let mut problems = Vec::new();
    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);

        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from())
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} expand: {e}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}"));
            let rig = model.rig.as_ref().expect("rig");
            let spec = &x.specimen;

            let bone = |bn: &str| {
                rig.bones
                    .iter()
                    .find(|b| b.name == bn)
                    .unwrap_or_else(|| panic!("{name}: missing bone '{bn}'"))
            };
            let blen = |bn: &str| -> f64 {
                let b = bone(bn);
                let dx = f64::from(b.tail[0] - b.head[0]);
                let dy = f64::from(b.tail[1] - b.head[1]);
                let dz = f64::from(b.tail[2] - b.head[2]);
                (dx * dx + dy * dy + dz * dz).sqrt()
            };
            let mut check = |metric: &str, got: f64, want: f64| {
                let err = (got - want).abs() / want.max(1e-9);
                if err > 0.010 {
                    problems.push(format!(
                        "{name} seed {seed:?} {metric}: got {got:.5} vs drawn {want:.5} (err {:.2}% > 1.00%)",
                        err * 100.0
                    ));
                }
            };

            let pairs = if spec.option("leg_pairs") == "four" { 4 } else { 3 };
            let f_raw = spec.get("femur_share");
            let t_raw = spec.get("tibia_share");
            let ta_raw = spec.get("tarsus_share");
            let c_raw = (1.0 - f_raw - t_raw - ta_raw).max(0.06);
            let s_sum = c_raw + f_raw + t_raw + ta_raw;
            let (want_c, want_f, want_t, want_ta) = (c_raw / s_sum, f_raw / s_sum, t_raw / s_sum, ta_raw / s_sum);

            let mut leg_sum = 0.0;
            let mut leg_cnt = 0usize;
            for k in 1..=pairs {
                for side in ["l", "r"] {
                    let lc = blen(&format!("coxa_{k}_{side}"));
                    let lf = blen(&format!("femur_{k}_{side}"));
                    let lt = blen(&format!("tibia_{k}_{side}"));
                    let lta = blen(&format!("tarsus_{k}_{side}"));
                    let ltot = lc + lf + lt + lta;
                    leg_sum += ltot;
                    leg_cnt += 1;
                    check(&format!("leg_{k}_{side}_coxa_share"), lc / ltot, want_c);
                    check(&format!("leg_{k}_{side}_femur_share"), lf / ltot, want_f);
                    check(&format!("leg_{k}_{side}_tibia_share"), lt / ltot, want_t);
                    check(&format!("leg_{k}_{side}_tarsus_share"), lta / ltot, want_ta);
                }
            }
            check("mean_leg_length", leg_sum / leg_cnt as f64, spec.get("leg_length"));

            let head = bone("head");
            let abd = bone("abdomen");
            check("head_length", blen("head"), spec.get("head_length"));
            check("abdomen_length", f64::from(abd.head[2] - abd.tail[2]), spec.get("abdomen_length"));
            check("thorax_length", f64::from(head.head[2] - abd.head[2]), spec.get("thorax_length"));
            let want_body = spec.get("abdomen_length") + spec.get("thorax_length") + spec.get("head_length");
            check("total_body_span", f64::from(head.tail[2] - abd.tail[2]), want_body);
        }
    }
    assert!(problems.is_empty(), "arthropod bone-length fidelity problems ({}):\n  {}", problems.len(), problems.join("\n  "));
}

/// N5 + N7: Verifies the tarantula (`spider`) built rig's post-coxa leg segment shares match
/// the filed measured tarantula dataset in `C7 1.15-1.17` (*Eupalaestrus weijenberghi*,
/// Silva-Pereyra et al. 2019 Table 1: femur 0.276, patella+tibia 0.330, metatarsus+tarsus 0.394),
/// and that `spider.kind.json` cites `C7 1.15-1.17` as `source` (not jumping-spider *Phidippus*).
#[test]
fn tarantula_spider_matches_filed_c7_segment_shares() {
    let entry = library::entry("spider").unwrap();
    assert!(entry.text.contains("Eupalaestrus weijenberghi"), "spider must cite filed tarantula C7 1.15-1.17");
    assert!(!entry.text.contains("Phidippus"), "tarantula must not use jumping-spider Phidippus leg shares");
    let resolved = entry.resolved().unwrap();
    let style = style_for(&resolved);
    let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
    let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
    let rig = model.rig.as_ref().expect("rig");
    let blen = |bn: &str| -> f64 {
        let b = rig.bones.iter().find(|b| b.name == bn).unwrap_or_else(|| panic!("missing {bn}"));
        let dx = f64::from(b.tail[0] - b.head[0]);
        let dy = f64::from(b.tail[1] - b.head[1]);
        let dz = f64::from(b.tail[2] - b.head[2]);
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    let lf = blen("femur_1_l");
    let lt = blen("tibia_1_l");
    let lta = blen("tarsus_1_l");
    let post_coxa = lf + lt + lta;
    assert!(((lf / post_coxa) - 0.276).abs() < 0.005, "tarantula femur share {:.4} vs C7 0.276", lf / post_coxa);
    assert!(((lt / post_coxa) - 0.330).abs() < 0.005, "tarantula patella+tibia share {:.4} vs C7 0.330", lt / post_coxa);
    assert!(((lta / post_coxa) - 0.394).abs() < 0.005, "tarantula metatarsus+tarsus share {:.4} vs C7 0.394", lta / post_coxa);
}

#[test]
fn all_4_arthropods_pass_motion_checks_at_smallest_mean_largest() {
    let rules = MotionRules::default();
    let mut problems = Vec::new();
    let mut seen_patterns = BTreeSet::new();

    for &name in ALL_SPECIES {
        let entry = library::entry(name).unwrap();
        let resolved = entry.resolved().unwrap();
        let style = style_for(&resolved);

        for seed in size_extremes(&resolved) {
            let x = expand(&resolved, seed, &ByStyle(&style), &entry.from())
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} expand: {e}"));
            let model = build(&x.recipe, &BuildParams { seed, ..BuildParams::new(&style) })
                .unwrap_or_else(|e| panic!("{name} seed {seed:?} build: {e}"));
            let rig = model.rig.as_ref().expect("rig");
            let anims = x.anims.as_deref().expect("anims");
            let skel = Skeleton::from_rig(rig).unwrap_or_else(|e| panic!("{name} skeleton: {e}"));
            let set = AnimSet::load(anims, skel).unwrap_or_else(|e| panic!("{name} seed {seed:?} anims: {e}\n{anims}"));

            let mut checked_loco = 0usize;
            for (cid, clip) in set.clips() {
                let report = check_clip(&set, name, cid, &rules, Some(&model.lods[0]));
                for m in report.failures() {
                    problems.push(format!(
                        "{name} seed {seed:?} clip '{}': {}={:.4} (limit {:.4}, detail={:?})",
                        clip.name, m.check, m.value, m.limit, m.detail
                    ));
                }
                if matches!(clip.name.as_str(), "walk" | "crawl") {
                    checked_loco += 1;
                    if let Some(p) = clip.gait.as_ref().and_then(|g| g.pattern.as_deref()) {
                        seen_patterns.insert(p.to_string());
                    }
                    if !report.checks.iter().any(|m| m.check == "footfalls" && m.passed) {
                        problems.push(format!(
                            "{name} seed {seed:?} clip '{}': footfalls missing/failed (skipped: {:?})",
                            clip.name, report.skipped
                        ));
                    }
                    if !report.checks.iter().any(|m| m.check == "stride" && m.passed) {
                        problems.push(format!(
                            "{name} seed {seed:?} clip '{}': stride missing/failed (skipped: {:?})",
                            clip.name, report.skipped
                        ));
                    }
                }
            }
            assert_eq!(checked_loco, 2, "{name}: expected walk and crawl locomotion clips");

            if seed.is_none() {
                for clip_name in ["walk", "crawl"] {
                    let cid = set.id(clip_name).unwrap_or_else(|| panic!("{name}: missing {clip_name}"));
                    let h1 = measure::pose_hash(&set, cid, 0.01).unwrap();
                    let set2 = AnimSet::load(anims, Skeleton::from_rig(rig).unwrap()).unwrap();
                    let h2 = measure::pose_hash(&set2, set2.id(clip_name).unwrap(), 0.01).unwrap();
                    assert_eq!(h1, h2, "{name}/{clip_name}: pose_hash not deterministic");
                }
            }
        }
    }
    assert!(problems.is_empty(), "arthropod motion problems ({}):\n  {}", problems.len(), problems.join("\n  "));
    for pat in ["tripod", "tetrapod", "wave", "spider"] {
        assert!(seen_patterns.contains(pat), "expected gait pattern '{pat}' to be verified across species");
    }
}

// =================================================================================================
// Deterministic CPU software rasterizer for visual contact-sheet verification (SPECULA_P5_CAPTURES)

struct Canvas {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, rgba: vec![235u8; w * h * 4] }
    }

    fn set_px(&mut self, x: usize, y: usize, c: [u8; 4]) {
        if x < self.w && y < self.h {
            let i = (y * self.w + x) * 4;
            self.rgba[i..i + 4].copy_from_slice(&c);
        }
    }

    fn blit_tile(&mut self, ox: usize, oy: usize, tw: usize, th: usize, tile: &[u8]) {
        for y in 0..th {
            let dst = ((oy + y) * self.w + ox) * 4;
            let src = y * tw * 4;
            self.rgba[dst..dst + tw * 4].copy_from_slice(&tile[src..src + tw * 4]);
        }
        let b = [48, 52, 60, 255];
        for x in 0..tw {
            self.set_px(ox + x, oy, b);
            self.set_px(ox + x, oy + th - 1, b);
        }
        for y in 0..th {
            self.set_px(ox, oy + y, b);
            self.set_px(ox + tw - 1, oy + y, b);
        }
    }
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt();
    if l > 1e-8 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 1.0, 0.0] }
}

fn to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let g = dmath::pow(c, 1.0 / 2.2);
    (g * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Renders one `MeshData` from `(yaw_deg, pitch_deg)` into a `tw x th` RGBA8 tile with a studio
/// backdrop, metric y = 0 ground grid, soft drop shadow, three-point shading, and crisp label.
fn render_tile(mesh: &MeshData, tw: usize, th: usize, yaw_deg: f32, pitch_deg: f32, label: &str) -> Vec<u8> {
    let b = mesh.bounds();
    let cx = 0.5 * (b.min[0] + b.max[0]);
    let cy = 0.5 * (b.min[1] + b.max[1]);
    let cz = 0.5 * (b.min[2] + b.max[2]);
    let ex = b.max[0] - b.min[0];
    let ey = b.max[1] - b.min[1];
    let ez = b.max[2] - b.min[2];
    let radius = (0.5 * (ex * ex + ey * ey + ez * ez).sqrt()).max(0.01);

    let yaw = yaw_deg * (std::f32::consts::PI / 180.0);
    let pitch = pitch_deg * (std::f32::consts::PI / 180.0);
    let (sy, cyw) = dmath::sin_cos(yaw);
    let (sp, cp) = dmath::sin_cos(pitch);
    let dist = radius * 2.95;
    let target = [cx, cy.max(0.28 * ey), cz];
    let eye = [target[0] + dist * cp * sy, target[1] + dist * sp, target[2] + dist * cp * cyw];

    let fwd = norm3(sub3(target, eye));
    let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
    let up = cross3(right, fwd);
    let focal = 0.5 * (th as f32) / 0.34;

    let mut rgba = vec![0u8; tw * th * 4];
    let mut zbuf = vec![f32::INFINITY; tw * th];

    let grid_step = if radius > 0.35 { 0.1 } else if radius > 0.12 { 0.04 } else { 0.02 };
    let shadow_rx = (0.55 * ex).max(0.18 * radius);
    let shadow_rz = (0.55 * ez).max(0.18 * radius);
    for py in 0..th {
        let t_bg = py as f32 / th as f32;
        let bg_r = (232.0 - 26.0 * t_bg) as u8;
        let bg_g = (236.0 - 26.0 * t_bg) as u8;
        let bg_b = (242.0 - 22.0 * t_bg) as u8;
        let ndc_y = (0.5 * th as f32 - (py as f32 + 0.5)) / focal;
        for px in 0..tw {
            let ndc_x = ((px as f32 + 0.5) - 0.5 * tw as f32) / focal;
            let ray = norm3([
                fwd[0] + right[0] * ndc_x + up[0] * ndc_y,
                fwd[1] + right[1] * ndc_x + up[1] * ndc_y,
                fwd[2] + right[2] * ndc_x + up[2] * ndc_y,
            ]);
            let mut col = [bg_r, bg_g, bg_b, 255];
            if ray[1] < -1e-4 && eye[1] > 0.0 {
                let t = -eye[1] / ray[1];
                if t > 0.0 && t < dist * 6.0 {
                    let gx = eye[0] + ray[0] * t;
                    let gz = eye[2] + ray[2] * t;
                    let d_orig = ((gx - cx) * (gx - cx) + (gz - cz) * (gz - cz)).sqrt();
                    if d_orig < radius * 4.5 {
                        let fade = (1.0 - d_orig / (radius * 4.5)).clamp(0.0, 1.0);
                        let sx = (gx - cx) / shadow_rx;
                        let sz = (gz - cz) / shadow_rz;
                        let sh = 1.0 - 0.30 * dmath::exp(-1.2 * (sx * sx + sz * sz));
                        let fx = (gx / grid_step - dmath::floor(gx / grid_step) - 0.5).abs();
                        let fz = (gz / grid_step - dmath::floor(gz / grid_step) - 0.5).abs();
                        let on_grid = fx > 0.47 || fz > 0.47;
                        let base = if on_grid { 174.0 } else { 204.0 } * sh;
                        let mix = |a: f32, b: u8| (a * fade + f32::from(b) * (1.0 - fade)) as u8;
                        col = [mix(base, bg_r), mix(base + 2.0, bg_g), mix(base + 5.0, bg_b), 255];
                        zbuf[py * tw + px] = t * dot3(ray, fwd);
                    }
                }
            }
            let idx = (py * tw + px) * 4;
            rgba[idx..idx + 4].copy_from_slice(&col);
        }
    }

    let mut proj = Vec::with_capacity(mesh.positions.len());
    for &p in &mesh.positions {
        let d = sub3(p, eye);
        let vx = dot3(d, right);
        let vy = dot3(d, up);
        let vz = dot3(d, fwd);
        if vz > 1e-5 {
            let sx = 0.5 * tw as f32 + focal * (vx / vz);
            let sy_px = 0.5 * th as f32 - focal * (vy / vz);
            proj.push((sx, sy_px, vz, true));
        } else {
            proj.push((0.0, 0.0, vz, false));
        }
    }

    let key_l = norm3([0.52, 0.76, 0.40]);
    let fill_l = norm3([-0.62, 0.38, -0.45]);
    let has_cols = mesh.colors.len() == mesh.positions.len();
    let has_norms = mesh.normals.len() == mesh.positions.len();

    for tri in mesh.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let (p0, p1, p2) = (proj[i0], proj[i1], proj[i2]);
        if !p0.3 || !p1.3 || !p2.3 {
            continue;
        }
        let area = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
        if area.abs() < 1e-4 {
            continue;
        }
        let min_x = dmath::floor(p0.0.min(p1.0).min(p2.0)).max(0.0) as usize;
        let max_x = (dmath::ceil(p0.0.max(p1.0).max(p2.0)) as usize).min(tw.saturating_sub(1));
        let min_y = dmath::floor(p0.1.min(p1.1).min(p2.1)).max(0.0) as usize;
        let max_y = (dmath::ceil(p0.1.max(p1.1).max(p2.1)) as usize).min(th.saturating_sub(1));
        if min_x > max_x || min_y > max_y {
            continue;
        }

        let face_n = norm3(cross3(sub3(mesh.positions[i1], mesh.positions[i0]), sub3(mesh.positions[i2], mesh.positions[i0])));
        let n0 = if has_norms { mesh.normals[i0] } else { face_n };
        let n1 = if has_norms { mesh.normals[i1] } else { face_n };
        let n2 = if has_norms { mesh.normals[i2] } else { face_n };
        let c0 = if has_cols { mesh.colors[i0] } else { [180, 165, 145, 255] };
        let c1 = if has_cols { mesh.colors[i1] } else { [180, 165, 145, 255] };
        let c2 = if has_cols { mesh.colors[i2] } else { [180, 165, 145, 255] };

        let inv_a = 1.0 / area;
        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = ((p1.0 - fx) * (p2.1 - fy) - (p1.1 - fy) * (p2.0 - fx)) * inv_a;
                let w1 = ((p2.0 - fx) * (p0.1 - fy) - (p2.1 - fy) * (p0.0 - fx)) * inv_a;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * p0.2 + w1 * p1.2 + w2 * p2.2;
                let idx = py * tw + px;
                if z >= zbuf[idx] {
                    continue;
                }
                zbuf[idx] = z;

                let n = norm3([
                    w0 * n0[0] + w1 * n1[0] + w2 * n2[0],
                    w0 * n0[1] + w1 * n1[1] + w2 * n2[1],
                    w0 * n0[2] + w1 * n1[2] + w2 * n2[2],
                ]);
                let diff_k = dot3(n, key_l).max(0.0);
                let diff_f = dot3(n, fill_l).max(0.0);
                let hemi = 0.5 + 0.5 * n[1];
                let rim = (1.0 - dot3(n, sub3([0.0; 3], fwd)).abs()).clamp(0.0, 1.0);
                let rim2 = rim * rim * 0.16;
                // Subtle glossy chitin highlight (Blinn-Phong half-vector).
                let view_v = sub3([0.0; 3], fwd);
                let half_v = norm3([key_l[0] + view_v[0], key_l[1] + view_v[1], key_l[2] + view_v[2]]);
                let spec_base = dot3(n, half_v).max(0.0);
                let spec = dmath::pow(spec_base, 24.0) * 0.22;
                let lr = 0.24 + 0.12 * hemi + 0.72 * diff_k + 0.22 * diff_f + rim2;
                let lg = 0.25 + 0.13 * hemi + 0.69 * diff_k + 0.24 * diff_f + rim2;
                let lb = 0.27 + 0.15 * hemi + 0.62 * diff_k + 0.28 * diff_f + rim2;

                let base = |ch: usize| {
                    let s = (w0 * f32::from(c0[ch]) + w1 * f32::from(c1[ch]) + w2 * f32::from(c2[ch])) / 255.0;
                    dmath::pow(s.clamp(0.0, 1.0), 2.2)
                };
                let o = idx * 4;
                rgba[o] = to_srgb_u8(base(0) * lr + spec);
                rgba[o + 1] = to_srgb_u8(base(1) * lg + spec);
                rgba[o + 2] = to_srgb_u8(base(2) * lb + spec);
                rgba[o + 3] = 255;
            }
        }
    }

    draw_label(&mut rgba, tw, th, 8, 8, label);
    rgba
}

/// Tiny deterministic 3x5 uppercase pixel font for contact-sheet labels.
fn glyph_bits(ch: char) -> [u8; 5] {
    match ch {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b111, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b111, 0b001],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b010, 0b100, 0b111],
        '3' => [0b110, 0b001, 0b010, 0b001, 0b110],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b110, 0b001, 0b110],
        '6' => [0b011, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b110],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        '-' | '_' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

fn draw_label(rgba: &mut [u8], w: usize, h: usize, ox: usize, oy: usize, text: &str) {
    let scale = 2usize;
    let pad = 4usize;
    let bw = text.len() * 4 * scale + pad * 2;
    let bh = 5 * scale + pad * 2;
    for y in oy.saturating_sub(pad)..(oy + bh).min(h) {
        for x in ox.saturating_sub(pad)..(ox + bw).min(w) {
            let i = (y * w + x) * 4;
            rgba[i] = (u16::from(rgba[i]) * 2 / 5) as u8;
            rgba[i + 1] = (u16::from(rgba[i + 1]) * 2 / 5) as u8;
            rgba[i + 2] = (u16::from(rgba[i + 2]) * 2 / 5) as u8;
        }
    }
    for (ci, ch) in text.to_ascii_uppercase().chars().enumerate() {
        let bits = glyph_bits(ch);
        for (ry, &row) in bits.iter().enumerate() {
            for rx in 0..3 {
                if (row >> (2 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = ox + ci * 4 * scale + rx * scale + sx;
                            let py = oy + ry * scale + sy;
                            if px < w && py < h {
                                let i = (py * w + px) * 4;
                                rgba[i..i + 4].copy_from_slice(&[248, 248, 248, 255]);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn build_mean(name: &str) -> (specula_model::Model, AnimSet) {
    let entry = library::entry(name).unwrap();
    let resolved = entry.resolved().unwrap();
    let style = style_for(&resolved);
    let x = expand(&resolved, None, &ByStyle(&style), &entry.from()).unwrap();
    let model = build(&x.recipe, &BuildParams::new(&style)).unwrap();
    let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
    let set = AnimSet::load(x.anims.as_deref().unwrap(), skel).unwrap();
    (model, set)
}

fn posed_mesh(model: &specula_model::Model, set: &AnimSet, clip_name: &str, frac_t: f32) -> MeshData {
    let cid = set.id(clip_name).unwrap_or_else(|| panic!("clip '{clip_name}'"));
    let dur = set.clip(cid).duration;
    let mut anim = Animator::new(set, cid);
    anim.seek(Playback { clip: cid, time: f64::from(dur * frac_t), rate: 1.0 }, None);
    anim.evaluate(set);
    let (mut model_xf, mut skin_xf) = (Vec::new(), Vec::new());
    anim.skin(set, &mut model_xf, &mut skin_xf);
    skin_mesh(&model.lods[0], &skin_xf)
}

fn write_arthropod_sheet(out_path: &Path) {
    let tw = 400usize;
    let th = 280usize;
    let rows: [(&str, &str, f32, &str); 4] = [
        ("ant", "walk", 0.24, "ANT TRIPOD"),
        ("beetle", "crawl", 0.16, "BEETLE TETRAPOD"),
        ("spider", "walk", 0.24, "SPIDER GAIT"),
        ("crab", "crawl", 0.25, "CRAB WAVE"),
    ];
    let mut canvas = Canvas::new(tw * 4, th * rows.len());
    for (row, &(name, clip, frac_t, pose_label)) in rows.iter().enumerate() {
        let (model, set) = build_mean(name);
        let mesh = &model.lods[0];
        let posed = posed_mesh(&model, &set, clip, frac_t);
        let t0 = render_tile(mesh, tw, th, 44.0, 26.0, &format!("{name} 3/4"));
        let t1 = render_tile(mesh, tw, th, 180.0, 76.0, &format!("{name} TOP"));
        let t2 = render_tile(mesh, tw, th, 90.0, 12.0, &format!("{name} SIDE"));
        let t3 = render_tile(&posed, tw, th, 44.0, 28.0, pose_label);
        canvas.blit_tile(0, row * th, tw, th, &t0);
        canvas.blit_tile(tw, row * th, tw, th, &t1);
        canvas.blit_tile(tw * 2, row * th, tw, th, &t2);
        canvas.blit_tile(tw * 3, row * th, tw, th, &t3);
    }
    let png = encode_rgba8_threads(canvas.w as u32, canvas.h as u32, &canvas.rgba, Level::Fastest, 1);
    std::fs::write(out_path, png).unwrap_or_else(|e| panic!("write {}: {e}", out_path.display()));
}

#[test]
fn render_arthropod_contact_sheet_when_requested() {
    let Ok(val) = std::env::var("SPECULA_P5_CAPTURES") else {
        return;
    };
    if val.trim().is_empty() {
        return;
    }
    let dir = PathBuf::from(val);
    std::fs::create_dir_all(&dir).unwrap();
    write_arthropod_sheet(&dir.join("a_arthropods_and_poses.png"));
}
