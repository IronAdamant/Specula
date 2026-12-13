//! `plant`: ground cover, grasses, reeds, ferns, wildflowers and mosses from numbers alone
//! (docs/design/EXEMPLARIA.md, stage P; docs/design/FOLIAGE.md; research E3).
//!
//! Low-triangle alpha-cutout card clusters and light cushion geometry built strictly within
//! Intel iGPU foliage budgets (grass tufts 6–12 triangles, ferns/reeds/flowers/mosses 12–28
//! triangles), with deterministic code-generated cutout texture graphs, `collider: "none"`,
//! and height-weighted wind sway (`FOLIAGE.md`).

use crate::draw::Specimen;
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, ratio, shade_hex, v3, Writing};
use specula_core::{dmath, Json};

pub struct Plant;

/// The plan.
pub static PLAN: Plant = Plant;

static SIZE: SizeDef = SizeDef {
    name: "height",
    unit: Unit::Metre,
    mean: 0.25,
    sd: 0.04,
    range: [0.02, 5.0],
    about: "the plant's height from ground to tip",
};

const fn n(
    name: &'static str,
    unit: Unit,
    share: f64,
    exponent: f64,
    traits: &'static [(&'static str, f64)],
    range: [f64; 2],
    about: &'static str,
) -> NumberDef {
    NumberDef { name, unit, share, exponent, traits, range, about }
}

use Unit::{Degree as D, Metre as M, Ratio as R};

static NUMBERS: [NumberDef; 8] = [
    n("plant_height", M, 1.0, 1.0, &[], [0.02, 5.0], "drawn height from ground to tip (the size)"),
    n("clump_width", M, 1.35, 1.0, &[("fullness", 1.0)], [0.02, 5.0], "footprint width across the clump"),
    n("blade_width", M, 0.014, 0.7, &[], [0.001, 0.5], "single blade, leaf or leaflet width"),
    n("card_count", R, 3.0, 0.0, &[], [2.0, 12.0], "cutout cards in the clump"),
    n("arch_angle", D, 12.0, 0.0, &[], [0.01, 42.0], "outward lean or frond arch from upright"),
    n("crown_feature", M, 0.05, 0.5, &[("fullness", 0.5)], [0.005, 1.5], "flower head, reed panicle or moss cushion height"),
    n("wind_sway", M, 0.07, 0.0, &[], [0.005, 0.5], "tip sway amplitude in a strength-1 breeze (FOLIAGE.md)"),
    n("leaf_density", R, 1.0, 0.0, &[], [0.3, 2.5], "blade or leaflet fill density across a card"),
];

static TRAITS: [TraitDef; 1] = [TraitDef {
    name: "fullness",
    spread: 0.08,
    about: "clump width and crown feature size together",
}];

static ROLES: [RoleDef; 3] = [
    RoleDef { name: "leaf", hint: "#4e7a34", about: "blades, fronds or shoots" },
    RoleDef { name: "stem", hint: "#6c7f3b", about: "stalks, culms or cushion base" },
    RoleDef { name: "blossom", hint: "#e6dfba", about: "flower heads or reed plumes" },
];

static OPTIONS: [OptionDef; 1] = [OptionDef {
    name: "form",
    values: &["tuft", "reed", "fern", "flower", "moss"],
    default: "tuft",
    about: "plant silhouette and card layout",
}];

impl Plan for Plant {
    fn name(&self) -> &'static str {
        "plant"
    }
    fn about(&self) -> &'static str {
        "a low-triangle cutout plant or ground cover: grass tuft, reed, fern, wildflower or moss"
    }
    fn category(&self) -> &'static str {
        "foliage"
    }
    fn size(&self) -> &'static SizeDef {
        &SIZE
    }
    fn numbers(&self) -> &'static [NumberDef] {
        &NUMBERS
    }
    fn traits(&self) -> &'static [TraitDef] {
        &TRAITS
    }
    fn roles(&self) -> &'static [RoleDef] {
        &ROLES
    }
    fn options(&self) -> &'static [OptionDef] {
        &OPTIONS
    }
    fn motions(&self) -> &'static [MotionDef] {
        &[]
    }
    fn relations(&self) -> &'static [RelationDef] {
        &[]
    }

    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        let h = s.get("plant_height");
        let cw = s.get("clump_width");
        let bw = s.get("blade_width");
        let cards = dmath::round_f64(s.get("card_count")).clamp(2.0, 12.0) as usize;
        let arch = s.get("arch_angle").clamp(0.01, 42.0);
        let feat = s.get("crown_feature");
        let sway = s.get("wind_sway").clamp(0.005, 0.5);
        let density = s.get("leaf_density").clamp(0.3, 2.5);
        let form = s.option("form");
        let seed_yaw = s.seed.map_or(0.0, |x| ((x.wrapping_mul(37)) % 180) as f64);

        w.category("foliage");
        w.collider("none");
        w.smooth_angle(0.0);
        w.wind(sway, Some(h.clamp(0.03, 8.0)));

        let uv_scale = (h * 1.08).clamp(0.02, 100.0);
        let p = PlantDims { h, cw, cards, arch, feat, density, uv_scale, seed_yaw };
        match form {
            "reed" => write_reed(w, p)?,
            "fern" => write_fern(w, p)?,
            "flower" => write_flower(w, p)?,
            "moss" => write_moss(w, p)?,
            _ => write_tuft(w, p)?,
        }

        w.fact("height", h, "m");
        w.fact("clump_width", cw, "m");
        w.fact("blade_width", bw, "m");
        w.fact("wind_sway", sway, "m");
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct PlantDims {
    h: f64,
    cw: f64,
    cards: usize,
    arch: f64,
    feat: f64,
    density: f64,
    uv_scale: f64,
    seed_yaw: f64,
}

fn plane_shape(width: f64, height: f64, divs: Option<[u32; 2]>) -> Json {
    let mut o = vec![("op", Json::from("plane")), ("size", Json::arr([m(width), m(height)]))];
    if let Some([dx, dz]) = divs {
        o.push(("divisions", Json::arr([Json::from(dx), Json::from(dz)])));
    }
    Json::obj(o)
}

fn rot(deg: [f64; 3]) -> Json {
    Json::obj([("op", Json::from("rotate")), ("deg", Json::arr(deg.map(ratio)))])
}

fn mv(by: [f64; 3]) -> Json {
    Json::obj([("op", Json::from("move")), ("by", v3(by))])
}

fn stop_pair(ov: Option<&str>, default_dark: &str, default_light: &str) -> (String, String) {
    match ov {
        None => (default_dark.to_owned(), default_light.to_owned()),
        Some(c) => (shade_hex(c, -0.25), shade_hex(c, 0.18)),
    }
}

fn write_tuft(w: &mut Writing, p: PlantDims) -> Result<(), Error> {
    let PlantDims { h, cw, cards, arch, density, uv_scale, seed_yaw, .. } = p;
    let (dark, light) = stop_pair(w.color_override("leaf"), "#355d24", "#7ea644");
    w.texture("blades", blades_tex("grass_blades", density, &dark, &light, 0.36));
    let n = cards.clamp(2, 6);
    for k in 0..n {
        let yaw = seed_yaw + 180.0 * (k as f64) / (n as f64);
        let tilt = arch * 0.25 * if k % 2 == 0 { 1.0 } else { -1.0 };
        let ops = vec![rot([90.0, 0.0, 0.0]), mv([0.0, 0.5 * h, 0.0]), rot([tilt, 0.0, 0.0]), rot([0.0, yaw, 0.0])];
        w.static_part(
            &format!("blade_{k}"),
            "leaf",
            plane_shape(cw, h, None),
            ops,
            vec![("texture", Json::from("blades")), ("uv_scale", m(uv_scale))],
        )?;
    }
    Ok(())
}

fn write_reed(w: &mut Writing, p: PlantDims) -> Result<(), Error> {
    let PlantDims { h, cw, cards, arch, feat, density, uv_scale, seed_yaw } = p;
    let plume_h = feat.min(0.35 * h).max(0.05 * h);
    let stalk_h = (h - 0.55 * plume_h).max(0.5 * h);
    let (s_dark, s_light) = stop_pair(w.color_override("stem"), "#3d622a", "#7f9645");
    w.texture("culms", blades_tex("reed_culms", density, &s_dark, &s_light, 0.42));
    w.texture("plumes", plume_tex(w.color_override("blossom")));
    let n = cards.clamp(2, 6);
    for k in 0..n {
        let yaw = seed_yaw + 180.0 * (k as f64) / (n as f64);
        let tilt = arch * 0.35 * if k % 2 == 0 { 1.0 } else { -1.0 };
        let ops = vec![rot([90.0, 0.0, 0.0]), mv([0.0, 0.5 * stalk_h, 0.0]), rot([tilt, 0.0, 0.0]), rot([0.0, yaw, 0.0])];
        w.static_part(
            &format!("culm_{k}"),
            "stem",
            plane_shape(cw, stalk_h, None),
            ops,
            vec![("texture", Json::from("culms")), ("uv_scale", m(uv_scale))],
        )?;
    }
    let plume_w = (cw * 0.65).max(0.05);
    let plume_y = (h - 0.5 * plume_h).max(0.5 * plume_h);
    let p_uv = (plume_h * 1.15).clamp(0.02, 100.0);
    for k in 0..2 {
        let yaw = seed_yaw + 30.0 + 90.0 * (k as f64);
        let ops = vec![rot([90.0, 0.0, 0.0]), mv([0.0, plume_y, 0.0]), rot([0.0, yaw, 0.0])];
        w.static_part(
            &format!("plume_{k}"),
            "blossom",
            plane_shape(plume_w, plume_h, None),
            ops,
            vec![("texture", Json::from("plumes")), ("uv_scale", m(p_uv))],
        )?;
    }
    Ok(())
}

fn write_fern(w: &mut Writing, p: PlantDims) -> Result<(), Error> {
    let PlantDims { h, cw, cards, arch, density, uv_scale, seed_yaw, .. } = p;
    w.texture("frond", fern_tex(density, w.color_override("leaf")));
    let n = cards.clamp(3, 8);
    let frond_w = (cw * 0.38).max(0.04);
    let splay = (arch * 0.58).clamp(10.0, 26.0);
    let bend_deg_per_m = (arch * 1.45 / h.max(0.08)).clamp(12.0, 72.0);
    for k in 0..n {
        let yaw = seed_yaw + 360.0 * (k as f64) / (n as f64);
        let h_k = h * (0.86 + 0.14 * ((k % 2) as f64));
        let ops = vec![
            rot([90.0, 0.0, 0.0]),
            mv([0.0, 0.5 * h_k, 0.0]),
            rot([0.0, 90.0, 0.0]),
            Json::obj([("op", Json::from("bend")), ("deg_per_m", ratio(bend_deg_per_m))]),
            rot([0.0, 0.0, -splay]),
            mv([0.04 * cw, 0.0, 0.0]),
            rot([0.0, yaw, 0.0]),
        ];
        w.static_part(
            &format!("frond_{k}"),
            "leaf",
            plane_shape(frond_w, h_k, Some([1, 2])),
            ops,
            vec![("texture", Json::from("frond")), ("uv_scale", m(uv_scale))],
        )?;
    }
    Ok(())
}

fn write_flower(w: &mut Writing, p: PlantDims) -> Result<(), Error> {
    let PlantDims { h, cw, cards, arch, feat, density, uv_scale, seed_yaw } = p;
    let head = feat.clamp(0.02, 0.4 * h);
    let stem_h = (h - 0.35 * head).max(0.5 * h);
    let (l_dark, l_light) = stop_pair(w.color_override("leaf"), "#2f5f24", "#649238");
    w.texture("stems", blades_tex("flower_stems", density, &l_dark, &l_light, 0.46));
    w.texture("heads", blossom_tex(w.color_override("blossom"), w.color_override("leaf")));
    let n = cards.clamp(2, 5);
    for k in 0..n {
        let yaw = seed_yaw + 180.0 * (k as f64) / (n as f64);
        let tilt = arch * 0.3 * if k % 2 == 0 { 1.0 } else { -1.0 };
        let ops = vec![rot([90.0, 0.0, 0.0]), mv([0.0, 0.5 * stem_h, 0.0]), rot([tilt, 0.0, 0.0]), rot([0.0, yaw, 0.0])];
        w.static_part(
            &format!("stem_{k}"),
            "leaf",
            plane_shape(cw, stem_h, None),
            ops,
            vec![("texture", Json::from("stems")), ("uv_scale", m(uv_scale))],
        )?;
    }
    let b_uv = (head * 1.8).clamp(0.02, 100.0);
    for k in 0..3 {
        let yaw = seed_yaw + 120.0 * (k as f64);
        let rad = cw * 0.24;
        let by = h * (0.78 + 0.09 * (k as f64));
        let ops = vec![
            rot([90.0 - 18.0, 0.0, 0.0]),
            mv([rad, by, 0.0]),
            rot([0.0, yaw, 0.0]),
        ];
        w.static_part(
            &format!("blossom_{k}"),
            "blossom",
            plane_shape(head * 1.65, head * 1.35, None),
            ops,
            vec![("texture", Json::from("heads")), ("uv_scale", m(b_uv))],
        )?;
    }
    Ok(())
}

fn write_moss(w: &mut Writing, p: PlantDims) -> Result<(), Error> {
    let PlantDims { h, cw, cards, feat, density, seed_yaw, .. } = p;
    let cushion_h = feat.clamp(0.01, h * 0.72);
    let r = (0.5 * cw).max(0.02);
    let profile = Json::arr([
        Json::arr([m(0.0), m(0.0)]),
        Json::arr([m(r), m(0.0)]),
        Json::arr([m(0.84 * r), m(0.62 * cushion_h)]),
        Json::arr([m(0.45 * r), m(0.95 * cushion_h)]),
        Json::arr([m(0.0), m(cushion_h)]),
    ]);
    let cushion = Json::obj([("op", Json::from("lathe")), ("profile", profile), ("segments", Json::from(8)), ("caps", Json::from(true))]);
    let ops = vec![
        Json::obj([("op", Json::from("displace")), ("amount", m((0.06 * cw).clamp(0.004, 0.04))), ("scale", m((0.28 * cw).clamp(0.04, 2.0))), ("octaves", Json::from(2)), ("axes", Json::arr([ratio(1.0), ratio(0.0), ratio(1.0)]))]),
        Json::obj([("op", Json::from("gradient")), ("axis", Json::from("y")), ("from", Json::from("#2b4d1e")), ("to", Json::from("#588632"))]),
        Json::obj([("op", Json::from("noise_tint")), ("amount", ratio(0.16)), ("scale", m((0.22 * cw).clamp(0.02, 2.0)))]),
    ];
    w.static_part("cushion", "stem", cushion, ops, Vec::new())?;

    let (m_dark, m_light) = stop_pair(w.color_override("leaf"), "#3a6e24", "#78ad3e");
    w.texture("shoots", blades_tex("moss_shoots", (density * 1.3).min(2.5), &m_dark, &m_light, 0.30));
    let n = cards.clamp(2, 4);
    let uv = (h * 1.12).clamp(0.02, 100.0);
    for k in 0..n {
        let yaw = seed_yaw + 180.0 * (k as f64) / (n as f64);
        let ops = vec![rot([90.0, 0.0, 0.0]), mv([0.0, 0.5 * h, 0.0]), rot([0.0, yaw, 0.0])];
        w.static_part(
            &format!("shoot_{k}"),
            "leaf",
            plane_shape(cw * 0.85, h, None),
            ops,
            vec![("texture", Json::from("shoots")), ("uv_scale", m(uv))],
        )?;
    }
    Ok(())
}

fn node(pairs: Vec<(&str, Json)>) -> Json {
    Json::obj(pairs)
}

fn pts(p: &[[f64; 2]]) -> Json {
    Json::arr(p.iter().map(|[a, b]| Json::arr([Json::from(*a), Json::from(*b)])))
}

/// Code-generated upright blade/culm cutout texture graph (tiling in `u`, tapering up along `-v`).
fn blades_tex(name: &str, density: f64, dark: &str, light: &str, cutoff_lo: f64) -> Json {
    let s = |x: &str| Json::from(x);
    let num = |x: f64| Json::from(x);
    let blades = (dmath::round_f64(10.0 * density) as usize).clamp(6, 15);
    let mut prof = Vec::with_capacity(blades * 2 + 1);
    for k in 0..=(blades * 2) {
        let u = (k as f64) / ((blades * 2) as f64);
        prof.push([u, if k % 2 == 1 { 1.0 } else { 0.0 }]);
    }
    let nodes = Json::obj([
        ("across", node(vec![("op", s("gradient")), ("axis", s("u"))])),
        ("up", node(vec![("op", s("gradient")), ("axis", s("v"))])),
        ("bend", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(3.0)), ("octaves", num(2.0))])),
        ("bent", node(vec![("op", s("warp")), ("in", s("across")), ("by", s("bend")), ("amount", num(0.042))])),
        ("blades", node(vec![("op", s("curve")), ("in", s("bent")), ("points", pts(&prof))])),
        ("taper", node(vec![("op", s("curve")), ("in", s("up")), ("points", pts(&[[0.0, 0.0], [0.2, 0.55], [0.55, 0.92], [1.0, 1.0]]))])),
        ("shape", node(vec![("op", s("blend")), ("a", s("blades")), ("b", s("taper")), ("mode", s("multiply"))])),
        ("cover", node(vec![("op", s("levels")), ("in", s("shape")), ("in_range", Json::arr([num(cutoff_lo), num((cutoff_lo + 0.18).min(0.95))]))])),
        ("colour", node(vec![("op", s("gradient_map")), ("in", s("up")), ("stops", Json::arr([Json::arr([num(0.0), s(light)]), Json::arr([num(0.55), s(light)]), Json::arr([num(1.0), s(dark)])]))])),
    ]);
    Json::obj([
        ("texgraph", Json::from(1)),
        ("name", s(name)),
        ("size", Json::from(128)),
        ("seed", Json::from(7)),
        ("nodes", nodes),
        ("outputs", Json::obj([("base_color", s("colour")), ("opacity", s("cover")), ("alpha_cutoff", num(0.5)), ("roughness", Json::obj([("value", num(0.85))]))])),
    ])
}

/// Pinnate bracken fern frond cutout texture graph (feathered tapered leaflet silhouette).
fn fern_tex(density: f64, leaf_override: Option<&str>) -> Json {
    let s = |x: &str| Json::from(x);
    let num = |x: f64| Json::from(x);
    let (c_light, c_mid, c_dark) = match leaf_override {
        None => ("#74a842".to_owned(), "#3e742c".to_owned(), "#264c1d".to_owned()),
        Some(c) => (shade_hex(c, 0.18), c.to_owned(), shade_hex(c, -0.30)),
    };
    let pairs = (dmath::round_f64(11.0 * density) as usize).clamp(8, 15);
    let mut ribs = Vec::with_capacity(pairs * 2 + 1);
    for k in 0..=(pairs * 2) {
        let v = (k as f64) / ((pairs * 2) as f64);
        ribs.push([v, if k % 2 == 1 { 1.0 } else { 0.0 }]);
    }
    let nodes = Json::obj([
        ("across", node(vec![("op", s("gradient")), ("axis", s("u"))])),
        ("up", node(vec![("op", s("gradient")), ("axis", s("v"))])),
        ("wobble", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(5.0)), ("octaves", num(2.0))])),
        ("ribs_w", node(vec![("op", s("warp")), ("in", s("up")), ("by", s("wobble")), ("amount", num(0.055))])),
        ("pinnae", node(vec![("op", s("curve")), ("in", s("ribs_w")), ("points", pts(&ribs))])),
        ("u_taper", node(vec![("op", s("curve")), ("in", s("across")), ("points", pts(&[[0.0, 1.0], [0.16, 0.72], [0.34, 0.0], [0.66, 0.0], [0.84, 0.72], [1.0, 1.0]]))])),
        ("rachis", node(vec![("op", s("curve")), ("in", s("across")), ("points", pts(&[[0.0, 1.0], [0.04, 0.0], [0.96, 0.0], [1.0, 1.0]]))])),
        ("envelope", node(vec![("op", s("curve")), ("in", s("up")), ("points", pts(&[[0.0, 0.0], [0.12, 0.45], [0.45, 0.95], [0.82, 0.9], [1.0, 0.15]]))])),
        ("shaped", node(vec![("op", s("blend")), ("a", s("pinnae")), ("b", s("u_taper")), ("mode", s("multiply"))])),
        ("feathered", node(vec![("op", s("blend")), ("a", s("shaped")), ("b", s("envelope")), ("mode", s("multiply"))])),
        ("frond", node(vec![("op", s("blend")), ("a", s("feathered")), ("b", s("rachis")), ("mode", s("max"))])),
        ("colour", node(vec![("op", s("gradient_map")), ("in", s("up")), ("stops", Json::arr([Json::arr([num(0.0), s(&c_light)]), Json::arr([num(0.55), s(&c_mid)]), Json::arr([num(1.0), s(&c_dark)])]))])),
    ]);
    Json::obj([
        ("texgraph", Json::from(1)),
        ("name", s("fern_frond")),
        ("size", Json::from(128)),
        ("seed", Json::from(11)),
        ("nodes", nodes),
        ("outputs", Json::obj([("base_color", s("colour")), ("opacity", s("frond")), ("alpha_cutoff", num(0.42)), ("roughness", Json::obj([("value", num(0.82))]))])),
    ])
}

/// Feathery reed panicle plume cutout texture graph (tapered oval plume centred at `u = 0/1`).
fn plume_tex(blossom_override: Option<&str>) -> Json {
    let s = |x: &str| Json::from(x);
    let num = |x: f64| Json::from(x);
    let (p_dark, p_light) = stop_pair(blossom_override, "#9c8c6c", "#dfd3b4");
    let nodes = Json::obj([
        ("across", node(vec![("op", s("gradient")), ("axis", s("u"))])),
        ("up", node(vec![("op", s("gradient")), ("axis", s("v"))])),
        ("wisps", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(8.0)), ("octaves", num(3.0))])),
        ("u_taper", node(vec![("op", s("curve")), ("in", s("across")), ("points", pts(&[[0.0, 1.0], [0.18, 0.85], [0.36, 0.0], [0.64, 0.0], [0.82, 0.85], [1.0, 1.0]]))])),
        ("v_taper", node(vec![("op", s("curve")), ("in", s("up")), ("points", pts(&[[0.0, 0.0], [0.22, 0.85], [0.65, 1.0], [0.92, 0.55], [1.0, 0.0]]))])),
        ("oval", node(vec![("op", s("blend")), ("a", s("u_taper")), ("b", s("v_taper")), ("mode", s("multiply"))])),
        ("mask", node(vec![("op", s("blend")), ("a", s("wisps")), ("b", s("oval")), ("mode", s("multiply"))])),
        ("cover", node(vec![("op", s("levels")), ("in", s("mask")), ("in_range", Json::arr([num(0.18), num(0.36)]))])),
        ("colour", node(vec![("op", s("gradient_map")), ("in", s("wisps")), ("stops", Json::arr([Json::arr([num(0.0), s(&p_dark)]), Json::arr([num(1.0), s(&p_light)])]))])),
    ]);
    Json::obj([
        ("texgraph", Json::from(1)),
        ("name", s("reed_plume")),
        ("size", Json::from(128)),
        ("seed", Json::from(13)),
        ("nodes", nodes),
        ("outputs", Json::obj([("base_color", s("colour")), ("opacity", s("cover")), ("alpha_cutoff", num(0.45)), ("roughness", Json::obj([("value", num(0.9))]))])),
    ])
}

/// Daisy wildflower head cutout texture graph (tiling Worley blossom clusters with golden disc centres).
fn blossom_tex(blossom_override: Option<&str>, leaf_override: Option<&str>) -> Json {
    let s = |x: &str| Json::from(x);
    let num = |x: f64| Json::from(x);
    let (petal_hi, petal_lo) = match blossom_override {
        None => ("#f4f2ea".to_owned(), "#e8e4d8".to_owned()),
        Some(c) => (shade_hex(c, 0.12), shade_hex(c, -0.15)),
    };
    let outer_leaf = match leaf_override {
        None => "#4f7a32".to_owned(),
        Some(c) => shade_hex(c, -0.15),
    };
    let nodes = Json::obj([
        ("cells", node(vec![("op", s("noise")), ("kind", s("worley")), ("scale", num(3.0)), ("octaves", num(1.0))])),
        ("wobble", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(6.0)), ("octaves", num(2.0))])),
        ("petals", node(vec![("op", s("warp")), ("in", s("cells")), ("by", s("wobble")), ("amount", num(0.04))])),
        ("cover", node(vec![("op", s("curve")), ("in", s("petals")), ("points", pts(&[[0.0, 1.0], [0.36, 1.0], [0.44, 0.0], [1.0, 0.0]]))])),
        ("colour", node(vec![("op", s("gradient_map")), ("in", s("petals")), ("stops", Json::arr([Json::arr([num(0.0), s("#e8b620")]), Json::arr([num(0.15), s("#e8b620")]), Json::arr([num(0.20), s(&petal_hi)]), Json::arr([num(0.45), s(&petal_lo)]), Json::arr([num(1.0), s(&outer_leaf)])]))])),
    ]);
    Json::obj([
        ("texgraph", Json::from(1)),
        ("name", s("wildflower_heads")),
        ("size", Json::from(128)),
        ("seed", Json::from(19)),
        ("nodes", nodes),
        ("outputs", Json::obj([("base_color", s("colour")), ("opacity", s("cover")), ("alpha_cutoff", num(0.5)), ("roughness", Json::obj([("value", num(0.75))]))])),
    ])
}
