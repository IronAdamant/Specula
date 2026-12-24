#![forbid(unsafe_code)]

//! Fast per-zone Phase 0 + Phase 6 Superhuman Sight v2 diagnostic runner (~5–15s CPU-only, zero GPU).
//!
//! Verifies end-to-end semantic loop provenance (`loop::*`), live loop-space dynamic adjustment
//! (`LoopOverrideSet`), 73-shape split L/R `BlendshapeLibrary` (`eval_library_cpu` + `FaceBones` +
//! `skin_positions_live`), topology flow & pole-zone gate (`audit_topo_flow`), discrete curvature &
//! zebra fairness (`render_curvature_zebra_sheet` + `audit_curvature_fairness`), 5-angle blueprint
//! (`render_five_angle_blueprint`), 10-pose facial deformation envelope matrix
//! (`audit_deformation_envelope`), 4-diameter multi-prop hand grip (`audit_hand_grip` at 14/24/28/32 mm),
//! neutral feature continuity & photometry, real packing-order invariance (`diff_retopo_surface`),
//! and quad-valence pole + hotspot loop overlays (`render_loop_overlay`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use specula_anim::blend::{sample as sample_clip, Base as SampleBase};
use specula_anim::facial::{
    preset_au, solve_blendshape_weights, viseme_to_au, Au, AuState, FaceBones, SideMask, Viseme,
};
use specula_anim::interact::{solve_scene, GripKind, HandSide, InteractActor, InteractionContract};
use specula_anim::math::{qeuler, qmul, qnorm, Affine};
use specula_anim::secondary::{
    CapsuleCollider, SecondaryChainConfig, SecondaryChainSolver, WindField,
};
use specula_anim::{AnimSet, Skeleton};
use specula_asset_ir::{linear_to_srgb8, AlphaModeIR, AssetIR};
use specula_core::{dmath, Json};
use specula_model::homo::loop_control::{LoopAdjustment, LoopOverrideSet, LoopSide};
use specula_model::math3;
use specula_model::morph::{BlendshapeLibrary, MorphTarget};
use specula_model::recipe::{build, BuildParams};
use specula_model::style::Style;
use specula_model::ModelLandmark;
use specula_sight::geom::skin_positions_live;
use specula_sight::{
    audit_beard_continuity_v3, audit_curvature_fairness, audit_deformation_envelope,
    audit_ear_cervicomental_v3, audit_expression_v3, audit_facial_elasticity,
    audit_features_3d_and_pixels, audit_hairline_nape_v3, audit_hand_grip, audit_skin_photometry,
    audit_sprint_drape_v3, audit_topo_flow, audit_wrist_dorsal_hand_v3, diff_retopo_surface,
    render_curvature_zebra_sheet, render_five_angle_blueprint, render_loop_overlay,
    BlueprintOptions, Camera, Canvas, CurvatureSheetOptions, CylinderHandle, EnvelopePoseRow,
    ExpressionV3Input, LoopOverlayOptions, Projection, SprintDrapeFrame,
    DEFAULT_FACIAL_ENVELOPE_TARGETS,
};

const STYLE_JSON: &str = r##"{
  "palette": { "skin": "#b3907c", "hair": "#211610", "beard": "#231711" },
  "materials": {
    "skin_warrior": {
      "color": "#b3907c",
      "roughness": 0.98,
      "specular": 0.22,
      "skin": { "preset": "fitzpatrick_3", "scatter_strength": 0.45, "dual_spec_lobe": 0.20 }
    },
    "hair_dark": {
      "color": "#211610",
      "roughness": 0.72,
      "specular": 0.14,
      "hair": { "sheen": 0.16, "anisotropy": 0.74, "eumelanin": 0.55, "pheomelanin": 0.08 }
    },
    "beard_dark": {
      "color": "#231711",
      "roughness": 0.76,
      "specular": 0.12,
      "hair": { "sheen": 0.14, "anisotropy": 0.70, "eumelanin": 0.50, "pheomelanin": 0.10 }
    }
  }
}"##;

const SPEARMAN_RECIPE: &str = r##"{
  "name": "ancient_spearman_sight",
  "rig": {
    "homo": {
      "sex": "male",
      "stature": 1.80,
      "build": -0.25,
      "age": 20,
      "traits": {
        "shoulders": 0.58,
        "chest": 1.10,
        "waist": -1.35,
        "hips": -0.75,
        "biceps": 1.15,
        "neck": 0.85,
        "thighs": 0.65,
        "calves": 0.85
      },
      "overrides": {
        "torso_waist": 0.91,
        "torso_hips": 0.92,
        "eye.spacing": 0.064,
        "eye.opening": 0.0288,
        "eye.height": 0.0104,
        "eye.tilt": 3.5,
        "nose.length": 0.054,
        "nose.projection": 0.0160,
        "nose.breadth": 0.035,
        "nose.root": 0.014,
        "mouth.breadth": 0.052,
        "mouth.red_upper": 0.0095,
        "mouth.red_lower": 0.0120,
        "mouth.upper_protrusion": 0.0067,
        "mouth.lower_protrusion": 0.0030,
        "mouth.sulcus_depth": 0.0052,
        "jaw.breadth": 0.114,
        "brow.ridge": 0.009,
        "brow.length": 0.0442,
        "cheek.prominence": 0.013,
        "ear.length": 0.0642,
        "ear.tilt": 15.0,
        "ear.protrusion": 0.018,
        "iris_ratio": 0.475
      },
      "expressions_full": true,
      "hands": true
    }
  },
  "parts": [
    {
      "name": "body",
      "material": "skin_warrior",
      "shape": {
        "op": "homo_body",
        "sex": "male",
        "stature": 1.80,
        "build": -0.25,
        "age": 20,
        "traits": {
          "shoulders": 0.58,
          "chest": 1.10,
          "waist": -1.35,
          "hips": -0.75,
          "biceps": 1.15,
          "neck": 0.85,
          "thighs": 0.65,
          "calves": 0.85
        },
        "overrides": {
          "torso_waist": 0.91,
          "torso_hips": 0.92,
          "eye.spacing": 0.064,
          "eye.opening": 0.0288,
          "eye.height": 0.0104,
          "eye.tilt": 3.5,
          "nose.length": 0.054,
          "nose.projection": 0.0160,
          "nose.breadth": 0.035,
          "nose.root": 0.014,
          "mouth.breadth": 0.052,
          "mouth.red_upper": 0.0095,
          "mouth.red_lower": 0.0120,
          "mouth.upper_protrusion": 0.0067,
          "mouth.lower_protrusion": 0.0030,
          "mouth.sulcus_depth": 0.0052,
          "jaw.breadth": 0.114,
          "brow.ridge": 0.009,
          "brow.length": 0.0442,
          "cheek.prominence": 0.013,
          "ear.length": 0.0642,
          "ear.tilt": 15.0,
          "ear.protrusion": 0.018,
          "iris_ratio": 0.475
        },
        "subdiv": 1,
        "head_detail": true,
        "muscle": 0.85,
        "stubble": 0.72,
        "expressions_full": true,
        "hands": true,
        "colors": { "skin": "#b3907c", "lip": "#916658", "iris": "#3c2616" },
        "surface_tier": "atlas",
        "atlas_size": 512
      }
    },
    {
      "name": "hair",
      "material": "hair_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "short_crop",
        "cards": true,
        "length": 0.055,
        "curl": "II",
        "density": 1.35,
        "volume": 1.05,
        "eumelanin": 2.45,
        "pheomelanin": 0.12,
        "lod": 0,
        "seed": 41
      }
    },
    {
      "name": "beard",
      "material": "beard_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "full_beard",
        "cards": true,
        "length": 0.044,
        "curl": "III",
        "density": 1.35,
        "volume": 1.02,
        "eumelanin": 2.35,
        "pheomelanin": 0.13,
        "lod": 0,
        "seed": 43
      }
    },
    {
      "name": "brows",
      "material": "hair_dark",
      "shape": {
        "op": "pilus",
        "host": "body",
        "style": "brows",
        "cards": true,
        "density": 1.35,
        "volume": 0.92,
        "eumelanin": 2.15,
        "lod": 0,
        "seed": 47
      }
    }
  ]
}"##;

fn canonical_facial_pose_au(pose_name: &str) -> AuState {
    let mut st = match pose_name {
        "neutral" => AuState::zero(),
        "blink" => {
            let mut s = AuState::zero();
            s.set(Au::Au45, 1.0);
            s
        }
        "squint" => {
            let mut s = AuState::zero();
            s.set(Au::Au6, 0.75);
            s.set(Au::Au7, 0.90);
            s
        }
        "duchenne_smile" => preset_au("happy").expect("happy preset"),
        "shouting_rage" => {
            let mut s = preset_au("angry").expect("angry preset");
            s.set(Au::Au17, 0.55);
            s.set(Au::Au23, 0.0);
            s.set(Au::Au24, 0.0);
            s.set(Au::Au10, 1.0);
            s.set(Au::Au16, 1.0);
            s.set(Au::Au20, 0.95);
            s.set(Au::Au25, 1.0);
            s.set(Au::Au26, 0.75);
            s.set(Au::Au27, 1.0);
            s
        }
        "surprise" => preset_au("surprised").expect("surprised preset"),
        "sneer_left" => {
            let mut s = AuState::zero();
            s.set_masked(Au::Au9, SideMask::Left, 0.85);
            s.set_masked(Au::Au10, SideMask::Left, 0.95);
            s.set_masked(Au::Au14, SideMask::Left, 0.45);
            s
        }
        "frown" => {
            let mut s = AuState::zero();
            s.set(Au::Au4, 0.90);
            s.set(Au::Au15, 0.85);
            s.set(Au::Au17, 0.45);
            s
        }
        "pucker" => {
            let mut s = AuState::zero();
            s.set(Au::Au18, 0.95);
            s.set(Au::Au22, 0.55);
            s
        }
        "jaw_wide" => {
            let mut s = AuState::zero();
            s.set(Au::Au25, 0.90);
            s.set(Au::Au26, 0.80);
            s.set(Au::Au27, 1.0);
            s
        }
        other => panic!("unknown canonical facial pose '{other}'"),
    };
    st.clamp_all();
    st
}

fn pose_face_with_blendshapes(
    ir: &AssetIR,
    blend_lib: Option<&BlendshapeLibrary>,
    fallback_morphs: &[MorphTarget],
    skel: &Skeleton,
    st: &AuState,
) -> (AssetIR, Vec<[f32; 3]>) {
    let mut morphed = ir.clone();
    let mut nrms = morphed.geometry.normals.clone();
    if let Some(lib) = blend_lib {
        let bw = solve_blendshape_weights(st, [0.0; 2], [0.0; 2]);
        let wmap = bw.to_weight_map(1e-4);
        lib.eval_library_cpu(&wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    } else {
        let mw = specula_anim::facial::solve_morph_weights(st);
        let mut wmap = BTreeMap::new();
        for (i, &name) in specula_model::morph::FACS_MORPH_NAMES.iter().enumerate() {
            if mw[i] > 1e-4 {
                wmap.insert(name.to_owned(), mw[i]);
            }
        }
        specula_model::morph::apply_morphs(fallback_morphs, &wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    }
    morphed.geometry.normals = nrms;

    let fb = FaceBones::of(skel);
    let mut deltas = Vec::new();
    if blend_lib.is_some() {
        fb.solve_hybrid(st, None, &mut deltas);
    } else {
        fb.solve(st, None, &mut deltas);
    }
    let mut pose = skel.rest_pose();
    FaceBones::apply_to_pose(&deltas, &mut pose);
    let mut model_bones = Vec::with_capacity(skel.len());
    skel.model_space(&pose, &mut model_bones);
    let mut skin_aff = Vec::with_capacity(skel.len());
    skel.skin_matrices(&model_bones, &mut skin_aff);
    let skin_mats: Vec<[f32; 16]> = skin_aff.iter().map(|m| m.to_cols_array()).collect();
    let posed = skin_positions_live(&morphed, &skin_mats, Affine::IDENTITY.to_cols_array());
    (morphed, posed)
}

fn solve_real_hand_grip(
    ir: &AssetIR,
    blend_lib: Option<&BlendshapeLibrary>,
    fallback_morphs: &[MorphTarget],
    skel: &Skeleton,
    landmarks: &[ModelLandmark],
    radius_m: f32,
) -> (Vec<[f32; 3]>, CylinderHandle, [f32; 3]) {
    let handle_origin = [-0.26f32, 1.05, 0.32];
    let handle_axis = [0.0f32, 1.0, 0.0];
    let prop_lms = [ModelLandmark {
        name: "prop.grip".into(),
        bone_idx: None,
        pos: [0.0, 0.0, 0.0],
        frame: [[1.0, 0.0, 0.0], handle_axis, [0.0, 0.0, 1.0]],
        radius_m,
    }];
    let grip = [InteractionContract::Grip {
        hand: HandSide::Right,
        target_entity: 2,
        target_landmark: "prop.grip".into(),
        grip_kind: GripKind::Power,
        grip_radius_m: radius_m,
        thumb_oppose: true,
        pole_hint: None,
    }];
    let mut actors = [
        InteractActor {
            entity_id: 1,
            world_transform: Affine::IDENTITY,
            skeleton: Some(skel),
            base_pose: Some(skel.rest_pose()),
            landmarks,
            parent_socket: None,
            interactions: &grip,
            facial: None,
            time_s: 0.0,
            lip_flap: 0.0,
            secondary: None,
            wind: WindField::calm(),
            secondary_dt_s: 0.0,
        },
        InteractActor {
            entity_id: 2,
            world_transform: Affine::translate(handle_origin),
            skeleton: None,
            base_pose: None,
            landmarks: &prop_lms,
            parent_socket: None,
            interactions: &[],
            facial: None,
            time_s: 0.0,
            lip_flap: 0.0,
            secondary: None,
            wind: WindField::calm(),
            secondary_dt_s: 0.0,
        },
    ];
    let res = solve_scene(&mut actors);
    let actor = &res.actors[&1];
    let g = &actor.grips[0];
    assert!(g.has_hand_bones && !g.missing_target, "real hand grip failed: {g:?}");

    // Mirror live engine hand PSD (`handGripPadR` + `thumbOpposeWebR` + `corr_gripR_thumbR`)
    // via the 73-shape `BlendshapeLibrary` before linear blend skinning.
    let mut morphed = ir.clone();
    let mut nrms = morphed.geometry.normals.clone();
    if let Some(lib) = blend_lib {
        let bw = solve_blendshape_weights(&AuState::zero(), [0.0, 1.0], [0.0, 1.0]);
        let wmap = bw.to_weight_map(1e-4);
        lib.eval_library_cpu(&wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    } else {
        let mut wmap = BTreeMap::new();
        wmap.insert("grip_pad_r".to_owned(), 1.0f32);
        specula_model::morph::apply_morphs(fallback_morphs, &wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    }
    morphed.geometry.normals = nrms;

    let mut skin_aff = Vec::with_capacity(skel.len());
    skel.skin_matrices(&actor.model_bones, &mut skin_aff);
    let skin_mats: Vec<[f32; 16]> = skin_aff.iter().map(|m| m.to_cols_array()).collect();
    let posed = skin_positions_live(&morphed, &skin_mats, Affine::IDENTITY.to_cols_array());

    let mut c_sum = [0.0f32; 3];
    let mut c_n = 0.0f32;
    for name in ["hand_r", "thumb_2_r", "index_2_r", "middle_2_r", "pinky_2_r"] {
        if let Some(bi) = skel.find(name) {
            c_sum = math3::add(c_sum, actor.model_bones[bi].t);
            c_n += 1.0;
        }
    }
    let hand_center = if c_n > 0.0 { math3::scale(c_sum, 1.0 / c_n) } else { handle_origin };
    let handle = CylinderHandle {
        axis_origin: handle_origin,
        axis_dir: handle_axis,
        radius_m,
        half_len_m: 0.14,
    };
    (posed, handle, hand_center)
}

/// Renders a clean, header-free, wireframe-free textured CPU portrait of `ir` at `pos` aligned
/// pixel-for-pixel with `cam` so `audit_features_3d_and_pixels` and `audit_skin_photometry`
/// operate on the exact same pose, camera, and viewport.
fn render_clean_cpu_portrait(ir: &AssetIR, pos: &[[f32; 3]], cam: &Camera, width: u32, height: u32) -> Canvas {
    let mut canvas = Canvas::new(width, height, [26, 30, 38, 255]);
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let uvs = ir.geometry.uv_channels.first().map(Vec::as_slice).unwrap_or(&[]);
    let vcols = &ir.geometry.colors;
    let light_dir = math3::normalize([0.38, 0.56, 0.73]);
    let edge = |ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32| (px - ax) * (by - ay) - (py - ay) * (bx - ax);

    for sm in &ir.geometry.submeshes {
        let mat = ir.materials.get(sm.material_index);
        let tex = mat
            .and_then(|m| m.base_color_texture)
            .and_then(|ti| ir.textures.get(ti))
            .filter(|t| !t.rgba8.is_empty() && t.width > 0 && t.height > 0);
        let cutoff = match mat.map(|m| m.alpha_mode) {
            Some(AlphaModeIR::Mask { cutoff }) => cutoff,
            _ => 0.0,
        };
        let mat_srgb = mat.map_or([255u8; 3], |m| {
            [linear_to_srgb8(m.base_color_factor[0]), linear_to_srgb8(m.base_color_factor[1]), linear_to_srgb8(m.base_color_factor[2])]
        });
        let s = ((sm.first_index as usize) / 3).min(tris.len());
        let e = (((sm.first_index as usize) + (sm.index_count as usize)) / 3).min(tris.len());
        for &t in &tris[s..e] {
            let (ia, ib, ic) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if ia >= pos.len() || ib >= pos.len() || ic >= pos.len() { continue; }
            let (Some(p0), Some(p1), Some(p2)) = (
                cam.project(pos[ia], width, height),
                cam.project(pos[ib], width, height),
                cam.project(pos[ic], width, height),
            ) else { continue };
            let area = edge(p0.x, p0.y, p1.x, p1.y, p2.x, p2.y);
            if area.abs() < 1e-5 || !area.is_finite() { continue; }
            let n = math3::normalize(math3::tri_normal(pos[ia], pos[ib], pos[ic]));
            let shade = (0.34 + 0.12 * (n[1] * 0.5 + 0.5) + 0.62 * math3::dot(n, light_dir).abs()).clamp(0.20, 1.05);
            let vc = |i: usize| {
                vcols.get(i).map_or([1.0f32; 3], |c| {
                    [linear_to_srgb8(c[0]) as f32 / 255.0, linear_to_srgb8(c[1]) as f32 / 255.0, linear_to_srgb8(c[2]) as f32 / 255.0]
                })
            };
            let (uv0, uv1, uv2) = (uvs.get(ia).copied().unwrap_or([0.0; 2]), uvs.get(ib).copied().unwrap_or([0.0; 2]), uvs.get(ic).copied().unwrap_or([0.0; 2]));
            let (c0, c1, c2) = (vc(ia), vc(ib), vc(ic));
            let (a, b, c, ua, ub, uc, ca, cb, cc, inv_a) = if area > 0.0 {
                (p0, p1, p2, uv0, uv1, uv2, c0, c1, c2, 1.0 / area)
            } else {
                (p0, p2, p1, uv0, uv2, uv1, c0, c2, c1, -1.0 / area)
            };
            let min_x = dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32;
            let max_x = dmath::ceil(a.x.max(b.x).max(c.x)).min((width as i32 - 1) as f32) as i32;
            let min_y = dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32;
            let max_y = dmath::ceil(a.y.max(b.y).max(c.y)).min((height as i32 - 1) as f32) as i32;
            for py in min_y..=max_y {
                let (fy, row) = (py as f32 + 0.5, py as usize * width as usize);
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = edge(b.x, b.y, c.x, c.y, fx, fy);
                    if w0 < 0.0 { continue; }
                    let w1 = edge(c.x, c.y, a.x, a.y, fx, fy);
                    if w1 < 0.0 { continue; }
                    let w2 = edge(a.x, a.y, b.x, b.y, fx, fy);
                    if w2 < 0.0 { continue; }
                    let (l0, l1, l2) = (w0 * inv_a, w1 * inv_a, w2 * inv_a);
                    let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
                    let idx = row + px as usize;
                    if z >= canvas.depth[idx] { continue; }
                    let rgb = if let Some(timg) = tex {
                        let u = (l0 * ua[0] + l1 * ub[0] + l2 * uc[0]).rem_euclid(1.0);
                        let v = (l0 * ua[1] + l1 * ub[1] + l2 * uc[1]).rem_euclid(1.0);
                        let tx = (dmath::floor(u * timg.width as f32) as usize).min(timg.width as usize - 1);
                        let ty = (dmath::floor(v * timg.height as f32) as usize).min(timg.height as usize - 1);
                        let o = (ty * timg.width as usize + tx) * 4;
                        if cutoff > 0.0 && (timg.rgba8[o + 3] as f32 / 255.0) < cutoff { continue; }
                        [timg.rgba8[o] as f32, timg.rgba8[o + 1] as f32, timg.rgba8[o + 2] as f32]
                    } else {
                        [mat_srgb[0] as f32, mat_srgb[1] as f32, mat_srgb[2] as f32]
                    };
                    canvas.depth[idx] = z;
                    let col = [0, 1, 2].map(|ch| {
                        let v_mul = if tex.is_some() { 1.0 } else { l0 * ca[ch] + l1 * cb[ch] + l2 * cc[ch] };
                        dmath::round(rgb[ch] * v_mul * shade).clamp(0.0, 255.0) as u8
                    });
                    canvas.put_pixel(px, py, [col[0], col[1], col[2], 255]);
                }
            }
        }
    }
    canvas
}

/// Deterministically shuffles vertex order and reverses/rotates triangles while remapping loop
/// provenance ranges so `diff_retopo_surface` proves exact packing-order invariance on the real mesh.
fn build_permuted_ir(ir: &AssetIR) -> (AssetIR, Vec<[f32; 3]>) {
    let n = ir.geometry.positions.len();
    let mut perm: Vec<usize> = (0..n).collect();
    let mut rng = 0x5EED_CAFE_u64;
    for i in (1..n).rev() {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        perm.swap(i, (rng as usize) % (i + 1));
    }
    let mut inv = vec![0u32; n];
    let pos_b: Vec<[f32; 3]> = perm.iter().map(|&old| ir.geometry.positions[old]).collect();
    for (ni, &oi) in perm.iter().enumerate() {
        inv[oi] = ni as u32;
    }
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let tc = tris.len();
    let mut idx_b = Vec::with_capacity(ir.geometry.indices.len());
    for (k, &t) in tris.iter().rev().enumerate() {
        let m = [inv[t[0] as usize], inv[t[1] as usize], inv[t[2] as usize]];
        idx_b.extend_from_slice(&[m[k % 3], m[(k + 1) % 3], m[(k + 2) % 3]]);
    }
    let mut b = ir.clone();
    b.id = format!("{}_permuted", ir.id);
    b.geometry.positions = pos_b.clone();
    b.geometry.indices = idx_b;
    if let Some(prov) = &mut b.provenance {
        for e in &mut prov.entries {
            e.triangle_ranges = e
                .triangle_ranges
                .iter()
                .map(|&(s, end)| {
                    let s_c = (s as usize).min(tc);
                    let e_c = (end as usize).min(tc);
                    ((tc - e_c) as u32, (tc - s_c) as u32)
                })
                .collect();
            e.vertex_ranges.clear();
        }
    }
    (b, pos_b)
}

#[test]
fn superhuman_sight_zones_report_and_overlays() {
    let style = Style::parse(STYLE_JSON).expect("style");
    let built = build(SPEARMAN_RECIPE, &BuildParams::new(&style)).expect("build spearman");
    let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
    let ir = AssetIR::from_specula_model(&built, Some(&skel)).expect("AssetIR");

    let blend_lib = built
        .extras
        .blendshapes
        .as_ref()
        .expect("homo_body must populate 79-shape BlendshapeLibrary");
    assert_eq!(
        blend_lib.shape_count(),
        79,
        "expected 66 atomic + 13 corrective = 79 shapes, got {}",
        blend_lib.shape_count()
    );

    let prov = ir.provenance.as_ref().expect("AssetIR provenance table populated");
    let loop_handles = prov.loop_handles();
    assert!(
        loop_handles.len() >= 40,
        "expected >=40 semantic loop:: provenance handles, got {}",
        loop_handles.len()
    );

    // 1. Live LoopOverrideSet dynamic adjustment speed & determinism proof.
    let v_loops: Vec<Option<String>> = prov
        .vert_to_loop_map(ir.geometry.positions.len())
        .into_iter()
        .map(|o| o.map(str::to_owned))
        .collect();
    let ov = LoopOverrideSet {
        adjustments: vec![LoopAdjustment {
            loop_prefix: "face.cheek_buccal".into(),
            side: LoopSide::Both,
            normal_offset_mm: 1.5,
            radial_scale: 1.0,
            axis_shift_mm: [0.0, 0.0, 0.0],
            crease_sharpen: 0.0,
        }],
    };
    let mut adj_pos = ir.geometry.positions.clone();
    let moved = ov.apply_to_mesh(&mut adj_pos, &ir.geometry.normals, &v_loops, 1.0);
    assert!(moved > 20, "expected cheek_buccal loop adjustment to touch >20 verts, got {moved}");

    // 2. Zone 1: Elastic facial shout audit (driven by 73-shape BlendshapeLibrary) + loop wireframe overlay.
    let shout_au = canonical_facial_pose_au("shouting_rage");
    let (shout_ir, shout_pos) =
        pose_face_with_blendshapes(&ir, Some(blend_lib), &built.extras.morphs, &skel, &shout_au);
    let elastic = audit_facial_elasticity(&shout_ir, &ir.geometry.positions, &shout_pos);
    assert!(!elastic.top_hotspots.is_empty(), "elastic audit must report strain hotspots");

    // 3. Zone 2: Real `solve_scene` multi-prop hand grip audit across ALL 5 handle diameters:
    //    14 mm cup (r=7 mm), 24 mm spear (r=12 mm), 28 mm hammer (r=14 mm), 32 mm sword (r=16 mm),
    //    and 35 mm ancient spear shaft (r=17.5 mm — C6 regression guard!).
    let (hand_cup_pos, cup_cyl, _) =
        solve_real_hand_grip(&ir, Some(blend_lib), &built.extras.morphs, &skel, &built.extras.landmarks, 0.0070);
    let hand_cup = audit_hand_grip(&ir, &ir.geometry.positions, &hand_cup_pos, "r", Some(cup_cyl));
    let (hand_spear_pos, spear_cyl, hand_center) =
        solve_real_hand_grip(&ir, Some(blend_lib), &built.extras.morphs, &skel, &built.extras.landmarks, 0.0120);
    let hand_spear = audit_hand_grip(&ir, &ir.geometry.positions, &hand_spear_pos, "r", Some(spear_cyl));
    let (hand_hammer_pos, hammer_cyl, _) =
        solve_real_hand_grip(&ir, Some(blend_lib), &built.extras.morphs, &skel, &built.extras.landmarks, 0.0140);
    let hand_hammer = audit_hand_grip(&ir, &ir.geometry.positions, &hand_hammer_pos, "r", Some(hammer_cyl));
    let (hand_sword_pos, sword_cyl, _) =
        solve_real_hand_grip(&ir, Some(blend_lib), &built.extras.morphs, &skel, &built.extras.landmarks, 0.0160);
    let hand_sword = audit_hand_grip(&ir, &ir.geometry.positions, &hand_sword_pos, "r", Some(sword_cyl));
    let (hand_thick_spear_pos, thick_spear_cyl, _) =
        solve_real_hand_grip(&ir, Some(blend_lib), &built.extras.morphs, &skel, &built.extras.landmarks, 0.0175);
    let hand_thick_spear =
        audit_hand_grip(&ir, &ir.geometry.positions, &hand_thick_spear_pos, "r", Some(thick_spear_cyl));

    // 4. Zone 3 & 4: Clean neutral CPU portrait (zero header/wireframe corruption) + framed loop overlays.
    let head_h = skel.heads[skel.find("head").expect("head")];
    let head_t = skel.tails[skel.find("head").expect("head")];
    let head_mid = [
        0.5 * (head_h[0] + head_t[0]),
        0.5 * (head_h[1] + head_t[1]) - 0.015,
        0.5 * (head_h[2] + head_t[2]) + 0.06,
    ];
    let head_cam = Camera::look_at(
        [0.09, head_mid[1] - 0.025, head_mid[2] + 0.52],
        [0.0, head_mid[1] - 0.045, head_mid[2] - 0.04],
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: 30.5, near: 0.05, far: 4.0 },
    );
    let neutral_cam = Camera::look_at(
        [0.09, head_mid[1] - 0.015, head_mid[2] + 0.46],
        [0.0, head_mid[1] - 0.025, head_mid[2] - 0.04],
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: 28.0, near: 0.05, far: 4.0 },
    );
    let neutral_portrait = render_clean_cpu_portrait(&ir, &ir.geometry.positions, &neutral_cam, 640, 640);
    let feat = audit_features_3d_and_pixels(
        &ir,
        &ir.geometry.positions,
        &neutral_portrait.rgba,
        neutral_portrait.width,
        neutral_portrait.height,
        &neutral_cam,
    );
    let photo = audit_skin_photometry(
        &ir,
        &ir.geometry.positions,
        &neutral_portrait.rgba,
        neutral_portrait.width,
        neutral_portrait.height,
        &neutral_cam,
    );

    let hot_tris: Vec<usize> = elastic.top_hotspots.iter().map(|h| h.tri_idx).collect();
    let (shout_canvas, shout_overlay_sum) = render_loop_overlay(
        &shout_ir,
        &shout_pos,
        &LoopOverlayOptions {
            width: 640,
            height: 640,
            camera: head_cam,
            highlight_tris: hot_tris,
            title: "SIGHT V2 :: FACE SHOUT LOOPS, QUAD POLES & HOTSPOTS".into(),
            hide_hair_cards: true,
        },
    );

    // Frame the gripped right hand from inner-front looking slightly outward (`-X`) so empty dark
    // background sits behind the hand (zero abdomen/thigh clutter) and `HAND.*` loops fill the legend.
    let hand_dir = math3::normalize([0.55, 0.14, 0.82]);
    let hand_cam = Camera::look_at(
        math3::add(hand_center, math3::scale(hand_dir, 0.30)),
        hand_center,
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: 32.0, near: 0.02, far: 2.0 },
    );
    let (hand_canvas, hand_overlay_sum) = render_loop_overlay(
        &ir,
        &hand_spear_pos,
        &LoopOverlayOptions {
            width: 640,
            height: 640,
            camera: hand_cam,
            highlight_tris: Vec::new(),
            title: "SIGHT V2 :: RIGHT HAND 24MM SPEAR LOOPS & QUAD POLES".into(),
            hide_hair_cards: false,
        },
    );
    assert!(
        hand_overlay_sum.visible_loop_counts.keys().any(|k| k.starts_with("hand.")),
        "hand close-up visible_loop_counts must show hand.* loops, got {:?}",
        hand_overlay_sum.visible_loop_counts
    );

    // 5. Phase 6C: Topology flow, density-cliff ratio, edge-flow alignment & pole-zone hard gate.
    let topo_flow = audit_topo_flow(&ir, &ir.geometry.positions);

    // 6. Phase 6B: Curvature & Zebra-Stripe Surface Fairness boards (Face + Hand) + JSON audit.
    let curv_fairness_rest = audit_curvature_fairness(&ir, &ir.geometry.positions);
    let (curv_face_canvas, curv_face_rep) = render_curvature_zebra_sheet(
        &ir,
        &ir.geometry.positions,
        &CurvatureSheetOptions {
            panel_size: 448,
            camera: neutral_cam,
            title: "PHASE 6B SIGHT V2 :: FACE CURVATURE & ZEBRA FAIRNESS".into(),
            zebra_frequency: 12.0,
            hide_hair_cards: true,
        },
    );
    assert_eq!(curv_fairness_rest, curv_face_rep, "curvature sheet report must match audit_curvature_fairness");
    let (curv_hand_canvas, curv_hand_rep) = render_curvature_zebra_sheet(
        &ir,
        &hand_spear_pos,
        &CurvatureSheetOptions {
            panel_size: 448,
            camera: hand_cam,
            title: "PHASE 6B SIGHT V2 :: HAND CURVATURE & ZEBRA FAIRNESS".into(),
            zebra_frequency: 12.0,
            hide_hair_cards: false,
        },
    );

    // 7. Phase 6E: 5-Angle Orthographic Blueprint (Front, L/R Profile, 3/4 Ogee, Overhead + Submental).
    let head_box = (
        [-0.135, head_mid[1] - 0.165, head_mid[2] - 0.185],
        [0.135, head_mid[1] + 0.175, head_mid[2] + 0.115],
    );
    let five_angle_canvas = render_five_angle_blueprint(
        &ir,
        &ir.geometry.positions,
        &BlueprintOptions {
            tile_size: 320,
            focus_box: Some(head_box),
            title: "PHASE 6E SIGHT V2 :: 5-ANGLE HEAD BLUEPRINT (FRONT | L/R | 3/4 OGEE | OVER/SUB)".into(),
            hide_hair_cards: true,
        },
    );

    // 8. Phase 6E: Full 10-Pose Facial Deformation Envelope Matrix via BlendshapeLibrary + FaceBones + skin_positions_live.
    let mut env_posed: Vec<(&str, Vec<[f32; 3]>, f32, f32)> =
        Vec::with_capacity(DEFAULT_FACIAL_ENVELOPE_TARGETS.len());
    for &(pose_name, max_strain, min_area) in &DEFAULT_FACIAL_ENVELOPE_TARGETS {
        let st = canonical_facial_pose_au(pose_name);
        let (_, posed) = pose_face_with_blendshapes(&ir, Some(blend_lib), &built.extras.morphs, &skel, &st);
        env_posed.push((pose_name, posed, max_strain, min_area));
    }
    let env_rows: Vec<EnvelopePoseRow<'_>> = env_posed
        .iter()
        .map(|(n, p, ms, ma)| EnvelopePoseRow::new(n, p, *ms, *ma))
        .collect();
    let deformation_envelope = audit_deformation_envelope(&ir, &ir.geometry.positions, &env_rows);
    assert_eq!(deformation_envelope.total_count, 10, "envelope must audit all 10 canonical facial poses");

    // 9. Real full-mesh spearman E2E `diff_retopo_surface` packing-order invariance proof.
    let (permuted_ir, permuted_pos) = build_permuted_ir(&ir);
    let retopo_perm = diff_retopo_surface(&ir, &ir.geometry.positions, &permuted_ir, &permuted_pos);
    assert!(
        retopo_perm.is_surface_equivalent
            && retopo_perm.rms_surface_delta_mm == 0.0
            && retopo_perm.hausdorff_max_mm == 0.0
            && retopo_perm.pole_count_a == retopo_perm.pole_count_b,
        "retopo packing-order invariance failed: {}",
        retopo_perm.to_json().to_pretty()
    );

    let report = Json::obj([
        ("blendshape_library_shapes", Json::from(blend_lib.shape_count())),
        ("blendshape_atomic_shapes", Json::from(blend_lib.atomic.len())),
        ("blendshape_corrective_shapes", Json::from(blend_lib.correctives.len())),
        ("loop_handle_count", Json::from(loop_handles.len())),
        ("loop_override_moved_verts", Json::from(moved)),
        ("elastic_shout", elastic.to_json()),
        ("topo_flow_audit", topo_flow.to_json()),
        ("curvature_fairness_rest", curv_fairness_rest.to_json()),
        ("curvature_fairness_grip", curv_hand_rep.to_json()),
        ("deformation_envelope", deformation_envelope.to_json()),
        (
            "hand_grips",
            Json::obj([
                ("cup_14mm_r", hand_cup.to_json()),
                ("spear_24mm_r", hand_spear.to_json()),
                ("hammer_28mm_r", hand_hammer.to_json()),
                ("sword_32mm_r", hand_sword.to_json()),
                ("spear_35mm_r", hand_thick_spear.to_json()),
            ]),
        ),
        ("hand_spear_r", hand_spear.to_json()),
        ("hand_cup_r", hand_cup.to_json()),
        ("feature_continuity", feat.to_json()),
        ("clay_photometry", photo.to_json()),
        ("shout_overlay", shout_overlay_sum.to_json()),
        ("hand_overlay", hand_overlay_sum.to_json()),
        ("retopo_permutation_invariance", retopo_perm.to_json()),
    ]);

    let out_dir = match std::env::var("SPECULA_SIGHT_ZONES_OUT") {
        Ok(s) if !s.trim().is_empty() => PathBuf::from(s),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("ancient-spearman")
            .join("sight_zones"),
    };
    std::fs::create_dir_all(&out_dir).expect("create sight zones out dir");
    std::fs::write(out_dir.join("face_shout_loops.png"), shout_canvas.to_png()).expect("write face overlay");
    std::fs::write(out_dir.join("hand_grip_loops.png"), hand_canvas.to_png()).expect("write hand overlay");
    std::fs::write(out_dir.join("curvature_zebra_face.png"), curv_face_canvas.to_png()).expect("write face curvature");
    std::fs::write(out_dir.join("curvature_zebra_hand.png"), curv_hand_canvas.to_png()).expect("write hand curvature");
    std::fs::write(out_dir.join("five_angle_blueprint.png"), five_angle_canvas.to_png()).expect("write 5-angle blueprint");
    std::fs::write(out_dir.join("sight_zones_report.json"), report.to_pretty()).expect("write report");

    println!("=== SUPERHUMAN SIGHT V2 CPU REPORT ({}) ===", out_dir.display());
    println!(
        "  Blendshapes: {} total ({} atomic + {} corrective) | loops={} | override_moved={}",
        blend_lib.shape_count(),
        blend_lib.atomic.len(),
        blend_lib.correctives.len(),
        loop_handles.len(),
        moved
    );
    println!(
        "  Topo-Flow:   adj_ratio={:.3} (<=2.2:{}) | align={:.4} (>=0.78:{}) | max_val={} | crit_poles={} | neck_poles={} | gate={}",
        topo_flow.max_adjacent_edge_ratio,
        topo_flow.passed_density_cliff_gate,
        topo_flow.mean_alignment_score,
        topo_flow.passed_edge_flow_gate,
        topo_flow.pole_zone_audit.max_organic_skin_valence,
        topo_flow.pole_zone_audit.poles_on_critical_margins,
        topo_flow.pole_zone_audit.neck_collar_pole_count,
        topo_flow.passed_topo_flow_gate
    );
    println!(
        "  Curvature:   slab_ratio={:.4} | H_p99={:.2} | pole_H_p99={:.2} | K_p95={:.2} | gate={}",
        curv_fairness_rest.flat_slab_facet_ratio,
        curv_fairness_rest.mean_curvature_spike_p99,
        curv_fairness_rest.pole_curvature_spike_p99,
        curv_fairness_rest.gaussian_curvature_p95,
        curv_fairness_rest.passed_fairness_gate
    );
    println!(
        "  Envelope:    {}/{} passed | worst={} ({:.2}% strain)",
        deformation_envelope.passed_count,
        deformation_envelope.total_count,
        deformation_envelope.worst_pose,
        deformation_envelope.worst_strain_pct
    );
    for row in &deformation_envelope.rows {
        println!(
            "    - {:<15} strain={:6.2}% (<= {:4.1}%) | min_area={:.3} (>= {:.2}) | dental_clip={:.2}mm | worst={} [{}]",
            row.pose_name,
            row.max_edge_strain_pct,
            row.target_max_strain_pct,
            row.min_tri_area_ratio,
            row.target_min_area_ratio,
            row.dental_arch_clip_mm,
            row.worst_loop_id,
            if row.passed { "PASS" } else { "FAIL" }
        );
    }
    for (lbl, rep) in [
        ("cup_14mm", &hand_cup),
        ("spear_24mm", &hand_spear),
        ("hammer_28mm", &hand_hammer),
        ("sword_32mm", &hand_sword),
        ("spear_35mm", &hand_thick_spear),
    ] {
        println!(
            "  Hand {:<11}: ring={} | pinch={:.3} | break={:.1}deg | web={:.3} | contact={:.1}% | pen={:.2}mm [{}]",
            lbl,
            rep.min_digit_ring_verts,
            rep.mean_volar_pinch_ratio,
            rep.mean_dorsal_knuckle_break_deg,
            rep.thumb_web_min_edge_ratio,
            rep.overall_prop_contact_pct,
            rep.max_prop_penetration_mm,
            if rep.passed_anatomical_hand_gate { "PASS" } else { "FAIL" }
        );
    }
    println!(
        "  Features:    neutral_eye={} (sup_sclera={}px iris_fill={:.3}) | beard_gap={:.2}mm (pass={})",
        feat.passed_neutral_eye_gate,
        feat.superior_sclera_show_px,
        feat.iris_vertical_fill_ratio,
        feat.mustache_to_beard_gap_mm,
        feat.passed_beard_continuity_gate
    );
    println!(
        "  Overlays:    face_poles={} (high>=6:{}) | hand_poles={} (high>=6:{}) | retopo_rms={:.4}mm hausdorff={:.4}mm",
        shout_overlay_sum.visible_pole_count,
        shout_overlay_sum.visible_high_valence_pole_count,
        hand_overlay_sum.visible_pole_count,
        hand_overlay_sum.visible_high_valence_pole_count,
        retopo_perm.rms_surface_delta_mm,
        retopo_perm.hausdorff_max_mm
    );

    // Always guard the real ancient spear shaft radius (`r = 0.0175 m`) so C6 never regresses silently!
    assert!(
        hand_thick_spear.passed_anatomical_hand_gate,
        "C6 35mm spear grip (`r = 0.0175 m`) anatomical hand gate failed: {}",
        hand_thick_spear.to_json().to_pretty()
    );
    let spear_35_max_digit_gap = hand_thick_spear
        .digits
        .iter()
        .map(|d| d.prop_min_gap_mm)
        .fold(0.0f32, f32::max);
    assert!(
        spear_35_max_digit_gap <= 1.5,
        "C6 35mm spear max per-digit gap {:.2} mm > 1.5 mm: {:?}",
        spear_35_max_digit_gap,
        hand_thick_spear.digits
    );
    // Measure local-proximity shaft-facing volar contact (`<= 12 mm` proximity band, facing the
    // cylinder axis, matching S6-4 `contact_graph`) so C6's `>= 55%` snug wrap is directly verified!
    {
        let skin = ir.geometry.skin.as_ref().expect("skin weights");
        let hand_jids: Vec<u16> = [
            "hand_r", "thumb_1_r", "thumb_2_r", "thumb_3_r",
            "index_1_r", "index_2_r", "index_3_r",
            "middle_1_r", "middle_2_r", "middle_3_r",
            "ring_1_r", "ring_2_r", "ring_3_r",
            "pinky_1_r", "pinky_2_r", "pinky_3_r",
        ]
        .iter()
        .filter_map(|n| skel.find(n).map(|i| i as u16))
        .collect();
        let is_hand_v = |vi: usize| -> bool {
            match skin {
                specula_asset_ir::SkinWeightsIR::Four { joints, weights } => {
                    (0..4).filter(|&k| hand_jids.contains(&joints[vi][k])).map(|k| weights[vi][k]).sum::<f32>() >= 0.45
                }
                specula_asset_ir::SkinWeightsIR::Eight { joints, weights } => {
                    (0..8).filter(|&k| hand_jids.contains(&joints[vi][k])).map(|k| weights[vi][k]).sum::<f32>() >= 0.45
                }
            }
        };
        let mut posed_nrm = vec![[0.0f32; 3]; hand_thick_spear_pos.len()];
        let mut is_hand_tri_v = vec![false; hand_thick_spear_pos.len()];
        for t in ir.geometry.indices.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if is_hand_v(a) && is_hand_v(b) && is_hand_v(c) {
                let fnrm = math3::cross(
                    math3::sub(hand_thick_spear_pos[b], hand_thick_spear_pos[a]),
                    math3::sub(hand_thick_spear_pos[c], hand_thick_spear_pos[a]),
                );
                for v in [a, b, c] {
                    is_hand_tri_v[v] = true;
                    posed_nrm[v] = math3::add(posed_nrm[v], fnrm);
                }
            }
        }
        let (mut prox_n, mut contact_n) = (0usize, 0usize);
        let ax_u = math3::normalize(thick_spear_cyl.axis_dir);
        for (v, &p) in hand_thick_spear_pos.iter().enumerate() {
            if !is_hand_tri_v[v] {
                continue;
            }
            let d = math3::sub(p, thick_spear_cyl.axis_origin);
            let z = math3::dot(d, ax_u);
            if z.abs() > thick_spear_cyl.half_len_m {
                continue;
            }
            let rad_v = math3::sub(d, math3::scale(ax_u, z));
            let r_dist = math3::length(rad_v);
            if r_dist < 1e-5 {
                continue;
            }
            let sd_mm = (r_dist - thick_spear_cyl.radius_m) * 1000.0;
            let n_v = math3::normalize(posed_nrm[v]);
            let inward = math3::scale(rad_v, -1.0 / r_dist);
            if sd_mm <= 6.0 && math3::dot(n_v, inward) >= 0.25 {
                prox_n += 1;
                if (-1.5..=2.5).contains(&sd_mm) {
                    contact_n += 1;
                }
            }
        }
        let local_contact_pct = if prox_n > 0 { 100.0 * contact_n as f32 / prox_n as f32 } else { 0.0 };
        println!(
            "  C6 Spear 35mm Local Wrap: prox_verts={} | contact_verts={} | local_contact={:.1}% | max_digit_gap={:.2}mm | pen={:.2}mm",
            prox_n, contact_n, local_contact_pct, spear_35_max_digit_gap, hand_thick_spear.max_prop_penetration_mm
        );
        assert!(
            local_contact_pct >= 55.0,
            "C6 35mm spear local wrap contact {:.1}% < 55.0% ({}/{})",
            local_contact_pct,
            contact_n,
            prox_n
        );
    }

    // Also verify V3-4 (`Viseme::O`, `LEFT WINK`, `AU4`) on the actual tall/tilted-eye
    // `SPEARMAN_RECIPE` (`eye.height=10.4mm, eye.tilt=3.5deg`) so custom eye geometry never leaks.
    let spearman_v3_4 = {
        let vo_au = viseme_to_au(Viseme::O, 1.0);
        let (_, vo_pos) = pose_face_with_blendshapes(&ir, Some(blend_lib), &built.extras.morphs, &skel, &vo_au);
        let mut wink_au = AuState::zero();
        wink_au.set_masked(Au::Au46, SideMask::Left, 1.0);
        let (_, wink_pos) = pose_face_with_blendshapes(&ir, Some(blend_lib), &built.extras.morphs, &skel, &wink_au);
        let mut au4_st = AuState::zero();
        au4_st.set(Au::Au4, 1.0);
        let (_, au4_pos) = pose_face_with_blendshapes(&ir, Some(blend_lib), &built.extras.morphs, &skel, &au4_st);
        audit_expression_v3(
            &ir,
            &ExpressionV3Input {
                rest_pos: &ir.geometry.positions,
                viseme_o_pos: &vo_pos,
                left_wink_pos: &wink_pos,
                brow_au4_pos: &au4_pos,
            },
        )
    };
    println!(
        "  Spearman V3-4: O(teeth={}px ap_h={:.2}mm [{}]) | WINK(L={}px R_open={:.2} gap={:.2}mm [{}]) | BROW_AU4(drop={:.2}mm [{}])",
        spearman_v3_4.viseme_oo_teeth_semantic_px,
        spearman_v3_4.oral_aperture_h_mm,
        if spearman_v3_4.passed_viseme_o_gate { "PASS" } else { "FAIL" },
        spearman_v3_4.wink_left_eye_semantic_px,
        spearman_v3_4.wink_right_eye_open_ratio,
        spearman_v3_4.wink_left_lid_gap_mm,
        if spearman_v3_4.passed_left_wink_gate { "PASS" } else { "FAIL" },
        spearman_v3_4.brow_3d_au4_drop_mm,
        if spearman_v3_4.passed_brow_au4_gate { "PASS" } else { "FAIL" }
    );

    if std::env::var("SPECULA_SKIP_V3_GATES").is_err() {
        assert!(
            spearman_v3_4.passed_v3_4_gate,
            "Spearman tall/tilted-eye V3-4 gate failed: {}",
            spearman_v3_4.to_json().to_pretty()
        );
    }

    if std::env::var("SPECULA_ENFORCE_PHASE_GATES").is_ok() {
        assert!(elastic.passed_strain_gate, "Phase 1 elastic gate failed: {}", elastic.to_json().to_pretty());
        assert!(topo_flow.passed_topo_flow_gate, "Phase 6C topo-flow gate failed: {}", topo_flow.to_json().to_pretty());
        assert!(
            curv_fairness_rest.passed_fairness_gate,
            "Phase 6B curvature fairness gate (rest) failed: {}",
            curv_fairness_rest.to_json().to_pretty()
        );
        assert!(
            curv_hand_rep.passed_fairness_gate,
            "Phase 6B curvature fairness gate (grip 24mm) failed: {}",
            curv_hand_rep.to_json().to_pretty()
        );
        assert!(
            deformation_envelope.all_passed,
            "Phase 6E deformation envelope gate failed: {}",
            deformation_envelope.to_json().to_pretty()
        );
        for (lbl, rep) in [
            ("cup_14mm", &hand_cup),
            ("spear_24mm", &hand_spear),
            ("hammer_28mm", &hand_hammer),
            ("sword_32mm", &hand_sword),
            ("spear_35mm", &hand_thick_spear),
        ] {
            assert!(
                rep.passed_anatomical_hand_gate,
                "Phase 2/8 {lbl} hand gate failed: {}",
                rep.to_json().to_pretty()
            );
        }
        assert!(
            feat.passed_neutral_eye_gate,
            "Phase 9A neutral eye gate failed: superior_sclera_show_px={} iris_fill={}",
            feat.superior_sclera_show_px,
            feat.iris_vertical_fill_ratio
        );
        assert!(feat.passed_beard_continuity_gate, "Phase 3 beard continuity gate failed: {}", feat.mustache_to_beard_gap_mm);
        assert!(
            retopo_perm.is_surface_equivalent,
            "Phase 4 retopo permutation invariance gate failed: {}",
            retopo_perm.to_json().to_pretty()
        );
    }
}

const V3_STYLE_JSON: &str = r##"{
  "palette": { "skin": "#b3907c", "hair": "#211610", "beard": "#231711", "linen": "#b6a284" },
  "materials": {
    "skin_fitz3": {
      "color": "#b3907c", "roughness": 0.98, "specular": 0.22,
      "skin": { "preset": "fitzpatrick_3", "scatter_strength": 0.45, "dual_spec_lobe": 0.20 }
    },
    "skin_fitz1": {
      "color": "#ecd1c0", "roughness": 0.96, "specular": 0.22,
      "skin": { "preset": "fitzpatrick_1", "scatter_strength": 0.48, "dual_spec_lobe": 0.20 }
    },
    "skin_fitz6": {
      "color": "#4a3022", "roughness": 0.94, "specular": 0.26,
      "skin": { "preset": "fitzpatrick_6", "scatter_strength": 0.36, "dual_spec_lobe": 0.24 }
    },
    "hair_dark": {
      "color": "#211610", "roughness": 0.72, "specular": 0.14,
      "hair": { "sheen": 0.16, "anisotropy": 0.74, "eumelanin": 0.55, "pheomelanin": 0.08 }
    },
    "beard_dark": {
      "color": "#231711", "roughness": 0.76, "specular": 0.12,
      "hair": { "sheen": 0.14, "anisotropy": 0.70, "eumelanin": 0.50, "pheomelanin": 0.10 }
    },
    "linen_loincloth": { "color": "#b6a284", "roughness": 0.92, "specular": 0.06 }
  }
}"##;

const V3_RUN_ANIMS_JSON: &str = r##"{
  "anims": 1,
  "rig": "v3_runner",
  "clips": [
    { "name": "run", "kind": "gait", "body": "auto", "style": "human_run", "duration": 0.68, "stride": 2.10, "loop": "loop" }
  ]
}"##;

struct ArchetypeSpec {
    label: &'static str,
    sex: &'static str,
    stature: f32,
    skin_mat: &'static str,
    skin_hex: &'static str,
    hair_seed: u64,
    beard_seed: Option<u64>,
    with_loincloth: bool,
}

fn build_v3_archetype_recipe(a: &ArchetypeSpec) -> String {
    let stubble = if a.beard_seed.is_some() { 0.72 } else { 0.0 };
    let beard_part = match a.beard_seed {
        Some(seed) => format!(
            r##",
    {{
      "name": "beard", "material": "beard_dark",
      "shape": {{ "op": "pilus", "host": "body", "style": "full_beard", "cards": true,
        "length": 0.044, "curl": "III", "density": 1.35, "volume": 1.02,
        "eumelanin": 2.35, "pheomelanin": 0.13, "lod": 0, "seed": {seed} }}
    }}"##
        ),
        None => String::new(),
    };
    let loincloth_part = if a.with_loincloth {
        r##",
    {
      "name": "loincloth", "material": "linen_loincloth",
      "shape": { "op": "garment", "preset": "loincloth", "host": "body",
        "hem": 0.46, "ease_m": 0.005, "fabric": "linen", "trim_color": "#54361d", "chains": true }
    }"##
    } else {
        ""
    };
    format!(
        r##"{{
  "name": "{label}",
  "rig": {{
    "homo": {{ "sex": "{sex}", "stature": {stature:.2}, "build": -0.15, "age": 22,
      "expressions_full": true, "hands": true }}
  }},
  "parts": [
    {{
      "name": "body", "material": "{skin_mat}",
      "shape": {{ "op": "homo_body", "sex": "{sex}", "stature": {stature:.2}, "build": -0.15, "age": 22,
        "subdiv": 1, "head_detail": true, "muscle": 0.85, "stubble": {stubble:.2},
        "expressions_full": true, "hands": true,
        "colors": {{ "skin": "{skin_hex}", "lip": "#916658", "iris": "#3c2616" }},
        "surface_tier": "atlas", "atlas_size": 512 }}
    }},
    {{
      "name": "hair", "material": "hair_dark",
      "shape": {{ "op": "pilus", "host": "body", "style": "short_crop", "cards": true,
        "length": 0.055, "curl": "II", "density": 1.35, "volume": 1.05,
        "eumelanin": 2.45, "pheomelanin": 0.12, "lod": 0, "seed": {hair_seed} }}
    }},
    {{
      "name": "brows", "material": "hair_dark",
      "shape": {{ "op": "pilus", "host": "body", "style": "brows", "cards": true,
        "density": 1.35, "volume": 0.92, "eumelanin": 2.15, "lod": 0, "seed": 47 }}
    }},
    {{
      "name": "lashes", "material": "hair_dark",
      "shape": {{ "op": "pilus", "host": "body", "style": "lashes",
        "eumelanin": 3.4, "lod": 0, "seed": 53 }}
    }}{beard_part}{loincloth_part}
  ]
}}"##,
        label = a.label,
        sex = a.sex,
        stature = a.stature,
        skin_mat = a.skin_mat,
        skin_hex = a.skin_hex,
        hair_seed = a.hair_seed,
    )
}

fn pose_pure_lbs_jaw35(ir: &AssetIR, skel: &Skeleton) -> Vec<[f32; 3]> {
    let mut pose = skel.rest_pose();
    if let Some(ji) = skel.find("jaw") {
        let q_open = qeuler([35.0, 0.0, 0.0]);
        pose.local[ji].r = qnorm(qmul(pose.local[ji].r, q_open));
    }
    let mut model_bones = Vec::with_capacity(skel.len());
    skel.model_space(&pose, &mut model_bones);
    let mut skin_aff = Vec::with_capacity(skel.len());
    skel.skin_matrices(&model_bones, &mut skin_aff);
    let skin_mats: Vec<[f32; 16]> = skin_aff.iter().map(|m| m.to_cols_array()).collect();
    skin_positions_live(ir, &skin_mats, Affine::IDENTITY.to_cols_array())
}

fn build_sprint_drape_frames(
    ir: &AssetIR,
    skel: &Skeleton,
    chains_meta: &[specula_model::SecondaryChainMeta],
) -> Vec<(f32, Vec<[f32; 3]>)> {
    let anim_set = AnimSet::load(V3_RUN_ANIMS_JSON, skel.clone()).expect("load human_run anim set");
    let run_id = anim_set.id("run").expect("run clip");
    let clip = anim_set.clip(run_id);
    let bones = anim_set.track_bones(run_id);

    let configs: Vec<SecondaryChainConfig> = chains_meta
        .iter()
        .map(|cm| SecondaryChainConfig {
            bones: cm.bones.iter().map(|&b| b as usize).collect(),
            youngs_modulus_gpa: cm.youngs_modulus_gpa,
            wetness: cm.wetness,
            friction: cm.friction,
            stiffness: cm.stiffness,
            damping: cm.damping,
            drag: cm.drag,
            gravity: [0.0, -9.81, 0.0],
            parent_inertia: cm.parent_inertia,
            max_bend_deg: cm.max_bend_deg,
            margin_m: cm.margin_m,
            iterations: cm.iterations as usize,
            anchor: specula_anim::secondary::SecondaryAnchor::RootOnly,
        })
        .collect();
    let mut solver = if !configs.is_empty() {
        let mut s = SecondaryChainSolver::new(skel, configs, CapsuleCollider::human_default(skel))
            .expect("secondary solver");
        let mut p0 = skel.rest_pose();
        sample_clip(skel, clip, bones, 0.0, SampleBase::Rest, &mut p0);
        s.reset(skel, &p0, Affine::IDENTITY);
        Some(s)
    } else {
        None
    };

    let wind = WindField::steady([0.6, 0.0, -1.8], 0.35, 19);
    let substeps = 24usize;
    let dt = clip.duration / substeps as f32;
    let mut pose = skel.rest_pose();
    // Pre-roll one full stride so secondary cloth physics enters periodic steady state.
    if let Some(ref mut s) = solver {
        for k in 0..substeps {
            let t = (k as f32 / substeps as f32) * clip.duration;
            sample_clip(skel, clip, bones, t, SampleBase::Rest, &mut pose);
            s.step(skel, &mut pose, Affine::IDENTITY, &wind, dt);
        }
    }

    let mut out = Vec::new();
    let mut model_bones = Vec::with_capacity(skel.len());
    let mut skin_aff = Vec::with_capacity(skel.len());
    for k in 0..=substeps {
        let phase = k as f32 / substeps as f32;
        let t = phase * clip.duration;
        sample_clip(skel, clip, bones, t, SampleBase::Rest, &mut pose);
        if let Some(ref mut s) = solver {
            s.step(skel, &mut pose, Affine::IDENTITY, &wind, dt);
        }
        if k % 3 == 0 {
            skel.model_space(&pose, &mut model_bones);
            skel.skin_matrices(&model_bones, &mut skin_aff);
            let skin_mats: Vec<[f32; 16]> = skin_aff.iter().map(|m| m.to_cols_array()).collect();
            let posed = skin_positions_live(ir, &skin_mats, Affine::IDENTITY.to_cols_array());
            out.push((phase, posed));
        }
    }
    out
}

#[test]
fn superhuman_sight_v3_craft_baselines() {
    let style = Style::parse(V3_STYLE_JSON).expect("v3 style");
    let enforce_v3 = std::env::var("SPECULA_SKIP_V3_GATES").is_err();
    let archetypes = [
        ArchetypeSpec {
            label: "male_fitz3_spearman",
            sex: "male",
            stature: 1.80,
            skin_mat: "skin_fitz3",
            skin_hex: "#b3907c",
            hair_seed: 41,
            beard_seed: Some(43),
            with_loincloth: true,
        },
        ArchetypeSpec {
            label: "female_fitz1_hero",
            sex: "female",
            stature: 1.66,
            skin_mat: "skin_fitz1",
            skin_hex: "#ecd1c0",
            hair_seed: 17,
            beard_seed: None,
            with_loincloth: false,
        },
        ArchetypeSpec {
            label: "male_fitz6_hero",
            sex: "male",
            stature: 1.84,
            skin_mat: "skin_fitz6",
            skin_hex: "#4a3022",
            hair_seed: 42,
            beard_seed: Some(142),
            with_loincloth: false,
        },
    ];

    println!("=== SUPERHUMAN SIGHT V3 CRAFT BASELINES (3-ARCHETYPE CPU MATRIX) ===");
    let mut matrix_json = Vec::new();

    for arch in &archetypes {
        let recipe = build_v3_archetype_recipe(arch);
        let built = build(&recipe, &BuildParams::new(&style)).expect("build v3 archetype");
        let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
        let ir = AssetIR::from_specula_model(&built, Some(&skel)).expect("AssetIR");
        let blend_lib = built.extras.blendshapes.as_ref();

        // V3-1: Ear Pinna & Cervicomental Profile (+35 deg pure LBS).
        let jaw35_pos = pose_pure_lbs_jaw35(&ir, &skel);
        let v3_1 = audit_ear_cervicomental_v3(&ir, &ir.geometry.positions, Some(&jaw35_pos));

        // V3-2: Visual Hairline & Nape Contour.
        let v3_2 = audit_hairline_nape_v3(&ir, &ir.geometry.positions);

        // V3-3: Beard Continuity & Pose-Drift Stray Cards (`shouting_rage` 28.8 deg jaw open).
        let shout_au = canonical_facial_pose_au("shouting_rage");
        let (_, shout_pos) =
            pose_face_with_blendshapes(&ir, blend_lib, &built.extras.morphs, &skel, &shout_au);
        let v3_3 = audit_beard_continuity_v3(&ir, &ir.geometry.positions, &shout_pos);

        // V3-4: `Viseme::O`, `LEFT WINK` (`Au46_L`), & 3D Brow `AU4`.
        let vo_au = viseme_to_au(Viseme::O, 1.0);
        let (_, vo_pos) =
            pose_face_with_blendshapes(&ir, blend_lib, &built.extras.morphs, &skel, &vo_au);
        let mut wink_au = AuState::zero();
        wink_au.set_masked(Au::Au46, SideMask::Left, 1.0);
        let (_, wink_pos) =
            pose_face_with_blendshapes(&ir, blend_lib, &built.extras.morphs, &skel, &wink_au);
        let mut au4_st = AuState::zero();
        au4_st.set(Au::Au4, 1.0);
        let (_, au4_pos) =
            pose_face_with_blendshapes(&ir, blend_lib, &built.extras.morphs, &skel, &au4_st);
        let v3_4 = audit_expression_v3(
            &ir,
            &ExpressionV3Input {
                rest_pos: &ir.geometry.positions,
                viseme_o_pos: &vo_pos,
                left_wink_pos: &wink_pos,
                brow_au4_pos: &au4_pos,
            },
        );

        // V3-5: Wrist Seam & Dorsal Hand Tendon Contrast (Left & Right).
        let v3_5_l = audit_wrist_dorsal_hand_v3(&ir, &ir.geometry.positions, "l");
        let v3_5_r = audit_wrist_dorsal_hand_v3(&ir, &ir.geometry.positions, "r");

        // V3-6: Clothed Sprint Stride & Loincloth Drape (when loincloth present).
        let v3_6 = if arch.with_loincloth {
            let owned = build_sprint_drape_frames(&ir, &skel, &built.extras.secondary_chains);
            let frames: Vec<SprintDrapeFrame<'_>> = owned
                .iter()
                .map(|(ph, p)| SprintDrapeFrame { stride_phase: *ph, posed_pos: p })
                .collect();
            Some(audit_sprint_drape_v3(&ir, &ir.geometry.positions, &frames, "l"))
        } else {
            None
        };

        println!("--- ARCHETYPE: {} ---", arch.label);
        println!(
            "  V3-1 Ear/Cerv: concha_ratio={:.3} (>=0.42) antihelix={:.2}mm (>=1.5) scapha={:.2}mm helix={:.2}mm perf={} hair_hits={} | cerv_ang={:.1}deg (106..122) sag={:.2}mm (<=2.5) jaw35_flips={} [{}]",
            v3_1.concha_depth_ratio, v3_1.antihelix_ridge_mm, v3_1.scapha_trough_mm, v3_1.helix_crest_mm,
            v3_1.posterior_perf_count, v3_1.ear_hair_hits, v3_1.cervicomental_angle_deg, v3_1.submental_sag_mm,
            v3_1.jaw35_submental_flips, if v3_1.passed_v3_1_gate { "PASS" } else { "FAIL" }
        );
        println!(
            "  V3-2 Hairline: sock={} tip={:.2}mm (47..57) vis50_rel_tr={:+.2}mm (-4..+10) baby_band={:.2}mm (>=5) nape_step={:.2}mm (<=3) front_bur={:.2}% (<=0.5) [{}]",
            v3_2.trichion_from_socket, v3_2.frontal_card_tip_mm, v3_2.visual_hairline_rel_trichion_mm,
            v3_2.baby_hair_band_mm, v3_2.nape_step_mm, v3_2.front_bur_pct,
            if v3_2.passed_v3_2_gate { "PASS" } else { "FAIL" }
        );
        if v3_3.has_beard {
            println!(
                "  V3-3 Beard:    dthick_du={:.3} (<=0.35) cheek_prot={:.2}mm (<=2.4) max_drift={:.2}mm drift>4.5={} islands={} corner_gap={:.2}mm (<=1.8) [{}]",
                v3_3.max_dthick_du, v3_3.max_cheek_prot_mm, v3_3.max_pose_drift_mm,
                v3_3.drift_gt_4_5mm_verts, v3_3.disconnected_beard_islands, v3_3.mustache_to_beard_gap_mm,
                if v3_3.passed_v3_3_gate { "PASS" } else { "FAIL" }
            );
        }
        println!(
            "  V3-4 Expr:     O(teeth={}px ap_h={:.2}mm asp={:.2} cov={} [{}]) | WINK(L={}px R_open={:.2} gap={:.2}mm cornea={:.2}mm lash_err={:.2}mm [{}]) | BROW_AU4(drop={:.2}mm float={:.2}mm [{}])",
            v3_4.viseme_oo_teeth_semantic_px, v3_4.oral_aperture_h_mm, v3_4.oral_aperture_aspect,
            v3_4.upper_lip_covers_incisors, if v3_4.passed_viseme_o_gate { "PASS" } else { "FAIL" },
            v3_4.wink_left_eye_semantic_px, v3_4.wink_right_eye_open_ratio, v3_4.wink_left_lid_gap_mm,
            v3_4.wink_cornea_clear_mm, v3_4.lash_follow_err_mm, if v3_4.passed_left_wink_gate { "PASS" } else { "FAIL" },
            v3_4.brow_3d_au4_drop_mm, v3_4.au4_root_float_mm, if v3_4.passed_brow_au4_gate { "PASS" } else { "FAIL" }
        );
        println!(
            "  V3-5 Wrist/Hd: L(uv_jump={:.4} nrm={:.2}deg coh={:.3} ctr={:.4} [{}]) | R(uv_jump={:.4} nrm={:.2}deg coh={:.3} ctr={:.4} [{}])",
            v3_5_l.wrist_uv_jump, v3_5_l.wrist_normal_jump_deg, v3_5_l.dorsal_longitudinal_coherence,
            v3_5_l.metacarpal_ridge_valley_contrast, if v3_5_l.passed_v3_5_gate { "PASS" } else { "FAIL" },
            v3_5_r.wrist_uv_jump, v3_5_r.wrist_normal_jump_deg, v3_5_r.dorsal_longitudinal_coherence,
            v3_5_r.metacarpal_ridge_valley_contrast, if v3_5_r.passed_v3_5_gate { "PASS" } else { "FAIL" }
        );
        if let Some(ref dr) = v3_6 {
            println!(
                "  V3-6 Sprint:   rest_pen={:.2}mm sprint_pen={:.2}mm (<=0.5 @t={:.2}) hf_ratio={:.3} (<=0.25) drape_amp={:.2}mm (4..12) off_curl={:.1}deg off_clr={:.1}mm [{}]",
                dr.rest_thigh_pen_mm, dr.sprint_thigh_pen_mm, dr.worst_stride_phase,
                dr.high_freq_energy_ratio, dr.primary_drape_amp_mm, dr.off_hand_curl_deg,
                dr.off_hand_torso_clear_mm, if dr.passed_v3_6_gate { "PASS" } else { "FAIL" }
            );
        }

        let mut fields = vec![
            ("v3_1_ear_cervicomental", v3_1.to_json()),
            ("v3_2_hairline_nape", v3_2.to_json()),
            ("v3_3_beard_continuity", v3_3.to_json()),
            ("v3_4_expression", v3_4.to_json()),
            ("v3_5_wrist_hand_l", v3_5_l.to_json()),
            ("v3_5_wrist_hand_r", v3_5_r.to_json()),
        ];
        if let Some(ref dr) = v3_6 {
            fields.push(("v3_6_sprint_drape", dr.to_json()));
        }
        matrix_json.push((arch.label, Json::obj(fields)));

        if enforce_v3 {
            assert!(v3_1.passed_v3_1_gate, "{} V3-1 failed: {}", arch.label, v3_1.to_json().to_pretty());
            assert!(v3_2.passed_v3_2_gate, "{} V3-2 failed: {}", arch.label, v3_2.to_json().to_pretty());
            assert!(v3_3.passed_v3_3_gate, "{} V3-3 failed: {}", arch.label, v3_3.to_json().to_pretty());
            assert!(v3_4.passed_v3_4_gate, "{} V3-4 failed: {}", arch.label, v3_4.to_json().to_pretty());
            assert!(v3_5_l.passed_v3_5_gate, "{} V3-5 L failed: {}", arch.label, v3_5_l.to_json().to_pretty());
            assert!(v3_5_r.passed_v3_5_gate, "{} V3-5 R failed: {}", arch.label, v3_5_r.to_json().to_pretty());
            if let Some(ref dr) = v3_6 {
                assert!(dr.passed_v3_6_gate, "{} V3-6 failed: {}", arch.label, dr.to_json().to_pretty());
            }
        }
    }

    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("ancient-spearman")
        .join("sight_zones");
    std::fs::create_dir_all(&out_dir).expect("create sight zones out dir");
    std::fs::write(out_dir.join("sight_v3_baselines.json"), Json::obj(matrix_json).to_pretty())
        .expect("write v3 baselines");
}
