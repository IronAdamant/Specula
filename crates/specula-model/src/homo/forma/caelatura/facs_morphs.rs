//! Procedural landmark-anchored 3D FACS blendshapes (`facs_morphs`) built directly on any
//! subdivided human head/body mesh.
//!
//! Generates 8 sparse, strictly symmetric, deterministic [`MorphTarget`]s keyed to live
//! [`HeadLandmarks`]:
//! 1. `au1_2_brow_raise` — frontal forehead lift & gentle horizontal skin furrow geometry.
//! 2. `au4_brow_frown` — twin 8 mm vertical glabellar corrugator furrows + horizontal nasal-root fold.
//! 3. `au5_upper_lid_tuck` — globe-hugging supratarsal crease deepening & tarsal tuck.
//! 4. `au6_cheek_squint` — lower-lid orbicularis roll, infraorbital cheek mound & crow's-feet creases.
//! 5. `au9_nose_wrinkle` — oblique nasalis bunny-lines & lateral alar flare.
//! 6. `au10_upper_lip_snarl` — squared levator-labii upper-lip retraction + anterior sleeking +
//!    deep nasolabial fold (eliminates LBS duck-lip roll in shouting/rage!).
//! 7. `au12_smile_fold` — curved zygomatic nasolabial fold, cheek dimple & taut commissure.
//! 8. `au16_25_lower_lip_depress` — taut lower-vermilion depression revealing lower incisors cleanly.
//!
//! Strictly deterministic `f64` (`dmath`), zero motion on midline X, zero oral cavity tearing.

use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::math3::{self, V3};
use crate::morph::{MorphDelta, MorphTarget, FACS_MORPH_NAMES};

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn ss(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Builds the 8 procedural FACS blendshapes (plus left/right volar grip-pad flattening morphs
/// when articulated hand bones are present) on the finalized model's LOD0 mesh (`lods[0]`)
/// restricted strictly to skin-material vertices (excluding hair, beard, eyes, teeth, and garments)
/// using the model's emitted [`crate::recipe::ModelLandmark`] list and optional [`crate::rig::Rig`].
pub(crate) fn build_facs_morphs_for_model(
    mesh: &crate::mesh::MeshData,
    landmarks: &[crate::recipe::ModelLandmark],
    rig: Option<&crate::rig::Rig>,
) -> Vec<MorphTarget> {
    let lm_pt = |name: &str| -> Option<[f64; 3]> {
        landmarks
            .iter()
            .find(|m| m.name == name)
            .map(|m| [f64::from(m.pos[0]), f64::from(m.pos[1]), f64::from(m.pos[2])])
    };
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        lm_pt("head.face.sellion"),
        lm_pt("head.face.glabella"),
        lm_pt("head.nose.tip"),
        lm_pt("head.nose.ala_l"),
        lm_pt("head.face.subnasale"),
    ) else {
        return Vec::new();
    };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        lm_pt("head.eye_l.inner"),
        lm_pt("head.eye_l.outer"),
        lm_pt("head.eye_l.lower"),
        lm_pt("head.eye_l.upper"),
    ) else {
        return Vec::new();
    };
    let (Some(cheek), Some(gon), Some(pog), Some(ul), Some(ll), Some(stom), Some(mc)) = (
        lm_pt("head.cheek_l.apex"),
        lm_pt("head.jaw.gonion_l"),
        lm_pt("head.chin.pogonion"),
        lm_pt("head.mouth.upper_mid"),
        lm_pt("head.mouth.lower_mid"),
        lm_pt("head.mouth.stomion"),
        lm_pt("head.mouth.corner_l"),
    ) else {
        return Vec::new();
    };
    let vertex = lm_pt("head.face.vertex").unwrap_or([0.0, glab[1] + 0.12, glab[2] - 0.08]);
    let menton = lm_pt("head.face.menton").unwrap_or([0.0, pog[1] - 0.014, pog[2] - 0.008]);
    let brow_pk = lm_pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015, glab[2]]);
    let face_scale = ((vertex[1] - menton[1]) / 0.232).clamp(0.5, 1.8);
    let mut points = std::collections::BTreeMap::new();
    for (k, v) in [
        ("head.face.sellion", sel),
        ("head.face.glabella", glab),
        ("head.nose.tip", tip),
        ("head.nose.ala_l", ala),
        ("head.face.subnasale", sub),
        ("head.eye_l.inner", ei),
        ("head.eye_l.outer", eo),
        ("head.eye_l.lower", el),
        ("head.eye_l.upper", eu),
        ("head.cheek_l.apex", cheek),
        ("head.jaw.gonion_l", gon),
        ("head.chin.pogonion", pog),
        ("head.mouth.upper_mid", ul),
        ("head.mouth.lower_mid", ll),
        ("head.mouth.stomion", stom),
        ("head.mouth.corner_l", mc),
        ("head.brow_l.peak", brow_pk),
    ] {
        points.insert(k.to_owned(), v);
    }
    let lm = HeadLandmarks {
        points,
        head_origin: [0.0, sel[1], gon[2]],
        vertex,
        neck_head: [0.0, menton[1] - 0.02, gon[2]],
        neck_base_half: [0.06, 0.06],
        neck_mid_radius: 0.055,
        neck_bottom_y: menton[1] - 0.06 * face_scale,
        head_half: [0.075, 0.095],
        head_square: 2.0,
        eye_radius: 0.012,
        eye_opening: (eo[0] - ei[0]).abs(),
        eye_height: (eu[1] - el[1]).abs(),
        nose_root: 0.014,
        ear_length: 0.062,
        ear_breadth: 0.032,
        ear_protrusion: 0.018,
        ear_thickness: 0.008,
        face_scale,
    };

    // Restrict morph deltas strictly to primary skin vertices (exclude hair, beard, eyes, oral, cloth).
    let mut is_skin_v = vec![false; mesh.positions.len()];
    for part in &mesh.parts {
        let m = part.material.to_ascii_lowercase();
        if m.contains("hair")
            || m.contains("beard")
            || m.contains("pilus")
            || m.contains("eye")
            || m.contains("oral")
            || m.contains("teeth")
            || m.contains("cloth")
            || m.contains("linen")
            || m.contains("leather")
            || m.contains("bronze")
        {
            continue;
        }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for &vi in &mesh.indices[s0..e0] {
            if (vi as usize) < is_skin_v.len() {
                is_skin_v[vi as usize] = true;
            }
        }
    }
    let mut targets = build_facs_morphs(&mesh.positions, &mesh.normals, &lm);
    super::elastic_face::relax_facs_morphs_elastic(mesh, &lm, rig, &is_skin_v, &mut targets);
    if let Some(r) = rig {
        targets.extend(build_grip_pad_morphs(mesh, r));
    }
    for mt in &mut targets {
        mt.deltas.retain(|d| is_skin_v.get(d.vert as usize).copied().unwrap_or(false));
    }
    targets
}

/// Builds deterministic contact-side volar finger-pad flattening morph targets (`grip_pad_l` and
/// `grip_pad_r`, Fix 5) for any human rig with articulated 15-bone hands. Compresses the palmar
/// soft-tissue pads ~1.25 mm inward toward the phalanx bone (0.5..2.0 mm estimate) while keeping
/// dorsal skin & 3D curved fingernails untouched and penetration strictly 0 mm.
fn build_grip_pad_morphs(mesh: &crate::mesh::MeshData, rig: &crate::rig::Rig) -> Vec<MorphTarget> {
    if mesh.joints.len() != mesh.positions.len() || mesh.weights.len() != mesh.positions.len() {
        return Vec::new();
    }
    let bone_idx = |name: &str| rig.bones.iter().position(|b| b.name == name);
    let mut out = Vec::new();

    for &(suffix, morph_name, side_sign) in &[("l", "grip_pad_l", 1.0f64), ("r", "grip_pad_r", -1.0f64)] {
        let (Some(hi), Some(ii), Some(mi), Some(pi)) = (
            bone_idx(&format!("hand_{suffix}")),
            bone_idx(&format!("index_1_{suffix}")),
            bone_idx(&format!("middle_1_{suffix}")),
            bone_idx(&format!("pinky_1_{suffix}")),
        ) else {
            continue;
        };
        let to_d3 = |p: [f32; 3]| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
        let sub3 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross3 = |a: [f64; 3], b: [f64; 3]| [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let norm3 = |a: [f64; 3]| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        let unit3 = |a: [f64; 3]| {
            let l = norm3(a);
            if l > 1e-9 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
        };

        let h_head = to_d3(rig.bones[hi].head);
        let i_head = to_d3(rig.bones[ii].head);
        let m_head = to_d3(rig.bones[mi].head);
        let p_head = to_d3(rig.bones[pi].head);
        let h_ax = unit3(sub3(m_head, h_head));
        let rad_ax = unit3(sub3(i_head, p_head));
        let mut palm_in = unit3(cross3(h_ax, rad_ax));
        if palm_in[0] * side_sign > 0.0 {
            palm_in = [-palm_in[0], -palm_in[1], -palm_in[2]];
        }

        #[derive(Clone, Copy)]
        struct GripSeg {
            bone: u8,
            head: [f64; 3],
            tail: [f64; 3],
            pad_dir: [f64; 3],
            flat_m: f64,
        }
        let mut segs: Vec<GripSeg> = Vec::new();
        for &(stem, flat_m) in &[
            ("index_1", 0.00110),
            ("index_2", 0.00130),
            ("index_3", 0.00145),
            ("middle_1", 0.00110),
            ("middle_2", 0.00130),
            ("middle_3", 0.00145),
            ("ring_1", 0.00105),
            ("ring_2", 0.00125),
            ("ring_3", 0.00140),
            ("pinky_1", 0.00095),
            ("pinky_2", 0.00115),
            ("pinky_3", 0.00130),
            ("thumb_2", 0.00120),
            ("thumb_3", 0.00145),
        ] {
            let Some(bi) = bone_idx(&format!("{stem}_{suffix}")) else { continue };
            let head = to_d3(rig.bones[bi].head);
            let tail = to_d3(rig.bones[bi].tail);
            let ax = unit3(sub3(tail, head));
            let base_dir = if stem.starts_with("thumb") {
                let toward_idx = sub3(i_head, head);
                unit3([
                    toward_idx[0] * 0.7 + palm_in[0] * 0.3,
                    toward_idx[1] * 0.7 + palm_in[1] * 0.3,
                    toward_idx[2] * 0.7 + palm_in[2] * 0.3,
                ])
            } else {
                palm_in
            };
            let proj = dot3(base_dir, ax);
            let pad_dir = unit3([
                base_dir[0] - ax[0] * proj,
                base_dir[1] - ax[1] * proj,
                base_dir[2] - ax[2] * proj,
            ]);
            segs.push(GripSeg { bone: bi as u8, head, tail, pad_dir, flat_m });
        }

        let mut deltas = Vec::new();
        for (vi, &pf) in mesh.positions.iter().enumerate() {
            let mut best_w = 0.0f64;
            let mut best_seg = None;
            for (k, &jb) in mesh.joints[vi].iter().enumerate() {
                let w = f64::from(mesh.weights[vi][k]) / 255.0;
                if w > best_w {
                    if let Some(seg) = segs.iter().find(|s| s.bone == jb) {
                        best_w = w;
                        best_seg = Some(*seg);
                    }
                }
            }
            let Some(GripSeg { head, tail, pad_dir, flat_m, .. }) = best_seg else { continue };
            if best_w < 0.35 {
                continue;
            }
            let nf = mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]);
            let n = to_d3(nf);
            let volar = dot3(n, pad_dir);
            if volar <= 0.20 {
                continue;
            }
            let p = to_d3(pf);
            let ab = sub3(tail, head);
            let l2 = dot3(ab, ab).max(1e-10);
            let t = (dot3(sub3(p, head), ab) / l2).clamp(0.0, 1.0);
            let s_env = dmath::sin_cos_deg(180.0 * t.clamp(0.05, 0.95)).0.max(0.0);
            let pad_env = s_env.sqrt();
            let k = ss(0.20, 0.80, volar) * pad_env * best_w.min(1.0);
            let compress = flat_m * k;
            if compress < 2e-5 {
                continue;
            }
            let dpos = [
                (-pad_dir[0] * compress) as f32,
                (-pad_dir[1] * compress) as f32,
                (-pad_dir[2] * compress) as f32,
            ];
            let n_flat = 0.25 * k;
            let dnrm = [
                ((pad_dir[0] - n[0]) * n_flat) as f32,
                ((pad_dir[1] - n[1]) * n_flat) as f32,
                ((pad_dir[2] - n[2]) * n_flat) as f32,
            ];
            deltas.push(MorphDelta { vert: vi as u32, dpos, dnrm });
        }

        if !deltas.is_empty() {
            out.push(MorphTarget { name: morph_name.to_owned(), deltas });
        }
    }
    out
}

/// Builds the 8 procedural FACS blendshapes on the finalized body/head triangle mesh vertices
/// `(positions, normals)` anchored strictly to `lm`.
pub(crate) fn build_facs_morphs(
    positions: &[V3],
    normals: &[V3],
    lm: &HeadLandmarks,
) -> Vec<MorphTarget> {
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        pt("head.face.sellion"),
        pt("head.face.glabella"),
        pt("head.nose.tip"),
        pt("head.nose.ala_l"),
        pt("head.face.subnasale"),
    ) else {
        return Vec::new();
    };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.eye_l.inner"),
        pt("head.eye_l.outer"),
        pt("head.eye_l.lower"),
        pt("head.eye_l.upper"),
    ) else {
        return Vec::new();
    };
    let (Some(cheek), Some(gon), Some(pog), Some(ul), Some(ll), Some(stom), Some(mc)) = (
        pt("head.cheek_l.apex"),
        pt("head.jaw.gonion_l"),
        pt("head.chin.pogonion"),
        pt("head.mouth.upper_mid"),
        pt("head.mouth.lower_mid"),
        pt("head.mouth.stomion"),
        pt("head.mouth.corner_l"),
    ) else {
        return Vec::new();
    };
    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * lm.face_scale, glab[2]]);
    let s = lm.face_scale.max(0.5);
    let y_min = lm.neck_bottom_y + 0.015 * s;
    let y_max = lm.vertex[1];
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);

    let mut targets: Vec<MorphTarget> = FACS_MORPH_NAMES
        .iter()
        .map(|&name| MorphTarget { name: name.to_owned(), deltas: Vec::new() })
        .collect();

    for (vi, &pf) in positions.iter().enumerate() {
        let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
        if p[1] < y_min || p[1] > y_max || p[2] < gon[2] - 0.028 * s {
            continue;
        }
        let nf = normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]);
        let n = [f64::from(nf[0]), f64::from(nf[1]), f64::from(nf[2])];
        // Smooth spatial depth envelope (`z_env`) prevents cliffs on rolled lip/eyelid seams where
        // vertex normals swing from +Z to -Z across a single < 1 mm edge!
        let front = ss(-0.15, 0.35, n[2]);
        let z_face = ss(gon[2] - 0.022 * s, gon[2] + 0.012 * s, p[2]);
        if z_face < 1e-4 {
            continue;
        }
        let ax = p[0].abs();
        let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
        let on_mid = ax < 1e-4;

        let mut push_d = |idx: usize, mut dp: [f64; 3], mut dn: [f64; 3]| {
            if on_mid {
                dp[0] = 0.0;
                dn[0] = 0.0;
            }
            let mag = (dp[0] * dp[0] + dp[1] * dp[1] + dp[2] * dp[2]).sqrt();
            if mag > 1.5e-5 {
                targets[idx].deltas.push(MorphDelta {
                    vert: vi as u32,
                    dpos: [dp[0] as f32, dp[1] as f32, dp[2] as f32],
                    dnrm: [dn[0] as f32, dn[1] as f32, dn[2] as f32],
                });
            }
        };

        // 0. AU1+AU2: Frontal brow raise + gentle 3-wave horizontal forehead furrows.
        if p[1] >= brow_pk[1] && p[1] <= glab[1] + 0.070 * s && ax <= eo[0] + 0.030 * s {
            let env = ss(brow_pk[1] + 0.001 * s, brow_pk[1] + 0.012 * s, p[1])
                * (1.0 - ss(glab[1] + 0.045 * s, glab[1] + 0.068 * s, p[1]))
                * (1.0 - ss(eo[0] * 0.72, eo[0] + 0.026 * s, ax))
                * front;
            if env > 1e-3 {
                let y_rel = (p[1] - (brow_pk[1] + 0.010 * s)) / (0.011 * s);
                let (sw, cw) = dmath::sin_cos_f64(y_rel * 2.0 * dmath::PI);
                let ridge = -0.00075 * s * sw * env;
                let lift_y = 0.0018 * s * env;
                let pull_z = -0.0008 * s * env + ridge;
                push_d(0, [0.0, lift_y, pull_z], [0.0, -0.18 * cw * env, 0.0]);
            }
        }

        // 1. AU4: Twin glabellar corrugator furrows (±4.5 mm) + horizontal procerus crease
        //    (smooth C2 spatial decay prevents brow-ridge/forehead area collapse).
        if p[1] >= sel[1] - 0.008 * s && p[1] <= glab[1] + 0.038 * s && ax <= 0.038 * s {
            let xy_fade = (1.0 - ss(0.022 * s, 0.036 * s, ax))
                * ss(sel[1] - 0.007 * s, sel[1] + 0.001 * s, p[1])
                * (1.0 - ss(glab[1] + 0.022 * s, glab[1] + 0.036 * s, p[1]));
            let gy = gauss(p[1], glab[1] + 0.004 * s, 0.012 * s) * front * xy_fade;
            let groove = gauss(ax, 0.0045 * s, 0.0024 * s) * gy;
            let mid_ridge = gauss(ax, 0.0, 0.0026 * s) * gy;
            let outer_ridge = gauss(ax, 0.0100 * s, 0.0052 * s) * gy;
            let proc_crease = gauss2(ax, p[1], 0.0, sel[1] + 0.003 * s, 0.012 * s, 0.0028 * s) * front * xy_fade;
            let dz = (-0.0022 * groove + 0.0012 * mid_ridge + 0.0013 * outer_ridge - 0.0015 * proc_crease) * s;
            let dx = -side * 0.0010 * s * outer_ridge;
            let dy = -0.0011 * s * (groove + 0.55 * outer_ridge);
            let nx = side * 0.24 * (outer_ridge - groove);
            let ny = -0.20 * proc_crease;
            push_d(1, [dx, dy, dz], [nx, ny, 0.0]);
        }

        // 2. AU5: Globe-hugging upper eyelid supratarsal tuck (depth-gated so inner lid rim
        //    moves smoothly with outer lid skin — zero 0.24 mm rim shear!).
        if p[1] >= el[1] && p[1] <= brow_pk[1] + 0.006 * s && ax >= ei[0] - 0.010 * s && ax <= eo[0] + 0.012 * s {
            let z_lid = ss(eye_c[2] - 0.006 * s, eye_c[2] + 0.006 * s, p[2]);
            let tx = ((ax - ei[0]) / (eo[0] - ei[0]).max(0.012 * s)).clamp(0.0, 1.0);
            let arch = (4.0 * tx * (1.0 - tx)).max(0.0).sqrt();
            let env_x = ss(ei[0] - 0.007 * s, ei[0] + 0.004 * s, ax)
                * (1.0 - ss(eo[0] - 0.002 * s, eo[0] + 0.010 * s, ax));
            let env_y = ss(eu[1] - 0.005 * s, eu[1] + 0.001 * s, p[1])
                * (1.0 - ss(brow_pk[1] - 0.003 * s, brow_pk[1] + 0.005 * s, p[1]));
            let crease_y = eu[1] + (0.0055 + 0.0015 * arch) * s;
            let tuck = gauss(p[1], crease_y, 0.0036 * s) * env_x * env_y * z_lid;
            let rim = gauss(p[1], eu[1] + 0.0012 * s, 0.0028 * s) * env_x * env_y * z_lid;
            let dy = (0.0008 * rim + 0.0006 * tuck) * s;
            let dz = (-0.0011 * tuck - 0.0003 * rim) * s;
            push_d(2, [0.0, dy, dz], [0.0, 0.15 * tuck, 0.0]);
        }

        // 3. AU6: Cheek squint (depth-gated lower-lid pretarsal roll + infraorbital cheek mound +
        //    crow's-feet; zero inner lower-lid rim cliff!).
        if p[1] >= cheek[1] - 0.022 * s && p[1] <= eo[1] + 0.014 * s && ax >= ei[0] - 0.010 * s {
            let z_eye = ss(eye_c[2] - 0.012 * s, eye_c[2] + 0.004 * s, p[2]);
            let env_y = ss(cheek[1] - 0.020 * s, cheek[1] - 0.008 * s, p[1])
                * (1.0 - ss(eo[1] + 0.004 * s, eo[1] + 0.013 * s, p[1]));
            let env_x = ss(ei[0] - 0.009 * s, ei[0] + 0.002 * s, ax);
            let cheek_mound = gauss2(ax, p[1], cheek[0] + 0.003 * s, cheek[1] + 0.004 * s, 0.022 * s, 0.015 * s) * z_eye * env_y * env_x;
            let lo_roll = gauss2(ax, p[1], eye_c[0], el[1] - 0.0032 * s, eye_rx * 0.95, 0.0038 * s) * z_eye * env_y * env_x;
            let mut crow = 0.0f64;
            if ax >= eo[0] && ax <= eo[0] + 0.018 * s {
                let rx = ax - eo[0];
                let ry = p[1] - eo[1];
                let r_env = ss(0.001 * s, 0.005 * s, rx) * (1.0 - ss(0.012 * s, 0.017 * s, rx));
                for slope in [-0.466_f64, 0.0, 0.466] {
                    crow = crow.max(gauss(ry, rx * slope, 0.0018 * s));
                }
                crow *= r_env * front * z_eye;
            }
            let dy = (0.0026 * cheek_mound + 0.0014 * lo_roll) * s;
            let dz = (0.0016 * cheek_mound + 0.0008 * lo_roll - 0.0008 * crow) * s;
            push_d(3, [0.0, dy, dz], [0.0, 0.14 * lo_roll, 0.0]);
        }

        // 4. AU9: Nose wrinkle (nasalis oblique bunny lines + lateral alar flare).
        if p[1] >= sub[1] - 0.008 * s && p[1] <= sel[1] + 0.010 * s && ax <= ala[0] * 2.1 {
            let env = ss(sub[1] - 0.007 * s, sub[1], p[1])
                * (1.0 - ss(sel[1], sel[1] + 0.009 * s, p[1]))
                * (1.0 - ss(ala[0] * 1.45, ala[0] * 2.05, ax))
                * front;
            let bunny = gauss2(ax, p[1], 0.009 * s, 0.5 * (tip[1] + sel[1]), 0.007 * s, 0.010 * s) * env;
            let wing = gauss2(ax, p[1], ala[0], sub[1] + 0.005 * s, 0.007 * s, 0.007 * s) * env;
            let (sw, _) = dmath::sin_cos_f64(((p[1] - tip[1]) / (0.0065 * s)) * 2.0 * dmath::PI);
            let dx = side * (0.0014 * wing) * s;
            let dy = (0.0018 * wing + 0.0012 * bunny) * s;
            let dz = (-0.0008 * sw * bunny + 0.0007 * wing) * s;
            push_d(4, [dx, dy, dz], [0.0, -0.16 * sw * bunny, 0.0]);
        }

        // 5. AU10: Broad squared levator-labii upper-lip retraction + smooth nasolabial tension +
        //    elastic upper-buccal cheek recruitment (smooth C2 depth envelope — zero lip-roll or
        //    cheek-boundary cliff!).
        {
            let z_mouth = ss(gon[2] - 0.010 * s, mc[2] - 0.004 * s, p[2]);
            let z_lip = ss(stom[2] - 0.022 * s, stom[2] - 0.006 * s, p[2]);
            let ul_y_env = gauss(p[1], 0.5 * (ul[1] + stom[1]), 0.0085 * s)
                * ss(stom[1] - 0.0055 * s, stom[1] + 0.0020 * s, p[1])
                * (1.0 - ss(sub[1] - 0.0035 * s, sub[1] + 0.004 * s, p[1]));
            let canine_band = 1.0 - ss(mc[0] * 0.90, mc[0] * 1.45, ax);
            let canine_peak = gauss(ax, 0.0195 * s, 0.0135 * s) * ul_y_env * z_lip;
            let lip_sleek = ul_y_env * canine_band * z_lip;

            // Smooth nasolabial fold line from alar base down past corner into upper buccal cheek.
            let t_nl = ((sub[1] + 0.005 * s - p[1]) / (sub[1] + 0.005 * s - (stom[1] - 0.004 * s)).max(0.015 * s)).clamp(0.0, 1.0);
            let nl_x = (ala[0] * 1.08) * (1.0 - t_nl) + (mc[0] + 0.009 * s) * t_nl;
            let nl_env = ss(stom[1] - 0.012 * s, stom[1] + 0.003 * s, p[1])
                * (1.0 - ss(sub[1] + 0.004 * s, cheek[1] + 0.008 * s, p[1]))
                * z_mouth;
            let nl_groove = gauss(ax, nl_x, 0.0048 * s) * nl_env;
            let nl_cheek = gauss(ax, nl_x + 0.0105 * s, 0.0105 * s) * nl_env;
            // Smooth malar/upper-buccal cheek tension sharing the snarl lift across the cheek wall.
            let upper_buccal = gauss2(ax, p[1], cheek[0] + 0.006 * s, 0.5 * (stom[1] + cheek[1]) + 0.004 * s, 0.026 * s, 0.018 * s)
                * z_mouth;

            let dy = (0.0020 * canine_peak + 0.0009 * lip_sleek + 0.0014 * nl_cheek - 0.0010 * upper_buccal) * s;
            let dz = (-0.0010 * lip_sleek - 0.0015 * nl_groove + 0.0014 * nl_cheek - 0.0008 * upper_buccal) * s;
            let dx = side * (0.0018 * canine_peak + 0.0010 * nl_cheek - 0.0012 * upper_buccal) * s;
            let nx = side * (0.20 * nl_cheek - 0.18 * nl_groove);
            push_d(5, [dx, dy, dz], [nx, 0.10 * lip_sleek, 0.0]);
        }

        // 6. AU12: Soft curved smile nasolabial fold + zygomatic cheek lift + cylindrical commissure arc.
        {
            let z_mouth = ss(gon[2] - 0.010 * s, mc[2] - 0.004 * s, p[2]);
            let t_nl = ((sub[1] + 0.003 * s - p[1]) / (sub[1] + 0.003 * s - (stom[1] - 0.006 * s)).max(0.015 * s)).clamp(0.0, 1.0);
            let nl_x = (ala[0] * 1.10) * (1.0 - t_nl) + (mc[0] + 0.012 * s) * t_nl;
            let nl_env = ss(stom[1] - 0.014 * s, stom[1] + 0.002 * s, p[1])
                * (1.0 - ss(sub[1] + 0.004 * s, cheek[1] + 0.010 * s, p[1]))
                * z_mouth;
            let nl_groove = gauss(ax, nl_x, 0.0048 * s) * nl_env;
            let nl_cheek = gauss(ax, nl_x + 0.0105 * s, 0.0100 * s) * nl_env;
            let dimple = gauss2(ax, p[1], mc[0] + 0.015 * s, stom[1] + 0.002 * s, 0.0065 * s, 0.0075 * s) * z_mouth;
            let corner_thin = gauss2(ax, p[1], mc[0], stom[1], 0.009 * s, 0.0060 * s) * z_mouth;

            let dx = side * (0.0015 * nl_cheek + 0.0012 * corner_thin) * s;
            let dy = (0.0020 * nl_cheek + 0.0012 * corner_thin) * s;
            let dz = (-0.0010 * nl_groove - 0.0009 * dimple + 0.0016 * nl_cheek - 0.0011 * corner_thin) * s;
            push_d(6, [dx, dy, dz], [side * 0.18 * (nl_cheek - nl_groove), 0.0, 0.0]);
        }

        // 7. AU16+AU25: Broad squared lower-lip depression across mandibular incisors & canines +
        //    elastic buccal-cheek membrane recruitment (draws the entire buccal cheek wall taut
        //    downward and slightly inward over the open jaw ramus — zero frozen cheeks!).
        {
            let z_mouth = ss(gon[2] - 0.014 * s, mc[2] - 0.006 * s, p[2]);
            let z_lip = ss(stom[2] - 0.022 * s, stom[2] - 0.006 * s, p[2]);
            let ll_y = gauss(p[1], 0.5 * (ll[1] + stom[1]) - 0.001 * s, 0.0090 * s)
                * (1.0 - ss(stom[1] - 0.0020 * s, stom[1] + 0.0050 * s, p[1]))
                * ss(pog[1] - 0.010 * s, pog[1] + 0.002 * s, p[1]);
            let ll_x = 1.0 - ss(mc[0] * 0.88, mc[0] * 1.45, ax);
            let ll_canine = gauss(ax, 0.0205 * s, 0.0135 * s) * ll_y * z_lip;
            let w_ll = ll_y * ll_x * z_lip;

            // Elastic buccal cheek wall recruitment over the open jaw ramus:
            let buccal_cx = 0.52 * mc[0] + 0.48 * gon[0];
            let buccal_cy = 0.55 * stom[1] + 0.45 * cheek[1];
            let buccal = gauss2(ax, p[1], buccal_cx, buccal_cy, 0.028 * s, 0.026 * s)
                * ss(mc[0] * 0.65, mc[0] * 1.15, ax)
                * (1.0 - ss(cheek[1] + 0.004 * s, el[1] - 0.004 * s, p[1]))
                * z_mouth;

            let dx = side * (0.0024 * ll_canine - 0.0028 * buccal) * s;
            let dy = -(0.0014 * w_ll + 0.0026 * ll_canine + 0.0052 * buccal) * s;
            let dz = (-0.0010 * w_ll - 0.0014 * buccal) * s;
            push_d(7, [dx, dy, dz], [0.0, -0.10 * w_ll, 0.0]);
        }
    }

    let _ = math3::length([0.0; 3]);
    targets
}
