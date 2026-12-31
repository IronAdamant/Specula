//! Render-ready triangle meshes: the output of a recipe build.

#[allow(clippy::disallowed_types, reason = "see each use: lookup-only or order-independent maps")]
use std::collections::HashMap;
use std::fmt;

use specula_core::hash::StableHasher;

use crate::math3::{self, Affine, V3};

/// A contiguous range of [`MeshData::indices`] drawn with one material preset (and optional
/// anatomical zone bit `0..32` for runtime under-garment skin masking).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Material preset name from the game's style (e.g. `carved_stone`, `rune_glow`).
    pub material: String,
    /// First index (a multiple of 3) into [`MeshData::indices`].
    pub first_index: u32,
    pub index_count: u32,
    /// Optional [`crate::shape::AnatomicalZone`] bit (`0..32`) for post-LOD zone-partitioned body
    /// parts (`None` on props, garments, hair, and unzoned geometry).
    pub zone_bit: Option<u8>,
}

/// An indexed triangle mesh, ready to upload.
///
/// - `positions` in metres (right-handed, +Y up). Recipe assets rest on y = 0, centred in XZ.
/// - `normals` unit length; hard edges are split vertices.
/// - `colors` are **sRGB, 8 bits per channel, alpha linear** (`[r, g, b, a]`), matching the
///   engine's rule that colours given to APIs are sRGB. 4 bytes per vertex keeps memory low (F3);
///   the GPU decodes sRGB → linear for free with an `R8G8B8A8_SRGB` attribute (or in the shader).
/// - Triangles are counter-clockwise seen from outside.
/// - `parts` cover `indices` exactly, in order, one per material.
/// - `joints`/`weights`: skinning data for rigged models (see [`crate::rig`]), one entry per
///   vertex, or both empty. Up to 4 bone indices into the model's rig, and unorm8 weights that
///   sum to exactly 255 (a GPU reads them as `R8G8B8A8_UINT` + `R8G8B8A8_UNORM`).
/// - `uvs`: texture coordinates (`[u, v]`, origin at the image's top-left, as glTF), one per
///   vertex, or empty. Recipe meshes have none; imported meshes (`specula-gltf`) keep theirs for
///   textured materials.
/// - `tangents`: glTF `TANGENT`s (xyz unit, w = ±1: bitangent = cross(normal, xyz) × w), one per
///   vertex, or empty. A zero vector marks a vertex without one (a merged mesh that had none);
///   renderers generate tangents for such meshes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub colors: Vec<[u8; 4]>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    pub joints: Vec<[u8; 4]>,
    pub weights: Vec<[u8; 4]>,
    pub uvs: Vec<[f32; 2]>,
    pub tangents: Vec<[f32; 4]>,
    /// Optional per-triangle semantic anatomical loop provenance tags (1:1 with
    /// `indices.len() / 3`, or empty when untagged).
    pub tri_loops: Vec<Option<String>>,
    /// Optional per-recipe-part sorted half-open triangle index ranges
    /// `(part_name, [(start_tri, end_tri), ...])`, preserved across [`MeshData::merge`],
    /// [`MeshData::group_by_material`], and [`MeshData::partition_by_zones`].
    pub part_tris: Vec<(String, Vec<(u32, u32)>)>,
}

/// Axis-aligned bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: V3,
    pub max: V3,
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds { min: [f32::MAX; 3], max: [f32::MIN; 3] };

    pub fn of(points: &[V3]) -> Bounds {
        let mut b = Bounds::EMPTY;
        for &p in points {
            // Canonical zeros: min/max of ±0.0 is unspecified across platforms.
            let p = crate::shape::canon(p);
            b.min = math3::vmin(b.min, p);
            b.max = math3::vmax(b.max, p);
        }
        b
    }

    pub fn is_empty(&self) -> bool {
        self.min[0] > self.max[0]
    }

    pub fn size(&self) -> V3 {
        math3::sub(self.max, self.min)
    }

    pub fn center(&self) -> V3 {
        math3::scale(math3::add(self.min, self.max), 0.5)
    }

    pub fn union(&self, o: &Bounds) -> Bounds {
        Bounds { min: math3::vmin(self.min, o.min), max: math3::vmax(self.max, o.max) }
    }
}

/// What a mesh check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeshErrorCode {
    /// Buffer lengths disagree (normals/colours/UVs vs positions, indices not a multiple of 3).
    LengthMismatch,
    /// A position or normal is NaN or infinite.
    NonFinite,
    /// An index points past the vertex buffer.
    IndexOutOfRange,
    /// A triangle repeats a vertex or has (near) zero area.
    DegenerateTriangle,
    /// A normal isn't unit length.
    BadNormal,
    /// Parts don't cover the index buffer exactly, in order.
    BadParts,
    /// Skinning data has the wrong length, or weights that don't sum to 255.
    BadSkin,
}

/// A failed mesh check: which rule, which element, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshError {
    pub code: MeshErrorCode,
    /// Vertex or triangle index involved, if any.
    pub element: Option<usize>,
    pub message: String,
}

impl fmt::Display for MeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for MeshError {}

/// A tangent moved by `t` (its direction follows the surface; `mirror` flips the bitangent's
/// sign). The zero marker (no tangent) stays zero.
pub fn transform_tangent(t: &Affine, tg: [f32; 4], mirror: bool) -> [f32; 4] {
    let v = [tg[0], tg[1], tg[2]];
    if v == [0.0; 3] {
        return [0.0; 4];
    }
    let d = t.apply_vector(v);
    let l = math3::length(d);
    let d = if l.is_finite() && l > 1e-12 { math3::scale(d, 1.0 / l) } else { math3::perpendicular([0.0, 1.0, 0.0]) };
    [d[0], d[1], d[2], if mirror { -tg[3] } else { tg[3] }]
}

fn err(code: MeshErrorCode, element: Option<usize>, message: String) -> MeshError {
    MeshError { code, element, message }
}

fn append_part_range(part_tris: &mut Vec<(String, Vec<(u32, u32)>)>, name: &str, s: u32, e: u32) {
    if name.is_empty() || s >= e {
        return;
    }
    let ranges = if let Some((_, rs)) = part_tris.iter_mut().find(|(n, _)| n == name) {
        rs
    } else {
        part_tris.push((name.to_owned(), Vec::new()));
        &mut part_tris.last_mut().unwrap().1
    };
    if let Some(last) = ranges.last_mut() {
        if last.1 == s {
            last.1 = e;
            return;
        }
        if last.1 < s {
            ranges.push((s, e));
            return;
        }
    }
    ranges.push((s, e));
    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for &(rs, re) in ranges.iter() {
        if let Some(last) = merged.last_mut() {
            if rs <= last.1 {
                last.1 = last.1.max(re);
                continue;
            }
        }
        merged.push((rs, re));
    }
    *ranges = merged;
}

fn rebuild_part_tris_from_slots(
    names: Vec<String>,
    new_slots: &[Option<usize>],
) -> Vec<(String, Vec<(u32, u32)>)> {
    let mut per_slot: Vec<Vec<(u32, u32)>> = vec![Vec::new(); names.len()];
    for (ti, &slot) in new_slots.iter().enumerate() {
        let Some(si) = slot.filter(|&s| s < per_slot.len()) else { continue };
        let t = ti as u32;
        if let Some(last) = per_slot[si].last_mut().filter(|last| last.1 == t) {
            last.1 = t + 1;
        } else {
            per_slot[si].push((t, t + 1));
        }
    }
    names
        .into_iter()
        .zip(per_slot)
        .filter(|(_, rs)| !rs.is_empty())
        .collect()
}

/// Smallest triangle area (m²) accepted as non-degenerate.
pub const MIN_TRIANGLE_AREA: f32 = 1e-10;

impl MeshData {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn bounds(&self) -> Bounds {
        Bounds::of(&self.positions)
    }

    /// Triangle `t`'s three positions.
    pub fn triangle(&self, t: usize) -> [V3; 3] {
        let i = &self.indices[3 * t..3 * t + 3];
        [self.positions[i[0] as usize], self.positions[i[1] as usize], self.positions[i[2] as usize]]
    }

    /// Checks every structural rule; the first violation is returned with its element index.
    pub fn validate(&self) -> Result<(), MeshError> {
        let n = self.positions.len();
        if self.normals.len() != n || self.colors.len() != n || !self.indices.len().is_multiple_of(3) {
            return Err(err(
                MeshErrorCode::LengthMismatch,
                None,
                format!(
                    "{n} positions, {} normals, {} colours, {} indices",
                    self.normals.len(),
                    self.colors.len(),
                    self.indices.len()
                ),
            ));
        }
        if self.joints.len() != self.weights.len() || !(self.joints.is_empty() || self.joints.len() == n) {
            return Err(err(MeshErrorCode::BadSkin, None, format!("{n} positions, {} joints, {} weights", self.joints.len(), self.weights.len())));
        }
        if !(self.uvs.is_empty() || self.uvs.len() == n) {
            return Err(err(MeshErrorCode::LengthMismatch, None, format!("{n} positions, {} UVs", self.uvs.len())));
        }
        if let Some(i) = self.uvs.iter().position(|uv| !uv[0].is_finite() || !uv[1].is_finite()) {
            return Err(err(MeshErrorCode::NonFinite, Some(i), format!("vertex {i}: UV {:?}", self.uvs[i])));
        }
        if !(self.tangents.is_empty() || self.tangents.len() == n) {
            return Err(err(MeshErrorCode::LengthMismatch, None, format!("{n} positions, {} tangents", self.tangents.len())));
        }
        if !(self.tri_loops.is_empty() || self.tri_loops.len() == self.triangle_count()) {
            return Err(err(
                MeshErrorCode::LengthMismatch,
                None,
                format!("{} triangles, {} tri_loops", self.triangle_count(), self.tri_loops.len()),
            ));
        }
        let tri_cnt = self.triangle_count();
        for (k, (pname, ranges)) in self.part_tris.iter().enumerate() {
            if pname.is_empty() {
                return Err(err(MeshErrorCode::BadParts, Some(k), "empty recipe part provenance name".into()));
            }
            let mut prev_end = 0u32;
            for &(s, e) in ranges {
                if s >= e || (e as usize) > tri_cnt || s < prev_end {
                    return Err(err(
                        MeshErrorCode::BadParts,
                        Some(k),
                        format!("part_tris '{pname}' invalid triangle range {s}..{e} ({tri_cnt} triangles)"),
                    ));
                }
                prev_end = e;
            }
        }
        if let Some(i) = self.tangents.iter().position(|t| t.iter().any(|v| !v.is_finite())) {
            return Err(err(MeshErrorCode::NonFinite, Some(i), format!("vertex {i}: tangent {:?}", self.tangents[i])));
        }
        if let Some(i) = self.weights.iter().position(|w| w.iter().map(|x| *x as u32).sum::<u32>() != 255) {
            return Err(err(MeshErrorCode::BadSkin, Some(i), format!("vertex {i}: weights {:?} don't sum to 255", self.weights[i])));
        }
        for (i, (p, nn)) in self.positions.iter().zip(&self.normals).enumerate() {
            if p.iter().chain(nn.iter()).any(|v| !v.is_finite()) {
                return Err(err(MeshErrorCode::NonFinite, Some(i), format!("vertex {i}: {p:?} normal {nn:?}")));
            }
            let l = math3::length(*nn);
            if (l - 1.0).abs() > 1e-3 {
                return Err(err(MeshErrorCode::BadNormal, Some(i), format!("vertex {i}: normal length {l}")));
            }
        }
        for t in 0..self.triangle_count() {
            let i = &self.indices[3 * t..3 * t + 3];
            if let Some(&bad) = i.iter().find(|&&v| v as usize >= n) {
                return Err(err(MeshErrorCode::IndexOutOfRange, Some(t), format!("triangle {t}: index {bad} ≥ {n} vertices")));
            }
            if i[0] == i[1] || i[1] == i[2] || i[0] == i[2] {
                return Err(err(MeshErrorCode::DegenerateTriangle, Some(t), format!("triangle {t} repeats a vertex: {i:?}")));
            }
            let [a, b, c] = self.triangle(t);
            let area = 0.5 * math3::length(math3::tri_normal(a, b, c));
            if area.is_nan() || area < MIN_TRIANGLE_AREA {
                return Err(err(MeshErrorCode::DegenerateTriangle, Some(t), format!("triangle {t} has area {area:e} m²")));
            }
        }
        let mut next = 0u32;
        for (k, p) in self.parts.iter().enumerate() {
            if p.first_index != next || p.index_count % 3 != 0 || p.index_count == 0 {
                return Err(err(MeshErrorCode::BadParts, Some(k), format!("part {k} ({}) range {}+{}", p.material, p.first_index, p.index_count)));
            }
            next += p.index_count;
        }
        if next as usize != self.indices.len() {
            return Err(err(MeshErrorCode::BadParts, None, format!("parts cover {next} of {} indices", self.indices.len())));
        }
        Ok(())
    }

    /// Applies `t` to positions and normals; mirrors flip the winding so faces stay outward.
    pub fn transform(&mut self, t: &Affine) {
        for p in &mut self.positions {
            *p = t.apply_point(*p);
        }
        for n in &mut self.normals {
            *n = t.apply_normal(*n);
        }
        let mirror = t.determinant() < 0.0;
        for tg in &mut self.tangents {
            *tg = transform_tangent(t, *tg, mirror);
        }
        if mirror {
            for tri in self.indices.as_chunks_mut::<3>().0 {
                tri.swap(1, 2);
            }
        }
    }

    /// Tags all triangles `0..triangle_count()` of this mesh with a single recipe `part.name`.
    pub fn set_single_part_name(&mut self, name: impl Into<String>) {
        let name = name.into();
        let tc = self.triangle_count() as u32;
        if tc == 0 || name.is_empty() {
            self.part_tris.clear();
        } else {
            self.part_tris = vec![(name, vec![(0, tc)])];
        }
    }

    fn build_tri_part_slots(&self) -> Vec<Option<usize>> {
        let tri_cnt = self.triangle_count();
        let mut out = vec![None; tri_cnt];
        for (si, (_, ranges)) in self.part_tris.iter().enumerate() {
            for &(s, e) in ranges {
                let lo = (s as usize).min(tri_cnt);
                let hi = (e as usize).min(tri_cnt);
                for slot in &mut out[lo..hi] {
                    if slot.is_none() {
                        *slot = Some(si);
                    }
                }
            }
        }
        out
    }

    /// True if the mesh carries skinning data.
    pub fn is_skinned(&self) -> bool {
        !self.joints.is_empty()
    }

    /// Appends `other` (its parts follow ours). Call [`MeshData::group_by_material`] to merge
    /// parts that share a material. If only one side is skinned, the other side's vertices are
    /// bound to bone 0 so the buffers stay aligned; likewise a side without UVs gets `[0, 0]`.
    pub fn merge(&mut self, other: &MeshData) {
        let base = self.positions.len() as u32;
        if !self.tangents.is_empty() || !other.tangents.is_empty() {
            self.tangents.resize(self.positions.len(), [0.0; 4]);
            if other.tangents.is_empty() {
                self.tangents.extend(std::iter::repeat_n([0.0f32; 4], other.positions.len()));
            } else {
                self.tangents.extend_from_slice(&other.tangents);
            }
        }
        if !self.uvs.is_empty() || !other.uvs.is_empty() {
            self.uvs.resize(self.positions.len(), [0.0; 2]);
            if other.uvs.is_empty() {
                self.uvs.extend(std::iter::repeat_n([0.0f32; 2], other.positions.len()));
            } else {
                self.uvs.extend_from_slice(&other.uvs);
            }
        }
        if self.is_skinned() || other.is_skinned() {
            let rigid = ([0u8; 4], [255u8, 0, 0, 0]);
            if !self.is_skinned() {
                self.joints = vec![rigid.0; self.positions.len()];
                self.weights = vec![rigid.1; self.positions.len()];
            }
            if other.is_skinned() {
                self.joints.extend_from_slice(&other.joints);
                self.weights.extend_from_slice(&other.weights);
            } else {
                self.joints.extend(std::iter::repeat_n(rigid.0, other.positions.len()));
                self.weights.extend(std::iter::repeat_n(rigid.1, other.positions.len()));
            }
        }
        let self_tris = self.triangle_count();
        let other_tris = other.triangle_count();
        if !self.tri_loops.is_empty() || !other.tri_loops.is_empty() {
            self.tri_loops.resize(self_tris, None);
            if other.tri_loops.len() == other_tris {
                self.tri_loops.extend(other.tri_loops.iter().cloned());
            } else {
                self.tri_loops.resize(self_tris + other_tris, None);
            }
        }
        if !other.part_tris.is_empty() {
            let tri_off = self_tris as u32;
            let tri_lim = other_tris as u32;
            for (pname, ranges) in &other.part_tris {
                for &(s, e) in ranges {
                    let cs = s.min(tri_lim);
                    let ce = e.min(tri_lim);
                    if cs < ce {
                        append_part_range(&mut self.part_tris, pname, cs + tri_off, ce + tri_off);
                    }
                }
            }
        }
        let ibase = self.indices.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.colors.extend_from_slice(&other.colors);
        self.indices.extend(other.indices.iter().map(|i| i + base));
        self.parts.extend(other.parts.iter().map(|p| Part { first_index: p.first_index + ibase, ..p.clone() }));
    }

    /// Reorders triangles so each `(material, zone_bit)` pair is one contiguous part (fewer draws
    /// while preserving anatomical zone-partitioned body parts for runtime skin masking), in order
    /// of first appearance. Stable within a part.
    pub fn group_by_material(&mut self) {
        let mut order: Vec<(String, Option<u8>)> = Vec::new();
        for p in &self.parts {
            let key = (p.material.clone(), p.zone_bit);
            if !order.contains(&key) {
                order.push(key);
            }
        }
        let has_loops = self.tri_loops.len() == self.triangle_count();
        let has_part_tris = !self.part_tris.is_empty();
        let old_part_slots = if has_part_tris { self.build_tri_part_slots() } else { Vec::new() };
        let mut indices = Vec::with_capacity(self.indices.len());
        let mut tri_loops = if has_loops { Vec::with_capacity(self.tri_loops.len()) } else { Vec::new() };
        let mut new_part_slots = if has_part_tris { Vec::with_capacity(old_part_slots.len()) } else { Vec::new() };
        let mut parts = Vec::with_capacity(order.len());
        for (m, zb) in &order {
            let first = indices.len() as u32;
            for p in self.parts.iter().filter(|p| &p.material == m && p.zone_bit == *zb) {
                let r = p.first_index as usize..(p.first_index + p.index_count) as usize;
                indices.extend_from_slice(&self.indices[r]);
                let tr = (p.first_index as usize / 3)..((p.first_index + p.index_count) as usize / 3);
                if has_loops {
                    tri_loops.extend(self.tri_loops[tr.clone()].iter().cloned());
                }
                if has_part_tris {
                    new_part_slots.extend_from_slice(&old_part_slots[tr]);
                }
            }
            let count = indices.len() as u32 - first;
            if count > 0 {
                parts.push(Part { material: m.clone(), first_index: first, index_count: count, zone_bit: *zb });
            }
        }
        self.indices = indices;
        self.parts = parts;
        if has_loops {
            self.tri_loops = tri_loops;
        }
        if has_part_tris {
            let names = self.part_tris.drain(..).map(|(n, _)| n).collect();
            self.part_tris = rebuild_part_tris_from_slots(names, &new_part_slots);
        }
    }

    /// Partitions a single-part [`MeshData`] into contiguous per-zone [`Part`]s using per-triangle
    /// [`crate::shape::AnatomicalZone`] ids (`tri_zones.len() == self.triangle_count()`), without
    /// modifying vertices, normals, UVs, tangents, or skinning weights (`open_edge_count()` and
    /// smooth boundary normals stay 100% intact).
    pub fn partition_by_zones(&mut self, tri_zones: &[u16]) {
        if self.parts.len() != 1 || tri_zones.len() != self.triangle_count() {
            return;
        }
        if !tri_zones.iter().any(|&z| z != crate::shape::ZONE_NONE && z < 32) {
            return;
        }
        let material = self.parts[0].material.clone();
        let has_loops = self.tri_loops.len() == self.triangle_count();
        let has_part_tris = !self.part_tris.is_empty();
        let old_part_slots = if has_part_tris { self.build_tri_part_slots() } else { Vec::new() };
        type ZoneBucket = (Vec<u32>, Vec<Option<String>>, Vec<Option<usize>>);
        let mut by_zone: std::collections::BTreeMap<Option<u8>, ZoneBucket> =
            std::collections::BTreeMap::new();
        for (ti, &z) in tri_zones.iter().enumerate() {
            let zb = if z != crate::shape::ZONE_NONE && z < 32 { Some(z as u8) } else { None };
            let entry = by_zone.entry(zb).or_default();
            let base = ti * 3;
            entry.0.push(self.indices[base]);
            entry.0.push(self.indices[base + 1]);
            entry.0.push(self.indices[base + 2]);
            if has_loops {
                entry.1.push(self.tri_loops[ti].clone());
            }
            if has_part_tris {
                entry.2.push(old_part_slots[ti]);
            }
        }
        let mut new_indices = Vec::with_capacity(self.indices.len());
        let mut new_tri_loops = if has_loops { Vec::with_capacity(self.tri_loops.len()) } else { Vec::new() };
        let mut new_part_slots = if has_part_tris { Vec::with_capacity(old_part_slots.len()) } else { Vec::new() };
        let mut new_parts = Vec::with_capacity(by_zone.len());
        for (zb, (tris, loops, pslots)) in by_zone {
            if tris.is_empty() {
                continue;
            }
            let first = new_indices.len() as u32;
            let count = tris.len() as u32;
            new_indices.extend_from_slice(&tris);
            if has_loops {
                new_tri_loops.extend(loops);
            }
            if has_part_tris {
                new_part_slots.extend(pslots);
            }
            new_parts.push(Part { material: material.clone(), first_index: first, index_count: count, zone_bit: zb });
        }
        self.indices = new_indices;
        self.parts = new_parts;
        if has_loops {
            self.tri_loops = new_tri_loops;
        }
        if has_part_tris {
            let names = self.part_tris.drain(..).map(|(n, _)| n).collect();
            self.part_tris = rebuild_part_tris_from_slots(names, &new_part_slots);
        }
    }

    /// Volume enclosed (positive when faces point outward; only meaningful for closed meshes).
    pub fn signed_volume(&self) -> f32 {
        let mut v = 0.0f64;
        for t in 0..self.triangle_count() {
            let [a, b, c] = self.triangle(t);
            v += math3::dot(a, math3::cross(b, c)) as f64;
        }
        (v / 6.0) as f32
    }

    /// Open edges after welding equal positions: 0 for a watertight (closed, 2-manifold-edged)
    /// mesh. Counts edges not matched by exactly one opposite edge.
    #[allow(clippy::disallowed_types, reason = "iterated only to count or take maxima, which no order changes")]
    pub fn open_edge_count(&self) -> usize {
        // Weld by exact position bits so split normals don't count as seams.
        let mut ids: HashMap<[u32; 3], u32> = HashMap::new();
        let weld: Vec<u32> = self
            .positions
            .iter()
            .map(|p| {
                let c = crate::shape::canon(*p);
                let key = [c[0].to_bits(), c[1].to_bits(), c[2].to_bits()];
                let next = ids.len() as u32;
                *ids.entry(key).or_insert(next)
            })
            .collect();
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for tri in self.indices.as_chunks::<3>().0 {
            for k in 0..3 {
                let (a, b) = (weld[tri[k] as usize], weld[tri[(k + 1) % 3] as usize]);
                *edges.entry((a, b)).or_insert(0) += 1;
            }
        }
        let mut open = 0;
        // Order doesn't matter: we only count.
        for (&(a, b), &n) in &edges {
            let back = edges.get(&(b, a)).copied().unwrap_or(0);
            if n != 1 || back != 1 {
                open += 1;
            }
        }
        open
    }

    pub fn is_watertight(&self) -> bool {
        self.open_edge_count() == 0
    }

    /// A stable 64-bit hash of every buffer (exact float bits): the same recipe and seed must
    /// give the same hash on every platform.
    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        h.write_u64(self.positions.len() as u64);
        for p in &self.positions {
            p.iter().for_each(|v| h.write_f32(*v));
        }
        for n in &self.normals {
            n.iter().for_each(|v| h.write_f32(*v));
        }
        for c in &self.colors {
            h.write_bytes(c);
        }
        h.write_u64(self.indices.len() as u64);
        for i in &self.indices {
            h.write_u32(*i);
        }
        for p in &self.parts {
            h.write_str(&p.material);
            h.write_u32(p.first_index);
            h.write_u32(p.index_count);
        }
        // Unskinned meshes hash exactly as they did before skinning existed.
        if self.is_skinned() {
            h.write_u64(self.joints.len() as u64);
            for (j, w) in self.joints.iter().zip(&self.weights) {
                h.write_bytes(j);
                h.write_bytes(w);
            }
        }
        // Likewise meshes without UVs (every recipe mesh).
        if !self.uvs.is_empty() {
            h.write_u64(self.uvs.len() as u64 | 1 << 63);
            for uv in &self.uvs {
                h.write_f32(uv[0]);
                h.write_f32(uv[1]);
            }
        }
        if !self.tangents.is_empty() {
            h.write_u64(self.tangents.len() as u64 | 1 << 62);
            for t in &self.tangents {
                t.iter().for_each(|v| h.write_f32(*v));
            }
        }
        if self.parts.iter().any(|p| p.zone_bit.is_some()) {
            h.write_u64(self.parts.len() as u64 | 1 << 61);
            for p in &self.parts {
                h.write_u8(p.zone_bit.unwrap_or(u8::MAX));
            }
        }
        h.finish()
    }

    /// True if every vertex has a tangent (none is the zero marker).
    pub fn has_tangents(&self) -> bool {
        self.tangents.len() == self.positions.len() && self.tangents.iter().all(|t| t[0] != 0.0 || t[1] != 0.0 || t[2] != 0.0)
    }

    /// Indices of one part.
    pub fn part_indices(&self, part: usize) -> &[u32] {
        let p = &self.parts[part];
        &self.indices[p.first_index as usize..(p.first_index + p.index_count) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetra() -> MeshData {
        let positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        // Outward CCW.
        let indices = vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3];
        MeshData {
            normals: vec![[0.0, 1.0, 0.0]; 4],
            colors: vec![[255; 4]; 4],
            positions,
            indices,
            parts: vec![Part { material: "a".into(), first_index: 0, index_count: 12, zone_bit: None }],
            ..MeshData::default()
        }
    }

    #[test]
    fn tetra_is_valid_closed_and_outward() {
        let t = tetra();
        t.validate().unwrap();
        assert!(t.is_watertight());
        assert!((t.signed_volume() - 1.0 / 6.0).abs() < 1e-6);
    }

    #[test]
    fn validation_finds_problems() {
        let mut t = tetra();
        t.indices[0] = 9;
        assert_eq!(t.validate().unwrap_err().code, MeshErrorCode::IndexOutOfRange);
        let mut t = tetra();
        t.positions[3] = [0.0, 0.0, 0.0];
        assert_eq!(t.validate().unwrap_err().code, MeshErrorCode::DegenerateTriangle);
        let mut t = tetra();
        t.positions[1][0] = f32::NAN;
        assert_eq!(t.validate().unwrap_err().code, MeshErrorCode::NonFinite);
        let mut t = tetra();
        t.parts[0].index_count = 9;
        assert_eq!(t.validate().unwrap_err().code, MeshErrorCode::BadParts);
        let mut t = tetra();
        t.indices.truncate(9);
        t.parts[0].index_count = 9;
        assert!(!t.is_watertight());
    }

    #[test]
    fn mirror_transform_keeps_outward_winding() {
        let mut t = tetra();
        t.transform(&Affine::scale([-1.0, 1.0, 1.0]));
        assert!(t.signed_volume() > 0.0);
    }

    #[test]
    fn merge_and_group() {
        let mut a = tetra();
        let mut b = tetra();
        b.parts[0].material = "b".into();
        let c = tetra();
        a.merge(&b);
        a.merge(&c);
        assert_eq!(a.parts.len(), 3);
        a.group_by_material();
        assert_eq!(a.parts.len(), 2);
        assert_eq!(a.parts[0].index_count, 24);
        a.validate().unwrap();
        assert_ne!(a.content_hash(), tetra().content_hash());
    }

    #[test]
    fn merge_keeps_skin_aligned() {
        let plain = tetra();
        let mut skinned = tetra();
        skinned.joints = vec![[3, 1, 0, 0]; 4];
        skinned.weights = vec![[200, 55, 0, 0]; 4];
        skinned.validate().unwrap();
        let mut a = plain.clone();
        a.merge(&skinned);
        a.merge(&plain);
        a.group_by_material();
        a.validate().unwrap();
        assert_eq!(a.joints.len(), 12);
        assert_eq!(a.joints[0], [0, 0, 0, 0]);
        assert_eq!(a.joints[4], [3, 1, 0, 0]);
        assert_eq!(a.weights[8], [255, 0, 0, 0]);
        assert_ne!(skinned.content_hash(), plain.content_hash());
        skinned.weights[2] = [200, 0, 0, 0];
        assert_eq!(skinned.validate().unwrap_err().code, MeshErrorCode::BadSkin);
        skinned.weights.pop();
        assert_eq!(skinned.validate().unwrap_err().code, MeshErrorCode::BadSkin);
    }

    #[test]
    fn uvs_are_optional_and_merge_aligned() {
        let plain = tetra();
        let mut uv = tetra();
        uv.uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        uv.validate().unwrap();
        assert_ne!(uv.content_hash(), plain.content_hash());
        let mut a = plain.clone();
        a.merge(&uv);
        a.merge(&plain);
        a.validate().unwrap();
        assert_eq!(a.uvs.len(), 12);
        assert_eq!((a.uvs[0], a.uvs[5], a.uvs[11]), ([0.0, 0.0], [1.0, 0.0], [0.0, 0.0]));
        uv.uvs.pop();
        assert_eq!(uv.validate().unwrap_err().code, MeshErrorCode::LengthMismatch);
        uv.uvs.push([f32::NAN, 0.0]);
        assert_eq!(uv.validate().unwrap_err().code, MeshErrorCode::NonFinite);
    }

    #[test]
    fn tri_loops_preserve_alignment_through_merge_group_and_zone_partition() {
        let mut a = tetra();
        a.tri_loops = vec![
            Some("face.nose".into()),
            Some("face.chin".into()),
            Some("face.nose".into()),
            Some("face.forehead".into()),
        ];
        a.validate().unwrap();
        let mut b = tetra();
        b.parts[0].material = "b".into();
        let mut merged = a.clone();
        merged.merge(&b);
        merged.validate().unwrap();
        assert_eq!(merged.tri_loops.len(), 8);
        assert_eq!(merged.tri_loops[0].as_deref(), Some("face.nose"));
        assert_eq!(merged.tri_loops[4], None);
        merged.group_by_material();
        merged.validate().unwrap();
        assert_eq!(merged.tri_loops.len(), 8);

        let mut zoned = a.clone();
        zoned.partition_by_zones(&[2, 0, 2, 0]);
        zoned.validate().unwrap();
        // Zone 0 tris (1, 3) come before zone 2 tris (0, 2) in BTreeMap order.
        assert_eq!(
            zoned.tri_loops,
            vec![
                Some("face.chin".into()),
                Some("face.forehead".into()),
                Some("face.nose".into()),
                Some("face.nose".into()),
            ]
        );
        zoned.tri_loops.pop();
        assert_eq!(zoned.validate().unwrap_err().code, MeshErrorCode::LengthMismatch);
    }

    #[test]
    fn part_tris_survive_shared_material_grouping_and_zone_partition() {
        let mut head_block = tetra();
        head_block.set_single_part_name("head_block");
        let mut handle = tetra();
        handle.parts[0].material = "wood".into();
        handle.set_single_part_name("handle");
        let mut blade = tetra();
        blade.set_single_part_name("blade");

        let mut merged = head_block;
        merged.merge(&handle);
        merged.merge(&blade);
        merged.group_by_material();
        merged.validate().unwrap();
        // Material "a" now holds head_block (tris 0..4) + blade (tris 4..8); "wood" holds handle (tris 8..12).
        assert_eq!(merged.parts.len(), 2);
        assert_eq!(
            merged.part_tris,
            vec![
                ("head_block".into(), vec![(0, 4)]),
                ("handle".into(), vec![(8, 12)]),
                ("blade".into(), vec![(4, 8)]),
            ]
        );
    }
}
