//! The single source of truth for every tunable number ("knob") of the anatomy generators
//! (`homo_body`, `homo_head`, `rig.homo`, `body_plan`, `pilus`): its recipe path, unit, range
//! and default, declared once and consumed identically by the recipe parser
//! (`recipe/procgen.rs`), `model_schema` and `sight_nodes` (docs/design/REALISM_SIGHT_HANDLES.md
//! §5, owner decision 3A).
//!
//! This file also carries the surface-detail tier a character asks for (§2.2), parsed on the
//! generators' configs and read by the atlas baker.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use specula_corpus::body::{AGES, TRAIT_LIMIT};
use specula_corpus::{ansur, Body};
pub use specula_corpus::Sex;

use crate::dmath;
use crate::homo::facies::Face;
use crate::homo::{Homo, SHAPING};
use crate::nervus::planum_data::{BodyPlanData, MAX_PLAN_SCALE, MIN_PLAN_SCALE};
use crate::pilus::{HairParams, HairStyle};

/// Which surface-detail tier a character's skin is built for (`surface_tier`, §2.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SurfaceTier {
    /// Pick by the GPU at load time: discrete → `Atlas`, anything else → `Parts`.
    #[default]
    Auto,
    /// Per-part materials and micro-detail only (fast, low VRAM: integrated GPUs).
    Parts,
    /// A baked anatomical UV atlas (base colour, normal, ORM).
    Atlas,
}

impl SurfaceTier {
    /// Every tier, in declaration order.
    pub const ALL: [SurfaceTier; 3] = [SurfaceTier::Auto, SurfaceTier::Parts, SurfaceTier::Atlas];

    /// Its recipe spelling (`"auto"`, `"parts"`, `"atlas"`).
    pub const fn name(self) -> &'static str {
        match self {
            SurfaceTier::Auto => "auto",
            SurfaceTier::Parts => "parts",
            SurfaceTier::Atlas => "atlas",
        }
    }

    /// The tier spelled `s`, if any.
    pub fn parse(s: &str) -> Option<SurfaceTier> {
        Self::ALL.into_iter().find(|t| t.name() == s)
    }
}

/// The atlas edge lengths a recipe may ask for (`atlas_size`).
pub const ATLAS_SIZES: [u32; 3] = [256, 512, 1024];

/// A character's surface-detail request: its tier and, when given, its atlas edge in texels
/// (`None` = the tier's default: 512 for `atlas`, 256 for `parts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SurfaceSpec {
    pub tier: SurfaceTier,
    pub atlas_size: Option<u32>,
}

impl SurfaceSpec {
    /// The atlas edge this request resolves to once its tier is known (`Auto` resolved by
    /// the caller): the explicit size, else 512 for `Atlas` and 256 for `Parts`.
    pub fn resolved_size(&self, tier: SurfaceTier) -> u32 {
        self.atlas_size.unwrap_or(if tier == SurfaceTier::Atlas { 512 } else { 256 })
    }
}

// ---------------------------------------------------------------------------------------------
// Single-source KnobSpec registry (§5, owner decision 3A)

/// Reconciled iris-to-eyeball angular radius ratio defaults (realistic vs. anime).
pub const DEFAULT_IRIS_RATIO_REALISTIC: f64 = 0.41;
pub const DEFAULT_IRIS_RATIO_ANIME: f64 = 0.50;

/// Value kind carried by a [`KnobSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KnobKind {
    /// Continuous finite real number inside `[min, max]`.
    Number,
    /// Whole number inside `[min, max]`.
    Int,
    /// Colour string (`#rrggbb` or a style palette/material/role name).
    Color,
}

/// Static descriptor for a constant-metadata knob (macro overrides, plan scales, pilus, colours).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticKnobSpec {
    pub id: &'static str,
    pub path: &'static str,
    pub kind: KnobKind,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub coupled_with: &'static [&'static str],
}

impl StaticKnobSpec {
    /// Converts this static descriptor into an owned [`KnobSpec`].
    pub fn to_knob_spec(self) -> KnobSpec {
        KnobSpec {
            id: self.id.to_owned(),
            path: self.path.to_owned(),
            kind: self.kind,
            unit: self.unit,
            min: self.min,
            max: self.max,
            default: self.default,
            coupled_with: self.coupled_with,
        }
    }
}

/// Authoritative specification of one tunable anatomy knob.
#[derive(Clone, Debug, PartialEq)]
pub struct KnobSpec {
    /// Stable identifier (e.g. `"homo.stature"`, `"homo.override.mouth.breadth"`).
    pub id: String,
    /// Recipe-relative dotted path on the op object (e.g. `"overrides.mouth.breadth"`,
    /// `"traits.shoulders"`, `"scales.snout_length"`, `"colors.skin"`).
    pub path: String,
    /// Numeric vs. integer vs. colour value kind.
    pub kind: KnobKind,
    /// Physical or semantic unit (`"m"`, `"kg"`, `"sd"`, `"yr"`, `"deg"`, `"ratio"`, `"conc"`, `"srgb"`, `""`).
    pub unit: &'static str,
    /// Inclusive minimum valid value (`0.0` for `KnobKind::Color`).
    pub min: f64,
    /// Inclusive maximum valid value (`0.0` for `KnobKind::Color`).
    pub max: f64,
    /// Default value for the canonical context.
    pub default: f64,
    /// Recipe-relative paths of knobs whose legal range or geometry couples with this one.
    pub coupled_with: &'static [&'static str],
}

/// Machine-readable refusal code from [`check`], [`check_homo`], or [`surface_spec_from`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KnobErrorCode {
    UnknownOp,
    UnknownKnob,
    OutOfRange,
    NotFinite,
    InvalidChoice,
}

impl KnobErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownOp => "unknown_op",
            Self::UnknownKnob => "unknown_knob",
            Self::OutOfRange => "out_of_range",
            Self::NotFinite => "not_finite",
            Self::InvalidChoice => "invalid_choice",
        }
    }
}

/// Structured validation error returned when checking a knob value or surface spec.
#[derive(Clone, Debug, PartialEq)]
pub struct KnobError {
    pub path: String,
    pub code: KnobErrorCode,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub message: String,
}

impl fmt::Display for KnobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for KnobError {}

fn kerr(path: impl Into<String>, code: KnobErrorCode, value: f64, min: f64, max: f64, message: String) -> KnobError {
    KnobError { path: path.into(), code, value, min, max, message }
}

const fn num_spec(
    id: &'static str,
    path: &'static str,
    unit: &'static str,
    min: f64,
    max: f64,
    default: f64,
    coupled_with: &'static [&'static str],
) -> StaticKnobSpec {
    StaticKnobSpec { id, path, kind: KnobKind::Number, unit, min, max, default, coupled_with }
}

const fn int_spec(id: &'static str, path: &'static str, min: f64, max: f64, default: f64) -> StaticKnobSpec {
    StaticKnobSpec { id, path, kind: KnobKind::Int, unit: "", min, max, default, coupled_with: &[] }
}

const fn color_spec(id: &'static str, path: &'static str) -> StaticKnobSpec {
    StaticKnobSpec { id, path, kind: KnobKind::Color, unit: "srgb", min: 0.0, max: 0.0, default: 0.0, coupled_with: &[] }
}

/// The 14 macro override shorthands shared by `homo_body` and `rig.homo`:
/// `[..8]` are body-proportion scales; `[8..]` are head/face shorthands also accepted by `homo_head`.
pub const HOMO_OVERRIDE_SPECS: &[StaticKnobSpec] = &[
    num_spec("homo.override.head_scale", "overrides.head_scale", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.trunk_scale", "overrides.trunk_scale", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.leg_scale", "overrides.leg_scale", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.arm_scale", "overrides.arm_scale", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.limb_slender", "overrides.limb_slender", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.torso_chest", "overrides.torso_chest", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.torso_waist", "overrides.torso_waist", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.torso_hips", "overrides.torso_hips", "ratio", 0.4, 2.0, 1.0, &[]),
    num_spec("homo.override.eye_scale", "overrides.eye_scale", "ratio", 0.5, 2.0, 1.0, &["overrides.eye.radius", "overrides.eye.spacing", "overrides.eye.opening", "overrides.eye.height"]),
    num_spec("homo.override.jaw_narrow", "overrides.jaw_narrow", "ratio", 0.5, 1.5, 1.0, &["overrides.jaw.breadth", "overrides.chin.breadth"]),
    num_spec("homo.override.nose_scale", "overrides.nose_scale", "ratio", 0.4, 1.8, 1.0, &["overrides.nose.projection", "overrides.nose.breadth"]),
    num_spec("homo.override.ear_scale", "overrides.ear_scale", "ratio", 0.4, 1.8, 1.0, &["overrides.ear.length", "overrides.ear.protrusion"]),
    num_spec("homo.override.brow_ridge", "overrides.brow_ridge", "ratio", 0.0, 2.0, 1.0, &["overrides.brow.ridge"]),
    num_spec("homo.override.iris_ratio", "overrides.iris_ratio", "ratio", 0.25, 0.65, DEFAULT_IRIS_RATIO_REALISTIC, &[]),
];

/// Split index in [`HOMO_OVERRIDE_SPECS`]: `[..8]` are body-only macros, `[8..]` are head macros.
pub const HOMO_BODY_MACRO_COUNT: usize = 8;

/// The 6 head/face macro shorthands accepted by `homo_head`, `homo_body`, and `rig.homo`.
pub fn homo_head_macro_specs() -> &'static [StaticKnobSpec] {
    &HOMO_OVERRIDE_SPECS[HOMO_BODY_MACRO_COUNT..]
}

/// The 4 colour knobs accepted on both `homo_body` and `homo_head`.
pub const HOMO_COLOR_SPECS: &[StaticKnobSpec] = &[
    color_spec("homo.color.skin", "colors.skin"),
    color_spec("homo.color.lip", "colors.lip"),
    color_spec("homo.color.iris", "colors.iris"),
    color_spec("homo.color.sclera", "colors.sclera"),
];

/// Top-level uniform multiplier `"scale"` on `body_plan` / `rig.body_plan` (stacks onto `scales.overall`).
pub const PLAN_OVERALL_SCALE_SPEC: StaticKnobSpec =
    num_spec("plan.scale", "scale", "ratio", MIN_PLAN_SCALE, MAX_PLAN_SCALE, 1.0, &["scales.overall"]);

/// The 9 proportion scale keys accepted under `"scales"` on `body_plan` and `rig.body_plan`.
pub const PLAN_SCALE_SPECS: &[StaticKnobSpec] = &[
    num_spec("plan.scale.overall", "scales.overall", "ratio", 0.05, 20.0, 1.0, &["scale"]),
    num_spec("plan.scale.width", "scales.width", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.height", "scales.height", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.length", "scales.length", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.head_scale", "scales.head_scale", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.snout_length", "scales.snout_length", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.ear_scale", "scales.ear_scale", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.tail_length", "scales.tail_length", "ratio", 0.05, 20.0, 1.0, &[]),
    num_spec("plan.scale.limb_slender", "scales.limb_slender", "ratio", 0.05, 20.0, 1.0, &[]),
];

/// Every tunable knob of `"op": "pilus"`. The 5 continuous hair parameters (`length`, `density`,
/// `volume`, `eumelanin`, `pheomelanin`) match [`crate::pilus::HairParams::validate`] exactly;
/// `radius`, `lod`, and `dye` complete the op's recipe knobs.
pub const PILUS_KNOB_SPECS: &[StaticKnobSpec] = &[
    num_spec("pilus.length", "length", "m", 0.002, 1.50, 0.18, &[]),
    num_spec("pilus.density", "density", "ratio", 0.2, 2.0, 1.0, &[]),
    num_spec("pilus.volume", "volume", "ratio", 0.3, 2.0, 1.0, &[]),
    num_spec("pilus.eumelanin", "eumelanin", "conc", 0.0, 8.0, 1.6, &[]),
    num_spec("pilus.pheomelanin", "pheomelanin", "conc", 0.0, 4.0, 0.25, &[]),
    num_spec("pilus.radius", "radius", "m", 0.03, 2.0, 0.088, &[]),
    int_spec("pilus.lod", "lod", 0.0, 3.0, 0.0),
    color_spec("pilus.dye", "dye"),
];

fn mk_num(id: String, path: String, unit: &'static str, min: f64, max: f64, default: f64, coupled_with: &'static [&'static str]) -> KnobSpec {
    KnobSpec { id, path, kind: KnobKind::Number, unit, min, max, default, coupled_with }
}

fn face_coupled_with(feature: &str, number: &str) -> &'static [&'static str] {
    match (feature, number) {
        ("eye", "radius") => &["overrides.eye.opening", "overrides.eye.height"],
        ("eye", "opening") => &["overrides.eye.radius", "overrides.eye.spacing", "overrides.eye.tilt"],
        ("eye", "height") => &["overrides.eye.radius"],
        ("eye", "spacing") => &["overrides.eye.opening", "overrides.eye.tilt"],
        ("eye", "tilt") => &["overrides.eye.spacing", "overrides.eye.opening"],
        _ => &[],
    }
}

/// Derives all 4 core corpus knobs (`stature`, `weight`, `build`, `age`) plus all 14 `traits.*`
/// knobs mechanically from `specula_corpus::ansur::{statures, mass_indices, traits, row}`.
///
/// When `stature_m` is `Some(s)`, `weight` and `build` carry the exact dynamic BMI bounds at `s`;
/// otherwise they use `Body::typical(sex).stature()`.
pub fn corpus_knobs(sex: Sex, stature_m: Option<f64>) -> Vec<KnobSpec> {
    let typical = Body::typical(sex);
    let [s_lo, s_hi] = ansur::statures(sex).map(|mm| mm / 1000.0);
    let active_s = stature_m.unwrap_or_else(|| typical.stature()).clamp(s_lo, s_hi);
    let [w_lo, w_hi] = ansur::mass_indices(sex).map(|bmi| bmi * active_s * active_s);
    let w_row = ansur::row(sex, "weight").expect("ANSUR weight row");
    let w_at_s = w_row.at_stature(active_s * 1000.0);
    let age_row = ansur::row(sex, "age").expect("ANSUR age row");
    let age_default = age_row.at(active_s * 1000.0, w_at_s);
    let age_t = age_row.t[ansur::trait_index("age").unwrap_or(0)];

    let mut out = Vec::with_capacity(4 + ansur::traits().len());
    out.push(mk_num("homo.stature".into(), "stature".into(), "m", s_lo, s_hi, typical.stature(), &["weight"]));
    out.push(mk_num("homo.weight".into(), "weight".into(), "kg", w_lo, w_hi, w_at_s.clamp(w_lo, w_hi), &["stature"]));
    out.push(mk_num("homo.build".into(), "build".into(), "sd", (w_lo - w_at_s) / w_row.see, (w_hi - w_at_s) / w_row.see, specula_corpus::DEFAULT_HUMAN_BUILD, &["stature", "weight"]));
    out.push(mk_num("homo.age".into(), "age".into(), "yr", AGES[0], AGES[1], age_default.clamp(AGES[0], AGES[1]), &["traits.age"]));
    for &(tname, _) in ansur::traits() {
        let (min, max, coupled): (f64, f64, &'static [&'static str]) = if tname == "age" {
            let (z0, z1) = ((AGES[0] - age_default) / age_t, (AGES[1] - age_default) / age_t);
            (z0.min(z1), z0.max(z1), &["age"])
        } else {
            (-TRAIT_LIMIT, TRAIT_LIMIT, &[])
        };
        out.push(mk_num(format!("homo.trait.{tname}"), format!("traits.{tname}"), "sd", min, max, 0.0, coupled));
    }
    out
}

/// Sex-agnostic corpus knobs whose `[min, max]` is the exact union across both ANSUR II sexes.
pub fn corpus_knobs_any_sex() -> Vec<KnobSpec> {
    let mut base = corpus_knobs(Sex::Female, None);
    let mut corners = Vec::with_capacity(4);
    for sex in Sex::BOTH {
        let [s_lo, s_hi] = ansur::statures(sex).map(|mm| mm / 1000.0);
        corners.push(corpus_knobs(sex, Some(s_lo)));
        corners.push(corpus_knobs(sex, Some(s_hi)));
    }
    for (i, spec) in base.iter_mut().enumerate() {
        for set in &corners {
            spec.min = spec.min.min(set[i].min);
            spec.max = spec.max.max(set[i].max);
        }
    }
    base
}

/// All 36 tunable facial dotted override knobs derived mechanically from [`Face::table`]
/// (every row with `least < most`, matching `caput::FaceOverrides::apply` 1-to-1).
pub fn face_knobs(sex: Sex) -> Vec<KnobSpec> {
    let body = Body::typical(sex);
    let man = Homo::new(&body, &SHAPING);
    let face = Face::of(&man).expect("typical body always yields a valid Face");
    face.table()
        .into_iter()
        .filter(|(_, _, _, _, _, least, most)| least < most)
        .map(|(feat, num, val, unit, _, lo, hi)| {
            mk_num(format!("homo.override.{feat}.{num}"), format!("overrides.{feat}.{num}"), unit.name(), lo, hi, val, face_coupled_with(feat, num))
        })
        .collect()
}

/// True iff `key` (without `"overrides."`, e.g. `"mouth.breadth"`) is one of the 36 tunable facial keys.
pub fn is_face_override_key(key: &str) -> bool {
    let Some((feature, number)) = key.split_once('.') else { return false };
    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &SHAPING);
    Face::of(&man)
        .expect("typical body always yields a valid Face")
        .table()
        .into_iter()
        .any(|(f, n, _, _, _, least, most)| least < most && f == feature && n == number)
}

fn plan_groups(data: &BodyPlanData) -> BTreeSet<&str> {
    let mut groups = BTreeSet::new();
    for b in &data.bones { groups.insert(b.scale_group.as_str()); }
    for s in &data.trunk { groups.insert(s.scale_group.as_str()); }
    for br in &data.branches { groups.insert(br.scale_group.as_str()); }
    for sp in &data.spheres { groups.insert(sp.scale_group.as_str()); }
    groups
}

fn scale_keys_for_group(scale_group: &str) -> &'static [&'static str] {
    match scale_group {
        "head" => &["overall", "width", "height", "length", "head_scale"],
        "snout" => &["overall", "width", "height", "length", "head_scale", "snout_length"],
        "ear" => &["overall", "width", "height", "length", "head_scale", "ear_scale"],
        "tail" => &["overall", "width", "height", "length", "tail_length"],
        "leg" => &["overall", "width", "height", "length", "limb_slender"],
        _ => &["overall", "width", "height", "length"],
    }
}

/// The `PLAN_SCALE_SPECS` entries that geometrically drive a `BodyPlanData` item in `scale_group`.
pub fn plan_scale_knobs_for_group(scale_group: &str) -> Vec<KnobSpec> {
    let active = scale_keys_for_group(scale_group);
    PLAN_SCALE_SPECS
        .iter()
        .filter(|s| s.path.strip_prefix("scales.").is_some_and(|k| active.contains(&k)))
        .map(|s| s.to_knob_spec())
        .collect()
}

/// Joins [`PLAN_SCALE_SPECS`] against the actual `scale_group`s present on `data`, setting each
/// knob's `default` from `data.scales` (or `1.0`).
pub fn plan_knobs_for_data(data: &BodyPlanData) -> Vec<KnobSpec> {
    let mut active_keys: BTreeSet<&str> = BTreeSet::from(["overall", "width", "height", "length"]);
    for g in plan_groups(data) {
        active_keys.extend(scale_keys_for_group(g));
    }
    let mut out = Vec::with_capacity(1 + active_keys.len());
    out.push(PLAN_OVERALL_SCALE_SPEC.to_knob_spec());
    for spec in PLAN_SCALE_SPECS {
        if let Some(key) = spec.path.strip_prefix("scales.") {
            if active_keys.contains(key) {
                let mut k = spec.to_knob_spec();
                k.default = data.scales.get(key).copied().unwrap_or(1.0);
                out.push(k);
            }
        }
    }
    out
}

/// Deterministic `BTreeMap` mapping every `scale_group` present on `data` to the [`KnobSpec`]s
/// that drive it (with defaults taken from `data.scales`).
pub fn plan_scale_group_map(data: &BodyPlanData) -> BTreeMap<String, Vec<KnobSpec>> {
    plan_groups(data)
        .into_iter()
        .map(|g| {
            let mut knobs = plan_scale_knobs_for_group(g);
            for k in &mut knobs {
                if let Some(key) = k.path.strip_prefix("scales.") {
                    k.default = data.scales.get(key).copied().unwrap_or(1.0);
                }
            }
            (g.to_owned(), knobs)
        })
        .collect()
}

/// Returns [`PILUS_KNOB_SPECS`] with defaults populated from [`HairParams::for_style`].
pub fn pilus_knobs_for_style(style: HairStyle) -> Vec<KnobSpec> {
    let p = HairParams::for_style(style);
    PILUS_KNOB_SPECS
        .iter()
        .map(|s| {
            let mut k = s.to_knob_spec();
            k.default = match s.path {
                "length" => p.length_m,
                "density" => p.density,
                "volume" => p.volume,
                "eumelanin" => p.eumelanin,
                "pheomelanin" => p.pheomelanin,
                "radius" => if style.is_creature() { 0.14 } else { 0.088 },
                _ => k.default,
            };
            k
        })
        .collect()
}

fn assemble_homo_knobs(op: &str, mut out: Vec<KnobSpec>, face_sex: Sex) -> Vec<KnobSpec> {
    match op {
        "homo_body" => {
            out.extend(HOMO_OVERRIDE_SPECS.iter().map(|s| s.to_knob_spec()));
            out.extend(face_knobs(face_sex));
            out.extend(HOMO_COLOR_SPECS.iter().map(|s| s.to_knob_spec()));
            out
        }
        "homo_head" => {
            out.extend(homo_head_macro_specs().iter().map(|s| s.to_knob_spec()));
            out.extend(face_knobs(face_sex));
            out.extend(HOMO_COLOR_SPECS.iter().map(|s| s.to_knob_spec()));
            out
        }
        "rig.homo" => {
            out.extend(HOMO_OVERRIDE_SPECS.iter().map(|s| s.to_knob_spec()));
            out.extend(face_knobs(face_sex));
            out
        }
        _ => Vec::new(),
    }
}

/// Returns every knob of `op` (`"homo_body"`, `"homo_head"`, `"rig.homo"`, `"body_plan"`,
/// `"pilus"`) in deterministic declaration order. Unknown ops return an empty list.
pub fn knobs_for(op: &str) -> Vec<KnobSpec> {
    match op {
        "homo_body" | "homo_head" | "rig.homo" => assemble_homo_knobs(op, corpus_knobs_any_sex(), Sex::Female),
        "body_plan" => std::iter::once(PLAN_OVERALL_SCALE_SPEC.to_knob_spec())
            .chain(PLAN_SCALE_SPECS.iter().map(|s| s.to_knob_spec()))
            .collect(),
        "pilus" => PILUS_KNOB_SPECS.iter().map(|s| s.to_knob_spec()).collect(),
        _ => Vec::new(),
    }
}

/// Sex- and stature-aware knob list for `"homo_body"`, `"homo_head"`, or `"rig.homo"`.
pub fn knobs_for_homo(op: &str, sex: Sex, stature_m: Option<f64>) -> Vec<KnobSpec> {
    match op {
        "homo_body" | "homo_head" | "rig.homo" => assemble_homo_knobs(op, corpus_knobs(sex, stature_m), sex),
        _ => Vec::new(),
    }
}

/// Deterministic `BTreeMap` of every knob for `op`, keyed by its recipe-relative `path`.
pub fn knobs_map(op: &str) -> BTreeMap<String, KnobSpec> {
    knobs_for(op).into_iter().map(|k| (k.path.clone(), k)).collect()
}

/// Looks up one knob on `op` by its recipe-relative dotted `path`.
pub fn find(op: &str, path: &str) -> Option<KnobSpec> {
    knobs_for(op).into_iter().find(|k| k.path == path)
}

/// Sex- and stature-aware lookup for one knob on `"homo_body"`, `"homo_head"`, or `"rig.homo"`.
pub fn find_homo(op: &str, sex: Sex, stature_m: Option<f64>, path: &str) -> Option<KnobSpec> {
    knobs_for_homo(op, sex, stature_m).into_iter().find(|k| k.path == path)
}

fn check_spec(spec: &KnobSpec, value: f64) -> Result<f64, KnobError> {
    if spec.kind == KnobKind::Color {
        return Err(kerr(&spec.path, KnobErrorCode::InvalidChoice, value, 0.0, 0.0, format!("'{}' is a colour knob, not a number", spec.path)));
    }
    if !value.is_finite() {
        return Err(kerr(&spec.path, KnobErrorCode::NotFinite, value, spec.min, spec.max, format!("\"{}\" is not finite", spec.path)));
    }
    if spec.kind == KnobKind::Int && dmath::trunc_f64(value) != value {
        return Err(kerr(&spec.path, KnobErrorCode::OutOfRange, value, spec.min, spec.max, format!("\"{}\" must be a whole number in {}..={} (got {value})", spec.path, spec.min, spec.max)));
    }
    if value < spec.min || value > spec.max {
        return Err(kerr(&spec.path, KnobErrorCode::OutOfRange, value, spec.min, spec.max, format!("\"{}\" is {value}, outside {}..={}", spec.path, spec.min, spec.max)));
    }
    Ok(value)
}

/// Validates numeric `value` for `(op, path)` against the single-source registry.
pub fn check(op: &str, path: &str, value: f64) -> Result<f64, KnobError> {
    if !matches!(op, "homo_body" | "homo_head" | "rig.homo" | "body_plan" | "pilus") {
        return Err(kerr(path, KnobErrorCode::UnknownOp, value, 0.0, 0.0, format!("unknown knob op '{op}'")));
    }
    let Some(spec) = find(op, path) else {
        return Err(kerr(path, KnobErrorCode::UnknownKnob, value, 0.0, 0.0, format!("unknown {op} knob '{path}'")));
    };
    check_spec(&spec, value)
}

/// Sex- and stature-aware validation for `"homo_body"`, `"homo_head"`, or `"rig.homo"`.
pub fn check_homo(op: &str, sex: Sex, stature_m: Option<f64>, path: &str, value: f64) -> Result<f64, KnobError> {
    if !matches!(op, "homo_body" | "homo_head" | "rig.homo") {
        return Err(kerr(path, KnobErrorCode::UnknownOp, value, 0.0, 0.0, format!("unknown homo op '{op}'")));
    }
    let Some(spec) = find_homo(op, sex, stature_m, path) else {
        return Err(kerr(path, KnobErrorCode::UnknownKnob, value, 0.0, 0.0, format!("unknown {op} knob '{path}'")));
    };
    check_spec(&spec, value)
}

/// Parses and validates optional `surface_tier` (`"auto" | "parts" | "atlas"`) and `atlas_size`
/// (`256 | 512 | 1024`) into a [`SurfaceSpec`].
pub fn surface_spec_from(tier: Option<&str>, size: Option<i64>) -> Result<SurfaceSpec, KnobError> {
    let tier = match tier {
        None => SurfaceTier::Auto,
        Some(s) => SurfaceTier::parse(s).ok_or_else(|| {
            kerr("surface_tier", KnobErrorCode::InvalidChoice, 0.0, 0.0, 0.0, format!("unknown surface_tier '{s}' (expected auto, parts, or atlas)"))
        })?,
    };
    let atlas_size = match size {
        None => None,
        Some(n) => match u32::try_from(n).ok().filter(|sz| ATLAS_SIZES.contains(sz)) {
            Some(sz) => Some(sz),
            None => {
                return Err(kerr(
                    "atlas_size",
                    KnobErrorCode::OutOfRange,
                    n as f64,
                    f64::from(ATLAS_SIZES[0]),
                    f64::from(ATLAS_SIZES[ATLAS_SIZES.len() - 1]),
                    format!("atlas_size {n} must be one of 256, 512, 1024"),
                ));
            }
        },
    };
    Ok(SurfaceSpec { tier, atlas_size })
}

#[cfg(test)]
mod default_build_tests {
    use super::*;

    #[test]
    fn corpus_knobs_homo_build_uses_default_human_build() {
        for sex in Sex::BOTH {
            let k = find_homo("homo_body", sex, None, "build").expect("homo.build knob");
            assert!(
                (k.default - specula_corpus::DEFAULT_HUMAN_BUILD).abs() < 1e-9,
                "homo.build default {} must equal DEFAULT_HUMAN_BUILD {}",
                k.default,
                specula_corpus::DEFAULT_HUMAN_BUILD
            );
        }
    }
}
