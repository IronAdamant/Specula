//! `landform`: geomorphological terrain patches from numbers alone (docs/design/EXEMPLARIA.md,
//! stage L; docs/design/TERRAIN.md; research F1, F2, R7-2J).
//!
//! Each specimen writes a closed terrain slab (`generate: terrain` with `depth > 0`) shaped by
//! deterministic noise, hydraulic/thermal erosion, and optional landform shapers (`river_carve`,
//! `dune`, `volcanic_cone`, `cliff_strata`) with physically grounded rock/soil/vegetation splats.

use crate::draw::Specimen;
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, ratio, shade_hex, Writing};
use specula_core::{dmath, Json};

pub struct Landform;

/// The plan.
pub static PLAN: Landform = Landform;

static SIZE: SizeDef = SizeDef {
    name: "span",
    unit: Unit::Metre,
    mean: 64.0,
    sd: 6.0,
    range: [16.0, 256.0],
    about: "horizontal footprint width of the landform patch",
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

static NUMBERS: [NumberDef; 9] = [
    n("footprint", M, 1.0, 1.0, &[], [16.0, 256.0], "patch width and length (the size)"),
    n("relief", M, 0.22, 0.85, &[("steepness", 1.0)], [1.0, 120.0], "vertical relief height from base to crest"),
    n("slope_deg", D, 30.0, 0.0, &[("steepness", 0.25)], [4.0, 85.0], "characteristic primary slope (slipface, flank or cliff angle)"),
    n("secondary_deg", D, 14.0, 0.0, &[], [2.0, 48.0], "secondary slope (windward dune slope or talus repose angle)"),
    n("channel_width", M, 0.1, 1.0, &[], [0.5, 60.0], "river channel width, caldera rim radius or cliff ledge width"),
    n("concavity", R, 0.45, 0.0, &[], [0.05, 2.0], "river concavity exponent or crescent bow ratio"),
    n("roughness", M, 0.03, 0.8, &[], [0.05, 20.0], "superimposed fBm noise amplitude"),
    n("strata_count", R, 5.0, 0.0, &[], [1.0, 12.0], "cliff rock strata or noise octaves"),
    n("erosion_strength", R, 0.35, 0.0, &[], [0.01, 1.0], "hydraulic or thermal erosion strength"),
];

static TRAITS: [TraitDef; 1] = [TraitDef {
    name: "steepness",
    spread: 0.06,
    about: "vertical relief and characteristic slope together",
}];

static ROLES: [RoleDef; 3] = [
    RoleDef { name: "ground", hint: "#58783e", about: "meadow, soil or upland plateau" },
    RoleDef { name: "rock", hint: "#6c6862", about: "exposed cliff strata, basalt or bedrock" },
    RoleDef { name: "sand", hint: "#d2b67c", about: "sand, coastal beach, ash or scree" },
];

static OPTIONS: [OptionDef; 2] = [
    OptionDef {
        name: "form",
        values: &["hills", "river_valley", "dune", "volcanic_cone", "cliff"],
        default: "hills",
        about: "geomorphological landform class",
    },
    OptionDef {
        name: "skirt",
        values: &["slab", "thin", "none"],
        default: "slab",
        about: "vertical base skirt thickness: slab (default closed pedestal), thin (0.2 m lip), or none (open terrain surface sheet)",
    },
];

/// Grid samples per side for landform specimen meshes (`65x65` gives crisp slopes under 12k tris).
pub const GRID_SAMPLES: u32 = 65;

impl Plan for Landform {
    fn name(&self) -> &'static str {
        "landform"
    }
    fn about(&self) -> &'static str {
        "a deterministic geomorphological terrain patch: hills, river valley, dune, volcano or cliff"
    }
    fn category(&self) -> &'static str {
        "terrain"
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
        let span = s.get("footprint");
        let relief = s.get("relief");
        let slope = s.get("slope_deg");
        let secondary = s.get("secondary_deg");
        let cw = s.get("channel_width");
        let conc = s.get("concavity");
        let rough = s.get("roughness");
        let strata = dmath::round_f64(s.get("strata_count")).clamp(1.0, 12.0) as u32;
        let erode = s.get("erosion_strength").clamp(0.01, 1.0);
        let form = s.option("form");
        let skirt = s.option("skirt");
        let skirt_depth = match skirt {
            "none" => 0.0,
            "thin" => 0.2,
            _ => (span * 0.05).clamp(2.0, 6.0),
        };
        let yaw_jitter = s.seed.map_or(0.0, |x| ((x.wrapping_mul(19) % 25) as f64) - 12.0);

        w.category("terrain");
        let _ = w.material("rock")?;
        let _ = w.material("sand")?;

        let mut g = vec![
            ("op", Json::from("terrain")),
            ("size", Json::arr([m(span), m(span)])),
            ("samples", Json::arr([Json::from(GRID_SAMPLES), Json::from(GRID_SAMPLES)])),
            ("base", m(0.0)),
            ("depth", m(skirt_depth)),
        ];

        match form {
            "river_valley" => {
                let valley_depth = (relief * 0.45).max(1.0);
                let river_drop = (relief * 0.55).max(0.5);
                let width = cw.clamp(1.0, span * 0.3);
                g.push((
                    "layers",
                    Json::arr([
                        layer("fbm", span * 0.45, 4, rough),
                        layer("ridged", span * 0.18, 3, rough * 0.35),
                    ]),
                ));
                g.push(("erosion", Json::obj([("droplets", Json::from(3000)), ("strength", ratio(erode)), ("steps", Json::from(32))])));
                g.push((
                    "shaper",
                    Json::obj([
                        ("kind", Json::from("river_carve")),
                        ("width", m(width)),
                        ("depth", m(valley_depth)),
                        ("drop", m(river_drop)),
                        ("concavity", ratio(conc.clamp(0.05, 2.0))),
                        ("wavelength", m((width * 9.0).clamp(span * 0.45, span * 1.6))),
                        ("amplitude", m((width * 1.25).min(span * 0.18))),
                        ("valley_width", m((span * 0.28).max(width * 1.5))),
                        ("bank_power", ratio(1.4)),
                    ]),
                ));
                let bed_col = w.color_override("sand").unwrap_or("#5e625a").to_owned();
                let meadow_col = w.color_override("ground").unwrap_or("#4f773a").to_owned();
                let rock_col = w.color_override("rock").unwrap_or("#78736a").to_owned();
                g.push((
                    "splat",
                    Json::arr([
                        splat("bed", &bed_col, [0.0, 18.0], [-50.0, -valley_depth * 0.35], 1.5, 0.15),
                        splat("meadow", &meadow_col, [0.0, 24.0], [-50.0, 200.0], 4.0, 0.2),
                        splat("bank_rock", &rock_col, [22.0, 90.0], [-50.0, 200.0], 5.0, 0.25),
                    ]),
                ));
            }
            "dune" => {
                let slip = slope.clamp(20.0, 40.0);
                let wind = secondary.clamp(4.0, (slip - 4.0).max(5.0));
                g.push((
                    "layers",
                    Json::arr([layer("fbm", span * 0.22, 2, rough.min(relief * 0.04))]),
                ));
                g.push(("thermal", Json::obj([("iterations", Json::from(4)), ("talus", ratio((slip + 1.0).min(36.0)))])));
                g.push((
                    "shaper",
                    Json::obj([
                        ("kind", Json::from("dune")),
                        ("height", m(relief)),
                        ("windward", ratio(wind)),
                        ("slipface", ratio(slip)),
                        ("azimuth", ratio(yaw_jitter)),
                        ("crescent", m((conc * span * 0.22).min(span * 0.35))),
                    ]),
                ));
                let windward_col = w
                    .color_override("ground")
                    .map(str::to_owned)
                    .or_else(|| w.color_override("sand").map(|c| shade_hex(c, 0.12)))
                    .unwrap_or_else(|| "#d8be84".to_owned());
                let slipface_col = w
                    .color_override("sand")
                    .map(str::to_owned)
                    .or_else(|| w.color_override("ground").map(|c| shade_hex(c, -0.14)))
                    .unwrap_or_else(|| "#c29e62".to_owned());
                g.push((
                    "splat",
                    Json::arr([
                        splat("windward_sand", &windward_col, [0.0, 24.0], [-50.0, 200.0], 4.0, 0.18),
                        splat("slipface_sand", &slipface_col, [22.0, 90.0], [-50.0, 200.0], 4.0, 0.12),
                    ]),
                ));
            }
            "volcanic_cone" => {
                let flank = slope.clamp(18.0, 38.0);
                let cr = cw.clamp(1.5, span * 0.28);
                let cd = (relief * 0.28).min(relief * 0.65);
                g.push((
                    "layers",
                    Json::arr([
                        layer("ridged", span * 0.24, 3, rough.min(relief * 0.08)),
                        layer("fbm", span * 0.1, 2, rough * 0.3),
                    ]),
                ));
                g.push(("thermal", Json::obj([("iterations", Json::from(4)), ("talus", ratio((flank + 4.0).min(38.0)))])));
                g.push((
                    "shaper",
                    Json::obj([
                        ("kind", Json::from("volcanic_cone")),
                        ("height", m(relief)),
                        ("flank", ratio(flank)),
                        ("crater_radius", m(cr)),
                        ("crater_depth", m(cd)),
                        ("center", Json::arr([m(0.0), m(0.0)])),
                    ]),
                ));
                let ash_col = w.color_override("ground").unwrap_or("#56524e").to_owned();
                let basalt_col = w.color_override("rock").unwrap_or("#3c3836").to_owned();
                let sulfur_col = w.color_override("sand").unwrap_or("#867e66").to_owned();
                g.push((
                    "splat",
                    Json::arr([
                        splat("apron_ash", &ash_col, [0.0, 18.0], [-20.0, relief * 0.5], 4.0, 0.2),
                        splat("basalt_flank", &basalt_col, [16.0, 90.0], [-20.0, 250.0], 4.0, 0.22),
                        splat("caldera_sulfur", &sulfur_col, [0.0, 22.0], [relief * 0.52, 250.0], 3.0, 0.15),
                    ]),
                ));
            }
            "cliff" => {
                let cliff_deg = slope.clamp(50.0, 86.0);
                let talus_deg = secondary.clamp(25.0, 44.0);
                let ledge = cw.clamp(0.4, span * 0.08);
                g.push((
                    "layers",
                    Json::arr([layer("fbm", span * 0.35, 3, rough.min(relief * 0.06))]),
                ));
                g.push((
                    "shaper",
                    Json::obj([
                        ("kind", Json::from("cliff_strata")),
                        ("height", m(relief)),
                        ("cliff", ratio(cliff_deg)),
                        ("strata", Json::from(strata)),
                        ("ledge", m(ledge)),
                        ("talus", ratio(talus_deg)),
                        ("azimuth", ratio(yaw_jitter * 0.5)),
                    ]),
                ));
                let beach_col = w.color_override("sand").unwrap_or("#ccb688").to_owned();
                let talus_col = w.color_override("rock").map(|c| shade_hex(c, -0.25)).unwrap_or_else(|| "#6c655c".to_owned());
                let lime_col = w.color_override("rock").unwrap_or("#9c9684").to_owned();
                let upland_col = w.color_override("ground").unwrap_or("#52743b").to_owned();
                g.push((
                    "splat",
                    Json::arr([
                        splat("beach", &beach_col, [0.0, 16.0], [-20.0, relief * 0.14], 2.0, 0.15),
                        splat("talus", &talus_col, [16.0, 42.0], [-20.0, relief * 0.55], 4.0, 0.25),
                        splat("limestone", &lime_col, [38.0, 90.0], [-20.0, 250.0], 4.0, 0.2),
                        splat("upland", &upland_col, [0.0, 22.0], [relief * 0.72, 250.0], 2.5, 0.18),
                    ]),
                ));
            }
            _ => {
                g.push((
                    "layers",
                    Json::arr([
                        layer("fbm", span * 0.62, strata.clamp(3, 5), relief * 0.48),
                        layer("fbm", span * 0.32, 3, rough * 0.7),
                    ]),
                ));
                g.push(("warp", m(span * 0.06)));
                g.push(("erosion", Json::obj([("droplets", Json::from(2500)), ("strength", ratio(erode * 0.65)), ("steps", Json::from(28))])));
                g.push(("thermal", Json::obj([("iterations", Json::from(16)), ("talus", ratio(secondary.clamp(20.0, 28.0)))])));
                let meadow_col = w.color_override("ground").unwrap_or("#567b3c").to_owned();
                let soil_col = w.color_override("sand").unwrap_or("#806c52").to_owned();
                let outcrop_col = w.color_override("rock").unwrap_or("#848078").to_owned();
                g.push((
                    "splat",
                    Json::arr([
                        splat("meadow", &meadow_col, [0.0, 22.0], [-50.0, 200.0], 5.0, 0.22),
                        splat("soil", &soil_col, [18.0, 36.0], [-50.0, 200.0], 5.0, 0.25),
                        splat("outcrop", &outcrop_col, [32.0, 90.0], [-50.0, 200.0], 5.0, 0.2),
                    ]),
                ));
            }
        }

        w.generated("landform", "ground", Json::obj(g), Vec::new())?;
        w.fact("footprint", span, "m");
        w.fact("relief", relief, "m");
        w.fact("slope_deg", slope, "deg");
        w.fact("secondary_deg", secondary, "deg");
        w.fact("concavity", conc, "ratio");
        w.fact("skirt_depth", skirt_depth, "m");
        w.fact("placement_y_offset", 0.0, "m");
        Ok(())
    }
}

fn layer(kind: &str, scale: f64, octaves: u32, amplitude: f64) -> Json {
    Json::obj([
        ("kind", Json::from(kind)),
        ("scale", m(scale.max(0.5))),
        ("octaves", Json::from(octaves)),
        ("amplitude", m(amplitude)),
    ])
}

fn splat(name: &str, color: &str, slope: [f64; 2], height: [f64; 2], soft: f64, noise: f64) -> Json {
    Json::obj([
        ("name", Json::from(name)),
        ("color", Json::from(color)),
        ("slope", Json::arr([ratio(slope[0]), ratio(slope[1])])),
        ("height", Json::arr([m(height[0]), m(height[1])])),
        ("soft", ratio(soft)),
        ("noise", ratio(noise)),
        ("noise_scale", m(6.0)),
    ])
}
