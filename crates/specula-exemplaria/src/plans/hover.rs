//! `hover`: rigid hovering craft (stage M: quad-rotor drones and ducted-thruster hover skiffs).
//!
//! - `layout: "quad"` (`quad_drone`): landing skids standing cleanly at `y = 0`, central avionics
//!   chassis, under-slung camera gimbal (`gimbal`), four X-arms with protective rotor guards, and
//!   four counter-rotating propeller rotors (`rotor_fl`, `rotor_fr`, `rotor_rl`, `rotor_rr`).
//! - `layout: "skiff"` (`hover_skiff`): landing pads at `y = 0`, sleek bevelled hull with swept
//!   canopy, twin ducted thruster nacelles with spinning Z-axis impellers (`rotor_l`, `rotor_r`),
//!   and articulated rear stabilizer trim vanes (`fin_l`, `fin_r`).

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::plans::rigid::{box_bevel, box_between, box_rot, cyl_between, cyl_y, sphere_at, torus_at};
use crate::write::Writing;
use specula_core::{dmath, Json};

pub struct Hover;

/// The plan.
pub static PLAN: Hover = Hover;

static SIZE: SizeDef = SizeDef {
    name: "span",
    unit: Unit::Metre,
    mean: 1.2,
    sd: 0.06,
    range: [0.25, 16.0],
    about: "overall rotor-to-rotor or hull span: the scale of the numbers' shares",
};

static NUMBERS: [NumberDef; 9] = [
    NumberDef { name: "body_length", unit: Unit::Metre, share: 0.52, exponent: 1.0, traits: &[], range: [0.12, 14.0], about: "central chassis or skiff hull length" },
    NumberDef { name: "body_width", unit: Unit::Metre, share: 0.34, exponent: 1.0, traits: &[("width", 1.0)], range: [0.08, 10.0], about: "central chassis or skiff hull width" },
    NumberDef { name: "body_height", unit: Unit::Metre, share: 0.16, exponent: 1.0, traits: &[("depth", 1.0)], range: [0.04, 5.0], about: "central chassis or skiff hull depth" },
    NumberDef { name: "stand_height", unit: Unit::Metre, share: 0.18, exponent: 1.0, traits: &[("depth", 1.0)], range: [0.04, 4.0], about: "ground to hull underside (landing skids / pads)" },
    NumberDef { name: "arm_reach", unit: Unit::Metre, share: 0.46, exponent: 1.0, traits: &[("width", 1.0)], range: [0.10, 10.0], about: "radial arm reach to each rotor or skiff thruster span" },
    NumberDef { name: "rotor_radius", unit: Unit::Metre, share: 0.21, exponent: 1.0, traits: &[], range: [0.04, 4.0], about: "propeller blade or thruster duct radius" },
    NumberDef { name: "pod_radius", unit: Unit::Metre, share: 0.065, exponent: 1.0, traits: &[("depth", 1.0)], range: [0.015, 2.0], about: "under-slung camera pod or thruster nozzle core radius" },
    NumberDef { name: "rotor_turns", unit: Unit::Ratio, share: 4.0, exponent: 0.0, traits: &[], range: [1.0, 16.0], about: "whole rotor revolutions per loop" },
    NumberDef { name: "vane_deg", unit: Unit::Degree, share: 16.0, exponent: 0.0, traits: &[], range: [2.0, 45.0], about: "gimbal yaw or trim-fin pitch sweep (degrees)" },
];

static RELATIONS: [RelationDef; 2] = [
    RelationDef { name: "rotors_clear_body", terms: &[("arm_reach", 1.0), ("rotor_radius", -0.85)], margin: 0.001, yields: "arm_reach", about: "arms place each rotor hub clear of the central fuselage" },
    RelationDef { name: "pod_fits_stand", terms: &[("stand_height", 1.0), ("pod_radius", -1.4)], margin: 0.001, yields: "stand_height", about: "landing skids hold the under-slung camera pod above the ground" },
];

static TRAITS: [TraitDef; 2] = [
    TraitDef { name: "width", spread: 0.03, about: "hull width and arm/thruster span together" },
    TraitDef { name: "depth", spread: 0.03, about: "hull depth, stand clearance and pod size together" },
];

static ROLES: [RoleDef; 4] = [
    RoleDef { name: "hull", hint: "#3b424c", about: "chassis shell, rotor guards and skiff hull" },
    RoleDef { name: "panel", hint: "#6c7682", about: "arms, rotor hubs, thruster nacelles and landing skids" },
    RoleDef { name: "glass", hint: "#7ab8d9", about: "cockpit canopy and optical cover" },
    RoleDef { name: "eye", hint: "#ffaa33", about: "gimbal lens and glowing thruster core" },
];

static OPTIONS: [OptionDef; 1] = [
    OptionDef { name: "layout", values: &["quad", "skiff"], default: "quad", about: "hovercraft layout: four-rotor X-frame quad drone or twin-thruster hover skiff" },
];

static MOTIONS: [MotionDef; 3] = [
    MotionDef { name: "hover", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "counter-rotating rotors spinning with gimbal or trim-vane sweep" },
    MotionDef { name: "spin", generator: "mechanism", patterns: &[], presets: &[], froude: false, about: "high-RPM rotor spin with level airframe" },
    MotionDef { name: "float", generator: "hover", patterns: &[], presets: &[], froude: false, about: "gentle hovering bob, pitch and roll" },
];

impl Plan for Hover {
    fn name(&self) -> &'static str {
        "hover"
    }
    fn about(&self) -> &'static str {
        "hovering craft: quad-rotor drones and thruster hover skiffs (spinning rotors, trim vanes)"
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
        let (bl, bw, bh, sh) = (n("body_length"), n("body_width"), n("body_height"), n("stand_height"));
        let (reach, rr, pod_r) = (n("arm_reach"), n("rotor_radius"), n("pod_radius"));
        let turns = dmath::round_f64(n("rotor_turns")).clamp(1.0, 16.0);
        let vane = n("vane_deg");
        let layout = s.option("layout");

        w.bone("root", None, [0.0; 3], Some([0.0, 0.2 * sh, 0.0]));
        w.bone("body", Some("root"), [0.0, sh, 0.0], Some([0.0, sh + bh, 0.5 * bl]));

        if layout == "quad" {
            write_quad(w, bl, bw, bh, sh, reach, rr, pod_r, turns, vane)?;
        } else {
            write_skiff(w, bl, bw, bh, sh, reach, rr, pod_r, turns, vane)?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn write_quad(
    w: &mut Writing,
    bl: f64,
    bw: f64,
    bh: f64,
    sh: f64,
    reach: f64,
    rr: f64,
    pod_r: f64,
    turns: f64,
    vane: f64,
) -> Result<(), Error> {
    let skid_x = 0.58 * bw;
    let skid_t = (0.08 * sh).max(0.008);
    // Landing skids grounded strictly on y = 0.0 (on `body` so skids rise with the airframe; tilt bounded for clearance).
    for (side, sx) in [("l", 1.0f64), ("r", -1.0)] {
        w.block(&format!("skid_{side}"), "panel", "body", [skid_t, skid_t, 0.92 * bl], [sx * skid_x, 0.0, 0.0])?;
        for (end, sz) in [("f", 0.30), ("r", -0.30)] {
            cyl_between(
                w,
                &format!("strut_{side}{end}"),
                "panel",
                "body",
                [sx * skid_x, 0.5 * skid_t, sz * bl],
                [sx * 0.34 * bw, sh + 0.12 * bh, sz * 0.72 * bl],
                0.45 * skid_t,
                0.45 * skid_t,
                8,
            )?;
        }
    }

    // Central aerodynamic avionics fuselage + top battery + front status bar + GPS mast.
    box_bevel(w, "chassis", "hull", "body", [bw, bh, bl], 0.18 * bh, [0.0, sh, 0.0])?;
    box_bevel(w, "battery", "panel", "body", [0.64 * bw, 0.42 * bh, 0.62 * bl], 0.08 * bh, [0.0, sh + 0.92 * bh, -0.04 * bl])?;
    w.block("front_visor", "glass", "body", [0.58 * bw, 0.24 * bh, 0.06 * bl], [0.0, sh + 0.46 * bh, 0.49 * bl])?;
    w.block("beacon", "eye", "body", [0.22 * bw, 0.10 * bh, 0.04 * bl], [0.0, sh + 0.76 * bh, 0.49 * bl])?;
    cyl_y(w, "gps_mast", "panel", "body", [0.0, sh + 1.32 * bh, -0.20 * bl], 0.03 * bw, 0.025 * bw, 0.52 * bh, 8)?;
    cyl_y(w, "gps_puck", "hull", "body", [0.0, sh + 1.82 * bh, -0.20 * bl], 0.14 * bw, 0.14 * bw, 0.12 * bh, 12)?;

    // Under-slung camera gimbal (always strictly above y = 0 by `pod_fits_stand`).
    let gim_y = sh - 0.55 * pod_r;
    let gim_z = 0.24 * bl;
    w.bone("gimbal", Some("body"), [0.0, sh, gim_z], Some([0.0, gim_y, gim_z + pod_r]));
    cyl_y(w, "gimbal_neck", "panel", "gimbal", [0.0, gim_y + 0.35 * pod_r, gim_z], 0.25 * pod_r, 0.30 * pod_r, sh - gim_y - 0.25 * pod_r, 10)?;
    sphere_at(w, "camera_pod", "hull", "gimbal", [0.0, gim_y, gim_z], 0.62 * pod_r, 1)?;
    cyl_between(w, "camera_lens", "eye", "gimbal", [0.0, gim_y, gim_z + 0.38 * pod_r], [0.0, gim_y, gim_z + 0.72 * pod_r], 0.36 * pod_r, 0.32 * pod_r, 12)?;

    // Four diagonal X-arms, motor cans, torus rotor guards, and spinning counter-rotating rotors.
    let diag = std::f64::consts::FRAC_1_SQRT_2 * reach;
    let arm_y = sh + 0.56 * bh;
    let motor_h = (0.34 * bh).max(0.015);
    let motor_r = (0.14 * rr).max(0.012);
    let hub_y = arm_y + motor_h;
    let specs = [
        ("fl", 1.0f64, 1.0f64, 1.0f64),
        ("fr", -1.0, 1.0, -1.0),
        ("rl", 1.0, -1.0, -1.0),
        ("rr", -1.0, -1.0, 1.0),
    ];
    let mut rotors_hover = Vec::with_capacity(4);
    let mut rotors_spin = Vec::with_capacity(4);
    for (tag, sx, sz, dir) in specs {
        let mx = sx * diag;
        let mz = sz * diag;
        cyl_between(w, &format!("arm_{tag}"), "panel", "body", [sx * 0.28 * bw, arm_y, sz * 0.28 * bl], [mx, arm_y, mz], 0.20 * bh, 0.16 * bh, 8)?;
        cyl_y(w, &format!("motor_{tag}"), "panel", "body", [mx, arm_y - 0.15 * motor_h, mz], motor_r, motor_r, 1.15 * motor_h, 12)?;
        torus_at(w, &format!("guard_{tag}"), "hull", "body", [mx, hub_y, mz], 1.06 * rr, (0.055 * rr).max(0.005), 18, 6)?;

        let rname = format!("rotor_{tag}");
        w.bone(&rname, Some("body"), [mx, hub_y, mz], Some([mx, hub_y + 0.12 * rr, mz]));
        cyl_y(w, &format!("spinner_{tag}"), "panel", &rname, [mx, hub_y, mz], 0.58 * motor_r, 0.25 * motor_r, 0.42 * motor_h, 10)?;
        let blade_t = (0.03 * rr).max(0.004);
        let blade_w = (0.14 * rr).max(0.012);
        box_rot(w, &format!("blade_a_{tag}"), "hull", &rname, [1.88 * rr, blade_t, blade_w], [8.0 * dir, 0.0, 0.0], [mx, hub_y + 0.16 * motor_h, mz])?;
        box_rot(w, &format!("blade_b_{tag}"), "hull", &rname, [blade_w, blade_t, 1.88 * rr], [0.0, 0.0, 8.0 * dir], [mx, hub_y + 0.16 * motor_h, mz])?;

        rotors_hover.push(Json::obj([("bone", Json::from(rname.as_str())), ("axis", Json::from("y")), ("turns", Json::from(dir * turns))]));
        rotors_spin.push(Json::obj([("bone", Json::from(rname)), ("axis", Json::from("y")), ("turns", Json::from(dir * (turns * 2.0).min(16.0)))]));
    }

    w.fact("span_built", 2.0 * (diag + 1.12 * rr), "m");
    w.fact("height_built", sh + 1.94 * bh, "m");

    let max_roll = round((0.008 / (0.65 * bw).max(0.1)).to_degrees().min(1.5), Unit::Degree);
    let max_pitch = round((0.008 / (0.55 * bl).max(0.1)).to_degrees().min(1.5), Unit::Degree);
    for def in &MOTIONS {
        let Some(_) = w.motion(def.name) else { continue };
        match def.name {
            "hover" => {
                w.clip(Json::obj([
                    ("name", Json::from("hover")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(1.2)),
                    ("note", Json::from("quad-rotor counter-rotating blades with optical gimbal scan")),
                    ("rotors", Json::Arr(rotors_hover.clone())),
                    ("joints", Json::arr([
                        Json::obj([("bone", Json::from("gimbal")), ("axis", Json::from("y")), ("from", Json::from(round(-vane, Unit::Degree))), ("to", Json::from(round(vane, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]),
                    ])),
                    ("wobble", Json::arr([
                        Json::obj([("bone", Json::from("body")), ("axis", Json::from("z")), ("deg", Json::from(max_roll)), ("cycles", Json::from(1))]),
                    ])),
                ]));
            }
            "spin" => {
                w.clip(Json::obj([
                    ("name", Json::from("spin")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(1.0)),
                    ("note", Json::from("high-RPM quad-rotor spin with level airframe")),
                    ("rotors", Json::Arr(rotors_spin.clone())),
                ]));
            }
            _ => {
                let bob = round((0.015 * sh).min(0.008), Unit::Metre);
                w.clip(Json::obj([
                    ("name", Json::from("float")),
                    ("kind", Json::from("hover")),
                    ("duration", Json::from(2.4)),
                    ("note", Json::from("gentle air-cushion float bob and trim")),
                    ("pelvis", Json::from("body")),
                    ("bob", Json::from(bob)),
                    ("bobs", Json::from(1)),
                    ("pitch", Json::from(max_pitch)),
                    ("roll", Json::from(max_roll)),
                ]));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_skiff(
    w: &mut Writing,
    bl: f64,
    bw: f64,
    bh: f64,
    sh: f64,
    reach: f64,
    rr: f64,
    pod_r: f64,
    turns: f64,
    vane: f64,
) -> Result<(), Error> {
    let pad_h = (0.14 * sh).max(0.012);
    // Retractable landing pads grounded strictly at y = 0.0.
    for (tag, px, pz) in [("fl", 0.34 * bw, 0.28 * bl), ("fr", -0.34 * bw, 0.28 * bl), ("rl", 0.38 * bw, -0.28 * bl), ("rr", -0.38 * bw, -0.28 * bl)] {
        w.block(&format!("pad_{tag}"), "panel", "body", [0.16 * bw, pad_h, 0.14 * bl], [px, 0.0, pz])?;
        cyl_between(w, &format!("leg_{tag}"), "panel", "body", [px, 0.8 * pad_h, pz], [0.85 * px, sh + 0.1 * bh, pz], 0.04 * bw, 0.04 * bw, 8)?;
    }

    // Sleek bevelled skiff hull + tapered bow + side sponsons + cockpit canopy.
    box_bevel(w, "skiff_hull", "hull", "body", [bw, bh, 0.72 * bl], 0.20 * bh, [0.0, sh, -0.06 * bl])?;
    box_bevel(w, "skiff_bow", "hull", "body", [0.68 * bw, 0.74 * bh, 0.36 * bl], 0.18 * bh, [0.0, sh + 0.10 * bh, 0.34 * bl])?;
    box_bevel(w, "canopy", "glass", "body", [0.56 * bw, 0.62 * bh, 0.44 * bl], 0.18 * bh, [0.0, sh + 0.82 * bh, 0.08 * bl])?;
    box_bevel(w, "intake_deck", "panel", "body", [0.64 * bw, 0.26 * bh, 0.34 * bl], 0.06 * bh, [0.0, sh + 0.92 * bh, -0.28 * bl])?;

    // Twin ducted thruster pods + spinning Z-axis impellers + articulated trim fins.
    let nac_x = (0.5 * bw + 0.65 * rr).max(0.60 * reach);
    let nac_y = sh + 0.56 * bh;
    let nac_z = -0.30 * bl;
    let nac_l = 0.34 * bl;
    let mut rotors = Vec::with_capacity(2);
    let mut fins = Vec::with_capacity(2);
    for (side, sx, dir) in [("l", 1.0f64, 1.0f64), ("r", -1.0, -1.0)] {
        let tx = sx * nac_x;
        // Outrigger pylon from hull to thruster nacelle.
        box_between(w, &format!("pylon_{side}"), "panel", "body", [sx * 0.44 * bw, nac_y, nac_z], [tx, nac_y, nac_z], 0.18 * bl, 0.28 * bh)?;
        // Outer thruster housing cylinder + glowing nozzle core.
        cyl_between(w, &format!("nacelle_{side}"), "hull", "body", [tx, nac_y, nac_z - 0.5 * nac_l], [tx, nac_y, nac_z + 0.5 * nac_l], rr, 0.92 * rr, 16)?;
        cyl_between(w, &format!("nozzle_{side}"), "eye", "body", [tx, nac_y, nac_z - 0.54 * nac_l], [tx, nac_y, nac_z - 0.32 * nac_l], 0.72 * rr.min(1.4 * pod_r), 0.76 * rr.min(1.4 * pod_r), 12)?;

        // Spinning intake impeller rotor about Z (proud of intake face for silhouette clarity).
        let rname = format!("rotor_{side}");
        let imp_z = nac_z + 0.52 * nac_l;
        w.bone(&rname, Some("body"), [tx, nac_y, imp_z], Some([tx, nac_y, imp_z + 0.14 * nac_l]));
        let bt = (0.10 * rr).max(0.010);
        cyl_between(w, &format!("imp_hub_{side}"), "eye", &rname, [tx, nac_y, imp_z - 0.04 * nac_l], [tx, nac_y, imp_z + 0.12 * nac_l], 0.34 * rr, 0.12 * rr, 12)?;
        w.block(&format!("imp_a_{side}"), "panel", &rname, [1.72 * rr, 0.20 * rr, bt], [tx, nac_y - 0.10 * rr, imp_z])?;
        w.block(&format!("imp_b_{side}"), "panel", &rname, [0.20 * rr, 1.72 * rr, bt], [tx, nac_y - 0.86 * rr, imp_z])?;
        rotors.push(Json::obj([("bone", Json::from(rname)), ("axis", Json::from("z")), ("turns", Json::from(dir * turns))]));

        // Articulated rear stabilizer trim fin pitching about X.
        let fname = format!("fin_{side}");
        let fin_x = sx * (nac_x + 0.92 * rr);
        w.bone(&fname, Some("body"), [fin_x, nac_y, nac_z - 0.10 * nac_l], Some([fin_x + sx * 0.45 * rr, nac_y, nac_z - 0.20 * nac_l]));
        w.block(&format!("fin_blade_{side}"), "hull", &fname, [0.75 * rr, 0.10 * bh, 0.24 * bl], [fin_x + sx * 0.36 * rr, nac_y - 0.05 * bh, nac_z - 0.10 * nac_l])?;
        fins.push(Json::obj([("bone", Json::from(fname)), ("axis", Json::from("x")), ("from", Json::from(round(-vane, Unit::Degree))), ("to", Json::from(round(vane, Unit::Degree))), ("wave", Json::from("sine")), ("cycles", Json::from(1))]));
    }

    w.fact("span_built", 2.0 * (nac_x + 1.68 * rr), "m");
    w.fact("height_built", sh + 1.44 * bh, "m");

    for def in &MOTIONS {
        let Some(_) = w.motion(def.name) else { continue };
        match def.name {
            "hover" => {
                w.clip(Json::obj([
                    ("name", Json::from("hover")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(1.6)),
                    ("note", Json::from("skiff twin impellers spinning with active trim-fin pitch")),
                    ("rotors", Json::Arr(rotors.clone())),
                    ("joints", Json::Arr(fins.clone())),
                ]));
            }
            "spin" => {
                w.clip(Json::obj([
                    ("name", Json::from("spin")),
                    ("kind", Json::from("mechanism")),
                    ("duration", Json::from(1.0)),
                    ("note", Json::from("full-thrust impeller spin")),
                    ("rotors", Json::Arr(rotors.clone())),
                ]));
            }
            _ => {
                let bob = round((0.015 * sh).min(0.008), Unit::Metre);
                let max_pitch = round((0.008 / (0.55 * bl).max(0.1)).to_degrees().min(1.2), Unit::Degree);
                let max_roll = round((0.008 / (0.55 * bw).max(0.1)).to_degrees().min(1.5), Unit::Degree);
                w.clip(Json::obj([
                    ("name", Json::from("float")),
                    ("kind", Json::from("hover")),
                    ("duration", Json::from(2.4)),
                    ("note", Json::from("gentle air-cushion hover bob and bank")),
                    ("pelvis", Json::from("body")),
                    ("bob", Json::from(bob)),
                    ("bobs", Json::from(1)),
                    ("pitch", Json::from(max_pitch)),
                    ("roll", Json::from(max_roll)),
                ]));
            }
        }
    }
    Ok(())
}
