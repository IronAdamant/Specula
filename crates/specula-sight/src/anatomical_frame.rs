#![forbid(unsafe_code)]
//! SE(3)-invariant orthonormal anatomical coordinate frames and dimensionless reference scales.

use std::collections::{BTreeMap, BTreeSet};
use specula_asset_ir::{AssetIR, SkinWeightsIR}; use specula_core::dmath; use specula_model::math3;
use crate::{geom::resolve_socket_world, passes::semantic_optical::{classify_semantic_submesh, SemanticClass}};

pub const REF_HEAD_H_M: f32 = 0.2315; pub const REF_HEAD_DEPTH_M: f32 = 0.195; pub const REF_UPPER_THIRD_M: f32 = 0.054; pub const REF_STATURE_M: f32 = 1.78;
pub const REF_TORSO_H_M: f32 = 0.54; pub const REF_CHEST_DEPTH_M: f32 = 0.235; pub const REF_FOOT_LEN_M: f32 = 0.270; pub const REF_PALM_LEN_M: f32 = 0.100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HairStyleFamily { ShortCrop, Medium, LongLayered }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReferenceScale { pub head_h: f32, pub head_depth: f32, pub upper_third: f32, pub stature: f32, pub chest_depth: f32, pub foot_len: f32, pub palm_len: f32 }

impl ReferenceScale {
    #[inline] pub fn head_scale(&self) -> f32 { if self.head_h > 1e-4 { self.head_h / REF_HEAD_H_M } else { 1.0 } }
    #[inline] pub fn effective_head_h(&self) -> f32 { if self.head_h > 1e-4 { self.head_h } else { REF_HEAD_H_M } }
    #[inline] pub fn upper_third_scale(&self) -> f32 { if self.upper_third > 1e-4 { self.upper_third / REF_UPPER_THIRD_M } else { self.head_scale() } }
    #[inline] pub fn body_scale(&self) -> f32 { if self.stature > 1e-3 { self.stature / REF_STATURE_M } else if self.chest_depth > 1e-4 { self.chest_depth / REF_CHEST_DEPTH_M } else { 1.0 } }
    #[inline] pub fn chest_scale(&self) -> f32 { if self.chest_depth > 1e-4 { self.chest_depth / REF_CHEST_DEPTH_M } else { self.body_scale() } }
    #[inline] pub fn foot_scale(&self) -> f32 { if self.foot_len > 1e-4 { self.foot_len / REF_FOOT_LEN_M } else { 1.0 } }
    #[inline] pub fn palm_scale(&self) -> f32 { if self.palm_len > 1e-4 { self.palm_len / REF_PALM_LEN_M } else { 1.0 } }
    #[inline] pub fn hair_loft_bounds_mm(&self, family: HairStyleFamily) -> [f32; 2] { let (hh, hi) = (self.effective_head_h() * 1000.0, match family { HairStyleFamily::ShortCrop => 0.070, HairStyleFamily::Medium => 0.240, HairStyleFamily::LongLayered => 0.650 }); [0.026 * hh, hi * hh] }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnatomicalFrame { pub origin: [f32; 3], pub e_right: [f32; 3], pub e_up: [f32; 3], pub e_fwd: [f32; 3], pub scale: ReferenceScale }
impl Default for AnatomicalFrame { fn default() -> Self { Self::identity() } }

impl AnatomicalFrame {
    #[inline] pub fn identity() -> Self { Self { origin: [0.0; 3], e_right: [1.0, 0.0, 0.0], e_up: [0.0, 1.0, 0.0], e_fwd: [0.0, 0.0, 1.0], scale: ReferenceScale::default() } }
    pub fn from_right_up(origin: [f32; 3], right_hint: [f32; 3], up_axis: [f32; 3], scale: ReferenceScale) -> Self { let up = norm64(up_axis, [0.0, 1.0, 0.0]); let ro = ortho_unit(right_hint, up); Self { origin, e_right: to32(ro), e_up: to32(up), e_fwd: to32(norm64_raw(cross64(ro, up)).unwrap_or([0.0, 0.0, 1.0])), scale } }
    pub fn from_up_fwd(origin: [f32; 3], up_axis: [f32; 3], fwd_hint: [f32; 3], scale: ReferenceScale) -> Self { let up = norm64(up_axis, [0.0, 1.0, 0.0]); let fw = ortho_unit(fwd_hint, up); Self { origin, e_right: to32(norm64_raw(cross64(up, fw)).unwrap_or([1.0, 0.0, 0.0])), e_up: to32(up), e_fwd: to32(fw), scale } }
    #[inline] pub fn to_local(&self, p: [f32; 3]) -> [f32; 3] { self.dir_to_local_64([f64::from(p[0]) - f64::from(self.origin[0]), f64::from(p[1]) - f64::from(self.origin[1]), f64::from(p[2]) - f64::from(self.origin[2])]) }
    #[inline] pub fn dir_to_local(&self, v: [f32; 3]) -> [f32; 3] { self.dir_to_local_64([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]) }
    #[inline] fn dir_to_local_64(&self, d: [f64; 3]) -> [f32; 3] { [dot32_64(self.e_right, d), dot32_64(self.e_up, d), dot32_64(self.e_fwd, d)] }
    #[inline] pub fn to_world(&self, lp: [f32; 3]) -> [f32; 3] { [0, 1, 2].map(|k| (f64::from(self.origin[k]) + f64::from(lp[0]) * f64::from(self.e_right[k]) + f64::from(lp[1]) * f64::from(self.e_up[k]) + f64::from(lp[2]) * f64::from(self.e_fwd[k])) as f32) }
    pub fn map_positions(&self, pos: &[[f32; 3]]) -> Vec<[f32; 3]> { pos.iter().map(|&p| self.to_local(p)).collect() }
    pub fn map_landmarks(&self, lm: &BTreeMap<String, [f32; 3]>) -> BTreeMap<String, [f32; 3]> { lm.iter().map(|(k, &v)| (k.clone(), self.to_local(v))).collect() }
    #[inline] pub fn ratio(value_m: f32, ref_len_m: f32) -> f32 { if ref_len_m > 1e-6 { value_m / ref_len_m } else { 0.0 } }

    pub fn from_whole_body(asset: &AssetIR, pos: &[[f32; 3]]) -> Self {
        let (lm, jts, basis) = synced_anchors(asset, pos, AnchorScope::Body);
        let pick = |js: &[&str], ss: &[&str]| js.iter().find_map(|k| jts.get(*k).copied()).or_else(|| ss.iter().find_map(|k| lm.get(*k).copied()));
        let (hips, chest, neck) = (pick(&["hips", "pelvis"], &["bone.hips", "pelvis.seat"]), pick(&["chest", "spine2", "spine_upper", "spine1", "spine"], &["bone.chest", "bone.spine"]), pick(&["neck", "head"], &["bone.neck", "bone.head", "head.face.menton"]));
        let lr = pick_bilateral(&lm, &jts, &[("upperarm_l", "upperarm_r"), ("thigh_l", "thigh_r"), ("shoulder_l", "shoulder_r"), ("hand_l", "hand_r"), ("foot_l", "foot_r")]).or_else(|| loop_bilateral_pair(asset, pos));
        let origin = hips.or(chest).or_else(|| lr.map(|(l, r)| math3::scale(math3::add(l, r), 0.5))).unwrap_or([0.0; 3]);
        let mut f = build_consistent_frame(origin, basis, lr.and_then(|(l, r)| unit_diff(l, r)), hips.zip(neck.or(chest)).and_then(|(a, b)| unit_diff(b, a)), None);
        f.scale = measure_scales(pos, &lm, &jts, &f); f
    }

    pub fn from_head(asset: &AssetIR, pos: &[[f32; 3]]) -> Self {
        let (lm, jts, basis) = synced_anchors(asset, pos, AnchorScope::Head);
        let lr = pick_bilateral(&lm, &jts, &[("head.face.tragion_l", "head.face.tragion_r"), ("head.ear_l.top", "head.ear_r.top"), ("head.eye_l.pupil", "head.eye_r.pupil"), ("head.eye_l.center", "head.eye_r.center"), ("head.mouth.corner_l", "head.mouth.corner_r"), ("head.brow_l.inner", "head.brow_r.inner"), ("eye_l", "eye_r"), ("upperarm_l", "upperarm_r")]);
        let d_lr = lr.and_then(|(l, r)| unit_diff(l, r));
        let d_up = lm.get("head.mouth.stomion").zip(lm.get("head.face.glabella"))
            .or_else(|| lm.get("head.face.menton").zip(lm.get("head.face.glabella")))
            .or_else(|| jts.get("neck").zip(jts.get("head")))
            .or_else(|| lm.get("head.face.menton").zip(lm.get("head.vertex")))
            .or_else(|| lm.get("head.face.menton").zip(lm.get("head.mouth.stomion")))
            .or_else(|| lm.get("head.face.glabella").zip(lm.get("head.vertex")))
            .or_else(|| lm.get("head.eye_l.lower").zip(lm.get("head.eye_l.upper")))
            .or_else(|| lm.get("head.ear_l.bottom").zip(lm.get("head.ear_l.top")))
            .and_then(|(&a, &b)| unit_diff(b, a));
        let d_fwd = lm.get("head.face.tragion_l").zip(lm.get("head.face.glabella").or_else(|| lm.get("head.mouth.stomion"))).and_then(|(&tr, &fr)| { let (r, raw) = (d_lr.unwrap_or([1.0, 0.0, 0.0]), math3::sub(fr, tr)); unit_diff(math3::sub(raw, math3::scale(r, math3::dot(raw, r))), [0.0; 3]) });
        let mid = ["head.face.glabella", "head.face.menton", "head.mouth.stomion", "head.vertex", "head.hair.trichion", "head.eyes_mid"].iter().find_map(|k| lm.get(*k).copied()).or_else(|| lr.map(|(l, r)| math3::scale(math3::add(l, r), 0.5))).or_else(|| ["head", "neck", "chest", "hips"].iter().find_map(|k| jts.get(*k).copied()));
        let mut f = build_consistent_frame(mid.unwrap_or([0.0; 3]), basis, d_lr, d_up, d_fwd);
        if mid.is_none() {
            if let Some(&ec) = lm.get("head.eye_l.center").or_else(|| lm.get("head.eye_l.pupil")) { f.origin = math3::sub(ec, math3::scale(f.e_right, 0.032)); }
            else if let Some(&et) = lm.get("head.ear_l.top").or_else(|| lm.get("head.ear_l.front")) { f.origin = math3::sub(et, math3::scale(f.e_right, 0.074)); }
        }
        f.scale = measure_scales(pos, &lm, &jts, &f); f
    }

    pub fn from_foot(asset: &AssetIR, pos: &[[f32; 3]], side: &str) -> Self {
        let (is_r, tris) = (side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right"), asset.geometry.indices.as_chunks::<3>().0);
        let (fverts, ftris, tverts, nverts) = collect_foot_geom(asset, pos, tris, is_r);
        if fverts.len() < 8 { return Self::identity(); }
        let (c_foot, ss) = (centroid_idx(pos, &fverts), if is_r { "r" } else { "l" });
        let (_, _, vmin) = pca_axes(pos, &fverts, c_foot);
        let shin_c = asset.skeleton.as_ref().zip(asset.geometry.skin.as_ref())
            .and_then(|(sk, skin)| sk.find(&format!("shin_{ss}")).or_else(|| sk.find(&format!("knee_{ss}"))).and_then(|sb| single_bone_centroid(skin, pos, sb as u16)));
        let jt_up = (!asset.sockets.is_empty() || asset.skeleton.is_some()).then(|| {
            let jts = synced_joint_map(asset, pos);
            let jf = jts.get(&format!("foot_{ss}")).or_else(|| jts.get(&format!("ankle_{ss}"))).copied()?;
            let js = jts.get(&format!("shin_{ss}")).or_else(|| jts.get(&format!("knee_{ss}"))).copied()?;
            let len = math3::length(math3::sub(js, jf));
            let ok = shin_c.is_none_or(|cs| math3::length(math3::sub(cs, math3::scale(math3::add(jf, js), 0.5))) <= 0.25 * len.max(1e-3));
            ok.then(|| unit_diff(js, jf)).flatten()
        }).flatten();
        let u0 = jt_up.unwrap_or_else(|| {
            let sr = if let Some(cs) = shin_c { math3::sub(cs, c_foot) }
                else if nverts.len() >= 3 && tverts.len() >= 3 { math3::sub(centroid_idx(pos, &nverts), centroid_idx(pos, &tverts)) }
                else if tverts.len() >= 3 { math3::sub(c_foot, centroid_idx(pos, &tverts)) }
                else { [0.0, 1.0, 0.0] };
            if math3::dot(vmin, sr) >= 0.0 { vmin } else { math3::scale(vmin, -1.0) }
        });
        let d_rough = if tverts.len() >= 4 {
            let ts: BTreeSet<usize> = tverts.iter().copied().collect(); let tarsal: Vec<usize> = fverts.iter().copied().filter(|v| !ts.contains(v)).collect();
            unit_diff(centroid_idx(pos, &tverts), if tarsal.len() >= 4 { centroid_idx(pos, &tarsal) } else { c_foot }).unwrap_or_else(|| pca_axes(pos, &fverts, c_foot).0)
        } else { pca_axes(pos, &fverts, c_foot).0 };
        let (up, fwd) = plantar_and_ball(pos, tris, &ftris, &fverts, c_foot, u0, d_rough);
        let (mut f, mut y_min, mut z_lo, mut z_hi) = (Self::from_up_fwd(c_foot, up, fwd, ReferenceScale::default()), f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY);
        for &v in &fverts { let lp = f.to_local(pos[v]); y_min = y_min.min(lp[1]); z_lo = z_lo.min(lp[2]); z_hi = z_hi.max(lp[2]); }
        if y_min.is_finite() { f.origin = f.to_world([0.0, y_min, 0.0]); }
        if z_hi > z_lo { f.scale.foot_len = z_hi - z_lo; } f
    }

    pub fn from_hand(asset: &AssetIR, pos: &[[f32; 3]], side: &str) -> Self {
        let (s, (lm, jts, _)) = (if side.eq_ignore_ascii_case("r") || side.eq_ignore_ascii_case("right") { "r" } else { "l" }, synced_anchors(asset, pos, AnchorScope::Body));
        let get = |ns: &[String]| ns.iter().find_map(|n| jts.get(n).copied().or_else(|| lm.get(&format!("bone.{n}")).copied()));
        let (Some(w), Some(i1), Some(m1), Some(p1)) = (get(&[format!("hand_{s}"), format!("wrist_{s}")]), get(&[format!("index_1_{s}"), format!("finger_index_1_{s}")]), get(&[format!("middle_1_{s}"), format!("finger_middle_1_{s}")]), get(&[format!("pinky_1_{s}"), format!("little_1_{s}"), format!("finger_pinky_1_{s}")])) else { return Self::identity() };
        let palm_len = math3::length(math3::sub(m1, w)).max(1e-4); let (y_dist, rad_raw) = (math3::scale(math3::sub(m1, w), 1.0 / palm_len), math3::sub(i1, p1));
        let x_rad = math3::normalize(math3::sub(rad_raw, math3::scale(y_dist, math3::dot(rad_raw, y_dist))));
        let mut z_dor = math3::normalize(if s == "r" { math3::cross(y_dist, x_rad) } else { math3::cross(x_rad, y_dist) });
        if let Some(t1) = get(&[format!("thumb_1_{s}")]) { if math3::dot(math3::sub(t1, w), z_dor) > palm_len * 0.005 { z_dor = math3::scale(z_dor, -1.0); } }
        Self { origin: w, e_right: if s == "r" { math3::scale(x_rad, -1.0) } else { x_rad }, e_up: y_dist, e_fwd: z_dor, scale: ReferenceScale { palm_len, ..Default::default() } }
    }
}

pub fn infer_hair_style_family(asset: &AssetIR, pos: &[[f32; 3]], head_frame: &AnatomicalFrame) -> HairStyleFamily {
    let (lm, hh, mut min_y) = (head_frame.map_landmarks(&synced_anchors(asset, pos, AnchorScope::Head).0), head_frame.scale.effective_head_h(), f32::INFINITY);
    let menton_y = lm.get("head.face.menton").map_or(-0.56 * hh, |p| p[1]);
    for sm in &asset.geometry.submeshes {
        if classify_semantic_submesh(&sm.name, asset.materials.get(sm.material_index).map_or("", |m| m.name.as_str())) == SemanticClass::Hair {
            let e = ((sm.first_index + sm.index_count) as usize).min(asset.geometry.indices.len());
            for &vi in &asset.geometry.indices[(sm.first_index as usize).min(e)..e] { if let Some(&p) = pos.get(vi as usize) { min_y = min_y.min(head_frame.to_local(p)[1]); } }
        }
    }
    if !min_y.is_finite() || min_y >= menton_y + 0.18 * hh { HairStyleFamily::ShortCrop } else if min_y >= menton_y - 0.12 * hh { HairStyleFamily::Medium } else { HairStyleFamily::LongLayered }
}
pub fn hair_loft_bounds_mm_for(asset: &AssetIR, pos: &[[f32; 3]]) -> [f32; 2] { let f = AnatomicalFrame::from_head(asset, pos); f.scale.hair_loft_bounds_mm(infer_hair_style_family(asset, pos, &f)) }
pub(crate) fn synced_socket_map(asset: &AssetIR, pos: &[[f32; 3]]) -> BTreeMap<String, [f32; 3]> { synced_anchors(asset, pos, AnchorScope::Body).0 }
pub(crate) fn synced_joint_map(asset: &AssetIR, pos: &[[f32; 3]]) -> BTreeMap<String, [f32; 3]> { synced_anchors(asset, pos, AnchorScope::Body).1 }

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnchorScope { Body, Head }
type AnchorMaps = (BTreeMap<String, [f32; 3]>, BTreeMap<String, [f32; 3]>, Option<[[f32; 3]; 3]>);

fn synced_anchors(asset: &AssetIR, pos: &[[f32; 3]], scope: AnchorScope) -> AnchorMaps {
    let (mut lm, mut jts, mut basis, mut fb_basis) = (BTreeMap::new(), BTreeMap::new(), None, None);
    for s in &asset.sockets {
        let (p, b, _) = resolve_socket_world(asset, s);
        let (pri, sec) = match scope {
            AnchorScope::Head => (
                s.name.starts_with("head.face.") || s.name == "head.vertex" || s.name.starts_with("head.mouth.") || s.name.starts_with("head.hair."),
                s.name.starts_with("head.") && !s.name.starts_with("head.ear_") && !s.name.contains(".tip_"),
            ),
            AnchorScope::Body => (
                matches!(s.name.as_str(), "pelvis.seat" | "bone.hips" | "bone.pelvis" | "bone.spine" | "bone.chest" | "bone.neck" | "bone.head")
                    || s.name.starts_with("head.face.") || s.name == "head.vertex",
                !s.name.starts_with("bone.") && !s.name.starts_with("head.ear_") && !s.name.contains(".tip_") && !s.name.starts_with("hand."),
            ),
        };
        if basis.is_none() && pri { basis = Some(b); }
        if fb_basis.is_none() && sec { fb_basis = Some(b); }
        lm.insert(s.name.clone(), p);
    }
    if let Some(sk) = asset.skeleton.as_ref() {
        let ws = sk.world_transforms();
        let mut jt_fb = None;
        for (i, j) in sk.joints.iter().enumerate() {
            jts.insert(j.name.clone(), ws[i].t);
            let jb = [math3::normalize(ws[i].cols[0]), math3::normalize(ws[i].cols[1]), math3::normalize(ws[i].cols[2])];
            match scope {
                AnchorScope::Head => {
                    if basis.is_none() && j.name == "head" { basis = Some(jb); }
                    else if jt_fb.is_none() && j.name == "neck" { jt_fb = Some(jb); }
                }
                AnchorScope::Body if basis.is_none() && matches!(j.name.as_str(), "hips" | "pelvis" | "spine" | "chest" | "head") => basis = Some(jb),
                _ => {}
            }
        }
        if basis.is_none() { basis = jt_fb; }
    }
    if basis.is_none() { basis = fb_basis; }
    let moved = pos.len() == asset.geometry.positions.len() && !pos.is_empty() && pos != asset.geometry.positions;
    let sim = (scope == AnchorScope::Head && moved)
        .then(|| fit_head_cranial_similarity(asset, pos, jts.get("head").copied()))
        .flatten()
        .or_else(|| moved.then(|| fit_global_similarity(&asset.geometry.positions, pos)).flatten())
        .or_else(|| {
            let (sk, skin) = (asset.skeleton.as_ref()?, asset.geometry.skin.as_ref()?);
            let cents: BTreeMap<String, [f32; 3]> = sk.joints.iter().enumerate().filter_map(|(bi, j)| single_bone_centroid(skin, pos, bi as u16).map(|c| (j.name.clone(), c))).collect();
            let (&jh, &ch, &jf, &cf) = (jts.get("head").or_else(|| jts.get("chest"))?, cents.get("head").or_else(|| cents.get("chest"))?, jts.get("foot_l").or_else(|| jts.get("hips"))?, cents.get("foot_l").or_else(|| cents.get("hips"))?);
            let (dj, dc) = (math3::sub(jh, jf), math3::sub(ch, cf)); let (lj, lc) = (math3::length(dj), math3::length(dc));
            (lj > 1e-3 && lc > 1e-3 && (!(0.75..=1.35).contains(&(lc / lj)) || math3::dot(dj, dc) / (lj * lc) < 0.92 || math3::length(math3::sub(jh, ch)) > 0.65 * lc))
                .then(|| cents.iter().filter_map(|(n, &cp)| jts.get(n).map(|&jp| (jp, cp))).collect::<Vec<_>>()).and_then(|ps| fit_pairs_similarity(&ps))
        });
    if let Some((sc, rot, tr)) = sim {
        for p in lm.values_mut() { *p = apply_sim(*p, sc, &rot, tr); } for p in jts.values_mut() { *p = apply_sim(*p, sc, &rot, tr); }
        if let Some(b) = basis.as_mut() { for col in b.iter_mut() { *col = math3::normalize(mul3(&rot, *col)); } }
    }
    (lm, jts, basis)
}

fn fit_head_cranial_similarity(asset: &AssetIR, posed: &[[f32; 3]], head_t: Option<[f32; 3]>) -> Option<(f32, [[f32; 3]; 3], [f32; 3])> {
    let (sk, skin, rest) = (asset.skeleton.as_ref()?, asset.geometry.skin.as_ref()?, &asset.geometry.positions);
    let (hb, ht) = (sk.find("head")? as u16, head_t.unwrap_or([0.0; 3]));
    let cands: Vec<usize> = (0..rest.len())
        .filter(|&i| bone_w(skin, i, hb) >= 0.95 && rest[i][2] <= ht[2] && rest[i][0].abs() <= 0.068 && rest[i].iter().chain(&posed[i]).all(|v| v.is_finite()))
        .collect();
    if cands.len() < 12 { return None; }
    let pairs: Vec<([f32; 3], [f32; 3])> = cands.iter().step_by((cands.len() / 96).max(1)).map(|&i| (rest[i], posed[i])).collect();
    let ((sc, rot, tr), mut fit_e) = (fit_pairs_similarity(&pairs)?, 0.0f64);
    for &(r, p) in &pairs { let d = math3::sub(p, apply_sim(r, sc, &rot, tr)); fit_e += f64::from(math3::dot(d, d)); }
    let changed = (sc - 1.0).abs() > 1e-4 || math3::length(tr) > 1e-4 || (rot[0][0] + rot[1][1] + rot[2][2]) < 2.9999;
    (changed && fit_e < (pairs.len() as f64) * f64::from(0.0005 * sc * 0.0005 * sc)).then_some((sc, rot, tr))
}

fn build_consistent_frame(origin: [f32; 3], basis: Option<[[f32; 3]; 3]>, d_lr: Option<[f32; 3]>, d_up: Option<[f32; 3]>, d_fwd: Option<[f32; 3]>) -> AnatomicalFrame {
    if let Some(b) = basis.filter(|b| d_lr.is_none_or(|r| math3::dot(b[0], r) > 0.998) && d_up.is_none_or(|u| (d_lr.is_some() && math3::dot(b[1], u) > 0.90) || math3::dot(b[1], u) > 0.96) && d_fwd.is_none_or(|f| math3::dot(b[2], f) > 0.75)) {
        return AnatomicalFrame::from_right_up(origin, b[0], b[1], ReferenceScale::default());
    }
    match (d_lr, d_up, d_fwd) {
        (Some(r), Some(u), _) => AnatomicalFrame::from_right_up(origin, r, u, ReferenceScale::default()),
        (Some(r), None, Some(f)) => AnatomicalFrame::from_right_up(origin, r, math3::normalize(math3::cross(f, r)), ReferenceScale::default()),
        (None, Some(u), Some(f)) => AnatomicalFrame::from_up_fwd(origin, u, f, ReferenceScale::default()),
        (None, Some(u), None) => AnatomicalFrame::from_right_up(origin, [1.0, 0.0, 0.0], u, ReferenceScale::default()),
        (Some(r), None, None) => AnatomicalFrame::from_right_up(origin, r, [0.0, 1.0, 0.0], ReferenceScale::default()),
        _ => AnatomicalFrame { origin, ..AnatomicalFrame::identity() },
    }
}

fn measure_scales(pos: &[[f32; 3]], lm: &BTreeMap<String, [f32; 3]>, jts: &BTreeMap<String, [f32; 3]>, f: &AnatomicalFrame) -> ReferenceScale {
    let up_d = |a: [f32; 3], b: [f32; 3]| (math3::dot(math3::sub(b, a), f.e_up)).abs();
    let head_h = match (lm.get("head.face.menton"), lm.get("head.vertex")) {
        (Some(&m), Some(&v)) => up_d(m, v),
        (Some(&m), None) => lm.get("head.hair.trichion").map(|&t| up_d(m, t) / 0.78).or_else(|| lm.get("head.face.glabella").map(|&g| up_d(m, g) * (REF_HEAD_H_M / 0.130))).unwrap_or(0.0),
        (None, _) => lm.get("head.eye_l.pupil").zip(lm.get("head.eye_r.pupil")).map(|(&l, &r)| math3::length(math3::sub(l, r)) * (REF_HEAD_H_M / 0.064)).or_else(|| lm.get("head.face.glabella").zip(lm.get("head.vertex")).map(|(&g, &v)| up_d(g, v) * (REF_HEAD_H_M / 0.125))).unwrap_or(0.0),
    };
    let upper_third = lm.get("head.face.glabella").zip(lm.get("head.hair.trichion")).map(|(&g, &t)| up_d(g, t)).or_else(|| lm.get("head.face.glabella").zip(lm.get("head.vertex")).map(|(&g, &v)| 0.50 * up_d(g, v))).unwrap_or(if head_h > 0.0 { head_h * (REF_UPPER_THIRD_M / REF_HEAD_H_M) } else { 0.0 });
    let head_depth = lm.get("head.face.glabella").zip(lm.get("head.face.tragion_l")).map(|(&g, &t)| (math3::dot(math3::sub(g, t), f.e_fwd)).abs() * 2.05).unwrap_or(if head_h > 0.0 { head_h * (REF_HEAD_DEPTH_M / REF_HEAD_H_M) } else { 0.0 });
    let (mut y_lo, mut y_hi, mut chest_depth) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f32);
    for &p in pos { if p.iter().all(|c| c.is_finite()) { let y = f.to_local(p)[1]; y_lo = y_lo.min(y); y_hi = y_hi.max(y); } }
    let stature = if (jts.contains_key("hips") || jts.contains_key("thigh_l") || lm.contains_key("bone.hips") || lm.contains_key("pelvis.seat")) && y_hi > y_lo { y_hi - y_lo } else { 0.0 };
    if let Some(cy) = jts.get("chest").or_else(|| lm.get("bone.chest")).map(|&p| f.to_local(p)[1]) {
        let (band, mut zlo, mut zhi, mut n) = (if stature > 0.0 { 0.04 * stature } else { 0.07 }, f32::INFINITY, f32::NEG_INFINITY, 0usize);
        for &p in pos { let lp = f.to_local(p); if (lp[1] - cy).abs() <= band && lp[0].abs() <= band * 2.4 { zlo = zlo.min(lp[2]); zhi = zhi.max(lp[2]); n += 1; } }
        if n >= 8 && zhi > zlo { chest_depth = zhi - zlo; }
    }
    ReferenceScale { head_h, head_depth, upper_third, stature, chest_depth, foot_len: 0.0, palm_len: 0.0 }
}

fn pick_bilateral(lm: &BTreeMap<String, [f32; 3]>, jts: &BTreeMap<String, [f32; 3]>, pairs: &[(&str, &str)]) -> Option<([f32; 3], [f32; 3])> {
    pairs.iter().find_map(|&(l, r)| { let (pl, pr) = (lm.get(l).or_else(|| jts.get(l)).or_else(|| lm.get(&format!("bone.{l}"))).copied()?, lm.get(r).or_else(|| jts.get(r)).or_else(|| lm.get(&format!("bone.{r}"))).copied()?); (math3::length(math3::sub(pl, pr)) > 1e-4).then_some((pl, pr)) })
}
fn loop_bilateral_pair(asset: &AssetIR, pos: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    let (prov, tris) = (asset.provenance.as_ref()?, asset.geometry.indices.as_chunks::<3>().0);
    for nm in ["loop::limb.upper_arm", "loop::limb.thigh", "loop::limb.forearm", "loop::limb.calf"] {
        let Some(ent) = prov.find_handle(nm) else { continue }; let mut vs = BTreeSet::new();
        for &(s, e) in &ent.triangle_ranges { for &t in &tris[(s as usize).min(tris.len())..(e as usize).min(tris.len())] { for v in t { if (v as usize) < pos.len() { vs.insert(v as usize); } } } }
        let vl: Vec<usize> = vs.into_iter().collect(); if vl.len() < 8 { continue; }
        let ctr = centroid_idx(pos, &vl); let ax = pca_axes(pos, &vl, ctr).0;
        let (a, b): (Vec<usize>, Vec<usize>) = vl.into_iter().partition(|&v| math3::dot(math3::sub(pos[v], ctr), ax) >= 0.0);
        if a.len() >= 4 && b.len() >= 4 { return Some((centroid_idx(pos, &a), centroid_idx(pos, &b))); }
    }
    None
}

fn collect_foot_geom(asset: &AssetIR, pos: &[[f32; 3]], tris: &[[u32; 3]], is_r: bool) -> (Vec<usize>, Vec<usize>, Vec<usize>, Vec<usize>) {
    let (fb, mut tri_lp) = (asset.skeleton.as_ref().and_then(|s| s.find(if is_r { "foot_r" } else { "foot_l" })).map(|i| i as u16), vec![0u8; tris.len()]);
    if let Some(prov) = asset.provenance.as_ref() {
        for e in &prov.entries {
            let tag = match e.handle.as_str() { "loop::limb.foot" => 1, "loop::foot.toes" => 2, "loop::foot.nails" => 3, _ => 0 };
            if tag > 0 { for &(s, en) in &e.triangle_ranges { for slot in &mut tri_lp[(s as usize).min(tris.len())..(en as usize).min(tris.len())] { *slot = tag; } } }
        }
    }
    let (has_lp, mut cand_t, mut nail_v) = (tri_lp.iter().any(|&t| t == 1 || t == 2), Vec::new(), BTreeSet::new());
    for (ti, &t) in tris.iter().enumerate() {
        let idx = [t[0] as usize, t[1] as usize, t[2] as usize]; if idx.iter().any(|&v| v >= pos.len() || !pos[v].iter().all(|c| c.is_finite())) { continue; }
        if tri_lp[ti] == 3 { nail_v.extend(idx); } else if if let (Some(b), Some(sk)) = (fb, asset.geometry.skin.as_ref()) { idx.iter().any(|&v| bone_w(sk, v, b) >= 0.45) } else if has_lp { tri_lp[ti] == 1 || tri_lp[ti] == 2 } else { true } { cand_t.push(ti); }
    }
    if fb.is_none() && (!asset.sockets.is_empty() || asset.skeleton.is_some()) && !cand_t.is_empty() {
        let bf = AnatomicalFrame::from_whole_body(asset, pos);
        if cand_t.iter().any(|&ti| bf.to_local(pos[tris[ti][0] as usize])[0] > 0.015) && cand_t.iter().any(|&ti| bf.to_local(pos[tris[ti][0] as usize])[0] < -0.015) {
            cand_t.retain(|&ti| { let lx = bf.to_local(pos[tris[ti][0] as usize])[0]; if is_r { lx <= 0.005 } else { lx >= -0.005 } });
        }
    }
    let (mut fv, mut tv) = (BTreeSet::new(), BTreeSet::new());
    for &ti in &cand_t { for &v in &tris[ti] { fv.insert(v as usize); if tri_lp[ti] == 2 { tv.insert(v as usize); } } }
    (fv.into_iter().collect(), cand_t, tv.into_iter().collect(), nail_v.into_iter().collect())
}

fn plantar_and_ball(pos: &[[f32; 3]], tris: &[[u32; 3]], ftris: &[usize], fv: &[usize], ctr: [f32; 3], u0: [f32; 3], d_rough: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let fw_init = unit_diff(math3::sub(d_rough, math3::scale(u0, math3::dot(d_rough, u0))), [0.0; 3]).unwrap_or([0.0, 0.0, 1.0]);
    let u_init = unit_diff(math3::sub(u0, math3::scale(fw_init, math3::dot(u0, fw_init))), [0.0; 3]).unwrap_or(u0);
    let lat_init = unit_diff(math3::cross(u_init, fw_init), [0.0; 3]).unwrap_or([1.0, 0.0, 0.0]);
    let (mut h_lo, mut h_hi, mut z_lo, mut z_hi) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for &v in fv {
        let rel = math3::sub(pos[v], ctr);
        let (y, z) = (math3::dot(rel, u_init), math3::dot(rel, fw_init));
        h_lo = h_lo.min(y); h_hi = h_hi.max(y); z_lo = z_lo.min(z); z_hi = z_hi.max(z);
    }
    let (span_z, mut bx_lo, mut bx_hi) = ((z_hi - z_lo).max(1e-4), f32::INFINITY, f32::NEG_INFINITY);
    for &v in fv {
        let rel = math3::sub(pos[v], ctr);
        let tz = (math3::dot(rel, fw_init) - z_lo) / span_z;
        if (0.58..=0.80).contains(&tz) { let x = math3::dot(rel, lat_init); bx_lo = bx_lo.min(x); bx_hi = bx_hi.max(x); }
    }
    let (span_bx, pad_y) = ((bx_hi - bx_lo).max(1e-4), 0.003 * span_z);
    let pad_centroid = |pred: &dyn Fn(f32, f32) -> bool| -> Option<[f64; 3]> {
        let mut ymin = f32::INFINITY;
        for &v in fv {
            let rel = math3::sub(pos[v], ctr);
            let (tz, ux) = ((math3::dot(rel, fw_init) - z_lo) / span_z, (math3::dot(rel, lat_init) - bx_lo) / span_bx);
            if pred(tz, ux) { ymin = ymin.min(math3::dot(rel, u_init)); }
        }
        if !ymin.is_finite() { return None; }
        let (mut sum, mut n) = ([0.0f64; 3], 0usize);
        for &v in fv {
            let rel = math3::sub(pos[v], ctr);
            let (tz, ux, y) = ((math3::dot(rel, fw_init) - z_lo) / span_z, (math3::dot(rel, lat_init) - bx_lo) / span_bx, math3::dot(rel, u_init));
            if pred(tz, ux) && y <= ymin + pad_y { for k in 0..3 { sum[k] += f64::from(pos[v][k]); } n += 1; }
        }
        (n > 0).then(|| sum.map(|s| s / n as f64))
    };
    let tripod_up = pad_centroid(&|tz, _| (0.02..=0.24).contains(&tz))
        .zip(pad_centroid(&|tz, ux| (0.58..=0.80).contains(&tz) && ux <= 0.38))
        .zip(pad_centroid(&|tz, ux| (0.58..=0.80).contains(&tz) && ux >= 0.62))
        .and_then(|((ph, pa), pb)| {
            let n = cross64([pa[0] - ph[0], pa[1] - ph[1], pa[2] - ph[2]], [pb[0] - ph[0], pb[1] - ph[1], pb[2] - ph[2]]);
            let area2 = dot64(n, n).sqrt();
            (area2 > f64::from(1e-5 * span_z * span_z)).then(|| to32([n[0] / area2, n[1] / area2, n[2] / area2]))
        });
    let mut up = tripod_up.unwrap_or_else(|| {
        let (h_cut, mut acc) = (h_lo + 0.05 * (h_hi - h_lo).max(1e-4), [0.0f64; 3]);
        for &ti in ftris {
            let [a, b, c] = tris[ti].map(|i| pos[i as usize]);
            let (rel, rn) = (math3::sub(math3::scale(math3::add(math3::add(a, b), c), 1.0 / 3.0), ctr), math3::tri_normal(a, b, c));
            let tz = (math3::dot(rel, fw_init) - z_lo) / span_z;
            if math3::dot(rel, u_init) <= h_cut && (tz <= 0.24 || (0.58..=0.80).contains(&tz)) && math3::length(rn) > 1e-10 && math3::dot(rn, u_init) / math3::length(rn) < -0.75 {
                for k in 0..3 { acc[k] -= f64::from(rn[k]); }
            }
        }
        norm64_raw(acc).map_or(u_init, to32)
    });
    if math3::dot(up, u_init) < 0.0 { up = math3::scale(up, -1.0); }
    let (fw0, mut zlo, mut zhi) = (unit_diff(math3::sub(d_rough, math3::scale(up, math3::dot(d_rough, up))), [0.0; 3]).unwrap_or([0.0, 0.0, 1.0]), f32::INFINITY, f32::NEG_INFINITY);
    for &v in fv { let s = math3::dot(math3::sub(pos[v], ctr), fw0); zlo = zlo.min(s); zhi = zhi.max(s); }
    let (span, mut hc, mut hn, mut bc, mut bn) = ((zhi - zlo).max(1e-4), [0.0f64; 3], 0usize, [0.0f64; 3], 0usize);
    for &v in fv { let t = (math3::dot(math3::sub(pos[v], ctr), fw0) - zlo) / span; if t <= 0.16 { for k in 0..3 { hc[k] += f64::from(pos[v][k]); } hn += 1; } else if (0.62..=0.75).contains(&t) { for k in 0..3 { bc[k] += f64::from(pos[v][k]); } bn += 1; } }
    (up, if hn >= 3 && bn >= 3 { unit_diff(bc.map(|x| (x / bn as f64) as f32), hc.map(|x| (x / hn as f64) as f32)).unwrap_or(fw0) } else { fw0 })
}

fn fit_global_similarity(rest: &[[f32; 3]], posed: &[[f32; 3]]) -> Option<(f32, [[f32; 3]; 3], [f32; 3])> {
    let pairs: Vec<([f32; 3], [f32; 3])> = (0..rest.len()).step_by((rest.len() / 64).max(1)).filter(|&i| rest[i].iter().chain(&posed[i]).all(|v| v.is_finite())).map(|i| (rest[i], posed[i])).collect();
    let ((sc, rot, tr), mut raw_e, mut fit_e) = (fit_pairs_similarity(&pairs)?, 0.0f64, 0.0f64);
    for &(r, p) in &pairs { let (d0, d1) = (math3::sub(p, r), math3::sub(p, apply_sim(r, sc, &rot, tr))); raw_e += f64::from(math3::dot(d0, d0)); fit_e += f64::from(math3::dot(d1, d1)); }
    (((sc - 1.0).abs() > 1e-4 || math3::length(tr) > 1e-4 || (rot[0][0] + rot[1][1] + rot[2][2]) < 2.9999) && fit_e < 0.08 * raw_e.max(1e-12)).then_some((sc, rot, tr))
}
fn fit_pairs_similarity(pairs: &[([f32; 3], [f32; 3])]) -> Option<(f32, [[f32; 3]; 3], [f32; 3])> {
    if pairs.len() < 3 { return None; }
    let (inv, mut mr, mut mp, mut s, mut vr, mut vp) = (1.0 / pairs.len() as f64, [0.0f64; 3], [0.0f64; 3], [[0.0f64; 3]; 3], 0.0f64, 0.0f64);
    for &(r, p) in pairs { for k in 0..3 { mr[k] += f64::from(r[k]) * inv; mp[k] += f64::from(p[k]) * inv; } }
    for &(r, p) in pairs { let (dr, dp) = ([0, 1, 2].map(|k| f64::from(r[k]) - mr[k]), [0, 1, 2].map(|k| f64::from(p[k]) - mp[k])); vr += dot64(dr, dr); vp += dot64(dp, dp); for a in 0..3 { for b in 0..3 { s[a][b] += dr[a] * dp[b]; } } }
    if vr <= 1e-14 || vp <= 1e-14 { return None; }
    let (sc, mut n) = ((vp / vr).sqrt(), [[s[0][0] + s[1][1] + s[2][2], s[1][2] - s[2][1], s[2][0] - s[0][2], s[0][1] - s[1][0]], [s[1][2] - s[2][1], s[0][0] - s[1][1] - s[2][2], s[0][1] + s[1][0], s[2][0] + s[0][2]], [s[2][0] - s[0][2], s[0][1] + s[1][0], -s[0][0] + s[1][1] - s[2][2], s[1][2] + s[2][1]], [s[0][1] - s[1][0], s[2][0] + s[0][2], s[1][2] + s[2][1], -s[0][0] - s[1][1] + s[2][2]]]);
    let v = jacobi_sym(&mut n); let b = (0..4).max_by(|&a, &c| n[a][a].total_cmp(&n[c][c])).unwrap_or(0); let (qw, qx, qy, qz) = (v[0][b], v[1][b], v[2][b], v[3][b]);
    let rot = [[(1.0 - 2.0 * (qy * qy + qz * qz)) as f32, (2.0 * (qx * qy - qw * qz)) as f32, (2.0 * (qx * qz + qw * qy)) as f32], [(2.0 * (qx * qy + qw * qz)) as f32, (1.0 - 2.0 * (qx * qx + qz * qz)) as f32, (2.0 * (qy * qz - qw * qx)) as f32], [(2.0 * (qx * qz - qw * qy)) as f32, (2.0 * (qy * qz + qw * qx)) as f32, (1.0 - 2.0 * (qx * qx + qy * qy)) as f32]];
    let rmr = mul3(&rot, [mr[0] as f32, mr[1] as f32, mr[2] as f32]); Some((sc as f32, rot, [0, 1, 2].map(|k| (mp[k] - sc * f64::from(rmr[k])) as f32)))
}
fn single_bone_centroid(skin: &SkinWeightsIR, pos: &[[f32; 3]], bone: u16) -> Option<[f32; 3]> {
    let (mut acc, mut ws) = ([0.0f64; 3], 0.0f64); for (vi, &p) in pos.iter().enumerate() { let w = bone_w(skin, vi, bone); if w >= 0.35 && p.iter().all(|c| c.is_finite()) { let ww = f64::from(w * w); for k in 0..3 { acc[k] += ww * f64::from(p[k]); } ws += ww; } }
    (ws > 1e-6).then(|| [(acc[0] / ws) as f32, (acc[1] / ws) as f32, (acc[2] / ws) as f32])
}
fn pca_axes(pos: &[[f32; 3]], vs: &[usize], ctr: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let mut c = [[0.0f64; 3]; 3]; for &vi in vs { let d = [0, 1, 2].map(|k| f64::from(pos[vi][k] - ctr[k])); for a in 0..3 { for b in 0..3 { c[a][b] += d[a] * d[b]; } } }
    let (v, mut ord) = (jacobi_sym(&mut c), [0usize, 1, 2]); ord.sort_by(|&a, &b| c[b][b].total_cmp(&c[a][a]));
    let col = |j: usize| to32(norm64([v[0][j] as f32, v[1][j] as f32, v[2][j] as f32], [0.0, 1.0, 0.0])); (col(ord[0]), col(ord[1]), col(ord[2]))
}
fn jacobi_sym<const N: usize>(a: &mut [[f64; N]; N]) -> [[f64; N]; N] {
    let mut v = [[0.0; N]; N]; for (i, row) in v.iter_mut().enumerate() { row[i] = 1.0; }
    for _ in 0..16 {
        let (mut p, mut q, mut mx) = (0usize, 1usize, 0.0f64); for (i, row) in a.iter().enumerate() { for (j, &val) in row.iter().enumerate().skip(i + 1) { if val.abs() > mx { mx = val.abs(); p = i; q = j; } } }
        if mx < 1e-15 { break; }
        let (sn, cs) = dmath::sin_cos_f64(0.5 * dmath::atan2_f64(2.0 * a[p][q], a[p][p] - a[q][q]));
        for (ar, vr) in a.iter_mut().zip(v.iter_mut()) { let (ap, aq, vp, vq) = (ar[p], ar[q], vr[p], vr[q]); ar[p] = cs * ap + sn * aq; ar[q] = -sn * ap + cs * aq; vr[p] = cs * vp + sn * vq; vr[q] = -sn * vp + cs * vq; }
        let (rp, rq) = (a[p], a[q]); for k in 0..N { a[p][k] = cs * rp[k] + sn * rq[k]; a[q][k] = -sn * rp[k] + cs * rq[k]; }
    }
    v
}
fn centroid_idx(pos: &[[f32; 3]], vs: &[usize]) -> [f32; 3] { if vs.is_empty() { return [0.0; 3]; } let (mut s, inv) = ([0.0f64; 3], 1.0 / vs.len() as f64); for &v in vs { for k in 0..3 { s[k] += f64::from(pos[v][k]) * inv; } } [s[0] as f32, s[1] as f32, s[2] as f32] }
fn bone_w(skin: &SkinWeightsIR, v: usize, bone: u16) -> f32 { match skin { SkinWeightsIR::Four { joints, weights } if v < joints.len() => (0..4).filter(|&k| joints[v][k] == bone).map(|k| weights[v][k]).sum(), SkinWeightsIR::Eight { joints, weights } if v < joints.len() => (0..8).filter(|&k| joints[v][k] == bone).map(|k| weights[v][k]).sum(), _ => 0.0 } }
#[inline] fn ortho_unit(h: [f32; 3], ax: [f64; 3]) -> [f64; 3] { let hv = [f64::from(h[0]), f64::from(h[1]), f64::from(h[2])]; let d = dot64(hv, ax); norm64_raw([hv[0] - d * ax[0], hv[1] - d * ax[1], hv[2] - d * ax[2]]).unwrap_or_else(|| norm64_raw(cross64(if ax[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }, ax)).unwrap_or([1.0, 0.0, 0.0])) }
#[inline] fn mul3(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] { [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2]) } #[inline] fn apply_sim(p: [f32; 3], sc: f32, rot: &[[f32; 3]; 3], tr: [f32; 3]) -> [f32; 3] { math3::add(math3::scale(mul3(rot, p), sc), tr) }
#[inline] fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] } #[inline] fn dot32_64(a: [f32; 3], b: [f64; 3]) -> f32 { (f64::from(a[0]) * b[0] + f64::from(a[1]) * b[1] + f64::from(a[2]) * b[2]) as f32 }
#[inline] fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] } #[inline] fn to32(v: [f64; 3]) -> [f32; 3] { [v[0] as f32, v[1] as f32, v[2] as f32] }
#[inline] fn norm64_raw(v: [f64; 3]) -> Option<[f64; 3]> { let l = dot64(v, v).sqrt(); (l.is_finite() && l > 1e-9).then(|| [v[0] / l, v[1] / l, v[2] / l]) } #[inline] fn norm64(v: [f32; 3], fb: [f64; 3]) -> [f64; 3] { norm64_raw([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]).unwrap_or(fb) }
#[inline] fn unit_diff(b: [f32; 3], a: [f32; 3]) -> Option<[f32; 3]> { norm64_raw([f64::from(b[0]) - f64::from(a[0]), f64::from(b[1]) - f64::from(a[1]), f64::from(b[2]) - f64::from(a[2])]).map(to32) }

#[cfg(test)]
mod tests {
    use super::*; use specula_asset_ir::{GeometryIR, SocketIR};
    #[test] fn head_frame_se3_and_scale_invariance() {
        let sk = |n: &str, p: [f32; 3]| SocketIR { name: n.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
        let mut a = AssetIR::new("se3_head"); a.geometry = GeometryIR { positions: vec![[0.0, 1.54, 0.08], [0.0, 1.77, 0.02], [0.032, 1.65, 0.085], [-0.032, 1.65, 0.085]], ..Default::default() };
        a.sockets = vec![sk("head.face.menton", [0.0, 1.54, 0.08]), sk("head.vertex", [0.0, 1.77, 0.02]), sk("head.face.glabella", [0.0, 1.66, 0.095]), sk("head.eye_l.pupil", [0.032, 1.65, 0.085]), sk("head.eye_r.pupil", [-0.032, 1.65, 0.085])];
        let (f0, (sy, cy), (sp, cp)) = (AnatomicalFrame::from_head(&a, &a.geometry.positions), dmath::sin_cos(37.0_f32.to_radians()), dmath::sin_cos(22.0_f32.to_radians()));
        for sc in [0.25f32, 1.0, 2.5] {
            let tp: Vec<[f32; 3]> = a.geometry.positions.iter().map(|&p| { let p1 = [p[0] * sc, (p[1] * cp - p[2] * sp) * sc, (p[1] * sp + p[2] * cp) * sc]; [p1[0] * cy + p1[2] * sy - 10.0, p1[1] + 4.0, -p1[0] * sy + p1[2] * cy + 7.0] }).collect();
            let f1 = AnatomicalFrame::from_head(&a, &tp); assert!((f1.scale.head_h / sc - f0.scale.head_h).abs() < 1e-4);
            for (&p0, &p1) in a.geometry.positions.iter().zip(&tp) { assert!(math3::length(math3::sub(f0.to_local(p0), math3::scale(f1.to_local(p1), 1.0 / sc))) < 1e-4); }
        }
    }

    #[test] fn head_frame_ignores_ear_tilt_and_limb_bone_sockets() {
        let sk = |n: &str, p: [f32; 3], q: [f32; 4]| SocketIR { name: n.into(), parent_joint: None, position: p, rotation: q, scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() };
        let mut a = AssetIR::new("ear_tilt_head");
        a.geometry = GeometryIR { positions: vec![[0.0, 1.54, 0.08], [0.0, 1.77, 0.02]], ..Default::default() };
        a.sockets = vec![
            sk("bone.ankle_l", [0.09, 0.08, 0.0], [0.70710677, 0.0, 0.0, 0.70710677]),
            sk("head.ear_l.bottom", [0.075, 1.59, -0.004], [0.0, 0.0, 0.0, 1.0]),
            sk("head.ear_l.top", [0.075, 1.65, -0.020], [0.0, 0.0, 0.0, 1.0]),
            sk("head.ear_r.top", [-0.075, 1.65, -0.020], [0.0, 0.0, 0.0, 1.0]),
            sk("head.face.glabella", [0.0, 1.66, 0.095], [0.0, 0.0, 0.0, 1.0]),
            sk("head.mouth.stomion", [0.0, 1.59, 0.095], [0.0, 0.0, 0.0, 1.0]),
        ];
        let f = AnatomicalFrame::from_head(&a, &a.geometry.positions);
        assert!(f.e_up[1] > 0.999 && f.e_fwd[2] > 0.999, "15-deg ear tilt leaked into head frame: {f:?}");
    }

    #[test] fn foot_frame_tripod_ignores_medial_arch_vault() {
        let mut g = GeometryIR::default();
        for iz in 0..=8usize {
            let z = iz as f32 * 0.032;
            let uz = z / 0.256;
            let arch = if (0.28..=0.56).contains(&uz) { 0.018 } else { 0.0 };
            for ix in 0..4usize {
                let x = 0.05 + ix as f32 * 0.030;
                g.positions.push([x, if ix <= 1 { arch } else { 0.0 }, z]);
                g.positions.push([x, 0.042, z]);
            }
        }
        for r in 0..8u32 { for c in 0..7u32 {
            let (a, b, d, e) = (r * 8 + c, r * 8 + c + 1, (r + 1) * 8 + c, (r + 1) * 8 + c + 1);
            g.indices.extend_from_slice(&[a, b, e, a, e, d]);
        } }
        let mut ir = AssetIR::new("tripod_foot"); ir.geometry = g;
        let f = AnatomicalFrame::from_foot(&ir, &ir.geometry.positions, "l");
        assert!(f.e_up[1] > 0.9998 && f.e_up[0].abs() < 1e-3, "medial arch rolled foot e_up: {:?}", f.e_up);
    }
}
