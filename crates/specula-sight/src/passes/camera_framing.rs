//! Live-Posed Camera Visibility & Auto-Framing Solver (`camera_framing`).
//!
//! Solves unobstructed diagnostic & showcase camera placement directly against LIVE posed 3D
//! geometry (never rest-pose T/A-pose!), computing analytical framing distance and sweeping
//! azimuth/elevation deterministically until `occluded_pct == 0%` (or minimum achievable).
//!
//! Works universally for hands, jaws, animal paws, car interiors, doorways, or props.
//! Strictly deterministic (`specula_core::dmath`, `#![forbid(unsafe_code)]`).

use specula_asset_ir::AssetIR;
use specula_core::dmath;
use specula_core::Json;
use specula_model::math3;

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
