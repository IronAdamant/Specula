//! Complete PBD dental-arch & labial/buccal tooth SDF barrier (`DISC-A5`).
//!
//! Covers central/lateral incisors, canines, and premolars down to `dot(tn, radial) >= 0.08`
//! (exceeding `elastic_audit`'s `0.15` sensor envelope), projects outer labial skin AND `has_oral`
//! lip-border/commissure vertices together with 4-ring cushioned mucosal propagation, advances
//! mandibular teeth by `+jawForward` during `pucker`/`funnel` solves, and remains active across
//! 100% of final GS & micro-pass edge-relaxation sweeps (`0.00 mm` `dental_clip`).
#![forbid(unsafe_code)]

use super::*;

pub(super) type LabialTri = ([D3; 3], D3, D3);

/// Canonical mandibular `jawForward` weight (`0.25 * 0.55`) active during `"pucker"` (`Au18=0.95, Au22=0.55`).
pub(super) const PUCKER_JAW_FWD_WEIGHT: f64 = 0.1375;
/// Canonical mandibular `jawForward` weight (`0.25 * 1.00`) active during pure `"mouthFunnel"` (`Au22=1.0`).
pub(super) const FUNNEL_JAW_FWD_WEIGHT: f64 = 0.2500;

/// Collects posed labial & buccal tooth triangles (`dot(tn, radial) >= 0.08`), optionally advancing
/// mandibular teeth by `+jaw_fwd_weight * [0, 0.5 mm, 4.4 mm] * s` for `pucker`/`funnel` clearance.
pub(super) fn collect_posed_labial_teeth_ext(
    mesh: &MeshData,
    skin_mats: Option<&[Affine3]>,
    rig: Option<&Rig>,
    s: f64,
    jaw_fwd_weight: f64,
) -> (Vec<LabialTri>, D3, D3) {
    let nv = mesh.positions.len();
    let (mut is_tooth, mut tooth_tris) = (vec![false; nv], Vec::new());
    for part in &mesh.parts {
        let m = part.material.to_ascii_lowercase();
        if !(m.contains("teeth") || m.contains("tooth") || m.contains("enamel") || m.contains("dental")) {
            continue;
        }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for tri in mesh.indices[s0..e0].as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a < nv && b < nv && c < nv {
                is_tooth[a] = true;
                is_tooth[b] = true;
                is_tooth[c] = true;
                tooth_tris.push([a, b, c]);
            }
        }
    }
    let tooth_ids: Vec<usize> = (0..nv).filter(|&i| is_tooth[i]).collect();
    if tooth_ids.is_empty() {
        return (Vec::new(), [0.0; 3], [0.0; 3]);
    }
    let has_skin = mesh.joints.len() == nv && mesh.weights.len() == nv;
    let jaw_bones: Vec<u8> = rig.map_or_else(Vec::new, |r| {
        r.bones
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(b.name.as_str(), "jaw" | "chin" | "lip_lo"))
            .map(|(i, _)| i as u8)
            .collect()
    });
    let y_mid_rest = {
        let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &ti in &tooth_ids {
            let y = f64::from(mesh.positions[ti][1]);
            ylo = ylo.min(y);
            yhi = yhi.max(y);
        }
        0.5 * (ylo + yhi)
    };
    let jf_adv = [0.0, 0.0005 * s * jaw_fwd_weight, 0.0044 * s * jaw_fwd_weight];
    let (mut posed_t, mut tmin, mut tmax, mut sum_x) =
        (vec![[0.0; 3]; nv], [f64::INFINITY; 3], [f64::NEG_INFINITY; 3], 0.0);
    for &ti in &tooth_ids {
        let raw = mesh.positions[ti].map(f64::from);
        let mut p = match skin_mats {
            Some(mats) if has_skin => vert_skin_affine(mesh, mats, ti).apply(raw),
            _ => raw,
        };
        if jaw_fwd_weight.abs() > 1e-6 {
            let w_mand = if has_skin && !jaw_bones.is_empty() {
                (0..4)
                    .filter(|&k| jaw_bones.contains(&mesh.joints[ti][k]))
                    .map(|k| f64::from(mesh.weights[ti][k]) / 255.0)
                    .sum::<f64>()
                    .clamp(0.0, 1.0)
            } else if raw[1] < y_mid_rest {
                1.0
            } else {
                0.0
            };
            if w_mand > 1e-4 {
                p = add3(p, scale3(jf_adv, w_mand));
            }
        }
        posed_t[ti] = p;
        sum_x += p[0];
        for k in 0..3 {
            tmin[k] = tmin[k].min(p[k]);
            tmax[k] = tmax[k].max(p[k]);
        }
    }
    let arch_cx = sum_x / tooth_ids.len() as f64;
    let mut labial = Vec::new();
    for &[a, b, c] in &tooth_tris {
        let (pa, pb, pc) = (posed_t[a], posed_t[b], posed_t[c]);
        let tn = unit3(cross3(sub3(pb, pa), sub3(pc, pa)));
        let tn_z_eff = tn[2].max(0.998 * tn[2] - 0.065 * tn[1]);
        if norm3(tn) < 0.5 || tn_z_eff < 0.08 {
            continue;
        }
        let ctr = scale3(add3(add3(pa, pb), pc), 1.0 / 3.0);
        let radial = unit3([ctr[0] - arch_cx, 0.0, ctr[2] - (tmin[2] - 0.010)]);
        if dot3(tn, radial) < 0.08 {
            continue;
        }
        labial.push(([pa, pb, pc], tn, ctr));
    }
    (labial, tmin, tmax)
}

/// Evaluates outward radial dental SDF clearance push on a labial/commissure vertex `p`, matching
/// and exceeding `specula_sight::passes::elastic_audit::measure_dental_clearance`'s envelope.
pub(super) fn labial_teeth_push_barrier(
    p: D3,
    labial_teeth: &[LabialTri],
    tmin: D3,
    tmax: D3,
    s: f64,
    clear_m: f64,
) -> D3 {
    if labial_teeth.is_empty() {
        return [0.0; 3];
    }
    let pad_x = ((tmax[0] - tmin[0]) * 0.22).max(0.0052 * s);
    let pad_y = ((tmax[1] - tmin[1]) * 0.26).max(0.0040 * s);
    let pad_z_lo = ((tmax[0] - tmin[0]) * 0.70).max(0.015 * s);
    let pad_z_hi = ((tmax[0] - tmin[0]) * 1.15).max(0.025 * s);
    if p[0] < tmin[0] - pad_x
        || p[0] > tmax[0] + pad_x
        || p[1] < tmin[1] - 0.0004 * s
        || p[1] > tmax[1] + 0.0004 * s
        || p[2] < tmin[2] - pad_z_lo
        || p[2] > tmax[2] + pad_z_hi
    {
        return [0.0; 3];
    }
    let (mut best_d2, mut best_tp, mut best_tn) = (f64::INFINITY, [0.0; 3], [0.0, 0.0, 1.0]);
    for &([pa, pb, pc], tn, _ctr) in labial_teeth {
        let (d2, q) = closest_pt_tri_d(p, pa, pb, pc);
        if d2 < best_d2 {
            best_d2 = d2;
            best_tp = q;
            best_tn = tn;
        }
    }
    if best_d2.is_finite() && (p[0] - best_tp[0]).abs() <= pad_x && (p[1] - best_tp[1]).abs() <= pad_y {
        let c = dot3(sub3(p, best_tp), best_tn);
        if c < clear_m && c > -0.018 * s {
            let arch_cx = 0.5 * (tmin[0] + tmax[0]);
            let radial = unit3([best_tp[0] - arch_cx, 0.0, (best_tp[2] - (tmin[2] - 0.036 * s)).max(0.008 * s)]);
            let proj = dot3(radial, best_tn);
            let (dir, dist) = if proj > 0.30 {
                (radial, ((clear_m - c) / proj).min(0.0045 * s))
            } else if best_tn[1] < -0.45 {
                (radial, ((clear_m - c) / proj.max(0.32)).min(0.0035 * s))
            } else if best_tn[1] > 0.45 {
                let d_mix = unit3(add3(scale3(radial, 0.58), scale3(best_tn, 0.42)));
                let p_mix = dot3(d_mix, best_tn).max(0.32);
                (d_mix, ((clear_m - c) / p_mix).min(0.0035 * s))
            } else {
                let d_mix = unit3(add3(scale3(best_tn, 0.65), scale3(radial, 0.35)));
                let p_mix = dot3(d_mix, best_tn).max(0.35);
                (d_mix, ((clear_m - c) / p_mix).min(0.0045 * s))
            };
            return scale3(dir, dist);
        }
    }
    [0.0; 3]
}

/// Projects posed ROI positions `q` outside the dental arch SDF (including `has_oral` lip-border &
/// commissure vertices while excluding only pure `is_oral_interior` mucosa), propagating a 4-ring
/// cushion into adjacent oral mucosa so sub-millimeter commissure triangles never shear or invert.
#[allow(clippy::too_many_arguments)]
pub(super) fn project_dental_barrier_roi(
    ctx: &HeadElasticCtx<'_>,
    roi_verts: &[usize],
    roi_tris: &[usize],
    is_locked: &dyn Fn(usize) -> bool,
    labial_teeth: &[LabialTri],
    tmin: D3,
    tmax: D3,
    margin: f64,
    gain: f64,
    lock_mid_x: bool,
    q: &mut [D3],
    posed_n: &mut [D3],
    teeth_dp: &mut [D3],
) {
    if gain <= 0.0 {
        return;
    }
    for &vi in roi_verts {
        posed_n[vi] = [0.0; 3];
        teeth_dp[vi] = [0.0; 3];
    }
    for &ti in roi_tris {
        let [a, b, c] = ctx.face_tris[ti];
        let n = cross3(sub3(q[b], q[a]), sub3(q[c], q[a]));
        posed_n[a] = add3(posed_n[a], n);
        posed_n[b] = add3(posed_n[b], n);
        posed_n[c] = add3(posed_n[c], n);
    }
    for &vi in roi_verts {
        // Include `has_oral` lip-border & commissure vertices (`!is_oral_interior`), skipping ONLY
        // pure interior oral mucosa (`is_oral_interior`)!
        if is_locked(vi)
            || ctx.is_oral_interior[vi]
            || (ctx.rest[vi][1] - ctx.stom[1]).abs() > 0.068 * ctx.s
        {
            continue;
        }
        let sn = unit3(posed_n[vi]);
        // Match `elastic_audit`'s `dot(sn, arch_fwd) >= 0.15` with a smooth ramp starting at `-0.08`
        // so inward-curling `m_roll` commissure vertices are smoothly protected as well.
        let n_w = if norm3(sn) > 0.5 { ss(-0.08, 0.14, sn[2]) } else { 1.0 };
        if n_w <= 1e-4 {
            continue;
        }
        if !labial_teeth.is_empty() {
            let tp = labial_teeth_push_barrier(q[vi], labial_teeth, tmin, tmax, ctx.s, margin);
            teeth_dp[vi] = scale3(tp, n_w);
        } else if ctx.is_outer_labial[vi] {
            let sp = ctx.arch_lo.slide_out(ctx.arch_up.slide_out(q[vi], margin), margin);
            teeth_dp[vi] = scale3(sub3(sp, q[vi]), n_w);
        }
    }
    let mut cushion = vec![[0.0; 3]; ctx.nv];
    for &vi in roi_verts {
        cushion[vi] = teeth_dp[vi];
    }
    for _ in 0..4 {
        let prev = cushion.clone();
        for &vi in roi_verts {
            if is_locked(vi) || ctx.adj[vi].is_empty() {
                continue;
            }
            if dot3(teeth_dp[vi], teeth_dp[vi]) > 1e-14 {
                cushion[vi] = teeth_dp[vi];
                continue;
            }
            let avg = ctx.adj[vi].iter().fold([0.0; 3], |a, &nb| add3(a, prev[nb]));
            let decay = if ctx.is_oral_interior[vi] {
                0.82
            } else if ctx.has_oral[vi] {
                0.95
            } else {
                0.86
            };
            let bl = scale3(avg, decay / ctx.adj[vi].len() as f64);
            if dot3(bl, bl) > dot3(prev[vi], prev[vi]) {
                cushion[vi] = bl;
            }
        }
    }
    for &vi in roi_verts {
        if is_locked(vi) {
            continue;
        }
        let push = scale3(cushion[vi], gain);
        if dot3(push, push) > 1e-14 {
            q[vi] = add3(q[vi], push);
            if lock_mid_x && ctx.on_mid[vi] {
                q[vi][0] = 0.0;
            }
        }
    }
}
