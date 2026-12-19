//! Project-level Character DNA (`specula.character_dna.v1`, `docs/design/LIVING_CHARACTERS_FOUNDATIONS.md` §3.1).
//!
//! A character DNA lock lives at `assets/characters/<id>.dna.json` and fixes the identity-defining
//! anatomy, facial proportions (across all 36 fine `facies` knobs plus the 6 head macro shorthands)
//! and optional skin/iris pigment of a recurring character across scenes, outfits, hairstyles,
//! expressions and age shifts.
//!
//! **Determinism (F2):** pure `BTreeMap`/`BTreeSet` and `specula_core::dmath` only — zero `HashMap`,
//! zero platform libm float functions, zero wall-clock time, zero `specula-sys` dependency. Callers
//! in `crates/specula` compute the OS SHA-256 `identity_hash` over [`CharacterDna::canonical_bytes`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use specula_core::{dmath, Json};
use specula_model::knobs::{
    self, corpus_knobs, face_knobs, homo_head_macro_specs, Sex, DEFAULT_IRIS_RATIO_ANIME,
    DEFAULT_IRIS_RATIO_REALISTIC, HOMO_BODY_MACRO_COUNT, HOMO_OVERRIDE_SPECS,
};

use crate::colour::parse_hex;
use crate::facts::AssetFacts;
use crate::{Bound, Finding};

/// Schema format tag required in every `.dna.json` file.
pub const DNA_FORMAT: &str = "specula.character_dna.v1";

/// All DNA findings emitted by [`check`] (every entry is owned by the `"dna"` pass in `critique::PASSES`).
pub const CHECKS: [&str; 4] = [
    "dna_identity_hash",
    "dna_body_proportions",
    "dna_face_proportions",
    "dna_pigment",
];

/// Default mutable slots that may vary freely across character variants without breaking identity.
pub const DEFAULT_MUTABLE_SLOTS: [&str; 6] = ["outfit", "age", "hair", "expression", "lip_color", "props"];

/// Every recognized mutable slot name accepted in `mutable_slots`.
pub const ALLOWED_MUTABLE_SLOTS: [&str; 9] = [
    "outfit",
    "age",
    "hair",
    "expression",
    "lip_color",
    "props",
    "garments",
    "pose",
    "makeup",
];

/// Maximum byte length of a DNA identifier.
pub const MAX_ID_LEN: usize = 64;

/// Supported age bounds (years) for DNA anchor and target ages.
pub const MIN_AGE_YEARS: f64 = 2.0;
pub const MAX_AGE_YEARS: f64 = 100.0;

/// ANSUR II canonical adult age band (years).
pub const ANSUR_MIN_AGE: f64 = 17.0;
pub const ANSUR_MAX_AGE: f64 = 58.0;

/// Legal stature range (metres) across children, adults, elders, and stylized characters.
pub const MIN_STATURE_M: f64 = 0.60;
pub const MAX_STATURE_M: f64 = 2.60;

/// Legal `build_factor` range (ratio relative to stature-expected ANSUR II weight; `1.0` = mean).
pub const MIN_BUILD_FACTOR: f64 = 0.55;
pub const MAX_BUILD_FACTOR: f64 = 1.55;

/// Default absolute tolerance for locked proportion ratios, overrides and traits.
pub const DEFAULT_RATIO_ABS: f64 = 0.02;
/// Default Oklab ΔE tolerance for locked skin/iris pigments.
pub const DEFAULT_COLOR_DELTA_E: f64 = 0.03;

/// Windows reserved DOS device names (case-insensitive) that cannot be used as file stems.
const WINDOWS_RESERVED_STEMS: [&str; 22] = [
    "con", "prn", "aux", "nul",
    "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
    "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Returns `true` iff `id` is a valid character DNA identifier:
/// 1..=64 ASCII chars, starting with a lowercase letter, using lowercase letters, digits, `_` or `-`,
/// and not a Windows reserved DOS device stem.
pub fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_ID_LEN {
        return false;
    }
    if !bytes[0].is_ascii_lowercase()
        || !bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return false;
    }
    !WINDOWS_RESERVED_STEMS.contains(&id)
}

/// Structured parse/validation error for a `.dna.json` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DnaError {
    pub code: &'static str,
    pub path: String,
    pub message: String,
    pub offset: Option<usize>,
}

impl DnaError {
    fn new(path: impl Into<String>, code: &'static str, message: impl Into<String>) -> Self {
        Self { code, path: path.into(), message: message.into(), offset: None }
    }

    pub fn to_json(&self) -> Json {
        let mut j = Json::obj([
            ("error", Json::from("invalid_character_dna")),
            ("code", Json::from(self.code)),
            ("path", Json::from(self.path.as_str())),
            ("message", Json::from(self.message.as_str())),
        ]);
        if let Some(o) = self.offset {
            j.set("offset", Json::from(o));
        }
        j
    }
}

impl fmt::Display for DnaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{} ({})", self.message, self.code)
        } else {
            write!(f, "{} ({} at '{}')", self.message, self.code, self.path)
        }
    }
}

impl std::error::Error for DnaError {}

/// Optional locked skin and iris pigment colours (lowercase `#rrggbb` or a `style.json` palette token).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DnaPigment {
    pub skin: Option<String>,
    pub iris: Option<String>,
}

impl DnaPigment {
    pub fn is_empty(&self) -> bool {
        self.skin.is_none() && self.iris.is_none()
    }
}

/// Locked identity-defining anatomy, facial knobs and pigments.
#[derive(Clone, Debug, PartialEq)]
pub struct DnaLocked {
    pub stature_m: f64,
    pub build_factor: Option<f64>,
    pub traits: BTreeMap<String, f64>,
    pub body_overrides: BTreeMap<String, f64>,
    pub face_overrides: BTreeMap<String, f64>,
    pub pigment: Option<DnaPigment>,
}

/// Drift tolerances checked against a built character's facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DnaTolerances {
    pub ratio_abs: f64,
    pub color_delta_e: f64,
}

impl Default for DnaTolerances {
    fn default() -> Self {
        Self { ratio_abs: DEFAULT_RATIO_ABS, color_delta_e: DEFAULT_COLOR_DELTA_E }
    }
}

/// How stature and relative head scale evolve when a character is instantiated at a different age.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgeCurve {
    /// ANSUR II canonical adult band (`17..=58` y) with deterministic child/teen/elder curves outside it.
    #[default]
    AnsurCanonical,
    /// Fixed proportions across all ages (`stature_scale = 1.0`, `head_scale = 1.0`).
    Fixed,
}

impl AgeCurve {
    pub const fn name(self) -> &'static str {
        match self {
            AgeCurve::AnsurCanonical => "ansur_canonical",
            AgeCurve::Fixed => "fixed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ansur_canonical" => Some(AgeCurve::AnsurCanonical),
            "fixed" => Some(AgeCurve::Fixed),
            _ => None,
        }
    }
}

/// Life-stage band along the deterministic age-proportion curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgeBand {
    Child,
    Teen,
    Adult,
    Elder,
}

impl AgeBand {
    pub const fn name(self) -> &'static str {
        match self {
            AgeBand::Child => "child",
            AgeBand::Teen => "teen",
            AgeBand::Adult => "adult",
            AgeBand::Elder => "elder",
        }
    }
}

/// Expected age-shifted stature and `head_scale` multipliers relative to a DNA's anchor age.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgeProjection {
    pub band: AgeBand,
    pub anchor_age_years: f64,
    pub target_age_years: f64,
    pub stature_scale: f64,
    pub head_scale: f64,
    pub expected_stature_m: f64,
}

/// Parsed and validated project-level Character DNA (`specula.character_dna.v1`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterDna {
    pub id: String,
    pub anchor_age_years: f64,
    pub sex: String,
    pub style: String,
    pub locked: DnaLocked,
    pub tolerances: DnaTolerances,
    pub age_curve: AgeCurve,
    pub mutable_slots: Vec<String>,
    /// Optional OS SHA-256 hex digest of [`CharacterDna::canonical_bytes`].
    pub identity_hash: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Deterministic age proportion curves (WHO 2006/2007, Snyder 1977, NHANES 2017–2018; A2)

/// Stature ratio relative to adult stature (17..=58 y = 1.0), piecewise linear in age (years).
/// Child/teen anchors from WHO 2006/2007 median stature ratios; elder spine compression from
/// NHANES 2017–2018 (docs/research/library/A2-proportions-by-age.md Tables A2-1 and A2-4).
const STATURE_CURVE_MALE: &[(f64, f64)] = &[
    (2.0, 0.493),
    (4.0, 0.585),
    (6.0, 0.657),
    (8.0, 0.721),
    (10.0, 0.781),
    (12.0, 0.845),
    (14.0, 0.924),
    (16.0, 0.979),
    (17.0, 1.000),
    (58.0, 1.000),
    (70.0, 0.986),
    (85.0, 0.965),
    (100.0, 0.950),
];

const STATURE_CURVE_FEMALE: &[(f64, f64)] = &[
    (2.0, 0.525),
    (4.0, 0.629),
    (6.0, 0.705),
    (8.0, 0.776),
    (10.0, 0.849),
    (12.0, 0.927),
    (14.0, 0.979),
    (16.0, 0.996),
    (17.0, 1.000),
    (58.0, 1.000),
    (70.0, 0.980),
    (85.0, 0.958),
    (100.0, 0.942),
];

/// Head-height / stature multiplier relative to the ANSUR II adult baseline (`1.0` on `17..=58` y).
/// Anchored to Snyder 1977 head-height / WHO stature ratios (A2 Table A2-3) and elder cranium
/// constancy under spine compression.
const HEAD_SCALE_CURVE: &[(f64, f64)] = &[
    (2.0, 1.520),
    (4.0, 1.400),
    (6.0, 1.280),
    (8.0, 1.190),
    (10.0, 1.136),
    (12.0, 1.072),
    (14.0, 1.028),
    (16.0, 1.008),
    (17.0, 1.000),
    (58.0, 1.000),
    (70.0, 1.015),
    (85.0, 1.036),
    (100.0, 1.052),
];

fn piecewise_linear(table: &[(f64, f64)], x: f64) -> f64 {
    if x <= table[0].0 {
        return table[0].1;
    }
    for w in table.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if x <= x1 {
            let span = x1 - x0;
            if span <= 0.0 {
                return y1;
            }
            let t = (x - x0) / span;
            return y0 + (y1 - y0) * t;
        }
    }
    table[table.len() - 1].1
}

/// Classifies `age_years` into [`AgeBand`].
pub fn age_band(age_years: f64) -> AgeBand {
    if age_years < 12.0 {
        AgeBand::Child
    } else if age_years < ANSUR_MIN_AGE {
        AgeBand::Teen
    } else if age_years <= ANSUR_MAX_AGE {
        AgeBand::Adult
    } else {
        AgeBand::Elder
    }
}

/// Deterministic `(AgeBand, stature_ratio, head_scale_mult)` relative to the ANSUR II adult band
/// (`17..=58` y returns `(AgeBand::Adult, 1.0, 1.0)`).
pub fn age_proportion_factors(sex: &str, age_years: f64) -> (AgeBand, f64, f64) {
    let clamped = if age_years.is_finite() {
        age_years.clamp(MIN_AGE_YEARS, MAX_AGE_YEARS)
    } else {
        30.0
    };
    let band = age_band(clamped);
    let stature_table = if sex == "male" { STATURE_CURVE_MALE } else { STATURE_CURVE_FEMALE };
    let stature_ratio = piecewise_linear(stature_table, clamped);
    let head_scale = piecewise_linear(HEAD_SCALE_CURVE, clamped);
    (band, stature_ratio, head_scale)
}

// ---------------------------------------------------------------------------------------------
// Parsing, validation & canonical serialization

fn check_dup_keys(v: &Json, path: &str) -> Result<(), DnaError> {
    match v {
        Json::Obj(pairs) => {
            let mut seen = BTreeSet::new();
            for (k, child) in pairs {
                let cp = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                if !seen.insert(k.as_str()) {
                    return Err(DnaError::new(cp, "duplicate_key", format!("duplicate key '{k}'")));
                }
                check_dup_keys(child, &cp)?;
            }
        }
        Json::Arr(items) => {
            for (i, item) in items.iter().enumerate() {
                check_dup_keys(item, &format!("{path}[{i}]"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn check_allowed_keys(obj: &[(String, Json)], path: &str, allowed: &[&str]) -> Result<(), DnaError> {
    for (k, _) in obj {
        if !allowed.contains(&k.as_str()) {
            let at = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
            return Err(DnaError::new(
                at,
                "unknown_key",
                format!("'{k}' is not a field here (accepts: {})", allowed.join(", ")),
            ));
        }
    }
    Ok(())
}

fn finite_in(v: &Json, path: &str, lo: f64, hi: f64) -> Result<f64, DnaError> {
    let x = v
        .as_f64()
        .ok_or_else(|| DnaError::new(path, "wrong_type", format!("'{path}' must be a number")))?;
    if !x.is_finite() || x < lo || x > hi {
        return Err(DnaError::new(
            path,
            "out_of_range",
            format!("'{path}' value {x} is outside {lo}..={hi}"),
        ));
    }
    Ok(x)
}

fn normalize_pigment(s: &str, path: &str) -> Result<String, DnaError> {
    if let Some(raw) = s.strip_prefix('#') {
        if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(DnaError::new(
                path,
                "invalid_color",
                format!("'{path}' must be \"#rrggbb\" or a lowercase style.json palette token ([a-z0-9_-]{{1..={MAX_ID_LEN}}}), got '{s}'"),
            ));
        }
        return Ok(format!("#{}", raw.to_ascii_lowercase()));
    }
    let bytes = s.as_bytes();
    if bytes.is_empty()
        || bytes.len() > MAX_ID_LEN
        || !bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(DnaError::new(
            path,
            "invalid_color",
            format!("'{path}' must be \"#rrggbb\" or a lowercase style.json palette token ([a-z0-9_-]{{1..={MAX_ID_LEN}}}), got '{s}'"),
        ));
    }
    Ok(s.to_owned())
}

fn parse_sex(s: &str) -> Option<Sex> {
    match s {
        "female" => Some(Sex::Female),
        "male" => Some(Sex::Male),
        _ => None,
    }
}

fn known_trait_bounds(sex: Sex) -> BTreeMap<String, (f64, f64)> {
    let mut out = BTreeMap::new();
    for k in corpus_knobs(sex, None) {
        if let Some(t) = k.path.strip_prefix("traits.") {
            if t != "age" {
                out.insert(t.to_owned(), (k.min, k.max));
            }
        }
    }
    out
}

fn body_override_bounds() -> BTreeMap<String, (f64, f64, f64)> {
    let mut out = BTreeMap::new();
    for s in &HOMO_OVERRIDE_SPECS[..HOMO_BODY_MACRO_COUNT] {
        if let Some(k) = s.path.strip_prefix("overrides.") {
            out.insert(k.to_owned(), (s.min, s.max, s.default));
        }
    }
    out
}

fn face_override_bounds(sex: Sex, style: &str) -> BTreeMap<String, (f64, f64, f64)> {
    let mut out = BTreeMap::new();
    for s in homo_head_macro_specs() {
        if let Some(k) = s.path.strip_prefix("overrides.") {
            let def = if k == "iris_ratio" && style == "anime" {
                DEFAULT_IRIS_RATIO_ANIME
            } else if k == "iris_ratio" {
                DEFAULT_IRIS_RATIO_REALISTIC
            } else {
                s.default
            };
            out.insert(k.to_owned(), (s.min, s.max, def));
        }
    }
    for k in face_knobs(sex) {
        if let Some(name) = k.path.strip_prefix("overrides.") {
            out.insert(name.to_owned(), (k.min, k.max, k.default));
        }
    }
    out
}

/// Fixed-precision rounding to 6 decimal places via `specula_core::dmath` (normalizing `-0.0`
/// and mapping non-finite values to `0.0` so canonical JSON never emits `NaN`/`inf`).
fn quantize6(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    let q = dmath::round_f64(x * 1_000_000.0) / 1_000_000.0;
    if q == 0.0 { 0.0 } else { q }
}

/// Canonical fixed-precision decimal formatter (no `-0`, no trailing fractional zeros).
fn fmt_canon_num(x: f64) -> String {
    let q = quantize6(x);
    let s = format!("{q:.6}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_num_map(out: &mut String, map: &BTreeMap<String, f64>) {
    out.push('{');
    for (i, (k, v)) in map.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_str(out, k);
        out.push(':');
        out.push_str(&fmt_canon_num(*v));
    }
    out.push('}');
}

impl CharacterDna {
    /// Parses and strictly validates a `specula.character_dna.v1` JSON document.
    pub fn parse(text: &str) -> Result<CharacterDna, DnaError> {
        let doc = Json::parse(text).map_err(|e| DnaError {
            code: "json",
            path: String::new(),
            message: e.message,
            offset: Some(e.offset),
        })?;
        check_dup_keys(&doc, "")?;
        let obj = doc
            .as_object()
            .ok_or_else(|| DnaError::new("", "wrong_type", "character DNA must be a JSON object"))?;
        check_allowed_keys(
            obj,
            "",
            &[
                "format",
                "id",
                "anchor_age_years",
                "sex",
                "style",
                "locked",
                "tolerances",
                "age_curve",
                "mutable_slots",
                "identity_hash",
            ],
        )?;
        let get = |k: &str| obj.iter().find(|(n, _)| n == k).map(|(_, v)| v);

        // format
        let fmt = get("format")
            .and_then(Json::as_str)
            .ok_or_else(|| DnaError::new("format", "missing_field", format!("required \"format\": \"{DNA_FORMAT}\"")))?;
        if fmt != DNA_FORMAT {
            return Err(DnaError::new(
                "format",
                "unsupported_format",
                format!("expected \"{DNA_FORMAT}\", got \"{fmt}\""),
            ));
        }

        // id
        let id = get("id")
            .and_then(Json::as_str)
            .ok_or_else(|| DnaError::new("id", "missing_field", "required \"id\" string"))?
            .to_owned();
        if !valid_id(&id) {
            return Err(DnaError::new(
                "id",
                "invalid_id",
                format!("'id' must be 1..={MAX_ID_LEN} lowercase ASCII chars starting with a letter (a-z, 0-9, _, -)"),
            ));
        }

        // anchor_age_years
        let anchor_age_years = match get("anchor_age_years") {
            Some(v) => finite_in(v, "anchor_age_years", MIN_AGE_YEARS, MAX_AGE_YEARS)?,
            None => return Err(DnaError::new("anchor_age_years", "missing_field", "required \"anchor_age_years\" number")),
        };

        // sex
        let sex_str = get("sex")
            .and_then(Json::as_str)
            .ok_or_else(|| DnaError::new("sex", "missing_field", "required \"sex\": \"female\" or \"male\""))?;
        let sex_enum = parse_sex(sex_str).ok_or_else(|| {
            DnaError::new("sex", "unknown_value", format!("'sex' must be \"female\" or \"male\", got '{sex_str}'"))
        })?;

        // style
        let style = match get("style") {
            None => "realistic".to_owned(),
            Some(v) => {
                let s = v.as_str().ok_or_else(|| DnaError::new("style", "wrong_type", "'style' must be a string"))?;
                if !matches!(s, "realistic" | "anime") {
                    return Err(DnaError::new("style", "unknown_value", format!("'style' must be \"realistic\" or \"anime\", got '{s}'")));
                }
                s.to_owned()
            }
        };

        // age_curve
        let age_curve = match get("age_curve") {
            None => AgeCurve::AnsurCanonical,
            Some(v) => {
                let s = v.as_str().ok_or_else(|| DnaError::new("age_curve", "wrong_type", "'age_curve' must be a string"))?;
                AgeCurve::parse(s).ok_or_else(|| {
                    DnaError::new("age_curve", "unknown_value", format!("'age_curve' must be \"ansur_canonical\" or \"fixed\", got '{s}'"))
                })?
            }
        };

        // tolerances
        let mut tolerances = DnaTolerances::default();
        if let Some(tv) = get("tolerances") {
            let tobj = tv
                .as_object()
                .ok_or_else(|| DnaError::new("tolerances", "wrong_type", "'tolerances' must be an object"))?;
            check_allowed_keys(tobj, "tolerances", &["ratio_abs", "color_delta_e"])?;
            if let Some(r) = tv.get("ratio_abs") {
                tolerances.ratio_abs = finite_in(r, "tolerances.ratio_abs", 0.0, 0.5)?;
            }
            if let Some(c) = tv.get("color_delta_e") {
                tolerances.color_delta_e = finite_in(c, "tolerances.color_delta_e", 0.0, 0.5)?;
            }
        }

        // mutable_slots
        let mutable_slots = match get("mutable_slots") {
            None => DEFAULT_MUTABLE_SLOTS.iter().map(|s| (*s).to_owned()).collect(),
            Some(v) => {
                let arr = v
                    .as_array()
                    .ok_or_else(|| DnaError::new("mutable_slots", "wrong_type", "'mutable_slots' must be an array of strings"))?;
                if arr.len() > 32 {
                    return Err(DnaError::new("mutable_slots", "out_of_range", "at most 32 mutable_slots"));
                }
                let mut out = Vec::with_capacity(arr.len());
                for (i, item) in arr.iter().enumerate() {
                    let s = item.as_str().ok_or_else(|| {
                        DnaError::new(format!("mutable_slots[{i}]"), "wrong_type", "slot name must be a string")
                    })?;
                    if !ALLOWED_MUTABLE_SLOTS.contains(&s) {
                        return Err(DnaError::new(
                            format!("mutable_slots[{i}]"),
                            "unknown_value",
                            format!("unknown mutable slot '{s}' (allowed: {})", ALLOWED_MUTABLE_SLOTS.join(", ")),
                        ));
                    }
                    if !out.iter().any(|existing| existing == s) {
                        out.push(s.to_owned());
                    }
                }
                out
            }
        };

        // identity_hash (optional 64-hex SHA-256)
        let identity_hash = match get("identity_hash") {
            None | Some(Json::Null) => None,
            Some(v) => {
                let s = v
                    .as_str()
                    .ok_or_else(|| DnaError::new("identity_hash", "wrong_type", "'identity_hash' must be a 64-hex SHA-256 string"))?;
                if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(DnaError::new(
                        "identity_hash",
                        "invalid_hash",
                        "'identity_hash' must be a 64-character hex SHA-256 digest",
                    ));
                }
                Some(s.to_ascii_lowercase())
            }
        };

        // locked
        let lv = get("locked").ok_or_else(|| DnaError::new("locked", "missing_field", "required \"locked\" object"))?;
        let lobj = lv
            .as_object()
            .ok_or_else(|| DnaError::new("locked", "wrong_type", "'locked' must be an object"))?;
        check_allowed_keys(
            lobj,
            "locked",
            &["stature_m", "build_factor", "traits", "body_overrides", "face_overrides", "pigment"],
        )?;

        let stature_m = match lv.get("stature_m") {
            Some(v) => finite_in(v, "locked.stature_m", MIN_STATURE_M, MAX_STATURE_M)?,
            None => return Err(DnaError::new("locked.stature_m", "missing_field", "required \"locked.stature_m\" number")),
        };
        let build_factor = match lv.get("build_factor") {
            None | Some(Json::Null) => None,
            Some(v) => Some(finite_in(v, "locked.build_factor", MIN_BUILD_FACTOR, MAX_BUILD_FACTOR)?),
        };

        // locked.traits
        let trait_bounds = known_trait_bounds(sex_enum);
        let mut traits = BTreeMap::new();
        if let Some(tv) = lv.get("traits") {
            let tobj = tv
                .as_object()
                .ok_or_else(|| DnaError::new("locked.traits", "wrong_type", "'locked.traits' must be an object"))?;
            for (k, v) in tobj {
                let path = format!("locked.traits.{k}");
                let &(lo, hi) = trait_bounds.get(k).ok_or_else(|| {
                    let known: Vec<&str> = trait_bounds.keys().map(String::as_str).collect();
                    DnaError::new(&path, "unknown_trait", format!("unknown corpus trait '{k}' (known: {})", known.join(", ")))
                })?;
                traits.insert(k.clone(), finite_in(v, &path, lo, hi)?);
            }
        }

        // locked.body_overrides
        let body_bounds = body_override_bounds();
        let mut body_overrides = BTreeMap::new();
        if let Some(bv) = lv.get("body_overrides") {
            let bobj = bv
                .as_object()
                .ok_or_else(|| DnaError::new("locked.body_overrides", "wrong_type", "'locked.body_overrides' must be an object"))?;
            for (k, v) in bobj {
                let path = format!("locked.body_overrides.{k}");
                let &(lo, hi, _) = body_bounds.get(k).ok_or_else(|| {
                    let known: Vec<&str> = body_bounds.keys().map(String::as_str).collect();
                    DnaError::new(&path, "unknown_override", format!("unknown body override '{k}' (known: {})", known.join(", ")))
                })?;
                body_overrides.insert(k.clone(), finite_in(v, &path, lo, hi)?);
            }
        }

        // locked.face_overrides (6 head macro shorthands + all 36 facies::Face::table() fine knobs)
        let face_bounds = face_override_bounds(sex_enum, &style);
        let mut face_overrides = BTreeMap::new();
        if let Some(fv) = lv.get("face_overrides") {
            let fobj = fv
                .as_object()
                .ok_or_else(|| DnaError::new("locked.face_overrides", "wrong_type", "'locked.face_overrides' must be an object"))?;
            for (k, v) in fobj {
                let path = format!("locked.face_overrides.{k}");
                let &(lo, hi, _) = face_bounds.get(k).ok_or_else(|| {
                    DnaError::new(
                        &path,
                        "unknown_override",
                        format!("unknown face override '{k}' (accepts the 6 head macros and 36 facies dotted knobs)"),
                    )
                })?;
                face_overrides.insert(k.clone(), finite_in(v, &path, lo, hi)?);
            }
        }

        // locked.pigment
        let pigment = match lv.get("pigment") {
            None | Some(Json::Null) => None,
            Some(pv) => {
                let pobj = pv
                    .as_object()
                    .ok_or_else(|| DnaError::new("locked.pigment", "wrong_type", "'locked.pigment' must be an object"))?;
                check_allowed_keys(pobj, "locked.pigment", &["skin", "iris"])?;
                let skin = match pv.get("skin") {
                    None | Some(Json::Null) => None,
                    Some(sv) => {
                        let s = sv.as_str().ok_or_else(|| {
                            DnaError::new("locked.pigment.skin", "wrong_type", "skin must be \"#rrggbb\" or a palette token string")
                        })?;
                        Some(normalize_pigment(s, "locked.pigment.skin")?)
                    }
                };
                let iris = match pv.get("iris") {
                    None | Some(Json::Null) => None,
                    Some(iv) => {
                        let s = iv.as_str().ok_or_else(|| {
                            DnaError::new("locked.pigment.iris", "wrong_type", "iris must be \"#rrggbb\" or a palette token string")
                        })?;
                        Some(normalize_pigment(s, "locked.pigment.iris")?)
                    }
                };
                if skin.is_none() && iris.is_none() {
                    None
                } else {
                    Some(DnaPigment { skin, iris })
                }
            }
        };

        Ok(CharacterDna {
            id,
            anchor_age_years,
            sex: sex_str.to_owned(),
            style,
            locked: DnaLocked { stature_m, build_factor, traits, body_overrides, face_overrides, pigment },
            tolerances,
            age_curve,
            mutable_slots,
            identity_hash,
        })
    }

    /// Canonical sorted-key, fixed-precision JSON bytes (excluding `identity_hash`) suitable for
    /// OS SHA-256 identity hashing in `crates/specula`.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut s = String::with_capacity(512);
        s.push('{');
        // Keys in strictly sorted ASCII order:
        // age_curve, anchor_age_years, format, id, locked, mutable_slots, sex, style, tolerances
        s.push_str("\"age_curve\":");
        push_json_str(&mut s, self.age_curve.name());
        s.push_str(",\"anchor_age_years\":");
        s.push_str(&fmt_canon_num(self.anchor_age_years));
        s.push_str(",\"format\":");
        push_json_str(&mut s, DNA_FORMAT);
        s.push_str(",\"id\":");
        push_json_str(&mut s, &self.id);

        // locked: body_overrides, [build_factor], face_overrides, [pigment], stature_m, traits
        s.push_str(",\"locked\":{");
        s.push_str("\"body_overrides\":");
        push_num_map(&mut s, &self.locked.body_overrides);
        if let Some(bf) = self.locked.build_factor {
            s.push_str(",\"build_factor\":");
            s.push_str(&fmt_canon_num(bf));
        }
        s.push_str(",\"face_overrides\":");
        push_num_map(&mut s, &self.locked.face_overrides);
        if let Some(pig) = self.locked.pigment.as_ref().filter(|p| !p.is_empty()) {
            s.push_str(",\"pigment\":{");
            let mut first = true;
            if let Some(iris) = &pig.iris {
                s.push_str("\"iris\":");
                push_json_str(&mut s, &iris.to_ascii_lowercase());
                first = false;
            }
            if let Some(skin) = &pig.skin {
                if !first {
                    s.push(',');
                }
                s.push_str("\"skin\":");
                push_json_str(&mut s, &skin.to_ascii_lowercase());
            }
            s.push('}');
        }
        s.push_str(",\"stature_m\":");
        s.push_str(&fmt_canon_num(self.locked.stature_m));
        s.push_str(",\"traits\":");
        push_num_map(&mut s, &self.locked.traits);
        s.push('}');

        // mutable_slots (canonical sorted unique)
        let slots: BTreeSet<&str> = self.mutable_slots.iter().map(String::as_str).collect();
        s.push_str(",\"mutable_slots\":[");
        for (i, slot) in slots.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            push_json_str(&mut s, slot);
        }
        s.push(']');

        s.push_str(",\"sex\":");
        push_json_str(&mut s, &self.sex);
        s.push_str(",\"style\":");
        push_json_str(&mut s, &self.style);

        s.push_str(",\"tolerances\":{\"color_delta_e\":");
        s.push_str(&fmt_canon_num(self.tolerances.color_delta_e));
        s.push_str(",\"ratio_abs\":");
        s.push_str(&fmt_canon_num(self.tolerances.ratio_abs));
        s.push_str("}}");
        s.into_bytes()
    }

    /// Serializes this DNA to a JSON object (including `identity_hash` when set).
    pub fn to_json(&self) -> Json {
        let mut locked = vec![("stature_m", Json::from(quantize6(self.locked.stature_m)))];
        if let Some(bf) = self.locked.build_factor {
            locked.push(("build_factor", Json::from(quantize6(bf))));
        }
        if !self.locked.traits.is_empty() {
            locked.push((
                "traits",
                Json::obj(self.locked.traits.iter().map(|(k, v)| (k.clone(), Json::from(quantize6(*v))))),
            ));
        }
        if !self.locked.body_overrides.is_empty() {
            locked.push((
                "body_overrides",
                Json::obj(self.locked.body_overrides.iter().map(|(k, v)| (k.clone(), Json::from(quantize6(*v))))),
            ));
        }
        if !self.locked.face_overrides.is_empty() {
            locked.push((
                "face_overrides",
                Json::obj(self.locked.face_overrides.iter().map(|(k, v)| (k.clone(), Json::from(quantize6(*v))))),
            ));
        }
        if let Some(pig) = self.locked.pigment.as_ref().filter(|p| !p.is_empty()) {
            let mut pfields = Vec::new();
            if let Some(skin) = &pig.skin {
                pfields.push(("skin", Json::from(skin.as_str())));
            }
            if let Some(iris) = &pig.iris {
                pfields.push(("iris", Json::from(iris.as_str())));
            }
            locked.push(("pigment", Json::obj(pfields)));
        }

        let mut top = vec![
            ("format", Json::from(DNA_FORMAT)),
            ("id", Json::from(self.id.as_str())),
            ("anchor_age_years", Json::from(quantize6(self.anchor_age_years))),
            ("sex", Json::from(self.sex.as_str())),
            ("style", Json::from(self.style.as_str())),
            ("locked", Json::obj(locked)),
            (
                "tolerances",
                Json::obj([
                    ("ratio_abs", Json::from(quantize6(self.tolerances.ratio_abs))),
                    ("color_delta_e", Json::from(quantize6(self.tolerances.color_delta_e))),
                ]),
            ),
            ("age_curve", Json::from(self.age_curve.name())),
            ("mutable_slots", Json::arr(self.mutable_slots.iter().map(|s| Json::from(s.as_str())))),
        ];
        if let Some(h) = &self.identity_hash {
            top.push(("identity_hash", Json::from(h.as_str())));
        }
        Json::obj(top)
    }

    /// Projects this DNA's locked stature and `head_scale` to `target_age_years`.
    pub fn project_age(&self, target_age_years: f64) -> AgeProjection {
        let anchor = if self.anchor_age_years.is_finite() {
            self.anchor_age_years.clamp(MIN_AGE_YEARS, MAX_AGE_YEARS)
        } else {
            30.0
        };
        let clamped_target = if target_age_years.is_finite() {
            target_age_years.clamp(MIN_AGE_YEARS, MAX_AGE_YEARS)
        } else {
            anchor
        };
        let base_stature = if self.locked.stature_m.is_finite() {
            self.locked.stature_m
        } else {
            1.65
        };
        let (target_band, t_stat, t_head) = age_proportion_factors(&self.sex, clamped_target);
        if self.age_curve == AgeCurve::Fixed {
            return AgeProjection {
                band: target_band,
                anchor_age_years: anchor,
                target_age_years: clamped_target,
                stature_scale: 1.0,
                head_scale: 1.0,
                expected_stature_m: base_stature,
            };
        }
        let (_, a_stat, a_head) = age_proportion_factors(&self.sex, anchor);
        let stature_scale = if a_stat > 1e-6 { t_stat / a_stat } else { 1.0 };
        let head_scale = if a_head > 1e-6 { t_head / a_head } else { 1.0 };
        AgeProjection {
            band: target_band,
            anchor_age_years: anchor,
            target_age_years: clamped_target,
            stature_scale,
            head_scale,
            expected_stature_m: base_stature * stature_scale,
        }
    }

    /// Stamps a starter [`CharacterDna`] from a character recipe JSON containing a `homo_body`
    /// (or `homo_head`) part — used by `exemplar_take { create_dna }`.
    pub fn from_recipe_json(id: &str, recipe_text: &str, build_factor: Option<f64>) -> Result<CharacterDna, DnaError> {
        if !valid_id(id) {
            return Err(DnaError::new(
                "id",
                "invalid_id",
                format!("'id' must be 1..={MAX_ID_LEN} lowercase ASCII chars starting with a letter (a-z, 0-9, _, -)"),
            ));
        }
        let doc = Json::parse(recipe_text).map_err(|e| DnaError {
            code: "json",
            path: String::new(),
            message: e.message,
            offset: Some(e.offset),
        })?;
        let parts = doc
            .get("parts")
            .and_then(Json::as_array)
            .ok_or_else(|| DnaError::new("parts", "missing_field", "recipe has no 'parts' array"))?;
        let shape = parts
            .iter()
            .filter_map(|p| p.get("shape"))
            .find(|s| matches!(s.get("op").and_then(Json::as_str), Some("homo_body" | "homo_head")))
            .ok_or_else(|| DnaError::new("parts", "no_human_part", "recipe has no homo_body or homo_head part"))?;

        let sex_str = shape.get("sex").and_then(Json::as_str).unwrap_or("female");
        let sex_enum = parse_sex(sex_str).ok_or_else(|| {
            DnaError::new("sex", "unknown_value", format!("unsupported sex '{sex_str}'"))
        })?;
        let style = match shape.get("style").and_then(Json::as_str) {
            Some("anime") => "anime".to_owned(),
            _ => "realistic".to_owned(),
        };
        let anchor_age_years = shape
            .get("age")
            .and_then(Json::as_f64)
            .filter(|x| x.is_finite())
            .unwrap_or(30.0)
            .clamp(MIN_AGE_YEARS, MAX_AGE_YEARS);
        let default_stature = if sex_enum == Sex::Male { 1.756 } else { 1.628 };
        let stature_m = shape
            .get("stature")
            .and_then(Json::as_f64)
            .filter(|x| x.is_finite())
            .unwrap_or(default_stature)
            .clamp(MIN_STATURE_M, MAX_STATURE_M);
        let checked_build_factor = match build_factor {
            Some(b) if !b.is_finite() => {
                return Err(DnaError::new(
                    "locked.build_factor",
                    "out_of_range",
                    format!("'locked.build_factor' value {b} must be finite"),
                ));
            }
            Some(b) => Some(quantize6(b.clamp(MIN_BUILD_FACTOR, MAX_BUILD_FACTOR))),
            None => None,
        };

        let trait_bounds = known_trait_bounds(sex_enum);
        let mut traits = BTreeMap::new();
        if let Some(tobj) = shape.get("traits").and_then(Json::as_object) {
            for (k, v) in tobj {
                if let (Some(&(lo, hi)), Some(val)) = (trait_bounds.get(k), v.as_f64()) {
                    if val.is_finite() {
                        traits.insert(k.clone(), quantize6(val.clamp(lo, hi)));
                    }
                }
            }
        }

        let body_bounds = body_override_bounds();
        let face_bounds = face_override_bounds(sex_enum, &style);
        let mut body_overrides = BTreeMap::new();
        let mut face_overrides = BTreeMap::new();
        if let Some(oobj) = shape.get("overrides").and_then(Json::as_object) {
            for (k, v) in oobj {
                let Some(val) = v.as_f64().filter(|x| x.is_finite()) else { continue };
                if let Some(&(lo, hi, _)) = body_bounds.get(k) {
                    body_overrides.insert(k.clone(), quantize6(val.clamp(lo, hi)));
                } else if let Some(&(lo, hi, _)) = face_bounds.get(k) {
                    face_overrides.insert(k.clone(), quantize6(val.clamp(lo, hi)));
                }
            }
        }

        let pigment = shape.get("colors").and_then(Json::as_object).and_then(|cobj| {
            let pick = |key: &str| {
                cobj.iter()
                    .find(|(k, _)| k == key)
                    .and_then(|(_, v)| v.as_str())
                    .and_then(|s| normalize_pigment(s, key).ok())
            };
            let skin = pick("skin");
            let iris = pick("iris");
            if skin.is_none() && iris.is_none() {
                None
            } else {
                Some(DnaPigment { skin, iris })
            }
        });

        Ok(CharacterDna {
            id: id.to_owned(),
            anchor_age_years: quantize6(anchor_age_years),
            sex: sex_str.to_owned(),
            style,
            locked: DnaLocked {
                stature_m: quantize6(stature_m),
                build_factor: checked_build_factor,
                traits,
                body_overrides,
                face_overrides,
                pigment,
            },
            tolerances: DnaTolerances::default(),
            age_curve: AgeCurve::AnsurCanonical,
            mutable_slots: DEFAULT_MUTABLE_SLOTS.iter().map(|s| (*s).to_owned()).collect(),
            identity_hash: None,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Pure dmath Oklab ΔE (SIMULATION-clean: zero libm calls)

fn srgb_to_linear_dmath(c: f32) -> f64 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        f64::from(x) / 12.92
    } else {
        f64::from(dmath::pow((x + 0.055) / 1.055, 2.4))
    }
}

fn cbrt_dmath(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let neg = x < 0.0;
    let a = if neg { -x } else { x };
    // Initial guess from dmath::pow in f32, followed by 3 Newton-Raphson steps in f64 (full 53-bit precision).
    let mut y = f64::from(dmath::pow(a as f32, 1.0 / 3.0));
    if y <= 0.0 || !y.is_finite() {
        y = 1.0;
    }
    for _ in 0..3 {
        y = (2.0 * y + a / (y * y)) / 3.0;
    }
    if neg { -y } else { y }
}

fn oklab_dmath(c: [f32; 3]) -> [f64; 3] {
    let r = srgb_to_linear_dmath(c[0]);
    let g = srgb_to_linear_dmath(c[1]);
    let b = srgb_to_linear_dmath(c[2]);
    let l = cbrt_dmath(0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b);
    let m = cbrt_dmath(0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b);
    let s = cbrt_dmath(0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b);
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

/// Deterministic Oklab Euclidean distance (`ΔE`) computed exclusively with `specula_core::dmath`.
pub fn delta_e_dmath(a: [f32; 3], b: [f32; 3]) -> f64 {
    let p = oklab_dmath(a);
    let q = oklab_dmath(b);
    let dl = p[0] - q[0];
    let da = p[1] - q[1];
    let db = p[2] - q[2];
    (dl * dl + da * da + db * db).sqrt()
}

// ---------------------------------------------------------------------------------------------
// DNA verification checks

/// Checks `facts` against `dna`, emitting the 4 registered DNA findings:
/// `dna_identity_hash`, `dna_body_proportions`, `dna_face_proportions`, and `dna_pigment`.
///
/// - `computed_hash`: 64-hex lowercase OS SHA-256 of `dna.canonical_bytes()`, computed by the caller.
/// - `resolve_color`: resolves a recipe colour string (hex or style palette name) to sRGB `0..1`.
pub fn check(
    facts: &AssetFacts,
    dna: &CharacterDna,
    computed_hash: Option<&str>,
    resolve_color: &dyn Fn(&str) -> Option<[f32; 3]>,
) -> Vec<Finding> {
    let s = facts.subject.as_str();
    let rule = |field: &str| format!("characters/{}.dna.json {field}", dna.id);
    let mut out = Vec::with_capacity(4);

    // 1. dna_identity_hash
    let id_mismatch = facts.dna_id.as_deref().is_some_and(|bound| bound != dna.id);
    let hash_mismatch = match (&dna.identity_hash, computed_hash) {
        (Some(expected), Some(actual)) => !expected.eq_ignore_ascii_case(actual),
        (Some(_), None) => true,
        (None, _) => false,
    };
    let hash_broken = id_mismatch || hash_mismatch;
    let hash_msg = if id_mismatch {
        format!(
            "recipe binds dna '{}' but was checked against '{}'",
            facts.dna_id.as_deref().unwrap_or(""),
            dna.id
        )
    } else if hash_mismatch {
        match (&dna.identity_hash, computed_hash) {
            (Some(exp), Some(act)) => {
                format!("DNA identity_hash mismatch: file declares {exp}, canonical bytes hash to {act}")
            }
            _ => "DNA identity_hash could not be verified (no OS SHA-256 digest available)".to_owned(),
        }
    } else {
        format!("DNA '{}' identity verified", dna.id)
    };
    let mut hash_detail = vec![("dna_id", Json::from(dna.id.as_str()))];
    if let Some(exp) = &dna.identity_hash {
        hash_detail.push(("expected_hash", Json::from(exp.as_str())));
    }
    if let Some(act) = computed_hash {
        hash_detail.push(("computed_hash", Json::from(act)));
    }
    out.push(
        Finding::flag(
            "dna_identity_hash",
            s,
            hash_broken,
            rule("identity_hash"),
            hash_msg,
            "recompute identity_hash from canonical_bytes or restore the locked .dna.json".to_owned(),
        )
        .with_detail(Json::obj(hash_detail)),
    );

    let raw_tol = dna.tolerances.ratio_abs;
    let tol_valid = raw_tol.is_finite() && raw_tol >= 0.0;
    let tol = if tol_valid { raw_tol } else { 0.0 };
    let fail_drift = tol + 1.0;
    let Some(anatomy) = &facts.anatomy else {
        out.push(Finding::flag(
            "dna_body_proportions",
            s,
            true,
            rule("locked"),
            "no anatomy facts on this asset: a recipe bound to Character DNA must contain a homo_body or homo_head part".to_owned(),
            "build the character with homo_body / homo_head or remove the \"dna\" binding".to_owned(),
        ));
        out.push(Finding::flag(
            "dna_face_proportions",
            s,
            true,
            rule("locked.face_overrides"),
            "no anatomy facts on this asset to verify face overrides".to_owned(),
            "build the character with homo_body / homo_head or remove the \"dna\" binding".to_owned(),
        ));
        out.push(check_pigment(facts, dna, resolve_color, &rule("locked.pigment")));
        return out;
    };

    // 2. dna_body_proportions
    let target_age = anatomy.age_years.map_or(dna.anchor_age_years, f64::from);
    let proj = dna.project_age(target_age);
    let mut body_drifts: Vec<(String, f64, f64, f64)> = Vec::new();
    let mut worst_body_drift = 0.0f64;
    let mut mismatch_notes: Vec<String> = Vec::new();

    if !tol_valid {
        mismatch_notes.push("DNA tolerances.ratio_abs is non-finite or negative".to_owned());
        worst_body_drift = worst_body_drift.max(fail_drift);
    }
    if !dna.anchor_age_years.is_finite() || !target_age.is_finite() {
        mismatch_notes.push("age_years is non-finite".to_owned());
        worst_body_drift = worst_body_drift.max(fail_drift);
    }
    if !dna.locked.stature_m.is_finite() {
        mismatch_notes.push("DNA locked.stature_m is non-finite".to_owned());
        worst_body_drift = worst_body_drift.max(fail_drift);
    }

    if let Some(sex) = &anatomy.sex {
        if sex != &dna.sex {
            mismatch_notes.push(format!("sex '{sex}' != DNA '{}'", dna.sex));
            worst_body_drift = worst_body_drift.max(fail_drift);
        }
    }
    if let Some(st) = &anatomy.style_mode {
        if st != &dna.style {
            mismatch_notes.push(format!("style '{st}' != DNA '{}'", dna.style));
            worst_body_drift = worst_body_drift.max(fail_drift);
        }
    }
    if let Some(actual_stature) = anatomy.stature_m.map(f64::from) {
        let exp = proj.expected_stature_m.max(1e-4);
        if !actual_stature.is_finite() || !exp.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push(("stature_m".to_owned(), actual_stature, exp, fail_drift));
        } else {
            let rel_drift = (actual_stature - exp).abs() / exp;
            worst_body_drift = worst_body_drift.max(rel_drift);
            if rel_drift > tol + 1e-9 {
                body_drifts.push(("stature_m".to_owned(), actual_stature, exp, rel_drift));
            }
        }
    }
    if let Some(locked_bf) = dna.locked.build_factor {
        if !locked_bf.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push(("build_factor".to_owned(), locked_bf, locked_bf, fail_drift));
        } else if let Some(actual_bf) = anatomy.build_factor.map(f64::from) {
            if !actual_bf.is_finite() {
                worst_body_drift = worst_body_drift.max(fail_drift);
                body_drifts.push(("build_factor".to_owned(), actual_bf, locked_bf, fail_drift));
            } else {
                let drift = (actual_bf - locked_bf).abs();
                worst_body_drift = worst_body_drift.max(drift);
                if drift > tol + 1e-9 {
                    body_drifts.push(("build_factor".to_owned(), actual_bf, locked_bf, drift));
                }
            }
        }
    }
    let body_bounds = body_override_bounds();
    for (k, &locked_v) in &dna.locked.body_overrides {
        let expected = if k == "head_scale" { locked_v * proj.head_scale } else { locked_v };
        let def = body_bounds.get(k).map_or(1.0, |&(_, _, d)| d);
        let actual = anatomy.overrides.get(k).map_or(def, |v| f64::from(*v));
        if !actual.is_finite() || !expected.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push((format!("body_overrides.{k}"), actual, expected, fail_drift));
        } else {
            let drift = (actual - expected).abs();
            worst_body_drift = worst_body_drift.max(drift);
            if drift > tol + 1e-9 {
                body_drifts.push((format!("body_overrides.{k}"), actual, expected, drift));
            }
        }
    }
    // Check projected `head_scale` even when omitted from `dna.locked.body_overrides`.
    if !dna.locked.body_overrides.contains_key("head_scale") {
        let expected = proj.head_scale;
        let actual = anatomy.overrides.get("head_scale").map_or(1.0, |v| f64::from(*v));
        if !actual.is_finite() || !expected.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push(("body_overrides.head_scale".to_owned(), actual, expected, fail_drift));
        } else {
            let drift = (actual - expected).abs();
            worst_body_drift = worst_body_drift.max(drift);
            if drift > tol + 1e-9 {
                body_drifts.push(("body_overrides.head_scale".to_owned(), actual, expected, drift));
            }
        }
    }
    // Inspect unlisted body overrides present in anatomy against their canonical defaults.
    for (k, &actual_f32) in &anatomy.overrides {
        if k == "head_scale" || dna.locked.body_overrides.contains_key(k) {
            continue;
        }
        let Some(&(_, _, default_v)) = body_bounds.get(k) else { continue };
        let actual = f64::from(actual_f32);
        if !actual.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push((format!("body_overrides.{k}"), actual, default_v, fail_drift));
        } else {
            let drift = (actual - default_v).abs();
            worst_body_drift = worst_body_drift.max(drift);
            if drift > tol + 1e-9 {
                body_drifts.push((format!("body_overrides.{k}"), actual, default_v, drift));
            }
        }
    }
    for (k, &locked_v) in &dna.locked.traits {
        let actual = anatomy.traits.get(k).map_or(0.0, |v| f64::from(*v));
        if !actual.is_finite() || !locked_v.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push((format!("traits.{k}"), actual, locked_v, fail_drift));
        } else {
            let drift = (actual - locked_v).abs();
            worst_body_drift = worst_body_drift.max(drift);
            if drift > tol + 1e-9 {
                body_drifts.push((format!("traits.{k}"), actual, locked_v, drift));
            }
        }
    }
    // Inspect unlisted traits present in anatomy against canonical default 0.0 (excluding mutable `age`).
    for (k, &actual_f32) in &anatomy.traits {
        if k == "age" || dna.locked.traits.contains_key(k) {
            continue;
        }
        let actual = f64::from(actual_f32);
        if !actual.is_finite() {
            worst_body_drift = worst_body_drift.max(fail_drift);
            body_drifts.push((format!("traits.{k}"), actual, 0.0, fail_drift));
        } else {
            let drift = actual.abs();
            worst_body_drift = worst_body_drift.max(drift);
            if drift > tol + 1e-9 {
                body_drifts.push((format!("traits.{k}"), actual, 0.0, drift));
            }
        }
    }
    let body_msg = if !mismatch_notes.is_empty() {
        format!("body identity mismatch: {}", mismatch_notes.join("; "))
    } else if !body_drifts.is_empty() {
        let listed: Vec<String> = body_drifts
            .iter()
            .take(5)
            .map(|(k, a, e, d)| format!("{k} {a:.4} vs expected {e:.4} (drift {d:.4})"))
            .collect();
        format!(
            "body proportions drifted past tolerance {tol:.4} at age {:.1} ({}): {}",
            proj.target_age_years,
            proj.band.name(),
            listed.join("; ")
        )
    } else {
        format!(
            "body proportions match DNA '{}' at age {:.1} ({})",
            dna.id,
            proj.target_age_years,
            proj.band.name()
        )
    };
    let body_detail = Json::obj([
        ("age_band", Json::from(proj.band.name())),
        ("target_age_years", Json::from(quantize6(proj.target_age_years))),
        ("expected_stature_m", Json::from(quantize6(proj.expected_stature_m))),
        ("stature_scale", Json::from(quantize6(proj.stature_scale))),
        ("head_scale", Json::from(quantize6(proj.head_scale))),
        (
            "drifts",
            Json::arr(body_drifts.iter().take(12).map(|(k, a, e, d)| {
                Json::obj([
                    ("field", Json::from(k.as_str())),
                    ("actual", Json::from(quantize6(*a))),
                    ("expected", Json::from(quantize6(*e))),
                    ("drift", Json::from(quantize6(*d))),
                ])
            })),
        ),
    ]);
    out.push(
        Finding::measure(
            "dna_body_proportions",
            s,
            worst_body_drift,
            tol,
            Bound::Max,
            "ratio",
            rule("locked"),
            body_msg,
            "restore locked stature, traits and body_overrides from the character's .dna.json".to_owned(),
        )
        .with_detail(body_detail),
    );

    // 3. dna_face_proportions (6 head macros + all 36 fine facies knobs, normalized by knob span)
    let sex_enum = parse_sex(&dna.sex).unwrap_or(Sex::Female);
    let face_bounds = face_override_bounds(sex_enum, &dna.style);
    let mut face_drifts: Vec<(String, f64, f64, f64)> = Vec::new();
    let mut worst_face_drift = if tol_valid { 0.0f64 } else { fail_drift };
    for (k, &locked_v) in &dna.locked.face_overrides {
        let (span, default_v) = face_bounds
            .get(k)
            .map_or((1.0, 1.0), |&(lo, hi, d)| ((hi - lo).max(1e-6), d));
        let actual = anatomy.overrides.get(k).map_or(default_v, |v| f64::from(*v));
        if !actual.is_finite() || !locked_v.is_finite() {
            worst_face_drift = worst_face_drift.max(fail_drift);
            face_drifts.push((k.clone(), actual, locked_v, fail_drift));
        } else {
            let drift = (actual - locked_v).abs() / span;
            worst_face_drift = worst_face_drift.max(drift);
            if drift > tol + 1e-9 {
                face_drifts.push((k.clone(), actual, locked_v, drift));
            }
        }
    }
    // Inspect unlisted face overrides present in anatomy against their canonical defaults.
    for (k, &actual_f32) in &anatomy.overrides {
        if dna.locked.face_overrides.contains_key(k) {
            continue;
        }
        let Some(&(lo, hi, default_v)) = face_bounds.get(k) else { continue };
        let span = (hi - lo).max(1e-6);
        let actual = f64::from(actual_f32);
        if !actual.is_finite() {
            worst_face_drift = worst_face_drift.max(fail_drift);
            face_drifts.push((k.clone(), actual, default_v, fail_drift));
        } else {
            let drift = (actual - default_v).abs() / span;
            worst_face_drift = worst_face_drift.max(drift);
            if drift > tol + 1e-9 {
                face_drifts.push((k.clone(), actual, default_v, drift));
            }
        }
    }
    let face_msg = if face_drifts.is_empty() {
        format!("all {} locked face overrides match DNA '{}'", dna.locked.face_overrides.len(), dna.id)
    } else {
        let listed: Vec<String> = face_drifts
            .iter()
            .take(5)
            .map(|(k, a, e, d)| format!("{k} {a:.4} vs {e:.4} (drift {d:.4})"))
            .collect();
        format!("face proportions drifted past tolerance {tol:.4}: {}", listed.join("; "))
    };
    let face_detail = Json::obj([
        ("checked_knobs", Json::from(dna.locked.face_overrides.len())),
        (
            "drifts",
            Json::arr(face_drifts.iter().take(12).map(|(k, a, e, d)| {
                Json::obj([
                    ("knob", Json::from(k.as_str())),
                    ("actual", Json::from(quantize6(*a))),
                    ("expected", Json::from(quantize6(*e))),
                    ("drift", Json::from(quantize6(*d))),
                ])
            })),
        ),
    ]);
    out.push(
        Finding::measure(
            "dna_face_proportions",
            s,
            worst_face_drift,
            tol,
            Bound::Max,
            "ratio",
            rule("locked.face_overrides"),
            face_msg,
            "restore locked facial overrides from the character's .dna.json".to_owned(),
        )
        .with_detail(face_detail),
    );

    // 4. dna_pigment
    out.push(check_pigment(facts, dna, resolve_color, &rule("locked.pigment")));

    out
}

/// Resolves a recipe colour string (`#rrggbb`, `style.json` palette name, material name, or
/// role name) against `style` for [`check`]'s `dna_pigment` verification.
pub fn resolve_style_color(style: &specula_model::Style, name: &str) -> Option<[f32; 3]> {
    parse_hex(name).or_else(|| style.color_for("", name).map(|c| [c[0], c[1], c[2]]))
}

fn check_pigment(
    facts: &AssetFacts,
    dna: &CharacterDna,
    resolve_color: &dyn Fn(&str) -> Option<[f32; 3]>,
    rule: &str,
) -> Finding {
    let s = facts.subject.as_str();
    let raw_tol = dna.tolerances.color_delta_e;
    let tol_valid = raw_tol.is_finite() && raw_tol >= 0.0;
    let tol = if tol_valid { raw_tol } else { 0.0 };
    let fail_de = tol + 1.0;
    let Some(locked_pigment) = dna.locked.pigment.as_ref().filter(|p| !p.is_empty()) else {
        return Finding::measure(
            "dna_pigment",
            s,
            if tol_valid { 0.0 } else { fail_de },
            tol,
            Bound::Max,
            "delta_e",
            rule.to_owned(),
            if tol_valid {
                "DNA locks no pigment colours".to_owned()
            } else {
                "DNA tolerances.color_delta_e is non-finite or negative".to_owned()
            },
            String::new(),
        );
    };

    let mut worst = if tol_valid { 0.0f64 } else { fail_de };
    let mut rows = Vec::new();
    let mut missing = Vec::new();
    let mut unresolved = Vec::new();
    let slots = [
        ("skin", locked_pigment.skin.as_deref(), facts.recipe_pigment.skin.as_deref()),
        ("iris", locked_pigment.iris.as_deref(), facts.recipe_pigment.iris.as_deref()),
    ];
    for (slot, want_opt, got_opt) in slots {
        let Some(want_raw) = want_opt else { continue };
        let want_rgb = parse_hex(want_raw).or_else(|| resolve_color(want_raw));
        let Some(want_rgb) = want_rgb else {
            worst = worst.max(fail_de);
            unresolved.push(format!("locked {slot}='{want_raw}'"));
            rows.push(Json::obj([
                ("slot", Json::from(slot)),
                ("expected", Json::from(want_raw)),
                ("actual", got_opt.map_or(Json::Null, Json::from)),
                ("delta_e", Json::from(quantize6(fail_de))),
            ]));
            continue;
        };
        let got_rgb = got_opt.and_then(|g| parse_hex(g).or_else(|| resolve_color(g)));
        match got_rgb {
            Some(rgb) => {
                let raw_de = if want_rgb.iter().all(|c| c.is_finite()) && rgb.iter().all(|c| c.is_finite()) {
                    delta_e_dmath(want_rgb, rgb)
                } else {
                    fail_de
                };
                let de = if raw_de.is_finite() { raw_de } else { fail_de };
                worst = worst.max(de);
                rows.push(Json::obj([
                    ("slot", Json::from(slot)),
                    ("expected", Json::from(want_raw)),
                    ("actual", Json::from(got_opt.unwrap_or(""))),
                    ("delta_e", Json::from(quantize6(de))),
                ]));
            }
            None => {
                worst = worst.max(fail_de);
                let actual_val = match got_opt {
                    Some(raw) => {
                        unresolved.push(format!("{slot}='{raw}'"));
                        Json::from(raw)
                    }
                    None => {
                        missing.push(slot);
                        Json::Null
                    }
                };
                rows.push(Json::obj([
                    ("slot", Json::from(slot)),
                    ("expected", Json::from(want_raw)),
                    ("actual", actual_val),
                    ("delta_e", Json::from(quantize6(fail_de))),
                ]));
            }
        }
    }
    let msg = if !missing.is_empty() && !unresolved.is_empty() {
        format!(
            "locked pigment missing ({}) and unresolved against style.json palette ({})",
            missing.join(", "),
            unresolved.join(", ")
        )
    } else if !missing.is_empty() {
        format!("locked pigment missing in recipe colors: {}", missing.join(", "))
    } else if !unresolved.is_empty() {
        format!("locked pigment colour name not found in active style.json palette: {}", unresolved.join(", "))
    } else if worst > tol + 1e-9 {
        format!("pigment drifted by ΔE {worst:.4} (Oklab), tolerance {tol:.4}")
    } else {
        format!("locked pigments match DNA '{}' (max ΔE {worst:.4})", dna.id)
    };
    Finding::measure(
        "dna_pigment",
        s,
        worst,
        tol,
        Bound::Max,
        "delta_e",
        rule.to_owned(),
        msg,
        "set homo_body/homo_head colors.skin and colors.iris to match locked.pigment in the character's .dna.json".to_owned(),
    )
    .with_detail(Json::obj([("slots", Json::Arr(rows))]))
}

/// Returns the sorted list of all 36 fine `facies` override knob names (for tooling & tests).
pub fn fine_face_knob_names() -> Vec<String> {
    let mut names: Vec<String> = knobs::face_knobs(Sex::Female)
        .into_iter()
        .filter_map(|k| k.path.strip_prefix("overrides.").map(str::to_owned))
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_model::{build, AnatomyFacts, BuildParams, Style};

    fn sample_dna_json() -> &'static str {
        r##"{
            "format": "specula.character_dna.v1",
            "id": "elena_v1",
            "anchor_age_years": 28,
            "sex": "female",
            "style": "realistic",
            "locked": {
                "stature_m": 1.66,
                "build_factor": 0.95,
                "traits": { "shoulders": -0.3, "legs": 0.4 },
                "body_overrides": { "head_scale": 1.0, "leg_scale": 1.02 },
                "face_overrides": {
                    "eye_scale": 1.05,
                    "jaw_narrow": 0.94,
                    "mouth.breadth": 0.048,
                    "nose.projection": 0.019
                },
                "pigment": { "skin": "#D4A484", "iris": "#4B6982" }
            },
            "tolerances": { "ratio_abs": 0.02, "color_delta_e": 0.03 },
            "age_curve": "ansur_canonical",
            "mutable_slots": ["outfit", "age", "hair", "expression", "lip_color", "props"]
        }"##
    }

    #[test]
    fn parse_canonical_bytes_is_order_independent_and_excludes_identity_hash() {
        let a = CharacterDna::parse(sample_dna_json()).unwrap();
        assert_eq!(a.id, "elena_v1");
        assert_eq!(a.locked.pigment.as_ref().and_then(|p| p.skin.as_deref()), Some("#d4a484"));

        // Reordered keys, different mutable_slots order, and explicit identity_hash must produce
        // byte-for-byte identical canonical_bytes().
        let reordered = r##"{
            "identity_hash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "mutable_slots": ["props", "outfit", "lip_color", "hair", "expression", "age"],
            "style": "realistic",
            "sex": "female",
            "anchor_age_years": 28.0000000,
            "id": "elena_v1",
            "format": "specula.character_dna.v1",
            "locked": {
                "pigment": { "iris": "#4b6982", "skin": "#d4a484" },
                "face_overrides": {
                    "nose.projection": 0.019,
                    "mouth.breadth": 0.048,
                    "jaw_narrow": 0.94,
                    "eye_scale": 1.05
                },
                "body_overrides": { "leg_scale": 1.02, "head_scale": 1.0 },
                "traits": { "legs": 0.4, "shoulders": -0.3 },
                "build_factor": 0.95,
                "stature_m": 1.66
            }
        }"##;
        let b = CharacterDna::parse(reordered).unwrap();
        assert_eq!(a.canonical_bytes(), b.canonical_bytes());

        // Round-trip through to_json preserves canonical_bytes bit-for-bit.
        let rt = CharacterDna::parse(&a.to_json().to_pretty()).unwrap();
        assert_eq!(a.canonical_bytes(), rt.canonical_bytes());
    }

    #[test]
    fn parse_accepts_all_36_facies_knobs_and_rejects_bad_inputs() {
        let fine = fine_face_knob_names();
        assert_eq!(fine.len(), 36, "expected all 36 fine facies knobs, got {}", fine.len());

        // Build a DNA locking every single one of the 36 fine knobs at its default.
        let knobs = face_knobs(Sex::Female);
        let entries: Vec<String> = knobs
            .iter()
            .map(|k| format!("\"{}\": {}", k.path.strip_prefix("overrides.").unwrap(), quantize6(k.default)))
            .collect();
        let all36 = format!(
            r#"{{"format":"specula.character_dna.v1","id":"all36","anchor_age_years":30,"sex":"female","locked":{{"stature_m":1.65,"face_overrides":{{{}}}}}}}"#,
            entries.join(",")
        );
        let parsed = CharacterDna::parse(&all36).unwrap();
        assert_eq!(parsed.locked.face_overrides.len(), 36);

        // Rejections with structured error codes.
        for (bad, want_code) in [
            (r#"{"format":"v0","id":"a","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6}}"#, "unsupported_format"),
            (r#"{"format":"specula.character_dna.v1","id":"../evil","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6}}"#, "invalid_id"),
            (r#"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"other","locked":{"stature_m":1.6}}"#, "unknown_value"),
            (r#"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6,"face_overrides":{"bogus.knob":1.0}}}"#, "unknown_override"),
            (r##"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6,"pigment":{"skin":"#xyz"}}}"##, "invalid_color"),
            (r#"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6,"pigment":{"skin":"Bad_Caps"}}}"#, "invalid_color"),
            (r#"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6,"pigment":{"skin":"has space"}}}"#, "invalid_color"),
            (r#"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"female","locked":{"stature_m":1.6,"pigment":{"skin":""}}}"#, "invalid_color"),
            (r#"{"format":"specula.character_dna.v1","id":"a","anchor_age_years":30,"sex":"female","age_curve":"alien","locked":{"stature_m":1.6}}"#, "unknown_value"),
        ] {
            let err = CharacterDna::parse(bad).unwrap_err();
            assert_eq!(err.code, want_code, "{bad}: {err}");
        }
    }

    #[test]
    fn age_curve_invariants_across_child_teen_adult_elder() {
        let dna = CharacterDna::parse(sample_dna_json()).unwrap();
        // ANSUR II canonical adult band 17..=58 keeps stature_scale == 1.0 and head_scale == 1.0.
        for age in [17.0, 25.0, 28.0, 40.0, 58.0] {
            let p = dna.project_age(age);
            assert_eq!(p.band, AgeBand::Adult);
            assert!((p.stature_scale - 1.0).abs() < 1e-12, "age {age}: {p:?}");
            assert!((p.head_scale - 1.0).abs() < 1e-12, "age {age}: {p:?}");
        }
        // Child (age 6) is shorter with larger relative head_scale; teen (age 14) sits between child and adult.
        let child = dna.project_age(6.0);
        let teen = dna.project_age(14.0);
        let adult = dna.project_age(30.0);
        let elder = dna.project_age(80.0);
        assert_eq!((child.band, teen.band, adult.band, elder.band), (AgeBand::Child, AgeBand::Teen, AgeBand::Adult, AgeBand::Elder));
        assert!(child.expected_stature_m < teen.expected_stature_m && teen.expected_stature_m < adult.expected_stature_m);
        assert!(child.head_scale > teen.head_scale && teen.head_scale > adult.head_scale);
        // Elder shows gentle stature loss and subtle relative head_scale increase.
        assert!(elder.expected_stature_m < adult.expected_stature_m && elder.expected_stature_m > 0.94 * adult.expected_stature_m);
        assert!(elder.head_scale > 1.0 && elder.head_scale < 1.06);

        // Monotonic growth from age 2 to 17 for both sexes.
        for sex in ["female", "male"] {
            let mut prev_s = 0.0;
            let mut prev_h = 10.0;
            for age in 2..=17 {
                let (_, s, h) = age_proportion_factors(sex, f64::from(age));
                assert!(s >= prev_s - 1e-9, "{sex} age {age}: stature {s} < {prev_s}");
                assert!(h <= prev_h + 1e-9, "{sex} age {age}: head_scale {h} > {prev_h}");
                prev_s = s;
                prev_h = h;
            }
        }
    }

    #[test]
    fn dna_checks_pass_when_aligned_and_catch_drift() {
        let mut dna = CharacterDna::parse(sample_dna_json()).unwrap();
        let fake_hash = "a".repeat(64);
        dna.identity_hash = Some(fake_hash.clone());

        let mut anatomy = AnatomyFacts {
            kind: "homo_body".into(),
            sex: Some("female".into()),
            age_years: Some(28.0),
            style_mode: Some("realistic".into()),
            stature_m: Some(1.66),
            build_factor: Some(0.95),
            head_height_m: Some(0.22),
            heads_in_stature: Some(7.55),
            eye_radius_m: Some(0.012),
            eye_opening_m: Some(0.029),
            eye_height_m: Some(0.010),
            eye_to_head_ratio: Some(0.19),
            eye_height_ratio: Some(0.35),
            iris_ratio: Some(0.41),
            traits: BTreeMap::from([("shoulders".into(), -0.3), ("legs".into(), 0.4)]),
            overrides: BTreeMap::from([
                ("head_scale".into(), 1.0),
                ("leg_scale".into(), 1.02),
                ("eye_scale".into(), 1.05),
                ("jaw_narrow".into(), 0.94),
                ("mouth.breadth".into(), 0.048),
                ("nose.projection".into(), 0.019),
            ]),
            bone_ratios: BTreeMap::new(),
            dna_id: Some("elena_v1".into()),
        };

        let mut facts = AssetFacts {
            subject: "elena".into(),
            name: "elena".into(),
            dna_id: Some("elena_v1".into()),
            anatomy: Some(anatomy.clone()),
            recipe_pigment: DnaPigment { skin: Some("#d4a484".into()), iris: Some("#4b6982".into()) },
            ..AssetFacts::default()
        };

        let ok = check(&facts, &dna, Some(&fake_hash), &|_| None);
        assert_eq!(ok.len(), 4);
        assert!(ok.iter().all(|f| f.passed), "aligned DNA must pass: {ok:?}");

        // Drift stature, face knob, skin colour, and identity hash -> all 4 checks fail.
        anatomy.stature_m = Some(1.82);
        anatomy.overrides.insert("eye_scale".into(), 1.45);
        facts.anatomy = Some(anatomy);
        facts.recipe_pigment.skin = Some("#402818".into());
        let bad_hash = "b".repeat(64);
        let bad = check(&facts, &dna, Some(&bad_hash), &|_| None);
        let failed: Vec<&str> = bad.iter().filter(|f| f.is_error()).map(|f| f.check).collect();
        assert_eq!(failed, vec!["dna_identity_hash", "dna_body_proportions", "dna_face_proportions", "dna_pigment"]);
    }

    #[test]
    fn from_recipe_json_stamps_valid_dna_that_matches_built_model() {
        let style = Style::parse(r##"{"materials":{"skin":{"color":"#d4a484"}}}"##).unwrap();
        let recipe = r##"{
            "recipe": 1,
            "name": "heroine",
            "category": "character",
            "parts": [{
                "name": "body",
                "material": "skin",
                "shape": {
                    "op": "homo_body",
                    "sex": "female",
                    "stature": 1.68,
                    "build": 0.0,
                    "age": 26,
                    "traits": { "shoulders": -0.2 },
                    "overrides": { "head_scale": 1.0, "eye_scale": 1.05, "mouth.breadth": 0.05 },
                    "colors": { "skin": "#d4a484", "iris": "#4b6982" }
                }
            }]
        }"##;
        let dna = CharacterDna::from_recipe_json("heroine", recipe, Some(1.0)).unwrap();
        let reparsed = CharacterDna::parse(&dna.to_json().to_pretty()).unwrap();
        assert_eq!(dna.canonical_bytes(), reparsed.canonical_bytes());
        assert_eq!(dna.locked.face_overrides.get("mouth.breadth"), Some(&0.05));
        assert_eq!(dna.locked.pigment.as_ref().and_then(|p| p.iris.as_deref()), Some("#4b6982"));

        let model = build(recipe, &BuildParams::new(&style)).unwrap();
        let info = crate::facts::RecipeInfo::parse(recipe);
        let facts = AssetFacts::from_model(&model, info.as_ref(), Some("heroine"), &[], 0);
        let findings = check(&facts, &dna, None, &|_| None);
        assert!(findings.iter().all(|f| f.passed), "stamped DNA must pass its own model: {findings:?}");
    }

    #[test]
    fn valid_id_rejects_windows_reserved_dos_stems() {
        for reserved in ["con", "prn", "aux", "nul", "com1", "com9", "lpt1", "lpt9"] {
            assert!(!valid_id(reserved), "reserved stem '{reserved}' must be rejected");
        }
        assert!(valid_id("con_hero"));
        assert!(valid_id("com10"));
        assert!(valid_id("aria_v1"));
    }

    #[test]
    fn dna_checks_build_factor_normalized_face_span_unlisted_overrides_and_non_finite() {
        let mut dna = CharacterDna::parse(sample_dna_json()).unwrap();
        let base_anatomy = AnatomyFacts {
            kind: "homo_body".into(),
            sex: Some("female".into()),
            age_years: Some(28.0),
            style_mode: Some("realistic".into()),
            stature_m: Some(1.66),
            build_factor: Some(0.95),
            head_height_m: Some(0.22),
            heads_in_stature: Some(7.55),
            eye_radius_m: Some(0.012),
            eye_opening_m: Some(0.029),
            eye_height_m: Some(0.010),
            eye_to_head_ratio: Some(0.19),
            eye_height_ratio: Some(0.35),
            iris_ratio: Some(0.41),
            traits: BTreeMap::from([("shoulders".into(), -0.3), ("legs".into(), 0.4)]),
            overrides: BTreeMap::from([
                ("head_scale".into(), 1.0),
                ("leg_scale".into(), 1.02),
                ("eye_scale".into(), 1.05),
                ("jaw_narrow".into(), 0.94),
                ("mouth.breadth".into(), 0.048),
                ("nose.projection".into(), 0.019),
            ]),
            bone_ratios: BTreeMap::new(),
            dna_id: Some("elena_v1".into()),
        };
        let make_facts = |anatomy: AnatomyFacts| AssetFacts {
            subject: "elena".into(),
            name: "elena".into(),
            dna_id: Some("elena_v1".into()),
            anatomy: Some(anatomy),
            recipe_pigment: DnaPigment { skin: Some("#d4a484".into()), iris: Some("#4b6982".into()) },
            ..AssetFacts::default()
        };

        // 1. Drifted build_factor fails dna_body_proportions.
        let mut a = base_anatomy.clone();
        a.build_factor = Some(1.25);
        let f = check(&make_facts(a), &dna, None, &|_| None);
        assert!(f.iter().any(|x| x.check == "dna_body_proportions" && x.is_error()));

        // 2. Fine metre-valued face knob drift (mouth.breadth 0.048 -> 0.058, 10mm on 60mm span = 16.7%) is caught!
        let mut a = base_anatomy.clone();
        a.overrides.insert("mouth.breadth".into(), 0.058);
        let f = check(&make_facts(a), &dna, None, &|_| None);
        assert!(f.iter().any(|x| x.check == "dna_face_proportions" && x.is_error()));

        // 3. Unlisted extreme trait and unlisted body override are caught against defaults.
        let mut a = base_anatomy.clone();
        a.traits.insert("hips".into(), 1.5);
        let f = check(&make_facts(a), &dna, None, &|_| None);
        assert!(f.iter().any(|x| x.check == "dna_body_proportions" && x.is_error()));

        let mut a = base_anatomy.clone();
        a.overrides.insert("arm_scale".into(), 1.6);
        let f = check(&make_facts(a), &dna, None, &|_| None);
        assert!(f.iter().any(|x| x.check == "dna_body_proportions" && x.is_error()));

        // 4. Child age projection catches omitted head_scale even when not listed in locked.body_overrides.
        dna.locked.body_overrides.remove("head_scale");
        let child_proj = dna.project_age(6.0);
        let mut a = base_anatomy.clone();
        a.age_years = Some(6.0);
        a.stature_m = Some(child_proj.expected_stature_m as f32);
        a.overrides.remove("head_scale");
        let f = check(&make_facts(a), &dna, None, &|_| None);
        assert!(f.iter().any(|x| x.check == "dna_body_proportions" && x.is_error()));

        // 5. Non-finite inputs fail cleanly and never emit invalid JSON or Elder age band.
        assert_eq!(dna.project_age(f64::NAN).band, AgeBand::Adult);
        let mut nan_dna = dna.clone();
        nan_dna.locked.stature_m = f64::NAN;
        let bytes = nan_dna.canonical_bytes();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(Json::parse(text).is_ok(), "canonical_bytes must always be valid JSON: {text}");

        let mut a = base_anatomy.clone();
        a.stature_m = Some(f32::NAN);
        a.overrides.insert("eye_scale".into(), f32::NAN);
        let mut facts = make_facts(a);
        facts.recipe_pigment.skin = Some("custom_nan".into());
        let f = check(&facts, &dna, None, &|_| Some([f32::NAN, 0.5, 0.5]));
        assert!(f.iter().any(|x| x.check == "dna_body_proportions" && x.is_error()));
        assert!(f.iter().any(|x| x.check == "dna_face_proportions" && x.is_error()));
        assert!(f.iter().any(|x| x.check == "dna_pigment" && x.is_error()));
    }

    #[test]
    fn dna_pigment_resolves_style_json_palette_names_for_oathbreaker() {
        let style = Style::parse(
            r##"{
                "palette": {
                    "bone": "#d8cfb8",
                    "bone_shadow": "#9c937e",
                    "grave_glow": "#9cff4f",
                    "slag_crust": "#5e4a40",
                    "obsidian": "#222026"
                },
                "materials": {
                    "bone": { "color": "#d8cfb8" }
                }
            }"##,
        )
        .unwrap();
        let bible = crate::Bible::load(&style, None, "defaults").unwrap();
        let dna = CharacterDna::parse(
            r##"{
                "format": "specula.character_dna.v1",
                "id": "oathbreaker",
                "anchor_age_years": 38,
                "sex": "male",
                "style": "realistic",
                "locked": {
                    "stature_m": 1.88,
                    "build_factor": 1.0,
                    "traits": { "shoulders": 0.85, "chest": 0.65, "legs": 0.35 },
                    "body_overrides": { "head_scale": 1.0, "trunk_scale": 1.04 },
                    "face_overrides": { "brow_ridge": 1.35, "jaw_narrow": 0.92 },
                    "pigment": { "skin": "#9c937e", "iris": "#9cff4f" }
                },
                "tolerances": { "ratio_abs": 0.025, "color_delta_e": 0.03 }
            }"##,
        )
        .unwrap();
        let facts = AssetFacts {
            subject: "oathbreaker_sentinel".into(),
            name: "oathbreaker_sentinel".into(),
            dna_id: Some("oathbreaker".into()),
            recipe_pigment: DnaPigment {
                skin: Some("bone_shadow".into()),
                iris: Some("grave_glow".into()),
            },
            ..AssetFacts::default()
        };

        // Bible::resolve_color and resolve_style_color both resolve palette names cleanly.
        let by_bible = check(&facts, &dna, None, &|c| bible.resolve_color(c));
        let pig = by_bible.iter().find(|f| f.check == "dna_pigment").expect("dna_pigment");
        assert!(pig.passed, "palette names must pass dna_pigment via Bible::resolve_color: {pig:?}");
        assert!(pig.value < 1e-6, "exact palette match must have ΔE ~ 0, got {}", pig.value);

        let by_style = check(&facts, &dna, None, &|c| resolve_style_color(&style, c));
        let pig2 = by_style.iter().find(|f| f.check == "dna_pigment").expect("dna_pigment");
        assert!(pig2.passed, "palette names must pass dna_pigment via resolve_style_color: {pig2:?}");

        // Drifted palette name (e.g. "obsidian" instead of "bone_shadow") must still fail!
        let mut drifted = facts.clone();
        drifted.recipe_pigment.skin = Some("obsidian".into());
        let bad = check(&drifted, &dna, None, &|c| bible.resolve_color(c));
        let bad_pig = bad.iter().find(|f| f.check == "dna_pigment").expect("dna_pigment");
        assert!(bad_pig.is_error(), "drifted palette colour must fail dna_pigment: {bad_pig:?}");
    }

    #[test]
    fn dna_locked_pigment_accepts_palette_tokens_and_matches_named_and_hex_recipes() {
        let style = Style::parse(
            r##"{
                "palette": {
                    "bone_shadow": "#9c937e",
                    "grave_glow": "#9cff4f",
                    "obsidian": "#222026"
                },
                "materials": {
                    "bone": { "color": "#d8cfb8" }
                }
            }"##,
        )
        .unwrap();
        let bible = crate::Bible::load(&style, None, "defaults").unwrap();
        let dna_json = r##"{
            "format": "specula.character_dna.v1",
            "id": "oathbreaker_pal",
            "anchor_age_years": 38,
            "sex": "male",
            "style": "realistic",
            "locked": {
                "stature_m": 1.88,
                "pigment": { "skin": "bone_shadow", "iris": "grave_glow" }
            },
            "tolerances": { "ratio_abs": 0.025, "color_delta_e": 0.03 }
        }"##;
        let dna = CharacterDna::parse(dna_json).expect("palette tokens must parse in locked.pigment");
        assert_eq!(dna.locked.pigment.as_ref().and_then(|p| p.skin.as_deref()), Some("bone_shadow"));
        assert_eq!(dna.locked.pigment.as_ref().and_then(|p| p.iris.as_deref()), Some("grave_glow"));

        // canonical_bytes must be deterministic and survive to_json() -> parse() round-trip.
        let rt = CharacterDna::parse(&dna.to_json().to_pretty()).unwrap();
        assert_eq!(dna.canonical_bytes(), rt.canonical_bytes());

        // 1. Matches a palette-named recipe.
        let named_facts = AssetFacts {
            subject: "oathbreaker".into(),
            name: "oathbreaker".into(),
            dna_id: Some("oathbreaker_pal".into()),
            recipe_pigment: DnaPigment {
                skin: Some("bone_shadow".into()),
                iris: Some("grave_glow".into()),
            },
            ..AssetFacts::default()
        };
        let named_out = check(&named_facts, &dna, None, &|c| bible.resolve_color(c));
        let named_pig = named_out.iter().find(|f| f.check == "dna_pigment").unwrap();
        assert!(named_pig.passed && named_pig.value < 1e-6, "palette-named recipe must match: {named_pig:?}");

        // 2. Matches an equivalent #hex recipe.
        let hex_facts = AssetFacts {
            subject: "oathbreaker".into(),
            name: "oathbreaker".into(),
            dna_id: Some("oathbreaker_pal".into()),
            recipe_pigment: DnaPigment {
                skin: Some("#9C937E".into()),
                iris: Some("#9cff4f".into()),
            },
            ..AssetFacts::default()
        };
        let hex_out = check(&hex_facts, &dna, None, &|c| bible.resolve_color(c));
        let hex_pig = hex_out.iter().find(|f| f.check == "dna_pigment").unwrap();
        assert!(hex_pig.passed && hex_pig.value < 1e-6, "#hex recipe must match locked palette token: {hex_pig:?}");

        // 3. Rejects an unresolved locked palette token (never silently skips!).
        let missing_dna = CharacterDna::parse(
            r##"{
                "format": "specula.character_dna.v1",
                "id": "oathbreaker_pal",
                "anchor_age_years": 38,
                "sex": "male",
                "locked": {
                    "stature_m": 1.88,
                    "pigment": { "skin": "missing_swatch", "iris": "grave_glow" }
                }
            }"##,
        )
        .unwrap();
        let unres_out = check(&named_facts, &missing_dna, None, &|c| bible.resolve_color(c));
        let unres_pig = unres_out.iter().find(|f| f.check == "dna_pigment").unwrap();
        assert!(unres_pig.is_error(), "unresolved locked palette token must fail closed: {unres_pig:?}");
    }
}
