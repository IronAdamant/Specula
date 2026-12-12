//! Shared deterministic rigid-part builders for Stage M plans (`tracked`, `arm`, `hover`,
//! `walker`, `skeleton`). Every primitive emitted is closed, watertight and rounded to the
//! recipe's grid (0.1 mm / 0.01 deg) using `specula_core::dmath` and IEEE `f64::sqrt`.

use crate::draw::round;
use crate::error::Error;
use crate::plan::Unit;
use crate::write::{m, v3, Writing};
use specula_core::{dmath, Json};

/// Standard gravity, m/s² (for Froude-scaled speeds).
pub const G: f64 = 9.806_65;

/// Euler `[rx, ry, 0]` in degrees (applied X then Y then Z by `specula-model`) that maps `+Y`
/// onto the unit direction of `dir`.
pub fn rot_y_to(dir: [f64; 3]) -> [f64; 3] {
    let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if l < 1e-12 {
        return [0.0; 3];
    }
    let (ux, uy, uz) = (dir[0] / l, dir[1] / l, dir[2] / l);
    let horiz = (ux * ux + uz * uz).sqrt();
    let rx = dmath::atan2_f64(horiz, uy).to_degrees();
    let ry = if horiz > 1e-9 { dmath::atan2_f64(ux, uz).to_degrees() } else { 0.0 };
    [round(rx, Unit::Degree), round(ry, Unit::Degree), 0.0]
}

fn deg_v3(d: [f64; 3]) -> Json {
    Json::arr(d.map(|x| Json::from(round(x, Unit::Degree))))
}

fn op_move(by: [f64; 3]) -> Json {
    Json::obj([("op", Json::from("move")), ("by", v3(by))])
}

fn op_rot(deg: [f64; 3]) -> Json {
    Json::obj([("op", Json::from("rotate")), ("deg", deg_v3(deg))])
}

/// A box of `size` with optional `bevel` (clamped to a quarter of the thinnest side, omitted
/// below 0.5 mm), bottom-face centred at `at`.
pub fn box_bevel(w: &mut Writing, name: &str, role: &str, bone: &str, size: [f64; 3], bevel: f64, at: [f64; 3]) -> Result<(), Error> {
    let min_side = size[0].min(size[1]).min(size[2]);
    let bev = bevel.min(0.24 * min_side);
    let mut fields = vec![("op", Json::from("box")), ("size", v3(size))];
    if bev >= 0.0005 {
        fields.push(("bevel", m(bev)));
    }
    w.part(name, role, bone, Json::obj(fields), vec![op_move(at)])
}

/// A box of `size`, rotated by `deg` (`[rx, ry, rz]`) about its bottom-centre, then moved to `at`.
#[allow(clippy::too_many_arguments)]
pub fn box_rot(w: &mut Writing, name: &str, role: &str, bone: &str, size: [f64; 3], deg: [f64; 3], at: [f64; 3]) -> Result<(), Error> {
    let shape = Json::obj([("op", Json::from("box")), ("size", v3(size))]);
    w.part(name, role, bone, shape, vec![op_rot(deg), op_move(at)])
}

/// A rectangular beam of width `wx` and thickness `wz` spanning strictly from `a` to `b`.
#[allow(clippy::too_many_arguments)]
pub fn box_between(w: &mut Writing, name: &str, role: &str, bone: &str, a: [f64; 3], b: [f64; 3], wx: f64, wz: f64) -> Result<(), Error> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.001);
    let deg = rot_y_to(d);
    let shape = Json::obj([("op", Json::from("box")), ("size", v3([wx, len, wz]))]);
    w.part(name, role, bone, shape, vec![op_rot(deg), op_move(a)])
}

/// An upright (tapered) cylinder standing at `at` (bottom centre) of height `h`.
#[allow(clippy::too_many_arguments)]
pub fn cyl_y(w: &mut Writing, name: &str, role: &str, bone: &str, at: [f64; 3], r0: f64, r1: f64, h: f64, sides: u32) -> Result<(), Error> {
    let mut f = vec![
        ("op", Json::from("cylinder")),
        ("radius", m(r0)),
        ("height", m(h)),
        ("sides", Json::from(sides)),
    ];
    if (r1 - r0).abs() >= 1e-4 {
        f.push(("radius_top", m(r1)));
    }
    w.part(name, role, bone, Json::obj(f), vec![op_move(at)])
}

/// A (tapered) cylinder spanning from `a` (radius `r0`) to `b` (radius `r1`).
#[allow(clippy::too_many_arguments)]
pub fn cyl_between(w: &mut Writing, name: &str, role: &str, bone: &str, a: [f64; 3], b: [f64; 3], r0: f64, r1: f64, sides: u32) -> Result<(), Error> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.001);
    let deg = rot_y_to(d);
    let mut f = vec![
        ("op", Json::from("cylinder")),
        ("radius", m(r0)),
        ("height", m(len)),
        ("sides", Json::from(sides)),
    ];
    if (r1 - r0).abs() >= 1e-4 {
        f.push(("radius_top", m(r1)));
    }
    w.part(name, role, bone, Json::obj(f), vec![op_rot(deg), op_move(a)])
}

/// A cylinder laid along +X from `x0` to `x0 + len`, with its axis through `(y, z)` and a vertex
/// at its bottom `(y - r)` when `sides` is a multiple of 4.
#[allow(clippy::too_many_arguments)]
pub fn cyl_along_x(w: &mut Writing, name: &str, role: &str, bone: &str, x0: f64, y: f64, z: f64, r: f64, len: f64, sides: u32) -> Result<(), Error> {
    let shape = Json::obj([
        ("op", Json::from("cylinder")),
        ("radius", m(r)),
        ("height", m(len)),
        ("sides", Json::from(sides)),
    ]);
    let ops = vec![
        op_rot([0.0, 180.0 / f64::from(sides), 0.0]),
        op_rot([0.0, 0.0, -90.0]),
        op_move([x0, y, z]),
    ];
    w.part(name, role, bone, shape, ops)
}

/// An icosphere centred at `center`.
#[allow(clippy::too_many_arguments)]
pub fn sphere_at(w: &mut Writing, name: &str, role: &str, bone: &str, center: [f64; 3], radius: f64, subdivisions: u32) -> Result<(), Error> {
    let shape = Json::obj([
        ("op", Json::from("sphere")),
        ("radius", m(radius)),
        ("subdivisions", Json::from(subdivisions)),
    ]);
    w.part(name, role, bone, shape, vec![op_move([center[0], center[1] - radius, center[2]])])
}

/// A horizontal torus centred at `center` (ring in the XZ plane).
#[allow(clippy::too_many_arguments)]
pub fn torus_at(w: &mut Writing, name: &str, role: &str, bone: &str, center: [f64; 3], radius: f64, tube: f64, segments: u32, sides: u32) -> Result<(), Error> {
    let shape = Json::obj([
        ("op", Json::from("torus")),
        ("radius", m(radius)),
        ("tube", m(tube)),
        ("segments", Json::from(segments)),
        ("sides", Json::from(sides)),
    ]);
    w.part(name, role, bone, shape, vec![op_move([center[0], center[1] - tube, center[2]])])
}

/// Linear interpolation between two 3D points.
pub fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
