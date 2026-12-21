//! Fast live loop-space dynamic mesh adjustment layer (`loop_control`).
//!
//! Operates directly on finalized vertex buffers (`positions`, `normals`) using per-vertex
//! anatomical loop tags (`vert_loops`), enabling deterministic, mirror-symmetric live adjustments
//! (normal offset, cross-section radial scaling, signed `[±X_mirrored, Y, Z]` shift, and
//! Laplacian crease sharpening/smoothing) without re-subdividing the cage.
//! Convention: right-handed `+Y` up, `+Z` forward, metres; `+X` Left, `-X` Right, `X = 0` midline.

use std::collections::BTreeMap;

use specula_core::Json;

use crate::shape::canon;

const MIDLINE_EPS: f64 = 1e-6;
const LAPLACIAN_K: usize = 4;

/// Which anatomical lateral side(s) a [`LoopAdjustment`] targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoopSide {
    #[default]
    Both,
    Left,
    Right,
}

impl LoopSide {
    pub const fn as_str(self) -> &'static str {
        match self {
            LoopSide::Both => "both",
            LoopSide::Left => "left",
            LoopSide::Right => "right",
        }
    }

    pub fn from_str_tag(s: &str) -> Result<Self, String> {
        match s {
            "both" => Ok(LoopSide::Both),
            "left" => Ok(LoopSide::Left),
            "right" => Ok(LoopSide::Right),
            other => Err(format!("invalid loop side '{other}': expected 'both', 'left', or 'right'")),
        }
    }
}

/// One parametric adjustment targeting every vertex whose loop tag starts with `loop_prefix`.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopAdjustment {
    pub loop_prefix: String,
    pub side: LoopSide,
    pub normal_offset_mm: f64,
    pub radial_scale: f64,
    pub axis_shift_mm: [f64; 3],
    pub crease_sharpen: f64,
}

impl Default for LoopAdjustment {
    fn default() -> Self {
        Self {
            loop_prefix: String::new(),
            side: LoopSide::Both,
            normal_offset_mm: 0.0,
            radial_scale: 1.0,
            axis_shift_mm: [0.0; 3],
            crease_sharpen: 0.0,
        }
    }
}

impl LoopAdjustment {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("loop_prefix", Json::from(self.loop_prefix.as_str())),
            ("side", Json::from(self.side.as_str())),
            ("normal_offset_mm", Json::from(self.normal_offset_mm)),
            ("radial_scale", Json::from(self.radial_scale)),
            ("axis_shift_mm", Json::arr(self.axis_shift_mm.into_iter().map(Json::from))),
            ("crease_sharpen", Json::from(self.crease_sharpen)),
        ])
    }

    pub fn from_json(j: &Json) -> Result<Self, String> {
        if j.as_object().is_none() {
            return Err("loop adjustment must be a JSON object".to_owned());
        }
        let loop_prefix = j
            .get("loop_prefix")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("loop adjustment requires a non-empty 'loop_prefix' string")?
            .to_owned();
        let side = match j.get("side") {
            None | Some(Json::Null) => LoopSide::Both,
            Some(v) => LoopSide::from_str_tag(v.as_str().ok_or("'side' must be a string")?)?,
        };
        let finite_opt = |key: &str, default: f64| -> Result<f64, String> {
            match j.get(key) {
                None | Some(Json::Null) => Ok(default),
                Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("'{key}' must be finite")),
            }
        };
        let normal_offset_mm = finite_opt("normal_offset_mm", 0.0)?;
        let radial_scale = finite_opt("radial_scale", 1.0)?;
        if radial_scale <= 0.0 {
            return Err(format!("'radial_scale' must be > 0.0, got {radial_scale}"));
        }
        let crease_sharpen = finite_opt("crease_sharpen", 0.0)?;
        if !(-1.0..=1.0).contains(&crease_sharpen) {
            return Err(format!("'crease_sharpen' must be in -1.0..=1.0, got {crease_sharpen}"));
        }
        let axis_shift_mm = match j.get("axis_shift_mm") {
            None | Some(Json::Null) => [0.0; 3],
            Some(v) => {
                let arr = v.as_array().filter(|a| a.len() == 3).ok_or("'axis_shift_mm' must be a 3-element array")?;
                let mut out = [0.0; 3];
                for (k, item) in arr.iter().enumerate() {
                    out[k] = item.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("'axis_shift_mm[{k}]' must be finite"))?;
                }
                out
            }
        };
        Ok(Self { loop_prefix, side, normal_offset_mm, radial_scale, axis_shift_mm, crease_sharpen })
    }

    fn is_noop(&self) -> bool {
        self.loop_prefix.is_empty()
            || (self.normal_offset_mm == 0.0 && self.radial_scale == 1.0 && self.axis_shift_mm == [0.0; 3] && self.crease_sharpen == 0.0)
    }
}

/// Ordered collection of live loop-space adjustments applied sequentially to a mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoopOverrideSet {
    pub adjustments: Vec<LoopAdjustment>,
}

impl LoopOverrideSet {
    pub fn from_json(j: &Json) -> Result<Self, String> {
        let items = if let Some(arr) = j.as_array() {
            arr
        } else if let Some(v) = j.get("adjustments") {
            v.as_array().ok_or("'adjustments' must be a JSON array")?
        } else if j.as_object().is_some_and(|o| o.is_empty()) {
            return Ok(Self::default());
        } else {
            return Err("loop override set must be a JSON array or object with 'adjustments'".to_owned());
        };
        let mut adjustments = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            adjustments.push(LoopAdjustment::from_json(item).map_err(|e| format!("adjustments[{i}]: {e}"))?);
        }
        Ok(Self { adjustments })
    }

    pub fn to_json(&self) -> Json {
        Json::obj([("adjustments", Json::arr(self.adjustments.iter().map(LoopAdjustment::to_json)))])
    }

    /// Applies every adjustment sequentially to `positions` in place, returning the number of
    /// distinct vertices modified. Strictly deterministic (`BTreeMap` + IEEE f64/sqrt only).
    pub fn apply_to_mesh(
        &self,
        positions: &mut [[f32; 3]],
        normals: &[[f32; 3]],
        vert_loops: &[Option<String>],
        anatomical_scale: f64,
    ) -> usize {
        let n = positions.len().min(vert_loops.len());
        if n == 0 || self.adjustments.is_empty() || !anatomical_scale.is_finite() || anatomical_scale <= 0.0 {
            return 0;
        }
        let scale_m = 0.001 * anatomical_scale;
        let mut touched = vec![false; n];
        for adj in &self.adjustments {
            if adj.is_noop() { continue; }
            let prefix = adj.loop_prefix.strip_prefix("loop::").unwrap_or(&adj.loop_prefix);
            let (mut left, mut right, mut mid) = (Vec::new(), Vec::new(), Vec::new());
            for (i, tag_opt) in vert_loops.iter().enumerate().take(n) {
                let Some(raw) = tag_opt.as_deref() else { continue };
                if !raw.strip_prefix("loop::").unwrap_or(raw).starts_with(prefix) { continue; }
                let x = f64::from(positions[i][0]);
                match adj.side {
                    LoopSide::Left if x > MIDLINE_EPS => left.push(i),
                    LoopSide::Right if x < -MIDLINE_EPS => right.push(i),
                    LoopSide::Both if x > MIDLINE_EPS => left.push(i),
                    LoopSide::Both if x < -MIDLINE_EPS => right.push(i),
                    LoopSide::Both => mid.push(i),
                    _ => {}
                }
            }
            if adj.side == LoopSide::Both && mid.is_empty() && !left.is_empty() && !right.is_empty() {
                apply_group(positions, normals, &left, adj, scale_m, false, false, &mut touched);
                apply_group(positions, normals, &right, adj, scale_m, true, false, &mut touched);
            } else {
                let mut all = [left, mid, right].concat();
                all.sort_unstable();
                if !all.is_empty() {
                    apply_group(positions, normals, &all, adj, scale_m, adj.side == LoopSide::Right, adj.side == LoopSide::Both, &mut touched);
                }
            }
        }
        touched.iter().filter(|&&b| b).count()
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_group(
    positions: &mut [[f32; 3]],
    normals: &[[f32; 3]],
    indices: &[usize],
    adj: &LoopAdjustment,
    scale_m: f64,
    mirror_canon: bool,
    pin_midline: bool,
    touched: &mut [bool],
) {
    let (m, sx_mir) = (indices.len(), if mirror_canon { -1.0 } else { 1.0 });
    let (mut work, mut nrms, mut is_mid, mut orig_x) = (Vec::with_capacity(m), Vec::with_capacity(m), Vec::with_capacity(m), Vec::with_capacity(m));
    for &vi in indices {
        let (p, n) = (positions[vi], normals.get(vi).copied().unwrap_or([0.0; 3]));
        let ox = f64::from(p[0]);
        orig_x.push(ox);
        is_mid.push(pin_midline && ox.abs() <= MIDLINE_EPS);
        work.push([ox * sx_mir, f64::from(p[1]), f64::from(p[2])]);
        let nv = [f64::from(n[0]) * sx_mir, f64::from(n[1]), f64::from(n[2])];
        let nl = (nv[0] * nv[0] + nv[1] * nv[1] + nv[2] * nv[2]).sqrt();
        nrms.push(if nl > 1e-12 && nl.is_finite() { [nv[0] / nl, nv[1] / nl, nv[2] / nl] } else { [0.0; 3] });
    }
    let canon_order: Vec<usize> = work
        .iter()
        .enumerate()
        .map(|(li, p)| ((p[0].abs().to_bits(), (p[1] + 0.0).to_bits(), (p[2] + 0.0).to_bits(), li), li))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect();

    if (adj.radial_scale - 1.0).abs() > 0.0 {
        let inv_m = 1.0 / m as f64;
        let (mut cxp, mut cxn, mut cy, mut cz) = (0.0, 0.0, 0.0, 0.0);
        for &k in &canon_order {
            if work[k][0] >= 0.0 { cxp += work[k][0]; } else { cxn += work[k][0]; }
            cy += work[k][1];
            cz += work[k][2];
        }
        let mut c = [(cxp + cxn) * inv_m, cy * inv_m, cz * inv_m];
        if pin_midline && c[0].abs() < 1e-12 { c[0] = 0.0; }
        let (axis, ds) = (cross_section_axis(&nrms, &canon_order), adj.radial_scale - 1.0);
        for (k, p) in work.iter_mut().enumerate() {
            let d = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
            let dp = match axis {
                Some(a) => { let pr = d[0] * a[0] + d[1] * a[1] + d[2] * a[2]; [d[0] - a[0] * pr, d[1] - a[1] * pr, d[2] - a[2] * pr] }
                None => d,
            };
            for j in 0..3 { p[j] += dp[j] * ds; }
            if is_mid[k] { p[0] = 0.0; }
        }
    }

    let (n_dist, shift) = (adj.normal_offset_mm * scale_m, adj.axis_shift_mm.map(|v| v * scale_m));
    for (k, p) in work.iter_mut().enumerate() {
        if n_dist != 0.0 { for j in 0..3 { p[j] += nrms[k][j] * n_dist; } }
        let x_sign = if is_mid[k] { 0.0 } else if mirror_canon || orig_x[k] >= -MIDLINE_EPS { 1.0 } else { -1.0 };
        p[0] += x_sign * shift[0];
        p[1] += shift[1];
        p[2] += shift[2];
        if is_mid[k] { p[0] = 0.0; }
    }

    let w_lap = adj.crease_sharpen.clamp(-1.0, 1.0);
    if w_lap != 0.0 && m >= 2 {
        let (snap, k_nbr) = (work.clone(), LAPLACIAN_K.min(m - 1));
        let mut dists = Vec::with_capacity(m - 1);
        for (i, dst) in work.iter_mut().enumerate() {
            let pi = snap[i];
            dists.clear();
            for (j, &pj) in snap.iter().enumerate() {
                if j == i { continue; }
                let (dx, dy, dz) = (pj[0] - pi[0], pj[1] - pi[1], pj[2] - pi[2]);
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 > 1e-18 { dists.push((d2, j)); }
            }
            if dists.is_empty() { continue; }
            dists.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let cutoff = dists[(k_nbr - 1).min(dists.len() - 1)].0 * (1.0 + 1e-5);
            let (mut sum, mut cnt) = ([0.0; 3], 0usize);
            for &(d2, j) in &dists {
                if d2 > cutoff { break; }
                for a in 0..3 { sum[a] += snap[j][a]; }
                cnt += 1;
            }
            if cnt > 0 {
                let (inv, f) = (1.0 / cnt as f64, 0.5 * w_lap);
                for a in 0..3 { dst[a] = pi[a] + f * (pi[a] - sum[a] * inv); }
                if is_mid[i] { dst[0] = 0.0; }
            }
        }
    }

    for (k, &vi) in indices.iter().enumerate() {
        positions[vi] = canon([(work[k][0] * sx_mir) as f32, work[k][1] as f32, work[k][2] as f32]);
        touched[vi] = true;
    }
}

fn cross_section_axis(nrms: &[[f64; 3]], order: &[usize]) -> Option<[f64; 3]> {
    let inv = 1.0 / order.len().max(1) as f64;
    let (mut mean, mut mat) = ([0.0; 3], [[0.0; 3]; 3]);
    for &i in order {
        for a in 0..3 {
            mean[a] += nrms[i][a] * inv;
            for b in 0..3 { mat[a][b] += nrms[i][a] * nrms[i][b] * inv; }
        }
    }
    let ml = (mean[0] * mean[0] + mean[1] * mean[1] + mean[2] * mean[2]).sqrt();
    if ml > 0.75 { return Some([mean[0] / ml, mean[1] / ml, mean[2] / ml]); }
    let (ev, vecs) = jacobi_sym3(mat);
    let min_i = (0..3).min_by(|&a, &b| ev[a].total_cmp(&ev[b])).unwrap_or(0);
    let max_i = (0..3).max_by(|&a, &b| ev[a].total_cmp(&ev[b])).unwrap_or(0);
    (ev[max_i] > 1e-12 && ev[min_i] < 0.35 * ev[max_i]).then(|| [vecs[0][min_i], vecs[1][min_i], vecs[2][min_i]])
}

fn jacobi_sym3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..10 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let apq = a[p][q];
            if apq.abs() < 1e-15 { continue; }
            let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
            let (c, s) = (1.0 / (1.0 + t * t).sqrt(), t / (1.0 + t * t).sqrt());
            a[p][p] -= t * apq;
            a[q][q] += t * apq;
            a[p][q] = 0.0;
            a[q][p] = 0.0;
            let r = 3 - p - q;
            let (arp, arq) = (a[r][p], a[r][q]);
            a[r][p] = c * arp - s * arq;
            a[p][r] = a[r][p];
            a[r][q] = s * arp + c * arq;
            a[q][r] = a[r][q];
            for row in &mut v {
                let (vp, vq) = (row[p], row[q]);
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_and_validation() {
        let set = LoopOverrideSet {
            adjustments: vec![
                LoopAdjustment { loop_prefix: "face.mouth_commissure".into(), side: LoopSide::Both, normal_offset_mm: 1.5, radial_scale: 1.1, axis_shift_mm: [2.0, -0.5, 0.75], crease_sharpen: 0.35 },
                LoopAdjustment { loop_prefix: "hand.index_pip".into(), side: LoopSide::Left, normal_offset_mm: -0.5, radial_scale: 0.92, axis_shift_mm: [0.0, 1.0, 0.0], crease_sharpen: -0.25 },
            ],
        };
        assert_eq!(LoopOverrideSet::from_json(&set.to_json()).unwrap(), set);
        let bare = LoopOverrideSet::from_json(&Json::parse(r#"[{"loop_prefix":"face.nose","normal_offset_mm":2.0}]"#).unwrap()).unwrap();
        assert_eq!((bare.adjustments.len(), bare.adjustments[0].side, bare.adjustments[0].radial_scale), (1, LoopSide::Both, 1.0));
        for bad in [r#"[{"loop_prefix":""}]"#, r#"[{"loop_prefix":"a","side":"mid"}]"#, r#"[{"loop_prefix":"a","radial_scale":0.0}]"#, r#"[{"loop_prefix":"a","crease_sharpen":1.5}]"#] {
            assert!(LoopOverrideSet::from_json(&Json::parse(bad).unwrap()).is_err());
        }
    }

    #[test]
    fn bilateral_both_mirrors_x_identically_and_is_deterministic() {
        let base_pos = vec![
            [0.21, 0.80, 0.00], [0.20, 0.80, 0.01], [0.19, 0.80, 0.00], [0.20, 0.80, -0.01],
            [-0.21, 0.80, 0.00], [-0.20, 0.80, 0.01], [-0.19, 0.80, 0.00], [-0.20, 0.80, -0.01],
            [0.02, 1.50, 0.10], [0.00, 1.50, 0.11], [-0.02, 1.50, 0.10],
        ];
        let normals = vec![
            [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0],
            [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0],
            [0.3, 0.0, 0.9539392], [0.0, 0.0, 1.0], [-0.3, 0.0, 0.9539392],
        ];
        let mut loops = vec![Some("hand.index_pip".to_owned()); 8];
        loops.extend([Some("face.mouth_upper_lip".to_owned()), Some("face.mouth_upper_lip".to_owned()), Some("face.mouth_upper_lip".to_owned())]);
        let set = LoopOverrideSet {
            adjustments: vec![
                LoopAdjustment { loop_prefix: "hand.index".into(), side: LoopSide::Both, normal_offset_mm: 1.0, radial_scale: 1.5, axis_shift_mm: [2.0, 3.0, -1.0], crease_sharpen: 0.4 },
                LoopAdjustment { loop_prefix: "face.mouth_upper_lip".into(), side: LoopSide::Both, normal_offset_mm: 2.0, radial_scale: 1.2, axis_shift_mm: [1.5, 0.5, 1.0], crease_sharpen: -0.5 },
            ],
        };
        let (mut p1, mut p2) = (base_pos.clone(), base_pos);
        assert_eq!((set.apply_to_mesh(&mut p1, &normals, &loops, 1.0), set.apply_to_mesh(&mut p2, &normals, &loops, 1.0)), (11, 11));
        for (a, b) in p1.iter().zip(&p2) { assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits)); }
        for k in 0..4 {
            assert!((p1[k][0] + p1[k + 4][0]).abs() < 1e-6);
            assert_eq!((p1[k][1].to_bits(), p1[k][2].to_bits()), (p1[k + 4][1].to_bits(), p1[k + 4][2].to_bits()));
        }
        assert_eq!(p1[9][0], 0.0);
        assert!((p1[8][0] + p1[10][0]).abs() < 1e-6 && (p1[8][2] - p1[10][2]).abs() < 1e-6);
    }

    #[test]
    fn radial_scaling_and_side_isolation() {
        let mut pos = vec![
            [0.02, 0.0, 0.0], [0.0, 0.0, 0.02], [-0.02, 0.0, 0.0], [0.0, 0.0, -0.02],
            [0.02, 0.1, 0.0], [0.0, 0.1, 0.02], [-0.02, 0.1, 0.0], [0.0, 0.1, -0.02],
        ];
        let nrm = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]].repeat(2);
        let loops = vec![Some("limb.forearm".to_owned()); 8];
        let set = LoopOverrideSet { adjustments: vec![LoopAdjustment { loop_prefix: "limb.forearm".into(), radial_scale: 1.5, ..Default::default() }] };
        assert_eq!(set.apply_to_mesh(&mut pos, &nrm, &loops, 1.0), 8);
        for (i, p) in pos.iter().enumerate() {
            assert!((p[1] - if i < 4 { 0.0 } else { 0.1 }).abs() < 1e-6);
            assert!(((p[0] * p[0] + p[2] * p[2]).sqrt() - 0.03).abs() < 1e-5);
        }
        let mut ear_p = vec![[0.10, 1.0, 0.0], [-0.10, 1.0, 0.0]];
        let ear_n = vec![[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]];
        let ear_l = vec![Some("face.ear".to_owned()); 2];
        let left_only = LoopOverrideSet { adjustments: vec![LoopAdjustment { loop_prefix: "face.ear".into(), side: LoopSide::Left, normal_offset_mm: 5.0, ..Default::default() }] };
        assert_eq!(left_only.apply_to_mesh(&mut ear_p, &ear_n, &ear_l, 1.0), 1);
        assert!((ear_p[0][0] - 0.105).abs() < 1e-6 && ear_p[1][0] == -0.10);
    }
}
