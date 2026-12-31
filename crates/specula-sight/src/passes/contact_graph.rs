//! Automatic pairwise contact, clearance, penetration & support-tilt graph (`S6-4`).
//!
//! 100% domain-agnostic across humans, vehicles, foliage on sloped terrain, architecture, and
//! primitive shapes (`Cube`/`Quad`/`Sphere`), plus an optional analytic support plane (`__ground__`).
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`/`BTreeSet`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::{BTreeMap, BTreeSet};

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::geom::aabb_overlaps;
use crate::passes::quad_topology::weld_positions_eps;

/// Hard cap on parts accepted in a single contact-graph evaluation.
pub const MAX_GRAPH_PARTS: usize = 48;
/// Hard cap on pairwise evaluations in a single contact-graph evaluation.
pub const MAX_GRAPH_PAIRS: usize = 128;
/// Canonical part name representing the optional analytic ground/support plane.
pub const GROUND_PART_NAME: &str = "__ground__";

const EXACT_SAMPLE_LIMIT: usize = 1024;
const MAX_PINS: usize = 32;
const CONTACT_PEN_TOL_MM: f32 = 0.5;
const BOTTOM_CAP_BAND_M: f32 = 0.010;

/// Owned posed 3D mesh part (multi-entity part, intra-entity sub-part, or primitive shape).
#[derive(Clone, Debug, Default)]
pub struct ContactPartMesh {
    pub name: String, pub positions: Vec<[f32; 3]>, pub normals: Vec<[f32; 3]>, pub indices: Vec<u32>,
}

/// Requirement that `part_a` and `part_b` make clean contact within bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpectedContactRule {
    pub part_a: String, pub part_b: String, pub min_contact_pct: f32,
    pub max_gap_mm: f32, pub max_pen_mm: f32, pub max_support_tilt_deg: Option<f32>,
}

/// Requirement that `part_a` and `part_b` do not interpenetrate or breach minimum clearance.
#[derive(Clone, Debug, PartialEq)]
pub struct ForbiddenPenRule {
    pub part_a: String, pub part_b: String, pub max_pen_mm: f32, pub min_clearance_mm: f32,
}

/// Configuration for [`audit_contact_graph`].
#[derive(Clone, Debug)]
pub struct ContactGraphConfig {
    pub proximity_band_mm: f32, pub contact_threshold_mm: f32, pub ground_y: Option<f32>,
    pub ground_normal: [f32; 3], pub expected_contacts: Vec<ExpectedContactRule>,
    pub forbidden_penetrations: Vec<ForbiddenPenRule>, pub ignore_pairs: Vec<(String, String)>,
}
impl Default for ContactGraphConfig {
    fn default() -> Self {
        Self { proximity_band_mm: 12.0, contact_threshold_mm: 1.5, ground_y: None, ground_normal: [0.0, 1.0, 0.0], expected_contacts: Vec::new(), forbidden_penetrations: Vec::new(), ignore_pairs: Vec::new() }
    }
}

/// Localized 3D defect pin emitted for a hover, penetration, or support-tilt failure.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactPin {
    pub part_a: String, pub part_b: String, pub world_pos: [f32; 3], pub defect_class: String, pub note: String,
}
impl ContactPin {
    pub fn to_json(&self) -> Json {
        Json::obj([("part_a", Json::from(self.part_a.as_str())), ("part_b", Json::from(self.part_b.as_str())), ("world_pos", Json::arr(self.world_pos.map(|v| Json::from(rn(v, 1e4))))), ("defect_class", Json::from(self.defect_class.as_str())), ("note", Json::from(self.note.as_str()))])
    }
}

/// Local-proximity contact, clearance, penetration, and optional support-tilt summary for one pair.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactPairReport {
    pub part_a: String, pub part_b: String, pub local_sample_count: u32, pub contact_area_pct: f32,
    pub mean_gap_mm: f32, pub max_gap_mm: f32, pub min_signed_mm: f32, pub max_pen_mm: f32,
    pub support_tilt_deg: Option<f32>, pub status: String, pub worst_world_pos: [f32; 3],
}
impl ContactPairReport {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj([("part_a", Json::from(self.part_a.as_str())), ("part_b", Json::from(self.part_b.as_str())), ("local_sample_count", Json::from(self.local_sample_count)), ("contact_area_pct", Json::from(rn(self.contact_area_pct, 1e2))), ("mean_gap_mm", Json::from(rn(self.mean_gap_mm, 1e3))), ("max_gap_mm", Json::from(rn(self.max_gap_mm, 1e3))), ("min_signed_mm", Json::from(rn(self.min_signed_mm, 1e3))), ("max_pen_mm", Json::from(rn(self.max_pen_mm, 1e3))), ("status", Json::from(self.status.as_str())), ("worst_world_pos", Json::arr(self.worst_world_pos.map(|v| Json::from(rn(v, 1e4)))))]);
        if let Some(t) = self.support_tilt_deg { o.set("support_tilt_deg", Json::from(rn(t, 1e2))); }
        o
    }
}

/// Complete contact-graph analysis report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContactGraphReport {
    pub space: MeasureSpace, pub part_count: usize, pub pair_count: usize, pub pairs: Vec<ContactPairReport>,
    pub pins: Vec<ContactPin>, pub hotspots: Vec<SightHotspot>, pub passed: bool, pub failures: Vec<String>,
}
impl ContactGraphReport {
    pub fn to_json(&self) -> Json {
        Json::obj([("space", Json::from(self.space.as_str())), ("part_count", Json::from(self.part_count)), ("pair_count", Json::from(self.pair_count)), ("pairs", Json::arr(self.pairs.iter().map(ContactPairReport::to_json))), ("pins", Json::arr(self.pins.iter().map(ContactPin::to_json))), ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))), ("passed", Json::from(self.passed)), ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str()))))])
    }
}

struct TriInfo { v: [[f32; 3]; 3], n: [f32; 3], area: f32, lo: [f32; 3], hi: [f32; 3] }
#[derive(Clone, Copy)]
struct SamplePt { pos: [f32; 3], nrm: [f32; 3], weight: f32 }
struct PrepPart<'a> { name: &'a str, aabb: ([f32; 3], [f32; 3]), tris: Vec<TriInfo>, verts: Vec<[f32; 3]>, samples: Vec<SamplePt>, is_closed: bool }
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PairKey { Mesh(usize, usize), Ground(usize) }

/// Evaluates pairwise contact, clearance, penetration, and support tilt across posed mesh parts
/// and an optional analytic support plane (`cfg.ground_y`).
pub fn audit_contact_graph(parts: &[ContactPartMesh], cfg: &ContactGraphConfig) -> ContactGraphReport {
    let mut failures = Vec::new();
    let eval_count = parts.len().min(MAX_GRAPH_PARTS);
    if parts.len() > MAX_GRAPH_PARTS {
        failures.push(format!("part_count {} exceeds MAX_GRAPH_PARTS ({MAX_GRAPH_PARTS})", parts.len()));
    }
    let prepped: Vec<PrepPart<'_>> = parts[..eval_count].iter().map(prepare_part).collect();
    let mut name_to_idx: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, p) in prepped.iter().enumerate() { name_to_idx.entry(p.name).or_insert(i); }

    let ground_y = match cfg.ground_y {
        Some(y) if y.is_finite() => Some(y),
        Some(_) => { failures.push("non_finite_ground_y".into()); None }
        None => None,
    };
    let (ground_n, prox_m) = (normalize_or_up(cfg.ground_normal), cfg.proximity_band_mm.max(0.1) * 0.001);
    let is_ignored = |a: &str, b: &str| cfg.ignore_pairs.iter().any(|(x, y)| (x == a && y == b) || (x == b && y == a));
    let (mut ordered, mut seen) = (Vec::new(), BTreeSet::new());
    let mut push_pair = |key: PairKey, flip: bool| if seen.insert(key) { ordered.push((key, flip)); };

    for r in &cfg.expected_contacts {
        if !is_ignored(&r.part_a, &r.part_b) { register_rule_pair(&r.part_a, &r.part_b, &name_to_idx, ground_y.is_some(), &mut push_pair, &mut failures); }
    }
    for r in &cfg.forbidden_penetrations {
        if !is_ignored(&r.part_a, &r.part_b) { register_rule_pair(&r.part_a, &r.part_b, &name_to_idx, ground_y.is_some(), &mut push_pair, &mut failures); }
    }
    for i in 0..prepped.len() {
        if prepped[i].verts.is_empty() { continue; }
        if ground_y.is_some() && !is_ignored(prepped[i].name, GROUND_PART_NAME) { push_pair(PairKey::Ground(i), false); }
        for j in (i + 1)..prepped.len() {
            if !prepped[j].verts.is_empty() && !is_ignored(prepped[i].name, prepped[j].name) && aabb_overlaps(prepped[i].aabb, prepped[j].aabb, prox_m) {
                push_pair(PairKey::Mesh(i, j), false);
            }
        }
    }
    if ordered.len() > MAX_GRAPH_PAIRS {
        failures.push(format!("candidate pairs {} exceeds MAX_GRAPH_PAIRS ({MAX_GRAPH_PAIRS})", ordered.len()));
        ordered.truncate(MAX_GRAPH_PAIRS);
    }

    let (mut pairs, mut pins, mut hotspots) = (Vec::with_capacity(ordered.len()), Vec::new(), Vec::new());
    for (key, flip) in ordered {
        let mut rep = match key {
            PairKey::Ground(i) => eval_ground_pair(&prepped[i], ground_y.unwrap_or(0.0), ground_n, cfg),
            PairKey::Mesh(i, j) => if flip { eval_mesh_pair(&prepped[j], &prepped[i], cfg) } else { eval_mesh_pair(&prepped[i], &prepped[j], cfg) },
        };
        apply_rules(&mut rep, cfg, &mut pins, &mut hotspots, &mut failures);
        pairs.push(rep);
    }
    pins.truncate(MAX_PINS);
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());
    let pair_count = pairs.len();
    ContactGraphReport { space: MeasureSpace::World, part_count: eval_count, pair_count, pairs, pins, hotspots, passed: failures.is_empty(), failures }
}

fn register_rule_pair<F: FnMut(PairKey, bool)>(
    pa: &str, pb: &str, map: &BTreeMap<&str, usize>, has_ground: bool, push: &mut F, failures: &mut Vec<String>,
) {
    if pa == GROUND_PART_NAME && pb == GROUND_PART_NAME { failures.push("invalid rule pairing __ground__ with __ground__".into()); return; }
    if pa == GROUND_PART_NAME || pb == GROUND_PART_NAME {
        let other = if pa == GROUND_PART_NAME { pb } else { pa };
        if !has_ground { failures.push(format!("rule for '{other}'<->'{GROUND_PART_NAME}' requires ground_y")); return; }
        match map.get(other) { Some(&i) => push(PairKey::Ground(i), false), None => failures.push(format!("rule part '{other}' not found")) }
        return;
    }
    match (map.get(pa), map.get(pb)) {
        (Some(&ia), Some(&ib)) if ia != ib => push(PairKey::Mesh(ia.min(ib), ia.max(ib)), ia > ib),
        (Some(_), Some(_)) => failures.push(format!("rule references same part '{pa}' twice")),
        (None, _) => failures.push(format!("rule part '{pa}' not found")),
        (_, None) => failures.push(format!("rule part '{pb}' not found")),
    }
}

fn prepare_part(part: &ContactPartMesh) -> PrepPart<'_> {
    let (mut lo, mut hi, mut verts) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], Vec::with_capacity(part.positions.len()));
    for &p in &part.positions {
        if p.iter().all(|v| v.is_finite()) { lo = math3::vmin(lo, p); hi = math3::vmax(hi, p); verts.push(p); }
    }
    if verts.is_empty() { return PrepPart { name: &part.name, aabb: ([0.0; 3], [0.0; 3]), tris: Vec::new(), verts, samples: Vec::new(), is_closed: false }; }

    let (mut v_acc, mut tris) = (vec![[0.0f32; 3]; part.positions.len()], Vec::new());
    for &t in part.indices.as_chunks::<3>().0 {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= part.positions.len() || b >= part.positions.len() || c >= part.positions.len() { continue; }
        let (pa, pb, pc) = (part.positions[a], part.positions[b], part.positions[c]);
        if !pa.iter().chain(&pb).chain(&pc).all(|v| v.is_finite()) { continue; }
        let raw_n = math3::tri_normal(pa, pb, pc); let len = math3::length(raw_n);
        if !len.is_finite() || len <= 1e-12 { continue; }
        for idx in [a, b, c] { v_acc[idx] = math3::add(v_acc[idx], raw_n); }
        tris.push(TriInfo { v: [pa, pb, pc], n: math3::scale(raw_n, 1.0 / len), area: 0.5 * len, lo: math3::vmin(math3::vmin(pa, pb), pc), hi: math3::vmax(math3::vmax(pa, pb), pc) });
    }

    let mut raw_samples = Vec::with_capacity(tris.len() + verts.len());
    for tri in &tris {
        let c = math3::scale(math3::add(math3::add(tri.v[0], tri.v[1]), tri.v[2]), 1.0 / 3.0);
        raw_samples.push(SamplePt { pos: c, nrm: tri.n, weight: tri.area.max(1e-8) });
    }
    let avg_a = if tris.is_empty() { 1.0 } else { (tris.iter().map(|t| f64::from(t.area)).sum::<f64>() / tris.len() as f64) as f32 };
    for (vi, &p) in part.positions.iter().enumerate() {
        if !p.iter().all(|v| v.is_finite()) { continue; }
        let prov = part.normals.get(vi).copied().unwrap_or([0.0; 3]);
        let nrm = if math3::length(prov) > 1e-5 && prov.iter().all(|v| v.is_finite()) { math3::normalize(prov) }
            else if math3::length(v_acc[vi]) > 1e-12 { math3::normalize(v_acc[vi]) } else { [0.0, 1.0, 0.0] };
        raw_samples.push(SamplePt { pos: p, nrm, weight: (avg_a * 0.25).max(1e-8) });
    }
    let samples = if raw_samples.len() <= EXACT_SAMPLE_LIMIT {
        raw_samples
    } else {
        aggregate_samples_pca_voxels(&raw_samples, 10)
    };
    let is_closed = mesh_is_closed_shell(&tris);
    PrepPart { name: &part.name, aabb: (lo, hi), tris, verts, samples, is_closed }
}

/// Order- and SE(3)-invariant area-conserving PCA-OBB voxel aggregation for large meshes (> 1024 samples).
fn aggregate_samples_pca_voxels(samples: &[SamplePt], divs: usize) -> Vec<SamplePt> {
    let inv_n = 1.0 / samples.len().max(1) as f64;
    let mu = samples.iter().fold([0.0f64; 3], |a, s| [a[0] + f64::from(s.pos[0]), a[1] + f64::from(s.pos[1]), a[2] + f64::from(s.pos[2])]).map(|v| v * inv_n);
    let (mut cov, mut v) = ([[0.0f64; 3]; 3], [[1.0f64, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    for s in samples { let d = [0, 1, 2].map(|k| f64::from(s.pos[k]) - mu[k]); for r in 0..3 { for c in 0..3 { cov[r][c] += d[r] * d[c]; } } }
    for _ in 0..10 { for (p, q) in [(0, 1), (0, 2), (1, 2)] {
        if cov[p][q].abs() <= 1e-18 { continue; }
        let tau = (cov[q][q] - cov[p][p]) / (2.0 * cov[p][q]);
        let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
        let (c, s, r) = (1.0 / (1.0 + t * t).sqrt(), t / (1.0 + t * t).sqrt(), 3 - p - q);
        let (app, aqq, apq, arp, arq) = (cov[p][p], cov[q][q], cov[p][q], cov[r][p], cov[r][q]);
        cov[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq; cov[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
        cov[p][q] = 0.0; cov[q][p] = 0.0; cov[r][p] = c * arp - s * arq; cov[p][r] = cov[r][p]; cov[r][q] = s * arp + c * arq; cov[q][r] = cov[r][q];
        for row in &mut v { let (vp, vq) = (row[p], row[q]); row[p] = c * vp - s * vq; row[q] = s * vp + c * vq; }
    } }
    let mut ord = [0usize, 1, 2];
    ord.sort_by(|&i, &j| cov[j][j].total_cmp(&cov[i][i]).then_with(|| i.cmp(&j)));
    let axes = ord.map(|i| { let l = (v[0][i] * v[0][i] + v[1][i] * v[1][i] + v[2][i] * v[2][i]).sqrt().max(1e-12); [v[0][i] / l, v[1][i] / l, v[2][i] / l] });
    let mut span = [1e-6f64; 3];
    for s in samples { let d = [0, 1, 2].map(|k| f64::from(s.pos[k]) - mu[k]); for k in 0..3 { span[k] = span[k].max((d[0] * axes[k][0] + d[1] * axes[k][1] + d[2] * axes[k][2]).abs()); } }
    let inv_s = 1.0 / (span[0].max(span[1]).max(span[2]) * 2.0 / divs.max(2) as f64).max(1e-5);
    let mut bins: BTreeMap<[i64; 3], ([f64; 3], [f64; 3], f64)> = BTreeMap::new();
    for s in samples {
        let d = [0, 1, 2].map(|k| f64::from(s.pos[k]) - mu[k]);
        let key = [0, 1, 2].map(|k| dmath::floor_f64((d[0] * axes[k][0] + d[1] * axes[k][1] + d[2] * axes[k][2]) * inv_s) as i64);
        let (w, e) = (f64::from(s.weight.max(1e-8)), bins.entry(key).or_insert(([0.0; 3], [0.0; 3], 0.0)));
        for k in 0..3 { e.0[k] += f64::from(s.pos[k]) * w; e.1[k] += f64::from(s.nrm[k]) * w; }
        e.2 += w;
    }
    bins.into_values().map(|(ps, ns, w)| {
        let (inv, nl) = (1.0 / w.max(1e-12), (ns[0] * ns[0] + ns[1] * ns[1] + ns[2] * ns[2]).sqrt());
        let nrm = if nl > 1e-12 { [(ns[0] / nl) as f32, (ns[1] / nl) as f32, (ns[2] / nl) as f32] } else { [0.0, 1.0, 0.0] };
        SamplePt { pos: [(ps[0] * inv) as f32, (ps[1] * inv) as f32, (ps[2] * inv) as f32], nrm, weight: w as f32 }
    }).collect()
}

fn mesh_is_closed_shell(tris: &[TriInfo]) -> bool {
    if tris.len() < 4 { return false; }
    let mut flat = Vec::with_capacity(tris.len() * 3);
    for t in tris { flat.extend_from_slice(&t.v); }
    let (v2w, _) = weld_positions_eps(&flat, 1e-4);
    let mut edges: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for (ti, _) in tris.iter().enumerate() {
        let (Some(w0), Some(w1), Some(w2)) = (v2w[ti * 3], v2w[ti * 3 + 1], v2w[ti * 3 + 2]) else { continue };
        for (u, v) in [(w0, w1), (w1, w2), (w2, w0)] {
            if u != v { *edges.entry(if u < v { (u, v) } else { (v, u) }).or_insert(0) += 1; }
        }
    }
    let open = edges.values().filter(|&&c| c == 1).count();
    open * 20 <= edges.len()
}

fn eval_ground_pair(part: &PrepPart<'_>, ground_y: f32, g_n: [f32; 3], cfg: &ContactGraphConfig) -> ContactPairReport {
    if part.verts.is_empty() { return empty_pair(part.name, GROUND_PART_NAME); }
    let origin = [0.0, ground_y, 0.0];
    let height_m = |p: [f32; 3]| math3::dot(math3::sub(p, origin), g_n);
    let min_h_m = part.verts.iter().map(|&p| height_m(p)).fold(f32::INFINITY, f32::min);
    // Strict < -0.5 excludes nearly-vertical side walls tilted up to 30 deg while capturing soles tilted up to 60 deg.
    let bot_tris: Vec<&TriInfo> = part.tris.iter().filter(|t| math3::dot(t.n, g_n) < -0.5).collect();
    let mut scored = Vec::new();
    if !bot_tris.is_empty() {
        for tri in &bot_tris {
            let c = math3::scale(math3::add(math3::add(tri.v[0], tri.v[1]), tri.v[2]), 1.0 / 3.0);
            scored.push((height_m(c) * 1000.0, tri.area.max(1e-8), c));
            for &v in &tri.v { scored.push((height_m(v) * 1000.0, (tri.area * 0.25).max(1e-8), v)); }
        }
    } else {
        for s in &part.samples { scored.push((height_m(s.pos) * 1000.0, s.weight, s.pos)); }
    }
    let tilt = compute_ground_support_tilt(part, &bot_tris, origin, g_n, min_h_m);
    summarize_samples(part.name, GROUND_PART_NAME, &scored, None, tilt, cfg.proximity_band_mm.max(0.1), cfg.contact_threshold_mm)
}

fn compute_ground_support_tilt(
    part: &PrepPart<'_>, bot_tris: &[&TriInfo], origin: [f32; 3], g_n: [f32; 3], min_h_m: f32,
) -> Option<f32> {
    let height_m = |p: [f32; 3]| math3::dot(math3::sub(p, origin), g_n);
    let cap_hi = min_h_m + BOTTOM_CAP_BAND_M;
    let dedup = |pts: &mut Vec<[f32; 3]>, p: [f32; 3], seen: &mut BTreeSet<[u32; 3]>| {
        if height_m(p) <= cap_hi && seen.insert(p.map(f32::to_bits)) { pts.push(p); }
    };
    let (mut cap_verts, mut seen) = (Vec::new(), BTreeSet::new());
    for tri in bot_tris { for &v in &tri.v { dedup(&mut cap_verts, v, &mut seen); } }
    if cap_verts.len() < 3 {
        cap_verts.clear(); seen.clear();
        for &v in &part.verts { dedup(&mut cap_verts, v, &mut seen); }
    }
    let (tu, tv) = tangent_basis(g_n);
    if cap_verts.len() >= 3 {
        let uvhs: Vec<(f64, f64, f64)> = cap_verts.iter().map(|&p| {
            let d = math3::sub(p, origin);
            (f64::from(math3::dot(d, tu)), f64::from(math3::dot(d, tv)), f64::from(math3::dot(d, g_n)))
        }).collect();
        let inv_n = 1.0 / uvhs.len() as f64;
        let (um, vm, hm) = uvhs.iter().fold((0.0, 0.0, 0.0), |a, &(u, v, h)| (a.0 + u, a.1 + v, a.2 + h));
        let (um, vm, hm) = (um * inv_n, vm * inv_n, hm * inv_n);
        let (mut suu, mut suv, mut svv, mut suh, mut svh) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
        for &(u, v, h) in &uvhs {
            let (du, dv, dh) = (u - um, v - vm, h - hm);
            suu += du * du; suv += du * dv; svv += dv * dv; suh += du * dh; svh += dv * dh;
        }
        let det = suu * svv - suv * suv;
        if det.is_finite() && det > (suu * svv) * 1e-10 && det > 1e-18 {
            let (a, b) = ((svv * suh - suv * svh) / det, (suu * svh - suv * suh) / det);
            if a.is_finite() && b.is_finite() {
                return Some((dmath::atan_f64((a * a + b * b).sqrt()) * (180.0 / core::f64::consts::PI)) as f32);
            }
        }
    }
    if !bot_tris.is_empty() {
        let mut acc = [0.0f64; 3];
        for tri in bot_tris {
            if tri.v.iter().any(|&v| height_m(v) <= cap_hi) {
                for k in 0..3 { acc[k] -= f64::from(tri.n[k]) * f64::from(tri.area); }
            }
        }
        let len = (acc[0] * acc[0] + acc[1] * acc[1] + acc[2] * acc[2]).sqrt();
        if len > 1e-12 {
            let n = [(acc[0] / len) as f32, (acc[1] / len) as f32, (acc[2] / len) as f32];
            return Some(dmath::acos(math3::dot(n, g_n).clamp(-1.0, 1.0)) * (180.0 / PI));
        }
    }
    Some(0.0)
}

fn eval_mesh_pair(a: &PrepPart<'_>, b: &PrepPart<'_>, cfg: &ContactGraphConfig) -> ContactPairReport {
    let band_mm = cfg.proximity_band_mm.max(0.1);
    let band_m = band_mm * 0.001;
    if a.is_closed != b.is_closed {
        let (closed_p, open_p) = if a.is_closed { (a, b) } else { (b, a) };
        let raw_oc = if !open_p.samples.is_empty() && !closed_p.tris.is_empty() {
            sample_signed_against_mesh(&open_p.samples, open_p.aabb, &closed_p.tris, band_m, true)
        } else { Vec::new() };
        let min_oc = raw_oc.iter().map(|s| s.0).fold(f32::INFINITY, f32::min);
        if min_oc > band_mm && !closed_p.samples.is_empty() && !open_p.tris.is_empty() {
            let raw_co = sample_signed_against_mesh(&closed_p.samples, closed_p.aabb, &open_p.tris, band_m, false);
            let min_co = raw_co.iter().map(|s| s.0).fold(f32::INFINITY, f32::min);
            if min_co < min_oc - 1e-3 {
                return score_and_summarize(a.name, b.name, &raw_co, None, band_mm, cfg.contact_threshold_mm);
            }
        }
        if raw_oc.is_empty() { return empty_pair(a.name, b.name); }
        return score_and_summarize(a.name, b.name, &raw_oc, None, band_mm, cfg.contact_threshold_mm);
    }
    if a.samples.is_empty() || b.tris.is_empty() { return empty_pair(a.name, b.name); }
    let raw_ab = sample_signed_against_mesh(&a.samples, a.aabb, &b.tris, band_m, b.is_closed);
    if raw_ab.is_empty() { return empty_pair(a.name, b.name); }
    let mut rev_deep: Option<(f32, [f32; 3])> = None;
    if a.is_closed && !a.tris.is_empty() && !b.samples.is_empty() && aabb_overlaps(a.aabb, b.aabb, band_m) {
        let b_near: Vec<SamplePt> = b.samples.iter().copied().filter(|s| point_aabb_dist_sq(s.pos, a.aabb.0, a.aabb.1) <= band_m * band_m).collect();
        if !b_near.is_empty() {
            for s in sample_signed_against_mesh(&b_near, a.aabb, &a.tris, band_m, true) {
                if s.0 < 0.0 && rev_deep.is_none_or(|(d, _)| s.0 < d) { rev_deep = Some((s.0, s.2)); }
            }
        }
    }
    score_and_summarize(a.name, b.name, &raw_ab, rev_deep, band_mm, cfg.contact_threshold_mm)
}

fn score_and_summarize(
    part_a: &str, part_b: &str, raw: &[(f32, f32, [f32; 3], f32)], rev_deep: Option<(f32, [f32; 3])>,
    band_mm: f32, contact_thresh_mm: f32,
) -> ContactPairReport {
    let min_ab = raw.iter().map(|s| s.0).fold(f32::INFINITY, f32::min);
    let has_opp = raw.iter().any(|s| s.3 < -0.25 && s.0 <= (min_ab + 3.0).max(band_mm));
    let scored: Vec<(f32, f32, [f32; 3])> = raw.iter().filter(|s| !has_opp || s.3 <= 0.25 || s.0 < 0.0).map(|s| (s.0, s.1, s.2)).collect();
    summarize_samples(part_a, part_b, &scored, rev_deep, None, band_mm, contact_thresh_mm)
}

fn sample_signed_against_mesh(
    samples: &[SamplePt], a_aabb: ([f32; 3], [f32; 3]), b_tris: &[TriInfo], band_m: f32, target_is_closed: bool,
) -> Vec<(f32, f32, [f32; 3], f32)> {
    let (mut b_lo, mut b_hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for t in b_tris { b_lo = math3::vmin(b_lo, t.lo); b_hi = math3::vmax(b_hi, t.hi); }
    let pad = (aabb_distance(a_aabb, (b_lo, b_hi)) + 0.05).max(band_m * 2.0);
    let cand: Vec<&TriInfo> = b_tris.iter().filter(|t| aabb_overlaps(a_aabb, (t.lo, t.hi), pad)).collect();
    let pool: Vec<&TriInfo> = if cand.is_empty() { b_tris.iter().collect() } else { cand };
    let use_grid = pool.len() > 256;
    let ext = math3::sub(b_hi, b_lo);
    let cell = (ext[0].max(ext[1]).max(ext[2]) / 14.0).max(band_m).max(1e-3);
    let inv_c = 1.0 / cell;
    let mut grid: BTreeMap<[i32; 3], Vec<usize>> = BTreeMap::new();
    let mut overflow = Vec::new();
    if use_grid {
        for (pi, &tri) in pool.iter().enumerate() {
            let lc = [0, 1, 2].map(|k| dmath::floor((tri.lo[k] - b_lo[k]) * inv_c) as i32);
            let hc = [0, 1, 2].map(|k| dmath::floor((tri.hi[k] - b_lo[k]) * inv_c) as i32);
            if (0..3).fold(1i64, |acc, k| acc.saturating_mul(i64::from(hc[k]) - i64::from(lc[k]) + 1)) <= 64 {
                for x in lc[0]..=hc[0] { for y in lc[1]..=hc[1] { for z in lc[2]..=hc[2] { grid.entry([x, y, z]).or_default().push(pi); } } }
            } else { overflow.push(pi); }
        }
    }
    let mut visited = vec![0u32; pool.len()];
    let mut stamp = 0u32;
    let mut out = Vec::with_capacity(samples.len());
    for s in samples {
        let (mut best_d2, mut s_sum, mut best_nd) = (f32::INFINITY, 0.0f32, 0.0f32);
        if !use_grid {
            for &tri in &pool { eval_sample_tri(s, tri, &mut best_d2, &mut s_sum, &mut best_nd); }
        } else {
            stamp = stamp.wrapping_add(1).max(1);
            let sc = [0, 1, 2].map(|k| dmath::floor((s.pos[k] - b_lo[k]) * inv_c) as i32);
            for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
                if let Some(list) = grid.get(&[sc[0].saturating_add(dx), sc[1].saturating_add(dy), sc[2].saturating_add(dz)]) {
                    for &pi in list { if visited[pi] != stamp { visited[pi] = stamp; eval_sample_tri(s, pool[pi], &mut best_d2, &mut s_sum, &mut best_nd); } }
                }
            } } }
            for &pi in &overflow { if visited[pi] != stamp { visited[pi] = stamp; eval_sample_tri(s, pool[pi], &mut best_d2, &mut s_sum, &mut best_nd); } }
            if !best_d2.is_finite() || best_d2 > cell * cell {
                for (pi, &tri) in pool.iter().enumerate() { if visited[pi] != stamp { eval_sample_tri(s, tri, &mut best_d2, &mut s_sum, &mut best_nd); } }
            }
        }
        if best_d2.is_finite() {
            let signed_m = if target_is_closed && s_sum < -1e-7 { -best_d2.sqrt() } else { best_d2.sqrt() };
            out.push((signed_m * 1000.0, s.weight, s.pos, best_nd));
        }
    }
    out
}

#[inline]
fn eval_sample_tri(s: &SamplePt, tri: &TriInfo, best_d2: &mut f32, s_sum: &mut f32, best_nd: &mut f32) {
    if point_aabb_dist_sq(s.pos, tri.lo, tri.hi) > *best_d2 * 1.0002 + 1e-11 { return; }
    let (d2, q) = closest_point_on_tri(s.pos, tri.v[0], tri.v[1], tri.v[2]);
    let sd = math3::dot(math3::sub(s.pos, q), tri.n);
    if d2 < *best_d2 * 0.9998 - 1e-11 { *best_d2 = d2; *s_sum = sd; *best_nd = math3::dot(s.nrm, tri.n); }
    else if d2 <= *best_d2 * 1.0002 + 1e-11 { if d2 < *best_d2 { *best_d2 = d2; } *s_sum += sd; }
}

fn summarize_samples(
    part_a: &str, part_b: &str, scored: &[(f32, f32, [f32; 3])], rev_deep: Option<(f32, [f32; 3])>,
    support_tilt_deg: Option<f32>, band_mm: f32, contact_thresh_mm: f32,
) -> ContactPairReport {
    if scored.is_empty() { return empty_pair(part_a, part_b); }
    let mut local: Vec<(f32, f32, [f32; 3])> = scored.iter().copied().filter(|s| s.0.is_finite() && s.0 <= band_mm).collect();
    let disjoint = local.is_empty();
    if disjoint {
        let min_s = scored.iter().map(|s| s.0).filter(|v| v.is_finite()).fold(f32::INFINITY, f32::min);
        local = scored.iter().copied().filter(|s| s.0.is_finite() && s.0 <= min_s + band_mm).collect();
        local.sort_by(|a, b| a.0.total_cmp(&b.0));
        local.truncate(32);
    }
    if local.is_empty() { return empty_pair(part_a, part_b); }
    let (mut w_tot, mut w_con, mut w_gap, mut max_gap, mut min_s) = (0.0f64, 0.0f64, 0.0f64, 0.0f32, f32::INFINITY);
    let (mut w_gap_pos, mut w_pen_pos) = (local[0].2, local[0].2);
    for &(smm, w, pos) in &local {
        let wf = f64::from(w.max(1e-8)); w_tot += wf;
        let gap = smm.max(0.0); w_gap += f64::from(gap) * wf;
        if smm <= contact_thresh_mm && smm >= -CONTACT_PEN_TOL_MM { w_con += wf; }
        if gap >= max_gap { max_gap = gap; w_gap_pos = pos; }
        if smm < min_s { min_s = smm; w_pen_pos = pos; }
    }
    if let Some((r_s, r_p)) = rev_deep { if r_s < min_s { min_s = r_s; w_pen_pos = r_p; } }
    let max_pen = (-min_s).max(0.0);
    let status = if max_pen > CONTACT_PEN_TOL_MM { "penetration" } else if disjoint { "disjoint" } else { "ok" };
    ContactPairReport {
        part_a: part_a.to_owned(), part_b: part_b.to_owned(), local_sample_count: local.len() as u32,
        contact_area_pct: if w_tot > 0.0 { ((w_con / w_tot) * 100.0) as f32 } else { 0.0 },
        mean_gap_mm: if w_tot > 0.0 { (w_gap / w_tot) as f32 } else { 0.0 }, max_gap_mm: max_gap,
        min_signed_mm: min_s, max_pen_mm: max_pen, support_tilt_deg, status: status.to_owned(),
        worst_world_pos: if max_pen > CONTACT_PEN_TOL_MM { w_pen_pos } else { w_gap_pos },
    }
}

fn apply_rules(rep: &mut ContactPairReport, cfg: &ContactGraphConfig, pins: &mut Vec<ContactPin>, hotspots: &mut Vec<SightHotspot>, failures: &mut Vec<String>) {
    let matches = |a: &str, b: &str| (rep.part_a == a && rep.part_b == b) || (rep.part_a == b && rep.part_b == a);
    let (mut has_pen, mut has_tilt, mut has_hover) = (false, false, false);
    let part_pair = format!("{}<->{}", rep.part_a, rep.part_b);
    let mut emit = |cls: &str, delta: f32, unit: &'static str, note: String| {
        failures.push(format!("{part_pair}: {note}"));
        pins.push(ContactPin { part_a: rep.part_a.clone(), part_b: rep.part_b.clone(), world_pos: rep.worst_world_pos, defect_class: cls.into(), note });
        hotspots.push(SightHotspot::new(cls, delta, unit, rep.worst_world_pos, part_pair.as_str()));
    };
    for r in &cfg.expected_contacts {
        if !matches(&r.part_a, &r.part_b) { continue; }
        if exceeds(rep.max_pen_mm, r.max_pen_mm) { has_pen = true; emit("contact_penetration", rep.max_pen_mm - r.max_pen_mm, "mm", format!("penetration {:.2}mm > max {:.2}mm", rep.max_pen_mm, r.max_pen_mm)); }
        if let (Some(lim), Some(t)) = (r.max_support_tilt_deg, rep.support_tilt_deg) {
            if exceeds(t, lim) { has_tilt = true; emit("support_tilt", t - lim, "deg", format!("support_tilt {:.2}deg > max {:.2}deg", t, lim)); }
        }
        if rep.local_sample_count == 0 || below(rep.contact_area_pct, r.min_contact_pct) || exceeds(rep.min_signed_mm, r.max_gap_mm) || exceeds(rep.mean_gap_mm, r.max_gap_mm) {
            has_hover = true;
            emit("contact_hover", rep.mean_gap_mm - r.max_gap_mm, "mm", format!("hover contact {:.1}% (min {:.1}%), min_signed {:.2}mm, mean_gap {:.2}mm (max {:.2}mm)", rep.contact_area_pct, r.min_contact_pct, rep.min_signed_mm, rep.mean_gap_mm, r.max_gap_mm));
        }
    }
    for r in &cfg.forbidden_penetrations {
        if !matches(&r.part_a, &r.part_b) { continue; }
        if exceeds(rep.max_pen_mm, r.max_pen_mm) { has_pen = true; emit("contact_penetration", rep.max_pen_mm - r.max_pen_mm, "mm", format!("forbidden penetration {:.2}mm > max {:.2}mm", rep.max_pen_mm, r.max_pen_mm)); }
        if !r.min_clearance_mm.is_finite() || (r.min_clearance_mm > 0.0 && below(rep.min_signed_mm, r.min_clearance_mm)) { has_pen = true; emit("contact_penetration", r.min_clearance_mm - rep.min_signed_mm, "mm", format!("clearance {:.2}mm < min {:.2}mm", rep.min_signed_mm, r.min_clearance_mm)); }
    }
    if has_pen { rep.status = "penetration".into(); } else if has_tilt { rep.status = "tilt".into(); } else if has_hover { rep.status = "hover".into(); }
}

fn empty_pair(part_a: &str, part_b: &str) -> ContactPairReport {
    ContactPairReport { part_a: part_a.to_owned(), part_b: part_b.to_owned(), local_sample_count: 0, contact_area_pct: 0.0, mean_gap_mm: 0.0, max_gap_mm: 0.0, min_signed_mm: 0.0, max_pen_mm: 0.0, support_tilt_deg: None, status: "disjoint".into(), worst_world_pos: [0.0; 3] }
}

/// Exact squared distance and closest 3D point on triangle `(a, b, c)` (Ericson §5.1.5).
/// Computes residual `d` in triangle-local coordinates (`ap - off`) to avoid `±10 m` cancellation.
pub(crate) fn closest_point_on_tri(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> (f32, [f32; 3]) {
    let (ab, ac, ap) = (math3::sub(b, a), math3::sub(c, a), math3::sub(p, a));
    let (d1, d2) = (math3::dot(ab, ap), math3::dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 { return (math3::dot(ap, ap), a); }
    let bp = math3::sub(p, b); let (d3, d4) = (math3::dot(ab, bp), math3::dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 { return (math3::dot(bp, bp), b); }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let off = math3::scale(ab, d1 / (d1 - d3).max(1e-20));
        let d = math3::sub(ap, off); return (math3::dot(d, d), math3::add(a, off));
    }
    let cp = math3::sub(p, c); let (d5, d6) = (math3::dot(ab, cp), math3::dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 { return (math3::dot(cp, cp), c); }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let off = math3::scale(ac, d2 / (d2 - d6).max(1e-20));
        let d = math3::sub(ap, off); return (math3::dot(d, d), math3::add(a, off));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let off = math3::scale(math3::sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20));
        let d = math3::sub(bp, off); return (math3::dot(d, d), math3::add(b, off));
    }
    let den = 1.0 / (va + vb + vc).max(1e-20);
    let off = math3::add(math3::scale(ab, vb * den), math3::scale(ac, vc * den));
    let d = math3::sub(ap, off); (math3::dot(d, d), math3::add(a, off))
}

#[inline] fn point_aabb_dist_sq(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 { (0..3).map(|k| { let d = if p[k] < lo[k] { lo[k] - p[k] } else if p[k] > hi[k] { p[k] - hi[k] } else { 0.0 }; d * d }).sum() }
#[inline] fn aabb_distance(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])) -> f32 { (0..3).map(|k| { let d = if a.1[k] < b.0[k] { b.0[k] - a.1[k] } else if b.1[k] < a.0[k] { a.0[k] - b.1[k] } else { 0.0 }; d * d }).sum::<f32>().sqrt() }
fn normalize_or_up(v: [f32; 3]) -> [f32; 3] { let l = math3::length(v); if l.is_finite() && l > 1e-6 { math3::scale(v, 1.0 / l) } else { [0.0, 1.0, 0.0] } }
fn tangent_basis(n: [f32; 3]) -> ([f32; 3], [f32; 3]) { let r = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }; let u = math3::normalize(math3::cross(r, n)); (u, math3::normalize(math3::cross(n, u))) }
#[inline] fn exceeds(v: f32, lim: f32) -> bool { !v.is_finite() || !lim.is_finite() || v > lim }
#[inline] fn below(v: f32, lim: f32) -> bool { !v.is_finite() || !lim.is_finite() || v < lim }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() { 0.0 } else { (dmath::round(v * s) / s) as f64 } }
