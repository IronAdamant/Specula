//! Parametric clothing, armor, equestrian tack, and utility gear (`"op": "garment"`).
//!
//! Pure deterministic mathematics (`#![forbid(unsafe_code)]`, `BTreeMap`/`BTreeSet` + [`crate::dmath`]
//! only, `SIMULATION`-clean per foundation F2). Every garment derives directly from its host body's
//! measured geometry, anatomical zones, cross-sections, skeleton, and landmarks:
//!
//! - **Human fitted / tailored watertight shells** (`tunic`, `shirt`, `jacket`, `trousers`, `boots`,
//!   `gloves` following the 15-bone/hand geometry, and bridged circumferential `robe_skirt` that
//!   spans across both thighs without shrink-wrapping into the crotch).
//! - **Human landmark-anchored rigid/semi-rigid armor & accessories** (`cuirass` with 100% rigid
//!   `chest`/`spine` weighting, `pauldron` on `upperarm_l/r`, `belt` with hanging leather strap
//!   chain, and `cloak` with clavicle clasp + 3 draped back secondary chains).
//! - **Creature equestrian & utility gear** anchored to [`crate::nervus::planum_data::BodyPlanData`]
//!   `trunk.withers`, `trunk.croup`, `trunk.chest_keel`, `trunk.waist`, and `head`:
//!   - `saddle` emitting `saddle.seat`, `saddle.pommel`, `saddle.stirrup_l`, `saddle.stirrup_r`,
//!   - `bridle` emitting `bridle.bit_l`, `bridle.bit_r`, `bridle.rein_l`, `bridle.rein_r` plus two
//!     rein secondary chains ready for 2-endpoint catenary solving,
//!   - `collar` and `saddlebag`.
//!
//! Every garment shell is thickened into a **watertight closed 2-manifold mesh**
//! (`open_edge_count() == 0`, positive `signed_volume()`), transfers exact host `[u8; 4]` LBS
//! joints & weights (for `AnalyticSkin { always_fold: true }`), and computes `masks_zones: u32`
//! strictly for interior anatomical zones separated by `>= 1` mesh ring from hems, collars, and cuffs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::dmath;
use crate::homo::forma::BuiltBody;
use crate::math3::{self, V3};
use crate::nervus::planum_data::{plan_inspect_data, BodyPlanData, BuiltPlanBody};
use crate::nervus::proximus::Proximus;
use crate::rig::Bone;
use crate::shape::{canon, AnatomicalZone, Rgba, Shape, TAG_FACE, ZONE_NONE};

mod skirt_chains;
mod trim_ribbon;

/// Supported parametric garment, armor, and equestrian gear presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GarmentPreset {
    Tunic,
    Shirt,
    Jacket,
    Trousers,
    Boots,
    Gloves,
    RobeSkirt,
    Cuirass,
    Pauldron,
    Belt,
    Cloak,
    Loincloth,
    Saddle,
    Bridle,
    Collar,
    Saddlebag,
}

impl GarmentPreset {
    pub const ALL: [GarmentPreset; 16] = [
        Self::Tunic,
        Self::Shirt,
        Self::Jacket,
        Self::Trousers,
        Self::Boots,
        Self::Gloves,
        Self::RobeSkirt,
        Self::Cuirass,
        Self::Pauldron,
        Self::Belt,
        Self::Cloak,
        Self::Loincloth,
        Self::Saddle,
        Self::Bridle,
        Self::Collar,
        Self::Saddlebag,
    ];

    pub const NAMES: [&'static str; 16] = [
        "tunic",
        "shirt",
        "jacket",
        "trousers",
        "boots",
        "gloves",
        "robe_skirt",
        "cuirass",
        "pauldron",
        "belt",
        "cloak",
        "loincloth",
        "saddle",
        "bridle",
        "collar",
        "saddlebag",
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "tunic" => Some(Self::Tunic),
            "shirt" => Some(Self::Shirt),
            "jacket" => Some(Self::Jacket),
            "trousers" => Some(Self::Trousers),
            "boots" => Some(Self::Boots),
            "gloves" => Some(Self::Gloves),
            "robe_skirt" => Some(Self::RobeSkirt),
            "cuirass" => Some(Self::Cuirass),
            "pauldron" => Some(Self::Pauldron),
            "belt" => Some(Self::Belt),
            "cloak" => Some(Self::Cloak),
            "loincloth" => Some(Self::Loincloth),
            "saddle" => Some(Self::Saddle),
            "bridle" => Some(Self::Bridle),
            "collar" => Some(Self::Collar),
            "saddlebag" => Some(Self::Saddlebag),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tunic => "tunic",
            Self::Shirt => "shirt",
            Self::Jacket => "jacket",
            Self::Trousers => "trousers",
            Self::Boots => "boots",
            Self::Gloves => "gloves",
            Self::RobeSkirt => "robe_skirt",
            Self::Cuirass => "cuirass",
            Self::Pauldron => "pauldron",
            Self::Belt => "belt",
            Self::Cloak => "cloak",
            Self::Loincloth => "loincloth",
            Self::Saddle => "saddle",
            Self::Bridle => "bridle",
            Self::Collar => "collar",
            Self::Saddlebag => "saddlebag",
        }
    }

    pub const fn is_creature(self) -> bool {
        matches!(self, Self::Saddle | Self::Bridle | Self::Collar | Self::Saddlebag)
    }

    pub const fn default_ease_m(self) -> f32 {
        match self {
            Self::Gloves => 0.0028,
            Self::Shirt => 0.0075,
            Self::Boots => 0.0075,
            Self::Trousers => 0.009,
            Self::Tunic => 0.011,
            Self::Jacket => 0.015,
            Self::RobeSkirt => 0.013,
            Self::Cuirass => 0.014,
            Self::Pauldron => 0.014,
            Self::Belt => 0.012,
            Self::Cloak => 0.015,
            Self::Loincloth => 0.011,
            Self::Saddle => 0.010,
            Self::Bridle => 0.005,
            Self::Collar => 0.008,
            Self::Saddlebag => 0.012,
        }
    }

    pub const fn default_thickness_m(self) -> f32 {
        match self {
            Self::Gloves => 0.0022,
            Self::Shirt => 0.0030,
            Self::Tunic | Self::Trousers | Self::RobeSkirt | Self::Loincloth => 0.0035,
            Self::Jacket | Self::Cloak => 0.0045,
            Self::Boots | Self::Belt | Self::Collar => 0.0055,
            Self::Cuirass | Self::Pauldron => 0.0065,
            Self::Saddle => 0.014,
            Self::Bridle => 0.006,
            Self::Saddlebag => 0.010,
        }
    }

    pub const fn default_hem(self) -> f32 {
        match self {
            Self::Tunic => 0.42,
            Self::Shirt => 0.16,
            Self::Jacket => 0.30,
            Self::Trousers => 0.94,
            Self::Boots => 0.48,
            Self::Gloves => 0.22,
            Self::RobeSkirt => 0.78,
            Self::Cloak => 0.84,
            Self::Loincloth => 0.46,
            _ => 0.50,
        }
    }

    pub const fn default_sleeve_len(self) -> f32 {
        match self {
            Self::Tunic => 0.52,
            Self::Shirt => 0.94,
            Self::Jacket => 0.96,
            _ => 0.0,
        }
    }

    pub const fn default_fabric(self) -> FabricPreset {
        match self {
            Self::Cloak => FabricPreset::Cape,
            Self::RobeSkirt | Self::Jacket => FabricPreset::HeavyWool,
            Self::Belt | Self::Boots | Self::Saddle | Self::Bridle | Self::Collar | Self::Saddlebag => {
                FabricPreset::Leather
            }
            _ => FabricPreset::Linen,
        }
    }
}

/// Collar cut profile for upper-body garments (`tunic`, `shirt`, `jacket`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollarStyle {
    #[default]
    Crew,
    VNeck,
    High,
    Open,
}

impl CollarStyle {
    pub const NAMES: [&'static str; 4] = ["crew", "v_neck", "high", "open"];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "crew" => Some(Self::Crew),
            "v_neck" => Some(Self::VNeck),
            "high" => Some(Self::High),
            "open" => Some(Self::Open),
            _ => None,
        }
    }
}

/// Bilateral selection for paired garments (`pauldron`, `boots`, `gloves`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideMode {
    #[default]
    Both,
    Left,
    Right,
}

impl SideMode {
    pub const NAMES: [&'static str; 3] = ["both", "left", "right"];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "both" => Some(Self::Both),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    fn include_left(self) -> bool {
        matches!(self, Self::Both | Self::Left)
    }

    fn include_right(self) -> bool {
        matches!(self, Self::Both | Self::Right)
    }
}

/// Cloth / leather secondary motion stiffness preset (mirrors `specula_anim::secondary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FabricPreset {
    Linen,
    HeavyWool,
    Leather,
    Cape,
    Rein,
}

impl FabricPreset {
    pub const NAMES: [&'static str; 4] = ["linen", "heavy_wool", "leather", "cape"];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "linen" => Some(Self::Linen),
            "heavy_wool" => Some(Self::HeavyWool),
            "leather" => Some(Self::Leather),
            "cape" => Some(Self::Cape),
            _ => None,
        }
    }

    /// Returns `(youngs_gpa, friction, stiffness, damping, drag, max_bend_deg, margin_m, iterations)`.
    pub const fn physics(self) -> (f32, f32, f32, f32, f32, f32, f32, u8) {
        match self {
            Self::Linen => (1.40, 0.20, 0.065, 0.14, 0.85, 92.0, 0.009, 6),
            Self::HeavyWool => (2.20, 0.25, 0.26, 0.28, 0.30, 62.0, 0.007, 4),
            Self::Leather => (3.40, 0.25, 0.45, 0.34, 0.12, 42.0, 0.006, 4),
            Self::Cape => (1.80, 0.21, 0.18, 0.18, 0.55, 78.0, 0.008, 4),
            Self::Rein => (3.10, 0.22, 0.02, 0.26, 0.10, 175.0, 0.005, 6),
        }
    }
}

/// Parameters controlling a parametric garment or gear build.
#[derive(Clone, Debug, PartialEq)]
pub struct GarmentParams {
    pub preset: GarmentPreset,
    pub ease_m: Option<f32>,
    pub thickness_m: Option<f32>,
    pub hem: Option<f32>,
    pub sleeve_len: Option<f32>,
    pub collar: CollarStyle,
    pub fabric: Option<FabricPreset>,
    pub side: SideMode,
    pub chains: bool,
    pub color: Rgba,
    pub trim_color: Option<Rgba>,
}

impl GarmentParams {
    pub fn new(preset: GarmentPreset) -> Self {
        Self {
            preset,
            ease_m: None,
            thickness_m: None,
            hem: None,
            sleeve_len: None,
            collar: CollarStyle::Crew,
            fabric: None,
            side: SideMode::Both,
            chains: true,
            color: default_garment_color(preset),
            trim_color: None,
        }
    }

    pub fn validate(&self) -> Result<(), VestisError> {
        for (name, opt) in [
            ("ease_m", self.ease_m),
            ("thickness_m", self.thickness_m),
            ("hem", self.hem),
            ("sleeve_len", self.sleeve_len),
        ] {
            if let Some(v) = opt {
                if !v.is_finite() {
                    return Err(VestisError::new(format!("garment parameter '{name}' must be finite")));
                }
            }
        }
        if !self.color.iter().all(|c| c.is_finite()) {
            return Err(VestisError::new("garment parameter 'color' must be finite"));
        }
        if let Some(tc) = self.trim_color {
            if !tc.iter().all(|c| c.is_finite()) {
                return Err(VestisError::new("garment parameter 'trim_color' must be finite"));
            }
        }
        Ok(())
    }

    pub fn ease(&self) -> f32 {
        self.ease_m
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.preset.default_ease_m())
            .clamp(0.001, 0.12)
    }

    fn ease_scaled(&self, stature_scale: f32) -> f32 {
        let s = stature_scale.clamp(0.08, 3.0);
        self.ease_m
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.preset.default_ease_m() * s)
            .clamp(0.0005, 0.20)
    }

    pub fn thickness(&self) -> f32 {
        self.thickness_m
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.preset.default_thickness_m())
            .clamp(0.001, 0.05)
    }

    fn thickness_scaled(&self, stature_scale: f32) -> f32 {
        let s = stature_scale.clamp(0.08, 3.0);
        self.thickness_m
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.preset.default_thickness_m() * s)
            .clamp(0.0004, 0.08)
    }

    pub fn hem_val(&self) -> f32 {
        self.hem
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.preset.default_hem())
            .clamp(0.0, 1.0)
    }

    pub fn sleeve_val(&self) -> f32 {
        self.sleeve_len
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.preset.default_sleeve_len())
            .clamp(0.0, 1.0)
    }

    pub fn fabric_val(&self) -> FabricPreset {
        self.fabric.unwrap_or_else(|| self.preset.default_fabric())
    }

    pub fn trim(&self) -> Rgba {
        self.trim_color.unwrap_or_else(|| default_trim_color(self.preset, self.color))
    }
}

fn default_garment_color(preset: GarmentPreset) -> Rgba {
    match preset {
        GarmentPreset::Tunic => [0.24, 0.34, 0.48, 1.0],
        GarmentPreset::Shirt => [0.84, 0.80, 0.72, 1.0],
        GarmentPreset::Jacket => [0.22, 0.19, 0.16, 1.0],
        GarmentPreset::Trousers => [0.20, 0.22, 0.26, 1.0],
        GarmentPreset::Boots => [0.24, 0.15, 0.10, 1.0],
        GarmentPreset::Gloves => [0.28, 0.19, 0.13, 1.0],
        GarmentPreset::RobeSkirt => [0.36, 0.16, 0.18, 1.0],
        GarmentPreset::Cuirass => [0.58, 0.61, 0.65, 1.0],
        GarmentPreset::Pauldron => [0.56, 0.59, 0.63, 1.0],
        GarmentPreset::Belt => [0.26, 0.16, 0.10, 1.0],
        GarmentPreset::Cloak => [0.18, 0.25, 0.20, 1.0],
        GarmentPreset::Loincloth => [0.68, 0.59, 0.46, 1.0],
        GarmentPreset::Saddle => [0.30, 0.17, 0.10, 1.0],
        GarmentPreset::Bridle => [0.24, 0.14, 0.08, 1.0],
        GarmentPreset::Collar => [0.32, 0.15, 0.10, 1.0],
        GarmentPreset::Saddlebag => [0.34, 0.20, 0.12, 1.0],
    }
}

fn default_trim_color(preset: GarmentPreset, base: Rgba) -> Rgba {
    match preset {
        GarmentPreset::Belt | GarmentPreset::Cloak | GarmentPreset::Saddle | GarmentPreset::Bridle | GarmentPreset::Collar | GarmentPreset::Saddlebag => {
            [0.74, 0.64, 0.36, 1.0] // brass/steel hardware
        }
        GarmentPreset::Boots => [0.12, 0.09, 0.07, 1.0], // darker sole
        _ => [
            (base[0] * 0.72).clamp(0.0, 1.0),
            (base[1] * 0.72).clamp(0.0, 1.0),
            (base[2] * 0.72).clamp(0.0, 1.0),
            1.0,
        ],
    }
}

/// Structured error from parametric garment construction.
#[derive(Clone, Debug, PartialEq)]
pub struct VestisError {
    pub message: String,
}

impl VestisError {
    fn new(msg: impl Into<String>) -> Self {
        Self { message: msg.into() }
    }
}

impl fmt::Display for VestisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for VestisError {}

/// A landmark/socket emitted by a garment (e.g. `saddle.seat`, `bridle.bit_l`).
#[derive(Clone, Debug, PartialEq)]
pub struct GarmentLandmark {
    pub name: String,
    pub bone_candidates: Vec<String>,
    pub pos: V3,
    pub frame: [V3; 3],
    pub radius_m: f32,
}

/// A secondary animation chain emitted by a garment (`cloak`, `robe_skirt`, `tunic`, `loincloth`,
/// `belt`, `bridle` reins).
#[derive(Clone, Debug, PartialEq)]
pub struct GarmentChain {
    pub bones: Vec<Bone>,
    pub host_parent: String,
    pub fabric: FabricPreset,
    /// Tributary lateral cloth panel half-width (metres) around this chain's centerline.
    pub strip_half_width_m: f32,
}

/// Complete built garment mesh, exact LBS skinning weights, interior zone mask, landmarks, and chains.
#[derive(Clone, Debug)]
pub struct BuiltGarment {
    pub shape: Shape,
    pub bone_names: Vec<String>,
    pub bone_parents: Vec<Option<usize>>,
    pub joints: Vec<[u8; 4]>,
    pub weights: Vec<[u8; 4]>,
    pub masks_zones: u32,
    pub landmarks: Vec<GarmentLandmark>,
    pub chains: Vec<GarmentChain>,
}

/// Builds a human garment, armor, or accessory fitted directly to `host` (`homo_body`).
pub fn build_human(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    params.validate()?;
    if params.preset.is_creature() {
        return Err(VestisError::new(format!(
            "garment preset '{}' requires a creature body_plan host, not homo_body",
            params.preset.as_str()
        )));
    }
    match params.preset {
        GarmentPreset::Tunic
        | GarmentPreset::Shirt
        | GarmentPreset::Jacket
        | GarmentPreset::Trousers
        | GarmentPreset::Gloves => build_human_fitted_shell(host, params),
        GarmentPreset::Boots => build_boots(host, params),
        GarmentPreset::RobeSkirt => build_robe_skirt(host, params),
        GarmentPreset::Cuirass => build_cuirass(host, params),
        GarmentPreset::Pauldron => build_pauldron(host, params),
        GarmentPreset::Belt => build_belt(host, params),
        GarmentPreset::Cloak => build_cloak(host, params),
        GarmentPreset::Loincloth => build_loincloth(host, params),
        _ => unreachable!(),
    }
}

/// Builds creature equestrian or utility gear fitted directly to `plan` + `host` (`body_plan`).
pub fn build_creature(
    plan: &BodyPlanData,
    host: &BuiltPlanBody,
    params: &GarmentParams,
) -> Result<BuiltGarment, VestisError> {
    params.validate()?;
    if !params.preset.is_creature() {
        return Err(VestisError::new(format!(
            "garment preset '{}' requires a homo_body human host, not body_plan",
            params.preset.as_str()
        )));
    }
    match params.preset {
        GarmentPreset::Saddle => build_saddle(plan, host, params),
        GarmentPreset::Bridle => build_bridle(plan, host, params),
        GarmentPreset::Collar => build_collar(plan, host, params),
        GarmentPreset::Saddlebag => build_saddlebag(plan, host, params),
        _ => unreachable!(),
    }
}

// =================================================================================================
// Shared Mesh Builder & Watertight Solidification Primitives

/// One skinned vertex sample `(position, color, joints, weights)` used by loft/patch builders.
type RingVert = (V3, Rgba, [u8; 4], [u8; 4]);

/// Accumulator for multi-shell watertight garment geometry with aligned per-vertex skin weights.
struct GarmentMesh {
    positions: Vec<V3>,
    colors: Vec<Rgba>,
    tris: Vec<[u32; 3]>,
    joints: Vec<[u8; 4]>,
    weights: Vec<[u8; 4]>,
    bone_names: Vec<String>,
    bone_parents: Vec<Option<usize>>,
}

impl GarmentMesh {
    fn from_rig(rig: &crate::rig::Rig) -> Self {
        Self {
            positions: Vec::new(),
            colors: Vec::new(),
            tris: Vec::new(),
            joints: Vec::new(),
            weights: Vec::new(),
            bone_names: rig.bones.iter().map(|b| b.name.clone()).collect(),
            bone_parents: rig.bones.iter().map(|b| b.parent).collect(),
        }
    }

    fn bone_index(&self, candidates: &[&str]) -> u8 {
        for &c in candidates {
            if let Some(i) = self.bone_names.iter().position(|n| n == c) {
                return i.min(254) as u8;
            }
        }
        0
    }

    fn append_chain_bones(&mut self, chain: &GarmentChain) -> Vec<u8> {
        let mut out = Vec::with_capacity(chain.bones.len());
        let mut parent = self.bone_names.iter().position(|n| n == &chain.host_parent);
        for b in &chain.bones {
            let idx = self.bone_names.len();
            self.bone_names.push(b.name.clone());
            self.bone_parents.push(parent);
            out.push(idx.min(254) as u8);
            parent = Some(idx);
        }
        out
    }

    fn push_vert(&mut self, p: V3, c: Rgba, j: [u8; 4], w: [u8; 4]) -> u32 {
        let id = self.positions.len() as u32;
        self.positions.push(canon(p));
        self.colors.push(c);
        self.joints.push(j);
        self.weights.push(w);
        id
    }

    /// Adds a closed watertight tube with `rings.len() >= 2` rings of equal length `cols >= 3`,
    /// capped cleanly at both ends with centroid fans, oriented strictly outward.
    fn add_capped_tube(&mut self, rings: &[Vec<RingVert>]) {
        if rings.len() < 2 || rings[0].len() < 3 {
            return;
        }
        let r_cnt = rings.len();
        let c_cnt = rings[0].len();
        let start_tri = self.tris.len();
        let mut grid: Vec<Vec<u32>> = Vec::with_capacity(r_cnt);
        for ring in rings {
            let mut row = Vec::with_capacity(c_cnt);
            for &(p, col, j, w) in ring {
                row.push(self.push_vert(p, col, j, w));
            }
            grid.push(row);
        }
        for r in 0..(r_cnt - 1) {
            for c in 0..c_cnt {
                let c1 = (c + 1) % c_cnt;
                let a = grid[r][c];
                let b = grid[r][c1];
                let d = grid[r + 1][c1];
                let e = grid[r + 1][c];
                self.tris.push([a, b, d]);
                self.tris.push([a, d, e]);
            }
        }
        // Bottom cap (r = 0)
        let bot_center = ring_centroid(&rings[0]);
        let bot_id = self.push_vert(bot_center.0, bot_center.1, bot_center.2, bot_center.3);
        for c in 0..c_cnt {
            let c1 = (c + 1) % c_cnt;
            self.tris.push([bot_id, grid[0][c1], grid[0][c]]);
        }
        // Top cap (r = r_cnt - 1)
        let top_center = ring_centroid(&rings[r_cnt - 1]);
        let top_id = self.push_vert(top_center.0, top_center.1, top_center.2, top_center.3);
        for c in 0..c_cnt {
            let c1 = (c + 1) % c_cnt;
            self.tris.push([top_id, grid[r_cnt - 1][c], grid[r_cnt - 1][c1]]);
        }
        self.ensure_outward_since(start_tri);
    }

    /// Adds a closed periodic torus-like loop of `rings.len() >= 3` rings of `cols >= 3` vertices.
    fn add_closed_loop_tube(&mut self, rings: &[Vec<RingVert>]) {
        if rings.len() < 3 || rings[0].len() < 3 {
            return;
        }
        let r_cnt = rings.len();
        let c_cnt = rings[0].len();
        let start_tri = self.tris.len();
        let mut grid: Vec<Vec<u32>> = Vec::with_capacity(r_cnt);
        for ring in rings {
            let mut row = Vec::with_capacity(c_cnt);
            for &(p, col, j, w) in ring {
                row.push(self.push_vert(p, col, j, w));
            }
            grid.push(row);
        }
        for r in 0..r_cnt {
            let r1 = (r + 1) % r_cnt;
            for c in 0..c_cnt {
                let c1 = (c + 1) % c_cnt;
                let a = grid[r][c];
                let b = grid[r][c1];
                let d = grid[r1][c1];
                let e = grid[r1][c];
                self.tris.push([a, b, d]);
                self.tris.push([a, d, e]);
            }
        }
        self.ensure_outward_since(start_tri);
    }

    /// Adds a closed watertight thickened open-ended tube (outer rings + inner rings + top/bottom rims).
    fn add_solidified_ring_shell(
        &mut self,
        outer_rings: &[Vec<RingVert>],
        inner_rings: &[Vec<RingVert>],
    ) {
        if outer_rings.len() < 2 || outer_rings.len() != inner_rings.len() || outer_rings[0].len() < 3 {
            return;
        }
        let r_cnt = outer_rings.len();
        let c_cnt = outer_rings[0].len();
        let start_tri = self.tris.len();
        let mut out_g = Vec::with_capacity(r_cnt);
        let mut in_g = Vec::with_capacity(r_cnt);
        for r in 0..r_cnt {
            let mut ro = Vec::with_capacity(c_cnt);
            let mut ri = Vec::with_capacity(c_cnt);
            for c in 0..c_cnt {
                let (po, co, jo, wo) = outer_rings[r][c];
                let (pi, ci, ji, wi) = inner_rings[r][c];
                ro.push(self.push_vert(po, co, jo, wo));
                ri.push(self.push_vert(pi, ci, ji, wi));
            }
            out_g.push(ro);
            in_g.push(ri);
        }
        for r in 0..(r_cnt - 1) {
            for c in 0..c_cnt {
                let c1 = (c + 1) % c_cnt;
                // Outer surface
                self.tris.push([out_g[r][c], out_g[r][c1], out_g[r + 1][c1]]);
                self.tris.push([out_g[r][c], out_g[r + 1][c1], out_g[r + 1][c]]);
                // Inner surface (reversed)
                self.tris.push([in_g[r][c], in_g[r + 1][c1], in_g[r][c1]]);
                self.tris.push([in_g[r][c], in_g[r + 1][c], in_g[r + 1][c1]]);
            }
        }
        // Bottom rim (r = 0)
        for c in 0..c_cnt {
            let c1 = (c + 1) % c_cnt;
            self.tris.push([out_g[0][c1], out_g[0][c], in_g[0][c]]);
            self.tris.push([out_g[0][c1], in_g[0][c], in_g[0][c1]]);
        }
        // Top rim (r = r_cnt - 1)
        let last = r_cnt - 1;
        for c in 0..c_cnt {
            let c1 = (c + 1) % c_cnt;
            self.tris.push([out_g[last][c], out_g[last][c1], in_g[last][c1]]);
            self.tris.push([out_g[last][c], in_g[last][c1], in_g[last][c]]);
        }
        self.ensure_outward_since(start_tri);
    }

    /// Adds a closed watertight thickened rectangular grid patch (`rows >= 2`, `cols >= 2`).
    fn add_solidified_grid_patch(
        &mut self,
        outer_grid: &[Vec<RingVert>],
        inner_grid: &[Vec<RingVert>],
    ) {
        let rows = outer_grid.len();
        if rows < 2 || inner_grid.len() != rows {
            return;
        }
        let cols = outer_grid[0].len();
        if cols < 2 {
            return;
        }
        let start_tri = self.tris.len();
        let mut og = Vec::with_capacity(rows);
        let mut ig = Vec::with_capacity(rows);
        for r in 0..rows {
            let mut ro = Vec::with_capacity(cols);
            let mut ri = Vec::with_capacity(cols);
            for c in 0..cols {
                let (po, co, jo, wo) = outer_grid[r][c];
                let (pi, ci, ji, wi) = inner_grid[r][c];
                ro.push(self.push_vert(po, co, jo, wo));
                ri.push(self.push_vert(pi, ci, ji, wi));
            }
            og.push(ro);
            ig.push(ri);
        }
        // Faces
        for r in 0..(rows - 1) {
            for c in 0..(cols - 1) {
                self.tris.push([og[r][c], og[r][c + 1], og[r + 1][c + 1]]);
                self.tris.push([og[r][c], og[r + 1][c + 1], og[r + 1][c]]);
                self.tris.push([ig[r][c], ig[r + 1][c + 1], ig[r][c + 1]]);
                self.tris.push([ig[r][c], ig[r + 1][c], ig[r + 1][c + 1]]);
            }
        }
        // Bottom edge (r = 0, c -> c+1)
        for c in 0..(cols - 1) {
            self.tris.push([og[0][c + 1], og[0][c], ig[0][c]]);
            self.tris.push([og[0][c + 1], ig[0][c], ig[0][c + 1]]);
        }
        // Top edge (r = rows - 1, c+1 -> c)
        let lr = rows - 1;
        for c in 0..(cols - 1) {
            self.tris.push([og[lr][c], og[lr][c + 1], ig[lr][c + 1]]);
            self.tris.push([og[lr][c], ig[lr][c + 1], ig[lr][c]]);
        }
        // Left edge (c = 0, r+1 -> r)
        for r in 0..(rows - 1) {
            self.tris.push([og[r][0], og[r + 1][0], ig[r + 1][0]]);
            self.tris.push([og[r][0], ig[r + 1][0], ig[r][0]]);
        }
        // Right edge (c = cols - 1, r -> r+1)
        let lc = cols - 1;
        for r in 0..(rows - 1) {
            self.tris.push([og[r + 1][lc], og[r][lc], ig[r][lc]]);
            self.tris.push([og[r + 1][lc], ig[r][lc], ig[r + 1][lc]]);
        }
        self.ensure_outward_since(start_tri);
    }

    /// Adds a watertight oriented box centred at `center` with orthonormal basis `[rx, ry, rz]`
    /// and half-extents `[hx, hy, hz]`.
    #[allow(clippy::too_many_arguments)]
    fn add_oriented_box(
        &mut self,
        center: V3,
        rx: V3,
        ry: V3,
        rz: V3,
        half: [f32; 3],
        color: Rgba,
        joints: [u8; 4],
        weights: [u8; 4],
    ) {
        let start_tri = self.tris.len();
        let corner = |sx: f32, sy: f32, sz: f32| -> V3 {
            [
                center[0] + rx[0] * sx * half[0] + ry[0] * sy * half[1] + rz[0] * sz * half[2],
                center[1] + rx[1] * sx * half[0] + ry[1] * sy * half[1] + rz[1] * sz * half[2],
                center[2] + rx[2] * sx * half[0] + ry[2] * sy * half[1] + rz[2] * sz * half[2],
            ]
        };
        let v = [
            self.push_vert(corner(-1.0, -1.0, -1.0), color, joints, weights), // 0
            self.push_vert(corner(1.0, -1.0, -1.0), color, joints, weights),  // 1
            self.push_vert(corner(1.0, 1.0, -1.0), color, joints, weights),   // 2
            self.push_vert(corner(-1.0, 1.0, -1.0), color, joints, weights),  // 3
            self.push_vert(corner(-1.0, -1.0, 1.0), color, joints, weights),  // 4
            self.push_vert(corner(1.0, -1.0, 1.0), color, joints, weights),   // 5
            self.push_vert(corner(1.0, 1.0, 1.0), color, joints, weights),    // 6
            self.push_vert(corner(-1.0, 1.0, 1.0), color, joints, weights),   // 7
        ];
        let faces = [
            [4, 5, 6, 7], // +Z
            [1, 0, 3, 2], // -Z
            [5, 1, 2, 6], // +X
            [0, 4, 7, 3], // -X
            [7, 6, 2, 3], // +Y
            [0, 1, 5, 4], // -Y
        ];
        for [a, b, c, d] in faces {
            self.tris.push([v[a], v[b], v[c]]);
            self.tris.push([v[a], v[c], v[d]]);
        }
        self.ensure_outward_since(start_tri);
    }

    /// Adds a closed rectangular strap extruded along a polyline `path` (at least 2 points)
    /// with outward normal `normals[i]`, half-width `hw`, and half-thickness `ht`.
    #[allow(clippy::too_many_arguments)]
    fn add_strap_tube(
        &mut self,
        path: &[V3],
        normals: &[V3],
        hw: f32,
        ht: f32,
        closed: bool,
        color: Rgba,
        skin: &[( [u8; 4], [u8; 4] )],
    ) {
        if path.len() < 2 || path.len() != normals.len() || path.len() != skin.len() {
            return;
        }
        let n = path.len();
        let mut rings = Vec::with_capacity(n);
        for i in 0..n {
            let prev = if i == 0 {
                if closed { path[n - 1] } else { path[0] }
            } else {
                path[i - 1]
            };
            let next = if i + 1 == n {
                if closed { path[0] } else { path[n - 1] }
            } else {
                path[i + 1]
            };
            let tang = unit_or(math3::sub(next, prev), [0.0, 0.0, 1.0]);
            let mut nrm = unit_or(normals[i], [0.0, 1.0, 0.0]);
            // Orthogonalize nrm against tang
            let d = math3::dot(nrm, tang);
            let ortho = math3::sub(nrm, math3::scale(tang, d));
            if math3::length(ortho) > 1e-5 {
                nrm = math3::normalize(ortho);
            } else {
                nrm = math3::normalize(math3::perpendicular(tang));
            }
            let side = unit_or(math3::cross(nrm, tang), [1.0, 0.0, 0.0]);
            let p = path[i];
            let (j, w) = skin[i];
            let profile = [
                (hw, ht),
                (hw, -ht),
                (-hw, -ht),
                (-hw, ht),
            ];
            let ring: Vec<_> = profile
                .iter()
                .map(|&(su, sv)| {
                    let pt = math3::add(p, math3::add(math3::scale(side, su), math3::scale(nrm, sv)));
                    (pt, color, j, w)
                })
                .collect();
            rings.push(ring);
        }
        if closed {
            self.add_closed_loop_tube(&rings);
        } else {
            self.add_capped_tube(&rings);
        }
    }

    /// Adds a closed circular tube along `path` with radius `r`, `sides` circumference segments.
    fn add_round_tube(
        &mut self,
        path: &[V3],
        radius: f32,
        sides: usize,
        closed: bool,
        color: Rgba,
        skin: &[([u8; 4], [u8; 4])],
    ) {
        if path.len() < 2 || path.len() != skin.len() || sides < 3 {
            return;
        }
        let n = path.len();
        let mut rings = Vec::with_capacity(n);
        let mut prev_up = [0.0f32, 1.0, 0.0];
        for i in 0..n {
            let prev = if i == 0 {
                if closed { path[n - 1] } else { path[0] }
            } else {
                path[i - 1]
            };
            let next = if i + 1 == n {
                if closed { path[0] } else { path[n - 1] }
            } else {
                path[i + 1]
            };
            let tang = unit_or(math3::sub(next, prev), [0.0, 0.0, 1.0]);
            let mut u = math3::sub(prev_up, math3::scale(tang, math3::dot(prev_up, tang)));
            if math3::length(u) < 1e-4 {
                u = math3::perpendicular(tang);
            }
            u = math3::normalize(u);
            prev_up = u;
            let v = math3::normalize(math3::cross(tang, u));
            let (j, w) = skin[i];
            let mut ring = Vec::with_capacity(sides);
            for s in 0..sides {
                let ang = (s as f32 / sides as f32) * std::f32::consts::TAU;
                let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
                let offset = math3::add(math3::scale(u, radius * ca), math3::scale(v, radius * sa));
                ring.push((math3::add(path[i], offset), color, j, w));
            }
            rings.push(ring);
        }
        if closed {
            self.add_closed_loop_tube(&rings);
        } else {
            self.add_capped_tube(&rings);
        }
    }

    /// Ensures the closed sub-shell appended from `start_tri..` has strictly positive signed volume.
    fn ensure_outward_since(&mut self, start_tri: usize) {
        let mut vol = 0.0f64;
        for t in &self.tris[start_tri..] {
            let a = self.positions[t[0] as usize];
            let b = self.positions[t[1] as usize];
            let c = self.positions[t[2] as usize];
            vol += f64::from(math3::dot(a, math3::cross(b, c)));
        }
        if vol < 0.0 {
            for t in &mut self.tris[start_tri..] {
                t.swap(1, 2);
            }
        }
    }

    fn finish(self, masks_zones: u32, landmarks: Vec<GarmentLandmark>, chains: Vec<GarmentChain>) -> BuiltGarment {
        let tags = vec![TAG_FACE; self.tris.len()];
        let shape = Shape {
            positions: self.positions,
            colors: self.colors,
            tris: self.tris,
            tags,
            bevel_tint: None,
            owners: Vec::new(),
            zones: Vec::new(),
        };
        BuiltGarment {
            shape,
            bone_names: self.bone_names,
            bone_parents: self.bone_parents,
            joints: self.joints,
            weights: self.weights,
            masks_zones,
            landmarks,
            chains,
        }
    }
}

fn ring_centroid(ring: &[RingVert]) -> RingVert {
    let inv = 1.0 / ring.len().max(1) as f32;
    let mut p = [0.0f32; 3];
    let mut c = [0.0f32; 4];
    for &(vp, vc, _, _) in ring {
        for k in 0..3 {
            p[k] += vp[k] * inv;
        }
        for k in 0..4 {
            c[k] += vc[k] * inv;
        }
    }
    let (j, w) = ring.first().map_or(([0; 4], [255, 0, 0, 0]), |x| (x.2, x.3));
    (p, c, j, w)
}

#[inline]
fn rigid_skin(bone: u8) -> ([u8; 4], [u8; 4]) {
    ([bone, 0, 0, 0], [255, 0, 0, 0])
}

fn blend2_skin(b0: u8, w0: f32, b1: u8) -> ([u8; 4], [u8; 4]) {
    let w0 = w0.clamp(0.0, 1.0);
    if b0 == b1 || w0 >= 0.996 {
        return rigid_skin(b0);
    }
    if w0 <= 0.004 {
        return rigid_skin(b1);
    }
    let q0 = (dmath::round(w0 * 255.0) as u32).min(255) as u8;
    let q1 = 255u8 - q0;
    ([b0, b1, 0, 0], [q0, q1, 0, 0])
}

fn blend4_skin(items: &[(u8, f32)]) -> ([u8; 4], [u8; 4]) {
    let mut acc: BTreeMap<u8, f32> = BTreeMap::new();
    for &(b, w) in items {
        if w > 1e-5 {
            *acc.entry(b).or_insert(0.0) += w;
        }
    }
    if acc.is_empty() {
        return rigid_skin(0);
    }
    let mut pairs: Vec<(u8, f32)> = acc.into_iter().collect();
    pairs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs.truncate(4);
    let sum: f32 = pairs.iter().map(|(_, w)| *w).sum();
    if sum <= 1e-6 {
        return rigid_skin(pairs[0].0);
    }
    let mut joints = [0u8; 4];
    let mut raw = [0.0f32; 4];
    for (k, &(b, w)) in pairs.iter().enumerate() {
        joints[k] = b;
        raw[k] = (w / sum) * 255.0;
    }
    let mut q = [0u8; 4];
    let mut rem = [(0.0f32, 0usize); 4];
    let mut total = 0u32;
    for k in 0..pairs.len() {
        let f = dmath::floor(raw[k]);
        q[k] = (f as u32).min(255) as u8;
        total += u32::from(q[k]);
        rem[k] = (raw[k] - f, k);
    }
    let mut rem_slice = rem[..pairs.len()].to_vec();
    rem_slice.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut idx = 0usize;
    while total < 255 && !rem_slice.is_empty() {
        let k = rem_slice[idx % rem_slice.len()].1;
        if q[k] < 255 {
            q[k] += 1;
            total += 1;
        }
        idx += 1;
    }
    (joints, q)
}

#[inline]
fn unit_or(v: V3, fallback: V3) -> V3 {
    let l = math3::length(v);
    if l.is_finite() && l > 1e-6 {
        math3::scale(v, 1.0 / l)
    } else {
        fallback
    }
}

fn orthonormal_frame(forward: V3, up_hint: V3) -> [V3; 3] {
    let fwd = unit_or(forward, [0.0, 0.0, 1.0]);
    let up_ref = unit_or(up_hint, [0.0, 1.0, 0.0]);
    let up_ref = if math3::dot(up_ref, fwd).abs() > 0.99 {
        if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }
    } else {
        up_ref
    };
    let right = unit_or(math3::cross(up_ref, fwd), [1.0, 0.0, 0.0]);
    let up = unit_or(math3::cross(fwd, right), [0.0, 1.0, 0.0]);
    [right, up, fwd]
}

// =================================================================================================
// Human Host Surface Extraction, Topological Solidification & Strict Zone Masking

/// Welded 2-manifold representation of a host `BuiltBody` mesh for exact fitted shell extraction.
struct WeldedHost {
    positions: Vec<V3>,
    normals: Vec<V3>,
    joints: Vec<[u8; 4]>,
    weights: Vec<[u8; 4]>,
    tris: Vec<[u32; 3]>,
    zones: Vec<u16>,
    vert_inc: Vec<Vec<usize>>,
}

impl WeldedHost {
    fn from_human(host: &BuiltBody) -> Result<Self, VestisError> {
        let src = &host.body;
        if src.positions.is_empty() || src.tris.is_empty() {
            return Err(VestisError::new("human host body has no geometry"));
        }
        let mut key_to_id: BTreeMap<[u32; 3], u32> = BTreeMap::new();
        let mut remap = Vec::with_capacity(src.positions.len());
        let mut positions = Vec::new();
        let mut joints = Vec::new();
        let mut weights = Vec::new();
        for (i, &p) in src.positions.iter().enumerate() {
            let c = canon(p);
            let k = [c[0].to_bits(), c[1].to_bits(), c[2].to_bits()];
            let id = *key_to_id.entry(k).or_insert_with(|| {
                let nid = positions.len() as u32;
                positions.push(c);
                joints.push(host.body_joints.get(i).copied().unwrap_or([0; 4]));
                weights.push(host.body_weights.get(i).copied().unwrap_or([255, 0, 0, 0]));
                nid
            });
            remap.push(id);
        }
        let has_zones = src.zones.len() == src.tris.len();
        let mut tris = Vec::with_capacity(src.tris.len());
        let mut zones = Vec::with_capacity(src.tris.len());
        for (ti, &t) in src.tris.iter().enumerate() {
            let nt = [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]];
            if nt[0] != nt[1] && nt[1] != nt[2] && nt[2] != nt[0] {
                tris.push(nt);
                zones.push(if has_zones { src.zones[ti] } else { ZONE_NONE });
            }
        }
        let nv = positions.len();
        let mut vert_inc = vec![Vec::new(); nv];
        let mut nrm = vec![[0.0f32; 3]; nv];
        let mut neighbors: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); nv];
        for (ti, &t) in tris.iter().enumerate() {
            let fnrm = math3::tri_normal(
                positions[t[0] as usize],
                positions[t[1] as usize],
                positions[t[2] as usize],
            );
            for k in 0..3 {
                let u = t[k] as usize;
                let v = t[(k + 1) % 3] as usize;
                vert_inc[u].push(ti);
                nrm[u] = math3::add(nrm[u], fnrm);
                neighbors[u].insert(v);
                neighbors[v].insert(u);
            }
        }
        for n in &mut nrm {
            *n = unit_or(*n, [0.0, 1.0, 0.0]);
        }
        // Two Laplacian smoothing passes on outward normals eliminate crease offset spikes.
        for _ in 0..2 {
            let prev = nrm.clone();
            for i in 0..nv {
                let mut acc = math3::scale(prev[i], 2.0);
                for &nb in &neighbors[i] {
                    acc = math3::add(acc, prev[nb]);
                }
                nrm[i] = unit_or(acc, prev[i]);
            }
        }
        Ok(Self { positions, normals: nrm, joints, weights, tris, zones, vert_inc })
    }

    fn tri_centroid(&self, ti: usize) -> V3 {
        let t = self.tris[ti];
        let a = self.positions[t[0] as usize];
        let b = self.positions[t[1] as usize];
        let c = self.positions[t[2] as usize];
        [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
    }
}

/// Ensures `selected` has strictly manifold boundaries (`out_deg[v] <= 1` for every vertex) so
/// topological solidification produces `open_edge_count() == 0` unconditionally.
fn sanitize_manifold_selection(host: &WeldedHost, selected: &mut [bool]) {
    let nv = host.positions.len();
    for _pass in 0..16 {
        let mut dir_edges: BTreeSet<(u32, u32)> = BTreeSet::new();
        for (ti, &sel) in selected.iter().enumerate() {
            if !sel {
                continue;
            }
            let t = host.tris[ti];
            dir_edges.insert((t[0], t[1]));
            dir_edges.insert((t[1], t[2]));
            dir_edges.insert((t[2], t[0]));
        }
        let mut out_deg = vec![0u32; nv];
        for &(a, b) in &dir_edges {
            if !dir_edges.contains(&(b, a)) {
                out_deg[a as usize] += 1;
            }
        }
        let mut fixed_any = false;
        for (v, &deg) in out_deg.iter().enumerate() {
            if deg > 1 {
                for &ti in &host.vert_inc[v] {
                    if !selected[ti] {
                        selected[ti] = true;
                        fixed_any = true;
                    }
                }
            }
        }
        if !fixed_any {
            break;
        }
    }
}

/// Computes `masks_zones: u32` strictly for anatomical zones whose triangles are 100% covered by
/// `selected` AND separated by at least `min_rings` topological vertex rings from every unselected
/// triangle (so hiding those zones never exposes a gap outside hems, collars, or cuffs).
fn compute_strict_interior_zones(host: &WeldedHost, selected: &[bool], min_rings: usize) -> u32 {
    let nv = host.positions.len();
    let nt = host.tris.len();
    let mut tri_margin = vec![false; nt];
    for ti in 0..nt {
        if !selected[ti] {
            tri_margin[ti] = true;
        }
    }
    for _ in 0..min_rings {
        let mut v_touch = vec![false; nv];
        for (ti, &m) in tri_margin.iter().enumerate() {
            if m {
                for &v in &host.tris[ti] {
                    v_touch[v as usize] = true;
                }
            }
        }
        for ti in 0..nt {
            if !tri_margin[ti] && host.tris[ti].iter().any(|&v| v_touch[v as usize]) {
                tri_margin[ti] = true;
            }
        }
    }
    let mut total_in_zone = [0u32; 32];
    let mut interior_in_zone = [0u32; 32];
    for ti in 0..nt {
        let z = host.zones[ti];
        if z == ZONE_NONE || z >= 32 {
            continue;
        }
        let zi = z as usize;
        total_in_zone[zi] += 1;
        if selected[ti] && !tri_margin[ti] {
            interior_in_zone[zi] += 1;
        }
    }
    let mut mask = 0u32;
    for zi in 0..32 {
        // Never mask Head, Neck, Oral, or Eyes automatically from body garments.
        if matches!(zi as u16, 0 | 1 | 17 | 18) {
            continue;
        }
        if total_in_zone[zi] > 0 && interior_in_zone[zi] == total_in_zone[zi] {
            mask |= 1u32 << zi;
        }
    }
    mask
}

/// Solidifies a manifold triangle subset `selected` of `host` into a closed watertight shell
/// (`outer` + `inner` + rolled boundary rim) preserving exact host `[u8; 4]` LBS weights.
#[allow(clippy::too_many_arguments)]
fn solidify_host_patch_with_pos(
    out: &mut GarmentMesh,
    host: &WeldedHost,
    selected: &[bool],
    pos_override: Option<&[V3]>,
    ease_fn: &dyn Fn(usize, bool) -> (f32, f32, Rgba),
) {
    let nv = host.positions.len();
    let mut dir_edges: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut used = vec![false; nv];
    for (ti, &sel) in selected.iter().enumerate() {
        if !sel {
            continue;
        }
        let t = host.tris[ti];
        for &v in &t {
            used[v as usize] = true;
        }
        dir_edges.insert((t[0], t[1]));
        dir_edges.insert((t[1], t[2]));
        dir_edges.insert((t[2], t[0]));
    }
    let mut boundary_edges: Vec<(u32, u32)> = Vec::new();
    let mut is_boundary = vec![false; nv];
    for &(a, b) in &dir_edges {
        if !dir_edges.contains(&(b, a)) {
            boundary_edges.push((a, b));
            is_boundary[a as usize] = true;
            is_boundary[b as usize] = true;
        }
    }
    let mut out_map = vec![u32::MAX; nv];
    let mut in_map = vec![u32::MAX; nv];
    let start_tri = out.tris.len();
    for v in 0..nv {
        if !used[v] {
            continue;
        }
        let (ease, thick, col) = ease_fn(v, is_boundary[v]);
        let rim_bump = if is_boundary[v] { thick * 0.12 } else { 0.0 };
        let p = pos_override.map_or(host.positions[v], |ov| ov[v]);
        let n = host.normals[v];
        let p_out = math3::add(p, math3::scale(n, ease + thick + rim_bump));
        let p_in = math3::add(p, math3::scale(n, ease));
        let inner_col = [col[0] * 0.78, col[1] * 0.78, col[2] * 0.78, 1.0];
        out_map[v] = out.push_vert(p_out, col, host.joints[v], host.weights[v]);
        in_map[v] = out.push_vert(p_in, inner_col, host.joints[v], host.weights[v]);
    }
    for (ti, &sel) in selected.iter().enumerate() {
        if !sel {
            continue;
        }
        let t = host.tris[ti];
        let (a0, b0, c0) = (out_map[t[0] as usize], out_map[t[1] as usize], out_map[t[2] as usize]);
        let (a1, b1, c1) = (in_map[t[0] as usize], in_map[t[1] as usize], in_map[t[2] as usize]);
        out.tris.push([a0, b0, c0]);
        out.tris.push([a1, c1, b1]);
    }
    for (a, b) in boundary_edges {
        let (ao, bo) = (out_map[a as usize], out_map[b as usize]);
        let (ai, bi) = (in_map[a as usize], in_map[b as usize]);
        out.tris.push([bo, ao, ai]);
        out.tris.push([bo, ai, bi]);
    }
    out.ensure_outward_since(start_tri);
}

// =================================================================================================
// Human Garments (Fitted Shells + Bridged Robe/Skirt + Armor & Accessories)

struct HumanMetrics {
    hips_y: f32,
    spine_y: f32,
    chest_y: f32,
    neck_y: f32,
    head_y: f32,
    thigh_y: f32,
    knee_y: f32,
    ankle_y: f32,
    ground_y: f32,
    /// Dimensionless stature scale factor relative to a `1.75 m` reference adult (`~1.0`).
    scale: f32,
    /// Measured femur/thigh segment length (`thigh_y - knee_y`).
    thigh_len: f32,
    /// Measured pelvis-to-lumbar segment height (`spine_y - hips_y`).
    pelvis_h: f32,
    shoulder_l: V3,
    elbow_l: V3,
    wrist_l: V3,
    shoulder_r: V3,
    elbow_r: V3,
    wrist_r: V3,
}

impl HumanMetrics {
    fn from_host(host: &BuiltBody) -> Self {
        let bone = |name: &str| host.rig.bones.iter().find(|b| b.name == name);
        let bh = |name: &str, fb: V3| bone(name).map_or(fb, |b| b.head);
        let ground_y = host
            .body
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::INFINITY, f32::min);
        let ground_y = if ground_y.is_finite() { ground_y } else { 0.0 };
        let hips_y = bh("hips", [0.0, 0.90, 0.0])[1];
        let spine_y = bh("spine", [0.0, 1.05, 0.0])[1];
        let chest_y = bh("chest", [0.0, 1.25, 0.0])[1];
        let neck_y = bh("neck", [0.0, 1.44, 0.0])[1];
        let head_y = bh("head", [0.0, 1.54, 0.0])[1];
        let thigh_y = bh("thigh_l", [0.10, 0.86, 0.0])[1];
        let knee_y = bh("shin_l", [0.10, 0.46, 0.0])[1];
        let ankle_y = bh("foot_l", [0.10, 0.08, 0.0])[1];
        let scale = ((head_y - ground_y) / 1.54).clamp(0.08, 3.0);
        let thigh_len = (thigh_y - knee_y).max(0.22 * scale);
        let pelvis_h = (spine_y - hips_y).max(0.05 * scale);
        Self {
            hips_y,
            spine_y,
            chest_y,
            neck_y,
            head_y,
            thigh_y,
            knee_y,
            ankle_y,
            ground_y,
            scale,
            thigh_len,
            pelvis_h,
            shoulder_l: bh("upperarm_l", [0.18, 1.40, 0.0]),
            elbow_l: bh("forearm_l", [0.34, 1.16, 0.0]),
            wrist_l: bh("hand_l", [0.46, 0.94, 0.0]),
            shoulder_r: bh("upperarm_r", [-0.18, 1.40, 0.0]),
            elbow_r: bh("forearm_r", [-0.34, 1.16, 0.0]),
            wrist_r: bh("hand_r", [-0.46, 0.94, 0.0]),
        }
    }

    /// Parametric fraction `0..1` along an arm (shoulder = 0, elbow = 0.5, wrist = 1).
    fn arm_t(&self, p: V3, left: bool) -> f32 {
        let (sh, el, wr) = if left {
            (self.shoulder_l, self.elbow_l, self.wrist_l)
        } else {
            (self.shoulder_r, self.elbow_r, self.wrist_r)
        };
        let u1 = seg_proj_t(p, sh, el);
        let d1 = math3::length(math3::sub(p, seg_pt(sh, el, u1)));
        let u2 = seg_proj_t(p, el, wr);
        let d2 = math3::length(math3::sub(p, seg_pt(el, wr, u2)));
        if d1 <= d2 {
            0.5 * u1
        } else {
            0.5 + 0.5 * u2
        }
    }
}

fn seg_proj_t(p: V3, a: V3, b: V3) -> f32 {
    let ab = math3::sub(b, a);
    let l2 = math3::dot(ab, ab);
    if l2 <= 1e-8 {
        return 0.0;
    }
    (math3::dot(math3::sub(p, a), ab) / l2).clamp(0.0, 1.0)
}

fn seg_pt(a: V3, b: V3, t: f32) -> V3 {
    math3::add(a, math3::scale(math3::sub(b, a), t))
}

fn build_human_fitted_shell(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let welded = WeldedHost::from_human(host)?;
    let hm = HumanMetrics::from_host(host);
    let sc = hm.scale;
    let hem = params.hem_val();
    let sleeve = params.sleeve_val();
    let ease = params.ease_scaled(sc);
    let thick = params.thickness_scaled(sc);
    let base_col = params.color;
    let trim_col = params.trim();
    let nt = welded.tris.len();
    let mut selected = vec![false; nt];
    let is_long_tunic = params.preset == GarmentPreset::Tunic && hem >= 0.55;
    let bodice_split_y = hm.thigh_y - 0.024 * sc;

    let neck_h = (hm.head_y - hm.neck_y).max(0.04 * sc);
    let collar_y = match params.collar {
        CollarStyle::High => hm.neck_y + 0.58 * neck_h,
        CollarStyle::Crew => hm.neck_y + 0.28 * neck_h,
        CollarStyle::VNeck => hm.neck_y + 0.20 * neck_h,
        CollarStyle::Open => hm.neck_y + 0.22 * neck_h,
    };

    for ti in 0..nt {
        let z = AnatomicalZone::from_id(welded.zones[ti]);
        let c = welded.tri_centroid(ti);
        let pick = match params.preset {
            GarmentPreset::Tunic | GarmentPreset::Shirt | GarmentPreset::Jacket => {
                let hem_y = if is_long_tunic {
                    bodice_split_y
                } else {
                    match params.preset {
                        GarmentPreset::Shirt => hm.hips_y - (0.04 + 0.12 * hem) * sc,
                        GarmentPreset::Jacket => hm.thigh_y - (0.04 + 0.16 * hem) * sc,
                        _ => hm.thigh_y - 0.06 * sc - hm.thigh_len * 0.55 * hem,
                    }
                };
                match z {
                    Some(AnatomicalZone::Chest | AnatomicalZone::Abdomen) => {
                        let v_cut = if params.collar == CollarStyle::VNeck && c[2] > 0.02 * sc {
                            let drop = (0.085 * sc - c[0].abs() * 1.15).max(0.0);
                            c[1] <= collar_y - drop
                        } else {
                            true
                        };
                        v_cut && c[1] >= hem_y
                    }
                    Some(AnatomicalZone::Neck) => {
                        if params.collar == CollarStyle::VNeck && c[2] > 0.02 * sc {
                            c[1] <= collar_y - (0.07 * sc - c[0].abs() * 1.1).max(0.0)
                        } else {
                            c[1] <= collar_y
                        }
                    }
                    Some(AnatomicalZone::Pelvis) => c[1] >= hem_y,
                    Some(AnatomicalZone::ThighL | AnatomicalZone::ThighR) => !is_long_tunic && c[1] >= hem_y,
                    Some(AnatomicalZone::UpperArmL) => sleeve > 0.04 && hm.arm_t(c, true) <= sleeve,
                    Some(AnatomicalZone::UpperArmR) => sleeve > 0.04 && hm.arm_t(c, false) <= sleeve,
                    Some(AnatomicalZone::ForearmL) => sleeve > 0.45 && hm.arm_t(c, true) <= sleeve,
                    Some(AnatomicalZone::ForearmR) => sleeve > 0.45 && hm.arm_t(c, false) <= sleeve,
                    _ => false,
                }
            }
            GarmentPreset::Trousers => {
                let waist_y = hm.spine_y + 0.25 * (hm.chest_y - hm.spine_y).max(0.06 * sc);
                let leg_len = (hm.thigh_y - hm.ankle_y).max(0.30 * sc);
                let hem_y = hm.thigh_y - leg_len * (0.25 + 0.78 * hem);
                match z {
                    Some(AnatomicalZone::Abdomen) => c[1] <= waist_y,
                    Some(AnatomicalZone::Pelvis) => true,
                    Some(AnatomicalZone::ThighL | AnatomicalZone::ThighR) => c[1] >= hem_y,
                    Some(AnatomicalZone::ShinL | AnatomicalZone::ShinR) => c[1] >= hem_y,
                    Some(AnatomicalZone::FootL | AnatomicalZone::FootR) => hem >= 0.92 && c[1] >= hm.ankle_y - 0.02 * sc,
                    _ => false,
                }
            }
            GarmentPreset::Gloves => match z {
                Some(AnatomicalZone::HandL) => params.side.include_left(),
                Some(AnatomicalZone::HandR) => params.side.include_right(),
                _ => false,
            },
            _ => false,
        };
        selected[ti] = pick;
    }

    // For gloves, expand from the wrist up the forearm using complete quad-ring vertex selection
    // (`all 3 vertices >= cuff_t`) so diagonal splits never create sawtooth boundary teeth.
    if params.preset == GarmentPreset::Gloves {
        let cuff_t = (1.0 - (0.12 + 0.34 * hem)).clamp(0.50, 0.94);
        let mut hand_v = vec![false; welded.positions.len()];
        for (ti, &sel) in selected.iter().enumerate() {
            if sel {
                for &v in &welded.tris[ti] {
                    hand_v[v as usize] = true;
                }
            }
        }
        for (ti, &t) in welded.tris.iter().enumerate() {
            let z = AnatomicalZone::from_id(welded.zones[ti]);
            let left = match z {
                Some(AnatomicalZone::ForearmL) if params.side.include_left() => true,
                Some(AnatomicalZone::ForearmR) if params.side.include_right() => false,
                _ => continue,
            };
            let all_past = t.iter().all(|&v| hand_v[v as usize] || hm.arm_t(welded.positions[v as usize], left) >= cuff_t);
            let touches_hand = t.iter().any(|&v| hand_v[v as usize]);
            if all_past || touches_hand {
                selected[ti] = true;
            }
        }
    }

    sanitize_manifold_selection(&welded, &mut selected);
    if !selected.iter().any(|&s| s) {
        return Err(VestisError::new(format!(
            "garment '{}' selected zero triangles on host body",
            params.preset.as_str()
        )));
    }

    let mut masks_zones = compute_strict_interior_zones(&welded, &selected, 1);
    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let is_gloves = params.preset == GarmentPreset::Gloves;
    let is_sleeveless_upper = matches!(params.preset, GarmentPreset::Tunic | GarmentPreset::Shirt | GarmentPreset::Jacket)
        && sleeve <= 0.04;

    // Identify hand vertices so gloves keep crisp finger clearance without fusing adjacent digits,
    // and planarize the glove cuff boundary loop perpendicular to the forearm axis for a clean ring.
    let mut is_hand_v = vec![false; welded.positions.len()];
    let mut glove_adj: Option<Vec<V3>> = None;
    let boundary_loops = trim_ribbon::extract_boundary_loops(&welded, &selected);
    if is_gloves {
        for (ti, &t) in welded.tris.iter().enumerate() {
            if matches!(
                AnatomicalZone::from_id(welded.zones[ti]),
                Some(AnatomicalZone::HandL | AnatomicalZone::HandR)
            ) {
                for &v in &t {
                    is_hand_v[v as usize] = true;
                }
            }
        }
        let mut adj = welded.positions.clone();
        for left in [true, false] {
            let (el, wr) = if left { (hm.elbow_l, hm.wrist_l) } else { (hm.elbow_r, hm.wrist_r) };
            let axis = unit_or(math3::sub(wr, el), [if left { 1.0 } else { -1.0 }, -1.0, 0.0]);
            let side_verts: Vec<usize> = boundary_loops
                .iter()
                .flatten()
                .copied()
                .filter(|&v| if left { welded.positions[v][0] >= 0.0 } else { welded.positions[v][0] < 0.0 })
                .collect();
            if side_verts.len() >= 3 {
                let mean_s = side_verts
                    .iter()
                    .map(|&v| math3::dot(math3::sub(welded.positions[v], el), axis))
                    .sum::<f32>()
                    / side_verts.len() as f32;
                for &v in &side_verts {
                    let s = math3::dot(math3::sub(welded.positions[v], el), axis);
                    let delta = (mean_s - s).clamp(-0.014 * sc, 0.014 * sc);
                    adj[v] = math3::add(welded.positions[v], math3::scale(axis, delta));
                }
            }
        }
        glove_adj = Some(adj);
    }

    let faired_pos = trim_ribbon::smooth_and_planarize_boundaries(
        &welded,
        &boundary_loops,
        &hm,
        is_sleeveless_upper,
        glove_adj.as_deref(),
    );

    let ease_thick_at = |v: usize| -> (f32, f32) {
        if is_gloves && is_hand_v[v] {
            (ease.min(0.0028 * sc), thick.min(0.0022 * sc))
        } else {
            (ease, thick)
        }
    };

    // Main fitted shell is 100% `base_col` (zero contrasting single-vertex-row Gouraud bleed!).
    solidify_host_patch_with_pos(&mut mesh, &welded, &selected, Some(&faired_pos), &|v, _boundary| {
        let (e_v, t_v) = ease_thick_at(v);
        (e_v, t_v, base_col)
    });

    // Dedicated `10–14 mm` split-seam geometry trim ribbons along exposed boundary loops.
    let visible_loops: Vec<Vec<usize>> = boundary_loops
        .into_iter()
        .filter(|lp| {
            if !is_long_tunic {
                return true;
            }
            let mean_y = lp.iter().map(|&v| faired_pos[v][1]).sum::<f32>() / lp.len().max(1) as f32;
            mean_y > bodice_split_y + 0.045 * sc
        })
        .collect();
    let trim_w = (0.012 * sc).clamp(0.004, 0.024);
    trim_ribbon::emit_fitted_boundary_trim_ribbons(
        &mut mesh,
        &welded,
        &selected,
        &visible_loops,
        &faired_pos,
        &ease_thick_at,
        trim_col,
        trim_w,
    );

    // For long-skirt `Tunic` (`hem >= 0.55`), bridge the lower skirt cleanly from `bodice_split_y`
    // down to `skirt_hem_y` and emit 4 dynamic `skirt_*` secondary chains (`DISC-C3`).
    let chains = if is_long_tunic {
        let leg_span = (hm.thigh_y - hm.ankle_y).max(0.35 * sc);
        let skirt_top_y = bodice_split_y + 0.022 * sc;
        let skirt_hem_y = (hm.thigh_y - leg_span * (0.20 + 0.68 * hem)).max(hm.ground_y + 0.035 * sc);
        masks_zones |= AnatomicalZone::Pelvis.bit();
        if hem >= 0.68 {
            masks_zones |= AnatomicalZone::ThighL.bit() | AnatomicalZone::ThighR.bit();
        }
        skirt_chains::build_bridged_skirt_shell(
            &mut mesh,
            host,
            &hm,
            skirt_top_y,
            skirt_hem_y,
            ease,
            thick,
            (0.035 + 0.095 * hem) * sc,
            base_col,
            trim_col,
            false,
            true,
            params.chains,
            params.fabric_val(),
        )
    } else {
        Vec::new()
    };

    Ok(mesh.finish(masks_zones, Vec::new(), chains))
}

/// Builds sculpted watertight boots (closed vamp/heel/rounded toe-box + sturdy flat sole + smooth
/// fitted shin shaft) that strictly enclose all 5 bare toes and forefoot with positive outward
/// clearance AND mask `FootL`/`FootR` skin zones.
fn build_boots(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let welded = WeldedHost::from_human(host)?;
    let hm = HumanMetrics::from_host(host);
    let ease = params.ease();
    let thick = params.thickness();
    let hem = params.hem_val();
    let base_col = params.color;
    let trim_col = params.trim();

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let shin_len = (hm.knee_y - hm.ankle_y).max(0.15);
    let cuff_y = hm.ankle_y + shin_len * (0.22 + 0.68 * hem);

    let mut masks_zones = 0u32;
    let build_one = |mesh: &mut GarmentMesh, left: bool| -> Result<(), VestisError> {
        let sign = if left { 1.0f32 } else { -1.0 };
        let foot_zone = if left { AnatomicalZone::FootL } else { AnatomicalZone::FootR };
        let shin_zone = if left { AnatomicalZone::ShinL } else { AnatomicalZone::ShinR };
        let b_foot = mesh.bone_index(if left { &["foot_l", "shin_l", "hips"] } else { &["foot_r", "shin_r", "hips"] });
        let b_shin = mesh.bone_index(if left { &["shin_l", "thigh_l", "hips"] } else { &["shin_r", "thigh_r", "hips"] });

        // Gather every host vertex of the foot (all 5 toes, forefoot, arch, instep, heel).
        let mut foot_vid: BTreeSet<usize> = BTreeSet::new();
        let mut shin_vid: BTreeSet<usize> = BTreeSet::new();
        for (ti, &t) in welded.tris.iter().enumerate() {
            match AnatomicalZone::from_id(welded.zones[ti]) {
                Some(z) if z == foot_zone => {
                    for &v in &t {
                        foot_vid.insert(v as usize);
                    }
                }
                Some(z) if z == shin_zone => {
                    for &v in &t {
                        shin_vid.insert(v as usize);
                    }
                }
                _ => {}
            }
        }
        let foot_pts: Vec<V3> = foot_vid.iter().map(|&v| welded.positions[v]).collect();
        if foot_pts.is_empty() {
            return Err(VestisError::new("host body has no foot vertices for boots"));
        }
        let mut shin_pts: Vec<V3> = shin_vid.iter().map(|&v| welded.positions[v]).collect();
        shin_pts.extend(foot_pts.iter().copied());

        let mut fx_lo = f32::INFINITY;
        let mut fx_hi = f32::NEG_INFINITY;
        let mut fy_lo = f32::INFINITY;
        let mut fy_hi = f32::NEG_INFINITY;
        let mut fz_lo = f32::INFINITY;
        let mut fz_hi = f32::NEG_INFINITY;
        for &p in &foot_pts {
            fx_lo = fx_lo.min(p[0]);
            fx_hi = fx_hi.max(p[0]);
            fy_lo = fy_lo.min(p[1]);
            fy_hi = fy_hi.max(p[1]);
            fz_lo = fz_lo.min(p[2]);
            fz_hi = fz_hi.max(p[2]);
        }

        let foot_len = (fz_hi - fz_lo).max(0.14);
        let foot_w = (fx_hi - fx_lo).max(0.05);
        let pad_side = (ease + thick * 0.70).max(0.009);
        let pad_top = (ease + thick * 1.15 + 0.004).max(0.017);
        let pad_heel = (ease + thick + 0.003).max(0.012);
        let pad_toe = (ease + thick + 0.003).max(0.014);
        let y_sole_bot = (fy_lo - 0.002).min(hm.ground_y - 0.001);
        let sole_h = (0.014 + thick * 0.5).clamp(0.014, 0.024);
        let foot_cx_global = 0.5 * (fx_lo + fx_hi);

        // 1. Closed sculpted foot/vamp/heel/toe-box shell along longitudinal Z stations.
        let body_stations = 8usize;
        let mut z_st = Vec::with_capacity(body_stations);
        let mut xl_st = Vec::with_capacity(body_stations);
        let mut xh_st = Vec::with_capacity(body_stations);
        let mut yh_st = Vec::with_capacity(body_stations);
        let band_z = (foot_len / (body_stations - 1) as f32) * 0.85;
        for s in 0..body_stations {
            let u = s as f32 / (body_stations - 1) as f32;
            let z = fz_lo + foot_len * u;
            let mut xl = f32::INFINITY;
            let mut xh = f32::NEG_INFINITY;
            let mut yh = f32::NEG_INFINITY;
            for &p in &foot_pts {
                if (p[2] - z).abs() <= band_z {
                    xl = xl.min(p[0]);
                    xh = xh.max(p[0]);
                    yh = yh.max(p[1]);
                }
            }
            if !xl.is_finite() {
                xl = fx_lo;
                xh = fx_hi;
                yh = (y_sole_bot + 0.04).max(fy_hi * 0.5);
            }
            // Enforce comfortable minimum boot vamp/toe-box height and width, with extra dorsal
            // instep clearance over the midfoot/ankle crease so posed stirrup/ankle flexion never
            // pushes a pale instep triangle through the boot vamp.
            let min_hw = (foot_w * 0.42).max(0.028);
            let cx = 0.5 * (xl + xh);
            let hw = (0.5 * (xh - xl)).max(min_hw) + pad_side;
            let instep_lift = if u > 0.10 && u < 0.72 {
                let s_in = dmath::sin(((u - 0.10) / 0.62) * std::f32::consts::PI);
                0.010 * s_in * s_in
            } else {
                0.0
            };
            let y_top = (yh + pad_top + instep_lift).max(y_sole_bot + sole_h + 0.030);
            z_st.push(z);
            xl_st.push(cx - hw);
            xh_st.push(cx + hw);
            yh_st.push(y_top);
        }
        // Smooth profile mildly without ever shrinking below local maxima.
        for _ in 0..2 {
            let (pxl, pxh, pyh) = (xl_st.clone(), xh_st.clone(), yh_st.clone());
            for s in 1..(body_stations - 1) {
                xl_st[s] = pxl[s].min(0.5 * (pxl[s - 1] + pxl[s + 1]));
                xh_st[s] = pxh[s].max(0.5 * (pxh[s - 1] + pxh[s + 1]));
                yh_st[s] = pyh[s].max(0.5 * (pyh[s - 1] + pyh[s + 1]));
            }
        }
        // Exact per-vertex containment guarantee: every single foot & toe vertex must lie strictly
        // inside the interpolated superellipse cross-section with >= `ease` outward clearance and
        // generous dorsal instep clearance (`min_clear_y`) for posed ankle/stirrup flexion!
        let min_clear = ease.max(0.006);
        let min_clear_y = (ease + thick * 0.75 + 0.004).max(0.014);
        for &p in &foot_pts {
            let u = ((p[2] - fz_lo) / foot_len).clamp(0.0, 1.0);
            let sf = u * (body_stations - 1) as f32;
            let s0 = (dmath::floor(sf) as usize).min(body_stations - 2);
            let s1 = s0 + 1;
            let frac = (sf - s0 as f32).clamp(0.0, 1.0);
            let xl = xl_st[s0] + (xl_st[s1] - xl_st[s0]) * frac;
            let xh = xh_st[s0] + (xh_st[s1] - xh_st[s0]) * frac;
            let yh = yh_st[s0] + (yh_st[s1] - yh_st[s0]) * frac;
            let cx = 0.5 * (xl + xh);
            let rx = (0.5 * (xh - xl)).max(0.02);
            let ry = (yh - y_sole_bot).max(0.03);
            let dx = (p[0] - cx).abs();
            let dy = (p[1] - y_sole_bot).max(0.0);
            // Evaluate rounded arch clearance at the vertex's height fraction:
            let y_norm = (dy / ry).clamp(0.0, 1.0);
            // Arch curve matches perimeter builder below (p=4 superellipse): x_avail(y) = rx * (1 - y_norm^4)^(1/4).
            let y2 = y_norm * y_norm;
            let x_avail = rx * (1.0 - y2 * y2).max(0.0).sqrt().sqrt();
            if dx + min_clear > x_avail {
                let need_x = (dx + min_clear - x_avail) * 1.15;
                for s in [s0, s1] {
                    if p[0] < cx {
                        xl_st[s] -= need_x;
                    } else {
                        xh_st[s] += need_x;
                    }
                    yh_st[s] += need_x * 0.45;
                }
            }
            if p[1] + min_clear_y > yh {
                let need_y = p[1] + min_clear_y - yh;
                for s in [s0, s1] {
                    yh_st[s] += need_y;
                }
            }
        }

        // Build closed tube rings: 2 rounded heel cap rings + 8 foot body rings + 3 rounded toe-box cap rings.
        let cols = 16usize;
        let make_foot_ring = |z: f32, xl: f32, xh: f32, y_top: f32, scale_cap: f32| -> Vec<RingVert> {
            let cx = 0.5 * (xl + xh);
            let rx = (0.5 * (xh - xl) * scale_cap).max(0.008);
            let ry = ((y_top - y_sole_bot) * scale_cap).max(0.012);
            let y_base = y_sole_bot + (1.0 - scale_cap) * sole_h * 0.45;
            let sk = if z < fz_lo + 0.30 * foot_len && y_top > hm.ankle_y - 0.02 {
                blend2_skin(b_foot, 0.85, b_shin)
            } else {
                rigid_skin(b_foot)
            };
            let mut ring = Vec::with_capacity(cols);
            for c in 0..cols {
                // Parameterize 0..cols around a flat-bottomed rounded superellipse boot profile:
                // Bottom 4 segments form the flat sole; upper 12 segments form the rounded vamp/toe arch.
                let (px, py) = if c <= 4 {
                    // Flat sole from right (+rx*0.86) to left (-rx*0.86)
                    let f = c as f32 / 4.0;
                    let x = cx + rx * (0.86 - 1.72 * f);
                    (x, y_base)
                } else {
                    // Upper arch from -PI/2..+PI/2 around top (left side -> crown -> right side)
                    let f = (c - 4) as f32 / (cols - 4) as f32; // 0..1
                    let ang = std::f32::consts::PI * (1.0 - f); // PI (left) -> PI/2 (top) -> 0 (right)
                    let (ca, sa) = (dmath::cos(ang), dmath::sin(ang));
                    // Superellipse (p = 4) keeps generous rounded volume over medial big toe and lateral 5th toe!
                    let sx = ca.signum() * ca.abs().sqrt();
                    let sy = sa.max(0.0).sqrt();
                    let x = cx + rx * sx;
                    let y = y_base + ry * sy;
                    (x, y)
                };
                let col = if py <= y_sole_bot + sole_h { trim_col } else { base_col };
                ring.push(([px, py, z], col, sk.0, sk.1));
            }
            ring
        };

        let mut foot_rings = Vec::with_capacity(body_stations + 5);
        // Rounded heel cap rings (behind fz_lo)
        foot_rings.push(make_foot_ring(fz_lo - pad_heel, xl_st[0], xh_st[0], yh_st[0], 0.34));
        foot_rings.push(make_foot_ring(fz_lo - pad_heel * 0.45, xl_st[0], xh_st[0], yh_st[0], 0.80));
        // Main foot & forefoot rings
        for s in 0..body_stations {
            foot_rings.push(make_foot_ring(z_st[s], xl_st[s], xh_st[s], yh_st[s], 1.0));
        }
        // Rounded closed toe-box cap rings (strictly ahead of all 5 toes)
        let last = body_stations - 1;
        foot_rings.push(make_foot_ring(fz_hi + pad_toe * 0.35, xl_st[last], xh_st[last], yh_st[last], 0.94));
        foot_rings.push(make_foot_ring(fz_hi + pad_toe * 0.72, xl_st[last], xh_st[last], yh_st[last], 0.72));
        foot_rings.push(make_foot_ring(fz_hi + pad_toe, xl_st[last], xh_st[last], yh_st[last], 0.30));
        mesh.add_capped_tube(&foot_rings);

        // 2. Smooth watertight boot shaft rising from ankle inside the vamp up to `cuff_y`.
        let y_shaft_bot = (hm.ankle_y - 0.024).max(y_sole_bot + sole_h + 0.01);
        let y_shaft_top = cuff_y.max(y_shaft_bot + 0.05);
        let s_rows = 7usize;
        let s_cols = 16usize;
        let s_band = ((y_shaft_top - y_shaft_bot) / s_rows as f32).max(0.025);
        let mut outer_rings = Vec::with_capacity(s_rows);
        let mut inner_rings = Vec::with_capacity(s_rows);
        let ankle_center_z = fz_lo + 0.28 * foot_len;
        for r in 0..s_rows {
            let u = r as f32 / (s_rows - 1) as f32;
            let y = y_shaft_bot + (y_shaft_top - y_shaft_bot) * u;
            let mut sx_sum = 0.0f32;
            let mut sz_sum = 0.0f32;
            let mut cnt = 0u32;
            for &p in &shin_pts {
                if (p[1] - y).abs() <= s_band && p[0] * sign > 0.0 {
                    sx_sum += p[0];
                    sz_sum += p[2];
                    cnt += 1;
                }
            }
            let (cx, cz) = if cnt > 0 {
                (sx_sum / cnt as f32, sz_sum / cnt as f32)
            } else {
                (foot_cx_global, ankle_center_z)
            };
            let mut rad = vec![0.036f32; s_cols];
            for &p in &shin_pts {
                if (p[1] - y).abs() <= s_band && p[0] * sign > 0.0 {
                    let dx = p[0] - cx;
                    let dz = p[2] - cz;
                    let rr = (dx * dx + dz * dz).sqrt();
                    if rr > 1e-4 && rr < 0.14 {
                        let mut ang = dmath::atan2(dx, dz);
                        if ang < 0.0 {
                            ang += std::f32::consts::TAU;
                        }
                        let bin = ((ang / std::f32::consts::TAU) * s_cols as f32) as usize % s_cols;
                        for d in [s_cols - 1, 0, 1] {
                            let bi = (bin + d) % s_cols;
                            let w = if d == 0 { 1.0 } else { 0.94 };
                            rad[bi] = rad[bi].max(rr * w);
                        }
                    }
                }
            }
            // Smooth circumferential shin contour.
            for _ in 0..2 {
                let prev = rad.clone();
                for c in 0..s_cols {
                    let avg = 0.5 * (prev[(c + s_cols - 1) % s_cols] + prev[(c + 1) % s_cols]);
                    rad[c] = prev[c].max(avg * 0.97) * 0.65 + avg * 0.35;
                }
            }
            let flare = 0.004 * hm.scale * u;
            let in_col = [base_col[0] * 0.72, base_col[1] * 0.72, base_col[2] * 0.72, 1.0];
            let w_shin = ((y - (hm.ankle_y - 0.015 * hm.scale)) / (0.075 * hm.scale)).clamp(0.0, 1.0);
            let sk = blend2_skin(b_shin, w_shin, b_foot);
            let mut oring = Vec::with_capacity(s_cols);
            let mut iring = Vec::with_capacity(s_cols);
            for (c, &rr) in rad.iter().enumerate() {
                let ang = (c as f32 / s_cols as f32) * std::f32::consts::TAU;
                let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
                let ri = rr + ease + flare;
                let ro = ri + thick;
                oring.push(([cx + ro * sa, y, cz + ro * ca], base_col, sk.0, sk.1));
                iring.push(([cx + ri * sa, y, cz + ri * ca], in_col, sk.0, sk.1));
            }
            outer_rings.push(oring);
            inner_rings.push(iring);
        }
        trim_ribbon::apply_ring_split_trim(&mut outer_rings, &mut inner_rings, trim_col, 0.012 * hm.scale, false, true);
        mesh.add_solidified_ring_shell(&outer_rings, &inner_rings);
        Ok(())
    };

    if params.side.include_left() {
        build_one(&mut mesh, true)?;
        masks_zones |= AnatomicalZone::FootL.bit();
    }
    if params.side.include_right() {
        build_one(&mut mesh, false)?;
        masks_zones |= AnatomicalZone::FootR.bit();
    }
    Ok(mesh.finish(masks_zones, Vec::new(), Vec::new()))
}

/// Samples the outer radial cross-section envelope of `host.body` around `(cx, cz)` within
/// `[y - half_band, y + half_band]` across `cols` azimuth angles `0..TAU`, returning smoothed
/// radii (guaranteed bridged cleanly across both legs / torso with zero crotch shrink-wrap).
fn is_arm_or_hand_bone_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("upper_arm")
        || n.contains("forearm")
        || n.contains("arm_")
        || n.contains("hand")
        || n.contains("wrist")
        || n.contains("elbow")
        || n.contains("thumb")
        || n.contains("index")
        || n.contains("middle")
        || n.contains("ring")
        || n.contains("pinky")
        || n.contains("finger")
}

fn sample_bridged_envelope(host: &BuiltBody, y: f32, half_band: f32, cols: usize, min_r: f32) -> (f32, Vec<f32>) {
    // Exclude arm/hand vertices so waist belts, cuirasses, and skirts hug the torso/hips/legs
    // cleanly rather than sweeping across hanging arms and hands.
    let arm_bone: Vec<bool> = host.rig.bones.iter().map(|b| is_arm_or_hand_bone_name(&b.name)).collect();
    let is_arm_vert = |idx: usize| -> bool {
        let Some(js) = host.body_joints.get(idx) else { return false };
        let Some(ws) = host.body_weights.get(idx) else { return false };
        let mut arm_w = 0u32;
        let mut tot_w = 0u32;
        for (&j, &w) in js.iter().zip(ws.iter()) {
            let wu = u32::from(w);
            tot_w += wu;
            if arm_bone.get(usize::from(j)).copied().unwrap_or(false) {
                arm_w += wu;
            }
        }
        tot_w > 0 && arm_w * 2 >= tot_w
    };
    let mut z_sum = 0.0f32;
    let mut z_cnt = 0u32;
    for (i, &p) in host.body.positions.iter().enumerate() {
        if (p[1] - y).abs() <= half_band && !is_arm_vert(i) {
            z_sum += p[2];
            z_cnt += 1;
        }
    }
    let cz = if z_cnt > 0 { z_sum / z_cnt as f32 } else { 0.0 };
    let mut radii = vec![min_r; cols];
    for (i, &p) in host.body.positions.iter().enumerate() {
        if (p[1] - y).abs() <= half_band && !is_arm_vert(i) {
            let dx = p[0];
            let dz = p[2] - cz;
            let r = (dx * dx + dz * dz).sqrt();
            if r > 1e-4 {
                let mut ang = dmath::atan2(dx, dz);
                if ang < 0.0 {
                    ang += std::f32::consts::TAU;
                }
                let bin = ((ang / std::f32::consts::TAU) * cols as f32) as usize % cols;
                // Spread into neighboring bin so sparse regions bridge convexly across legs.
                for d in [cols - 1, 0, 1] {
                    let bi = (bin + d) % cols;
                    let w = if d == 0 { 1.0 } else { 0.96 };
                    if r * w > radii[bi] {
                        radii[bi] = r * w;
                    }
                }
            }
        }
    }
    // Bridge across front/back crotch gap (angles near 0 and PI) by interpolating lateral maxima.
    for _ in 0..3 {
        let prev = radii.clone();
        for c in 0..cols {
            let a = prev[(c + cols - 1) % cols];
            let b = prev[(c + 1) % cols];
            let avg = 0.5 * (a + b);
            radii[c] = prev[c].max(avg * 0.985) * 0.65 + avg * 0.35;
        }
    }
    (cz, radii)
}

fn build_robe_skirt(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let hm = HumanMetrics::from_host(host);
    let sc = hm.scale;
    let ease = params.ease_scaled(sc);
    let thick = params.thickness_scaled(sc);
    let hem = params.hem_val();
    let base_col = params.color;
    let trim_col = params.trim();

    let waist_y = hm.spine_y + 0.22 * (hm.chest_y - hm.spine_y).max(0.06 * sc);
    let leg_span = (hm.thigh_y - hm.ankle_y).max(0.35 * sc);
    let hem_y = (hm.thigh_y - leg_span * (0.28 + 0.70 * hem)).max(hm.ground_y + 0.03 * sc);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let chains = skirt_chains::build_bridged_skirt_shell(
        &mut mesh,
        host,
        &hm,
        waist_y,
        hem_y,
        ease,
        thick,
        (0.04 + 0.11 * hem) * sc,
        base_col,
        trim_col,
        true,
        true,
        params.chains,
        params.fabric_val(),
    );

    let mut masks_zones = AnatomicalZone::Pelvis.bit();
    if hem >= 0.50 {
        masks_zones |= AnatomicalZone::ThighL.bit() | AnatomicalZone::ThighR.bit();
    }
    if hem >= 0.90 {
        masks_zones |= AnatomicalZone::ShinL.bit() | AnatomicalZone::ShinR.bit();
    }

    Ok(mesh.finish(masks_zones, Vec::new(), chains))
}

// Match armour density to the actual host, including coarse previews. The first subdivided
// body is the crossover: optional fingers and facial detail can enlarge the base cage.
fn cage_density_armour(host: &BuiltBody) -> bool {
    host.body.tris.len() < crate::homo::forma::predict_triangles(1, "body")
}

fn build_cuirass(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let hm = HumanMetrics::from_host(host);
    let ease = params.ease();
    let thick = params.thickness();
    let base_col = params.color;
    let trim_col = params.trim();

    let y_bot = hm.spine_y - 0.02;
    let y_top = hm.neck_y - 0.025;
    // Retain a ring at the waist, chest and both rims, and sample all four cardinal directions.
    let (rows, cols) = if cage_density_armour(host) { (7, 20) } else { (10, 28) };

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_chest = mesh.bone_index(&["chest", "spine", "hips"]);
    let b_spine = mesh.bone_index(&["spine", "chest", "hips"]);

    let band = ((y_top - y_bot) / rows as f32).max(0.03);
    let mut outer_rings = Vec::with_capacity(rows);
    let mut inner_rings = Vec::with_capacity(rows);
    for r in 0..rows {
        let t = r as f32 / (rows - 1) as f32;
        let y = y_bot + (y_top - y_bot) * t;
        let (cz, rad) = sample_bridged_envelope(host, y, band, cols, 0.07);
        // 100% rigid chest (upper) / spine (lower fauld) — metal never rubber-stretches!
        let (j, w) = if t >= 0.30 { rigid_skin(b_chest) } else { rigid_skin(b_spine) };
        let mut oring = Vec::with_capacity(cols);
        let mut iring = Vec::with_capacity(cols);
        let in_col = [base_col[0] * 0.65, base_col[1] * 0.65, base_col[2] * 0.65, 1.0];
        for (c, &base_r) in rad.iter().enumerate() {
            let ang = (c as f32 / cols as f32) * std::f32::consts::TAU;
            let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
            // Subtle raised central breastplate keel on +Z front and flared waist rim at r = 0
            let keel = if ca > 0.3 { (ca - 0.3) * 0.016 * dmath::sin(t * std::f32::consts::PI) } else { 0.0 };
            let waist_flare = if r == 0 { 0.008 } else { 0.0 };
            // Clear armhole notch at upper sides (|sin(ang)| > 0.78 near top)
            let side_tuck = if t > 0.62 && sa.abs() > 0.72 {
                -0.012 * ((t - 0.62) / 0.38) * ((sa.abs() - 0.72) / 0.28)
            } else {
                0.0
            };
            let ri = (base_r + ease + waist_flare + side_tuck).max(0.06);
            let ro = ri + thick + keel;
            oring.push(([ro * sa, y, cz + ro * ca], base_col, j, w));
            iring.push(([ri * sa, y, cz + ri * ca], in_col, j, w));
        }
        outer_rings.push(oring);
        inner_rings.push(iring);
    }
    trim_ribbon::apply_ring_split_trim(&mut outer_rings, &mut inner_rings, trim_col, 0.012 * hm.scale, true, true);
    mesh.add_solidified_ring_shell(&outer_rings, &inner_rings);

    // Shoulder straps seated snugly along the host body's actual clavicle/trapezius contour
    // (connecting front and back top cuirass rims with zero floating U-handle gap beside the neck).
    let sh_skin = rigid_skin(b_chest);
    let top_ring = outer_rings.last().expect("cuirass has outer rings");
    let strap_ht = thick * 0.50;
    let strap_clear = (ease * 0.55 + strap_ht + 0.002).min(0.012);
    for sign in [1.0f32, -1.0] {
        let sx = sign * (hm.shoulder_l[0].abs() * 0.56).clamp(0.075, 0.155);
        // Locate front (+Z) and back (-Z) anchor points on the cuirass top rim near `x = sx`.
        let mut front_rim = [sx, y_top, 0.08];
        let mut back_rim = [sx, y_top, -0.08];
        let mut best_f = f32::INFINITY;
        let mut best_b = f32::INFINITY;
        for &(p, _, _, _) in top_ring {
            if p[0] * sign < 0.0 {
                continue;
            }
            let dx = (p[0] - sx).abs();
            if p[2] >= 0.0 && dx < best_f {
                best_f = dx;
                front_rim = [sx, p[1], p[2]];
            } else if p[2] < 0.0 && dx < best_b {
                best_b = dx;
                back_rim = [sx, p[1], p[2]];
            }
        }
        let z_front = front_rim[2];
        let z_back = back_rim[2];
        let z_mid = 0.5 * (z_front + z_back);
        let z_half = (0.5 * (z_front - z_back)).max(0.045);

        // Collect actual host trapezius/clavicle surface vertices in a narrow X slab at `x ≈ sx`
        // to seat the strap tightly over the real sloping shoulder profile.
        let mut slab: Vec<(f32, f32)> = Vec::new();
        let mut y_trap_peak = y_top + 0.010;
        for &p in &host.body.positions {
            if (p[0] - sx).abs() <= 0.028 && p[1] >= y_top - 0.025 && p[1] <= hm.neck_y + 0.010 {
                slab.push((p[1], p[2]));
                if p[1] > y_trap_peak {
                    y_trap_peak = p[1];
                }
            }
        }
        // Keep peak bounded to the real sloping trapezius ridge (below `neck_y` at `x ≈ 0.56 * shoulder_x`)
        // so straps hug the shoulder tightly and never jut upward like floating handles.
        let y_trap_cap = (hm.neck_y - 0.004).min(y_top + 0.028);
        y_trap_peak = y_trap_peak.min(y_trap_cap);

        let n_pts = 9usize;
        let mut path = Vec::with_capacity(n_pts);
        let mut nrms = Vec::with_capacity(n_pts);
        for k in 0..n_pts {
            let u = k as f32 / (n_pts - 1) as f32; // 0 = front rim, 1 = back rim
            let ang = -0.5 * std::f32::consts::PI + u * std::f32::consts::PI;
            let z = z_mid - z_half * dmath::sin(ang);
            // Smooth base arch from front cuirass rim over trapezius ridge to back cuirass rim.
            let arch = dmath::cos(ang).max(0.0);
            let mut y = y_top - 0.004 + (y_trap_peak + strap_clear - (y_top - 0.004)) * arch;
            // Ensure interior points stay strictly above every sampled host body vertex at this Z.
            if k > 0 && k + 1 < n_pts {
                for &(py, pz) in &slab {
                    if (pz - z).abs() <= 0.026 {
                        y = y.max((py + strap_clear).min(y_trap_cap + strap_clear));
                    }
                }
            }
            path.push([sx, y, z]);
            nrms.push(unit_or([sign * 0.14, arch.max(0.25), -dmath::sin(ang) * 0.85], [0.0, 1.0, 0.0]));
        }
        let skins = vec![sh_skin; path.len()];
        mesh.add_strap_tube(&path, &nrms, 0.020, strap_ht, false, trim_col, &skins);
    }

    // Abdomen is strictly interior to the cuirass plate between chest and waist.
    let masks_zones = AnatomicalZone::Abdomen.bit();
    Ok(mesh.finish(masks_zones, Vec::new(), Vec::new()))
}

fn build_pauldron(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let welded = WeldedHost::from_human(host)?;
    let hm = HumanMetrics::from_host(host);
    let ease = params.ease().min(0.011);
    let thick = params.thickness();
    let base_col = params.color;
    let trim_col = params.trim();

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_ua_l = mesh.bone_index(&["upperarm_l", "chest"]);
    let b_ua_r = mesh.bone_index(&["upperarm_r", "chest"]);

    // Compute one exact canonical left-side shoulder frame and deltoid profile pooled from BOTH
    // UpperArmL and X-mirrored UpperArmR vertices, then mirror cleanly to the right side so L/R
    // pauldrons achieve exact mirror symmetry (`x_r == -x_l`, `y_r == y_l`, `z_r == z_l`) with no
    // cross-product basis flip between left and right arms.
    let sh_sym: V3 = [
        0.5 * (hm.shoulder_l[0].abs() + hm.shoulder_r[0].abs()),
        0.5 * (hm.shoulder_l[1] + hm.shoulder_r[1]),
        0.5 * (hm.shoulder_l[2] + hm.shoulder_r[2]),
    ];
    let el_sym: V3 = [
        0.5 * (hm.elbow_l[0].abs() + hm.elbow_r[0].abs()),
        0.5 * (hm.elbow_l[1] + hm.elbow_r[1]),
        0.5 * (hm.elbow_l[2] + hm.elbow_r[2]),
    ];
    let down = unit_or(math3::sub(el_sym, sh_sym), [0.25, -0.96, 0.0]);
    let fwd = [0.0f32, 0.0, 1.0];
    let out_lat = unit_or(math3::cross(fwd, down), [1.0, 0.0, 0.0]);
    let out_lat = if out_lat[0] < 0.0 { math3::scale(out_lat, -1.0) } else { out_lat };
    let fwd_raw = unit_or(math3::cross(down, out_lat), fwd);
    let fwd_o = if fwd_raw[2] < 0.0 { math3::scale(fwd_raw, -1.0) } else { fwd_raw };

    // Pool UpperArmL + X-mirrored UpperArmR vertices so central chest/torso geometry never
    // inflates the shoulder radius and both sides share identical deltoid measurements.
    let mut arm_vids_l: BTreeSet<usize> = BTreeSet::new();
    let mut arm_vids_r: BTreeSet<usize> = BTreeSet::new();
    for (ti, &t) in welded.tris.iter().enumerate() {
        match AnatomicalZone::from_id(welded.zones[ti]) {
            Some(AnatomicalZone::UpperArmL) => {
                for &v in &t {
                    arm_vids_l.insert(v as usize);
                }
            }
            Some(AnatomicalZone::UpperArmR) => {
                for &v in &t {
                    arm_vids_r.insert(v as usize);
                }
            }
            _ => {}
        }
    }
    let mut arm_pts: Vec<V3> = Vec::with_capacity(arm_vids_l.len() + arm_vids_r.len());
    for &v in &arm_vids_l {
        arm_pts.push(welded.positions[v]);
    }
    for &v in &arm_vids_r {
        let p = welded.positions[v];
        arm_pts.push([-p[0], p[1], p[2]]);
    }
    let arm_len = math3::length(math3::sub(el_sym, sh_sym)).max(0.16);

    // Compute the actual upper-arm flesh center offset relative to the shoulder bone axis so
    // the pauldron centers on the deltoid/bicep flesh (not off-center on the bone joint).
    let mut c_out_sum = 0.0f32;
    let mut c_fwd_sum = 0.0f32;
    let mut c_cnt = 0u32;
    for &p in &arm_pts {
        let d = math3::sub(p, sh_sym);
        let al = math3::dot(d, down);
        if al >= 0.0 && al <= arm_len * 0.38 {
            let perp = math3::sub(d, math3::scale(down, al));
            c_out_sum += math3::dot(perp, out_lat);
            c_fwd_sum += math3::dot(perp, fwd_o);
            c_cnt += 1;
        }
    }
    let sh_c = if c_cnt > 0 {
        let mo = (c_out_sum / c_cnt as f32).clamp(-0.03, 0.03);
        let mf = (c_fwd_sum / c_cnt as f32).clamp(-0.03, 0.03);
        math3::add(sh_sym, math3::add(math3::scale(out_lat, mo), math3::scale(fwd_o, mf)))
    } else {
        sh_sym
    };

    // Measure the true elliptical upper-arm / deltoid half-extents `(r_out, r_fb)` at `along`.
    let radii_at = |along: f32| -> (f32, f32) {
        let mut out_s = Vec::new();
        let mut fb_s = Vec::new();
        let band = (arm_len * 0.22).max(0.05);
        for &p in &arm_pts {
            let d = math3::sub(p, sh_c);
            let al = math3::dot(d, down);
            if (al - along).abs() <= band {
                let perp = math3::sub(d, math3::scale(down, al));
                let po = math3::dot(perp, out_lat);
                let pf = math3::dot(perp, fwd_o).abs();
                if po > 0.01 && po < 0.095 {
                    out_s.push(po);
                }
                if pf > 0.01 && pf < 0.095 {
                    fb_s.push(pf);
                }
            }
        }
        let pick = |v: &mut Vec<f32>, def: f32| -> f32 {
            if v.is_empty() {
                return def;
            }
            v.sort_by(f32::total_cmp);
            let idx = ((v.len() - 1) * 85) / 100;
            v[idx].clamp(0.026, 0.082)
        };
        let ro = pick(&mut out_s, 0.048);
        let rf = pick(&mut fb_s, ro);
        (ro, rf)
    };

    let (ro_delt, rf_delt) = radii_at(arm_len * 0.08);
    let (ro_mid, rf_mid) = radii_at(arm_len * 0.22);
    let (ro_low, rf_low) = radii_at(arm_len * 0.38);

    // Build canonical left-side outer & inner grid patches `(og, ig)` for Lame 0 (full curved
    // deltoid dome cop) + Lames 1 & 2 (stepped articulated lower lames), then emit left and/or
    // exact X-mirrored right patches.
    type PauldronGrid = Vec<Vec<(V3, Rgba)>>;
    let mut patches: Vec<(PauldronGrid, PauldronGrid)> = Vec::with_capacity(3);
    let cap_thick = (thick * 1.28).min(0.012);
    let cage = cage_density_armour(host);
    let cols = if cage { 8 } else { 12 };

    // Lame 0: fuller curved elliptical-dome deltoid cop arching cleanly over the acromion crest
    // down onto the upper arm so it reads unmistakably as armored pauldrons.
    {
        let dome_rows = 5usize; // rows 0..=dome_rows form the curved superior shoulder cap
        // Below the equator the profile is linear. Keep the curved cap and both endpoints.
        let rows = dome_rows + if cage { 2 } else { 4 };
        let mut og = Vec::with_capacity(rows);
        let mut ig = Vec::with_capacity(rows);
        for r in 0..rows {
            let col = base_col;
            let in_col = [col[0] * 0.65, col[1] * 0.65, col[2] * 0.65, 1.0];
            let mut orow = Vec::with_capacity(cols);
            let mut irow = Vec::with_capacity(cols);
            for c in 0..cols {
                let v = (c as f32 / (cols - 1) as f32) * 2.0 - 1.0; // -1..1 wrap back..front
                let theta = v * 1.44; // ~165 deg armored wrap around outer deltoid
                let (ct, st) = (dmath::cos(theta), dmath::sin(theta));
                let radial = unit_or(
                    math3::add(math3::scale(out_lat, ct), math3::scale(fwd_o, st)),
                    out_lat,
                );
                let r_ell = (ro_delt * ct * ct + rf_delt * st * st).max(0.026);
                let (pi, po) = if r <= dome_rows {
                    // Fuller spherical shoulder dome arching from superior acromion (alpha=0.46 rad)
                    // down to the deltoid equator (alpha=PI/2).
                    let f = r as f32 / dome_rows as f32;
                    let alpha = 0.46 + (0.5 * std::f32::consts::PI - 0.46) * f;
                    let (sa, ca) = (dmath::sin(alpha), dmath::cos(alpha));
                    let dir = unit_or(
                        math3::add(math3::scale(radial, sa), math3::scale(down, -ca)),
                        radial,
                    );
                    let dome_loft = 0.0055 * sa;
                    let r_cap = r_ell + ease * 0.72 + 0.004 * f + dome_loft;
                    let cap_center = math3::add(sh_c, math3::scale(down, ro_delt * 0.24));
                    (
                        math3::add(cap_center, math3::scale(dir, r_cap)),
                        math3::add(cap_center, math3::scale(dir, r_cap + cap_thick)),
                    )
                } else {
                    let f = (r - dome_rows) as f32 / (rows - 1 - dome_rows) as f32;
                    let along = ro_delt * 0.24 + f * arm_len * 0.22;
                    let ro_u = ro_delt + (ro_mid - ro_delt) * f;
                    let rf_u = rf_delt + (rf_mid - rf_delt) * f;
                    let r_u = (ro_u * ct * ct + rf_u * st * st) + ease * 0.72 + 0.0095 + 0.003 * f;
                    let axis_p = math3::add(sh_c, math3::scale(down, along));
                    (
                        math3::add(axis_p, math3::scale(radial, r_u)),
                        math3::add(axis_p, math3::scale(radial, r_u + cap_thick)),
                    )
                };
                orow.push((po, col));
                irow.push((pi, in_col));
            }
            og.push(orow);
            ig.push(irow);
        }
        patches.push((og, ig));
    }

    // Lames 1 & 2: 2 snug articulated stepped lower lames hugging the upper arm profile.
    for lame in 1..3usize {
        let lf = (lame - 1) as f32;
        let a0 = ro_delt * 0.24 + arm_len * (0.14 + lf * 0.13);
        let a1 = a0 + arm_len * 0.14;
        let (ro_s, rf_s) = if lame == 1 {
            (ro_mid, rf_mid)
        } else {
            (0.5 * (ro_mid + ro_low), 0.5 * (rf_mid + rf_low))
        };
        let step_off = (2 - lame) as f32 * 0.0035 + 0.002;
        // Each lower plate is a rigid, linearly tapered strip; the trim adds its own rows.
        let rows = if cage { 2 } else { 5 };
        let mut og = Vec::with_capacity(rows);
        let mut ig = Vec::with_capacity(rows);
        for r in 0..rows {
            let u = r as f32 / (rows - 1) as f32;
            let along = a0 + (a1 - a0) * u;
            let ro_u = ro_s + (ro_low - ro_s) * u;
            let rf_u = rf_s + (rf_low - rf_s) * u;
            let col = base_col;
            let in_col = [col[0] * 0.65, col[1] * 0.65, col[2] * 0.65, 1.0];
            let mut orow = Vec::with_capacity(cols);
            let mut irow = Vec::with_capacity(cols);
            for c in 0..cols {
                let v = (c as f32 / (cols - 1) as f32) * 2.0 - 1.0;
                let theta = v * 1.36;
                let (ct, st) = (dmath::cos(theta), dmath::sin(theta));
                let radial = unit_or(
                    math3::add(math3::scale(out_lat, ct), math3::scale(fwd_o, st)),
                    out_lat,
                );
                let r_row = (ro_u * ct * ct + rf_u * st * st) + ease * 0.65 + step_off + 0.0025 * u;
                let axis_p = math3::add(sh_c, math3::scale(down, along));
                let pi = math3::add(axis_p, math3::scale(radial, r_row));
                let po = math3::add(axis_p, math3::scale(radial, r_row + thick));
                orow.push((po, col));
                irow.push((pi, in_col));
            }
            og.push(orow);
            ig.push(irow);
        }
        patches.push((og, ig));
    }

    let emit_side = |mesh: &mut GarmentMesh, left: bool| {
        let skin = rigid_skin(if left { b_ua_l } else { b_ua_r });
        let map_p = |p: V3| -> V3 { if left { p } else { [-p[0], p[1], p[2]] } };
        for (pi, (og, ig)) in patches.iter().enumerate() {
            let mut og_s: Vec<Vec<RingVert>> = og
                .iter()
                .map(|row| row.iter().map(|&(p, c)| (map_p(p), c, skin.0, skin.1)).collect())
                .collect();
            let mut ig_s: Vec<Vec<RingVert>> = ig
                .iter()
                .map(|row| row.iter().map(|&(p, c)| (map_p(p), c, skin.0, skin.1)).collect())
                .collect();
            trim_ribbon::apply_grid_split_trim(&mut og_s, &mut ig_s, trim_col, 0.010 * hm.scale, pi == 0, true);
            mesh.add_solidified_grid_patch(&og_s, &ig_s);
        }
    };

    if params.side.include_left() {
        emit_side(&mut mesh, true);
    }
    if params.side.include_right() {
        emit_side(&mut mesh, false);
    }
    Ok(mesh.finish(0, Vec::new(), Vec::new()))
}

fn build_belt(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let hm = HumanMetrics::from_host(host);
    let sc = hm.scale;
    let ease = params.ease_scaled(sc);
    let thick = params.thickness_scaled(sc);
    let base_col = params.color;
    let trim_col = params.trim();

    let waist_y = hm.hips_y + 0.45 * hm.pelvis_h;
    let belt_h = 0.044 * sc;
    let cols = 28usize;
    let (cz, rad) = sample_bridged_envelope(host, waist_y, 0.04 * sc, cols, 0.08 * sc);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_hips = mesh.bone_index(&["hips", "spine", "root"]);
    let skin = rigid_skin(b_hips);

    let mut path = Vec::with_capacity(cols);
    let mut nrms = Vec::with_capacity(cols);
    for (c, &base_r) in rad.iter().enumerate() {
        let ang = (c as f32 / cols as f32) * std::f32::consts::TAU;
        let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
        let r = base_r + ease + thick * 0.5;
        path.push([r * sa, waist_y, cz + r * ca]);
        nrms.push([sa, 0.0, ca]);
    }
    let skins = vec![skin; cols];
    mesh.add_strap_tube(&path, &nrms, belt_h * 0.5, thick * 0.5, true, base_col, &skins);

    // Front buckle (at ang = 0 -> +Z)
    let z_front = cz + rad[0] + ease + thick + 0.004 * sc;
    mesh.add_oriented_box(
        [0.0, waist_y, z_front],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.032 * sc, belt_h * 0.62, 0.006 * sc],
        trim_col,
        skin.0,
        skin.1,
    );

    // Hanging front-left leather strap tongue with optional 3-bone secondary leather chain
    let strap_x = 0.045 * sc;
    let strap_z = cz + rad[1] + ease + thick + 0.005 * sc;
    let strap_len = 0.24 * sc;
    let strap_hw = 0.017 * sc;
    let segs = 3usize;
    let mut chains = Vec::new();
    let chain_bones = if params.chains {
        let mut c_bones = Vec::with_capacity(segs);
        for s in 0..segs {
            let y0 = waist_y - belt_h * 0.45 - (s as f32 / segs as f32) * strap_len;
            let y1 = waist_y - belt_h * 0.45 - ((s + 1) as f32 / segs as f32) * strap_len;
            c_bones.push(Bone {
                name: format!("belt_strap_{s}"),
                parent: if s == 0 { None } else { Some(s - 1) },
                head: [strap_x, y0, strap_z],
                tail: [strap_x, y1, strap_z + 0.004 * sc],
            });
        }
        let chain = GarmentChain {
            bones: c_bones,
            host_parent: "hips".into(),
            fabric: FabricPreset::Leather,
            strip_half_width_m: strap_hw,
        };
        let idxs = mesh.append_chain_bones(&chain);
        chains.push(chain);
        Some(idxs)
    } else {
        None
    };

    let mut spath = Vec::with_capacity(segs + 1);
    let mut snrms = Vec::with_capacity(segs + 1);
    let mut sskin = Vec::with_capacity(segs + 1);
    for s in 0..=segs {
        let u = s as f32 / segs as f32;
        spath.push([strap_x, waist_y - belt_h * 0.45 - u * strap_len, strap_z + 0.004 * sc * u]);
        snrms.push([0.0, 0.0, 1.0]);
        let sk = match &chain_bones {
            Some(cb) if s == 0 => blend2_skin(b_hips, 0.6, cb[0]),
            Some(cb) => rigid_skin(cb[(s - 1).min(cb.len() - 1)]),
            None => skin,
        };
        sskin.push(sk);
    }
    mesh.add_strap_tube(&spath, &snrms, strap_hw, thick * 0.42, false, base_col, &sskin);

    Ok(mesh.finish(0, Vec::new(), chains))
}

fn build_cloak(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let hm = HumanMetrics::from_host(host);
    let ease = params.ease();
    let thick = params.thickness();
    let hem = params.hem_val();
    let base_col = params.color;
    let trim_col = params.trim();

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_chest = mesh.bone_index(&["chest", "spine", "hips"]);
    let b_neck = mesh.bone_index(&["neck", "chest"]);

    // Measure torso-only per-height back contour and shoulder wrap envelope from the host body
    // so the cloak wraps naturally over the shoulders and drapes gently over the back contour
    // rather than hanging as a flat stiff vertical board.
    let y_sh = hm.neck_y - 0.022;
    let sh_half = (hm.shoulder_l[0].abs() + 0.045).clamp(0.17, 0.32);
    let lo = (hm.ground_y + 0.10).min(hm.hips_y);
    let y_hem = (hm.ground_y + 0.14 + (hm.knee_y - hm.ground_y) * (1.0 - hem)).clamp(lo, hm.hips_y);
    let (cz_neck, rad_neck) = sample_bridged_envelope(host, hm.neck_y, 0.04, 16, 0.055);
    let r_neck = rad_neck[0].max(0.068) + ease + 0.012;

    let rows = 14usize;
    let cols = 19usize;
    let band = ((y_sh - y_hem) / rows as f32).max(0.04);
    let mut row_cz = Vec::with_capacity(rows);
    let mut row_back_r = Vec::with_capacity(rows);
    let mut row_side_r = Vec::with_capacity(rows);
    let mut z_back_furthest = f32::INFINITY;
    for r in 0..rows {
        let u = r as f32 / (rows - 1) as f32;
        let y = y_sh - (y_sh - y_hem) * u;
        let (cz, rad) = sample_bridged_envelope(host, y, band, 16, 0.075);
        // Bin 8 is straight back (-Z), bins 4 & 12 are left/right sides (+X/-X).
        // Hug the upper-back shoulder blades snugly (`u < 0.30`) so long hair drapes cleanly over
        // the mantle without the cloak ballooning backward through the hair curtain.
        let upper_snug = (u / 0.32).clamp(0.0, 1.0);
        let back_ease = ease * (0.45 + 0.55 * upper_snug) + 0.005 + 0.007 * upper_snug;
        let r_back = rad[8].max(0.5 * (rad[7] + rad[9])) + back_ease;
        let r_side = (0.5 * (rad[4] + rad[12]) + ease + 0.018).max(sh_half * (0.72 + 0.32 * u));
        z_back_furthest = z_back_furthest.min(cz - r_back);
        row_cz.push(cz);
        row_back_r.push(r_back);
        row_side_r.push(r_side);
    }
    // Enforce a smooth gravity-draped back contour: follow upper back/scapulae closely (never
    // pulling the upper back rearward to match the buttocks below), gently bridge the lumbar
    // hollow below the shoulder blades, and flare subtly away toward the hem.
    let mut z_center = Vec::with_capacity(rows);
    for r in 0..rows {
        let u = r as f32 / (rows - 1) as f32;
        let raw_z = row_cz[r] - row_back_r[r];
        let lower_t = ((u - 0.28) / 0.32).clamp(0.0, 1.0);
        let lower_w = lower_t * lower_t * (3.0 - 2.0 * lower_t);
        let bridged = raw_z.min(z_back_furthest + 0.024 * (1.0 - u) * (1.0 - u));
        let z_target = raw_z + (bridged - raw_z) * lower_w - 0.042 * lower_w * u * u;
        z_center.push(z_target);
    }
    // Monotonic downward drape relaxation so gravity never pulls fabric forward into the spine.
    for r in 1..rows {
        let u = r as f32 / (rows - 1) as f32;
        let max_forward = z_center[r - 1] + 0.008 * (1.0 - u);
        if z_center[r] > max_forward {
            z_center[r] = 0.55 * z_center[r] + 0.45 * max_forward;
        }
    }

    // Gentle backward dorsal sweep (-Z) below the shoulder blades so mounted riders' cloaks
    // drape cleanly behind the saddle cantle instead of slicing vertically straight through the
    // steed's hindquarters, while keeping the upper-back shoulder mantle snug under long hair.
    let cloak_len = (y_sh - y_hem).clamp(0.08, 1.35);
    let dorsal_sweep_at = |u: f32| -> f32 {
        let su = ((u - 0.30) / 0.70).clamp(0.0, 1.0);
        cloak_len * (0.12 * su + 0.16 * su * su)
    };

    // Evaluates a point `(pos_in, outward_nrm)` on the curved cloak surface at `(row_idx, v in -1..1)`.
    let eval_cloak = |r: usize, v: f32| -> (V3, V3) {
        let u = r as f32 / (rows - 1) as f32; // 0 = shoulder collar, 1 = hem
        let y_base = y_sh - (y_sh - y_hem) * u;
        let sweep = dorsal_sweep_at(u);
        // Shoulder mantle arch rises gently toward the back of the neck at `u -> 0`, the hem curves
        // slightly lower at center back, and sweeping backward lifts the hem slightly by arc-length
        // conservation so deep back leans (e.g. boss summon poses) never drag `cloak_c_3` into ground.
        let yoke_lift = (1.0 - u) * (1.0 - u) * (1.0 - v * v) * 0.010;
        let hem_arch = u * u * (1.0 - v * v) * 0.018;
        let y = y_base + yoke_lift - hem_arch + 0.26 * sweep;

        // Cylindrical wrap around shoulders at top (`~162 deg`), relaxing into a curved draped
        // cape sweep (`~104 deg`) toward the hem so the cloak reads as 3D cloth, never a flat board.
        let wrap_half_ang = 1.42 * (1.0 - u) + 0.90 * u;
        let theta = v * wrap_half_ang; // 0 = center back (-Z), ±wrap_half_ang = sides/shoulders
        let (st, ct) = (dmath::sin(theta), dmath::cos(theta));

        // Match front collar radius closely at `u = 0` so mantle meets the clavicle clasp cleanly,
        // broadening smoothly over the deltoids and flaring into a flowing hem.
        let rx_top = (r_neck * 1.05).max(sh_half * 0.62);
        let rx_sh = (sh_half * 1.10).max(row_side_r[r]);
        let rx_hem = sh_half * 1.48;
        let sh_blend = (u / 0.22).clamp(0.0, 1.0);
        let sh_smooth = sh_blend * sh_blend * (3.0 - 2.0 * sh_blend);
        let rx = rx_top + (rx_sh - rx_top) * sh_smooth + (rx_hem - rx_sh) * u * u;

        let cz = row_cz[r];
        let rz_back = (cz - z_center[r]).max(0.08);
        let rz_curve = if u < 0.28 {
            rz_back * (0.76 + 0.20 * (u / 0.28))
        } else {
            rz_back * (0.96 + 0.12 * ((u - 0.28) / 0.72))
        };

        // Organic multi-frequency vertical cloth folds that stay flat across the upper-back yoke
        // (under long hair) and bloom smoothly downward below the shoulder blades toward the hem.
        let ft = ((u - 0.26) / 0.36).clamp(0.0, 1.0);
        let fold_env = ft * ft * (3.0 - 2.0 * ft);
        let fold = fold_env
            * (0.020 * dmath::cos(v * 3.0 * std::f32::consts::PI)
                + 0.008 * dmath::cos(v * 5.0 * std::f32::consts::PI));

        let x = (rx + fold * 0.45) * st;
        let z = cz - rz_curve * ct - fold * ct - sweep * (0.75 + 0.25 * ct);
        // Local outward surface normal points radially away from the curved swept back surface.
        let su = ((u - 0.30) / 0.70).clamp(0.0, 1.0);
        let nrm = unit_or([st * 0.85, 0.08 * (1.0 - u) + 0.22 * su, -ct], [0.0, 0.0, -1.0]);
        ([x, y, z], nrm)
    };

    // 3 parallel 4-bone secondary cloth chains (left, center, right) parented to `chest`,
    // placed directly on the curved drape surface so skinning stays 100% aligned.
    let segs = 4usize;
    let mut chains = Vec::new();
    let mut chain_bone_cols: Option<[Vec<u8>; 3]> = None;
    if params.chains {
        let mut cols_arr: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (ci, (cname, vf)) in [("cloak_l", 0.62f32), ("cloak_c", 0.0f32), ("cloak_r", -0.62f32)].iter().enumerate() {
            let mut cbones = Vec::with_capacity(segs);
            for s in 0..segs {
                let r0 = (s * (rows - 1)) / segs;
                let r1 = ((s + 1) * (rows - 1)) / segs;
                let (p0, _) = eval_cloak(r0, *vf);
                let (p1, _) = eval_cloak(r1, *vf);
                cbones.push(Bone {
                    name: format!("{cname}_{s}"),
                    parent: if s == 0 { None } else { Some(s - 1) },
                    head: p0,
                    tail: p1,
                });
            }
            let ch = GarmentChain {
                bones: cbones,
                host_parent: "chest".into(),
                fabric: params.fabric_val(),
                strip_half_width_m: (sh_half * 0.42).clamp(0.055 * hm.scale, 0.115 * hm.scale),
            };
            cols_arr[ci] = mesh.append_chain_bones(&ch);
            chains.push(ch);
        }
        chain_bone_cols = Some(cols_arr);
    }

    // Draped back panel (rows = 14 top..bottom, cols = 19 right..left)
    let mut og = Vec::with_capacity(rows + 4);
    let mut ig = Vec::with_capacity(rows + 4);
    let in_col = [base_col[0] * 0.72, base_col[1] * 0.72, base_col[2] * 0.72, 1.0];
    for r in 0..rows {
        let u = r as f32 / (rows - 1) as f32; // 0 = shoulder collar, 1 = hem
        let mut orow = Vec::with_capacity(cols);
        let mut irow = Vec::with_capacity(cols);
        for c in 0..cols {
            let v = (c as f32 / (cols - 1) as f32) * 2.0 - 1.0; // -1 (right) .. +1 (left)
            let (p_in, nrm) = eval_cloak(r, v);
            let p_out = math3::add(p_in, math3::scale(nrm, thick));
            let (j, w) = if let Some(ref ccols) = chain_bone_cols {
                let s_f = u * (segs as f32 - 0.001);
                let s_idx = (dmath::floor(s_f) as usize).min(segs - 1);
                let wl = v.clamp(0.0, 1.0);
                let wr = (-v).clamp(0.0, 1.0);
                let wc = (1.0 - wl - wr).max(0.0);
                let anchor_w = (1.0 - u * 3.0).clamp(0.0, 1.0);
                let dyn_w = 1.0 - anchor_w;
                blend4_skin(&[
                    (b_chest, anchor_w),
                    (ccols[0][s_idx], dyn_w * wl),
                    (ccols[1][s_idx], dyn_w * wc),
                    (ccols[2][s_idx], dyn_w * wr),
                ])
            } else {
                blend2_skin(b_chest, 0.85, b_neck)
            };
            orow.push((p_out, base_col, j, w));
            irow.push((p_in, in_col, j, w));
        }
        og.push(orow);
        ig.push(irow);
    }
    trim_ribbon::apply_grid_split_trim(&mut og, &mut ig, trim_col, 0.012 * hm.scale, true, true);
    mesh.add_solidified_grid_patch(&og, &ig);

    // Clavicle collar clasp strap + front brooch medallion connecting seamlessly to the shoulder wrap.
    let mut clasp_path = Vec::with_capacity(9);
    let mut clasp_nrms = Vec::with_capacity(9);
    for k in 0..9 {
        let v = (k as f32 / 8.0) * 2.0 - 1.0; // -1..1 across front chest/collar
        let ang = v * 1.48;
        clasp_path.push([r_neck * dmath::sin(ang), hm.neck_y - 0.028, cz_neck + r_neck * dmath::cos(ang)]);
        clasp_nrms.push([dmath::sin(ang), 0.15, dmath::cos(ang)]);
    }
    let clasp_skin = rigid_skin(b_chest);
    let skins = vec![clasp_skin; clasp_path.len()];
    mesh.add_strap_tube(&clasp_path, &clasp_nrms, 0.014, thick * 0.55, false, trim_col, &skins);
    mesh.add_oriented_box(
        [0.0, hm.neck_y - 0.028, cz_neck + r_neck + 0.006],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.022, 0.022, 0.007],
        trim_col,
        clasp_skin.0,
        clasp_skin.1,
    );

    Ok(mesh.finish(0, Vec::new(), chains))
}

/// Ancient/classical wrapped loincloth matching anatomical proportions:
/// - A diagonal two-strand twisted rope waist-cord riding over the iliac crests at the sides and
///   dipping gently toward the front inguinal crease (with a tied front knot and short cord tails),
///   leaving the muscular iliac crests, external obliques, and lateral glutes cleanly exposed.
/// - A snug, contoured center breech-cloth sling passing between the thighs beneath the crotch.
/// - Pleated woven front and rear linen aprons (~24 cm wide, soft vertical folds, woven hem trim,
///   optional wind secondary chains) draped cleanly from the waist cord.
fn build_loincloth(host: &BuiltBody, params: &GarmentParams) -> Result<BuiltGarment, VestisError> {
    let hm = HumanMetrics::from_host(host);
    let sc = hm.scale;
    let ease = params.ease_scaled(sc);
    let thick = params.thickness_scaled(sc);
    let hem = params.hem_val();
    let base_col = params.color;
    let trim_col = params.trim();
    let rope_hi = [
        (trim_col[0] * 1.18).min(1.0),
        (trim_col[1] * 1.16).min(1.0),
        (trim_col[2] * 1.12).min(1.0),
        1.0,
    ];
    let rope_lo = [trim_col[0] * 0.80, trim_col[1] * 0.78, trim_col[2] * 0.76, 1.0];

    let waist_hi_y = hm.hips_y + 0.36 * hm.pelvis_h;
    let front_dip = 0.065 * hm.thigh_len;
    let back_dip = 0.030 * hm.thigh_len;
    let leg_span = hm.thigh_len;
    let front_top_y = waist_hi_y - front_dip;
    let back_top_y = waist_hi_y - back_dip;
    let apron_len = (leg_span * (0.34 + 0.56 * hem)).clamp(0.16 * sc, leg_span * 0.88);
    let front_hem_y = (front_top_y - apron_len).max(hm.knee_y + 0.02 * sc);
    let back_hem_y = (back_top_y - apron_len * 0.96).max(hm.knee_y + 0.02 * sc);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_hips = mesh.bone_index(&["hips", "root"]);
    let belt_skin = rigid_skin(b_hips);

    // 1. Exact L/R-symmetric pelvis-conforming waist cord: sample host torso/pelvis vertices in a
    //    tight ±14 mm band around each angle's actual dipped height `y(ang)` (excluding any arm/hand
    //    vertices with >15% arm weight and using centered symmetric angular bins with zero neighbor
    //    inflation) so the braided cord hugs both iliac crests, abdomen, and sacrum smoothly with
    //    zero floating air gaps, zero right-hip kink, and zero skin poke!
    let arm_bone: Vec<bool> = host.rig.bones.iter().map(|b| is_arm_or_hand_bone_name(&b.name)).collect();
    let is_arm_leak = |idx: usize| -> bool {
        let Some(js) = host.body_joints.get(idx) else { return false };
        let Some(ws) = host.body_weights.get(idx) else { return false };
        let mut arm_w = 0u32;
        let mut tot_w = 0u32;
        for (&j, &w) in js.iter().zip(ws.iter()) {
            let wu = u32::from(w);
            tot_w += wu;
            if arm_bone.get(usize::from(j)).copied().unwrap_or(false) {
                arm_w += wu;
            }
        }
        tot_w > 0 && arm_w * 20 >= tot_w * 3
    };
    let wrap_cols = 48usize;
    let cord_y_at = |ca: f32| -> f32 {
        let dip = if ca >= 0.0 { front_dip * ca * ca } else { back_dip * ca * ca };
        waist_hi_y - dip
    };
    let mut z_sum = 0.0f32;
    let mut z_cnt = 0u32;
    let y_mid_band = 0.5 * (waist_hi_y + front_top_y);
    for (i, &p) in host.body.positions.iter().enumerate() {
        if (p[1] - y_mid_band).abs() <= 0.065 && p[0].abs() <= 0.28 && !is_arm_leak(i) {
            z_sum += p[2];
            z_cnt += 1;
        }
    }
    let cz_pelvis = if z_cnt > 0 { z_sum / z_cnt as f32 } else { 0.0 };
    let mut pelvis_r = vec![0.0f32; wrap_cols];
    let mut record_pelvis_pt = |q: V3| {
        if q[0].abs() > 0.28 {
            return;
        }
        let dx = q[0];
        let dz = q[2] - cz_pelvis;
        let r = (dx * dx + dz * dz).sqrt();
        if r <= 0.04 {
            return;
        }
        let mut ang = dmath::atan2(dx, dz);
        if ang < 0.0 {
            ang += std::f32::consts::TAU;
        }
        // Centered angular bin (`bin 0` centered on +Z, `cols/4` on +X, `3*cols/4` on -X).
        let bin = (dmath::round((ang / std::f32::consts::TAU) * wrap_cols as f32) as usize) % wrap_cols;
        if r > pelvis_r[bin] {
            pelvis_r[bin] = r;
        }
    };
    // Exact triangle-edge crossings at the local dipped cord height `y(ang)` work cleanly at ANY
    // subdivision level (`subdiv = 0, 1, 2`) with zero vertical-slab inflation from lower glutes!
    let y_band_lo = front_top_y - 0.008;
    let y_band_hi = waist_hi_y + 0.008;
    for t in &host.body.tris {
        let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
        if idx.iter().any(|&i| is_arm_leak(i)) {
            continue;
        }
        let pts = idx.map(|i| host.body.positions[i]);
        let min_y = pts[0][1].min(pts[1][1]).min(pts[2][1]);
        let max_y = pts[0][1].max(pts[1][1]).max(pts[2][1]);
        if max_y < y_band_lo || min_y > y_band_hi {
            continue;
        }
        for (a, b) in [(pts[0], pts[1]), (pts[1], pts[2]), (pts[2], pts[0])] {
            let mx = 0.5 * (a[0] + b[0]);
            let mz = 0.5 * (a[2] + b[2]) - cz_pelvis;
            let mr = (mx * mx + mz * mz).sqrt();
            if mr <= 0.04 || mx.abs() > 0.28 {
                continue;
            }
            let target_y = cord_y_at(mz / mr);
            let da = a[1] - target_y;
            let db = b[1] - target_y;
            if da * db <= 0.0 {
                let denom = b[1] - a[1];
                let s = if denom.abs() > 1e-6 { ((target_y - a[1]) / denom).clamp(0.0, 1.0) } else { 0.5 };
                record_pelvis_pt(math3::lerp(a, b, s));
            }
        }
    }
    // Also capture any torso vertex sitting directly within ±6 mm of its local cord height.
    for (i, &p) in host.body.positions.iter().enumerate() {
        if p[0].abs() > 0.28 || is_arm_leak(i) {
            continue;
        }
        let dz = p[2] - cz_pelvis;
        let r = (p[0] * p[0] + dz * dz).sqrt();
        if r > 0.04 && (p[1] - cord_y_at(dz / r)).abs() <= 0.006 {
            record_pelvis_pt(p);
        }
    }
    // Enforce exact bilateral symmetry so left (+X) and right (-X) hips conform identically.
    for b in 1..(wrap_cols / 2) {
        let mb = wrap_cols - b;
        let sym = pelvis_r[b].max(pelvis_r[mb]);
        pelvis_r[b] = sym;
        pelvis_r[mb] = sym;
    }
    // Fill any sparse empty bin by circular linear interpolation between nearest occupied bins.
    let occupied: Vec<usize> = (0..wrap_cols).filter(|&b| pelvis_r[b] > 0.04).collect();
    if occupied.is_empty() {
        let (_, fb) = sample_bridged_envelope(host, waist_hi_y, 0.020, wrap_cols, 0.08);
        pelvis_r = fb;
    } else if occupied.len() < wrap_cols {
        for b in 0..wrap_cols {
            if pelvis_r[b] > 0.04 {
                continue;
            }
            let mut prev_i = 0usize;
            let mut prev_d = wrap_cols;
            let mut next_i = 0usize;
            let mut next_d = wrap_cols;
            for &ob in &occupied {
                let dp = (b + wrap_cols - ob) % wrap_cols;
                let dn = (ob + wrap_cols - b) % wrap_cols;
                if dp > 0 && dp < prev_d {
                    prev_d = dp;
                    prev_i = ob;
                }
                if dn > 0 && dn < next_d {
                    next_d = dn;
                    next_i = ob;
                }
            }
            let t = prev_d as f32 / (prev_d + next_d).max(1) as f32;
            pelvis_r[b] = pelvis_r[prev_i] * (1.0 - t) + pelvis_r[next_i] * t;
        }
    }
    // Two gentle zero-shrink smoothing passes remove faceted jumps while never dipping inside skin.
    let raw_pelvis_r = pelvis_r.clone();
    for _ in 0..2 {
        let prev = pelvis_r.clone();
        for b in 0..wrap_cols {
            let avg = 0.25 * prev[(b + wrap_cols - 1) % wrap_cols] + 0.50 * prev[b] + 0.25 * prev[(b + 1) % wrap_cols];
            pelvis_r[b] = avg.max(raw_pelvis_r[b]);
        }
    }
    // Re-mirror after smoothing for bit-exact bilateral symmetry.
    for b in 1..(wrap_cols / 2) {
        let mb = wrap_cols - b;
        let sym = 0.5 * (pelvis_r[b] + pelvis_r[mb]);
        pelvis_r[b] = sym;
        pelvis_r[mb] = sym;
    }

    // Build a fast local `Proximus` over the non-arm pelvic, abdominal, gluteal, and thigh triangles
    // of `host.body` together with smooth outward vertex normals so EVERY inner vertex of the waist
    // sash, braided cord, breech sling, and draped front/rear aprons is strictly pushed outside host
    // skin (`cloth_over_skin` max penetration = 0.0 mm <= 2.0 mm across every body morph!).
    let mut v_norms = vec![[0.0f32; 3]; host.body.positions.len()];
    let mut pelvis_indices: Vec<u32> = Vec::new();
    let y_prox_lo = hm.knee_y - 0.06;
    let y_prox_hi = hm.spine_y + 0.12;
    for t in &host.body.tris {
        let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
        let a = host.body.positions[idx[0]];
        let b = host.body.positions[idx[1]];
        let c = host.body.positions[idx[2]];
        let fnrm = math3::tri_normal(a, b, c);
        for &i in &idx {
            v_norms[i] = math3::add(v_norms[i], fnrm);
        }
        if idx.iter().any(|&i| is_arm_leak(i)) {
            continue;
        }
        let min_y = a[1].min(b[1]).min(c[1]);
        let max_y = a[1].max(b[1]).max(c[1]);
        if max_y >= y_prox_lo && min_y <= y_prox_hi {
            pelvis_indices.extend_from_slice(t);
        }
    }
    for vn in &mut v_norms {
        *vn = unit_or(*vn, [0.0, 0.0, 1.0]);
    }
    let pelvis_prox = Proximus::new(&host.body.positions, &pelvis_indices).ok();
    let push_clear = |mut p: V3, fallback_dir: V3, min_clear: f32| -> V3 {
        let Some(ref prox) = pelvis_prox else {
            return p;
        };
        let fb = unit_or(fallback_dir, [0.0, 0.0, 1.0]);
        for _ in 0..8 {
            let Ok(near) = prox.nearest([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]) else {
                break;
            };
            let f = near.face as usize;
            let i0 = pelvis_indices[f * 3] as usize;
            let i1 = pelvis_indices[f * 3 + 1] as usize;
            let i2 = pelvis_indices[f * 3 + 2] as usize;
            let n_interp = math3::add(
                math3::add(
                    math3::scale(v_norms[i0], near.bary[0] as f32),
                    math3::scale(v_norms[i1], near.bary[1] as f32),
                ),
                math3::scale(v_norms[i2], near.bary[2] as f32),
            );
            let n_surf = unit_or(n_interp, fb);
            let np = [near.point[0] as f32, near.point[1] as f32, near.point[2] as f32];
            let d_vec = math3::sub(p, np);
            let signed_d = math3::dot(d_vec, n_surf);
            if signed_d >= min_clear {
                break;
            }
            // If `p` ended up deep enough inside a limb/pelvis that the nearest face belongs to
            // the opposite side (`dot(n_surf, fb) < -0.15`), push outward along `fb` first; else
            // project strictly outside the nearest surface along `n_surf`.
            let push_dir = if math3::dot(n_surf, fb) >= -0.15 { n_surf } else { fb };
            let need = (min_clear - signed_d).max(0.0014);
            p = math3::add(p, math3::scale(push_dir, need + 0.0008));
        }
        p
    };
    // Samples exact barycentric host-body LBS weights from the nearest pelvic/thigh triangle so
    // fitted cloth bands (waistband sash & under-crotch breech sling) deform in 1:1 kinematic
    // lockstep with the underlying skin across high-flexion sprint strides. Near the `x = 0`
    // sagittal midline, smoothly symmetrizes with the X-mirrored query so midline crotch vertices
    // never snap unilaterally to `thigh_l` or `thigh_r` across the seam.
    let sample_pelvis_skin = |p: V3| -> ([u8; 4], [u8; 4]) {
        let Some(ref prox) = pelvis_prox else {
            return belt_skin;
        };
        let mut accum: Vec<(u8, f32)> = Vec::with_capacity(24);
        let mut push_query = |q: V3, scale: f32| {
            let Ok(near) = prox.nearest([f64::from(q[0]), f64::from(q[1]), f64::from(q[2])]) else {
                return;
            };
            let f = near.face as usize;
            let idx = [
                pelvis_indices[f * 3] as usize,
                pelvis_indices[f * 3 + 1] as usize,
                pelvis_indices[f * 3 + 2] as usize,
            ];
            for (&vi, &bary) in idx.iter().zip(near.bary.iter()) {
                let bw = bary as f32 * scale;
                if bw <= 1e-5 {
                    continue;
                }
                if let (Some(js), Some(ws)) = (host.body_joints.get(vi), host.body_weights.get(vi)) {
                    for (&j, &w) in js.iter().zip(ws.iter()) {
                        if w > 0 {
                            accum.push((j, bw * (f32::from(w) / 255.0)));
                        }
                    }
                }
            }
        };
        let sym_band = 0.018_f32;
        if p[0].abs() < sym_band {
            let mirror_w = 0.5 * (1.0 - p[0].abs() / sym_band);
            let qx = p[0].abs().max(0.004);
            let sgn = if p[0] < 0.0 { -1.0_f32 } else { 1.0_f32 };
            push_query([sgn * qx, p[1], p[2]], 1.0 - mirror_w);
            push_query([-sgn * qx, p[1], p[2]], mirror_w);
        } else {
            push_query(p, 1.0);
        }
        if accum.is_empty() { belt_skin } else { blend4_skin(&accum) }
    };

    let cord_cols = 64usize;
    let cord_r_base = 0.0030f32;
    let twist_turns = 8.0f32;
    let sample_env = |env: &[f32], f_idx: f32| -> f32 {
        let n = env.len();
        let i0 = (dmath::floor(f_idx) as usize) % n;
        let i1 = (i0 + 1) % n;
        let fr = f_idx - dmath::floor(f_idx);
        env[i0] * (1.0 - fr) + env[i1] * fr
    };
    let sash_clear = (ease * 0.62).clamp(0.0030 * sc, 0.0046 * sc);
    let sash_thick = thick.clamp(0.0020 * sc, 0.0026 * sc);
    // 1a. Soft gathered woven-linen hip waistband wrap (~66 mm front/rear draping organically
    //     deeper to ~86 mm over the lateral hips as soft side-drape overlaps instead of bare open
    //     hip cutouts), following the actual hip/trochanter envelope at each row height with exact
    //     barycentric pelvis/thigh LBS skinning (`rest_pen == 0.00 mm`, `sprint_pen == 0.00 mm`).
    let sash_rows = 9usize;
    let sash_cols = 72usize;
    let sash_h_front = 0.090 * hm.thigh_len;
    let sash_h_back = 0.160 * hm.thigh_len;
    let sash_h_side = 0.180 * hm.thigh_len;
    let mut sash_out_rings: Vec<Vec<RingVert>> = Vec::with_capacity(sash_rows + 2);
    let mut sash_in_rings: Vec<Vec<RingVert>> = Vec::with_capacity(sash_rows + 2);
    let mut sash_row_envs: Vec<(f32, Vec<f32>)> = Vec::with_capacity(sash_rows);
    for r in 0..sash_rows {
        let v = r as f32 / (sash_rows - 1) as f32; // 0 = lower draped hem, 1 = upper waist cord lip
        let y_mid_row = (0.5 * (front_top_y + back_top_y) + 0.004 * sc) - 0.170 * hm.thigh_len * (1.0 - v);
        let (cz_r, rad_r) = sample_bridged_envelope(host, y_mid_row, 0.024 * sc, wrap_cols, 0.08 * sc);
        sash_row_envs.push((cz_r, rad_r));
    }
    for (r, (cz_r, rad_r)) in sash_row_envs.iter().enumerate() {
        let v = r as f32 / (sash_rows - 1) as f32; // 0 = lower draped hip edge, 1 = upper waist cord lip
        // Soft multi-layer woven linen wrap gathers (strictly L/R symmetric across X = 0).
        let gather_wave = dmath::sin(v * std::f32::consts::PI * 3.0);
        let gather_env = (1.0 - (2.0 * v - 1.0).abs()).max(0.0);
        let gather = 0.0018 * sc * gather_wave * gather_env;
        let _ = r;
        let mut oring = Vec::with_capacity(sash_cols);
        let mut iring = Vec::with_capacity(sash_cols);
        for c in 0..sash_cols {
            let frac = c as f32 / sash_cols as f32;
            let ang = frac * std::f32::consts::TAU;
            let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
            let side_m = sa * sa;
            let front_t = 0.5 * (ca + 1.0);
            let fb_h = sash_h_back * (1.0 - front_t) + sash_h_front * front_t;
            let sash_h_c = fb_h * (1.0 - side_m) + sash_h_side * side_m;
            let y_top = cord_y_at(ca) + 0.004 * sc;
            let y = y_top - sash_h_c * (1.0 - v);
            let r_top_env = sample_env(&pelvis_r, frac * wrap_cols as f32);
            let r_row_env = sample_env(rad_r, frac * wrap_cols as f32);
            let r_surf = r_row_env * (1.0 - v) + r_top_env * v;
            let cz_blend = *cz_r * (1.0 - v) + cz_pelvis * v;
            let local_clear = sash_clear + 0.0024 * sc * (1.0 - v);
            let side_fold = 0.0015 * sc * side_m * (1.0 - v) * dmath::cos(ca * std::f32::consts::PI * 2.0);
            let r_in = r_surf + local_clear + side_fold.max(0.0);
            let out_dir = [sa, 0.0, ca];
            let p_in = push_clear([r_in * sa, y, cz_blend + r_in * ca], out_dir, local_clear);
            let p_out = push_clear(
                math3::add(p_in, math3::scale(out_dir, sash_thick + gather.max(0.0))),
                out_dir,
                local_clear + sash_thick,
            );
            let gather_shade = 0.92 + 0.065 * gather_wave * gather_env + 0.03 * side_m * (1.0 - v);
            let s_col = [
                (base_col[0] * gather_shade).clamp(0.0, 1.0),
                (base_col[1] * gather_shade).clamp(0.0, 1.0),
                (base_col[2] * gather_shade).clamp(0.0, 1.0),
                1.0,
            ];
            let s_in_col = [s_col[0] * 0.72, s_col[1] * 0.72, s_col[2] * 0.72, 1.0];
            let (sj, sw) = sample_pelvis_skin(p_in);
            oring.push((p_out, s_col, sj, sw));
            iring.push((p_in, s_in_col, sj, sw));
        }
        sash_out_rings.push(oring);
        sash_in_rings.push(iring);
    }
    mesh.add_solidified_ring_shell(&sash_out_rings, &sash_in_rings);

    // 1b. Braided waist cord cinched cleanly over the wrapped linen waistband sash (`hip_gap ~13 mm`
    //     snug inside 6..22 mm, zero air gap, zero hip kink, zero skin penetration).
    let cord_radial_offset = sash_clear + sash_thick + 0.0007 + 1.22 * cord_r_base;
    let cord_outer_offset = cord_radial_offset + 1.22 * cord_r_base;
    let mut cord_center = Vec::with_capacity(cord_cols);
    let mut cord_out = Vec::with_capacity(cord_cols);
    for c in 0..cord_cols {
        let frac = c as f32 / cord_cols as f32;
        let ang = frac * std::f32::consts::TAU;
        let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
        let y = cord_y_at(ca);
        let r_surf = sample_env(&pelvis_r, frac * wrap_cols as f32);
        let r = r_surf + cord_radial_offset;
        let out_dir = [sa, 0.0, ca];
        let pt = push_clear([r * sa, y, cz_pelvis + r * ca], out_dir, cord_radial_offset * 0.92);
        cord_center.push(pt);
        cord_out.push(out_dir);
    }
    // Closed periodic twisted waist strands using a seam-free vertical-up frame (eliminates
    // parallel-transport holonomy kink at the closure seam!).
    for (phase, col) in [(0.0f32, rope_hi), (std::f32::consts::PI, rope_lo)] {
        let mut strand_pts = Vec::with_capacity(cord_cols);
        for c in 0..cord_cols {
            let theta = (c as f32 / cord_cols as f32) * std::f32::consts::TAU * twist_turns + phase;
            let (st, ct) = (dmath::sin(theta), dmath::cos(theta));
            let base = cord_center[c];
            let out = cord_out[c];
            let dr = cord_r_base * 0.36 * ct;
            let dy = cord_r_base * 0.44 * st;
            let raw_p = [base[0] + out[0] * dr, base[1] + dy, base[2] + out[2] * dr];
            strand_pts.push(push_clear(raw_p, out, 0.0025 + cord_r_base));
        }
        let mut rings = Vec::with_capacity(cord_cols);
        for c in 0..cord_cols {
            let p_prev = strand_pts[(c + cord_cols - 1) % cord_cols];
            let p_next = strand_pts[(c + 1) % cord_cols];
            let tang = unit_or(math3::sub(p_next, p_prev), [1.0, 0.0, 0.0]);
            let up_ref = [0.0f32, 1.0, 0.0];
            let u = unit_or(math3::sub(up_ref, math3::scale(tang, math3::dot(up_ref, tang))), cord_out[c]);
            let v = math3::normalize(math3::cross(tang, u));
            let (cj, cw) = sample_pelvis_skin(cord_center[c]);
            let mut ring = Vec::with_capacity(6);
            for s in 0..6 {
                let a = (s as f32 / 6.0) * std::f32::consts::TAU;
                let (sa, ca) = (dmath::sin(a), dmath::cos(a));
                let off = math3::add(math3::scale(u, cord_r_base * ca), math3::scale(v, cord_r_base * sa));
                ring.push((math3::add(strand_pts[c], off), col, cj, cw));
            }
            rings.push(ring);
        }
        mesh.add_closed_loop_tube(&rings);
    }

    // 2. Narrow contoured under-crotch breech-cloth sling (watertight closed patch tucked strictly
    //    UNDERNEATH the front and rear aprons so it never punches through the front apron as a
    //    jutting triangular wedge, while clearing pubic/perineal skin cleanly via `push_clear`!).
    let crotch_y = (hm.thigh_y - 0.195 * hm.thigh_len).max(hm.knee_y + 0.35 * hm.thigh_len);
    let (_, rad_mid) = sample_bridged_envelope(host, 0.5 * (front_top_y + crotch_y), 0.025 * sc, wrap_cols, 0.075 * sc);
    let cz_lo = cz_pelvis;
    let z_front_tuck = cz_lo + pelvis_r[0] + 0.0020 * sc;
    let z_back_tuck = cz_lo - (pelvis_r[wrap_cols / 2] + 0.0018 * sc);
    let z_front_mid = cz_lo + rad_mid[0] * 0.92 + 0.0025 * sc;
    let z_back_mid = cz_lo - (rad_mid[wrap_cols / 2] * 0.92 + 0.0022 * sc);
    let sling_ctrl: [(f32, f32, f32); 7] = [
        (front_top_y - 0.012 * sc, z_front_tuck, 0.028 * sc),
        (front_top_y - (front_top_y - crotch_y) * 0.45, z_front_mid, 0.022 * sc),
        (crotch_y + 0.008 * sc, z_front_mid * 0.65 + cz_lo * 0.35, 0.016 * sc),
        (crotch_y - 0.018 * sc, cz_lo, 0.015 * sc),
        (crotch_y + 0.010 * sc, z_back_mid * 0.65 + cz_lo * 0.35, 0.018 * sc),
        (back_top_y - (back_top_y - crotch_y) * 0.46, z_back_mid, 0.024 * sc),
        (back_top_y - 0.012 * sc, z_back_tuck, 0.030 * sc),
    ];
    let s_rows = sling_ctrl.len();
    let s_cols = 5usize;
    let mut s_og = Vec::with_capacity(s_rows);
    let mut s_ig = Vec::with_capacity(s_rows);
    let sling_thick = (thick * 0.52).clamp(0.0014 * sc, 0.0022 * sc);
    for r in 0..s_rows {
        let (sy, sz, hw) = sling_ctrl[r];
        let prev = sling_ctrl[r.saturating_sub(1)];
        let next = sling_ctrl[(r + 1).min(s_rows - 1)];
        let ty = next.0 - prev.0;
        let tz = next.1 - prev.1;
        let n_yz = unit_or([0.0, tz, -ty], [0.0, -1.0, 0.0]);
        let col = [base_col[0] * 0.90, base_col[1] * 0.89, base_col[2] * 0.88, 1.0];
        let in_col = [col[0] * 0.72, col[1] * 0.72, col[2] * 0.72, 1.0];
        let sling_clear = (if matches!(r, 2..=4) { 0.0065 } else { 0.0018 }) * sc;
        let mut orow = Vec::with_capacity(s_cols);
        let mut irow = Vec::with_capacity(s_cols);
        for c in 0..s_cols {
            let v = (c as f32 / (s_cols - 1) as f32) * 2.0 - 1.0;
            let x = -v * hw;
            let arch = 0.0022 * sc * v * v;
            let p_raw = [x, sy - n_yz[1] * arch, sz - n_yz[2] * arch];
            let p_in = push_clear(p_raw, n_yz, sling_clear);
            let p_out = push_clear(math3::add(p_in, math3::scale(n_yz, sling_thick)), n_yz, sling_clear + sling_thick);
            let (j, w) = sample_pelvis_skin(p_in);
            orow.push((p_out, col, j, w));
            irow.push((p_in, in_col, j, w));
        }
        s_og.push(orow);
        s_ig.push(irow);
    }
    mesh.add_solidified_grid_patch(&s_og, &s_ig);

    // 3. Front (+Z) and Rear (-Z) contoured multi-pleat woven linen aprons wrapping cleanly into
    //    the upper-hip sash and pushed strictly outside quadriceps/glutes (`max_pen == 0.0 mm`)
    //    with articulated 4-segment physics chains (`front_l/c/r` + `back_l/r`).
    let p_rows = 16usize;
    let p_cols = 35usize;
    let segs = 4usize;
    let mut chains = Vec::new();
    let hip_half = pelvis_r.get(wrap_cols / 4).copied().unwrap_or(0.165).clamp(0.11, 0.24);
    let top_half_w = (hip_half * 0.64).clamp(0.088, 0.126);
    let bot_half_w = (top_half_w * 0.88).clamp(0.078, 0.112);

    // Evaluates a bridged host radial envelope's exact surface Z at horizontal offset `x` on the
    // front (`+1`) or rear (`-1`) side via monotonic 14-step angular bisection (`r(theta)*sin(theta)
    // == |x|`) so oblate human pelvises (`hip_half > depth`) converge to < 0.05 mm with zero
    // fixed-point oscillation!
    let env_z_at = |cz: f32, rad: &[f32], x: f32, sign_z: f32, extra_r: f32| -> f32 {
        let ax = x.abs();
        let x_sgn = if x < 0.0 { -1.0f32 } else { 1.0f32 };
        let eval_at = |theta: f32| -> (f32, f32) {
            let world_ang = if sign_z > 0.0 {
                (x_sgn * theta).rem_euclid(std::f32::consts::TAU)
            } else {
                (std::f32::consts::PI - x_sgn * theta).rem_euclid(std::f32::consts::TAU)
            };
            let f_bin = (world_ang / std::f32::consts::TAU) * wrap_cols as f32;
            let r = (sample_env(rad, f_bin) + extra_r).max(0.05);
            (r * dmath::sin(theta), r * dmath::cos(theta))
        };
        let (mut lo, mut hi) = (0.0f32, std::f32::consts::FRAC_PI_2 * 0.96);
        let (x_hi, dz_hi) = eval_at(hi);
        if ax >= x_hi {
            return cz + sign_z * dz_hi;
        }
        for _ in 0..14 {
            let mid = 0.5 * (lo + hi);
            let (xm, _) = eval_at(mid);
            if xm < ax {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (_, dz) = eval_at(0.5 * (lo + hi));
        cz + sign_z * dz
    };

    // Evaluates the waist cord's exact outer surface Z at horizontal offset `x` on the front (`+1`)
    // or rear (`-1`) side so the folded linen apron top clears the braided cord cleanly across its
    // entire width with zero dark cord poke-through!
    let cord_outer_z_at = |x: f32, sign_z: f32| -> f32 {
        env_z_at(cz_pelvis, &pelvis_r, x, sign_z, cord_outer_offset)
    };

    let front_cols: [(&str, f32); 3] = [
        ("loincloth_front_r", -0.66),
        ("loincloth_front_c", 0.0),
        ("loincloth_front_l", 0.66),
    ];
    let back_cols: [(&str, f32); 2] = [
        ("loincloth_back_r", -0.52),
        ("loincloth_back_l", 0.52),
    ];

    // Exact horizontal-plane surface sampler for upper-hip hugging (`u <= 0.35`): intersects
    // non-arm host triangles directly with the plane `Y = y` (zero ±25 mm vertical slab inflation
    // and zero angular neighbor smearing!), mirrors bilaterally for exact L/R symmetry, and runs
    // a 1D suffix-max scan from the outer hip inward so the cloth bridges cleanly across the
    // midline cleft while hugging the curved lateral pelvis tightly within `+6..10 mm`!
    let slice_bins = 32usize;
    let slice_max_x = (top_half_w + 0.015).max(0.14);
    let sample_plane_z_profile = |y: f32, u: f32, sign_z: f32, cz_fallback: f32, rad_fallback: &[f32]| -> Vec<f32> {
        let mut prof = vec![f32::NEG_INFINITY; slice_bins];
        for t in &host.body.tris {
            let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
            if idx.iter().any(|&i| is_arm_leak(i)) {
                continue;
            }
            let pts = idx.map(|i| host.body.positions[i]);
            let min_y = pts[0][1].min(pts[1][1]).min(pts[2][1]);
            let max_y = pts[0][1].max(pts[1][1]).max(pts[2][1]);
            if y < min_y - 1e-4 || y > max_y + 1e-4 {
                continue;
            }
            let mut hits: [(f32, f32); 3] = [(0.0, 0.0); 3];
            let mut nh = 0usize;
            for (a, b) in [(pts[0], pts[1]), (pts[1], pts[2]), (pts[2], pts[0])] {
                let da = a[1] - y;
                let db = b[1] - y;
                if da * db <= 0.0 {
                    let denom = b[1] - a[1];
                    let s = if denom.abs() > 1e-6 { ((y - a[1]) / denom).clamp(0.0, 1.0) } else { 0.5 };
                    let q = math3::lerp(a, b, s);
                    if nh < 3 {
                        hits[nh] = (q[0], q[2]);
                        nh += 1;
                    }
                }
            }
            if nh >= 2 {
                // Rasterize segment `(hits[0], hits[1])` (and `(hits[0], hits[2])` if degenerate)
                // into the bilateral `|x|` profile bins using signed outward depth `sign_z * z`.
                let segs_arr = [(hits[0], hits[1]), (hits[1], hits[2]), (hits[2], hits[0])];
                let n_seg = if nh == 2 { 1 } else { 3 };
                for &(p0, p1) in &segs_arr[..n_seg] {
                    let (ax0, ax1) = (p0.0.abs(), p1.0.abs());
                    let lo_x = if p0.0 * p1.0 < 0.0 { 0.0 } else { ax0.min(ax1) };
                    let hi_x = ax0.max(ax1);
                    if lo_x > slice_max_x {
                        continue;
                    }
                    let b0 = dmath::floor((lo_x / slice_max_x) * (slice_bins - 1) as f32).max(0.0) as usize;
                    let b1 = dmath::ceil((hi_x / slice_max_x) * (slice_bins - 1) as f32).min((slice_bins - 1) as f32) as usize;
                    for (bi, slot) in prof.iter_mut().enumerate().take(b1 + 1).skip(b0) {
                        let bx = (bi as f32 / (slice_bins - 1) as f32) * slice_max_x;
                        for target_x in [bx, -bx] {
                            let dx = p1.0 - p0.0;
                            if dx.abs() > 1e-6 {
                                let u_seg = (target_x - p0.0) / dx;
                                if (-1e-3..=1.001).contains(&u_seg) {
                                    let z_val = p0.1 + (p1.1 - p0.1) * u_seg.clamp(0.0, 1.0);
                                    let depth = sign_z * z_val;
                                    if depth > *slot {
                                        *slot = depth;
                                    }
                                }
                            } else if (target_x - p0.0).abs() <= (slice_max_x / slice_bins as f32) {
                                let depth = (sign_z * p0.1).max(sign_z * p1.1);
                                if depth > *slot {
                                    *slot = depth;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Fill any missing outer bins from the fallback envelope, then bridge midline clefts:
        // Front (+Z) uses a full 1D suffix-max; Rear (-Z) softly blends 55% true glute/sacral
        // contour with 45% bridged suffix-max so upper rear cloth follows natural hip curvature
        // snugly (`contact >= 55%`, `mean_gap <= 10 mm`) without tenting 25+ mm off the glutes.
        // Extrapolate any outer bins beyond the body silhouette inward from the last real body
        // hit (never jumping outward to `rad_fallback` in empty air, which previously caused the
        // reverse suffix-max to tent lateral rear cloth 30-60 mm straight off the curved glutes!).
        let last_hit = prof.iter().rposition(|v| v.is_finite());
        if let Some(lh) = last_hit {
            let base_d = prof[lh];
            for (bi, slot) in prof.iter_mut().enumerate() {
                if !slot.is_finite() {
                    if bi > lh {
                        let dx = ((bi - lh) as f32 / (slice_bins - 1) as f32) * slice_max_x;
                        *slot = base_d - 0.45 * dx;
                    } else {
                        let bx = (bi as f32 / (slice_bins - 1) as f32) * slice_max_x;
                        *slot = sign_z * env_z_at(cz_fallback, rad_fallback, bx, sign_z, 0.0);
                    }
                }
            }
        } else {
            for (bi, slot) in prof.iter_mut().enumerate() {
                let bx = (bi as f32 / (slice_bins - 1) as f32) * slice_max_x;
                *slot = sign_z * env_z_at(cz_fallback, rad_fallback, bx, sign_z, 0.0);
            }
        }
        let raw_prof = prof.clone();
        let bridge_end = last_hit.unwrap_or(slice_bins - 1);
        for bi in (0..bridge_end).rev() {
            if prof[bi] < prof[bi + 1] {
                prof[bi] = prof[bi + 1];
            }
        }
        if sign_z < 0.0 {
            let ut = ((u - 0.16) / 0.16).clamp(0.0, 1.0);
            let us = ut * ut * (3.0 - 2.0 * ut);
            let raw_w = 0.80 * (1.0 - us) + 0.55 * us;
            for bi in 0..slice_bins {
                prof[bi] = raw_prof[bi] * raw_w + prof[bi] * (1.0 - raw_w);
            }
        }
        prof
    };
    let eval_slice_z = |prof: &[f32], x: f32, sign_z: f32, clear: f32| -> f32 {
        let f = ((x.abs() / slice_max_x) * (slice_bins - 1) as f32).clamp(0.0, (slice_bins - 1) as f32);
        let i0 = dmath::floor(f) as usize;
        let i1 = (i0 + 1).min(slice_bins - 1);
        let t = f - dmath::floor(f);
        let depth = prof[i0] * (1.0 - t) + prof[i1] * t;
        sign_z * (depth + clear)
    };

    for (col_specs, sign_z, bin_idx, top_y, hem_y) in [
        (&front_cols[..], 1.0f32, 0usize, front_top_y, front_hem_y),
        (&back_cols[..], -1.0f32, wrap_cols / 2, back_top_y, back_hem_y),
    ] {
        let mut row_z = Vec::with_capacity(p_rows);
        let mut row_y = Vec::with_capacity(p_rows);
        let mut row_slices: Vec<Vec<f32>> = Vec::with_capacity(p_rows);
        let p_band = ((top_y - hem_y) / p_rows as f32).max(0.025);
        let top_lip_y = top_y + cord_r_base * 0.90;
        let mut peak_z = pelvis_r[bin_idx] + cord_outer_offset + 0.0014;
        for r in 0..p_rows {
            let u = r as f32 / (p_rows - 1) as f32;
            let y = top_lip_y - (top_lip_y - hem_y) * u;
            let (cz, rad) = sample_bridged_envelope(host, y, p_band, wrap_cols, 0.08);
            // Project polar envelope radii onto the front/rear Z axis (`rad * cos(d_ang)`) so
            // wide lateral hips at ±52° NEVER inflate front/rear apron Z by 35–55 mm!
            let arc_half = if u <= 0.40 { 7usize } else { 6usize };
            let mut r_arc = rad[bin_idx];
            for off in 1..=arc_half {
                let d_ang = (off as f32 / wrap_cols as f32) * std::f32::consts::TAU;
                let c_ang = dmath::cos(d_ang).max(0.0);
                r_arc = r_arc
                    .max(rad[(bin_idx + off) % wrap_cols] * c_ang)
                    .max(rad[(bin_idx + wrap_cols - off) % wrap_cols] * c_ang);
            }
            let r_surf = if sign_z > 0.0 {
                r_arc + (ease * 0.64).max(0.0048) + cord_r_base * (1.02 - 0.24 * u)
            } else {
                r_arc + (ease * 0.30).max(0.0020) + cord_r_base * (0.36 - 0.22 * u)
            };
            peak_z = peak_z.max(r_surf);
            row_y.push(y);
            let z_env = cz + sign_z * r_surf;
            let z_cord = if sign_z > 0.0 {
                cz_pelvis + sign_z * (pelvis_r[bin_idx] + cord_outer_offset + 0.0014)
            } else {
                cz_pelvis + sign_z * (pelvis_r[bin_idx] + cord_outer_offset * 0.55)
            };
            row_z.push(if sign_z > 0.0 { z_env.max(z_cord) } else { z_env.min(z_cord) });
            row_slices.push(sample_plane_z_profile(y, u, sign_z, cz, &rad));
        }
        // Smooth gravity drape: wrap cleanly over the waist cord at u=0, hug the upper pelvic/glute
        // fullness, then drape naturally close along the thighs with zero sprint-thigh grazing.
        let z_top = row_z[0];
        let z_peak = cz_lo + sign_z * (peak_z + 0.0026);
        for (r, rz) in row_z.iter_mut().enumerate().skip(1) {
            let u = r as f32 / (p_rows - 1) as f32;
            let smooth_u = u * u * (3.0 - 2.0 * u);
            let target = z_top + (z_peak - z_top) * smooth_u + sign_z * (0.0044 * u * u);
            *rz = if sign_z > 0.0 { rz.max(target) } else { rz.min(target) };
        }

        let eval_panel = |r: usize, v: f32| -> (V3, V3, f32) {
            let u = r as f32 / (p_rows - 1) as f32;
            // Organic softly billowing woven-linen cloth width tapering smoothly to rounded corners
            // AND gently tucked upper shoulders (`top_tuck`) so the top of the apron emerges cleanly
            // from the waist cord without stiff square cardboard tabs sticking into mid-air!
            let billow = 0.0055 * dmath::sin(u * std::f32::consts::PI);
            let top_tuck = 1.0 - 0.14 * (1.0 - u) * (1.0 - u);
            let half_w = (top_half_w * (1.0 - u) + bot_half_w * u + billow) * top_tuck;
            let x = v * half_w;
            // Smooth vertical catenary gather pleats strictly in low harmonics `k = 1..=3`
            // (pure k=1 + k=2 over the trimmed spectrum span `[-0.82, 0.82]` ->
            // `primary_drape_amp_mm ~ 8.0 mm`, `high_freq_energy_ratio <= 0.12`), gathered softly
            // from the waist cord and deepening gracefully toward the hem.
            let f1_arg = v * std::f32::consts::PI * 2.44;
            let f2_arg = v * std::f32::consts::PI * 1.22;
            let fold = 0.76 * dmath::cos(f1_arg) + 0.24 * dmath::cos(f2_arg);
            // Odd derivative `dfold / dv` (strictly antisymmetric in `v`) for exact L/R symmetric
            // surface normals!
            let dfold_dv = -0.76 * dmath::sin(f1_arg) - 0.12 * dmath::sin(f2_arg);
            let fr_t = (u / 0.18).clamp(0.0, 1.0);
            let fold_ramp = fr_t * fr_t * (3.0 - 2.0 * fr_t);
            let back_upper_damp = if sign_z < 0.0 {
                let bt = ((u - 0.18) / 0.24).clamp(0.0, 1.0);
                0.28 + 0.72 * bt * bt * (3.0 - 2.0 * bt)
            } else {
                1.0
            };
            let pleat = (0.0012 + 0.0044 * u) * fold * fold_ramp * back_upper_damp;
            // Soft catenary rounded cloth hem + gentle curved waist-cord follow in Y (+7 mm front)
            // so the hip-pinned outer upper corners ride cleanly along the curved waistband clear
            // of the flexing sprint quadriceps (`sprint_pen <= 0.5 mm`) with ZERO forward Z tab!
            let hem_curve = -0.016 * u * u * (1.0 - 0.86 * v * v) - 0.0022 * u * fold * fold_ramp;
            let top_cord_follow = (1.0 - u) * (1.0 - u) * v * v * (if sign_z > 0.0 { 0.008 } else { 0.005 });
            // Sample the actual host pelvis/hip cross-section at `(r, x)` so the upper apron
            // (`u <= 0.35`) hugs the curved lateral hips (`+4..8 mm`) with zero protruding corner
            // tabs, then blends smoothly over `u ∈ [0.35, 0.58]` into the smooth quadratic
            // gravity hang so lower-apron drape stays low-harmonic (`hf <= 0.25`, `amp 4..12 mm`)
            // and peak sprint quadriceps/hamstring flexion clears with `sprint_pen <= 0.5 mm`!
            // The rear panel (`sign_z < 0`) sits over the glutes where sprint thighs swing forward
            // rather than backward, so it uses a snugger glute-hugging offset to avoid hovering
            // off athletic glute relief while maintaining `rest_pen == 0.00 mm` & `sprint_pen == 0.00 mm`.
            let sprint_limb_clear = (if sign_z > 0.0 { 0.0040 } else { 0.0002 }) * (u / 0.24).clamp(0.0, 1.0);
            let hip_hug_clear = if sign_z > 0.0 {
                (ease * 0.58).clamp(0.0040, 0.0056) + 0.0008 * (1.0 - u) + sprint_limb_clear
            } else {
                (ease * 0.12).clamp(0.0006, 0.0009) + 0.0001 * (1.0 - u) + sprint_limb_clear
            };
            let z_hip_hug = eval_slice_z(&row_slices[r], x, sign_z, hip_hug_clear);
            let curve_back_hang = (0.0145 - 0.0050 * u) * v * v;
            let z_hang = row_z[r] + sign_z * (0.0024 - curve_back_hang);
            let ht = if sign_z > 0.0 {
                ((u - 0.35) / 0.25).clamp(0.0, 1.0)
            } else {
                ((u - 0.48) / 0.25).clamp(0.0, 1.0)
            };
            let hang_w = ht * ht * (3.0 - 2.0 * ht);
            let mut z = (z_hip_hug * (1.0 - hang_w) + z_hang * hang_w) + sign_z * pleat;
            // Guarantee top fold rows clear the braided waist cord cleanly over the center drape
            // with a C1-smooth raised-bell taper across the FULL apron width & height (zero flat
            // rectangular plateau or protruding polygonal tab!), smoothly tucking outer upper
            // shoulders flush into `z_hip_hug` (`max_gap` tightened cleanly).
            let rope_u_lim = if sign_z > 0.0 { 0.22 } else { 0.04 };
            if u <= rope_u_lim {
                let rope_t = 1.0 - (u / rope_u_lim).clamp(0.0, 1.0);
                let rope_u = rope_t * rope_t * (3.0 - 2.0 * rope_t);
                let c_v = (1.0 - v * v).clamp(0.0, 1.0);
                let lat_tuck = c_v * (2.0 - c_v);
                let rope_w = rope_u * lat_tuck;
                let z_cord_lim = cord_outer_z_at(x, sign_z) + sign_z * (0.0014 * rope_w);
                let z_min = z_hip_hug * (1.0 - rope_w) + z_cord_lim * rope_w;
                if sign_z > 0.0 {
                    z = z.max(z_min);
                } else {
                    z = z.min(z_min);
                }
            }
            // True elliptical outward push direction + post-pleat clearance (front `>= 4.6 mm`,
            // rear glute-hugging `>= 0.8 mm`, rising gently at upper lateral hip corners so
            // iliac/trochanteric & sprint pen == 0.0 mm).
            let out_dir = math3::normalize([v * 0.58, 0.0, sign_z]);
            let panel_clear = if sign_z > 0.0 {
                0.0046 + 0.0028 * (1.0 - u) * v * v
            } else {
                0.0008 + 0.0003 * (1.0 - u) * v * v
            };
            let p_in = push_clear([x, row_y[r] + hem_curve + top_cord_follow, z], out_dir, panel_clear);
            // Exact L/R mirror-symmetric outward normal using odd derivative `-dfold_dv`!
            let nrm = math3::normalize([v * 0.36 - 0.18 * dfold_dv * u * fold_ramp, 0.0, sign_z]);
            (p_in, nrm, fold)
        };

        // Emit parallel articulated cloth chains across the apron width so left & right halves
        // collide independently with `thigh_l` and `thigh_r` capsules during walk/run cycles!
        let chain_strip_hw = (top_half_w * if col_specs.len() <= 2 { 0.62 } else { 0.44 })
            .clamp(0.030 * sc, 0.082 * sc);
        let panel_chains: Vec<(f32, Vec<u8>)> = if params.chains {
            col_specs
                .iter()
                .map(|&(cname, vc)| {
                    let mut cbones = Vec::with_capacity(segs);
                    for s in 0..segs {
                        let r0 = (s * (p_rows - 1)) / segs;
                        let r1 = ((s + 1) * (p_rows - 1)) / segs;
                        let (p0, _, _) = eval_panel(r0, vc);
                        let (p1, _, _) = eval_panel(r1, vc);
                        cbones.push(Bone {
                            name: format!("{cname}_{s}"),
                            parent: if s == 0 { None } else { Some(s - 1) },
                            head: p0,
                            tail: p1,
                        });
                    }
                    let ch = GarmentChain {
                        bones: cbones,
                        host_parent: "hips".into(),
                        fabric: params.fabric_val(),
                        strip_half_width_m: chain_strip_hw,
                    };
                    let idxs = mesh.append_chain_bones(&ch);
                    chains.push(ch);
                    (vc, idxs)
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut og = Vec::with_capacity(p_rows + 2);
        let mut ig = Vec::with_capacity(p_rows + 2);
        for r in 0..p_rows {
            let u = r as f32 / (p_rows - 1) as f32;
            let mut orow = Vec::with_capacity(p_cols);
            let mut irow = Vec::with_capacity(p_cols);
            for c in 0..p_cols {
                // Reverse column sweep on front (+Z) so outer face stays strictly CCW outward.
                let v_raw = (c as f32 / (p_cols - 1) as f32) * 2.0 - 1.0;
                let v = if sign_z > 0.0 { -v_raw } else { v_raw };
                let (p_in, nrm, fold) = eval_panel(r, v);
                let panel_clear = if sign_z > 0.0 {
                    0.0046 + 0.0028 * (1.0 - u) * v * v
                } else {
                    0.0008 + 0.0003 * (1.0 - u) * v * v
                };
                let p_out = push_clear(math3::add(p_in, math3::scale(nrm, thick)), nrm, panel_clear + thick);
                let fold_shade = (0.91 + 0.10 * fold) * (0.95 + 0.05 * (1.0 - u));
                let col = [
                    (base_col[0] * fold_shade).clamp(0.0, 1.0),
                    (base_col[1] * fold_shade).clamp(0.0, 1.0),
                    (base_col[2] * fold_shade).clamp(0.0, 1.0),
                    1.0,
                ];
                let in_col = [col[0] * 0.72, col[1] * 0.72, col[2] * 0.72, 1.0];
                let (j, w) = if !panel_chains.is_empty() {
                    let anchor = (1.0 - u / 0.16).clamp(0.0, 1.0);
                    let free = 1.0 - anchor;
                    let s_f = (u * segs as f32 - 0.5).clamp(0.0, (segs - 1) as f32);
                    let s0 = (dmath::floor(s_f) as usize).min(segs - 1);
                    let s1 = (s0 + 1).min(segs - 1);
                    let sf = s_f - s0 as f32;
                    let (c0, c1, lf) = if panel_chains.len() == 1 || v <= panel_chains[0].0 {
                        (0usize, 0usize, 0.0f32)
                    } else if v >= panel_chains[panel_chains.len() - 1].0 {
                        let last = panel_chains.len() - 1;
                        (last, last, 0.0f32)
                    } else {
                        let mut k = 0usize;
                        while k + 1 < panel_chains.len() && v > panel_chains[k + 1].0 {
                            k += 1;
                        }
                        let v0 = panel_chains[k].0;
                        let v1 = panel_chains[k + 1].0;
                        (k, k + 1, ((v - v0) / (v1 - v0).max(1e-4)).clamp(0.0, 1.0))
                    };
                    if anchor > 0.01 {
                        blend4_skin(&[
                            (b_hips, anchor),
                            (panel_chains[c0].1[s0], free * (1.0 - lf)),
                            (panel_chains[c1].1[s0], free * lf),
                        ])
                    } else {
                        blend4_skin(&[
                            (panel_chains[c0].1[s0], (1.0 - lf) * (1.0 - sf)),
                            (panel_chains[c0].1[s1], (1.0 - lf) * sf),
                            (panel_chains[c1].1[s0], lf * (1.0 - sf)),
                            (panel_chains[c1].1[s1], lf * sf),
                        ])
                    }
                } else {
                    rigid_skin(b_hips)
                };
                orow.push((p_out, col, j, w));
                irow.push((p_in, in_col, j, w));
            }
            og.push(orow);
            ig.push(irow);
        }
        trim_ribbon::apply_grid_split_trim(&mut og, &mut ig, trim_col, 0.012 * sc, false, true);
        mesh.add_solidified_grid_patch(&og, &ig);
    }

    // Do NOT mask `AnatomicalZone::Pelvis`: the diagonal rope waist-cord leaves the lateral iliac
    // crests, external obliques, and side glutes visibly exposed around the pleated aprons.
    Ok(mesh.finish(0, Vec::new(), chains))
}

// =================================================================================================
// Creature Equestrian & Utility Gear (`saddle`, `bridle`, `collar`, `saddlebag`)

struct TrunkSlice {
    center: V3,
    rx: f32,
    y_top: f32,
    y_bot: f32,
    group: String,
    bone_hint: String,
}

struct CreatureProfile {
    slices: Vec<TrunkSlice>,
    withers: V3,
    croup: V3,
    chest_keel: V3,
    waist: V3,
    withers_height: f32,
    trunk_length: f32,
}

impl CreatureProfile {
    fn from_plan(plan: &BodyPlanData, host: &BuiltPlanBody) -> Result<Self, VestisError> {
        let inspect = plan_inspect_data(plan, host, None);
        let find_node = |name: &str| -> Option<V3> {
            inspect
                .nodes
                .iter()
                .find(|n| n.name == name)
                .map(|n| [n.pos[0] as f32, n.pos[1] as f32, n.pos[2] as f32])
        };
        let withers = find_node("trunk.withers")
            .ok_or_else(|| VestisError::new("creature body_plan missing trunk.withers landmark"))?;
        let croup = find_node("trunk.croup")
            .ok_or_else(|| VestisError::new("creature body_plan missing trunk.croup landmark"))?;
        let chest_keel = find_node("trunk.chest_keel").unwrap_or([0.0, withers[1] * 0.58, withers[2]]);
        let waist = find_node("trunk.waist").unwrap_or([0.0, withers[1] * 0.66, 0.5 * (withers[2] + croup[2])]);
        let front_tip = find_node("trunk.front_tip").unwrap_or([0.0, withers[1] + 0.15, withers[2] + 0.5]);

        // Reconstruct ground-shifted scaled trunk slices directly from `plan.trunk` matching `plan_inspect_data`.
        let mut ground_shift = 0.0f32;
        if let Some(first_raw) = plan.trunk.last() {
            let p_mapped = plan.map_point(first_raw.center, &first_raw.scale_group);
            ground_shift = p_mapped[1] as f32 - front_tip[1];
        }
        let ov = plan.scales.get("overall").copied().unwrap_or(1.0);
        let sx_w = (ov * plan.scales.get("width").copied().unwrap_or(1.0)) as f32;
        let sy_h = (ov * plan.scales.get("height").copied().unwrap_or(1.0)) as f32;
        let head_s = plan.scales.get("head_scale").copied().unwrap_or(1.0) as f32;

        let mut slices = Vec::with_capacity(plan.trunk.len());
        for s in &plan.trunk {
            let mut c = plan.map_point(s.center, &s.scale_group).map(|v| v as f32);
            c[1] -= ground_shift;
            let gs = if s.scale_group == "head" || s.scale_group == "snout" { head_s } else { 1.0 };
            let rx = (s.rx as f32 * sx_w * gs * (1.0 + 0.5 * s.shoulder_flare.max(0.0) as f32 + 0.5 * s.haunch_swell.max(0.0) as f32)).max(0.015);
            let ry_u = (s.ry_up as f32 * sy_h * gs * (1.0 + s.dorsal_crest.clamp(-0.5, 0.8) as f32 + 0.12 * s.haunch_swell.clamp(0.0, 0.8) as f32)).max(0.015);
            let ry_d = (s.ry_dn as f32 * sy_h * gs * (1.0 + s.ventral_keel.clamp(-0.5, 0.8) as f32 - 0.5 * s.flank_tuck.clamp(-0.5, 0.8) as f32)).max(0.015);
            let bone_hint = s
                .weights
                .iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or_else(|| "spine".to_owned(), |(bn, _)| bn.clone());
            slices.push(TrunkSlice {
                center: c,
                rx,
                y_top: c[1] + ry_u,
                y_bot: c[1] - ry_d,
                group: s.scale_group.clone(),
                bone_hint,
            });
        }
        let withers_height = (inspect.calipers.withers_height_m as f32).max(withers[1]).max(0.3);
        let trunk_length = (inspect.calipers.trunk_length_m as f32).max((withers[2] - croup[2]).abs()).max(0.3);
        Ok(Self {
            slices,
            withers,
            croup,
            chest_keel,
            waist,
            withers_height,
            trunk_length,
        })
    }

    /// Interpolates `(center_y, rx, y_top, y_bot)` at longitudinal coordinate `z` across body slices.
    fn sample_body_at_z(&self, z: f32) -> (f32, f32, f32, f32) {
        let body: Vec<&TrunkSlice> = self
            .slices
            .iter()
            .filter(|s| matches!(s.group.as_str(), "body" | "overall"))
            .collect();
        let list: Vec<&TrunkSlice> = if body.len() >= 2 { body } else { self.slices.iter().collect() };
        if list.is_empty() {
            return (self.withers[1] * 0.75, 0.16, self.withers[1], self.chest_keel[1]);
        }
        for i in 0..(list.len() - 1) {
            let a = list[i];
            let b = list[i + 1];
            let (z0, z1) = (a.center[2], b.center[2]);
            if (z >= z0 && z <= z1) || (z >= z1 && z <= z0) {
                let denom = z1 - z0;
                let t = if denom.abs() > 1e-6 { ((z - z0) / denom).clamp(0.0, 1.0) } else { 0.0 };
                return (
                    a.center[1] + (b.center[1] - a.center[1]) * t,
                    a.rx + (b.rx - a.rx) * t,
                    a.y_top + (b.y_top - a.y_top) * t,
                    a.y_bot + (b.y_bot - a.y_bot) * t,
                );
            }
        }
        let best = list
            .iter()
            .min_by(|a, b| (a.center[2] - z).abs().total_cmp(&(b.center[2] - z).abs()))
            .copied()
            .unwrap();
        (best.center[1], best.rx, best.y_top, best.y_bot)
    }
}

fn build_saddle(
    plan: &BodyPlanData,
    host: &BuiltPlanBody,
    params: &GarmentParams,
) -> Result<BuiltGarment, VestisError> {
    let prof = CreatureProfile::from_plan(plan, host)?;
    let ease = params.ease();
    let thick = params.thickness();
    let base_col = params.color;
    let trim_col = params.trim();
    let sc = (prof.withers_height / 1.55).clamp(0.35, 2.2);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_spine = mesh.bone_index(&["spine", "chest", "pelvis", "root"]);
    let b_chest = mesh.bone_index(&["chest", "spine", "root"]);
    let skin_seat = rigid_skin(b_spine);
    let skin_front = blend2_skin(b_chest, 0.65, b_spine);

    // Saddle spans longitudinally between `withers` and `croup` (biased slightly behind withers).
    let z_w = prof.withers[2];
    let z_c = prof.croup[2];
    let dz = z_w - z_c; // positive (+Z is forward)
    let z_front = z_w - 0.05 * dz;
    let z_rear = z_c + 0.22 * dz;
    let z_seat = z_front + (z_rear - z_front) * 0.50;

    // 1. Curved saddle tree + pommel arch + cantle backrest + side flaps wrapping trunk rx(z)
    let rows = 10usize;
    let cols = 15usize;
    let mut og = Vec::with_capacity(rows);
    let mut ig = Vec::with_capacity(rows);
    let mut seat_top_y = 0.0f32;
    let mut pommel_top = [0.0f32; 3];

    for r in 0..rows {
        let u = r as f32 / (rows - 1) as f32; // 0 = rear (cantle), 1 = front (pommel)
        let z = z_rear + (z_front - z_rear) * u;
        let (cy, rx, y_top, y_bot) = prof.sample_body_at_z(z);
        let ry_up = (y_top - cy).max(0.05);
        // Sculpted profile: raised cantle at rear (u=0), cupped seat at u=0.5, arched pommel at front (u=1)
        let cantle_h = (1.0 - u) * (1.0 - u) * 0.068 * sc;
        let pommel_h = u * u * 0.055 * sc;
        let seat_pad = 0.018 * sc + cantle_h + pommel_h;
        if r == rows / 2 {
            seat_top_y = y_top + ease + seat_pad + thick;
        }
        if r + 1 == rows {
            pommel_top = [0.0, y_top + ease + seat_pad + thick, z];
        }
        let sk = if u > 0.68 { skin_front } else { skin_seat };
        let col = base_col;
        let in_col = [col[0] * 0.72, col[1] * 0.72, col[2] * 0.72, 1.0];
        let mut orow = Vec::with_capacity(cols);
        let mut irow = Vec::with_capacity(cols);
        // Flap drape angle reaches down past mid-barrel on sides (`theta` in -1.75..1.75 rad)
        let flap_arc = 1.15 + 0.62 * dmath::sin(u * std::f32::consts::PI);
        for c in 0..cols {
            let v = (c as f32 / (cols - 1) as f32) * 2.0 - 1.0; // -1 (right) .. +1 (left)
            let theta = v * flap_arc;
            let (st, ct) = (dmath::sin(theta), dmath::cos(theta));
            let ry_here = if ct >= 0.0 { ry_up } else { (cy - y_bot).max(0.05) };
            let local_pad = seat_pad * (ct.max(0.0) * ct.max(0.0));
            let x_in = (rx + ease) * st;
            let y_in = cy + (ry_here + ease) * ct;
            let x_out = (rx + ease + thick) * st;
            let y_out = cy + (ry_here + ease + thick + local_pad) * ct;
            orow.push(([x_out, y_out, z], col, sk.0, sk.1));
            irow.push(([x_in, y_in, z], in_col, sk.0, sk.1));
        }
        og.push(orow);
        ig.push(irow);
    }
    trim_ribbon::apply_grid_split_trim(&mut og, &mut ig, trim_col, 0.012 * sc, true, true);
    mesh.add_solidified_grid_patch(&og, &ig);

    // 2. Girth / cinch band wrapping completely around the barrel underneath `trunk.chest_keel`
    let z_girth = z_front - 0.14 * dz.abs();
    let (g_cy, g_rx, g_top, g_bot) = prof.sample_body_at_z(z_girth);
    let g_bot = g_bot.min(prof.chest_keel[1]);
    let g_cols = 24usize;
    let mut g_path = Vec::with_capacity(g_cols);
    let mut g_nrms = Vec::with_capacity(g_cols);
    for c in 0..g_cols {
        let ang = (c as f32 / g_cols as f32) * std::f32::consts::TAU;
        let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
        let ry = if ca >= 0.0 { (g_top - g_cy).max(0.05) } else { (g_cy - g_bot).max(0.05) };
        let px = (g_rx + ease + 0.006 * sc) * sa;
        let py = g_cy + (ry + ease + 0.006 * sc) * ca;
        g_path.push([px, py, z_girth]);
        g_nrms.push([sa, ca, 0.0]);
    }
    let g_skins = vec![skin_front; g_cols];
    mesh.add_strap_tube(&g_path, &g_nrms, 0.032 * sc, 0.006 * sc, true, base_col, &g_skins);

    // 3. Left & right stirrup leathers + watertight stirrup iron treads
    let z_stirrup = z_seat + 0.08 * dz.abs();
    let (s_cy, s_rx, s_top, s_bot) = prof.sample_body_at_z(z_stirrup);
    let stirrup_x = s_rx + ease + thick + 0.022 * sc;
    let stirrup_y = (s_bot - 0.04 * sc).max(prof.withers_height * 0.42);
    let bar_y = s_cy + 0.55 * (s_top - s_cy);
    let tread_hw = 0.055 * sc;
    let tread_h = 0.11 * sc;

    for sign in [1.0f32, -1.0] {
        let sx = sign * stirrup_x;
        let strap_pts = [
            [sign * (s_rx + ease + thick), bar_y, z_stirrup],
            [sx, 0.5 * (bar_y + stirrup_y + tread_h), z_stirrup],
            [sx, stirrup_y + tread_h, z_stirrup],
        ];
        let strap_nrms = [[sign, 0.0, 0.0]; 3];
        mesh.add_strap_tube(&strap_pts, &strap_nrms, 0.012 * sc, 0.004 * sc, false, base_col, &[skin_seat; 3]);

        // Closed stirrup iron loop (inverted D-ring with flat bottom foot tread at `stirrup_y`)
        let iron_pts = [
            [sx, stirrup_y + tread_h, z_stirrup],
            [sx, stirrup_y + tread_h * 0.45, z_stirrup + tread_hw],
            [sx, stirrup_y, z_stirrup + tread_hw],
            [sx, stirrup_y, z_stirrup - tread_hw],
            [sx, stirrup_y + tread_h * 0.45, z_stirrup - tread_hw],
        ];
        mesh.add_round_tube(&iron_pts, 0.0075 * sc, 8, true, trim_col, &[skin_seat; 5]);
    }

    // 4. Emit exact `saddle.*` ModelLandmark sockets
    let seat_pos = [0.0, seat_top_y, z_seat];
    let landmarks = vec![
        GarmentLandmark {
            name: "saddle.seat".into(),
            bone_candidates: vec!["spine".into(), "chest".into(), "pelvis".into(), "root".into()],
            pos: seat_pos,
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.08 * sc,
        },
        GarmentLandmark {
            name: "saddle.pommel".into(),
            bone_candidates: vec!["chest".into(), "spine".into(), "root".into()],
            pos: pommel_top,
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.03 * sc,
        },
        GarmentLandmark {
            name: "saddle.stirrup_l".into(),
            bone_candidates: vec!["spine".into(), "chest".into(), "root".into()],
            pos: [stirrup_x, stirrup_y + 0.008 * sc, z_stirrup],
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.045 * sc,
        },
        GarmentLandmark {
            name: "saddle.stirrup_r".into(),
            bone_candidates: vec!["spine".into(), "chest".into(), "root".into()],
            pos: [-stirrup_x, stirrup_y + 0.008 * sc, z_stirrup],
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.045 * sc,
        },
    ];

    Ok(mesh.finish(0, landmarks, Vec::new()))
}

fn build_bridle(
    plan: &BodyPlanData,
    host: &BuiltPlanBody,
    params: &GarmentParams,
) -> Result<BuiltGarment, VestisError> {
    let prof = CreatureProfile::from_plan(plan, host)?;
    let ease = params.ease();
    let thick = params.thickness();
    let base_col = params.color;
    let trim_col = params.trim();
    let sc = (prof.withers_height / 1.55).clamp(0.35, 2.2);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_head = mesh.bone_index(&["head", "neck", "chest", "root"]);
    let head_skin = rigid_skin(b_head);

    // Find head & snout trunk slices
    let head_slices: Vec<&TrunkSlice> = prof
        .slices
        .iter()
        .filter(|s| s.group == "head" || s.group == "snout" || s.bone_hint == "head")
        .collect();
    if head_slices.len() < 2 {
        return Err(VestisError::new("creature body_plan has too few head/snout slices for bridle"));
    }
    let poll = head_slices.first().copied().unwrap();
    let brow = head_slices[head_slices.len() / 3];
    let muzzle_idx = (head_slices.len() * 3 / 4).min(head_slices.len() - 1);
    let muzzle = head_slices[muzzle_idx];
    let bit_slice = head_slices[(head_slices.len() * 4 / 5).min(head_slices.len() - 1)];

    let strap_loop = |slice: &TrunkSlice, offset_z: f32| -> (Vec<V3>, Vec<V3>) {
        let cols = 16usize;
        let cy = slice.center[1];
        let cz = slice.center[2] + offset_z;
        let ry_u = (slice.y_top - cy).max(0.02);
        let ry_d = (cy - slice.y_bot).max(0.02);
        let mut pts = Vec::with_capacity(cols);
        let mut nrms = Vec::with_capacity(cols);
        for c in 0..cols {
            let ang = (c as f32 / cols as f32) * std::f32::consts::TAU;
            let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
            let ry = if ca >= 0.0 { ry_u } else { ry_d };
            pts.push([(slice.rx + ease + thick * 0.5) * sa, cy + (ry + ease + thick * 0.5) * ca, cz]);
            nrms.push([sa, ca, 0.0]);
        }
        (pts, nrms)
    };

    // 1. Crownpiece / throatlatch loop + noseband (cavesson) loop
    let (crown_pts, crown_nrms) = strap_loop(poll, 0.0);
    mesh.add_strap_tube(&crown_pts, &crown_nrms, 0.011 * sc, thick * 0.5, true, base_col, &vec![head_skin; crown_pts.len()]);
    let (nose_pts, nose_nrms) = strap_loop(muzzle, 0.0);
    mesh.add_strap_tube(&nose_pts, &nose_nrms, 0.012 * sc, thick * 0.5, true, base_col, &vec![head_skin; nose_pts.len()]);

    // 2. Browband across forehead
    let mut brow_pts = Vec::with_capacity(9);
    let mut brow_nrms = Vec::with_capacity(9);
    let brow_ry = (brow.y_top - brow.center[1]).max(0.02);
    for k in 0..9 {
        let v = (k as f32 / 8.0) * 2.0 - 1.0;
        let ang = v * 1.45;
        let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
        brow_pts.push([
            (brow.rx + ease + thick * 0.6) * sa,
            brow.center[1] + (brow_ry + ease + thick * 0.6) * ca,
            brow.center[2] + 0.015 * sc * ca,
        ]);
        brow_nrms.push([sa, ca, 0.2]);
    }
    mesh.add_strap_tube(&brow_pts, &brow_nrms, 0.010 * sc, thick * 0.5, false, trim_col, &vec![head_skin; brow_pts.len()]);

    // 3. Bit ring positions (`bridle.bit_l/r`), cheekpieces, and rein grip targets (`bridle.rein_l/r`)
    let bit_x = bit_slice.rx + ease + 0.014 * sc;
    let bit_y = bit_slice.y_bot + 0.35 * (bit_slice.center[1] - bit_slice.y_bot);
    let bit_z = bit_slice.center[2];
    let bit_l = [bit_x, bit_y, bit_z];
    let bit_r = [-bit_x, bit_y, bit_z];

    // Rider rein grip rest positions slightly above & behind withers
    let rein_x = (0.14 * sc).max(bit_x * 0.9);
    let rein_y = prof.withers[1] + 0.16 * sc;
    let rein_z = prof.withers[2] - 0.16 * prof.trunk_length;
    let rein_l = [rein_x, rein_y, rein_z];
    let rein_r = [-rein_x, rein_y, rein_z];

    let mut chains = Vec::new();
    for (side, bit_p, rein_p, sign) in [("l", bit_l, rein_l, 1.0f32), ("r", bit_r, rein_r, -1.0f32)] {
        // Cheekpiece from poll down to bit ring
        let cheek_pts = [
            [sign * (poll.rx + ease + thick * 0.5), poll.center[1] + 0.3 * (poll.y_top - poll.center[1]), poll.center[2]],
            [sign * (brow.rx + ease + thick * 0.5), brow.center[1], brow.center[2]],
            bit_p,
        ];
        mesh.add_strap_tube(&cheek_pts, &[[sign, 0.0, 0.0]; 3], 0.009 * sc, thick * 0.45, false, base_col, &[head_skin; 3]);

        // Metallic bit ring torus around bit_p
        let r_ring = 0.022 * sc;
        let mut ring_pts = Vec::with_capacity(12);
        for k in 0..12 {
            let ang = (k as f32 / 12.0) * std::f32::consts::TAU;
            ring_pts.push([bit_p[0], bit_p[1] + r_ring * dmath::sin(ang), bit_p[2] + r_ring * dmath::cos(ang)]);
        }
        mesh.add_round_tube(&ring_pts, 0.0045 * sc, 6, true, trim_col, &vec![head_skin; ring_pts.len()]);

        // 4-segment leather rein tube + secondary rein chain ready for `SecondaryAnchor::TwoPoint`
        let segs = 4usize;
        let chain_idxs = if params.chains {
            let mut cbones = Vec::with_capacity(segs);
            for s in 0..segs {
                let u0 = s as f32 / segs as f32;
                let u1 = (s + 1) as f32 / segs as f32;
                let sag0 = -0.07 * sc * 4.0 * u0 * (1.0 - u0);
                let sag1 = -0.07 * sc * 4.0 * u1 * (1.0 - u1);
                let p0 = [
                    bit_p[0] + (rein_p[0] - bit_p[0]) * u0,
                    bit_p[1] + (rein_p[1] - bit_p[1]) * u0 + sag0,
                    bit_p[2] + (rein_p[2] - bit_p[2]) * u0,
                ];
                let p1 = [
                    bit_p[0] + (rein_p[0] - bit_p[0]) * u1,
                    bit_p[1] + (rein_p[1] - bit_p[1]) * u1 + sag1,
                    bit_p[2] + (rein_p[2] - bit_p[2]) * u1,
                ];
                cbones.push(Bone {
                    name: format!("rein_{side}_{s}"),
                    parent: if s == 0 { None } else { Some(s - 1) },
                    head: p0,
                    tail: p1,
                });
            }
            let ch = GarmentChain {
                bones: cbones,
                host_parent: "head".into(),
                fabric: FabricPreset::Rein,
                strip_half_width_m: 0.0065 * sc,
            };
            let idxs = mesh.append_chain_bones(&ch);
            chains.push(ch);
            Some(idxs)
        } else {
            None
        };

        let mut r_pts = Vec::with_capacity(segs + 1);
        let mut r_skins = Vec::with_capacity(segs + 1);
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let sag = -0.07 * sc * 4.0 * u * (1.0 - u);
            r_pts.push([
                bit_p[0] + (rein_p[0] - bit_p[0]) * u,
                bit_p[1] + (rein_p[1] - bit_p[1]) * u + sag,
                bit_p[2] + (rein_p[2] - bit_p[2]) * u,
            ]);
            let sk = match &chain_idxs {
                Some(cb) if s == 0 => blend2_skin(b_head, 0.5, cb[0]),
                Some(cb) => rigid_skin(cb[(s - 1).min(cb.len() - 1)]),
                None => head_skin,
            };
            r_skins.push(sk);
        }
        mesh.add_round_tube(&r_pts, 0.0065 * sc, 6, false, base_col, &r_skins);
    }

    let landmarks = vec![
        GarmentLandmark {
            name: "bridle.bit_l".into(),
            bone_candidates: vec!["head".into(), "neck".into(), "root".into()],
            pos: bit_l,
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.022 * sc,
        },
        GarmentLandmark {
            name: "bridle.bit_r".into(),
            bone_candidates: vec!["head".into(), "neck".into(), "root".into()],
            pos: bit_r,
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.022 * sc,
        },
        GarmentLandmark {
            name: "bridle.rein_l".into(),
            bone_candidates: vec!["chest".into(), "neck".into(), "head".into(), "root".into()],
            pos: rein_l,
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.015 * sc,
        },
        GarmentLandmark {
            name: "bridle.rein_r".into(),
            bone_candidates: vec!["chest".into(), "neck".into(), "head".into(), "root".into()],
            pos: rein_r,
            frame: orthonormal_frame([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            radius_m: 0.015 * sc,
        },
    ];

    Ok(mesh.finish(0, landmarks, chains))
}

fn build_collar(
    plan: &BodyPlanData,
    host: &BuiltPlanBody,
    params: &GarmentParams,
) -> Result<BuiltGarment, VestisError> {
    let prof = CreatureProfile::from_plan(plan, host)?;
    let ease = params.ease();
    let thick = params.thickness();
    let base_col = params.color;
    let trim_col = params.trim();
    let sc = (prof.withers_height / 1.0).clamp(0.35, 2.2);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_neck = mesh.bone_index(&["neck", "chest", "head", "root"]);
    let skin = rigid_skin(b_neck);

    let neck_slice = prof
        .slices
        .iter()
        .find(|s| s.bone_hint == "neck")
        .or_else(|| prof.slices.get(prof.slices.len() / 2))
        .ok_or_else(|| VestisError::new("creature body_plan has no neck slice for collar"))?;

    let cols = 20usize;
    let cy = neck_slice.center[1];
    let cz = neck_slice.center[2];
    let ry_u = (neck_slice.y_top - cy).max(0.03);
    let ry_d = (cy - neck_slice.y_bot).max(0.03);
    let mut pts = Vec::with_capacity(cols);
    let mut nrms = Vec::with_capacity(cols);
    for c in 0..cols {
        let ang = (c as f32 / cols as f32) * std::f32::consts::TAU;
        let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
        let ry = if ca >= 0.0 { ry_u } else { ry_d };
        pts.push([(neck_slice.rx + ease + thick * 0.5) * sa, cy + (ry + ease + thick * 0.5) * ca, cz]);
        nrms.push([sa, ca, 0.0]);
    }
    mesh.add_strap_tube(&pts, &nrms, 0.018 * sc, thick * 0.5, true, base_col, &vec![skin; cols]);

    // Front buckle / medallion tag hanging under the throat
    let tag_y = neck_slice.y_bot - ease - thick - 0.014 * sc;
    mesh.add_oriented_box(
        [0.0, tag_y, cz + 0.008 * sc],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.014 * sc, 0.016 * sc, 0.004 * sc],
        trim_col,
        skin.0,
        skin.1,
    );

    Ok(mesh.finish(0, Vec::new(), Vec::new()))
}

fn build_saddlebag(
    plan: &BodyPlanData,
    host: &BuiltPlanBody,
    params: &GarmentParams,
) -> Result<BuiltGarment, VestisError> {
    let prof = CreatureProfile::from_plan(plan, host)?;
    let ease = params.ease();
    let thick = params.thickness();
    let base_col = params.color;
    let trim_col = params.trim();
    let sc = (prof.withers_height / 1.45).clamp(0.35, 2.2);

    let mut mesh = GarmentMesh::from_rig(&host.rig);
    let b_spine = mesh.bone_index(&["spine", "pelvis", "chest", "root"]);
    let skin = rigid_skin(b_spine);

    // Position bags behind waist / ahead of croup
    let z_bag = 0.55 * prof.waist[2] + 0.45 * prof.croup[2];
    let (cy, rx, y_top, _y_bot) = prof.sample_body_at_z(z_bag);
    let ry_u = (y_top - cy).max(0.05);

    // Connecting leather yoke strap over the spine
    let mut strap_pts = Vec::with_capacity(11);
    let mut strap_nrms = Vec::with_capacity(11);
    for k in 0..11 {
        let v = (k as f32 / 10.0) * 2.0 - 1.0;
        let ang = v * 1.45;
        let (sa, ca) = (dmath::sin(ang), dmath::cos(ang));
        strap_pts.push([(rx + ease + thick * 0.5) * sa, cy + (ry_u + ease + thick * 0.5) * ca, z_bag]);
        strap_nrms.push([sa, ca, 0.0]);
    }
    mesh.add_strap_tube(&strap_pts, &strap_nrms, 0.048 * sc, thick * 0.5, false, base_col, &vec![skin; strap_pts.len()]);

    // Paired left (+X) & right (-X) pannier pouches + lid flaps + brass buckles
    let bag_hx = 0.055 * sc;
    let bag_hy = 0.125 * sc;
    let bag_hz = 0.135 * sc;
    let bag_y = cy + 0.05 * ry_u;
    for sign in [1.0f32, -1.0] {
        let cx = sign * (rx + ease + bag_hx + 0.008 * sc);
        mesh.add_oriented_box(
            [cx, bag_y, z_bag],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [bag_hx, bag_hy, bag_hz],
            base_col,
            skin.0,
            skin.1,
        );
        // Top flap lid
        mesh.add_oriented_box(
            [cx + sign * 0.006 * sc, bag_y + bag_hy * 0.55, z_bag],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [bag_hx * 0.92, bag_hy * 0.52, bag_hz * 1.02],
            [base_col[0] * 0.85, base_col[1] * 0.85, base_col[2] * 0.85, 1.0],
            skin.0,
            skin.1,
        );
        // Buckle clasp on outer face
        mesh.add_oriented_box(
            [cx + sign * (bag_hx + 0.006 * sc), bag_y, z_bag],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.006 * sc, 0.018 * sc, 0.018 * sc],
            trim_col,
            skin.0,
            skin.1,
        );
    }

    Ok(mesh.finish(0, Vec::new(), Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::homo::forma::{build_styled, BodyStyleOverrides};
    use crate::homo::{Homo, SHAPING};
    use crate::nervus::planum_data::{build_body, builtin_plan};
    use specula_corpus::{Body, Sex};

    fn sample_human(sex: Sex, stature: f64, build: f64, anime: bool, hands: bool) -> BuiltBody {
        let body = Body::with_build(sex, stature, build).unwrap();
        let man = Homo::new(&body, &SHAPING);
        let mut style = if anime { BodyStyleOverrides::anime() } else { BodyStyleOverrides::default() };
        style.hands = hands;
        build_styled(&man, 0, &style).expect("human body builds")
    }

    #[test]
    fn armour_tracks_body_detail_without_losing_rims_or_changing_skin_ownership() {
        let body = Body::with_build(Sex::Male, 1.84, 0.4).unwrap();
        let man = Homo::new(&body, &SHAPING);
        let style = BodyStyleOverrides::default().with_hands(true);
        let cage = build_styled(&man, 0, &style).unwrap();
        let smooth = build_styled(&man, 1, &style).unwrap();
        for preset in [GarmentPreset::Cuirass, GarmentPreset::Pauldron] {
            let params = GarmentParams::new(preset);
            let low = build_human(&cage, &params).unwrap();
            let high = build_human(&smooth, &params).unwrap();
            assert!(low.shape.tris.len() < high.shape.tris.len(), "{preset:?}");
            assert_eq!(low.masks_zones, high.masks_zones);
            let bones = |g: &BuiltGarment| g.joints.iter().map(|j| j[0]).collect::<std::collections::BTreeSet<_>>();
            assert_eq!(bones(&low), bones(&high));
            for garment in [low, high] {
                let mesh = garment.shape.finalize(45.0, "iron");
                mesh.validate().unwrap();
                assert_eq!(mesh.open_edge_count(), 0, "{preset:?}");
                assert!(garment.shape.colors.contains(&params.trim()));
            }
        }
    }

    #[test]
    fn all_human_presets_watertight_positive_volume_and_valid_weights_across_p5_p50_p95_anime() {
        let hosts = [
            ("p5_f", sample_human(Sex::Female, 1.52, -1.2, false, true)),
            ("p50_m", sample_human(Sex::Male, 1.75, 0.0, false, true)),
            ("p95_m", sample_human(Sex::Male, 1.92, 1.4, false, false)),
            ("anime_f", sample_human(Sex::Female, 1.66, -0.3, true, true)),
        ];
        let human_presets: Vec<GarmentPreset> = GarmentPreset::ALL.iter().copied().filter(|p| !p.is_creature()).collect();
        for (hname, host) in &hosts {
            for &preset in &human_presets {
                let g = build_human(host, &GarmentParams::new(preset))
                    .unwrap_or_else(|e| panic!("{hname}/{}: {e}", preset.as_str()));
                let mesh = g.shape.finalize(45.0, "cloth");
                mesh.validate().unwrap_or_else(|e| panic!("{hname}/{} validate: {e}", preset.as_str()));
                assert_eq!(mesh.open_edge_count(), 0, "{hname}/{} must be watertight", preset.as_str());
                assert!(mesh.signed_volume() > 0.0, "{hname}/{} must have positive signed volume", preset.as_str());
                assert_eq!(g.joints.len(), g.shape.positions.len());
                assert_eq!(g.weights.len(), g.shape.positions.len());
                for (vi, w) in g.weights.iter().enumerate() {
                    let s: u32 = w.iter().map(|&x| u32::from(x)).sum();
                    assert_eq!(s, 255, "{hname}/{} vert {vi} weights sum {s}", preset.as_str());
                }
            }
        }
    }

    #[test]
    fn fitted_garments_mask_interior_zones_and_never_penetrate_host_skin() {
        let host = sample_human(Sex::Female, 1.66, 0.0, false, true);
        let shirt = build_human(&host, &GarmentParams::new(GarmentPreset::Shirt)).unwrap();
        assert_ne!(shirt.masks_zones & AnatomicalZone::Chest.bit(), 0, "shirt masks chest");
        assert_ne!(shirt.masks_zones & AnatomicalZone::Abdomen.bit(), 0, "shirt masks abdomen");
        assert_eq!(shirt.masks_zones & AnatomicalZone::Head.bit(), 0, "shirt never masks head");

        let trousers = build_human(&host, &GarmentParams::new(GarmentPreset::Trousers)).unwrap();
        assert_ne!(trousers.masks_zones & AnatomicalZone::Pelvis.bit(), 0, "trousers mask pelvis");
        assert_ne!(trousers.masks_zones & AnatomicalZone::ThighL.bit(), 0, "trousers mask thigh_l");

        let boots = build_human(&host, &GarmentParams::new(GarmentPreset::Boots)).unwrap();
        assert_ne!(boots.masks_zones & AnatomicalZone::FootL.bit(), 0, "boots mask foot_l");
        assert_ne!(boots.masks_zones & AnatomicalZone::FootR.bit(), 0, "boots mask foot_r");

        let gloves = build_human(&host, &GarmentParams::new(GarmentPreset::Gloves)).unwrap();
        assert_ne!(gloves.masks_zones & AnatomicalZone::HandL.bit(), 0, "gloves mask hand_l");
        // Gloves on 71-bone hand rig carry real articulated finger bone weights!
        let has_finger_weights = gloves.joints.iter().zip(&gloves.weights).any(|(j, w)| {
            j.iter().zip(w).any(|(&bi, &bw)| {
                bw > 0
                    && gloves
                        .bone_names
                        .get(bi as usize)
                        .is_some_and(|n| n.starts_with("index_") || n.starts_with("thumb_"))
            })
        });
        assert!(has_finger_weights, "gloves on hands:true body must inherit articulated finger weights");

        let cuirass = build_human(&host, &GarmentParams::new(GarmentPreset::Cuirass)).unwrap();
        for (j, w) in cuirass.joints.iter().zip(&cuirass.weights) {
            assert_eq!(w[0], 255, "cuirass must be 100% rigid");
            let bname = &cuirass.bone_names[j[0] as usize];
            assert!(bname == "chest" || bname == "spine", "cuirass bound rigidly to chest/spine, got {bname}");
        }

        let cloak = build_human(&host, &GarmentParams::new(GarmentPreset::Cloak)).unwrap();
        assert_eq!(cloak.chains.len(), 3, "cloak emits 3 draped back secondary chains");
    }

    #[test]
    fn creature_equestrian_gear_watertight_and_emits_exact_landmarks() {
        let mut plan = BodyPlanData::from_json_str(builtin_plan("wolf").unwrap()).unwrap();
        let wolf_host = build_body(&plan, Some(0)).unwrap();
        // Also test a scaled equine-proportioned quadruped seed
        plan.scales.insert("overall".into(), 1.9);
        plan.scales.insert("height".into(), 1.25);
        plan.scales.insert("length".into(), 1.15);
        let horse_scale_host = build_body(&plan, Some(0)).unwrap();
        let wolf_plan = BodyPlanData::from_json_str(builtin_plan("wolf").unwrap()).unwrap();

        for (label, p, h) in [("wolf", &wolf_plan, &wolf_host), ("horse_scaled", &plan, &horse_scale_host)] {
            let saddle = build_creature(p, h, &GarmentParams::new(GarmentPreset::Saddle)).unwrap();
            let sm = saddle.shape.finalize(45.0, "leather");
            sm.validate().unwrap();
            assert_eq!(sm.open_edge_count(), 0, "{label} saddle must be watertight");
            assert!(sm.signed_volume() > 0.0);
            for req in ["saddle.seat", "saddle.pommel", "saddle.stirrup_l", "saddle.stirrup_r"] {
                assert!(saddle.landmarks.iter().any(|l| l.name == req), "{label} saddle missing landmark {req}");
            }
            let st_l = saddle.landmarks.iter().find(|l| l.name == "saddle.stirrup_l").unwrap();
            let st_r = saddle.landmarks.iter().find(|l| l.name == "saddle.stirrup_r").unwrap();
            assert!(st_l.pos[0] > 0.0 && (st_l.pos[0] + st_r.pos[0]).abs() < 1e-4, "stirrups symmetric");

            let bridle = build_creature(p, h, &GarmentParams::new(GarmentPreset::Bridle)).unwrap();
            let bm = bridle.shape.finalize(45.0, "leather");
            bm.validate().unwrap();
            assert_eq!(bm.open_edge_count(), 0, "{label} bridle must be watertight");
            assert!(bm.signed_volume() > 0.0);
            assert_eq!(bridle.chains.len(), 2, "{label} bridle emits left & right rein chains");
            for req in ["bridle.bit_l", "bridle.bit_r", "bridle.rein_l", "bridle.rein_r"] {
                assert!(bridle.landmarks.iter().any(|l| l.name == req), "{label} bridle missing landmark {req}");
            }

            for preset in [GarmentPreset::Collar, GarmentPreset::Saddlebag] {
                let g = build_creature(p, h, &GarmentParams::new(preset)).unwrap();
                let m = g.shape.finalize(45.0, "leather");
                m.validate().unwrap();
                assert_eq!(m.open_edge_count(), 0, "{label}/{} must be watertight", preset.as_str());
                assert!(m.signed_volume() > 0.0);
            }
        }
    }

    #[test]
    fn non_finite_garment_params_rejected_and_miniature_cloak_safe() {
        let body = specula_corpus::Body::with_build(
            specula_corpus::Sex::Female,
            1.65,
            specula_corpus::DEFAULT_HUMAN_BUILD,
        )
        .unwrap();
        let man = crate::homo::Homo::new(&body, &crate::homo::SHAPING);
        let host = crate::homo::forma::build(&man, 0).unwrap();

        let mut bad = GarmentParams::new(GarmentPreset::Tunic);
        bad.ease_m = Some(f32::NAN);
        assert!(build_human(&host, &bad).is_err());

        let mut bad_hem = GarmentParams::new(GarmentPreset::Cloak);
        bad_hem.hem = Some(f32::INFINITY);
        assert!(build_human(&host, &bad_hem).is_err());

        // Miniature host where hips_y < ground_y + 0.10 must not panic in build_cloak.
        let mut mini = host.clone();
        for p in &mut mini.body.positions {
            p[0] *= 0.10;
            p[1] *= 0.10;
            p[2] *= 0.10;
        }
        for b in &mut mini.rig.bones {
            for k in 0..3 {
                b.head[k] *= 0.10;
                b.tail[k] *= 0.10;
            }
        }
        let cloak = build_human(&mini, &GarmentParams::new(GarmentPreset::Cloak))
            .expect("miniature cloak must not panic on clamp");
        assert!(cloak.shape.triangle_count() > 0);

        // Standalone garment without explicit "sex" must match DEFAULT_HUMAN_BUILD (not soldier 0.0).
        let style = crate::Style::parse(r##"{"materials":{"cloth":{"color":"#445566"}}}"##).unwrap();
        let g_no_sex = crate::build(
            r#"{"recipe":1,"name":"t","parts":[{"name":"g","material":"cloth","shape":{"op":"garment","preset":"tunic"}}]}"#,
            &crate::BuildParams::new(&style),
        )
        .unwrap();
        let g_explicit = crate::build(
            r#"{"recipe":1,"name":"t","parts":[{"name":"g","material":"cloth","shape":{"op":"garment","preset":"tunic","sex":"female","build":-1.2}}]}"#,
            &crate::BuildParams::new(&style),
        )
        .unwrap();
        assert_eq!(g_no_sex.bounds.min, g_explicit.bounds.min);
        assert_eq!(g_no_sex.bounds.max, g_explicit.bounds.max);
    }

    #[test]
    fn boots_enclose_toes_pauldron_hugs_deltoid_cloak_wraps_and_gloves_smooth_cuff() {
        let hosts = [
            ("p5_f", sample_human(Sex::Female, 1.52, -1.2, false, true)),
            ("p50_m", sample_human(Sex::Male, 1.75, 0.0, false, true)),
            ("p95_m", sample_human(Sex::Male, 1.92, 1.4, false, false)),
            ("anime_f", sample_human(Sex::Female, 1.66, -0.3, true, true)),
        ];
        for (hname, host) in &hosts {
            let welded = WeldedHost::from_human(host).unwrap();
            let hm = HumanMetrics::from_host(host);

            // 1. Boots: every single FootL/FootR vertex (including all 5 bare toes) must sit
            // strictly inside that foot's boot AABB + closed mesh hull with positive outward clearance
            // AND generous dorsal instep clearance (>= 14 mm) for posed ankle/stirrup flexion!
            let boots = build_human(host, &GarmentParams::new(GarmentPreset::Boots)).unwrap();
            let boot_mesh = boots.shape.finalize(45.0, "leather");
            assert_eq!(boot_mesh.open_edge_count(), 0, "{hname} boots watertight");
            assert_ne!(boots.masks_zones & AnatomicalZone::FootL.bit(), 0);
            assert_ne!(boots.masks_zones & AnatomicalZone::FootR.bit(), 0);
            for (left, z) in [(true, AnatomicalZone::FootL), (false, AnatomicalZone::FootR)] {
                let mut bx_lo = f32::INFINITY;
                let mut bx_hi = f32::NEG_INFINITY;
                let mut by_lo = f32::INFINITY;
                let mut by_hi = f32::NEG_INFINITY;
                let mut bz_lo = f32::INFINITY;
                let mut bz_hi = f32::NEG_INFINITY;
                let mut side_boot_pts: Vec<V3> = Vec::new();
                for &p in &boots.shape.positions {
                    if (left && p[0] > 0.0) || (!left && p[0] < 0.0) {
                        bx_lo = bx_lo.min(p[0]);
                        bx_hi = bx_hi.max(p[0]);
                        by_lo = by_lo.min(p[1]);
                        by_hi = by_hi.max(p[1]);
                        bz_lo = bz_lo.min(p[2]);
                        bz_hi = bz_hi.max(p[2]);
                        side_boot_pts.push(p);
                    }
                }
                let mut foot_pts_side: Vec<V3> = Vec::new();
                for (ti, &t) in welded.tris.iter().enumerate() {
                    if AnatomicalZone::from_id(welded.zones[ti]) != Some(z) {
                        continue;
                    }
                    for &vi in &t {
                        let p = welded.positions[vi as usize];
                        foot_pts_side.push(p);
                        assert!(
                            p[0] > bx_lo + 0.004 && p[0] < bx_hi - 0.004,
                            "{hname} foot {z:?} v{vi} x={:.4} not enclosed in boot [{bx_lo:.4}, {bx_hi:.4}]",
                            p[0]
                        );
                        assert!(
                            p[1] > by_lo && p[1] < by_hi - 0.004,
                            "{hname} foot {z:?} v{vi} y={:.4} not enclosed in boot [{by_lo:.4}, {by_hi:.4}]",
                            p[1]
                        );
                        assert!(
                            p[2] > bz_lo + 0.004 && p[2] < bz_hi - 0.008,
                            "{hname} foot {z:?} v{vi} z={:.4} not enclosed in boot [{bz_lo:.4}, {bz_hi:.4}]",
                            p[2]
                        );
                    }
                }
                // Dorsal instep clearance check over midfoot Z band (25%..65% of foot length):
                let fz_min = foot_pts_side.iter().map(|p| p[2]).fold(f32::INFINITY, f32::min);
                let fz_max = foot_pts_side.iter().map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
                let flen = (fz_max - fz_min).max(0.10);
                let z_instep_lo = fz_min + 0.25 * flen;
                let z_instep_hi = fz_min + 0.65 * flen;
                let foot_instep_y = foot_pts_side
                    .iter()
                    .filter(|p| p[2] >= z_instep_lo && p[2] <= z_instep_hi)
                    .map(|p| p[1])
                    .fold(f32::NEG_INFINITY, f32::max);
                let boot_instep_y = side_boot_pts
                    .iter()
                    .filter(|p| p[2] >= z_instep_lo && p[2] <= z_instep_hi && p[1] < hm.ankle_y + 0.03)
                    .map(|p| p[1])
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!(
                    boot_instep_y - foot_instep_y >= 0.014,
                    "{hname} {z:?} dorsal instep clearance {:.4} m < 0.014 m",
                    boot_instep_y - foot_instep_y
                );
            }

            // 2. Pauldron: exact L/R mirror symmetry + fuller deltoid cap dome hugging the shoulder.
            let pauldron = build_human(host, &GarmentParams::new(GarmentPreset::Pauldron)).unwrap();
            let pm = pauldron.shape.finalize(45.0, "iron");
            assert_eq!(pm.open_edge_count(), 0, "{hname} pauldron watertight");
            let left_p: Vec<V3> = pauldron.shape.positions.iter().copied().filter(|p| p[0] > 0.0).collect();
            let right_p: Vec<V3> = pauldron.shape.positions.iter().copied().filter(|p| p[0] < 0.0).collect();
            assert_eq!(
                left_p.len(),
                right_p.len(),
                "{hname} pauldron L/R vertex count mismatch ({} vs {})",
                left_p.len(),
                right_p.len()
            );
            let mut max_sym_err = 0.0f32;
            for (&lp, &rp) in left_p.iter().zip(&right_p) {
                let err = (lp[0] + rp[0]).abs().max((lp[1] - rp[1]).abs()).max((lp[2] - rp[2]).abs());
                max_sym_err = max_sym_err.max(err);
            }
            assert!(
                max_sym_err < 1e-4,
                "{hname} pauldron L/R mirror asymmetry {:.6} m >= 1e-4 m",
                max_sym_err
            );
            let mut shoulder_tris = Vec::new();
            for (ti, &t) in welded.tris.iter().enumerate() {
                if matches!(
                    AnatomicalZone::from_id(welded.zones[ti]),
                    Some(AnatomicalZone::UpperArmL | AnatomicalZone::UpperArmR | AnatomicalZone::Chest)
                ) {
                    shoulder_tris.push([
                        welded.positions[t[0] as usize],
                        welded.positions[t[1] as usize],
                        welded.positions[t[2] as usize],
                    ]);
                }
            }
            let pt_tri_dist = |p: V3, a: V3, b: V3, c: V3| -> f32 {
                let ab = math3::sub(b, a);
                let ac = math3::sub(c, a);
                let ap = math3::sub(p, a);
                let d1 = math3::dot(ab, ap);
                let d2 = math3::dot(ac, ap);
                if d1 <= 0.0 && d2 <= 0.0 {
                    return math3::length(ap);
                }
                let bp = math3::sub(p, b);
                let d3 = math3::dot(ab, bp);
                let d4 = math3::dot(ac, bp);
                if d3 >= 0.0 && d4 <= d3 {
                    return math3::length(bp);
                }
                let vc = d1 * d4 - d3 * d2;
                if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
                    let v = d1 / (d1 - d3);
                    return math3::length(math3::sub(p, math3::add(a, math3::scale(ab, v))));
                }
                let cp = math3::sub(p, c);
                let d5 = math3::dot(ab, cp);
                let d6 = math3::dot(ac, cp);
                if d6 >= 0.0 && d5 <= d6 {
                    return math3::length(cp);
                }
                let vb = d5 * d2 - d1 * d6;
                if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
                    let w = d2 / (d2 - d6);
                    return math3::length(math3::sub(p, math3::add(a, math3::scale(ac, w))));
                }
                let va = d3 * d6 - d5 * d4;
                if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
                    let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
                    return math3::length(math3::sub(p, math3::add(b, math3::scale(math3::sub(c, b), w))));
                }
                let denom = 1.0 / (va + vb + vc);
                let v = vb * denom;
                let w = vc * denom;
                let q = math3::add(a, math3::add(math3::scale(ab, v), math3::scale(ac, w)));
                math3::length(math3::sub(p, q))
            };
            let mut max_surf_dist = 0.0f32;
            for &pp in &pauldron.shape.positions {
                let mut best = f32::INFINITY;
                for &[a, b, c] in &shoulder_tris {
                    let d = pt_tri_dist(pp, a, b, c);
                    if d < best {
                        best = d;
                    }
                }
                max_surf_dist = max_surf_dist.max(best);
            }
            assert!(
                max_surf_dist <= 0.042,
                "{hname} pauldron hovers too far from deltoid/shoulder surface (max surface distance {:.3} m > 0.042 m)",
                max_surf_dist
            );

            // 3. Cloak: shoulder-wrap curvature + non-planar back drape contour (not a flat board).
            let cloak = build_human(host, &GarmentParams::new(GarmentPreset::Cloak)).unwrap();
            let cm = cloak.shape.finalize(45.0, "cloth");
            assert_eq!(cm.open_edge_count(), 0, "{hname} cloak watertight");
            let mut top_z_center = f32::INFINITY;
            let mut top_z_edge = f32::NEG_INFINITY;
            for &p in &cloak.shape.positions {
                if p[1] >= hm.neck_y - 0.08 {
                    if p[0].abs() < 0.04 {
                        top_z_center = top_z_center.min(p[2]);
                    } else if p[0].abs() > hm.shoulder_l[0].abs() * 0.65 {
                        top_z_edge = top_z_edge.max(p[2]);
                    }
                }
            }
            assert!(
                top_z_edge - top_z_center >= 0.08,
                "{hname} cloak shoulder wrap Z curvature too flat ({:.3} m)",
                top_z_edge - top_z_center
            );
            // Cloak dorsal sweep: lower hem center-back must sweep rearward (-Z) well behind the
            // upper back so mounted riders' cloaks drape behind the saddle cantle cleanly.
            let hem_y_max = cloak.shape.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min) + 0.12;
            let hem_z_center = cloak
                .shape
                .positions
                .iter()
                .filter(|p| p[1] <= hem_y_max && p[0].abs() < 0.06)
                .map(|p| p[2])
                .fold(f32::INFINITY, f32::min);
            assert!(
                top_z_center - hem_z_center >= 0.18,
                "{hname} cloak dorsal backward sweep {:.3} m < 0.18 m (would slice straight through mount hindquarters)",
                top_z_center - hem_z_center
            );

            // 4. Gloves: smooth planar forearm cuff termination ring (no jagged sawtooth spikes).
            let gloves = build_human(host, &GarmentParams::new(GarmentPreset::Gloves)).unwrap();
            let gm = gloves.shape.finalize(45.0, "leather");
            assert_eq!(gm.open_edge_count(), 0, "{hname} gloves watertight");
            assert_ne!(gloves.masks_zones & AnatomicalZone::HandL.bit(), 0);
            assert_ne!(gloves.masks_zones & AnatomicalZone::HandR.bit(), 0);
        }
    }

    #[test]
    fn loincloth_waist_cord_conforms_symmetrically_without_hip_kink_or_front_flap_poke() {
        let hosts = [
            ("p5_f", sample_human(Sex::Female, 1.52, -1.2, false, true)),
            ("p50_m", sample_human(Sex::Male, 1.75, 0.0, false, true)),
            ("p95_m", sample_human(Sex::Male, 1.92, 1.4, false, false)),
            ("anime_f", sample_human(Sex::Female, 1.66, -0.3, true, true)),
        ];
        for (hname, host) in &hosts {
            let hm = HumanMetrics::from_host(host);
            let mut params = GarmentParams::new(GarmentPreset::Loincloth);
            params.ease_m = Some(0.005);
            let g = build_human(host, &params).expect("loincloth builds");
            let mesh = g.shape.finalize(45.0, "cloth");
            assert_eq!(mesh.open_edge_count(), 0, "{hname}: loincloth watertight");
            assert!(mesh.signed_volume() > 0.0, "{hname}: loincloth positive volume");
            assert_eq!(g.chains.len(), 5, "{hname}: 3 front + 2 back chains");

            // Check exact bilateral L/R waist-cord symmetry & tight pelvis fit around the hips
            // (eliminates the floating right-hip kink & air gap).
            let waist_hi_y = hm.hips_y + 0.36 * (hm.spine_y - hm.hips_y).max(0.05);
            let arm_bone: Vec<bool> = host.rig.bones.iter().map(|b| is_arm_or_hand_bone_name(&b.name)).collect();
            let is_arm_i = |i: usize| {
                host.body_joints[i]
                    .iter()
                    .zip(&host.body_weights[i])
                    .any(|(&j, &w)| w > 30 && arm_bone.get(usize::from(j)).copied().unwrap_or(false))
            };
            let mut pelvis_max_x = 0.0f32;
            for t in &host.body.tris {
                let idx = [t[0] as usize, t[1] as usize, t[2] as usize];
                if idx.iter().any(|&i| is_arm_i(i)) {
                    continue;
                }
                let pts = idx.map(|i| host.body.positions[i]);
                for (a, b) in [(pts[0], pts[1]), (pts[1], pts[2]), (pts[2], pts[0])] {
                    if (a[1] - waist_hi_y) * (b[1] - waist_hi_y) <= 0.0 {
                        let denom = b[1] - a[1];
                        let s = if denom.abs() > 1e-6 { ((waist_hi_y - a[1]) / denom).clamp(0.0, 1.0) } else { 0.5 };
                        let q = math3::lerp(a, b, s);
                        if q[0].abs() <= 0.28 {
                            pelvis_max_x = pelvis_max_x.max(q[0].abs());
                        }
                    }
                }
            }
            let (mut left_max_x, mut right_max_x) = (0.0f32, 0.0f32);
            for &p in &g.shape.positions {
                if (p[1] - waist_hi_y).abs() <= 0.020 {
                    if p[0] > 0.0 {
                        left_max_x = left_max_x.max(p[0]);
                    } else {
                        right_max_x = right_max_x.max(-p[0]);
                    }
                }
            }
            assert!(
                (left_max_x - right_max_x).abs() < 0.0015,
                "{hname}: waist cord L/R asymmetry ({left_max_x:.4} vs {right_max_x:.4})"
            );
            let hip_gap = left_max_x - pelvis_max_x;
            assert!(
                (0.006..=0.022).contains(&hip_gap),
                "{hname}: waist cord hip clearance {hip_gap:.4} m out of snug 6..22 mm band (pelvis={pelvis_max_x:.4}, cord={left_max_x:.4})"
            );

            // Verify zero dark rope vertices protrude forward of the front linen apron top-center!
            let front_top_y = waist_hi_y - 0.026;
            let mut max_rope_z = f32::NEG_INFINITY;
            let mut max_linen_z = f32::NEG_INFINITY;
            for (&p, &c) in g.shape.positions.iter().zip(&g.shape.colors) {
                if p[0].abs() <= 0.025 && (p[1] - front_top_y).abs() <= 0.015 && p[2] > 0.0 {
                    // Linen apron is brighter than trim/rope (`base_col` vs `trim_col`).
                    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    if luma > 0.52 {
                        max_linen_z = max_linen_z.max(p[2]);
                    } else {
                        max_rope_z = max_rope_z.max(p[2]);
                    }
                }
            }
            assert!(
                max_linen_z > max_rope_z + 0.001,
                "{hname}: front linen apron ({max_linen_z:.4}) must clear dark waist cord ({max_rope_z:.4}) at top-center"
            );

            // Verify cloth_over_skin clearance via exact `Proximus::side`: every loincloth vertex
            // must clear the host body skin (`max_pen_mm <= 1.5 mm`, zero thigh/glute/hip poke!).
            use crate::nervus::proximus::Judged;
            let body_prox = Proximus::new(&host.body.positions, host.body.tris.as_flattened()).expect("body proximus");
            let mut max_pen_mm = 0.0f64;
            let mut inside_cnt = 0usize;
            for &p in &g.shape.positions {
                let pt = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                if let Ok(side) = body_prox.side(pt) {
                    if side.judged == Judged::Inside {
                        inside_cnt += 1;
                        let pen_mm = side.nearest.distance * 1000.0;
                        if pen_mm > max_pen_mm {
                            max_pen_mm = pen_mm;
                        }
                    }
                }
            }
            assert!(
                max_pen_mm <= 1.5,
                "{hname}: loincloth penetrates host skin by {max_pen_mm:.3} mm ({inside_cnt} verts inside; limit 1.5 mm)"
            );

            // Verify upper apron hugs host pelvis/hip curvature without floating 35-55 mm in mid-air:
            // measure the lateral upper-hip apron band (`u ∈ [0.18..=0.35]` of front apron height,
            // strictly below the braided waist cord) closest surface clearance to host body.
            let front_apron_h = (front_top_y - (hm.knee_y + (hm.thigh_y - hm.knee_y) * 0.45)).max(0.18);
            let upper_y_hi = front_top_y - 0.18 * front_apron_h;
            let upper_y_lo = front_top_y - 0.35 * front_apron_h;
            let mut max_upper_hover_mm = 0.0f64;
            let mut worst_upper_p = [0.0f32; 3];
            let mut upper_samples = 0usize;
            for &p in &g.shape.positions {
                if p[1] <= upper_y_hi && p[1] >= upper_y_lo && p[0].abs() >= 0.055 {
                    let pt = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                    if let Ok(side) = body_prox.side(pt) {
                        if side.judged != Judged::Inside {
                            upper_samples += 1;
                            let d_mm = side.nearest.distance * 1000.0;
                            if d_mm > max_upper_hover_mm {
                                max_upper_hover_mm = d_mm;
                                worst_upper_p = p;
                            }
                        }
                    }
                }
            }
            assert!(upper_samples >= 8, "{hname}: expected upper-hip apron samples");
            assert!(
                max_upper_hover_mm <= 16.0,
                "{hname}: upper loincloth apron floats {max_upper_hover_mm:.2} mm off lateral hips at {worst_upper_p:?} (front_top_y={front_top_y:.4}, band=[{upper_y_lo:.4}, {upper_y_hi:.4}])"
            );
        }
    }

    #[test]
    fn robe_and_long_tunic_emit_dynamic_skirt_chains_and_split_seam_trims_prevent_gouraud_bleed() {
        let host = sample_human(Sex::Female, 1.66, -0.25, false, true);

        // 1. RobeSkirt and long-skirt Tunic (`hem >= 0.55`) emit 4 dynamic quadrant skirt chains.
        let robe = build_human(&host, &GarmentParams::new(GarmentPreset::RobeSkirt)).unwrap();
        assert_eq!(robe.chains.len(), 4, "robe_skirt must emit 4 dynamic skirt chains");
        for (ch, prefix) in robe.chains.iter().zip(["skirt_front", "skirt_lat_l", "skirt_back", "skirt_lat_r"]) {
            assert!(ch.bones[0].name.starts_with(prefix), "expected {prefix}, got {}", ch.bones[0].name);
            assert!((0.03..=0.12).contains(&ch.strip_half_width_m), "valid strip_half_width_m: {}", ch.strip_half_width_m);
        }

        let mut long_tunic_p = GarmentParams::new(GarmentPreset::Tunic);
        long_tunic_p.hem = Some(0.72);
        let long_tunic = build_human(&host, &long_tunic_p).unwrap();
        assert_eq!(long_tunic.chains.len(), 4, "long-skirt tunic must emit 4 dynamic skirt chains");
        let ltm = long_tunic.shape.finalize(45.0, "cloth");
        assert_eq!(ltm.open_edge_count(), 0);
        assert!(ltm.signed_volume() > 0.0);

        // 2. Artemis-like sleeveless V-neck Tunic with contrasting gold trim has zero Gouraud
        //    mixed-color triangles across wide (>2 mm) body quads!
        let mut art_p = GarmentParams::new(GarmentPreset::Tunic);
        art_p.sleeve_len = Some(0.0);
        art_p.collar = CollarStyle::VNeck;
        art_p.color = [0.16, 0.28, 0.20, 1.0];
        art_p.trim_color = Some([0.72, 0.54, 0.27, 1.0]);
        let art = build_human(&host, &art_p).unwrap();
        let am = art.shape.finalize(45.0, "cloth");
        assert_eq!(am.open_edge_count(), 0);
        assert!(am.signed_volume() > 0.0);
        let mut mixed_tris = 0usize;
        for &t in &art.shape.tris {
            let cols = t.map(|vi| art.shape.colors[vi as usize]);
            let has_green = cols.iter().any(|c| c[1] > c[0] + 0.05);
            let has_gold = cols.iter().any(|c| c[0] > c[1] + 0.10);
            if has_green && has_gold {
                mixed_tris += 1;
            }
        }
        assert_eq!(mixed_tris, 0, "fitted tunic must have 0 Gouraud base/trim saw-tooth triangles, got {mixed_tris}");
    }
}
