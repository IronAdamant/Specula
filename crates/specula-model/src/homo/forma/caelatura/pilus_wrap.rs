//! Pose-space surface-frame wrap skinning & cheek-jaw non-penetration solver (`pilus_wrap`).
//!
//! Replaces pure-translation attachment transfer with orthonormal smooth-normal surface-frame
//! wrap deformation (`transfer_wrapped_deltas`) and closes the lower-cheek / mouth-corner
//! clearance blind spot in exact GPU-parity posed LBS space (`enforce_cheek_jaw_posed_wrap_clearance`).
//!
//! Strictly deterministic `f64` + `crate::dmath`, `BTreeMap` only, zero `unsafe`.

use std::collections::BTreeMap;

use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::mesh::MeshData;
use crate::morph::{CorrectiveTarget, MorphDelta, MorphTarget};
use crate::rig::Rig;

use super::elastic_face::{build_jaw_only_skin_mats, vert_skin_affine};
use super::facs_morphs::{classify_attach_part, closest_pt_tri_bary_f64, AttachBinding, AttachKind};

pub(crate) type D3 = [f64; 3];

#[inline] fn f32_d3(v: [f32; 3]) -> D3 { [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])] }
#[inline] fn add3(a: D3, b: D3) -> D3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
#[inline] fn sub3(a: D3, b: D3) -> D3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline] fn scale3(a: D3, s: f64) -> D3 { [a[0] * s, a[1] * s, a[2] * s] }
#[inline] fn dot3(a: D3, b: D3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
#[inline] fn cross3(a: D3, b: D3) -> D3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline] fn norm3(a: D3) -> f64 { dot3(a, a).sqrt() }
#[inline] fn unit3(a: D3) -> D3 { let l = norm3(a); if l > 1e-12 { scale3(a, 1.0 / l) } else { [0.0; 3] } }
#[inline] fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
#[inline] fn bary_d3(b: D3, p0: D3, p1: D3, p2: D3) -> D3 { add3(add3(scale3(p0, b[0]), scale3(p1, b[1])), scale3(p2, b[2])) }

struct DenseGrid { min: D3, inv_cell: f64, dims: [usize; 3], cells: Vec<Vec<usize>> }

impl DenseGrid {
    fn from_points(pts: impl Iterator<Item = (usize, D3)>, cell: f64) -> Self {
        let items: Vec<(usize, D3)> = pts.collect();
        if items.is_empty() { return Self { min: [0.0; 3], inv_cell: 1.0 / cell.max(1e-4), dims: [1, 1, 1], cells: vec![Vec::new()] }; }
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &(_, p) in &items { for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); } }
        let inv = 1.0 / cell.max(1e-4);
        let dims = [
            ((dmath::floor_f64((hi[0] - lo[0]) * inv) as isize).max(0) as usize + 1).clamp(1, 64),
            ((dmath::floor_f64((hi[1] - lo[1]) * inv) as isize).max(0) as usize + 1).clamp(1, 64),
            ((dmath::floor_f64((hi[2] - lo[2]) * inv) as isize).max(0) as usize + 1).clamp(1, 64),
        ];
        let mut cells = vec![Vec::new(); dims[0] * dims[1] * dims[2]];
        for (id, p) in items {
            let ix = (dmath::floor_f64((p[0] - lo[0]) * inv) as isize).clamp(0, dims[0] as isize - 1) as usize;
            let iy = (dmath::floor_f64((p[1] - lo[1]) * inv) as isize).clamp(0, dims[1] as isize - 1) as usize;
            let iz = (dmath::floor_f64((p[2] - lo[2]) * inv) as isize).clamp(0, dims[2] as isize - 1) as usize;
            cells[(iz * dims[1] + iy) * dims[0] + ix].push(id);
        }
        Self { min: lo, inv_cell: inv, dims, cells }
    }
    #[inline]
    fn visit_nb(&self, p: D3, r: isize, mut f: impl FnMut(usize)) {
        let cx = (dmath::floor_f64((p[0] - self.min[0]) * self.inv_cell) as isize).clamp(0, self.dims[0] as isize - 1);
        let cy = (dmath::floor_f64((p[1] - self.min[1]) * self.inv_cell) as isize).clamp(0, self.dims[1] as isize - 1);
        let cz = (dmath::floor_f64((p[2] - self.min[2]) * self.inv_cell) as isize).clamp(0, self.dims[2] as isize - 1);
        let (x0, x1) = ((cx - r).max(0), (cx + r).min(self.dims[0] as isize - 1));
        let (y0, y1) = ((cy - r).max(0), (cy + r).min(self.dims[1] as isize - 1));
        let (z0, z1) = ((cz - r).max(0), (cz + r).min(self.dims[2] as isize - 1));
        if x0 > x1 || y0 > y1 || z0 > z1 { return; }
        for iz in z0..=z1 {
            let zb = iz as usize * self.dims[1];
            for iy in y0..=y1 {
                let yb = (zb + iy as usize) * self.dims[0];
                for ix in x0..=x1 { for &id in &self.cells[yb + ix as usize] { f(id); } }
            }
        }
    }
}

/// Area-weighted smooth vertex normals on host skin triangles (deterministic ascending triangle order).
pub(crate) fn compute_smooth_skin_normals(positions: &[D3], skin_tris: &[[usize; 3]], nv: usize) -> Vec<D3> {
    let mut acc = vec![[0.0f64; 3]; nv];
    for &[a, b, c] in skin_tris {
        if a >= nv || b >= nv || c >= nv { continue; }
        let cr = cross3(sub3(positions[b], positions[a]), sub3(positions[c], positions[a]));
        for vi in [a, b, c] { acc[vi] = add3(acc[vi], cr); }
    }
    for n in &mut acc { *n = unit3(*n); }
    acc
}

/// Orthonormal right-handed surface basis `(t, b, n)` from smooth normal + projected edge `p1 - p0`
/// (with deterministic fallback when `p1 - p0` is degenerate or parallel to `n`).
pub(crate) fn build_surface_frame(p0: D3, p1: D3, p2: D3, n_smooth: D3) -> (D3, D3, D3) {
    let n = if norm3(n_smooth) > 1e-12 { unit3(n_smooth) } else {
        let f = cross3(sub3(p1, p0), sub3(p2, p0));
        if norm3(f) > 1e-12 { unit3(f) } else { [0.0, 0.0, 1.0] }
    };
    let proj = |e: D3| -> Option<D3> {
        let ep = sub3(e, scale3(n, dot3(e, n)));
        let l = norm3(ep);
        (l > 1e-10).then(|| scale3(ep, 1.0 / l))
    };
    let t = proj(sub3(p1, p0)).or_else(|| proj(sub3(p2, p0))).unwrap_or_else(|| {
        let ax = if n[0].abs() <= n[1].abs() && n[0].abs() <= n[2].abs() { [1.0, 0.0, 0.0] }
            else if n[1].abs() <= n[2].abs() { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        unit3(cross3(ax, n))
    });
    (t, unit3(cross3(n, t)), n)
}

/// Precomputed host skin rest positions, smooth normals, and bound-incident triangle subset for
/// fast deterministic surface-frame wrap transfer across all legacy, atomic, and corrective shapes.
pub(crate) struct WrapSkinData {
    pub(crate) rest_pos: Vec<D3>,
    pub(crate) rest_nrms: Vec<D3>,
    pub(crate) bound_skin_tris: Vec<[usize; 3]>,
    pub(crate) bound_verts: Vec<usize>,
}

/// Builds [`WrapSkinData`] covering every host skin triangle incident to any vertex referenced by
/// `bindings` in strict ascending triangle order (bit-identical smooth normals at all bound vertices).
pub(super) fn build_wrap_skin_data(mesh: &MeshData, is_skin_v: &[bool], bindings: &[AttachBinding]) -> WrapSkinData {
    let nv = mesh.positions.len();
    let rest_pos: Vec<D3> = mesh.positions.iter().map(|&p| f32_d3(p)).collect();
    let mut is_bound_sv = vec![false; nv];
    for b in bindings { for &sv in &b.tri { if sv < nv { is_bound_sv[sv] = true; } } }
    let (mut bound_skin_tris, mut seen_v, mut bound_verts) = (Vec::new(), vec![false; nv], Vec::new());
    for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) { continue; }
        if matches!(mesh.tri_loops.get(ti).and_then(|o| o.as_deref()), Some("face.oral_cavity" | "face.eye_socket")) { continue; }
        if is_bound_sv[a] || is_bound_sv[b] || is_bound_sv[c] {
            bound_skin_tris.push([a, b, c]);
            for vi in [a, b, c] { if !seen_v[vi] { seen_v[vi] = true; bound_verts.push(vi); } }
        }
    }
    let rest_nrms = compute_smooth_skin_normals(&rest_pos, &bound_skin_tris, nv);
    WrapSkinData { rest_pos, rest_nrms, bound_skin_tris, bound_verts }
}

/// Upgrades morph-delta transfer on facial attachments (`Brow`, `Lash`, `Beard`/`Mustache`) from
/// pure translation to smooth surface-frame rotated wrap deformation `(t0, b0, n0) -> (t', b', n')`.
/// Cranial scalp hair (absent from `bindings`) stays 100% static; zero-delta host triangles emit
/// zero attachment delta (exact unilateral isolation).
#[allow(clippy::too_many_arguments)]
pub(super) fn transfer_wrapped_deltas(
    mesh: &MeshData,
    wrap: &WrapSkinData,
    bindings: &[AttachBinding],
    face_scale: f64,
    deltas: &mut Vec<MorphDelta>,
    scratch: &mut [([f32; 3], [f32; 3])],
    touched: &mut Vec<usize>,
) {
    let nv = mesh.positions.len();
    if bindings.is_empty() || deltas.is_empty() || scratch.len() < nv { return; }
    touched.clear();
    for d in deltas.iter() {
        let vi = d.vert as usize;
        if vi < nv {
            if scratch[vi].0 == [0.0; 3] && scratch[vi].1 == [0.0; 3] { touched.push(vi); }
            for k in 0..3 { scratch[vi].0[k] += d.dpos[k]; scratch[vi].1[k] += d.dnrm[k]; }
        }
    }
    let mut def_nrms = vec![[0.0f64; 3]; nv];
    for &[a, b, c] in &wrap.bound_skin_tris {
        let (pa, pb, pc) = (add3(wrap.rest_pos[a], f32_d3(scratch[a].0)), add3(wrap.rest_pos[b], f32_d3(scratch[b].0)), add3(wrap.rest_pos[c], f32_d3(scratch[c].0)));
        let cr = cross3(sub3(pb, pa), sub3(pc, pa));
        for vi in [a, b, c] { def_nrms[vi] = add3(def_nrms[vi], cr); }
    }
    for &vi in &wrap.bound_verts { def_nrms[vi] = unit3(def_nrms[vi]); }
    let s = face_scale.max(0.5);
    for b in bindings {
        let [v0, v1, v2] = b.tri;
        if v0 >= nv || v1 >= nv || v2 >= nv || b.vert >= nv { continue; }
        let ((dp0, dn0), (dp1, dn1), (dp2, dn2)) = (scratch[v0], scratch[v1], scratch[v2]);
        let any_dp = dp0 != [0.0; 3] || dp1 != [0.0; 3] || dp2 != [0.0; 3];
        if !any_dp && dn0 == [0.0; 3] && dn1 == [0.0; 3] && dn2 == [0.0; 3] { continue; }
        let dp_trans = bary_d3(b.bary, f32_d3(dp0), f32_d3(dp1), f32_d3(dp2));
        let dn_bary = bary_d3(b.bary, f32_d3(dn0), f32_d3(dn1), f32_d3(dn2));
        let (dp, dn) = if any_dp {
            let (p0, p1, p2) = (wrap.rest_pos[v0], wrap.rest_pos[v1], wrap.rest_pos[v2]);
            let (q0a, q1a, q2a) = (add3(p0, f32_d3(dp0)), add3(p1, f32_d3(dp1)), add3(p2, f32_d3(dp2)));
            let n0_s = bary_d3(b.bary, wrap.rest_nrms[v0], wrap.rest_nrms[v1], wrap.rest_nrms[v2]);
            let n1_s = bary_d3(b.bary, def_nrms[v0], def_nrms[v1], def_nrms[v2]);
            let ((t0, b0, n0), (t1, b1, n1)) = (build_surface_frame(p0, p1, p2, n0_s), build_surface_frame(q0a, q1a, q2a, n1_s));
            let off = sub3(wrap.rest_pos[b.vert], bary_d3(b.bary, p0, p1, p2));
            let dist = norm3(off);
            let guard = smoothstep(-0.25, 0.25, dot3(n0, n1));
            let rot_w = (1.0 - smoothstep(0.010 * s, 0.022 * s, dist)) * if b.kind == AttachKind::Lash { 0.15 } else { 1.0 } * guard;
            let rot_v = |u: D3| add3(add3(scale3(t1, dot3(u, t0)), scale3(b1, dot3(u, b0))), scale3(n1, dot3(u, n0)));
            let dp_w = add3(dp_trans, scale3(sub3(rot_v(off), off), rot_w));
            let dn_w = if b.vert < mesh.normals.len() {
                let vn0 = unit3(f32_d3(mesh.normals[b.vert]));
                let nw = (1.0 - smoothstep(0.015 * s, 0.035 * s, dist)) * guard;
                add3(scale3(dn_bary, 1.0 - nw), scale3(sub3(rot_v(vn0), vn0), nw))
            } else { dn_bary };
            (dp_w, dn_w)
        } else { (dp_trans, dn_bary) };
        if dot3(dp, dp) > 2.25e-10 || dot3(dn, dn) > 2.25e-8 {
            deltas.push(MorphDelta { vert: b.vert as u32, dpos: [dp[0] as f32, dp[1] as f32, dp[2] as f32], dnrm: [dn[0] as f32, dn[1] as f32, dn[2] as f32] });
        }
    }
    for &vi in touched.iter() { scratch[vi] = ([0.0; 3], [0.0; 3]); }
}

/// Configuration for one coupled-expression posed-LBS cheek/jaw beard wrap clearance pass.
pub(crate) struct PosedWrapSpec<'a> {
    pub(crate) weights: &'a [(&'a str, f32)],
    pub(crate) jaw_deg: f64,
    pub(crate) target_weight: f64,
    pub(crate) min_clear_m: f64,
    pub(crate) max_drift_m: f64,
    pub(crate) max_push_m: f64,
}

struct SkinField<'a> { pos: &'a [D3], nrms: &'a [D3], tris: &'a [[usize; 3]], grid: DenseGrid, max_r2: f64 }

impl<'a> SkinField<'a> {
    fn new(pos: &'a [D3], nrms: &'a [D3], tris: &'a [[usize; 3]], cell: f64, max_r2: f64) -> Self {
        let grid = DenseGrid::from_points(
            tris.iter().enumerate().map(|(ti, &[a, b, c])| (ti, scale3(add3(add3(pos[a], pos[b]), pos[c]), 1.0 / 3.0))),
            cell,
        );
        Self { pos, nrms, tris, grid, max_r2 }
    }
    fn query(&self, p: D3) -> Option<(f64, D3)> {
        let mut best: Option<(f64, f64, D3)> = None;
        self.grid.visit_nb(p, 1, |ti| {
            let [a, b, c] = self.tris[ti];
            let (pa, pb, pc) = (self.pos[a], self.pos[b], self.pos[c]);
            let (d2, bary) = closest_pt_tri_bary_f64(p, pa, pb, pc);
            if d2 <= self.max_r2 && best.is_none_or(|(bd2, _, _)| d2 < bd2) {
                let ns_raw = bary_d3(bary, self.nrms[a], self.nrms[b], self.nrms[c]);
                let n_s = if norm3(ns_raw) > 1e-12 { unit3(ns_raw) } else { unit3(cross3(sub3(pb, pa), sub3(pc, pa))) };
                best = Some((d2, dot3(sub3(p, bary_d3(bary, pa, pb, pc)), n_s), n_s));
            }
        });
        best.map(|(_, sd, n)| (sd, n))
    }
}

/// Posed-LBS cheek/jaw surface wrap & non-penetration solver for beard/cheek/mustache vertices.
/// Closes the lower-cheek / mouth-corner bridge blind spot (`w_jaw < 0.35` & `4b` cards up to
/// `stom + 14 mm`), enforces smooth-normal vertex + card-chord clearance, clamps total V3-3 drift
/// `|cp - cr| <= 4.15 mm`, and un-skins posed residuals via exact blended `vert_skin_affine`.
pub(crate) fn enforce_cheek_jaw_posed_wrap_clearance(
    mesh: &MeshData,
    lm: &HeadLandmarks,
    rig: &Rig,
    is_skin_v: &[bool],
    atomic: &[MorphTarget],
    correctives: &[CorrectiveTarget],
    spec: &PosedWrapSpec<'_>,
) -> BTreeMap<usize, [f32; 3]> {
    let nv = mesh.positions.len();
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
    let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
    let drift_cap = spec.max_drift_m.min(0.00415);

    // 1. Evaluate exact GPU-parity posed LBS positions.
    let mut posed_f32 = mesh.positions.clone();
    for &(nm, w) in spec.weights {
        if w.abs() < 1e-6 { continue; }
        let ds = atomic.iter().find(|m| m.name == nm).map(|m| m.deltas.as_slice())
            .or_else(|| correctives.iter().find(|c| c.name == nm).map(|c| c.deltas.as_slice()));
        if let Some(deltas) = ds {
            for d in deltas {
                let vi = d.vert as usize;
                if vi < nv { for k in 0..3 { posed_f32[vi][k] += d.dpos[k] * w; } }
            }
        }
    }
    let mats = build_jaw_only_skin_mats(rig, spec.jaw_deg);
    let has_lbs = mesh.joints.len() == nv && mesh.weights.len() == nv && !mats.is_empty();
    let rest_d3: Vec<D3> = mesh.positions.iter().map(|&p| f32_d3(p)).collect();
    let posed_d3: Vec<D3> = (0..nv).map(|vi| {
        let p = f32_d3(posed_f32[vi]);
        if has_lbs { vert_skin_affine(mesh, &mats, vi).apply(p) } else { p }
    }).collect();

    // 2. Collect cheek/jaw/chin host skin triangles & compute smooth rest + posed normals.
    let (mut skin_tris, mut rest_skin_verts, mut seen_sk) = (Vec::new(), Vec::new(), vec![false; nv]);
    for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) { continue; }
        if matches!(mesh.tri_loops.get(ti).and_then(|o| o.as_deref()), Some("face.oral_cavity" | "face.eye_socket")) { continue; }
        let (cy, cz) = ((rest_d3[a][1] + rest_d3[b][1] + rest_d3[c][1]) / 3.0, (rest_d3[a][2] + rest_d3[b][2] + rest_d3[c][2]) / 3.0);
        if cy >= menton[1] - 0.028 * s && cy <= stom[1] + 0.034 * s && cz >= menton[2] - 0.092 * s {
            skin_tris.push([a, b, c]);
            for v in [a, b, c] { if !seen_sk[v] && rest_d3[v][1] >= menton[1] - 0.018 * s { seen_sk[v] = true; rest_skin_verts.push(v); } }
        }
    }
    if skin_tris.is_empty() { return BTreeMap::new(); }
    let (rest_nrms, posed_nrms) = (compute_smooth_skin_normals(&rest_d3, &skin_tris, nv), compute_smooth_skin_normals(&posed_d3, &skin_tris, nv));
    let (cell, max_r2) = (0.008 * s, (0.018 * s) * (0.018 * s));
    let (rest_sf, posed_sf) = (SkinField::new(&rest_d3, &rest_nrms, &skin_tris, cell, max_r2), SkinField::new(&posed_d3, &posed_nrms, &skin_tris, cell, max_r2));
    let sv_grid = DenseGrid::from_points(rest_skin_verts.iter().map(|&sv| (sv, rest_d3[sv])), cell);
    let posed_sv_grid = DenseGrid::from_points(rest_skin_verts.iter().map(|&sv| (sv, posed_d3[sv])), cell);

    // 3. Collect ALL beard & cheek-bridge vertices/triangles (excluding ONLY oral aperture corridor).
    let jaw_ids: Vec<u8> = ["jaw", "chin", "lip_lo", "tongue"].iter()
        .filter_map(|&nm| rig.bones.iter().position(|b| b.name == nm).map(|i| i as u8)).collect();
    let vert_jaw_w = |vi: usize| -> f64 {
        if !has_lbs || jaw_ids.is_empty() { return if rest_d3[vi][1] < stom[1] { 1.0 } else { 0.0 }; }
        (0..4).filter(|&k| jaw_ids.contains(&mesh.joints[vi][k])).map(|k| f64::from(mesh.weights[vi][k]) / 255.0).sum()
    };
    let is_audited = |vi: usize| -> bool {
        let p = rest_d3[vi];
        if p[0].abs() > 0.084 * s || p[1] < menton[1] - 0.024 * s || p[1] > stom[1] + 0.014 * s || p[2] < menton[2] - 0.090 * s { return false; }
        !(p[0].abs() <= mc[0] * 1.04 && p[1] >= stom[1] - 0.005 * s && p[1] <= stom[1] + 0.004 * s && vert_jaw_w(vi) < 0.40)
    };
    let (mut audited_mask, mut beard_tris) = (vec![false; nv], Vec::new());
    for part in &mesh.parts {
        if classify_attach_part(&part.material) != Some(AttachKind::Beard) { continue; }
        let s0 = part.first_index as usize;
        for tri in mesh.indices[s0..(s0 + part.index_count as usize).min(mesh.indices.len())].as_chunks::<3>().0 {
            let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if a >= nv || b >= nv || c >= nv { continue; }
            let (aa, ab, ac) = (is_audited(a), is_audited(b), is_audited(c));
            if aa || ab || ac {
                if aa { audited_mask[a] = true; }
                if ab { audited_mask[b] = true; }
                if ac { audited_mask[c] = true; }
                beard_tris.push([a, b, c]);
            }
        }
    }
    let audited_verts: Vec<usize> = (0..nv).filter(|&v| audited_mask[v]).collect();
    if audited_verts.is_empty() { return BTreeMap::new(); }

    let (mut rest_clr, mut rest_host) = (vec![f64::NAN; nv], vec![None; nv]);
    for &v in &audited_verts {
        let pr = rest_d3[v];
        if let Some((sd, _)) = rest_sf.query(pr) { rest_clr[v] = sd; }
        let mut best_sr: Option<(usize, f64)> = None;
        sv_grid.visit_nb(pr, 2, |sv: usize| {
            let d = sub3(pr, rest_d3[sv]);
            let d2 = dot3(d, d);
            if best_sr.is_none_or(|(_, bd2)| d2 < bd2) { best_sr = Some((sv, d2)); }
        });
        if best_sr.is_none() {
            for &sv in &rest_skin_verts {
                let d = sub3(pr, rest_d3[sv]);
                let d2 = dot3(d, d);
                if best_sr.is_none_or(|(_, bd2)| d2 < bd2) { best_sr = Some((sv, d2)); }
            }
        }
        if let Some((sr, _)) = best_sr { rest_host[v] = Some((sr, dot3(sub3(pr, rest_d3[sr]), rest_nrms[sr]))); }
    }

    let headroom_fast = |v: usize, cur_p: D3, dir: D3, cur_near: Option<(f64, D3)>| -> f64 {
        let Some((sr, cr_v3)) = rest_host[v] else { return spec.max_push_m };
        let (sn, proj) = (posed_nrms[sr], dot3(dir, posed_nrms[sr]).max(0.0));
        let allow_v3 = if proj <= 1e-4 { spec.max_push_m } else { (((cr_v3 + drift_cap) - dot3(sub3(cur_p, posed_d3[sr]), sn)).max(0.0) / proj).min(spec.max_push_m) };
        let allow_near = cur_near.and_then(|(cp_n, n_n)| {
            let (cr_n, pn) = (rest_clr[v], dot3(dir, n_n).max(0.0));
            (cr_n.is_finite() && pn > 1e-4).then(|| (((cr_n + drift_cap) - cp_n).max(0.0) / pn).min(spec.max_push_m))
        }).unwrap_or(allow_v3);
        allow_v3.min(allow_near).min(spec.max_push_m)
    };

    // 4. Smooth-normal vertex clearance pass (`>= max(rest_clear, min_clear_m)` for near-skin verts).
    let (mut vert_push, mut cur_pos, mut cur_near) = (BTreeMap::<usize, D3>::new(), posed_d3.clone(), vec![None; nv]);
    for &v in &audited_verts {
        let cr = rest_clr[v];
        let q = posed_sf.query(cur_pos[v]);
        cur_near[v] = q;
        if !cr.is_finite() || cr < -0.0065 * s { continue; }
        let Some((cp, n_p)) = q else { continue };
        let tgt = cr.max(spec.min_clear_m).min(spec.min_clear_m.max(0.0038 * s));
        if cp < tgt {
            let step = (tgt - cp).min(headroom_fast(v, cur_pos[v], n_p, q));
            if step > 1e-5 {
                let dp = scale3(n_p, step);
                vert_push.insert(v, dp);
                cur_pos[v] = add3(cur_pos[v], dp);
                cur_near[v] = Some((cp + step, n_p));
            }
        }
    }

    // 5. Card-triangle midpoint & centroid chord clearance pass (2 iterations; skips tris whose
    //    3 verts already clear skin by `>= min_clear_m + 2.5 mm`, and lifts only tight endpoints).
    let skip_thr = spec.min_clear_m + 0.0025 * s;
    for _ in 0..2 {
        let mut chord_push: BTreeMap<usize, D3> = BTreeMap::new();
        for &[a, b, c] in &beard_tris {
            let min_cr = rest_clr[a].min(rest_clr[b]).min(rest_clr[c]);
            if !min_cr.is_finite() || min_cr < -0.0065 * s || min_cr > 0.0095 * s { continue; }
            let ca = cur_near[a].map_or(1.0, |(d, _)| d);
            let cb = cur_near[b].map_or(1.0, |(d, _)| d);
            let cc = cur_near[c].map_or(1.0, |(d, _)| d);
            if ca >= skip_thr && cb >= skip_thr && cc >= skip_thr { continue; }
            let (pa, pb, pc) = (cur_pos[a], cur_pos[b], cur_pos[c]);
            let samples: [(D3, &[usize]); 4] = [
                (scale3(add3(pa, pb), 0.5), &[a, b]), (scale3(add3(pb, pc), 0.5), &[b, c]),
                (scale3(add3(pc, pa), 0.5), &[c, a]), (scale3(add3(add3(pa, pb), pc), 1.0 / 3.0), &[a, b, c]),
            ];
            for (pt, verts) in samples {
                let Some((cp_s, n_s)) = posed_sf.query(pt) else { continue };
                if cp_s >= spec.min_clear_m { continue; }
                let (need, mut ws, mut w_sum) = (spec.min_clear_m - cp_s, [0.0f64; 3], 0.0);
                for (i, &vi) in verts.iter().enumerate() {
                    if !audited_mask[vi] { continue; }
                    let cp_v = cur_near[vi].map_or(spec.min_clear_m, |(d, _)| d);
                    ws[i] = 1.0 - smoothstep(spec.min_clear_m + 0.0005 * s, spec.min_clear_m + 0.0030 * s, cp_v);
                    w_sum += ws[i];
                }
                for (i, &vi) in verts.iter().enumerate() {
                    if !audited_mask[vi] { continue; }
                    let req = if w_sum > 0.25 { (need * (verts.len() as f64 * ws[i] / w_sum)).min(need * 1.6) } else { need };
                    let step = req.min(headroom_fast(vi, cur_pos[vi], n_s, cur_near[vi]));
                    if step > 1e-5 {
                        let e = chord_push.entry(vi).or_insert([0.0; 3]);
                        if step > norm3(*e) { *e = scale3(n_s, step); }
                    }
                }
            }
        }
        if chord_push.is_empty() { break; }
        for (v, dp) in chord_push {
            let e = vert_push.entry(v).or_insert([0.0; 3]);
            *e = add3(*e, dp);
            let len = norm3(*e);
            if len > spec.max_push_m { *e = scale3(*e, spec.max_push_m / len); }
            cur_pos[v] = add3(posed_d3[v], *e);
            cur_near[v] = posed_sf.query(cur_pos[v]);
        }
    }

    // 6. Final strict dual-host (`sr` rest + `sp` posed) V3-3 drift cap (`<= 3.85 mm`, strictly
    //    floored above posed skin) & exact inverse LBS un-skinning.
    let inv_w = 1.0 / spec.target_weight.max(0.1);
    let dual_cap = drift_cap.min(0.00385);
    let mut out = BTreeMap::new();
    for &v in &audited_verts {
        let mut dp_p = vert_push.get(&v).copied().unwrap_or([0.0; 3]);
        if let Some((sr, cr_v3)) = rest_host[v] {
            let pv = add3(posed_d3[v], dp_p);
            let sn_r = posed_nrms[sr];
            let cp_sr = dot3(sub3(pv, posed_d3[sr]), sn_r);
            let mut best_sp: Option<(usize, f64)> = None;
            posed_sv_grid.visit_nb(pv, 2, |sv| {
                let d = sub3(pv, posed_d3[sv]);
                let d2 = dot3(d, d);
                if best_sp.is_none_or(|(_, bd2)| d2 < bd2) { best_sp = Some((sv, d2)); }
            });
            let (cp_sp, sn_p) = best_sp.map_or((cp_sr, sn_r), |(sp, _)| (dot3(sub3(pv, posed_d3[sp]), posed_nrms[sp]), posed_nrms[sp]));
            let (cp_hi, pull_n) = if cp_sp > cp_sr { (cp_sp, sn_p) } else { (cp_sr, sn_r) };
            let lim = cr_v3 + dual_cap;
            if cp_hi > lim {
                let excess = cp_hi - (cr_v3 + (dual_cap - 0.00025).max(0.0));
                let safe_pull = if let Some((cp_n, _)) = cur_near[v] {
                    (cp_n - spec.min_clear_m.max(0.0014 * s)).max(0.0).min(excess)
                } else { excess.min(0.0030 * s) };
                if safe_pull > 1e-5 { dp_p = sub3(dp_p, scale3(pull_n, safe_pull)); }
            }
        }
        if norm3(dp_p) <= 1e-5 { continue; }
        let dr = if has_lbs { vert_skin_affine(mesh, &mats, v).invert_vec(dp_p).unwrap_or(dp_p) } else { dp_p };
        out.insert(v, [(dr[0] * inv_w) as f32, (dr[1] * inv_w) as f32, (dr[2] * inv_w) as f32]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Part;
    use crate::rig::Bone;

    fn rot_x(p: D3, deg: f64) -> D3 { let (sn, cs) = dmath::sin_cos_deg(deg); [p[0], p[1] * cs - p[2] * sn, p[1] * sn + p[2] * cs] }

    #[test]
    fn rigid_rotation_preserves_wrapped_offset_and_clearance() {
        let (q0, p_att) = ([0.006f32, 0.006, 0.0], [0.008f32, 0.006, 0.003]);
        let mesh = MeshData {
            positions: vec![[0.0, 0.0, 0.0], [0.02, 0.0, 0.0], [0.0, 0.02, 0.0], p_att],
            normals: vec![[0.0, 0.0, 1.0]; 4], indices: vec![0, 1, 2],
            parts: vec![Part { material: "skin".into(), first_index: 0, index_count: 3, zone_bit: None }], ..MeshData::default()
        };
        let bindings = vec![AttachBinding { vert: 3, tri: [0, 1, 2], bary: [0.4, 0.3, 0.3], kind: AttachKind::Beard }];
        let wrap = build_wrap_skin_data(&mesh, &[true, true, true, false], &bindings);
        let mut deltas: Vec<MorphDelta> = (0..3).map(|i| {
            let d = sub3(rot_x(f32_d3(mesh.positions[i]), 30.0), f32_d3(mesh.positions[i]));
            MorphDelta { vert: i as u32, dpos: [d[0] as f32, d[1] as f32, d[2] as f32], dnrm: [0.0; 3] }
        }).collect();
        let (mut scratch, mut touched) = (vec![([0.0f32; 3], [0.0f32; 3]); 4], Vec::new());
        transfer_wrapped_deltas(&mesh, &wrap, &bindings, 1.0, &mut deltas, &mut scratch, &mut touched);
        let att = deltas.iter().find(|d| d.vert == 3).expect("wrapped delta");
        let (got_p, exp_p) = (add3(f32_d3(p_att), f32_d3(att.dpos)), rot_x(f32_d3(p_att), 30.0));
        let (n1, q1) = (rot_x([0.0, 0.0, 1.0], 30.0), rot_x(f32_d3(q0), 30.0));
        assert!(norm3(sub3(got_p, exp_p)) < 1e-5 && (dot3(sub3(got_p, q1), n1) - 0.003).abs() < 1e-5);
        assert!(norm3(sub3(unit3(add3([0.0, 0.0, 1.0], f32_d3(att.dnrm))), n1)) < 1e-4);
    }

    #[test]
    fn cheek_stretch_lifts_clipping_chord_midpoint_outside_skin() {
        let (cx, cy) = (0.038f32, -0.008f32);
        let mesh = MeshData {
            positions: vec![
                [cx - 0.012, cy - 0.012, 0.0], [cx + 0.012, cy - 0.012, 0.0], [cx + 0.012, cy + 0.012, 0.0], [cx - 0.012, cy + 0.012, 0.0],
                [cx, cy, 0.0005], [cx - 0.010, cy, 0.0023], [cx + 0.010, cy, 0.0023], [cx, cy + 0.010, 0.0023],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 8], indices: vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4, 5, 6, 7],
            parts: vec![
                Part { material: "skin".into(), first_index: 0, index_count: 12, zone_bit: None },
                Part { material: "beard_cards".into(), first_index: 12, index_count: 3, zone_bit: None },
            ],
            joints: vec![[0, 1, 0, 0]; 8], weights: vec![[204, 51, 0, 0]; 8], ..MeshData::default()
        };
        let rig = Rig { bones: vec![
            Bone { name: "head".into(), parent: None, head: [0.0, 0.05, -0.05], tail: [0.0, 0.12, -0.05] },
            Bone { name: "jaw".into(), parent: Some(0), head: [0.0, 0.01, -0.03], tail: [0.0, -0.04, 0.02] },
        ] };
        let points = BTreeMap::from([("head.mouth.stomion".into(), [0.0, 0.0, 0.01]), ("head.face.menton".into(), [0.0, -0.042, 0.0]), ("head.mouth.corner_l".into(), [0.026, 0.0, 0.002])]);
        let lm = HeadLandmarks {
            points, head_origin: [0.0, 0.02, -0.04], vertex: [0.0, 0.14, -0.04], neck_head: [0.0, -0.06, -0.04],
            neck_base_half: [0.06, 0.06], neck_mid_radius: 0.055, neck_bottom_y: -0.10, head_half: [0.075, 0.095],
            head_square: 2.0, eye_radius: 0.012, eye_opening: 0.028, eye_height: 0.010, nose_root: 0.014,
            ear_length: 0.062, ear_breadth: 0.032, ear_protrusion: 0.018, ear_thickness: 0.008, face_scale: 1.0,
        };
        let atomic = vec![MorphTarget { name: "cheekBulge".into(), deltas: vec![MorphDelta { vert: 4, dpos: [0.0, 0.0, 0.0030], dnrm: [0.0; 3] }] }];
        let spec = PosedWrapSpec { weights: &[("cheekBulge", 1.0)], jaw_deg: 20.0, target_weight: 1.0, min_clear_m: 0.0015, max_drift_m: 0.00415, max_push_m: 0.0040 };
        let pushes = enforce_cheek_jaw_posed_wrap_clearance(&mesh, &lm, &rig, &[true, true, true, true, true, false, false, false], &atomic, &[], &spec);
        assert!(!pushes.is_empty(), "expected cheek-bridge chord lift");
        let mats = build_jaw_only_skin_mats(&rig, 20.0);
        let posed = |vi: usize, ex: D3| vert_skin_affine(&mesh, &mats, vi).apply(add3(f32_d3(mesh.positions[vi]), ex));
        let p4 = posed(4, [0.0, 0.0, 0.0030]);
        let mid56 = scale3(add3(posed(5, pushes.get(&5).copied().map_or([0.0; 3], f32_d3)), posed(6, pushes.get(&6).copied().map_or([0.0; 3], f32_d3))), 0.5);
        let all_p: Vec<D3> = (0..8).map(|i| posed(i, if i == 4 { [0.0, 0.0, 0.0030] } else { [0.0; 3] })).collect();
        let n4 = compute_smooth_skin_normals(&all_p, &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]], 8)[4];
        assert!(dot3(sub3(mid56, p4), n4) >= 0.0014, "chord midpoint still clips bulging cheek");
    }

    #[test]
    fn zero_host_delta_emits_zero_pilus_delta() {
        let mesh = MeshData {
            positions: vec![[0.02, 0.0, 0.0], [0.04, 0.0, 0.0], [0.02, 0.02, 0.0], [-0.02, 0.0, 0.0], [-0.02, 0.02, 0.0], [-0.04, 0.0, 0.0], [0.025, 0.005, 0.002], [-0.025, 0.005, 0.002]],
            normals: vec![[0.0, 0.0, 1.0]; 8], indices: vec![0, 1, 2, 3, 4, 5],
            parts: vec![Part { material: "skin".into(), first_index: 0, index_count: 6, zone_bit: None }], ..MeshData::default()
        };
        let bindings = vec![
            AttachBinding { vert: 6, tri: [0, 1, 2], bary: [0.5, 0.25, 0.25], kind: AttachKind::Brow },
            AttachBinding { vert: 7, tri: [3, 4, 5], bary: [0.5, 0.25, 0.25], kind: AttachKind::Brow },
        ];
        let wrap = build_wrap_skin_data(&mesh, &[true, true, true, true, true, true, false, false], &bindings);
        let mut deltas = vec![
            MorphDelta { vert: 0, dpos: [0.0, -0.004, 0.001], dnrm: [0.0; 3] },
            MorphDelta { vert: 1, dpos: [0.0, -0.004, 0.001], dnrm: [0.0; 3] },
            MorphDelta { vert: 2, dpos: [0.0, -0.003, 0.001], dnrm: [0.0; 3] },
        ];
        let (mut scratch, mut touched) = (vec![([0.0f32; 3], [0.0f32; 3]); 8], Vec::new());
        transfer_wrapped_deltas(&mesh, &wrap, &bindings, 1.0, &mut deltas, &mut scratch, &mut touched);
        assert!(deltas.iter().any(|d| d.vert == 6) && deltas.iter().all(|d| d.vert != 7));
    }
}
