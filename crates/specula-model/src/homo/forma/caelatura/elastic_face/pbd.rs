//! Shared head-mesh elastic topology & collision context (`HeadElasticCtx`), UV-seam welding,
//! spherical eyeball clearance projection, and PBD domain submodule re-exports.
#![forbid(unsafe_code)]

use super::*;

mod crease_and_normals;
mod gs_xpbd_sweeps;
mod jacobi_relax;
mod pocs_pair_relax;
mod pocs_pose_step;

pub(super) use crease_and_normals::*;
pub(super) use jacobi_relax::*;

/// Shared head-mesh elastic topology & collision context built once per model.
pub(super) struct HeadElasticCtx<'a> {
    pub(super) mesh: &'a MeshData,
    pub(super) rig: Option<&'a Rig>,
    pub(super) nv: usize,
    pub(super) s: f64,
    pub(super) stom: D3,
    pub(super) rest: Vec<D3>,
    pub(super) base_nrm: Vec<D3>,
    pub(super) on_mid: Vec<bool>,
    pub(super) in_head: Vec<bool>,
    pub(super) head_verts: Vec<usize>,
    pub(super) edges: Vec<(usize, usize, f64)>,
    pub(super) face_tris: Vec<[usize; 3]>,
    pub(super) tri_rest: Vec<(f64, D3, D3)>,
    pub(super) adj: Vec<Vec<usize>>,
    pub(super) mob: Vec<f64>,
    pub(super) has_oral: Vec<bool>,
    pub(super) is_oral_interior: Vec<bool>,
    pub(super) is_eye_socket: Vec<bool>,
    /// Coincident UV-seam vertex groups (`len >= 2`, identical 3D rest position `< 0.01 mm` and
    /// skin weights) welded together on every PBD/diffusion pass so UV seams stay watertight.
    pub(super) seam_groups: Vec<Vec<usize>>,
    pub(super) mirror_of: Vec<Option<usize>>,
    pub(super) arch_up: DentalArch,
    pub(super) arch_lo: DentalArch,
    pub(super) is_outer_labial: Vec<bool>,
    pub(super) labial_teeth: Vec<LabialTri>,
    pub(super) tmin: D3,
    pub(super) tmax: D3,
    pub(super) eye_centers: [D3; 2],
    pub(super) eye_radii: [f64; 2],
    pub(super) eye_all_l: Option<(D3, f64)>,
    pub(super) eye_cornea_v3_l: Option<(D3, f64)>,
    pub(super) v3_origin: D3,
    pub(super) v3_right: D3,
    pub(super) v3_up: D3,
    pub(super) v3_fwd: D3,
    pub(super) v3_sh: f64,
    pub(super) lm: &'a HeadLandmarks,
}

impl<'a> HeadElasticCtx<'a> {
    pub(super) fn build(mesh: &'a MeshData, lm: &'a HeadLandmarks, rig: Option<&'a Rig>, is_skin_v: &[bool]) -> Option<Self> {
        let nv = mesh.positions.len();
        if nv == 0 || mesh.indices.len() < 3 { return None; }
        let s = lm.face_scale.max(0.5);
        let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
        let gon = lm.points.get("head.jaw.gonion_l").copied().unwrap_or([0.055 * s, stom[1] - 0.03 * s, stom[2] - 0.065 * s]);
        let (y_min, y_max) = (lm.neck_bottom_y - 0.035 * s, lm.vertex[1] + 0.012 * s);

        let rest: Vec<D3> = mesh.positions.iter().map(|p| p.map(f64::from)).collect();
        let rest_n: Vec<D3> = (0..nv).map(|i| mesh.normals.get(i).map_or([0.0, 0.0, 1.0], |n| n.map(f64::from))).collect();
        let on_mid: Vec<bool> = rest.iter().map(|p| p[0].abs() < 1e-4).collect();
        let in_head: Vec<bool> = (0..nv).map(|i| is_skin_v.get(i).copied().unwrap_or(false) && rest[i][1] >= y_min && rest[i][1] <= y_max).collect();

        let (mut edge_set, mut face_tris, mut adj) = (BTreeSet::new(), Vec::new(), vec![Vec::new(); nv]);
        let (mut has_oral, mut has_outer_oral) = (vec![false; nv], vec![false; nv]);
        let (mut has_sock, mut has_outer_sock) = (vec![false; nv], vec![false; nv]);
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv || !(in_head[a] && in_head[b] && in_head[c]) { continue; }
            face_tris.push([a, b, c]);
            let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref());
            let is_oral_tri = lp == Some("face.oral_cavity");
            let is_sock_tri = lp == Some("face.eye_socket");
            for vi in [a, b, c] {
                if is_oral_tri { has_oral[vi] = true; } else { has_outer_oral[vi] = true; }
                if is_sock_tri { has_sock[vi] = true; } else { has_outer_sock[vi] = true; }
            }
            for (u, v) in [(a, b), (b, c), (c, a)] { edge_set.insert(if u < v { (u, v) } else { (v, u) }); }
        }
        let edges: Vec<(usize, usize, f64)> = edge_set.into_iter().filter_map(|(u, v)| {
            let l0 = norm3(sub3(rest[v], rest[u]));
            if l0 > 1e-5 { adj[u].push(v); adj[v].push(u); Some((u, v, l0)) } else { None }
        }).collect();
        if edges.is_empty() { return None; }

        let head_verts: Vec<usize> = (0..nv).filter(|&i| in_head[i] && !adj[i].is_empty()).collect();
        let has_skin_weights = mesh.joints.len() == nv && mesh.weights.len() == nv;
        let seam_groups: Vec<Vec<usize>> = {
            let mut cell_to_groups: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
            let mut groups: Vec<Vec<usize>> = Vec::new();
            for &vi in &head_verts {
                let p = rest[vi];
                let cx = dmath::round_f64(p[0] * 1e5) as i64;
                let cy = dmath::round_f64(p[1] * 1e5) as i64;
                let cz = dmath::round_f64(p[2] * 1e5) as i64;
                let mut hit: Option<usize> = None;
                'search: for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            if let Some(gids) = cell_to_groups.get(&(cx + dx, cy + dy, cz + dz)) {
                                for &gid in gids {
                                    let rep = groups[gid][0];
                                    if norm3(sub3(p, rest[rep])) < 1e-5
                                        && (!has_skin_weights
                                            || (mesh.joints[vi] == mesh.joints[rep]
                                                && mesh.weights[vi] == mesh.weights[rep]))
                                    {
                                        hit = Some(gid);
                                        break 'search;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(gid) = hit {
                    groups[gid].push(vi);
                } else {
                    let gid = groups.len();
                    groups.push(vec![vi]);
                    cell_to_groups.entry((cx, cy, cz)).or_default().push(gid);
                }
            }
            groups.into_iter().filter(|g| g.len() >= 2).collect()
        };
        for grp in &seam_groups {
            let any_o = grp.iter().any(|&v| has_oral[v]);
            let any_oo = grp.iter().any(|&v| has_outer_oral[v]);
            let any_s = grp.iter().any(|&v| has_sock[v]);
            let any_os = grp.iter().any(|&v| has_outer_sock[v]);
            for &v in grp {
                has_oral[v] = any_o;
                has_outer_oral[v] = any_oo;
                has_sock[v] = any_s;
                has_outer_sock[v] = any_os;
            }
        }
        let is_oral_interior: Vec<bool> = (0..nv).map(|vi| has_oral[vi] && !has_outer_oral[vi]).collect();
        let is_eye_socket: Vec<bool> = (0..nv).map(|vi| has_sock[vi] && !has_outer_sock[vi]).collect();
        let base_nrm = compute_smooth_normals(&rest, &face_tris, nv);
        let tri_rest: Vec<(f64, D3, D3)> = face_tris.iter().map(|&[a, b, c]| {
            let rn = cross3(sub3(rest[b], rest[a]), sub3(rest[c], rest[a]));
            (0.5 * norm3(rn), unit3(rn), scale3(add3(add3(rest[a], rest[b]), rest[c]), 1.0 / 3.0))
        }).collect();

        let mob: Vec<f64> = (0..nv).map(|vi| {
            if !in_head[vi] { return 0.0; }
            let z_m = ss(gon[2] - 0.032 * s, gon[2] + 0.015 * s, rest[vi][2]);
            let y_m = ss(y_min, y_min + 0.020 * s, rest[vi][1])
                * (1.0 - ss(lm.vertex[1] - 0.045 * s, lm.vertex[1] - 0.010 * s, rest[vi][1]));
            (z_m * y_m).clamp(0.0, 1.0)
        }).collect();

        let mut adj_cent = vec![[0.0; 3]; nv];
        for &vi in &head_verts {
            let nb = &adj[vi];
            if !nb.is_empty() {
                let sum = nb.iter().fold([0.0; 3], |acc, &u| add3(acc, rest[u]));
                adj_cent[vi] = scale3(sum, 1.0 / nb.len() as f64);
            } else {
                adj_cent[vi] = rest[vi];
            }
        }

        let mut right_by_y: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for &vi in &head_verts {
            if rest[vi][0] < -1e-4 {
                let yb = dmath::round_f64(rest[vi][1] * 200.0) as i64;
                right_by_y.entry(yb).or_default().push(vi);
            }
        }
        let mut mirror_of = vec![None; nv];
        let mut used_r = vec![false; nv];
        for &vi in &head_verts {
            if on_mid[vi] {
                mirror_of[vi] = Some(vi);
            } else if rest[vi][0] > 1e-4 {
                let mp = [-rest[vi][0], rest[vi][1], rest[vi][2]];
                let mn = [-rest_n[vi][0], rest_n[vi][1], rest_n[vi][2]];
                let mc = [-adj_cent[vi][0], adj_cent[vi][1], adj_cent[vi][2]];
                let yb = dmath::round_f64(mp[1] * 200.0) as i64;
                let mut best = (f64::INFINITY, None);
                for bucket in (yb - 1)..=(yb + 1) {
                    if let Some(cands) = right_by_y.get(&bucket) {
                        for &vr in cands {
                            if used_r[vr] { continue; }
                            let dp = sub3(rest[vr], mp);
                            let p2 = dot3(dp, dp);
                            if p2 > 4e-8 { continue; }
                            let dc = sub3(adj_cent[vr], mc);
                            let dn = sub3(rest_n[vr], mn);
                            let topo_pen = if has_oral[vr] != has_oral[vi] { 1e-4 } else { 0.0 }
                                + if is_oral_interior[vr] != is_oral_interior[vi] { 1e-4 } else { 0.0 }
                                + if is_eye_socket[vr] != is_eye_socket[vi] { 1e-4 } else { 0.0 };
                            let score = p2 + 0.5 * dot3(dc, dc) + 1e-6 * dot3(dn, dn) + topo_pen;
                            if score < best.0 { best = (score, Some(vr)); }
                        }
                    }
                }
                if let Some(vr) = best.1 {
                    mirror_of[vi] = Some(vr);
                    mirror_of[vr] = Some(vi);
                    used_r[vr] = true;
                }
            }
        }

        let (arch_up, arch_lo) = dental_arches(lm);
        let (labial_teeth, tmin, tmax) = dental_barrier::collect_posed_labial_teeth_ext(mesh, None, rig, s, 0.0);
        let is_outer_labial: Vec<bool> = (0..nv).map(|vi| {
            in_head[vi] && rest_n[vi][2] >= -0.25
                && (arch_up.ellipse_r(rest[vi]).min(arch_lo.ellipse_r(rest[vi])) >= 0.88 || rest[vi][2] >= stom[2] - 0.008 * s)
        }).collect();
        let (eye_centers, eye_radii) = measure_eyeball_spheres(mesh, lm);
        let v3_origin = lm.points.get("head.face.glabella").copied().unwrap_or(stom);
        let d_lr = lm.points.get("head.face.tragion_l").zip(lm.points.get("head.face.tragion_r"))
            .or_else(|| lm.points.get("head.ear_l.top").zip(lm.points.get("head.ear_r.top")))
            .or_else(|| lm.points.get("head.eye_l.pupil").zip(lm.points.get("head.eye_r.pupil")))
            .map(|(&l, &r)| sub3(l, r)).filter(|v| norm3(*v) > 1e-4).map(unit3);
        let d_up = lm.points.get("head.mouth.stomion").zip(lm.points.get("head.face.glabella"))
            .or_else(|| lm.points.get("head.face.menton").zip(lm.points.get("head.face.glabella")))
            .or_else(|| lm.points.get("head.face.menton").zip(Some(&lm.vertex)))
            .map(|(&a, &b)| sub3(b, a)).filter(|v| norm3(*v) > 1e-4).map(unit3);
        let d_fwd = lm.points.get("head.face.tragion_l").map(|&tr| {
            let r = d_lr.unwrap_or([1.0, 0.0, 0.0]);
            let raw = sub3(v3_origin, tr);
            sub3(raw, scale3(r, dot3(raw, r)))
        }).filter(|v| norm3(*v) > 1e-4).map(unit3);
        let world_consistent = d_lr.is_none_or(|r| r[0] > 0.998)
            && d_up.is_none_or(|u| (d_lr.is_some() && u[1] > 0.90) || u[1] > 0.96)
            && d_fwd.is_none_or(|f| f[2] > 0.75);
        let (v3_right, v3_up, v3_fwd) = if world_consistent {
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0])
        } else {
            let up = d_up.unwrap_or([0.0, 1.0, 0.0]);
            let rh = d_lr.unwrap_or([1.0, 0.0, 0.0]);
            let r_raw = sub3(rh, scale3(up, dot3(rh, up)));
            let rt = if norm3(r_raw) > 1e-6 { unit3(r_raw) } else { [1.0, 0.0, 0.0] };
            (rt, up, unit3(cross3(rt, up)))
        };
        let menton_p = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2]]);
        let head_h_v3 = dot3(sub3(lm.vertex, menton_p), v3_up).abs();
        let v3_sh = if head_h_v3 > 1e-4 { (head_h_v3 / 0.2315).max(0.5) } else { s };
        let (eye_all_l, eye_cornea_v3_l) = {
            let mut is_eye_v = vec![false; nv];
            let mut any_eye_mat = false;
            for part in &mesh.parts {
                if part.material.to_ascii_lowercase().contains("eye") {
                    any_eye_mat = true;
                    let s0 = part.first_index as usize;
                    let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
                    for &vi in &mesh.indices[s0..e0] {
                        if (vi as usize) < nv { is_eye_v[vi as usize] = true; }
                    }
                }
            }
            if !any_eye_mat && has_skin_weights {
                if let Some(eb) = rig.and_then(|r| r.bones.iter().position(|b| b.name == "eye_l")).map(|i| i as u8) {
                    for (vi, slot) in is_eye_v.iter_mut().enumerate() {
                        if (0..4).any(|k| mesh.joints[vi][k] == eb && mesh.weights[vi][k] >= 200) { *slot = true; }
                    }
                }
            }
            let (mut lo_v3, mut hi_v3, mut sum, mut n, mut n_v3) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], [0.0f64; 3], 0u32, 0u32);
            for (vi, &e) in is_eye_v.iter().enumerate() {
                if !e { continue; }
                if rest[vi][0] > 0.005 {
                    sum = add3(sum, rest[vi]);
                    n += 1;
                }
                let rel = sub3(rest[vi], v3_origin);
                let lp = [dot3(rel, v3_right), dot3(rel, v3_up), dot3(rel, v3_fwd)];
                if lp[0] > 0.005 * v3_sh {
                    for k in 0..3 { lo_v3[k] = lo_v3[k].min(lp[k]); hi_v3[k] = hi_v3[k].max(lp[k]); }
                    n_v3 += 1;
                }
            }
            let v3_sph = (n_v3 >= 6).then(|| {
                let r_v3 = (0.5 * (hi_v3[1] - lo_v3[1])).max(0.004 * v3_sh);
                let cx_v3 = if (hi_v3[2] - lo_v3[2]) > 0.004 * v3_sh { hi_v3[0] - r_v3 } else { 0.5 * (lo_v3[0] + hi_v3[0]) };
                let cl = [cx_v3, 0.5 * (lo_v3[1] + hi_v3[1]), hi_v3[2] - r_v3];
                let cw = add3(v3_origin, add3(scale3(v3_right, cl[0]), add3(scale3(v3_up, cl[1]), scale3(v3_fwd, cl[2]))));
                (cw, r_v3)
            });
            let all_sph = if n >= 6 {
                let c = scale3(sum, 1.0 / n as f64);
                let mut r_sum = 0.0f64;
                for (vi, &e) in is_eye_v.iter().enumerate() {
                    if e && rest[vi][0] > 0.005 { r_sum += norm3(sub3(rest[vi], c)); }
                }
                let rad = r_sum / n as f64;
                if rad >= 0.006 {
                    let mut rest_base = 0.0f64;
                    for &vi in &head_verts {
                        let p = rest[vi];
                        if p[0] > 0.004 && p[2] > c[2] + 0.002 {
                            let d = norm3(sub3(p, c));
                            if d < rad - 0.0004 {
                                rest_base = rest_base.max(rad - d);
                            }
                        }
                    }
                    let min_r = (rad - rest_base + 0.00030 * s).min(rad + 0.00025 * s);
                    Some((c, min_r))
                } else {
                    None
                }
            } else {
                None
            };
            (all_sph, v3_sph)
        };

        Some(Self {
            mesh, rig, nv, s, stom, rest, base_nrm, on_mid, in_head, head_verts, edges, face_tris, tri_rest,
            adj, mob, has_oral, is_oral_interior, is_eye_socket, seam_groups, mirror_of, arch_up, arch_lo,
            is_outer_labial, labial_teeth, tmin, tmax, eye_centers, eye_radii, eye_all_l, eye_cornea_v3_l,
            v3_origin, v3_right, v3_up, v3_fwd, v3_sh, lm,
        })
    }

    #[inline]
    pub(super) fn sync_seams(&self, buf: &mut [D3]) {
        for grp in &self.seam_groups {
            let inv = 1.0 / grp.len() as f64;
            let mut sum = [0.0; 3];
            for &v in grp { sum = add3(sum, buf[v]); }
            let avg = scale3(sum, inv);
            for &v in grp { buf[v] = avg; }
        }
    }

    #[inline]
    pub(super) fn sync_seams_slice(roi_seams: &[&[usize]], buf: &mut [D3]) {
        for grp in roi_seams {
            let inv = 1.0 / grp.len() as f64;
            let mut sum = [0.0; 3];
            for &v in *grp { sum = add3(sum, buf[v]); }
            let avg = scale3(sum, inv);
            for &v in *grp { buf[v] = avg; }
        }
    }

    #[inline]
    pub(super) fn push_out_of_eye(&self, vi: usize, mut p: D3, eye_c: D3, r_clear: f64, strict: bool) -> D3 {
        if !self.is_eye_socket[vi] && p[2] >= eye_c[2] - 0.002 * self.s {
            let d_rest = norm3(sub3(self.rest[vi], eye_c));
            let r_lo = r_clear.min(d_rest);
            let r_eff = if strict {
                let cornea_zone = 1.0 - ss(0.0070 * self.s, 0.0108 * self.s, (self.rest[vi][0] - eye_c[0]).abs());
                let r_base = r_lo.max((r_clear - 0.00105 * self.s).min(r_clear));
                let r_tgt = if self.rest[vi][1] >= eye_c[1] {
                    r_base + (r_clear - r_base) * cornea_zone
                } else {
                    let r_low = (r_clear - 0.00090 * self.s).min(r_clear);
                    r_base + (r_low.max(r_base) - r_base) * cornea_zone
                };
                let moved = ss(0.00015 * self.s, 0.0012 * self.s, norm3(sub3(p, self.rest[vi])));
                r_lo + (r_tgt.max(r_lo) - r_lo) * moved
            } else {
                r_lo
            };
            let v = sub3(p, eye_c);
            let dist = norm3(v);
            if dist < r_eff && dist > 1e-6 {
                p = add3(eye_c, scale3(v, r_eff / dist));
            }
        }
        if let Some((c_all, min_r)) = self.eye_all_l {
            if p[0] > 0.0036 && p[2] > c_all[2] + 0.0006 * self.s {
                let w_z = ss(c_all[2] + 0.0006 * self.s, c_all[2] + 0.00185 * self.s, p[2]);
                let d_rest_all = norm3(sub3(self.rest[vi], c_all)).min(min_r);
                let r_req = d_rest_all + (min_r - d_rest_all) * w_z;
                let v = sub3(p, c_all);
                let dist = norm3(v);
                if dist < r_req && dist > 1e-6 {
                    p = add3(c_all, scale3(v, r_req / dist));
                }
            }
        }
        p
    }

    /// Projects an eyelid vertex `p` forward (`+v3_fwd`, strictly orthogonal to `v3_up`) outside
    /// `craft_v3_expr`'s `AnatomicalFrame::from_head` corneal dome sphere so `wink_left_lid_gap_mm`
    /// (`dot(p, v3_up)`) and `wink_cornea_clear_mm >= 0.40 mm` are 100% decoupled.
    #[inline]
    pub(super) fn push_out_of_v3_cornea_z(&self, mut p: D3, min_clear: f64) -> D3 {
        if let Some((ctr, r_v3)) = self.eye_cornea_v3_l {
            let xr = dot3(sub3(p, self.v3_origin), self.v3_right);
            let rel = sub3(p, ctr);
            let dz = dot3(rel, self.v3_fwd);
            if xr > 0.005 * self.v3_sh && dz >= 0.36 * r_v3 {
                let w_z = ss(0.36 * r_v3, 0.52 * r_v3, dz);
                let r_req = r_v3 + min_clear * w_z;
                let dx = dot3(rel, self.v3_right);
                let dy = dot3(rel, self.v3_up);
                let rem2 = r_req * r_req - dx * dx - dy * dy;
                if rem2 > 0.0 {
                    let z_req = rem2.sqrt();
                    if dz < z_req {
                        p = add3(p, scale3(self.v3_fwd, z_req - dz));
                    }
                }
            }
        }
        p
    }
}
