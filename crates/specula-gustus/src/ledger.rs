//! Pure deterministic Look Ledger core (docs/design/LIVING_CHARACTERS_FOUNDATIONS.md §1.1):
//! orthogonal character/creature [`LookSlots`], recipe JSON extraction & synchronized application
//! ([`extract_slots`] / [`apply_slots`]), and mathematical slot mixing ([`mix_looks`]).
//!
//! `SIMULATION`-clean: `#![forbid(unsafe_code)]`, `BTreeMap`/`BTreeSet` + `specula_core::dmath`
//! only — no wall clock, no filesystem, no `HashMap`.

use crate::colour::{self, Rgb};
use crate::space::Value;
use crate::{r4, Result, TasteError};
use specula_core::{dmath, Json};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum historical look entries that may participate in a single [`mix_looks`] operation.
pub const MAX_MIX_SOURCES: usize = 8;

/// Strict upper ceiling on blended corpus trait L2 norm (`< 2.5`, guaranteeing
/// `specula_corpus::Body::with_traits` never rejects a blended body).
pub const TRAIT_L2_CAP: f64 = 2.499;

/// Individual corpus trait standard-deviation bound (`specula_corpus::body::TRAIT_LIMIT`).
pub const TRAIT_ABS_LIMIT: f64 = 3.0;

/// ANSUR II stature bounds in metres `(female, male)` from `specula-corpus`.
const STATURE_FEMALE: [f64; 2] = [1.409, 1.829];
const STATURE_MALE: [f64; 2] = [1.491, 1.993];

/// ANSUR II BMI bounds (`kg / m^2`) `(female, male)` from `specula-corpus`.
const BMI_FEMALE: [f64; 2] = [16.3662, 40.779];
const BMI_MALE: [f64; 2] = [15.3516, 43.4508];

/// ANSUR II adult age range in years.
const AGE_RANGE: [f64; 2] = [17.0, 58.0];

/// Small inward epsilon so 4-decimal JSON rounding stays strictly inside corpus bounds.
const BOUND_INSET: f64 = 1e-3;

/// Body-proportion macro overrides shared by `homo_body` and `rig.homo`.
pub const BODY_MACRO_OVERRIDES: &[(&str, f64, f64)] = &[
    ("head_scale", 0.4, 2.0),
    ("trunk_scale", 0.4, 2.0),
    ("leg_scale", 0.4, 2.0),
    ("arm_scale", 0.4, 2.0),
    ("limb_slender", 0.4, 2.0),
    ("torso_chest", 0.4, 2.0),
    ("torso_waist", 0.4, 2.0),
    ("torso_hips", 0.4, 2.0),
];

/// Head/face macro shorthand overrides accepted by `homo_body`, `homo_head`, and `rig.homo`.
pub const HEAD_MACRO_OVERRIDES: &[(&str, f64, f64)] = &[
    ("eye_scale", 0.5, 2.0),
    ("jaw_narrow", 0.5, 1.5),
    ("nose_scale", 0.4, 1.8),
    ("ear_scale", 0.4, 1.8),
    ("brow_ridge", 0.0, 2.0),
    ("iris_ratio", 0.25, 0.65),
];

/// All 36 granular `facies::Face::table()` facial overrides with exact `[min, max]` bounds.
pub const FACE_GRANULAR_OVERRIDES: &[(&str, f64, f64)] = &[
    ("face.scale", 0.5, 2.0),
    ("face.join", 0.001, 0.020),
    ("eye.spacing", 0.040, 0.110),
    ("eye.drop", -0.020, 0.060),
    ("eye.radius", 0.008, 0.030),
    ("eye.set", -0.005, 0.030),
    ("eye.opening", 0.015, 0.060),
    ("eye.height", 0.002, 0.040),
    ("eye.tilt", -15.0, 25.0),
    ("nose.length", 0.020, 0.080),
    ("nose.projection", 0.0, 0.040),
    ("nose.breadth", 0.010, 0.060),
    ("nose.root", 0.008, 0.030),
    ("mouth.breadth", 0.020, 0.080),
    ("mouth.upper", 0.008, 0.035),
    ("mouth.lower", 0.008, 0.035),
    ("mouth.red_upper", 0.0, 0.020),
    ("mouth.red_lower", 0.0, 0.020),
    ("mouth.upper_protrusion", -0.010, 0.015),
    ("mouth.lower_protrusion", -0.010, 0.015),
    ("mouth.sulcus_depth", 0.0, 0.015),
    ("mouth.cleft_depth", 0.0, 0.006),
    ("ear.length", 0.030, 0.090),
    ("ear.breadth", 0.015, 0.050),
    ("ear.protrusion", 0.005, 0.040),
    ("ear.tilt", -10.0, 35.0),
    ("ear.thickness", 0.002, 0.015),
    ("jaw.breadth", 0.080, 0.160),
    ("brow.ridge", 0.0, 0.025),
    ("brow.drop", -0.005, 0.005),
    ("brow.length", 0.020, 0.070),
    ("brow.orbit_height", 0.026, 0.040),
    ("brow.rim_back", 0.018, 0.044),
    ("cheek.prominence", 0.0, 0.020),
    ("cheek.drop", 0.010, 0.050),
    ("chin.breadth", 0.010, 0.060),
];

/// Loussouarn (2007) ordinal curl classes `I`..`VIII`.
pub const CURL_CLASSES: [&str; 8] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"];

/// Canonical names of the seven orthogonal look slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotName {
    Body,
    Head,
    Hair,
    Expression,
    Palette,
    Garments,
    Props,
}

impl SlotName {
    pub const ALL: [SlotName; 7] = [
        SlotName::Body,
        SlotName::Head,
        SlotName::Hair,
        SlotName::Expression,
        SlotName::Palette,
        SlotName::Garments,
        SlotName::Props,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            SlotName::Body => "body",
            SlotName::Head => "head",
            SlotName::Hair => "hair",
            SlotName::Expression => "expression",
            SlotName::Palette => "palette",
            SlotName::Garments => "garments",
            SlotName::Props => "props",
        }
    }

    pub fn parse(s: &str) -> Option<SlotName> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Which body generator a recipe's primary anatomy part uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum BodyKind {
    #[default]
    Unknown,
    HomoBody,
    HomoHead,
    Figure,
    BodyPlan,
}

impl BodyKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            BodyKind::Unknown => "unknown",
            BodyKind::HomoBody => "homo_body",
            BodyKind::HomoHead => "homo_head",
            BodyKind::Figure => "figure",
            BodyKind::BodyPlan => "body_plan",
        }
    }

    pub fn parse(s: &str) -> BodyKind {
        match s {
            "homo_body" => BodyKind::HomoBody,
            "homo_head" => BodyKind::HomoHead,
            "figure" | "homo" => BodyKind::Figure,
            "body_plan" => BodyKind::BodyPlan,
            _ => BodyKind::Unknown,
        }
    }
}

/// Slot 1 (`body`): human corpus parameters & body macro overrides, or creature `body_plan` scales.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BodySlot {
    pub kind: BodyKind,
    pub part_name: Option<String>,
    pub sex: Option<String>,
    pub style: Option<String>,
    pub stature: Option<f64>,
    pub weight: Option<f64>,
    /// Numeric build offset in standard deviations (mutually exclusive with `build_preset`).
    pub build_sd: Option<f64>,
    /// Named build preset (`"default"`, `"lean"`, `"soldier"`).
    pub build_preset: Option<String>,
    pub age: Option<f64>,
    pub traits: BTreeMap<String, f64>,
    /// Body proportion overrides (`head_scale`, `trunk_scale`, `leg_scale`, `arm_scale`,
    /// `limb_slender`, `torso_chest`, `torso_waist`, `torso_hips`).
    pub overrides: BTreeMap<String, f64>,
    /// Creature `body_plan` external file reference if present.
    pub plan_file: Option<String>,
    /// Creature `body_plan` top-level uniform `scale`.
    pub plan_scale: Option<f64>,
    /// Creature `body_plan` `scales.*` proportion multipliers.
    pub plan_scales: BTreeMap<String, f64>,
}

/// Slot 2 (`head`): face style, 6 macro face shorthands, and all 36 granular `facies` overrides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadSlot {
    pub style: Option<String>,
    /// Macro face shorthands (`eye_scale`, `jaw_narrow`, `nose_scale`, `ear_scale`, `brow_ridge`, `iris_ratio`).
    pub overrides: BTreeMap<String, f64>,
    /// All 36 granular `facies::Face::table()` dotted overrides (`"eye.opening"`, `"mouth.breadth"`, ...).
    pub face_overrides: BTreeMap<String, f64>,
}

/// Slot 3 (`hair`): `pilus` hair/fur parameters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HairSlot {
    pub part_name: Option<String>,
    pub host: Option<String>,
    pub style: Option<String>,
    pub length: Option<f64>,
    pub curl: Option<String>,
    pub part: Option<String>,
    pub whorl: Option<String>,
    pub density: Option<f64>,
    pub volume: Option<f64>,
    pub eumelanin: Option<f64>,
    pub pheomelanin: Option<f64>,
    pub dye: Option<String>,
    pub morph: Option<String>,
    pub seed: Option<u64>,
    pub radius: Option<f64>,
    pub cards: Option<bool>,
    pub chains: Option<bool>,
}

/// Slot 4 (`expression`): `FacialParams` configuration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExpressionSlot {
    pub preset: Option<String>,
    pub intensity: Option<f64>,
    pub veracity: Option<String>,
    pub concealed_emotion: Option<String>,
    pub tell_intensity: Option<f64>,
    pub temperament: Option<String>,
    pub expressiveness: Option<f64>,
    pub asymmetry: Option<f64>,
    pub gaze: Option<[f64; 2]>,
    pub au_overrides: BTreeMap<String, f64>,
    pub blend: BTreeMap<String, f64>,
    pub micro_life: Option<bool>,
}

/// Slot 5 (`palette`): character/creature colour palette & material hints.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaletteSlot {
    pub skin: Option<String>,
    pub lip: Option<String>,
    pub iris: Option<String>,
    pub sclera: Option<String>,
    /// Coat / role / extra palette colours (from `body_plan.palette` or extra `colors.*`).
    pub colors: BTreeMap<String, String>,
    pub roughness: Option<f64>,
    pub specular: Option<f64>,
    pub metallic: Option<f64>,
    pub hints: BTreeMap<String, f64>,
}

/// All seven orthogonal look slots extracted from a character or creature recipe.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LookSlots {
    pub dna_id: Option<String>,
    pub body: BodySlot,
    pub head: HeadSlot,
    pub hair: HairSlot,
    pub expression: ExpressionSlot,
    pub palette: PaletteSlot,
    /// Forward-compatible Pillar 5 `"op": "garment"` recipe parts/params.
    pub garments: Vec<Json>,
    /// Forward-compatible attached prop recipe parts/params.
    pub props: Vec<Json>,
}

impl LookSlots {
    pub fn to_json(&self) -> Json {
        let mut root = Vec::new();
        if let Some(d) = &self.dna_id {
            root.push(("dna_id", Json::from(d.as_str())));
        }
        root.push(("body", self.body.to_json()));
        root.push(("head", self.head.to_json()));
        root.push(("hair", self.hair.to_json()));
        root.push(("expression", self.expression.to_json()));
        root.push(("palette", self.palette.to_json()));
        if !self.garments.is_empty() {
            root.push(("garments", Json::Arr(self.garments.clone())));
        }
        if !self.props.is_empty() {
            root.push(("props", Json::Arr(self.props.clone())));
        }
        Json::obj(root)
    }

    pub fn from_json(j: &Json) -> Result<LookSlots> {
        if j.as_object().is_none() {
            return Err(TasteError::new("bad_slots", "look slots must be a JSON object"));
        }
        let dna_id = j.get("dna_id").and_then(Json::as_str).map(str::to_owned);
        let body = j.get("body").map(BodySlot::from_json).transpose()?.unwrap_or_default();
        let head = j.get("head").map(HeadSlot::from_json).transpose()?.unwrap_or_default();
        let hair = j.get("hair").map(HairSlot::from_json).transpose()?.unwrap_or_default();
        let expression = j.get("expression").map(ExpressionSlot::from_json).transpose()?.unwrap_or_default();
        let palette = j.get("palette").map(PaletteSlot::from_json).transpose()?.unwrap_or_default();
        let garments = j.get("garments").and_then(Json::as_array).map(|a| a.to_vec()).unwrap_or_default();
        let props = j.get("props").and_then(Json::as_array).map(|a| a.to_vec()).unwrap_or_default();
        Ok(LookSlots { dna_id, body, head, hair, expression, palette, garments, props })
    }
}

impl BodySlot {
    pub fn to_json(&self) -> Json {
        let mut f = Vec::new();
        if self.kind != BodyKind::Unknown {
            f.push(("kind", Json::from(self.kind.as_str())));
        }
        if let Some(p) = &self.part_name {
            f.push(("part_name", Json::from(p.as_str())));
        }
        if let Some(s) = &self.sex {
            f.push(("sex", Json::from(s.as_str())));
        }
        if let Some(s) = &self.style {
            f.push(("style", Json::from(s.as_str())));
        }
        if let Some(v) = self.stature {
            f.push(("stature", r4(v)));
        }
        if let Some(v) = self.weight {
            f.push(("weight", r4(v)));
        }
        if let Some(v) = self.build_sd {
            f.push(("build", r4(v)));
        } else if let Some(p) = &self.build_preset {
            f.push(("build", Json::from(p.as_str())));
        }
        if let Some(v) = self.age {
            f.push(("age", r4(v)));
        }
        if !self.traits.is_empty() {
            f.push(("traits", Json::obj(self.traits.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        if !self.overrides.is_empty() {
            f.push(("overrides", Json::obj(self.overrides.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        if let Some(pf) = &self.plan_file {
            f.push(("plan_file", Json::from(pf.as_str())));
        }
        if let Some(sc) = self.plan_scale {
            f.push(("scale", r4(sc)));
        }
        if !self.plan_scales.is_empty() {
            f.push(("scales", Json::obj(self.plan_scales.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Result<BodySlot> {
        let mut s = BodySlot::default();
        if let Some(k) = j.get("kind").and_then(Json::as_str) {
            s.kind = BodyKind::parse(k);
        }
        s.part_name = j.get("part_name").and_then(Json::as_str).map(str::to_owned);
        s.sex = j.get("sex").and_then(Json::as_str).map(str::to_owned);
        s.style = j.get("style").and_then(Json::as_str).map(str::to_owned);
        s.stature = finite_f64(j.get("stature"));
        s.weight = finite_f64(j.get("weight"));
        if let Some(b) = j.get("build") {
            if let Some(n) = finite_f64(Some(b)) {
                s.build_sd = Some(n);
            } else if let Some(p) = b.as_str() {
                s.build_preset = Some(p.to_owned());
            }
        }
        s.age = finite_f64(j.get("age"));
        s.traits = read_num_map(j.get("traits"));
        s.overrides = read_num_map(j.get("overrides"));
        s.plan_file = j.get("plan_file").and_then(Json::as_str).map(str::to_owned);
        s.plan_scale = finite_f64(j.get("scale"));
        s.plan_scales = read_num_map(j.get("scales"));
        Ok(s)
    }
}

impl HeadSlot {
    pub fn to_json(&self) -> Json {
        let mut f = Vec::new();
        if let Some(s) = &self.style {
            f.push(("style", Json::from(s.as_str())));
        }
        if !self.overrides.is_empty() {
            f.push(("overrides", Json::obj(self.overrides.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        if !self.face_overrides.is_empty() {
            f.push(("face_overrides", Json::obj(self.face_overrides.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Result<HeadSlot> {
        Ok(HeadSlot {
            style: j.get("style").and_then(Json::as_str).map(str::to_owned),
            overrides: read_num_map(j.get("overrides")),
            face_overrides: read_num_map(j.get("face_overrides")),
        })
    }
}

impl HairSlot {
    pub fn is_empty(&self) -> bool {
        self.style.is_none()
            && self.length.is_none()
            && self.curl.is_none()
            && self.part.is_none()
            && self.whorl.is_none()
            && self.density.is_none()
            && self.volume.is_none()
            && self.eumelanin.is_none()
            && self.pheomelanin.is_none()
            && self.dye.is_none()
            && self.morph.is_none()
            && self.seed.is_none()
            && self.radius.is_none()
    }

    pub fn to_json(&self) -> Json {
        let mut f = Vec::new();
        if let Some(p) = &self.part_name {
            f.push(("part_name", Json::from(p.as_str())));
        }
        if let Some(h) = &self.host {
            f.push(("host", Json::from(h.as_str())));
        }
        if let Some(v) = &self.style {
            f.push(("style", Json::from(v.as_str())));
        }
        if let Some(v) = self.length {
            f.push(("length", r4(v)));
        }
        if let Some(v) = &self.curl {
            f.push(("curl", Json::from(v.as_str())));
        }
        if let Some(v) = &self.part {
            f.push(("part", Json::from(v.as_str())));
        }
        if let Some(v) = &self.whorl {
            f.push(("whorl", Json::from(v.as_str())));
        }
        if let Some(v) = self.density {
            f.push(("density", r4(v)));
        }
        if let Some(v) = self.volume {
            f.push(("volume", r4(v)));
        }
        if let Some(v) = self.eumelanin {
            f.push(("eumelanin", r4(v)));
        }
        if let Some(v) = self.pheomelanin {
            f.push(("pheomelanin", r4(v)));
        }
        if let Some(v) = &self.dye {
            f.push(("dye", Json::from(v.as_str())));
        }
        if let Some(v) = &self.morph {
            f.push(("morph", Json::from(v.as_str())));
        }
        if let Some(v) = self.seed {
            f.push(("seed", Json::from(v)));
        }
        if let Some(v) = self.radius {
            f.push(("radius", r4(v)));
        }
        if let Some(v) = self.cards {
            f.push(("cards", Json::Bool(v)));
        }
        if let Some(v) = self.chains {
            f.push(("chains", Json::Bool(v)));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Result<HairSlot> {
        Ok(HairSlot {
            part_name: j.get("part_name").and_then(Json::as_str).map(str::to_owned),
            host: j.get("host").and_then(Json::as_str).map(str::to_owned),
            style: j.get("style").and_then(Json::as_str).map(str::to_owned),
            length: finite_f64(j.get("length")),
            curl: j.get("curl").and_then(Json::as_str).map(str::to_owned),
            part: j.get("part").and_then(Json::as_str).map(str::to_owned),
            whorl: j.get("whorl").and_then(Json::as_str).map(str::to_owned),
            density: finite_f64(j.get("density")),
            volume: finite_f64(j.get("volume")),
            eumelanin: finite_f64(j.get("eumelanin")),
            pheomelanin: finite_f64(j.get("pheomelanin")),
            dye: j.get("dye").and_then(Json::as_str).map(str::to_owned),
            morph: j.get("morph").and_then(Json::as_str).map(str::to_owned),
            seed: j.get("seed").and_then(Json::as_u64),
            radius: finite_f64(j.get("radius")),
            cards: j.get("cards").and_then(Json::as_bool),
            chains: j.get("chains").and_then(Json::as_bool),
        })
    }
}

impl ExpressionSlot {
    pub fn is_empty(&self) -> bool {
        self.preset.is_none()
            && self.intensity.is_none()
            && self.veracity.is_none()
            && self.concealed_emotion.is_none()
            && self.tell_intensity.is_none()
            && self.temperament.is_none()
            && self.expressiveness.is_none()
            && self.asymmetry.is_none()
            && self.gaze.is_none()
            && self.au_overrides.is_empty()
            && self.blend.is_empty()
            && self.micro_life.is_none()
    }

    pub fn to_json(&self) -> Json {
        let mut f = Vec::new();
        if let Some(v) = &self.preset {
            f.push(("preset", Json::from(v.as_str())));
        }
        if let Some(v) = self.intensity {
            f.push(("intensity", r4(v)));
        }
        if let Some(v) = &self.veracity {
            f.push(("veracity", Json::from(v.as_str())));
        }
        if let Some(v) = &self.concealed_emotion {
            f.push(("concealed_emotion", Json::from(v.as_str())));
        }
        if let Some(v) = self.tell_intensity {
            f.push(("tell_intensity", r4(v)));
        }
        if let Some(v) = &self.temperament {
            f.push(("temperament", Json::from(v.as_str())));
        }
        if let Some(v) = self.expressiveness {
            f.push(("expressiveness", r4(v)));
        }
        if let Some(v) = self.asymmetry {
            f.push(("asymmetry", r4(v)));
        }
        if let Some(g) = self.gaze {
            f.push(("gaze", Json::arr([r4(g[0]), r4(g[1])])));
        }
        if !self.au_overrides.is_empty() {
            f.push(("au_overrides", Json::obj(self.au_overrides.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        if !self.blend.is_empty() {
            f.push(("blend", Json::obj(self.blend.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        if let Some(m) = self.micro_life {
            f.push(("micro_life", Json::Bool(m)));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Result<ExpressionSlot> {
        let gaze = j.get("gaze").and_then(Json::as_array).and_then(|a| {
            if a.len() == 2 {
                Some([finite_f64(a.first())?, finite_f64(a.get(1))?])
            } else {
                None
            }
        });
        Ok(ExpressionSlot {
            preset: j.get("preset").and_then(Json::as_str).map(str::to_owned),
            intensity: finite_f64(j.get("intensity")),
            veracity: j.get("veracity").and_then(Json::as_str).map(str::to_owned),
            concealed_emotion: j.get("concealed_emotion").and_then(Json::as_str).map(str::to_owned),
            tell_intensity: finite_f64(j.get("tell_intensity")),
            temperament: j.get("temperament").and_then(Json::as_str).map(str::to_owned),
            expressiveness: finite_f64(j.get("expressiveness")),
            asymmetry: finite_f64(j.get("asymmetry")),
            gaze,
            au_overrides: read_num_map(j.get("au_overrides")),
            blend: read_num_map(j.get("blend")),
            micro_life: j.get("micro_life").and_then(Json::as_bool),
        })
    }
}

impl PaletteSlot {
    pub fn to_json(&self) -> Json {
        let mut f = Vec::new();
        if let Some(v) = &self.skin {
            f.push(("skin", Json::from(v.as_str())));
        }
        if let Some(v) = &self.lip {
            f.push(("lip", Json::from(v.as_str())));
        }
        if let Some(v) = &self.iris {
            f.push(("iris", Json::from(v.as_str())));
        }
        if let Some(v) = &self.sclera {
            f.push(("sclera", Json::from(v.as_str())));
        }
        if !self.colors.is_empty() {
            f.push(("colors", Json::obj(self.colors.iter().map(|(k, v)| (k.clone(), Json::from(v.as_str()))))));
        }
        if let Some(v) = self.roughness {
            f.push(("roughness", r4(v)));
        }
        if let Some(v) = self.specular {
            f.push(("specular", r4(v)));
        }
        if let Some(v) = self.metallic {
            f.push(("metallic", r4(v)));
        }
        if !self.hints.is_empty() {
            f.push(("hints", Json::obj(self.hints.iter().map(|(k, v)| (k.clone(), r4(*v))))));
        }
        Json::obj(f)
    }

    pub fn from_json(j: &Json) -> Result<PaletteSlot> {
        let mut colors = BTreeMap::new();
        if let Some(pairs) = j.get("colors").and_then(Json::as_object) {
            for (k, v) in pairs {
                if let Some(s) = v.as_str() {
                    colors.insert(k.clone(), s.to_owned());
                }
            }
        }
        Ok(PaletteSlot {
            skin: j.get("skin").and_then(Json::as_str).map(str::to_owned),
            lip: j.get("lip").and_then(Json::as_str).map(str::to_owned),
            iris: j.get("iris").and_then(Json::as_str).map(str::to_owned),
            sclera: j.get("sclera").and_then(Json::as_str).map(str::to_owned),
            colors,
            roughness: finite_f64(j.get("roughness")),
            specular: finite_f64(j.get("specular")),
            metallic: finite_f64(j.get("metallic")),
            hints: read_num_map(j.get("hints")),
        })
    }
}

fn finite_f64(v: Option<&Json>) -> Option<f64> {
    v.and_then(Json::as_f64).filter(|x| x.is_finite())
}

fn read_num_map(v: Option<&Json>) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    if let Some(pairs) = v.and_then(Json::as_object) {
        for (k, val) in pairs {
            if let Some(n) = finite_f64(Some(val)) {
                out.insert(k.clone(), n);
            }
        }
    }
    out
}

fn is_body_macro_key(k: &str) -> bool {
    BODY_MACRO_OVERRIDES.iter().any(|(name, _, _)| *name == k)
}

fn is_head_macro_key(k: &str) -> bool {
    HEAD_MACRO_OVERRIDES.iter().any(|(name, _, _)| *name == k)
}

fn is_face_granular_key(k: &str) -> bool {
    FACE_GRANULAR_OVERRIDES.iter().any(|(name, _, _)| *name == k)
}

fn override_bounds(table: &[(&str, f64, f64)], key: &str) -> Option<(f64, f64)> {
    table.iter().find(|(k, _, _)| *k == key).map(|(_, lo, hi)| (*lo, *hi))
}

fn stature_bounds(sex: Option<&str>) -> [f64; 2] {
    match sex {
        Some("female") => STATURE_FEMALE,
        Some("male") => STATURE_MALE,
        _ => [STATURE_FEMALE[0], STATURE_MALE[1]],
    }
}

/// Legal ANSUR II weight band (kg) for `(sex, stature_m)`.
pub fn weight_band_for(sex: Option<&str>, stature_m: f64) -> [f64; 2] {
    let bmi = match sex {
        Some("female") => BMI_FEMALE,
        Some("male") => BMI_MALE,
        _ => [BMI_MALE[0].max(BMI_FEMALE[0]), BMI_FEMALE[1].min(BMI_MALE[1])],
    };
    let [s_lo, s_hi] = stature_bounds(sex);
    let s = if stature_m.is_finite() { stature_m.clamp(s_lo, s_hi) } else { 0.5 * (s_lo + s_hi) };
    let s2 = s * s;
    let lo = bmi[0] * s2 + BOUND_INSET;
    let hi = (bmi[1] * s2 - BOUND_INSET).max(lo);
    [lo, hi]
}

/// Blends sRGB colours in Oklab `(L, a, b)` space with normalized weights and maps cleanly back
/// into sRGB gamut (preserving perceptual lightness and hue).
pub fn blend_oklab_srgb(samples: &[(Rgb, f64)]) -> Rgb {
    let mut max_w = 0.0_f64;
    for &(rgb, w) in samples {
        if w.is_finite() && w > max_w && rgb.iter().all(|c| c.is_finite()) {
            max_w = w;
        }
    }
    if max_w <= 0.0 || samples.is_empty() {
        return [0.5, 0.5, 0.5];
    }
    let mut total = 0.0_f64;
    for &(rgb, w) in samples {
        if w.is_finite() && w > 0.0 && rgb.iter().all(|c| c.is_finite()) {
            total += w / max_w;
        }
    }
    if !total.is_finite() || total <= 1e-12 {
        return [0.5, 0.5, 0.5];
    }
    let mut lab = [0.0; 3];
    for &(rgb, w) in samples {
        if !w.is_finite() || w <= 0.0 || !rgb.iter().all(|c| c.is_finite()) {
            continue;
        }
        let wn = (w / max_w) / total;
        let c = colour::srgb_to_oklab(rgb);
        lab[0] += wn * c[0];
        lab[1] += wn * c[1];
        lab[2] += wn * c[2];
    }
    let lch = colour::oklab_to_oklch(lab);
    colour::oklch_to_srgb(lch)
}

/// Parses any character or creature recipe JSON into orthogonal [`LookSlots`].
pub fn extract_slots(recipe: &Json) -> Result<LookSlots> {
    if recipe.as_object().is_none() {
        return Err(TasteError::new("bad_recipe", "recipe must be a JSON object"));
    }
    let mut slots = LookSlots {
        dna_id: recipe.get("dna").and_then(Json::as_str).map(str::to_owned),
        ..LookSlots::default()
    };

    if let Some(expr) = recipe.get("expression").or_else(|| recipe.get("facial")) {
        slots.expression = ExpressionSlot::from_json(expr)?;
    }

    if let Some(mh) = recipe.get("material_hints").and_then(Json::as_object) {
        for (k, v) in mh {
            if let Some(n) = finite_f64(Some(v)) {
                match k.as_str() {
                    "roughness" => slots.palette.roughness = Some(n),
                    "specular" => slots.palette.specular = Some(n),
                    "metallic" => slots.palette.metallic = Some(n),
                    _ => {
                        slots.palette.hints.insert(k.clone(), n);
                    }
                }
            }
        }
    }

    let mut found_body = false;
    let mut found_hair = false;

    if let Some(parts) = recipe.get("parts").and_then(Json::as_array) {
        for part in parts {
            let part_name = part.get("name").and_then(Json::as_str).map(str::to_owned);
            let op = part.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str).unwrap_or("");
            match op {
                "homo_body" | "homo_head" | "figure" | "homo" if !found_body => {
                    found_body = true;
                    let shape = part.get("shape").expect("shape matched");
                    slots.body.kind = BodyKind::parse(op);
                    slots.body.part_name = part_name;
                    extract_homo_shape(shape, &mut slots);
                }
                "body_plan" if !found_body => {
                    found_body = true;
                    let shape = part.get("shape").expect("shape matched");
                    slots.body.kind = BodyKind::BodyPlan;
                    slots.body.part_name = part_name;
                    extract_body_plan_shape(shape, &mut slots);
                }
                "pilus" if !found_hair => {
                    found_hair = true;
                    let shape = part.get("shape").expect("shape matched");
                    slots.hair.part_name = part_name;
                    extract_pilus_shape(shape, &mut slots.hair);
                }
                "garment" => {
                    slots.garments.push(part.clone());
                }
                _ => {
                    if !op.is_empty() {
                        slots.props.push(part.clone());
                    }
                }
            }
        }
    }

    // Backfill body/head from rig.homo or rig.body_plan if parts omitted them.
    if let Some(rig) = recipe.get("rig") {
        if let Some(rh) = rig.get("homo") {
            if slots.body.sex.is_none() {
                slots.body.sex = rh.get("sex").and_then(Json::as_str).map(str::to_owned);
            }
            if slots.body.stature.is_none() {
                slots.body.stature = finite_f64(rh.get("stature"));
            }
            if slots.body.weight.is_none() {
                slots.body.weight = finite_f64(rh.get("weight"));
            }
            if slots.body.weight.is_none() && slots.body.build_sd.is_none() && slots.body.build_preset.is_none() {
                if let Some(b) = rh.get("build") {
                    if let Some(n) = finite_f64(Some(b)) {
                        slots.body.build_sd = Some(n);
                    } else if let Some(s) = b.as_str() {
                        slots.body.build_preset = Some(s.to_owned());
                    }
                }
            }
            if slots.body.age.is_none() {
                slots.body.age = finite_f64(rh.get("age"));
            }
            if slots.body.style.is_none() {
                slots.body.style = rh.get("style").and_then(Json::as_str).map(str::to_owned);
            }
            if slots.head.style.is_none() {
                slots.head.style = slots.body.style.clone();
            }
            if slots.body.traits.is_empty() {
                slots.body.traits = read_num_map(rh.get("traits"));
            }
            if slots.body.overrides.is_empty()
                && slots.head.overrides.is_empty()
                && slots.head.face_overrides.is_empty()
            {
                extract_homo_overrides(rh.get("overrides"), &mut slots);
            }
        }
        if let Some(rb) = rig.get("body_plan") {
            if slots.body.plan_file.is_none() {
                slots.body.plan_file = rb.get("file").and_then(Json::as_str).map(str::to_owned);
            }
            if slots.body.plan_scale.is_none() {
                slots.body.plan_scale = finite_f64(rb.get("scale"));
            }
            if slots.body.plan_scales.is_empty() {
                slots.body.plan_scales = read_num_map(rb.get("scales"));
            }
        }
    }

    Ok(slots)
}

fn extract_homo_overrides(ov_json: Option<&Json>, slots: &mut LookSlots) {
    if let Some(ov) = ov_json.and_then(Json::as_object) {
        for (k, v) in ov {
            let Some(n) = finite_f64(Some(v)) else { continue };
            if is_body_macro_key(k) {
                slots.body.overrides.insert(k.clone(), n);
            } else if is_head_macro_key(k) {
                slots.head.overrides.insert(k.clone(), n);
            } else if is_face_granular_key(k) || k.contains('.') {
                slots.head.face_overrides.insert(k.clone(), n);
            } else {
                slots.body.overrides.insert(k.clone(), n);
            }
        }
    }
}

fn extract_homo_shape(shape: &Json, slots: &mut LookSlots) {
    slots.body.sex = shape.get("sex").and_then(Json::as_str).map(str::to_owned);
    slots.body.style = shape.get("style").and_then(Json::as_str).map(str::to_owned);
    slots.head.style = slots.body.style.clone();
    slots.body.stature = finite_f64(shape.get("stature"));
    slots.body.weight = finite_f64(shape.get("weight"));
    if let Some(b) = shape.get("build") {
        if let Some(n) = finite_f64(Some(b)) {
            slots.body.build_sd = Some(n);
        } else if let Some(s) = b.as_str() {
            slots.body.build_preset = Some(s.to_owned());
        }
    }
    slots.body.age = finite_f64(shape.get("age"));
    slots.body.traits = read_num_map(shape.get("traits"));
    extract_homo_overrides(shape.get("overrides"), slots);

    if let Some(colors) = shape.get("colors").and_then(Json::as_object) {
        for (k, v) in colors {
            let Some(s) = v.as_str() else { continue };
            match k.as_str() {
                "skin" => slots.palette.skin = Some(s.to_owned()),
                "lip" => slots.palette.lip = Some(s.to_owned()),
                "iris" => slots.palette.iris = Some(s.to_owned()),
                "sclera" => slots.palette.sclera = Some(s.to_owned()),
                _ => {
                    slots.palette.colors.insert(k.clone(), s.to_owned());
                }
            }
        }
    }
}

fn extract_body_plan_shape(shape: &Json, slots: &mut LookSlots) {
    slots.body.plan_file = shape.get("file").and_then(Json::as_str).map(str::to_owned);
    slots.body.plan_scale = finite_f64(shape.get("scale"));
    slots.body.plan_scales = read_num_map(shape.get("scales"));
    if let Some(pal) = shape.get("palette").and_then(Json::as_object) {
        for (k, v) in pal {
            if let Some(s) = v.as_str() {
                slots.palette.colors.insert(k.clone(), s.to_owned());
            }
        }
    }
}

fn extract_pilus_shape(shape: &Json, hair: &mut HairSlot) {
    hair.host = shape.get("host").and_then(Json::as_str).map(str::to_owned);
    hair.style = shape.get("style").and_then(Json::as_str).map(str::to_owned);
    hair.length = finite_f64(shape.get("length"));
    hair.curl = shape.get("curl").and_then(Json::as_str).map(str::to_owned);
    hair.part = shape.get("part").and_then(Json::as_str).map(str::to_owned);
    hair.whorl = shape.get("whorl").and_then(Json::as_str).map(str::to_owned);
    hair.density = finite_f64(shape.get("density"));
    hair.volume = finite_f64(shape.get("volume"));
    hair.eumelanin = finite_f64(shape.get("eumelanin"));
    hair.pheomelanin = finite_f64(shape.get("pheomelanin"));
    hair.dye = shape.get("dye").and_then(Json::as_str).map(str::to_owned);
    hair.morph = shape.get("morph").and_then(Json::as_str).map(str::to_owned);
    hair.seed = shape.get("seed").and_then(Json::as_u64);
    hair.radius = finite_f64(shape.get("radius"));
    hair.cards = shape.get("cards").and_then(Json::as_bool);
    hair.chains = shape.get("chains").and_then(Json::as_bool);
}

/// Writes `slots` cleanly back into `base_recipe`, automatically synchronizing `rig.homo`,
/// `rig.body_plan`, `pilus` `host`/anchors, and `garment` `host` references so mesh, skeleton,
/// hair, and clothing never drift out of alignment.
pub fn apply_slots(base_recipe: &Json, slots: &LookSlots) -> Result<Json> {
    if base_recipe.as_object().is_none() {
        return Err(TasteError::new("bad_recipe", "base recipe must be a JSON object"));
    }
    let mut recipe = base_recipe.clone();

    match &slots.dna_id {
        Some(d) => {
            recipe.set("dna", Json::from(d.as_str()));
        }
        None => {
            if let Json::Obj(pairs) = &mut recipe {
                pairs.retain(|(k, _)| k != "dna");
            }
        }
    }

    if !slots.expression.is_empty() {
        recipe.set("expression", slots.expression.to_json());
    }

    if slots.palette.roughness.is_some()
        || slots.palette.specular.is_some()
        || slots.palette.metallic.is_some()
        || !slots.palette.hints.is_empty()
    {
        let mut mh = recipe.get("material_hints").cloned().filter(|j| j.as_object().is_some()).unwrap_or_else(|| Json::obj(std::iter::empty::<(&str, Json)>()));
        if let Some(v) = slots.palette.roughness {
            mh.set("roughness", r4(v));
        }
        if let Some(v) = slots.palette.specular {
            mh.set("specular", r4(v));
        }
        if let Some(v) = slots.palette.metallic {
            mh.set("metallic", r4(v));
        }
        for (k, v) in &slots.palette.hints {
            mh.set(k.as_str(), r4(*v));
        }
        recipe.set("material_hints", mh);
    }

    // Determine active body part name from the base recipe first so `pilus.host` and
    // `garment.host` always match the emitted recipe's actual body part name.
    let mut body_part_name: Option<String> = None;
    if let Some(parts) = recipe.get("parts").and_then(Json::as_array) {
        for p in parts {
            let op = p.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str).unwrap_or("");
            if matches!(op, "homo_body" | "homo_head" | "figure" | "homo" | "body_plan") {
                body_part_name = p.get("name").and_then(Json::as_str).map(str::to_owned);
                break;
            }
        }
    }
    if body_part_name.is_none() {
        body_part_name = slots.body.part_name.clone();
    }

    let mut applied_body = false;
    let mut applied_hair = false;
    let mut existing_parts = recipe.get("parts").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
    let mut new_parts: Vec<Json> = Vec::with_capacity(existing_parts.len() + 2);

    // Track whether slots carry explicit replacement garments/props.
    let replace_garments = !slots.garments.is_empty();
    let replace_props = !slots.props.is_empty();
    let props_has_pilus = slots.props.iter().any(|p| {
        p.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str) == Some("pilus")
    });

    for mut part in existing_parts.drain(..) {
        let op = part.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str).unwrap_or("").to_owned();
        match op.as_str() {
            "homo_body" | "homo_head" | "figure" | "homo" if !applied_body => {
                applied_body = true;
                if let Some(mut shape) = part.get("shape").cloned() {
                    apply_homo_shape(&mut shape, slots, op == "homo_head");
                    part.set("shape", shape);
                }
                new_parts.push(part);
            }
            "body_plan" if !applied_body => {
                applied_body = true;
                if let Some(mut shape) = part.get("shape").cloned() {
                    apply_body_plan_shape(&mut shape, slots);
                    part.set("shape", shape);
                }
                new_parts.push(part);
            }
            "pilus" if !applied_hair => {
                applied_hair = true;
                if let Some(mut shape) = part.get("shape").cloned() {
                    apply_pilus_shape(&mut shape, &slots.hair, &slots.body, body_part_name.as_deref());
                    part.set("shape", shape);
                }
                new_parts.push(part);
            }
            "pilus" if replace_props && props_has_pilus => {
                // Secondary pilus parts carried in `slots.props` are re-emitted once below.
            }
            "pilus" => {
                // Secondary pilus parts (brows, lashes, beard, fur fringe): keep host/body anchors synced!
                if let Some(mut shape) = part.get("shape").cloned() {
                    sync_pilus_anchors(&mut shape, &slots.body, body_part_name.as_deref());
                    part.set("shape", shape);
                }
                new_parts.push(part);
            }
            "garment" if replace_garments => {
                // Replaced below by slots.garments with synced host.
            }
            "garment" => {
                if let Some(mut shape) = part.get("shape").cloned() {
                    if let Some(host) = body_part_name.as_deref() {
                        shape.set("host", Json::from(host));
                    }
                    part.set("shape", shape);
                }
                new_parts.push(part);
            }
            _ if replace_props && !op.is_empty() => {
                // Replaced below by slots.props.
            }
            _ => {
                new_parts.push(part);
            }
        }
    }

    // If slots specify hair and base recipe had no pilus part, append a valid synchronized pilus part.
    if !applied_hair && !slots.hair.is_empty() && slots.hair.style.is_some() {
        let mut shape = Json::obj([("op", Json::from("pilus"))]);
        apply_pilus_shape(&mut shape, &slots.hair, &slots.body, body_part_name.as_deref());
        let hair_name = slots.hair.part_name.as_deref().unwrap_or("hair");
        new_parts.push(Json::obj([
            ("name", Json::from(hair_name)),
            ("material", Json::from("hair")),
            ("shape", shape),
        ]));
    }

    // Append grafted/blended garments with synchronized host.
    if replace_garments {
        for g in &slots.garments {
            let mut part = g.clone();
            if let Some(mut shape) = part.get("shape").cloned() {
                if let Some(host) = body_part_name.as_deref() {
                    shape.set("host", Json::from(host));
                }
                part.set("shape", shape);
            }
            new_parts.push(part);
        }
    }

    if replace_props {
        for p in &slots.props {
            let mut part = p.clone();
            if part.get("shape").and_then(|s| s.get("op")).and_then(Json::as_str) == Some("pilus") {
                if let Some(mut shape) = part.get("shape").cloned() {
                    sync_pilus_anchors(&mut shape, &slots.body, body_part_name.as_deref());
                    part.set("shape", shape);
                }
            }
            new_parts.push(part);
        }
    }

    recipe.set("parts", Json::Arr(new_parts));

    // Synchronize `rig.homo` and `rig.body_plan` so mesh & skeleton NEVER drift.
    if let Some(mut rig) = recipe.get("rig").cloned() {
        if let Some(mut rh) = rig.get("homo").cloned() {
            sync_rig_homo(&mut rh, slots);
            rig.set("homo", rh);
        }
        if let Some(mut rb) = rig.get("body_plan").cloned() {
            sync_rig_body_plan(&mut rb, slots);
            rig.set("body_plan", rb);
        }
        recipe.set("rig", rig);
    }

    Ok(recipe)
}

fn remove_key(j: &mut Json, key: &str) {
    if let Json::Obj(pairs) = j {
        pairs.retain(|(k, _)| k != key);
    }
}

fn merged_overrides(slots: &LookSlots, head_only: bool) -> BTreeMap<String, f64> {
    let mut ov = BTreeMap::new();
    if !head_only {
        for (k, &v) in &slots.body.overrides {
            ov.insert(k.clone(), v);
        }
    }
    for (k, &v) in &slots.head.overrides {
        ov.insert(k.clone(), v);
    }
    for (k, &v) in &slots.head.face_overrides {
        ov.insert(k.clone(), v);
    }
    ov
}

fn apply_homo_shape(shape: &mut Json, slots: &LookSlots, head_only: bool) {
    if let Some(sex) = &slots.body.sex {
        shape.set("sex", Json::from(sex.as_str()));
    }
    let active_style = slots.head.style.as_deref().or(slots.body.style.as_deref());
    if let Some(st) = active_style {
        shape.set("style", Json::from(st));
    }
    if let Some(s) = slots.body.stature {
        shape.set("stature", r4(s));
    }
    if let Some(w) = slots.body.weight {
        shape.set("weight", r4(w));
        remove_key(shape, "build");
    } else if let Some(b) = slots.body.build_sd {
        shape.set("build", r4(b));
        remove_key(shape, "weight");
    } else if let Some(p) = &slots.body.build_preset {
        shape.set("build", Json::from(p.as_str()));
        remove_key(shape, "weight");
    }
    if let Some(a) = slots.body.age {
        shape.set("age", r4(a));
    }
    if !slots.body.traits.is_empty() {
        shape.set("traits", Json::obj(slots.body.traits.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    } else {
        remove_key(shape, "traits");
    }

    let ov = merged_overrides(slots, head_only);
    if !ov.is_empty() {
        shape.set("overrides", Json::obj(ov.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    } else {
        remove_key(shape, "overrides");
    }

    // Colours
    let has_colors = slots.palette.skin.is_some()
        || slots.palette.lip.is_some()
        || slots.palette.iris.is_some()
        || slots.palette.sclera.is_some()
        || !slots.palette.colors.is_empty();
    if has_colors {
        let mut cmap = Json::obj(std::iter::empty::<(&str, Json)>());
        if let Some(c) = &slots.palette.skin {
            cmap.set("skin", Json::from(c.as_str()));
        }
        if let Some(c) = &slots.palette.lip {
            cmap.set("lip", Json::from(c.as_str()));
        }
        if let Some(c) = &slots.palette.iris {
            cmap.set("iris", Json::from(c.as_str()));
        }
        if let Some(c) = &slots.palette.sclera {
            cmap.set("sclera", Json::from(c.as_str()));
        }
        for (k, v) in &slots.palette.colors {
            cmap.set(k.as_str(), Json::from(v.as_str()));
        }
        shape.set("colors", cmap);
    } else {
        remove_key(shape, "colors");
    }
}

fn sync_rig_homo(rh: &mut Json, slots: &LookSlots) {
    if let Some(sex) = &slots.body.sex {
        rh.set("sex", Json::from(sex.as_str()));
    }
    let active_style = slots.head.style.as_deref().or(slots.body.style.as_deref());
    if let Some(st) = active_style {
        rh.set("style", Json::from(st));
    }
    if let Some(s) = slots.body.stature {
        rh.set("stature", r4(s));
    }
    if let Some(w) = slots.body.weight {
        rh.set("weight", r4(w));
        remove_key(rh, "build");
    } else if let Some(b) = slots.body.build_sd {
        rh.set("build", r4(b));
        remove_key(rh, "weight");
    } else if let Some(p) = &slots.body.build_preset {
        rh.set("build", Json::from(p.as_str()));
        remove_key(rh, "weight");
    }
    if let Some(a) = slots.body.age {
        rh.set("age", r4(a));
    }
    if !slots.body.traits.is_empty() {
        rh.set("traits", Json::obj(slots.body.traits.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    } else {
        remove_key(rh, "traits");
    }
    let ov = merged_overrides(slots, false);
    if !ov.is_empty() {
        rh.set("overrides", Json::obj(ov.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    } else {
        remove_key(rh, "overrides");
    }
}

fn apply_body_plan_shape(shape: &mut Json, slots: &LookSlots) {
    if let Some(f) = &slots.body.plan_file {
        shape.set("file", Json::from(f.as_str()));
    }
    if let Some(sc) = slots.body.plan_scale {
        shape.set("scale", r4(sc));
    }
    if !slots.body.plan_scales.is_empty() {
        shape.set("scales", Json::obj(slots.body.plan_scales.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    }
    if !slots.palette.colors.is_empty() {
        let mut pmap = shape.get("palette").cloned().filter(|j| j.as_object().is_some()).unwrap_or_else(|| Json::obj(std::iter::empty::<(&str, Json)>()));
        for (k, v) in &slots.palette.colors {
            pmap.set(k.as_str(), Json::from(v.as_str()));
        }
        shape.set("palette", pmap);
    }
}

fn sync_rig_body_plan(rb: &mut Json, slots: &LookSlots) {
    if let Some(f) = &slots.body.plan_file {
        rb.set("file", Json::from(f.as_str()));
    }
    if let Some(sc) = slots.body.plan_scale {
        rb.set("scale", r4(sc));
    }
    if !slots.body.plan_scales.is_empty() {
        rb.set("scales", Json::obj(slots.body.plan_scales.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    }
}

fn apply_pilus_shape(shape: &mut Json, hair: &HairSlot, body: &BodySlot, body_part_name: Option<&str>) {
    if !hair.is_empty() {
        if let Some(st) = &hair.style {
            shape.set("style", Json::from(st.as_str()));
        }
        if let Some(v) = hair.length {
            shape.set("length", r4(v));
        }
        if let Some(v) = &hair.curl {
            shape.set("curl", Json::from(v.as_str()));
        } else {
            remove_key(shape, "curl");
        }
        if let Some(v) = &hair.part {
            shape.set("part", Json::from(v.as_str()));
        } else {
            remove_key(shape, "part");
        }
        if let Some(v) = &hair.whorl {
            shape.set("whorl", Json::from(v.as_str()));
        } else {
            remove_key(shape, "whorl");
        }
        if let Some(v) = hair.density {
            shape.set("density", r4(v));
        }
        if let Some(v) = hair.volume {
            shape.set("volume", r4(v));
        }
        if let Some(v) = hair.eumelanin {
            shape.set("eumelanin", r4(v));
        }
        if let Some(v) = hair.pheomelanin {
            shape.set("pheomelanin", r4(v));
        }
        if let Some(v) = &hair.dye {
            shape.set("dye", Json::from(v.as_str()));
        } else {
            remove_key(shape, "dye");
        }
        if let Some(v) = &hair.morph {
            shape.set("morph", Json::from(v.as_str()));
        } else {
            remove_key(shape, "morph");
        }
        if let Some(v) = hair.seed {
            shape.set("seed", Json::from(v));
        }
        if let Some(v) = hair.radius {
            shape.set("radius", r4(v));
        }
        if let Some(v) = hair.cards {
            shape.set("cards", Json::Bool(v));
        }
        if let Some(v) = hair.chains {
            shape.set("chains", Json::Bool(v));
        }
    }
    sync_pilus_anchors(shape, body, body_part_name);
}

fn sync_pilus_anchors(shape: &mut Json, body: &BodySlot, body_part_name: Option<&str>) {
    if let Some(host) = body_part_name {
        // Keep `host` anchored to the active body part unless the pilus is standalone origin-based.
        if shape.get("origin").is_none() {
            shape.set("host", Json::from(host));
        }
    }
    // Synchronize inline anchor overrides if the pilus shape specifies them directly.
    if shape.get("sex").is_some() {
        if let Some(sex) = &body.sex {
            shape.set("sex", Json::from(sex.as_str()));
        }
    }
    if shape.get("stature").is_some() {
        if let Some(s) = body.stature {
            shape.set("stature", r4(s));
        }
    }
    if shape.get("weight").is_some() {
        if let Some(w) = body.weight {
            shape.set("weight", r4(w));
        }
    }
    if shape.get("scale").is_some() {
        if let Some(sc) = body.plan_scale {
            shape.set("scale", r4(sc));
        }
    }
    if shape.get("scales").is_some() && !body.plan_scales.is_empty() {
        shape.set("scales", Json::obj(body.plan_scales.iter().map(|(k, v)| (k.clone(), r4(*v)))));
    }
}

/// Applies one Gustus gallery `slot.<slot>.<field>` target value onto `slots`.
pub fn apply_slot_target(slots: &mut LookSlots, slot: &str, field: &str, value: &Value) -> Result<()> {
    let bad = |msg: &str| TasteError::new("bad_slot_target", msg).at(format!("slot.{slot}.{field}"));
    match value {
        Value::Num(x) if !x.is_finite() => return Err(bad("numeric slot value must be finite")),
        Value::Colour(c) if !c.iter().all(|v| v.is_finite()) => {
            return Err(bad("colour slot value must be finite"));
        }
        _ => {}
    }
    match (slot, value) {
        ("body", Value::Num(x)) => {
            if let Some(t) = field.strip_prefix("traits.") {
                slots.body.traits.insert(t.to_owned(), x.clamp(-TRAIT_ABS_LIMIT, TRAIT_ABS_LIMIT));
                clamp_traits_l2(&mut slots.body.traits);
            } else if let Some(s) = field.strip_prefix("scales.") {
                slots.body.plan_scales.insert(s.to_owned(), x.clamp(0.05, 20.0));
            } else if let Some(k) = field.strip_prefix("overrides.").or_else(|| is_body_macro_key(field).then_some(field)) {
                let (lo, hi) = override_bounds(BODY_MACRO_OVERRIDES, k).unwrap_or((0.4, 2.0));
                slots.body.overrides.insert(k.to_owned(), x.clamp(lo, hi));
            } else {
                match field {
                    "stature" => {
                        let [lo, hi] = stature_bounds(slots.body.sex.as_deref());
                        let s = x.clamp(lo, hi);
                        slots.body.stature = Some(s);
                        if let Some(w) = slots.body.weight {
                            if w.is_finite() {
                                let [wlo, whi] = weight_band_for(slots.body.sex.as_deref(), s);
                                slots.body.weight = Some(w.clamp(wlo, whi));
                            } else {
                                slots.body.weight = None;
                            }
                        }
                    }
                    "weight" => {
                        let s = slots.body.stature.unwrap_or(1.70);
                        let [wlo, whi] = weight_band_for(slots.body.sex.as_deref(), s);
                        slots.body.weight = Some(x.clamp(wlo, whi));
                        slots.body.build_sd = None;
                        slots.body.build_preset = None;
                    }
                    "build" => {
                        slots.body.build_sd = Some(x.clamp(-3.0, 3.0));
                        slots.body.build_preset = None;
                        slots.body.weight = None;
                    }
                    "age" => slots.body.age = Some(x.clamp(AGE_RANGE[0], AGE_RANGE[1])),
                    "scale" => slots.body.plan_scale = Some(x.clamp(0.05, 20.0)),
                    _ => return Err(bad("unknown numeric body slot field")),
                }
            }
        }
        ("body", Value::Choice(_, s)) => match field {
            "sex" => slots.body.sex = Some(s.clone()),
            "style" => {
                slots.body.style = Some(s.clone());
                slots.head.style = Some(s.clone());
            }
            "build" => {
                slots.body.build_preset = Some(s.clone());
                slots.body.build_sd = None;
                slots.body.weight = None;
            }
            _ => return Err(bad("unknown choice body slot field")),
        },
        ("head", Value::Num(x)) => {
            let k = field.strip_prefix("overrides.").unwrap_or(field);
            if let Some((lo, hi)) = override_bounds(HEAD_MACRO_OVERRIDES, k) {
                slots.head.overrides.insert(k.to_owned(), x.clamp(lo, hi));
            } else if let Some((lo, hi)) = override_bounds(FACE_GRANULAR_OVERRIDES, k) {
                slots.head.face_overrides.insert(k.to_owned(), x.clamp(lo, hi));
                enforce_eye_relations(&mut slots.head.face_overrides);
            } else {
                return Err(bad("unknown numeric head slot field"));
            }
        }
        ("head", Value::Choice(_, s)) if field == "style" => {
            slots.head.style = Some(s.clone());
        }
        ("hair", Value::Num(x)) => match field {
            "length" => slots.hair.length = Some(x.clamp(0.002, 1.50)),
            "density" => slots.hair.density = Some(x.clamp(0.2, 2.0)),
            "volume" => slots.hair.volume = Some(x.clamp(0.3, 2.0)),
            "eumelanin" => slots.hair.eumelanin = Some(x.clamp(0.0, 8.0)),
            "pheomelanin" => slots.hair.pheomelanin = Some(x.clamp(0.0, 4.0)),
            "radius" => slots.hair.radius = Some(x.clamp(0.03, 2.0)),
            _ => return Err(bad("unknown numeric hair slot field")),
        },
        ("hair", Value::Colour(c)) if field == "dye" => {
            slots.hair.dye = Some(colour::hex(*c));
        }
        ("hair", Value::Choice(_, s)) => match field {
            "style" => slots.hair.style = Some(s.clone()),
            "curl" => slots.hair.curl = Some(s.clone()),
            "part" => slots.hair.part = Some(s.clone()),
            "whorl" => slots.hair.whorl = Some(s.clone()),
            "morph" => slots.hair.morph = Some(s.clone()),
            _ => return Err(bad("unknown choice hair slot field")),
        },
        ("expression", Value::Num(x)) => {
            if let Some(au) = field.strip_prefix("au_overrides.") {
                slots.expression.au_overrides.insert(au.to_owned(), x.clamp(0.0, 1.5));
            } else {
                match field {
                    "intensity" => slots.expression.intensity = Some(x.clamp(0.0, 1.5)),
                    "tell_intensity" => slots.expression.tell_intensity = Some(x.clamp(0.0, 1.0)),
                    "expressiveness" => slots.expression.expressiveness = Some(x.clamp(0.0, 1.5)),
                    "asymmetry" => slots.expression.asymmetry = Some(x.clamp(-1.0, 1.0)),
                    _ => return Err(bad("unknown numeric expression slot field")),
                }
            }
        }
        ("expression", Value::Choice(_, s)) => match field {
            "preset" => slots.expression.preset = Some(s.clone()),
            "veracity" => slots.expression.veracity = Some(s.clone()),
            "concealed_emotion" => slots.expression.concealed_emotion = Some(s.clone()),
            "temperament" => slots.expression.temperament = Some(s.clone()),
            _ => return Err(bad("unknown choice expression slot field")),
        },
        ("palette", Value::Colour(c)) => {
            let hx = colour::hex(*c);
            match field {
                "skin" => slots.palette.skin = Some(hx),
                "lip" => slots.palette.lip = Some(hx),
                "iris" => slots.palette.iris = Some(hx),
                "sclera" => slots.palette.sclera = Some(hx),
                other => {
                    slots.palette.colors.insert(other.to_owned(), hx);
                }
            }
        }
        ("palette", Value::Num(x)) => match field {
            "roughness" => slots.palette.roughness = Some(x.clamp(0.04, 1.0)),
            "specular" => slots.palette.specular = Some(x.clamp(0.0, 1.0)),
            "metallic" => slots.palette.metallic = Some(x.clamp(0.0, 1.0)),
            other => {
                slots.palette.hints.insert(other.to_owned(), *x);
            }
        },
        _ => return Err(bad("unsupported slot target and value kind")),
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Mathematical slot mixing (`mix_looks`)

/// One historical entry contributing to [`mix_looks`].
#[derive(Clone, Debug, PartialEq)]
pub struct LookSource {
    pub id: String,
    pub slots: LookSlots,
    /// Optional explicit DNA identity bound to this entry (falls back to `slots.dna_id`).
    pub dna_id: Option<String>,
}

impl LookSource {
    pub fn effective_dna_id(&self) -> Option<&str> {
        self.dna_id.as_deref().or(self.slots.dna_id.as_deref())
    }
}

/// How [`mix_looks`] combines its sources.
#[derive(Clone, Debug, PartialEq)]
pub enum MixMode {
    /// Cherry-pick exact whole slots from named source IDs (unlisted slots take `primary`).
    Graft { picks: BTreeMap<SlotName, String> },
    /// Weighted convex blend across sources (weights normalized to sum = 1; optional per-slot overrides).
    Blend {
        weights: BTreeMap<String, f64>,
        slot_weights: BTreeMap<SlotName, BTreeMap<String, f64>>,
    },
}

/// Request passed to [`mix_looks`].
#[derive(Clone, Debug, PartialEq)]
pub struct MixRequest {
    pub mode: MixMode,
    /// Explicit primary parent ID (tie-breaker for nominal enums & base for unpicked slots).
    /// Defaults to the first source's ID.
    pub primary: Option<String>,
    /// Must be `true` to allow mutating DNA-locked `body`/`head` fields when `dna_id` is bound.
    pub unlock_dna: bool,
    /// Explicit DNA binding to enforce (defaults to primary source's `dna_id`).
    pub dna_id: Option<String>,
}

/// Output of [`mix_looks`].
#[derive(Clone, Debug, PartialEq)]
pub struct MixResult {
    pub slots: LookSlots,
    pub normalized_weights: BTreeMap<String, f64>,
    pub primary_id: String,
    pub dna_id: Option<String>,
    pub dna_broken: bool,
    pub clamps_applied: Vec<String>,
}

/// Deterministically mixes `sources` by `graft` or normalized convex `blend`.
pub fn mix_looks(sources: &[LookSource], req: &MixRequest) -> Result<MixResult> {
    if sources.is_empty() || sources.len() > MAX_MIX_SOURCES {
        return Err(TasteError::new(
            "bad_sources",
            format!("mix_looks requires 1..={MAX_MIX_SOURCES} sources (got {})", sources.len()),
        )
        .at("sources"));
    }

    let mut by_id: BTreeMap<&str, &LookSource> = BTreeMap::new();
    for s in sources {
        if s.id.is_empty() {
            return Err(TasteError::new("bad_source_id", "source id cannot be empty").at("sources"));
        }
        if by_id.insert(s.id.as_str(), s).is_some() {
            return Err(TasteError::new("duplicate_source", format!("duplicate source id '{}'", s.id)).at("sources"));
        }
    }

    let primary_id = match &req.primary {
        Some(p) => {
            if !by_id.contains_key(p.as_str()) {
                return Err(TasteError::new("unknown_primary", format!("primary source '{p}' is not in sources")).at("primary"));
            }
            p.clone()
        }
        None => sources[0].id.clone(),
    };
    let primary = *by_id.get(primary_id.as_str()).expect("primary verified");

    let active_dna: Option<String> = req
        .dna_id
        .clone()
        .or_else(|| primary.effective_dna_id().map(str::to_owned));

    // Anchor for DNA comparison: primary if it owns active_dna, else first source owning it, else primary.
    let dna_anchor: &LookSource = match &active_dna {
        Some(dna) => {
            if primary.effective_dna_id() == Some(dna.as_str()) {
                primary
            } else {
                sources.iter().find(|s| s.effective_dna_id() == Some(dna.as_str())).unwrap_or(primary)
            }
        }
        None => primary,
    };

    let mut clamps_applied = Vec::new();
    let (mut mixed, normalized_weights) = match &req.mode {
        MixMode::Graft { picks } => {
            let mut weights = BTreeMap::new();
            let mut out = primary.slots.clone();
            for (&slot, src_id) in picks {
                let src = by_id.get(src_id.as_str()).ok_or_else(|| {
                    TasteError::new("unknown_source", format!("slot '{}' names unknown source '{src_id}'", slot.as_str())).at("picks")
                })?;
                *weights.entry(src_id.clone()).or_insert(0.0) += 1.0;
                match slot {
                    SlotName::Body => out.body = src.slots.body.clone(),
                    SlotName::Head => out.head = src.slots.head.clone(),
                    SlotName::Hair => out.hair = src.slots.hair.clone(),
                    SlotName::Expression => out.expression = src.slots.expression.clone(),
                    SlotName::Palette => out.palette = src.slots.palette.clone(),
                    SlotName::Garments => out.garments = src.slots.garments.clone(),
                    SlotName::Props => out.props = src.slots.props.clone(),
                }
            }
            if weights.is_empty() {
                weights.insert(primary_id.clone(), 1.0);
            } else {
                let sum: f64 = weights.values().sum();
                for w in weights.values_mut() {
                    *w /= sum;
                }
            }
            // Enforce legal corpus bounds even after cross-entry grafting.
            clamp_body_slot(&mut out.body, &mut clamps_applied);
            enforce_head_bounds(&mut out.head, &mut clamps_applied);
            (out, weights)
        }
        MixMode::Blend { weights, slot_weights } => {
            let norm = normalize_weights(sources, weights, "weights")?;
            let w_for = |slot: SlotName| -> Result<BTreeMap<String, f64>> {
                match slot_weights.get(&slot) {
                    Some(sw) if !sw.is_empty() => normalize_weights(sources, sw, slot.as_str()),
                    _ => Ok(norm.clone()),
                }
            };
            let body = blend_body(sources, &w_for(SlotName::Body)?, &primary_id, &mut clamps_applied);
            let head = blend_head(sources, &w_for(SlotName::Head)?, &primary_id, &mut clamps_applied);
            let hair = blend_hair(sources, &w_for(SlotName::Hair)?, &primary_id, &mut clamps_applied);
            let expression = blend_expression(sources, &w_for(SlotName::Expression)?, &primary_id);
            let palette = blend_palette(sources, &w_for(SlotName::Palette)?, &primary_id);
            let garments = pick_dominant_vec(sources, &w_for(SlotName::Garments)?, &primary_id, |s| &s.slots.garments);
            let props = pick_dominant_vec(sources, &w_for(SlotName::Props)?, &primary_id, |s| &s.slots.props);
            let out = LookSlots {
                dna_id: active_dna.clone(),
                body,
                head,
                hair,
                expression,
                palette,
                garments,
                props,
            };
            (out, norm)
        }
    };

    // DNA lock guard: refuse silent mutation of locked body/head/pigment DNA fields unless unlock_dna == true.
    let mut dna_broken = false;
    if let Some(dna) = &active_dna {
        let mutated = dna_locked_mutations(&dna_anchor.slots, &mixed);
        if !mutated.is_empty() {
            if !req.unlock_dna {
                return Err(TasteError::new(
                    "dna_locked",
                    format!(
                        "character DNA '{dna}' locks body/head identity fields ({}); pass unlock_dna: true to break DNA lock deliberately",
                        mutated.join(", ")
                    ),
                )
                .at("unlock_dna"));
            }
            dna_broken = true;
            mixed.dna_id = None;
        } else {
            mixed.dna_id = Some(dna.clone());
        }
    }

    Ok(MixResult {
        slots: mixed,
        normalized_weights,
        primary_id,
        dna_id: if dna_broken { None } else { active_dna },
        dna_broken,
        clamps_applied,
    })
}

fn normalize_weights(sources: &[LookSource], raw: &BTreeMap<String, f64>, field: &str) -> Result<BTreeMap<String, f64>> {
    let known: BTreeSet<&str> = sources.iter().map(|s| s.id.as_str()).collect();
    let mut cleaned: BTreeMap<String, f64> = BTreeMap::new();
    if raw.is_empty() {
        let uniform = 1.0 / (sources.len() as f64);
        for s in sources {
            cleaned.insert(s.id.clone(), uniform);
        }
        return Ok(cleaned);
    }
    let mut max_w = 0.0_f64;
    for (id, &w) in raw {
        if !known.contains(id.as_str()) {
            return Err(TasteError::new("unknown_source", format!("weight names unknown source '{id}'")).at(field));
        }
        if !w.is_finite() || w < 0.0 {
            return Err(TasteError::new("bad_weight", format!("weight for '{id}' must be finite and >= 0")).at(field));
        }
        if w > 0.0 {
            cleaned.insert(id.clone(), w);
            if w > max_w {
                max_w = w;
            }
        }
    }
    if cleaned.is_empty() || max_w <= 0.0 {
        return Err(TasteError::new("bad_weight", "weights must have a positive sum").at(field));
    }
    let mut scaled_sum = 0.0_f64;
    for &w in cleaned.values() {
        scaled_sum += w / max_w;
    }
    let effective_sum = max_w * scaled_sum;
    if effective_sum <= 1e-12 || !scaled_sum.is_finite() {
        return Err(TasteError::new("bad_weight", "weights must have a positive sum").at(field));
    }
    for w in cleaned.values_mut() {
        *w = (*w / max_w) / scaled_sum;
    }
    Ok(cleaned)
}

/// Picks a nominal enum by highest total weight, breaking ties deterministically on `primary_id`,
/// then on sorted source ID (BTreeMap order), then lexicographically on option value.
fn pick_nominal<'a>(
    items: &[(&'a str, f64, Option<&'a str>)],
    primary_id: &str,
) -> Option<String> {
    let mut totals: BTreeMap<&'a str, f64> = BTreeMap::new();
    let mut primary_val: Option<&'a str> = None;
    let mut first_source: BTreeMap<&'a str, &'a str> = BTreeMap::new();

    for &(src_id, w, opt) in items {
        if w <= 0.0 {
            continue;
        }
        let Some(val) = opt else { continue };
        *totals.entry(val).or_insert(0.0) += w;
        if src_id == primary_id {
            primary_val = Some(val);
        }
        first_source
            .entry(val)
            .and_modify(|cur| {
                if src_id < *cur {
                    *cur = src_id;
                }
            })
            .or_insert(src_id);
    }

    let mut best: Option<(&'a str, f64)> = None;
    for (val, tot) in totals {
        let take = match best {
            None => true,
            Some((bval, btot)) => {
                if tot > btot + 1e-12 {
                    true
                } else if (tot - btot).abs() <= 1e-12 {
                    let is_prim = primary_val == Some(val);
                    let best_prim = primary_val == Some(bval);
                    if is_prim != best_prim {
                        is_prim
                    } else {
                        let s_new = first_source.get(val).copied().unwrap_or("");
                        let s_old = first_source.get(bval).copied().unwrap_or("");
                        (s_new, val) < (s_old, bval)
                    }
                } else {
                    false
                }
            }
        };
        if take {
            best = Some((val, tot));
        }
    }
    best.map(|(v, _)| v.to_owned())
}

fn pick_bool(items: &[(&str, f64, Option<bool>)], primary_id: &str) -> Option<bool> {
    let mapped: Vec<(&str, f64, Option<&str>)> = items
        .iter()
        .map(|&(id, w, b)| (id, w, b.map(|v| if v { "true" } else { "false" })))
        .collect();
    pick_nominal(&mapped, primary_id).map(|s| s == "true")
}

fn pick_u64(items: &[(&str, f64, Option<u64>)], primary_id: &str) -> Option<u64> {
    let mut best: Option<(&str, f64, u64)> = None;
    for &(id, w, val) in items {
        let (Some(v), true) = (val, w > 0.0) else { continue };
        let take = match best {
            None => true,
            Some((bid, bw, _)) => {
                if w > bw + 1e-12 {
                    true
                } else if (w - bw).abs() <= 1e-12 {
                    let ip = id == primary_id;
                    let bp = bid == primary_id;
                    if ip != bp { ip } else { id < bid }
                } else {
                    false
                }
            }
        };
        if take {
            best = Some((id, w, v));
        }
    }
    best.map(|(_, _, v)| v)
}

fn pick_dominant_vec<F: Fn(&LookSource) -> &Vec<Json>>(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    primary_id: &str,
    get: F,
) -> Vec<Json> {
    let mut best: Option<(&str, f64, &Vec<Json>)> = None;
    for s in sources {
        let w = weights.get(&s.id).copied().unwrap_or(0.0);
        if w <= 0.0 {
            continue;
        }
        let v = get(s);
        let take = match best {
            None => true,
            Some((bid, bw, _)) => {
                if w > bw + 1e-12 {
                    true
                } else if (w - bw).abs() <= 1e-12 {
                    let ip = s.id == primary_id;
                    let bp = bid == primary_id;
                    if ip != bp { ip } else { s.id.as_str() < bid }
                } else {
                    false
                }
            }
        };
        if take {
            best = Some((s.id.as_str(), w, v));
        }
    }
    best.map(|(_, _, v)| v.clone()).unwrap_or_default()
}

fn blend_opt_scalar(items: &[(f64, Option<f64>)]) -> Option<f64> {
    let mut sum = 0.0;
    let mut wsum = 0.0;
    for &(w, val) in items {
        if let (true, Some(v)) = (w > 0.0, val.filter(|x| x.is_finite())) {
            sum += w * v;
            wsum += w;
        }
    }
    (wsum > 1e-12).then_some(sum / wsum)
}

fn blend_map_with_default(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    get: impl Fn(&LookSource) -> &BTreeMap<String, f64>,
    default_val: f64,
    bounds: impl Fn(&str) -> (f64, f64),
    clamp_prefix: &str,
    clamps: &mut Vec<String>,
) -> BTreeMap<String, f64> {
    let mut keys: BTreeSet<String> = BTreeSet::new();
    for s in sources {
        if weights.get(&s.id).copied().unwrap_or(0.0) > 0.0 {
            keys.extend(get(s).keys().cloned());
        }
    }
    let mut out = BTreeMap::new();
    for k in keys {
        let mut acc = 0.0;
        let mut wsum = 0.0;
        for s in sources {
            let w = weights.get(&s.id).copied().unwrap_or(0.0);
            if !w.is_finite() || w <= 0.0 {
                continue;
            }
            let v = match get(s).get(&k).copied() {
                Some(x) if !x.is_finite() => continue,
                Some(x) => x,
                None => default_val,
            };
            acc += w * v;
            wsum += w;
        }
        if wsum > 1e-12 {
            let raw = acc / wsum;
            if !raw.is_finite() {
                continue;
            }
            let (lo, hi) = bounds(&k);
            let clamped = raw.clamp(lo, hi);
            if (clamped - raw).abs() > 1e-9 {
                clamps.push(format!("{clamp_prefix}.{k}"));
            }
            out.insert(k, clamped);
        }
    }
    out
}

fn blend_colour_opt(
    items: &[(&str, f64, Option<&str>)],
    primary_id: &str,
) -> Option<String> {
    let mut rgb_samples: Vec<(Rgb, f64)> = Vec::new();
    let mut any_non_hex = false;
    let mut any_present = false;
    for &(_, w, opt) in items {
        if w <= 0.0 {
            continue;
        }
        let Some(s) = opt else { continue };
        any_present = true;
        if let Some(rgb) = colour::parse_hex(s) {
            rgb_samples.push((rgb, w));
        } else {
            any_non_hex = true;
        }
    }
    if !any_present {
        return None;
    }
    if !any_non_hex && !rgb_samples.is_empty() {
        Some(colour::hex(blend_oklab_srgb(&rgb_samples)))
    } else {
        pick_nominal(items, primary_id)
    }
}

fn clamp_traits_l2(traits: &mut BTreeMap<String, f64>) -> bool {
    traits.retain(|_, v| v.is_finite());
    let mut norm_sq = 0.0;
    for v in traits.values_mut() {
        *v = v.clamp(-TRAIT_ABS_LIMIT, TRAIT_ABS_LIMIT);
        norm_sq += (*v) * (*v);
    }
    let norm = norm_sq.sqrt();
    if norm >= 2.5 {
        let scale = TRAIT_L2_CAP / norm;
        for v in traits.values_mut() {
            *v *= scale;
        }
        true
    } else {
        false
    }
}

fn clamp_body_slot(body: &mut BodySlot, clamps: &mut Vec<String>) {
    let [s_lo, s_hi] = stature_bounds(body.sex.as_deref());
    if let Some(s) = body.stature {
        if !s.is_finite() {
            body.stature = None;
            clamps.push("body.stature".into());
        } else {
            let cs = s.clamp(s_lo, s_hi);
            if (cs - s).abs() > 1e-9 {
                clamps.push("body.stature".into());
            }
            body.stature = Some(cs);
        }
    }
    if let Some(w) = body.weight {
        if !w.is_finite() {
            body.weight = None;
            clamps.push("body.weight.bmi_clamped".into());
        } else {
            let active_s = body.stature.unwrap_or(match body.sex.as_deref() {
                Some("female") => 1.6285,
                _ => 1.7562,
            });
            let [w_lo, w_hi] = weight_band_for(body.sex.as_deref(), active_s);
            let cw = w.clamp(w_lo, w_hi);
            if (cw - w).abs() > 1e-9 {
                clamps.push("body.weight.bmi_clamped".into());
            }
            body.weight = Some(cw);
        }
    }
    if let Some(b) = body.build_sd {
        if !b.is_finite() {
            body.build_sd = None;
            clamps.push("body.build".into());
        } else {
            let cb = b.clamp(-3.0, 3.0);
            if (cb - b).abs() > 1e-9 {
                clamps.push("body.build".into());
            }
            body.build_sd = Some(cb);
        }
    }
    if let Some(a) = body.age {
        if !a.is_finite() {
            body.age = None;
            clamps.push("body.age".into());
        } else {
            let ca = a.clamp(AGE_RANGE[0], AGE_RANGE[1]);
            if (ca - a).abs() > 1e-9 {
                clamps.push("body.age".into());
            }
            body.age = Some(ca);
        }
    }
    if clamp_traits_l2(&mut body.traits) {
        clamps.push("body.traits.l2_clamped".into());
    }
    if let Some(sc) = body.plan_scale {
        if !sc.is_finite() {
            body.plan_scale = None;
            clamps.push("body.scale".into());
        } else {
            let csc = sc.clamp(0.05, 20.0);
            if (csc - sc).abs() > 1e-9 {
                clamps.push("body.scale".into());
            }
            body.plan_scale = Some(csc);
        }
    }
    body.plan_scales.retain(|_, v| v.is_finite());
    for (k, v) in &mut body.plan_scales {
        let cv = v.clamp(0.05, 20.0);
        if (cv - *v).abs() > 1e-9 {
            clamps.push(format!("body.scales.{k}"));
        }
        *v = cv;
    }
}

fn enforce_eye_relations(face_overrides: &mut BTreeMap<String, f64>) {
    if let Some(&r) = face_overrides.get("eye.radius") {
        if let Some(open) = face_overrides.get_mut("eye.opening") {
            let cap = 2.6 * r;
            if *open > cap {
                *open = cap;
            }
        }
        if let Some(h) = face_overrides.get_mut("eye.height") {
            let cap = 2.0 * r;
            if *h > cap {
                *h = cap;
            }
        }
    }
}

fn enforce_head_bounds(head: &mut HeadSlot, clamps: &mut Vec<String>) {
    head.overrides.retain(|_, v| v.is_finite());
    head.face_overrides.retain(|_, v| v.is_finite());
    for (k, v) in &mut head.overrides {
        if let Some((lo, hi)) = override_bounds(HEAD_MACRO_OVERRIDES, k) {
            let cv = v.clamp(lo, hi);
            if (cv - *v).abs() > 1e-9 {
                clamps.push(format!("head.overrides.{k}"));
            }
            *v = cv;
        }
    }
    for (k, v) in &mut head.face_overrides {
        if let Some((lo, hi)) = override_bounds(FACE_GRANULAR_OVERRIDES, k) {
            let cv = v.clamp(lo, hi);
            if (cv - *v).abs() > 1e-9 {
                clamps.push(format!("head.face_overrides.{k}"));
            }
            *v = cv;
        }
    }
    enforce_eye_relations(&mut head.face_overrides);
}

fn blend_body(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    primary_id: &str,
    clamps: &mut Vec<String>,
) -> BodySlot {
    let kind_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| {
            let w = weights.get(&s.id).copied().unwrap_or(0.0);
            let k = (s.slots.body.kind != BodyKind::Unknown).then_some(s.slots.body.kind.as_str());
            (s.id.as_str(), w, k)
        })
        .collect();
    let kind = pick_nominal(&kind_items, primary_id).map(|k| BodyKind::parse(&k)).unwrap_or(BodyKind::Unknown);

    let part_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.body.part_name.as_deref()))
        .collect();
    let sex_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.body.sex.as_deref()))
        .collect();
    let style_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.body.style.as_deref()))
        .collect();
    let preset_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.body.build_preset.as_deref()))
        .collect();
    let plan_file_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.body.plan_file.as_deref()))
        .collect();

    let scalar = |f: fn(&BodySlot) -> Option<f64>| {
        let items: Vec<(f64, Option<f64>)> = sources
            .iter()
            .map(|s| (weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.body)))
            .collect();
        blend_opt_scalar(&items)
    };

    let traits = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.body.traits,
        0.0,
        |_| (-TRAIT_ABS_LIMIT, TRAIT_ABS_LIMIT),
        "body.traits",
        clamps,
    );
    let overrides = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.body.overrides,
        1.0,
        |k| override_bounds(BODY_MACRO_OVERRIDES, k).unwrap_or((0.4, 2.0)),
        "body.overrides",
        clamps,
    );
    let plan_scales = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.body.plan_scales,
        1.0,
        |_| (0.05, 20.0),
        "body.scales",
        clamps,
    );

    let weight = scalar(|b| b.weight);
    let build_sd = if weight.is_none() { scalar(|b| b.build_sd) } else { None };
    let build_preset = if weight.is_none() && build_sd.is_none() {
        pick_nominal(&preset_items, primary_id)
    } else {
        None
    };

    let mut body = BodySlot {
        kind,
        part_name: pick_nominal(&part_items, primary_id),
        sex: pick_nominal(&sex_items, primary_id),
        style: pick_nominal(&style_items, primary_id),
        stature: scalar(|b| b.stature),
        weight,
        build_sd,
        build_preset,
        age: scalar(|b| b.age),
        traits,
        overrides,
        plan_file: pick_nominal(&plan_file_items, primary_id),
        plan_scale: scalar(|b| b.plan_scale),
        plan_scales,
    };
    clamp_body_slot(&mut body, clamps);
    body
}

fn blend_head(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    primary_id: &str,
    clamps: &mut Vec<String>,
) -> HeadSlot {
    let style_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.head.style.as_deref()))
        .collect();
    let overrides = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.head.overrides,
        1.0,
        |k| override_bounds(HEAD_MACRO_OVERRIDES, k).unwrap_or((0.4, 2.0)),
        "head.overrides",
        clamps,
    );
    // For granular face overrides, blend only over contributors that set that key (since defaults vary by sex/body).
    let mut fkeys: BTreeSet<String> = BTreeSet::new();
    for s in sources {
        if weights.get(&s.id).copied().unwrap_or(0.0) > 0.0 {
            fkeys.extend(s.slots.head.face_overrides.keys().cloned());
        }
    }
    let mut face_overrides = BTreeMap::new();
    for k in fkeys {
        let items: Vec<(f64, Option<f64>)> = sources
            .iter()
            .map(|s| (weights.get(&s.id).copied().unwrap_or(0.0), s.slots.head.face_overrides.get(&k).copied()))
            .collect();
        if let Some(v) = blend_opt_scalar(&items) {
            face_overrides.insert(k, v);
        }
    }
    let mut head = HeadSlot {
        style: pick_nominal(&style_items, primary_id),
        overrides,
        face_overrides,
    };
    enforce_head_bounds(&mut head, clamps);
    head
}

fn curl_index(s: &str) -> Option<usize> {
    match s {
        "I" | "i" | "1" | "straight" => Some(0),
        "II" | "ii" | "2" | "wavy" => Some(1),
        "III" | "iii" | "3" | "loose_curl" => Some(2),
        "IV" | "iv" | "4" | "curly" => Some(3),
        "V" | "v" | "5" | "tight_curl" => Some(4),
        "VI" | "vi" | "6" | "coily" => Some(5),
        "VII" | "vii" | "7" | "tight_coil" => Some(6),
        "VIII" | "viii" | "8" | "z_coil" => Some(7),
        _ => None,
    }
}

fn blend_hair(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    primary_id: &str,
    clamps: &mut Vec<String>,
) -> HairSlot {
    let nom = |f: fn(&HairSlot) -> Option<&str>| {
        let items: Vec<(&str, f64, Option<&str>)> = sources
            .iter()
            .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.hair)))
            .collect();
        pick_nominal(&items, primary_id)
    };
    let scalar_clamped = |f: fn(&HairSlot) -> Option<f64>, lo: f64, hi: f64, name: &str, cl: &mut Vec<String>| {
        let items: Vec<(f64, Option<f64>)> = sources
            .iter()
            .map(|s| (weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.hair)))
            .collect();
        blend_opt_scalar(&items).map(|v| {
            let cv = v.clamp(lo, hi);
            if (cv - v).abs() > 1e-9 {
                cl.push(format!("hair.{name}"));
            }
            cv
        })
    };

    // Ordinal enum: curl I..VIII via dmath::floor_f64(x + 0.5).
    let curl_items: Vec<(f64, Option<f64>)> = sources
        .iter()
        .map(|s| {
            let w = weights.get(&s.id).copied().unwrap_or(0.0);
            let idx = s.slots.hair.curl.as_deref().and_then(curl_index).map(|i| i as f64);
            (w, idx)
        })
        .collect();
    let curl = blend_opt_scalar(&curl_items).map(|x| {
        let idx = (dmath::floor_f64(x + 0.5) as isize).clamp(0, 7) as usize;
        CURL_CLASSES[idx].to_owned()
    });

    let dye_items: Vec<(&str, f64, Option<&str>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.hair.dye.as_deref()))
        .collect();
    let seed_items: Vec<(&str, f64, Option<u64>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.hair.seed))
        .collect();
    let cards_items: Vec<(&str, f64, Option<bool>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.hair.cards))
        .collect();
    let chains_items: Vec<(&str, f64, Option<bool>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.hair.chains))
        .collect();

    HairSlot {
        part_name: nom(|h| h.part_name.as_deref()),
        host: nom(|h| h.host.as_deref()),
        style: nom(|h| h.style.as_deref()),
        length: scalar_clamped(|h| h.length, 0.002, 1.50, "length", clamps),
        curl,
        part: nom(|h| h.part.as_deref()),
        whorl: nom(|h| h.whorl.as_deref()),
        density: scalar_clamped(|h| h.density, 0.2, 2.0, "density", clamps),
        volume: scalar_clamped(|h| h.volume, 0.3, 2.0, "volume", clamps),
        eumelanin: scalar_clamped(|h| h.eumelanin, 0.0, 8.0, "eumelanin", clamps),
        pheomelanin: scalar_clamped(|h| h.pheomelanin, 0.0, 4.0, "pheomelanin", clamps),
        dye: blend_colour_opt(&dye_items, primary_id),
        morph: nom(|h| h.morph.as_deref()),
        seed: pick_u64(&seed_items, primary_id),
        radius: scalar_clamped(|h| h.radius, 0.03, 2.0, "radius", clamps),
        cards: pick_bool(&cards_items, primary_id),
        chains: pick_bool(&chains_items, primary_id),
    }
}

fn blend_expression(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    primary_id: &str,
) -> ExpressionSlot {
    let nom = |f: fn(&ExpressionSlot) -> Option<&str>| {
        let items: Vec<(&str, f64, Option<&str>)> = sources
            .iter()
            .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.expression)))
            .collect();
        pick_nominal(&items, primary_id)
    };
    let scalar = |f: fn(&ExpressionSlot) -> Option<f64>, lo: f64, hi: f64| {
        let items: Vec<(f64, Option<f64>)> = sources
            .iter()
            .map(|s| (weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.expression)))
            .collect();
        blend_opt_scalar(&items).map(|v| v.clamp(lo, hi))
    };

    let gaze_yaw = scalar(|e| e.gaze.map(|g| g[0]), -25.0, 25.0);
    let gaze_pitch = scalar(|e| e.gaze.map(|g| g[1]), -18.0, 18.0);
    let gaze = match (gaze_yaw, gaze_pitch) {
        (Some(y), Some(p)) => Some([y, p]),
        _ => None,
    };

    let mut dummy = Vec::new();
    let au_overrides = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.expression.au_overrides,
        0.0,
        |_| (0.0, 1.5),
        "expression.au_overrides",
        &mut dummy,
    );
    let blend = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.expression.blend,
        0.0,
        |_| (0.0, 1.5),
        "expression.blend",
        &mut dummy,
    );
    let micro_items: Vec<(&str, f64, Option<bool>)> = sources
        .iter()
        .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.expression.micro_life))
        .collect();

    ExpressionSlot {
        preset: nom(|e| e.preset.as_deref()),
        intensity: scalar(|e| e.intensity, 0.0, 1.5),
        veracity: nom(|e| e.veracity.as_deref()),
        concealed_emotion: nom(|e| e.concealed_emotion.as_deref()),
        tell_intensity: scalar(|e| e.tell_intensity, 0.0, 1.0),
        temperament: nom(|e| e.temperament.as_deref()),
        expressiveness: scalar(|e| e.expressiveness, 0.0, 1.5),
        asymmetry: scalar(|e| e.asymmetry, -1.0, 1.0),
        gaze,
        au_overrides,
        blend,
        micro_life: pick_bool(&micro_items, primary_id),
    }
}

fn blend_palette(
    sources: &[LookSource],
    weights: &BTreeMap<String, f64>,
    primary_id: &str,
) -> PaletteSlot {
    let col = |f: fn(&PaletteSlot) -> Option<&str>| {
        let items: Vec<(&str, f64, Option<&str>)> = sources
            .iter()
            .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.palette)))
            .collect();
        blend_colour_opt(&items, primary_id)
    };
    let mut color_keys: BTreeSet<String> = BTreeSet::new();
    for s in sources {
        if weights.get(&s.id).copied().unwrap_or(0.0) > 0.0 {
            color_keys.extend(s.slots.palette.colors.keys().cloned());
        }
    }
    let mut colors = BTreeMap::new();
    for k in color_keys {
        let items: Vec<(&str, f64, Option<&str>)> = sources
            .iter()
            .map(|s| (s.id.as_str(), weights.get(&s.id).copied().unwrap_or(0.0), s.slots.palette.colors.get(&k).map(String::as_str)))
            .collect();
        if let Some(c) = blend_colour_opt(&items, primary_id) {
            colors.insert(k, c);
        }
    }
    let scalar = |f: fn(&PaletteSlot) -> Option<f64>, lo: f64, hi: f64| {
        let items: Vec<(f64, Option<f64>)> = sources
            .iter()
            .map(|s| (weights.get(&s.id).copied().unwrap_or(0.0), f(&s.slots.palette)))
            .collect();
        blend_opt_scalar(&items).map(|v| v.clamp(lo, hi))
    };
    let mut dummy = Vec::new();
    let hints = blend_map_with_default(
        sources,
        weights,
        |s| &s.slots.palette.hints,
        0.0,
        |_| (-1e6, 1e6),
        "palette.hints",
        &mut dummy,
    );

    PaletteSlot {
        skin: col(|p| p.skin.as_deref()),
        lip: col(|p| p.lip.as_deref()),
        iris: col(|p| p.iris.as_deref()),
        sclera: col(|p| p.sclera.as_deref()),
        colors,
        roughness: scalar(|p| p.roughness, 0.04, 1.0),
        specular: scalar(|p| p.specular, 0.0, 1.0),
        metallic: scalar(|p| p.metallic, 0.0, 1.0),
        hints,
    }
}

fn opt_num_diff(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => !x.is_finite() || !y.is_finite() || (x - y).abs() > 1e-6,
        _ => true,
    }
}

fn map_num_diff(a: &BTreeMap<String, f64>, b: &BTreeMap<String, f64>) -> bool {
    if a.len() != b.len() {
        return true;
    }
    a.iter().any(|(k, v)| {
        b.get(k).is_none_or(|bv| !v.is_finite() || !bv.is_finite() || (*v - *bv).abs() > 1e-6)
    })
}

/// Returns names of DNA-locked identity fields (`body` + `head`, plus `skin`/`iris` pigment)
/// that differ between `anchor` and `candidate`. Mutable slots (`hair`, `expression`, `lip`,
/// `garments`, `props`, `age`) are intentionally allowed to vary without breaking DNA.
pub fn dna_locked_mutations(anchor: &LookSlots, candidate: &LookSlots) -> Vec<String> {
    let mut diff = Vec::new();
    if anchor.body.sex != candidate.body.sex {
        diff.push("body.sex".into());
    }
    if anchor.body.style != candidate.body.style {
        diff.push("body.style".into());
    }
    if opt_num_diff(anchor.body.stature, candidate.body.stature) {
        diff.push("body.stature".into());
    }
    if opt_num_diff(anchor.body.weight, candidate.body.weight) {
        diff.push("body.weight".into());
    }
    if opt_num_diff(anchor.body.build_sd, candidate.body.build_sd) || anchor.body.build_preset != candidate.body.build_preset {
        diff.push("body.build".into());
    }
    if map_num_diff(&anchor.body.traits, &candidate.body.traits) {
        diff.push("body.traits".into());
    }
    if map_num_diff(&anchor.body.overrides, &candidate.body.overrides) {
        diff.push("body.overrides".into());
    }
    if opt_num_diff(anchor.body.plan_scale, candidate.body.plan_scale) || map_num_diff(&anchor.body.plan_scales, &candidate.body.plan_scales) {
        diff.push("body.scales".into());
    }
    if anchor.head.style != candidate.head.style {
        diff.push("head.style".into());
    }
    if map_num_diff(&anchor.head.overrides, &candidate.head.overrides) {
        diff.push("head.overrides".into());
    }
    if map_num_diff(&anchor.head.face_overrides, &candidate.head.face_overrides) {
        diff.push("head.face_overrides".into());
    }
    if !opt_str_eq_ci(anchor.palette.skin.as_deref(), candidate.palette.skin.as_deref()) {
        diff.push("palette.skin".into());
    }
    if !opt_str_eq_ci(anchor.palette.iris.as_deref(), candidate.palette.iris.as_deref()) {
        diff.push("palette.iris".into());
    }
    diff
}

fn opt_str_eq_ci(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn human_recipe(
        sex: &str,
        stature: f64,
        weight: f64,
        eye_scale: f64,
        mouth_breadth: f64,
        hair_style: &str,
        curl: &str,
        skin: &str,
        dna: Option<&str>,
    ) -> Json {
        let mut r = Json::parse(&format!(
            r##"{{
                "name": "hero",
                "rig": {{
                    "homo": {{
                        "sex": "{sex}",
                        "stature": {stature},
                        "weight": {weight},
                        "style": "realistic",
                        "jaw": true,
                        "expressions": true,
                        "overrides": {{
                            "head_scale": 1.0,
                            "eye_scale": {eye_scale},
                            "mouth.breadth": {mouth_breadth}
                        }}
                    }}
                }},
                "parts": [
                    {{
                        "name": "body",
                        "material": "skin",
                        "shape": {{
                            "op": "homo_body",
                            "sex": "{sex}",
                            "stature": {stature},
                            "weight": {weight},
                            "style": "realistic",
                            "traits": {{ "shoulders": 0.5, "legs": 0.2 }},
                            "overrides": {{
                                "head_scale": 1.0,
                                "eye_scale": {eye_scale},
                                "mouth.breadth": {mouth_breadth}
                            }},
                            "colors": {{
                                "skin": "{skin}",
                                "lip": "#b5726e",
                                "iris": "#4d3321",
                                "sclera": "#ede8e0"
                            }}
                        }}
                    }},
                    {{
                        "name": "hair",
                        "material": "hair",
                        "shape": {{
                            "op": "pilus",
                            "host": "body",
                            "style": "{hair_style}",
                            "length": 0.22,
                            "curl": "{curl}",
                            "part": "left",
                            "whorl": "cw",
                            "density": 1.1,
                            "volume": 1.0,
                            "eumelanin": 2.0,
                            "pheomelanin": 0.3,
                            "dye": "#202030",
                            "morph": "realistic",
                            "seed": 7
                        }}
                    }}
                ]
            }}"##
        ))
        .unwrap();
        if let Some(d) = dna {
            r.set("dna", Json::from(d));
        }
        r
    }

    #[test]
    fn extract_and_apply_roundtrip_keeps_rig_and_pilus_synchronized() {
        let base = human_recipe("female", 1.66, 58.0, 1.05, 0.048, "bob", "II", "#d1a88f", None);
        let mut slots = extract_slots(&base).unwrap();
        assert_eq!(slots.body.sex.as_deref(), Some("female"));
        assert_eq!(slots.body.stature, Some(1.66));
        assert_eq!(slots.head.overrides.get("eye_scale"), Some(&1.05));
        assert_eq!(slots.head.face_overrides.get("mouth.breadth"), Some(&0.048));
        assert_eq!(slots.hair.style.as_deref(), Some("bob"));
        assert_eq!(slots.palette.skin.as_deref(), Some("#d1a88f"));

        // Mutate slots and re-apply.
        slots.body.stature = Some(1.74);
        slots.body.weight = Some(64.0);
        slots.head.face_overrides.insert("mouth.breadth".into(), 0.052);
        slots.hair.style = Some("long_layered".into());
        slots.hair.curl = Some("IV".into());

        let out = apply_slots(&base, &slots).unwrap();
        // Verify rig.homo synchronized with homo_body!
        let rig_h = out.get("rig").and_then(|r| r.get("homo")).unwrap();
        assert_eq!(rig_h.get("stature").and_then(Json::as_f64), Some(1.74));
        assert_eq!(rig_h.get("weight").and_then(Json::as_f64), Some(64.0));
        assert_eq!(rig_h.get("overrides").and_then(|o| o.get("mouth.breadth")).and_then(Json::as_f64), Some(0.052));
        // Rig-specific flags preserved!
        assert_eq!(rig_h.get("jaw").and_then(Json::as_bool), Some(true));
        // Pilus host synchronized!
        let parts = out.get("parts").and_then(Json::as_array).unwrap();
        let pilus = &parts[1].get("shape").unwrap();
        assert_eq!(pilus.get("host").and_then(Json::as_str), Some("body"));
        assert_eq!(pilus.get("style").and_then(Json::as_str), Some("long_layered"));
        assert_eq!(pilus.get("curl").and_then(Json::as_str), Some("IV"));
    }

    #[test]
    fn graft_cherry_picks_exact_whole_slots() {
        let a = extract_slots(&human_recipe("female", 1.60, 54.0, 1.0, 0.045, "short_crop", "I", "#e0b8a0", None)).unwrap();
        let b = extract_slots(&human_recipe("male", 1.85, 82.0, 1.3, 0.055, "curly_afro", "VII", "#6b4430", None)).unwrap();
        let sources = vec![
            LookSource { id: "look_0001".into(), slots: a, dna_id: None },
            LookSource { id: "look_0002".into(), slots: b, dna_id: None },
        ];
        let mut picks = BTreeMap::new();
        picks.insert(SlotName::Body, "look_0001".into());
        picks.insert(SlotName::Head, "look_0002".into());
        picks.insert(SlotName::Hair, "look_0002".into());
        picks.insert(SlotName::Palette, "look_0001".into());
        let res = mix_looks(&sources, &MixRequest { mode: MixMode::Graft { picks }, primary: Some("look_0001".into()), unlock_dna: false, dna_id: None }).unwrap();
        assert_eq!(res.slots.body.stature, Some(1.60));
        assert_eq!(res.slots.head.overrides.get("eye_scale"), Some(&1.3));
        assert_eq!(res.slots.hair.style.as_deref(), Some("curly_afro"));
        assert_eq!(res.slots.palette.skin.as_deref(), Some("#e0b8a0"));
    }

    #[test]
    fn blend_uses_oklab_colours_ordinal_curl_and_deterministic_nominal_tiebreak() {
        let mut sa = extract_slots(&human_recipe("female", 1.60, 55.0, 1.0, 0.044, "bob", "II", "#ff0000", None)).unwrap();
        let mut sb = extract_slots(&human_recipe("male", 1.80, 85.0, 1.4, 0.056, "ponytail", "VI", "#0000ff", None)).unwrap();
        sa.hair.dye = Some("#ff0000".into());
        sb.hair.dye = Some("#00ff00".into());
        let sources = vec![
            LookSource { id: "look_0001".into(), slots: sa, dna_id: None },
            LookSource { id: "look_0002".into(), slots: sb, dna_id: None },
        ];
        let mut weights = BTreeMap::new();
        weights.insert("look_0001".into(), 2.0);
        weights.insert("look_0002".into(), 2.0); // equal 50/50 -> normalized 0.5 / 0.5

        let res = mix_looks(
            &sources,
            &MixRequest {
                mode: MixMode::Blend { weights, slot_weights: BTreeMap::new() },
                primary: Some("look_0002".into()),
                unlock_dna: false,
                dna_id: None,
            },
        )
        .unwrap();

        // Equal weights: explicit primary ("look_0002") wins nominal ties!
        assert_eq!(res.slots.body.sex.as_deref(), Some("male"));
        assert_eq!(res.slots.hair.style.as_deref(), Some("ponytail"));
        // Ordinal curl: II (idx 1) + VI (idx 5) at 50/50 -> idx 3 = "IV".
        assert_eq!(res.slots.hair.curl.as_deref(), Some("IV"));
        // Oklab blend of #ff0000 and #0000ff is perceptually purple/magenta (not naive sRGB #800080).
        let blended = colour::parse_hex(res.slots.palette.skin.as_deref().unwrap()).unwrap();
        let expected = blend_oklab_srgb(&[([1.0, 0.0, 0.0], 0.5), ([0.0, 0.0, 1.0], 0.5)]);
        assert_eq!(colour::hex(blended), colour::hex(expected));
        // Normalized weights sum to 1.
        let sum: f64 = res.normalized_weights.values().sum();
        assert!((sum - 1.0).abs() < 1e-12);
    }

    #[test]
    fn blend_clamps_trait_l2_below_2_5_and_reclamps_weight_to_bmi_band() {
        let mut sa = extract_slots(&human_recipe("female", 1.45, 85.0, 1.0, 0.046, "bob", "I", "#d0a088", None)).unwrap();
        let mut sb = extract_slots(&human_recipe("female", 1.45, 90.0, 1.0, 0.046, "bob", "I", "#d0a088", None)).unwrap();
        // Push 4 traits to 2.5 each -> L2 = 5.0, well above 2.5.
        for t in ["shoulders", "legs", "hips", "chest"] {
            sa.body.traits.insert(t.into(), 2.5);
            sb.body.traits.insert(t.into(), 2.5);
        }
        let sources = vec![
            LookSource { id: "look_0001".into(), slots: sa, dna_id: None },
            LookSource { id: "look_0002".into(), slots: sb, dna_id: None },
        ];
        let res = mix_looks(
            &sources,
            &MixRequest {
                mode: MixMode::Blend { weights: BTreeMap::new(), slot_weights: BTreeMap::new() },
                primary: None,
                unlock_dna: false,
                dna_id: None,
            },
        )
        .unwrap();

        let l2 = res.slots.body.traits.values().map(|v| v * v).sum::<f64>().sqrt();
        assert!(l2 < 2.5, "trait L2 norm must be strictly < 2.5, got {l2}");
        assert!(res.clamps_applied.iter().any(|c| c == "body.traits.l2_clamped"));

        // Female stature 1.45m max BMI 40.779 -> max weight ~85.73 kg; blended 87.5 kg must be clamped!
        let [w_lo, w_hi] = weight_band_for(Some("female"), 1.45);
        let w = res.slots.body.weight.unwrap();
        assert!(w >= w_lo && w <= w_hi, "weight {w} outside [{w_lo}, {w_hi}]");
        assert!(res.clamps_applied.iter().any(|c| c == "body.weight.bmi_clamped"));
    }

    #[test]
    fn dna_lock_refuses_silent_body_or_head_mutation_unless_unlocked() {
        let a = extract_slots(&human_recipe("female", 1.66, 58.0, 1.0, 0.046, "bob", "II", "#d1a88f", Some("aria"))).unwrap();
        let b = extract_slots(&human_recipe("female", 1.76, 66.0, 1.25, 0.052, "ponytail", "V", "#d1a88f", None)).unwrap();
        let sources = vec![
            LookSource { id: "look_0001".into(), slots: a, dna_id: Some("aria".into()) },
            LookSource { id: "look_0002".into(), slots: b, dna_id: None },
        ];

        // 1. Hair-only graft does NOT violate DNA lock!
        let mut hair_pick = BTreeMap::new();
        hair_pick.insert(SlotName::Hair, "look_0002".into());
        let ok = mix_looks(
            &sources,
            &MixRequest { mode: MixMode::Graft { picks: hair_pick }, primary: Some("look_0001".into()), unlock_dna: false, dna_id: None },
        )
        .unwrap();
        assert!(!ok.dna_broken);
        assert_eq!(ok.dna_id.as_deref(), Some("aria"));
        assert_eq!(ok.slots.hair.style.as_deref(), Some("ponytail"));

        // 2. Mutating head/body WITHOUT unlock_dna is refused with `dna_locked`!
        let err = mix_looks(
            &sources,
            &MixRequest {
                mode: MixMode::Blend { weights: BTreeMap::new(), slot_weights: BTreeMap::new() },
                primary: Some("look_0001".into()),
                unlock_dna: false,
                dna_id: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "dna_locked");
        assert_eq!(err.field.as_deref(), Some("unlock_dna"));

        // 3. Passing unlock_dna: true succeeds and flags dna_broken: true!
        let unlocked = mix_looks(
            &sources,
            &MixRequest {
                mode: MixMode::Blend { weights: BTreeMap::new(), slot_weights: BTreeMap::new() },
                primary: Some("look_0001".into()),
                unlock_dna: true,
                dna_id: None,
            },
        )
        .unwrap();
        assert!(unlocked.dna_broken);
        assert!(unlocked.dna_id.is_none());
    }

    #[test]
    fn creature_body_plan_slots_sync_rig_and_pilus() {
        let wolf = Json::parse(
            r##"{
                "name": "wolf",
                "rig": { "body_plan": { "file": "plans/quadruped.plan.json", "scale": 1.0, "scales": { "snout_length": 1.0 } } },
                "parts": [
                    {
                        "name": "body",
                        "material": "coat",
                        "shape": {
                            "op": "body_plan",
                            "file": "plans/quadruped.plan.json",
                            "scale": 1.0,
                            "scales": { "snout_length": 1.0, "tail_length": 1.1 },
                            "palette": { "coat": "#786e64", "belly": "#c8bfb4" }
                        }
                    },
                    {
                        "name": "mane",
                        "material": "coat",
                        "shape": {
                            "op": "pilus",
                            "host": "body",
                            "style": "cheek_ruff",
                            "length": 0.08,
                            "scale": 1.0,
                            "scales": { "snout_length": 1.0 }
                        }
                    }
                ]
            }"##,
        )
        .unwrap();
        let mut slots = extract_slots(&wolf).unwrap();
        assert_eq!(slots.body.kind, BodyKind::BodyPlan);
        assert_eq!(slots.body.plan_scales.get("snout_length"), Some(&1.0));
        assert_eq!(slots.palette.colors.get("coat").map(String::as_str), Some("#786e64"));

        slots.body.plan_scale = Some(1.25);
        slots.body.plan_scales.insert("snout_length".into(), 1.3);
        slots.palette.colors.insert("coat".into(), "#554433".into());
        let out = apply_slots(&wolf, &slots).unwrap();
        let rig_bp = out.get("rig").and_then(|r| r.get("body_plan")).unwrap();
        assert_eq!(rig_bp.get("scale").and_then(Json::as_f64), Some(1.25));
        assert_eq!(rig_bp.get("scales").and_then(|s| s.get("snout_length")).and_then(Json::as_f64), Some(1.3));
        let mane = &out.get("parts").and_then(Json::as_array).unwrap()[1].get("shape").unwrap();
        assert_eq!(mane.get("scale").and_then(Json::as_f64), Some(1.25));
        assert_eq!(mane.get("scales").and_then(|s| s.get("snout_length")).and_then(Json::as_f64), Some(1.3));
    }

    #[test]
    fn secondary_pilus_roundtrip_does_not_duplicate_parts() {
        let mut base = human_recipe("female", 1.66, 58.0, 1.0, 0.048, "bob", "II", "#d1a88f", None);
        let mut parts = base.get("parts").and_then(Json::as_array).unwrap().to_vec();
        parts.push(Json::parse(r#"{
            "name": "brows",
            "material": "hair",
            "shape": { "op": "pilus", "host": "body", "style": "eyebrows", "length": 0.01 }
        }"#).unwrap());
        base.set("parts", Json::Arr(parts));
        let slots = extract_slots(&base).unwrap();
        let out = apply_slots(&base, &slots).unwrap();
        let parts = out.get("parts").and_then(Json::as_array).unwrap();
        let brow_count = parts.iter().filter(|p| p.get("name").and_then(Json::as_str) == Some("brows")).count();
        assert_eq!(brow_count, 1, "secondary pilus must not duplicate on extract->apply");
        assert_eq!(parts.len(), 3);
    }

    #[test]
    fn graft_removes_none_hair_and_palette_keys_and_backfills_rig_homo() {
        let base = human_recipe("female", 1.66, 58.0, 1.0, 0.048, "bob", "II", "#d1a88f", None);
        let mut slots = extract_slots(&base).unwrap();
        // Clear optional hair fields and palette lip/sclera.
        slots.hair.dye = None;
        slots.hair.morph = None;
        slots.hair.curl = None;
        slots.hair.part = None;
        slots.hair.whorl = None;
        slots.palette.lip = None;
        slots.palette.sclera = None;

        let out = apply_slots(&base, &slots).unwrap();
        let parts = out.get("parts").and_then(Json::as_array).unwrap();
        let hair_shape = parts[1].get("shape").unwrap();
        for k in ["dye", "morph", "curl", "part", "whorl"] {
            assert!(hair_shape.get(k).is_none(), "stale hair key '{k}' should be removed");
        }
        let body_colors = parts[0].get("shape").unwrap().get("colors").unwrap();
        assert!(body_colors.get("skin").is_some());
        assert!(body_colors.get("lip").is_none(), "stale lip key should be removed");
        assert!(body_colors.get("sclera").is_none(), "stale sclera key should be removed");

        // rig.homo backfill for build, traits, and overrides when body part omits them.
        let rig_only = Json::parse(r#"{
            "name": "rig_backfill",
            "rig": {
                "homo": {
                    "sex": "female",
                    "stature": 1.65,
                    "build": -0.8,
                    "traits": { "shoulders": 0.4 },
                    "overrides": { "head_scale": 1.08, "eye_scale": 1.1, "mouth.breadth": 0.05 }
                }
            },
            "parts": []
        }"#).unwrap();
        let bf = extract_slots(&rig_only).unwrap();
        assert_eq!(bf.body.build_sd, Some(-0.8));
        assert_eq!(bf.body.traits.get("shoulders"), Some(&0.4));
        assert_eq!(bf.body.overrides.get("head_scale"), Some(&1.08));
        assert_eq!(bf.head.overrides.get("eye_scale"), Some(&1.1));
        assert_eq!(bf.head.face_overrides.get("mouth.breadth"), Some(&0.05));
    }

    #[test]
    fn non_finite_and_extreme_weights_do_not_panic_overflow_or_bypass_locks() {
        // weight_band_for with tiny or NaN stature never inverts bounds.
        for s in [0.005, -10.0, 0.0, f64::NAN, f64::INFINITY] {
            let [lo, hi] = weight_band_for(Some("female"), s);
            assert!(lo.is_finite() && hi.is_finite() && lo <= hi);
        }
        // apply_slot_target rejects NaN/Inf cleanly without panicking.
        let mut slots = extract_slots(&human_recipe("female", 1.66, 58.0, 1.0, 0.048, "bob", "II", "#d1a88f", None)).unwrap();
        slots.body.stature = Some(0.005);
        assert!(apply_slot_target(&mut slots, "body", "weight", &Value::Num(50.0)).is_ok());
        assert!(apply_slot_target(&mut slots, "body", "weight", &Value::Num(f64::NAN)).is_err());
        assert!(apply_slot_target(&mut slots, "body", "traits.shoulders", &Value::Num(f64::INFINITY)).is_err());

        // dna_locked_mutations detects NaN rather than letting it bypass.
        let anchor = extract_slots(&human_recipe("female", 1.66, 58.0, 1.0, 0.048, "bob", "II", "#d1a88f", Some("aria"))).unwrap();
        let mut cand = anchor.clone();
        cand.body.stature = Some(f64::NAN);
        cand.body.traits.insert("shoulders".into(), f64::NAN);
        let diffs = dna_locked_mutations(&anchor, &cand);
        assert!(diffs.iter().any(|d| d == "body.stature"));
        assert!(diffs.iter().any(|d| d == "body.traits"));

        // clamp_body_slot drops non-finite fields instead of panicking or keeping NaN.
        let mut clamps = Vec::new();
        clamp_body_slot(&mut cand.body, &mut clamps);
        assert!(cand.body.stature.is_none());
        assert!(cand.body.traits.values().all(|v| v.is_finite()));

        // normalize_weights handles 1e308 without overflowing to Inf -> 0.
        let sources = vec![
            LookSource { id: "a".into(), slots: anchor.clone(), dna_id: None },
            LookSource { id: "b".into(), slots: anchor.clone(), dna_id: None },
        ];
        let mut raw = BTreeMap::new();
        raw.insert("a".into(), 1e308);
        raw.insert("b".into(), 1e308);
        let norm = normalize_weights(&sources, &raw, "weights").unwrap();
        assert!((norm["a"] - 0.5).abs() < 1e-12);
        assert!((norm["b"] - 0.5).abs() < 1e-12);

        // blend_oklab_srgb handles 1e308 & NaN/Inf safely.
        let c = blend_oklab_srgb(&[([1.0, 0.0, 0.0], 1e308), ([0.0, 0.0, 1.0], 1e308), ([0.0, 1.0, 0.0], f64::NAN)]);
        assert!(c.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn apply_slots_removes_stale_dna_key_when_mix_unlocks_dna() {
        let base_a = human_recipe("female", 1.66, 58.0, 1.0, 0.048, "bob", "II", "#d1a88f", Some("aria"));
        let base_b = human_recipe("female", 1.78, 70.0, 1.2, 0.056, "long", "V", "#b48366", None);
        let sa = extract_slots(&base_a).unwrap();
        let sb = extract_slots(&base_b).unwrap();
        let sources = vec![
            LookSource { id: "look_0001".into(), slots: sa, dna_id: Some("aria".into()) },
            LookSource { id: "look_0002".into(), slots: sb, dna_id: None },
        ];

        // Breaking DNA lock with unlock_dna: true clears slots.dna_id -> apply_slots MUST strip "dna".
        let mut picks = BTreeMap::new();
        picks.insert(SlotName::Body, "look_0002".into());
        let unlocked = mix_looks(
            &sources,
            &MixRequest { mode: MixMode::Graft { picks }, primary: Some("look_0001".into()), unlock_dna: true, dna_id: None },
        )
        .unwrap();
        assert!(unlocked.dna_broken);
        assert!(unlocked.slots.dna_id.is_none());
        let emitted = apply_slots(&base_a, &unlocked.slots).unwrap();
        assert!(
            emitted.get("dna").is_none(),
            "apply_slots must remove stale top-level 'dna' field when slots.dna_id is None: {emitted}"
        );

        // Grafting a mutable slot (hair) preserves DNA lock and keeps "dna": "aria".
        let mut hair_picks = BTreeMap::new();
        hair_picks.insert(SlotName::Hair, "look_0002".into());
        let kept = mix_looks(
            &sources,
            &MixRequest { mode: MixMode::Graft { picks: hair_picks }, primary: Some("look_0001".into()), unlock_dna: false, dna_id: None },
        )
        .unwrap();
        assert!(!kept.dna_broken);
        let emitted_kept = apply_slots(&base_a, &kept.slots).unwrap();
        assert_eq!(emitted_kept.get("dna").and_then(Json::as_str), Some("aria"));
    }
}
