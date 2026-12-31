//! Pure worker-executable 3D surface caliper engine (`Engine::offload` ready, zero GPU/engine
//! state, zero disk IO, zero unsafe code).
//!
//! Computes exact unsigned surface-to-surface minimum distance (`min_distance_mm`), Möller
//! triangle-triangle intersection counts (`intersecting_tri_pairs`), contact-normal penetration
//! depth (`max_penetration_mm`, cleanly supporting open thin shells like garments, eyelids, and
//! car panels), and signed terrain heightfield clearance (`terrain_clearance_mm`).

use specula_anim::facial::hybrid_eval::{build_soft_facial_remap, transform_normal_cofactor};
use specula_anim::facial::BlendshapeWeights;
use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_gpu::{eval_morph_cpu, pack_morph_csr, MorphDeltaInput, Vertex, MAX_MORPH_SHAPES};
use specula_model::morph::ALL_MORPH_NAMES;

const EPS: f32 = 1e-6;
const BVH_LEAF: usize = 4;
type Tri3 = [Vec3; 3];

/// Triangle mesh payload handed to a worker for surface caliper measurement.
#[derive(Clone, Debug)]
pub struct MeasureMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub world_xform: Mat4,
}

/// Exact 3D surface-to-surface or surface-to-terrain caliper report.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasureReport {
    pub part_a: String,
    pub part_b: String,
    pub min_distance_mm: f32,
    pub closest_a: [f32; 3],
    pub closest_b: [f32; 3],
    pub intersecting_tri_pairs: u32,
    pub max_penetration_mm: f32,
    pub terrain_clearance_mm: Option<f32>,
}

impl MeasureReport {
    pub fn to_json(&self) -> Json {
        let r3 = |v: f32| Json::from((f64::from(v) * 1000.0).round() / 1000.0);
        let v3 = |p: [f32; 3]| Json::arr([r3(p[0]), r3(p[1]), r3(p[2])]);
        let mut obj = Json::obj([
            ("part_a", Json::from(self.part_a.as_str())),
            ("part_b", Json::from(self.part_b.as_str())),
            ("min_distance_mm", r3(self.min_distance_mm)),
            ("closest_a", v3(self.closest_a)),
            ("closest_b", v3(self.closest_b)),
            ("intersecting_tri_pairs", Json::from(self.intersecting_tri_pairs)),
            ("max_penetration_mm", r3(self.max_penetration_mm)),
            ("penetrating", Json::Bool(self.intersecting_tri_pairs > 0 || self.max_penetration_mm > 0.0)),
        ]);
        if let Some(tc) = self.terrain_clearance_mm { obj.set("terrain_clearance_mm", r3(tc)); }
        obj
    }
}

/// Extracts a posed and morphed [`MeasureMesh`] from [`crate::models::Built`] at `lod`.
///
/// Applies CPU blendshapes (`specula_gpu::eval_morph_cpu` on `lod == 0`) followed by linear blend
/// skinning from column-major `bone_matrices`; `world_xform` is preserved and applied during measure.
pub fn extract_posed_mesh(
    built: &crate::models::Built,
    lod: usize,
    world_xform: Mat4,
    bone_matrices: Option<&[[f32; 16]]>,
    morph_weights: Option<&[f32]>,
    name: String,
) -> MeasureMesh {
    let Some(mesh) = built.model.lods.get(lod).or_else(|| built.model.lods.first()) else {
        return MeasureMesh { name, positions: Vec::new(), indices: Vec::new(), world_xform };
    };
    let (positions, _) = extract_posed_positions_and_normals(built, lod, bone_matrices, morph_weights);
    MeasureMesh { name, positions, indices: mesh.indices.clone(), world_xform }
}

/// Evaluates posed + morphed `(positions, normals)` in model space for `built` at `lod`,
/// matching `facial_deform.rs` filtered legacy morph indexing and cofactor normal skinning.
pub fn extract_posed_positions_and_normals(
    built: &crate::models::Built,
    lod: usize,
    bone_matrices: Option<&[[f32; 16]]>,
    morph_weights: Option<&[f32]>,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let Some(mesh) = built.model.lods.get(lod).or_else(|| built.model.lods.first()) else {
        return (Vec::new(), Vec::new());
    };
    let mut positions = mesh.positions.clone();
    let mut normals = if mesh.normals.len() == positions.len() {
        mesh.normals.clone()
    } else {
        vec![[0.0, 1.0, 0.0]; positions.len()]
    };
    let mut morphed_verts = vec![false; positions.len()];
    let mut has_active_blend = false;
    if lod == 0 {
        if let Some(weights) = morph_weights.filter(|w| w.iter().any(|&x| x.is_finite() && x != 0.0)) {
            let n = positions.len();
            let base: Vec<Vertex> = (0..n).map(|i| Vertex { position: positions[i], normal: normals[i], color: [255; 4] }).collect();
            let pv: Option<Vec<Vec<MorphDeltaInput>>> = if let Some(lib) = &built.model.extras.blendshapes {
                if !lib.is_empty() {
                    has_active_blend = true;
                    Some(lib.to_per_vertex_deltas(n).1)
                } else {
                    None
                }
            } else if !built.model.extras.morphs.is_empty() {
                Some(legacy_morph_deltas(&built.model.extras.morphs, n, weights.len()))
            } else {
                None
            };
            if let Some(pv) = pv {
                if has_active_blend {
                    // Mark every vertex belonging to any part with >=1 morph delta, matching
                    // `facial_deform::build_facial_gpu_source`'s per-part `remap_facial_skin_to_head`.
                    for (pi, _) in mesh.parts.iter().enumerate() {
                        let idxs = mesh.part_indices(pi);
                        if idxs.iter().any(|&vi| pv.get(vi as usize).is_some_and(|d| !d.is_empty())) {
                            for &vi in idxs {
                                if let Some(slot) = morphed_verts.get_mut(vi as usize) {
                                    *slot = true;
                                }
                            }
                        }
                    }
                }
                let slices: Vec<&[MorphDeltaInput]> = pv.iter().map(Vec::as_slice).collect();
                if let Ok(csr) = pack_morph_csr(n, &slices) {
                    for ((dst_p, dst_n), v) in positions.iter_mut().zip(normals.iter_mut()).zip(eval_morph_cpu(&base, &csr.ranges, &csr.deltas, weights)) {
                        *dst_p = v.position;
                        *dst_n = v.normal;
                    }
                }
            }
        }
    }
    if let Some(bones) = bone_matrices.filter(|b| !b.is_empty()) {
        if mesh.joints.len() == positions.len() && mesh.weights.len() == positions.len() {
            // Mirror `facial_deform::remap_facial_skin_to_head` on morphed `BlendshapeLibrary` parts
            // so `sight_probe` BVH rays and `sight_measure` calipers match live Vulkan GPU skinning
            // with zero double-displacement on soft facial bones (`lip_lo`, `chin`, `mouth_l/r`, etc.).
            let mut soft_remap = [None::<u8>; 256];
            if has_active_blend {
                if let Some(rig) = built.model.rig.as_ref() {
                    let names: Vec<&str> = rig.bones.iter().map(|b| b.name.as_str()).collect();
                    soft_remap = build_soft_facial_remap(&names);
                }
            }
            for (i, (pos, nrm)) in positions.iter_mut().zip(normals.iter_mut()).enumerate() {
                let (j, w) = (mesh.joints[i], mesh.weights[i]);
                let remap_this = morphed_verts[i];
                let mut valid_sum = 0u32;
                for k in 0..4 {
                    if w[k] > 0 {
                        let jid = if remap_this { soft_remap[j[k] as usize].unwrap_or(j[k]) } else { j[k] };
                        if (jid as usize) < bones.len() {
                            valid_sum += u32::from(w[k]);
                        }
                    }
                }
                if valid_sum == 0 { continue; }
                let (inv, p, n_in) = (1.0 / (valid_sum as f32), *pos, *nrm);
                let mut acc = [0.0f32; 3];
                let mut cols = [[0.0f32; 3]; 3];
                for k in 0..4 {
                    if w[k] == 0 { continue; }
                    let jid = if remap_this { soft_remap[j[k] as usize].unwrap_or(j[k]) } else { j[k] };
                    if let Some(m) = bones.get(jid as usize) {
                        let wk = f32::from(w[k]) * inv;
                        acc[0] += wk * (m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12]);
                        acc[1] += wk * (m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13]);
                        acc[2] += wk * (m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14]);
                        cols[0][0] += m[0] * wk; cols[0][1] += m[1] * wk; cols[0][2] += m[2] * wk;
                        cols[1][0] += m[4] * wk; cols[1][1] += m[5] * wk; cols[1][2] += m[6] * wk;
                        cols[2][0] += m[8] * wk; cols[2][1] += m[9] * wk; cols[2][2] += m[10] * wk;
                    }
                }
                *pos = acc;
                *nrm = transform_normal_cofactor(cols, n_in);
            }
        }
    }
    (positions, normals)
}

fn is_facial_deform_morph_name(name: &str) -> bool {
    BlendshapeWeights::atomic_index(name).is_some()
        || BlendshapeWeights::corrective_index(name).is_some()
        || ALL_MORPH_NAMES.contains(&name)
        || name.strip_suffix("Left").map(|p| format!("{p}L")).or_else(|| name.strip_suffix("Right").map(|p| format!("{p}R")))
            .is_some_and(|n| BlendshapeWeights::atomic_index(&n).is_some())
}

fn legacy_morph_deltas(morphs: &[specula_model::morph::MorphTarget], n: usize, weight_len: usize) -> Vec<Vec<MorphDeltaInput>> {
    let recognized: Vec<&specula_model::morph::MorphTarget> = morphs.iter()
        .filter(|mt| !mt.deltas.is_empty() && is_facial_deform_morph_name(&mt.name))
        .take(MAX_MORPH_SHAPES)
        .collect();
    let chosen: Vec<&specula_model::morph::MorphTarget> = if recognized.len() == weight_len && !recognized.is_empty() {
        recognized
    } else {
        morphs.iter().filter(|mt| !mt.deltas.is_empty()).take(MAX_MORPH_SHAPES).collect()
    };
    let mut out = vec![Vec::new(); n];
    for (si, mt) in chosen.iter().enumerate() {
        for d in &mt.deltas {
            if (d.vert as usize) < n { out[d.vert as usize].push((si as u32, d.dpos, d.dnrm)); }
        }
    }
    out
}

#[derive(Clone, Copy)]
struct BvhNode { lo: Vec3, hi: Vec3, left: u32, count: u32, right: u32 }

struct AabbBvh { tris: Vec<Tri3>, bounds: Vec<(Vec3, Vec3)>, order: Vec<u32>, nodes: Vec<BvhNode> }

impl AabbBvh {
    fn from_mesh(m: &MeasureMesh) -> Self {
        let pts: Vec<Vec3> = m.positions.iter().map(|&p| m.world_xform.transform_point(Vec3::new(p[0], p[1], p[2]))).collect();
        let (mut tris, mut bounds, mut cents) = (Vec::new(), Vec::new(), Vec::new());
        for ch in m.indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (ch[0] as usize, ch[1] as usize, ch[2] as usize);
            if i0 >= pts.len() || i1 >= pts.len() || i2 >= pts.len() { continue; }
            let t = [pts[i0], pts[i1], pts[i2]];
            bounds.push((t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2])));
            cents.push((t[0] + t[1] + t[2]) * (1.0 / 3.0));
            tris.push(t);
        }
        let n = tris.len();
        let (mut order, mut nodes) = ((0..n as u32).collect::<Vec<_>>(), Vec::with_capacity(n.max(1) * 2));
        if n > 0 { build_node(&bounds, &cents, &mut order, 0, n, &mut nodes); }
        AabbBvh { tris, bounds, order, nodes }
    }
}

fn build_node(bounds: &[(Vec3, Vec3)], cents: &[Vec3], order: &mut [u32], start: usize, end: usize, nodes: &mut Vec<BvhNode>) -> u32 {
    let idx = nodes.len() as u32;
    let (mut lo, mut hi) = (Vec3::new(f32::MAX, f32::MAX, f32::MAX), Vec3::new(f32::MIN, f32::MIN, f32::MIN));
    let (mut clo, mut chi) = (lo, hi);
    for &ti in &order[start..end] {
        let (a, b) = bounds[ti as usize];
        lo = lo.min(a); hi = hi.max(b);
        let c = cents[ti as usize];
        clo = clo.min(c); chi = chi.max(c);
    }
    let count = end - start;
    nodes.push(BvhNode { lo, hi, left: start as u32, count: count as u32, right: 0 });
    if count <= BVH_LEAF { return idx; }
    let ext = chi - clo;
    let ax = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
    let key = |ti: u32| match ax { 0 => cents[ti as usize].x, 1 => cents[ti as usize].y, _ => cents[ti as usize].z };
    order[start..end].sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
    let mid = start + count / 2;
    let left = build_node(bounds, cents, order, start, mid, nodes);
    let right = build_node(bounds, cents, order, mid, end, nodes);
    nodes[idx as usize] = BvhNode { lo, hi, left, count: 0, right };
    idx
}

#[inline]
fn aabb_dist_sq(la: Vec3, ha: Vec3, lb: Vec3, hb: Vec3) -> f32 {
    let dx = (la.x - hb.x).max(lb.x - ha.x).max(0.0);
    let dy = (la.y - hb.y).max(lb.y - ha.y).max(0.0);
    let dz = (la.z - hb.z).max(lb.z - ha.z).max(0.0);
    dx * dx + dy * dy + dz * dz
}

#[inline]
fn aabb_overlaps(la: Vec3, ha: Vec3, lb: Vec3, hb: Vec3) -> bool {
    la.x <= hb.x + EPS && ha.x + EPS >= lb.x && la.y <= hb.y + EPS && ha.y + EPS >= lb.y && la.z <= hb.z + EPS && ha.z + EPS >= lb.z
}

#[inline]
fn to_arr(v: Vec3) -> [f32; 3] { [v.x, v.y, v.z] }

/// Ericson closest point on triangle `(a, b, c)` to point `p`.
fn closest_point_on_tri(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 { return a; }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 { return b; }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return a + ab * (d1 / (d1 - d3)); }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 { return c; }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return a + ac * (d2 / (d2 - d6)); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Ericson closest points between segments `[p1, q1]` and `[p2, q2]`.
fn closest_points_segments(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let (s, t) = if a <= 1e-12 && e <= 1e-12 { (0.0, 0.0) }
    else if a <= 1e-12 { (0.0, (f / e).clamp(0.0, 1.0)) }
    else {
        let c = d1.dot(r);
        if e <= 1e-12 { ((-c / a).clamp(0.0, 1.0), 0.0) }
        else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom.abs() > 1e-12 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let mut t = (b * s + f) / e;
            if t < 0.0 { t = 0.0; s = (-c / a).clamp(0.0, 1.0); }
            else if t > 1.0 { t = 1.0; s = ((b - c) / a).clamp(0.0, 1.0); }
            (s, t)
        }
    };
    (p1 + d1 * s, p2 + d2 * t)
}

fn plane_cut_interval(tri: &Tri3, sd: [f32; 3], dir: Vec3) -> Option<(f32, Vec3, f32, Vec3)> {
    let (mut pts, mut n) = ([Vec3::ZERO; 6], 0usize);
    for i in 0..3 {
        if sd[i].abs() <= EPS { pts[n] = tri[i]; n += 1; }
        let j = (i + 1) % 3;
        if (sd[i] > EPS && sd[j] < -EPS) || (sd[i] < -EPS && sd[j] > EPS) {
            pts[n] = tri[i] + (tri[j] - tri[i]) * (sd[i] / (sd[i] - sd[j]));
            n += 1;
        }
    }
    if n == 0 { return None; }
    let (mut lo_t, mut hi_t) = (dir.dot(pts[0]), dir.dot(pts[0]));
    let (mut lo_p, mut hi_p) = (pts[0], pts[0]);
    for &p in &pts[1..n] {
        let t = dir.dot(p);
        if t < lo_t { lo_t = t; lo_p = p; }
        if t > hi_t { hi_t = t; hi_p = p; }
    }
    Some((lo_t, lo_p, hi_t, hi_p))
}

/// Exact Möller triangle-triangle intersection test returning `(contact_point, penetration_m)`.
fn tri_tri_intersect(t1: &Tri3, t2: &Tri3) -> Option<(Vec3, f32)> {
    let (n1r, n2r) = ((t1[1] - t1[0]).cross(t1[2] - t1[0]), (t2[1] - t2[0]).cross(t2[2] - t2[0]));
    let (l1, l2) = (n1r.length(), n2r.length());
    if l1 <= 1e-12 || l2 <= 1e-12 { return None; }
    let (n1, n2) = (n1r * (1.0 / l1), n2r * (1.0 / l2));
    let (d1, d2) = (n1.dot(t1[0]), n2.dot(t2[0]));
    let db = [n1.dot(t2[0]) - d1, n1.dot(t2[1]) - d1, n1.dot(t2[2]) - d1];
    if (db[0] > EPS && db[1] > EPS && db[2] > EPS) || (db[0] < -EPS && db[1] < -EPS && db[2] < -EPS) { return None; }
    let da = [n2.dot(t1[0]) - d2, n2.dot(t1[1]) - d2, n2.dot(t1[2]) - d2];
    if (da[0] > EPS && da[1] > EPS && da[2] > EPS) || (da[0] < -EPS && da[1] < -EPS && da[2] < -EPS) { return None; }
    let dir_raw = n1.cross(n2);
    let dir_len = dir_raw.length();
    if dir_len <= 1e-10 {
        let (pa, pb, d2_co) = closest_points_tris_disjoint(t1, t2);
        return (d2_co <= EPS * EPS).then_some(((pa + pb) * 0.5, 0.0));
    }
    let dir = dir_raw * (1.0 / dir_len);
    let (a0, ap0, a1, ap1) = plane_cut_interval(t1, da, dir)?;
    let (b0, _, b1, _) = plane_cut_interval(t2, db, dir)?;
    if a1 < b0 - EPS || b1 < a0 - EPS { return None; }
    let seg_mid = 0.5 * (a0.max(b0) + a1.min(b1));
    let contact = if (a1 - a0).abs() > 1e-12 { ap0 + (ap1 - ap0) * ((seg_mid - a0) / (a1 - a0)).clamp(0.0, 1.0) } else { ap0 };
    let poke = |s: [f32; 3]| s[0].max(s[1]).max(s[2]).max(0.0).min((-s[0]).max(-s[1]).max(-s[2]).max(0.0));
    let (pa, pb) = (poke(da), poke(db));
    Some((contact, if pa > 0.0 && pb > 0.0 { pa.min(pb) } else { pa.max(pb) }))
}

fn closest_points_tris_disjoint(t1: &Tri3, t2: &Tri3) -> (Vec3, Vec3, f32) {
    let (mut best_d2, mut best_a, mut best_b) = (f32::MAX, t1[0], t2[0]);
    let mut consider = |pa: Vec3, pb: Vec3| {
        let d2 = (pa - pb).dot(pa - pb);
        if d2 < best_d2 { best_d2 = d2; best_a = pa; best_b = pb; }
    };
    for i in 0..3 {
        for j in 0..3 {
            let (pa, pb) = closest_points_segments(t1[i], t1[(i + 1) % 3], t2[j], t2[(j + 1) % 3]);
            consider(pa, pb);
        }
    }
    for &v in t1 { consider(v, closest_point_on_tri(v, t2[0], t2[1], t2[2])); }
    for &v in t2 { consider(closest_point_on_tri(v, t1[0], t1[1], t1[2]), v); }
    (best_a, best_b, best_d2)
}

/// Measures exact surface-to-surface minimum distance, intersecting triangle pair count, and
/// contact-normal penetration depth between two meshes in world space.
pub fn measure_meshes(a: &MeasureMesh, b: &MeasureMesh) -> MeasureReport {
    let (ba, bb) = (AabbBvh::from_mesh(a), AabbBvh::from_mesh(b));
    if ba.nodes.is_empty() || bb.nodes.is_empty() {
        return MeasureReport {
            part_a: a.name.clone(), part_b: b.name.clone(), min_distance_mm: 0.0, closest_a: [0.0; 3],
            closest_b: [0.0; 3], intersecting_tri_pairs: 0, max_penetration_mm: 0.0, terrain_clearance_mm: None,
        };
    }
    // Pass 1: dual-tree AABB overlap scan for all Möller triangle-triangle intersections.
    let (mut pairs, mut max_pen_m, mut hit_pt) = (0u32, 0.0f32, None);
    let mut stack = vec![(0u32, 0u32)];
    while let Some((ia, ib)) = stack.pop() {
        let (na, nb) = (&ba.nodes[ia as usize], &bb.nodes[ib as usize]);
        if !aabb_overlaps(na.lo, na.hi, nb.lo, nb.hi) { continue; }
        if na.count > 0 && nb.count > 0 {
            let (ra, rb) = (na.left as usize..(na.left + na.count) as usize, nb.left as usize..(nb.left + nb.count) as usize);
            for &ta in &ba.order[ra] {
                let (la, ha) = ba.bounds[ta as usize];
                for &tb in &bb.order[rb.clone()] {
                    let (lb, hb) = bb.bounds[tb as usize];
                    if !aabb_overlaps(la, ha, lb, hb) { continue; }
                    if let Some((pt, pen)) = tri_tri_intersect(&ba.tris[ta as usize], &bb.tris[tb as usize]) {
                        pairs = pairs.saturating_add(1);
                        if pen > max_pen_m || hit_pt.is_none() { max_pen_m = max_pen_m.max(pen); hit_pt = Some(pt); }
                    }
                }
            }
        } else if na.count > 0 || (nb.count == 0 && (nb.hi - nb.lo).length() > (na.hi - na.lo).length()) {
            stack.push((ia, nb.right)); stack.push((ia, nb.left));
        } else {
            stack.push((na.right, ib)); stack.push((na.left, ib));
        }
    }
    if let Some(pt) = hit_pt {
        return MeasureReport {
            part_a: a.name.clone(), part_b: b.name.clone(), min_distance_mm: 0.0, closest_a: to_arr(pt),
            closest_b: to_arr(pt), intersecting_tri_pairs: pairs, max_penetration_mm: max_pen_m * 1000.0, terrain_clearance_mm: None,
        };
    }
    // Pass 2: dual-tree branch-and-bound closest-surface distance.
    let (mut best_d2, mut best_a, mut best_b) = (f32::MAX, Vec3::ZERO, Vec3::ZERO);
    let mut dstack = vec![(0u32, 0u32, aabb_dist_sq(ba.nodes[0].lo, ba.nodes[0].hi, bb.nodes[0].lo, bb.nodes[0].hi))];
    while let Some((ia, ib, lb)) = dstack.pop() {
        if lb >= best_d2 { continue; }
        let (na, nb) = (&ba.nodes[ia as usize], &bb.nodes[ib as usize]);
        if na.count > 0 && nb.count > 0 {
            let (ra, rb) = (na.left as usize..(na.left + na.count) as usize, nb.left as usize..(nb.left + nb.count) as usize);
            for &ta in &ba.order[ra] {
                let (la, ha) = ba.bounds[ta as usize];
                for &tb in &bb.order[rb.clone()] {
                    let (lb, hb) = bb.bounds[tb as usize];
                    if aabb_dist_sq(la, ha, lb, hb) >= best_d2 { continue; }
                    let (pa, pb, d2) = closest_points_tris_disjoint(&ba.tris[ta as usize], &bb.tris[tb as usize]);
                    if d2 < best_d2 { best_d2 = d2; best_a = pa; best_b = pb; }
                }
            }
        } else {
            let split_b = na.count > 0 || (nb.count == 0 && (nb.hi - nb.lo).length() > (na.hi - na.lo).length());
            let (c1, c2) = if split_b { ((ia, nb.left), (ia, nb.right)) } else { ((na.left, ib), (na.right, ib)) };
            let d1 = aabb_dist_sq(ba.nodes[c1.0 as usize].lo, ba.nodes[c1.0 as usize].hi, bb.nodes[c1.1 as usize].lo, bb.nodes[c1.1 as usize].hi);
            let d2 = aabb_dist_sq(ba.nodes[c2.0 as usize].lo, ba.nodes[c2.0 as usize].hi, bb.nodes[c2.1 as usize].lo, bb.nodes[c2.1 as usize].hi);
            let (near, dn, far, df) = if d1 <= d2 { (c1, d1, c2, d2) } else { (c2, d2, c1, d1) };
            if df < best_d2 { dstack.push((far.0, far.1, df)); }
            if dn < best_d2 { dstack.push((near.0, near.1, dn)); }
        }
    }
    MeasureReport {
        part_a: a.name.clone(), part_b: b.name.clone(), min_distance_mm: best_d2.sqrt() * 1000.0,
        closest_a: to_arr(best_a), closest_b: to_arr(best_b), intersecting_tri_pairs: 0, max_penetration_mm: 0.0, terrain_clearance_mm: None,
    }
}

/// Measures a mesh against a terrain heightfield `height_at(x, z) -> Option<f32>`, reporting exact
/// signed vertical clearance `y - terrain_y(x, z)` in millimetres (`terrain_clearance_mm`).
pub fn measure_mesh_to_heightfield(
    a: &MeasureMesh, terrain_name: &str, height_at: impl Fn(f32, f32) -> Option<f32>,
) -> MeasureReport {
    let pts: Vec<Vec3> = a.positions.iter().map(|&p| a.world_xform.transform_point(Vec3::new(p[0], p[1], p[2]))).collect();
    let (mut min_signed, mut min_unsigned, mut max_pen_m, mut crossing) = (None::<f32>, f32::MAX, 0.0f32, 0u32);
    let (mut closest_a, mut closest_b) = ([0.0f32; 3], [0.0f32; 3]);
    let mut sample = |p: Vec3| -> Option<f32> {
        let ty = height_at(p.x, p.z).filter(|v| v.is_finite())?;
        let s = p.y - ty;
        if min_signed.is_none_or(|m| s < m) { min_signed = Some(s); }
        if s < 0.0 { max_pen_m = max_pen_m.max(-s); }
        if s.abs() < min_unsigned { min_unsigned = s.abs(); closest_a = to_arr(p); closest_b = [p.x, ty, p.z]; }
        Some(s)
    };
    for &p in &pts { let _ = sample(p); }
    for ch in a.indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (ch[0] as usize, ch[1] as usize, ch[2] as usize);
        if i0 >= pts.len() || i1 >= pts.len() || i2 >= pts.len() { continue; }
        let t = [pts[i0], pts[i1], pts[i2]];
        let (mut s_min, mut s_max, mut any) = (f32::MAX, f32::MIN, false);
        for p in [t[0], t[1], t[2], (t[0] + t[1]) * 0.5, (t[1] + t[2]) * 0.5, (t[2] + t[0]) * 0.5, (t[0] + t[1] + t[2]) * (1.0 / 3.0)] {
            if let Some(d) = sample(p) { s_min = s_min.min(d); s_max = s_max.max(d); any = true; }
        }
        if any && (s_min < -EPS || (s_min <= EPS && s_max >= -EPS)) {
            crossing = crossing.saturating_add(1);
        }
    }
    if crossing > 0 {
        min_unsigned = 0.0;
    }
    MeasureReport {
        part_a: a.name.clone(), part_b: terrain_name.to_owned(),
        min_distance_mm: if min_signed.is_none() { 0.0 } else { min_unsigned * 1000.0 },
        closest_a, closest_b, intersecting_tri_pairs: crossing,
        max_penetration_mm: max_pen_m * 1000.0, terrain_clearance_mm: min_signed.map(|m| m * 1000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_mesh(name: &str, lo: [f32; 3], hi: [f32; 3], xform: Mat4) -> MeasureMesh {
        let positions = vec![
            [lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], hi[1], lo[2]], [lo[0], hi[1], lo[2]],
            [lo[0], lo[1], hi[2]], [hi[0], lo[1], hi[2]], [hi[0], hi[1], hi[2]], [lo[0], hi[1], hi[2]],
        ];
        let indices = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5, 3, 7, 6, 3, 6, 2, 0, 1, 5, 0, 5, 4];
        MeasureMesh { name: name.into(), positions, indices, world_xform: xform }
    }

    #[test]
    fn separated_boxes_exact_distance_and_zero_intersections() {
        let a = box_mesh("left", [0.0; 3], [0.2; 3], Mat4::IDENTITY);
        let xform = Mat4::from_trs(Vec3::new(0.2375, 0.0, 0.0), specula_core::math::Quat::IDENTITY, Vec3::ONE);
        let b = box_mesh("right", [0.0; 3], [0.2; 3], xform);
        let r = measure_meshes(&a, &b);
        assert_eq!((r.intersecting_tri_pairs, r.max_penetration_mm), (0, 0.0));
        assert!((r.min_distance_mm - 37.5).abs() < 0.01, "got {} mm", r.min_distance_mm);
        assert!((r.closest_a[0] - 0.2).abs() < 1e-4 && (r.closest_b[0] - 0.2375).abs() < 1e-4);
        assert_eq!(r.to_json().get("penetrating").and_then(Json::as_bool), Some(false));
    }

    #[test]
    fn overlapping_open_thin_quads_report_penetration() {
        let a = MeasureMesh {
            name: "wall_shell".into(),
            positions: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
            indices: vec![0, 1, 2, 0, 2, 3], world_xform: Mat4::IDENTITY,
        };
        let b = MeasureMesh {
            name: "garment_hem".into(),
            positions: vec![[-0.2, 0.0, -0.012], [0.2, 0.0, -0.012], [0.2, 0.0, 0.08], [-0.2, 0.0, 0.08]],
            indices: vec![0, 1, 2, 0, 2, 3], world_xform: Mat4::IDENTITY,
        };
        let r = measure_meshes(&a, &b);
        assert!(r.min_distance_mm == 0.0 && r.intersecting_tri_pairs > 0);
        assert!((r.max_penetration_mm - 12.0).abs() < 0.05, "got {} mm", r.max_penetration_mm);
        assert_eq!(r.to_json().get("penetrating").and_then(Json::as_bool), Some(true));
    }

    #[test]
    fn sloped_terrain_heightfield_signed_clearance() {
        let above = box_mesh("boot_above", [1.0, 0.35, -0.1], [1.2, 0.55, 0.1], Mat4::IDENTITY);
        let r_up = measure_mesh_to_heightfield(&above, "hill", |x, _| Some(0.25 * x));
        assert_eq!((r_up.intersecting_tri_pairs, r_up.max_penetration_mm), (0, 0.0));
        assert!((r_up.terrain_clearance_mm.unwrap() - 50.0).abs() < 0.05 && (r_up.min_distance_mm - 50.0).abs() < 0.05);
        let sunk = box_mesh("boot_sunk", [1.0, 0.28, -0.1], [1.2, 0.48, 0.1], Mat4::IDENTITY);
        let r_dn = measure_mesh_to_heightfield(&sunk, "hill", |x, _| Some(0.25 * x));
        assert!(r_dn.intersecting_tri_pairs > 0 && r_dn.min_distance_mm == 0.0);
        assert!((r_dn.terrain_clearance_mm.unwrap() + 20.0).abs() < 0.05 && (r_dn.max_penetration_mm - 20.0).abs() < 0.05);
    }

    #[test]
    fn extract_posed_mesh_applies_morph_and_skinning() {
        let style = specula_model::Style::parse(crate::models::MINIMAL_STYLE_HINT).unwrap();
        let mut model = specula_model::build(r#"{"recipe":1,"name":"cube","parts":[{"name":"c","material":"matte","shape":{"op":"box","size":[0.2,0.2,0.2]}}]}"#, &specula_model::BuildParams::new(&style)).unwrap();
        let (n, rest_y) = (model.lods[0].positions.len(), model.lods[0].positions[0][1]);
        model.lods[0].joints = vec![[0, 0, 0, 0]; n];
        model.lods[0].weights = vec![[255, 0, 0, 0]; n];
        model.extras.morphs.push(specula_model::morph::MorphTarget {
            name: "lift".into(), deltas: vec![specula_model::morph::MorphDelta { vert: 0, dpos: [0.0, 0.05, 0.0], dnrm: [0.0; 3] }],
        });
        let mut built = crate::models::Built {
            id: 1, model, content: 0, build_ms: 0.0, style: std::path::PathBuf::new(), anims: None, anim_note: None,
            textures: Vec::new(), materials: std::collections::BTreeMap::new(), warnings: Vec::new(),
        };
        let bone0 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.10, 0.0, 1.0];
        let mm = extract_posed_mesh(&built, 0, Mat4::IDENTITY, Some(&[bone0]), Some(&[1.0]), "cube".into());
        assert!((mm.positions[0][1] - (rest_y + 0.15)).abs() < 1e-5);

        // Verify negative-determinant mirrored normal transform (`sign(det(M)) * cof(M) * n`) and u8=254 sum normalization.
        built.model.lods[0].positions[0] = [0.10, 1.65, 0.0];
        built.model.lods[0].normals[0] = [1.0, 0.0, 0.0];
        built.model.lods[0].joints[0] = [0, 1, 0, 0];
        built.model.lods[0].weights[0] = [127, 127, 0, 0]; // sum = 254 (rounding drift test)
        let mirror_bone = [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let (p_mir, n_mir) = extract_posed_positions_and_normals(&built, 0, Some(&[mirror_bone, mirror_bone]), None);
        assert!((p_mir[0][0] - (-0.10)).abs() < 1e-6 && (p_mir[0][1] - 1.65).abs() < 1e-6);
        assert_eq!(n_mir[0], [-1.0, 0.0, 0.0], "mirrored normal must point -X, not +X inside-out");
    }
}
