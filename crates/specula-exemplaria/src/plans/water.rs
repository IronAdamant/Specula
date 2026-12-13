//! `water`: sea states, mountain rivers and waterfalls from physical wind, fetch and channel
//! numbers (docs/design/EXEMPLARIA.md, stage H; research G1, G2).
//!
//! - **Sea states (`lake`, `coastal`, `storm`)**: significant wave height `Hs`, peak period `Tp`,
//!   deep-water wavelength `lambda`, phase speed `c`, and whitecap fraction `W` from the
//!   Pierson–Moskowitz fully-developed cap and JONSWAP fetch-limited growth (G1 W1, W2, W4, W10).
//! - **Open-channel flow (`river`, `waterfall`)**: SI Manning velocity `V = (1/n) R_h^(2/3) S^(1/2)`
//!   (G2 R1, R4, R6), parabolic free-fall cascade throw `x = V sqrt(2H/g)`, and Peterka (1984)
//!   hydraulic-jump sequent depth ratio in the plunge pool (G2 R3 eq. 3).

use crate::draw::Specimen;
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, ratio, shade_hex, v3, Writing};
use specula_core::{dmath, Json};

pub struct Water;

/// The plan.
pub static PLAN: Water = Water;

/// Standard gravity (m/s^2).
pub const GRAVITY: f64 = 9.80665;

/// Derived sea-state metrics from wind speed `U10` and fetch (G1 W1, W2, W4, W10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeaState {
    /// Significant wave height `Hs` (m).
    pub hs: f64,
    /// Peak wave period `Tp` (s).
    pub tp: f64,
    /// Deep-water peak wavelength `lambda = (g / 2pi) Tp^2` (m).
    pub wavelength: f64,
    /// Deep-water phase speed `c = (g / 2pi) Tp` (m/s).
    pub phase_speed: f64,
    /// Monahan & O'Muircheartaigh whitecap foam fraction `W` (0..1).
    pub whitecap: f64,
}

/// Pierson–Moskowitz / JONSWAP fetch-limited sea state at 10 m wind speed `u10` (m/s) and
/// fetch `fetch_km` (km). Pure `f64` through `dmath`.
pub fn sea_state(wind_speed_m_s: f64, fetch_km: f64) -> SeaState {
    let u10 = wind_speed_m_s.max(0.1);
    let fetch_m = fetch_km.max(0.05) * 1000.0;
    let hs_pm = 0.0246 * u10 * u10;
    let tp_pm = (2.0 * std::f64::consts::PI * 1.075 * u10) / (0.877 * GRAVITY);
    let x_tilde = (GRAVITY * fetch_m / (u10 * u10)).max(1.0);
    let hs_j = 4.0 * (1.6e-7 * fetch_m * u10 * u10 / GRAVITY).sqrt();
    let f_m = 3.5 * dmath::exp_f64(-0.33 * dmath::ln_f64(x_tilde)) * (GRAVITY / u10);
    let tp_j = 1.0 / f_m.max(0.04);
    let hs = hs_j.min(hs_pm);
    let tp = tp_j.min(tp_pm);
    let g_over_2pi = GRAVITY / (2.0 * std::f64::consts::PI);
    let wavelength = g_over_2pi * tp * tp;
    let phase_speed = g_over_2pi * tp;
    let whitecap = (2.95e-6 * dmath::exp_f64(3.52 * dmath::ln_f64(u10))).clamp(0.0, 1.0);
    SeaState { hs, tp, wavelength, phase_speed, whitecap }
}

/// SI Manning mean flow velocity `V = (1/n) * R_h^(2/3) * S^(1/2)` (m/s) for a rectangular
/// channel of width `w` (m), depth `d` (m), bed slope `s`, and roughness `manning_n` (G2 R1, R6).
pub fn manning_velocity(width: f64, depth: f64, slope: f64, manning_n: f64) -> f64 {
    let w = width.max(0.1);
    let d = depth.max(0.02);
    let rh = (w * d) / (w + 2.0 * d);
    let rh_23 = dmath::exp_f64((2.0 / 3.0) * dmath::ln_f64(rh));
    (rh_23 * slope.max(0.0).sqrt()) / manning_n.max(1e-4)
}

/// Beaufort wind-force number derived directly from 10 m wind speed `U10` (m/s) via the WMO
/// empirical relation `U10 = 0.836 * B^(3/2)` => `B = (U10 / 0.836)^(2/3)` (research G1 W8).
/// Pure `f64` through `dmath`, clamped to `[0.0, 12.0]`.
pub fn beaufort_from_wind(wind_speed_m_s: f64) -> f64 {
    if wind_speed_m_s <= 0.0 {
        return 0.0;
    }
    dmath::exp_f64((2.0 / 3.0) * dmath::ln_f64((wind_speed_m_s / 0.836).max(1e-9))).clamp(0.0, 12.0)
}

/// Waterfall free-fall throw (m), impact speed (m/s), and Peterka (1984) hydraulic-jump sequent
/// depth ratio `D2 / D1` (G2 R3 eq. 3).
pub fn waterfall_jump(crest_v: f64, drop_h: f64, pool_depth: f64) -> (f64, f64, f64) {
    let h = drop_h.max(0.05);
    let t_fall = (2.0 * h / GRAVITY).sqrt();
    let throw_m = crest_v.max(0.1) * t_fall;
    let vy = (2.0 * GRAVITY * h).sqrt();
    let impact_v = dmath::hypot_f64(crest_v, vy);
    let f1 = impact_v / (GRAVITY * pool_depth.max(0.1)).sqrt();
    let sequent_ratio = 0.5 * ((1.0 + 8.0 * f1 * f1).sqrt() - 1.0);
    (throw_m, impact_v, sequent_ratio)
}

static SIZE: SizeDef = SizeDef {
    name: "span",
    unit: Unit::Metre,
    mean: 24.0,
    sd: 2.5,
    range: [4.0, 200.0],
    about: "characteristic length of the water patch or river reach",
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

use Unit::{Metre as M, Ratio as R};

static NUMBERS: [NumberDef; 8] = [
    n("reach_span", M, 1.0, 1.0, &[], [4.0, 200.0], "horizontal length of the water patch or river reach (the size)"),
    n("channel_width", M, 0.5, 0.85, &[], [1.0, 200.0], "basin width, river width or waterfall crest width"),
    n("water_depth", M, 0.08, 0.5, &[], [0.15, 50.0], "mean water or plunge-pool depth"),
    n("wind_speed", R, 1.5, 0.0, &[("energy", 1.0)], [0.2, 35.0], "10 m wind speed U10 in m/s (Beaufort scale, G1)"),
    n("fetch_km", R, 2.0, 0.0, &[], [0.1, 1000.0], "wind fetch in kilometres (JONSWAP, G1)"),
    n("channel_slope", R, 0.001, 0.0, &[("energy", 0.5)], [0.0001, 0.25], "bed slope S = dh/dx for Manning flow (G2)"),
    n("manning_n", R, 0.035, 0.0, &[], [0.015, 0.15], "Manning roughness coefficient n (G2)"),
    n("drop_height", M, 0.1, 0.0, &[], [0.05, 80.0], "vertical drop height of a waterfall cascade (G2)"),
];

static TRAITS: [TraitDef; 1] = [TraitDef {
    name: "energy",
    spread: 0.06,
    about: "wind speed and channel slope energy together",
}];

static ROLES: [RoleDef; 3] = [
    RoleDef { name: "water", hint: "#246a8c", about: "the water surface, stream ribbon or falling curtain" },
    RoleDef { name: "foam", hint: "#e4eef2", about: "whitecaps, rapids or waterfall plunge foam" },
    RoleDef { name: "bed", hint: "#5a564e", about: "riverbed, rocky bank or cliff headwall" },
];

static OPTIONS: [OptionDef; 2] = [
    OptionDef {
        name: "form",
        values: &["lake", "coastal", "storm", "river", "waterfall"],
        default: "lake",
        about: "water body archetype",
    },
    OptionDef {
        name: "skirt",
        values: &["slab", "thin", "none"],
        default: "slab",
        about: "vertical base skirt thickness: slab (default closed pedestal), thin (0.15-0.2 m lip), or none (open water/headwall sheet)",
    },
];

impl Plan for Water {
    fn name(&self) -> &'static str {
        "water"
    }
    fn about(&self) -> &'static str {
        "a physically parameterized water body: calm lake, coastal sea, storm ocean, mountain river or waterfall"
    }
    fn category(&self) -> &'static str {
        "water"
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
        let span = s.get("reach_span");
        let cw = s.get("channel_width");
        let depth = s.get("water_depth");
        let wind = s.get("wind_speed");
        let fetch = s.get("fetch_km");
        let slope = s.get("channel_slope");
        let mn = s.get("manning_n");
        let drop_h = s.get("drop_height");
        let bft = beaufort_from_wind(wind);
        let form = s.option("form");
        let skirt = s.option("skirt");

        w.category("water");
        let _ = w.material("foam")?;
        let _ = w.material("bed")?;

        let st = sea_state(wind, fetch);
        let flow_v = manning_velocity(cw, depth, slope, mn);
        let (wave_h, wave_t, flow_speed, preset_code, preset_name, skirt_depth, surface_base_y) = match form {
            "coastal" => {
                let (sd, sy) = write_sea(w, span, cw, depth, st, ["#184f6e", "#267294", "#dff0f6"], skirt)?;
                (st.hs, st.tp, st.phase_speed, 2.0, "preset:lake", sd, sy)
            }
            "storm" => {
                let (sd, sy) = write_sea(w, span, cw, depth, st, ["#11283c", "#1d4460", "#ebf4f8"], skirt)?;
                (st.hs, st.tp, st.phase_speed, 3.0, "preset:open_sea", sd, sy)
            }
            "river" => {
                let (sd, sy) = write_river(w, span, cw, depth, slope, flow_v, s.seed.unwrap_or(0), skirt)?;
                (st.hs.min(0.18), st.tp.min(1.5), flow_v, 4.0, "preset:lake", sd, sy)
            }
            "waterfall" => {
                let (throw_m, impact_v, seq_ratio) = waterfall_jump(flow_v, drop_h, depth);
                let (sd, sy) = write_waterfall(w, span, cw, depth, drop_h, flow_v, throw_m, seq_ratio, skirt)?;
                w.fact("throw_m", throw_m, "m");
                w.fact("sequent_depth_ratio", seq_ratio, "ratio");
                (0.25 * drop_h.min(2.0), (2.0 * drop_h / GRAVITY).sqrt(), impact_v, 5.0, "preset:lake", sd, sy)
            }
            _ => {
                let (sd, sy) = write_sea(w, span, cw, depth, st, ["#1f5f72", "#318094", "#cce4ea"], skirt)?;
                (st.hs, st.tp, st.phase_speed, 1.0, "preset:lake", sd, sy)
            }
        };

        w.fact("wave_height_m", wave_h, "m");
        w.fact("wave_period_s", wave_t, "s");
        w.fact("flow_speed_m_s", flow_speed, "m/s");
        w.fact("water_preset", preset_code, preset_name);
        w.fact("beaufort", bft, "Bft");
        w.fact("skirt_depth", skirt_depth, "m");
        w.fact("placement_y_offset", if surface_base_y == 0.0 { 0.0 } else { -surface_base_y }, "m");
        Ok(())
    }
}

fn write_sea(w: &mut Writing, span: f64, width: f64, depth: f64, st: SeaState, palette: [&str; 3], skirt: &str) -> Result<(f64, f64), Error> {
    let [trough_hex, mid_hex, foam_hex] = palette;
    let trough_col = w.color_override("water").map(|c| shade_hex(c, -0.30)).unwrap_or_else(|| trough_hex.to_owned());
    let mid_col = w.color_override("water").unwrap_or(mid_hex).to_owned();
    let foam_col = w.color_override("foam").unwrap_or(foam_hex).to_owned();
    let swell_amp = (0.5 * st.hs).clamp(0.012, 4.0);
    let chop_amp = (0.22 * st.hs).clamp(0.005, 1.8);
    let swell_scale = (st.wavelength * 0.28).clamp(2.5, span * 0.85);
    let chop_scale = (st.wavelength * 0.1).clamp(0.8, span * 0.35);
    let foam_lo = (swell_amp * (1.22 - 8.5 * st.whitecap).clamp(0.26, 1.25)).max(0.02);
    let slab_depth = depth.clamp(0.5, 2.5);
    let (surface_y, skirt_depth) = match skirt {
        "none" => (0.0, 0.0),
        "thin" => (0.15, 0.15),
        _ => (slab_depth, slab_depth),
    };

    let g = Json::obj([
        ("op", Json::from("terrain")),
        ("size", Json::arr([m(span), m(width)])),
        ("samples", Json::arr([Json::from(33), Json::from(33)])),
        ("base", m(surface_y)),
        ("depth", m(skirt_depth)),
        (
            "layers",
            Json::arr([
                Json::obj([("kind", Json::from("fbm")), ("scale", m(swell_scale)), ("octaves", Json::from(3)), ("amplitude", m(swell_amp))]),
                Json::obj([("kind", Json::from("ridged")), ("scale", m(chop_scale)), ("octaves", Json::from(2)), ("amplitude", m(chop_amp))]),
            ]),
        ),
        ("warp", m((0.15 * swell_scale).min(span * 0.12))),
        (
            "splat",
            Json::arr([
                splat("trough", &trough_col, [0.0, 90.0], [-20.0, surface_y - 0.1 * swell_amp], 0.35),
                splat("swell", &mid_col, [0.0, 90.0], [surface_y - 0.25 * swell_amp, surface_y + foam_lo], 0.35),
                splat("whitecap", &foam_col, [0.0, 90.0], [surface_y + foam_lo * 0.78, 80.0], 0.25),
            ]),
        ),
    ]);
    w.generated("surface", "water", g, Vec::new())?;
    Ok((skirt_depth, surface_y))
}

#[allow(clippy::too_many_arguments)]
fn write_river(
    w: &mut Writing,
    span: f64,
    cw: f64,
    depth: f64,
    slope: f64,
    flow_v: f64,
    seed: u64,
    skirt: &str,
) -> Result<(f64, f64), Error> {
    let width = cw.clamp(1.0, span * 0.35);
    let incision = (depth * 2.4).clamp(1.0, 6.0);
    let drop = (span * slope).clamp(0.4, 18.0);
    let concavity = 0.35;
    let wavelength = (width * 7.5).clamp(span * 0.55, span * 1.6);
    let amp = (width * 0.85).min(span * 0.16);
    let (base, skirt_depth) = match skirt {
        "none" => (0.0, 0.0),
        "thin" => (incision + 0.2, 0.2),
        _ => (incision + 1.0, 1.5),
    };
    let cobble_col = w.color_override("bed").unwrap_or("#5c5b55").to_owned();
    let bank_col = w.color_override("bed").map(|c| shade_hex(c, 0.14)).unwrap_or_else(|| "#4c6c3b".to_owned());
    let boulder_col = w.color_override("bed").map(|c| shade_hex(c, -0.18)).unwrap_or_else(|| "#76726b".to_owned());

    let bed = Json::obj([
        ("op", Json::from("terrain")),
        ("size", Json::arr([m(span), m(span)])),
        ("samples", Json::arr([Json::from(49), Json::from(49)])),
        ("base", m(base)),
        ("depth", m(skirt_depth)),
        ("layers", Json::arr([Json::obj([("kind", Json::from("fbm")), ("scale", m(span * 0.35)), ("octaves", Json::from(3)), ("amplitude", m(0.75))])])),
        (
            "shaper",
            Json::obj([
                ("kind", Json::from("river_carve")),
                ("width", m(width)),
                ("depth", m(incision)),
                ("drop", m(drop)),
                ("concavity", ratio(concavity)),
                ("wavelength", m(wavelength)),
                ("amplitude", m(amp)),
                ("valley_width", m((span * 0.32).max(width * 1.4))),
                ("bank_power", ratio(1.4)),
            ]),
        ),
        (
            "splat",
            Json::arr([
                splat("cobble", &cobble_col, [0.0, 26.0], [-20.0, base + drop * 0.35], 1.5),
                splat("alpine_bank", &bank_col, [0.0, 25.0], [base - 0.5, 80.0], 2.5),
                splat("boulder", &boulder_col, [24.0, 90.0], [-20.0, 80.0], 3.0),
            ]),
        ),
    ]);
    w.generated("riverbed", "bed", bed, Vec::new())?;

    let phase = ((seed % 360) as f64) * std::f64::consts::PI / 180.0;
    let pts_n = 17usize;
    let mut ribbon_path = Vec::with_capacity(pts_n);
    let mut foam_path = Vec::with_capacity(9);
    let water_lift = (depth * 0.72).clamp(0.28, incision * 0.75);
    for k in 0..pts_n {
        let s = (k as f64) / ((pts_n - 1) as f64);
        let z = (-0.48 + 0.96 * s) * span;
        let u_head = (1.0 - s).max(0.0);
        let long_curve = if u_head <= 0.0 { 0.0 } else { dmath::exp_f64((1.0 + concavity) * dmath::ln_f64(u_head)) };
        let y_bed = base - incision + drop * long_curve;
        let xc = amp * dmath::sin_f64(2.0 * std::f64::consts::PI * z / wavelength + phase);
        ribbon_path.push(v3([xc, y_bed + water_lift, z]));
        if k < 9 {
            foam_path.push(v3([xc, y_bed + water_lift + 0.16, z]));
        }
    }
    let ribbon_thick = (depth * 0.48).clamp(0.22, 0.9);
    let stream = Json::obj([
        ("op", Json::from("sweep")),
        ("profile", Json::obj([("rect", Json::arr([m(ribbon_thick), m(width * 0.92)]))])),
        ("path", Json::Arr(ribbon_path)),
        ("up", Json::arr([ratio(0.0), ratio(1.0), ratio(0.0)])),
        ("caps", Json::from(true)),
    ]);
    w.static_part(
        "stream",
        "water",
        stream,
        vec![Json::obj([("op", Json::from("color")), ("color", Json::from("#2a7c9e"))])],
        Vec::new(),
    )?;

    if flow_v > 0.8 {
        let rapids = Json::obj([
            ("op", Json::from("sweep")),
            ("profile", Json::obj([("rect", Json::arr([m(0.09), m(width * 0.42)]))])),
            ("path", Json::Arr(foam_path)),
            ("up", Json::arr([ratio(0.0), ratio(1.0), ratio(0.0)])),
            ("caps", Json::from(true)),
        ]);
        w.static_part(
            "rapids_foam",
            "foam",
            rapids,
            vec![Json::obj([("op", Json::from("color")), ("color", Json::from("#e6f2f6"))])],
            Vec::new(),
        )?;
    }
    Ok((skirt_depth, base))
}

#[allow(clippy::too_many_arguments)]
fn write_waterfall(
    w: &mut Writing,
    span: f64,
    cw: f64,
    depth: f64,
    drop_h: f64,
    crest_v: f64,
    throw_m: f64,
    seq_ratio: f64,
    skirt: &str,
) -> Result<(f64, f64), Error> {
    let width = cw.clamp(1.0, span * 0.45);
    let skirt_depth = match skirt {
        "none" => 0.0,
        "thin" => 0.2,
        _ => 2.0,
    };
    let wet_rock_col = w.color_override("bed").unwrap_or("#4a4946").to_owned();
    let basin_col = w.color_override("bed").map(|c| shade_hex(c, 0.14)).unwrap_or_else(|| "#5e5c56".to_owned());
    let moss_col = w.color_override("bed").map(|c| shade_hex(c, -0.18)).unwrap_or_else(|| "#4a6c38".to_owned());
    let cliff = Json::obj([
        ("op", Json::from("terrain")),
        ("size", Json::arr([m(span), m(span)])),
        ("samples", Json::arr([Json::from(33), Json::from(33)])),
        ("base", m(0.0)),
        ("depth", m(skirt_depth)),
        ("layers", Json::arr([Json::obj([("kind", Json::from("fbm")), ("scale", m(span * 0.3)), ("octaves", Json::from(2)), ("amplitude", m(0.45))])])),
        (
            "shaper",
            Json::obj([
                ("kind", Json::from("cliff_strata")),
                ("height", m(drop_h)),
                ("cliff", ratio(84.0)),
                ("strata", Json::from(4)),
                ("ledge", m(0.25)),
                ("talus", ratio(44.0)),
                ("azimuth", ratio(0.0)),
            ]),
        ),
        (
            "splat",
            Json::arr([
                splat("wet_rock", &wet_rock_col, [35.0, 90.0], [-10.0, 120.0], 3.0),
                splat("basin_stone", &basin_col, [0.0, 38.0], [-10.0, drop_h * 0.45], 2.5),
                splat("moss_crest", &moss_col, [0.0, 26.0], [drop_h * 0.72, 120.0], 2.0),
            ]),
        ),
    ]);
    w.generated("headwall", "bed", cliff, Vec::new())?;

    let stream_len = span * 0.48 + 0.5;
    let stream_thick = (depth * 0.45).clamp(0.18, 1.0);
    w.static_part(
        "upper_stream",
        "water",
        Json::obj([("op", Json::from("box")), ("size", v3([stream_len, stream_thick, width]))]),
        vec![
            Json::obj([("op", Json::from("move")), ("by", v3([-0.24 * span + 0.25, drop_h - 0.1 * stream_thick, 0.0]))]),
            Json::obj([("op", Json::from("color")), ("color", Json::from("#2c82a4"))]),
        ],
        Vec::new(),
    )?;

    let t_fall = (2.0 * drop_h / GRAVITY).sqrt();
    let eff_throw = throw_m.clamp(1.2, span * 0.34);
    let lip_x = 0.45;
    let impact_x = (lip_x + eff_throw).min(span * 0.42);
    let steps = 12usize;
    let mut fall_path = Vec::with_capacity(steps);
    for k in 0..steps {
        let f = (k as f64) / ((steps - 1) as f64);
        let t = f * t_fall;
        let x = lip_x + (impact_x - lip_x) * f;
        let y = (drop_h + 0.15 - 0.5 * GRAVITY * t * t).max(0.32);
        fall_path.push(v3([x, y, 0.0]));
    }
    let curtain = Json::obj([
        ("op", Json::from("sweep")),
        ("profile", Json::obj([("rect", Json::arr([m(width * 0.94), m((stream_thick * 0.75).clamp(0.14, 0.7))]))])),
        ("path", Json::Arr(fall_path)),
        ("up", Json::arr([ratio(0.0), ratio(0.0), ratio(1.0)])),
        ("caps", Json::from(true)),
    ]);
    let cascade_from = w
        .color_override("foam")
        .map(str::to_owned)
        .or_else(|| w.color_override("water").map(|c| shade_hex(c, 0.35)))
        .unwrap_or_else(|| "#d6edf4".to_owned());
    let cascade_to = w.color_override("water").unwrap_or("#368eb0").to_owned();
    w.static_part(
        "cascade",
        "water",
        curtain,
        vec![Json::obj([
            ("op", Json::from("gradient")),
            ("axis", Json::from("y")),
            ("from", Json::from(cascade_from.as_str())),
            ("to", Json::from(cascade_to.as_str())),
        ])],
        Vec::new(),
    )?;

    let pool_r = (width * 0.95 + eff_throw * 0.45).clamp(2.2, span * 0.42);
    let pool_x = (impact_x + 0.6).min(span * 0.34);
    w.static_part(
        "plunge_pool",
        "water",
        Json::obj([("op", Json::from("cylinder")), ("radius", m(pool_r)), ("height", m(0.55)), ("sides", Json::from(20))]),
        vec![
            Json::obj([("op", Json::from("move")), ("by", v3([pool_x, 0.02, 0.0]))]),
            Json::obj([("op", Json::from("color")), ("color", Json::from("#1f6482"))]),
        ],
        Vec::new(),
    )?;

    let foam_r = (width * 0.45).clamp(0.45, pool_r * 0.65);
    let foam_tube = (0.18 + 0.06 * seq_ratio.clamp(1.0, 5.0)).clamp(0.2, 0.68);
    let _ = crest_v;
    w.static_part(
        "foam_pool",
        "foam",
        Json::obj([("op", Json::from("torus")), ("radius", m(foam_r)), ("tube", m(foam_tube)), ("segments", Json::from(16)), ("sides", Json::from(8))]),
        vec![
            Json::obj([("op", Json::from("scale")), ("by", Json::arr([ratio(1.0), ratio(0.48), ratio(1.0)]))]),
            Json::obj([("op", Json::from("move")), ("by", v3([impact_x, 0.46, 0.0]))]),
            Json::obj([("op", Json::from("color")), ("color", Json::from("#eef6fa"))]),
        ],
        Vec::new(),
    )?;
    Ok((skirt_depth, 0.0))
}

fn splat(name: &str, color: &str, slope: [f64; 2], height: [f64; 2], soft: f64) -> Json {
    Json::obj([
        ("name", Json::from(name)),
        ("color", Json::from(color)),
        ("slope", Json::arr([ratio(slope[0]), ratio(slope[1])])),
        ("height", Json::arr([m(height[0]), m(height[1])])),
        ("soft", ratio(soft)),
        ("noise", ratio(0.12)),
        ("noise_scale", m(4.0)),
    ])
}
