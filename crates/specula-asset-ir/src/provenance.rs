//! Geometry provenance table (`ProvenanceTableIR`) mapping triangle and vertex index ranges
//! to either native parametric driver handles (`DrivenBy`) or deterministically synthesized
//! import region handles (`import::submesh_*`, `import::mat_*`, `import::component_*`,
//! `import::bone_cluster_*`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use specula_core::dmath;
use specula_core::hash::StableHasher;
use specula_core::Json;

use crate::ir::{AssetIR, SkinWeightsIR};

/// Provenance handle identifying what drives or groups a geometry region.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HandleKind {
    /// Native procedural/parametric driver handle (e.g. `"recipe::parts[0].hull"`).
    DrivenBy(String),
    /// Auto-generated deterministic region handle for imported/external geometry.
    SyntheticRegion(String),
}

impl HandleKind {
    pub fn as_str(&self) -> &str {
        match self {
            HandleKind::DrivenBy(s) | HandleKind::SyntheticRegion(s) => s.as_str(),
        }
    }

    pub fn kind_tag(&self) -> &'static str {
        match self {
            HandleKind::DrivenBy(_) => "driven_by",
            HandleKind::SyntheticRegion(_) => "synthetic_region",
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        match self {
            HandleKind::DrivenBy(s) => {
                h.write_u8(0);
                h.write_str(s);
            }
            HandleKind::SyntheticRegion(s) => {
                h.write_u8(1);
                h.write_str(s);
            }
        }
    }
}

/// One provenance region mapping a [`HandleKind`] to sorted half-open triangle and vertex ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvenanceEntry {
    pub handle: HandleKind,
    /// Sorted, merged half-open triangle index ranges `[start_tri, end_tri)`.
    pub triangle_ranges: Vec<(u32, u32)>,
    /// Sorted, merged half-open vertex index ranges `[start_vtx, end_vtx)`.
    pub vertex_ranges: Vec<(u32, u32)>,
    pub triangle_count: usize,
    pub vertex_count: usize,
}

impl ProvenanceEntry {
    fn from_sets(handle: HandleKind, tris: &BTreeSet<u32>, verts: &BTreeSet<u32>) -> Self {
        let triangle_ranges = compress_ranges(tris);
        let vertex_ranges = compress_ranges(verts);
        ProvenanceEntry {
            handle,
            triangle_ranges,
            vertex_ranges,
            triangle_count: tris.len(),
            vertex_count: verts.len(),
        }
    }

    fn hash_into(&self, h: &mut StableHasher) {
        self.handle.hash_into(h);
        h.write_u64(self.triangle_ranges.len() as u64);
        for &(a, b) in &self.triangle_ranges {
            h.write_u32(a);
            h.write_u32(b);
        }
        h.write_u64(self.vertex_ranges.len() as u64);
        for &(a, b) in &self.vertex_ranges {
            h.write_u32(a);
            h.write_u32(b);
        }
    }

    pub fn to_json(&self) -> Json {
        let ranges = |rs: &[(u32, u32)]| {
            Json::arr(rs.iter().map(|&(a, b)| Json::arr([Json::from(a), Json::from(b)])))
        };
        Json::obj([
            ("kind", Json::from(self.handle.kind_tag())),
            ("handle", Json::from(self.handle.as_str())),
            ("triangle_count", Json::from(self.triangle_count)),
            ("vertex_count", Json::from(self.vertex_count)),
            ("triangle_ranges", ranges(&self.triangle_ranges)),
            ("vertex_ranges", ranges(&self.vertex_ranges)),
        ])
    }
}

/// Canonical handle prefix for anatomical loop provenance entries (`DrivenBy("loop::<name>")`).
pub const LOOP_HANDLE_PREFIX: &str = "loop::";
/// Canonical handle prefix for recipe part provenance entries (`DrivenBy("part::<name>")`).
pub const PART_HANDLE_PREFIX: &str = "part::";

/// Deterministic table of provenance regions attached to an [`AssetIR`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProvenanceTableIR {
    pub entries: Vec<ProvenanceEntry>,
}

impl ProvenanceTableIR {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn find_handle(&self, name: &str) -> Option<&ProvenanceEntry> {
        self.entries.iter().find(|e| e.handle.as_str() == name)
    }

    pub fn handle_names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.handle.as_str()).collect()
    }

    /// Deterministically builds a [`ProvenanceTableIR`] from per-triangle anatomical loop tags
    /// (`tri_loops[ti]`) and triangle `indices`. Each non-`None`, non-empty loop name is stored
    /// under `HandleKind::DrivenBy(format!("loop::{name}"))` with compressed sorted ranges.
    pub fn from_tri_loops(tri_loops: &[Option<String>], indices: &[u32]) -> ProvenanceTableIR {
        let tris = indices.as_chunks::<3>().0;
        let tri_count = tris.len().min(tri_loops.len());
        if tri_count == 0 {
            return ProvenanceTableIR::default();
        }
        let mut regions: BTreeMap<HandleKind, (BTreeSet<u32>, BTreeSet<u32>)> = BTreeMap::new();
        for ti in 0..tri_count {
            let Some(raw_name) = tri_loops[ti].as_deref() else {
                continue;
            };
            let clean = raw_name.strip_prefix(LOOP_HANDLE_PREFIX).unwrap_or(raw_name);
            if clean.is_empty() {
                continue;
            }
            let handle = HandleKind::DrivenBy(format!("{LOOP_HANDLE_PREFIX}{clean}"));
            let entry = regions.entry(handle).or_default();
            entry.0.insert(ti as u32);
            let [a, b, c] = tris[ti];
            entry.1.insert(a);
            entry.1.insert(b);
            entry.1.insert(c);
        }
        let entries = regions
            .into_iter()
            .map(|(handle, (tset, vset))| ProvenanceEntry::from_sets(handle, &tset, &vset))
            .collect();
        ProvenanceTableIR { entries }
    }

    /// Deterministically builds a [`ProvenanceTableIR`] from per-recipe-part triangle index
    /// ranges (`part_tris`) and triangle `indices`, emitting `HandleKind::DrivenBy("part::<name>")`.
    pub fn from_part_tris(part_tris: &[(String, Vec<(u32, u32)>)], indices: &[u32]) -> ProvenanceTableIR {
        let tris = indices.as_chunks::<3>().0;
        if tris.is_empty() || part_tris.is_empty() {
            return ProvenanceTableIR::default();
        }
        let mut regions: BTreeMap<HandleKind, (BTreeSet<u32>, BTreeSet<u32>)> = BTreeMap::new();
        for (raw_name, ranges) in part_tris {
            let clean = raw_name.strip_prefix(PART_HANDLE_PREFIX).unwrap_or(raw_name);
            if clean.is_empty() { continue; }
            let handle = HandleKind::DrivenBy(format!("{PART_HANDLE_PREFIX}{clean}"));
            for &(s, e) in ranges {
                let lo = (s as usize).min(tris.len());
                let hi = (e as usize).min(tris.len());
                for (off, &[a, b, c]) in tris[lo..hi].iter().enumerate() {
                    let entry = regions.entry(handle.clone()).or_default();
                    entry.0.insert((lo + off) as u32);
                    entry.1.extend([a, b, c]);
                }
            }
        }
        let entries = regions.into_iter().map(|(h, (ts, vs))| ProvenanceEntry::from_sets(h, &ts, &vs)).collect();
        ProvenanceTableIR { entries }
    }
    /// Deterministically merges `other` into `self` without duplicating existing handles.
    /// Entries sharing a [`HandleKind`] have their triangle and vertex ranges merged and
    /// re-compressed, and the resulting table is canonically ordered by [`HandleKind`].
    pub fn merge_entries(&mut self, other: ProvenanceTableIR) {
        if other.entries.is_empty() {
            return;
        }
        type RangePair = (Vec<(u32, u32)>, Vec<(u32, u32)>);
        let mut by_handle: BTreeMap<HandleKind, RangePair> = BTreeMap::new();
        for entry in self.entries.drain(..).chain(other.entries) {
            let slot = by_handle.entry(entry.handle).or_default();
            slot.0.extend_from_slice(&entry.triangle_ranges);
            slot.1.extend_from_slice(&entry.vertex_ranges);
        }
        self.entries = by_handle
            .into_iter()
            .map(|(handle, (mut tr, mut vr))| {
                let triangle_count = merge_ranges(&mut tr);
                let vertex_count = merge_ranges(&mut vr);
                ProvenanceEntry {
                    handle,
                    triangle_ranges: tr,
                    vertex_ranges: vr,
                    triangle_count,
                    vertex_count,
                }
            })
            .collect();
    }

    fn handles_with_prefix(&self, prefix: &str) -> Vec<&ProvenanceEntry> {
        self.entries.iter().filter(|e| e.handle.as_str().starts_with(prefix)).collect()
    }

    fn map_by_prefix(&self, count: usize, prefix: &str, tris_mode: bool) -> Vec<Option<&str>> {
        let mut out = vec![None; count];
        for entry in self.handles_with_prefix(prefix) {
            let Some(name) = entry.handle.as_str().strip_prefix(prefix) else { continue };
            let ranges = if tris_mode { &entry.triangle_ranges } else { &entry.vertex_ranges };
            for &(start, end) in ranges {
                for slot in &mut out[(start as usize).min(count)..(end as usize).min(count)] {
                    if slot.is_none() { *slot = Some(name); }
                }
            }
        }
        out
    }

    /// Returns all provenance entries whose handle starts with `"loop::"`.
    pub fn loop_handles(&self) -> Vec<&ProvenanceEntry> { self.handles_with_prefix(LOOP_HANDLE_PREFIX) }
    /// Returns all provenance entries whose handle starts with `"part::"`.
    pub fn part_handles(&self) -> Vec<&ProvenanceEntry> { self.handles_with_prefix(PART_HANDLE_PREFIX) }
    /// O(N) lookup mapping each triangle index `0..tri_count` to its `"loop::..."` name.
    pub fn tri_to_loop_map(&self, tri_count: usize) -> Vec<Option<&str>> { self.map_by_prefix(tri_count, LOOP_HANDLE_PREFIX, true) }
    /// O(N) lookup mapping each vertex index `0..vert_count` to its `"loop::..."` name.
    pub fn vert_to_loop_map(&self, vert_count: usize) -> Vec<Option<&str>> { self.map_by_prefix(vert_count, LOOP_HANDLE_PREFIX, false) }
    /// O(N) lookup mapping each triangle index `0..tri_count` to its `"part::..."` name.
    pub fn tri_to_part_map(&self, tri_count: usize) -> Vec<Option<&str>> { self.map_by_prefix(tri_count, PART_HANDLE_PREFIX, true) }
    /// O(N) lookup mapping each vertex index `0..vert_count` to its `"part::..."` name.
    pub fn vert_to_part_map(&self, vert_count: usize) -> Vec<Option<&str>> { self.map_by_prefix(vert_count, PART_HANDLE_PREFIX, false) }

    pub fn hash_into(&self, h: &mut StableHasher) {
        h.write_u64(self.entries.len() as u64);
        for e in &self.entries {
            e.hash_into(h);
        }
    }

    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::with_seed(0x5052_4F56_454E_414E);
        self.hash_into(&mut h);
        h.finish()
    }

    pub fn to_json(&self) -> Json {
        Json::obj([
            ("entry_count", Json::from(self.entries.len())),
            ("entries", Json::arr(self.entries.iter().map(ProvenanceEntry::to_json))),
        ])
    }

    /// Deterministically synthesizes region handles for any imported or external mesh:
    /// - `import::submesh_<idx>` for each submesh
    /// - `import::mat_<name>` for each referenced material slot
    /// - `import::component_<k>` for each welded connected triangle component
    /// - `import::bone_cluster_<bone>` for each dominant skinning bone cluster (when skinned)
    pub fn generate_synthetic(asset: &AssetIR) -> ProvenanceTableIR {
        let geom = &asset.geometry;
        let tris = geom.indices.as_chunks::<3>().0;
        let tri_count = tris.len();
        let vcount = geom.positions.len();
        if tri_count == 0 || vcount == 0 {
            return ProvenanceTableIR::default();
        }

        let mut regions: BTreeMap<HandleKind, (BTreeSet<u32>, BTreeSet<u32>)> = BTreeMap::new();
        let mut add_tri = |handle: HandleKind, ti: usize, tri: [u32; 3]| {
            let entry = regions.entry(handle).or_default();
            entry.0.insert(ti as u32);
            for v in tri {
                if (v as usize) < vcount {
                    entry.1.insert(v);
                }
            }
        };

        // 1. Submesh handles (`import::submesh_<idx>`) & Material handles (`import::mat_<name>`).
        if geom.submeshes.is_empty() {
            let mat_name = asset
                .materials
                .first()
                .map(|m| sanitize_id(&m.name))
                .unwrap_or_else(|| "default".to_owned());
            for (ti, &tri) in tris.iter().enumerate() {
                add_tri(HandleKind::SyntheticRegion("import::submesh_0".to_owned()), ti, tri);
                add_tri(HandleKind::SyntheticRegion(format!("import::mat_{mat_name}")), ti, tri);
            }
        } else {
            for (si, sub) in geom.submeshes.iter().enumerate() {
                let first_tri = (sub.first_index as usize) / 3;
                let end_tri = ((sub.first_index as usize).saturating_add(sub.index_count as usize) / 3)
                    .min(tri_count);
                let sub_handle = HandleKind::SyntheticRegion(format!("import::submesh_{si}"));
                let mat_name = asset
                    .materials
                    .get(sub.material_index)
                    .map(|m| sanitize_id(&m.name))
                    .unwrap_or_else(|| format!("slot_{}", sub.material_index));
                let mat_handle = HandleKind::SyntheticRegion(format!("import::mat_{mat_name}"));
                for (ti, &tri) in tris.iter().enumerate().take(end_tri).skip(first_tri) {
                    add_tri(sub_handle.clone(), ti, tri);
                    add_tri(mat_handle.clone(), ti, tri);
                }
            }
        }

        // 2. Connected components via quantized position welding + O(T) chain adjacency BFS.
        let mut pos_map: BTreeMap<[i64; 3], u32> = BTreeMap::new();
        let mut welded: Vec<u32> = Vec::with_capacity(vcount);
        for &p in &geom.positions {
            let key = if p.iter().all(|v| v.is_finite()) {
                [
                    dmath::round_f64(f64::from(p[0]) * 1e5) as i64,
                    dmath::round_f64(f64::from(p[1]) * 1e5) as i64,
                    dmath::round_f64(f64::from(p[2]) * 1e5) as i64,
                ]
            } else {
                [i64::MAX, i64::MAX, welded.len() as i64]
            };
            let next_id = pos_map.len() as u32;
            let id = *pos_map.entry(key).or_insert(next_id);
            welded.push(id);
        }

        let mut edge_tris: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
        for (ti, &[a, b, c]) in tris.iter().enumerate() {
            let (a, b, c) = (a as usize, b as usize, c as usize);
            if a >= vcount || b >= vcount || c >= vcount {
                continue;
            }
            let (wa, wb, wc) = (welded[a], welded[b], welded[c]);
            for (u, v) in [(wa, wb), (wb, wc), (wc, wa)] {
                let key = if u <= v { (u, v) } else { (v, u) };
                edge_tris.entry(key).or_default().push(ti);
            }
        }

        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); tri_count];
        for list in edge_tris.values() {
            for pair in list.windows(2) {
                if pair[0] != pair[1] {
                    adj[pair[0]].push(pair[1]);
                    adj[pair[1]].push(pair[0]);
                }
            }
        }

        let mut visited = vec![false; tri_count];
        let mut comp_id = 0usize;
        let mut queue = VecDeque::new();
        for start in 0..tri_count {
            if visited[start] {
                continue;
            }
            let handle = HandleKind::SyntheticRegion(format!("import::component_{comp_id}"));
            comp_id += 1;
            visited[start] = true;
            queue.push_back(start);
            while let Some(cur) = queue.pop_front() {
                add_tri(handle.clone(), cur, tris[cur]);
                for &nxt in &adj[cur] {
                    if !visited[nxt] {
                        visited[nxt] = true;
                        queue.push_back(nxt);
                    }
                }
            }
        }

        // 3. Bone-cluster handles (`import::bone_cluster_<bone>`) when skinned.
        if let Some(skin) = &geom.skin {
            for (ti, &tri) in tris.iter().enumerate() {
                if let Some(joint_idx) = dominant_triangle_joint(skin, tri) {
                    let bone_name = asset
                        .skeleton
                        .as_ref()
                        .and_then(|s| s.joints.get(joint_idx as usize))
                        .map(|j| sanitize_id(&j.name))
                        .unwrap_or_else(|| format!("joint_{joint_idx}"));
                    add_tri(
                        HandleKind::SyntheticRegion(format!("import::bone_cluster_{bone_name}")),
                        ti,
                        tri,
                    );
                }
            }
        }

        let entries = regions
            .into_iter()
            .map(|(handle, (tset, vset))| ProvenanceEntry::from_sets(handle, &tset, &vset))
            .collect();
        ProvenanceTableIR { entries }
    }
}

fn dominant_triangle_joint(skin: &SkinWeightsIR, tri: [u32; 3]) -> Option<u16> {
    let mut totals: BTreeMap<u16, f64> = BTreeMap::new();
    for v in tri {
        let vi = v as usize;
        match skin {
            SkinWeightsIR::Four { joints, weights } => {
                if let (Some(j), Some(w)) = (joints.get(vi), weights.get(vi)) {
                    for k in 0..4 {
                        if w[k].is_finite() && w[k] > 0.0 {
                            *totals.entry(j[k]).or_insert(0.0) += f64::from(w[k]);
                        }
                    }
                }
            }
            SkinWeightsIR::Eight { joints, weights } => {
                if let (Some(j), Some(w)) = (joints.get(vi), weights.get(vi)) {
                    for k in 0..8 {
                        if w[k].is_finite() && w[k] > 0.0 {
                            *totals.entry(j[k]).or_insert(0.0) += f64::from(w[k]);
                        }
                    }
                }
            }
        }
    }
    totals
        .into_iter()
        .max_by(|(ja, wa), (jb, wb)| wa.total_cmp(wb).then_with(|| jb.cmp(ja)))
        .map(|(j, _)| j)
}

fn compress_ranges(items: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut cur: Option<(u32, u32)> = None;
    for &x in items {
        match cur {
            Some((s, e)) if x == e => cur = Some((s, e + 1)),
            Some(pair) => {
                out.push(pair);
                cur = Some((x, x + 1));
            }
            None => cur = Some((x, x + 1)),
        }
    }
    if let Some(pair) = cur {
        out.push(pair);
    }
    out
}

fn merge_ranges(ranges: &mut Vec<(u32, u32)>) -> usize {
    ranges.retain(|&(a, b)| a < b);
    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    let mut count = 0usize;
    for &(s, e) in ranges.iter() {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                if e > last.1 {
                    count += (e - last.1) as usize;
                    last.1 = e;
                }
                continue;
            }
        }
        count += (e - s) as usize;
        merged.push((s, e));
    }
    *ranges = merged;
    count
}

fn sanitize_id(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if clean.is_empty() { "unnamed".to_owned() } else { clean }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_tri_loops_maps_and_deterministic_hash() {
        let indices: Vec<u32> = vec![0, 1, 2, 1, 3, 2, 4, 5, 6, 6, 7, 8, 2, 3, 9];
        let tri_loops = vec![
            Some("face.nose".into()),
            Some("loop::face.nose".into()),
            None,
            Some("face.chin".into()),
            Some("face.nose".into()),
        ];
        let table = ProvenanceTableIR::from_tri_loops(&tri_loops, &indices);
        assert_eq!(table.handle_names(), vec!["loop::face.chin", "loop::face.nose"]);
        assert_eq!(table.loop_handles().len(), 2);
        let chin = table.find_handle("loop::face.chin").unwrap();
        assert_eq!((&chin.handle, &chin.triangle_ranges, &chin.vertex_ranges, chin.triangle_count, chin.vertex_count),
            (&HandleKind::DrivenBy("loop::face.chin".into()), &vec![(3, 4)], &vec![(6, 9)], 1, 3));
        let nose = table.find_handle("loop::face.nose").unwrap();
        assert_eq!((&nose.triangle_ranges, &nose.vertex_ranges, nose.triangle_count, nose.vertex_count),
            (&vec![(0, 2), (4, 5)], &vec![(0, 4), (9, 10)], 3, 5));
        assert_eq!(table.tri_to_loop_map(5), vec![Some("face.nose"), Some("face.nose"), None, Some("face.chin"), Some("face.nose")]);
        let vmap = table.vert_to_loop_map(10);
        assert_eq!((vmap[0], vmap[4], vmap[6], vmap[9]), (Some("face.nose"), None, Some("face.chin"), Some("face.nose")));
        assert_eq!(table.tri_to_loop_map(2), vec![Some("face.nose"); 2]);
        assert_eq!(table.vert_to_loop_map(3), vec![Some("face.nose"); 3]);
        assert_eq!(table.content_hash(), ProvenanceTableIR::from_tri_loops(&tri_loops, &indices).content_hash());
    }

    #[test]
    fn merge_entries_deduplicates_handles_and_is_order_independent() {
        let mk = |h: HandleKind, tr: Vec<(u32, u32)>, vr: Vec<(u32, u32)>, tc: usize, vc: usize| ProvenanceEntry {
            handle: h, triangle_ranges: tr, vertex_ranges: vr, triangle_count: tc, vertex_count: vc,
        };
        let a = ProvenanceTableIR {
            entries: vec![
                mk(HandleKind::DrivenBy("loop::face.nose".into()), vec![(0, 2)], vec![(0, 4)], 2, 4),
                mk(HandleKind::SyntheticRegion("import::submesh_0".into()), vec![(0, 6)], vec![(0, 12)], 6, 12),
            ],
        };
        let b = ProvenanceTableIR {
            entries: vec![
                mk(HandleKind::DrivenBy("loop::face.nose".into()), vec![(1, 4)], vec![(4, 7)], 3, 3),
                mk(HandleKind::DrivenBy("loop::hand.palm".into()), vec![(4, 6)], vec![(7, 12)], 2, 5),
            ],
        };
        let (mut ab, mut ba) = (a.clone(), b.clone());
        ab.merge_entries(b);
        ba.merge_entries(a);
        assert_eq!(ab, ba);
        assert_eq!(ab.content_hash(), ba.content_hash());
        assert_eq!(ab.len(), 3);
        let loop_names: Vec<&str> = ab.loop_handles().iter().map(|e| e.handle.as_str()).collect();
        assert_eq!(loop_names, vec!["loop::face.nose", "loop::hand.palm"]);
        let nose = ab.find_handle("loop::face.nose").unwrap();
        assert_eq!((&nose.triangle_ranges, &nose.vertex_ranges, nose.triangle_count, nose.vertex_count),
            (&vec![(0, 4)], &vec![(0, 7)], 4, 7));
    }

    #[test]
    fn from_part_tris_emits_driven_by_part_handles() {
        let indices: Vec<u32> = vec![0, 1, 2, 2, 3, 0, 4, 5, 6];
        let parts = vec![("head_block".into(), vec![(0, 1)]), ("part::blade".into(), vec![(1, 3)])];
        let table = ProvenanceTableIR::from_part_tris(&parts, &indices);
        assert_eq!(table.handle_names(), vec!["part::blade", "part::head_block"]);
        assert_eq!(table.tri_to_part_map(3), vec![Some("head_block"), Some("blade"), Some("blade")]);
        assert_eq!(table.find_handle("part::blade").unwrap().vertex_count, 6);
    }
}
