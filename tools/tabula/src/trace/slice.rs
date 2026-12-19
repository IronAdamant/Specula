//! General 3D plane-triangle slicing, loop chaining, polar ray sampling, and harmonic fitting
//! along arbitrary 3D chains using twist-free Bishop parallel-transport frames.

use core::f64::consts::TAU;
use std::collections::BTreeMap;

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_model::vestigium::{
    bishop_frames, frame::sample_frame, BishopFrame, HarmonicProfile, ProfileSpine, SpineStation,
};

/// Polar ray resolution for cross-section extraction (every 2.5 degrees).
pub const TRACE_ANGLES: usize = 144;

/// Triangle mesh in `f64` metres ready for exact plane slicing.
#[derive(Clone, Debug, Default)]
pub struct TriMesh {
    pub positions: Vec<[f64; 3]>,
    pub tris: Vec<[u32; 3]>,
}

impl TriMesh {
    /// Flattens LOD0 geometry of any [`AssetIR`] into a single [`TriMesh`].
    pub fn from_asset_ir(asset: &AssetIR) -> Self {
        let positions: Vec<[f64; 3]> = asset
            .geometry
            .positions
            .iter()
            .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            .collect();
        let tris: Vec<[u32; 3]> = asset.geometry.indices.as_chunks::<3>().0.to_vec();
        Self { positions, tris }
    }

    /// Axis-aligned bounding box `(min, max)` in metres.
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let first = *self.positions.first()?;
        let (mut lo, mut hi) = (first, first);
        for &p in &self.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }
}

/// Summary report of tracing a 3D mesh along a spine chain.
#[derive(Clone, Debug)]
pub struct TraceReport {
    pub spine: ProfileSpine,
    pub length_m: f64,
    pub stations_requested: usize,
    pub stations_traced: usize,
    pub stations_skipped: usize,
    pub non_star_rays: usize,
    pub fit_rms_mm: f64,
    pub fit_max_mm: f64,
    /// `(order, rms_mm, max_mm)` comparison across orders 2, 4, 6, 8 so artists can pick the
    /// minimum order achieving sub-millimeter fidelity.
    pub order_sweep_mm: [(usize, f64, f64); 4],
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Slices `mesh` by the plane `(p - frame.pos) . frame.tangent = 0`, returning 2D segments in the
/// frame's `(u, v)` basis. Edge crossings are ordered canonically so shared edges match bit-for-bit.
pub fn slice_plane(mesh: &TriMesh, frame: &BishopFrame) -> Vec<[[f64; 2]; 2]> {
    let mut segs = Vec::new();
    for &[i0, i1, i2] in &mesh.tris {
        let Some(&p0) = mesh.positions.get(i0 as usize) else { continue };
        let Some(&p1) = mesh.positions.get(i1 as usize) else { continue };
        let Some(&p2) = mesh.positions.get(i2 as usize) else { continue };
        let p = [p0, p1, p2];
        let d = [
            dot3(sub3(p[0], frame.pos), frame.tangent),
            dot3(sub3(p[1], frame.pos), frame.tangent),
            dot3(sub3(p[2], frame.pos), frame.tangent),
        ];
        let above = [d[0] >= 0.0, d[1] >= 0.0, d[2] >= 0.0];
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let mut pts = [[0.0f64; 2]; 2];
        let mut count = 0usize;
        for (a, b) in [(0usize, 1usize), (1, 2), (2, 0)] {
            if above[a] != above[b] && count < 2 {
                let (pa, da, pb, db) = if (p[a][0], p[a][1], p[a][2]) <= (p[b][0], p[b][1], p[b][2])
                {
                    (p[a], d[a], p[b], d[b])
                } else {
                    (p[b], d[b], p[a], d[a])
                };
                let denom = db - da;
                let t = if denom.abs() > 1e-18 { (-da / denom).clamp(0.0, 1.0) } else { 0.5 };
                let hit = [
                    pa[0] + t * (pb[0] - pa[0]),
                    pa[1] + t * (pb[1] - pa[1]),
                    pa[2] + t * (pb[2] - pa[2]),
                ];
                let rel = sub3(hit, frame.pos);
                pts[count] = [dot3(rel, frame.u), dot3(rel, frame.v)];
                count += 1;
            }
        }
        if count == 2 {
            let dx = pts[1][0] - pts[0][0];
            let dy = pts[1][1] - pts[0][1];
            if dx * dx + dy * dy > 1e-14 {
                segs.push(pts);
            }
        }
    }
    segs
}

/// Chains unordered 2D intersection segments into closed polygon loops using deterministic
/// 1-micrometre endpoint quantization.
pub fn chain_loops(segs: &[[[f64; 2]; 2]]) -> Vec<Vec<[f64; 2]>> {
    const QUANT: f64 = 1e6;
    let key = |p: [f64; 2]| -> (i64, i64) {
        (dmath::round_f64(p[0] * QUANT) as i64, dmath::round_f64(p[1] * QUANT) as i64)
    };
    let mut adj: BTreeMap<(i64, i64), Vec<(usize, usize)>> = BTreeMap::new();
    for (si, seg) in segs.iter().enumerate() {
        let k0 = key(seg[0]);
        let k1 = key(seg[1]);
        if k0 == k1 {
            continue;
        }
        adj.entry(k0).or_default().push((si, 1));
        adj.entry(k1).or_default().push((si, 0));
    }

    let mut used = vec![false; segs.len()];
    let mut loops = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let k_start = key(segs[start][0]);
        let mut pts = vec![segs[start][0], segs[start][1]];
        let mut cur_k = key(segs[start][1]);
        let mut closed = false;

        for _ in 0..segs.len() {
            if cur_k == k_start {
                closed = true;
                break;
            }
            let next = adj.get(&cur_k).and_then(|list| {
                list.iter().copied().find(|&(si, _)| !used[si])
            });
            let Some((si, end_idx)) = next else { break };
            used[si] = true;
            let p_next = segs[si][end_idx];
            cur_k = key(p_next);
            if cur_k == k_start {
                closed = true;
                break;
            }
            pts.push(p_next);
        }
        if closed && pts.len() >= 3 {
            loops.push(pts);
        }
    }
    loops
}

fn loop_area(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    let mut sum = 0.0;
    for i in 0..n {
        sum += cross2(pts[i], pts[(i + 1) % n]);
    }
    0.5 * sum.abs()
}

fn point_in_loop(pts: &[[f64; 2]], q: [f64; 2]) -> bool {
    let mut inside = false;
    let n = pts.len();
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let cond = (a[1] > q[1]) != (b[1] > q[1]);
        if cond {
            let x_int = a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if q[0] < x_int {
                inside = !inside;
            }
        }
    }
    inside
}

/// Picks the primary cross-section loop for the spine point `(0, 0)`: prefers the largest closed
/// loop containing `(0, 0)`, falling back to the loop with highest `area / (1 + dist^2)`.
fn select_primary_loop(loops: &[Vec<[f64; 2]>]) -> Option<&[[f64; 2]]> {
    let containing = loops
        .iter()
        .filter(|lp| point_in_loop(lp, [0.0, 0.0]))
        .max_by(|a, b| loop_area(a).total_cmp(&loop_area(b)));
    if let Some(lp) = containing {
        return Some(lp.as_slice());
    }
    loops
        .iter()
        .max_by(|a, b| {
            let score = |lp: &[[f64; 2]]| {
                let area = loop_area(lp);
                let inv = 1.0 / (lp.len().max(1) as f64);
                let cx = lp.iter().map(|p| p[0]).sum::<f64>() * inv;
                let cy = lp.iter().map(|p| p[1]).sum::<f64>() * inv;
                area / (1.0 + 16.0 * (cx * cx + cy * cy))
            };
            score(a).total_cmp(&score(b))
        })
        .map(Vec::as_slice)
}

/// Samples polar `rho(theta)` at `count` uniform angles (`theta = 0` along `+u`, turning toward
/// `+v`) on a box-normalized loop. Returns `(rho, non_star_rays, missed_rays)`.
fn sample_polar_rho(norm_pts: &[[f64; 2]], count: usize) -> (Vec<f64>, usize, usize) {
    const SAME: f64 = 1e-9;
    let mut rho = vec![0.0; count];
    let (mut non_star, mut missed) = (0usize, 0usize);
    let n = norm_pts.len();
    for (j, out) in rho.iter_mut().enumerate() {
        let th = TAU * (j as f64) / (count as f64);
        let (s, c) = dmath::sin_cos_f64(th);
        let dir = [c, s];
        let mut ts = Vec::new();
        for i in 0..n {
            let a = norm_pts[i];
            let b = norm_pts[(i + 1) % n];
            let e = [b[0] - a[0], b[1] - a[1]];
            let den = cross2(dir, e);
            if den.abs() < 1e-15 {
                continue;
            }
            let t = cross2(a, e) / den;
            let u = cross2(a, dir) / den;
            if t > SAME && (-SAME..=1.0 + SAME).contains(&u) {
                ts.push(t);
            }
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < SAME);
        if let Some(&t) = ts.last() {
            *out = t;
        } else {
            missed += 1;
        }
        if ts.len() > 1 {
            non_star += 1;
        }
    }
    (rho, non_star, missed)
}

/// Traces `mesh` along `chain` into a dimensionless [`ProfileSpine`] and millimeter accuracy report.
pub fn trace_spine(
    name: &str,
    mesh: &TriMesh,
    chain: &[[f64; 3]],
    u_hint: [f64; 3],
    station_count: usize,
    order: usize,
    symmetric: bool,
) -> Result<TraceReport, String> {
    if station_count < 2 {
        return Err("trace_spine requires at least 2 stations".to_owned());
    }
    let (frames, length_m) = bishop_frames(chain, u_hint)?;
    let margin = 0.02;
    let mut stations = Vec::with_capacity(station_count);
    let mut skipped = 0usize;
    let mut non_star_rays = 0usize;

    let mut sq_sum_mm = 0.0f64;
    let mut fit_max_mm = 0.0f64;
    let sweep_orders = [2usize, 4, 6, 8];
    let mut sweep_sq = [0.0f64; 4];
    let mut sweep_max = [0.0f64; 4];

    for i in 0..station_count {
        let s = margin + (1.0 - 2.0 * margin) * (i as f64) / ((station_count - 1) as f64);
        let fr = sample_frame(&frames, s);
        let segs = slice_plane(mesh, &fr);
        let loops = chain_loops(&segs);
        let Some(lp) = select_primary_loop(&loops) else {
            skipped += 1;
            continue;
        };

        let (mut u0, mut u1) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut v0, mut v1) = (f64::INFINITY, f64::NEG_INFINITY);
        for &p in lp {
            u0 = u0.min(p[0]);
            u1 = u1.max(p[0]);
            v0 = v0.min(p[1]);
            v1 = v1.max(p[1]);
        }
        let half_u = 0.5 * (u1 - u0);
        let half_v = 0.5 * (v1 - v0);
        if half_u <= 1e-6 || half_v <= 1e-6 {
            skipped += 1;
            continue;
        }
        let uc = 0.5 * (u0 + u1);
        let vc = 0.5 * (v0 + v1);
        let norm_pts: Vec<[f64; 2]> =
            lp.iter().map(|p| [(p[0] - uc) / half_u, (p[1] - vc) / half_v]).collect();
        let (rho, ns, missed) = sample_polar_rho(&norm_pts, TRACE_ANGLES);
        if missed > TRACE_ANGLES / 4 {
            skipped += 1;
            continue;
        }
        non_star_rays += ns;

        let radius_mm = half_u.max(half_v) * 1000.0;
        let (profile, err) = HarmonicProfile::fit_polar(&rho, order, symmetric);
        let rms_mm = err.rms * radius_mm;
        let max_mm = err.max_abs * radius_mm;
        sq_sum_mm += rms_mm * rms_mm;
        fit_max_mm = fit_max_mm.max(max_mm);

        for (oi, &ord) in sweep_orders.iter().enumerate() {
            let (_, e) = HarmonicProfile::fit_polar(&rho, ord, symmetric);
            let rm = e.rms * radius_mm;
            sweep_sq[oi] += rm * rm;
            sweep_max[oi] = sweep_max[oi].max(e.max_abs * radius_mm);
        }

        stations.push(SpineStation {
            s,
            off_u: uc / length_m,
            off_v: vc / length_m,
            half_u: half_u / length_m,
            half_v: half_v / length_m,
            profile,
        });
    }

    if stations.len() < 2 {
        return Err(format!(
            "trace_spine found only {} valid closed slices along '{}' (check --axis / --chain)",
            stations.len(),
            name
        ));
    }
    let traced = stations.len();
    let inv = 1.0 / (traced as f64);
    let fit_rms_mm = (sq_sum_mm * inv).sqrt();
    let order_sweep_mm = [
        (2, (sweep_sq[0] * inv).sqrt(), sweep_max[0]),
        (4, (sweep_sq[1] * inv).sqrt(), sweep_max[1]),
        (6, (sweep_sq[2] * inv).sqrt(), sweep_max[2]),
        (8, (sweep_sq[3] * inv).sqrt(), sweep_max[3]),
    ];

    let spine = ProfileSpine {
        name: name.to_owned(),
        symmetric,
        order,
        landmarks: Vec::new(),
        stations,
    };
    spine.validate()?;
    Ok(TraceReport {
        spine,
        length_m,
        stations_requested: station_count,
        stations_traced: traced,
        stations_skipped: skipped,
        non_star_rays,
        fit_rms_mm,
        fit_max_mm,
        order_sweep_mm,
    })
}
