#![forbid(unsafe_code)]
//! Stage-4b 3D oral-aperture clearance frustum (`pilus_oral_cone`, `DISC-A3`).
//!
//! Builds the posed 3D inner-lip oral lumen polygon/frustum from the `face.oral_cavity` /
//! `face.mouth_*_lip` boundary ring and projects any mustache or perioral beard vertex intruding
//! inside the expanded lumen cone radially outward/upward onto the outer cutaneous lip slope
//! while preserving card length and respecting `V3-3` host-normal drift (`<= 4.15 mm`).

use std::collections::BTreeMap;
use crate::{dmath, homo::caput::HeadLandmarks, mesh::MeshData, morph::{CorrectiveTarget, MorphTarget}, rig::Rig};
use super::{elastic_face::{build_jaw_only_skin_mats, vert_skin_affine}, facs_morphs::{classify_attach_part, closest_pt_tri_bary_f64, AttachKind}};

type D3 = [f64; 3];
const NBINS: usize = 72;

#[inline] fn f32_d3(v: [f32; 3]) -> D3 { [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])] }
#[inline] fn add3(a: D3, b: D3) -> D3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
#[inline] fn sub3(a: D3, b: D3) -> D3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline] fn scale3(a: D3, s: f64) -> D3 { [a[0] * s, a[1] * s, a[2] * s] }
#[inline] fn dot3(a: D3, b: D3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
#[inline] fn cross3(a: D3, b: D3) -> D3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline] fn norm3(a: D3) -> f64 { dot3(a, a).sqrt() }
#[inline] fn unit3(a: D3) -> D3 { let l = norm3(a); if l > 1e-12 { scale3(a, 1.0 / l) } else { [0.0; 3] } }

pub(super) struct OralConeSpec<'a> {
    pub(super) weights: &'a [(&'a str, f32)], pub(super) jaw_deg: f64, pub(super) target_weight: f64,
    pub(super) margin_m: f64, pub(super) flare_slope: f64, pub(super) max_drift_m: f64,
}

pub(super) fn extract_oral_lumen_ring(mesh: &MeshData, is_skin_v: &[bool], lm: &HeadLandmarks) -> Vec<usize> {
    let (nv, s) = (mesh.positions.len(), lm.face_scale.max(0.5));
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
    let mut oral_v = Vec::new();
    for part in mesh.parts.iter().filter(|p| p.material.to_ascii_lowercase().contains("oral")) {
        let s0 = part.first_index as usize;
        oral_v.extend(mesh.indices[s0..(s0 + part.index_count as usize).min(mesh.indices.len())].iter().map(|&v| v as usize).filter(|&v| v < nv));
    }
    for (_, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate().filter(|(ti, _)| mesh.tri_loops.get(*ti).and_then(|o| o.as_deref()) == Some("face.oral_cavity")) {
        oral_v.extend(tri.iter().map(|&v| v as usize).filter(|&v| v < nv));
    }
    oral_v.sort_unstable(); oral_v.dedup();
    let cell = 0.0005 * s;
    let qk = |p: [f32; 3]| (dmath::floor_f64(f64::from(p[0]) / cell) as i32, dmath::floor_f64(f64::from(p[1]) / cell) as i32, dmath::floor_f64(f64::from(p[2]) / cell) as i32);
    let mut sk_grid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
    for (sv, _) in is_skin_v.iter().enumerate().take(nv).filter(|&(_, &sk)| sk) {
        let p = f32_d3(mesh.positions[sv]);
        if p[0].abs() <= mc[0] * 1.55 && (p[1] - stom[1]).abs() <= 0.036 * s && p[2] >= stom[2] - 0.048 * s { sk_grid.entry(qk(mesh.positions[sv])).or_default().push(sv); }
    }
    let mut ring = Vec::new();
    for &ov in &oral_v {
        let (po, (kx, ky, kz)) = (f32_d3(mesh.positions[ov]), qk(mesh.positions[ov]));
        for dz in -1..=1 { for dy in -1..=1 { for dx in -1..=1 {
            if let Some(b) = sk_grid.get(&(kx + dx, ky + dy, kz + dz)) { ring.extend(b.iter().copied().filter(|&sv| norm3(sub3(po, f32_d3(mesh.positions[sv]))) < 1e-4)); }
        } } }
    }
    ring.sort_unstable(); ring.dedup();
    if ring.len() >= 6 { return ring; }
    for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        if matches!(mesh.tri_loops.get(ti).and_then(|o| o.as_deref()), Some("face.mouth_upper_lip" | "face.mouth_lower_lip")) {
            ring.extend(tri.iter().map(|&v| v as usize).filter(|&v| v < nv && f64::from(mesh.positions[v][0]).abs() <= mc[0] * 1.08 && (f64::from(mesh.positions[v][1]) - stom[1]).abs() <= 0.0055 * s));
        }
    }
    ring.sort_unstable(); ring.dedup();
    ring
}

#[allow(clippy::too_many_arguments)]
pub(super) fn enforce_posed_oral_cone_clearance(
    mesh: &MeshData, lm: &HeadLandmarks, rig: &Rig, is_skin_v: &[bool], lumen_ring: &[usize],
    atomic: &[MorphTarget], correctives: &[CorrectiveTarget], spec: &OralConeSpec<'_>,
) -> BTreeMap<usize, [f32; 3]> {
    let nv = mesh.positions.len();
    if lumen_ring.len() < 4 || spec.target_weight.abs() < 1e-5 { return BTreeMap::new(); }
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
    let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
    let mut posed_f32 = mesh.positions.clone();
    for &(nm, w) in spec.weights {
        if w.abs() >= 1e-6 {
            if let Some(ds) = atomic.iter().find(|m| m.name == nm).map(|m| m.deltas.as_slice()).or_else(|| correctives.iter().find(|c| c.name == nm).map(|c| c.deltas.as_slice())) {
                for d in ds { let vi = d.vert as usize; if vi < nv { for k in 0..3 { posed_f32[vi][k] += d.dpos[k] * w; } } }
            }
        }
    }
    let mats = build_jaw_only_skin_mats(rig, spec.jaw_deg);
    let has_lbs = mesh.joints.len() == nv && mesh.weights.len() == nv && !mats.is_empty();
    let rest_d3: Vec<D3> = mesh.positions.iter().map(|&p| f32_d3(p)).collect();
    let posed_d3: Vec<D3> = (0..nv).map(|vi| if has_lbs { vert_skin_affine(mesh, &mats, vi).apply(f32_d3(posed_f32[vi])) } else { f32_d3(posed_f32[vi]) }).collect();

    let c_oral = scale3(lumen_ring.iter().fold([0.0; 3], |a, &rv| add3(a, posed_d3[rv])), 1.0 / lumen_ring.len() as f64);
    let (rx_max, ry_max) = lumen_ring.iter().fold((0.0f64, 0.0f64), |(rx, ry), &rv| (rx.max((posed_d3[rv][0] - c_oral[0]).abs()), ry.max((posed_d3[rv][1] - c_oral[1]).abs())));
    if rx_max < 0.0010 * s || ry_max < 0.0010 * s { return BTreeMap::new(); }

    let (mut r_raw, mut z_raw, mut pop, tau) = ([0.0f64; NBINS], [c_oral[2]; NBINS], [false; NBINS], 2.0 * core::f64::consts::PI);
    for &rv in lumen_ring {
        let (p, dx, dy) = (posed_d3[rv], posed_d3[rv][0] - c_oral[0], posed_d3[rv][1] - c_oral[1]);
        let (r, mut a) = ((dx * dx + dy * dy).sqrt(), dmath::atan2_f64(dy, dx));
        if a < 0.0 { a += tau; }
        let b = (dmath::floor_f64(a / tau * NBINS as f64) as usize) % NBINS;
        if !pop[b] || r > r_raw[b] { r_raw[b] = r; }
        if !pop[b] || p[2] > z_raw[b] { z_raw[b] = p[2]; }
        pop[b] = true;
    }
    if !pop.iter().any(|&x| x) { return BTreeMap::new(); }
    for b in 0..NBINS {
        if pop[b] { continue; }
        let (mut l, mut r) = (1usize, 1usize);
        while l < NBINS && !pop[(b + NBINS - l) % NBINS] { l += 1; }
        while r < NBINS && !pop[(b + r) % NBINS] { r += 1; }
        let (bl, br, t) = ((b + NBINS - l) % NBINS, (b + r) % NBINS, l as f64 / (l + r).max(1) as f64);
        r_raw[b] = r_raw[bl] * (1.0 - t) + r_raw[br] * t;
        z_raw[b] = z_raw[bl] * (1.0 - t) + z_raw[br] * t;
    }
    let (mut r_bin, mut z_bin) = (r_raw, z_raw);
    for _ in 0..2 {
        let (rp, zp) = (r_bin, z_bin);
        for b in 0..NBINS {
            let (bm, bp) = ((b + NBINS - 1) % NBINS, (b + 1) % NBINS);
            r_bin[b] = (0.25 * rp[bm] + 0.50 * rp[b] + 0.25 * rp[bp]).max(r_raw[b] * 0.97);
            z_bin[b] = 0.25 * zp[bm] + 0.50 * zp[b] + 0.25 * zp[bp];
        }
    }
    let sample_cone = |dx: f64, dy: f64| -> (f64, f64) {
        let mut a = dmath::atan2_f64(dy, dx);
        if a < 0.0 { a += tau; }
        let f = a / tau * NBINS as f64;
        let (b0, t) = ((dmath::floor_f64(f) as usize) % NBINS, f - dmath::floor_f64(f));
        let b1 = (b0 + 1) % NBINS;
        (r_bin[b0] * (1.0 - t) + r_bin[b1] * t, z_bin[b0] * (1.0 - t) + z_bin[b1] * t)
    };

    let (mut skin_tris, mut posed_nrm) = (Vec::new(), vec![[0.0; 3]; nv]);
    for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) || matches!(mesh.tri_loops.get(ti).and_then(|o| o.as_deref()), Some("face.oral_cavity" | "face.eye_socket")) { continue; }
        let cy = (rest_d3[a][1] + rest_d3[b][1] + rest_d3[c][1]) / 3.0;
        if cy >= menton[1] - 0.014 * s && cy <= stom[1] + 0.036 * s {
            let np = cross3(sub3(posed_d3[b], posed_d3[a]), sub3(posed_d3[c], posed_d3[a]));
            for v in [a, b, c] { posed_nrm[v] = add3(posed_nrm[v], np); }
            if rest_d3[a][0].abs().min(rest_d3[b][0].abs()).min(rest_d3[c][0].abs()) <= mc[0] * 1.65 { skin_tris.push([a, b, c]); }
        }
    }
    for n in &mut posed_nrm { *n = unit3(*n); }
    let nearest_posed_skin = |p: D3| -> Option<(f64, D3)> {
        let (_, ti, bary) = skin_tris.iter().enumerate().fold(None::<(f64, usize, D3)>, |best, (ti, &[a, b, c])| {
            let (d2, br) = closest_pt_tri_bary_f64(p, posed_d3[a], posed_d3[b], posed_d3[c]);
            if best.is_none_or(|(bd2, _, _)| d2 < bd2) { Some((d2, ti, br)) } else { best }
        })?;
        let [a, b, c] = skin_tris[ti];
        let q = add3(add3(scale3(posed_d3[a], bary[0]), scale3(posed_d3[b], bary[1])), scale3(posed_d3[c], bary[2]));
        let n = unit3(add3(add3(scale3(posed_nrm[a], bary[0]), scale3(posed_nrm[b], bary[1])), scale3(posed_nrm[c], bary[2])));
        Some((dot3(sub3(p, q), n), n))
    };

    let (mut card_adj, mut comp_tris) = (BTreeMap::<usize, Vec<usize>>::new(), Vec::new());
    for part in mesh.parts.iter().filter(|p| classify_attach_part(&p.material) == Some(AttachKind::Beard)) {
        let s0 = part.first_index as usize;
        for tri in mesh.indices[s0..(s0 + part.index_count as usize).min(mesh.indices.len())].as_chunks::<3>().0 {
            let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if a < nv && b < nv && c < nv && [a, b, c].into_iter().any(|v| rest_d3[v][0].abs() <= mc[0] * 1.55 && rest_d3[v][1] >= menton[1] - 0.010 * s && rest_d3[v][1] <= stom[1] + 0.030 * s && rest_d3[v][2] >= mc[2] - 0.025 * s) {
                comp_tris.push([a, b, c]);
                for (u, v1, v2) in [(a, b, c), (b, a, c), (c, a, b)] { card_adj.entry(u).or_default().extend_from_slice(&[v1, v2]); }
            }
        }
    }
    let (mut comp_of, mut comps) = (BTreeMap::<usize, usize>::new(), Vec::<Vec<usize>>::new());
    for &start in card_adj.keys() {
        if comp_of.contains_key(&start) { continue; }
        let (mut st, mut comp, cid) = (vec![start], Vec::new(), comps.len());
        comp_of.insert(start, cid);
        while let Some(u) = st.pop() {
            comp.push(u);
            if let Some(nbs) = card_adj.get(&u) { for &w in nbs { if let std::collections::btree_map::Entry::Vacant(e) = comp_of.entry(w) { e.insert(cid); st.push(w); } } }
        }
        comps.push(comp);
    }
    let mut tris_of = vec![Vec::new(); comps.len()];
    for t in &comp_tris { if let Some(&c) = comp_of.get(&t[0]) { tris_of[c].push(*t); } }
    let (mut pushes_posed, drift_cap) = (BTreeMap::new(), spec.max_drift_m.min(0.00415));
    for (comp, ctris) in comps.iter().zip(&tris_of) {
        if comp.len() > 96 { continue; }
        let (top_y, bot_y) = comp.iter().fold((f64::NEG_INFINITY, f64::INFINITY), |(hi, lo), &v| (hi.max(rest_d3[v][1]), lo.min(rest_d3[v][1])));
        let (r_rest, r_posed, rn) = comp.iter().filter(|&&v| rest_d3[v][1] >= top_y - 0.0022 * s).fold(([0.0; 3], [0.0; 3], 0usize), |(rr, rp, n), &v| (add3(rr, rest_d3[v]), add3(rp, posed_d3[v]), n + 1));
        let (r_rest, r_posed) = (scale3(r_rest, 1.0 / rn.max(1) as f64), scale3(r_posed, 1.0 / rn.max(1) as f64));
        let (is_modiolus, y_floor) = (top_y >= stom[1] + 0.002 * s && bot_y <= stom[1] - 0.0055 * s, c_oral[1] - ry_max - 0.0014 * s);
        let is_upper = !is_modiolus && r_rest[1] >= stom[1] - 0.0005 * s;

        let mut chord_boost: BTreeMap<usize, f64> = BTreeMap::new();
        for &[a, b, c] in ctris {
            for (u, w) in [(a, b), (b, c), (c, a)] {
                let m = scale3(add3(posed_d3[u], posed_d3[w]), 0.5);
                if m[1] < y_floor { continue; }
                let (mdx, mdy) = (m[0] - c_oral[0], m[1] - c_oral[1]);
                let ((rl, zl), rm) = (sample_cone(mdx, mdy), (mdx * mdx + mdy * mdy).sqrt());
                let req = rl + spec.margin_m + spec.flare_slope * (m[2] - zl).max(0.0);
                if m[2] >= zl - 0.010 * s && rm < req {
                    for x in [u, w] { let e = chord_boost.entry(x).or_insert(0.0); *e = e.max((req - rm) + 0.00025 * s); }
                }
            }
        }
        for &v in comp {
            let (p, dx, dy) = (posed_d3[v], posed_d3[v][0] - c_oral[0], posed_d3[v][1] - c_oral[1]);
            if p[1] < y_floor { continue; }
            let ((rl0, zl0), r_perp, extra) = (sample_cone(dx, dy), (dx * dx + dy * dy).sqrt(), chord_boost.get(&v).copied().unwrap_or(0.0));
            let req0 = rl0 + spec.margin_m + spec.flare_slope * (p[2] - zl0).max(0.0) + extra;
            if p[2] < zl0 - 0.010 * s || r_perp >= req0 { continue; }
            let sgn_x = if rest_d3[v][0] >= 0.0 { 1.0 } else { -1.0 };
            let (mut ux, mut uy) = if is_modiolus { (sgn_x, 0.0) } else if r_perp > 1e-5 { (dx / r_perp, dy / r_perp) } else { (0.0, if is_upper { 1.0 } else { -1.0 }) };
            if is_upper && uy < 0.58 { uy = uy.max(0.74); ux = sgn_x * (1.0 - uy * uy).max(0.0).sqrt(); }
            else if !is_upper && !is_modiolus && dx.abs() < rx_max * 0.85 && uy > -0.45 { uy = uy.min(-0.70); ux = sgn_x * (1.0 - uy * uy).max(0.0).sqrt(); }
            let (rl, zl) = sample_cone(ux, uy);
            let req = (rl + spec.margin_m + spec.flare_slope * (p[2] - zl).max(0.0) + extra).max(req0);
            let mut pt = [c_oral[0] + req * ux, if is_modiolus { p[1] } else { c_oral[1] + req * uy }, p[2]];
            let (l_rest, l_cur) = (norm3(sub3(rest_d3[v], r_rest)), norm3(sub3(pt, r_posed)));
            if l_rest > 0.0018 * s && l_cur < l_rest * 0.94 {
                let lr94 = l_rest * 0.94;
                let (slack, lat_t) = ((lr94 * lr94 - l_cur * l_cur).max(0.0).sqrt(), (rest_d3[v][0].abs() / (0.008 * s)).clamp(0.0, 1.0));
                pt[0] += sgn_x * slack * 0.55 * lat_t;
                if is_upper { pt[1] += slack * 0.35 * (1.0 - 0.5 * lat_t); }
                pt[2] += (slack * 0.32).min(0.0012 * s);
            }
            if let Some((sd, n_sk)) = nearest_posed_skin(pt) {
                let min_sk = 0.0014 * s;
                if sd < min_sk { pt = add3(pt, scale3(n_sk, min_sk - sd)); }
                else if sd > min_sk + drift_cap { pt = sub3(pt, scale3(n_sk, (sd - (min_sk + drift_cap)).min(0.0025 * s))); }
            }
            let dp = sub3(pt, p);
            if norm3(dp) > 1e-5 { pushes_posed.insert(v, dp); }
        }
    }
    let inv_w = 1.0 / spec.target_weight;
    pushes_posed.into_iter().map(|(v, dp_p)| {
        let dr = if has_lbs { vert_skin_affine(mesh, &mats, v).invert_vec(dp_p).unwrap_or(dp_p) } else { dp_p };
        (v, [(dr[0] * inv_w) as f32, (dr[1] * inv_w) as f32, (dr[2] * inv_w) as f32])
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mesh::Part, morph::MorphDelta, rig::Bone};

    #[test]
    fn oral_cone_projects_overhanging_mustache_tip_out_of_pursed_lumen() {
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for k in 0..12 { let (sn, cs) = dmath::sin_cos_deg(k as f64 * 30.0); positions.push([(0.006 * cs) as f32, (0.006 * sn) as f32, 0.010]); }
        for k in 0..12u32 { indices.extend_from_slice(&[k, (k + 1) % 12, (k + 2) % 12]); }
        for k in 0..12 { positions.push(positions[k]); }
        for k in 0..12u32 { indices.extend_from_slice(&[12 + k, 12 + (k + 1) % 12, 12 + (k + 2) % 12]); }
        positions.extend_from_slice(&[[-0.002, 0.011, 0.013], [0.002, 0.011, 0.013], [0.0, 0.003, 0.013]]);
        indices.extend_from_slice(&[24, 25, 26]);
        let mesh = MeshData {
            positions, normals: vec![[0.0, 0.0, 1.0]; 27], indices,
            parts: vec![
                Part { material: "skin".into(), first_index: 0, index_count: 36, zone_bit: None },
                Part { material: "__specula_oral".into(), first_index: 36, index_count: 36, zone_bit: None },
                Part { material: "beard_cards".into(), first_index: 72, index_count: 3, zone_bit: None },
            ],
            joints: vec![[0, 0, 0, 0]; 27], weights: vec![[255, 0, 0, 0]; 27], ..MeshData::default()
        };
        let rig = Rig { bones: vec![Bone { name: "head".into(), parent: None, head: [0.0, 0.0, -0.04], tail: [0.0, 0.1, -0.04] }] };
        let lm = HeadLandmarks {
            points: BTreeMap::from([("head.mouth.stomion".into(), [0.0, 0.0, 0.01]), ("head.face.menton".into(), [0.0, -0.04, 0.0]), ("head.mouth.corner_l".into(), [0.02, 0.0, 0.008])]),
            head_origin: [0.0; 3], vertex: [0.0, 0.12, 0.0], neck_head: [0.0, -0.06, 0.0], neck_base_half: [0.05; 2], neck_mid_radius: 0.05,
            neck_bottom_y: -0.1, head_half: [0.07, 0.09], head_square: 2.0, eye_radius: 0.012, eye_opening: 0.028, eye_height: 0.01,
            nose_root: 0.014, ear_length: 0.06, ear_breadth: 0.03, ear_protrusion: 0.018, ear_thickness: 0.008, face_scale: 1.0,
        };
        let is_sk: Vec<bool> = (0..27).map(|i| i < 12).collect();
        let ring = extract_oral_lumen_ring(&mesh, &is_sk, &lm);
        assert_eq!(ring.len(), 12);
        let atomic = vec![MorphTarget { name: "mouthFunnel".into(), deltas: vec![MorphDelta { vert: 26, dpos: [0.0, -0.001, 0.0], dnrm: [0.0; 3] }] }];
        let pushes = enforce_posed_oral_cone_clearance(&mesh, &lm, &rig, &is_sk, &ring, &atomic, &[], &OralConeSpec {
            weights: &[("mouthFunnel", 1.0)], jaw_deg: 0.0, target_weight: 1.0, margin_m: 0.0018, flare_slope: 0.20, max_drift_m: 0.0040,
        });
        assert!(0.002 + f64::from(pushes.get(&26).expect("cleared")[1]) >= 0.0078);
    }
}
