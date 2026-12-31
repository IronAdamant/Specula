//! Live-Posed Camera Visibility & Auto-Framing Solver (`camera_framing`).
//!
//! Solves unobstructed diagnostic & showcase camera placement directly against LIVE posed 3D
//! geometry (never rest-pose T/A-pose!), computing analytical framing distance and sweeping
//! azimuth/elevation deterministically until `occluded_pct == 0%` (or minimum achievable).
//!
//! Works universally for hands, jaws, animal paws, car interiors, doorways, or props.
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use std::collections::BTreeSet;

use specula_asset_ir::{AssetIR, HandleKind, SkinWeightsIR};
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

use crate::geom::resolve_socket_world;
use crate::raster::{Camera, Projection};

/// Result of auto-framing a camera around a live 3D target region.
#[derive(Clone, Copy, Debug)]
pub struct FramedCamera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub fov_y_deg: f32,
    pub occluded_pct: f32,
    pub azimuth_shift_deg: f32,
    pub elev_shift_deg: f32,
}

impl FramedCamera {
    pub fn to_json(&self) -> Json {
        Json::obj([
            (
                "eye",
                Json::arr([
                    Json::from(round3(self.eye[0])),
                    Json::from(round3(self.eye[1])),
                    Json::from(round3(self.eye[2])),
                ]),
            ),
            (
                "target",
                Json::arr([
                    Json::from(round3(self.target[0])),
                    Json::from(round3(self.target[1])),
                    Json::from(round3(self.target[2])),
                ]),
            ),
            ("fov_y_deg", Json::from(round2(self.fov_y_deg))),
            ("occluded_pct", Json::from(round2(self.occluded_pct))),
            ("azimuth_shift_deg", Json::from(round2(self.azimuth_shift_deg))),
            ("elev_shift_deg", Json::from(round2(self.elev_shift_deg))),
        ])
    }
}

/// Computes an unobstructed camera framing `target_pos` (of radius `target_radius_m`) along
/// `preferred_dir` (unit vector from target toward camera) at `fov_y_deg`, filling approximately
/// `desired_fill` (`0.40..0.85`) of the vertical viewport height.
///
/// If the preferred direction has `> 5%` ray occlusion against `posed_pos`, sweeps deterministic
/// azimuth/elevation offsets and returns the nearest least-occluded camera.
pub fn frame_target_camera(
    asset: &AssetIR,
    posed_pos: &[[f32; 3]],
    target_pos: [f32; 3],
    target_radius_m: f32,
    preferred_dir: [f32; 3],
    fov_y_deg: f32,
    desired_fill: f32,
) -> FramedCamera {
    let fov = fov_y_deg.clamp(12.0, 90.0);
    let fill = desired_fill.clamp(0.30, 0.90);
    let half_rad = (fov * 0.5).to_radians();
    let (sh, ch) = dmath::sin_cos(half_rad);
    let tan_h = (sh / ch.max(1e-5)).max(1e-4);
    let dist = (target_radius_m.max(0.02) / (tan_h * fill)).clamp(0.18, 20.0);

    let dir0 = math3::normalize(preferred_dir);
    let dir0 = if math3::length(dir0) > 0.5 { dir0 } else { [0.0, 0.0, 1.0] };
    let az0 = dmath::atan2(dir0[0], dir0[2]);
    let el0 = dmath::asin(dir0[1].clamp(-0.98, 0.98));

    let az_offsets: [f32; 9] = [0.0, 18.0, -18.0, 36.0, -36.0, 56.0, -56.0, 80.0, -80.0];
    let el_offsets: [f32; 4] = [0.0, 14.0, -12.0, 26.0];
    let tris: &[[u32; 3]] = asset.geometry.indices.as_chunks::<3>().0;

    let mut best = FramedCamera {
        eye: math3::add(target_pos, math3::scale(dir0, dist)),
        target: target_pos,
        fov_y_deg: fov,
        occluded_pct: 100.0,
        azimuth_shift_deg: 0.0,
        elev_shift_deg: 0.0,
    };

    for &de in &el_offsets {
        for &da in &az_offsets {
            let az = az0 + da.to_radians();
            let el = (el0 + de.to_radians()).clamp(-1.25, 1.25);
            let (saz, caz) = dmath::sin_cos(az);
            let (sel, cel) = dmath::sin_cos(el);
            let d = [saz * cel, sel, caz * cel];
            let eye = math3::add(target_pos, math3::scale(d, dist));
            let occ = ray_bundle_occlusion(posed_pos, tris, eye, target_pos, target_radius_m);
            if occ < best.occluded_pct - 0.5 {
                best = FramedCamera {
                    eye,
                    target: target_pos,
                    fov_y_deg: fov,
                    occluded_pct: occ,
                    azimuth_shift_deg: da,
                    elev_shift_deg: de,
                };
                if occ <= 0.01 {
                    return best;
                }
            }
        }
    }
    best
}

/// Evaluates a deterministic 9-ray bundle against `posed_pos`, ignoring triangles within
/// `target_radius_m` of `target_pos` so the framed subject never self-occludes.
pub fn ray_bundle_occlusion(
    posed_pos: &[[f32; 3]],
    tris: &[[u32; 3]],
    cam_pos: [f32; 3],
    target_pos: [f32; 3],
    target_radius_m: f32,
) -> f32 {
    let dir_c = math3::sub(target_pos, cam_pos);
    let dist_c = math3::length(dir_c);
    if dist_c < 1e-4 {
        return 0.0;
    }
    let fwd = math3::scale(dir_c, 1.0 / dist_c);
    let up_ref = if fwd[1].abs() > 0.95 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let right = math3::normalize(math3::cross(fwd, up_ref));
    let up = math3::cross(right, fwd);
    let off = (target_radius_m * 0.55).clamp(0.01, 0.05);
    let offsets = [
        (0.0f32, 0.0f32),
        (off, 0.0),
        (-off, 0.0),
        (0.0, off),
        (0.0, -off),
        (off * 0.7, off * 0.7),
        (-off * 0.7, off * 0.7),
        (off * 0.7, -off * 0.7),
        (-off * 0.7, -off * 0.7),
    ];
    let clearance = (target_radius_m * 1.15).max(0.03);
    let mut blocked = 0u32;
    for &(rx, ry) in &offsets {
        let tgt = math3::add(target_pos, math3::add(math3::scale(right, rx), math3::scale(up, ry)));
        let rv = math3::sub(tgt, cam_pos);
        let rlen = math3::length(rv);
        let rd = math3::scale(rv, 1.0 / rlen.max(1e-5));
        let max_t = (rlen - clearance).max(0.02);
        let mut hit = false;
        for &t in tris {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if a >= posed_pos.len() || b >= posed_pos.len() || c >= posed_pos.len() { continue; }
            if let Some(th) = ray_tri(cam_pos, rd, posed_pos[a], posed_pos[b], posed_pos[c]) {
                if th > 0.02 && th < max_t {
                    hit = true;
                    break;
                }
            }
        }
        if hit {
            blocked += 1;
        }
    }
    (blocked as f32 / offsets.len() as f32) * 100.0
}

fn ray_tri(o: [f32; 3], d: [f32; 3], v0: [f32; 3], v1: [f32; 3], v2: [f32; 3]) -> Option<f32> {
    let e1 = math3::sub(v1, v0);
    let e2 = math3::sub(v2, v0);
    let p = math3::cross(d, e2);
    let det = math3::dot(e1, p);
    if det.abs() < 1e-8 { return None; }
    let inv = 1.0 / det;
    let tv = math3::sub(o, v0);
    let u = math3::dot(tv, p) * inv;
    if !(0.0..=1.0).contains(&u) { return None; }
    let q = math3::cross(tv, e1);
    let v = math3::dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 { return None; }
    let t = math3::dot(e2, q) * inv;
    if t > 0.0 { Some(t) } else { None }
}

#[inline]
fn round2(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 100.0) / 100.0) as f64 }
}

#[inline]
fn round3(v: f32) -> f64 {
    if !v.is_finite() { 0.0 } else { (dmath::round(v * 1000.0) / 1000.0) as f64 }
}

/// Target selector for [`frame_landmark_camera`] and [`frame_landmark_camera_posed`].
#[derive(Clone, Debug, PartialEq)]
pub enum LandmarkCameraTarget {
    /// One or more named sockets/landmarks in `AssetIR::sockets`.
    Landmarks(Vec<String>),
    /// Provenance loop name (with or without `"loop::"` / `"loop:"` prefix).
    TriLoop(String),
    /// One or more skeleton bone names (frames both bone joints and skinned vertices `w >= 0.35`).
    BoneChain(Vec<String>),
}

/// Framing options for [`frame_landmark_camera`].
#[derive(Clone, Debug, PartialEq)]
pub struct LandmarkCameraOptions {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub fill_fraction: f32,
    pub min_px_per_mm: Option<f32>,
    pub fov_y_deg: f32,
    pub viewport_height_px: u32,
    pub ortho: bool,
    pub avoid_occlusion: bool,
    /// Optional explicit local turntable basis `[right, up, forward]` (defaults to world axes).
    pub local_basis: Option<[[f32; 3]; 3]>,
}

impl Default for LandmarkCameraOptions {
    fn default() -> Self {
        Self {
            azimuth_deg: 0.0,
            elevation_deg: 0.0,
            fill_fraction: 0.65,
            min_px_per_mm: None,
            fov_y_deg: 32.0,
            viewport_height_px: 256,
            ortho: false,
            avoid_occlusion: false,
            local_basis: None,
        }
    }
}

/// Framed camera produced by [`frame_landmark_camera`], carrying an orthonormal gimbal-safe
/// [`Camera`], [`FramedCamera`] summary, target radius, and achieved `px_per_mm`.
#[derive(Clone, Copy, Debug)]
pub struct LandmarkFramedCamera {
    pub camera: Camera,
    pub framed: FramedCamera,
    pub up: [f32; 3],
    pub target_radius_m: f32,
    pub px_per_mm: f32,
    pub under_resolved: bool,
}

impl LandmarkFramedCamera {
    pub fn to_json(&self) -> Json {
        let mut o = self.framed.to_json();
        o.set("up", Json::arr([Json::from(round3(self.up[0])), Json::from(round3(self.up[1])), Json::from(round3(self.up[2]))]));
        o.set("target_radius_m", Json::from(round3(self.target_radius_m)));
        o.set("px_per_mm", Json::from(round2(self.px_per_mm)));
        o.set("under_resolved", Json::from(self.under_resolved));
        o
    }
}

/// Frames a camera tightly on named landmarks, a `tri_loop`, or a bone chain using rest positions.
pub fn frame_landmark_camera(
    ir: &AssetIR,
    target: &LandmarkCameraTarget,
    opts: &LandmarkCameraOptions,
) -> Result<LandmarkFramedCamera, String> {
    frame_landmark_camera_posed(ir, &ir.geometry.positions, target, opts)
}

/// Frames a camera tightly on named landmarks, a `tri_loop`, or a bone chain against `posed_pos`,
/// enforcing `(azimuth_deg, elevation_deg, fill_fraction, min_px_per_mm)` with gimbal-safe local
/// `up` fallback when the view approaches `±Y` (or `±local_up`).
pub fn frame_landmark_camera_posed(
    ir: &AssetIR,
    posed_pos: &[[f32; 3]],
    target: &LandmarkCameraTarget,
    opts: &LandmarkCameraOptions,
) -> Result<LandmarkFramedCamera, String> {
    if ![opts.azimuth_deg, opts.elevation_deg, opts.fill_fraction, opts.fov_y_deg].iter().all(|v| v.is_finite())
        || opts.min_px_per_mm.is_some_and(|m| !m.is_finite() || m <= 0.0)
    {
        return Err("non_finite_landmark_camera_options".into());
    }
    let pts = resolve_landmark_target_points(ir, posed_pos, target)?;
    let (center, radius) = tight_bounding_sphere(&pts);
    let (br, bu, bf) = orthonormal_basis(opts.local_basis);
    let fov = opts.fov_y_deg.clamp(12.0, 90.0);
    let fill = opts.fill_fraction.clamp(0.25, 0.92);
    let vh = opts.viewport_height_px.clamp(32, 4096) as f32;
    let tan_half = dmath::tan((fov * 0.5).to_radians()).max(1e-4);

    let (dist, half_h, px_per_mm) = if opts.ortho {
        let mut hh = (radius / fill).max(0.004);
        if let Some(min_ppm) = opts.min_px_per_mm {
            hh = hh.min(vh / (2.0 * 1000.0 * min_ppm)).max(0.002);
        }
        let d = (radius * 6.0).max(0.5);
        (d, hh, vh / (2.0 * hh * 1000.0))
    } else {
        let mut d = (radius / (tan_half * fill)).clamp(0.03, 50.0);
        if let Some(min_ppm) = opts.min_px_per_mm {
            let max_d = vh / (2.0 * tan_half * 1000.0 * min_ppm);
            d = d.min(max_d).max((radius * 1.15).max(0.025));
        }
        (d, 0.0, vh / (2.0 * d * tan_half * 1000.0))
    };

    let dir_of = |az_deg: f32, el_deg: f32| -> [f32; 3] {
        let ((saz, caz), (sel, cel)) = (dmath::sin_cos(az_deg.to_radians()), dmath::sin_cos(el_deg.to_radians()));
        math3::normalize(math3::add(
            math3::add(math3::scale(bf, cel * caz), math3::scale(br, cel * saz)),
            math3::scale(bu, sel),
        ))
    };

    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let (mut best_dir, mut best_occ, mut best_da, mut best_de) = (dir_of(opts.azimuth_deg, opts.elevation_deg), 0.0f32, 0.0f32, 0.0f32);
    if opts.avoid_occlusion && !tris.is_empty() {
        best_occ = 100.0;
        let az_offs = [0.0f32, 18.0, -18.0, 36.0, -36.0, 56.0, -56.0];
        let el_offs = [0.0f32, 14.0, -12.0];
        'sweep: for &de in &el_offs {
            for &da in &az_offs {
                let d = dir_of(opts.azimuth_deg + da, (opts.elevation_deg + de).clamp(-89.0, 89.0));
                let eye_c = math3::add(center, math3::scale(d, dist));
                let occ = ray_bundle_occlusion(posed_pos, tris, eye_c, center, radius);
                if occ < best_occ - 0.5 {
                    best_dir = d; best_occ = occ; best_da = da; best_de = de;
                    if occ <= 0.01 { break 'sweep; }
                }
            }
        }
    } else if !tris.is_empty() {
        let eye_c = math3::add(center, math3::scale(best_dir, dist));
        best_occ = ray_bundle_occlusion(posed_pos, tris, eye_c, center, radius);
    }

    let eye = math3::add(center, math3::scale(best_dir, dist));
    let view_fwd = math3::scale(best_dir, -1.0);
    // Gimbal-safe local up fallback when view direction approaches ±local_up (±Y).
    let up_ref = if math3::dot(view_fwd, bu).abs() > 0.98 {
        let alt = if math3::dot(best_dir, bu) >= 0.0 { math3::scale(bf, -1.0) } else { bf };
        if math3::dot(view_fwd, alt).abs() > 0.98 { br } else { alt }
    } else {
        bu
    };
    let proj = if opts.ortho {
        Projection::Ortho { half_height: half_h, near: 0.005, far: (dist * 4.0).max(5.0) }
    } else {
        Projection::Perspective { fov_y_deg: fov, near: (dist * 0.02).clamp(0.002, 0.25), far: (dist * 12.0).max(10.0) }
    };
    let camera = Camera::look_at(eye, center, up_ref, proj);
    let under_resolved = opts.min_px_per_mm.is_some_and(|m| px_per_mm < m - 1e-3);
    Ok(LandmarkFramedCamera {
        camera,
        framed: FramedCamera {
            eye: camera.eye,
            target: camera.target,
            fov_y_deg: fov,
            occluded_pct: best_occ,
            azimuth_shift_deg: best_da,
            elev_shift_deg: best_de,
        },
        up: camera.up,
        target_radius_m: radius,
        px_per_mm,
        under_resolved,
    })
}

fn resolve_landmark_target_points(
    ir: &AssetIR,
    posed_pos: &[[f32; 3]],
    target: &LandmarkCameraTarget,
) -> Result<Vec<[f32; 3]>, String> {
    let finite = |p: [f32; 3]| p[0].is_finite() && p[1].is_finite() && p[2].is_finite();
    let mut pts = Vec::new();
    match target {
        LandmarkCameraTarget::Landmarks(names) => {
            if names.is_empty() { return Err("empty landmark list".into()); }
            for name in names {
                let needle = name.trim().to_ascii_lowercase();
                let sock = ir.sockets.iter().find(|s| s.name == name.as_str())
                    .or_else(|| ir.sockets.iter().find(|s| s.name.to_ascii_lowercase() == needle));
                if let Some(s) = sock {
                    let p = resolve_socket_world(ir, s).0;
                    if finite(p) { pts.push(p); }
                }
            }
            if pts.is_empty() { return Err(format!("no matching landmarks found in {names:?}")); }
        }
        LandmarkCameraTarget::TriLoop(loop_name) => {
            let needle = loop_name.trim().strip_prefix("loop::").or_else(|| loop_name.trim().strip_prefix("loop:")).unwrap_or(loop_name.trim()).to_ascii_lowercase();
            let tris = ir.geometry.indices.as_chunks::<3>().0;
            let mut verts = BTreeSet::<usize>::new();
            if let Some(prov) = &ir.provenance {
                for e in &prov.entries {
                    let HandleKind::DrivenBy(s) = &e.handle else { continue };
                    if !s.strip_prefix("loop::").is_some_and(|n| n.to_ascii_lowercase() == needle) { continue; }
                    for &(s0, e0) in &e.triangle_ranges {
                        let (lo, hi) = ((s0 as usize).min(tris.len()), (e0 as usize).min(tris.len()));
                        if lo < hi {
                            for tri in &tris[lo..hi] {
                                for &vi in tri { verts.insert(vi as usize); }
                            }
                        }
                    }
                    for &(s0, e0) in &e.vertex_ranges {
                        for vi in (s0 as usize).min(posed_pos.len())..(e0 as usize).min(posed_pos.len()) {
                            verts.insert(vi);
                        }
                    }
                }
            }
            for vi in verts {
                if let Some(&p) = posed_pos.get(vi).filter(|p| finite(**p)) { pts.push(p); }
            }
            if pts.is_empty() { return Err(format!("tri_loop '{loop_name}' resolved to zero vertices")); }
        }
        LandmarkCameraTarget::BoneChain(bones) => {
            if bones.is_empty() { return Err("empty bone chain".into()); }
            let Some(skel) = &ir.skeleton else { return Err("asset has no skeleton for bone chain".into()); };
            let worlds = skel.world_transforms();
            let mut bone_ids = Vec::new();
            for b in bones {
                if let Some(idx) = skel.find(b) {
                    if finite(worlds[idx].t) { pts.push(worlds[idx].t); }
                    if idx <= u16::MAX as usize { bone_ids.push(idx as u16); }
                }
            }
            if let Some(skin) = &ir.geometry.skin {
                if !bone_ids.is_empty() {
                    let check = |vi: usize, js: &[u16], ws: &[f32], out: &mut Vec<[f32; 3]>| {
                        let wsum: f32 = (0..js.len()).filter(|&k| ws[k] > 0.0 && bone_ids.contains(&js[k])).map(|k| ws[k]).sum();
                        if wsum >= 0.35 {
                            if let Some(&p) = posed_pos.get(vi).filter(|p| finite(**p)) { out.push(p); }
                        }
                    };
                    match skin {
                        SkinWeightsIR::Four { joints, weights } => {
                            for vi in 0..posed_pos.len().min(joints.len()) { check(vi, &joints[vi], &weights[vi], &mut pts); }
                        }
                        SkinWeightsIR::Eight { joints, weights } => {
                            for vi in 0..posed_pos.len().min(joints.len()) { check(vi, &joints[vi], &weights[vi], &mut pts); }
                        }
                    }
                }
            }
            if pts.is_empty() { return Err(format!("bone chain {bones:?} resolved to zero points")); }
        }
    }
    Ok(pts)
}

fn tight_bounding_sphere(pts: &[[f32; 3]]) -> ([f32; 3], f32) {
    let inv = 1.0 / pts.len().max(1) as f64;
    let sum = pts.iter().fold([0.0f64; 3], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1]), a[2] + f64::from(p[2])]);
    let center = [(sum[0] * inv) as f32, (sum[1] * inv) as f32, (sum[2] * inv) as f32];
    let mut r2 = 0.0f32;
    for &p in pts {
        let d = math3::sub(p, center);
        let l2 = math3::dot(d, d);
        if l2 > r2 { r2 = l2; }
    }
    (center, r2.sqrt().max(0.015))
}

fn orthonormal_basis(opt: Option<[[f32; 3]; 3]>) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let Some([r_in, u_in, f_in]) = opt else {
        return ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    };
    let mut u = math3::normalize(u_in);
    if !u.iter().all(|v| v.is_finite()) || math3::dot(u, u) < 0.5 { u = [0.0, 1.0, 0.0]; }
    let f_proj = math3::sub(f_in, math3::scale(u, math3::dot(f_in, u)));
    let f = if f_proj.iter().all(|v| v.is_finite()) && math3::length(f_proj) > 1e-4 {
        math3::normalize(f_proj)
    } else if r_in.iter().all(|v| v.is_finite()) && math3::length(math3::cross(r_in, u)) > 1e-4 {
        math3::normalize(math3::cross(r_in, u))
    } else if u[2].abs() < 0.9 {
        math3::normalize(math3::sub([0.0, 0.0, 1.0], math3::scale(u, u[2])))
    } else {
        [1.0, 0.0, 0.0]
    };
    let r = math3::normalize(math3::cross(u, f));
    (r, u, f)
}
