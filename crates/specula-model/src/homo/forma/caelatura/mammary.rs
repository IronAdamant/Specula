#![forbid(unsafe_code)]
//! Post-subdivision 3D gravity-draped teardrop mammary relief (`caelatura::mammary`, `DISC-B3`).
//!
//! Decouples female bust anatomy from `truncus`'s single-valued horizontal polar slices `r(theta, y)`
//! and `half_body`'s single-column (`c = 2`) horizontal cone:
//! 1. Locally relaxes the coarse `c = 2` subdivision cone ridge over the anterior breast patch via
//!    volume-preserving Taubin pairs while keeping the sternal valley (`|x| <= 16 mm`) pinned.
//! 2. Applies a 3D gravity-draped teardrop displacement `Delta p(u, v) = h(u, v) * n_rib + d_pt(u, v) * e_y`:
//!    - Smooth concave-to-convex upper-pole ramp from the 2nd–3rd rib (`v in [0, 0.58]`),
//!    - Peak projection near `v_apex ~ 0.63` (`nipple_y = chest_y - 16 mm * s`, aligned 1:1 with
//!      `atlas_bake/layers.rs`),
//!    - Rounded fuller medial/lower/lower-lateral hemisphere (`v in [0.58, 0.95]`) rolling softly
//!      downward (`d_pt < 0`) over a C2 inframammary fold (IMF) tuck at `v = 1.0`,
//!    - Natural sternal cleavage valley pinned to ribcage periosteum + delicate 3D areola/papilla.

use specula_corpus::Sex;

use super::fairness_cage::smootherstep;
use super::{add, scale, MorphedSkeleton};
use crate::dmath;
use crate::shape::{canon, Shape};

#[inline]
fn sq(x: f64) -> f64 { x * x }

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

fn compute_normals(pos: &[[f64; 3]], tris: &[[u32; 3]]) -> Vec<[f64; 3]> {
    let nv = pos.len();
    let mut acc = vec![[0.0f64; 3]; nv];
    for &t in tris {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        let ab = [pos[b][0] - pos[a][0], pos[b][1] - pos[a][1], pos[b][2] - pos[a][2]];
        let ac = [pos[c][0] - pos[a][0], pos[c][1] - pos[a][1], pos[c][2] - pos[a][2]];
        let fnrm = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            acc[idx] = add(acc[idx], fnrm);
        }
    }
    acc.into_iter()
        .map(|n| {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 1e-12 { scale(n, 1.0 / l) } else { [0.0, 0.0, 1.0] }
        })
        .collect()
}

/// Applies 3D gravity-draped teardrop mammary relief onto post-subdivision female `shape`.
/// Leaves `muscle == 0.0` ANSUR II corpus baselines bit-for-bit untouched.
pub(super) fn apply_female_mammary_shape(
    shape: &mut Shape,
    sk: &MorphedSkeleton,
    muscle: f64,
    corpus_body: &specula_corpus::Body,
) {
    if corpus_body.sex() != Sex::Female || muscle <= 1e-4 || shape.positions.is_empty() {
        return;
    }
    // Ramp to full anatomical teardrop fidelity by `muscle >= 0.16` so slender low-muscle females
    // (`Lyra`, `muscle = 0.25`) receive the same non-conical teardrop silhouette as athletic builds.
    let w_stage = smootherstep(0.0, 0.16, muscle.clamp(0.0, 1.0));
    let torso_h = (sk.neck[1] - sk.pelvis[1]).max(0.25);
    let s = (torso_h / 0.57).clamp(0.45, 1.80);
    let sh_x = sk.shoulder[0].abs().max(0.14 * s);

    // Synchronized 1:1 with `atlas_bake/layers.rs::BodyAnatomy::new` (`is_female = true`).
    let nip_x = (0.095 * s).clamp(sh_x * 0.46, sh_x * 0.56);
    let span_wc = (sk.chest[1] - sk.waist[1]).max(0.088 * s);
    let imf_y0 = (sk.chest[1] - 0.065 * s).clamp(sk.waist[1] + 0.48 * span_wc, sk.chest[1] - 0.028 * s);
    let clav_t = ((nip_x - 0.018 * s) / (sh_x * 0.88 - 0.018 * s).max(0.05 * s)).clamp(0.0, 1.0);
    let clav_y = (sk.neck[1] - 0.040 * torso_h)
        + clav_t * (sk.shoulder[1] + 0.018 * s - (sk.neck[1] - 0.040 * torso_h));
    let top_y = (clav_y - 0.012 * s).max(sk.chest[1] + 0.060 * s);
    let nip_y = sk.chest[1] - 0.016 * s;

    let build_f = ((corpus_body.build().clamp(-2.0, 2.5) + 1.10) / 2.30).clamp(0.0, 1.0);
    let chest_tr = corpus_body.trait_value("chest").unwrap_or(0.0).clamp(-2.0, 2.0);
    let age_pt = smootherstep(24.0, 56.0, corpus_body.age().clamp(17.0, 65.0));
    let fullness = (0.84 + 0.32 * build_f + 0.10 * chest_tr).clamp(0.64, 1.36);

    let nv = shape.positions.len();
    let mut pos: Vec<[f64; 3]> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let nrms0 = compute_normals(&pos, &shape.tris);

    // Step 1: 8 localized volume-preserving Taubin pairs (`[0.36, -0.376]`) strictly across the
    // anterior mammary dome (`|x| > 18 mm`) to de-cone the single-column `c = 2` cage ridge.
    let rx_med = (nip_x - 0.016 * s).max(0.036 * s);
    let rx_lat = (0.32 * sh_x + 0.020 * s).max(0.052 * s);
    let mut w_decone = vec![0.0f64; nv];
    let mut any_dc = false;
    for (vi, &p) in pos.iter().enumerate() {
        let ax = p[0].abs();
        if p[1] < imf_y0 - 0.024 * s || p[1] > top_y + 0.012 * s || ax <= 0.018 * s || ax > nip_x + rx_lat * 1.10 || nrms0[vi][2] <= 0.22 {
            continue;
        }
        let u = if ax < nip_x { (ax - nip_x) / rx_med } else { (ax - nip_x) / rx_lat };
        let y_imf_u = imf_y0 + (0.020 * u * u + 0.008 * sq(u.max(0.0))) * s;
        let v = (top_y - p[1]) / (top_y - y_imf_u).max(0.08 * s);
        if (-0.05..=1.12).contains(&v) && u.abs() <= 1.05 {
            let wu = 1.0 - smootherstep(0.65, 1.05, u.abs());
            let wv = smootherstep(-0.05, 0.22, v) * (1.0 - smootherstep(0.84, 1.12, v));
            let wn = smootherstep(0.22, 0.55, nrms0[vi][2]);
            let w = (wu * wv * wn * w_stage).clamp(0.0, 1.0);
            if w > 1e-4 { w_decone[vi] = w; any_dc = true; }
        }
    }
    if any_dc {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for &t in &shape.tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a < nv && b < nv && c < nv && (w_decone[a] > 0.0 || w_decone[b] > 0.0 || w_decone[c] > 0.0) {
                for (u, v) in [(a, b), (b, c), (c, a)] { adj[u].push(v); adj[v].push(u); }
            }
        }
        for nb in &mut adj { if !nb.is_empty() { nb.sort_unstable(); nb.dedup(); } }
        let mut nxt = pos.clone();
        for _ in 0..8 {
            for step in [0.36f64, -0.376f64] {
                for (vi, dst) in nxt.iter_mut().enumerate() {
                    let w = w_decone[vi];
                    if w <= 1e-4 || adj[vi].is_empty() { *dst = pos[vi]; continue; }
                    let p = pos[vi];
                    let (mut sum, mut ws) = ([0.0f64; 3], 0.0f64);
                    for &ni in &adj[vi] {
                        let q = pos[ni];
                        let ew = 1.0 / (sq(q[0] - p[0]) + sq(q[1] - p[1]) + sq(q[2] - p[2])).sqrt().max(1e-4);
                        sum = add(sum, scale(q, ew));
                        ws += ew;
                    }
                    let avg = scale(sum, 1.0 / ws.max(1e-12));
                    *dst = add(p, scale([avg[0] - p[0], avg[1] - p[1], avg[2] - p[2]], step * w));
                }
                pos.copy_from_slice(&nxt);
            }
        }
    }

    // Step 2: 3D gravity-draped teardrop relief `h(u, v) * n_rib + d_pt(u, v) * e_y` + 3D areola/papilla.
    let nrms = compute_normals(&pos, &shape.tris);
    for (vi, slot) in pos.iter_mut().enumerate() {
        let p = *slot;
        let ax = p[0].abs();
        let sg = if p[0] >= 0.0 { 1.0 } else { -1.0 };
        if p[1] < imf_y0 - 0.032 * s || p[1] > top_y + 0.015 * s || ax <= 0.015 * s || ax > nip_x + rx_lat * 1.15 {
            continue;
        }
        let n = nrms[vi];
        let front = smootherstep(0.18, 0.56, n[2]);
        if front <= 1e-4 {
            continue;
        }
        // Sternal cleavage valley (`|x| <= 16 mm`) pinned cleanly to ribcage periosteum.
        let w_stern = smootherstep(0.016 * s, 0.044 * s, ax);
        let u = if ax < nip_x { (ax - nip_x) / rx_med } else { (ax - nip_x) / rx_lat };
        if u.abs() >= 1.15 {
            continue;
        }
        let y_imf_u = imf_y0 + (0.022 * u * u + 0.008 * sq(u.max(0.0))) * s;
        let v = (top_y - p[1]) / (top_y - y_imf_u).max(0.08 * s);
        if !(-0.04..=1.18).contains(&v) {
            continue;
        }

        // Smooth horizontal super-hemisphere dome (slightly fuller on the outer-lower quadrant `u > 0`).
        let u_eff = (u - 0.07 * smootherstep(0.45, 0.90, v)).clamp(-1.15, 1.15);
        let dome_u = sq((1.0 - sq(u_eff / 1.04)).max(0.0)) * w_stern;

        // Asymmetric teardrop vertical profile:
        // - Gentle upper-pole concave-to-convex ski-slope (`v in [0, 0.58]`, de-coning `v ~ 0.38`),
        // - Rounded fuller lower hemisphere (`v in [0.58, 0.94]`),
        // - C2 inframammary fold (IMF) tuck at `v = 1.01`.
        let upper_decone = -0.0022 * s * gauss(v, 0.36, 0.14) * gauss(u, 0.0, 0.42);
        let lower_belly = 0.0064 * s * fullness * smootherstep(0.16, 0.64, v) * (1.0 - smootherstep(0.76, 1.02, v));
        let lower_pole_round = 0.0032 * s * fullness * gauss(v, 0.80, 0.13);
        let imf_tuck = -0.0024 * s * fullness * gauss(v, 1.01, 0.082) * (1.0 - smootherstep(0.72, 1.02, u.abs()));
        let h_uv = (upper_decone + lower_belly + lower_pole_round + imf_tuck) * dome_u * front;

        // Smooth thoracic rib normal `n_rib` (outward `+Z` + gentle lateral `+X` flare on outer lobe).
        let lat_flare = 0.32 * u.clamp(-0.25, 0.85);
        let inv_nr = 1.0 / (lat_flare * lat_flare + 1.0).sqrt();
        let n_rib = [sg * lat_flare * inv_nr, 0.0, inv_nr];

        // Downward gravity ptosis drape `d_pt(u, v) < 0` rolling convexly over the anchored IMF.
        let drape_s = dmath::sin_f64(dmath::PI * smootherstep(0.16, 0.98, v));
        let d_pt = -(0.0065 + 0.0042 * age_pt) * s * fullness * drape_s * drape_s * dome_u * front;

        let mut moved = [
            p[0] + n_rib[0] * h_uv * w_stage,
            p[1] + d_pt * w_stage,
            p[2] + n_rib[2] * h_uv * w_stage,
        ];

        // Delicate 3D areola cushion & papilla evaluated at the draped `(ax, moved[1])` coordinate
        // so it aligns dead-center with `atlas_bake/layers.rs`'s `(nipple_x, nipple_y)`.
        let nip_front = smootherstep(0.28, 0.65, n[2]);
        if nip_front > 1e-4 {
            let r2 = sq(ax - nip_x) + sq(moved[1] - nip_y);
            let areola = dmath::exp_f64(-0.5 * r2 / sq(0.0135 * s));
            let papilla = dmath::exp_f64(-0.5 * r2 / sq(0.0042 * s));
            let dh_nip = (0.00050 * areola + 0.00078 * papilla) * s * nip_front * w_stage;
            moved = add(moved, scale(n, dh_nip));
        }
        if p[0].abs() < 1e-5 {
            moved[0] = 0.0;
        }
        *slot = moved;
    }

    for (dst, src) in shape.positions.iter_mut().zip(pos) {
        *dst = canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
}

#[cfg(test)]
mod tests {
    use specula_corpus::{Body, Sex};
    use crate::homo::{self, forma::{build_staged, BodyStyleOverrides, HeadLandmarks, Relief}, Homo};

    #[test]
    fn female_teardrop_bust_has_gravity_drape_cleavage_and_no_male_v_taper() {
        let body = Body::with_build(Sex::Female, 1.66, -0.25).unwrap().with_age(26.0).unwrap();
        let man = Homo::new(&body, &homo::SHAPING);
        let s_base = BodyStyleOverrides { head_detail: true, muscle: 0.0, ..Default::default() };
        let mut s_ath = s_base.clone();
        s_ath.muscle = 0.55;
        let lm0 = HeadLandmarks::of_overrides(&man, &s_base.head_style.face).unwrap();
        let lm1 = HeadLandmarks::of_overrides(&man, &s_ath.head_style.face).unwrap();
        let b0 = build_staged(&man, lm0, 1, &s_base, Relief::On).unwrap();
        let b1 = build_staged(&man, lm1, 1, &s_ath, Relief::On).unwrap();

        let bpos = |name: &str| b1.rig.bones.iter().find(|jb| jb.name == name).unwrap().head;
        let y_chest = bpos("chest")[1];
        let torso_h = (bpos("neck")[1] - bpos("hips")[1]).max(0.25);
        let sc = (torso_h / 0.57).clamp(0.45, 1.80);
        let sh_x = bpos("upperarm_l")[0].abs().max(0.14 * sc);
        let nip_x = (0.095f32 * sc).clamp(sh_x * 0.46, sh_x * 0.56);

        // 1. `half_body.rs:1223` fix: female upper-latissimus/ribcage half-width just below chest
        //    must NOT flare out by +25..34 mm of male V-taper when `muscle = 0.55`.
        let max_x = |b: &crate::homo::forma::BuiltBody| {
            b.body.positions.iter().filter(|p| (p[1] - (y_chest - 0.045 * sc)).abs() <= 0.018 * sc && p[0].abs() <= sh_x * 0.95).map(|p| p[0].abs()).fold(0.0f32, f32::max)
        };
        assert!((max_x(&b1) - max_x(&b0)).abs() <= 0.008 * sc, "female ribcage flared into male V-taper: m0={:.4} m55={:.4}", max_x(&b0), max_x(&b1));

        // 2. Teardrop apex sits BELOW `sk.chest[1]` (gravity drape) with deep sternal cleavage valley.
        let (mut apex_y, mut apex_z, mut stern_z) = (y_chest, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for p in &b1.body.positions {
            if (p[0] - nip_x).abs() <= 0.012 * sc && (p[1] - y_chest).abs() <= 0.065 * sc && p[2] > apex_z {
                apex_z = p[2];
                apex_y = p[1];
            }
            if p[0].abs() <= 0.008 * sc && (p[1] - (y_chest - 0.016 * sc)).abs() <= 0.018 * sc {
                stern_z = stern_z.max(p[2]);
            }
        }
        assert!(apex_y < y_chest - 0.008 * sc, "bust apex did not gravity-drape below chest_y: apex_y={apex_y:.4} chest_y={y_chest:.4}");
        assert!(apex_z - stern_z >= 0.022 * sc, "missing sternal cleavage valley: apex_z={apex_z:.4} stern_z={stern_z:.4}");
    }
}
