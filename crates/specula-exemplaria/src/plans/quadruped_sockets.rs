#![forbid(unsafe_code)]

//! Parametric anatomical attachment geometry & socket solver for quadrupeds (`DISC-B8`).
//!
//! Derives closed, watertight (`0` open edges, `0` turned faces) maxillary (`head`, downward `-Y`
//! crowns) and mandibular (`jaw`, upward `+Y` crowns) parabolic dental arches, full-length fleshy
//! tongue, upper/lower orbital palpebral eyelid rims, and 4x4 distal paw-digit curved claws
//! directly from grounded cranial, orbital, and paw landmarks (`y = 0` at ground plane).

use crate::draw::round;
use crate::error::Error;
use crate::plan::Unit;
use crate::write::{m, ratio, v3, Writing};
use specula_core::{dmath, Json};

type D3 = [f64; 3];
/// `(toe_ring_center, paw_half_width, digit_len, digit_rad, spread, direction)` in grounded metres.
pub type PawSpec = (D3, f64, f64, f64, f64, D3);
/// `(socket_name, bone_name, at_m, forward_dir, up_dir, radius_m)`.
pub type SocketRow = (String, &'static str, D3, D3, D3, f64);

/// Grounded (`y = 0` at support plane) cranial, orbital, and distal paw landmarks of a quadruped.
#[derive(Clone, Debug)]
pub struct QuadrupedAnatomy {
    pub overall: f64,
    pub muzzle_z: [f64; 2],
    pub muzzle_y: [f64; 2],
    pub muzzle_rx: [f64; 2],
    pub muzzle_ry_up: [f64; 2],
    pub muzzle_ry_dn: [f64; 2],
    pub eye_center_l: D3,
    pub eye_radius: f64,
    pub eye_forward_l: D3,
    pub has_mouth: bool,
    pub has_digits: bool,
    pub fore_paw_l: PawSpec,
    pub hind_paw_l: PawSpec,
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn add3(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale3(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn cross3(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn unit3(v: D3) -> D3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

fn tapered_sweep(radius: f64, scale_xy: [f64; 2], path: &[D3], scales: &[f64]) -> Json {
    let r = round(radius.max(0.0008), Unit::Metre);
    let prof = Json::obj([("sides", Json::from(22)), ("radius", Json::from(r)), ("scale", Json::arr([ratio(scale_xy[0]), ratio(scale_xy[1])]))]);
    Json::obj([
        ("op", Json::from("sweep")),
        ("profile", prof),
        ("path", Json::arr(path.iter().copied().map(v3))),
        ("scales", Json::arr(scales.iter().copied().map(ratio))),
        ("caps", Json::from(false)),
        ("smooth", Json::from(3)),
    ])
}

fn mirror_x_ops() -> Vec<Json> {
    vec![Json::obj([("op", Json::from("mirror")), ("axis", Json::from("x")), ("keep", Json::from(true))])]
}

impl QuadrupedAnatomy {
    fn muzzle_at(&self, u: f64) -> (f64, f64, f64, f64, f64, f64, f64) {
        let z = lerp(self.muzzle_z[0], self.muzzle_z[1], u);
        let cy = lerp(self.muzzle_y[0], self.muzzle_y[1], u);
        let rx = lerp(self.muzzle_rx[0], self.muzzle_rx[1], u);
        let ry_u = lerp(self.muzzle_ry_up[0], self.muzzle_ry_up[1], u);
        let ry_d = lerp(self.muzzle_ry_dn[0], self.muzzle_ry_dn[1], u);
        // Split-col 5 (`az = 112.5 deg`) stomion height and Catmull-Clark chin floor (`~0.90 * ry_d`).
        let stomion_y = cy - 0.36 * ry_d;
        let chin_y = cy - 0.90 * ry_d;
        (z, cy, rx, ry_u, ry_d, stomion_y, chin_y)
    }

    fn orbital_frame(&self) -> (D3, D3, D3) {
        let fwd = unit3(self.eye_forward_l);
        let sx = if self.eye_center_l[0] >= 0.0 { 1.0 } else { -1.0 };
        let e_out = unit3([sx * 0.62 + fwd[0] * 0.38, fwd[1] * 0.15, fwd[2] * 0.72]);
        let e_med = unit3([-e_out[2], 0.0, e_out[0]]);
        let e_up = unit3(cross3(e_out, e_med));
        (e_out, e_med, e_up)
    }

    fn eyelid_arc(&self, upper: bool) -> [D3; 5] {
        let (e_out, e_med, e_up) = self.orbital_frame();
        let r_arc = self.eye_radius * if upper { 1.03 } else { 1.02 };
        let thetas: [f64; 5] = [-66.0, -33.0, 0.0, 33.0, 66.0];
        std::array::from_fn(|i| {
            let th = thetas[i];
            let arch = dmath::sin_cos_f64((th * 0.92).to_radians()).1;
            let phi: f64 = if upper { 6.0 + 32.0 * arch } else { -4.0 - 28.0 * arch };
            let (sth, cth) = dmath::sin_cos_f64(th.to_radians());
            let (sph, cph) = dmath::sin_cos_f64(phi.to_radians());
            let horiz = add3(scale3(e_out, cth), scale3(e_med, sth));
            let dir = unit3(add3(scale3(horiz, cph), scale3(e_up, sph)));
            let inset = if i == 0 || i == 4 { 0.86 } else { 1.0 };
            add3(self.eye_center_l, scale3(dir, r_arc * inset))
        })
    }

    fn paw_claw_path(&self, paw: &PawSpec, toe_idx: usize, side_sign: f64) -> (D3, [D3; 5], f64) {
        let (c, hw, dlen, drad, spread, dir_raw) = *paw;
        let s_frac = 1.0 - 2.0 * (toe_idx as f64 / 3.0);
        let ddir = unit3(dir_raw);
        let lat = unit3(cross3([0.0, 1.0, 0.0], ddir));
        let tdir = unit3(add3(ddir, scale3(lat, s_frac * spread)));
        let mid_boost = 1.0 + 0.14 * (1.0 - s_frac * s_frac);
        let reach = dlen * mid_boost;
        let qc = [
            c[0] + s_frac * 0.66 * hw,
            (c[1] - 0.08 * hw).max(0.85 * drad),
            c[2] + 0.34 * hw,
        ];
        let y_floor = (0.0022 * self.overall).max(0.0012);
        let claw_len = (0.52 * dlen).max(0.006 * self.overall);
        let r_claw = (0.34 * drad).max(0.0012 * self.overall);
        let p0 = [qc[0] + tdir[0] * 0.58 * reach, (qc[1] + tdir[1] * 0.58 * reach + 0.24 * drad).max(y_floor + 0.004), qc[2] + tdir[2] * 0.58 * reach];
        let p1 = [qc[0] + tdir[0] * 0.84 * reach, (qc[1] + tdir[1] * 0.84 * reach + 0.18 * drad).max(y_floor + 0.003), qc[2] + tdir[2] * 0.84 * reach];
        let p2 = [p1[0] + tdir[0] * 0.34 * claw_len, (p1[1] - 0.18 * claw_len).max(y_floor + 0.0022), p1[2] + tdir[2] * 0.34 * claw_len];
        let p3 = [p1[0] + tdir[0] * 0.68 * claw_len, (p1[1] - 0.52 * claw_len).max(y_floor + 0.0010), p1[2] + tdir[2] * 0.68 * claw_len];
        let p4 = [p1[0] + tdir[0] * 0.94 * claw_len, y_floor, p1[2] + tdir[2] * 0.94 * claw_len];
        let flip = |p: D3| [p[0] * side_sign, p[1], p[2]];
        (flip(p1), [flip(p0), flip(p1), flip(p2), flip(p3), flip(p4)], r_claw)
    }

    /// Computes all named attachment sockets `(name, bone, at, forward, up, radius)` in grounded space.
    pub fn sockets(&self) -> Vec<SocketRow> {
        let mut out = Vec::new();
        let up_lid = self.eyelid_arc(true)[2];
        let lo_lid = self.eyelid_arc(false)[2];
        let fwd_l = unit3(self.eye_forward_l);
        for (suf, sx) in [("l", 1.0), ("r", -1.0)] {
            let f = [fwd_l[0] * sx, fwd_l[1], fwd_l[2]];
            out.push((format!("orbit.eyelid_upper_{suf}"), "head", [up_lid[0] * sx, up_lid[1], up_lid[2]], f, [0.0, 1.0, 0.0], 0.28 * self.eye_radius));
            out.push((format!("orbit.eyelid_lower_{suf}"), "head", [lo_lid[0] * sx, lo_lid[1], lo_lid[2]], f, [0.0, -1.0, 0.0], 0.24 * self.eye_radius));
        }
        if self.has_mouth {
            let mlen = (self.muzzle_z[1] - self.muzzle_z[0]).abs().max(0.01 * self.overall);
            let (zc_u, _, rxc_u, ryu_u, ryd_u, st_u, _) = self.muzzle_at(0.74);
            let (zc_l, _, rxc_l, _, ryd_l, st_l, _) = self.muzzle_at(0.81);
            for (suf, sx) in [("l", 1.0), ("r", -1.0)] {
                out.push((format!("jaw.upper.canine_{suf}"), "head", [sx * 0.64 * rxc_u, st_u + 0.08 * ryu_u, zc_u], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0], 0.14 * ryd_u));
                out.push((format!("jaw.lower.canine_{suf}"), "jaw", [sx * 0.54 * rxc_l, st_l - 0.10 * ryd_l, zc_l], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.13 * ryd_l));
                for (idx, s) in [(1, 0.26), (2, 0.68)] {
                    let (_, _, rxt, ryut, rydt, stt, _) = self.muzzle_at(0.94);
                    let zu = self.muzzle_z[1] - (0.07 + 0.09 * s * s) * mlen;
                    let zl = self.muzzle_z[1] - (0.13 + 0.09 * s * s) * mlen;
                    out.push((format!("jaw.upper.incisor_{suf}_{idx}"), "head", [sx * s * 0.54 * rxt, stt + 0.06 * ryut, zu], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0], 0.08 * rydt));
                    out.push((format!("jaw.lower.incisor_{suf}_{idx}"), "jaw", [sx * s * 0.48 * rxt, stt - 0.08 * rydt, zl], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.075 * rydt));
                }
                for (idx, u) in [(1, 0.24), (2, 0.42), (3, 0.58)] {
                    let (zu, _, rxu, ryuu, rydu, stu, _) = self.muzzle_at(u);
                    let (zl, _, rxl, _, rydl, stl, _) = self.muzzle_at(u + 0.02);
                    out.push((format!("jaw.upper.carnassial_{suf}_{idx}"), "head", [sx * 0.63 * rxu, stu + 0.06 * ryuu, zu], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0], 0.11 * rydu));
                    out.push((format!("jaw.lower.carnassial_{suf}_{idx}"), "jaw", [sx * 0.55 * rxl, stl - 0.08 * rydl, zl], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.10 * rydl));
                }
            }
            let (zt, _, rxt, _, rydt, stt, _) = self.muzzle_at(0.50);
            out.push(("jaw.lower.tongue".into(), "jaw", [0.0, stt - 0.13 * rydt, zt], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.34 * rxt));
        }
        if self.has_digits {
            for (tag, bone, paw, sx) in [
                ("fl", "front_paw_l", &self.fore_paw_l, 1.0),
                ("fr", "front_paw_r", &self.fore_paw_l, -1.0),
                ("bl", "hind_paw_l", &self.hind_paw_l, 1.0),
                ("br", "hind_paw_r", &self.hind_paw_l, -1.0),
            ] {
                for ti in 0..4 {
                    let (anchor, pts, rad) = self.paw_claw_path(paw, ti, sx);
                    let fwd = unit3([pts[4][0] - pts[1][0], pts[4][1] - pts[1][1], pts[4][2] - pts[1][2]]);
                    out.push((format!("paw.{tag}.claw_{}", ti + 1), bone, anchor, fwd, [0.0, 1.0, 0.0], rad));
                }
            }
        }
        out
    }

    /// Serializes [`Self::sockets`] into the recipe `"sockets"` JSON block format.
    pub fn sockets_json(&self) -> Json {
        Json::obj(self.sockets().into_iter().map(|(name, bone, at, fwd, up, rad)| {
            (name, Json::obj([("at", v3(at)), ("bone", Json::from(bone)), ("forward", v3(fwd)), ("up", v3(up)), ("radius", m(rad))]))
        }))
    }

    /// Emits watertight orbital eyelid rims, maxillary/mandibular dental arches, tongue, and 16 claws.
    pub fn write_parts(&self, w: &mut Writing) -> Result<(), Error> {
        let r_up_lid = (0.27 * self.eye_radius).max(0.0014 * self.overall);
        let r_lo_lid = (0.23 * self.eye_radius).max(0.0012 * self.overall);
        let lid_scales = [0.0, 0.78, 1.0, 0.78, 0.0];
        w.part("eyelid_upper", "coat", "head", tapered_sweep(r_up_lid, [1.0, 0.78], &self.eyelid_arc(true), &lid_scales), mirror_x_ops())?;
        w.part("eyelid_lower", "coat", "head", tapered_sweep(r_lo_lid, [1.0, 0.76], &self.eyelid_arc(false), &lid_scales), mirror_x_ops())?;

        if self.has_mouth {
            self.write_jaw_arches(w)?;
        }
        if self.has_digits {
            let claw_scales = [0.0, 0.88, 1.0, 0.64, 0.0];
            for (tag, bone, paw, sx) in [
                ("fl", "front_paw_l", &self.fore_paw_l, 1.0),
                ("fr", "front_paw_r", &self.fore_paw_l, -1.0),
                ("bl", "hind_paw_l", &self.hind_paw_l, 1.0),
                ("br", "hind_paw_r", &self.hind_paw_l, -1.0),
            ] {
                for ti in 0..4 {
                    let (_, pts, rad) = self.paw_claw_path(paw, ti, sx);
                    w.part(&format!("paw_{tag}_claw_{}", ti + 1), "claw", bone, tapered_sweep(rad, [0.82, 1.0], &pts, &claw_scales), Vec::new())?;
                }
            }
        }
        Ok(())
    }

    fn write_jaw_arches(&self, w: &mut Writing) -> Result<(), Error> {
        let mlen = (self.muzzle_z[1] - self.muzzle_z[0]).abs().max(0.012 * self.overall);
        let fang_scales = [0.0, 0.92, 1.0, 0.68, 0.0];
        let tooth_scales = [0.0, 0.90, 1.0, 0.0];

        // Upper canine (`head`, downward `-Y` curved crown strictly bounded above ventral chin).
        let (zu, _, rxu, ryuu, rydu, stu, chinu) = self.muzzle_at(0.74);
        let xu = 0.64 * rxu;
        let yu_root = stu + 0.22 * ryuu;
        let yu_tip = (stu - 0.34 * rydu).max(chinu + 0.22 * rydu);
        let ru_fang = (0.14 * rydu).max(0.0014 * self.overall);
        let up_fang = [
            [xu * 0.96, yu_root, zu + 0.015 * mlen],
            [xu, stu + 0.05 * ryuu, zu],
            [xu * 1.01, lerp(stu, yu_tip, 0.45), zu - 0.025 * mlen],
            [xu * 0.98, lerp(stu, yu_tip, 0.78), zu - 0.045 * mlen],
            [xu * 0.94, yu_tip, zu - 0.060 * mlen],
        ];
        w.part("upper_canines", "underside", "head", tapered_sweep(ru_fang, [0.86, 1.0], &up_fang, &fang_scales), mirror_x_ops())?;

        // Lower canine (`jaw`, upward `+Y` curved crown slotting anterior to upper canine).
        let (zl, _, rxl, ryul, rydl, stl, _) = self.muzzle_at(0.81);
        let xl = 0.53 * rxl;
        let yl_root = stl - 0.26 * rydl;
        let yl_tip = stl + 0.20 * ryul;
        let rl_fang = (0.13 * rydl).max(0.0013 * self.overall);
        let lo_fang = [
            [xl * 0.95, yl_root, zl - 0.015 * mlen],
            [xl, stl - 0.06 * rydl, zl],
            [xl * 1.01, lerp(stl, yl_tip, 0.45), zl + 0.015 * mlen],
            [xl * 0.99, lerp(stl, yl_tip, 0.78), zl + 0.022 * mlen],
            [xl * 0.96, yl_tip, zl + 0.025 * mlen],
        ];
        w.part("lower_canines", "underside", "jaw", tapered_sweep(rl_fang, [0.86, 1.0], &lo_fang, &fang_scales), mirror_x_ops())?;

        // Parabolic premaxillary (`head`, `-Y`) and mandibular (`jaw`, `+Y`) incisor rows.
        let (_, _, rxt, ryut, rydt, stt, _) = self.muzzle_at(0.94);
        let r_inc = (0.082 * rydt).max(0.0010 * self.overall);
        for (idx, s) in [(1, 0.26), (2, 0.68)] {
            let x_iu = s * 0.54 * rxt;
            let z_iu = self.muzzle_z[1] - (0.07 + 0.09 * s * s) * mlen;
            let iu_pts = [
                [x_iu, stt + 0.18 * ryut, z_iu],
                [x_iu, stt + 0.03 * ryut, z_iu + 0.006 * mlen],
                [x_iu, stt - 0.08 * rydt, z_iu + 0.008 * mlen],
                [x_iu, stt - 0.17 * rydt, z_iu + 0.006 * mlen],
            ];
            w.part(&format!("upper_incisor_{idx}"), "underside", "head", tapered_sweep(r_inc, [1.0, 0.84], &iu_pts, &tooth_scales), mirror_x_ops())?;

            let x_il = s * 0.48 * rxt;
            let z_il = self.muzzle_z[1] - (0.13 + 0.09 * s * s) * mlen;
            let il_pts = [
                [x_il, stt - 0.20 * rydt, z_il],
                [x_il, stt - 0.05 * rydt, z_il + 0.006 * mlen],
                [x_il, stt + 0.05 * ryut, z_il + 0.010 * mlen],
                [x_il, stt + 0.14 * ryut, z_il + 0.012 * mlen],
            ];
            w.part(&format!("lower_incisor_{idx}"), "underside", "jaw", tapered_sweep(r_inc * 0.94, [1.0, 0.84], &il_pts, &tooth_scales), mirror_x_ops())?;
        }

        // Diverging parabolic carnassial cheek teeth (`head` `-Y`, `jaw` `+Y`).
        for (idx, u) in [(1, 0.24), (2, 0.42), (3, 0.58)] {
            let (z_cu, _, rx_cu, ryu_cu, ryd_cu, st_cu, _) = self.muzzle_at(u);
            let x_cu = 0.63 * rx_cu;
            let r_cu = (0.115 * ryd_cu).max(0.0011 * self.overall);
            let cu_pts = [
                [x_cu, st_cu + 0.18 * ryu_cu, z_cu],
                [x_cu, st_cu + 0.02 * ryu_cu, z_cu],
                [x_cu, st_cu - 0.11 * ryd_cu, z_cu],
                [x_cu, st_cu - 0.22 * ryd_cu, z_cu],
            ];
            w.part(&format!("upper_carnassial_{idx}"), "underside", "head", tapered_sweep(r_cu, [0.76, 1.15], &cu_pts, &tooth_scales), mirror_x_ops())?;

            let (z_cl, _, rx_cl, ryu_cl, ryd_cl, st_cl, _) = self.muzzle_at(u + 0.02);
            let x_cl = 0.55 * rx_cl;
            let r_cl = (0.105 * ryd_cl).max(0.0010 * self.overall);
            let cl_pts = [
                [x_cl, st_cl - 0.20 * ryd_cl, z_cl],
                [x_cl, st_cl - 0.04 * ryd_cl, z_cl],
                [x_cl, st_cl + 0.08 * ryu_cl, z_cl],
                [x_cl, st_cl + 0.19 * ryu_cl, z_cl],
            ];
            w.part(&format!("lower_carnassial_{idx}"), "underside", "jaw", tapered_sweep(r_cl, [0.76, 1.15], &cl_pts, &tooth_scales), mirror_x_ops())?;
        }

        // Full-length sculpted fleshy tongue filling the mandibular floor (`u = 0.10 -> 0.80`).
        let tongue_us = [0.10, 0.28, 0.50, 0.68, 0.80];
        let tongue_pts: [D3; 5] = std::array::from_fn(|i| {
            let u = tongue_us[i];
            let (zt, _, _, _, ryd_t, st_t, _) = self.muzzle_at(u);
            let arch = if i == 2 { 0.04 * ryd_t } else { 0.0 };
            [0.0, st_t - 0.14 * ryd_t + arch, zt]
        });
        let r_tongue = (0.36 * self.muzzle_rx[0].min(self.muzzle_rx[1] * 1.45)).max(0.0025 * self.overall);
        let t_scales = [0.0, 0.86, 1.0, 0.84, 0.0];
        w.part("oral_tongue", "claw", "jaw", tapered_sweep(r_tongue, [1.0, 0.66], &tongue_pts, &t_scales), Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use crate::kind::Kind;
    use crate::plan::resolve;
    use crate::tests_build::ByStyle;
    use crate::write::expand;
    use specula_model::inversa::{self, Nested};
    use specula_model::{build, BuildParams, Style};

    #[test]
    fn predator_anatomy_sockets_scale_watertight_and_grounded_from_065_to_115m() {
        let style = Style::parse(
            r##"{
              "style": "predator_socket_test",
              "materials": {
                "coat": { "color": "#584f4a", "roughness": 0.80 },
                "underside": { "color": "#ede6d6", "roughness": 0.25 },
                "eye": { "color": "#e8a224", "roughness": 0.16 },
                "claw": { "color": "#1e1b1f", "roughness": 0.36 }
              },
              "roles": { "coat": "coat", "underside": "underside", "eye": "eye", "claw": "claw" }
            }"##,
        )
        .expect("style");

        for wh in [0.65_f64, 0.88, 1.15] {
            let kind_src = format!(
                r#"{{
                  "kind": 1, "name": "stalker_probe", "plan": "quadruped", "about": "predator socket probe",
                  "anatomy_sockets": "predator",
                  "size": {{ "withers_height": {{ "mean": {wh}, "sd": 0.02, "unit": "m", "own": "test" }} }}
                }}"#
            );
            let resolved = resolve(&Kind::parse(&kind_src).expect("parse"), None).expect("resolve");
            let exp = expand(&resolved, None, &ByStyle(&style), "test").expect("expand");
            assert!(exp.recipe.contains("\"upper_canines\"") && exp.recipe.contains("\"lower_canines\""));
            assert!(exp.recipe.contains("\"eyelid_upper\"") && exp.recipe.contains("\"paw_fl_claw_4\""));

            let model = build(&exp.recipe, &BuildParams::new(&style)).expect("build predator");
            assert_eq!(model.open_edges, 0, "wh={wh}: open edges");
            let lod0 = &model.lods[0];
            let inv = inversa::by_winding(&lod0.positions, &lod0.indices, Nested::Unknown);
            assert_eq!(inv.count, 0, "wh={wh}: {} turned faces", inv.count);
            let min_y = f64::from(model.bounds.min[1]);
            assert!(min_y.abs() <= 0.001, "wh={wh}: grounded min_y={min_y:.5} m");
        }
    }
}
