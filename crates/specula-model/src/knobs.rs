//! The single source of truth for every tunable number ("knob") of the anatomy generators
//! (`homo_body`, `homo_head`, `rig.homo`, `body_plan`, `pilus`): its recipe path, unit, range
//! and default, declared once and consumed identically by the recipe parser
//! (`recipe/procgen.rs`), `model_schema` and `sight_nodes` (docs/design/REALISM_SIGHT_HANDLES.md
//! §5, owner decision 3A).
//!
//! This file also carries the surface-detail tier a character asks for (§2.2), parsed on the
//! generators' configs and read by the atlas baker.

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
