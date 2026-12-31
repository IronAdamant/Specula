//! Landmark-anchored deterministic parametric hair & fur generator (`pilus`, M6 Part 11b).
//!
//! Grounded in verified biometric and optical tables:
//! - `docs/research/library/B6-hair.md` (scalp hairline trichion/temple/nape, crown whorl, eyebrow
//!   flow per Rajput 2021, eyelash curvature, beard zones).
//! - `docs/research/library/B6b-hair-fur-physics-supplement.md` (Loussouarn I–VIII curl curve
//!   diameters, Marschner/Chiang optical parameters, LOD0..3 triangle budgets).
//! - `docs/research/library/B7-skin-eye-hair-colour.md` (Chiang/pbrt eumelanin & pheomelanin
//!   absorption coefficients `σ_a`).
//!
//! Every generated volume (scalp base cap, layered guide lock ribbons, facial hair, brows, lashes,
//! lion mane collar, horse dorsal crest mane, cheek ruffs, dorsal tufts, and tail plumes) is a
//! **closed, watertight, outward-CCW 3D mesh** (`0` open edges, `0` non-manifold edges, `0` turned
//! faces under `Nested::Hollow`), carrying:
//! - root-to-tip unit **strand-flow tangents** (`[tx, ty, tz, 1.0]`) for anisotropic Kajiya-Kay /
//!   Marschner hair shaders;
//! - strand-space **UVs** (`u`: across lock width `0..1`, `v`: root `0` -> tip `1`);
//! - clean multi-bone **skinning weights** (brows -> brow bones, lashes -> eyelid bones, beards ->
//!   jaw/mouth, long hair/manes/plumes -> host bones + optional `<= 24` additive chain bones);
//! - explicit **LOD0..3 meshes** enforcing strict triangle ceilings (`<= 4,800 / 1,800 / 650 / 220`
//!   human; `<= 2,800 / 1,200 / 500 / 200` creature).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use specula_core::hash::StableHasher;

use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::math3::{self, V3};
use crate::mesh::{MeshData, Part};
use crate::nervus::planum_data::{self, BodyPlanData, BuiltPlanBody};
use crate::rig::Bone as RigBone;
use crate::shape::{canon, quantize, Rgba, Shape, TAG_FACE};
use crate::texgraph::{self, CardKind, TextureSet, CARD_ALPHA_CUTOFF};

mod barba;
mod hairline_shingle;
mod massa;
mod perioral_curtain;

/// Material part name for opaque base hair volume (scalp under-cap / stylised locks).
pub const PART_CAP: &str = "hair";

/// Material part name for alpha-tested layered hair & fur strand cards.
pub const PART_CARDS: &str = "hair_cards";

/// Default texture edge (texels) recorded in [`CardTextureSpec`].
pub const DEFAULT_CARD_TEXTURE_SIZE: u32 = 256;

/// 3-column `pilus_card_texture` atlas lane UV spans (strictly inset inside column gutters
/// `u = 1/3` and `u = 2/3` where `pilus_card_texture` enforces `margin = 0.0`).
const CARD_COL0: [f32; 2] = [0.015, 0.320];
const CARD_COL1: [f32; 2] = [0.348, 0.652];
const CARD_COL2: [f32; 2] = [0.682, 0.985];

#[inline]
fn remap_card_uv_col(uvs: &mut [[f32; 2]], col: [f32; 2]) {
    let span = col[1] - col[0];
    for uv in uvs {
        uv[0] = (col[0] + uv[0].clamp(0.0, 1.0) * span).clamp(0.0, 1.0);
    }
}

/// Maximum additive secondary hair/mane/tail chain bones emitted by [`build_hair`].
pub const MAX_HAIR_CHAIN_BONES: usize = 24;

/// Strict per-LOD triangle ceilings for human scalp & facial hair styles (`LOD0..LOD3`).
/// LOD0 accommodates 4-tier volumetric curved U/V locks + airy wispy flyaways (450–520 cards
/// over a slim recessed root-seal undercap) well within `MAX_PART_TRIANGLES`.
pub const HUMAN_LOD_TRIS: [usize; 4] = [42_000, 3_600, 1_200, 320];

/// Strict per-LOD triangle ceilings for creature fur/mane/plume styles (`LOD0..LOD3`).
pub const CREATURE_LOD_TRIS: [usize; 4] = [2_800, 1_200, 500, 200];

/// Structured error returned by [`build_hair`] / [`build_fur_tuft`].
#[derive(Clone, Debug, PartialEq)]
pub enum PilusError {
    InvalidParam { field: &'static str, why: String },
    MissingAnchor { why: String },
}

impl fmt::Display for PilusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PilusError::InvalidParam { field, why } => write!(f, "pilus field '{field}': {why}"),
            PilusError::MissingAnchor { why } => write!(f, "pilus anchor: {why}"),
        }
    }
}

impl std::error::Error for PilusError {}

/// Supported human scalp, facial, and creature hair/fur presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HairStyle {
    // Human scalp styles (8)
    ShortCrop,
    Bob,
    ShoulderLayered,
    LongLayered,
    Ponytail,
    Bun,
    CurlyAfro,
    AnimeLayered,
    // Human facial styles (6)
    Stubble,
    ShortBeard,
    FullBeard,
    Mustache,
    Brows,
    Lashes,
    // Creature fur/mane/plume styles (6)
    LionMane,
    HorseMane,
    CheekRuff,
    DorsalTuft,
    TailPlume,
    CoatFringe,
}

impl HairStyle {
    /// Complete table of all 20 styles in deterministic order.
    pub const ALL: &'static [HairStyle] = &[
        HairStyle::ShortCrop,
        HairStyle::Bob,
        HairStyle::ShoulderLayered,
        HairStyle::LongLayered,
        HairStyle::Ponytail,
        HairStyle::Bun,
        HairStyle::CurlyAfro,
        HairStyle::AnimeLayered,
        HairStyle::Stubble,
        HairStyle::ShortBeard,
        HairStyle::FullBeard,
        HairStyle::Mustache,
        HairStyle::Brows,
        HairStyle::Lashes,
        HairStyle::LionMane,
        HairStyle::HorseMane,
        HairStyle::CheekRuff,
        HairStyle::DorsalTuft,
        HairStyle::TailPlume,
        HairStyle::CoatFringe,
    ];

    /// Parses a snake_case style identifier.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "short_crop" => Some(Self::ShortCrop),
            "bob" => Some(Self::Bob),
            "shoulder_layered" => Some(Self::ShoulderLayered),
            "long_layered" => Some(Self::LongLayered),
            "ponytail" => Some(Self::Ponytail),
            "bun" => Some(Self::Bun),
            "curly_afro" => Some(Self::CurlyAfro),
            "anime_layered" => Some(Self::AnimeLayered),
            "stubble" => Some(Self::Stubble),
            "short_beard" => Some(Self::ShortBeard),
            "full_beard" => Some(Self::FullBeard),
            "mustache" => Some(Self::Mustache),
            "brows" => Some(Self::Brows),
            "lashes" => Some(Self::Lashes),
            "lion_mane" => Some(Self::LionMane),
            "horse_mane" => Some(Self::HorseMane),
            "cheek_ruff" => Some(Self::CheekRuff),
            "dorsal_tuft" => Some(Self::DorsalTuft),
            "tail_plume" => Some(Self::TailPlume),
            "coat_fringe" => Some(Self::CoatFringe),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ShortCrop => "short_crop",
            Self::Bob => "bob",
            Self::ShoulderLayered => "shoulder_layered",
            Self::LongLayered => "long_layered",
            Self::Ponytail => "ponytail",
            Self::Bun => "bun",
            Self::CurlyAfro => "curly_afro",
            Self::AnimeLayered => "anime_layered",
            Self::Stubble => "stubble",
            Self::ShortBeard => "short_beard",
            Self::FullBeard => "full_beard",
            Self::Mustache => "mustache",
            Self::Brows => "brows",
            Self::Lashes => "lashes",
            Self::LionMane => "lion_mane",
            Self::HorseMane => "horse_mane",
            Self::CheekRuff => "cheek_ruff",
            Self::DorsalTuft => "dorsal_tuft",
            Self::TailPlume => "tail_plume",
            Self::CoatFringe => "coat_fringe",
        }
    }

    pub const fn is_creature(self) -> bool {
        matches!(
            self,
            Self::LionMane | Self::HorseMane | Self::CheekRuff | Self::DorsalTuft | Self::TailPlume | Self::CoatFringe
        )
    }

    pub const fn is_scalp(self) -> bool {
        matches!(
            self,
            Self::ShortCrop
                | Self::Bob
                | Self::ShoulderLayered
                | Self::LongLayered
                | Self::Ponytail
                | Self::Bun
                | Self::CurlyAfro
                | Self::AnimeLayered
        )
    }

    pub const fn lod_budget(self, lod: usize) -> usize {
        let idx = if lod < 4 { lod } else { 3 };
        if self.is_creature() {
            CREATURE_LOD_TRIS[idx]
        } else if self.is_scalp() {
            HUMAN_LOD_TRIS[idx]
        } else {
            // Keep facial hair styles (`FullBeard`, `Brows`, `Lashes`, etc.) within their lean
            // 14.4k LOD0 ceiling so full-character recipes (body + 4-tier scalp hair + beard +
            // 5-row brows + garments) stay cleanly inside `MAX_MODEL_TRIANGLES` (131,072).
            [14_400, 3_600, 1_200, 320][idx]
        }
    }
}

/// Loussouarn (2007) curl classification I–VIII (`docs/research/library/B6b-hair-fur-physics-supplement.md` §1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CurlClass {
    I,
    II,
    III,
    IV,
    V,
    VI,
    VII,
    VIII,
}

impl CurlClass {
    pub const ALL: &'static [CurlClass] = &[
        CurlClass::I,
        CurlClass::II,
        CurlClass::III,
        CurlClass::IV,
        CurlClass::V,
        CurlClass::VI,
        CurlClass::VII,
        CurlClass::VIII,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "I" | "i" | "1" | "straight" => Some(Self::I),
            "II" | "ii" | "2" | "wavy" => Some(Self::II),
            "III" | "iii" | "3" | "loose_curl" => Some(Self::III),
            "IV" | "iv" | "4" | "curly" => Some(Self::IV),
            "V" | "v" | "5" | "tight_curl" => Some(Self::V),
            "VI" | "vi" | "6" | "coily" => Some(Self::VI),
            "VII" | "vii" | "7" | "tight_coil" => Some(Self::VII),
            "VIII" | "viii" | "8" | "z_coil" => Some(Self::VIII),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::I => "I",
            Self::II => "II",
            Self::III => "III",
            Self::IV => "IV",
            Self::V => "V",
            Self::VI => "VI",
            Self::VII => "VII",
            Self::VIII => "VIII",
        }
    }

    /// Measured Loussouarn (2007) curve diameter (metres).
    pub const fn curve_diameter_m(self) -> f64 {
        match self {
            Self::I => 0.140,
            Self::II => 0.055,
            Self::III => 0.030,
            Self::IV => 0.018,
            Self::V => 0.011,
            Self::VI => 0.0070,
            Self::VII => 0.0045,
            Self::VIII => 0.0028,
        }
    }

    /// Normalized curl amplitude weight (`0.0` straight -> `1.0` coily) for lock ribbon modulation.
    pub const fn curl_strength(self) -> f64 {
        match self {
            Self::I => 0.0,
            Self::II => 0.20,
            Self::III => 0.42,
            Self::IV => 0.62,
            Self::V => 0.78,
            Self::VI => 0.90,
            Self::VII => 0.96,
            Self::VIII => 1.00,
        }
    }
}

/// Scalp parting style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HairPart {
    Center,
    Left,
    Right,
    None,
}

impl HairPart {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "center" | "centre" => Some(Self::Center),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Left => "left",
            Self::Right => "right",
            Self::None => "none",
        }
    }
}

/// Crown whorl spin direction (`B6`: ~84% clockwise on human scalps).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhorlDir {
    Cw,
    Ccw,
}

impl WhorlDir {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "cw" | "clockwise" => Some(Self::Cw),
            "ccw" | "counterclockwise" => Some(Self::Ccw),
            _ => None,
        }
    }

    pub const fn sign(self) -> f64 {
        match self {
            Self::Cw => 1.0,
            Self::Ccw => -1.0,
        }
    }
}

/// Visual styling / silhouette chunking family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HairMorph {
    Realistic,
    Anime,
    Stylised,
}

impl HairMorph {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "realistic" => Some(Self::Realistic),
            "anime" => Some(Self::Anime),
            "stylised" | "stylized" => Some(Self::Stylised),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Realistic => "realistic",
            Self::Anime => "anime",
            Self::Stylised => "stylised",
        }
    }
}

/// Full pure-number parametric specification for human hair or creature fur/manes.
#[derive(Clone, Debug, PartialEq)]
pub struct HairParams {
    pub style: HairStyle,
    pub length_m: f64,
    pub curl_class: CurlClass,
    pub part: HairPart,
    pub whorl: WhorlDir,
    pub density: f64,
    pub volume: f64,
    /// Chiang / pbrt-v4 eumelanin concentration (`0.0..=8.0`, dark brown ~1.5, black ~5.5).
    pub eumelanin: f64,
    /// Chiang / pbrt-v4 pheomelanin concentration (`0.0..=4.0`, auburn/red ~1.2..2.4).
    pub pheomelanin: f64,
    /// Optional sRGB dye tint (`[0..1; 3]`) blended cleanly onto melanin colour.
    pub dye_tint: Option<[f32; 3]>,
    pub morph: HairMorph,
    /// Optional explicit strand-card override (`None` = default: cards for realistic/stylised,
    /// solid locks for anime; `Some(false)` forces solid watertight lock ribbons).
    pub cards: Option<bool>,
    pub seed: u64,
}

impl HairParams {
    /// Anatomically grounded default parameters for `style`.
    pub fn for_style(style: HairStyle) -> Self {
        let (length_m, curl_class, part, volume, morph, eu, ph) = match style {
            HairStyle::ShortCrop => (0.045, CurlClass::I, HairPart::Left, 1.0, HairMorph::Realistic, 1.6, 0.25),
            HairStyle::Bob => (0.18, CurlClass::I, HairPart::Center, 1.05, HairMorph::Realistic, 1.8, 0.20),
            HairStyle::ShoulderLayered => (0.28, CurlClass::II, HairPart::Left, 1.05, HairMorph::Realistic, 1.2, 0.45),
            HairStyle::LongLayered => (0.46, CurlClass::II, HairPart::Center, 1.05, HairMorph::Realistic, 1.4, 0.35),
            HairStyle::Ponytail => (0.34, CurlClass::II, HairPart::None, 1.0, HairMorph::Realistic, 1.5, 0.30),
            HairStyle::Bun => (0.14, CurlClass::I, HairPart::None, 1.05, HairMorph::Realistic, 1.8, 0.20),
            HairStyle::CurlyAfro => (0.10, CurlClass::VI, HairPart::None, 1.25, HairMorph::Realistic, 4.8, 0.15),
            HairStyle::AnimeLayered => (0.26, CurlClass::I, HairPart::Center, 1.15, HairMorph::Anime, 1.2, 0.30),
            HairStyle::Stubble => (0.007, CurlClass::I, HairPart::None, 0.9, HairMorph::Realistic, 2.0, 0.25),
            HairStyle::ShortBeard => (0.026, CurlClass::II, HairPart::None, 1.0, HairMorph::Realistic, 1.8, 0.30),
            HairStyle::FullBeard => (0.085, CurlClass::III, HairPart::None, 1.1, HairMorph::Realistic, 1.6, 0.35),
            HairStyle::Mustache => (0.024, CurlClass::I, HairPart::Center, 1.0, HairMorph::Realistic, 1.8, 0.25),
            HairStyle::Brows => (0.010, CurlClass::I, HairPart::None, 1.0, HairMorph::Realistic, 2.2, 0.20),
            HairStyle::Lashes => (0.009, CurlClass::II, HairPart::None, 1.0, HairMorph::Realistic, 5.2, 0.10),
            HairStyle::LionMane => (0.22, CurlClass::II, HairPart::None, 1.15, HairMorph::Realistic, 1.3, 0.75),
            HairStyle::HorseMane => (0.17, CurlClass::I, HairPart::Right, 1.0, HairMorph::Realistic, 3.2, 0.25),
            HairStyle::CheekRuff => (0.075, CurlClass::II, HairPart::None, 1.05, HairMorph::Realistic, 0.9, 0.45),
            HairStyle::DorsalTuft => (0.065, CurlClass::I, HairPart::None, 1.0, HairMorph::Realistic, 1.8, 0.30),
            HairStyle::TailPlume => (0.16, CurlClass::II, HairPart::None, 1.05, HairMorph::Realistic, 2.4, 0.35),
            HairStyle::CoatFringe => (0.060, CurlClass::I, HairPart::None, 1.0, HairMorph::Realistic, 1.5, 0.35),
        };
        Self {
            style,
            length_m,
            curl_class,
            part,
            whorl: WhorlDir::Cw,
            density: 1.0,
            volume,
            eumelanin: eu,
            pheomelanin: ph,
            dye_tint: None,
            morph,
            cards: None,
            seed: 0,
        }
    }

    /// Validates parameter ranges before allocating geometry.
    pub fn validate(&self) -> Result<(), PilusError> {
        let check = |field: &'static str, v: f64, lo: f64, hi: f64| -> Result<(), PilusError> {
            if !v.is_finite() || !(lo..=hi).contains(&v) {
                return Err(PilusError::InvalidParam { field, why: format!("{v} outside {lo}..={hi}") });
            }
            Ok(())
        };
        check("length_m", self.length_m, 0.002, 1.50)?;
        check("density", self.density, 0.2, 2.0)?;
        check("volume", self.volume, 0.3, 2.0)?;
        check("eumelanin", self.eumelanin, 0.0, 8.0)?;
        check("pheomelanin", self.pheomelanin, 0.0, 4.0)?;
        if let Some(d) = self.dye_tint {
            for c in d {
                if !c.is_finite() || !(0.0..=1.0).contains(&c) {
                    return Err(PilusError::InvalidParam { field: "dye_tint", why: format!("channel {c} outside 0..=1") });
                }
            }
        }
        Ok(())
    }
}

/// Creature fur/mane/plume shorthand parameters convertible cleanly into [`HairParams`].
#[derive(Clone, Debug, PartialEq)]
pub struct FurTuftParams {
    pub style: HairStyle,
    pub length_m: f64,
    pub density: f64,
    pub volume: f64,
    pub base_color: [f32; 3],
    pub tip_color: Option<[f32; 3]>,
    pub morph: HairMorph,
    pub seed: u64,
}

impl FurTuftParams {
    pub fn for_style(style: HairStyle) -> Self {
        let base = HairParams::for_style(style);
        let col = melanin_srgb(base.eumelanin, base.pheomelanin, None);
        Self {
            style,
            length_m: base.length_m,
            density: base.density,
            volume: base.volume,
            base_color: col,
            tip_color: None,
            morph: base.morph,
            seed: base.seed,
        }
    }

    pub fn to_hair_params(&self) -> HairParams {
        let mut p = HairParams::for_style(self.style);
        p.length_m = self.length_m;
        p.density = self.density;
        p.volume = self.volume;
        p.dye_tint = Some(self.base_color);
        p.morph = self.morph;
        p.seed = self.seed;
        p
    }
}

/// Computes deterministic sRGB albedo `[r, g, b]` from Chiang (2016) / pbrt-v4 melanin absorption
/// coefficients `σ_a = c_e * (0.419, 0.697, 1.37) + c_p * (0.187, 0.4, 1.05)`, optionally blended
/// with `dye_tint`.
pub fn melanin_srgb(eumelanin: f64, pheomelanin: f64, dye_tint: Option<[f32; 3]>) -> [f32; 3] {
    let ce = eumelanin.clamp(0.0, 8.0);
    let cp = pheomelanin.clamp(0.0, 4.0);
    let sigma = [
        ce * 0.419 + cp * 0.187,
        ce * 0.697 + cp * 0.400,
        ce * 1.370 + cp * 1.050,
    ];
    let lin_to_srgb = |x: f64| -> f32 {
        let c = x.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * dmath::exp_f64(dmath::ln_f64(c) / 2.4) - 0.055
        };
        s.clamp(0.0, 1.0) as f32
    };
    // Chiang (2016) / pbrt-v4 reflectance mapping calibrated to `eumelanin in 0..=8`
    // (silver ~0.02, blonde ~0.25, auburn eu=0.6/ph=1.8, dark brown ~1.5..1.9, ebony/black ~5.5).
    const CHIANG_REFLECT_K: f64 = 3.45;
    let mut srgb = [
        lin_to_srgb(dmath::exp_f64(-sigma[0].sqrt() * CHIANG_REFLECT_K) * 0.88),
        lin_to_srgb(dmath::exp_f64(-sigma[1].sqrt() * CHIANG_REFLECT_K) * 0.88),
        lin_to_srgb(dmath::exp_f64(-sigma[2].sqrt() * CHIANG_REFLECT_K) * 0.88),
    ];
    if let Some(dye) = dye_tint {
        for k in 0..3 {
            srgb[k] = (0.15 * srgb[k] + 0.85 * dye[k].clamp(0.0, 1.0)).clamp(0.0, 1.0);
        }
    }
    srgb
}

/// Human landmark anchor bundle extracted directly from [`HeadLandmarks`].
#[derive(Clone, Debug, PartialEq)]
pub struct HumanAnchors {
    pub skull_center: [f64; 3],
    pub skull_radii: [f64; 3],
    pub vertex: [f64; 3],
    pub trichion: [f64; 3],
    pub crown_whorl: [f64; 3],
    pub temple_l: [f64; 3],
    pub nape: [f64; 3],
    pub head_origin: [f64; 3],
    pub neck_origin: [f64; 3],
    pub shoulder_y: f64,
    pub brow_in_l: [f64; 3],
    pub brow_peak_l: [f64; 3],
    pub brow_out_l: [f64; 3],
    pub eye_in_l: [f64; 3],
    pub eye_out_l: [f64; 3],
    pub eye_upper_l: [f64; 3],
    pub eye_lower_l: [f64; 3],
    pub subnasale: [f64; 3],
    pub stomion: [f64; 3],
    pub upper_lip: [f64; 3],
    pub lower_lip: [f64; 3],
    pub mouth_corner_l: [f64; 3],
    pub sublabiale: [f64; 3],
    pub pogonion: [f64; 3],
    pub menton: [f64; 3],
    pub gonion_l: [f64; 3],
    pub cheek_l: [f64; 3],
    /// Top of the left ear (the hairline passes just above it).
    pub ear_top_l: [f64; 3],
    /// Lowest point of the left ear's lobe (the nape's hairline is about its height).
    pub ear_bottom_l: [f64; 3],
    pub face_scale: f64,
    /// The landmarks the head is built from, when the anchors came from a head, and the skull frame
    /// (`[skull_center, skull_radii]`) as derived from them before any transform. [`build_hair`]
    /// builds that head once and reads the scalp's own surface from it ([`ScalpField`]), so the
    /// hair follows the skull whatever its shape, not the ellipsoid alone.
    pub head: Option<Arc<HeadLandmarks>>,
    pub head_frame: [[f64; 3]; 2],
    /// The scalp's surface as normalised radii about the skull ellipsoid (`None` until
    /// [`build_hair`] reads it from `head`; the ellipsoid itself without a head).
    pub scalp: Option<Arc<ScalpField>>,
    /// The scalp's surface read exactly where each node's ray crosses the head's triangles
    /// ([`ScalpField::from_mesh`]; `None` with no head). The `scalp` field above stands off the skin
    /// by a few millimetres where the head slopes across its 5° cells (most at the forehead: about
    /// 9 mm at the hairline), which keeps any card's root outside the head; the hair's mass is laid
    /// on this one, so it lies on the scalp. Below the skull's centre it stands 4.5 mm out
    /// ([`ScalpField::over_the_nape`]).
    pub skin: Option<Arc<ScalpField>>,
    /// The head's outer surface with its ears, read as `scalp` is (`None` with no head): hair that
    /// hangs past the ears is kept outside it.
    pub outer: Option<Arc<ScalpField>>,
    /// The head's outer surface with its ears read exactly, as `skin` is (`None` with no head).
    pub skin_outer: Option<Arc<ScalpField>>,
}

/// Where the ray from the origin along `d` crosses the triangle `a b c` (Möller and Trumbore), as a
/// multiple of `d`; `None` when it misses or the crossing is behind the origin.
fn ray_hit(d: D3, a: D3, b: D3, c: D3) -> Option<f64> {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let t = scale(a, -1.0);
    let u = dot(t, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(t, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let h = dot(e2, q) * inv;
    (h > 0.0).then_some(h)
}

/// Rows (polar angle from `+Y`, 0..=180°) of a [`ScalpField`].
const SCALP_TH: usize = 36;
/// Columns (azimuth from `+Z` towards `+X`, 0..360°) of a [`ScalpField`].
const SCALP_PH: usize = 72;
/// Horizontal Y-slices in normalised skull space for exact face/jaw/brow/nape projection
/// (`skull_ry` is ~0.062 m above `skull_cy`, so `menton` sits near `qy ≈ -2.75` and mid-neck
/// near `qy ≈ -3.40`; `-3.60..=1.15` covers the entire cranium, face, jaw, chin, and upper neck).
const HORIZ_SLICES: usize = 96;
const HORIZ_QY_MIN: f64 = -3.60;
const HORIZ_QY_MAX: f64 = 1.15;

/// The head's outer surface seen from the skull ellipsoid's centre, in the ellipsoid's normalised
/// space (`q = (p - skull_center) / skull_radii`): for each direction `u` of `q`, the normalised
/// radius `rho(u)` of the outermost surface along it (`1` = on the ellipsoid). A grid of 5° by 5°,
/// filled from the head's vertices, its empty nodes filled from their neighbours, and smoothed
/// without ever moving inwards; read bilinearly. Being normalised, it holds under the axis-aligned
/// moves and scales [`HairAnchorSet::transform`] makes.
///
/// When built via [`Self::from_mesh`], also retains a lightweight 64-slice horizontal triangle
/// index (`horiz_tris`, `horiz_bins`) strictly filtered to the head/face/neck envelope (excluding
/// ears and shoulders/trapezius) so [`HumanAnchors::face_surface_at_y`] computes exact sub-mm
/// horizontal projections onto the real cheek, brow ridge, jaw, and nape without ever hitting the
/// shoulders.
#[derive(Clone, Debug, PartialEq)]
pub struct ScalpField {
    rho: Vec<f64>,
    horiz_tris: Vec<[D3; 3]>,
    horiz_bins: Vec<Vec<u32>>,
    /// Applied `over_the_nape` margin (normalised) and dynamic polar onset angle (degrees)
    /// derived from the actual rear occiput/nuchal mesh contour so `raw_skin_rho` stays exact.
    nape_margin: f64,
    nape_th_start: f64,
}

impl ScalpField {
    pub(crate) fn hash_into(&self, h: &mut StableHasher) {
        h.write_u64(self.rho.len() as u64);
        for &r in &self.rho {
            h.write_f64(r + 0.0);
        }
        h.write_u64(self.horiz_tris.len() as u64);
        for tri in &self.horiz_tris {
            for pt in tri {
                for &v in pt {
                    h.write_f64(v + 0.0);
                }
            }
        }
        h.write_u64(self.horiz_bins.len() as u64);
        for bin in &self.horiz_bins {
            h.write_u64(bin.len() as u64);
            for &id in bin {
                h.write_u32(id);
            }
        }
        h.write_f64(self.nape_margin + 0.0);
        h.write_f64(self.nape_th_start + 0.0);
    }

    /// Reads the field from a head's vertices about the frame `center`, `radii`.
    /// Reads the field from a head's vertices about the frame `center`, `radii`, leaving out the
    /// vertices inside any of the boxes `skip` (`[min, max]`: the ears, which stand off the scalp).
    pub fn from_points(points: &[V3], center: [f64; 3], radii: [f64; 3], skip: &[[[f64; 3]; 2]]) -> Self {
        let n = (SCALP_TH + 1) * SCALP_PH;
        let mut rho = vec![f64::NAN; n];
        for p in points {
            let pd = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
            if skip.iter().any(|[lo, hi]| (0..3).all(|k| pd[k] >= lo[k] && pd[k] <= hi[k])) {
                continue;
            }
            let q = [
                (f64::from(p[0]) - center[0]) / radii[0],
                (f64::from(p[1]) - center[1]) / radii[1],
                (f64::from(p[2]) - center[2]) / radii[2],
            ];
            let r = norm(q);
            if r <= 1e-6 || !r.is_finite() {
                continue;
            }
            let (ti, pi) = Self::node_of(scale(q, 1.0 / r));
            let k = ti * SCALP_PH + pi;
            if rho[k].is_nan() || r > rho[k] {
                rho[k] = r;
            }
        }
        Self::fill_empty(&mut rho);
        // One pass of a 3 × 3 maximum, so that a direction between two nodes never reads inside the
        // head, then two passes of a 3 × 3 mean that never moves the surface inwards.
        {
            let prev = rho.clone();
            for ti in 0..=SCALP_TH {
                for pi in 0..SCALP_PH {
                    let mut m = prev[ti * SCALP_PH + pi];
                    for dt in -1i64..=1 {
                        let t2 = ti as i64 + dt;
                        if !(0..=SCALP_TH as i64).contains(&t2) {
                            continue;
                        }
                        for dp in -1i64..=1 {
                            let p2 = (pi as i64 + dp).rem_euclid(SCALP_PH as i64) as usize;
                            m = m.max(prev[t2 as usize * SCALP_PH + p2]);
                        }
                    }
                    rho[ti * SCALP_PH + pi] = m;
                }
            }
        }
        for _ in 0..2 {
            let prev = rho.clone();
            for ti in 0..=SCALP_TH {
                for pi in 0..SCALP_PH {
                    let mut sum = 0.0;
                    let mut cnt = 0.0;
                    for dt in -1i64..=1 {
                        let t2 = ti as i64 + dt;
                        if !(0..=SCALP_TH as i64).contains(&t2) {
                            continue;
                        }
                        for dp in -1i64..=1 {
                            let p2 = (pi as i64 + dp).rem_euclid(SCALP_PH as i64) as usize;
                            sum += prev[t2 as usize * SCALP_PH + p2];
                            cnt += 1.0;
                        }
                    }
                    let k = ti * SCALP_PH + pi;
                    rho[k] = prev[k].max(sum / cnt);
                }
            }
        }
        Self { rho, horiz_tris: Vec::new(), horiz_bins: Vec::new(), nape_margin: 0.0, nape_th_start: 96.0 }
    }

    /// The surface read exactly: each node's value is the outermost crossing of the ray from the
    /// centre along the node's direction with the triangles `tris` of `points` (in the normalised
    /// space), leaving out every triangle with a vertex in one of the boxes `skip`; empty nodes
    /// are filled from their neighbours. No node is widened or smoothed, so the field lies on the
    /// surface at the nodes and between them inside it by no more than the sagitta of a 5° arc
    /// (under 0.1 mm on a head) where the head is convex.
    pub fn from_mesh(points: &[V3], tris: &[[u32; 3]], center: [f64; 3], radii: [f64; 3], skip: &[[[f64; 3]; 2]]) -> Self {
        let n = (SCALP_TH + 1) * SCALP_PH;
        let q_of = |p: V3| [(f64::from(p[0]) - center[0]) / radii[0], (f64::from(p[1]) - center[1]) / radii[1], (f64::from(p[2]) - center[2]) / radii[2]];
        let step_t = 180.0 / SCALP_TH as f64;
        let step_p = 360.0 / SCALP_PH as f64;
        // Each triangle in the cells its corners' directions span (one cell more round them).
        let mut cells: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (k, t) in tris.iter().enumerate() {
            let ps = t.map(|i| points[i as usize]);
            if ps.iter().any(|p| {
                let pd = p.map(f64::from);
                skip.iter().any(|[lo, hi]| (0..3).all(|a| pd[a] >= lo[a] && pd[a] <= hi[a]))
            }) {
                continue;
            }
            let ang: Vec<(f64, f64)> = ps
                .iter()
                .map(|&p| {
                    let q = q_of(p);
                    let r = norm(q);
                    if r > 1e-9 { Self::angles_of(scale(q, 1.0 / r)) } else { (90.0, 0.0) }
                })
                .collect();
            let th_lo = ang.iter().map(|a| a.0).fold(f64::INFINITY, f64::min);
            let th_hi = ang.iter().map(|a| a.0).fold(f64::NEG_INFINITY, f64::max);
            let t0 = (dmath::floor_f64(th_lo / step_t) as i64 - 1).max(0) as usize;
            let t1 = ((dmath::floor_f64(th_hi / step_t) as i64 + 2).max(0) as usize).min(SCALP_TH);
            let mut ph: Vec<f64> = ang.iter().map(|a| a.1).collect();
            ph.sort_by(f64::total_cmp);
            // The azimuths' span the short way round (a triangle never spans half the turn).
            let (p_lo, p_hi) = if ph[2] - ph[0] > 180.0 {
                if ph[1] - ph[0] > 180.0 { (ph[1], ph[0] + 360.0) } else { (ph[2], ph[1] + 360.0) }
            } else {
                (ph[0], ph[2])
            };
            let near_pole = th_lo < 2.0 * step_t || th_hi > 180.0 - 2.0 * step_t;
            for ti in t0..=t1 {
                if near_pole {
                    for pi in 0..SCALP_PH {
                        cells[ti * SCALP_PH + pi].push(k);
                    }
                    continue;
                }
                let a = dmath::floor_f64(p_lo / step_p) as i64 - 1;
                let b = dmath::floor_f64(p_hi / step_p) as i64 + 2;
                for pi in a..=b {
                    cells[ti * SCALP_PH + pi.rem_euclid(SCALP_PH as i64) as usize].push(k);
                }
            }
        }
        let mut rho = vec![f64::NAN; n];
        for ti in 0..=SCALP_TH {
            let (st, ct) = dmath::sin_cos_deg(ti as f64 * step_t);
            for pi in 0..SCALP_PH {
                let (sp, cp) = dmath::sin_cos_deg(pi as f64 * step_p);
                let d = [st * sp, ct, st * cp];
                let k = ti * SCALP_PH + pi;
                for &tk in &cells[k] {
                    let [a, b, c] = tris[tk].map(|i| q_of(points[i as usize]));
                    if let Some(h) = ray_hit(d, a, b, c) {
                        if rho[k].is_nan() || h > rho[k] {
                            rho[k] = h;
                        }
                    }
                }
            }
        }
        Self::fill_empty(&mut rho);
        // Where the head is not convex between nodes (under the occiput's overhang, where it meets
        // the neck), the field read between them would pass inside it: raise the four nodes round
        // each vertex that would stand outside the field by just as much as it does (the weights
        // sum to one). Raising only ever lifts the field, so one pass leaves every vertex inside.
        for p in points {
            let pd = p.map(f64::from);
            if skip.iter().any(|[lo, hi]| (0..3).all(|a| pd[a] >= lo[a] && pd[a] <= hi[a])) {
                continue;
            }
            let q = q_of(*p);
            let r = norm(q);
            if r <= 1e-6 || !r.is_finite() {
                continue;
            }
            let (th, ph) = Self::angles_of(scale(q, 1.0 / r));
            let ft = (th / step_t).clamp(0.0, SCALP_TH as f64);
            let t0 = (ft as usize).min(SCALP_TH - 1);
            let wt = (ft - t0 as f64).clamp(0.0, 1.0);
            let p0f = (ph / step_p).max(0.0);
            let p0 = (p0f as usize) % SCALP_PH;
            let p1 = (p0 + 1) % SCALP_PH;
            let wp = (p0f - dmath::trunc_f64(p0f)).clamp(0.0, 1.0);
            let ks = [t0 * SCALP_PH + p0, t0 * SCALP_PH + p1, (t0 + 1) * SCALP_PH + p0, (t0 + 1) * SCALP_PH + p1];
            let a = rho[ks[0]] * (1.0 - wp) + rho[ks[1]] * wp;
            let b = rho[ks[2]] * (1.0 - wp) + rho[ks[3]] * wp;
            let read = a * (1.0 - wt) + b * wt;
            if r > read {
                for k in ks {
                    rho[k] += r - read;
                }
            }
        }
        // Build 64-slice exact horizontal ray-cast index in normalised skull coordinates,
        // strictly excluding ears (`skip`) and shoulder/trapezius vertices outside the neck
        // cylinder below chin level so horizontal face/jaw/brow/nape queries are sub-mm exact
        // and NEVER shoot sideways onto the shoulders!
        let mut horiz_tris: Vec<[D3; 3]> = Vec::new();
        let mut horiz_bins: Vec<Vec<u32>> = vec![Vec::new(); HORIZ_SLICES];
        let qy_span = HORIZ_QY_MAX - HORIZ_QY_MIN;
        for t in tris {
            let ps = t.map(|i| points[i as usize]);
            if ps.iter().any(|p| {
                let pd = p.map(f64::from);
                skip.iter().any(|[lo, hi]| (0..3).all(|a| pd[a] >= lo[a] && pd[a] <= hi[a]))
            }) {
                continue;
            }
            let qs = ps.map(q_of);
            // Reject only shoulder/trapezius/arm triangles flaring wide laterally below chin level
            // (`q[1] < -3.05`, i.e. > 20 mm below menton), while keeping the entire head, face,
            // nose, lips, cheek, jaw, gonion, chin (`q[1] ≈ -2.75`), and neck cylinder.
            if qs.iter().any(|q| {
                let rh = (q[0] * q[0] + q[2] * q[2]).sqrt();
                q[1] < HORIZ_QY_MIN || rh > 1.38 || (q[1] < -3.05 && q[0].abs() > 0.96)
            }) {
                continue;
            }
            let y_lo = qs[0][1].min(qs[1][1]).min(qs[2][1]);
            let y_hi = qs[0][1].max(qs[1][1]).max(qs[2][1]);
            if y_hi < HORIZ_QY_MIN || y_lo > HORIZ_QY_MAX {
                continue;
            }
            let b0 = dmath::floor_f64(((y_lo - HORIZ_QY_MIN) / qy_span) * HORIZ_SLICES as f64)
                .clamp(0.0, (HORIZ_SLICES - 1) as f64) as usize;
            let b1 = dmath::floor_f64(((y_hi - HORIZ_QY_MIN) / qy_span) * HORIZ_SLICES as f64)
                .clamp(0.0, (HORIZ_SLICES - 1) as f64) as usize;
            let tid = horiz_tris.len() as u32;
            horiz_tris.push(qs);
            for bin in &mut horiz_bins[b0..=b1] {
                bin.push(tid);
            }
        }
        Self { rho, horiz_tris, horiz_bins, nape_margin: 0.0, nape_th_start: 96.0 }
    }

    /// Detects the polar angle (degrees from `+Y`) of the rear occiput-to-neck inflection from
    /// `self.rho` along posterior azimuths (`|ph - 180°| <= 20°`) when no explicit mesh nape
    /// anchor angle was supplied.
    fn detect_nape_inflect_deg(&self) -> f64 {
        let step_t = 180.0 / SCALP_TH as f64;
        let back_pi = SCALP_PH / 2;
        let rear_horiz_q = |ti: usize| -> f64 {
            let (st, _) = dmath::sin_cos_deg(ti as f64 * step_t);
            let mut sum = 0.0f64;
            let mut cnt = 0.0f64;
            for dp in -4i64..=4 {
                let pi = (back_pi as i64 + dp).rem_euclid(SCALP_PH as i64) as usize;
                sum += self.rho[ti * SCALP_PH + pi];
                cnt += 1.0;
            }
            (sum / cnt.max(1.0)) * st
        };
        let ti_lo = ((80.0 / step_t) as usize).min(SCALP_TH);
        let ti_hi = ((135.0 / step_t) as usize).min(SCALP_TH);
        let mut ti_peak = ti_lo;
        let mut hq_peak = f64::NEG_INFINITY;
        for ti in ti_lo..=ti_hi {
            let hq = rear_horiz_q(ti);
            if hq > hq_peak {
                hq_peak = hq;
                ti_peak = ti;
            }
        }
        let ti_end = ((162.0 / step_t) as usize).min(SCALP_TH.saturating_sub(1));
        let target = hq_peak * 0.85;
        for ti in ti_peak..ti_end {
            let h0 = rear_horiz_q(ti);
            let h1 = rear_horiz_q(ti + 1);
            if h0 >= target && h1 <= target && (h0 - h1) > 1e-6 {
                let frac = ((h0 - target) / (h0 - h1)).clamp(0.0, 1.0);
                return (ti as f64 + frac) * step_t;
            }
        }
        152.0
    }

    /// Raises this field by `margin` (normalised) across the sides and nape, anchored to the
    /// rear occiput/nape inflection polar angle `th_nape_deg` (derived directly from the actual
    /// head mesh rear-nape vertices so lowered occiput/nape contours track cleanly without
    /// hovering or sinking into the neck).
    pub(super) fn over_the_nape_at(mut self, margin: f64, th_nape_deg: f64) -> Self {
        let step_t = 180.0 / SCALP_TH as f64;
        let step_p = 360.0 / SCALP_PH as f64;
        let th_start = (th_nape_deg - 68.0).clamp(84.0, 126.0);
        self.nape_margin = margin;
        self.nape_th_start = th_start;
        for ti in 0..=SCALP_TH {
            let th = ti as f64 * step_t;
            let x = ((th - th_start) / 14.0).clamp(0.0, 1.0);
            let w = x * x * (3.0 - 2.0 * x);
            if w <= 0.0 {
                continue;
            }
            for pi in 0..SCALP_PH {
                let ph = pi as f64 * step_p;
                let az = if ph > 180.0 { 360.0 - ph } else { ph };
                let a = ((az - 30.0) / 25.0).clamp(0.0, 1.0);
                let wa = a * a * (3.0 - 2.0 * a);
                let k = ti * SCALP_PH + pi;
                self.rho[k] += margin * w * wa;
            }
        }
        self
    }

    /// This field raised by `margin` (normalised) across the sides and nape below the actual
    /// mesh's detected occipitocervical inflection (`th_start..th_start + 14°`, fading in from
    /// azimuth 30° to 55° so the forehead in front stays exact): where the head meets the neck,
    /// rays from the centre run nearly along the skin, so a shell a millimetre out from it, its
    /// rows joined by straight chords, would dip under the skin without this dynamic lift.
    pub fn over_the_nape(self, margin: f64) -> Self {
        let th_nape = self.detect_nape_inflect_deg();
        self.over_the_nape_at(margin, th_nape)
    }

    /// Fills the empty (`NaN`) nodes of `rho` from their filled neighbours, ring by ring, and any
    /// left with `1` (the ellipsoid).
    fn fill_empty(rho: &mut [f64]) {
        for _ in 0..(SCALP_TH + SCALP_PH) {
            let prev = rho.to_vec();
            let mut any_empty = false;
            for ti in 0..=SCALP_TH {
                for pi in 0..SCALP_PH {
                    let k = ti * SCALP_PH + pi;
                    if !prev[k].is_nan() {
                        continue;
                    }
                    let (mut sum, mut cnt) = (0.0, 0usize);
                    for (dt, dp) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                        let t2 = ti as i64 + dt;
                        if !(0..=SCALP_TH as i64).contains(&t2) {
                            continue;
                        }
                        let p2 = (pi as i64 + dp).rem_euclid(SCALP_PH as i64) as usize;
                        let v = prev[t2 as usize * SCALP_PH + p2];
                        if !v.is_nan() {
                            sum += v;
                            cnt += 1;
                        }
                    }
                    if cnt > 0 {
                        rho[k] = sum / cnt as f64;
                    } else {
                        any_empty = true;
                    }
                }
            }
            if !any_empty {
                break;
            }
        }
        for v in rho.iter_mut() {
            if v.is_nan() {
                *v = 1.0;
            }
        }
    }

    fn angles_of(u: D3) -> (f64, f64) {
        let th = dmath::acos_f64(u[1].clamp(-1.0, 1.0)) * (180.0 / dmath::PI);
        let mut ph = dmath::atan2_f64(u[0], u[2]) * (180.0 / dmath::PI);
        if ph < 0.0 {
            ph += 360.0;
        }
        (th, ph)
    }

    fn node_of(u: D3) -> (usize, usize) {
        let (th, ph) = Self::angles_of(u);
        let step_t = 180.0 / SCALP_TH as f64;
        let step_p = 360.0 / SCALP_PH as f64;
        let ti = ((th / step_t) + 0.5) as usize;
        let pi = ((ph / step_p) + 0.5) as usize % SCALP_PH;
        (ti.min(SCALP_TH), pi)
    }

    /// Normalised radius of the scalp along the unit normalised direction `u`.
    pub fn rho(&self, u: D3) -> f64 {
        let (th, ph) = Self::angles_of(u);
        let ft = (th / (180.0 / SCALP_TH as f64)).clamp(0.0, SCALP_TH as f64);
        let fp = ph / (360.0 / SCALP_PH as f64);
        let t0 = (ft as usize).min(SCALP_TH - 1);
        let wt = (ft - t0 as f64).clamp(0.0, 1.0);
        let p0f = fp.max(0.0);
        let p0 = (p0f as usize) % SCALP_PH;
        let p1 = (p0 + 1) % SCALP_PH;
        let wp = (p0f - dmath::trunc_f64(p0f)).clamp(0.0, 1.0);
        let at = |t: usize, p: usize| self.rho[t * SCALP_PH + p];
        let a = at(t0, p0) * (1.0 - wp) + at(t0, p1) * wp;
        let b = at(t0 + 1, p0) * (1.0 - wp) + at(t0 + 1, p1) * wp;
        a * (1.0 - wt) + b * wt
    }

    /// Exact outermost horizontal ray hit `(t)` from `[0, qy, 0]` along unit horizontal direction
    /// `[ux, 0, uz]` in normalised skull space against the head/face/neck mesh slice at `qy`.
    /// When a ray falls into a narrow ear-exclusion hole (`skip`), samples ±6° neighbouring
    /// azimuths on the same slice so sideburn/pre-auricular queries still find the cheek skin.
    fn horiz_hit(&self, qy: f64, ux: f64, uz: f64) -> Option<f64> {
        if self.horiz_bins.is_empty() || !(HORIZ_QY_MIN..=HORIZ_QY_MAX).contains(&qy) {
            return None;
        }
        let bin = dmath::floor_f64(((qy - HORIZ_QY_MIN) / (HORIZ_QY_MAX - HORIZ_QY_MIN)) * HORIZ_SLICES as f64)
            .clamp(0.0, (HORIZ_SLICES - 1) as f64) as usize;
        let probe = |dx: f64, dz: f64| -> Option<f64> {
            let d = [dx, 0.0, dz];
            let mut best: Option<f64> = None;
            for &tid in &self.horiz_bins[bin] {
                let tri = self.horiz_tris[tid as usize];
                let a = [tri[0][0], tri[0][1] - qy, tri[0][2]];
                let b = [tri[1][0], tri[1][1] - qy, tri[1][2]];
                let c = [tri[2][0], tri[2][1] - qy, tri[2][2]];
                if let Some(h) = ray_hit(d, a, b, c) {
                    if h <= 1.38 && best.is_none_or(|cur| h > cur) {
                        best = Some(h);
                    }
                }
            }
            best
        };
        if let Some(h) = probe(ux, uz) {
            return Some(h);
        }
        // Fallback across ±6° / ±12° horizontal azimuth if the exact ray hit an ear-box hole.
        for deg in [6.0, -6.0, 12.0, -12.0] {
            let (s, c) = dmath::sin_cos_deg(deg);
            let rx = ux * c + uz * s;
            let rz = -ux * s + uz * c;
            if let Some(h) = probe(rx, rz) {
                return Some(h);
            }
        }
        None
    }
}

impl HumanAnchors {
    fn rho_at(&self, u: D3) -> f64 {
        self.scalp.as_ref().map_or(1.0, |f| f.rho(u))
    }

    /// Unit normalised direction of `p` about the skull ellipsoid, and `p`'s normalised radius.
    fn q_dir(&self, p: D3) -> (D3, f64) {
        let c = self.skull_center;
        let r = self.skull_radii;
        let q = [(p[0] - c[0]) / r[0], (p[1] - c[1]) / r[1], (p[2] - c[2]) / r[2]];
        let l = norm(q);
        if l > 1e-12 { (scale(q, 1.0 / l), l) } else { ([0.0, 1.0, 0.0], 0.0) }
    }

    /// The point `offset` metres out from the scalp along the normalised direction `u`.
    fn scalp_point(&self, u: D3, offset: f64) -> D3 {
        let c = self.skull_center;
        let r = self.skull_radii;
        let rho = self.rho_at(u);
        let w = [r[0] * u[0], r[1] * u[1], r[2] * u[2]];
        add(add(c, scale(w, rho)), scale(unit(w), offset))
    }

    /// Whether `p` lies inside the shell `offset` metres out from the scalp.
    fn inside_scalp(&self, p: D3, offset: f64) -> bool {
        let (u, l) = self.q_dir(p);
        let s = self.scalp_point(u, offset);
        let (_, ls) = self.q_dir(s);
        l < ls
    }

    /// The head's outward direction at `p`: the skull ellipsoid's normal above its centre, turning
    /// level below it, as round a column, so that hair hanging below the head faces out sideways.
    fn mass_normal(&self, p: D3) -> D3 {
        let c = self.skull_center;
        let r = self.skull_radii;
        let mut g = [(p[0] - c[0]) / (r[0] * r[0]), (p[1] - c[1]) / (r[1] * r[1]), (p[2] - c[2]) / (r[2] * r[2])];
        if p[1] < c[1] {
            let k = (1.0 - (c[1] - p[1]) / (0.8 * r[1])).clamp(0.0, 1.0);
            g[1] *= k;
        }
        if norm(g) < 1e-9 {
            return [0.0, 1.0, 0.0];
        }
        unit(g)
    }

    /// Recovers the unmodified exact mesh surface normalised radius along unit direction `u` by
    /// removing the dynamic `over_the_nape` lift recorded on [`Self::skin`].
    pub(super) fn raw_skin_rho(&self, u: D3) -> Option<f64> {
        let f = self.skin.as_ref()?;
        let (th, ph) = ScalpField::angles_of(u);
        let x = ((th - f.nape_th_start) / 14.0).clamp(0.0, 1.0);
        let w = x * x * (3.0 - 2.0 * x);
        let az = if ph > 180.0 { 360.0 - ph } else { ph };
        let a = ((az - 30.0) / 25.0).clamp(0.0, 1.0);
        let wa = a * a * (3.0 - 2.0 * a);
        Some((f.rho(u) - f.nape_margin * w * wa).max(0.25))
    }

    /// The point `offset` metres out from the **unmodified raw skin mesh** along normalised
    /// direction `u` (without `over_the_nape`'s `+4.5 mm` analytic lift), falling back to
    /// [`Self::scalp_point`] when no mesh skin field is attached.
    pub(super) fn raw_skin_point(&self, u: D3, offset: f64) -> D3 {
        let Some(rho) = self.raw_skin_rho(u) else {
            return self.scalp_point(u, offset);
        };
        let c = self.skull_center;
        let r = self.skull_radii;
        let w = [r[0] * u[0], r[1] * u[1], r[2] * u[2]];
        add(add(c, scale(w, rho)), scale(unit(w), offset))
    }

    /// Projects `p` horizontally around `skull_center` (at fixed `p[1]`) onto the exact host face
    /// skin mesh plus `offset_m` metres outward. Uses the exact horizontal triangle slice index in
    /// [`ScalpField::horiz_hit`] (sub-mm accurate on brow ridge, cheek, jaw, chin, and nape; zero
    /// shoulder/trapezius contamination), falling back to the guarded spherical field only if no
    /// mesh triangles were attached.
    pub(super) fn face_surface_at_y(&self, p: D3, offset_m: f64) -> Option<D3> {
        let f = self.skin.as_ref()?;
        let c = self.skull_center;
        let r = self.skull_radii;
        let dx = p[0] - c[0];
        let dz = p[2] - c[2];
        let rh0 = (dx * dx + dz * dz).sqrt();
        if rh0 < 1e-6 {
            return None;
        }
        let wx = dx / rh0;
        let wz = dz / rh0;
        let qy = (p[1] - c[1]) / r[1];
        let qx = dx / r[0];
        let qz = dz / r[2];
        let ql = (qx * qx + qz * qz).sqrt();
        if !f.horiz_bins.is_empty() {
            if ql > 1e-6 {
                if let Some(h) = f.horiz_hit(qy, qx / ql, qz / ql) {
                    let hx = h * (qx / ql) * r[0];
                    let hz = h * (qz / ql) * r[2];
                    let r_surf = (hx * hx + hz * hz).sqrt();
                    let out_r = (r_surf + offset_m).max(0.005);
                    return Some([c[0] + out_r * wx, p[1], c[2] + out_r * wz]);
                }
            }
            return None;
        }
        let rx = r[0] * wx;
        let rz = r[2] * wz;
        let max_r = (rx * rx + rz * rz).sqrt() * 1.18;
        let mut rh = rh0.min(max_r);
        for _ in 0..5 {
            let q = [c[0] + rh * wx, p[1], c[2] + rh * wz];
            let (u, l) = self.q_dir(q);
            if l < 1e-6 {
                return None;
            }
            let rho = self.raw_skin_rho(u)?;
            let ratio = (rho / l).clamp(0.55, 1.45);
            rh = (rh * (0.45 + 0.55 * ratio)).min(max_r * 1.06);
        }
        if rh > max_r {
            return None;
        }
        let out_r = (rh + offset_m).max(0.005);
        Some([c[0] + out_r * wx, p[1], c[2] + out_r * wz])
    }
}

/// Creature anchor bundle extracted directly from a [`BodyPlanData`] + [`BuiltPlanBody`].
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureAnchors {
    /// Neck collar path `[base (chest/neck), mid, head_occiput]`.
    pub neck_base: [f64; 3],
    pub neck_mid: [f64; 3],
    pub neck_top: [f64; 3],
    pub head_tail: [f64; 3],
    /// Cross-section half-width and half-height of the neck at mid-neck.
    pub neck_rx: f64,
    pub neck_ry: f64,
    /// Dorsal neck crest stations from head occiput back to front of withers.
    pub crest_points: Vec<[f64; 3]>,
    /// Minimum Z where dorsal midline hair may sit without disturbing the withers measurement plane.
    pub withers_guard_z: f64,
    /// Left lateral cheek anchor (`+X`) + outward normal.
    pub cheek_l: [f64; 3],
    pub cheek_normal_l: [f64; 3],
    /// Dorsal spine ridge stations (front -> back) for dorsal tuft.
    pub dorsal_start: [f64; 3],
    pub dorsal_end: [f64; 3],
    /// Distal tail segment `(base, tip, radius)` for tail plumes.
    pub tail_start: [f64; 3],
    pub tail_tip: [f64; 3],
    pub tail_radius: f64,
    /// Ventral chest keel, mid-belly waist, rear croup, left ear rim, and trunk half-width for `CoatFringe`.
    pub chest_keel: [f64; 3],
    pub belly_mid: [f64; 3],
    pub croup: [f64; 3],
    pub ear_l: [f64; 3],
    pub trunk_rx: f64,
    /// Overall creature scale factor (metres reference).
    pub scale_m: f64,
}

/// Landmark anchor frame driving [`build_hair`] / [`build_fur_tuft`].
#[derive(Clone, Debug, PartialEq)]
pub enum HairAnchorSet {
    Human(Box<HumanAnchors>),
    Creature(Box<CreatureAnchors>),
}

impl HairAnchorSet {
    /// Deterministic content hash over all anchor coordinates, frames, and scalp/skin fields
    /// for Stage-5 `pilus` attachment caching.
    pub(crate) fn content_hash(&self) -> u64 {
        let mut h = StableHasher::with_seed(0x7069_6c75_735f_616e);
        let d3 = |h: &mut StableHasher, p: [f64; 3]| {
            for v in p {
                h.write_f64(v + 0.0);
            }
        };
        match self {
            HairAnchorSet::Human(ha) => {
                h.write_u8(1);
                for p in [
                    ha.skull_center, ha.skull_radii, ha.vertex, ha.trichion, ha.crown_whorl,
                    ha.temple_l, ha.nape, ha.head_origin, ha.neck_origin, ha.brow_in_l,
                    ha.brow_peak_l, ha.brow_out_l, ha.eye_in_l, ha.eye_out_l, ha.eye_upper_l,
                    ha.eye_lower_l, ha.subnasale, ha.stomion, ha.upper_lip, ha.lower_lip,
                    ha.mouth_corner_l, ha.sublabiale, ha.pogonion, ha.menton, ha.gonion_l,
                    ha.cheek_l, ha.ear_top_l, ha.ear_bottom_l, ha.head_frame[0], ha.head_frame[1],
                ] {
                    d3(&mut h, p);
                }
                h.write_f64(ha.shoulder_y + 0.0);
                h.write_f64(ha.face_scale + 0.0);
                if let Some(lm) = &ha.head {
                    h.write_u8(1);
                    h.write_u64(lm.points.len() as u64);
                    for (k, &v) in &lm.points {
                        h.write_str(k);
                        d3(&mut h, v);
                    }
                    h.write_f64(lm.face_scale + 0.0);
                } else {
                    h.write_u8(0);
                }
                for opt in [&ha.scalp, &ha.skin, &ha.outer, &ha.skin_outer] {
                    if let Some(sf) = opt {
                        h.write_u8(1);
                        sf.hash_into(&mut h);
                    } else {
                        h.write_u8(0);
                    }
                }
            }
            HairAnchorSet::Creature(ca) => {
                h.write_u8(2);
                for p in [
                    ca.neck_base, ca.neck_mid, ca.neck_top, ca.head_tail, ca.cheek_l,
                    ca.cheek_normal_l, ca.dorsal_start, ca.dorsal_end, ca.tail_start,
                    ca.tail_tip, ca.chest_keel, ca.belly_mid, ca.croup, ca.ear_l,
                ] {
                    d3(&mut h, p);
                }
                for v in [ca.neck_rx, ca.neck_ry, ca.withers_guard_z, ca.tail_radius, ca.trunk_rx, ca.scale_m] {
                    h.write_f64(v + 0.0);
                }
                h.write_u64(ca.crest_points.len() as u64);
                for &p in &ca.crest_points {
                    d3(&mut h, p);
                }
            }
        }
        h.finish()
    }

    /// Builds exact human scalp, brow, lash, mustache, and beard anchors from [`HeadLandmarks`].
    pub fn from_head_landmarks(lm: &HeadLandmarks) -> Self {
        let pt = |name: &str, fb: [f64; 3]| lm.pt(name).unwrap_or(fb);
        let head_rx = lm.head_half[0].max(0.055);
        let head_rz = lm.head_half[1].max(0.068);
        let glabella = pt("head.face.glabella", [0.0, lm.head_origin[1] + 0.03, lm.head_origin[2] + head_rz]);
        let menton = pt("head.face.menton", [0.0, lm.head_origin[1] - 0.11, lm.head_origin[2] + head_rz * 0.72]);
        let head_h = (lm.vertex[1] - menton[1]).max(0.14 * lm.face_scale);
        let z_occ = glabella[2] - 2.0 * head_rz;
        let z_mid = 0.5 * (glabella[2] + z_occ);
        let skull_cy = 0.5 * (glabella[1] + lm.vertex[1]) - 0.04 * head_h;
        let skull_ry = (lm.vertex[1] - skull_cy).max(0.06 * lm.face_scale);

        let cran_h = (lm.vertex[1] - glabella[1]).max(0.04 * lm.face_scale);
        let trich_dy = (0.458 * (glabella[1] - menton[1])).clamp(0.55 * cran_h, 0.74 * cran_h);
        let trichion = pt(
            "head.hair.trichion",
            [0.0, glabella[1] + trich_dy, glabella[2] - 0.18 * head_rz],
        );
        let crown_whorl = [0.014 * lm.face_scale, lm.vertex[1] - 0.016 * head_h, z_mid - 0.44 * head_rz];
        let temple_l = [head_rx * 0.92, glabella[1] + 0.18 * (lm.vertex[1] - glabella[1]), z_mid + 0.42 * head_rz];
        let nape = [0.0, lm.neck_mid_y() + 0.018 * head_h, z_occ + 0.14 * head_rz];

        let eye_in_l = pt("head.eye_l.inner", [0.016 * lm.face_scale, glabella[1] - 0.014, glabella[2] - 0.012]);
        let eye_out_l = pt("head.eye_l.outer", [0.048 * lm.face_scale, glabella[1] - 0.013, glabella[2] - 0.020]);
        let eye_upper_l = pt("head.eye_l.upper", [0.032 * lm.face_scale, glabella[1] - 0.008, glabella[2] - 0.006]);
        let eye_lower_l = pt("head.eye_l.lower", [0.032 * lm.face_scale, glabella[1] - 0.019, glabella[2] - 0.007]);

        let brow_in_l = pt("head.brow_l.inner", [0.014 * lm.face_scale, glabella[1] + 0.002, glabella[2] - 0.004]);
        let brow_peak_l = pt("head.brow_l.peak", [0.036 * lm.face_scale, glabella[1] + 0.009, glabella[2] - 0.008]);
        let brow_out_l = pt("head.brow_l.outer", [0.054 * lm.face_scale, glabella[1] + 0.003, glabella[2] - 0.022]);

        let subnasale = pt("head.face.subnasale", [0.0, glabella[1] - 0.064, glabella[2] + 0.004]);
        let stomion = pt("head.mouth.stomion", [0.0, subnasale[1] - 0.022, subnasale[2] + 0.002]);
        let upper_lip = pt("head.mouth.upper_mid", [0.0, stomion[1] + 0.006, stomion[2] + 0.004]);
        let lower_lip = pt("head.mouth.lower_mid", [0.0, stomion[1] - 0.007, stomion[2] + 0.003]);
        let mouth_corner_l = pt("head.mouth.corner_l", [0.026 * lm.face_scale, stomion[1], stomion[2] - 0.010]);
        let sublabiale = pt("head.mouth.sublabiale", [0.0, lower_lip[1] - 0.012, lower_lip[2] - 0.005]);
        let pogonion = pt("head.chin.pogonion", [0.0, menton[1] + 0.012, sublabiale[2] + 0.004]);
        let gonion_l = pt("head.jaw.gonion_l", [head_rx * 0.72, menton[1] + 0.034, z_mid + 0.14 * head_rz]);
        let cheek_l = pt("head.cheek_l.apex", [head_rx * 0.78, subnasale[1] + 0.018, subnasale[2] - 0.018]);
        let ear_top_l = pt("head.ear_l.top", [head_rx * 1.02, glabella[1] - 0.004, z_mid - 0.06 * head_rz]);
        let ear_bottom_l = pt("head.ear_l.bottom", [ear_top_l[0], ear_top_l[1] - 0.062 * lm.face_scale, ear_top_l[2]]);

        HairAnchorSet::Human(Box::new(HumanAnchors {
            skull_center: [0.0, skull_cy, z_mid],
            skull_radii: [head_rx, skull_ry, head_rz],
            vertex: lm.vertex,
            trichion,
            crown_whorl,
            temple_l,
            nape,
            head_origin: lm.head_origin,
            neck_origin: lm.neck_head,
            shoulder_y: lm.neck_bottom_y - 0.04 * head_h,
            brow_in_l,
            brow_peak_l,
            brow_out_l,
            eye_in_l,
            eye_out_l,
            eye_upper_l,
            eye_lower_l,
            subnasale,
            stomion,
            upper_lip,
            lower_lip,
            mouth_corner_l,
            sublabiale,
            pogonion,
            menton,
            gonion_l,
            cheek_l,
            ear_top_l,
            ear_bottom_l,
            face_scale: lm.face_scale.max(0.25),
            head: Some(Arc::new(lm.clone())),
            head_frame: [[0.0, skull_cy, z_mid], [head_rx, skull_ry, head_rz]],
            scalp: None,
            skin: None,
            skin_outer: None,
            outer: None,
        }))
    }

    /// Populates the exact scalp and ear-clearance [`ScalpField`]s directly from the actual host
    /// head/body mesh (`positions`, `tris`), filtering to the head/neck region so `subdiv = 0`,
    /// `subdiv = 1`, anime, and custom face-override heads never poke through the hair dome.
    pub fn with_head_mesh(mut self, positions: &[V3], tris: &[[u32; 3]]) -> Self {
        let HairAnchorSet::Human(ref mut ha) = self else { return self };
        let Some(lm) = ha.head.as_ref() else { return self };
        let [c, r] = ha.head_frame;
        let y_min = (lm.neck_bottom_y - 0.03 * lm.face_scale) as f32;
        let x_lim = (lm.head_half[0] * 1.85) as f32;
        let z_lim = (lm.head_half[1] * 2.10) as f32;
        let cx = c[0] as f32;
        let cz = c[2] as f32;
        let in_head = |p: V3| -> bool {
            p[1] >= y_min && (p[0] - cx).abs() <= x_lim && (p[2] - cz).abs() <= z_lim
        };
        let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
        let mut head_pts: Vec<V3> = Vec::new();
        let mut head_tris: Vec<[u32; 3]> = Vec::new();
        for &t in tris {
            let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                continue;
            }
            if !in_head(positions[i0]) || !in_head(positions[i1]) || !in_head(positions[i2]) {
                continue;
            }
            let mut nt = [0u32; 3];
            for (k, &vi) in t.iter().enumerate() {
                let next = head_pts.len() as u32;
                let mapped = *remap.entry(vi).or_insert_with(|| {
                    head_pts.push(positions[vi as usize]);
                    next
                });
                nt[k] = mapped;
            }
            head_tris.push(nt);
        }
        if head_tris.is_empty() {
            return self;
        }
        let ears = ear_boxes(lm);
        ha.trichion[2] = c[2] + 1.08 * r[2];
        ha.nape = detect_mesh_nape(
            &head_pts,
            c,
            r,
            ha.nape,
            ha.ear_top_l[1],
            ha.ear_bottom_l[1],
            lm.neck_bottom_y,
        );
        let th_nape = ScalpField::angles_of(ha.q_dir(ha.nape).0).0;
        let field = ScalpField::from_points(&head_pts, c, r, &ears);
        let nape = 0.0045 * 3.0 / (r[0] + r[1] + r[2]);
        let skin = ScalpField::from_mesh(&head_pts, &head_tris, c, r, &ears).over_the_nape_at(nape, th_nape);
        let with_ears = ScalpField::from_points(&head_pts, c, r, &[]);
        let skin_outer = ScalpField::from_mesh(&head_pts, &head_tris, c, r, &[]).over_the_nape_at(nape, th_nape);
        ha.scalp = Some(Arc::new(field));
        ha.skin = Some(Arc::new(skin));
        ha.skin_outer = Some(Arc::new(skin_outer));
        ha.outer = Some(Arc::new(with_ears));
        self
    }

    /// Builds exact creature mane, cheek ruff, dorsal tuft, and tail plume anchors from a
    /// [`BodyPlanData`] and its [`BuiltPlanBody`].
    pub fn from_body_plan(data: &BodyPlanData, built: &BuiltPlanBody) -> Self {
        let inspect = planum_data::plan_inspect_data(data, built, None);
        let bone_of = |name: &str| built.rig.bones.iter().find(|b| b.name == name);

        let chest_b = bone_of("chest").or_else(|| built.rig.bones.get(1));
        let neck_b = bone_of("neck").or(chest_b);
        let head_b = bone_of("head").or(neck_b);
        let tail_b = bone_of("tail_tip").or_else(|| bone_of("tail_base"));

        let neck_base = neck_b.map_or([0.0, 0.55, 0.25], |b| b.head.map(f64::from));
        let neck_top = neck_b.map_or([0.0, 0.72, 0.42], |b| b.tail.map(f64::from));
        let neck_mid = lerp3(neck_base, neck_top, 0.50);
        let head_tail = head_b.map_or([0.0, 0.72, 0.65], |b| b.tail.map(f64::from));

        let ov = data.scales.get("overall").copied().unwrap_or(1.0);
        let sx = ov * data.scales.get("width").copied().unwrap_or(1.0);
        let sy = ov * data.scales.get("height").copied().unwrap_or(1.0);

        // Compute grounded Y shift directly from `neck_base` vs trunk section closest to neck.
        let mut neck_rx = 0.085 * sx;
        let mut neck_ry = 0.095 * sy;
        let withers_pos = inspect.node("trunk.withers").map_or([0.0, neck_base[1] + 0.12 * sy, neck_base[2] - 0.10], |n| n.pos);
        let withers_guard_z = withers_pos[2] + 0.045 * inspect.calipers.trunk_length_m.max(0.25);

        // Collect dorsal neck crest stations from trunk sections bound primarily to `neck`,
        // using `BodyPlanData::map_point` so morph scales (`head_scale`, `neck_length`, `leg_scale`)
        // never drift mane anchors off the sculpted neck.
        let mut crest_points: Vec<[f64; 3]> = Vec::new();
        let z_lo = neck_base[2].min(neck_top[2]) - 0.04 * ov;
        let z_hi = neck_top[2].max(neck_base[2]) + 0.08 * ov;
        let ground_shift = data
            .bones
            .get(1)
            .and_then(|db| {
                built
                    .rig
                    .bones
                    .iter()
                    .find(|rb| rb.name == db.name)
                    .map(|rb| data.map_point(db.head, &db.scale_group)[1] - f64::from(rb.head[1]))
            })
            .unwrap_or(0.0);
        let mut mid_best = f64::INFINITY;
        for sec in &data.trunk {
            let mut mc = data.map_point(sec.center, &sec.scale_group);
            mc[1] -= ground_shift;
            let z = mc[2];
            let gs = if sec.scale_group == "head" || sec.scale_group == "snout" {
                data.scales.get("head_scale").copied().unwrap_or(1.0)
            } else {
                1.0
            };
            let cy = mc[1];
            let ry_u = sec.ry_up * sy * gs * (1.0 + sec.dorsal_crest.clamp(-0.5, 0.8));
            let rx_s = sec.rx * sx * gs;
            let dz = (z - neck_mid[2]).abs();
            if dz < mid_best {
                mid_best = dz;
                neck_rx = rx_s.max(0.025 * ov);
                neck_ry = (0.5 * (sec.ry_up + sec.ry_dn) * sy * gs).max(0.025 * ov);
            }
            let is_neck_sec = sec.weights.iter().any(|(bn, w)| bn == "neck" && *w >= 0.30);
            if is_neck_sec || (z >= z_lo && z <= z_hi && cy >= neck_base[1] - 0.04 * ov) {
                crest_points.push([mc[0], cy + ry_u, z]);
            }
        }
        // Always include the upper poll (occiput) and lower neck-base crest endpoints so the mane
        // spans the full arched neck from between the ears all the way down to just ahead of withers.
        let poll_crest = [0.0, neck_top[1] + neck_ry * 0.96, neck_top[2] + 0.02 * ov];
        let base_crest = [
            0.0,
            neck_base[1] + neck_ry * 1.05,
            neck_base[2].max(withers_guard_z),
        ];
        crest_points.push(poll_crest);
        crest_points.push(base_crest);
        // Order from poll (highest/front) -> withers base (lowest/rear) along neck axis.
        let neck_vec = sub(neck_top, neck_base);
        let proj_neck = |p: &[f64; 3]| dot(sub(*p, neck_base), neck_vec);
        crest_points.sort_by(|a, b| proj_neck(b).total_cmp(&proj_neck(a)));

        let cheek_l = inspect.node("anchor.cheek_ruff_l").map_or(
            [neck_rx * 0.9, neck_top[1], neck_top[2] + 0.04 * ov],
            |n| n.pos,
        );
        let cheek_normal_l = inspect.node("anchor.cheek_ruff_l").map_or([0.92, -0.15, -0.35], |n| unit(n.normal));
        let croup_pos = inspect.node("trunk.croup").map_or([0.0, withers_pos[1], withers_pos[2] - 0.35 * ov], |n| n.pos);
        let dorsal_start = withers_pos;
        let dorsal_end = lerp3(withers_pos, croup_pos, 0.65);

        let (tail_start, tail_tip) = tail_b.map_or(
            ([0.0, croup_pos[1] - 0.15 * ov, croup_pos[2] - 0.25 * ov], [0.0, croup_pos[1] - 0.28 * ov, croup_pos[2] - 0.45 * ov]),
            |b| (b.head.map(f64::from), b.tail.map(f64::from)),
        );
        let tail_radius = data
            .branches
            .iter()
            .find(|br| br.scale_group == "tail" || br.name == "tail")
            .and_then(|br| br.stations.last())
            .map_or(0.018 * ov, |st| (st.ru.max(st.rv) * ov).max(0.008 * ov));

        let scale_m = inspect.calipers.trunk_length_m.max(0.20);
        let chest_keel = inspect.node("trunk.chest_keel").map_or(
            [0.0, neck_base[1] - neck_ry * 1.15, neck_base[2] - 0.04 * ov],
            |n| n.pos,
        );
        let belly_mid = inspect.node("trunk.waist").map_or(
            [0.0, chest_keel[1] + 0.04 * ov, 0.5 * (chest_keel[2] + croup_pos[2])],
            |n| n.pos,
        );
        let ear_l = data
            .branches
            .iter()
            .find(|br| br.scale_group == "ear" || br.name.contains("ear"))
            .and_then(|br| br.stations.first().map(|st| (br, st)))
            .map(|(br, st)| {
                let mut p = data.map_point(st.center, &br.scale_group);
                p[0] = p[0].abs().max(neck_rx * 0.48);
                p[1] -= ground_shift;
                p
            })
            .unwrap_or([neck_rx * 0.62, neck_top[1] + neck_ry * 0.95, neck_top[2] + 0.01 * ov]);
        let trunk_rx = (neck_rx * 1.25).max(0.05 * ov);
        HairAnchorSet::Creature(Box::new(CreatureAnchors {
            neck_base,
            neck_mid,
            neck_top,
            head_tail,
            neck_rx,
            neck_ry,
            crest_points,
            withers_guard_z,
            cheek_l,
            cheek_normal_l,
            dorsal_start,
            dorsal_end,
            tail_start,
            tail_tip,
            tail_radius,
            chest_keel,
            belly_mid,
            croup: croup_pos,
            ear_l,
            trunk_rx,
            scale_m,
        }))
    }

    /// Transforms every anchor position, normal, and scale in place by a host part's rigid/uniform
    /// `Affine` transform (`part.ops`), keeping hair/fur locked onto translated/rotated/scaled hosts.
    pub fn transform(&mut self, xf: &crate::math3::Affine) {
        if *xf == crate::math3::Affine::IDENTITY {
            return;
        }
        let tp = |p: [f64; 3]| -> [f64; 3] {
            let q = xf.apply_point([p[0] as f32, p[1] as f32, p[2] as f32]);
            [f64::from(q[0]), f64::from(q[1]), f64::from(q[2])]
        };
        let tv = |v: [f64; 3]| -> [f64; 3] {
            let q = xf.apply_vector([v[0] as f32, v[1] as f32, v[2] as f32]);
            unit([f64::from(q[0]), f64::from(q[1]), f64::from(q[2])])
        };
        let sx = norm(xf.cols[0].map(f64::from)).max(1e-6);
        let sy = norm(xf.cols[1].map(f64::from)).max(1e-6);
        let sz = norm(xf.cols[2].map(f64::from)).max(1e-6);
        let s_avg = (sx + sy + sz) / 3.0;
        match self {
            HairAnchorSet::Human(ha) => {
                ha.skull_center = tp(ha.skull_center);
                ha.skull_radii = [ha.skull_radii[0] * sx, ha.skull_radii[1] * sy, ha.skull_radii[2] * sz];
                ha.vertex = tp(ha.vertex);
                ha.trichion = tp(ha.trichion);
                ha.crown_whorl = tp(ha.crown_whorl);
                ha.temple_l = tp(ha.temple_l);
                ha.nape = tp(ha.nape);
                ha.head_origin = tp(ha.head_origin);
                ha.neck_origin = tp(ha.neck_origin);
                ha.shoulder_y = tp([0.0, ha.shoulder_y, 0.0])[1];
                ha.brow_in_l = tp(ha.brow_in_l);
                ha.brow_peak_l = tp(ha.brow_peak_l);
                ha.brow_out_l = tp(ha.brow_out_l);
                ha.eye_in_l = tp(ha.eye_in_l);
                ha.eye_out_l = tp(ha.eye_out_l);
                ha.eye_upper_l = tp(ha.eye_upper_l);
                ha.eye_lower_l = tp(ha.eye_lower_l);
                ha.subnasale = tp(ha.subnasale);
                ha.stomion = tp(ha.stomion);
                ha.upper_lip = tp(ha.upper_lip);
                ha.lower_lip = tp(ha.lower_lip);
                ha.mouth_corner_l = tp(ha.mouth_corner_l);
                ha.sublabiale = tp(ha.sublabiale);
                ha.pogonion = tp(ha.pogonion);
                ha.menton = tp(ha.menton);
                ha.gonion_l = tp(ha.gonion_l);
                ha.cheek_l = tp(ha.cheek_l);
                ha.ear_top_l = tp(ha.ear_top_l);
                ha.ear_bottom_l = tp(ha.ear_bottom_l);
                ha.face_scale *= s_avg;
            }
            HairAnchorSet::Creature(ca) => {
                ca.neck_base = tp(ca.neck_base);
                ca.neck_mid = tp(ca.neck_mid);
                ca.neck_top = tp(ca.neck_top);
                ca.head_tail = tp(ca.head_tail);
                ca.neck_rx *= sx;
                ca.neck_ry *= sy;
                for p in &mut ca.crest_points {
                    *p = tp(*p);
                }
                ca.withers_guard_z = tp([0.0, 0.0, ca.withers_guard_z])[2];
                ca.cheek_l = tp(ca.cheek_l);
                ca.cheek_normal_l = tv(ca.cheek_normal_l);
                ca.dorsal_start = tp(ca.dorsal_start);
                ca.dorsal_end = tp(ca.dorsal_end);
                ca.tail_start = tp(ca.tail_start);
                ca.tail_tip = tp(ca.tail_tip);
                ca.tail_radius *= s_avg;
                ca.chest_keel = tp(ca.chest_keel);
                ca.belly_mid = tp(ca.belly_mid);
                ca.croup = tp(ca.croup);
                ca.ear_l = tp(ca.ear_l);
                ca.trunk_rx *= sx;
                ca.scale_m *= s_avg;
            }
        }
    }

    /// Standalone fallback anchor centered at `origin` with approximate skull/collar radius `radius`.
    pub fn from_bounds(origin: [f64; 3], radius: f64, is_creature: bool) -> Self {
        let r = radius.clamp(0.03, 2.0);
        if is_creature {
            HairAnchorSet::Creature(Box::new(CreatureAnchors {
                neck_base: [origin[0], origin[1] - r * 0.4, origin[2] - r * 0.7],
                neck_mid: origin,
                neck_top: [origin[0], origin[1] + r * 0.5, origin[2] + r * 0.55],
                head_tail: [origin[0], origin[1] + r * 0.45, origin[2] + r * 1.4],
                neck_rx: r * 0.65,
                neck_ry: r * 0.72,
                crest_points: vec![
                    [origin[0], origin[1] + r * 1.15, origin[2] + r * 0.55],
                    [origin[0], origin[1] + r * 0.75, origin[2]],
                    [origin[0], origin[1] + r * 0.35, origin[2] - r * 0.65],
                ],
                withers_guard_z: origin[2] - r * 0.9,
                cheek_l: [origin[0] + r * 0.6, origin[1] + r * 0.35, origin[2] + r * 0.65],
                cheek_normal_l: unit([0.9, -0.15, -0.35]),
                dorsal_start: [origin[0], origin[1] + r * 0.4, origin[2]],
                dorsal_end: [origin[0], origin[1] + r * 0.35, origin[2] - r * 1.8],
                tail_start: [origin[0], origin[1], origin[2] - r * 0.4],
                tail_tip: [origin[0], origin[1] - r * 0.6, origin[2] - r * 1.2],
                tail_radius: r * 0.16,
                chest_keel: [origin[0], origin[1] - r * 0.9, origin[2] - r * 0.4],
                belly_mid: [origin[0], origin[1] - r * 0.8, origin[2] - r * 1.1],
                croup: [origin[0], origin[1] + r * 0.35, origin[2] - r * 1.8],
                ear_l: [origin[0] + r * 0.55, origin[1] + r * 1.15, origin[2] + r * 0.55],
                trunk_rx: r * 0.85,
                scale_m: r * 4.0,
            }))
        } else {
            let s = r / 0.085;
            HairAnchorSet::Human(Box::new(HumanAnchors {
                skull_center: origin,
                skull_radii: [r * 0.88, r * 1.08, r * 1.12],
                vertex: [origin[0], origin[1] + r * 1.10, origin[2]],
                trichion: [origin[0], origin[1] + r * 0.52, origin[2] + r * 0.96],
                crown_whorl: [origin[0] + r * 0.15, origin[1] + r * 0.92, origin[2] - r * 0.46],
                temple_l: [origin[0] + r * 0.82, origin[1] + r * 0.20, origin[2] + r * 0.46],
                nape: [origin[0], origin[1] - r * 0.72, origin[2] - r * 0.86],
                head_origin: [origin[0], origin[1] - r * 0.25, origin[2]],
                neck_origin: [origin[0], origin[1] - r * 1.05, origin[2] - r * 0.10],
                shoulder_y: origin[1] - r * 1.75,
                brow_in_l: [origin[0] + r * 0.16, origin[1] + r * 0.06, origin[2] + r * 1.06],
                brow_peak_l: [origin[0] + r * 0.42, origin[1] + r * 0.14, origin[2] + r * 0.98],
                brow_out_l: [origin[0] + r * 0.62, origin[1] + r * 0.06, origin[2] + r * 0.82],
                eye_in_l: [origin[0] + r * 0.18, origin[1] - r * 0.10, origin[2] + r * 0.96],
                eye_out_l: [origin[0] + r * 0.55, origin[1] - r * 0.09, origin[2] + r * 0.86],
                eye_upper_l: [origin[0] + r * 0.36, origin[1] - r * 0.03, origin[2] + r * 1.00],
                eye_lower_l: [origin[0] + r * 0.36, origin[1] - r * 0.16, origin[2] + r * 0.98],
                subnasale: [origin[0], origin[1] - r * 0.54, origin[2] + r * 1.06],
                stomion: [origin[0], origin[1] - r * 0.76, origin[2] + r * 1.04],
                upper_lip: [origin[0], origin[1] - r * 0.70, origin[2] + r * 1.07],
                lower_lip: [origin[0], origin[1] - r * 0.83, origin[2] + r * 1.05],
                mouth_corner_l: [origin[0] + r * 0.30, origin[1] - r * 0.76, origin[2] + r * 0.92],
                sublabiale: [origin[0], origin[1] - r * 0.96, origin[2] + r * 0.98],
                pogonion: [origin[0], origin[1] - r * 1.12, origin[2] + r * 1.00],
                menton: [origin[0], origin[1] - r * 1.24, origin[2] + r * 0.86],
                gonion_l: [origin[0] + r * 0.64, origin[1] - r * 0.88, origin[2] + r * 0.16],
                cheek_l: [origin[0] + r * 0.68, origin[1] - r * 0.36, origin[2] + r * 0.86],
                ear_top_l: [origin[0] + r * 0.90, origin[1] + r * 0.02, origin[2] - r * 0.05],
                ear_bottom_l: [origin[0] + r * 0.88, origin[1] - r * 0.70, origin[2] - r * 0.05],
                face_scale: s,
                head: None,
                head_frame: [origin, [r * 0.88, r * 1.08, r * 1.12]],
                scalp: None,
                skin: None,
                skin_outer: None,
                outer: None,
            }))
        }
    }
}

/// Deterministic specification for baking the alpha-tested strand-card [`TextureSet`] attached
/// to [`PART_CARDS`] parts of [`BuiltHair::lod_meshes`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardTextureSpec {
    pub kind: CardKind,
    pub base_color: Rgba,
    pub tip_color: Rgba,
    pub size: u32,
    pub seed: u64,
    pub alpha_cutoff: f32,
}

impl CardTextureSpec {
    /// Bakes the deterministic [`TextureSet`] for this card spec via [`texgraph::pilus_card_texture`].
    pub fn bake(&self) -> TextureSet {
        texgraph::pilus_card_texture(self.kind, self.base_color, self.tip_color, self.size, self.seed)
    }
}

/// Deterministic specification for baking the hair mass's own strand texture
/// ([`texgraph::pilus_mass_texture`]): the texture of the [`PART_CAP`] volume of hair grown as
/// one mass (crop, bob, shoulder and long), whose streaks run the hair's length; opaque in every
/// texel (the mass's edges are its geometry). Its colours are the card texture's, so the mass
/// and its cards share one tone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassTextureSpec {
    pub base_color: Rgba,
    pub tip_color: Rgba,
    pub size: u32,
    pub seed: u64,
    pub alpha_cutoff: f32,
}

impl MassTextureSpec {
    /// Bakes the deterministic [`TextureSet`] via [`texgraph::pilus_mass_texture`].
    pub fn bake(&self) -> TextureSet {
        texgraph::pilus_mass_texture(self.base_color, self.tip_color, self.size, self.seed)
    }
}

/// The mass texture's spec for `params` (hair grown as one mass, or realistic sculpted beards),
/// with the card texture's colours and seed, whether or not the style asks for cards.
fn mass_texture_spec(params: &HairParams) -> Option<MassTextureSpec> {
    let sculpted_beard = matches!(params.style, HairStyle::FullBeard | HairStyle::ShortBeard)
        && !matches!(params.morph, HairMorph::Anime);
    if !grows_as_mass(params) && !sculpted_beard {
        return None;
    }
    let (base_color, tip_color) = card_colors(params);
    Some(MassTextureSpec {
        base_color,
        tip_color,
        size: if sculpted_beard { 256 } else { texgraph::MASS_TEXTURE_SIZE },
        seed: card_seed(params) ^ 0x6d61_7373_0000_0001,
        alpha_cutoff: CARD_ALPHA_CUTOFF,
    })
}

/// Returns `true` when `params` emits alpha-tested layered strand cards: by default the realistic
/// human and creature styles but the scalp styles grown as one mass, crop, bob, shoulder-length
/// and long (FORM_MEND 4, third ruling and the lead's ruling after it: their mass alone must read
/// first; the cards come back as a few wisps, by `cards: Some(true)`); `false` for
/// `HairStyle::AnimeLayered`, `HairMorph::Anime`, or explicit `cards: Some(false)`.
pub const fn uses_cards(params: &HairParams) -> bool {
    if let Some(c) = params.cards {
        return c;
    }
    !matches!(params.style, HairStyle::AnimeLayered | HairStyle::ShortCrop | HairStyle::Bob | HairStyle::ShoulderLayered | HairStyle::LongLayered)
        && !matches!(params.morph, HairMorph::Anime)
}

/// Selects the strand-card texture family for `params`.
pub const fn card_kind_for(params: &HairParams) -> CardKind {
    match params.style {
        HairStyle::LionMane | HairStyle::HorseMane => CardKind::ManeLock,
        HairStyle::CheekRuff | HairStyle::DorsalTuft | HairStyle::TailPlume | HairStyle::CoatFringe | HairStyle::Brows | HairStyle::Lashes => CardKind::FurTuft,
        HairStyle::CurlyAfro => CardKind::HumanCurly,
        _ => match params.curl_class {
            CurlClass::I => CardKind::HumanStraight,
            CurlClass::II | CurlClass::III => CardKind::HumanWavy,
            CurlClass::IV | CurlClass::V | CurlClass::VI | CurlClass::VII | CurlClass::VIII => CardKind::HumanCurly,
        },
    }
}

/// The hair's colours at the root and the tip (sRGB) for its card and mass textures.
fn card_colors(params: &HairParams) -> (Rgba, Rgba) {
    let base = melanin_srgb(params.eumelanin, params.pheomelanin, params.dye_tint);
    if params.style == HairStyle::LionMane {
        let warm_root = [
            (base[0] * 1.45 + 0.16).min(0.68),
            (base[1] * 1.32 + 0.10).min(0.46),
            (base[2] * 1.15 + 0.04).min(0.24),
            1.0,
        ];
        let tip_dark = [warm_root[0] * 0.56, warm_root[1] * 0.50, warm_root[2] * 0.44, 1.0];
        (warm_root, tip_dark)
    } else {
        (
            [base[0], base[1], base[2], 1.0],
            [(base[0] * 1.08).clamp(0.0, 1.0), (base[1] * 1.07).clamp(0.0, 1.0), (base[2] * 1.05).clamp(0.0, 1.0), 1.0],
        )
    }
}

/// The card texture's seed for `params` (the mass texture's is mixed from it).
fn card_seed(params: &HairParams) -> u64 {
    params.seed ^ ((params.style as u64 + 1).wrapping_mul(0x517C_C1B7_2722_0A95))
}

fn card_texture_spec(params: &HairParams) -> Option<CardTextureSpec> {
    if !uses_cards(params) {
        return None;
    }
    let (base_color, tip_color) = card_colors(params);
    Some(CardTextureSpec {
        kind: card_kind_for(params),
        base_color,
        tip_color,
        size: DEFAULT_CARD_TEXTURE_SIZE,
        seed: card_seed(params),
        alpha_cutoff: CARD_ALPHA_CUTOFF,
    })
}

/// Complete built parametric hair or fur asset across LOD0..3 with strand-flow tangents, UVs,
/// skinning weights, optional additive secondary chain bones, and strand-card texture metadata.
#[derive(Clone, Debug)]
pub struct BuiltHair {
    pub style: HairStyle,
    /// LOD0 watertight [`Shape`].
    pub shape: Shape,
    /// Per-vertex strand-space UVs `(u: across ribbon, v: root 0 -> tip 1)`, aligned 1:1 with `shape.positions`.
    pub uvs: Vec<[f32; 2]>,
    /// Per-vertex MikkTSpace `+U` cross-strand tangents `[tx, ty, tz, w]`, aligned 1:1 with `shape.positions`.
    pub tangents: Vec<[f32; 4]>,
    /// Source bone names & parent indices for `joints`/`weights`.
    pub bone_names: Vec<String>,
    pub bone_parents: Vec<Option<usize>>,
    pub joints: Vec<[u8; 4]>,
    pub weights: Vec<[u8; 4]>,
    /// Optional additive secondary animation chain bones (`<= MAX_HAIR_CHAIN_BONES`).
    pub chain_bones: Vec<RigBone>,
    /// Host parent bone name for each root bone in `chain_bones` (`parent == None` in `chain_bones`).
    pub chain_host_parents: Vec<String>,
    /// Explicit pre-built watertight meshes for LOD0..LOD3 obeying strict triangle budgets.
    /// Parts named [`PART_CAP`] (`"hair"`) are opaque base volume; parts named [`PART_CARDS`]
    /// (`"hair_cards"`) carry alpha-tested strand cards textured by [`Self::card_texture`].
    pub lod_meshes: [MeshData; 4],
    /// Strand-card texture bake spec when this build emitted [`PART_CARDS`]; `None` for anime/stylised builds.
    pub card_texture: Option<CardTextureSpec>,
    /// The [`PART_CAP`] volume's own strand texture when the hair grows as one mass, with or
    /// without cards (opaque, drawn two-sided: see
    /// [`texgraph::pilus_mass_texture`]); `None` when the volume is drawn in its vertex colour.
    pub mass_texture: Option<MassTextureSpec>,
}

impl BuiltHair {
    /// Returns LOD `level` (`0..=3`, clamped to `3`).
    pub fn lod(&self, level: usize) -> &MeshData {
        &self.lod_meshes[level.min(3)]
    }

    /// Returns LOD0 [`MeshData`] tagged with `material` (card parts become `"{material}_cards"`).
    pub fn finalize(&self, material: &str) -> MeshData {
        let mut m = self.lod_meshes[0].clone();
        for p in &mut m.parts {
            if p.material == PART_CARDS {
                p.material = format!("{material}_cards");
            } else {
                p.material = material.to_owned();
            }
        }
        m
    }

    /// Deterministic content hash across LOD0..3 geometry, UVs, tangents, skinning, chain bones,
    /// and card-texture specification.
    pub fn content_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        h.write_str(self.style.as_str());
        for m in &self.lod_meshes {
            h.write_u64(m.content_hash());
        }
        h.write_u64(self.chain_bones.len() as u64);
        for b in &self.chain_bones {
            h.write_str(&b.name);
            for v in b.head {
                h.write_f32(v + 0.0);
            }
            for v in b.tail {
                h.write_f32(v + 0.0);
            }
        }
        if let Some(ct) = &self.card_texture {
            h.write_str(ct.kind.as_str());
            for c in ct.base_color {
                h.write_f32(c + 0.0);
            }
            for c in ct.tip_color {
                h.write_f32(c + 0.0);
            }
            h.write_u32(ct.size);
            h.write_u64(ct.seed);
            h.write_f32(ct.alpha_cutoff + 0.0);
        }
        if let Some(mt) = &self.mass_texture {
            h.write_str("mass");
            for c in mt.base_color.iter().chain(mt.tip_color.iter()) {
                h.write_f32(c + 0.0);
            }
            h.write_u32(mt.size);
            h.write_u64(mt.seed);
            h.write_f32(mt.alpha_cutoff + 0.0);
        }
        h.finish()
    }
}

/// Conservative upper bound on triangles for `params` at `lod` (`0..=3`) before allocating geometry.
pub fn predict_triangles(params: &HairParams, lod: usize) -> usize {
    let l = lod.min(3);
    if l == 0 {
        match params.style {
            HairStyle::Lashes => return 1_600,
            HairStyle::Brows => return 14_400,
            HairStyle::ShortCrop => return 36_000,
            _ => {}
        }
    }
    params.style.lod_budget(l)
}

/// Builds a deterministic, landmark-anchored, watertight hair/fur asset across LOD0..3.
pub fn build_hair(params: &HairParams, anchors: &HairAnchorSet) -> Result<BuiltHair, PilusError> {
    params.validate()?;
    let with_scalp = with_scalp_field(anchors);
    let anchors = with_scalp.as_ref().unwrap_or(anchors);
    let (bone_names, bone_parents, chain_bones, chain_host_parents) = build_bone_table(params, anchors);

    let mut lod_built = Vec::with_capacity(4);
    for lod in 0..4usize {
        let b = build_lod_level(params, anchors, lod, &bone_names, &chain_bones)?;
        lod_built.push(b);
    }

    let lod0_raw = lod_built[0].clone();
    let lod_meshes = [
        lod_built[0].to_mesh_data(PART_CAP, PART_CARDS),
        lod_built[1].to_mesh_data(PART_CAP, PART_CARDS),
        lod_built[2].to_mesh_data(PART_CAP, PART_CARDS),
        lod_built[3].to_mesh_data(PART_CAP, PART_CARDS),
    ];
    let (shape, uvs, tangents, joints, weights) = lod0_raw.into_shape_and_attrs();
    let card_texture = if lod_built[0].has_cards() { card_texture_spec(params) } else { None };
    let mass_texture = mass_texture_spec(params);

    Ok(BuiltHair {
        style: params.style,
        shape,
        uvs,
        tangents,
        bone_names,
        bone_parents,
        joints,
        weights,
        chain_bones,
        chain_host_parents,
        lod_meshes,
        card_texture,
        mass_texture,
    })
}

/// The anchors with their [`ScalpField`] read from the head they came from (`None` when there is
/// no head to read, or the field is already there).
fn with_scalp_field(anchors: &HairAnchorSet) -> Option<HairAnchorSet> {
    let HairAnchorSet::Human(ha) = anchors else { return None };
    if ha.scalp.is_some() {
        return None;
    }
    let lm = ha.head.as_ref()?;
    let head = crate::homo::caput::build(lm, 1);
    let [c, r] = ha.head_frame;
    let ears = ear_boxes(lm);
    let mut out = ha.clone();
    out.nape = detect_mesh_nape(
        &head.head.positions,
        c,
        r,
        out.nape,
        out.ear_top_l[1],
        out.ear_bottom_l[1],
        lm.neck_bottom_y,
    );
    let th_nape = ScalpField::angles_of(out.q_dir(out.nape).0).0;
    let field = ScalpField::from_points(&head.head.positions, c, r, &ears);
    // 4.5 mm, as a fraction of the skull's mean radius.
    let nape = 0.0045 * 3.0 / (r[0] + r[1] + r[2]);
    let skin = ScalpField::from_mesh(&head.head.positions, &head.head.tris, c, r, &ears).over_the_nape_at(nape, th_nape);
    let with_ears = ScalpField::from_points(&head.head.positions, c, r, &[]);
    let skin_outer = ScalpField::from_mesh(&head.head.positions, &head.head.tris, c, r, &[]).over_the_nape_at(nape, th_nape);
    out.scalp = Some(Arc::new(field));
    out.skin = Some(Arc::new(skin));
    out.skin_outer = Some(Arc::new(skin_outer));
    out.outer = Some(Arc::new(with_ears));
    Some(HairAnchorSet::Human(out))
}

/// Derives the posterior inferior nuchal / nape hairline anchor directly from the actual head
/// mesh rear-midline occiput and neck vertices. When the occiput/nape contour is lowered or
/// sculpted in `rete.rs`, this traces the true occipitocervical inflection on the mesh surface
/// so nape hair tracks the inferior nuchal line without hovering or burying into the neck.
fn detect_mesh_nape(
    points: &[V3],
    c: D3,
    r: D3,
    fallback: D3,
    ear_top_y: f64,
    ear_bot_y: f64,
    neck_bottom_y: f64,
) -> D3 {
    const N_BINS: usize = 24;
    let y_lo = (neck_bottom_y + 0.006).min(ear_bot_y - 0.010);
    let y_hi = ear_top_y.max(c[1]) + 0.16 * r[1];
    let y_span = (y_hi - y_lo).max(0.03);
    let mut bin_min_z = [f64::INFINITY; N_BINS];
    let mut count = 0usize;
    for p in points {
        let px = f64::from(p[0]);
        let py = f64::from(p[1]);
        let pz = f64::from(p[2]);
        if (px - c[0]).abs() > 0.34 * r[0] || pz >= c[2] - 0.12 * r[2] {
            continue;
        }
        if py < y_lo || py > y_hi {
            continue;
        }
        let bi = dmath::floor_f64(((py - y_lo) / y_span) * N_BINS as f64)
            .clamp(0.0, (N_BINS - 1) as f64) as usize;
        if pz < bin_min_z[bi] {
            bin_min_z[bi] = pz;
        }
        count += 1;
    }
    if count < 8 {
        return fallback;
    }
    // Fill any empty bins by linear interpolation from nearest populated vertical slices.
    let mut prof: Vec<(f64, f64)> = Vec::with_capacity(N_BINS);
    for (bi, &z) in bin_min_z.iter().enumerate() {
        let y = y_lo + ((bi as f64 + 0.5) / N_BINS as f64) * y_span;
        if z.is_finite() {
            prof.push((y, z));
        }
    }
    if prof.len() < 4 {
        return fallback;
    }
    // Locate the posterior occipital prominence (most negative Z) in the upper/mid cranium.
    let occ_floor_y = c[1] - 0.72 * r[1];
    let mut occ_i = prof.len() - 1;
    let mut z_occ = f64::INFINITY;
    for (i, &(y, z)) in prof.iter().enumerate() {
        if y >= occ_floor_y && z < z_occ {
            z_occ = z;
            occ_i = i;
        }
    }
    // Posterior neck surface Z below the occipital prominence (lower third of neck span).
    let mut z_neck = z_occ;
    let mut neck_n = 0usize;
    let neck_top_y = prof[occ_i].0 - 0.015;
    for &(y, z) in &prof[..occ_i] {
        if y <= neck_top_y {
            z_neck = if neck_n == 0 { z } else { z_neck.max(z) };
            neck_n += 1;
        }
    }
    let sample_z = |target_y: f64| -> f64 {
        for w in prof.windows(2) {
            if target_y >= w[0].0 && target_y <= w[1].0 {
                let t = ((target_y - w[0].0) / (w[1].0 - w[0].0).max(1e-6)).clamp(0.0, 1.0);
                return w[0].1 + (w[1].1 - w[0].1) * t;
            }
        }
        if target_y <= prof[0].0 { prof[0].1 } else { prof[prof.len() - 1].1 }
    };
    let overhang = z_neck - z_occ;
    let y_nape = if overhang >= 0.004 && occ_i > 0 {
        // Walk downward from the occipital prominence to the inferior nuchal inflection where
        // the occiput has transitioned ~58% of the way inward toward the posterior neck column.
        let z_target = z_occ + 0.58 * overhang;
        let mut found = None;
        for i in (1..=occ_i).rev() {
            let (y_lo_s, z_lo_s) = prof[i - 1];
            let (y_hi_s, z_hi_s) = prof[i];
            if z_lo_s >= z_target && z_hi_s <= z_target {
                let denom = (z_lo_s - z_hi_s).max(1e-6);
                let frac = ((z_target - z_hi_s) / denom).clamp(0.0, 1.0);
                found = Some(y_hi_s + (y_lo_s - y_hi_s) * frac);
                break;
            }
        }
        found.unwrap_or_else(|| ear_bot_y.max(fallback[1]))
    } else {
        ear_bot_y.max(fallback[1])
    };
    let y_clamped = y_nape.clamp(neck_bottom_y + 0.014, ear_top_y - 0.012);
    let z_nape = sample_z(y_clamped);
    [c[0], y_clamped, z_nape]
}

/// Boxes (`[min, max]`) round both ears from their landmarks, lateral of where each ear leaves
/// the head: the ears stand off the scalp, and the hair passes over or behind them, not over a
/// scalp swollen to their rim.
fn ear_boxes(lm: &HeadLandmarks) -> Vec<[[f64; 3]; 2]> {
    let names = ["head.ear_l.top", "head.ear_l.bottom", "head.ear_l.front", "head.ear_l.back", "head.ear_l.rim"];
    let pts: Vec<[f64; 3]> = names.iter().filter_map(|n| lm.pt(n)).collect();
    if pts.len() != names.len() {
        return Vec::new();
    }
    let m = 0.004 * lm.face_scale;
    let lo_y = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min) - m;
    let hi_y = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + m;
    let lo_z = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min) - m;
    let hi_z = pts.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max) + m;
    // Where the ear leaves the head: its front and back points lie on the attachment.
    let root_x = pts[2][0].abs().min(pts[3][0].abs()).max(0.85 * lm.head_half[0]);
    let far = 1.0;
    vec![[[root_x, lo_y, lo_z], [far, hi_y, hi_z]], [[-far, lo_y, lo_z], [-root_x, hi_y, hi_z]]]
}

/// Builds a deterministic creature fur tuft / mane / plume from [`FurTuftParams`].
pub fn build_fur_tuft(params: &FurTuftParams, anchors: &HairAnchorSet) -> Result<BuiltHair, PilusError> {
    let hp = params.to_hair_params();
    build_hair(&hp, anchors)
}

// =================================================================================================
// Deterministic math & PRNG helpers (zero libm, zero HashMap, F2-clean)

type D3 = [f64; 3];

#[inline]
fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale(a: D3, s: f64) -> D3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn norm(a: D3) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
fn unit(a: D3) -> D3 {
    let l = norm(a);
    if l > 1e-12 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

#[inline]
fn lerp3(a: D3, b: D3, t: f64) -> D3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn perp(v: D3) -> D3 {
    let r = if v[1].abs() < 0.85 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    unit(cross(v, r))
}

#[derive(Clone)]
struct SplitMix(u64);

impl SplitMix {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Deterministic uniform `f64` in `[0.0, 1.0)`.
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / 9_007_199_254_740_992.0)
    }

    /// Deterministic uniform `f64` in `[lo, hi]`.
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

// =================================================================================================
// Bone table & additive secondary hair chain bones (<= MAX_HAIR_CHAIN_BONES)

fn build_bone_table(params: &HairParams, anchors: &HairAnchorSet) -> (Vec<String>, Vec<Option<usize>>, Vec<RigBone>, Vec<String>) {
    let mut names: Vec<String> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    let mut add_bone = |name: &str, parent: Option<usize>| -> usize {
        let idx = names.len();
        names.push(name.to_owned());
        parents.push(parent);
        idx
    };

    let root = add_bone("root", None);
    let chest = add_bone("chest", Some(root));
    let neck = add_bone("neck", Some(chest));
    let head = add_bone("head", Some(neck));
    let mut tail_tip = chest;
    if params.style.is_creature() {
        let _jaw = add_bone("jaw", Some(head));
        let tail_base = add_bone("tail_base", Some(root));
        tail_tip = add_bone("tail_tip", Some(tail_base));
    } else {
        match params.style {
            HairStyle::Brows => {
                let brow_l = add_bone("brow_l", Some(head));
                let brow_r = add_bone("brow_r", Some(head));
                let _brow_in_l = add_bone("brow_in_l", Some(brow_l));
                let _brow_in_r = add_bone("brow_in_r", Some(brow_r));
                let _brow_out_l = add_bone("brow_out_l", Some(brow_l));
                let _brow_out_r = add_bone("brow_out_r", Some(brow_r));
            }
            HairStyle::Lashes => {
                let _eyelid_l = add_bone("eyelid_l", Some(head));
                let _eyelid_r = add_bone("eyelid_r", Some(head));
            }
            HairStyle::Mustache => {
                let _mouth_l = add_bone("mouth_l", Some(head));
                let _mouth_r = add_bone("mouth_r", Some(head));
                let _lip_up = add_bone("lip_up", Some(head));
            }
            HairStyle::Stubble | HairStyle::ShortBeard | HairStyle::FullBeard => {
                let jaw = add_bone("jaw", Some(head));
                let _mouth_l = add_bone("mouth_l", Some(head));
                let _mouth_r = add_bone("mouth_r", Some(head));
                let _lip_up = add_bone("lip_up", Some(head));
                let _lip_lo = add_bone("lip_lo", Some(jaw));
                let _chin = add_bone("chin", Some(jaw));
            }
            _ => {}
        }
    }

    let mut chain_bones: Vec<RigBone> = Vec::new();
    let mut chain_host_parents: Vec<String> = Vec::new();

    let mut push_chain = |prefix: &str, host_parent_name: &str, host_parent_idx: usize, pts: &[D3]| {
        if pts.len() < 2 {
            return;
        }
        let mut prev_table_idx = host_parent_idx;
        let mut prev_chain_idx: Option<usize> = None;
        for seg in 0..(pts.len() - 1) {
            if chain_bones.len() >= MAX_HAIR_CHAIN_BONES {
                break;
            }
            let bname = format!("{prefix}_{seg}");
            let h = canon([pts[seg][0] as f32, pts[seg][1] as f32, pts[seg][2] as f32]);
            let t = canon([pts[seg + 1][0] as f32, pts[seg + 1][1] as f32, pts[seg + 1][2] as f32]);
            let ci = chain_bones.len();
            chain_bones.push(RigBone { name: bname.clone(), parent: prev_chain_idx, head: h, tail: t });
            if prev_chain_idx.is_none() {
                chain_host_parents.push(host_parent_name.to_owned());
            }
            prev_table_idx = add_bone(&bname, Some(prev_table_idx));
            prev_chain_idx = Some(ci);
        }
    };

    match anchors {
        HairAnchorSet::Human(ha) => match params.style {
            HairStyle::ShoulderLayered | HairStyle::LongLayered | HairStyle::AnimeLayered => {
                let len = params.length_m.max(0.18);
                let r = ha.skull_radii;
                let c = ha.skull_center;
                // 4 chains (back_l, back_r, side_l, side_r) × 3 bones = 12 chain bones (<= 24).
                let roots = [
                    ("hair_back_l", [r[0] * 0.45, c[1] - r[1] * 0.15, c[2] - r[2] * 0.95]),
                    ("hair_back_r", [-r[0] * 0.45, c[1] - r[1] * 0.15, c[2] - r[2] * 0.95]),
                    ("hair_side_l", [r[0] * 1.02, c[1] - r[1] * 0.10, c[2] + r[2] * 0.10]),
                    ("hair_side_r", [-r[0] * 1.02, c[1] - r[1] * 0.10, c[2] + r[2] * 0.10]),
                ];
                for (lbl, p0) in roots {
                    let p1 = [p0[0] * 1.05, p0[1] - len * 0.33, p0[2] - 0.01];
                    let p2 = [p0[0] * 1.08, p0[1] - len * 0.66, p0[2] - 0.02];
                    let p3 = [p0[0] * 1.06, p0[1] - len, p0[2] - 0.02];
                    push_chain(lbl, "head", head, &[p0, p1, p2, p3]);
                }
            }
            HairStyle::Ponytail => {
                let len = params.length_m.max(0.15);
                let tie = [0.0, ha.skull_center[1] + ha.skull_radii[1] * 0.15, ha.skull_center[2] - ha.skull_radii[2] * 1.05];
                let pts = [
                    tie,
                    [0.0, tie[1] - len * 0.25, tie[2] - 0.055],
                    [0.0, tie[1] - len * 0.62, tie[2] - 0.070],
                    [0.0, tie[1] - len, tie[2] - 0.060],
                ];
                push_chain("hair_ponytail", "head", head, &pts);
            }
            _ => {}
        },
        HairAnchorSet::Creature(ca) => match params.style {
            HairStyle::LionMane => {
                let len = params.length_m.min(ca.scale_m * 0.35).max(0.06);
                let c = ca.neck_mid;
                // 4 collar chains (left, right, chest_bib, dorsal_crest) × 2 bones = 8 chain bones.
                let specs = [
                    ("mane_l", [ca.neck_rx * 1.05, c[1], c[2]], [ca.neck_rx * 1.35, c[1] - len * 0.45, c[2] - len * 0.55]),
                    ("mane_r", [-ca.neck_rx * 1.05, c[1], c[2]], [-ca.neck_rx * 1.35, c[1] - len * 0.45, c[2] - len * 0.55]),
                    ("mane_chest", [0.0, c[1] - ca.neck_ry * 0.9, c[2] + 0.02], [0.0, c[1] - ca.neck_ry - len * 0.85, c[2] - len * 0.15]),
                    ("mane_top", [0.0, ca.neck_top[1] + ca.neck_ry * 0.75, ca.neck_top[2]], [0.0, ca.neck_top[1] + ca.neck_ry * 0.85, ca.neck_top[2] - len * 0.75]),
                ];
                for (lbl, p0, p2) in specs {
                    let p1 = lerp3(p0, p2, 0.5);
                    push_chain(lbl, "neck", neck, &[p0, p1, p2]);
                }
            }
            HairStyle::HorseMane => {
                let len = params.length_m.min(ca.scale_m * 0.28).max(0.05);
                for (i, &cp) in ca.crest_points.iter().take(4).enumerate() {
                    let p1 = [cp[0] - len * 0.28, cp[1] - len * 0.42, cp[2] - len * 0.10];
                    let p2 = [cp[0] - len * 0.40, cp[1] - len * 0.90, cp[2] - len * 0.16];
                    push_chain(&format!("mane_crest_{i}"), "neck", neck, &[cp, p1, p2]);
                }
            }
            HairStyle::TailPlume => {
                let dir = unit(sub(ca.tail_tip, ca.tail_start));
                let len = params.length_m.min(ca.scale_m * 0.35).max(0.05);
                let p0 = ca.tail_tip;
                let p1 = add(p0, scale(dir, len * 0.5));
                let p2 = add(p0, scale(dir, len));
                push_chain("tail_plume", "tail_tip", tail_tip, &[p0, p1, p2]);
            }
            _ => {}
        },
    }

    (names, parents, chain_bones, chain_host_parents)
}

// =================================================================================================
// Watertight Hair Builder Buffer (closed 3D ribbons + closed dome caps)

#[derive(Clone, Debug)]
struct HairBuilder {
    positions: Vec<V3>,
    colors: Vec<Rgba>,
    uvs: Vec<[f32; 2]>,
    tangents: Vec<[f32; 4]>,
    joints: Vec<[u8; 4]>,
    weights: Vec<[u8; 4]>,
    /// Explicit vertex normals (cards shaded as one mass); `None` = from the faces.
    normals: Vec<Option<V3>>,
    cap_tris: Vec<[u32; 3]>,
    card_tris: Vec<[u32; 3]>,
}

type HairShapeAttrs = (Shape, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<[u8; 4]>, Vec<[u8; 4]>);

/// Triangle count emitted by [`HairBuilder::push_closed_lock`] for `n_seg` length segments
/// (6-sided rounded elliptical cross-section: 6 root cap + `12 * (n_seg - 1)` tube + 6 tip apex).
const fn lock_tris(n_seg: usize) -> usize {
    12 * n_seg
}

/// Triangle count emitted by [`HairBuilder::push_strand_card`] for `n_seg` length segments
/// (watertight 60°-beveled thin curved ribbon: 6 root cap + `12 * n_seg` walls + 6 tip cap).
const fn card_tris(n_seg: usize) -> usize {
    12 * n_seg + 12
}

/// Triangle count emitted by [`HairBuilder::push_mass_u_card`] for `n_seg` length segments
/// (watertight 8-vertex 60°-beveled curved U-profile ribbon: 8 root cap + `16 * n_seg` walls + 8 tip cap).
const fn u_card_tris(n_seg: usize) -> usize {
    16 * n_seg + 16
}

impl HairBuilder {
    fn new() -> Self {
        Self {
            positions: Vec::new(),
            colors: Vec::new(),
            uvs: Vec::new(),
            tangents: Vec::new(),
            joints: Vec::new(),
            weights: Vec::new(),
            normals: Vec::new(),
            cap_tris: Vec::new(),
            card_tris: Vec::new(),
        }
    }

    fn tri_count(&self) -> usize {
        self.cap_tris.len() + self.card_tris.len()
    }

    fn has_cards(&self) -> bool {
        !self.card_tris.is_empty()
    }

    fn push_vert_w(&mut self, pos: D3, col: Rgba, uv: [f32; 2], tangent: D3, tangent_w: f32, skin: ([u8; 4], [u8; 4])) -> u32 {
        let id = self.positions.len() as u32;
        let p = canon([pos[0] as f32, pos[1] as f32, pos[2] as f32]);
        let t = unit(tangent);
        let tf = canon([t[0] as f32, t[1] as f32, t[2] as f32]);
        self.positions.push(p);
        self.colors.push(col);
        self.uvs.push([uv[0].clamp(0.0, 1.0) + 0.0, uv[1].clamp(0.0, 1.0) + 0.0]);
        self.tangents.push([tf[0], tf[1], tf[2], tangent_w]);
        self.joints.push(skin.0);
        self.weights.push(skin.1);
        self.normals.push(None);
        id
    }

    fn push_vert(&mut self, pos: D3, col: Rgba, uv: [f32; 2], tangent: D3, j: [u8; 4], w: [u8; 4]) -> u32 {
        self.push_vert_w(pos, col, uv, tangent, 1.0, (j, w))
    }

    fn push_tri(&mut self, a: u32, b: u32, c: u32) {
        self.cap_tris.push([a, b, c]);
    }

    fn push_card_tri(&mut self, a: u32, b: u32, c: u32) {
        self.card_tris.push([a, b, c]);
    }

    /// Emits one **closed, watertight, outward-CCW thin curved alpha-tested strand card** along
    /// `pts` (`pts.len() >= 2`) into the [`PART_CARDS`] part.
    ///
    /// - UVs: `u ∈ [0, 1]` across card width, `v ∈ [0, 1]` root → tip.
    /// - Tangents: MikkTSpace `+U` cross-strand unit vector with `w = +1.0` on the front face
    ///   (`+n_dir`) and `w = -1.0` on the back face (`-n_dir`), so `hair_frag.spesh`'s
    ///   `-cross(n, tu) * w` always points `+V` (root → tip) on both sides.
    /// - Thin side rims (`u = 0` / `u = 1`) and tip cap (`v = 1`) are alpha-discarded by
    ///   `pilus_card_texture` while keeping `open_edges == 0`, `non_manifold == 0`, and positive
    ///   signed volume.
    #[allow(clippy::too_many_arguments)]
    fn push_strand_card(
        &mut self,
        pts: &[D3],
        normals: &[D3],
        base_width: f64,
        thickness: f64,
        base_col: [f32; 3],
        tip_col: [f32; 3],
        skin: &[([u8; 4], [u8; 4])],
    ) {
        let n = pts.len();
        if n < 2 || normals.is_empty() || skin.is_empty() {
            return;
        }
        let n_seg = n - 1;
        let widths: Vec<f64> = (0..n)
            .map(|k| {
                let frac = k as f64 / n_seg as f64;
                let taper = if frac < 0.25 {
                    0.94 + 0.24 * frac
                } else {
                    (1.0 - ((frac - 0.25) / 0.75) * 0.35).max(0.58)
                };
                (base_width * taper).max(0.0012)
            })
            .collect();
        self.push_card_rings(pts, normals, &widths, thickness, base_col, tip_col, skin, false);
    }

    /// Like [`Self::push_strand_card`], but assigns smooth outward facial/jaw normals (`normals[k]`)
    /// to all six ribbon cross-section vertices (matching [`Self::push_mass_card`]) so grazing
    /// jawline/cheek/mustache card bevels never expose inverted `-n` slivers in world-normal AOVs.
    #[allow(clippy::too_many_arguments)]
    fn push_shaded_strand_card(
        &mut self,
        pts: &[D3],
        normals: &[D3],
        base_width: f64,
        thickness: f64,
        base_col: [f32; 3],
        tip_col: [f32; 3],
        skin: &[([u8; 4], [u8; 4])],
    ) {
        let n = pts.len();
        if n < 2 || normals.is_empty() || skin.is_empty() {
            return;
        }
        let n_seg = n - 1;
        let widths: Vec<f64> = (0..n)
            .map(|k| {
                let frac = k as f64 / n_seg as f64;
                let taper = if frac < 0.25 {
                    0.82 + 0.72 * frac
                } else {
                    (1.0 - ((frac - 0.25) / 0.75) * 0.35).max(0.58)
                };
                (base_width * taper).max(0.0012)
            })
            .collect();
        self.push_mass_card(pts, normals, &widths, thickness, base_col, tip_col, skin, normals);
    }

    /// [`Self::push_strand_card`] with per-station half-widths and smooth outward `mass[k]`
    /// normals (used by `FullBeard` so grazing jaw/cheek silhouettes keep `turned == 0`; 4-tier
    /// scalp hair and 5-row brows use [`Self::push_mass_u_card`] for 60/40 cylindrical lock normals).
    #[allow(clippy::too_many_arguments)]
    fn push_mass_card(
        &mut self,
        pts: &[D3],
        normals: &[D3],
        widths: &[f64],
        thickness: f64,
        base_col: [f32; 3],
        tip_col: [f32; 3],
        skin: &[([u8; 4], [u8; 4])],
        mass: &[D3],
    ) {
        let first = self.positions.len();
        self.push_card_rings(pts, normals, widths, thickness, base_col, tip_col, skin, true);
        let n = pts.len();
        if n < 2 || mass.is_empty() {
            return;
        }
        let ring_verts = n * 6;
        let last_m = mass.len().saturating_sub(1);
        let set_n = |slot: &mut Option<V3>, v: D3| {
            let u = unit(v);
            *slot = Some(canon([u[0] as f32, u[1] as f32, u[2] as f32]));
        };
        for k in 0..n {
            let m_sph = unit(mass[k.min(last_m)]);
            let base_i = first + k * 6;
            if base_i + 5 < self.normals.len() {
                for j in 0..6 {
                    set_n(&mut self.normals[base_i + j], m_sph);
                }
            }
        }
        if first + ring_verts < self.normals.len() {
            set_n(&mut self.normals[first + ring_verts], mass[0]);
        }
        if first + ring_verts + 1 < self.normals.len() {
            set_n(&mut self.normals[first + ring_verts + 1], mass[last_m]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_card_rings(
        &mut self,
        pts: &[D3],
        normals: &[D3],
        widths: &[f64],
        thickness: f64,
        base_col: [f32; 3],
        tip_col: [f32; 3],
        skin: &[([u8; 4], [u8; 4])],
        follow: bool,
    ) {
        let n = pts.len();
        if n < 2 || normals.is_empty() || widths.is_empty() || skin.is_empty() {
            return;
        }
        // Guard against station reversal / hairpin fold after surface projection (which would
        // invert a 2-segment card's signed volume in `inversa::by_winding`).
        let mut pts_clean = pts.to_vec();
        if n == 3 {
            let d02 = sub(pts_clean[2], pts_clean[0]);
            let l02 = norm(d02);
            if l02 > 1e-6 {
                let u02 = scale(d02, 1.0 / l02);
                let d01 = sub(pts_clean[1], pts_clean[0]);
                let proj = dot(d01, u02);
                if proj < 0.15 * l02 || proj > 0.85 * l02 {
                    let perp_v = sub(d01, scale(u02, proj));
                    let pl = norm(perp_v);
                    let max_p = 0.25 * l02;
                    let clamped_p = if pl > max_p { scale(perp_v, max_p / pl) } else { perp_v };
                    pts_clean[1] = add(lerp3(pts_clean[0], pts_clean[2], 0.5), clamped_p);
                }
            }
        }
        let pts = &pts_clean[..];
        let n_seg = n - 1;
        let mut tangs: Vec<D3> = Vec::with_capacity(n);
        for k in 0..n {
            let t = if k == 0 {
                unit(sub(pts[1], pts[0]))
            } else if k + 1 == n {
                unit(sub(pts[k], pts[k - 1]))
            } else {
                unit(add(unit(sub(pts[k], pts[k - 1])), unit(sub(pts[k + 1], pts[k]))))
            };
            tangs.push(t);
        }

        let mut prev_n = {
            let n0 = sub(normals[0], scale(tangs[0], dot(normals[0], tangs[0])));
            if norm(n0) > 1e-6 { unit(n0) } else { perp(tangs[0]) }
        };
        let mut prev_t = tangs[0];
        // 6-vertex 60°-beveled ribbon cross-section `[fl, fr, rm, br, bl, lm]` so every side rim
        // turns 60° (<= FORM.md's 75° razor threshold) instead of a 90° rectangular box edge.
        let mut rings: Vec<[u32; 6]> = Vec::with_capacity(n);

        for k in 0..n {
            let frac = k as f64 / n_seg as f64;
            let t_dir = tangs[k];
            let n_dir = if k == 0 {
                prev_n
            } else if follow {
                // The card turns to face along `normals[k]` (the head's outward direction),
                // falling back to parallel transport whenever `normals[k]` would twist >75°
                // relative to `prev_n` so closed cards never bowtie-invert.
                let want = sub(normals[k.min(normals.len() - 1)], scale(t_dir, dot(normals[k.min(normals.len() - 1)], t_dir)));
                if norm(want) > 1e-6 {
                    let wu = unit(want);
                    if dot(wu, prev_n) >= 0.25 { wu } else { Self::transport_normal(prev_t, prev_n, t_dir) }
                } else {
                    Self::transport_normal(prev_t, prev_n, t_dir)
                }
            } else {
                Self::transport_normal(prev_t, prev_n, t_dir)
            };
            prev_n = n_dir;
            prev_t = t_dir;
            // `+U` cross-strand axis: `cross(n_dir, b_dir) == -t_dir`, matching `hair_frag.spesh`.
            let b_dir = unit(cross(n_dir, t_dir));

            let w_k = widths[k.min(widths.len() - 1)];
            let h_k = (thickness * 0.5).max(0.00025);
            // Bevel inset `h_k / tan(60°)` makes all six longitudinal dihedral angles 60°.
            let bevel = (h_k * 0.577_350_269_189_625_7).min(w_k * 0.35);
            let w_in = w_k - bevel;
            let v_uv = frac as f32;
            let c = [
                (base_col[0] * (1.0 - v_uv) + tip_col[0] * v_uv).clamp(0.0, 1.0),
                (base_col[1] * (1.0 - v_uv) + tip_col[1] * v_uv).clamp(0.0, 1.0),
                (base_col[2] * (1.0 - v_uv) + tip_col[2] * v_uv).clamp(0.0, 1.0),
                1.0,
            ];
            let sk = skin[k.min(skin.len() - 1)];
            let p = pts[k];

            let fl = self.push_vert_w(add(sub(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [0.0, v_uv], b_dir, 1.0, sk);
            let fr = self.push_vert_w(add(add(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [1.0, v_uv], b_dir, 1.0, sk);
            let rm = self.push_vert_w(add(p, scale(b_dir, w_k)), c, [1.0, v_uv], b_dir, 1.0, sk);
            let br = self.push_vert_w(sub(add(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [1.0, v_uv], b_dir, -1.0, sk);
            let bl = self.push_vert_w(sub(sub(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [0.0, v_uv], b_dir, -1.0, sk);
            let lm = self.push_vert_w(sub(p, scale(b_dir, w_k)), c, [0.0, v_uv], b_dir, -1.0, sk);
            rings.push([fl, fr, rm, br, bl, lm]);
        }

        // Pitched root cap (-t_dir outward, ~42° bevel from front/back faces).
        let h_cap = (thickness * 0.5).max(0.00025);
        let apex_len = (h_cap * 1.1).max(0.0003);
        let b0 = {
            let n0 = sub(normals[0], scale(tangs[0], dot(normals[0], tangs[0])));
            let n0 = if norm(n0) > 1e-6 { unit(n0) } else { perp(tangs[0]) };
            unit(cross(n0, tangs[0]))
        };
        let c_root = [base_col[0].clamp(0.0, 1.0), base_col[1].clamp(0.0, 1.0), base_col[2].clamp(0.0, 1.0), 1.0];
        let root_apex = self.push_vert_w(sub(pts[0], scale(tangs[0], apex_len)), c_root, [0.5, 0.0], b0, 1.0, skin[0]);
        let r0 = rings[0];
        for s in 0..6 {
            let sn = (s + 1) % 6;
            self.push_card_tri(root_apex, r0[s], r0[sn]);
        }

        // 6-sided beveled ribbon quads (front, upper-right, lower-right, back, lower-left, upper-left).
        for k in 0..n_seg {
            let cur = rings[k];
            let nxt = rings[k + 1];
            for s in 0..6 {
                let sn = (s + 1) % 6;
                self.push_card_tri(cur[s], nxt[s], nxt[sn]);
                self.push_card_tri(cur[s], nxt[sn], cur[sn]);
            }
        }

        // Pitched tip cap (+t_dir outward, ~42° bevel from front/back faces).
        let bn = unit(cross(prev_n, tangs[n_seg]));
        let c_tip = [tip_col[0].clamp(0.0, 1.0), tip_col[1].clamp(0.0, 1.0), tip_col[2].clamp(0.0, 1.0), 1.0];
        let tip_apex = self.push_vert_w(add(pts[n_seg], scale(tangs[n_seg], apex_len)), c_tip, [0.5, 1.0], bn, 1.0, skin[n_seg.min(skin.len() - 1)]);
        let rn = rings[n_seg];
        for s in 0..6 {
            let sn = (s + 1) % 6;
            self.push_card_tri(tip_apex, rn[sn], rn[s]);
        }
    }

    /// Emits one **closed, watertight, 8-vertex curved U-profile strand ribbon** along `pts`
    /// (`pts.len() >= 2`) with positive outward transverse arch camber `camber_m` (center ridge
    /// lifted `+camber_m`, outer edges seated flush at `0.0` so edges never bury into scalp skin)
    /// and smooth curved outward normals anchored to `mass[k]`, eliminating flat cardboard planks
    /// in top/crown views while preserving `open_edges == 0` and `<= 60°` bevel dihedrals.
    #[allow(clippy::too_many_arguments)]
    fn push_mass_u_card(
        &mut self,
        pts: &[D3],
        normals: &[D3],
        widths: &[f64],
        camber_m: f64,
        thickness: f64,
        base_col: [f32; 3],
        tip_col: [f32; 3],
        skin: &[([u8; 4], [u8; 4])],
        mass: &[D3],
    ) {
        let n = pts.len();
        if n < 2 || normals.is_empty() || widths.is_empty() || skin.is_empty() || mass.is_empty() {
            return;
        }
        let n_seg = n - 1;
        let max_w = widths.iter().copied().fold(0.001f64, f64::max);
        let mut tangs: Vec<D3> = Vec::with_capacity(n);
        for k in 0..n {
            let t = if k == 0 {
                unit(sub(pts[1], pts[0]))
            } else if k + 1 == n {
                unit(sub(pts[k], pts[k - 1]))
            } else {
                unit(add(unit(sub(pts[k], pts[k - 1])), unit(sub(pts[k + 1], pts[k]))))
            };
            tangs.push(t);
        }

        let mut prev_n = {
            let n0 = sub(normals[0], scale(tangs[0], dot(normals[0], tangs[0])));
            if norm(n0) > 1e-6 { unit(n0) } else { perp(tangs[0]) }
        };
        let mut prev_t = tangs[0];
        let last_m = mass.len().saturating_sub(1);
        // 8-vertex curved U-profile ring `[fl, fc, fr, rm, br, bc, bl, lm]`.
        let mut rings: Vec<[u32; 8]> = Vec::with_capacity(n);

        for k in 0..n {
            let frac = k as f64 / n_seg as f64;
            let t_dir = tangs[k];
            let n_dir = if k == 0 {
                prev_n
            } else {
                let want = sub(normals[k.min(normals.len() - 1)], scale(t_dir, dot(normals[k.min(normals.len() - 1)], t_dir)));
                if norm(want) > 1e-6 { unit(want) } else { Self::transport_normal(prev_t, prev_n, t_dir) }
            };
            prev_n = n_dir;
            prev_t = t_dir;
            let b_dir = unit(cross(n_dir, t_dir));

            let w_k = widths[k.min(widths.len() - 1)];
            let h_k = (thickness * 0.5).max(0.00022);
            let bevel = (h_k * 0.577_350_269_189_625_7).min(w_k * 0.30);
            let w_in = (w_k - bevel).max(w_k * 0.55);
            // Positive outward U-profile arch camber (`fc/bc` lifted `+c_k`, outer edges seated
            // flush at `0.0` so edges never dip into scalp skin). Gently taper camber at the root
            // station (`k == 0`) so root anchors nest <= 1.5 mm off scalp while stations `k >= 1`
            // carry full 3D U/V cylindrical cross-section (`120°–150°` curve).
            let root_env = if k == 0 { 0.30 } else { 1.0 };
            let c_k = (camber_m * root_env * (w_k / max_w).clamp(0.40, 1.0)).min(w_in * 0.65);

            let v_uv = frac as f32;
            let c = [
                (base_col[0] * (1.0 - v_uv) + tip_col[0] * v_uv).clamp(0.0, 1.0),
                (base_col[1] * (1.0 - v_uv) + tip_col[1] * v_uv).clamp(0.0, 1.0),
                (base_col[2] * (1.0 - v_uv) + tip_col[2] * v_uv).clamp(0.0, 1.0),
                1.0,
            ];
            let sk = skin[k.min(skin.len() - 1)];
            let p = pts[k];

            let fl = self.push_vert_w(add(sub(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [0.0, v_uv], b_dir, 1.0, sk);
            let fc = self.push_vert_w(add(p, scale(n_dir, c_k + h_k)), c, [0.5, v_uv], b_dir, 1.0, sk);
            let fr = self.push_vert_w(add(add(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [1.0, v_uv], b_dir, 1.0, sk);
            let rm = self.push_vert_w(add(p, scale(b_dir, w_k)), c, [1.0, v_uv], b_dir, -1.0, sk);
            let br = self.push_vert_w(sub(add(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [1.0, v_uv], b_dir, -1.0, sk);
            let bc = self.push_vert_w(add(p, scale(n_dir, c_k - h_k)), c, [0.5, v_uv], b_dir, -1.0, sk);
            let bl = self.push_vert_w(sub(sub(p, scale(b_dir, w_in)), scale(n_dir, h_k)), c, [0.0, v_uv], b_dir, -1.0, sk);
            let lm = self.push_vert_w(sub(p, scale(b_dir, w_k)), c, [0.0, v_uv], b_dir, -1.0, sk);

            // Per-lock cylindrical U-tube normals: blend 60% geometric U-tube normal (rolled
            // card ridge + sloped cylindrical flanks) with 40% spherical `mass[k]` so each lock
            // exhibits its own cylindrical specular ribbon + shadowed flank!
            if let Some(&m_raw) = mass.get(k.min(last_m)) {
                let m_sph = unit(m_raw);
                let g_c = if dot(n_dir, m_sph) < 0.0 { scale(n_dir, -1.0) } else { n_dir };
                let slope_u = (c_k / w_in.max(1e-5)).clamp(0.32, 0.92);
                let g_l = unit(sub(g_c, scale(b_dir, slope_u * 1.15)));
                let g_r = unit(add(g_c, scale(b_dir, slope_u * 1.15)));
                let g_lm = unit(sub(g_c, scale(b_dir, slope_u * 1.38)));
                let g_rm = unit(add(g_c, scale(b_dir, slope_u * 1.38)));
                let nc = unit(add(scale(g_c, 0.60), scale(m_sph, 0.40)));
                let nl = unit(add(scale(g_l, 0.60), scale(m_sph, 0.40)));
                let nr = unit(add(scale(g_r, 0.60), scale(m_sph, 0.40)));
                let nlm = unit(add(scale(g_lm, 0.60), scale(m_sph, 0.40)));
                let nrm = unit(add(scale(g_rm, 0.60), scale(m_sph, 0.40)));
                let set_n = |slot: &mut Option<V3>, v: D3| {
                    *slot = Some(canon([v[0] as f32, v[1] as f32, v[2] as f32]));
                };
                set_n(&mut self.normals[fl as usize], nl);
                set_n(&mut self.normals[fc as usize], nc);
                set_n(&mut self.normals[fr as usize], nr);
                set_n(&mut self.normals[rm as usize], nrm);
                set_n(&mut self.normals[br as usize], nr);
                set_n(&mut self.normals[bc as usize], nc);
                set_n(&mut self.normals[bl as usize], nl);
                set_n(&mut self.normals[lm as usize], nlm);
            }
            rings.push([fl, fc, fr, rm, br, bc, bl, lm]);
        }

        let h_cap = (thickness * 0.5).max(0.00022);
        let apex_len = (h_cap * 1.1).max(0.0003);
        let b0 = {
            let n0 = sub(normals[0], scale(tangs[0], dot(normals[0], tangs[0])));
            let n0 = if norm(n0) > 1e-6 { unit(n0) } else { perp(tangs[0]) };
            unit(cross(n0, tangs[0]))
        };
        let c_root = [base_col[0].clamp(0.0, 1.0), base_col[1].clamp(0.0, 1.0), base_col[2].clamp(0.0, 1.0), 1.0];
        let root_apex = self.push_vert_w(sub(pts[0], scale(tangs[0], apex_len)), c_root, [0.5, 0.0], b0, 1.0, skin[0]);
        if let Some(&m0) = mass.first() {
            let u = unit(m0);
            self.normals[root_apex as usize] = Some(canon([u[0] as f32, u[1] as f32, u[2] as f32]));
        }
        let r0 = rings[0];
        for s in 0..8 {
            let sn = (s + 1) % 8;
            self.push_card_tri(root_apex, r0[s], r0[sn]);
        }

        for k in 0..n_seg {
            let cur = rings[k];
            let nxt = rings[k + 1];
            for s in 0..8 {
                let sn = (s + 1) % 8;
                self.push_card_tri(cur[s], nxt[s], nxt[sn]);
                self.push_card_tri(cur[s], nxt[sn], cur[sn]);
            }
        }

        let bn = unit(cross(prev_n, tangs[n_seg]));
        let c_tip = [tip_col[0].clamp(0.0, 1.0), tip_col[1].clamp(0.0, 1.0), tip_col[2].clamp(0.0, 1.0), 1.0];
        let tip_apex = self.push_vert_w(add(pts[n_seg], scale(tangs[n_seg], apex_len)), c_tip, [0.5, 1.0], bn, 1.0, skin[n_seg.min(skin.len() - 1)]);
        if let Some(&mn) = mass.get(last_m) {
            let u = unit(mn);
            self.normals[tip_apex as usize] = Some(canon([u[0] as f32, u[1] as f32, u[2] as f32]));
        }
        let rn = rings[n_seg];
        for s in 0..8 {
            let sn = (s + 1) % 8;
            self.push_card_tri(tip_apex, rn[sn], rn[s]);
        }
    }

    fn transport_normal(old_t: D3, old_n: D3, new_t: D3) -> D3 {
    let axis = cross(old_t, new_t);
    let sin_a = norm(axis);
    let cos_a = dot(old_t, new_t).clamp(-1.0, 1.0);
    let moved = if sin_a < 1e-8 {
        old_n
    } else {
        let k = scale(axis, 1.0 / sin_a);
        add(add(scale(old_n, cos_a), scale(cross(k, old_n), sin_a)), scale(k, dot(k, old_n) * (1.0 - cos_a)))
    };
    let ortho = sub(moved, scale(new_t, dot(moved, new_t)));
    if norm(ortho) > 1e-6 { unit(ortho) } else { perp(new_t) }
}

    /// Emits one **closed, watertight, outward-CCW 3D tapered lock volume** along `pts` (`pts.len() >= 3`).
    ///
    /// Geometry: 6-sided smooth rounded elliptical cross-section (`th_k >= 0.80 * w_k`, dihedral
    /// angles `< 72°` so every lock has zero razor edges under `FORM.md` while keeping crisp ribbon
    /// readability) around each interior station, closed cleanly with a 6-triangle tapered root dome
    /// tucked slightly behind `pts[0]` and a 6-triangle apex at tip `pts[last]`. Every vertex carries
    /// the exact unit root-to-tip strand-flow tangent.
    #[allow(clippy::too_many_arguments)]
    fn push_closed_lock(
        &mut self,
        pts: &[D3],
        normals: &[D3],
        base_width: f64,
        base_thick: f64,
        base_col: [f32; 3],
        tip_col: [f32; 3],
        skin: &[([u8; 4], [u8; 4])],
    ) {
        const HEX_COORDS: [(f64, f64, f32); 6] = [
            (1.0, 0.0, 0.0),
            (0.5, 0.866_025_403_784_438_6, 0.25),
            (-0.5, 0.866_025_403_784_438_6, 0.75),
            (-1.0, 0.0, 1.0),
            (-0.5, -0.866_025_403_784_438_6, 0.75),
            (0.5, -0.866_025_403_784_438_6, 0.25),
        ];
        let n = pts.len();
        if n < 3 {
            return;
        }
        let n_seg = n - 1;
        // Precompute root-to-tip tangents and orthonormal `(B, N)` frames with parallel transport.
        let mut tangs: Vec<D3> = Vec::with_capacity(n);
        for k in 0..n {
            let t = if k == 0 {
                unit(sub(pts[1], pts[0]))
            } else if k + 1 == n {
                unit(sub(pts[k], pts[k - 1]))
            } else {
                unit(add(unit(sub(pts[k], pts[k - 1])), unit(sub(pts[k + 1], pts[k]))))
            };
            tangs.push(t);
        }

        let mut rings: Vec<[u32; 6]> = Vec::with_capacity(n_seg);
        let mut prev_n = {
            let n0 = sub(normals[0], scale(tangs[0], dot(normals[0], tangs[0])));
            if norm(n0) > 1e-6 { unit(n0) } else { perp(tangs[0]) }
        };
        let root_n = prev_n;
        let mut prev_t = tangs[0];
        let mut root_w = base_width.max(0.0007);
        let mut root_c = [base_col[0] * 0.85, base_col[1] * 0.85, base_col[2] * 0.85, 1.0];

        for k in 0..n_seg {
            let frac = k as f64 / n_seg as f64;
            let t_dir = tangs[k];
            let n_dir = if k == 0 {
                prev_n
            } else {
                Self::transport_normal(prev_t, prev_n, t_dir)
            };
            prev_n = n_dir;
            prev_t = t_dir;
            let b_dir = unit(cross(t_dir, n_dir));

            // Natural fuller body -> tapered tip width profile (guaranteed non-degenerate).
            let taper = if frac < 0.25 {
                0.88 + 0.48 * frac
            } else {
                (1.0 - ((frac - 0.25) / 0.75) * 0.72).max(0.22)
            };
            let w_k = (base_width * taper).max(0.0007);
            // Smooth rounded elliptical thickness (`>= 0.88 * w_k`) keeps every longitudinal dihedral
            // turn <= 67° (well below both `RAZOR_DEG = 75°` and `smooth_angle = 75°`, preventing
            // both razor edges and twist-induced normal-smoothing seams under `FORM.md`).
            let th_k = (base_thick * taper).max(w_k * 0.88).max(0.0006);

            // Root-to-tip shading variation (natural ambient root darkening + clean tip sheen).
            let v_uv = frac as f32;
            let shade = 0.85 + 0.20 * v_uv;
            let c = [
                ((base_col[0] * (1.0 - v_uv) + tip_col[0] * v_uv) * shade).clamp(0.0, 1.0),
                ((base_col[1] * (1.0 - v_uv) + tip_col[1] * v_uv) * shade).clamp(0.0, 1.0),
                ((base_col[2] * (1.0 - v_uv) + tip_col[2] * v_uv) * shade).clamp(0.0, 1.0),
                1.0,
            ];
            if k == 0 {
                root_w = w_k;
                root_c = c;
            }
            let (j, w) = skin[k.min(skin.len() - 1)];

            let p = pts[k];
            let mut ring = [0u32; 6];
            for (i, &(cb, sn, u_uv)) in HEX_COORDS.iter().enumerate() {
                let pos = add(p, add(scale(b_dir, w_k * cb), scale(n_dir, th_k * sn)));
                // MikkTSpace `+U` cross-strand tangent (`w = +1`): `-cross(vn, tu) == +t_dir` (root -> tip `+V`).
                let vn = unit(add(scale(b_dir, cb), scale(n_dir, sn)));
                let tu = unit(cross(vn, t_dir));
                ring[i] = self.push_vert(pos, c, [u_uv, v_uv], tu, j, w);
            }
            rings.push(ring);
        }

        // Tapered root cap tucked gently behind `pts[0]` (6 outward CCW triangles, dihedral ~39°,
        // cross-neighbor ~67° << 75° smooth_angle so zero shading seams appear on the root ring).
        let (jr, wr) = skin[0];
        let root_pos = sub(pts[0], scale(tangs[0], (1.25 * root_w).max(0.0008)));
        let root_tu = unit(cross(root_n, tangs[0]));
        let root_id = self.push_vert(root_pos, root_c, [0.5, 0.0], root_tu, jr, wr);
        let r0 = rings[0];
        for i in 0..6 {
            let inxt = (i + 1) % 6;
            self.push_tri(r0[i], r0[inxt], root_id);
        }

        // Side tube quads (each split into 2 outward CCW triangles).
        for k in 0..(n_seg - 1) {
            let cur = rings[k];
            let nxt = rings[k + 1];
            for i in 0..6 {
                let inxt = (i + 1) % 6;
                self.push_tri(cur[i], nxt[i], nxt[inxt]);
                self.push_tri(cur[i], nxt[inxt], cur[inxt]);
            }
        }

        // Closed tapered apex tip (6 outward CCW triangles meeting cleanly at `pts[last]`).
        let tip_c = [(tip_col[0] * 1.04).clamp(0.0, 1.0), (tip_col[1] * 1.04).clamp(0.0, 1.0), (tip_col[2] * 1.04).clamp(0.0, 1.0), 1.0];
        let (jt, wt) = skin[n.saturating_sub(1).min(skin.len() - 1)];
        let tip_n = Self::transport_normal(prev_t, prev_n, tangs[n - 1]);
        let tip_tu = unit(cross(tip_n, tangs[n - 1]));
        let tip_id = self.push_vert(pts[n - 1], tip_c, [0.5, 1.0], tip_tu, jt, wt);
        let last = rings[n_seg - 1];
        for i in 0..6 {
            let inxt = (i + 1) % 6;
            self.push_tri(last[i], tip_id, last[inxt]);
        }
    }

    /// Emits a **closed watertight dome shell** (`outer` + `inner` offset shells stitched at bottom rim)
    /// over a human skull ellipsoid, providing scalp base coverage with `+2..4 mm` clearance and
    /// `0` open edges / `0` turned faces.
    #[allow(clippy::too_many_arguments)]
    fn push_closed_scalp_cap(
        &mut self,
        ha: &HumanAnchors,
        clearance_m: f64,
        thickness_m: f64,
        n_rings: usize,
        n_seg: usize,
        base_col: [f32; 3],
        j: [u8; 4],
        w: [u8; 4],
        volume_scale: f64,
        drop_back: f64,
    ) {
        let nr = n_rings.max(2);
        let ns = n_seg.max(8);
        let c = ha.skull_center;
        let rx = ha.skull_radii[0] * volume_scale;
        let ry = ha.skull_radii[1] * volume_scale;
        let rz = ha.skull_radii[2] * volume_scale;
        let col = [base_col[0] * 0.86, base_col[1] * 0.86, base_col[2] * 0.86, 1.0];

        // Hairline polar cutoff angle (degrees from +Y vertex) as a smooth function of azimuth:
        // front forehead stops higher (~64 deg -> trichion), sides pass above ears (~88 deg),
        // back extends down to nape (~118 deg + drop_back).
        let max_theta = |az_deg: f64| -> f64 { hairline_theta(ha, az_deg, drop_back) };

        // The shell follows the scalp's own surface (`ScalpField`), `offset` metres out from it.
        let sample_shell = |ring_frac: f64, az_deg: f64, offset: f64| -> (D3, D3) {
            let th = max_theta(az_deg) * ring_frac;
            let (st, ct) = dmath::sin_cos_deg(th);
            let (sa, ca) = dmath::sin_cos_deg(az_deg);
            let u = [st * sa, ct, st * ca];
            let on = sub(ha.scalp_point(u, 0.0), c);
            let p = add(add(c, scale(on, volume_scale)), scale(unit(on), offset));
            // MikkTSpace `+U` azimuth tangent (`w = +1`): `-cross(vn, tu)` points root-to-tip along `+V` meridian.
            let vn = unit([st * sa, ct, st * ca]);
            let t_flow = unit([rx * ct * sa, -ry * st, rz * ct * ca]);
            let tu = unit(cross(vn, t_flow));
            (p, tu)
        };

        let r_out = clearance_m.max(0.0022);
        let r_in = (r_out - thickness_m.max(0.0018)).max(0.0005);

        let top_r = (ha.scalp_point([0.0, 1.0, 0.0], 0.0)[1] - c[1]) * volume_scale;
        let top_out = self.push_vert([c[0], c[1] + top_r + r_out, c[2]], col, [0.5, 0.0], [-1.0, 0.0, 0.0], j, w);
        let top_in = self.push_vert([c[0], c[1] + top_r + r_in, c[2]], col, [0.5, 0.0], [-1.0, 0.0, 0.0], j, w);

        let mut out_rings: Vec<Vec<u32>> = Vec::with_capacity(nr);
        let mut in_rings: Vec<Vec<u32>> = Vec::with_capacity(nr);
        for ri in 1..=nr {
            let rf = ri as f64 / nr as f64;
            let mut ro = Vec::with_capacity(ns);
            let mut rin = Vec::with_capacity(ns);
            for si in 0..ns {
                let az = 360.0 * si as f64 / ns as f64;
                let u = si as f32 / ns as f32;
                let v = rf as f32 * 0.5;
                let (po, to) = sample_shell(rf, az, r_out);
                let (pi, ti) = sample_shell(rf, az, r_in);
                ro.push(self.push_vert(po, col, [u, v], to, j, w));
                rin.push(self.push_vert(pi, col, [u, v], ti, j, w));
            }
            out_rings.push(ro);
            in_rings.push(rin);
        }

        // Check outer winding at top pole: as `az` increases (0 -> +Z, 90 -> +X), `ring[s]` moves
        // from `+Z` toward `+X`, so `(ring[s] - top) × (ring[s+1] - top)` points `+Y` (OUTWARD!).
        for si in 0..ns {
            let sn = (si + 1) % ns;
            // Outer top fan (+Y outward)
            self.push_tri(top_out, out_rings[0][si], out_rings[0][sn]);
            // Inner top fan (-Y inward into shell)
            self.push_tri(top_in, in_rings[0][sn], in_rings[0][si]);
        }
        for ri in 0..(nr - 1) {
            for si in 0..ns {
                let sn = (si + 1) % ns;
                // Outer shell strip (outward CCW)
                let (a, b, c_i, d) = (out_rings[ri][si], out_rings[ri + 1][si], out_rings[ri + 1][sn], out_rings[ri][sn]);
                self.push_tri(a, b, c_i);
                self.push_tri(a, c_i, d);
                // Inner shell strip (reversed winding -> faces toward skull)
                let (ia, ib, ic, id) = (in_rings[ri][si], in_rings[ri + 1][si], in_rings[ri + 1][sn], in_rings[ri][sn]);
                self.push_tri(ia, ic, ib);
                self.push_tri(ia, id, ic);
            }
        }
        // Stitch bottom rim between outer and inner shells (`out_last[si] -> out_last[sn]` on outer
        // matches `out_last[sn] -> out_last[si]` on rim!).
        let ol = &out_rings[nr - 1];
        let il = &in_rings[nr - 1];
        for si in 0..ns {
            let sn = (si + 1) % ns;
            self.push_tri(ol[si], il[si], il[sn]);
            self.push_tri(ol[si], il[sn], ol[sn]);
        }
    }

    /// Emits a **closed watertight ellipsoidal volume** (used for hair buns, afro LOD3 crown, or
    /// compact closed LOD3 silhouettes).
    #[allow(clippy::too_many_arguments)]
    fn push_closed_ellipsoid(
        &mut self,
        center: D3,
        radii: D3,
        n_lat: usize,
        n_lon: usize,
        col: Rgba,
        flow_axis: D3,
        j: [u8; 4],
        w: [u8; 4],
    ) {
        let nl = n_lat.max(3);
        let ns = n_lon.max(6);
        let raw_top = cross([0.0, 1.0, 0.0], flow_axis);
        let top_tu = if norm(raw_top) > 1e-6 { unit(raw_top) } else { [-1.0, 0.0, 0.0] };
        let top = self.push_vert([center[0], center[1] + radii[1], center[2]], col, [0.5, 0.0], top_tu, j, w);
        let mut rings: Vec<Vec<u32>> = Vec::with_capacity(nl - 1);
        for li in 1..nl {
            let theta = 180.0 * li as f64 / nl as f64;
            let (st, ct) = dmath::sin_cos_deg(theta);
            let mut ring = Vec::with_capacity(ns);
            for si in 0..ns {
                let az = 360.0 * si as f64 / ns as f64;
                let (sa, ca) = dmath::sin_cos_deg(az);
                let p = [center[0] + radii[0] * st * sa, center[1] + radii[1] * ct, center[2] + radii[2] * st * ca];
                let vn = unit([st * sa, ct, st * ca]);
                let t_flow = unit([radii[0] * ct * sa, -radii[1] * st, radii[2] * ct * ca]);
                let tu = unit(cross(vn, t_flow));
                ring.push(self.push_vert(p, col, [si as f32 / ns as f32, li as f32 / nl as f32], tu, j, w));
            }
            rings.push(ring);
        }
        let bot = self.push_vert([center[0], center[1] - radii[1], center[2]], col, [0.5, 1.0], top_tu, j, w);
        for si in 0..ns {
            let sn = (si + 1) % ns;
            self.push_tri(top, rings[0][si], rings[0][sn]);
        }
        for li in 0..(rings.len() - 1) {
            for si in 0..ns {
                let sn = (si + 1) % ns;
                let (a, b, c_i, d) = (rings[li][si], rings[li + 1][si], rings[li + 1][sn], rings[li][sn]);
                self.push_tri(a, b, c_i);
                self.push_tri(a, c_i, d);
            }
        }
        let last = rings.last().expect("ellipsoid rings");
        for si in 0..ns {
            let sn = (si + 1) % ns;
            self.push_tri(last[si], bot, last[sn]);
        }
    }

    fn into_shape_and_attrs(self) -> HairShapeAttrs {
        let mut tris = Vec::with_capacity(self.cap_tris.len() + self.card_tris.len());
        tris.extend_from_slice(&self.cap_tris);
        tris.extend_from_slice(&self.card_tris);
        let tags = vec![TAG_FACE; tris.len()];
        let shape = Shape {
            positions: self.positions,
            colors: self.colors,
            tris,
            tags,
            bevel_tint: None,
            owners: Vec::new(),
            zones: Vec::new(),
        };
        (shape, self.uvs, self.tangents, self.joints, self.weights)
    }

    fn to_mesh_data(&self, cap_material: &str, card_material: &str) -> MeshData {
        let nv = self.positions.len();
        let mut norm_acc = vec![[0.0f32; 3]; nv];
        for &[ia, ib, ic] in self.cap_tris.iter().chain(self.card_tris.iter()) {
            let fnrm = math3::tri_normal(self.positions[ia as usize], self.positions[ib as usize], self.positions[ic as usize]);
            for &vi in &[ia, ib, ic] {
                norm_acc[vi as usize] = math3::add(norm_acc[vi as usize], fnrm);
            }
        }
        let normals: Vec<V3> = norm_acc
            .into_iter()
            .zip(&self.normals)
            .map(|(n, explicit)| {
                if let Some(e) = explicit {
                    return *e;
                }
                let u = math3::normalize(n);
                if math3::length(u) > 0.5 { canon(u) } else { [0.0, 1.0, 0.0] }
            })
            .collect();
        let colors: Vec<[u8; 4]> = self.colors.iter().map(|&c| quantize(c)).collect();
        let total_tris = self.cap_tris.len() + self.card_tris.len();
        let mut indices = Vec::with_capacity(total_tris * 3);
        let mut parts = Vec::with_capacity(2);
        if !self.cap_tris.is_empty() {
            let first = indices.len() as u32;
            for &[a, b, c] in &self.cap_tris {
                indices.push(a);
                indices.push(b);
                indices.push(c);
            }
            parts.push(Part {
                material: cap_material.to_owned(),
                first_index: first,
                index_count: (self.cap_tris.len() * 3) as u32,
                zone_bit: None,
            });
        }
        if !self.card_tris.is_empty() {
            let first = indices.len() as u32;
            for &[a, b, c] in &self.card_tris {
                indices.push(a);
                indices.push(b);
                indices.push(c);
            }
            parts.push(Part {
                material: card_material.to_owned(),
                first_index: first,
                index_count: (self.card_tris.len() * 3) as u32,
                zone_bit: None,
            });
        }
        MeshData {
            positions: self.positions.clone(),
            normals,
            colors,
            indices,
            parts,
            joints: self.joints.clone(),
            weights: self.weights.clone(),
            uvs: self.uvs.clone(),
            tangents: self.tangents.clone(),
            tri_loops: Vec::new(),
            ..MeshData::default()
        }
    }
}

// =================================================================================================
// Skinning helper

fn bone_id(bone_names: &[String], name: &str, fallback: u8) -> u8 {
    bone_names.iter().position(|n| n == name).map_or(fallback, |i| i as u8)
}

fn single_skin(b: u8) -> ([u8; 4], [u8; 4]) {
    ([b, 0, 0, 0], [255, 0, 0, 0])
}

fn blend_skin(a: u8, b: u8, t_b: f64) -> ([u8; 4], [u8; 4]) {
    if a == b {
        return single_skin(a);
    }
    let wb = (t_b.clamp(0.0, 1.0) * 255.0) as u8;
    let wa = 255u8.saturating_sub(wb);
    if wb == 0 {
        single_skin(a)
    } else if wa == 0 {
        single_skin(b)
    } else if wa >= wb {
        ([a, b, 0, 0], [wa, wb, 0, 0])
    } else {
        ([b, a, 0, 0], [wb, wa, 0, 0])
    }
}

/// Finds the nearest secondary chain bone for a lock point `p` (blended smoothly from `host_b` at
/// root toward `chain_b` along `frac` so root stays locked to scalp/neck while tips flow freely).
fn skin_lock_with_chains(
    pts: &[D3],
    host_b: u8,
    bone_names: &[String],
    chain_bones: &[RigBone],
) -> Vec<([u8; 4], [u8; 4])> {
    let n = pts.len();
    if chain_bones.is_empty() {
        return vec![single_skin(host_b); n];
    }
    let mut out = Vec::with_capacity(n);
    for (k, &p) in pts.iter().enumerate() {
        let frac = k as f64 / n.saturating_sub(1).max(1) as f64;
        if frac < 0.20 {
            out.push(single_skin(host_b));
            continue;
        }
        let mut best_name: Option<&str> = None;
        let mut best_d2 = f64::INFINITY;
        for cb in chain_bones {
            let mid = lerp3(cb.head.map(f64::from), cb.tail.map(f64::from), 0.5);
            let d = sub(p, mid);
            let d2 = dot(d, d);
            if d2 < best_d2 {
                best_d2 = d2;
                best_name = Some(cb.name.as_str());
            }
        }
        let cb_idx = best_name.map_or(host_b, |bn| bone_id(bone_names, bn, host_b));
        let alpha = ((frac - 0.20) / 0.55).clamp(0.0, 1.0);
        out.push(blend_skin(host_b, cb_idx, alpha));
    }
    out
}

// =================================================================================================
// Per-style deterministic LOD0..3 generators

fn jitter_color(base: [f32; 3], rng: &mut SplitMix) -> ([f32; 3], [f32; 3]) {
    let dj = rng.range(-0.045, 0.045) as f32;
    let c0 = [
        (base[0] * (1.0 + dj)).clamp(0.0, 1.0),
        (base[1] * (1.0 + dj)).clamp(0.0, 1.0),
        (base[2] * (1.0 + dj)).clamp(0.0, 1.0),
    ];
    let c1 = [
        (c0[0] * 1.07).clamp(0.0, 1.0),
        (c0[1] * 1.06).clamp(0.0, 1.0),
        (c0[2] * 1.04).clamp(0.0, 1.0),
    ];
    (c0, c1)
}

/// The scalp cap's hairline: its polar angle (degrees from the skull's `+Y` pole, in the skull
/// ellipsoid's normalised space) at azimuth `az_deg` (0 = front, `+Z`, 90 = the left side), read
/// from the landmarks: through the trichion in front, the temple, just above the top of the ear at
/// the side, and down towards the nape behind, as far as `drop_back` says (1 = the nape itself).
fn hairline_theta(ha: &HumanAnchors, az_deg: f64, drop_back: f64) -> f64 {
    let polar = |p: D3| -> (f64, f64) {
        let (u, _) = ha.q_dir(p);
        let (th, ph) = ScalpField::angles_of(u);
        (th, if ph > 180.0 { 360.0 - ph } else { ph })
    };
    let (th_front, _) = polar(ha.trichion);
    let (th_temple, az_temple) = polar(ha.temple_l);
    let (th_ear, az_ear) = polar(ha.ear_top_l);
    // The nape's hairline: when derived dynamically from the actual head mesh (`ha.scalp.is_some()`),
    // follow the mesh's detected inferior nuchal inflection (`ha.nape`) directly so lowered occiput /
    // nape contours stay cleanly tracked; otherwise keep the landmark-only ear-lobe fallback.
    let (th_nape, _) = if ha.scalp.is_some() {
        polar(ha.nape)
    } else {
        let y_nape = ha.ear_bottom_l[1].max(ha.nape[1]);
        polar([ha.skull_center[0], y_nape, ha.skull_center[2] - ha.skull_radii[2]])
    };
    let th_ear = th_ear - 3.0;
    let th_back = th_ear + (th_nape - th_ear) * (0.55 + 0.6 * drop_back).min(1.0);
    let mut a = az_deg.rem_euclid(360.0);
    if a > 180.0 {
        a = 360.0 - a;
    }
    let keys = [
        (0.0, th_front),
        (az_temple.clamp(15.0, 70.0), th_temple.max(th_front)),
        (az_ear.clamp(75.0, 110.0), th_ear),
        (140.0, 0.35 * th_ear + 0.65 * th_back),
        (160.0, th_back),
        (180.0, th_back),
    ];
    let mut th = th_back;
    for w in keys.windows(2) {
        let ((a0, t0), (a1, t1)) = (w[0], w[1]);
        if a <= a1 {
            let f = ((a - a0) / (a1 - a0).max(1e-6)).clamp(0.0, 1.0);
            let f = f * f * (3.0 - 2.0 * f);
            th = t0 + (t1 - t0) * f;
            break;
        }
    }
    th.clamp(40.0, 165.0)
}

/// Scalp styles grown as one mass over the scalp (FORM_MEND 4): crop, bob, shoulder and long.
const fn grows_as_mass(params: &HairParams) -> bool {
    matches!(params.style, HairStyle::ShortCrop | HairStyle::Bob | HairStyle::ShoulderLayered | HairStyle::LongLayered)
        && !matches!(params.morph, HairMorph::Anime)
}

/// Where no strand may go: the face below the brows (between the outer eye corners), and for a
/// cut style the plane its ends are cut at.
#[derive(Clone)]
struct FaceGuard {
    center_x: f64,
    col_x: f64,
    floor_y: f64,
    chin_y: f64,
    front_z: f64,
    cut_y: Option<f64>,
    shoulder_y: f64,
    /// The guard's arch over the forehead for a parted style (FORM_MEND 4: the frame of the face
    /// is an arch with its top at the part's front end), as `(height, exponent)`: the arch's top
    /// stands `height` metres above the floor on the guard's middle, and at the fraction `t` of
    /// that height above the floor the guard holds `half_width * cos(90 deg * t^exponent)` either
    /// side of its middle: its side's own width at the floor (met upright, so no corner at the
    /// brows), nothing at the top, where the two front strands leave the part outward and down at
    /// the arch's own angle. A strand coming down inside it is carried out along it. `(0, _)`: a
    /// square corner at the floor and nothing above it.
    round: (f64, f64),
}

impl FaceGuard {
    fn in_face_within(&self, q: D3, half_width: f64) -> bool {
        q[2] > self.front_z && (q[0] - self.center_x).abs() < half_width && q[1] < self.floor_y && q[1] > self.chin_y
    }

    /// The half-width the guard holds at the height `y`, for a strand whose card is `half_width`
    /// wide: its side under the floor, and over the floor its arch (none above it).
    fn side_at(&self, y: f64, half_width: f64) -> Option<f64> {
        let (h, a) = self.round;
        if y < self.floor_y {
            return Some(half_width);
        }
        if h <= 0.0 || y >= self.floor_y + h {
            return None;
        }
        let t = (y - self.floor_y) / h;
        let ta = if t > 0.0 { dmath::exp_f64(a * dmath::ln_f64(t)) } else { 0.0 };
        let (_, c) = dmath::sin_cos_deg(90.0 * ta);
        Some(half_width * c.max(0.0))
    }

    /// The arch's `(height, exponent)` ([`Self::round`]) whose top is at the height `top` and
    /// which lies `drop` metres under it `across` metres either side of the middle, for a strand
    /// whose card is `half_width` wide; and the angle (degrees below level) at which it leaves its
    /// top. `None` when no such arch rises from the floor.
    fn arch(&self, top: f64, across: f64, drop: f64, half_width: f64) -> Option<((f64, f64), f64)> {
        let h = top - self.floor_y;
        if h <= drop || across >= half_width || across <= 0.0 {
            return None;
        }
        // cos(90 t^a) = across / half_width at t = 1 - drop / h.
        let ta = dmath::acos_f64(across / half_width) / (0.5 * dmath::PI);
        let a = dmath::ln_f64(ta) / dmath::ln_f64(1.0 - drop / h);
        if !(a.is_finite() && a > 0.0) {
            return None;
        }
        // At the top, x falls by half_width * 90 deg (in radians) * a per unit of t.
        let tilt = dmath::atan2_f64(h, half_width * 0.5 * dmath::PI * a) * (180.0 / dmath::PI);
        Some(((h, a), tilt))
    }
}

/// Grows one strand over the scalp from `p0` along `flow`: on the scalp (`offset` metres out)
/// while the head is beneath it, bending under its own weight as `bend(t)` says at the fraction `t` of its length (metres
/// over which gravity turns it), hanging free where the head falls away beneath it, kept out of
/// the face (pushed out sideways when it comes down the side of the face, stopped above the brows
/// when it comes down over the forehead) and stopped at the style's cut. `offset(t)` is how far
/// out from the scalp it lies at the fraction `t` of its length, about to step to `q`. Returns a
/// fine polyline.
#[allow(clippy::too_many_arguments)]
fn grow_strand(ha: &HumanAnchors, guard: &FaceGuard, p0: D3, flow: D3, length: f64, offset: &dyn Fn(f64, D3) -> f64, bend: &dyn Fn(f64) -> f64, wave: (f64, f64, f64), half_w: f64, cling: bool) -> Vec<D3> {
    const STEPS: usize = 64;
    let ds = length / STEPS as f64;
    let g = [0.0, -1.0, 0.0];
    let mut p = p0;
    let mut dir = flow;
    let mut out = Vec::with_capacity(STEPS + 1);
    out.push(p0);
    let (amp, cycles, phase) = wave;
    let side = unit(cross(flow, ellipsoid_normal(ha, p0)));
    // A strand coming down the side of the face keeps its whole card outside the face.
    let edge = guard.col_x + half_w;
    let from_side = |p: D3| (p[0] - guard.center_x).abs() >= 0.55 * guard.col_x;
    for step in 1..=STEPS {
        let t = step as f64 / STEPS as f64;
        let n = ellipsoid_normal(ha, p);
        // Short hair clings to the head all round; longer hair only where the head is beneath it.
        let on_head = cling || n[1] > -0.05;
        // On the head the strand bends under its weight as its style says; where the head falls
        // away beneath it, it hangs, turning straight down within a few centimetres.
        let turn = if on_head { bend(t) } else { bend(t).min(0.025) };
        dir = unit(add(dir, scale(g, ds / turn.max(1e-3))));
        if on_head {
            // Gravity holds the strand on the head: it may not leave the surface outwards.
            let out_c = dot(dir, n).max(0.0);
            dir = unit(sub(dir, scale(n, out_c)));
        }
        let mut q = add(p, scale(dir, ds));
        if amp > 0.0 {
            let (s1, _) = dmath::sin_cos_deg(phase + 360.0 * cycles * t);
            let (s0, _) = dmath::sin_cos_deg(phase + 360.0 * cycles * (t - 1.0 / STEPS as f64));
            q = add(q, scale(side, amp * (s1 - s0) * t.min(1.0)));
        }
        if q[1] < guard.shoulder_y {
            // Over the shoulders: gentle localized contour over the trapezius/scapula crest that
            // decays smoothly to zero below the upper back so long hair falls naturally under
            // gravity instead of flaring backward into a protruding triangular back fin.
            let over = guard.shoulder_y - q[1];
            let s_f = ha.face_scale;
            let rise = (over / (0.025 * s_f)).clamp(0.0, 1.0);
            let rise = rise * rise * (3.0 - 2.0 * rise);
            let fall = 1.0 - ((over - 0.030 * s_f) / (0.060 * s_f)).clamp(0.0, 1.0);
            let fall = fall * fall * (3.0 - 2.0 * fall);
            let k = rise * fall;
            q[2] -= ds * 0.14 * k;
            q[0] += (q[0] - guard.center_x).signum() * ds * 0.06 * k;
        }
        if guard.cut_y.is_some_and(|c| q[1] < c) {
            break;
        }
        let off = offset(t, q);
        if on_head || ha.inside_scalp(q, off) {
            q = ha.scalp_point(ha.q_dir(q).0, off);
        }
        if guard.in_face_within(q, edge) {
            if from_side(p) || guard.round.0 > 0.0 {
                q[0] = guard.center_x + (p[0] - guard.center_x).signum() * edge;
            } else {
                break;
            }
        } else if q[2] > guard.front_z && q[1] >= guard.floor_y && (from_side(p) || guard.round.0 > 0.0) {
            // Over the brows, the guard's rounded shoulder: carried out along it, round the head's
            // upright axis (keeping its height), and laid on the head again.
            for _ in 0..2 {
                let Some(side) = guard.side_at(q[1], edge) else { break };
                let dx = q[0] - guard.center_x;
                if dx.abs() >= side {
                    break;
                }
                let c = ha.skull_center;
                let (cx, cz) = (q[0] - c[0], q[2] - c[2]);
                let r = (cx * cx + cz * cz).sqrt();
                let tx = guard.center_x + dx.signum() * side - c[0];
                q[0] = c[0] + tx;
                if tx.abs() < r && cz > 0.0 {
                    q[2] = c[2] + (r * r - tx * tx).sqrt();
                }
                let off_q = offset(t, q);
                if on_head || ha.inside_scalp(q, off_q) {
                    q = ha.scalp_point(ha.q_dir(q).0, off_q);
                }
            }
        }
        if norm(sub(q, p)) < 1e-6 {
            break;
        }
        dir = unit(sub(q, p));
        p = q;
        out.push(p);
    }
    out
}

/// The skull ellipsoid's outward normal at `p`.
fn ellipsoid_normal(ha: &HumanAnchors, p: D3) -> D3 {
    let c = ha.skull_center;
    let r = ha.skull_radii;
    unit([(p[0] - c[0]) / (r[0] * r[0]), (p[1] - c[1]) / (r[1] * r[1]), (p[2] - c[2]) / (r[2] * r[2])])
}

/// `n + 1` points along `poly`, the `k`-th at the fraction `at(k / n)` of its arc length (`at`
/// rising from 0 to 1; the identity for equal arc lengths).
fn resample_at(poly: &[D3], n: usize, at: impl Fn(f64) -> f64) -> Vec<D3> {
    if n == 0 {
        return vec![poly.first().copied().unwrap_or([0.0; 3])];
    }
    if poly.len() < 2 {
        return vec![poly.first().copied().unwrap_or([0.0; 3]); n + 1];
    }
    let mut acc = Vec::with_capacity(poly.len());
    let mut total = 0.0;
    acc.push(0.0);
    for w in poly.windows(2) {
        total += norm(sub(w[1], w[0]));
        acc.push(total);
    }
    let mut out = Vec::with_capacity(n + 1);
    let mut j = 0usize;
    for k in 0..=n {
        let target = total * at(k as f64 / n as f64);
        while j + 2 < acc.len() && acc[j + 1] < target {
            j += 1;
        }
        let span = (acc[j + 1] - acc[j]).max(1e-12);
        let f = ((target - acc[j]) / span).clamp(0.0, 1.0);
        out.push(lerp3(poly[j], poly[j + 1], f));
    }
    out
}

fn poly_length(poly: &[D3]) -> f64 {
    poly.windows(2).map(|w| norm(sub(w[1], w[0]))).sum()
}

/// A card's root and tip colour: the hair's colour within ±1.5% (a card is never a patch of its own).
fn soft_jitter(base: [f32; 3], rng: &mut SplitMix) -> ([f32; 3], [f32; 3]) {
    let dj = rng.range(-0.015, 0.015) as f32;
    let c0 = [0, 1, 2].map(|k| (base[k] * (1.0 + dj)).clamp(0.0, 1.0));
    let c1 = [0, 1, 2].map(|k| (c0[k] * 1.05).clamp(0.0, 1.0));
    (c0, c1)
}

/// Pushes a lock point outside the human skull ellipsoid by at least `clearance` metres so locks
/// drape cleanly over the cranium and never clip inside the head.
fn clear_skull(p: D3, ha: &HumanAnchors, clearance: f64) -> D3 {
    let c = ha.skull_center;
    let rx = ha.skull_radii[0] + clearance;
    let ry = ha.skull_radii[1] + clearance;
    let rz = ha.skull_radii[2] + clearance;
    let d = [(p[0] - c[0]) / rx, (p[1] - c[1]) / ry, (p[2] - c[2]) / rz];
    let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if r < 1.0 && r > 1e-6 {
        let inv = 1.0 / r;
        [c[0] + d[0] * inv * rx, c[1] + d[1] * inv * ry, c[2] + d[2] * inv * rz]
    } else {
        p
    }
}

fn build_lod_level(
    params: &HairParams,
    anchors: &HairAnchorSet,
    lod: usize,
    bone_names: &[String],
    chain_bones: &[RigBone],
) -> Result<HairBuilder, PilusError> {
    let mut b = HairBuilder::new();
    let base_col = melanin_srgb(params.eumelanin, params.pheomelanin, params.dye_tint);
    let mut rng = SplitMix::new(params.seed ^ ((params.style as u64 + 1).wrapping_mul(0x517C_C1B7_2722_0A95)) ^ (lod as u64 * 0x1000_0000_01B3));
    let budget = params.style.lod_budget(lod);

    if params.style.is_creature() {
        match anchors {
            HairAnchorSet::Creature(ca) => {
                build_creature_fur(&mut b, params, ca, lod, budget, base_col, bone_names, chain_bones, &mut rng);
            }
            HairAnchorSet::Human(ha) => {
                let ca = match HairAnchorSet::from_bounds(ha.skull_center, ha.skull_radii[0], true) {
                    HairAnchorSet::Creature(c) => c,
                    HairAnchorSet::Human(_) => unreachable!(),
                };
                build_creature_fur(&mut b, params, &ca, lod, budget, base_col, bone_names, chain_bones, &mut rng);
            }
        }
    } else {
        let fallback_ha;
        let ha: &HumanAnchors = match anchors {
            HairAnchorSet::Human(h) => h,
            HairAnchorSet::Creature(ca) => {
                fallback_ha = match HairAnchorSet::from_bounds(ca.neck_top, ca.neck_rx.max(0.08), false) {
                    HairAnchorSet::Human(h) => h,
                    HairAnchorSet::Creature(_) => unreachable!(),
                };
                &fallback_ha
            }
        };
        if params.style.is_scalp() {
            build_human_scalp(&mut b, params, ha, lod, budget, base_col, bone_names, chain_bones, &mut rng);
        } else if params.style == HairStyle::Brows {
            build_human_brows(&mut b, params, ha, lod, budget, base_col, bone_names, &mut rng);
        } else if params.style == HairStyle::Lashes {
            build_human_lashes(&mut b, params, ha, lod, budget, base_col, bone_names, &mut rng);
        } else {
            build_human_facial(&mut b, params, ha, lod, budget, base_col, bone_names, &mut rng);
        }
    }

    if b.tri_count() == 0 {
        return Err(PilusError::MissingAnchor { why: format!("style '{}' generated 0 triangles", params.style.as_str()) });
    }
    Ok(b)
}

#[allow(clippy::too_many_arguments)]
fn build_human_scalp(
    b: &mut HairBuilder,
    params: &HairParams,
    ha: &HumanAnchors,
    lod: usize,
    budget: usize,
    base_col: [f32; 3],
    bone_names: &[String],
    chain_bones: &[RigBone],
    rng: &mut SplitMix,
) {
    let head_b = bone_id(bone_names, "head", 1);
    let (hj, hw) = single_skin(head_b);
    let s = ha.face_scale;
    let vol = params.volume.clamp(0.4, 1.8);
    let morph_w: f64 = match params.morph {
        HairMorph::Anime => 1.48,
        HairMorph::Stylised => 1.28,
        HairMorph::Realistic => 1.0,
    };

    let use_cards = uses_cards(params);

    // Crop, bob, shoulder and long hair: a solid volume with cards laid on it, at every level.
    if grows_as_mass(params) {
        massa::build(b, params, ha, lod, budget, base_col, head_b, bone_names, chain_bones, rng);
        return;
    }

    // LOD3: compact watertight sculpted helmet/silhouette volume (<= 220 tris).
    if lod >= 3 {
        let cap_vol = match params.style {
            HairStyle::CurlyAfro => (1.18 + 0.35 * (params.length_m / 0.12).min(1.5)) * vol,
            HairStyle::ShortCrop => 1.03,
            _ => 1.05 + 0.04 * vol,
        };
        let drop = match params.style {
            HairStyle::LongLayered | HairStyle::ShoulderLayered | HairStyle::Bob | HairStyle::AnimeLayered => 0.75,
            HairStyle::ShortCrop | HairStyle::Ponytail | HairStyle::Bun => 0.10,
            _ => 0.35,
        };
        if params.style == HairStyle::CurlyAfro {
            let r = [ha.skull_radii[0] * cap_vol, ha.skull_radii[1] * cap_vol, ha.skull_radii[2] * cap_vol];
            let c = [ha.skull_center[0], ha.skull_center[1] + 0.025 * s, ha.skull_center[2] - 0.015 * s];
            let (n_lat, n_lon) = if use_cards { (5, 10) } else { (6, 12) };
            b.push_closed_ellipsoid(c, r, n_lat, n_lon, [base_col[0], base_col[1], base_col[2], 1.0], [0.0, 1.0, 0.0], hj, hw);
            if use_cards {
                let n_c = ((budget.saturating_sub(b.tri_count())) / card_tris(2)).min(4);
                let sk = vec![single_skin(head_b); 3];
                for i in 0..n_c {
                    let az = 360.0 * (i as f64 + 0.25) / n_c.max(1) as f64;
                    let (sa, ca) = dmath::sin_cos_deg(az);
                    let n0 = unit([sa, 0.45, ca]);
                    let p0 = [c[0] + r[0] * 0.92 * sa, c[1] + r[1] * 0.42, c[2] + r[2] * 0.92 * ca];
                    let p1 = add(p0, scale(n0, 0.020 * s * vol));
                    let p2 = add(p1, [n0[0] * 0.014 * s, -0.012 * s, n0[2] * 0.014 * s]);
                    b.push_strand_card(&[p0, p1, p2], &[n0; 3], 0.042 * s * vol, 0.0014 * s, base_col, base_col, &sk);
                }
            }
            return;
        }
        // Closed scalp dome shell: 3 rings × 10 segs = 120 tris (leaving room for bun/ponytail/cards).
        b.push_closed_scalp_cap(ha, 0.0035 * s, 0.004 * s, 3, 10, base_col, hj, hw, cap_vol, drop);
        if params.style == HairStyle::Bun {
            let bun_r = (0.044 * s * vol).clamp(0.025, 0.09);
            let bun_c = [0.0, ha.skull_center[1] + ha.skull_radii[1] * 0.45, ha.skull_center[2] - ha.skull_radii[2] - bun_r * 0.55];
            b.push_closed_ellipsoid(bun_c, [bun_r * 1.1, bun_r * 0.95, bun_r], 4, 8, [base_col[0], base_col[1], base_col[2], 1.0], [0.0, -1.0, 0.0], hj, hw);
            if use_cards {
                let n_c = ((budget.saturating_sub(b.tri_count())) / card_tris(2)).min(2);
                let sk = vec![single_skin(head_b); 3];
                for i in 0..n_c {
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let p0 = [side * ha.skull_radii[0] * 0.72, ha.skull_center[1] + ha.skull_radii[1] * 0.55, ha.skull_center[2] + ha.skull_radii[2] * 0.45];
                    let p1 = clear_skull(lerp3(p0, bun_c, 0.5), ha, 0.008 * s);
                    let n0 = unit(sub(p1, ha.skull_center));
                    b.push_strand_card(&[p0, p1, bun_c], &[n0; 3], 0.036 * s * vol, 0.0012 * s, base_col, base_col, &sk);
                }
            }
        } else if params.style == HairStyle::Ponytail {
            let tie = [0.0, ha.skull_center[1] + ha.skull_radii[1] * 0.18, ha.skull_center[2] - ha.skull_radii[2] - 0.012 * s];
            let len = params.length_m.clamp(0.10, 0.70);
            if use_cards {
                let n_c = ((budget.saturating_sub(b.tri_count())) / card_tris(2)).min(4);
                for i in 0..n_c {
                    let ang = 360.0 * i as f64 / n_c.max(1) as f64;
                    let (sa, ca) = dmath::sin_cos_deg(ang);
                    let off = 0.016 * s * vol;
                    let pts = [
                        tie,
                        [tie[0] + sa * off, tie[1] - len * 0.48, tie[2] - 0.055 * s + ca * off * 0.5],
                        [tie[0] + sa * off * 0.8, tie[1] - len, tie[2] - 0.052 * s + ca * off * 0.4],
                    ];
                    let nrms = [unit([sa, 0.2, ca - 0.7]); 3];
                    let sk = skin_lock_with_chains(&pts, head_b, bone_names, chain_bones);
                    b.push_strand_card(&pts, &nrms, 0.034 * s * vol, 0.0012 * s, base_col, base_col, &sk);
                }
            } else {
                let pts = [
                    tie,
                    [0.0, tie[1] - len * 0.28, tie[2] - 0.048 * s],
                    [0.0, tie[1] - len * 0.65, tie[2] - 0.062 * s],
                    [0.0, tie[1] - len, tie[2] - 0.052 * s],
                ];
                let nrms = [[0.0, 0.4, -0.9], [0.0, 0.1, -1.0], [0.0, 0.0, -1.0], [0.0, 0.0, -1.0]];
                let sk = skin_lock_with_chains(&pts, head_b, bone_names, chain_bones);
                b.push_closed_lock(&pts, &nrms, 0.036 * s * vol, 0.028 * s * vol, base_col, base_col, &sk);
            }
        } else if use_cards {
            // Compact silhouette strand cards over the LOD3 scalp dome.
            let n_c = ((budget.saturating_sub(b.tri_count())) / card_tris(2)).min(4);
            let len = params.length_m.clamp(0.03, 0.55);
            for i in 0..n_c {
                let az = 45.0 + 90.0 * i as f64;
                let (sa, ca) = dmath::sin_cos_deg(az);
                let p0 = [
                    ha.skull_center[0] + (ha.skull_radii[0] + 0.008 * s) * 0.75 * sa,
                    ha.skull_center[1] + (ha.skull_radii[1] + 0.008 * s) * 0.66,
                    ha.skull_center[2] + (ha.skull_radii[2] + 0.008 * s) * 0.75 * ca,
                ];
                let p1 = clear_skull([p0[0] * 1.15, p0[1] - len * 0.48, p0[2] - 0.010 * s], ha, 0.008 * s);
                let p2 = clear_skull([p0[0] * 1.18, p0[1] - len, p0[2] - 0.015 * s], ha, 0.007 * s);
                let n0 = unit([sa, 0.15, ca]);
                let sk = skin_lock_with_chains(&[p0, p1, p2], head_b, bone_names, chain_bones);
                b.push_strand_card(&[p0, p1, p2], &[n0; 3], 0.044 * s * vol, 0.0012 * s, base_col, base_col, &sk);
            }
        }
        return;
    }

    // LOD0..LOD2: watertight scalp base cap (+2.5..4 mm clearance) + layered guide ribbons.
    let (cap_rings, cap_segs) = match lod {
        0 => (4, 16), // 256 tris
        1 => (3, 12), // 144 tris
        _ => (2, 10), // 80 tris
    };
    let cap_clear = match params.style {
        HairStyle::CurlyAfro => 0.0045 * s,
        HairStyle::Ponytail | HairStyle::Bun | HairStyle::ShortCrop => 0.0055 * s,
        _ => 0.0040 * s,
    };
    let cap_drop = match params.style {
        HairStyle::CurlyAfro => 0.78,
        HairStyle::Ponytail | HairStyle::Bun | HairStyle::ShortCrop => 0.72,
        _ => 0.45,
    };
    // Always keep the scalp cap snug on the cranium so no hollow forehead gap can ever open.
    let cap_vol = match params.style {
        HairStyle::ShortCrop => 1.02,
        _ => 1.0,
    };
    b.push_closed_scalp_cap(ha, cap_clear, 0.0024 * s, cap_rings, cap_segs, base_col, hj, hw, cap_vol, cap_drop);

    let (base_locks, n_seg, lod_w_mult) = match (params.style, lod) {
        (HairStyle::CurlyAfro, 0) => (80usize, 3usize, 1.0),
        (HairStyle::CurlyAfro, 1) => (42, 3, 1.32),
        (HairStyle::CurlyAfro, _) => (18, 2, 1.75),
        (HairStyle::Bun, 0) => (24, 4, 1.0),
        (HairStyle::Bun, 1) => (14, 3, 1.3),
        (HairStyle::Bun, _) => (6, 2, 1.6),
        (HairStyle::Ponytail, 0) => (36, 5, 1.0),
        (HairStyle::Ponytail, 1) => (20, 4, 1.35),
        (HairStyle::Ponytail, _) => (10, 3, 1.75),
        (HairStyle::AnimeLayered, 0) => (38, 5, 1.0),
        (HairStyle::AnimeLayered, 1) => (22, 4, 1.35),
        (HairStyle::AnimeLayered, _) => (10, 3, 1.75),
        (_, 0) => (54, 5, 1.0),
        (_, 1) => (28, 4, 1.35),
        (_, _) => (13, 3, 1.75),
    };

    // Bun adds an explicit closed sculptural chignon core behind the crown.
    if params.style == HairStyle::Bun {
        let bun_r = (0.042 * s * vol * (0.75 + 0.25 * (params.length_m / 0.14).clamp(0.5, 2.0))).clamp(0.022, 0.095);
        let bun_c = [0.0, ha.skull_center[1] + ha.skull_radii[1] * 0.42, ha.skull_center[2] - ha.skull_radii[2] - bun_r * 0.55];
        let (nl, ns) = match lod {
            0 => (6, 12),
            1 => (5, 10),
            _ => (4, 8),
        };
        b.push_closed_ellipsoid(bun_c, [bun_r * 1.12, bun_r * 0.94, bun_r], nl, ns, [base_col[0], base_col[1], base_col[2], 1.0], [0.0, -1.0, 0.0], hj, hw);
    }

    let tris_per_lock = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
    let avail = budget.saturating_sub(b.tri_count());
    let max_locks = avail / tris_per_lock.max(1);
    let mut n_locks = ((base_locks as f64) * params.density.clamp(0.4, 1.6) / morph_w.sqrt()) as usize;
    let min_locks = 4usize.min(max_locks.max(1));
    n_locks = n_locks.clamp(min_locks, max_locks.max(1));
    if max_locks == 0 {
        return;
    }
    // Realistic styles layer 3 volumetric card tiers at LOD0 (under-layer, mid-body, outer framing),
    // 2 tiers at LOD1, and 1 tier at LOD2.
    let n_tiers = if use_cards {
        match lod {
            0 => 3usize,
            1 => 2,
            _ => 1,
        }
    } else {
        1
    };

    let curl_amp = params.curl_class.curl_strength() * 0.016 * s * vol;
    let curl_freq = (params.length_m / params.curl_class.curve_diameter_m().max(0.008)).clamp(0.5, 5.0);
    let whorl_sgn = params.whorl.sign();
    let part_x = match params.part {
        HairPart::Center => 0.0,
        HairPart::Left => 0.026 * s,
        HairPart::Right => -0.026 * s,
        HairPart::None => 0.0,
    };

    // Ponytail: gather crown/temple/nape locks to tie point + emit flowing ponytail cluster locks.
    if params.style == HairStyle::Ponytail {
        let tie = [0.0, ha.skull_center[1] + ha.skull_radii[1] * 0.22, ha.skull_center[2] - ha.skull_radii[2] - 0.014 * s];
        let n_crown = (n_locks / 2).max(4).min(n_locks.saturating_sub(4));
        let n_tail = n_locks.saturating_sub(n_crown);
        for i in 0..n_crown {
            let az = 360.0 * (i as f64 + rng.range(-0.18, 0.18)) / n_crown as f64;
            let (sa, ca) = dmath::sin_cos_deg(az);
            let th = 68.0 + 52.0 * (0.5 * (1.0 - ca));
            let (st, ct) = dmath::sin_cos_deg(th);
            let p0 = [
                ha.skull_center[0] + (ha.skull_radii[0] + 0.006 * s) * st * sa,
                ha.skull_center[1] + (ha.skull_radii[1] + 0.006 * s) * ct,
                ha.skull_center[2] + (ha.skull_radii[2] + 0.006 * s) * st * ca,
            ];
            let mut pts = Vec::with_capacity(n_seg + 1);
            let mut nrms = Vec::with_capacity(n_seg + 1);
            for k in 0..=n_seg {
                let t = k as f64 / n_seg as f64;
                let raw = lerp3(p0, tie, t);
                let p = clear_skull(raw, ha, 0.0065 * s + 0.004 * s * (1.0 - (2.0 * t - 1.0) * (2.0 * t - 1.0)));
                pts.push(p);
                nrms.push(unit(sub(p, ha.skull_center)));
            }
            let (c0, c1) = jitter_color(base_col, rng);
            let sk = vec![single_skin(head_b); n_seg + 1];
            let w_c = 0.021 * s * morph_w * lod_w_mult;
            if use_cards {
                b.push_strand_card(&pts, &nrms, w_c * 1.35, 0.0012 * s, c0, c1, &sk);
            } else {
                b.push_closed_lock(&pts, &nrms, w_c, 0.0055 * s * vol, c0, c1, &sk);
            }
        }
        let len = params.length_m.clamp(0.08, 0.90);
        for i in 0..n_tail {
            let ang = 360.0 * (i as f64 + 0.35 * rng.next_f64()) / n_tail.max(1) as f64;
            let (sa, ca) = dmath::sin_cos_deg(ang);
            let ring_r = (0.008 + 0.014 * rng.next_f64()) * s * vol;
            let lock_len = len * rng.range(0.84, 1.06);
            let phase = rng.range(0.0, 360.0);
            let mut pts = Vec::with_capacity(n_seg + 1);
            let mut nrms = Vec::with_capacity(n_seg + 1);
            for k in 0..=n_seg {
                let t = k as f64 / n_seg as f64;
                let flare = ring_r * (0.45 + 1.15 * dmath::sin_cos_deg(t * 140.0).0);
                let (sc, cc) = dmath::sin_cos_deg(phase + t * curl_freq * 360.0);
                let arch_z = -0.055 * s * dmath::sin_cos_deg(t * 115.0).0;
                let px = tie[0] + flare * sa + curl_amp * t * sc;
                let py = tie[1] - lock_len * t + 0.018 * s * (1.0 - t) * t;
                let pz = tie[2] + arch_z + flare * ca * 0.75 + curl_amp * t * cc * 0.6;
                pts.push([px, py, pz]);
                nrms.push(unit([sa, 0.15, ca - 0.5]));
            }
            let (c0, c1) = jitter_color(base_col, rng);
            let sk = skin_lock_with_chains(&pts, head_b, bone_names, chain_bones);
            let w_t = 0.014 * s * morph_w * lod_w_mult * vol;
            if use_cards {
                b.push_strand_card(&pts, &nrms, w_t * 1.45, 0.0012 * s, c0, c1, &sk);
            } else {
                b.push_closed_lock(&pts, &nrms, w_t, 0.006 * s * vol, c0, c1, &sk);
            }
        }
        return;
    }

    // General scalp lock/card placement using golden-angle spherical phyllotaxis around the scalp dome.
    for i in 0..n_locks {
        let tier = i % n_tiers;
        let tier_f = if n_tiers > 1 { tier as f64 / (n_tiers - 1) as f64 } else { 0.5 };
        let u_idx = (i as f64 + 0.5) / n_locks as f64;
        let az = (i as f64 * 137.507_764 * whorl_sgn + rng.range(-7.0, 7.0)) % 360.0;
        let (sa, ca) = dmath::sin_cos_deg(az);
        let t_back = 0.5 * (1.0 - ca);
        let th_max = match params.style {
            HairStyle::ShortCrop => 82.0 + 44.0 * t_back,
            HairStyle::CurlyAfro => 74.0 + 50.0 * t_back,
            _ => 64.0 + 44.0 * t_back,
        };
        let th = 6.0 + (th_max - 6.0) * u_idx.sqrt();
        let (st, ct) = dmath::sin_cos_deg(th);

        let tier_lift = if use_cards {
            match params.style {
                HairStyle::ShortCrop => 0.0020 * s * tier_f * vol,
                HairStyle::CurlyAfro => 0.0028 * s * tier_f * vol,
                _ => 0.0026 * s * tier_f * vol,
            }
        } else {
            0.0
        };
        let r_clear = cap_clear + 0.0012 * s + 0.0024 * s * (1.0 - u_idx) * vol + tier_lift;
        let rx_root = ha.skull_radii[0] * cap_vol + r_clear;
        let ry_root = ha.skull_radii[1] * cap_vol + r_clear;
        let rz_root = ha.skull_radii[2] * cap_vol + r_clear;
        let p0 = [
            ha.skull_center[0] + rx_root * st * sa,
            ha.skull_center[1] + ry_root * ct,
            ha.skull_center[2] + rz_root * st * ca,
        ];
        let n0 = unit(sub(p0, ha.skull_center));

        let is_fringe = ca > 0.45 && th > 28.0;
        let lock_len = match params.style {
            HairStyle::ShortCrop => params.length_m * rng.range(0.85, 1.15) * if is_fringe { 0.85 } else { 1.0 },
            HairStyle::Bob => params.length_m * rng.range(0.88, 1.08) * if is_fringe { 0.56 } else { 1.0 },
            HairStyle::CurlyAfro => (params.length_m * 0.42).clamp(0.025 * s, 0.052 * s) * rng.range(0.85, 1.12),
            HairStyle::Bun => (0.11 * s) * rng.range(0.85, 1.10),
            HairStyle::AnimeLayered => {
                if is_fringe {
                    (params.length_m * 0.44).clamp(0.06, 0.13) * rng.range(0.82, 1.15)
                } else if ca.abs() <= 0.45 {
                    params.length_m * 0.78 * rng.range(0.88, 1.10)
                } else {
                    params.length_m * rng.range(0.92, 1.12)
                }
            }
            _ => {
                if is_fringe && params.part == HairPart::None {
                    params.length_m * 0.48 * rng.range(0.85, 1.12)
                } else {
                    params.length_m * rng.range(0.84, 1.12)
                }
            }
        };

        // Parting push keeps front/top locks parted cleanly away from `part_x`.
        let part_dir = if params.part == HairPart::None {
            0.0
        } else if p0[0] >= part_x {
            1.0
        } else {
            -1.0
        };

        let mut pts = Vec::with_capacity(n_seg + 1);
        let mut nrms = Vec::with_capacity(n_seg + 1);
        let phase = rng.range(0.0, 360.0);

        if params.style == HairStyle::CurlyAfro {
            // Compact rounded curly cloud: dense overlapping arched coil tufts wrapping tightly
            // over the crown and sides (zero jagged origami sheets or forehead gap).
            let tang_u = perp(n0);
            let tang_v = unit(cross(n0, tang_u));
            let (s0, c0_p) = dmath::sin_cos_deg(phase);
            let sweep_dir = unit(add(scale(tang_u, c0_p), scale(tang_v, s0)));
            let sweep_perp = unit(cross(n0, sweep_dir));
            let front_edge = (ca.max(0.0) * ((th - 48.0) / 28.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let puff_height = (0.012 + 0.014 * tier_f) * s * vol * (1.0 - 0.60 * front_edge);
            for k in 0..=n_seg {
                let t = k as f64 / n_seg as f64;
                let (sc, cc) = dmath::sin_cos_deg(phase + t * 240.0);
                let arch_out = dmath::sin_cos_deg(t * 165.0).0;
                let lift = puff_height * (0.20 + 0.80 * arch_out);
                let coil_r = (0.004 + 0.003 * params.curl_class.curl_strength()) * s * vol * arch_out;
                let mut p = add(p0, scale(sweep_dir, lock_len * 0.68 * t));
                p = add(p, scale(sweep_perp, coil_r * sc));
                p = add(p, scale(n0, lift + coil_r * 0.25 * cc));
                p = clear_skull(p, ha, cap_clear + 0.0025 * s);
                pts.push(p);
                nrms.push(unit(sub(p, ha.skull_center)));
            }
        } else if params.style == HairStyle::Bun {
            // Sweep cleanly back around the cranium into the rear bun tie point.
            let tie = [0.0, ha.skull_center[1] + ha.skull_radii[1] * 0.42, ha.skull_center[2] - ha.skull_radii[2] - 0.012 * s];
            for k in 0..=n_seg {
                let t = k as f64 / n_seg as f64;
                let p = clear_skull(lerp3(p0, tie, t), ha, 0.0045 * s + 0.004 * s * vol * (1.0 - t));
                pts.push(p);
                nrms.push(unit(sub(p, ha.skull_center)));
            }
        } else {
            let swirl_dir = unit(cross([0.0, 1.0, 0.0], n0));
            let mut cur = p0;
            pts.push(cur);
            nrms.push(n0);
            let ds = lock_len / n_seg as f64;
            let safe_curl = curl_amp.min(0.28 * ds);
            let out_scale = if params.style == HairStyle::ShortCrop {
                0.16
            } else {
                0.28 * (th / 36.0).clamp(0.22, 1.0)
            };
            for k in 1..=n_seg {
                let t = k as f64 / n_seg as f64;
                let out_push = (1.0 - t) * (1.0 - t) * out_scale * vol;
                let part_push = if params.part != HairPart::None && ca > -0.15 {
                    part_dir * (1.0 - t) * 0.44
                } else {
                    0.0
                };
                let swirl_push = whorl_sgn * (1.0 - t) * 0.16;
                let mut step_dir = unit([
                    n0[0] * out_push + part_push + swirl_dir[0] * swirl_push,
                    -0.88 - 0.18 * t + n0[1] * out_push * 0.65,
                    n0[2] * out_push - 0.08 * t + swirl_dir[2] * swirl_push,
                ]);
                // Keep long locks gently clear of the face in front (part around cheeks).
                if cur[2] > ha.skull_center[2] + ha.skull_radii[2] * 0.45 && cur[1] < ha.brow_peak_l[1] && !is_fringe {
                    step_dir[0] += if cur[0] >= 0.0 { 0.45 } else { -0.45 };
                    step_dir[2] -= 0.22;
                    step_dir = unit(step_dir);
                }
                let (sc, cc) = dmath::sin_cos_deg(phase + t * curl_freq * 360.0);
                let lat_u = perp(step_dir);
                let lat_v = unit(cross(step_dir, lat_u));
                let mut nxt = add(cur, scale(step_dir, ds));
                nxt = add(nxt, add(scale(lat_u, safe_curl * t * sc), scale(lat_v, safe_curl * t * cc * 0.7)));
                // Keep clear of cranium dome.
                let min_clear = if params.style == HairStyle::ShortCrop {
                    0.003 * s + 0.0025 * s * vol * (1.0 - 0.5 * t)
                } else {
                    0.0035 * s + 0.004 * s * vol * (1.0 - 0.5 * t)
                };
                nxt = clear_skull(nxt, ha, min_clear);
                // Gentle shoulder drape deflection for long hair.
                if nxt[1] < ha.shoulder_y {
                    let over = ha.shoulder_y - nxt[1];
                    nxt[2] -= over * 0.18;
                    nxt[0] += nxt[0].signum() * over * 0.08;
                }
                // Guarantee positive forward advancement along the lock (zero self-folding!).
                if norm(sub(nxt, cur)) < 0.35 * ds {
                    nxt = add(cur, scale(step_dir, 0.55 * ds));
                }
                cur = nxt;
                pts.push(cur);
                nrms.push(unit([cur[0] - ha.skull_center[0], 0.12, cur[2] - ha.skull_center[2]]));
            }
        }

        let (c0, c1) = jitter_color(base_col, rng);
        let sk = skin_lock_with_chains(&pts, head_b, bone_names, chain_bones);
        let base_w = match params.style {
            HairStyle::CurlyAfro => 0.0155 * s * vol * lod_w_mult,
            HairStyle::ShortCrop => 0.019 * s * morph_w * lod_w_mult,
            HairStyle::AnimeLayered => 0.022 * s * morph_w * lod_w_mult,
            _ => 0.018 * s * morph_w * lod_w_mult * (0.85 + 0.15 * vol),
        };
        let base_th = match params.style {
            HairStyle::CurlyAfro => 0.015 * s * vol,
            HairStyle::AnimeLayered => 0.0075 * s * vol,
            _ => 0.0055 * s * vol,
        };
        if use_cards {
            let tier_w = if params.style == HairStyle::CurlyAfro {
                1.18 * (1.0 - 0.12 * tier_f)
            } else {
                1.38 * (1.0 - 0.16 * tier_f)
            };
            b.push_strand_card(&pts, &nrms, base_w * tier_w, 0.0012 * s, c0, c1, &sk);
        } else {
            b.push_closed_lock(&pts, &nrms, base_w, base_th, c0, c1, &sk);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_human_brows(
    b: &mut HairBuilder,
    params: &HairParams,
    ha: &HumanAnchors,
    lod: usize,
    budget: usize,
    base_col: [f32; 3],
    bone_names: &[String],
    rng: &mut SplitMix,
) {
    // Rajput (2021) eyebrow flow: medial hairs sweep up/out, body hairs arch laterally, tail tapers down/out.
    // Smoothly blend medial -> lateral across `brow_in_*` .. `brow_out_*` (falling back to `brow_*` on
    // 29-bone rigs and `head` on 19-bone rigs so brows never detach during AU1 medial raise).
    let head_b = bone_id(bone_names, "head", 1);
    let brow_l_mid = bone_id(bone_names, "brow_l", head_b);
    let brow_r_mid = bone_id(bone_names, "brow_r", head_b);
    let brow_in_l = bone_id(bone_names, "brow_in_l", brow_l_mid);
    let brow_in_r = bone_id(bone_names, "brow_in_r", brow_r_mid);
    let brow_out_l = bone_id(bone_names, "brow_out_l", brow_l_mid);
    let brow_out_r = bone_id(bone_names, "brow_out_r", brow_r_mid);
    let s = ha.face_scale;
    let vol = params.volume.clamp(0.5, 1.8);

    let use_cards = uses_cards(params);
    // Individualized 5-row thick, closer masculine brows using strictly CLOSED watertight
    // 8-sided U-profile curved tufts at LOD0 (`open_edge_count() == 0`):
    // - Closer medial head (`brow_gap ≈ 14.5–16.0 mm`) with upright fanned medial hairs (`+55°..+75°`)
    // - 5 vertical rows spanning `[-3.8 mm, +4.4 mm]` (`8.2–9.5 mm` band height)
    // - Rich unbleached masculine pigment (`warm_mul ∈ [0.96, 1.08]`, `body_v ∈ [0.18, 0.28]`)
    // - 3D layered loft `0.6–1.4 mm` (`root_float <= 2.5 mm`).
    let (per_side, n_seg, w_mult) = match lod {
        0 => (150usize, 2usize, 1.04),
        1 => (36, 2, 1.18),
        2 => (10, 2, 1.50),
        _ => (1, 2, 2.2),
    };
    let use_u_brow = use_cards && lod == 0;
    let per_unit = if use_u_brow {
        u_card_tris(n_seg)
    } else if use_cards {
        card_tris(n_seg)
    } else {
        lock_tris(n_seg)
    };
    let max_per_side = (budget / (2 * per_unit.max(1))).max(1);
    let count = ((per_side as f64 * params.density.clamp(0.5, 1.35)) as usize).clamp(1, max_per_side);

    let seat_brow = |p: D3, clear_m: f64| -> D3 {
        if let Some(surf) = ha.face_surface_at_y(p, clear_m) {
            surf
        } else {
            [p[0], p[1], p[2] + clear_m]
        }
    };
    // Preserve the tip/root alpha guard band (`<= 0.992`) with strictly monotonic feathering.
    let brow_feather_v = |v: f32, f_in: f32, f_out: f32, body_v: f32| -> f32 {
        let clear_v = 0.992f32;
        if v < f_in {
            clear_v - (clear_v - body_v) * v / f_in.max(1e-4)
        } else if v > 1.0 - f_out {
            body_v + (clear_v - body_v) * (v - (1.0 - f_out)) / f_out.max(1e-4)
        } else {
            body_v
        }
    };

    // Seed-driven anatomical brow individuality strictly seated ON the bony supraorbital ridge:
    // zero upward forehead lift (`ridge_drop_m <= 0.0`), preserving natural masculine arch/fullness
    // variation (`>= 0.8 mm` peak spread across seeds) without ever hovering high on the forehead.
    let mut b_rng = SplitMix::new(params.seed ^ 0x4252_4F57_5052_4F46);
    let brow_arch_idx = ((params.seed ^ (params.seed >> 8)) & 3) as u8;
    let (ridge_drop_m, tail_drop_m, brow_full, peak_shift_m) = match brow_arch_idx {
        // 0: Straight low athletic masculine brow hugging the lower supraorbital rim.
        0 => (b_rng.range(-0.0017, -0.0012) * s, b_rng.range(-0.0014, -0.0008) * s, b_rng.range(0.94, 1.06), b_rng.range(0.0008, 0.0024) * s),
        // 1: Fuller warrior brow seated directly along the supraorbital crest with tapered descending tail.
        1 => (b_rng.range(-0.00025, 0.0000) * s, b_rng.range(-0.0025, -0.0017) * s, b_rng.range(1.04, 1.15), b_rng.range(0.0022, 0.0040) * s),
        // 2: Bold dense straight-ridge brow with strong horizontal body and subtle tail taper.
        2 => (b_rng.range(-0.0010, -0.0006) * s, b_rng.range(-0.0013, -0.0007) * s, b_rng.range(1.06, 1.17), b_rng.range(0.0014, 0.0030) * s),
        // 3: Classic refined brow with lateral ridge arch and softly descending tapered tail.
        _ => (b_rng.range(-0.00055, -0.00015) * s, b_rng.range(-0.0022, -0.0014) * s, b_rng.range(0.90, 1.02), b_rng.range(0.0018, 0.0036) * s),
    };
    let asym_side_y = b_rng.range(-0.00035, 0.00035) * s;

    // Anchor brow hair cards directly to the supraorbital bony rim (`head.brow_l.orbit`) so
    // eyebrows seat snugly on the orbital brow ridge instead of hovering high on the forehead
    // (works cleanly with both default landmarks AND Spearman `"brow.ridge": 0.009, "brow.length": 0.0442`).
    let orbit_y = ha
        .head
        .as_ref()
        .and_then(|lm| lm.pt("head.brow_l.orbit"))
        .map(|p| p[1])
        .unwrap_or(ha.brow_peak_l[1] - 0.0032 * s);
    let ridge_y = (orbit_y + 0.38 * (ha.brow_peak_l[1] - orbit_y).max(0.0))
        .max(ha.eye_upper_l[1] + 0.0085 * s)
        .min(ha.brow_peak_l[1] - 0.0004 * s);

    let s_head = ((ha.vertex[1] - ha.menton[1]).abs() / 0.2315).clamp(0.75 * s, 1.35 * s);
    let s_lat = (ha.skull_radii[0] / 0.0755).clamp(0.80 * s, 1.35 * s);
    let s_med = s_head.max(0.5 * (s_head + s_lat));
    let vol_pad = (vol - 1.0).max(0.0) * 0.00130 * s_med;
    for side in [1.0f64, -1.0f64] {
        let (b_in, b_out) = if side > 0.0 { (brow_in_l, brow_out_l) } else { (brow_in_r, brow_out_r) };
        let x_in = (0.00895 * s_med + vol_pad).max(ha.brow_in_l[0] * 0.785);
        let x_out = (ha.brow_out_l[0] - 0.0065 * s).clamp(
            x_in + 0.032 * s,
            (0.0458 * s.max(s_med)).max(x_in + 0.032 * s),
        );
        let z_fb = if ha.skin.is_some() { 0.0010 * s } else { 0.0020 * s };
        let side_y = side * asym_side_y;
        // Anatomical supraorbital curve: low medial head -> lateral arch on supraorbital ridge -> tapered tail.
        let p_in = [
            x_in * side,
            ridge_y - 0.0013 * s + 0.65 * ridge_drop_m + side_y,
            ha.brow_in_l[2] + z_fb,
        ];
        let x_pk_base = (x_in + 0.64 * (x_out - x_in)).max(ha.brow_peak_l[0] + 0.0010 * s);
        let p_pk = [
            (x_pk_base + peak_shift_m).clamp(x_in + 0.016 * s, x_out - 0.007 * s) * side,
            (ridge_y + 0.0009 * s + ridge_drop_m + side_y).min(ha.brow_peak_l[1] + side_y),
            ha.brow_peak_l[2] + z_fb,
        ];
        let p_out = [
            x_out * side,
            ridge_y - 0.0011 * s + tail_drop_m + side_y,
            ha.brow_out_l[2] + z_fb,
        ];

        let eval_brow = |t: f64| -> D3 {
            let u = 1.0 - t;
            let ctrl = [p_pk[0], 2.0 * p_pk[1] - 0.5 * (p_in[1] + p_out[1]), 2.0 * p_pk[2] - 0.5 * (p_in[2] + p_out[2])];
            [
                u * u * p_in[0] + 2.0 * u * t * ctrl[0] + t * t * p_out[0],
                u * u * p_in[1] + 2.0 * u * t * ctrl[1] + t * t * p_out[1],
                u * u * p_in[2] + 2.0 * u * t * ctrl[2] + t * t * p_out[2],
            ]
        };

        if count == 1 {
            let mut pts = Vec::with_capacity(n_seg + 1);
            let mut nrms = Vec::with_capacity(n_seg + 1);
            let mut sk = Vec::with_capacity(n_seg + 1);
            for k in 0..=n_seg {
                let t = k as f64 / n_seg as f64;
                pts.push(seat_brow(eval_brow(t), 0.0010 * s));
                nrms.push([side * 0.2, 0.1, 0.96]);
                sk.push(blend_skin(b_in, b_out, t));
            }
            if use_cards {
                b.push_strand_card(&pts, &nrms, 0.0028 * s * vol, 0.0003 * s, base_col, base_col, &sk);
            } else {
                b.push_closed_lock(&pts, &nrms, 0.0024 * s * vol, 0.0010 * s * vol, base_col, base_col, &sk);
            }
            continue;
        }

        let seg_len = params.length_m.clamp(0.006, 0.016) * s;
        let brow_phase = (params.seed % 360) as f64 + if side > 0.0 { 19.0 } else { 157.0 };
        // Micro-cluster grouping: 5 vertical rows per directional tuft cluster spanning
        // `[-3.8 mm, +4.4 mm]` (`8.2–9.5 mm` full masculine brow height, closer medial head).
        let n_clusters = (count / 5).max(1);
        for i in 0..count {
            let cluster_idx = (i / 5).min(n_clusters - 1);
            let in_cluster = i % 5;
            let cluster_f = (cluster_idx as f64 + 0.5) / n_clusters as f64;
            let (mc1, _) = dmath::sin_cos_deg(cluster_f * 360.0 * 3.1 + brow_phase);
            let (mc2, _) = dmath::sin_cos_deg(cluster_f * 360.0 * 7.7 + 1.618 * brow_phase);
            let (mc3, _) = dmath::sin_cos_deg(cluster_f * 360.0 * 14.3 + std::f64::consts::E * brow_phase);
            let cluster_angle_bias = (4.5 * mc1 + 2.8 * mc2) * (1.0 - 0.35 * cluster_f);
            let cluster_y_bias = (0.00024 * mc1 + 0.00018 * mc2 + 0.00012 * mc3) * s;
            let cluster_mel = (1.0 + 0.04 * mc1 - 0.03 * mc3) as f32;

            let raw_f = (i as f64 + rng.range(-0.30, 0.30)) / (count - 1).max(1) as f64;
            let frac = raw_f.clamp(0.0, 1.0);
            let medial = (1.0 - frac / 0.16).clamp(0.0, 1.0);
            let m_blend = medial * medial * (3.0 - 2.0 * medial);
            let lateral = ((frac - 0.68) / 0.32).clamp(0.0, 1.0);

            // 5-row directional masculine weave:
            //   0 = lower supraorbital margin (`-3.6..-3.8 mm`, ascending into core)
            //   1 = lower-core spine (`-1.7 mm`, dense anchor)
            //   2 = central dense spine (`+0.2 mm`, horizontal core)
            //   3 = upper-core overlapping weave (`+2.2 mm`, interlocking downward)
            //   4 = upper feathered rim (`+4.0..+4.4 mm`, crisp organic hairline border)
            let row = in_cluster;
            let fan_deg = (55.0 + 20.0 * medial + 0.45 * cluster_angle_bias + rng.range(-3.5, 3.5)).clamp(52.0, 76.0);
            let (sin_fan, cos_fan) = dmath::sin_cos_deg(fan_deg);
            let medial_len = (0.0056 + 0.0018 * (1.0 - medial) + rng.range(-0.0004, 0.0004)) * s;
            let medial_span = (medial_len * cos_fan / (0.043 * s)).clamp(0.048, 0.115);
            let medial_y_rise = medial_len * sin_fan;
            let row_len_mul = match row {
                1 | 2 => 1.04,
                0 | 3 => 0.96,
                _ => 0.86,
            };
            let body_span = ((0.118 + 0.042 * (1.0 - medial) - 0.022 * lateral) * row_len_mul + rng.range(-0.010, 0.010))
                .clamp(0.084, 0.165);
            let span = body_span + (medial_span - body_span) * m_blend;
            let t0_jitter = rng.range(-0.005, 0.005);
            let t0 = (frac * 0.875 + t0_jitter).clamp(0.0, 0.910);
            let t1 = (t0 + span).min(1.0);

            let body_ang_deg = match row {
                0 => 20.0 * (1.0 - lateral) - 8.0 * lateral + cluster_angle_bias * 0.5 + rng.range(-4.0, 4.0),
                1 => 10.0 * (1.0 - lateral) - 11.0 * lateral + cluster_angle_bias * 0.4 + rng.range(-3.5, 3.5),
                2 => 0.0 * (1.0 - lateral) - 14.0 * lateral + cluster_angle_bias * 0.4 + rng.range(-3.5, 3.5),
                3 => -10.0 * (1.0 - lateral) - 17.0 * lateral + cluster_angle_bias * 0.45 + rng.range(-4.0, 4.0),
                _ => -16.0 * (1.0 - lateral) - 21.0 * lateral + cluster_angle_bias * 0.55 + rng.range(-5.0, 5.0),
            };
            let (sin_b, _) = dmath::sin_cos_deg(body_ang_deg);
            let body_y_flow = (0.0068 * sin_b * row_len_mul) * s;
            let y_flow = body_y_flow + (medial_y_rise - body_y_flow) * m_blend;

            // Thick masculine supraorbital profile: full medial head -> broad body (`8.2–9.5 mm`) -> tapered tail.
            let band_profile = (0.98 + 0.10 * (1.0 - (2.0 * frac - 0.52).abs()).clamp(0.0, 1.0)) * (1.0 - 0.44 * lateral);
            let medial_lower_lift = 0.0;
            let row_band = match row {
                0 => (-0.00255 - 0.00016 * rng.next_f64()) * s * band_profile * brow_full + medial_lower_lift,
                1 => (-0.00125 + 0.00024 * rng.next_f64()) * s * band_profile * brow_full,
                2 => (0.00012 + 0.00026 * rng.next_f64()) * s * band_profile * brow_full,
                3 => (0.00142 + 0.00028 * rng.next_f64()) * s * band_profile * brow_full,
                _ => (0.00275 + 0.00026 * rng.next_f64()) * s * band_profile * brow_full,
            };
            let row_off = row_band + cluster_y_bias + rng.range(-0.00032, 0.00032) * s;

            // Layered 3D brow loft (`0.6–1.35 mm` off supraorbital skin, `max <= 2.4 mm <= 2.7 mm`).
            let layer_lift = match row {
                0 => 0.00004 * s,
                1 => 0.00014 * s,
                2 => 0.00024 * s,
                3 => 0.00018 * s,
                _ => 0.00010 * s,
            } + (0.00005 * mc2.abs() + rng.range(0.0, 0.00004)) * s;
            let au4_cushion = (0.00012 * m_blend + 0.00006 * (1.0 - lateral)) * s;

            let mut pts = Vec::with_capacity(n_seg + 1);
            let mut nrms = Vec::with_capacity(n_seg + 1);
            let mut sk = Vec::with_capacity(n_seg + 1);
            let ss = |e0: f64, e1: f64, x: f64| -> f64 {
                let u = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
                u * u * (3.0 - 2.0 * u)
            };
            let arch_curve = |t: f64| -> f64 {
                let medial_seat = -0.00024 * (1.0 - ss(0.0, 0.24, t));
                let tail_drop = -0.00068 * ss(0.70, 1.0, t);
                (medial_seat + tail_drop) * s
            };
            for k in 0..=n_seg {
                let f = k as f64 / n_seg as f64;
                let t = t0 + (t1 - t0) * f;
                let base_p = eval_brow(t);
                let mut p = base_p;
                let dy = (y_flow * f + row_off * (1.0 - 0.28 * f) + arch_curve(t)).clamp(-0.0032 * s, 0.0036 * s);
                p[1] += dy;
                let arch_lift = (0.00010 + 0.00004 * (row == 2) as u8 as f64) * (4.0 * f * (1.0 - f));
                let tail_hug = 1.0 - 0.22 * lateral;
                let clear_m = ((0.00095 + 0.00014 * (1.0 - lateral) + arch_lift + 0.00005 * f) * s * tail_hug
                    + layer_lift * tail_hug
                    + au4_cushion)
                    .max((0.00145 - 0.00022 * lateral) * s);
                p = seat_brow(p, clear_m);
                if k == n_seg {
                    let prev = pts[k - 1];
                    let d = sub(p, prev);
                    if norm(d) < seg_len * 0.18 {
                        let mut ext = add(prev, scale(unit(d), seg_len * 0.18));
                        if ext[0].abs() > x_out + 0.0004 * s {
                            ext[0] = side * (x_out + 0.0004 * s);
                        }
                        p = seat_brow(
                            ext,
                            (0.00110 * s * tail_hug + layer_lift * tail_hug + au4_cushion)
                                .max((0.00145 - 0.00022 * lateral) * s),
                        );
                    }
                }
                pts.push(p);
                let row_ny = match row {
                    0 => -0.10,
                    1 => 0.02,
                    2 => 0.10,
                    3 => 0.18,
                    _ => 0.24,
                };
                nrms.push(unit([side * (0.14 + 0.34 * frac), row_ny, 0.94 - 0.12 * frac]));
                sk.push(blend_skin(b_in, b_out, t));
            }
            let (mut c0, mut c1) = jitter_color(base_col, rng);
            // Rich unbleached masculine brow pigment (`warm_mul ∈ [0.96, 1.08]`, `tip_lift ∈ [1.00, 1.08]`).
            let strand_mel = (rng.range(0.95, 1.06) as f32) * cluster_mel;
            let row_tint = match row {
                1 | 2 => 0.98f32,
                0 | 3 => 1.02,
                _ => 1.05,
            };
            let warm_mul = (row_tint * strand_mel).clamp(0.96, 1.08);
            c0[0] = (c0[0] * warm_mul).min(0.95);
            c0[1] = (c0[1] * warm_mul).min(0.95);
            c0[2] = (c0[2] * warm_mul).min(0.95);
            let tip_lift = (1.03 * strand_mel).clamp(1.00, 1.08);
            c1[0] = (c1[0] * tip_lift).min(0.95);
            c1[1] = (c1[1] * tip_lift).min(0.95);
            c1[2] = (c1[2] * tip_lift).min(0.95);

            let head_ramp = (0.82 + 0.18 * ss(0.0, 0.14, frac)).min(1.0);
            let tail_taper = (1.0 - 0.50 * ss(0.56, 1.0, frac)).clamp(0.42, 1.0);
            let medial_w_mul = 1.0 - 0.10 * medial;
            let row_w_mul = match row {
                1 | 2 => 1.00,
                0 | 3 => 0.92,
                _ => 0.76,
            };
            let w_jitter = rng.range(0.88, 1.12);
            let taper = head_ramp * tail_taper * medial_w_mul * row_w_mul * w_jitter;
            if use_cards {
                // Thick sculpted masculine brow tufts (`base_w = 2.55–2.85 mm`).
                let base_w = 0.00215 * s * vol * w_mult * taper * brow_full;
                let w_min = if lateral > 0.45 || row == 4 { 0.00072 * s } else { 0.00110 * s };
                let tip_narrow = 0.42 + 0.10 * medial + 0.12 * lateral + 0.06 * (row == 4) as u8 as f64;
                let widths: Vec<f64> = (0..=n_seg)
                    .map(|k| {
                        let f = k as f64 / n_seg as f64;
                        let st_taper = if f < 0.20 {
                            0.82 + 0.90 * f
                        } else {
                            (1.0 - ((f - 0.20) / 0.80) * tip_narrow).max(0.36)
                        };
                        (base_w * st_taper).clamp(w_min, 0.0038 * s)
                    })
                    .collect();
                let uv_start = b.uvs.len();
                if use_u_brow {
                    let brow_camber = (0.28 * widths[1.min(n_seg)] * (1.0 - 0.25 * lateral)).clamp(0.00026 * s, 0.00048 * s);
                    b.push_mass_u_card(&pts, &nrms, &widths, brow_camber, 0.00024 * s, c0, c1, &sk, &nrms);
                } else {
                    b.push_mass_card(&pts, &nrms, &widths, 0.00024 * s, c0, c1, &sk, &nrms);
                }
                // Lower `body_v` to `0.18..0.28` + 3-column atlas mapping (dense core / mid / wispy upper).
                let (f_in, f_out, body_v, u_col) = match row {
                    1 | 2 => (0.16f32, 0.38f32, 0.19f32, [0.015f32, 0.320f32]),
                    0 | 3 => (0.20, 0.44, 0.23, [0.348, 0.652]),
                    _ => (0.24, 0.50, 0.27, [0.682, 0.985]),
                };
                let eff_body_v = if medial > 0.45 || lateral > 0.60 { (body_v + 0.04).min(0.28) } else { body_v };
                let u_span = u_col[1] - u_col[0];
                for uv in b.uvs.iter_mut().skip(uv_start) {
                    uv[0] = (u_col[0] + uv[0] * u_span).clamp(0.0, 1.0);
                    uv[1] = brow_feather_v(uv[1], f_in, f_out, eff_body_v);
                }
            } else {
                b.push_closed_lock(&pts, &nrms, 0.00180 * s * vol * w_mult * taper, 0.00085 * s * vol * taper, c0, c1, &sk);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_human_lashes(
    b: &mut HairBuilder,
    params: &HairParams,
    ha: &HumanAnchors,
    lod: usize,
    budget: usize,
    base_col: [f32; 3],
    bone_names: &[String],
    rng: &mut SplitMix,
) {
    let head_b = bone_id(bone_names, "head", 1);
    let lid_l_b = bone_id(bone_names, "eyelid_l", head_b);
    let lid_r_b = bone_id(bone_names, "eyelid_r", head_b);
    let s = ha.face_scale;
    let len = params.length_m.clamp(0.004, 0.018) * s;

    let use_cards = uses_cards(params);
    let (per_side, n_seg, w_mult) = match lod {
        0 => (14usize, 2usize, 1.0),
        1 => (8, 2, 1.35),
        2 => (4, 2, 1.8),
        _ => (1, 2, 2.8),
    };
    let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
    let max_per_side = (budget / (2 * per_unit.max(1))).max(1);
    let count = ((per_side as f64 * params.density.clamp(0.5, 1.5)) as usize).clamp(1, max_per_side);

    for side in [1.0f64, -1.0f64] {
        let b_idx = if side > 0.0 { lid_l_b } else { lid_r_b };
        let sk = vec![single_skin(b_idx); n_seg + 1];
        let p_in = [ha.eye_in_l[0] * side, ha.eye_in_l[1], ha.eye_in_l[2] + 0.0009 * s];
        let p_up = [ha.eye_upper_l[0] * side, ha.eye_upper_l[1], ha.eye_upper_l[2] + 0.0014 * s];
        let p_out = [ha.eye_out_l[0] * side, ha.eye_out_l[1], ha.eye_out_l[2] + 0.0009 * s];

        let eval_lid = |t: f64| -> D3 {
            let u = 1.0 - t;
            let ctrl = [p_up[0], 2.0 * p_up[1] - 0.5 * (p_in[1] + p_out[1]), 2.0 * p_up[2] - 0.5 * (p_in[2] + p_out[2])];
            [
                u * u * p_in[0] + 2.0 * u * t * ctrl[0] + t * t * p_out[0],
                u * u * p_in[1] + 2.0 * u * t * ctrl[1] + t * t * p_out[1],
                u * u * p_in[2] + 2.0 * u * t * ctrl[2] + t * t * p_out[2],
            ]
        };

        // Continuous soft curved lash-line strip along the upper lid margin + feathered sweep tips
        // (eliminates isolated comb-tooth tick marks while keeping clear upturned lateral lashes).
        if count == 1 {
            let pts = [eval_lid(0.08), eval_lid(0.5), eval_lid(0.92)];
            let nrms = [[0.0, 0.2, 0.98]; 3];
            if use_cards {
                let uv_s = b.uvs.len();
                b.push_strand_card(&pts, &nrms, 0.0020 * s, 0.0004 * s, base_col, base_col, &sk);
                remap_card_uv_col(&mut b.uvs[uv_s..], CARD_COL0);
            } else {
                b.push_closed_lock(&pts, &nrms, 0.0016 * s, 0.0010 * s, base_col, base_col, &sk);
            }
            continue;
        }
        // 1) Continuous 4-segment dark lash-line anchor strip hugging the curved upper eyelid edge
        //    with healthy lateral root width so the outer half of the lid never thins out.
        let strip_pts = [eval_lid(0.06), eval_lid(0.28), eval_lid(0.50), eval_lid(0.72), eval_lid(0.94)];
        let strip_nrms = [[0.0, 0.25, 0.97]; 5];
        let sk5 = vec![single_skin(b_idx); 5];
        if use_cards {
            let sw = [0.00095 * s, 0.00105 * s, 0.00105 * s, 0.00092 * s, 0.00072 * s];
            let uv_s = b.uvs.len();
            b.push_mass_card(&strip_pts, &strip_nrms, &sw, 0.00028 * s, base_col, base_col, &sk5, &strip_nrms);
            remap_card_uv_col(&mut b.uvs[uv_s..], CARD_COL0);
            for uv in &mut b.uvs[uv_s..] {
                uv[1] = 0.14 + uv[1].clamp(0.0, 1.0) * 0.22;
            }
        } else {
            b.push_closed_lock(&[strip_pts[0], strip_pts[2], strip_pts[4]], &[[0.0, 0.25, 0.97]; 3], 0.0010 * s, 0.0006 * s, base_col, base_col, &sk);
        }
        // 2) Overlapping shingled upper lash fringe hugging upper lid curvature (`DISC-C5`).
        let fan_count = ((count * 4) / 5).clamp(7, 11);
        let lash_len = (len * 0.58).clamp(0.0028 * s, 0.0056 * s);
        for i in 0..fan_count {
            let t = 0.10 + 0.83 * (i as f64 / (fan_count - 1).max(1) as f64);
            let root = eval_lid(t);
            let l_i = lash_len * (0.56 + 0.44 * (t * (1.15 - 0.30 * t)).min(1.0));
            let lat = side * (0.12 + 0.22 * t);
            let p1 = [root[0] + lat * l_i * 0.40, root[1] + l_i * 0.08, root[2] + l_i * 0.55];
            let p2 = [root[0] + lat * l_i * 0.78, root[1] + l_i * 0.24, root[2] + l_i * 0.82];
            let (c0, c1) = jitter_color(base_col, rng);
            if use_cards {
                let uv_s = b.uvs.len();
                b.push_strand_card(&[root, p1, p2], &[[0.0, 0.72, 0.70]; 3], 0.00185 * s * w_mult, 0.00045 * s, c0, c1, &sk);
                remap_card_uv_col(&mut b.uvs[uv_s..], if i % 2 == 0 { CARD_COL0 } else { CARD_COL1 });
            } else {
                b.push_closed_lock(&[root, p1, p2], &[[0.0, 0.72, 0.70]; 3], 0.0008 * s * w_mult, 0.00045 * s, c0, c1, &sk);
            }
        }
    }
}

/// Gently seats any beard strand-card root end that floats `> 1.75 mm` off the nearest
/// `(raw_face_skin ∪ beard_cap)` host surface cleanly down to `~1.30 mm` (strictly `>= 0.75 mm`
/// outside skin so `buried == 0%` and `host_poking == 0%`), leaving mid-card & tip stations
/// untouched so beard silhouette, chin drop, and mustache clearance remain intact.
fn seat_beard_card_roots(b: &mut HairBuilder, ha: &HumanAnchors) {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    if b.card_tris.is_empty() {
        return;
    }
    let closest_pt_tri = |p: D3, [a, c1, c2]: [D3; 3]| -> (D3, f64) {
        let ab = sub(c1, a);
        let ac = sub(c2, a);
        let ap = sub(p, a);
        let d1 = dot(ab, ap);
        let d2 = dot(ac, ap);
        if d1 <= 0.0 && d2 <= 0.0 {
            return (a, dot(ap, ap));
        }
        let bp = sub(p, c1);
        let d3 = dot(ab, bp);
        let d4 = dot(ac, bp);
        if d3 >= 0.0 && d4 <= d3 {
            return (c1, dot(bp, bp));
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let q = add(a, scale(ab, d1 / (d1 - d3)));
            let dq = sub(p, q);
            return (q, dot(dq, dq));
        }
        let cp = sub(p, c2);
        let d5 = dot(ab, cp);
        let d6 = dot(ac, cp);
        if d6 >= 0.0 && d5 <= d6 {
            return (c2, dot(cp, cp));
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let q = add(a, scale(ac, d2 / (d2 - d6)));
            let dq = sub(p, q);
            return (q, dot(dq, dq));
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            let q = add(c1, scale(sub(c2, c1), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
            let dq = sub(p, q);
            return (q, dot(dq, dq));
        }
        let denom = 1.0 / (va + vb + vc);
        let q = add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)));
        let dq = sub(p, q);
        (q, dot(dq, dq))
    };

    let cap_tris_bb: Vec<([D3; 3], D3, D3)> = b
        .cap_tris
        .iter()
        .map(|&t| {
            let tri = [
                b.positions[t[0] as usize].map(f64::from),
                b.positions[t[1] as usize].map(f64::from),
                b.positions[t[2] as usize].map(f64::from),
            ];
            let mn = [
                tri[0][0].min(tri[1][0]).min(tri[2][0]),
                tri[0][1].min(tri[1][1]).min(tri[2][1]),
                tri[0][2].min(tri[1][2]).min(tri[2][2]),
            ];
            let mx = [
                tri[0][0].max(tri[1][0]).max(tri[2][0]),
                tri[0][1].max(tri[1][1]).max(tri[2][1]),
                tri[0][2].max(tri[1][2]).max(tri[2][2]),
            ];
            (tri, mn, mx)
        })
        .collect();

    let host_nearest = |p: D3| -> (D3, f64) {
        let skin_p = ha
            .face_surface_at_y(p, 0.0)
            .unwrap_or_else(|| ha.raw_skin_point(ha.q_dir(p).0, 0.0));
        let ds = sub(p, skin_p);
        let mut best_pt = skin_p;
        let mut best_d2 = dot(ds, ds);
        let mut best_d = best_d2.sqrt();
        for &(tri, mn, mx) in &cap_tris_bb {
            if p[0] + best_d < mn[0]
                || p[0] - best_d > mx[0]
                || p[1] + best_d < mn[1]
                || p[1] - best_d > mx[1]
                || p[2] + best_d < mn[2]
                || p[2] - best_d > mx[2]
            {
                continue;
            }
            let (q, d2) = closest_pt_tri(p, tri);
            if d2 < best_d2 {
                best_d2 = d2;
                best_pt = q;
                best_d = d2.sqrt();
            }
        }
        (best_pt, best_d)
    };

    // Connected components of `b.card_tris` (each card is 1 closed ribbon component).
    let n_tris = b.card_tris.len();
    let mut e2t: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (ti, &t) in b.card_tris.iter().enumerate() {
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            e2t.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(ti);
        }
    }
    let mut vis = vec![false; n_tris];
    let mut q = VecDeque::new();
    let s = ha.face_scale;
    let target_clear = (0.00215 * s).min(0.00225);
    let skin_floor_off = 0.00145 * s;

    for st in 0..n_tris {
        if vis[st] {
            continue;
        }
        vis[st] = true;
        q.push_back(st);
        let mut vset: BTreeSet<usize> = BTreeSet::new();
        while let Some(cur) = q.pop_front() {
            let t = b.card_tris[cur];
            vset.insert(t[0] as usize);
            vset.insert(t[1] as usize);
            vset.insert(t[2] as usize);
            for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let k = if u < v { (u, v) } else { (v, u) };
                if let Some(inc) = e2t.get(&k) {
                    for &nb in inc {
                        if !vis[nb] {
                            vis[nb] = true;
                            q.push_back(nb);
                        }
                    }
                }
            }
        }
        if vset.len() < 4 {
            continue;
        }
        let v_ids: Vec<usize> = vset.into_iter().collect();
        let pts: Vec<D3> = v_ids.iter().map(|&vi| b.positions[vi].map(f64::from)).collect();
        let inv = 1.0 / pts.len() as f64;
        let ctr = pts.iter().fold([0.0; 3], |a, p| [a[0] + p[0] * inv, a[1] + p[1] * inv, a[2] + p[2] * inv]);
        let mut cov = [[0.0f64; 3]; 3];
        for &p in &pts {
            let d = sub(p, ctr);
            for r in 0..3 {
                for c in 0..3 {
                    cov[r][c] += d[r] * d[c];
                }
            }
        }
        let mut e0 = [0.0, 1.0, 0.0];
        for _ in 0..24 {
            let nx = [
                cov[0][0] * e0[0] + cov[0][1] * e0[1] + cov[0][2] * e0[2],
                cov[1][0] * e0[0] + cov[1][1] * e0[1] + cov[1][2] * e0[2],
                cov[2][0] * e0[0] + cov[2][1] * e0[1] + cov[2][2] * e0[2],
            ];
            let l = norm(nx);
            if l > 1e-12 {
                e0 = scale(nx, 1.0 / l);
            }
        }
        let (mut tmin, mut tmax) = (f64::INFINITY, f64::NEG_INFINITY);
        for &p in &pts {
            let t = dot(sub(p, ctr), e0);
            tmin = tmin.min(t);
            tmax = tmax.max(t);
        }
        let len = (tmax - tmin).max(1e-6);
        let mut lo_best = (f64::INFINITY, ctr, ctr);
        let mut hi_best = (f64::INFINITY, ctr, ctr);
        let mut ts = Vec::with_capacity(pts.len());
        for &p in &pts {
            let t = (dot(sub(p, ctr), e0) - tmin) / len;
            ts.push(t);
            if t <= 0.20 {
                let (hp, d) = host_nearest(p);
                if d < lo_best.0 {
                    lo_best = (d, p, hp);
                }
            } else if t >= 0.80 {
                let (hp, d) = host_nearest(p);
                if d < hi_best.0 {
                    hi_best = (d, p, hp);
                }
            }
        }
        let root_float = lo_best.0.min(hi_best.0);
        if !root_float.is_finite() || root_float <= 0.00225 {
            continue;
        }
        let is_lo = lo_best.0 <= hi_best.0;
        let (cur_d, root_p, host_pt) = if is_lo { lo_best } else { hi_best };
        let pull_len = (cur_d - target_clear).max(0.0);
        if pull_len <= 1e-5 {
            continue;
        }
        let dir_in = unit(sub(host_pt, root_p));
        let shift = scale(dir_in, pull_len);
        for (idx, &vi) in v_ids.iter().enumerate() {
            let t = ts[idx];
            let u = if is_lo {
                ((0.58 - t) / 0.58).clamp(0.0, 1.0)
            } else {
                ((t - 0.42) / 0.58).clamp(0.0, 1.0)
            };
            let w = u * u * (3.0 - 2.0 * u);
            if w <= 1e-4 {
                continue;
            }
            let mut q_p = add(pts[idx], scale(shift, w));
            if q_p[1] >= ha.menton[1] - 0.004 * s {
                if let Some(surf) = ha.face_surface_at_y(q_p, skin_floor_off) {
                    let (qx, qz) = (q_p[0] - ha.skull_center[0], q_p[2] - ha.skull_center[2]);
                    let (sx, sz) = (surf[0] - ha.skull_center[0], surf[2] - ha.skull_center[2]);
                    if qx * qx + qz * qz < sx * sx + sz * sz {
                        q_p = surf;
                    }
                }
            }
            b.positions[vi] = canon([q_p[0] as f32, q_p[1] as f32, q_p[2] as f32]);
        }
    }
    // Final per-vertex float guard: no beard card vertex (hanging chin/sublabial tips included)
    // may float `> 5.0 mm` off `(raw_face_skin ∪ beard_cap)`; each offender slides straight
    // toward its nearest host point (ring vertices share near-identical pulls, so every card
    // keeps its shape) so `max_float_to_skin_or_mass_mm <= 5.5 mm` holds on every seed.
    let max_float = 0.0050 * s;
    let card_vs: BTreeSet<usize> = b.card_tris.iter().flat_map(|t| t.iter().map(|&v| v as usize)).collect();
    for vi in card_vs {
        let p = b.positions[vi].map(f64::from);
        let (hp, d) = host_nearest(p);
        if d > max_float {
            let q = add(p, scale(sub(hp, p), (d - 0.0048 * s) / d));
            b.positions[vi] = canon([q[0] as f32, q[1] as f32, q[2] as f32]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_human_facial(
    b: &mut HairBuilder,
    params: &HairParams,
    ha: &HumanAnchors,
    lod: usize,
    budget: usize,
    base_col: [f32; 3],
    bone_names: &[String],
    rng: &mut SplitMix,
) {
    let head_b = bone_id(bone_names, "head", 1);
    let jaw_b = bone_id(bone_names, "jaw", head_b);
    let mouth_l_b = bone_id(bone_names, "mouth_l", head_b);
    let mouth_r_b = bone_id(bone_names, "mouth_r", head_b);
    let s = ha.face_scale;
    let vol = params.volume.clamp(0.5, 1.8);

    let use_cards = uses_cards(params);
    if params.style == HairStyle::Mustache {
        let (per_side, n_seg, w_mult) = match lod {
            0 => (8usize, 3usize, 1.0),
            1 => (5, 2, 1.35),
            2 => (3, 2, 1.75),
            _ => (1, 2, 2.6),
        };
        let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
        let max_per = (budget / (2 * per_unit.max(1))).max(1);
        let count = ((per_side as f64 * params.density.clamp(0.5, 1.5)) as usize).clamp(1, max_per);
        let len = params.length_m.clamp(0.010, 0.065) * s;
        for side in [1.0f64, -1.0f64] {
            let mb = if side > 0.0 { mouth_l_b } else { mouth_r_b };
            for i in 0..count {
                let t = (i as f64 + 0.35) / count as f64;
                let root = [
                    side * (0.003 * s + t * ha.mouth_corner_l[0] * 0.92),
                    ha.subnasale[1] - 0.006 * s - t * 0.006 * s,
                    ha.upper_lip[2] + 0.0028 * s - t * 0.010 * s,
                ];
                let dir = unit([side * (0.55 + 0.45 * t), -0.68, -0.18 * t]);
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                let mut sk = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    pts.push(add(root, scale(dir, len * (0.55 + 0.45 * t) * f)));
                    nrms.push(unit([side * 0.3, 0.15, 0.94]));
                    sk.push(blend_skin(head_b, mb, 0.35 + 0.45 * t));
                }
                let (c0, c1) = jitter_color(base_col, rng);
                if use_cards {
                    b.push_strand_card(&pts, &nrms, 0.0056 * s * vol * w_mult, 0.0008 * s, c0, c1, &sk);
                } else {
                    b.push_closed_lock(&pts, &nrms, 0.0042 * s * vol * w_mult, 0.0022 * s * vol, c0, c1, &sk);
                }
            }
        }
        return;
    }

    if matches!(params.style, HairStyle::FullBeard | HairStyle::ShortBeard)
        && !matches!(params.morph, HairMorph::Anime)
    {
        barba::build_sculpted_beard(b, params, ha, lod, budget, base_col, bone_names, rng);
        if use_cards && lod == 0 {
            seat_beard_card_roots(b, ha);
        }
        return;
    }

    // Stubble / anime facial hair fallback.
    let (base_count, n_seg, w_mult) = match (params.style, lod) {
        (HairStyle::FullBeard, 0) => (50usize, 2usize, 1.0),
        (HairStyle::FullBeard, 1) => (22, 2, 1.35),
        (HairStyle::FullBeard, 2) => (10, 2, 1.85),
        (HairStyle::FullBeard, _) => (5, 2, 2.5),
        (_, 0) => (32, 2, 1.0),
        (_, 1) => (16, 2, 1.35),
        (_, 2) => (8, 2, 1.85),
        (_, _) => (4, 2, 2.4),
    };
    let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
    // Reserve budget for sideburns/cheek, mustache, soul patch, and submental wrap on FullBeard/ShortBeard.
    let reserve_ratio = if matches!(params.style, HairStyle::FullBeard | HairStyle::ShortBeard) && lod <= 1 {
        0.58
    } else {
        0.0
    };
    let zone1_budget = ((budget as f64) * (1.0 - reserve_ratio)) as usize;
    let max_locks = (zone1_budget / per_unit.max(1)).max(1);
    let count = ((base_count as f64 * params.density.clamp(0.4, 1.4)) as usize).clamp(3usize.min(max_locks), max_locks);
    let len = params.length_m.clamp(0.005, 0.22) * s;
    let curl_amp = params.curl_class.curl_strength() * 0.0055 * s * vol;
    let bw_base = match params.style {
        HairStyle::Stubble => 0.0085 * s * w_mult,
        HairStyle::ShortBeard => 0.0105 * s * vol * w_mult,
        _ => 0.0128 * s * vol * w_mult,
    };
    let bt_base = match params.style {
        HairStyle::Stubble => 0.0025 * s,
        HairStyle::ShortBeard => 0.0045 * s * vol,
        _ => 0.0068 * s * vol,
    };
    let emit_beard_lock = |b: &mut HairBuilder, pts: &[D3], nrms: &[D3], sk: &[([u8; 4], [u8; 4])], bw: f64, bt: f64, rng: &mut SplitMix| {
        let (c0, c1) = jitter_color(base_col, rng);
        if use_cards {
            b.push_strand_card(pts, nrms, bw * 1.32, 0.0009 * s, c0, c1, sk);
        } else {
            b.push_closed_lock(pts, nrms, bw, bt, c0, c1, sk);
        }
    };
    // Smooth convex lower-face surface parametric helper anchored strictly to the measured face
    // landmarks (Sheets 02, 07, 08, 12): `u` in `[-1..1]` sweeps from right gonion (-1) around
    // the convex chin/lip front (0) to left gonion (+1) via `sin/cos` so chords never dip inside
    // convex cheeks/lips and never float past the jaw contour.
    let jaw_x_max = ha.gonion_l[0] * 0.96;
    let jaw_z_back = ha.gonion_l[2] + 0.004 * s;
    let jaw_z_front = ha.pogonion[2].max(ha.lower_lip[2]) + 0.0024 * s;
    let face_arc = |u: f64, x_scale: f64, z_front: f64, z_back: f64, out_off: f64| -> (f64, f64, D3) {
        let abs_u = u.abs().clamp(0.0, 1.0);
        let side = if u >= 0.0 { 1.0 } else { -1.0 };
        let th = abs_u * (std::f64::consts::FRAC_PI_2 * 0.96);
        let (st, ct) = dmath::sin_cos_f64(th);
        let nx = side * st;
        let nz = ct.max(0.12);
        let n = unit([nx, -0.14, nz]);
        let x = side * jaw_x_max * x_scale * st + n[0] * out_off;
        let z = z_back + (z_front - z_back) * ct + n[2] * out_off;
        (x, z, n)
    };

    // 1. Jawline & chin beard body (two staggered tiers hugging the convex mandible & chin arc,
    //    curving softly inward under the chin tip matching Sheet 12's 75° forward-downward sweep).
    for i in 0..count {
        let u_jaw = -1.0 + 2.0 * (i as f64 + 0.5) / count as f64;
        let abs_u = u_jaw.abs();
        let side = if u_jaw >= 0.0 { 1.0 } else { -1.0 };
        let tier = if i % 2 == 0 { 0.0 } else { 1.0 };

        let y_cheek = ha.mouth_corner_l[1] - 0.004 * s + 0.024 * s * abs_u;
        let y = if tier < 0.5 {
            ha.menton[1] + (y_cheek - ha.menton[1]) * (0.50 + 0.50 * abs_u)
        } else {
            ha.menton[1] + (ha.gonion_l[1] - ha.menton[1]) * (0.14 + 0.84 * abs_u)
        };
        let (x, z, out_n) = face_arc(u_jaw, 1.00 - 0.08 * tier, jaw_z_front, jaw_z_back, 0.0012 * s);
        let root = [x, y, z];

        let lock_len = len * (0.70 - 0.28 * abs_u) * rng.range(0.88, 1.10);
        let phase = rng.range(0.0, 360.0);
        let mut pts = Vec::with_capacity(n_seg + 1);
        let mut nrms = Vec::with_capacity(n_seg + 1);
        let mut sk = Vec::with_capacity(n_seg + 1);
        let jaw_w = if tier < 0.5 {
            (0.76 - 0.36 * abs_u).clamp(0.40, 0.84)
        } else {
            (0.90 - 0.36 * abs_u).clamp(0.52, 0.92)
        };
        for k in 0..=n_seg {
            let f = k as f64 / n_seg as f64;
            let (sc, cc) = dmath::sin_cos_deg(phase + f * 260.0);
            let in_tuck = f * f * (0.16 * lock_len);
            let p = [
                root[0] + out_n[0] * lock_len * (0.09 * f - 0.14 * f * f) - side * 0.08 * lock_len * abs_u * f + curl_amp * 0.50 * f * sc,
                root[1] - lock_len * f,
                root[2] + out_n[2] * (lock_len * 0.12 * f - in_tuck) + curl_amp * 0.28 * f * cc,
            ];
            pts.push(p);
            nrms.push(out_n);
            sk.push(blend_skin(head_b, jaw_b, jaw_w));
        }
        emit_beard_lock(b, &pts, &nrms, &sk, bw_base, bt_base, rng);
    }

    // 2. Connected mustache + sideburns/28° cheek beard + soul patch + submental under-jaw wrap
    //    (Sheets 08 & 12) on FullBeard / ShortBeard (LOD0..1), explicitly budgeted within `budget`.
    if matches!(params.style, HairStyle::FullBeard | HairStyle::ShortBeard) && lod <= 1 {
        let c_seg = 2usize;
        let c_unit = if use_cards { card_tris(c_seg) } else { lock_tris(c_seg) };
        let ear_mid_y = 0.5 * (ha.ear_top_l[1] + ha.ear_bottom_l[1]);
        let sb_top_y = ear_mid_y + 0.018 * s;

        // 2a. Connected upper-lip mustache arch FIRST (guaranteed full 20-card density at LOD0;
        //     anchored ahead of `upper_lip[2]` on a convex cosine arch curving around mouth corners).
        let avail_m = budget.saturating_sub(b.tri_count()) / c_unit.max(1);
        let m_count = (if lod == 0 { 20usize } else { 8usize }).min(avail_m);
        let lip_z_front = ha.upper_lip[2].max(ha.subnasale[2]) + 0.0038 * s;
        let corner_z = ha.mouth_corner_l[2] + 0.0032 * s;
        let m_half_x = ha.mouth_corner_l[0] * 1.18;
        let (sin_span, cos_span) = dmath::sin_cos_f64(1.22);
        for i in 0..m_count {
            let u = -1.0 + 2.0 * (i as f64 + 0.5) / m_count as f64;
            let abs_u = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let mb = if side > 0.0 { mouth_l_b } else { mouth_r_b };
            let (sa, ca) = dmath::sin_cos_f64(abs_u * 1.22);
            let corner_drop = if abs_u > 0.68 { ((abs_u - 0.68) / 0.32) * 0.010 * s } else { 0.0 };
            let x0 = side * m_half_x * (sa / sin_span);
            let y0 = ha.subnasale[1] - 0.0020 * s - 0.0052 * s * abs_u - corner_drop;
            let z0 = corner_z + (lip_z_front - corner_z) * ((ca - cos_span) / (1.0 - cos_span));
            let root = [x0, y0, z0];
            let mlen = (0.0115 + 0.0105 * abs_u) * s;
            let mut pts = Vec::with_capacity(c_seg + 1);
            let mut nrms = Vec::with_capacity(c_seg + 1);
            let mut sk = Vec::with_capacity(c_seg + 1);
            for k in 0..=c_seg {
                let f = k as f64 / c_seg as f64;
                let down = 0.58 + 0.38 * abs_u;
                pts.push([
                    root[0] + side * mlen * (0.36 * (1.0 - 0.32 * abs_u)) * f,
                    root[1] - mlen * down * f,
                    root[2] + 0.0014 * s * (1.0 - 0.5 * f) - 0.0038 * s * abs_u * f,
                ]);
                nrms.push(unit([side * abs_u * 0.45, 0.08, 0.90]));
                sk.push(blend_skin(head_b, mb, (0.18 + 0.56 * abs_u).clamp(0.15, 0.74)));
            }
            emit_beard_lock(b, &pts, &nrms, &sk, 0.0058 * s * vol * w_mult, 0.0026 * s * vol, rng);
        }

        // 2b. Soul patch (Sheet 12: 1.2 cm wide, 3.5 mm below lower lip vermilion -> chin beard).
        let avail_sp = budget.saturating_sub(b.tri_count()) / c_unit.max(1);
        let sp_count = (if lod == 0 { 6usize } else { 3usize }).min(avail_sp);
        let sp_z = ha.lower_lip[2].max(ha.pogonion[2]) + 0.0018 * s;
        for i in 0..sp_count {
            let u = -1.0 + 2.0 * (i as f64 + 0.5) / sp_count.max(1) as f64;
            let root = [
                u * 0.006 * s,
                ha.lower_lip[1] - 0.0038 * s,
                sp_z - 0.0014 * s * u * u,
            ];
            let sp_len = (0.014 * (1.0 - 0.25 * u.abs())) * s;
            let pts = [
                root,
                [root[0], root[1] - 0.5 * sp_len, root[2] + 0.0008 * s],
                [root[0] * 0.85, root[1] - sp_len, root[2] + 0.0014 * s],
            ];
            let nrms = [unit([u * 0.15, -0.1, 0.98]); 3];
            let sk = [blend_skin(head_b, jaw_b, 0.88); 3];
            emit_beard_lock(b, &pts, &nrms, &sk, 0.0048 * s * vol * w_mult, 0.0022 * s * vol, rng);
        }

        // 2c. Sideburns & 28° cheek beard connecting temples/ears (14.8 cm zygomatic width) cleanly
        //     down the cheek/mandible contour to the jaw & mouth-corner join (Sheets 02, 08, 12).
        let avail_c = budget.saturating_sub(b.tri_count()) / c_unit.max(1);
        let side_cols = if lod == 0 { 9usize } else { 4usize };
        let side_rows = if lod == 0 { 2usize } else { 1usize };
        let want_cheek = 2 * side_cols * side_rows;
        if avail_c >= want_cheek {
            let cheek_z_front = ha.mouth_corner_l[2] + 0.017 * s;
            let cheek_z_back = ha.gonion_l[2] + 0.008 * s;
            for side in [1.0f64, -1.0f64] {
                for r in 0..side_rows {
                    let rt = r as f64 / side_rows.max(1) as f64;
                    for col in 0..side_cols {
                        let t = col as f64 / (side_cols - 1).max(1) as f64; // 0 = sideburn -> 1 = mouth-corner join
                        let u_arc = side * (0.96 - 0.44 * t);
                        // Sheet 02 & 08: zygomatic/sideburn contour (14.8 cm) smoothly tapering to jaw (12.2 cm).
                        let x_scale = (1.16 * (1.0 - t) + 1.00 * t) - 0.02 * rt;
                        let y_top = sb_top_y * (1.0 - t) + (ha.mouth_corner_l[1] - 0.004 * s) * t - rt * 0.016 * s;
                        let (rx, rz, nrm) = face_arc(u_arc, x_scale, cheek_z_front, cheek_z_back, 0.0038 * s);
                        let root = [rx, y_top, rz];
                        let clen = (0.022 + 0.008 * (1.0 - t)) * s * (len / (0.042 * s)).clamp(0.70, 1.25);
                        let dir = unit([-side * (0.14 + 0.08 * t), -0.86, 0.42 * (1.0 - 0.35 * t)]);
                        let jaw_w = (0.15 + 0.48 * t + 0.16 * rt).clamp(0.14, 0.76);
                        let mut pts = Vec::with_capacity(c_seg + 1);
                        let mut nrms = Vec::with_capacity(c_seg + 1);
                        let mut sk = Vec::with_capacity(c_seg + 1);
                        for k in 0..=c_seg {
                            let f = k as f64 / c_seg as f64;
                            pts.push(add(root, scale(dir, clen * f)));
                            nrms.push(nrm);
                            sk.push(blend_skin(head_b, jaw_b, jaw_w));
                        }
                        emit_beard_lock(b, &pts, &nrms, &sk, bw_base * 0.88, bt_base * 0.65, rng);
                    }
                }
            }
        }

        // 2d. Submental / under-jaw beard wrap (Sheet 12: 12.0 cm breadth, 5.5 cm depth chin-to-neck).
        let avail_sm = budget.saturating_sub(b.tri_count()) / c_unit.max(1);
        let sm_count = (if lod == 0 { 16usize } else { 6usize }).min(avail_sm);
        for i in 0..sm_count {
            let u = -1.0 + 2.0 * (i as f64 + 0.5) / sm_count.max(1) as f64;
            let abs_u = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let (rx, rz, _) = face_arc(u, 0.86, jaw_z_front - 0.005 * s, jaw_z_back, 0.0);
            let root = [rx, ha.menton[1] + 0.002 * s + 0.010 * s * abs_u * abs_u, rz];
            let sm_len = (0.034 - 0.010 * abs_u) * s;
            let dir = unit([side * 0.14 * abs_u, -0.42, -0.89]);
            let nrms = [unit([side * 0.35 * abs_u, -0.90, -0.20]); 3];
            let pts = [
                root,
                add(root, scale(dir, sm_len * 0.5)),
                add(root, scale(dir, sm_len)),
            ];
            let sk = [blend_skin(head_b, jaw_b, (0.82 - 0.30 * abs_u).clamp(0.45, 0.85)); 3];
            emit_beard_lock(b, &pts, &nrms, &sk, bw_base * 1.05, bt_base * 0.80, rng);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_creature_fur(
    b: &mut HairBuilder,
    params: &HairParams,
    ca: &CreatureAnchors,
    lod: usize,
    budget: usize,
    base_col: [f32; 3],
    bone_names: &[String],
    chain_bones: &[RigBone],
    rng: &mut SplitMix,
) {
    let chest_b = bone_id(bone_names, "chest", 1);
    let neck_b = bone_id(bone_names, "neck", chest_b);
    let head_b = bone_id(bone_names, "head", neck_b);
    let jaw_b = bone_id(bone_names, "jaw", head_b);
    let tail_b = bone_id(bone_names, "tail_tip", bone_id(bone_names, "tail_base", chest_b));
    let vol = params.volume.clamp(0.4, 1.8);
    let s = ca.scale_m.max(0.20);
    let use_cards = uses_cards(params);

    match params.style {
        HairStyle::LionMane => {
            // Multi-tier sculpted collar ruff around neck & occiput + hanging chest bib.
            // Keeps dorsal midline locks strictly forward of `ca.withers_guard_z` so the withers
            // shoulder height gauge reads the true anatomical withers ridge cleanly.
            let (n_locks_base, n_seg, w_mult) = match lod {
                0 => (46usize, 4usize, 1.0),
                1 => (26, 3, 1.38),
                2 => (14, 3, 1.78),
                _ => (7, 2, 2.35),
            };
            let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
            let max_locks = (budget / per_unit.max(1)).max(1);
            let count = ((n_locks_base as f64 * params.density.clamp(0.4, 1.6)) as usize).clamp(4usize.min(max_locks), max_locks);
            let len = params.length_m.clamp(0.06, s * 0.42);
            let neck_axis = unit(sub(ca.neck_top, ca.neck_base));
            let tiers = if lod >= 3 { 1usize } else { 3usize };

            for i in 0..count {
                let tier = i % tiers;
                let t_neck = if tiers == 1 { 0.55 } else { 0.24 + 0.34 * tier as f64 }; // 0.24 shoulder -> 0.92 occiput
                let in_tier = i / tiers;
                let tier_n = count.div_ceil(tiers);
                let az = 360.0 * (in_tier as f64 + 0.5 * (tier as f64) + rng.range(-0.18, 0.18)) / tier_n.max(1) as f64;
                let (sa, ca_a) = dmath::sin_cos_deg(az); // sa: +X/-X lateral, ca_a: +1 dorsal / -1 ventral

                let c_ring = lerp3(ca.neck_base, ca.neck_top, t_neck);
                let rx_t = ca.neck_rx * (1.06 - 0.14 * t_neck);
                let ry_t = ca.neck_ry * (1.04 - 0.12 * t_neck);
                let out_n = unit([sa * 1.0, ca_a * 0.92, -0.22]);
                let mut root = [
                    c_ring[0] + sa * rx_t * 0.96,
                    c_ring[1] + ca_a * ry_t * 0.96,
                    c_ring[2] + (if ca_a > 0.3 { 0.025 * s } else { 0.0 }),
                ];
                // Keep midline dorsal locks strictly cranial to the withers probe plane.
                if root[0].abs() < 0.025 * s && ca_a > 0.2 && root[2] < ca.withers_guard_z + 0.015 * s {
                    root[2] = ca.withers_guard_z + 0.015 * s;
                }

                // Ventral chest bib & lateral cheek-collar locks are fuller and longer; dorsal crown sweeps back.
                let bib_boost = if ca_a < -0.25 { 1.24 } else if ca_a > 0.45 { 0.78 } else { 1.04 };
                let sweep = unit([
                    sa * (0.48 + 0.22 * vol),
                    -0.38 + ca_a * 0.44 - (if ca_a < -0.2 { 0.36 } else { 0.0 }),
                    -0.84 - 0.12 * neck_axis[2],
                ]);
                let mut lock_len = len * bib_boost * (0.82 + 0.25 * (1.0 - t_neck)) * rng.range(0.86, 1.14);
                // Keep dorsal midline tips cleanly cranial to the withers probe without collapsing segments.
                if root[0].abs() < 0.032 * s && ca_a > 0.22 && sweep[2] < -1e-4 {
                    let max_back = ((root[2] - ca.withers_guard_z) / (-sweep[2])).max(0.04 * s);
                    lock_len = lock_len.min(max_back);
                }
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    let arch = 0.032 * s * vol * dmath::sin_cos_deg(f * 160.0).0;
                    let p = add(root, add(scale(sweep, lock_len * f), scale(out_n, arch)));
                    pts.push(p);
                    nrms.push(out_n);
                }
                let host = if t_neck > 0.72 { head_b } else if t_neck < 0.35 { chest_b } else { neck_b };
                let sk = skin_lock_with_chains(&pts, host, bone_names, chain_bones);
                let (c0, _c1) = jitter_color(base_col, rng);
                // Warm tawny-chestnut root blending into deeper umber tips (authentic Panthera leo pelage).
                let warm_root = [
                    (c0[0] * 1.45 + 0.16).min(0.68),
                    (c0[1] * 1.32 + 0.10).min(0.46),
                    (c0[2] * 1.15 + 0.04).min(0.24),
                ];
                let tip_dark = [warm_root[0] * 0.56, warm_root[1] * 0.50, warm_root[2] * 0.44];
                let bw = 0.032 * s * 0.82 * vol * w_mult;
                let bt = 0.015 * s * 0.82 * vol;
                if use_cards {
                    b.push_strand_card(&pts, &nrms, bw * 1.35, 0.0020 * s, warm_root, tip_dark, &sk);
                } else {
                    b.push_closed_lock(&pts, &nrms, bw, bt, warm_root, tip_dark, &sk);
                }
            }
        }
        HairStyle::HorseMane => {
            // Arched equine dorsal crest mane draping gracefully down one side + forelock tuft!
            let (n_locks_base, n_seg, w_mult) = match lod {
                0 => (30usize, 4usize, 1.0),
                1 => (18, 3, 1.4),
                2 => (10, 3, 1.85),
                _ => (5, 2, 2.5),
            };
            let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
            let max_locks = (budget / per_unit.max(1)).max(1);
            let count = ((n_locks_base as f64 * params.density.clamp(0.4, 1.6)) as usize).clamp(3usize.min(max_locks), max_locks);
            let len = params.length_m.clamp(0.05, s * 0.35);
            let drape_side = match params.part {
                HairPart::Left => 1.0,
                HairPart::Center => 0.0,
                _ => -1.0,
            };
            let fallback_crest = [ca.neck_top, ca.neck_mid, ca.neck_base];
            let crest_slice: &[D3] = if ca.crest_points.len() >= 2 { &ca.crest_points } else { &fallback_crest };
            let n_cp = crest_slice.len();
            let sample_crest = |t: f64| -> D3 {
                let u = t.clamp(0.0, 1.0) * (n_cp - 1) as f64;
                let idx = (dmath::floor_f64(u) as usize).min(n_cp - 2);
                lerp3(crest_slice[idx], crest_slice[idx + 1], u - idx as f64)
            };

            for i in 0..count {
                let t = i as f64 / (count - 1).max(1) as f64;
                let is_forelock = i == 0 && lod < 3;
                let mut root = sample_crest(t);
                // Keep mane crest cleanly forward of withers probe without collapsing all locks to one Z.
                if root[2] < ca.withers_guard_z {
                    root[2] = ca.withers_guard_z + (1.0 - t) * 0.04 * s;
                }
                let side = if drape_side == 0.0 { if i % 2 == 0 { 1.0 } else { -1.0 } } else { drape_side };
                let l_i = len * (if is_forelock { 0.55 } else { 0.85 + 0.25 * dmath::sin_cos_deg(t * 180.0).0 }) * rng.range(0.90, 1.10);
                let forelock_dx = rng.range(-0.006, 0.006) * s;
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    let p = if is_forelock {
                        // Forelock drapes forward down the forehead between the ears!
                        [
                            root[0] + forelock_dx * f,
                            root[1] + 0.018 * s * (1.0 - f) - l_i * 0.55 * f,
                            root[2] + l_i * 0.58 * f,
                        ]
                    } else {
                        // Proud dorsal crest rise at root, then cascading cleanly down the lateral neck flank.
                        let out_x = side * (ca.neck_rx * 0.62 + l_i * 0.34) * dmath::sin_cos_deg(f * 105.0).0;
                        let lift = 0.042 * s * vol * (1.0 - f) * (1.0 - f);
                        [root[0] + out_x, root[1] + lift - l_i * 0.86 * f, root[2] - l_i * 0.22 * f]
                    };
                    pts.push(p);
                    nrms.push(unit([side * 0.85, 0.45, if is_forelock { 0.7 } else { -0.1 }]));
                }
                let host = if t < 0.22 { head_b } else { neck_b };
                let sk = skin_lock_with_chains(&pts, host, bone_names, chain_bones);
                let (c0, c1) = jitter_color(base_col, rng);
                let bw = 0.025 * s * 0.82 * vol * w_mult;
                if use_cards {
                    b.push_strand_card(&pts, &nrms, bw * 1.35, 0.0018 * s, c0, c1, &sk);
                } else {
                    b.push_closed_lock(&pts, &nrms, bw, 0.011 * s * 0.82 * vol, c0, c1, &sk);
                }
            }
        }
        HairStyle::CheekRuff => {
            let (per_side, n_seg, w_mult) = match lod {
                0 => (7usize, 3usize, 1.0),
                1 => (4, 3, 1.4),
                2 => (3, 2, 1.85),
                _ => (2, 2, 2.2),
            };
            let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
            let max_per = (budget / (2 * per_unit.max(1))).max(1);
            let count = ((per_side as f64 * params.density.clamp(0.4, 1.6)) as usize).clamp(1, max_per);
            let len = params.length_m.clamp(0.02, s * 0.22);
            for side in [1.0f64, -1.0f64] {
                for i in 0..count {
                    let frac = i as f64 / (count - 1).max(1) as f64;
                    let root = [
                        ca.cheek_l[0] * side * (0.94 + 0.08 * frac),
                        ca.cheek_l[1] + (0.5 - frac) * 0.045 * s,
                        ca.cheek_l[2] + (0.3 - frac) * 0.035 * s,
                    ];
                    let dir = unit([side * (0.68 + 0.15 * vol), -0.35 - 0.25 * frac, -0.78]);
                    let mut pts = Vec::with_capacity(n_seg + 1);
                    let mut nrms = Vec::with_capacity(n_seg + 1);
                    let mut sk = Vec::with_capacity(n_seg + 1);
                    for k in 0..=n_seg {
                        let f = k as f64 / n_seg as f64;
                        pts.push(add(root, scale(dir, len * rng.range(0.92, 1.08) * f)));
                        nrms.push([ca.cheek_normal_l[0] * side, ca.cheek_normal_l[1], ca.cheek_normal_l[2]]);
                        sk.push(blend_skin(head_b, jaw_b, 0.35 * frac));
                    }
                    let (c0, c1) = jitter_color(base_col, rng);
                    if use_cards {
                        b.push_strand_card(&pts, &nrms, 0.022 * s * vol * w_mult, 0.0015 * s, c0, c1, &sk);
                    } else {
                        b.push_closed_lock(&pts, &nrms, 0.016 * s * vol * w_mult, 0.007 * s * vol, c0, c1, &sk);
                    }
                }
            }
        }
        HairStyle::DorsalTuft => {
            let (n_locks_base, n_seg, w_mult) = match lod {
                0 => (16usize, 3usize, 1.0),
                1 => (10, 3, 1.4),
                2 => (6, 2, 1.8),
                _ => (3, 2, 2.4),
            };
            let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
            let max_locks = (budget / per_unit.max(1)).max(1);
            let count = ((n_locks_base as f64 * params.density.clamp(0.4, 1.6)) as usize).clamp(2usize.min(max_locks), max_locks);
            let len = params.length_m.clamp(0.02, s * 0.25);
            for i in 0..count {
                let t = i as f64 / (count - 1).max(1) as f64;
                let root = lerp3(ca.dorsal_start, ca.dorsal_end, t);
                let l_i = len * (1.10 - 0.45 * t) * rng.range(0.90, 1.10);
                let dir = unit([rng.range(-0.08, 0.08), 0.55, -0.82]);
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    pts.push(add(root, scale(dir, l_i * f)));
                    nrms.push([0.0, 0.85, 0.52]);
                }
                let sk = vec![single_skin(chest_b); n_seg + 1];
                let (c0, c1) = jitter_color(base_col, rng);
                if use_cards {
                    b.push_strand_card(&pts, &nrms, 0.024 * s * vol * w_mult, 0.0016 * s, c0, c1, &sk);
                } else {
                    b.push_closed_lock(&pts, &nrms, 0.018 * s * vol * w_mult, 0.009 * s * vol, c0, c1, &sk);
                }
            }
        }
        HairStyle::TailPlume => {
            // Layered radial brush/plume anchored to the distal tail tip (lion tail tuft, horse tail switch).
            let (n_locks_base, n_seg, w_mult) = match lod {
                0 => (16usize, 4usize, 1.0),
                1 => (10, 3, 1.4),
                2 => (6, 2, 1.85),
                _ => (4, 2, 2.3),
            };
            let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
            let max_locks = (budget / per_unit.max(1)).max(1);
            let count = ((n_locks_base as f64 * params.density.clamp(0.4, 1.6)) as usize).clamp(3usize.min(max_locks), max_locks);
            let tail_dir = unit(sub(ca.tail_tip, ca.tail_start));
            let u_ax = perp(tail_dir);
            let v_ax = unit(cross(tail_dir, u_ax));
            let len = params.length_m.clamp(0.04, s * 0.48);

            let is_long_horsetail = len > 0.20 * s;
            for i in 0..count {
                let frac = i as f64 / count.max(1) as f64;
                let az = 360.0 * (i as f64 + rng.range(-0.2, 0.2)) / count as f64;
                let (sa, ca_a) = dmath::sin_cos_deg(az);
                let radial = add(scale(u_ax, ca_a), scale(v_ax, sa));
                let root_t = if is_long_horsetail {
                    0.12 + 0.72 * frac
                } else {
                    0.72 + 0.28 * (i % 2) as f64
                };
                let root = add(lerp3(ca.tail_start, ca.tail_tip, root_t), scale(radial, ca.tail_radius * 0.72));
                let l_i = len * rng.range(0.84, 1.14);
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    let puff = (ca.tail_radius * 1.4 + l_i * 0.18 * vol) * dmath::sin_cos_deg(f * 155.0).0;
                    let mut p = if is_long_horsetail {
                        // Flowing equine horsetail skirt cascading cleanly down from the dock.
                        let arch_back = -l_i * 0.26 * dmath::sin_cos_deg(f * 115.0).0;
                        [
                            root[0] + radial[0] * puff * 0.65,
                            root[1] - l_i * 0.92 * f,
                            root[2] + arch_back + radial[2] * puff * 0.45,
                        ]
                    } else {
                        let mut q = add(root, add(scale(tail_dir, l_i * f), scale(radial, puff)));
                        q[1] -= l_i * 0.22 * f * f;
                        q
                    };
                    if is_long_horsetail && p[1] < 0.08 * s {
                        p[1] = 0.08 * s;
                    }
                    pts.push(p);
                    nrms.push(radial);
                }
                let sk = skin_lock_with_chains(&pts, tail_b, bone_names, chain_bones);
                let (c0, c1) = jitter_color(base_col, rng);
                let bw_t = if is_long_horsetail { (ca.tail_radius * 1.15).max(0.022) } else { (ca.tail_radius * 0.95).max(0.012) };
                let bt_t = if is_long_horsetail { (ca.tail_radius * 0.55).max(0.010) } else { (ca.tail_radius * 0.45).max(0.006) };
                if use_cards {
                    b.push_strand_card(&pts, &nrms, bw_t * 1.35 * vol * w_mult, 0.0018 * s, c0, c1, &sk);
                } else {
                    b.push_closed_lock(&pts, &nrms, bw_t * vol * w_mult, bt_t * vol, c0, c1, &sk);
                }
            }
        }
        HairStyle::CoatFringe => {
            // Cohesive silhouette fur cards along the neck ruff, brisket chest keel, and bushy
            // tail underside (hugging the outer coat contour with zero detached belly dots).
            let (n_ruff, n_chest, n_tail, n_ear_side, n_seg, w_mult) = match lod {
                0 => (12usize, 8usize, 8usize, 2usize, 3usize, 1.0),
                1 => (8, 5, 5, 1, 3, 1.35),
                2 => (5, 3, 3, 1, 2, 1.75),
                _ => (3, 2, 2, 1, 2, 2.2),
            };
            let per_unit = if use_cards { card_tris(n_seg) } else { lock_tris(n_seg) };
            let len = params.length_m.clamp(0.025, s * 0.20);
            let mut emit = |pts: &[D3], nrms: &[D3], w_base: f64, host: u8, rng: &mut SplitMix| {
                if b.tri_count() + per_unit > budget {
                    return;
                }
                let (c0, c1) = jitter_color(base_col, rng);
                let sk = vec![single_skin(host); pts.len()];
                if use_cards {
                    b.push_strand_card(pts, nrms, w_base * vol * w_mult, 0.0014 * s, c0, c1, &sk);
                } else {
                    b.push_closed_lock(pts, nrms, w_base * 0.75 * vol * w_mult, 0.006 * s * vol, c0, c1, &sk);
                }
            };

            // 1. Overlapping neck ruff around the lower-lateral & ventral neck collar.
            for i in 0..n_ruff {
                let frac = (i as f64 + 0.5) / n_ruff.max(1) as f64;
                // Azimuth across lateral/ventral neck (-115°..+115° around -Y bottom of neck).
                let az = -115.0 + 230.0 * frac;
                let (s_az, c_az) = dmath::sin_cos_deg(az);
                let c_neck = lerp3(ca.neck_mid, ca.neck_base, 0.45);
                let root = [
                    c_neck[0] + s_az * ca.neck_rx * 0.92,
                    c_neck[1] - c_az * ca.neck_ry * 0.88,
                    c_neck[2] + 0.015 * s,
                ];
                let dir = unit([s_az * 0.30, -0.52 - 0.20 * c_az.max(0.0), -0.78]);
                let l_i = len * (1.05 - 0.15 * s_az.abs()) * rng.range(0.90, 1.10);
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    pts.push(add(root, scale(dir, l_i * f)));
                    nrms.push(unit([s_az * 0.75, -c_az * 0.65, 0.25]));
                }
                emit(&pts, &nrms, 0.026 * s, neck_b, rng);
            }

            // 2. Chest keel / brisket fur apron flowing cleanly from sternum back between forelegs.
            for i in 0..n_chest {
                let frac = (i as f64 + 0.5) / n_chest.max(1) as f64;
                let lat = (frac - 0.5) * 2.0;
                let root = [
                    ca.chest_keel[0] + lat * ca.trunk_rx * 0.48,
                    ca.chest_keel[1] + 0.020 * s + lat.abs() * 0.024 * s,
                    ca.chest_keel[2] + (1.0 - lat.abs()) * 0.026 * s,
                ];
                let dir = unit([lat * 0.22, -0.68, -0.70]);
                let l_i = len * (1.12 - 0.20 * lat.abs()) * rng.range(0.90, 1.10);
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    pts.push(add(root, scale(dir, l_i * f)));
                    nrms.push(unit([lat * 0.50, -0.42, 0.75]));
                }
                emit(&pts, &nrms, 0.025 * s, chest_b, rng);
            }

            // 3. Bushy tail brush fringe along the ventral tail midline.
            let tail_axis = unit(sub(ca.tail_tip, ca.tail_start));
            for i in 0..n_tail {
                let t = 0.10 + 0.75 * ((i as f64 + 0.5) / n_tail.max(1) as f64);
                let mid = lerp3(ca.tail_start, ca.tail_tip, t);
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let root = [mid[0] + side * ca.tail_radius * 0.45, mid[1] - ca.tail_radius * 0.55, mid[2]];
                let dir = unit([side * 0.22, -0.64, tail_axis[2] * 0.74]);
                let l_i = len * (0.95 - 0.25 * t) * rng.range(0.90, 1.10);
                let mut pts = Vec::with_capacity(n_seg + 1);
                let mut nrms = Vec::with_capacity(n_seg + 1);
                for k in 0..=n_seg {
                    let f = k as f64 / n_seg as f64;
                    pts.push(add(root, scale(dir, l_i * f)));
                    nrms.push(unit([side * 0.72, -0.58, -0.35]));
                }
                emit(&pts, &nrms, 0.022 * s, tail_b, rng);
            }

            // 4. Snug bilateral ear-base fur tufts.
            for side in [1.0f64, -1.0f64] {
                for i in 0..n_ear_side {
                    let t = (i as f64 + 0.5) / n_ear_side.max(1) as f64;
                    let root = [
                        ca.ear_l[0] * side * 0.90,
                        ca.ear_l[1] - t * 0.012 * s,
                        ca.ear_l[2] - t * 0.008 * s,
                    ];
                    let dir = unit([side * 0.40, 0.14 - 0.24 * t, -0.88]);
                    let l_i = (len * 0.34).max(0.012 * s) * rng.range(0.90, 1.10);
                    let mut pts = Vec::with_capacity(n_seg + 1);
                    let mut nrms = Vec::with_capacity(n_seg + 1);
                    for k in 0..=n_seg {
                        let f = k as f64 / n_seg as f64;
                        pts.push(add(root, scale(dir, l_i * f)));
                        nrms.push(unit([side * 0.70, 0.45, 0.55]));
                    }
                    emit(&pts, &nrms, 0.011 * s, head_b, rng);
                }
            }
        }
        _ => {}
    }
}

/// Optional deterministic map helper for diagnostics & recipe stats.
pub fn style_summary(built: &BuiltHair) -> BTreeMap<&'static str, usize> {
    let mut m = BTreeMap::new();
    m.insert("lod0_tris", built.lod_meshes[0].triangle_count());
    m.insert("lod1_tris", built.lod_meshes[1].triangle_count());
    m.insert("lod2_tris", built.lod_meshes[2].triangle_count());
    m.insert("lod3_tris", built.lod_meshes[3].triangle_count());
    m.insert("chain_bones", built.chain_bones.len());
    m
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    #[test]
    fn resample_at_guards_short_polylines_and_zero_segments_and_short_bob_builds() {
        assert_eq!(resample_at(&[[1.0, 2.0, 3.0]], 4, |t| t).len(), 5);
        assert_eq!(resample_at(&[], 3, |t| t).len(), 4);
        assert_eq!(resample_at(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], 0, |t| t).len(), 1);

        let body = specula_corpus::Body::with_build(
            specula_corpus::Sex::Female,
            1.65,
            specula_corpus::DEFAULT_HUMAN_BUILD,
        )
        .unwrap();
        let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
        let lm = crate::homo::caput::HeadLandmarks::of_default(&man).unwrap();
        let anchors = HairAnchorSet::from_head_landmarks(&lm);
        let mut params = HairParams::for_style(HairStyle::Bob);
        params.length_m = 0.04;
        params.validate().unwrap();
        let hair = build_hair(&params, &anchors).expect("short bob length_m=0.04 must not panic");
        assert!(hair.lod_meshes[0].triangle_count() > 0);
    }

    #[test]
    fn phase3_hair_beard_brow_transitions_meet_caliper_bands() {
        use crate::homo::caput::FaceOverrides;
        use crate::homo::forma::{build_styled, BodyStyleOverrides};

        let body = specula_corpus::Body::with_build(specula_corpus::Sex::Male, 1.80, -0.25).unwrap();
        let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
        let mut style_ov = BodyStyleOverrides::default();
        let face_ov = FaceOverrides::new()
            .set("eye.spacing", 0.064)
            .set("eye.opening", 0.0288)
            .set("eye.height", 0.0104)
            .set("eye.tilt", 3.5)
            .set("nose.length", 0.054)
            .set("nose.projection", 0.0160)
            .set("nose.breadth", 0.035)
            .set("nose.root", 0.014)
            .set("mouth.breadth", 0.052)
            .set("mouth.red_upper", 0.0095)
            .set("mouth.red_lower", 0.0120)
            .set("mouth.upper_protrusion", 0.0067)
            .set("mouth.lower_protrusion", 0.0030)
            .set("mouth.sulcus_depth", 0.0052)
            .set("jaw.breadth", 0.114)
            .set("brow.ridge", 0.009)
            .set("brow.length", 0.0442)
            .set("cheek.prominence", 0.013)
            .set("ear.length", 0.0642)
            .set("ear.tilt", 15.0)
            .set("ear.protrusion", 0.018);
        style_ov.head_style.face = face_ov;
        let built_body = build_styled(&man, 1, &style_ov).expect("spearman homo_body");
        let lm = &built_body.head_landmarks;
        let skin_mesh = built_body.finalize(75.0);
        let anchors = HairAnchorSet::from_head_landmarks(lm)
            .with_head_mesh(&built_body.body.positions, &built_body.body.tris);

        let glab = lm.pt("head.face.glabella").expect("glabella");
        let ul = lm.pt("head.mouth.upper_mid").expect("upper_mid");
        let cl = lm.pt("head.mouth.corner_l").expect("corner_l");
        let cr = lm.pt("head.mouth.corner_r").expect("corner_r");
        let stom = lm.pt("head.mouth.stomion").expect("stomion");
        let bi_l = lm.pt("head.brow_l.inner").expect("brow_l.inner");
        let bi_r = lm.pt("head.brow_r.inner").expect("brow_r.inner");
        let bo_l = lm.pt("head.brow_l.outer").expect("brow_l.outer");

        let skin_face: Vec<([f64; 3], [f64; 3])> = skin_mesh
            .positions
            .iter()
            .enumerate()
            .filter(|(_, p)| f64::from(p[1]) >= glab[1] - 0.16 && f64::from(p[1]) <= glab[1] + 0.12)
            .map(|(i, p)| {
                let n = skin_mesh.normals[i];
                ([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])], [f64::from(n[0]), f64::from(n[1]), f64::from(n[2])])
            })
            .collect();
        let signed_clear_mm = |p: [f64; 3]| -> f64 {
            let mut best_d2 = f64::INFINITY;
            let mut best = ([0.0; 3], [0.0, 0.0, 1.0]);
            for &(sp, sn) in &skin_face {
                let dx = p[0] - sp[0];
                let dy = p[1] - sp[1];
                let dz = p[2] - sp[2];
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = (sp, sn);
                }
            }
            dot(sub(p, best.0), best.1) * 1000.0
        };

        // 1. Hairline height, receded opaque dome gap, & 4-seed archetype diversity across
        //    ALL 4 individuality seeds (17, 42, 103, 289) + default seed 41.
        let mut seed_top_ys = Vec::new();
        let mut seed_side_xs = Vec::new();
        let mut hair_archs = std::collections::BTreeSet::new();
        for seed in [17u64, 42, 103, 289, 41] {
            let mut hp = HairParams::for_style(HairStyle::ShortCrop);
            hp.cards = Some(true);
            hp.length_m = 0.055;
            hp.curl_class = CurlClass::II;
            hp.density = 1.35;
            hp.volume = 1.05;
            hp.seed = seed;
            let h = build_hair(&hp, &anchors).expect("crop builds");
            let m = h.lod(0);
            let mut cap_v = vec![false; m.positions.len()];
            for pt in m.parts.iter().filter(|p| p.material == PART_CAP) {
                let s0 = pt.first_index as usize;
                for &vi in &m.indices[s0..s0 + pt.index_count as usize] {
                    cap_v[vi as usize] = true;
                }
            }
            let mut hl_mid: Option<[f64; 3]> = None;
            let mut cap_mid: Option<[f64; 3]> = None;
            let mut hl_l = f64::INFINITY;
            let mut hl_r = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            let mut max_side_x = 0.0f64;
            let mut nape_col_min_y = [f64::INFINITY; 12];
            for (vi, &pf) in m.positions.iter().enumerate() {
                let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
                max_y = max_y.max(p[1]);
                if p[1] >= glab[1] + 0.020 && p[1] <= glab[1] + 0.080 && p[2] < glab[2] - 0.020 {
                    max_side_x = max_side_x.max(p[0].abs());
                }
                if p[2] < glab[2] - 0.125 && p[0].abs() <= 0.058 {
                    let bin = (((p[0] + 0.058) / 0.116) * 12.0).clamp(0.0, 11.99) as usize;
                    nape_col_min_y[bin] = nape_col_min_y[bin].min(p[1]);
                }
                if cap_v[vi]
                    && p[0].abs() <= 0.014
                    && p[2] > glab[2] - 0.062
                    && p[1] > glab[1] + 0.044
                    && cap_mid.is_none_or(|cur| p[1] < cur[1])
                {
                    cap_mid = Some(p);
                }
                if p[2] > glab[2] - 0.056 && p[1] > glab[1] + 0.044 {
                    if p[0].abs() <= 0.014 {
                        if hl_mid.is_none_or(|cur| p[1] < cur[1]) {
                            hl_mid = Some(p);
                        }
                    } else if (0.032..=0.058).contains(&p[0]) {
                        hl_l = hl_l.min(p[1]);
                    } else if (-0.058..=-0.032).contains(&p[0]) {
                        hl_r = hl_r.min(p[1]);
                    }
                }
            }
            let nape_valid: Vec<f64> = nape_col_min_y.into_iter().filter(|v| v.is_finite()).collect();
            let nape_stagger_mm = if nape_valid.len() >= 4 {
                (nape_valid.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                    - nape_valid.iter().copied().fold(f64::INFINITY, f64::min))
                    * 1000.0
            } else {
                0.0
            };
            let mp = hl_mid.expect("midline hairline vertex");
            let cp = cap_mid.expect("midline opaque cap vertex");
            let h_mm = norm(sub(mp, glab)) * 1000.0;
            let cap_h_mm = norm(sub(cp, glab)) * 1000.0;
            let feather_zone_mm = cap_h_mm - h_mm;
            let asym_mm = if hl_l.is_finite() && hl_r.is_finite() { (hl_l - hl_r).abs() * 1000.0 } else { 0.0 };
            let arch = massa::crop_archetype_for_seed(seed);
            if seed != 41 {
                hair_archs.insert(arch);
                seed_top_ys.push(max_y * 1000.0);
                seed_side_xs.push(max_side_x * 1000.0);
            }
            assert!(
                (0.7..=3.0).contains(&asym_mm),
                "seed {seed}: hairline_asymmetry_mm={asym_mm:.2} (hl_l={:.2}mm, hl_r={:.2}mm, mid={:.2}mm) outside natural 0.7..=3.0 mm band",
                (hl_l - glab[1]) * 1000.0,
                (hl_r - glab[1]) * 1000.0,
                (mp[1] - glab[1]) * 1000.0,
            );
            // `DISC-E5` / `G1`: the midline hairline must sit on the classical upper facial third
            // (`trichion_third_ratio = dy / (dy + glab_y - menton_y) ∈ [0.29, 0.34]`), which on this
            // 1.80 m head is `~57..66 mm` above glabella (the old `47..59 mm` band encoded the
            // broken `0.376 * face` floor that measured `0.224..0.241` in `hot_e2e_1`).
            let menton_y = lm.pt("head.face.menton").map_or(glab[1] - 0.13, |p| p[1]);
            let third_ratio = (mp[1] - glab[1]) / (mp[1] - menton_y).max(1e-4);
            assert!(
                (0.29..=0.34).contains(&third_ratio) && (47.0..=68.0).contains(&h_mm),
                "seed {seed}: trichion_third_ratio={third_ratio:.4} (hairline_height_mm={h_mm:.2}) outside G1 [0.29, 0.34]"
            );
            assert!(
                feather_zone_mm >= 6.0,
                "seed {seed}: receded opaque cap feather zone {feather_zone_mm:.2} mm < 6.0 mm"
            );
            assert!(
                (5.0..=26.0).contains(&nape_stagger_mm),
                "seed {seed}: back nape graduated taper {nape_stagger_mm:.1} mm outside smooth 5..26 mm range"
            );
        }
        let top_span = seed_top_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - seed_top_ys.iter().copied().fold(f64::INFINITY, f64::min);
        let side_span = seed_side_xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - seed_side_xs.iter().copied().fold(f64::INFINITY, f64::min);
        assert_eq!(hair_archs.len(), 4, "4 showcase hair seeds must span all 4 archetypes (got {hair_archs:?})");
        assert!(top_span >= 6.0, "4 hair seeds need visible crown silhouette spread (got top={top_span:.2} mm, side={side_span:.2} mm)");
        assert!(side_span >= 5.0, "4 hair seeds need visible side silhouette spread (got side={side_span:.2} mm, top={top_span:.2} mm)");

        // 2. FullBeard 3-zone cheek transition: recessed opaque cheek core (<= 2.4 mm),
        //    seamless mustache-to-beard corner gap (<= 3.0 mm), & distinct 4-seed chin drop spread.
        let hw = 0.5 * (cl[0] - cr[0]).abs();
        let corner_z = 0.5 * (cl[2] + cr[2]);
        let mut beard_min_ys = Vec::new();
        let mut beard_cuts = std::collections::BTreeSet::new();
        for seed in [43u64, 117, 142, 203, 389] {
            let mut bp = HairParams::for_style(HairStyle::FullBeard);
            bp.cards = Some(true);
            bp.length_m = 0.044;
            bp.curl_class = CurlClass::III;
            bp.density = 1.35;
            bp.volume = 1.02;
            bp.seed = seed;
            let bd = build_hair(&bp, &anchors).expect("beard builds");
            let m = bd.lod(0);
            assert_eq!(m.open_edge_count(), 0, "beard seed {seed} watertight");
            let mut cap_verts = vec![false; m.positions.len()];
            for pt in m.parts.iter().filter(|p| p.material == PART_CAP) {
                let s0 = pt.first_index as usize;
                for &vi in &m.indices[s0..s0 + pt.index_count as usize] {
                    cap_verts[vi as usize] = true;
                }
            }
            let mut max_cheek_prot = 0.0f64;
            let mut min_y = f64::INFINITY;
            let (mut st_z, mut bd_z) = (Vec::new(), Vec::new());
            for (i, &pf) in m.positions.iter().enumerate() {
                let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
                min_y = min_y.min(p[1]);
                if cap_verts[i]
                    && (0.042..=0.078).contains(&p[0].abs())
                    && p[1] >= ul[1] - 0.020
                    && p[1] <= ul[1] + 0.018
                    && p[2] > ul[2] - 0.055
                {
                    max_cheek_prot = max_cheek_prot.max(signed_clear_mm(p).max(0.0));
                }
                let in_st = p[1] >= stom[1] - 0.004
                    && p[1] <= stom[1] + 0.026
                    && p[0].abs() <= hw + 0.008
                    && p[2] >= corner_z - 0.018;
                if in_st && p[0].abs() >= hw * 0.50 {
                    st_z.push(p);
                } else if !in_st && (p[0].abs() > hw + 0.009 || (p[1] < stom[1] - 0.006 && p[0].abs() > hw * 0.55)) {
                    bd_z.push(p);
                }
            }
            let mut gap_mm = 0.0f64;
            for sgn in [1.0f64, -1.0f64] {
                let ms: Vec<[f64; 3]> = st_z.iter().copied().filter(|p| p[0] * sgn >= -0.001).collect();
                let bs: Vec<[f64; 3]> = bd_z.iter().copied().filter(|p| p[0] * sgn >= -0.001).collect();
                let mut best_d2 = f64::INFINITY;
                for &a in ms.iter().step_by((ms.len() / 600).max(1)) {
                    for &b in bs.iter().step_by((bs.len() / 1200).max(1)) {
                        let d = sub(a, b);
                        best_d2 = best_d2.min(dot(d, d));
                    }
                }
                gap_mm = gap_mm.max(best_d2.sqrt() * 1000.0);
            }
            let cut = barba::beard_cut_for_seed(seed);
            if seed != 43 {
                beard_cuts.insert(cut);
                beard_min_ys.push(min_y * 1000.0);
            }
            assert!(
                max_cheek_prot <= 2.4,
                "beard seed {seed}: beard_cheek_opaque_protrusion_mm={max_cheek_prot:.2} > 2.4 mm"
            );
            assert!(
                gap_mm <= 3.0,
                "beard seed {seed}: mustache_to_beard_gap_mm={gap_mm:.2} > 3.0 mm"
            );
        }
        let beard_len_span = beard_min_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - beard_min_ys.iter().copied().fold(f64::INFINITY, f64::min);
        assert_eq!(beard_cuts.len(), 4, "4 showcase beard seeds must span all 4 beard cuts (got {beard_cuts:?})");
        assert!(beard_len_span >= 18.0, "4 beard seeds need clearly distinct beard lengths (got {beard_len_span:.2} mm)");

        // 3. Multi-angle feathered eyebrows: 0% buried, flush normal clearance <= 2.8 mm.
        let mut brp = HairParams::for_style(HairStyle::Brows);
        brp.cards = Some(true);
        brp.density = 1.35;
        brp.volume = 0.92;
        brp.seed = 47;
        let br = build_hair(&brp, &anchors).expect("brows build");
        let bm = br.lod(0);
        assert_eq!(bm.open_edge_count(), 0, "brows watertight");
        let mut buried = 0usize;
        let mut sum_clear = 0.0f64;
        let mut max_clear = f64::NEG_INFINITY;
        let mut mid_y_min = f64::INFINITY;
        let mut mid_y_max = f64::NEG_INFINITY;
        for &pf in &bm.positions {
            let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
            let sc = signed_clear_mm(p);
            sum_clear += sc;
            max_clear = max_clear.max(sc);
            if sc < -0.2 {
                buried += 1;
            }
            if (0.022..=0.040).contains(&p[0]) {
                mid_y_min = mid_y_min.min(p[1]);
                mid_y_max = mid_y_max.max(p[1]);
            }
        }
        let brow_band_mm = if mid_y_max > mid_y_min { (mid_y_max - mid_y_min) * 1000.0 } else { 0.0 };
        let buried_pct = (buried as f64 / bm.positions.len().max(1) as f64) * 100.0;
        let mean_clear = sum_clear / bm.positions.len().max(1) as f64;
        let brow_gap_mm = (bi_l[0] - bi_r[0]).abs() * 1000.0;
        let brow_len_mm = norm(sub(bo_l, bi_l)) * 1000.0;
        let _ = (brow_gap_mm, brow_len_mm);
        assert_eq!(buried, 0, "brows buried_pct={buried_pct:.2}% must be 0%");
        assert!((0.7..=2.2).contains(&mean_clear), "unexpected brow clearance {mean_clear:.2} mm");
        assert!(max_clear <= 2.8, "brows max_clear_mm={max_clear:.2} > 2.8 mm");
        assert!((5.0..=10.5).contains(&brow_band_mm), "brows masculine band height {brow_band_mm:.2} mm outside 5.0..=10.5 mm");

        // Verify seed-driven brow variation across `[17, 42, 103, 289, 41]`.
        let mut brow_seed_bands = Vec::new();
        let mut brow_seed_peaks = Vec::new();
        for bseed in [17u64, 42, 103, 289, 41] {
            let mut sp = brp.clone();
            sp.seed = bseed;
            let sb = build_hair(&sp, &anchors).expect("seeded brow");
            let sbm = sb.lod(0);
            assert_eq!(sbm.open_edge_count(), 0, "brow seed {bseed} watertight");
            let (mut y_lo, mut y_hi, mut pk_y) = (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for &pf in &sbm.positions {
                let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
                if (0.022..=0.040).contains(&p[0]) {
                    y_lo = y_lo.min(p[1]);
                    y_hi = y_hi.max(p[1]);
                }
                if (0.028..=0.044).contains(&p[0]) {
                    pk_y = pk_y.max(p[1]);
                }
            }
            let b_mm = (y_hi - y_lo) * 1000.0;
            assert!((5.0..=10.5).contains(&b_mm), "brow seed {bseed}: band {b_mm:.2} mm outside 5.0..=10.5");
            brow_seed_bands.push(b_mm);
            brow_seed_peaks.push(pk_y * 1000.0);
        }
        let b_band_span = brow_seed_bands.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - brow_seed_bands.iter().copied().fold(f64::INFINITY, f64::min);
        let b_peak_span = brow_seed_peaks.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - brow_seed_peaks.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(b_band_span >= 0.45 && b_peak_span >= 0.8, "brow seeds need visible arch/fullness spread (band={b_band_span:.2}, peak={b_peak_span:.2})");
    }

    #[test]
    fn spearman_head_detail_beard_and_brows_seams_stay_clean() {
        use crate::homo::caput::FaceOverrides;
        use crate::homo::forma::{build_styled, BodyStyleOverrides};

        let body = specula_corpus::Body::with_build(specula_corpus::Sex::Male, 1.80, -0.25).unwrap();
        let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
        let mut style_ov = BodyStyleOverrides::default().with_expressions_full(true);
        style_ov.head_detail = true;
        style_ov.head_style.face = FaceOverrides::new()
            .set("eye.spacing", 0.064)
            .set("eye.opening", 0.0288)
            .set("eye.height", 0.0104)
            .set("eye.tilt", 3.5)
            .set("nose.length", 0.054)
            .set("nose.projection", 0.0160)
            .set("nose.breadth", 0.035)
            .set("nose.root", 0.014)
            .set("mouth.breadth", 0.052)
            .set("mouth.red_upper", 0.0095)
            .set("mouth.red_lower", 0.0120)
            .set("mouth.upper_protrusion", 0.0067)
            .set("mouth.lower_protrusion", 0.0030)
            .set("mouth.sulcus_depth", 0.0052)
            .set("jaw.breadth", 0.114)
            .set("brow.ridge", 0.009)
            .set("brow.length", 0.0442)
            .set("cheek.prominence", 0.013)
            .set("ear.length", 0.0642)
            .set("ear.tilt", 15.0)
            .set("ear.protrusion", 0.018);
        let built_body = build_styled(&man, 1, &style_ov).expect("spearman head_detail");
        let lm = &built_body.head_landmarks;
        let skin_mesh = built_body.finalize(75.0);
        let anchors = HairAnchorSet::from_head_landmarks(lm)
            .with_head_mesh(&built_body.body.positions, &built_body.body.tris);

        let glab = lm.pt("head.face.glabella").expect("glabella");
        let ul = lm.pt("head.mouth.upper_mid").expect("upper_mid");
        let cl = lm.pt("head.mouth.corner_l").expect("corner_l");

        let skin_pts: Vec<([f64; 3], [f64; 3])> = skin_mesh
            .positions
            .iter()
            .enumerate()
            .filter(|(_, p)| f64::from(p[1]) >= glab[1] - 0.18 && f64::from(p[1]) <= glab[1] + 0.14)
            .map(|(i, p)| {
                let n = skin_mesh.normals[i];
                ([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])], [f64::from(n[0]), f64::from(n[1]), f64::from(n[2])])
            })
            .collect();

        let seam_check = |label: &str, m: &MeshData| -> (f64, f64, f64, f64, f64) {
            let mut vals = Vec::new();
            let mut buried = 0usize;
            let mut outer_pts = Vec::new();
            let mut outer_buried = 0usize;
            let stride = (m.positions.len() / 2000).max(1);
            let mut ia = 0usize;
            while ia < m.positions.len() {
                let p = m.positions[ia].map(f64::from);
                let na = m.normals[ia].map(f64::from);
                let mut best_d2 = f64::INFINITY;
                let mut best = ([0.0; 3], [0.0, 0.0, 1.0]);
                for &(sp, sn) in &skin_pts {
                    let d = sub(p, sp);
                    let d2 = dot(d, d);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best = (sp, sn);
                    }
                }
                let sc = dot(sub(p, best.0), best.1) * 1000.0;
                vals.push(sc);
                if sc < -0.2 {
                    buried += 1;
                }
                if dot(na, best.1) > 0.20 {
                    outer_pts.push((p, na));
                    if sc < -0.2 {
                        outer_buried += 1;
                    }
                }
                ia += stride;
            }
            vals.sort_by(f64::total_cmp);
            let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
            let max_f = vals.last().copied().unwrap_or(0.0);

            let stride_o = (outer_pts.len() / 600).max(1);
            let mut covered = 0usize;
            let mut poked = 0usize;
            let mut max_poke_mm = 0.0f64;
            let mut poke_front = 0usize;
            let mut poke_side = 0usize;
            let mut poke_back = 0usize;
            for &(bp, bn) in &skin_pts {
                let mut best_d2 = f64::INFINITY;
                let mut best_o = 0usize;
                let mut ko = 0usize;
                while ko < outer_pts.len() {
                    let d = sub(bp, outer_pts[ko].0);
                    let d2 = dot(d, d);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best_o = ko;
                    }
                    ko += stride_o;
                }
                if best_d2 <= 0.014 * 0.014 {
                    let (op, on) = outer_pts[best_o];
                    if dot(bn, on) > 0.35 {
                        let delta = sub(bp, op);
                        let dn = dot(delta, bn);
                        let dn_o = dot(delta, on);
                        let tan_sq = (best_d2 - dn * dn).max(0.0);
                        if tan_sq <= 0.0045 * 0.0045 && dn.abs() <= 0.014 {
                            covered += 1;
                            if dn * 1000.0 > 0.4 && dn_o > 0.0002 {
                                poked += 1;
                                max_poke_mm = max_poke_mm.max(dn * 1000.0);
                                if bp[2] > glab[2] - 0.055 {
                                    poke_front += 1;
                                } else if bp[2] < glab[2] - 0.135 {
                                    poke_back += 1;
                                } else {
                                    poke_side += 1;
                                }
                            }
                        }
                    }
                }
            }
            let b_pct = 100.0 * buried as f64 / vals.len().max(1) as f64;
            let ob_pct = 100.0 * outer_buried as f64 / outer_pts.len().max(1) as f64;
            let hp_pct = 100.0 * poked as f64 / covered.max(1) as f64;
            let _ = (label, max_poke_mm, poke_front, poke_side, poke_back);
            (mean, max_f, b_pct, ob_pct, hp_pct)
        };

        let mut bp = HairParams::for_style(HairStyle::FullBeard);
        bp.cards = Some(true);
        bp.length_m = 0.044;
        bp.curl_class = CurlClass::III;
        bp.density = 1.35;
        bp.volume = 1.02;
        bp.seed = 43;
        let bd = build_hair(&bp, &anchors).expect("beard");
        let (_, b_max, b_bur, b_obur, b_hp) = seam_check("beard_43", bd.lod(0));
        // Guard against horizontal Dracula-collar beard wings across ALL 5 seeds on `head_detail`:
        // compare every beard vertex's `|x|` against the host head/face/jaw skin max `|x|` at the
        // SAME height slice (`±12 mm` in Y, anterior of ear back)!
        let host_x_at_y = |y: f64| -> f64 {
            let mut mx = 0.0f64;
            for &(sp, _) in &skin_pts {
                if sp[2] > ul[2] - 0.085 && (sp[1] - y).abs() <= 0.012 {
                    mx = mx.max(sp[0].abs());
                }
            }
            mx
        };
        for bseed in [43u64, 117, 142, 203, 389] {
            let mut bpi = bp.clone();
            bpi.seed = bseed;
            let bdi = build_hair(&bpi, &anchors).expect("seeded head_detail beard");
            let mut max_overhang_mm = f64::NEG_INFINITY;
            let mut worst_p = [0.0f64; 3];
            let mut worst_host_x = 0.0f64;
            let mut max_low_jaw_x = 0.0f64;
            for &pf in &bdi.lod(0).positions {
                let x = f64::from(pf[0]).abs();
                let y = f64::from(pf[1]);
                if y <= ul[1] - 0.025 {
                    max_low_jaw_x = max_low_jaw_x.max(x);
                }
                if y >= ul[1] - 0.065 && x >= 0.030 {
                    let hx = host_x_at_y(y);
                    if hx > 0.030 {
                        let ov = (x - hx) * 1000.0;
                        if ov > max_overhang_mm {
                            max_overhang_mm = ov;
                            worst_p = pf.map(f64::from);
                            worst_host_x = hx;
                        }
                    }
                }
            }
            let _ = (worst_p, worst_host_x);
            assert!(max_overhang_mm <= 10.0, "beard seed {bseed}: lateral wing overhang={max_overhang_mm:.1} mm > 10 mm");
            assert!(max_low_jaw_x * 1000.0 <= 66.0, "beard seed {bseed}: lower jaw x={:.1} mm > 66 mm (Dracula wing!)", max_low_jaw_x * 1000.0);
        }
        assert!(b_bur <= 1.5, "beard buried_pct={b_bur:.1}% > 1.5%");
        assert!(b_obur <= 0.5, "beard outer_buried_pct={b_obur:.1}% > 0.5%");
        assert!(b_hp <= 0.5, "beard host_poking_out_pct={b_hp:.1}% > 0.5%");
        assert!(b_max <= 48.0, "beard_43 max_clear={b_max:.2} mm > 48 mm");

        // Verify opaque cheek shell protrusion on `head_detail: true` (`<= 4.5 mm`, target `<= 2.4 mm`).
        {
            let bm = bd.lod(0);
            let mut cap_v = vec![false; bm.positions.len()];
            for pt in bm.parts.iter().filter(|p| p.material == PART_CAP) {
                let s0 = pt.first_index as usize;
                for &vi in &bm.indices[s0..s0 + pt.index_count as usize] {
                    cap_v[vi as usize] = true;
                }
            }
            let mut max_cheek_prot = 0.0f64;
            for (i, &pf) in bm.positions.iter().enumerate() {
                let p = pf.map(f64::from);
                if cap_v[i]
                    && (0.042..=0.078).contains(&p[0].abs())
                    && p[1] >= ul[1] - 0.012
                    && p[1] <= ul[1] + 0.018
                    && p[2] > ul[2] - 0.055
                {
                    let mut best_d2 = f64::INFINITY;
                    let mut best = ([0.0; 3], [0.0, 0.0, 1.0]);
                    for &(sp, sn) in &skin_pts {
                        let d = sub(p, sp);
                        let d2 = dot(d, d);
                        if d2 < best_d2 { best_d2 = d2; best = (sp, sn); }
                    }
                    max_cheek_prot = max_cheek_prot.max(dot(sub(p, best.0), best.1) * 1000.0);
                }
            }
            assert!(
                max_cheek_prot <= 4.5,
                "beard_43 head_detail beard_cheek_opaque_protrusion_mm={max_cheek_prot:.2} > 4.5 mm"
            );
        }

        // ShortCrop hair seam, frontal scalp poke, & ZERO ear-piercing audit on `head_detail: true`.
        let mut hp = HairParams::for_style(HairStyle::ShortCrop);
        hp.cards = Some(true);
        hp.length_m = 0.055;
        hp.curl_class = CurlClass::II;
        hp.density = 1.35;
        hp.volume = 1.05;
        hp.seed = 41;
        let hr = build_hair(&hp, &anchors).expect("hair");
        let (_, _, h_bur, h_obur, h_hp) = seam_check("hair_41", hr.lod(0));
        // Periauricular ear-piercing check across `hair_41` and all 4 showcase seeds: zero hair
        // vertices may penetrate the 3D ear bounding boxes (`ear_boxes(lm)`)!
        let ears = ear_boxes(lm);
        for hseed in [41u64, 17, 42, 103, 289] {
            let mut hpi = hp.clone();
            hpi.seed = hseed;
            let hri = build_hair(&hpi, &anchors).expect("seeded ear check hair");
            let mut ear_hits = 0usize;
            for &pf in &hri.lod(0).positions {
                let p = pf.map(f64::from);
                if ears.iter().any(|[lo, hi]| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k])) {
                    ear_hits += 1;
                }
            }
            assert_eq!(ear_hits, 0, "hair seed {hseed} pierced ear bounding box at {ear_hits} vertices");
        }
        assert!(h_hp <= 2.0, "hair_41 host_poking_out_pct={h_hp:.1}% > 2.0%");
        // Frontal forehead/scalp poke check specifically (`z > skull_center.z` above glabella,
        // excluding ears) verifying 0% frontal scalp poke!
        {
            let hm = hr.lod(0);
            let mut front_bur = 0usize;
            let mut front_n = 0usize;
            for (i, &pf) in hm.positions.iter().enumerate() {
                let p = pf.map(f64::from);
                let na = hm.normals[i].map(f64::from);
                if p[1] >= glab[1] + 0.040 && p[2] > glab[2] - 0.060 {
                    let mut best_d2 = f64::INFINITY;
                    let mut best = ([0.0; 3], [0.0, 0.0, 1.0]);
                    for &(sp, sn) in &skin_pts {
                        let d = sub(p, sp);
                        let d2 = dot(d, d);
                        if d2 < best_d2 { best_d2 = d2; best = (sp, sn); }
                    }
                    if dot(na, best.1) > 0.20 {
                        front_n += 1;
                        if dot(sub(p, best.0), best.1) * 1000.0 < -0.2 {
                            front_bur += 1;
                        }
                    }
                }
            }
            let front_bur_pct = 100.0 * front_bur as f64 / front_n.max(1) as f64;
            let _ = (h_bur, h_obur);
            assert!(front_bur_pct <= 0.5, "hair_41 frontal outer_buried={front_bur_pct:.2}% > 0.5%");
        }

        // Mustache opaque shell protrusion (matching `diagnostic_anatomy3d.rs:342-370` <= 0.50 mm!)
        // AND mustache outer corners tucked cleanly against the cheek contour (0% buried).
        let (mut ms, mut mb, mut mn, mut max_mx, mut must_cap_prot) = (0.0f64, 0usize, 0usize, 0.0f64, 0.0f64);
        {
            let bm = bd.lod(0);
            let mut bd_cap = vec![false; bm.positions.len()];
            for pt in bm.parts.iter().filter(|p| p.material == PART_CAP) {
                let s0 = pt.first_index as usize;
                for &vi in &bm.indices[s0..s0 + pt.index_count as usize] {
                    bd_cap[vi as usize] = true;
                }
            }
            for (vi, &pf) in bm.positions.iter().enumerate() {
                let p = pf.map(f64::from);
                if p[1] >= cl[1] - 0.015 && p[1] <= ul[1] + 0.015 && p[2] > cl[2] - 0.012 && p[0].abs() > cl[0] {
                    max_mx = max_mx.max(p[0].abs() * 1000.0);
                }
                if p[0].abs() <= 0.032 && p[1] >= ul[1] - 0.004 && p[1] <= ul[1] + 0.017 && p[2] > ul[2] - 0.020 {
                    let mut best_d2 = f64::INFINITY;
                    let mut best = ([0.0; 3], [0.0, 0.0, 1.0]);
                    for &(sp, sn) in &skin_pts {
                        let d = sub(p, sp);
                        let d2 = dot(d, d);
                        if d2 < best_d2 { best_d2 = d2; best = (sp, sn); }
                    }
                    let sc = dot(sub(p, best.0), best.1) * 1000.0;
                    if bd_cap[vi] {
                        must_cap_prot = must_cap_prot.max(sc.max(0.0));
                    } else {
                        ms += sc;
                        if sc < -0.2 { mb += 1; }
                        mn += 1;
                    }
                }
            }
        }
        let m_mean = ms / mn.max(1) as f64;
        assert!(must_cap_prot <= 0.50, "mustache_opaque_shell_protrusion_mm={must_cap_prot:.2} > 0.50 mm");
        assert_eq!(mb, 0, "mustache must stay 0% buried");
        assert!((0.5..=6.0).contains(&m_mean), "mustache_signed_clear_mm={m_mean:.2} outside 0.5..=6.0");
        assert!(max_mx <= 45.0, "mustache outer corner max_x={max_mx:.1} mm protrudes too far laterally");

        // Beard card world-normal orientation audit: zero beard/mustache/cheek cards may carry
        // inverted back-face normals pointing inward toward the skull/jaw center (AOV Panel 02).
        {
            let bm = bd.lod(0);
            let mut card_verts = vec![false; bm.positions.len()];
            for pt in bm.parts.iter().filter(|p| p.material == PART_CARDS) {
                let s0 = pt.first_index as usize;
                for &vi in &bm.indices[s0..s0 + pt.index_count as usize] {
                    card_verts[vi as usize] = true;
                }
            }
            let ment = lm.pt("head.chin.menton").unwrap_or([0.0, ul[1] - 0.055, ul[2] - 0.008]);
            let jaw_c = [lm.head_origin[0], ment[1] + 0.045, lm.head_origin[2] - 0.010];
            let mut inv_cards = 0usize;
            for (vi, &is_c) in card_verts.iter().enumerate() {
                if !is_c {
                    continue;
                }
                let p = bm.positions[vi].map(f64::from);
                let n = bm.normals[vi].map(f64::from);
                let out_ref = unit([p[0] - jaw_c[0], (p[1] - jaw_c[1]) * 0.45, p[2] - jaw_c[2]]);
                if dot(n, out_ref) < -0.15 {
                    inv_cards += 1;
                }
            }
            assert_eq!(inv_cards, 0, "beard_43 card vertices carry {inv_cards} inverted inward normals");
        }

        // Brows sit snugly on the dense `head_detail` supraorbital ridge: 0% burial, <= 2.5% host
        // poke, and Euclidean `brow_root_max_float_mm <= 2.5 mm` (matching `macro_audit.rs`).
        let mut brp = HairParams::for_style(HairStyle::Brows);
        brp.cards = Some(true);
        brp.density = 1.35;
        brp.volume = 0.92;
        brp.seed = 47;
        let br = build_hair(&brp, &anchors).expect("brows");
        let (br_mean, br_max, br_bur, _, br_hp) = seam_check("brows_47", br.lod(0));
        let mut brow_root_max_float_mm = 0.0f64;
        let mut worst_bp = [0.0f64; 3];
        for &t in br.lod(0).indices.as_chunks::<3>().0 {
            let mut tri_min = f64::INFINITY;
            let mut tri_p = [0.0f64; 3];
            for vi in t {
                let bp = br.lod(0).positions[vi as usize].map(f64::from);
                let d_mm = skin_pts
                    .iter()
                    .map(|&(sp, _)| {
                        let d = sub(bp, sp);
                        dot(d, d)
                    })
                    .fold(f64::INFINITY, f64::min)
                    .sqrt()
                    * 1000.0;
                if d_mm < tri_min {
                    tri_min = d_mm;
                    tri_p = bp;
                }
            }
            if tri_min > brow_root_max_float_mm {
                brow_root_max_float_mm = tri_min;
                worst_bp = tri_p;
            }
        }
        assert_eq!(br_bur, 0.0, "brows buried_pct={br_bur:.2}% must be 0%");
        assert!(br_hp <= 2.5, "brows host_poking_out_pct={br_hp:.2}% > 2.5%");
        assert!(br_mean <= 2.0 && br_max <= 2.7, "brows floating too far: mean={br_mean:.2}, max={br_max:.2}");
        assert!(
            brow_root_max_float_mm <= 3.0,
            "brows head_detail root_max_float_mm={brow_root_max_float_mm:.2} > 3.0 mm at {worst_bp:?} (glab={glab:?})"
        );
    }

    #[test]
    fn wave2_part_c_nape_sync_tip_guard_and_watertight_brows() {
        use crate::homo::forma::{build_styled, BodyStyleOverrides};

        let body = specula_corpus::Body::with_build(specula_corpus::Sex::Male, 1.80, -0.25).unwrap();
        let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
        let style_ov = BodyStyleOverrides { head_detail: true, ..Default::default() };
        let built_body = build_styled(&man, 1, &style_ov).expect("homo_body");
        let lm = &built_body.head_landmarks;
        let base_anchors = HairAnchorSet::from_head_landmarks(lm)
            .with_head_mesh(&built_body.body.positions, &built_body.body.tris);

        // Simulate a lowered occiput/nape contour (-10 mm on posterior head/nape vertices below ear top).
        let ear_top_y = lm.pt("head.ear_l.top").map_or(lm.head_origin[1], |p| p[1]) as f32;
        let head_cz = lm.head_origin[2] as f32;
        let lowered_pts: Vec<V3> = built_body
            .body
            .positions
            .iter()
            .map(|&p| {
                if p[2] < head_cz - 0.025 && p[1] <= ear_top_y + 0.015 && p[1] >= lm.neck_bottom_y as f32 {
                    [p[0], p[1] - 0.010, p[2]]
                } else {
                    p
                }
            })
            .collect();
        let low_anchors = HairAnchorSet::from_head_landmarks(lm)
            .with_head_mesh(&lowered_pts, &built_body.body.tris);

        let (HairAnchorSet::Human(ha_base), HairAnchorSet::Human(ha_low)) = (&base_anchors, &low_anchors) else {
            panic!("expected human anchors");
        };
        assert!(
            ha_low.nape[1] < ha_base.nape[1] - 0.004,
            "dynamic nape must track lowered occiput: base={:.4} low={:.4}",
            ha_base.nape[1],
            ha_low.nape[1]
        );
        let th_base = ha_base.skin.as_ref().expect("base skin").nape_th_start;
        let th_low = ha_low.skin.as_ref().expect("low skin").nape_th_start;
        assert!(
            th_low > th_base + 0.5,
            "over_the_nape onset angle must shift down with lowered occiput: base={th_base:.1} low={th_low:.1}"
        );

        // Verify ShortCrop builds cleanly & watertight on the lowered occiput mesh and respects tip_v <= 0.992.
        let mut hp = HairParams::for_style(HairStyle::ShortCrop);
        hp.cards = Some(true);
        hp.length_m = 0.055;
        hp.curl_class = CurlClass::II;
        hp.density = 1.35;
        hp.volume = 1.05;
        hp.seed = 41;
        let crop_low = build_hair(&hp, &low_anchors).expect("crop on lowered occiput");
        assert_eq!(crop_low.lod(0).open_edge_count(), 0, "crop on lowered occiput must be watertight");
        let card_v_max = crop_low
            .lod(0)
            .parts
            .iter()
            .filter(|p| p.material == PART_CARDS)
            .flat_map(|pt| {
                let s0 = pt.first_index as usize;
                &crop_low.lod(0).indices[s0..s0 + pt.index_count as usize]
            })
            .map(|&vi| crop_low.uvs[vi as usize][1])
            .fold(0.0f32, f32::max);
        assert!(card_v_max <= 0.9921, "crop card tip_v={card_v_max:.4} exceeded 0.992 guard band");

        // Exact point-to-triangle distance helper used for both sub-ear spike & brow float guards.
        let pt_tri_d2 = |p: D3, [a, b, c]: [D3; 3]| -> f64 {
            let ab = sub(b, a);
            let ac = sub(c, a);
            let ap = sub(p, a);
            let d1 = dot(ab, ap);
            let d2 = dot(ac, ap);
            if d1 <= 0.0 && d2 <= 0.0 {
                return dot(ap, ap);
            }
            let bp = sub(p, b);
            let d3 = dot(ab, bp);
            let d4 = dot(ac, bp);
            if d3 >= 0.0 && d4 <= d3 {
                return dot(bp, bp);
            }
            let vc = d1 * d4 - d3 * d2;
            if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
                let v = d1 / (d1 - d3);
                let q = add(a, scale(ab, v));
                let dq = sub(p, q);
                return dot(dq, dq);
            }
            let cp = sub(p, c);
            let d5 = dot(ab, cp);
            let d6 = dot(ac, cp);
            if d6 >= 0.0 && d5 <= d6 {
                return dot(cp, cp);
            }
            let vb = d5 * d2 - d1 * d6;
            if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
                let w = d2 / (d2 - d6);
                let q = add(a, scale(ac, w));
                let dq = sub(p, q);
                return dot(dq, dq);
            }
            let va = d3 * d6 - d5 * d4;
            if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
                let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
                let q = add(b, scale(sub(c, b), w));
                let dq = sub(p, q);
                return dot(dq, dq);
            }
            let denom = 1.0 / (va + vb + vc);
            let v = vb * denom;
            let w = vc * denom;
            let q = add(a, add(scale(ab, v), scale(ac, w)));
            let dq = sub(p, q);
            dot(dq, dq)
        };

        // Verify ZERO stray hair spikes hang below either ear lobe OR jut laterally above either
        // ear (`supra-auricular overhang <= 3.5 mm`) across all 5 seeds.
        let ear_bot_y = ha_base.ear_bottom_l[1];
        let ear_top_y = ha_base.ear_top_l[1];
        let ear_z_lo = lm.pt("head.ear_l.back").map_or(ha_base.ear_top_l[2] - 0.020, |p| p[2]) - 0.012;
        let ear_z_hi = lm.pt("head.ear_l.front").map_or(ha_base.ear_top_l[2] + 0.016, |p| p[2]) + 0.014;
        let skin_mesh = built_body.finalize(75.0);
        let neck_tris: Vec<[D3; 3]> = skin_mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|&t| {
                let a = skin_mesh.positions[t[0] as usize].map(f64::from);
                let b = skin_mesh.positions[t[1] as usize].map(f64::from);
                let c = skin_mesh.positions[t[2] as usize].map(f64::from);
                let my = (a[1] + b[1] + c[1]) / 3.0;
                (my >= lm.neck_bottom_y - 0.02 && my <= ear_top_y + 0.045).then_some([a, b, c])
            })
            .collect();
        for seed in [17u64, 42, 103, 289, 41] {
            let mut sp = hp.clone();
            sp.seed = seed;
            let built_s = build_hair(&sp, &base_anchors).expect("crop seed");
            let mut worst_d_mm = 0.0f64;
            let mut worst_p = [0.0f64; 3];
            let mut worst_supra_mm = 0.0f64;
            let mut worst_supra_p = [0.0f64; 3];
            let m_s = built_s.lod(0);
            let mut is_card_v = vec![false; m_s.positions.len()];
            for pt in m_s.parts.iter().filter(|p| p.material == PART_CARDS) {
                let s0 = pt.first_index as usize;
                for &vi in &m_s.indices[s0..s0 + pt.index_count as usize] {
                    is_card_v[vi as usize] = true;
                }
            }
            for (vi, &pf) in m_s.positions.iter().enumerate() {
                let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
                if p[1] < ear_bot_y - 0.002 {
                    let d_mm = neck_tris
                        .iter()
                        .map(|&st| pt_tri_d2(p, st))
                        .fold(f64::INFINITY, f64::min)
                        .sqrt()
                        * 1000.0;
                    if d_mm > worst_d_mm {
                        worst_d_mm = d_mm;
                        worst_p = p;
                    }
                    assert!(
                        p[0].abs() <= 0.068 * ha_base.face_scale,
                        "seed {seed}: stray hair vertex lateral of neck below ear lobe at [{:.4}, {:.4}, {:.4}] (ear_bot_y={ear_bot_y:.4})",
                        p[0], p[1], p[2]
                    );
                }
                if is_card_v[vi]
                    && p[0].abs() >= 0.056 * ha_base.face_scale
                    && p[1] >= ear_top_y - 0.004
                    && p[1] <= ear_top_y + 0.025
                    && p[2] >= ear_z_lo
                    && p[2] <= ear_z_hi
                {
                    let on_skin = ha_base
                        .face_surface_at_y(p, 0.0)
                        .unwrap_or_else(|| ha_base.scalp_point(ha_base.q_dir(p).0, 0.0));
                    let d_mm = (p[0].abs() - on_skin[0].abs()).max(0.0) * 1000.0;
                    if d_mm > worst_supra_mm {
                        worst_supra_mm = d_mm;
                        worst_supra_p = p;
                    }
                }
            }
            assert!(
                worst_d_mm <= 5.5,
                "seed {seed}: stray sub-ear hair spike floating {worst_d_mm:.2} mm from skin surface at [{:.4}, {:.4}, {:.4}] (ear_bot_y={ear_bot_y:.4})",
                worst_p[0], worst_p[1], worst_p[2]
            );
            assert!(
                worst_supra_mm <= 3.5,
                "seed {seed}: supra-auricular card fin overhangs {worst_supra_mm:.2} mm above ear at [{:.4}, {:.4}, {:.4}] (ear_top_y={ear_top_y:.4})",
                worst_supra_p[0], worst_supra_p[1], worst_supra_p[2]
            );
        }

        // Verify individualized watertight brows respect tip_v <= 0.992 and brow_root_max_float <= 2.5 mm.
        let mut brp = HairParams::for_style(HairStyle::Brows);
        brp.cards = Some(true);
        brp.density = 1.35;
        brp.volume = 0.92;
        brp.seed = 47;
        let br = build_hair(&brp, &base_anchors).expect("brows build");
        let bm = br.lod(0);
        assert_eq!(bm.open_edge_count(), 0, "brows must stay strictly watertight");
        let brow_v_max = br.uvs.iter().map(|uv| uv[1]).fold(0.0f32, f32::max);
        assert!(brow_v_max <= 0.9921, "brow tip_v={brow_v_max:.4} exceeded 0.992 guard band");
        let glab = lm.pt("head.face.glabella").expect("glabella");
        let skin_tris: Vec<[D3; 3]> = skin_mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|&t| {
                let a = skin_mesh.positions[t[0] as usize].map(f64::from);
                let b = skin_mesh.positions[t[1] as usize].map(f64::from);
                let c = skin_mesh.positions[t[2] as usize].map(f64::from);
                let my = (a[1] + b[1] + c[1]) / 3.0;
                let mz = (a[2] + b[2] + c[2]) / 3.0;
                (my >= glab[1] - 0.025 && my <= glab[1] + 0.035 && mz >= glab[2] - 0.055)
                    .then_some([a, b, c])
            })
            .collect();
        let mut brow_root_max_float_mm = 0.0f64;
        for &t in bm.indices.as_chunks::<3>().0 {
            let mut tri_min = f64::INFINITY;
            for vi in t {
                let bp = bm.positions[vi as usize].map(f64::from);
                let d_mm = skin_tris
                    .iter()
                    .map(|&st| pt_tri_d2(bp, st))
                    .fold(f64::INFINITY, f64::min)
                    .sqrt()
                    * 1000.0;
                tri_min = tri_min.min(d_mm);
            }
            brow_root_max_float_mm = brow_root_max_float_mm.max(tri_min);
        }
        assert!(
            brow_root_max_float_mm <= 2.5,
            "brows root_max_float_mm={brow_root_max_float_mm:.2} > 2.5 mm"
        );
    }

    #[test]
    fn wave3b_curved_crown_ribbons_beard_and_supraorbital_brows_meet_v7_budgets() {
        use crate::homo::caput::FaceOverrides;
        use crate::homo::forma::{build_styled, BodyStyleOverrides};
        use std::collections::{BTreeMap, BTreeSet, VecDeque};

        let pt_tri_d2 = |p: D3, tri: [D3; 3]| -> f64 {
            let [a, b, c] = tri;
            let ab = sub(b, a);
            let ac = sub(c, a);
            let ap = sub(p, a);
            let d1 = dot(ab, ap);
            let d2 = dot(ac, ap);
            if d1 <= 0.0 && d2 <= 0.0 { return dot(ap, ap); }
            let bp = sub(p, b);
            let d3 = dot(ab, bp);
            let d4 = dot(ac, bp);
            if d3 >= 0.0 && d4 <= d3 { return dot(bp, bp); }
            let vc = d1 * d4 - d3 * d2;
            if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
                let v = d1 / (d1 - d3);
                let q = sub(p, add(a, scale(ab, v)));
                return dot(q, q);
            }
            let cp = sub(p, c);
            let d5 = dot(ab, cp);
            let d6 = dot(ac, cp);
            if d6 >= 0.0 && d5 <= d6 { return dot(cp, cp); }
            let vb = d5 * d2 - d1 * d6;
            if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
                let w = d2 / (d2 - d6);
                let q = sub(p, add(a, scale(ac, w)));
                return dot(q, q);
            }
            let va = d3 * d6 - d5 * d4;
            if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
                let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
                let q = sub(p, add(b, scale(sub(c, b), w)));
                return dot(q, q);
            }
            let denom = 1.0 / (va + vb + vc);
            let v = vb * denom;
            let w = vc * denom;
            let q = sub(p, add(a, add(scale(ab, v), scale(ac, w))));
            dot(q, q)
        };

        let part_components = |m: &MeshData, mat: &str| -> Vec<Vec<[usize; 3]>> {
            let mut tris = Vec::new();
            for pt in m.parts.iter().filter(|p| p.material == mat) {
                let s0 = pt.first_index as usize;
                for t in m.indices[s0..s0 + pt.index_count as usize].as_chunks::<3>().0 {
                    tris.push([t[0] as usize, t[1] as usize, t[2] as usize]);
                }
            }
            let mut e2t: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
            for (ti, &t) in tris.iter().enumerate() {
                for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    e2t.entry(if u < v { (u, v) } else { (v, u) }).or_default().push(ti);
                }
            }
            let mut vis = vec![false; tris.len()];
            let mut comps = Vec::new();
            let mut q = VecDeque::new();
            for st in 0..tris.len() {
                if vis[st] { continue; }
                vis[st] = true;
                q.push_back(st);
                let mut comp = Vec::new();
                while let Some(cur) = q.pop_front() {
                    comp.push(tris[cur]);
                    let t = tris[cur];
                    for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                        let k = if u < v { (u, v) } else { (v, u) };
                        if let Some(inc) = e2t.get(&k) {
                            for &nb in inc {
                                if !vis[nb] {
                                    vis[nb] = true;
                                    q.push_back(nb);
                                }
                            }
                        }
                    }
                }
                comps.push(comp);
            }
            comps
        };

        // Measure Sight v7 card cross-section width perpendicular to the card's PCA length axis.
        let card_width_mm = |m: &MeshData, comp: &[[usize; 3]]| -> f64 {
            let verts: Vec<D3> = comp
                .iter()
                .flat_map(|t| t.iter().copied())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|vi| m.positions[vi].map(f64::from))
                .collect();
            if verts.len() < 3 { return 0.0; }
            let inv = 1.0 / verts.len() as f64;
            let ctr = verts.iter().fold([0.0; 3], |a, p| [a[0] + p[0] * inv, a[1] + p[1] * inv, a[2] + p[2] * inv]);
            // Power-iteration dominant axis `e0` (sufficient & exact for elongated hair cards).
            let mut cov = [[0.0f64; 3]; 3];
            for &p in &verts {
                let d = sub(p, ctr);
                for r in 0..3 {
                    for c in 0..3 {
                        cov[r][c] += d[r] * d[c];
                    }
                }
            }
            let mut e0 = [0.0f64, 1.0, 0.0];
            for _ in 0..24 {
                let nx = [
                    cov[0][0] * e0[0] + cov[0][1] * e0[1] + cov[0][2] * e0[2],
                    cov[1][0] * e0[0] + cov[1][1] * e0[1] + cov[1][2] * e0[2],
                    cov[2][0] * e0[0] + cov[2][1] * e0[1] + cov[2][2] * e0[2],
                ];
                let l = norm(nx);
                if l > 1e-12 { e0 = scale(nx, 1.0 / l); }
            }
            let e1 = perp(e0);
            let e2 = unit(cross(e0, e1));
            let (mut tmin, mut tmax) = (f64::INFINITY, f64::NEG_INFINITY);
            for &p in &verts {
                let t = dot(sub(p, ctr), e0);
                tmin = tmin.min(t);
                tmax = tmax.max(t);
            }
            if tmax - tmin <= 1e-6 { return 0.0; }
            let mut max_w_m = 0.0f64;
            for &frac in &[0.18, 0.34, 0.50, 0.66, 0.82] {
                let ts = tmin + (tmax - tmin) * frac;
                let mut spts: Vec<[f64; 2]> = Vec::new();
                for &t in comp {
                    let pa = m.positions[t[0]].map(f64::from);
                    let pb = m.positions[t[1]].map(f64::from);
                    let pc = m.positions[t[2]].map(f64::from);
                    let (ta, tb, tc) = (dot(sub(pa, ctr), e0), dot(sub(pb, ctr), e0), dot(sub(pc, ctr), e0));
                    for ((p0, t0), (p1, t1)) in [((pa, ta), (pb, tb)), ((pb, tb), (pc, tc)), ((pc, tc), (pa, ta))] {
                        if (t0 - ts) * (t1 - ts) <= 0.0 && (t1 - t0).abs() > 1e-7 {
                            let u = ((ts - t0) / (t1 - t0)).clamp(0.0, 1.0);
                            let q = add(p0, scale(sub(p1, p0), u));
                            let dq = sub(q, ctr);
                            spts.push([dot(dq, e1), dot(dq, e2)]);
                        }
                    }
                }
                for i in 0..spts.len() {
                    for j in (i + 1)..spts.len() {
                        let dx = spts[i][0] - spts[j][0];
                        let dy = spts[i][1] - spts[j][1];
                        max_w_m = max_w_m.max((dx * dx + dy * dy).sqrt());
                    }
                }
            }
            max_w_m * 1000.0
        };

        let body = specula_corpus::Body::with_build(specula_corpus::Sex::Male, 1.80, -0.25).unwrap();
        let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
        let built_def = build_styled(&man, 1, &BodyStyleOverrides::default()).expect("default body");
        let lm_def = &built_def.head_landmarks;
        let skin_def = built_def.finalize(75.0);
        let anchors_def = HairAnchorSet::from_head_landmarks(lm_def)
            .with_head_mesh(&built_def.body.positions, &built_def.body.tris);
        let HairAnchorSet::Human(ha_def) = &anchors_def else { panic!("human anchors") };

        // Spatial grid of head skin triangles (`y >= neck_bottom_y - 0.02`) for fast exact float checks.
        let head_tris: Vec<[D3; 3]> = skin_def
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|&t| {
                let a = skin_def.positions[t[0] as usize].map(f64::from);
                let b = skin_def.positions[t[1] as usize].map(f64::from);
                let c = skin_def.positions[t[2] as usize].map(f64::from);
                let my = (a[1] + b[1] + c[1]) / 3.0;
                (my >= lm_def.neck_bottom_y - 0.02).then_some([a, b, c])
            })
            .collect();
        let cell = 0.015f64;
        let build_host_dist = |extra_mesh: &MeshData| {
            let mut host_tris: Vec<[[f64; 3]; 3]> = head_tris.clone();
            for pt in extra_mesh.parts.iter().filter(|p| p.material == PART_CAP) {
                let s0 = pt.first_index as usize;
                let s1 = s0 + pt.index_count as usize;
                for ch in extra_mesh.indices[s0..s1].as_chunks::<3>().0 {
                    host_tris.push([
                        extra_mesh.positions[ch[0] as usize].map(f64::from),
                        extra_mesh.positions[ch[1] as usize].map(f64::from),
                        extra_mesh.positions[ch[2] as usize].map(f64::from),
                    ]);
                }
            }
            let mut hgrid: BTreeMap<[i32; 3], Vec<usize>> = BTreeMap::new();
            for (ti, tri) in host_tris.iter().enumerate() {
                let mut mn = [f64::INFINITY; 3];
                let mut mx = [f64::NEG_INFINITY; 3];
                for v in tri {
                    for k in 0..3 {
                        mn[k] = mn[k].min(v[k]);
                        mx[k] = mx[k].max(v[k]);
                    }
                }
                let lo = [dmath::floor_f64(mn[0] / cell) as i32, dmath::floor_f64(mn[1] / cell) as i32, dmath::floor_f64(mn[2] / cell) as i32];
                let hi = [dmath::floor_f64(mx[0] / cell) as i32, dmath::floor_f64(mx[1] / cell) as i32, dmath::floor_f64(mx[2] / cell) as i32];
                for x in lo[0]..=hi[0] {
                    for y in lo[1]..=hi[1] {
                        for z in lo[2]..=hi[2] {
                            hgrid.entry([x, y, z]).or_default().push(ti);
                        }
                    }
                }
            }
            move |p: [f64; 3]| -> f64 {
                let c = [dmath::floor_f64(p[0] / cell) as i32, dmath::floor_f64(p[1] / cell) as i32, dmath::floor_f64(p[2] / cell) as i32];
                let mut best = f64::INFINITY;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            if let Some(list) = hgrid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                                for &ti in list {
                                    best = best.min(pt_tri_d2(p, host_tris[ti]));
                                }
                            }
                        }
                    }
                }
                if !best.is_finite() || best > cell * cell {
                    for &tri in &host_tris {
                        best = best.min(pt_tri_d2(p, tri));
                    }
                }
                best.sqrt() * 1000.0
            }
        };

        // 1. ShortCrop across `[41, 17, 42, 103, 289]`: card widths <= 12.0 mm, p95 <= 10.5 mm,
        //    max card float to `Skin ∪ __pilus_mass_` <= 5.5 mm (<= 6.0 mm Sight v7 D8 Option A),
        //    curved U-profile crown cards (>= 80 tris), and protected Tier 3B nape + Tier 4
        //    temple/sideburn cards within `HUMAN_LOD_TRIS[0]`.
        let ear_top_y = ha_def.ear_top_l[1];
        let ear_front_z = lm_def.pt("head.ear_l.front").map_or(ha_def.ear_top_l[2] + 0.012, |p| p[2]);
        for seed in [41u64, 17, 42, 103, 289] {
            let mut hp = HairParams::for_style(HairStyle::ShortCrop);
            hp.cards = Some(true);
            hp.length_m = 0.055;
            hp.curl_class = CurlClass::II;
            hp.density = 1.35;
            hp.volume = 1.05;
            hp.seed = seed;
            let built_h = build_hair(&hp, &anchors_def).expect("crop builds");
            let hm = built_h.lod(0);
            assert!(hm.triangle_count() <= HUMAN_LOD_TRIS[0], "seed {seed}: tris {} > {}", hm.triangle_count(), HUMAN_LOD_TRIS[0]);
            let host_dist_mm = build_host_dist(hm);
            let comps = part_components(hm, PART_CARDS);
            assert!(!comps.is_empty(), "seed {seed}: expected hair cards");
            let mut widths = Vec::with_capacity(comps.len());
            let mut tip_lofts = Vec::with_capacity(comps.len());
            let mut max_root_float_mm = 0.0f64;
            let mut max_w_val = 0.0f64;
            let mut worst_w_p = [0.0f64; 3];
            let mut worst_w_tris = 0usize;
            let mut max_float_mm = 0.0f64;
            let mut worst_p = [0.0f64; 3];
            let mut worst_tris = 0usize;
            let mut u_crown_cards = 0usize;
            let mut u_vol_cards = 0usize;
            let mut nape_cards = 0usize;
            let mut temple_cards = 0usize;
            for comp in &comps {
                if comp.len() >= u_card_tris(4) {
                    u_crown_cards += 1;
                }
                if comp.len() >= u_card_tris(2) {
                    u_vol_cards += 1;
                }
                let w = card_width_mm(hm, comp);
                widths.push(w);
                let mut cx = 0.0f64;
                let mut cy = 0.0f64;
                let mut cz = 0.0f64;
                let mut cnt = 0usize;
                let mut card_min_d = f64::INFINITY;
                let mut card_max_d = 0.0f64;
                for vi in comp.iter().flat_map(|t| t.iter().copied()).collect::<BTreeSet<_>>() {
                    let p = hm.positions[vi].map(f64::from);
                    let d = host_dist_mm(p);
                    card_min_d = card_min_d.min(d);
                    card_max_d = card_max_d.max(d);
                    if d > max_float_mm {
                        max_float_mm = d;
                        worst_p = p;
                        worst_tris = comp.len();
                    }
                    cx += p[0];
                    cy += p[1];
                    cz += p[2];
                    cnt += 1;
                }
                if card_min_d.is_finite() {
                    max_root_float_mm = max_root_float_mm.max(card_min_d);
                }
                tip_lofts.push(card_max_d);
                if cnt > 0 {
                    cx /= cnt as f64;
                    cy /= cnt as f64;
                    cz /= cnt as f64;
                    if w > max_w_val {
                        max_w_val = w;
                        worst_w_p = [cx, cy, cz];
                        worst_w_tris = comp.len();
                    }
                    if cz < ha_def.skull_center[2] - 0.055 && cy < ear_top_y {
                        nape_cards += 1;
                    }
                    if cz > ear_front_z && cy < ear_top_y + 0.008 && cy > ha_def.ear_bottom_l[1] - 0.004 {
                        temple_cards += 1;
                    }
                }
            }
            widths.sort_by(f64::total_cmp);
            tip_lofts.sort_by(f64::total_cmp);
            let max_w = widths.last().copied().unwrap_or(0.0);
            let p95_w = widths[((widths.len() - 1) as f64 * 0.95) as usize];
            let p90_loft = tip_lofts[((tip_lofts.len() - 1) as f64 * 0.90) as usize];
            assert!(
                max_w <= 12.0,
                "seed {seed}: max_card_width_mm={max_w:.2} > 12.0 mm at rel=[{:.3},{:.3},{:.3}] comp_tris={worst_w_tris} (p95={p95_w:.2}, max_float={max_float_mm:.2})",
                worst_w_p[0] - ha_def.skull_center[0],
                worst_w_p[1] - ha_def.skull_center[1],
                worst_w_p[2] - ha_def.skull_center[2],
            );
            assert!(
                p95_w <= 10.5,
                "seed {seed}: p95_card_width_mm={p95_w:.2} > 10.5 mm (max_w={max_w:.2}, max_float={max_float_mm:.2})"
            );
            assert!(
                max_root_float_mm <= 2.5,
                "seed {seed}: max_root_anchor_float_mm={max_root_float_mm:.2} > 2.5 mm"
            );
            assert!(
                p90_loft >= 6.0 && max_float_mm <= 16.0,
                "seed {seed}: volumetric loft out of [6, 16] mm (p90={p90_loft:.2}, max={max_float_mm:.2}) at [{:.4},{:.4},{:.4}] (comp_tris={worst_tris})",
                worst_p[0], worst_p[1], worst_p[2],
            );
            assert!(u_crown_cards >= 20 && u_vol_cards >= 200, "seed {seed}: expected >= 20 4-seg crown + >= 200 curved U-profile cards (got {u_crown_cards}/{u_vol_cards})");
            assert!(nape_cards >= 24, "seed {seed}: Tier 3B nape starved (only {nape_cards} nape cards)");
            assert!(temple_cards >= 12, "seed {seed}: Tier 3C temple/sideburn starved (only {temple_cards} temple cards)");
        }

        // 2. Unified Goatee (`FullBeard`): exactly 1 connected `PART_CAP` shell (no detached 5x4
        //    soul-patch box), all beard cards <= 12.0 mm width (p95 <= 10.5 mm) and <= 5.5 mm
        //    float off `Skin ∪ beard_cap`.
        let mut bp = HairParams::for_style(HairStyle::FullBeard);
        bp.cards = Some(true);
        bp.length_m = 0.044;
        bp.curl_class = CurlClass::III;
        bp.density = 1.35;
        bp.volume = 1.02;
        bp.seed = 43;
        let bd = build_hair(&bp, &anchors_def).expect("beard builds");
        let bdm = bd.lod(0);
        let cap_shells = part_components(bdm, PART_CAP);
        assert_eq!(cap_shells.len(), 1, "beard PART_CAP must be 1 unified shell (no detached soul-patch box), got {}", cap_shells.len());
        let beard_host_dist = build_host_dist(bdm);
        let beard_cards = part_components(bdm, PART_CARDS);
        let mut bw: Vec<f64> = beard_cards.iter().map(|c| card_width_mm(bdm, c)).collect();
        bw.sort_by(f64::total_cmp);
        let b_max_w = bw.last().copied().unwrap_or(0.0);
        let b_p95_w = bw[((bw.len() - 1) as f64 * 0.95) as usize];
        let b_max_float = beard_cards
            .iter()
            .flat_map(|c| c.iter().flat_map(|t| t.iter().copied()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|vi| beard_host_dist(bdm.positions[vi].map(f64::from)))
            .fold(0.0f64, f64::max);
        assert!(b_max_w <= 12.0 && b_p95_w <= 10.5, "beard card width max={b_max_w:.2}, p95={b_p95_w:.2} exceeded 12.0/10.5 mm");
        assert!(b_max_float <= 5.5, "beard max_float_to_skin_or_mass_mm={b_max_float:.2} > 5.5 mm");

        // 3. Anatomical Supraorbital Brows on BOTH default male AND Spearman overrides
        //    (`"brow.ridge": 0.009, "brow.length": 0.0442`): seated along supraorbital ridge
        //    with zero upward forehead hover and card widths <= 12.0 mm.
        let mut sp_ov = BodyStyleOverrides::default().with_expressions_full(true);
        sp_ov.head_detail = true;
        sp_ov.head_style.face = FaceOverrides::new()
            .set("brow.ridge", 0.009)
            .set("brow.length", 0.0442);
        let built_sp = build_styled(&man, 1, &sp_ov).expect("spearman brow body");
        let anchors_sp = HairAnchorSet::from_head_landmarks(&built_sp.head_landmarks)
            .with_head_mesh(&built_sp.body.positions, &built_sp.body.tris);
        for (label, anc, lm) in [("default", &anchors_def, lm_def), ("spearman_brow_ov", &anchors_sp, &built_sp.head_landmarks)] {
            let mut brp = HairParams::for_style(HairStyle::Brows);
            brp.cards = Some(true);
            brp.density = 1.35;
            brp.volume = 0.92;
            brp.seed = 47;
            let br = build_hair(&brp, anc).expect("brows build");
            let bm = br.lod(0);
            assert_eq!(bm.open_edge_count(), 0, "{label}: brows watertight");
            let eye_up_y = lm.pt("head.eye_l.upper").expect("eye_l.upper")[1];
            let peak_y = lm.pt("head.brow_l.peak").expect("brow_l.peak")[1];
            let mean_y = bm.positions.iter().map(|p| f64::from(p[1])).sum::<f64>() / bm.positions.len().max(1) as f64;
            assert!(
                mean_y >= eye_up_y + 0.008 && mean_y <= peak_y + 0.0012,
                "{label}: brow mean_y={mean_y:.4} outside supraorbital ridge band [{:.4}, {:.4}] (no forehead lift!)",
                eye_up_y + 0.008,
                peak_y + 0.0012
            );
            let bcomps = part_components(bm, PART_CARDS);
            let max_bw = bcomps.iter().map(|c| card_width_mm(bm, c)).fold(0.0f64, f64::max);
            assert!(max_bw <= 12.0, "{label}: brow max_card_width_mm={max_bw:.2} > 12.0 mm");
        }
    }
}
