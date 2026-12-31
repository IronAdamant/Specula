#![forbid(unsafe_code)]

//! Build-time mesh-fitted anatomical [`CapsuleCollider`]s (`DISC-C2`).
//!
//! Fits pelvis, glutes, 3 tapered thigh stations (`thigh_l/r`), 2 tapered shin stations
//! (`shin_l/r`), chest, upper arms, neck, and cranium directly to generated host body-skin
//! cross-sections (excluding `garment*`, `__pilus*`, and rigid prop geometry via `mesh.parts` and
//! `mesh.part_tris`), falling back to girth-aware [`CapsuleCollider::human_default`] only when
//! `mesh` has no body-skin geometry.

use specula_model::MeshData;

use crate::math::{math3, Affine, V3};
use crate::skeleton::Skeleton;

/// A bone-attached or model-space anatomical capsule collider (`head`, `neck`, `chest`,
/// `upperarm_*`, `hips`, `thigh_*`, `shin_*`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapsuleCollider {
    pub bone: Option<usize>,
    pub a: V3,
    pub b: V3,
    pub radius: f32,
}

impl CapsuleCollider {
    pub fn new(bone: Option<usize>, a: V3, b: V3, radius: f32) -> Self {
        Self { bone, a, b, radius: radius.max(0.0) }
    }

    /// World-space capsule `(a, b, scaled_radius)` given per-bone world transforms and entity root.
    pub fn to_world(&self, world_bones: &[Affine], entity_world: &Affine) -> (V3, V3, f32) {
        let xf = self.bone.and_then(|i| world_bones.get(i)).unwrap_or(entity_world);
        let scale = (math3::length(xf.cols[0]) + math3::length(xf.cols[1]) + math3::length(xf.cols[2])) / 3.0;
        (xf.apply_point(self.a), xf.apply_point(self.b), self.radius * scale.max(1e-4))
    }

    /// Fits anatomical colliders directly to the generated body-skin cross-sections of `mesh`,
    /// excluding `garment*`, `__pilus*`, hair/beard cards, eyes/oral, and rigid prop parts.
    /// Falls back to girth-aware [`Self::human_default`] only when `mesh` is empty or lacks body skin.
    pub fn human_from_mesh(skel: &Skeleton, mesh: &MeshData) -> Vec<CapsuleCollider> {
        if mesh.positions.is_empty() || mesh.indices.len() < 3 {
            return Self::human_default(skel);
        }
        let skin = collect_body_skin_vertex_mask(mesh);
        if skin.iter().filter(|&&b| b).count() < 24 {
            return Self::human_default(skel);
        }
        let ctx = FitCtx {
            skel, mesh, skin,
            has_skin: mesh.joints.len() == mesh.positions.len() && mesh.weights.len() == mesh.positions.len(),
            arms: skel.names.iter().enumerate().filter_map(|(i, n)| is_arm_bone(n).then_some(i)).collect(),
        };
        let mut out = Vec::with_capacity(20);
        if let Some(h) = skel.find("head") {
            let l = bone_len(skel, h);
            let fb = CapsuleCollider::new(Some(h), [0.0, l * 0.28, -l * 0.06], [0.0, l * 0.85, -l * 0.02], l * 0.58);
            out.push(ctx.fit_station(&[h], h, 0.22, 0.88, l * 0.90, 0).unwrap_or(fb));
        }
        if let Some(n) = skel.find("neck") {
            let l = bone_len(skel, n);
            let fb = CapsuleCollider::new(Some(n), [0.0; 3], [0.0, l, 0.0], (l * 0.54).clamp(0.042, 0.082));
            out.push(ctx.fit_station(&[n], n, 0.05, 0.95, l * 1.15, 0).unwrap_or(fb));
        }
        if let Some(c) = skel.find("chest").or_else(|| skel.find("spine")) {
            ctx.fit_chest(c, &mut out);
        }
        for (name, sgn) in [("upperarm_l", 1i8), ("upperarm_r", -1i8)] {
            if let Some(ua) = skel.find(name) {
                if let Some(c) = ctx.fit_station(&[ua], ua, 0.06, 0.68, bone_len(skel, ua) * 0.48, sgn) {
                    out.push(c);
                }
            }
        }
        let hips_idx = skel.find("hips").or_else(|| skel.find("pelvis"));
        if let Some(h) = hips_idx {
            ctx.fit_pelvis_and_glutes(h, &mut out);
        }
        for (th_name, sh_name, sgn) in [("thigh_l", "shin_l", 1i8), ("thigh_r", "shin_r", -1i8)] {
            if let Some(th) = skel.find(th_name) {
                let l = bone_len(skel, th);
                for (s0, s1) in [(0.10, 0.40), (0.40, 0.68), (0.68, 0.86)] {
                    if let Some(c) = ctx.fit_station(&[th], th, s0, s1, l * 0.36, sgn) {
                        out.push(c);
                    }
                }
            }
            if let Some(sh) = skel.find(sh_name) {
                let l = bone_len(skel, sh);
                for (s0, s1) in [(0.16, 0.50), (0.50, 0.84)] {
                    if let Some(c) = ctx.fit_station(&[sh], sh, s0, s1, l * 0.32, sgn) {
                        out.push(c);
                    }
                }
            }
        }
        if out.is_empty() { Self::human_default(skel) } else { out }
    }

    /// Girth-aware fallback anatomical colliders derived from [`Skeleton`] joint breadths and
    /// segment lengths (used only when no body [`MeshData`] is available).
    pub fn human_default(skel: &Skeleton) -> Vec<CapsuleCollider> {
        let mut out = Vec::new();
        let torso_h = (skel.find("neck").map_or(1.44, |b| skel.heads[b][1]) - skel.find("hips").map_or(0.92, |b| skel.heads[b][1])).max(0.24);
        let hip_x = skel.find("thigh_l").map_or(torso_h * 0.18, |b| skel.heads[b][0].abs());
        let sh_x = skel.find("upperarm_l").map_or(torso_h * 0.34, |b| skel.heads[b][0].abs());
        let girth = ((hip_x / (torso_h * 0.185)) * 0.55 + (sh_x / (torso_h * 0.355)) * 0.45).clamp(0.76, 1.38);

        if let Some(h) = skel.find("head") {
            let l = bone_len(skel, h);
            out.push(CapsuleCollider::new(Some(h), [0.0, l * 0.28, -l * 0.06], [0.0, l * 0.85, -l * 0.02], l * 0.60));
        }
        if let Some(n) = skel.find("neck") {
            let l = bone_len(skel, n);
            out.push(CapsuleCollider::new(Some(n), [0.0; 3], [0.0, l, 0.0], (l * 0.54 * girth.sqrt()).clamp(0.040, 0.088)));
        }
        if let Some(c) = skel.find("chest").or_else(|| skel.find("spine")) {
            let (l, r_ap) = (bone_len(skel, c), (torso_h * 0.215 * girth).clamp(0.065, 0.175));
            let (dx, pair) = ((sh_x * 0.72 - r_ap).max(0.0), [-(sh_x * 0.72 - r_ap).max(0.0), (sh_x * 0.72 - r_ap).max(0.0)]);
            for &x in if dx > 0.012 { &pair[..] } else { &[0.0][..] } {
                out.push(CapsuleCollider::new(Some(c), [x, l * 0.15, -0.015], [x, l * 0.85, -0.015], r_ap));
            }
        }
        for name in ["upperarm_l", "upperarm_r"] {
            if let Some(ua) = skel.find(name) {
                let d = skel.inverse_bind[ua].apply_point(skel.tails[ua]);
                out.push(CapsuleCollider::new(Some(ua), [0.0; 3], math3::scale(d, 0.58), (bone_len(skel, ua) * 0.195 * girth).clamp(0.034, 0.092)));
            }
        }
        if let Some(h) = skel.find("hips").or_else(|| skel.find("pelvis")) {
            let r_ap = (torso_h * 0.185 * girth).clamp(0.062, 0.148);
            let (dx, r_gl) = ((hip_x * 1.45 - r_ap).max(0.0), (r_ap * 0.74).clamp(0.048, 0.115));
            out.push(CapsuleCollider::new(Some(h), [-dx, 0.01, 0.0], [dx, 0.01, 0.0], r_ap));
                out.extend([-1.0f32, 1.0].map(|s| CapsuleCollider::new(Some(h), [s * 0.02, -r_ap * 0.10, -r_ap * 0.42], [s * hip_x * 1.05, -r_ap * 0.10, -r_ap * 0.42], r_gl)));
        }
        for (th_name, sh_name) in [("thigh_l", "shin_l"), ("thigh_r", "shin_r")] {
            if let Some(th) = skel.find(th_name) {
                let d = skel.inverse_bind[th].apply_point(skel.tails[th]);
                let l = bone_len(skel, th);
                let br = (l * 0.238 * girth).clamp(0.058, 0.132);
                let p = [0.10f32, 0.40, 0.68, 0.86].map(|s| math3::add(math3::scale(d, s), [0.0, 0.0, l * 0.032 * (1.0 - 0.65 * s)]));
                out.extend([CapsuleCollider::new(Some(th), p[0], p[1], br), CapsuleCollider::new(Some(th), p[1], p[2], br * 0.90), CapsuleCollider::new(Some(th), p[2], p[3], br * 0.74)]);
            }
            if let Some(sh) = skel.find(sh_name) {
                let d = skel.inverse_bind[sh].apply_point(skel.tails[sh]);
                let rc = (bone_len(skel, sh) * 0.145 * girth).clamp(0.038, 0.088);
                let pm = math3::add(math3::scale(d, 0.50), [0.0, 0.0, -0.004]);
                out.push(CapsuleCollider::new(Some(sh), math3::scale(d, 0.08), pm, rc));
                out.push(CapsuleCollider::new(Some(sh), pm, math3::scale(d, 0.90), rc * 0.74));
            }
        }
        out
    }

    /// Auto-derives anatomical head, neck, chest, and spine/pelvis capsule colliders for a quadruped.
    pub fn quadruped_default(skel: &Skeleton) -> Vec<CapsuleCollider> {
        let mut out = Vec::new();
        for (name, r_mul, r_lo, r_hi) in [
            ("head", 0.30, 0.05, 0.24), ("neck", 0.34, 0.05, 0.26), ("chest", 0.52, 0.08, 0.40),
            ("spine", 0.46, 0.07, 0.36), ("pelvis", 0.48, 0.07, 0.38),
        ] {
            if let Some(b) = skel.find(name) {
                let d = skel.inverse_bind[b].apply_point(skel.tails[b]);
                out.push(CapsuleCollider::new(Some(b), [0.0; 3], d, (bone_len(skel, b).max(0.05) * r_mul).clamp(r_lo, r_hi)));
            }
        }
        out
    }
}

struct FitCtx<'a> { skel: &'a Skeleton, mesh: &'a MeshData, skin: Vec<bool>, has_skin: bool, arms: Vec<usize> }

impl FitCtx<'_> {
    fn slab_xz(&self, bone: usize, y_lo: f32, y_hi: f32, z_max: f32, max_x: f32, arm_cap: u32) -> (Vec<f32>, Vec<f32>, Vec<(f32, f32)>) {
        let (mut xs, mut zs, mut zys) = (Vec::new(), Vec::new(), Vec::new());
        for (vi, &p_m) in self.mesh.positions.iter().enumerate() {
            if !self.skin[vi] || (self.has_skin && weight_sum_on(self.mesh, vi, &self.arms) >= arm_cap) {
                continue;
            }
            let pl = self.skel.inverse_bind[bone].apply_point(p_m);
            if pl[0].abs() <= max_x && pl[1] >= y_lo && pl[1] <= y_hi && pl[2] <= z_max {
                xs.push(pl[0].abs());
                zs.push(pl[2]);
                zys.push((pl[2], pl[1]));
            }
        }
        (xs, zs, zys)
    }

    fn fit_station(&self, allow: &[usize], bone: usize, s0: f32, s1: f32, max_r: f32, sgn: i8) -> Option<CapsuleCollider> {
        let d_loc = self.skel.inverse_bind[bone].apply_point(self.skel.tails[bone]);
        let seg_len = math3::length(d_loc);
        if seg_len <= 1e-4 {
            return None;
        }
        let axis = math3::scale(d_loc, 1.0 / seg_len);
        let lat_raw = self.skel.inverse_bind[bone].cols[0];
        let lat_perp = math3::sub(lat_raw, math3::scale(axis, math3::dot(lat_raw, axis)));
        let u_ax = if math3::length(lat_perp) > 1e-4 { math3::normalize(lat_perp) } else { math3::normalize(math3::perpendicular(axis)) };
        let v_ax = math3::normalize(math3::cross(axis, u_ax));
        let (mut us, mut vs, mut pts_uv) = (Vec::new(), Vec::new(), Vec::new());
        for (vi, &p_m) in self.mesh.positions.iter().enumerate() {
            if !self.skin[vi] || (sgn > 0 && p_m[0] < -0.012) || (sgn < 0 && p_m[0] > 0.012) {
                continue;
            }
            if self.has_skin && weight_sum_on(self.mesh, vi, allow) < 115 {
                continue;
            }
            let pl = self.skel.inverse_bind[bone].apply_point(p_m);
            let s = math3::dot(pl, axis) / seg_len;
            if s >= s0 - 0.02 && s <= s1 + 0.02 {
                let perp = math3::sub(pl, math3::scale(axis, s * seg_len));
                let r = math3::length(perp);
                if r > 1e-4 && r <= max_r {
                    let (pu, pv) = (math3::dot(perp, u_ax), math3::dot(perp, v_ax));
                    us.push(pu);
                    vs.push(pv);
                    pts_uv.push((pu, pv));
                }
            }
        }
        if pts_uv.len() < 8 {
            return None;
        }
        let (u_lo, u_hi, v_lo, v_hi) = (pct(&mut us, 8), pct(&mut us, 92), pct(&mut vs, 8), pct(&mut vs, 92));
        let (cu, cv) = (0.5 * (u_lo + u_hi), 0.5 * (v_lo + v_hi));
        let (r_lat, r_ap) = (0.5 * (u_hi - u_lo), 0.5 * (v_hi - v_lo));
        let mut rads: Vec<f32> = pts_uv.iter().map(|&(u, v)| ((u - cu) * (u - cu) + (v - cv) * (v - cv)).sqrt()).collect();
        let r_fit = if sgn != 0 {
            (0.65 * r_ap + 0.35 * r_lat.min(r_ap * 1.30)).clamp(0.022, max_r)
        } else {
            (0.5 * (0.5 * (r_lat + r_ap) + pct(&mut rads, 84))).clamp(0.022, max_r)
        };
        let c_off = math3::add(math3::scale(u_ax, cu), math3::scale(v_ax, cv));
        Some(CapsuleCollider::new(Some(bone), math3::add(math3::scale(d_loc, s0), c_off), math3::add(math3::scale(d_loc, s1), c_off), r_fit))
    }

    fn fit_chest(&self, chest: usize, out: &mut Vec<CapsuleCollider>) {
        let l = bone_len(self.skel, chest);
        let (mut xs, mut zs, _) = self.slab_xz(chest, l * 0.10, l * 0.88, 1.0, 0.34, 64);
        if xs.len() >= 12 {
            let (z_lo, z_hi) = (pct(&mut zs, 6), pct(&mut zs, 92));
            let r_ap = (0.5 * (z_hi - z_lo)).clamp(0.055, 0.22);
            let (cz, dx) = (0.5 * (z_hi + z_lo), (pct(&mut xs, 92) - r_ap).max(0.0));
            let pair = [-dx, dx];
            for &x in if dx > 0.012 { &pair[..] } else { &[0.0][..] } {
                out.push(CapsuleCollider::new(Some(chest), [x, l * 0.16, cz], [x, l * 0.84, cz], r_ap));
            }
        }
    }

    fn fit_pelvis_and_glutes(&self, hips: usize, out: &mut Vec<CapsuleCollider>) {
        let l = bone_len(self.skel, hips);
        let (mut xs, mut zs, _) = self.slab_xz(hips, -l * 0.10, l * 0.30, 1.0, 0.30, 48);
        if xs.len() >= 12 {
            let (z_lo, z_hi) = (pct(&mut zs, 8), pct(&mut zs, 92));
            let r_ap = (0.48 * (z_hi - z_lo)).clamp(0.052, 0.155);
            let (cz, dx) = (0.5 * (z_hi + z_lo), (pct(&mut xs, 92) - r_ap).max(0.0));
            out.push(CapsuleCollider::new(Some(hips), [-dx, l * 0.08, cz], [dx, l * 0.08, cz], r_ap));
            let (mut g_xs, mut g_zs, mut g_ys) = self.slab_xz(hips, -l * 0.75, l * 0.25, -r_ap * 0.45, 0.30, 48);
            if g_zs.len() >= 10 {
                let z_back = pct(&mut g_zs, 3);
                g_ys.sort_by(|a, b| a.0.total_cmp(&b.0));
                let peak_n = (g_ys.len() / 5).clamp(3, 32);
                let y_gl = g_ys[..peak_n].iter().map(|p| p.1).sum::<f32>() / peak_n as f32;
                let r_gl = (0.50 * (-z_back).max(0.08)).clamp(0.046, r_ap * 0.92);
                let dx_gl = (pct(&mut g_xs, 92) - r_gl * 1.02).clamp(0.036, 0.068);
                out.extend([-1.0f32, 1.0].map(|s| CapsuleCollider::new(Some(hips), [s * 0.024, y_gl, z_back + r_gl], [s * dx_gl, y_gl, z_back + r_gl], r_gl)));
            }
        }
    }
}

fn bone_len(skel: &Skeleton, b: usize) -> f32 { math3::length(math3::sub(skel.tails[b], skel.heads[b])).max(0.02) }

fn is_arm_bone(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["arm", "hand", "wrist", "thumb", "index", "middle", "ring", "pinky"].iter().any(|k| n.contains(k))
}

fn is_non_body_token(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["garment", "loincloth", "tunic", "shirt", "jacket", "trousers", "boot", "glove", "robe", "skirt", "cuirass", "pauldron", "belt", "cloak", "cape", "wrap", "saddle", "bridle", "collar", "pilus", "hair", "beard", "brow", "lash", "mustache", "spear", "sword", "bow", "hammer", "weapon", "prop", "shield", "halberd", "lantern", "eyes", "oral", "teeth"].iter().any(|tok| n.contains(tok))
}

fn collect_body_skin_vertex_mask(mesh: &MeshData) -> Vec<bool> {
    let tri_cnt = mesh.indices.len() / 3;
    let mut tri_ok = vec![mesh.parts.is_empty(); tri_cnt];
    let has_zones = mesh.parts.iter().any(|p| p.zone_bit.is_some());
    for part in &mesh.parts {
        if (!has_zones || part.zone_bit.is_some()) && !is_non_body_token(&part.material) {
            let s = (part.first_index as usize / 3).min(tri_cnt);
            let e = ((part.first_index as usize + part.index_count as usize) / 3).min(tri_cnt);
            tri_ok[s..e].fill(true);
        }
    }
    for (pname, ranges) in &mesh.part_tris {
        if is_non_body_token(pname) {
            for &(s, e) in ranges {
                tri_ok[(s as usize).min(tri_cnt)..(e as usize).min(tri_cnt)].fill(false);
            }
        }
    }
    let mut v_ok = vec![false; mesh.positions.len()];
    for (ti, _) in tri_ok.iter().enumerate().filter(|(_, &ok)| ok) {
        for &vi in &mesh.indices[ti * 3..ti * 3 + 3] {
            if let Some(slot) = v_ok.get_mut(vi as usize) { *slot = true; }
        }
    }
    v_ok
}

pub(crate) fn weight_sum_on(mesh: &MeshData, vi: usize, bones: &[usize]) -> u32 {
    mesh.joints[vi].iter().zip(&mesh.weights[vi])
        .filter_map(|(&j, &w)| (w > 0 && bones.contains(&(j as usize))).then_some(u32::from(w)))
        .sum()
}

pub(crate) fn pct(vals: &mut [f32], p: usize) -> f32 {
    vals.sort_by(f32::total_cmp);
    vals[((vals.len() - 1) * p) / 100]
}
