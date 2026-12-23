//! Worker-side pixel probe ray-hit and provenance analyzer (`sight_probe`).
//!
//! Stage 1 on the engine thread renders IDs + reversed-Z depth and hands lightweight ROI slices
//! plus hit mesh data to a worker (`Engine::offload`). Pure data/math: zero GPU calls, zero disk I/O.

use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::Json;

/// Maximum number of individual hit records serialized for an ROI `sight_probe` response.
pub const MAX_PROBE_RETURNED_HITS: usize = 64;

const BVH_LEAF: usize = 4;

/// Provenance metadata recorded per draw call during a probe pass (`draw_id = draw_index + 1`).
#[derive(Clone, Debug, PartialEq)]
pub struct DrawProvenance {
    pub draw_index: usize,
    pub entity_id: u64,
    pub entity_path: String,
    pub part_idx: usize,
    pub part_name: String,
    pub material_name: String,
    pub provenance_prefix: String,
    pub world_xform: Mat4,
}

/// Raw Stage-1 readback values for a single queried pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbePixelInput {
    pub px: u32,
    pub py: u32,
    pub draw_id: u32,
    pub depth: f32,
    pub lit_rgba: [u8; 4],
    pub local_grad_3x3: f32,
}

/// CPU-side geometry slices for the single draw part identified by `draw_id`.
#[derive(Clone, Copy, Debug)]
pub struct ProbePartMesh<'a> {
    pub positions: &'a [[f32; 3]],
    pub normals: &'a [[f32; 3]],
    pub uvs: &'a [[f32; 2]],
    pub indices: &'a [u32],
    pub tri_loops: Option<&'a [u32]>,
    pub loop_names: Option<&'a [String]>,
}

/// Optional material AOV values sampled at the probed pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProbeAovSample {
    pub albedo_srgb: Option<[u8; 3]>,
    pub orm: Option<[f32; 3]>,
}

/// Exact Möller-Trumbore ray-triangle hit on a part mesh in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayTriHit {
    pub triangle_idx: u32,
    pub barycentrics: [f32; 3],
    pub world_pos: Vec3,
    pub uv0: Option<[f32; 2]>,
    pub geo_normal: Vec3,
    pub shaded_normal: Vec3,
    pub t: f32,
}

/// Complete resolved probe record for one screen pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeHit {
    pub px: u32,
    pub py: u32,
    pub hit: bool,
    pub entity_id: Option<u64>,
    pub entity_path: Option<String>,
    pub part_name: Option<String>,
    pub material_name: Option<String>,
    pub world_pos_m: Option<[f32; 3]>,
    pub depth: f32,
    pub triangle_idx: Option<u32>,
    pub barycentrics: Option<[f32; 3]>,
    pub uv0: Option<[f32; 2]>,
    pub geo_normal: Option<[f32; 3]>,
    pub shaded_normal: Option<[f32; 3]>,
    pub albedo_srgb: Option<[u8; 3]>,
    pub orm: Option<[f32; 3]>,
    pub lit_rgba: [u8; 4],
    pub local_grad_3x3: f32,
    pub provenance_handle: Option<String>,
}

impl ProbeHit {
    /// Serializes this probe hit to deterministic JSON with rounded metric/vector coordinates.
    pub fn to_json(&self) -> Json {
        let mut obj = Json::obj([
            ("px", Json::from(u64::from(self.px))),
            ("py", Json::from(u64::from(self.py))),
            ("hit", Json::from(self.hit)),
            ("depth", Json::from(round6(self.depth))),
            ("lit_rgba", Json::arr(self.lit_rgba.map(|c| Json::from(u64::from(c))))),
            ("local_grad_3x3", Json::from(round5(self.local_grad_3x3))),
        ]);
        set_opt(&mut obj, "entity_id", self.entity_id, Json::from);
        set_opt(&mut obj, "entity_path", self.entity_path.as_deref(), Json::from);
        set_opt(&mut obj, "part_name", self.part_name.as_deref(), Json::from);
        set_opt(&mut obj, "material_name", self.material_name.as_deref(), Json::from);
        set_opt(&mut obj, "world_pos_m", self.world_pos_m, vec3_arr_json);
        set_opt(&mut obj, "triangle_idx", self.triangle_idx, |v| Json::from(u64::from(v)));
        set_opt(&mut obj, "barycentrics", self.barycentrics, vec3_arr_json);
        set_opt(&mut obj, "uv0", self.uv0, |u| Json::arr([Json::from(round5(u[0])), Json::from(round5(u[1]))]));
        set_opt(&mut obj, "geo_normal", self.geo_normal, vec3_arr_json);
        set_opt(&mut obj, "shaded_normal", self.shaded_normal, vec3_arr_json);
        set_opt(&mut obj, "albedo_srgb", self.albedo_srgb, |a| Json::arr(a.map(|c| Json::from(u64::from(c)))));
        set_opt(&mut obj, "orm", self.orm, vec3_arr_json);
        set_opt(&mut obj, "provenance_handle", self.provenance_handle.as_deref(), Json::from);
        obj
    }
}

/// Unprojects screen pixel center `(px + 0.5, py + 0.5)` at Vulkan reversed-Z depth `(0, 1]`
/// back to world space metres using `inv_view_proj` (Vulkan clip: x right, y down, depth 1=near,
/// 0=infinity/far). Returns `None` for invalid dimensions, clear depth `<= 0`, or singular clip w.
pub fn unproject_reversed_z(px: u32, py: u32, width: u32, height: u32, depth: f32, inv_view_proj: &Mat4) -> Option<Vec3> {
    if width == 0 || height == 0 || !depth.is_finite() || depth <= 0.0 || depth > 1.0 {
        return None;
    }
    let ndc_x = ((px as f32 + 0.5) / width as f32) * 2.0 - 1.0;
    let ndc_y = ((py as f32 + 0.5) / height as f32) * 2.0 - 1.0;
    let h = inv_view_proj.mul_vec4(Vec4::new(ndc_x, ndc_y, depth, 1.0));
    if !h.w.is_finite() || h.w.abs() <= 1e-12 {
        return None;
    }
    let p = h.truncate() * (1.0 / h.w);
    (p.x.is_finite() && p.y.is_finite() && p.z.is_finite()).then_some(p)
}

/// Builds the world-space `(origin, unit_dir)` ray passing through pixel center `(px + 0.5, py + 0.5)`
/// directly from `inv_view_proj` (works for both reversed-Z perspective and orthographic cameras).
pub fn pixel_ray(px: u32, py: u32, width: u32, height: u32, inv_view_proj: &Mat4) -> Option<(Vec3, Vec3)> {
    let p_near = unproject_reversed_z(px, py, width, height, 1.0, inv_view_proj)?;
    let p_mid = unproject_reversed_z(px, py, width, height, 0.5, inv_view_proj)?;
    let d = p_mid - p_near;
    let len = d.length();
    (len.is_finite() && len > 1e-12).then(|| (p_near, d * (1.0 / len)))
}

/// Sobel luminance gradient magnitude in the clamped 3×3 neighborhood around `(px, py)`.
/// Returns a value in `[0, ~1.414]` (1.0 for a full black-to-white step edge).
pub fn local_gradient_3x3(rgba: &[u8], width: u32, height: u32, px: u32, py: u32) -> f32 {
    let need = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || rgba.len() < need {
        return 0.0;
    }
    let s = |dx: i32, dy: i32| -> f32 {
        let sx = (px as i32 + dx).clamp(0, width as i32 - 1) as usize;
        let sy = (py as i32 + dy).clamp(0, height as i32 - 1) as usize;
        let o = (sy * width as usize + sx) * 4;
        (0.2126 * f32::from(rgba[o]) + 0.7152 * f32::from(rgba[o + 1]) + 0.0722 * f32::from(rgba[o + 2])) / 255.0
    };
    let gx = (-s(-1, -1) + s(1, -1)) + 2.0 * (-s(-1, 0) + s(1, 0)) + (-s(-1, 1) + s(1, 1));
    let gy = (-s(-1, -1) - 2.0 * s(0, -1) - s(1, -1)) + (s(-1, 1) + 2.0 * s(0, 1) + s(1, 1));
    (gx * gx + gy * gy).sqrt() * 0.25
}

/// Compact AABB BVH over one part's world-space triangles for fast multi-pixel ROI probing.
pub struct PartMeshBvh {
    tris: Vec<(u32, [Vec3; 3], [usize; 3])>,
    order: Vec<u32>,
    nodes: Vec<ProbeBvhNode>,
    nmat: [Vec3; 3],
}

#[derive(Clone, Copy)]
struct ProbeBvhNode { lo: Vec3, hi: Vec3, left: u32, count: u32, right: u32 }

impl PartMeshBvh {
    pub fn build(positions: &[[f32; 3]], indices: &[u32], world_xform: &Mat4) -> Self {
        let (mut tris, mut bounds, mut cents) = (Vec::new(), Vec::new(), Vec::new());
        for (tri_idx, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() { continue; }
            let v0 = world_xform.transform_point(arr_to_v3(positions[i0]));
            let v1 = world_xform.transform_point(arr_to_v3(positions[i1]));
            let v2 = world_xform.transform_point(arr_to_v3(positions[i2]));
            bounds.push((v0.min(v1).min(v2), v0.max(v1).max(v2)));
            cents.push((v0 + v1 + v2) * (1.0 / 3.0));
            tris.push((tri_idx as u32, [v0, v1, v2], [i0, i1, i2]));
        }
        let n = tris.len();
        let (mut order, mut nodes) = ((0..n as u32).collect::<Vec<_>>(), Vec::with_capacity(n.max(1) * 2));
        if n > 0 { build_probe_bvh(&bounds, &cents, &mut order, 0, n, &mut nodes); }
        Self { tris, order, nodes, nmat: normal_cofactor_3x3(world_xform) }
    }

    pub fn intersect(&self, ray_origin: Vec3, ray_dir: Vec3, normals: &[[f32; 3]], uvs: &[[f32; 2]]) -> Option<RayTriHit> {
        if self.nodes.is_empty() { return None; }
        let dir = ray_dir.normalize();
        let inv_d = Vec3::new(safe_inv(dir.x), safe_inv(dir.y), safe_inv(dir.z));
        let (mut best, mut best_t) = (None, f32::INFINITY);
        let mut stack = vec![0u32];
        while let Some(ni) = stack.pop() {
            let node = self.nodes[ni as usize];
            if !ray_aabb_hit(ray_origin, inv_d, node.lo, node.hi, best_t) { continue; }
            if node.count > 0 {
                for &ti in &self.order[node.left as usize..(node.left + node.count) as usize] {
                    let (tri_idx, [v0, v1, v2], [i0, i1, i2]) = self.tris[ti as usize];
                    if let Some(hit) = intersect_tri_mt(ray_origin, dir, tri_idx, v0, v1, v2, [i0, i1, i2], normals, uvs, &self.nmat, best_t) {
                        best_t = hit.t;
                        best = Some(hit);
                    }
                }
            } else {
                stack.push(node.right);
                stack.push(node.left);
            }
        }
        best
    }
}

fn build_probe_bvh(bounds: &[(Vec3, Vec3)], cents: &[Vec3], order: &mut [u32], start: usize, end: usize, nodes: &mut Vec<ProbeBvhNode>) -> u32 {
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
    nodes.push(ProbeBvhNode { lo, hi, left: start as u32, count: count as u32, right: 0 });
    if count <= BVH_LEAF { return idx; }
    let ext = chi - clo;
    let ax = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
    let key = |ti: u32| match ax { 0 => cents[ti as usize].x, 1 => cents[ti as usize].y, _ => cents[ti as usize].z };
    order[start..end].sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
    let mid = start + count / 2;
    let left = build_probe_bvh(bounds, cents, order, start, mid, nodes);
    let right = build_probe_bvh(bounds, cents, order, mid, end, nodes);
    nodes[idx as usize] = ProbeBvhNode { lo, hi, left, count: 0, right };
    idx
}

#[inline]
fn safe_inv(v: f32) -> f32 { if v.abs() > 1e-12 { 1.0 / v } else { if v.is_sign_negative() { -1e12 } else { 1e12 } } }

#[inline]
fn ray_aabb_hit(o: Vec3, inv_d: Vec3, lo: Vec3, hi: Vec3, t_max: f32) -> bool {
    let (t0x, t1x) = ((lo.x - o.x) * inv_d.x, (hi.x - o.x) * inv_d.x);
    let (t0y, t1y) = ((lo.y - o.y) * inv_d.y, (hi.y - o.y) * inv_d.y);
    let (t0z, t1z) = ((lo.z - o.z) * inv_d.z, (hi.z - o.z) * inv_d.z);
    let tmin = t0x.min(t1x).max(t0y.min(t1y)).max(t0z.min(t1z)).max(0.0);
    let tmax = t0x.max(t1x).min(t0y.max(t1y)).min(t0z.max(t1z)).min(t_max);
    tmax + 1e-5 >= tmin
}

#[allow(clippy::too_many_arguments)]
fn intersect_tri_mt(
    ray_origin: Vec3, dir: Vec3, tri_idx: u32, v0: Vec3, v1: Vec3, v2: Vec3,
    idx: [usize; 3], normals: &[[f32; 3]], uvs: &[[f32; 2]], nmat: &[Vec3; 3], best_t: f32,
) -> Option<RayTriHit> {
    let (e1, e2) = (v1 - v0, v2 - v0);
    let h = dir.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-10 { return None; }
    let inv_det = 1.0 / det;
    let s = ray_origin - v0;
    let u = inv_det * s.dot(h);
    if !(-1e-6..=1.0 + 1e-6).contains(&u) { return None; }
    let q = s.cross(e1);
    let v = inv_det * dir.dot(q);
    if v < -1e-6 || u + v > 1.0 + 1e-6 { return None; }
    let t = inv_det * e2.dot(q);
    if t < 0.0 || !t.is_finite() || t >= best_t { return None; }
    let (uc, vc) = (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let wc = (1.0 - uc - vc).max(0.0);
    let sum = wc + uc + vc;
    let (w_n, u_n, v_n) = if sum > 0.0 { (wc / sum, uc / sum, vc / sum) } else { (1.0, 0.0, 0.0) };
    let world_pos = v0 * w_n + v1 * u_n + v2 * v_n;
    let geo_normal = e1.cross(e2).normalize();
    let [i0, i1, i2] = idx;
    let shaded_normal = if i0 < normals.len() && i1 < normals.len() && i2 < normals.len() {
        let nl = arr_to_v3(normals[i0]) * w_n + arr_to_v3(normals[i1]) * u_n + arr_to_v3(normals[i2]) * v_n;
        mul_3x3(nmat, nl).normalize()
    } else {
        geo_normal
    };
    let uv0 = (i0 < uvs.len() && i1 < uvs.len() && i2 < uvs.len()).then(|| [
        uvs[i0][0] * w_n + uvs[i1][0] * u_n + uvs[i2][0] * v_n,
        uvs[i0][1] * w_n + uvs[i1][1] * u_n + uvs[i2][1] * v_n,
    ]);
    Some(RayTriHit { triangle_idx: tri_idx, barycentrics: [w_n, u_n, v_n], world_pos, uv0, geo_normal, shaded_normal, t })
}

/// Exact double-sided Möller-Trumbore ray-triangle intersection over a part mesh in world space.
pub fn intersect_part_mesh(
    ray_origin: Vec3,
    ray_dir: Vec3,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
    world_xform: &Mat4,
) -> Option<RayTriHit> {
    let dir = ray_dir.normalize();
    let nmat = normal_cofactor_3x3(world_xform);
    let (mut best, mut best_t) = (None, f32::INFINITY);
    for (tri_idx, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() { continue; }
        let v0 = world_xform.transform_point(arr_to_v3(positions[i0]));
        let v1 = world_xform.transform_point(arr_to_v3(positions[i1]));
        let v2 = world_xform.transform_point(arr_to_v3(positions[i2]));
        if let Some(hit) = intersect_tri_mt(ray_origin, dir, tri_idx as u32, v0, v1, v2, [i0, i1, i2], normals, uvs, &nmat, best_t) {
            best_t = hit.t;
            best = Some(hit);
        }
    }
    best
}

/// Formats the canonical provenance handle for a hit draw and triangle (`loop::<name>`,
/// `import::submesh_<k>/mat_<name>`, `shape::<kind>`, `terrain::<layer>`, or fallback).
pub fn resolve_provenance_handle(
    prov: &DrawProvenance,
    tri_idx: u32,
    tri_loops: Option<&[u32]>,
    loop_names: Option<&[String]>,
) -> String {
    if let Some(name) = tri_loops
        .and_then(|l| l.get(tri_idx as usize))
        .and_then(|&id| loop_names.and_then(|n| n.get(id as usize)))
        .filter(|n| !n.is_empty())
    {
        return format!("loop::{name}");
    }
    let pfx = prov.provenance_prefix.as_str();
    if pfx == "import" || pfx.starts_with("import::") {
        return format!("import::submesh_{}/mat_{}", prov.part_idx, prov.material_name);
    }
    if pfx.starts_with("shape::") || pfx.starts_with("terrain::") {
        return pfx.to_owned();
    }
    if !pfx.is_empty() {
        return format!("{pfx}::part_{}/mat_{}", prov.part_idx, prov.material_name);
    }
    format!("part::{}::mat_{}", prov.part_name, prov.material_name)
}

/// Resolves a Stage-1 probe pixel against draw provenance, optional CPU part mesh, and optional AOV sample.
pub fn resolve_probe_pixel(
    pixel: &ProbePixelInput,
    width: u32,
    height: u32,
    inv_view_proj: &Mat4,
    prov: Option<&DrawProvenance>,
    mesh: Option<&ProbePartMesh<'_>>,
    aov: Option<ProbeAovSample>,
) -> ProbeHit {
    resolve_probe_pixel_bvh(pixel, width, height, inv_view_proj, prov, mesh, None, aov)
}

/// Like [`resolve_probe_pixel`], using a prebuilt [`PartMeshBvh`] when probing multiple ROI pixels.
#[allow(clippy::too_many_arguments)]
pub fn resolve_probe_pixel_bvh(
    pixel: &ProbePixelInput,
    width: u32,
    height: u32,
    inv_view_proj: &Mat4,
    prov: Option<&DrawProvenance>,
    mesh: Option<&ProbePartMesh<'_>>,
    bvh: Option<&PartMeshBvh>,
    aov: Option<ProbeAovSample>,
) -> ProbeHit {
    let sample = aov.unwrap_or_default();
    let mut out = ProbeHit {
        px: pixel.px,
        py: pixel.py,
        hit: false,
        entity_id: None,
        entity_path: None,
        part_name: None,
        material_name: None,
        world_pos_m: None,
        depth: pixel.depth,
        triangle_idx: None,
        barycentrics: None,
        uv0: None,
        geo_normal: None,
        shaded_normal: None,
        albedo_srgb: sample.albedo_srgb,
        orm: sample.orm,
        lit_rgba: pixel.lit_rgba,
        local_grad_3x3: pixel.local_grad_3x3,
        provenance_handle: None,
    };
    let Some(prov) = prov.filter(|_| pixel.draw_id != 0) else {
        return out;
    };
    out.hit = true;
    out.entity_id = Some(prov.entity_id);
    out.entity_path = Some(prov.entity_path.clone());
    out.part_name = Some(prov.part_name.clone());
    out.material_name = Some(prov.material_name.clone());

    let ray_hit = mesh.and_then(|m| {
        let (orig, dir) = pixel_ray(pixel.px, pixel.py, width, height, inv_view_proj)?;
        match bvh {
            Some(tree) => tree.intersect(orig, dir, m.normals, m.uvs),
            None => intersect_part_mesh(orig, dir, m.positions, m.normals, m.uvs, m.indices, &prov.world_xform),
        }
    });
    if let Some(h) = ray_hit {
        out.world_pos_m = Some([h.world_pos.x, h.world_pos.y, h.world_pos.z]);
        out.triangle_idx = Some(h.triangle_idx);
        out.barycentrics = Some(h.barycentrics);
        out.uv0 = h.uv0;
        out.geo_normal = Some([h.geo_normal.x, h.geo_normal.y, h.geo_normal.z]);
        out.shaded_normal = Some([h.shaded_normal.x, h.shaded_normal.y, h.shaded_normal.z]);
        out.provenance_handle = Some(resolve_provenance_handle(
            prov,
            h.triangle_idx,
            mesh.and_then(|m| m.tri_loops),
            mesh.and_then(|m| m.loop_names),
        ));
    } else {
        out.world_pos_m = unproject_reversed_z(pixel.px, pixel.py, width, height, pixel.depth, inv_view_proj).map(|p| [p.x, p.y, p.z]);
        out.provenance_handle = Some(resolve_provenance_handle(prov, u32::MAX, None, None));
    }
    out
}

fn set_opt<T>(obj: &mut Json, key: &str, val: Option<T>, f: impl FnOnce(T) -> Json) {
    if let Some(v) = val {
        obj.set(key, f(v));
    }
}

fn arr_to_v3(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn normal_cofactor_3x3(m: &Mat4) -> [Vec3; 3] {
    let c0 = Vec3::new(m.cols[0][0], m.cols[0][1], m.cols[0][2]);
    let c1 = Vec3::new(m.cols[1][0], m.cols[1][1], m.cols[1][2]);
    let c2 = Vec3::new(m.cols[2][0], m.cols[2][1], m.cols[2][2]);
    [c1.cross(c2), c2.cross(c0), c0.cross(c1)]
}

fn mul_3x3(cols: &[Vec3; 3], v: Vec3) -> Vec3 {
    cols[0] * v.x + cols[1] * v.y + cols[2] * v.z
}

fn round5(v: f32) -> f64 { (f64::from(v) * 1e5).round() / 1e5 }
fn round6(v: f32) -> f64 { (f64::from(v) * 1e6).round() / 1e6 }
fn vec3_arr_json(v: [f32; 3]) -> Json { Json::arr([Json::from(round5(v[0])), Json::from(round5(v[1])), Json::from(round5(v[2]))]) }

#[cfg(test)]
mod tests {
    use super::*;
    use specula_core::math::{project_to_screen, Quat};

    #[test]
    fn unproject_reversed_z_roundtrips_within_submillimetre() {
        let (w, h) = (320, 240);
        let vp = Mat4::perspective_vk_reverse_z(50f32.to_radians(), w as f32 / h as f32, 0.05)
            * Mat4::look_at_rh(Vec3::new(0.4, 1.5, 2.2), Vec3::new(0.0, 1.4, 0.0), Vec3::Y);
        let inv_vp = vp.inverse().expect("invertible");
        for &(px, py, d) in &[(160u32, 120u32, 0.025f32), (80, 60, 0.1), (250, 190, 0.5)] {
            let world = unproject_reversed_z(px, py, w, h, d, &inv_vp).expect("world point");
            let (sx, sy, sz) = project_to_screen(&vp, world, w, h).expect("in front");
            assert!((sx - (px as f32 + 0.5)).abs() < 1e-3 && (sy - (py as f32 + 0.5)).abs() < 1e-3);
            assert!((sz - d).abs() < 1e-5);
            let world2 = unproject_reversed_z(px, py, w, h, sz, &inv_vp).expect("second unproject");
            assert!((world2 - world).length() < 1e-4, "roundtrip error > 1e-4 m");
        }
        assert!(unproject_reversed_z(160, 120, w, h, 0.0, &inv_vp).is_none());
    }

    #[test]
    fn intersect_part_mesh_returns_exact_barycentrics_and_normals() {
        let positions = [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let normals = [Vec3::new(-0.3, 0.0, 1.0), Vec3::new(0.3, 0.0, 1.0), Vec3::new(0.0, 0.3, 1.0)]
            .map(|n| { let u = n.normalize(); [u.x, u.y, u.z] });
        let uvs = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
        let xform = Mat4::from_trs(Vec3::new(0.0, 0.5, -2.0), Quat::IDENTITY, Vec3::ONE);
        let target_y = 0.5 + 2.0 / 3.0;
        let hit = intersect_part_mesh(Vec3::new(0.0, target_y, 1.0), -Vec3::Z, &positions, &normals, &uvs, &[0, 1, 2], &xform).expect("hit");
        assert_eq!(hit.triangle_idx, 0);
        assert!(hit.barycentrics.iter().all(|&b| (b - 1.0 / 3.0).abs() < 1e-4));
        assert!((hit.world_pos - Vec3::new(0.0, target_y, -2.0)).length() < 1e-4);
        assert!((hit.geo_normal - Vec3::Z).length() < 1e-4 && hit.shaded_normal.y > 0.05);
        let uv = hit.uv0.expect("uv");
        assert!((uv[0] - 0.5).abs() < 1e-4 && (uv[1] - 1.0 / 3.0).abs() < 1e-4);
        let bvh = PartMeshBvh::build(&positions, &[0, 1, 2], &xform);
        let bvh_hit = bvh.intersect(Vec3::new(0.0, target_y, 1.0), -Vec3::Z, &normals, &uvs).expect("bvh hit");
        assert_eq!(bvh_hit.triangle_idx, hit.triangle_idx);
        assert!((bvh_hit.world_pos - hit.world_pos).length() < 1e-5);
    }

    #[test]
    fn local_gradient_3x3_detects_step_edge_and_zero_on_flat() {
        let mut buf = vec![128u8; 8 * 8 * 4];
        assert_eq!(local_gradient_3x3(&buf, 8, 8, 4, 4), 0.0);
        for y in 0..8 {
            for x in 0..8 {
                let v = if x < 4 { 0 } else { 255 };
                buf[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        assert!((local_gradient_3x3(&buf, 8, 8, 4, 4) - 1.0).abs() < 0.02);
    }

    #[test]
    fn resolve_provenance_handle_formats_all_asset_families() {
        let mk = |pfx: &str| DrawProvenance {
            draw_index: 0, entity_id: 7, entity_path: "/hero".into(), part_idx: 2,
            part_name: "skin:head".into(), material_name: "skin".into(),
            provenance_prefix: pfx.into(), world_xform: Mat4::IDENTITY,
        };
        let names = vec!["eye_socket_l".to_owned(), "brow_ridge".to_owned()];
        assert_eq!(resolve_provenance_handle(&mk("recipe"), 1, Some(&[0, 1]), Some(&names)), "loop::brow_ridge");
        assert_eq!(resolve_provenance_handle(&mk("import"), 0, None, None), "import::submesh_2/mat_skin");
        assert_eq!(resolve_provenance_handle(&mk("shape::capsule"), 0, None, None), "shape::capsule");
        assert_eq!(resolve_provenance_handle(&mk("terrain::granite"), 0, None, None), "terrain::granite");
    }
}
