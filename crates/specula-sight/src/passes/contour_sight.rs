//! Multi-Angle 2D Silhouette Curvature & Inflection Sight (`contour_sight`).
//!
//! Extracts exact outer silhouette polylines from orthographic Front (`+Z`) and Side (`+X`)
//! projections of any [`AssetIR`] (or focus box) and evaluates discrete turning-angle curvature,
//! inflection counts, unintended flat-spot / spike kinks, and L/R silhouette symmetry RMS error.
//!
//! Works universally across humans, animals, trees, houses, and vehicles.
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;

use crate::geom::bounds_of_positions;

/// Structured 2D silhouette curvature & symmetry report.
#[derive(Clone, Debug, Default)]
pub struct ContourReport {
    pub stations: usize,
    pub front_sym_rms_mm: f32,
    pub front_sym_max_mm: f32,
    pub front_inflections: usize,
    pub front_max_kink_deg: f32,
    pub side_ant_inflections: usize,
    pub side_ant_max_kink_deg: f32,
    pub side_post_inflections: usize,
    pub side_post_max_kink_deg: f32,
}

impl ContourReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("stations", Json::from(self.stations)),
            ("front_sym_rms_mm", Json::from(round2(self.front_sym_rms_mm))),
            ("front_sym_max_mm", Json::from(round2(self.front_sym_max_mm))),
            ("front_inflections", Json::from(self.front_inflections)),
            ("front_max_kink_deg", Json::from(round2(self.front_max_kink_deg))),
            ("side_ant_inflections", Json::from(self.side_ant_inflections)),
            ("side_ant_max_kink_deg", Json::from(round2(self.side_ant_max_kink_deg))),
            ("side_post_inflections", Json::from(self.side_post_inflections)),
            ("side_post_max_kink_deg", Json::from(round2(self.side_post_max_kink_deg))),
        ])
    }
}

/// Evaluates Front (`X vs Y`) and Side (`Z vs Y`) outer silhouette curves at `stations` vertical
/// slices across `focus_box` (or full mesh bounds when `None`).
pub fn evaluate_contours(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    focus_box: Option<([f32; 3], [f32; 3])>,
    stations: usize,
) -> ContourReport {
    let n = stations.clamp(12, 64);
    let _ = asset;
    if posed_pos.is_empty() {
        return ContourReport::default();
    }
    let (bmin, bmax) = match focus_box {
        Some((lo, hi)) => (lo, hi),
        None => {
            let (lo, hi, _, _) = bounds_of_positions(posed_pos);
            (lo, hi)
        }
    };
    let y_span = (bmax[1] - bmin[1]).max(1e-3);
    let half_band = 0.55 * (y_span / n as f32);

    let mut front_l = Vec::with_capacity(n);
    let mut front_r = Vec::with_capacity(n);
    let mut side_ant = Vec::with_capacity(n);
    let mut side_post = Vec::with_capacity(n);

    for i in 0..n {
        let f = (i as f32 + 0.5) / n as f32;
        let y = bmin[1] + f * y_span;
        let (mut xl, mut xr) = (f32::NEG_INFINITY, f32::INFINITY);
        let (mut z_ant, mut z_post) = (f32::NEG_INFINITY, f32::INFINITY);
        for &p in posed_pos {
            if p[0] < bmin[0] || p[0] > bmax[0] || p[2] < bmin[2] || p[2] > bmax[2] {
                continue;
            }
            if (p[1] - y).abs() <= half_band {
                xl = xl.max(p[0]);
                xr = xr.min(p[0]);
                z_ant = z_ant.max(p[2]);
                z_post = z_post.min(p[2]);
            }
        }
        if xl.is_finite() && xr.is_finite() {
            front_l.push([xl * 1000.0, y * 1000.0]);
            front_r.push([xr * 1000.0, y * 1000.0]);
        }
        if z_ant.is_finite() && z_post.is_finite() {
            side_ant.push([z_ant * 1000.0, y * 1000.0]);
            side_post.push([z_post * 1000.0, y * 1000.0]);
        }
    }

    // L/R symmetry RMS error on Front outer contour.
    let mut sq = 0.0f64;
    let mut max_sym = 0.0f32;
    let mut cnt = 0u32;
    for (l, r) in front_l.iter().zip(&front_r) {
        let diff = (l[0].abs() - r[0].abs()).abs();
        sq += (diff as f64) * (diff as f64);
        max_sym = max_sym.max(diff);
        cnt += 1;
    }
    let front_sym_rms_mm = if cnt > 0 { (sq / cnt as f64).sqrt() as f32 } else { 0.0 };

    let (front_inflections, front_max_kink_deg) = analyze_polyline(&front_l);
    let (side_ant_inflections, side_ant_max_kink_deg) = analyze_polyline(&side_ant);
    let (side_post_inflections, side_post_max_kink_deg) = analyze_polyline(&side_post);

    ContourReport {
        stations: n,
        front_sym_rms_mm,
        front_sym_max_mm: max_sym,
        front_inflections,
        front_max_kink_deg,
        side_ant_inflections,
        side_ant_max_kink_deg,
        side_post_inflections,
        side_post_max_kink_deg,
    }
}

/// Counts signed-curvature inflection points (`|turn| >= 4°`) and max turning-angle kink (deg).
fn analyze_polyline(pts: &[[f32; 2]]) -> (usize, f32) {
    if pts.len() < 4 {
        return (0, 0.0);
    }
    let mut inflections = 0usize;
    let mut max_kink = 0.0f32;
    let mut prev_sign = 0i32;
    for w in pts.windows(3) {
        let ax = w[1][0] - w[0][0];
        let ay = w[1][1] - w[0][1];
        let bx = w[2][0] - w[1][0];
        let by = w[2][1] - w[1][1];
        let la = (ax * ax + ay * ay).sqrt();
        let lb = (bx * bx + by * by).sqrt();
        if la < 1e-4 || lb < 1e-4 {
            continue;
        }
        let cross = ax * by - ay * bx;
        let dot = ax * bx + ay * by;
        let ang_deg = dmath::atan2(cross, dot) * (180.0 / core::f32::consts::PI);
        max_kink = max_kink.max(ang_deg.abs());
        if ang_deg.abs() >= 4.0 {
            let s = if ang_deg > 0.0 { 1 } else { -1 };
            if prev_sign != 0 && s != prev_sign {
                inflections += 1;
            }
            prev_sign = s;
        }
    }
    (inflections, max_kink)
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 }
}
