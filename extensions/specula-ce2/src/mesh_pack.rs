//! Deterministic vertex attribute packing (snorm16, 10-10-10-2, IEEE-754 binary16, u16 skin
//! weights) and spatial-locality meshlet builder (`<= 64` vertices, `<= 126` triangles) with
//! exact bounding spheres and backface normal cones for Creation Engine 2 `.mesh` files.

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{canon_f32, SubmeshIR};
use specula_core::dmath;

/// Maximum unique vertices permitted in a single CE2 meshlet.
pub const CE2_MAX_MESHLET_VERTICES: usize = 64;

/// Maximum triangles permitted in a single CE2 meshlet.
pub const CE2_MAX_MESHLET_TRIANGLES: usize = 126;

/// One spatial-locality meshlet descriptor and its exact culling bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct Ce2Meshlet {
    pub submesh_index: u32,
    pub vertex_offset: u32,
    pub vertex_count: u32,
    pub primitive_offset: u32,
    pub primitive_count: u32,
    pub sphere_center: [f32; 3],
    pub sphere_radius: f32,
    pub cone_axis: [f32; 3],
    /// Minimum dot product between `cone_axis` and any triangle normal in the meshlet
    /// (in `[-1.0, 1.0]`; `1.0` for coplanar faces, `< 0.0` when normals span a hemisphere).
    pub cone_cutoff: f32,
}

/// Complete meshlet buffers built for one CE2 `.mesh` container.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltMeshlets {
    pub meshlets: Vec<Ce2Meshlet>,
    /// Global vertex indices (`u16`) referenced by each meshlet's `[vertex_offset..+vertex_count]`.
    pub vertex_indices: Vec<u16>,
    /// Local triangle vertex triples (`0..vertex_count`) for each meshlet primitive.
    pub primitive_indices: Vec<[u8; 3]>,
}

/// Hand-written zero-dependency IEEE-754 `f32 -> binary16 (u16)` encoder using
/// round-to-nearest-ties-to-even. Canonicalizes `-0.0` to `+0.0`.
pub fn f32_to_f16(v: f32) -> u16 {
    if v == 0.0 {
        return 0x0000;
    }
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let frac = bits & 0x007f_ffff;

    if exp == 0xff {
        return if frac == 0 {
            sign | 0x7c00
        } else {
            sign | 0x7e00 | (((frac >> 13) as u16).max(1) & 0x01ff)
        };
    }

    let unbiased = exp - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased >= -14 {
        let mut h_exp = (unbiased + 15) as u32;
        let mant = frac >> 13;
        let rem = frac & 0x1fff;
        let round_up = rem > 0x1000 || (rem == 0x1000 && (mant & 1) != 0);
        let mut mant_rounded = mant + u32::from(round_up);
        if mant_rounded == 0x400 {
            mant_rounded = 0;
            h_exp += 1;
            if h_exp >= 31 {
                return sign | 0x7c00;
            }
        }
        return sign | ((h_exp as u16) << 10) | (mant_rounded as u16);
    }
    if unbiased >= -25 {
        let sig = frac | 0x0080_0000;
        let shift = (-14 - unbiased) as u32 + 13;
        let mant = sig >> shift;
        let half = 1u32 << (shift - 1);
        let rem = sig & ((1u32 << shift) - 1);
        let round_up = rem > half || (rem == half && (mant & 1) != 0);
        let mant_rounded = mant + u32::from(round_up);
        if mant_rounded == 0 {
            return 0x0000;
        }
        return sign | (mant_rounded as u16);
    }
    0x0000
}

/// Packs a 3D position into signed 16-bit normalized coordinates `[-32767, +32767]` relative to
/// `offset` and `half_extent`. Exact endpoints map to `-32767` and `+32767`.
pub fn pack_snorm16_position(pos: [f32; 3], offset: [f32; 3], half_extent: [f32; 3]) -> [i16; 3] {
    let mut out = [0i16; 3];
    for k in 0..3 {
        let he = half_extent[k];
        if he <= 1e-12 {
            out[k] = 0;
        } else {
            let norm = ((pos[k] - offset[k]) / he).clamp(-1.0, 1.0);
            let q = dmath::round(norm * 32767.0).clamp(-32767.0, 32767.0) as i32;
            out[k] = q as i16;
        }
    }
    out
}

/// Packs a unit 3D direction vector (`xyz ∈ [-1, 1]`) and handedness sign (`w ∈ {-1, +1}`) into
/// a 10-10-10-2 `u32`: each axis is biased into `0..=1022` (`511` = exact `0.0`, `< 0.1°` max
/// angular error) and the top 2 bits store `3` for `+1.0` and `0` for `-1.0`.
pub fn pack_10_10_10_2(vec: [f32; 3], w_sign: f32) -> u32 {
    let len2 = vec[0] * vec[0] + vec[1] * vec[1] + vec[2] * vec[2];
    let u = if len2.is_finite() && len2 > 1e-24 {
        let inv = 1.0 / len2.sqrt();
        [vec[0] * inv, vec[1] * inv, vec[2] * inv]
    } else {
        [0.0, 0.0, 1.0]
    };
    let enc = |c: f32| -> u32 {
        let q = dmath::round(c.clamp(-1.0, 1.0) * 511.0).clamp(-511.0, 511.0) as i32;
        (q + 511) as u32
    };
    let x = enc(u[0]) & 0x3ff;
    let y = enc(u[1]) & 0x3ff;
    let z = enc(u[2]) & 0x3ff;
    let w: u32 = if w_sign < 0.0 { 0 } else { 3 };
    x | (y << 10) | (z << 20) | (w << 30)
}

/// Packs linear RGBA `[0.0..=1.0]` into deterministic RGBA8 unorm bytes.
pub fn pack_rgba8(c: [f32; 4]) -> [u8; 4] {
    [
        dmath::round(c[0].clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round(c[1].clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round(c[2].clamp(0.0, 1.0) * 255.0) as u8,
        dmath::round(c[3].clamp(0.0, 1.0) * 255.0) as u8,
    ]
}

/// Quantizes `N` non-negative skinning weights to `u16` values summing to exactly `65_535`
/// using deterministic largest-remainder distribution.
pub fn quantize_weights_u16<const N: usize>(weights: [f32; N]) -> [u16; N] {
    let mut clean = [0.0f64; N];
    let mut sum = 0.0f64;
    for k in 0..N {
        if weights[k].is_finite() && weights[k] > 0.0 {
            clean[k] = f64::from(weights[k]);
            sum += clean[k];
        }
    }
    if sum <= 1e-12 {
        let mut out = [0u16; N];
        if N > 0 {
            out[0] = 65_535;
        }
        return out;
    }
    let scale = 65_535.0 / sum;
    let mut base = [0u32; N];
    let mut rem = [(0.0f64, 0usize); N];
    let mut total = 0u32;
    for k in 0..N {
        let scaled = clean[k] * scale;
        let fl = dmath::floor_f64(scaled);
        base[k] = fl as u32;
        total += base[k];
        rem[k] = (scaled - fl, k);
    }
    rem.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let need = 65_535u32.saturating_sub(total) as usize;
    for &(_, idx) in rem.iter().take(need.min(N)) {
        base[idx] += 1;
    }
    let mut out = [0u16; N];
    for k in 0..N {
        out[k] = base[k].min(65_535) as u16;
    }
    out
}

/// Computes exact AABB `(min, max)` and tightened Ritter bounding sphere `(center, radius)`
/// strictly using IEEE 754 basic arithmetic (`+ - * / sqrt`).
pub fn compute_aabb_and_sphere(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
    if points.is_empty() {
        return ([0.0; 3], [0.0; 3], [0.0; 3], 0.0);
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut ext = [0usize; 6];
    for (i, &p) in points.iter().enumerate() {
        for k in 0..3 {
            if p[k] < min[k] {
                min[k] = p[k];
                ext[k * 2] = i;
            }
            if p[k] > max[k] {
                max[k] = p[k];
                ext[k * 2 + 1] = i;
            }
        }
    }
    let dist2 = |a: [f64; 3], b: [f64; 3]| -> f64 {
        let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
        dx * dx + dy * dy + dz * dz
    };
    let to64 = |p: [f32; 3]| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];

    let mut best = (ext[0], ext[1]);
    let mut best_d2 = -1.0f64;
    for a in 0..6 {
        for b in (a + 1)..6 {
            let d2 = dist2(to64(points[ext[a]]), to64(points[ext[b]]));
            if d2 > best_d2 {
                best_d2 = d2;
                best = (ext[a], ext[b]);
            }
        }
    }
    let (pa, pb) = (to64(points[best.0]), to64(points[best.1]));
    let mut center = [0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1]), 0.5 * (pa[2] + pb[2])];
    let mut radius = 0.5 * best_d2.max(0.0).sqrt();

    for &p32 in points {
        let p = to64(p32);
        let d2 = dist2(p, center);
        if d2 > radius * radius {
            let d = d2.sqrt();
            let new_r = 0.5 * (radius + d);
            let k = (new_r - radius) / d;
            center = [
                center[0] + (p[0] - center[0]) * k,
                center[1] + (p[1] - center[1]) * k,
                center[2] + (p[2] - center[2]) * k,
            ];
            radius = new_r;
        }
    }
    let mut exact_r2 = 0.0f64;
    for &p32 in points {
        let d2 = dist2(to64(p32), center);
        if d2 > exact_r2 {
            exact_r2 = d2;
        }
    }
    let r = exact_r2.sqrt() as f32;
    let c = [canon_f32(center[0] as f32), canon_f32(center[1] as f32), canon_f32(center[2] as f32)];
    let mn = [canon_f32(min[0]), canon_f32(min[1]), canon_f32(min[2])];
    let mx = [canon_f32(max[0]), canon_f32(max[1]), canon_f32(max[2])];
    (mn, mx, c, canon_f32(r))
}

fn expand_bits_10(v: u32) -> u32 {
    let mut x = v & 0x3ff;
    x = (x | (x << 16)) & 0x0300_00ff;
    x = (x | (x << 8)) & 0x0300_f00f;
    x = (x | (x << 4)) & 0x030c_30c3;
    x = (x | (x << 2)) & 0x0924_9249;
    x
}

fn morton_3d_10bit(p: [f32; 3], aabb_min: [f32; 3], inv_extent: [f32; 3]) -> u32 {
    let q = |v: f32, mn: f32, inv: f32| -> u32 {
        let t = ((v - mn) * inv).clamp(0.0, 1.0);
        dmath::round(t * 1023.0).clamp(0.0, 1023.0) as u32
    };
    let x = expand_bits_10(q(p[0], aabb_min[0], inv_extent[0]));
    let y = expand_bits_10(q(p[1], aabb_min[1], inv_extent[1]));
    let z = expand_bits_10(q(p[2], aabb_min[2], inv_extent[2]));
    (x << 2) | (y << 1) | z
}

fn tri_face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let len2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
    if len2 > 1e-24 {
        let inv = 1.0 / len2.sqrt();
        [n[0] * inv, n[1] * inv, n[2] * inv]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Deterministic spatial-locality meshlet builder (`<= 64` vertices, `<= 126` triangles per
/// meshlet). Builds meshlets per submesh using `BTreeMap` Morton-code spatial ordering plus
/// vertex-sharing greedy cluster growth, computing exact bounding spheres and normal cones.
pub fn build_meshlets(
    positions: &[[f32; 3]],
    indices: &[u16],
    submeshes: &[SubmeshIR],
) -> BuiltMeshlets {
    let (aabb_min, aabb_max, _, _) = compute_aabb_and_sphere(positions);
    let inv_extent = [
        if aabb_max[0] - aabb_min[0] > 1e-9 { 1.0 / (aabb_max[0] - aabb_min[0]) } else { 0.0 },
        if aabb_max[1] - aabb_min[1] > 1e-9 { 1.0 / (aabb_max[1] - aabb_min[1]) } else { 0.0 },
        if aabb_max[2] - aabb_min[2] > 1e-9 { 1.0 / (aabb_max[2] - aabb_min[2]) } else { 0.0 },
    ];

    let ranges: Vec<(u32, usize, usize)> = if submeshes.is_empty() {
        vec![(0, 0, indices.len())]
    } else {
        submeshes
            .iter()
            .enumerate()
            .map(|(si, s)| {
                let start = s.first_index as usize;
                let end = start.saturating_add(s.index_count as usize);
                (si as u32, start, end)
            })
            .collect()
    };

    let mut meshlets = Vec::new();
    let mut vertex_indices = Vec::new();
    let mut primitive_indices = Vec::new();

    for (submesh_index, start, end) in ranges {
        let end = end.min(indices.len());
        if start >= end {
            continue;
        }
        let tri_count = (end - start) / 3;
        if tri_count == 0 {
            continue;
        }

        // Deterministic Morton ordering via BTreeMap + per-vertex triangle adjacency list.
        let mut morton_order: BTreeMap<(u32, usize), usize> = BTreeMap::new();
        let mut vert_to_tris: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
        let mut tris: Vec<[u16; 3]> = Vec::with_capacity(tri_count);

        for local_t in 0..tri_count {
            let base = start + local_t * 3;
            let tri = [indices[base], indices[base + 1], indices[base + 2]];
            let (Some(&pa), Some(&pb), Some(&pc)) = (
                positions.get(tri[0] as usize),
                positions.get(tri[1] as usize),
                positions.get(tri[2] as usize),
            ) else {
                continue;
            };
            let tid = tris.len();
            tris.push(tri);
            let centroid = [
                (pa[0] + pb[0] + pc[0]) / 3.0,
                (pa[1] + pb[1] + pc[1]) / 3.0,
                (pa[2] + pb[2] + pc[2]) / 3.0,
            ];
            let code = morton_3d_10bit(centroid, aabb_min, inv_extent);
            morton_order.insert((code, tid), tid);
            for &v in &tri {
                vert_to_tris.entry(v).or_default().push(tid);
            }
        }
        let valid_tris = tris.len();
        if valid_tris == 0 {
            continue;
        }

        let ordered_tris: Vec<usize> = morton_order.values().copied().collect();
        let mut visited = vec![false; valid_tris];
        let mut seed_cursor = 0usize;

        while seed_cursor < ordered_tris.len() {
            while seed_cursor < ordered_tris.len() && visited[ordered_tris[seed_cursor]] {
                seed_cursor += 1;
            }
            if seed_cursor >= ordered_tris.len() {
                break;
            }

            let mut local_verts: Vec<u16> = Vec::with_capacity(CE2_MAX_MESHLET_VERTICES);
            let mut local_vmap: BTreeMap<u16, u8> = BTreeMap::new();
            let mut local_prims: Vec<[u8; 3]> = Vec::with_capacity(CE2_MAX_MESHLET_TRIANGLES);
            let mut local_tri_ids: Vec<usize> = Vec::with_capacity(CE2_MAX_MESHLET_TRIANGLES);
            let mut frontier: BTreeSet<usize> = BTreeSet::new();

            let seed = ordered_tris[seed_cursor];
            frontier.insert(seed);

            while local_prims.len() < CE2_MAX_MESHLET_TRIANGLES {
                // Pick best frontier triangle maximizing shared vertices, tie-broken by tri index.
                let mut best_tri: Option<(usize, usize)> = None;
                for &cand in &frontier {
                    if visited[cand] {
                        continue;
                    }
                    let t = tris[cand];
                    let mut new_verts = 0usize;
                    let mut shared = 0usize;
                    for (idx_i, &v) in t.iter().enumerate() {
                        if local_vmap.contains_key(&v) {
                            shared += 1;
                        } else if !t[..idx_i].contains(&v) {
                            new_verts += 1;
                        }
                    }
                    if local_verts.len() + new_verts > CE2_MAX_MESHLET_VERTICES {
                        continue;
                    }
                    match best_tri {
                        None => best_tri = Some((shared, cand)),
                        Some((best_shared, best_id)) => {
                            if shared > best_shared || (shared == best_shared && cand < best_id) {
                                best_tri = Some((shared, cand));
                            }
                        }
                    }
                }

                let chosen = match best_tri {
                    Some((_, tid)) => {
                        frontier.remove(&tid);
                        tid
                    }
                    None => {
                        // Frontier exhausted or none fit; scan next unvisited Morton triangle.
                        let mut next_morton = None;
                        for &cand in &ordered_tris[seed_cursor..] {
                            if visited[cand] {
                                continue;
                            }
                            let t = tris[cand];
                            let mut new_verts = 0usize;
                            for (idx_i, &v) in t.iter().enumerate() {
                                if !local_vmap.contains_key(&v) && !t[..idx_i].contains(&v) {
                                    new_verts += 1;
                                }
                            }
                            if local_verts.len() + new_verts <= CE2_MAX_MESHLET_VERTICES {
                                next_morton = Some(cand);
                                break;
                            }
                        }
                        match next_morton {
                            Some(tid) => tid,
                            None => break,
                        }
                    }
                };

                visited[chosen] = true;
                let t = tris[chosen];
                let mut local_tri = [0u8; 3];
                for k in 0..3 {
                    let v = t[k];
                    let lv = match local_vmap.get(&v) {
                        Some(&id) => id,
                        None => {
                            let id = local_verts.len() as u8;
                            local_verts.push(v);
                            local_vmap.insert(v, id);
                            if let Some(adj) = vert_to_tris.get(&v) {
                                for &nbr in adj {
                                    if !visited[nbr] {
                                        frontier.insert(nbr);
                                    }
                                }
                            }
                            id
                        }
                    };
                    local_tri[k] = lv;
                }
                local_prims.push(local_tri);
                local_tri_ids.push(chosen);
            }

            // Compute exact bounding sphere & normal cone for this meshlet.
            let m_pts: Vec<[f32; 3]> = local_verts.iter().map(|&vi| positions[vi as usize]).collect();
            let (_, _, sphere_center, sphere_radius) = compute_aabb_and_sphere(&m_pts);

            let mut sum_n = [0.0f64; 3];
            let mut face_normals: Vec<[f32; 3]> = Vec::with_capacity(local_tri_ids.len());
            for &tid in &local_tri_ids {
                let t = tris[tid];
                let fnrm = tri_face_normal(
                    positions[t[0] as usize],
                    positions[t[1] as usize],
                    positions[t[2] as usize],
                );
                sum_n[0] += f64::from(fnrm[0]);
                sum_n[1] += f64::from(fnrm[1]);
                sum_n[2] += f64::from(fnrm[2]);
                face_normals.push(fnrm);
            }
            let sum_len = (sum_n[0] * sum_n[0] + sum_n[1] * sum_n[1] + sum_n[2] * sum_n[2]).sqrt();
            let cone_axis = if sum_len > 1e-12 {
                [
                    canon_f32((sum_n[0] / sum_len) as f32),
                    canon_f32((sum_n[1] / sum_len) as f32),
                    canon_f32((sum_n[2] / sum_len) as f32),
                ]
            } else {
                [0.0, 0.0, 1.0]
            };
            let mut min_dot = 1.0f32;
            for n in &face_normals {
                let d = (n[0] * cone_axis[0] + n[1] * cone_axis[1] + n[2] * cone_axis[2]).clamp(-1.0, 1.0);
                if d < min_dot {
                    min_dot = d;
                }
            }

            let vertex_offset = vertex_indices.len() as u32;
            let primitive_offset = primitive_indices.len() as u32;
            vertex_indices.extend_from_slice(&local_verts);
            primitive_indices.extend_from_slice(&local_prims);

            meshlets.push(Ce2Meshlet {
                submesh_index,
                vertex_offset,
                vertex_count: local_verts.len() as u32,
                primitive_offset,
                primitive_count: local_prims.len() as u32,
                sphere_center,
                sphere_radius,
                cone_axis,
                cone_cutoff: canon_f32(min_dot),
            });
        }
    }

    BuiltMeshlets { meshlets, vertex_indices, primitive_indices }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f16_to_f32_ref(h: u16) -> f32 {
        let sign = u32::from(h & 0x8000) << 16;
        let exp = u32::from((h >> 10) & 0x1f);
        let frac = u32::from(h & 0x03ff);
        if exp == 0 {
            if frac == 0 {
                return f32::from_bits(sign);
            }
            let mut f = frac;
            let mut e = -14i32;
            while (f & 0x0400) == 0 {
                f <<= 1;
                e -= 1;
            }
            f &= 0x03ff;
            return f32::from_bits(sign | (((e + 127) as u32) << 23) | (f << 13));
        }
        if exp == 31 {
            return if frac == 0 {
                f32::from_bits(sign | 0x7f80_0000)
            } else {
                f32::from_bits(sign | 0x7fc0_0000 | (frac << 13))
            };
        }
        f32::from_bits(sign | ((exp + 112) << 23) | (frac << 13))
    }

    #[test]
    fn f32_to_f16_ieee754_exact_and_uv_precision() {
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x0000);
        assert_eq!(f32_to_f16(1.0), 0x3c00);
        assert_eq!(f32_to_f16(-2.0), 0xc000);
        assert_eq!(f32_to_f16(0.5), 0x3800);
        assert_eq!(f32_to_f16(65504.0), 0x7bff);
        assert_eq!(f32_to_f16(100_000.0), 0x7c00); // +inf
        assert_eq!(f32_to_f16(f32::NEG_INFINITY), 0xfc00);
        assert!((f16_to_f32_ref(f32_to_f16(6.103_515_6e-5)) - 6.103_515_6e-5).abs() < 1e-7);

        let mut max_err = 0.0f32;
        for i in 0..=1000 {
            let u = i as f32 / 1000.0;
            let back = f16_to_f32_ref(f32_to_f16(u));
            max_err = max_err.max((u - back).abs());
        }
        assert!(max_err <= 2.5e-4, "max f16 UV 1D error {max_err}");
    }

    #[test]
    fn pack_10_10_10_2_keeps_normals_under_half_degree() {
        let samples = [
            [1.0f32, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [0.577_350_26, 0.577_350_26, 0.577_350_26],
            [-0.23, 0.81, -0.54],
        ];
        for &v in &samples {
            let packed = pack_10_10_10_2(v, -1.0);
            let dx = ((packed & 0x3ff) as i32 - 511) as f32 / 511.0;
            let dy = (((packed >> 10) & 0x3ff) as i32 - 511) as f32 / 511.0;
            let dz = (((packed >> 20) & 0x3ff) as i32 - 511) as f32 / 511.0;
            let w = if (packed >> 30) == 0 { -1.0 } else { 1.0 };
            assert_eq!(w, -1.0);
            let la = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let lb = (dx * dx + dy * dy + dz * dz).sqrt();
            let dot = ((v[0] * dx + v[1] * dy + v[2] * dz) / (la * lb)).clamp(-1.0, 1.0);
            let deg = dmath::acos(dot).to_degrees();
            assert!(deg < 0.15, "normal error {deg} deg for {v:?}");
        }
    }

    #[test]
    fn skin_weights_u16_always_sum_to_65535() {
        let q4 = quantize_weights_u16([0.3333, 0.3333, 0.3333, 0.0001]);
        assert_eq!(q4.iter().map(|&x| u32::from(x)).sum::<u32>(), 65_535);
        let q8 = quantize_weights_u16([0.1, 0.2, 0.05, 0.15, 0.25, 0.05, 0.1, 0.1]);
        assert_eq!(q8.iter().map(|&x| u32::from(x)).sum::<u32>(), 65_535);
    }
}
