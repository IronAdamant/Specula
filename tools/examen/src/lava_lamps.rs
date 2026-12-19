//! Fidelity benchmark: three lava lamps at rising fidelity, built and captured over MCP.
//!
//! Ported from `scripts/lava_lamps.py`:
//! - L1 basic: opaque lathe shapes, glowing colour, wax spots; no transparency.
//! - L2 transparent: metal base and cap, glass shell over a tinted liquid shell, wax spheres, light.
//! - L3 realistic: ray-marched `lava_lamp` material with refraction, absorption, merging wax.
//!
//! ```text
//! cargo run -p specula-examen -- lava-lamps [--port 7471] [--out DIR] [--no-build] [--plain]
//! ```

use std::path::Path;

use specula_core::Json;

use crate::cli::Args;
use crate::native::mcp::{url_for, Mcp};

pub const WAX: &str = "#ff3d12";
pub const LIQUID: &str = "#ffb31a";
pub const METAL: &str = "#8a8f98";

pub const R: f64 = 0.055;
pub const GLOBE_H: f64 = 0.24;
pub const BASE_H: f64 = 0.132;

pub const BASE: &[[f64; 2]] = &[
    [0.0, 0.0],
    [0.066, 0.0],
    [0.068, 0.006],
    [0.066, 0.012],
    [0.038, 0.125],
    [0.040, 0.128],
    [0.036, BASE_H],
    [0.0, BASE_H],
];

pub const CAP: &[[f64; 2]] = &[
    [0.0, 0.0],
    [0.026, 0.0],
    [0.026, 0.004],
    [0.009, 0.062],
    [0.0, 0.066],
];

pub struct ShotSpec {
    pub name: &'static str,
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub fov_y_deg: f64,
    pub width: u32,
    pub height: u32,
    pub time_s: f64,
}

pub const SHOTS: &[ShotSpec] = &[
    ShotSpec { name: "all", eye: [0.0, 0.36, 1.05], target: [0.0, 0.19, 0.0], fov_y_deg: 38.0, width: 1600, height: 900, time_s: 8.0 },
    ShotSpec { name: "l1", eye: [-0.42, 0.27, 0.62], target: [-0.42, 0.21, 0.0], fov_y_deg: 42.0, width: 900, height: 1100, time_s: 8.0 },
    ShotSpec { name: "l2", eye: [0.0, 0.27, 0.62], target: [0.0, 0.21, 0.0], fov_y_deg: 42.0, width: 900, height: 1100, time_s: 8.0 },
    ShotSpec { name: "l3_t08", eye: [0.42, 0.27, 0.62], target: [0.42, 0.21, 0.0], fov_y_deg: 42.0, width: 900, height: 1100, time_s: 8.0 },
    ShotSpec { name: "l3_t30", eye: [0.42, 0.27, 0.62], target: [0.42, 0.21, 0.0], fov_y_deg: 42.0, width: 900, height: 1100, time_s: 30.0 },
    ShotSpec { name: "l3_t55", eye: [0.42, 0.27, 0.62], target: [0.42, 0.21, 0.0], fov_y_deg: 42.0, width: 900, height: 1100, time_s: 55.0 },
];

pub fn shot_json(shot: &ShotSpec, width: u32, height: u32) -> Json {
    Json::obj([
        ("eye", vec3(shot.eye)),
        ("target", vec3(shot.target)),
        ("fov_y_deg", Json::Num(shot.fov_y_deg)),
        ("width", Json::Num(width as f64)),
        ("height", Json::Num(height as f64)),
        ("time_s", Json::Num(shot.time_s)),
        ("max_subjects", Json::Num(1.0)),
    ])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn profile_json(pts: &[[f64; 2]]) -> Json {
    Json::arr(pts.iter().map(|p| Json::arr([Json::Num(p[0]), Json::Num(p[1])])))
}

pub fn globe(scale: f64) -> Json {
    let pts = [
        [0.62 * R, 0.0015],
        [0.92 * R, 0.24 * GLOBE_H],
        [0.985 * R, 0.28 * GLOBE_H],
        [0.985 * R, 0.32 * GLOBE_H],
        [0.94 * R, 0.36 * GLOBE_H],
        [0.42 * R, GLOBE_H - 0.0015],
    ];
    Json::arr(pts.iter().map(|p| Json::arr([Json::Num(p[0] * scale), Json::Num(p[1])])))
}

pub fn clear_world(m: &mut Mcp) -> Result<(), String> {
    let tools = m.tools()?;
    if !tools.iter().any(|t| t == "world_query") {
        let list = m.json("world_list", Json::obj([] as [(&str, Json); 0]))?;
        if let Some(ents) = list.get("entities").and_then(Json::as_array) {
            for e in ents {
                if let Some(id) = e.get("id").cloned() {
                    m.call("world_delete", Json::obj([("id", id)]))?;
                }
            }
        }
        return Ok(());
    }
    loop {
        let page = m.json(
            "world_query",
            Json::obj([
                ("fields", Json::arr([Json::from("id"), Json::from("path")])),
                ("limit", Json::Num(500.0)),
            ]),
        )?;
        let top: Vec<Json> = page
            .get("items")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|e| e.get("path").and_then(Json::as_str).is_some_and(|p| p.matches('/').count() == 1))
                    .filter_map(|e| Some(Json::obj([("op", Json::from("delete")), ("id", e.get("id")?.clone())])))
                    .take(1000)
                    .collect()
            })
            .unwrap_or_default();
        if top.is_empty() {
            return Ok(());
        }
        m.call("world_batch", Json::obj([("ops", Json::Arr(top))]))?;
    }
}

fn spawn_spot(m: &mut Mcp, x: f64, name: &str) -> Result<(), String> {
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from(name)),
            ("position", vec3([x, 0.001, 0.0])),
            ("scale", Json::Num(0.26)),
            ("material", Json::from("blob_shadow")),
            ("opacity", Json::Num(0.55)),
        ]),
    )?;
    Ok(())
}

fn spawn_base_and_cap(m: &mut Mcp, x: f64, tag: &str, metal: bool) -> Result<(), String> {
    for (suffix, y, profile) in [("base", 0.0, BASE), ("cap", BASE_H + GLOBE_H, CAP)] {
        let mut pairs = vec![
            ("shape", Json::from("lathe")),
            ("name", Json::from(format!("{tag}_{suffix}"))),
            ("position", vec3([x, y, 0.0])),
            ("profile", profile_json(profile)),
            ("segments", Json::Num(48.0)),
            ("color", Json::from(METAL)),
        ];
        if metal {
            pairs.push(("metallic", Json::Num(0.85)));
            pairs.push(("roughness", Json::Num(0.42)));
            pairs.push(("specular", Json::Num(1.0)));
        }
        m.call("world_spawn", Json::obj(pairs))?;
    }
    Ok(())
}

/// Builds the three-lamp benchmark scene on the connected engine (clears the world first).
pub fn build(m: &mut Mcp, plain: bool) -> Result<(), String> {
    clear_world(m)?;
    let mut env = vec![
        ("sun_direction", vec3([-0.3, 0.8, 0.5])),
        ("sun_color", Json::from("#9fb4ff")),
        ("sun_intensity", Json::Num(0.06)),
        ("ambient_color", Json::from("#6d7a99")),
        ("ambient_intensity", Json::Num(0.035)),
        ("exposure", Json::Num(1.3)),
        ("tonemap", Json::Bool(true)),
        ("background", Json::from("#050608")),
    ];
    if !plain {
        env.push((
            "bloom",
            Json::obj([
                ("enabled", Json::Bool(true)),
                ("threshold", Json::Num(1.2)),
                ("knee", Json::Num(0.6)),
                ("intensity", Json::Num(0.55)),
                ("levels", Json::Num(6.0)),
            ]),
        ));
        env.push(("fxaa", Json::Bool(true)));
    }
    m.call("world_env", Json::obj(env))?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from("table")),
            ("scale", vec3([1.8, 1.0, 0.9])),
            ("color", Json::from("#4a3122")),
            ("specular", Json::Num(0.35)),
            ("roughness", Json::Num(0.35)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("quad")),
            ("name", Json::from("wall")),
            ("position", vec3([0.0, 0.6, -0.4])),
            ("rotation_deg", vec3([90.0, 0.0, 0.0])),
            ("scale", vec3([1.8, 1.0, 1.2])),
            ("color", Json::from("#2a2c31")),
        ]),
    )?;
    let y0 = BASE_H;

    // L1 basic: everything opaque.
    let x = -0.42;
    spawn_spot(m, x, "l1_shadow")?;
    spawn_base_and_cap(m, x, "l1", false)?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("lathe")),
            ("name", Json::from("l1_globe")),
            ("position", vec3([x, y0, 0.0])),
            ("profile", globe(1.0)),
            ("segments", Json::Num(32.0)),
            ("color", Json::from(LIQUID)),
            ("emissive", Json::Num(0.45)),
        ]),
    )?;
    for (i, (dx, dy, dz, s)) in [
        (0.022, 0.05, 0.033, 0.040),
        (-0.03, 0.12, 0.022, 0.032),
        (0.008, 0.19, 0.016, 0.022),
    ]
    .into_iter()
    .enumerate()
    {
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sphere")),
                ("name", Json::from(format!("l1_wax_{i}"))),
                ("position", vec3([x + dx, y0 + dy, dz])),
                ("scale", Json::Num(s)),
                ("color", Json::from(WAX)),
                ("emissive", Json::Num(0.8)),
            ]),
        )?;
    }

    // L2 transparent: metal, glass over tinted liquid, wax inside, warm light.
    let x = 0.0;
    spawn_spot(m, x, "l2_shadow")?;
    spawn_base_and_cap(m, x, "l2", true)?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("lathe")),
            ("name", Json::from("l2_glass")),
            ("position", vec3([x, y0, 0.0])),
            ("profile", globe(1.0)),
            ("segments", Json::Num(48.0)),
            ("color", Json::from("#ffffff")),
            ("material", Json::from("glass")),
            ("opacity", Json::Num(0.05)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("lathe")),
            ("name", Json::from("l2_liquid")),
            ("position", vec3([x, y0, 0.0])),
            ("profile", globe(0.93)),
            ("segments", Json::Num(48.0)),
            ("color", Json::from(LIQUID)),
            ("material", Json::from("glass")),
            ("opacity", Json::Num(0.4)),
            ("emissive", Json::Num(0.5)),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sphere")),
            ("name", Json::from("l2_pool")),
            ("position", vec3([x, y0 + 0.012, 0.0])),
            ("scale", vec3([0.062, 0.03, 0.062])),
            ("color", Json::from(WAX)),
            ("emissive", Json::Num(1.4)),
        ]),
    )?;
    for (i, (dx, dy, dz, s)) in [
        (0.012, 0.065, 0.006, vec3([0.03, 0.042, 0.03])),
        (-0.01, 0.13, -0.005, Json::Num(0.026)),
        (0.004, 0.2, 0.0, Json::Num(0.017)),
    ]
    .into_iter()
    .enumerate()
    {
        m.call(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("sphere")),
                ("name", Json::from(format!("l2_wax_{i}"))),
                ("position", vec3([x + dx, y0 + dy, dz])),
                ("scale", s),
                ("color", Json::from(WAX)),
                ("emissive", Json::Num(1.2)),
            ]),
        )?;
    }
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("sphere")),
            ("name", Json::from("l2_bulb")),
            ("position", vec3([x, y0 + 0.06, 0.0])),
            ("scale", Json::Num(0.001)),
            ("color", Json::from("#ffb050")),
            ("light", Json::obj([("intensity", Json::Num(0.03)), ("range", Json::Num(2.0))])),
        ]),
    )?;

    // L3 realistic: ray-marched lava_lamp proxy.
    let x = 0.42;
    spawn_spot(m, x, "l3_shadow")?;
    spawn_base_and_cap(m, x, "l3", true)?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("l3_lamp")),
            ("position", vec3([x, y0 + GLOBE_H / 2.0, 0.0])),
            ("scale", vec3([3.2 * R, GLOBE_H, 3.2 * R])),
            ("color", Json::from(WAX)),
            ("color2", Json::from(LIQUID)),
            ("material", Json::from("lava_lamp")),
            ("emissive", Json::Num(2.4)),
            ("seed", Json::Num(1.0)),
            (
                "light",
                Json::obj([
                    ("intensity", Json::Num(0.03)),
                    ("range", Json::Num(2.0)),
                    ("color", Json::from("#ff9a40")),
                    ("offset", vec3([0.0, -0.25, 0.0])),
                ]),
            ),
        ]),
    )?;
    Ok(())
}

pub fn main(mut args: Args) -> i32 {
    let parsed = (|| -> Result<_, String> {
        let port = args.number("--port", 7471)?;
        let out = args.value("--out")?.map(|p| crate::run::absolute_path(Path::new(&p)));
        let no_build = args.flag("--no-build");
        let plain = args.flag("--plain");
        args.done()?;
        Ok((port, out, no_build, plain))
    })();
    let (port, out, no_build, plain) = match parsed {
        Ok(p) => p,
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    let res = (|| -> Result<(), String> {
        let mut m = Mcp::connect(&url_for(port), "lava-lamps", true, Some("all"))?;
        if !no_build {
            build(&mut m, plain)?;
        }
        m.call(
            "window_view",
            Json::obj([
                ("eye", vec3([0.0, 0.36, 1.05])),
                ("target", vec3([0.0, 0.19, 0.0])),
                ("fov_y_deg", Json::Num(38.0)),
            ]),
        )?;
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        for shot in SHOTS {
            let packet = m.frame(shot_json(shot, shot.width, shot.height))?;
            let src = packet
                .get("image")
                .and_then(|im| im.get("path"))
                .and_then(Json::as_str)
                .ok_or_else(|| format!("{} missing image.path", shot.name))?;
            let shown = if let Some(dir) = &out {
                let dest = dir.join(format!("{}.png", shot.name));
                std::fs::copy(src, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
                dest.display().to_string()
            } else {
                src.to_owned()
            };
            let warnings = packet.get("warnings").map_or_else(|| "[]".to_owned(), ToString::to_string);
            println!("{}: {shown} warnings={warnings}", shot.name);
        }
        Ok(())
    })();
    match res {
        Ok(()) => 0,
        Err(e) => {
            println!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_and_globe_profile_match_benchmark_contract() {
        assert_eq!(SHOTS.len(), 6);
        assert_eq!(SHOTS[0].name, "all");
        assert_eq!(SHOTS[5].name, "l3_t55");
        assert_eq!(globe(1.0).as_array().unwrap().len(), 6);
        assert_eq!(BASE.len(), 8);
        assert_eq!(CAP.len(), 5);
    }
}
