//! `tracked`: a rigid tracked vehicle (stage M: armoured haulers and battle tanks).
//!
//! Twin continuous track assemblies with front drive sprockets, rear idlers and five rolling road
//! wheels per side (`wheel_1l..wheel_5r`), a bevelled armoured hull above ground clearance, and an
//! optional walled cargo bed + cab (`tracked_hauler`), slewing turret + elevating main gun
//! (`tank`), or flat utility deck. Every road wheel's bone head sits at `r_eff = wheel_radius +
//! track_shoe`, so `roll` turns every road wheel at `distance / duration / r_eff` with zero slip
//! under the anim library's `rolling` check.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::plans::rigid::{box_bevel, box_between, box_rot, cyl_along_x, cyl_between, cyl_y, G};
use crate::plans::wheeled::{keys_a_turn_rate, CLIP_WORK};
use crate::write::{m, Writing};
use specula_core::Json;

pub struct Tracked;

/// The plan.
pub static PLAN: Tracked = Tracked;

static SIZE: SizeDef = SizeDef {
    name: "length",
    unit: Unit::Metre,
    mean: 5.5,
    sd: 0.25,
    range: [0.8, 20.0],
    about: "overall hull length: the scale of the numbers' shares",
};

const WHEEL_SIDES: u32 = 20;
const HUB_SIDES: u32 = 12;
const BARREL_SIDES: u32 = 16;
const ROAD_WHEELS: usize = 5;

static NUMBERS: [NumberDef; 11] = [
    NumberDef { name: "hull_length", unit: Unit::Metre, share: 0.94, exponent: 1.0, traits: &[], range: [0.5, 20.0], about: "armoured hull length, rear to glacis nose" },
    NumberDef { name: "hull_width", unit: Unit::Metre, share: 0.50, exponent: 1.0, traits: &[("width", 1.0)], range: [0.3, 8.0], about: "overall vehicle width across the track skirts" },
    NumberDef { name: "hull_height", unit: Unit::Metre, share: 0.20, exponent: 1.0, traits: &[("height", 1.0)], range: [0.1, 4.0], about: "upper hull depth above the tracks" },
    NumberDef { name: "clearance", unit: Unit::Metre, share: 0.08, exponent: 1.0, traits: &[("height", 1.0)], range: [0.04, 2.0], about: "ground to lower hull belly" },
    NumberDef { name: "track_length", unit: Unit::Metre, share: 0.78, exponent: 1.0, traits: &[], range: [0.4, 18.0], about: "overall track run length, idler to drive sprocket" },
    NumberDef { name: "track_width", unit: Unit::Metre, share: 0.095, exponent: 1.0, traits: &[("width", 1.0)], range: [0.04, 1.5], about: "single track shoe width" },
    NumberDef { name: "track_height", unit: Unit::Metre, share: 0.165, exponent: 1.0, traits: &[("height", 1.0)], range: [0.10, 2.5], about: "ground to top of upper track run" },
    NumberDef { name: "wheel_radius", unit: Unit::Metre, share: 0.058, exponent: 1.0, traits: &[], range: [0.04, 1.0], about: "road wheel outer radius" },
    NumberDef { name: "top_height", unit: Unit::Metre, share: 0.14, exponent: 1.0, traits: &[("height", 1.0)], range: [0.06, 3.0], about: "cab/bed wall height or turret height above hull deck" },
    NumberDef { name: "cannon_length", unit: Unit::Metre, share: 0.58, exponent: 1.0, traits: &[], range: [0.15, 10.0], about: "main gun barrel length (turret option)" },
    NumberDef { name: "turret_sweep", unit: Unit::Degree, share: 35.0, exponent: 0.0, traits: &[], range: [5.0, 120.0], about: "turret half-slew angle (degrees each side)" },
];

static RELATIONS: [RelationDef; 5] = [
    RelationDef { name: "tracks_fit_width", terms: &[("hull_width", 1.0), ("track_width", -2.2)], margin: 0.001, yields: "hull_width", about: "twin tracks leave space for the central armoured hull tub" },
    RelationDef { name: "wheels_fit_track_height", terms: &[("track_height", 1.0), ("wheel_radius", -2.3)], margin: 0.001, yields: "track_height", about: "road wheels and track shoes fit cleanly beneath the upper track run" },
    RelationDef { name: "hull_over_clearance", terms: &[("track_height", 1.0), ("clearance", -1.0)], margin: 0.005, yields: "track_height", about: "lower hull tub has positive depth between ground clearance and deck" },
    RelationDef { name: "wheels_fit_track_length", terms: &[("track_length", 1.0), ("wheel_radius", -10.5)], margin: 0.001, yields: "track_length", about: "five road-wheel stations fit along the track without colliding" },
    RelationDef { name: "hull_over_track_length", terms: &[("hull_length", 1.0), ("track_length", -1.0)], margin: 0.001, yields: "hull_length", about: "armoured hull spans at least the track length" },
];

static TRAITS: [TraitDef; 2] = [
    TraitDef { name: "width", spread: 0.03, about: "hull and track widths together" },
    TraitDef { name: "height", spread: 0.03, about: "clearance, track, hull and turret heights together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "hull", hint: "#4d5d43", about: "armoured hull, track skirts, cab or turret" },
    RoleDef { name: "panel", hint: "#3c4146", about: "sprockets, road-wheel hubs, gun barrel and trim" },
    RoleDef { name: "glass", hint: "#8aa4b8", about: "cab windscreen or commander vision blocks" },
    RoleDef { name: "tyre", hint: "#222426", about: "track belts and rubber road-wheel treads" },
];

static OPTIONS: [OptionDef; 1] = [
    OptionDef { name: "top", values: &["bed", "turret", "flat"], default: "bed", about: "superstructure on the hull: cab and walled cargo bed, slewing cannon turret, or flat deck" },
];

static MOTIONS: [MotionDef; 3] = [
    MotionDef { name: "roll", generator: "mechanism", patterns: &[], presets: &[], froude: true, about: "one full turn of the road wheels at a Froude number on effective rolling radius (no slip)" },
    MotionDef { name: "turret_sweep", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "turret slewing side to side while the main gun elevates" },
    MotionDef { name: "idle", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "stationary engine vibration on the hull with wheels at rest" },
];

impl Plan for Tracked {
    fn name(&self) -> &'static str {
        "tracked"
    }
    fn about(&self) -> &'static str {
        "rigid tracked vehicles: armoured haulers and tanks (twin tracks, road wheels, optional turret)"
    }
    fn category(&self) -> &'static str {
        "machine"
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
        &MOTIONS
    }
    fn relations(&self) -> &'static [RelationDef] {
        &RELATIONS
    }

    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        let n = |k: &str| s.get(k);
        let (hl, hw, hh, cl) = (n("hull_length"), n("hull_width"), n("hull_height"), n("clearance"));
        let (tl, tw, th, wr) = (n("track_length"), n("track_width"), n("track_height"), n("wheel_radius"));
        let (top_h, gun_l, sweep) = (n("top_height"), n("cannon_length"), n("turret_sweep"));
        let top = s.option("top");

        let shoe = round((0.08 * wr).max(0.004), Unit::Metre);
        let r_eff = round(wr + shoe, Unit::Metre);
        let track_x = 0.5 * (hw - tw);
        let hull_top = th + hh;
        let tub_w = (hw - 2.06 * tw).max(0.02);

        w.bone("root", None, [0.0; 3], Some([0.0, 0.1 * th, 0.0]));
        w.bone("body", Some("root"), [0.0, cl, 0.0], Some([0.0, hull_top, 0.5 * hl]));

        // Central lower hull tub + bevelled main armoured upper deck + sloped front glacis.
        w.block("hull_tub", "panel", "body", [tub_w, th - cl + 0.05 * hh, 0.90 * hl], [0.0, cl, 0.0])?;
        box_bevel(w, "hull_deck", "hull", "body", [hw, hh, 0.90 * hl], 0.08 * hh, [0.0, th, -0.02 * hl])?;
        // Sloped front glacis armour nose (angled rearward) and rear engine grille.
        box_rot(w, "glacis", "hull", "body", [0.96 * hw, 0.72 * hh, 0.18 * hl], [-26.0, 0.0, 0.0], [0.0, th + 0.06 * hh, 0.44 * hl])?;
        w.block("engine_grille", "panel", "body", [0.64 * hw, 0.08 * hh, 0.24 * hl], [0.0, hull_top - 0.02 * hh, -0.30 * hl])?;

        // Twin continuous track assemblies: ground contact shoe at y = 0.0, upper run, sloped
        // sprocket/idler ramps, armored side skirts, and five rolling road wheels per side.
        let z_front = 0.5 * tl - 0.65 * wr;
        let z_rear = -0.5 * tl + 0.65 * wr;
        let z_wheel_front = 0.34 * tl;
        let z_wheel_rear = -0.34 * tl;
        let drum_y = (th - shoe - 0.85 * wr).max(r_eff);
        let drum_r = 0.82 * wr;

        let mut wheels_json = Vec::with_capacity(2 * ROAD_WHEELS);
        for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
            let tx = sx * track_x;
            // Bottom track belt strictly grounded on y = 0.0.
            w.block(&format!("track_bot_{side}"), "tyre", "root", [tw, shoe, z_wheel_front - z_wheel_rear + 0.4 * wr], [tx, 0.0, 0.0])?;
            // Upper return track run.
            w.block(&format!("track_top_{side}"), "tyre", "root", [tw, shoe, z_front - z_rear], [tx, th - shoe, 0.0])?;
            // Front & rear angled track belt transitions from ground up to sprocket/idler drums.
            box_between(
                w,
                &format!("track_ramp_f_{side}"),
                "tyre",
                "root",
                [tx, 0.5 * shoe, z_wheel_front + 0.15 * wr],
                [tx, drum_y - 0.3 * drum_r, z_front + 0.65 * drum_r],
                tw,
                shoe,
            )?;
            box_between(
                w,
                &format!("track_ramp_r_{side}"),
                "tyre",
                "root",
                [tx, 0.5 * shoe, z_wheel_rear - 0.15 * wr],
                [tx, drum_y - 0.3 * drum_r, z_rear - 0.65 * drum_r],
                tw,
                shoe,
            )?;
            // Front drive sprocket and rear tension idler drums.
            cyl_along_x(w, &format!("sprocket_{side}"), "panel", "root", tx - 0.48 * tw, drum_y, z_front, drum_r, 0.96 * tw, HUB_SIDES)?;
            cyl_along_x(w, &format!("idler_{side}"), "panel", "root", tx - 0.48 * tw, drum_y, z_rear, drum_r, 0.96 * tw, HUB_SIDES)?;
            // Upper armoured track skirt (leaves lower road wheels clearly visible).
            let skirt_x = sx * (0.5 * hw + 0.015 * tw);
            w.block(&format!("skirt_{side}"), "hull", "body", [0.10 * tw, 0.48 * th, 0.92 * tl], [skirt_x, 0.56 * th, 0.0])?;

            // Five rolling road wheels per side: bone head strictly at y = r_eff (0 slip).
            for k in 0..ROAD_WHEELS {
                let frac = k as f64 / (ROAD_WHEELS - 1) as f64;
                let wz = z_wheel_front - frac * (z_wheel_front - z_wheel_rear);
                let bname = format!("wheel_{}{side}", k + 1);
                w.bone(&bname, Some("root"), [tx, r_eff, wz], Some([tx + sx * 0.45 * tw, r_eff, wz]));
                cyl_along_x(w, &format!("road_tyre_{}{side}", k + 1), "tyre", &bname, tx - 0.46 * tw, r_eff, wz, wr, 0.92 * tw, WHEEL_SIDES)?;
                cyl_along_x(w, &format!("road_hub_{}{side}", k + 1), "panel", &bname, tx - 0.50 * tw, r_eff, wz, 0.55 * wr, 1.00 * tw, HUB_SIDES)?;
                w.block(&format!("road_mark_{}{side}", k + 1), "panel", &bname, [0.14 * tw, 0.14 * wr, 0.14 * wr], [tx + sx * 0.48 * tw, r_eff + 0.62 * wr, wz])?;
                wheels_json.push(Json::obj([("bone", Json::from(bname)), ("radius", m(r_eff))]));
            }
        }

        // Superstructure by `top` option.
        let mut built_h = hull_top;
        match top {
            "turret" => {
                let tz = 0.04 * hl;
                let tur_w = 0.68 * hw;
                let tur_l = 0.46 * hl;
                w.bone("turret", Some("body"), [0.0, hull_top, tz], Some([0.0, hull_top + top_h, tz]));
                // Turret ring + angular bevelled turret armour + rear storage bustle + commander cupola.
                cyl_y(w, "turret_ring", "panel", "turret", [0.0, hull_top - 0.04 * hh, tz], 0.42 * tur_w, 0.42 * tur_w, 0.14 * top_h + 0.04 * hh, 16)?;
                box_bevel(w, "turret_body", "hull", "turret", [tur_w, top_h, tur_l], 0.12 * top_h, [0.0, hull_top + 0.04 * top_h, tz - 0.02 * hl])?;
                w.block("turret_bustle", "panel", "turret", [0.78 * tur_w, 0.58 * top_h, 0.24 * tur_l], [0.0, hull_top + 0.34 * top_h, tz - 0.52 * tur_l])?;
                cyl_y(w, "cupola", "hull", "turret", [0.22 * tur_w, hull_top + 0.96 * top_h, tz - 0.12 * tur_l], 0.15 * tur_w, 0.14 * tur_w, 0.24 * top_h, 12)?;
                cyl_y(w, "cupola_glass", "glass", "turret", [0.22 * tur_w, hull_top + 1.06 * top_h, tz - 0.12 * tur_l], 0.155 * tur_w, 0.155 * tur_w, 0.08 * top_h, 12)?;
                // Gun mantlet & elevating main cannon barrel with mid-barrel bore evacuator + muzzle brake.
                let mantlet_z = tz + 0.46 * tur_l;
                let gun_y = hull_top + 0.54 * top_h;
                w.bone("cannon", Some("turret"), [0.0, gun_y, mantlet_z], Some([0.0, gun_y, mantlet_z + gun_l]));
                box_bevel(w, "mantlet", "panel", "cannon", [0.36 * tur_w, 0.44 * top_h, 0.16 * tur_l], 0.06 * top_h, [0.0, gun_y - 0.22 * top_h, mantlet_z])?;
                let br0 = (0.105 * top_h).max(0.02);
                let br1 = 0.72 * br0;
                cyl_between(w, "barrel", "panel", "cannon", [0.0, gun_y, mantlet_z], [0.0, gun_y, mantlet_z + gun_l], br0, br1, BARREL_SIDES)?;
                cyl_between(w, "bore_evacuator", "hull", "cannon", [0.0, gun_y, mantlet_z + 0.40 * gun_l], [0.0, gun_y, mantlet_z + 0.56 * gun_l], 1.48 * br0, 1.48 * br0, BARREL_SIDES)?;
                cyl_between(w, "muzzle_cap", "panel", "cannon", [0.0, gun_y, mantlet_z + 0.94 * gun_l], [0.0, gun_y, mantlet_z + 1.02 * gun_l], 1.24 * br1, 1.18 * br1, BARREL_SIDES)?;
                built_h = hull_top + 1.24 * top_h;
            }
            "bed" => {
                // Armoured forward cab + rear walled cargo bed.
                let cab_l = 0.34 * hl;
                let cab_z = 0.20 * hl;
                box_bevel(w, "cab", "hull", "body", [0.84 * hw, top_h, cab_l], 0.08 * top_h, [0.0, hull_top - 0.04 * hh, cab_z])?;
                w.block("windscreen", "glass", "body", [0.72 * hw, 0.42 * top_h, 0.04 * hl], [0.0, hull_top + 0.42 * top_h, cab_z + 0.50 * cab_l])?;
                w.block("cab_hatch", "panel", "body", [0.36 * hw, 0.10 * top_h, 0.38 * cab_l], [0.16 * hw, hull_top + 0.94 * top_h, cab_z - 0.06 * cab_l])?;
                // Rear walled cargo bed behind the cab.
                let bed_l = 0.42 * hl;
                let bed_z = -0.22 * hl;
                let wall_h = 0.65 * top_h;
                let wall_t = 0.05 * hw;
                w.block("bed_floor", "panel", "body", [0.86 * hw, 0.06 * top_h, bed_l], [0.0, hull_top - 0.02 * hh, bed_z])?;
                for (name, sx) in [("bed_wall_l", 1.0), ("bed_wall_r", -1.0)] {
                    w.block(name, "hull", "body", [wall_t, wall_h, bed_l], [sx * (0.43 * hw - 0.5 * wall_t), hull_top, bed_z])?;
                }
                w.block("bed_wall_back", "hull", "body", [0.86 * hw - 2.2 * wall_t, 0.92 * wall_h, wall_t], [0.0, hull_top, bed_z - 0.5 * bed_l + 0.5 * wall_t])?;
                built_h = hull_top + 1.04 * top_h;
            }
            _ => {
                // Flat utility deck with central armoured hatch and side rails.
                w.block("deck_hatch", "panel", "body", [0.46 * hw, 0.22 * top_h, 0.42 * hl], [0.0, hull_top - 0.02 * hh, 0.04 * hl])?;
                built_h = hull_top + 0.22 * top_h;
            }
        }

        w.fact("length_built", hl, "m");
        w.fact("height_built", built_h, "m");
        w.fact("rolling_radius", r_eff, "m");

        // Clips.
        let bone_count = (2 + 2 * ROAD_WHEELS + if top == "turret" { 2 } else { 0 }) as u64;
        for def in &MOTIONS {
            let Some(motion) = w.motion(def.name) else { continue };
            match def.name {
                "roll" => {
                    let fr = motion.froude.unwrap_or(0.6);
                    let speed = (fr * G * r_eff).sqrt();
                    let longest = 60.0f64.min((CLIP_WORK / bone_count - 1) as f64 / 30.0);
                    let natural = std::f64::consts::TAU * r_eff / speed;
                    let duration = round(natural.clamp(0.05, longest), Unit::Ratio);
                    let rate = keys_a_turn_rate(duration);
                    let mut clip = vec![
                        ("name", Json::from("roll")),
                        ("kind", Json::from("mechanism")),
                        ("duration", Json::from(duration)),
                        ("note", Json::from(format!("one turn of all road wheels at Froude {fr} on effective radius {r_eff} m: {speed:.3} m/s (no slip)"))),
                        ("wheels", Json::Arr(wheels_json.clone())),
                    ];
                    if let Some(hz) = rate {
                        clip.push(("rate", Json::from(hz)));
                    }
                    w.clip(Json::obj(clip));
                }
                "turret_sweep" => {
                    if top != "turret" {
                        return Err(Error::new("unknown_name", "motion.turret_sweep", "this kind's top is not turret: it has no turret_sweep clip"));
                    }
                    w.clip(Json::obj([
                        ("name", Json::from("turret_sweep")),
                        ("kind", Json::from("mechanism")),
                        ("duration", Json::from(4.0)),
                        ("note", Json::from("turret slewing side to side while main gun elevates")),
                        ("joints", Json::arr([
                            Json::obj([("bone", Json::from("turret")), ("axis", Json::from("y")), ("from", Json::from(round(-sweep, Unit::Degree))), ("to", Json::from(round(sweep, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                            Json::obj([("bone", Json::from("cannon")), ("axis", Json::from("x")), ("from", Json::from(-10.0)), ("to", Json::from(4.0)), ("wave", Json::from("cosine")), ("cycles", Json::from(1))]),
                        ])),
                    ]));
                }
                _ => {
                    w.clip(Json::obj([
                        ("name", Json::from("idle")),
                        ("kind", Json::from("mechanism")),
                        ("duration", Json::from(2.0)),
                        ("note", Json::from("stationary diesel idle tremor on the hull")),
                        ("wobble", Json::arr([Json::obj([("bone", Json::from("body")), ("axis", Json::from("x")), ("deg", Json::from(0.35)), ("cycles", Json::from(2))])])),
                    ]));
                }
            }
        }
        Ok(())
    }
}
