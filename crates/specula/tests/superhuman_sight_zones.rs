#![forbid(unsafe_code)]

//! Fast per-zone Phase 0 Superhuman Sight diagnostic runner (~5–10s CPU-only, zero GPU needed).
//!
//! Verifies end-to-end semantic loop provenance (`loop::*`), live loop-space dynamic adjustment
//! (`LoopOverrideSet`), elastic facial strain & buccal recruitment (`audit_facial_elasticity`),
//! real `solve_scene` multi-prop hand grip (`audit_hand_grip`), clean neutral-portrait feature
//! continuity (`audit_features_3d_and_pixels`) & skin photometry (`audit_skin_photometry`),
//! real 85k-vert packing-order invariance (`diff_retopo_surface`), and color-coded visible-frustum
//! loop & hotspot wireframe overlays (`render_loop_overlay`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use specula_anim::facial::{preset_au, Au, FaceBones};
use specula_anim::interact::{solve_scene, GripKind, HandSide, InteractActor, InteractionContract};
use specula_anim::math::Affine;
use specula_anim::secondary::WindField;
use specula_anim::Skeleton;
use specula_asset_ir::{linear_to_srgb8, AlphaModeIR, AssetIR};
use specula_core::{dmath, Json};
use specula_model::homo::loop_control::{LoopAdjustment, LoopOverrideSet, LoopSide};
use specula_model::math3;
use specula_model::recipe::{build, BuildParams};
use specula_model::style::Style;
use specula_model::ModelLandmark;
use specula_sight::geom::{skin_positions, skin_positions_live};
use specula_sight::{
    audit_facial_elasticity, audit_features_3d_and_pixels, audit_hand_grip, audit_skin_photometry,
    diff_retopo_surface, render_loop_overlay, Camera, Canvas, CylinderHandle, JointOverride,
    LoopOverlayOptions, PoseSpec, Projection,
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

fn build_shout_pose(
    ir: &AssetIR,
    morphs: &[specula_model::morph::MorphTarget],
    skel: &Skeleton,
) -> (AssetIR, Vec<[f32; 3]>) {
    let fb = FaceBones::of(skel);
    let mut st = preset_au("angry").expect("angry preset");
    st.set(Au::Au17, 0.55);
    st.set(Au::Au23, 0.0);
    st.set(Au::Au24, 0.0);
    st.set(Au::Au10, 1.0);
    st.set(Au::Au16, 1.0);
    st.set(Au::Au20, 0.95);
    st.set(Au::Au25, 1.0);
    st.set(Au::Au26, 0.75);
    st.set(Au::Au27, 1.0);
    st.clamp_all();

    let mut morphed = ir.clone();
    let mw = specula_anim::facial::solve_morph_weights(&st);
    let mut wmap = BTreeMap::new();
    for (i, &name) in specula_model::morph::FACS_MORPH_NAMES.iter().enumerate() {
        if mw[i] > 1e-4 {
            wmap.insert(name.to_owned(), mw[i]);
        }
    }
    let mut nrms = morphed.geometry.normals.clone();
    specula_model::morph::apply_morphs(morphs, &wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    morphed.geometry.normals = nrms;

    let mut pose = PoseSpec { name: "shouting_rage".into(), overrides: BTreeMap::new() };
    let mut deltas = Vec::new();
    fb.solve(&st, None, &mut deltas);
    for d in deltas {
        if let Some(name) = skel.names.get(d.bone) {
            pose.overrides.insert(
                name.clone(),
                JointOverride { translation: d.mov, rotation_euler_deg: d.rot_deg, scale: d.scale },
            );
        }
    }
    let posed = skin_positions(&morphed, &pose);
    (morphed, posed)
}

fn solve_real_hand_grip(
    ir: &AssetIR,
    morphs: &[specula_model::morph::MorphTarget],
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

    // Mirror live engine `models.rs` by enabling contact-side volar pad flattening (`grip_pad_r`)
    // before linear blend skinning.
    let mut morphed = ir.clone();
    let mut wmap = BTreeMap::new();
    wmap.insert("grip_pad_r".to_owned(), 1.0f32);
    let mut nrms = morphed.geometry.normals.clone();
    specula_model::morph::apply_morphs(morphs, &wmap, &mut morphed.geometry.positions, Some(&mut nrms));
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

    // 2. Zone 1: Elastic facial shout audit + loop wireframe overlay.
    let (shout_ir, shout_pos) = build_shout_pose(&ir, &built.extras.morphs, &skel);
    let elastic = audit_facial_elasticity(&shout_ir, &ir.geometry.positions, &shout_pos);
    assert!(!elastic.top_hotspots.is_empty(), "elastic audit must report strain hotspots");

    // 3. Zone 2: Real `solve_scene` multi-prop hand grip audit across spear (17.5 mm) & cup (7 mm).
    let (hand_spear_pos, spear_cyl, hand_center) =
        solve_real_hand_grip(&ir, &built.extras.morphs, &skel, &built.extras.landmarks, 0.0175);
    let hand_spear = audit_hand_grip(&ir, &ir.geometry.positions, &hand_spear_pos, "r", Some(spear_cyl));
    let (hand_cup_pos, cup_cyl, _) =
        solve_real_hand_grip(&ir, &built.extras.morphs, &skel, &built.extras.landmarks, 0.0070);
    let hand_cup = audit_hand_grip(&ir, &ir.geometry.positions, &hand_cup_pos, "r", Some(cup_cyl));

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
            title: "PHASE 0 SIGHT :: FACE SHOUT LOOPS & STRAIN HOTSPOTS".into(),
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
            title: "PHASE 0 SIGHT :: RIGHT HAND LOOPS & FLEXION".into(),
            hide_hair_cards: false,
        },
    );
    assert!(
        hand_overlay_sum.visible_loop_counts.keys().any(|k| k.starts_with("hand.")),
        "hand close-up visible_loop_counts must show hand.* loops, got {:?}",
        hand_overlay_sum.visible_loop_counts
    );

    // 5. Real full-mesh spearman E2E `diff_retopo_surface` packing-order invariance proof.
    let (permuted_ir, permuted_pos) = build_permuted_ir(&ir);
    let retopo_perm = diff_retopo_surface(&ir, &ir.geometry.positions, &permuted_ir, &permuted_pos);
    assert!(
        retopo_perm.is_surface_equivalent
            && retopo_perm.rms_surface_delta_mm == 0.0
            && retopo_perm.pole_count_a == retopo_perm.pole_count_b,
        "retopo packing-order invariance failed: {}",
        retopo_perm.to_json().to_pretty()
    );

    let report = Json::obj([
        ("loop_handle_count", Json::from(loop_handles.len())),
        ("loop_override_moved_verts", Json::from(moved)),
        ("elastic_shout", elastic.to_json()),
        ("hand_spear_r", hand_spear.to_json()),
        ("hand_cup_r", hand_cup.to_json()),
        ("feature_continuity", feat.to_json()),
        ("clay_photometry", photo.to_json()),
        ("shout_overlay", shout_overlay_sum.to_json()),
        ("hand_overlay", hand_overlay_sum.to_json()),
        ("retopo_permutation_invariance", retopo_perm.to_json()),
    ]);

    if let Ok(out_str) = std::env::var("SPECULA_SIGHT_ZONES_OUT") {
        let out_dir = PathBuf::from(out_str);
        std::fs::create_dir_all(&out_dir).expect("create sight zones out dir");
        std::fs::write(out_dir.join("face_shout_loops.png"), shout_canvas.to_png()).expect("write face overlay");
        std::fs::write(out_dir.join("hand_grip_loops.png"), hand_canvas.to_png()).expect("write hand overlay");
        std::fs::write(out_dir.join("sight_zones_report.json"), report.to_pretty()).expect("write report");
    }

    if std::env::var("SPECULA_ENFORCE_PHASE_GATES").is_ok() {
        assert!(elastic.passed_strain_gate, "Phase 1 elastic gate failed: {}", elastic.to_json().to_pretty());
        assert!(
            hand_spear.passed_anatomical_hand_gate,
            "Phase 2 spear hand gate failed: {}",
            hand_spear.to_json().to_pretty()
        );
        assert!(
            hand_cup.passed_anatomical_hand_gate,
            "Phase 2 cup hand gate failed: {}",
            hand_cup.to_json().to_pretty()
        );
        assert!(feat.passed_beard_continuity_gate, "Phase 3 beard continuity gate failed: {}", feat.mustache_to_beard_gap_mm);
        assert!(
            retopo_perm.is_surface_equivalent,
            "Phase 4 retopo permutation invariance gate failed: {}",
            retopo_perm.to_json().to_pretty()
        );
    }
}
