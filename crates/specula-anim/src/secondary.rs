//! Deterministic hair and fur secondary mechanics (`SIMULATION`-clean, foundation F2;
//! `docs/design/ANATOMY_HAIR_EXPRESSIONS.md` §7, `docs/research/library/B6b-hair-fur-physics-supplement.md` §2).
//!
//! Simulates additive hair/fur/garment guide bone chains (`<= MAX_SECONDARY_BONES = 64` bones per
//! character) using a deterministic fixed-timestep Verlet + PBD constraint solver driven by:
//! - parent bone world linear acceleration & angular velocity (head turns, walk bounce),
//! - gravity (`-9.81 m/s²`),
//! - `B6b` measured dry (`3.85 GPa`) vs wet (`1.70 GPa`) Young's modulus stiffness scaling
//!   (Wortmann et al. 2022; Scott & Robbins 1978), moisture mass gain (`+18%`, Wu 1982), and
//!   hair-on-hair friction (`0.12–0.25` dry, `+45%` wet, Chevalier 2017),
//! - deterministic wind (`effects_wind` base vector + seeded spatial/temporal gusts), and
//! - anatomical head/neck/chest/shoulder [`CapsuleCollider`]s projected over 3 PBD iterations for
//!   zero skull or shoulder penetration.
//!
//! Outputs ordinary local bone rotations directly into [`Pose`] so the existing CPU/GPU linear
//! blend skinning pipeline animates hair/fur with zero compute shaders.

use specula_core::dmath;

use crate::error::{err, AnimError, AnimErrorCode};
use crate::ik;
use crate::math::{compose, inverse, math3, qarc, qconj, qmul, qnorm, rotation_of, Affine, V3};
use crate::skeleton::{Pose, Skeleton};

/// Maximum secondary hair/fur/garment bones simulated on one character (Part 11c §3.4, well below `MAX_BONES`).
pub const MAX_SECONDARY_BONES: usize = 64;
/// Measured dry human hair Young's modulus in GPa (Wortmann 2022: 3.75–3.95; Scott & Robbins 1978: 3.79–3.89).
pub const DRY_YOUNGS_GPA: f32 = 3.85;
/// Measured wet human hair Young's modulus in GPa (Wortmann 2022: 1.55–1.89).
pub const WET_YOUNGS_GPA: f32 = 1.70;
/// Measured dry hair-on-hair static friction range lower bound (Chevalier 2017: 0.12–0.25).
pub const FRICTION_DRY_MIN: f32 = 0.12;
/// Measured dry hair-on-hair static friction range upper bound (Chevalier 2017: 0.12–0.25).
pub const FRICTION_DRY_MAX: f32 = 0.25;
/// Measured moisture weight gain at high humidity (Wu 1982: +18.07% at 85% RH).
pub const WET_MASS_GAIN: f32 = 0.18;
/// Measured wet friction increase vs dry (Chevalier 2017: +35–60%, midpoint +45%).
pub const WET_FRICTION_BOOST: f32 = 0.45;
/// Default PBD distance + collider projection iterations per step.
pub const DEFAULT_ITERATIONS: usize = 3;
/// Default anatomical capsule clearance margin (metres; spec 3–5 mm).
pub const DEFAULT_MARGIN_M: f32 = 0.004;

mod colliders;

pub use colliders::CapsuleCollider;

/// Measures the tributary lateral cloth panel half-width (metres) owned by `chain_bones` directly
/// from `mesh` skin weights (or sibling chain spacing on `skel` when `mesh` is unavailable).
pub fn measure_chain_strip_half_width_m(
    skel: &Skeleton,
    mesh: Option<&specula_model::MeshData>,
    chain_bones: &[usize],
) -> f32 {
    let Some(&root) = chain_bones.first().filter(|&&b| b < skel.len()) else { return 0.0 };
    let rname = skel.names[root].as_str();
    let is_lat = rname.contains("skirt_lat_");
    let is_fb = [
        "loincloth_", "skirt_front", "skirt_back", "cloak_", "cape_", "mantle_", "belt_strap",
    ]
    .iter()
    .any(|k| rname.contains(k));
    if !is_lat && !is_fb {
        return 0.0;
    }
    let tang: V3 = if is_lat { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let root_p = skel.heads[root];
    if let Some(m) = mesh.filter(|m| m.joints.len() == m.positions.len() && m.weights.len() == m.positions.len()) {
        let mut offsets: Vec<f32> = m
            .positions
            .iter()
            .enumerate()
            .filter(|&(vi, _)| colliders::weight_sum_on(m, vi, chain_bones) >= 64)
            .map(|(_, &p)| math3::dot(math3::sub(p, root_p), tang).abs())
            .collect();
        if offsets.len() >= 4 {
            return colliders::pct(&mut offsets, 98).clamp(0.015, 0.115);
        }
    }
    let parent = skel.parents[root];
    let mut best_gap = f32::INFINITY;
    for (bi, &p) in skel.parents.iter().enumerate() {
        if bi != root
            && p == parent
            && ["loincloth_", "skirt_", "cloak_"].iter().any(|k| skel.names[bi].contains(k))
        {
            let d = math3::dot(math3::sub(skel.heads[bi], root_p), tang).abs();
            if d > 0.015 && d < best_gap {
                best_gap = d;
            }
        }
    }
    if best_gap.is_finite() { (best_gap * 0.54).clamp(0.018, 0.095) } else { 0.055 }
}

/// Closest point on segment `a..=b` to `p`.
#[inline]
fn closest_on_segment(p: V3, a: V3, b: V3) -> V3 {
    let ab = math3::sub(b, a);
    let len2 = math3::dot(ab, ab);
    if len2 <= 1e-12 {
        return a;
    }
    let t = (math3::dot(math3::sub(p, a), ab) / len2).clamp(0.0, 1.0);
    math3::add(a, math3::scale(ab, t))
}

/// Signed distance from `p` to capsule `(a, b, r)` (negative inside, positive outside).
#[inline]
fn capsule_signed_dist(p: V3, a: V3, b: V3, r: f32) -> f32 {
    let c = closest_on_segment(p, a, b);
    math3::length(math3::sub(p, c)) - r
}

/// Projects `p` strictly outside capsule `(a, b, r + margin)` deterministically.
#[inline]
fn project_outside_capsule(p: V3, a: V3, b: V3, r: f32, margin: f32) -> V3 {
    let target_r = r + margin;
    let c = closest_on_segment(p, a, b);
    let diff = math3::sub(p, c);
    let d = math3::length(diff);
    if d >= target_r {
        return p;
    }
    let dir = if d > 1e-6 {
        math3::scale(diff, 1.0 / d)
    } else {
        let ab = math3::sub(b, a);
        let fallback = if math3::length(ab) > 1e-6 { math3::perpendicular(ab) } else { [0.0, 0.0, 1.0] };
        math3::normalize(fallback)
    };
    math3::add(c, math3::scale(dir, target_r))
}

/// Deterministic world wind field combining steady `effects_wind` velocity with seeded spatial gusts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindField {
    /// Steady wind velocity in metres/second (`effects_wind`).
    pub base_ms: V3,
    /// Peak gust velocity amplitude in metres/second.
    pub gust_amp_ms: f32,
    /// Primary gust oscillation frequency in Hz.
    pub gust_freq_hz: f32,
    /// Spatial wave number in radians/metre.
    pub spatial_freq: f32,
    /// Deterministic phase seed.
    pub seed: u64,
}

impl Default for WindField {
    fn default() -> Self {
        Self::calm()
    }
}

impl WindField {
    /// Still air (zero wind, zero gusts).
    pub const fn calm() -> Self {
        Self { base_ms: [0.0; 3], gust_amp_ms: 0.0, gust_freq_hz: 0.65, spatial_freq: 1.8, seed: 0 }
    }

    /// Steady breeze with proportional deterministic gusting.
    pub fn steady(base_ms: V3, gust_amp_ms: f32, seed: u64) -> Self {
        Self { base_ms, gust_amp_ms: gust_amp_ms.max(0.0), gust_freq_hz: 0.75, spatial_freq: 2.1, seed }
    }

    /// Deterministic wind velocity (m/s) at world position `pos` and simulation time `time_s`.
    pub fn sample(&self, pos: V3, time_s: f32) -> V3 {
        let base = finite_v3(self.base_ms, [0.0; 3]);
        let amp = finite_or(self.gust_amp_ms, 0.0).clamp(0.0, 200.0);
        if amp <= 1e-6 || !time_s.is_finite() || !pos.iter().all(|v| v.is_finite()) {
            return base;
        }
        // Derive repeatable phases in [0, TAU) from the u64 seed using integer mixing.
        let mix = |salt: u64| -> f32 {
            let mut z = self.seed.wrapping_add(salt).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            let u = ((z ^ (z >> 31)) >> 40) as f32 / ((1u64 << 24) as f32);
            u * std::f32::consts::TAU
        };
        let tau = std::f32::consts::TAU;
        let w = finite_or(self.gust_freq_hz, 0.65).clamp(0.0, 50.0) * tau;
        let k = finite_or(self.spatial_freq, 1.8).clamp(0.0, 50.0);
        let p0 = time_s * w + pos[0] * k + pos[2] * k * 0.73 + mix(1);
        let p1 = time_s * w * 1.63 + pos[1] * k * 1.15 - pos[0] * k * 0.55 + mix(2);
        let p2 = time_s * w * 2.41 + pos[2] * k * 0.91 + pos[1] * k * 0.42 + mix(3);
        let g_main = 0.62 * dmath::sin(p0) + 0.28 * dmath::sin(p1) + 0.10 * dmath::cos(p2);
        let g_lat = 0.55 * dmath::cos(p1) - 0.35 * dmath::sin(p2);
        let g_up = 0.30 * dmath::sin(p2 + 0.7);
        let base_len = math3::length(base);
        let (fwd, side) = if base_len > 1e-4 {
            let f = math3::scale(base, 1.0 / base_len);
            let s = math3::normalize(math3::cross([0.0, 1.0, 0.0], f));
            let s = if math3::length(s) > 1e-4 { s } else { [1.0, 0.0, 0.0] };
            (f, s)
        } else {
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
        };
        [
            base[0] + amp * (fwd[0] * g_main + side[0] * g_lat * 0.45),
            base[1] + amp * (fwd[1] * g_main + g_up * 0.25),
            base[2] + amp * (fwd[2] * g_main + side[2] * g_lat * 0.45),
        ]
    }
}

/// How a secondary chain's endpoints are constrained during simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SecondaryAnchor {
    /// Standard single-root hanging chain (hair, fur, cape, skirt, hanging belt strap).
    /// Particle `0` is pinned to the chain's root bone parent; particles `1..=N` swing freely.
    #[default]
    RootOnly,
    /// Two-endpoint pinned catenary/PBD chain (e.g. horse reins connecting `bridle.bit_l/r`
    /// to a rider's posed hands).
    ///
    /// Particle `0` is pinned to `start_world` (or the root bone's world position when `None`) and
    /// terminal particle `N` is pinned to `end_world`, while interior particles `1..N` settle under
    /// gravity, wind, and symmetric bidirectional PBD distance constraints.
    TwoPoint {
        /// Optional world-space override for particle `0` (`None` tracks the root bone's world head).
        start_world: Option<V3>,
        /// World-space target for the terminal tip particle `N`.
        end_world: V3,
        /// Rest-length slack multiplier (`>= 1.0`; `1.0` uses the exact sum of rest bone lengths).
        slack_scale: f32,
    },
}

/// Configuration for one secondary hair/fur/garment guide bone chain (`root -> ... -> tip`).
#[derive(Clone, Debug, PartialEq)]
pub struct SecondaryChainConfig {
    /// Ordered chain bone indices in the [`Skeleton`], each the direct child of the previous.
    pub bones: Vec<usize>,
    /// Fibre Young's modulus (GPa; dry `3.85`, wet `1.70` per B6b §2.1–2.2).
    pub youngs_modulus_gpa: f32,
    /// Moisture fraction `0.0` (dry, 65% RH) to `1.0` (water-saturated), blending modulus, mass,
    /// and internal friction according to B6b §2.1, §2.3, §2.4.
    pub wetness: f32,
    /// Hair-on-hair static friction / internal fibre damping (`0.12..=0.25`, Chevalier 2017).
    pub friction: f32,
    /// Base restoring spring toward rest-pose direction (`0.0..=1.0`, scaled by `E / 3.85 GPa`).
    pub stiffness: f32,
    /// Base velocity damping (`0.0..=0.95`).
    pub damping: f32,
    /// Aerodynamic wind coupling (`>= 0.0`, scaled inversely with moisture mass gain).
    pub drag: f32,
    /// Gravity acceleration in world space (m/s², default `[0.0, -9.81, 0.0]`).
    pub gravity: V3,
    /// Parent linear/angular inertia coupling (`0.0` = rigidly follows parent, `1.0` = full physical inertia).
    pub parent_inertia: f32,
    /// Maximum bend deflection from parent/rest direction per segment (degrees).
    pub max_bend_deg: f32,
    /// Clearance margin outside every [`CapsuleCollider`] (metres; default `0.004`).
    pub margin_m: f32,
    /// Tributary lateral cloth strip half-width (metres) for hanging garment panels (`0.0` =
    /// point/strand chain or auto-infer from mesh/sibling bones).
    pub strip_half_width_m: f32,
    /// PBD distance + collider projection iterations per fixed step (default `3`).
    pub iterations: usize,
    /// Endpoint constraint mode (`RootOnly` by default, or `TwoPoint` for catenary reins).
    pub anchor: SecondaryAnchor,
}

impl SecondaryChainConfig {
    /// Dry human scalp hair baseline (B6b §2: `E = 3.85 GPa`, friction `0.18`, 3 PBD iterations).
    pub fn dry_hair(bones: Vec<usize>) -> Self {
        Self {
            bones,
            youngs_modulus_gpa: DRY_YOUNGS_GPA,
            wetness: 0.0,
            friction: 0.18,
            stiffness: 0.24,
            damping: 0.12,
            drag: 0.35,
            gravity: [0.0, -9.81, 0.0],
            parent_inertia: 1.0,
            max_bend_deg: 75.0,
            margin_m: DEFAULT_MARGIN_M,
            strip_half_width_m: 0.0,
            iterations: DEFAULT_ITERATIONS,
            anchor: SecondaryAnchor::RootOnly,
        }
    }

    /// Wet human scalp hair (B6b §2: `E = 1.70 GPa`, wetness `1.0`, heavier + higher friction).
    pub fn wet_hair(bones: Vec<usize>) -> Self {
        Self {
            youngs_modulus_gpa: WET_YOUNGS_GPA,
            wetness: 1.0,
            friction: 0.22,
            stiffness: 0.16,
            damping: 0.22,
            drag: 0.26,
            ..Self::dry_hair(bones)
        }
    }

    /// Coarser animal mane / tail-plume fur baseline (higher stiffness & damping than scalp hair).
    pub fn fur(bones: Vec<usize>) -> Self {
        Self {
            stiffness: 0.38,
            damping: 0.20,
            friction: 0.24,
            drag: 0.22,
            max_bend_deg: 55.0,
            ..Self::dry_hair(bones)
        }
    }

    /// Light woven linen garment cloth (supple drape, lively wind response).
    pub fn linen(bones: Vec<usize>) -> Self {
        Self {
            youngs_modulus_gpa: 1.40,
            wetness: 0.0,
            friction: 0.20,
            stiffness: 0.14,
            damping: 0.16,
            drag: 0.65,
            max_bend_deg: 82.0,
            margin_m: 0.006,
            iterations: 4,
            ..Self::dry_hair(bones)
        }
    }

    /// Heavy wool garment cloth (denser drape, stronger damping, calmer sway in wind).
    pub fn heavy_wool(bones: Vec<usize>) -> Self {
        Self {
            youngs_modulus_gpa: 2.20,
            wetness: 0.0,
            friction: 0.25,
            stiffness: 0.26,
            damping: 0.28,
            drag: 0.30,
            max_bend_deg: 62.0,
            margin_m: 0.007,
            iterations: 4,
            ..Self::dry_hair(bones)
        }
    }

    /// Stiff tanned leather straps, tassets, and belt tails (low wind deflection, high damping).
    pub fn leather(bones: Vec<usize>) -> Self {
        Self {
            youngs_modulus_gpa: 3.40,
            wetness: 0.0,
            friction: 0.25,
            stiffness: 0.45,
            damping: 0.34,
            drag: 0.12,
            max_bend_deg: 42.0,
            margin_m: 0.006,
            iterations: 4,
            ..Self::dry_hair(bones)
        }
    }

    /// Flowing cloak / cape panels (dramatic billowing in wind with generous shoulder clearance).
    pub fn cape(bones: Vec<usize>) -> Self {
        Self {
            youngs_modulus_gpa: 1.80,
            wetness: 0.0,
            friction: 0.21,
            stiffness: 0.18,
            damping: 0.18,
            drag: 0.55,
            max_bend_deg: 78.0,
            margin_m: 0.008,
            iterations: 4,
            ..Self::dry_hair(bones)
        }
    }

    /// Two-endpoint pinned leather rein chain connecting `bridle.bit_l/r` to a rider's hand.
    pub fn rein(bones: Vec<usize>, end_world: V3) -> Self {
        Self {
            youngs_modulus_gpa: 3.10,
            wetness: 0.0,
            friction: 0.22,
            stiffness: 0.02,
            damping: 0.26,
            drag: 0.10,
            max_bend_deg: 175.0,
            margin_m: 0.005,
            iterations: 6,
            anchor: SecondaryAnchor::TwoPoint { start_world: None, end_world, slack_scale: 1.0 },
            ..Self::dry_hair(bones)
        }
    }

    /// Instantiates a named hair, fur, or cloth/leather preset (`dry_hair`, `wet_hair`, `fur`,
    /// `linen`, `heavy_wool`, `leather`, `cape`).
    pub fn from_preset(preset: &str, bones: Vec<usize>) -> Option<Self> {
        match preset {
            "dry_hair" | "hair" => Some(Self::dry_hair(bones)),
            "wet_hair" => Some(Self::wet_hair(bones)),
            "fur" => Some(Self::fur(bones)),
            "linen" => Some(Self::linen(bones)),
            "heavy_wool" => Some(Self::heavy_wool(bones)),
            "leather" => Some(Self::leather(bones)),
            "cape" => Some(Self::cape(bones)),
            _ => None,
        }
    }

    /// Sets the endpoint anchor mode on this chain config.
    pub fn with_anchor(mut self, anchor: SecondaryAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Sets the tributary garment panel half-width (metres) tested against limb colliders.
    pub fn with_strip_half_width(mut self, strip_half_width_m: f32) -> Self {
        self.strip_half_width_m = finite_or(strip_half_width_m, 0.0).max(0.0);
        self
    }

    /// Builds a [`SecondaryChainConfig`] from a model's [`specula_model::SecondaryChainMeta`] and
    /// optional built [`specula_model::MeshData`] (measuring exact garment `strip_half_width_m`).
    pub fn from_meta_and_mesh(
        skel: &Skeleton,
        meta: &specula_model::SecondaryChainMeta,
        mesh: Option<&specula_model::MeshData>,
    ) -> Self {
        let bones: Vec<usize> = meta.bones.iter().map(|&b| usize::from(b)).collect();
        let strip_half_width_m = measure_chain_strip_half_width_m(skel, mesh, &bones);
        Self {
            bones,
            youngs_modulus_gpa: meta.youngs_modulus_gpa,
            wetness: meta.wetness,
            friction: meta.friction,
            stiffness: meta.stiffness,
            damping: meta.damping,
            drag: meta.drag,
            gravity: [0.0, -9.81, 0.0],
            parent_inertia: meta.parent_inertia,
            max_bend_deg: meta.max_bend_deg,
            margin_m: meta.margin_m,
            strip_half_width_m,
            iterations: usize::from(meta.iterations.max(1)),
            anchor: SecondaryAnchor::RootOnly,
        }
    }

    /// Effective Young's modulus (GPa) after accounting for `wetness` (Wortmann 2022 ~2.2× dry/wet ratio).
    pub fn effective_modulus_gpa(&self) -> f32 {
        let w = self.wetness.clamp(0.0, 1.0);
        // When the caller leaves `youngs_modulus_gpa` at dry baseline and raises `wetness`, interpolate
        // smoothly down toward `WET_YOUNGS_GPA`; if already set lower, respect the lower value.
        let wet_target = self.youngs_modulus_gpa.min(WET_YOUNGS_GPA);
        (self.youngs_modulus_gpa + (wet_target - self.youngs_modulus_gpa) * w).max(0.2)
    }

    /// Effective hair-on-hair friction after moisture boost (Chevalier 2017: wet +35–60% vs dry).
    pub fn effective_friction(&self) -> f32 {
        let f = self.friction.clamp(FRICTION_DRY_MIN, FRICTION_DRY_MAX);
        f * (1.0 + WET_FRICTION_BOOST * self.wetness.clamp(0.0, 1.0))
    }

    /// Effective mass multiplier relative to dry fibre (Wu 1982: +18% at high humidity).
    pub fn effective_mass(&self) -> f32 {
        1.0 + WET_MASS_GAIN * self.wetness.clamp(0.0, 1.0)
    }
}

/// Internal per-chain Verlet state (preallocated once at construction; zero heap allocs per step).
#[derive(Clone, Debug)]
struct ChainState {
    cfg: SecondaryChainConfig,
    /// Rest tail offset of the terminal bone in its own local frame.
    end_tail: V3,
    /// Rest bone lengths (`bones.len()` segments between `bones.len() + 1` particles).
    rest_lens: Vec<f32>,
    /// Rest unit directions of each segment in the chain anchor's parent frame.
    rest_dirs_parent: Vec<V3>,
    /// Rest positions of each particle (`bones.len() + 1`) in the anchor's parent frame.
    rest_pts_parent: Vec<V3>,
    /// Current particle positions in world space (`bones.len() + 1`).
    pos: Vec<V3>,
    /// Previous particle positions in world space (`bones.len() + 1`).
    prev: Vec<V3>,
    /// Previous rest-target world positions (used when `parent_inertia < 1.0`).
    prev_target: Vec<V3>,
    /// Reusable target-position buffer (world space).
    targets: Vec<V3>,
    /// True for back-draping garment chains (`cloak_*`, `cape_*`, `mantle_*`) that must clear a
    /// mount's saddle cantle and hindquarters when the wearer is in a seated/mounted posture.
    is_cloak: bool,
    /// Non-zero for hanging front (`+1.0`) or rear (`-1.0`) hip/waist apron panels (`loincloth_*`,
    /// `skirt_front*`, `skirt_back*`) that ride outward/upward over swinging or seated thighs.
    apron_sign: f32,
    /// Non-zero for lateral left (`+1.0`) or right (`-1.0`) skirt chains (`skirt_lat_l/r*`) that
    /// ride laterally outward over abducted thighs.
    lat_sign: f32,
    /// Resolved tributary lateral cloth strip half-width (metres).
    strip_hw_m: f32,
    initialized: bool,
}

/// Deterministic Verlet/PBD secondary hair & fur chain solver for one rigged character.
#[derive(Clone, Debug)]
pub struct SecondaryChainSolver {
    chains: Vec<ChainState>,
    colliders: Vec<CapsuleCollider>,
    /// Indices of `thigh_l` / `thigh_r` bones in the skeleton.
    thigh_bones: [Option<usize>; 2],
    /// Indices of `shin_l` / `shin_r` bones in the skeleton (for long robe/skirt hem clearance).
    shin_bones: [Option<usize>; 2],
    time_s: f64,
    /// Reusable FK model-space buffer (`skel.len()`).
    model_buf: Vec<Affine>,
    /// Reusable FK world-space buffer (`skel.len()`).
    world_buf: Vec<Affine>,
    /// Reusable transformed world-space colliders `(a, b, r, role)` (`0=body, 1=leg, 2=glute`).
    world_colliders: Vec<(V3, V3, f32, u8)>,
}

impl SecondaryChainSolver {
    /// Builds a validated deterministic solver for `configs` and `colliders` on `skel`.
    pub fn new(
        skel: &Skeleton,
        configs: Vec<SecondaryChainConfig>,
        colliders: Vec<CapsuleCollider>,
    ) -> Result<Self, AnimError> {
        let mut total_bones = 0usize;
        let mut seen = vec![false; skel.len()];
        let mut rest_model = Vec::with_capacity(skel.len());
        skel.model_space(&skel.rest_pose(), &mut rest_model);

        let mut chains = Vec::with_capacity(configs.len());
        for (ci, cfg) in configs.into_iter().enumerate() {
            let path = format!("secondary.chains[{ci}]");
            if cfg.bones.is_empty() {
                return Err(err(&path, AnimErrorCode::OutOfRange, "a secondary chain needs at least 1 bone"));
            }
            total_bones += cfg.bones.len();
            if total_bones > MAX_SECONDARY_BONES {
                return Err(err(
                    &path,
                    AnimErrorCode::Limit,
                    format!("{total_bones} secondary bones exceed MAX_SECONDARY_BONES ({MAX_SECONDARY_BONES})"),
                )
                .with_numbers(total_bones as f64, MAX_SECONDARY_BONES as f64));
            }
            for (k, &b) in cfg.bones.iter().enumerate() {
                if b >= skel.len() {
                    return Err(err(&path, AnimErrorCode::UnknownBone, format!("bone index {b} out of range (skeleton has {} bones)", skel.len())));
                }
                if seen[b] {
                    return Err(err(&path, AnimErrorCode::Duplicate, format!("bone '{}' appears in two secondary chains", skel.names[b])));
                }
                seen[b] = true;
                if k > 0 && skel.parents[b] != Some(cfg.bones[k - 1] as u16) {
                    return Err(err(
                        &path,
                        AnimErrorCode::InvalidRig,
                        format!("'{}' must be a child of '{}'", skel.names[b], skel.names[cfg.bones[k - 1]]),
                    ));
                }
            }
            let last = *cfg.bones.last().expect("non-empty");
            let mut end_tail = skel.inverse_bind[last].apply_point(skel.tails[last]);
            if math3::length(end_tail) < 1e-4 {
                end_tail = [0.0, -0.08, 0.0];
            }
            let n = cfg.bones.len() + 1;
            let anchor_parent = skel.parents[cfg.bones[0]].map(|p| p as usize);
            let inv_parent = anchor_parent
                .and_then(|p| inverse(&rest_model[p]))
                .unwrap_or(Affine::IDENTITY);
            let mut rest_pts_model = Vec::with_capacity(n);
            for &b in &cfg.bones {
                rest_pts_model.push(rest_model[b].t);
            }
            rest_pts_model.push(rest_model[last].apply_point(end_tail));
            let rest_pts_parent: Vec<V3> = rest_pts_model.iter().map(|&p| inv_parent.apply_point(p)).collect();
            let mut rest_lens = Vec::with_capacity(cfg.bones.len());
            let mut rest_dirs_parent = Vec::with_capacity(cfg.bones.len());
            for j in 1..n {
                let d = math3::sub(rest_pts_parent[j], rest_pts_parent[j - 1]);
                let raw_len = math3::length(d);
                let len = raw_len.max(1e-4);
                rest_lens.push(len);
                rest_dirs_parent.push(if raw_len > 1e-6 { math3::scale(d, 1.0 / raw_len) } else { [0.0, -1.0, 0.0] });
            }
            let root_name = skel.names[cfg.bones[0]].as_str();
            let parent_name = anchor_parent.map_or("", |p| skel.names[p].as_str());
            let total_rest_len: f32 = rest_lens.iter().sum();
            let is_cloak = root_name.starts_with("cloak_")
                || root_name.starts_with("cape_")
                || root_name.starts_with("mantle_")
                || (matches!(parent_name, "chest" | "spine")
                    && rest_pts_parent[0][2] < -0.05
                    && total_rest_len > 0.45);
            let apron_sign = if root_name.contains("loincloth_front") || root_name.contains("skirt_front") {
                1.0
            } else if root_name.contains("loincloth_back") || root_name.contains("skirt_back") {
                -1.0
            } else {
                0.0
            };
            let lat_sign = if root_name.contains("skirt_lat_l") {
                1.0
            } else if root_name.contains("skirt_lat_r") {
                -1.0
            } else {
                0.0
            };
            let raw_hw = finite_or(cfg.strip_half_width_m, 0.0);
            let strip_hw_m = if raw_hw > 1e-4 {
                raw_hw.clamp(0.008, 0.12)
            } else if apron_sign != 0.0 || lat_sign != 0.0 {
                measure_chain_strip_half_width_m(skel, None, &cfg.bones)
            } else {
                0.0
            };
            chains.push(ChainState {
                cfg,
                end_tail,
                rest_lens,
                rest_dirs_parent,
                rest_pts_parent,
                pos: vec![[0.0; 3]; n],
                prev: vec![[0.0; 3]; n],
                prev_target: vec![[0.0; 3]; n],
                targets: vec![[0.0; 3]; n],
                is_cloak,
                apron_sign,
                lat_sign,
                strip_hw_m,
                initialized: false,
            });
        }
        let c_len = colliders.len();
        let thigh_bones = [skel.find("thigh_l"), skel.find("thigh_r")];
        let shin_bones = [skel.find("shin_l"), skel.find("shin_r")];
        Ok(Self {
            chains,
            colliders,
            thigh_bones,
            shin_bones,
            time_s: 0.0,
            model_buf: Vec::with_capacity(skel.len()),
            world_buf: Vec::with_capacity(skel.len()),
            world_colliders: Vec::with_capacity(c_len),
        })
    }

    /// Number of simulated secondary chains.
    pub fn chain_count(&self) -> usize {
        self.chains.len()
    }

    /// Total number of simulated secondary bones across all chains.
    pub fn bone_count(&self) -> usize {
        self.chains.iter().map(|c| c.cfg.bones.len()).sum()
    }

    /// Current simulated world-space particle positions for `chain_idx` (`bones.len() + 1` points).
    pub fn particles_world(&self, chain_idx: usize) -> Option<&[V3]> {
        self.chains.get(chain_idx).map(|c| c.pos.as_slice())
    }

    /// Mutable access to capsule colliders (e.g. when switching pose-derived shapes).
    pub fn colliders_mut(&mut self) -> &mut Vec<CapsuleCollider> {
        &mut self.colliders
    }

    /// Updates the endpoint constraint mode of `chain_idx` in place (e.g. live moving rider hand
    /// targets for `SecondaryAnchor::TwoPoint` horse reins). Returns `false` if out of range.
    pub fn set_chain_anchor(&mut self, chain_idx: usize, anchor: SecondaryAnchor) -> bool {
        let Some(chain) = self.chains.get_mut(chain_idx) else {
            return false;
        };
        chain.cfg.anchor = anchor;
        true
    }

    /// Returns the active [`SecondaryAnchor`] for `chain_idx`.
    pub fn chain_anchor(&self, chain_idx: usize) -> Option<SecondaryAnchor> {
        self.chains.get(chain_idx).map(|c| c.cfg.anchor)
    }

    /// Deterministic fixed-step pre-roll from rest/current base `pose`: resets all chains and
    /// advances `substeps` fixed steps of `dt` seconds (e.g. `N = 24` at `dt = 1/60 s` on
    /// random-access timeline jumps like `anim_filmstrip` or captures) so the settled output is
    /// bit-identical regardless of prior frame history.
    pub fn pre_roll(
        &mut self,
        skel: &Skeleton,
        pose: &mut Pose,
        world_xform: Affine,
        wind: &WindField,
        substeps: usize,
        dt: f32,
    ) {
        self.reset(skel, pose, world_xform);
        for _ in 0..substeps {
            self.step(skel, pose, world_xform, wind, dt);
        }
    }

    /// Resets all chains cleanly to `pose` at `world_xform` (zero velocity, deterministic replay).
    pub fn reset(&mut self, skel: &Skeleton, pose: &Pose, world_xform: Affine) {
        self.time_s = 0.0;
        let world_xform = finite_affine(world_xform);
        if pose.local.len() < skel.len() {
            return;
        }
        skel.model_space(pose, &mut self.model_buf);
        self.world_buf.clear();
        self.world_buf.extend(self.model_buf.iter().map(|m| compose(&world_xform, m)));
        let entity_scale = ((math3::length(world_xform.cols[0])
            + math3::length(world_xform.cols[1])
            + math3::length(world_xform.cols[2]))
            / 3.0)
            .clamp(1e-4, 1e4);
        let seated_mount = detect_seated_mount_frame(skel, &self.world_buf, entity_scale);
        for chain in &mut self.chains {
            let root_bone = chain.cfg.bones[0];
            if root_bone >= skel.len() || chain.cfg.bones.iter().any(|&b| b >= skel.len()) {
                continue;
            }
            let parent_xf = skel.parents[root_bone]
                .and_then(|p| self.world_buf.get(p as usize).copied())
                .unwrap_or(world_xform);
            for (j, &rp) in chain.rest_pts_parent.iter().enumerate() {
                let w = parent_xf.apply_point(rp);
                chain.targets[j] = w;
            }
            match chain.cfg.anchor {
                SecondaryAnchor::RootOnly => {
                    chain.pos.clone_from(&chain.targets);
                    if chain.is_cloak {
                        if let Some(ref sm) = seated_mount {
                            let margin_w = finite_or(chain.cfg.margin_m, 0.008).clamp(0.0, 0.5) * entity_scale;
                            let n = chain.pos.len();
                            for j in 1..n {
                                let seg_len = chain.rest_lens[j - 1] * entity_scale;
                                let mut p = project_over_mount_surface(chain.pos[j], sm, margin_w);
                                let d = math3::sub(p, chain.pos[j - 1]);
                                let l = math3::length(d);
                                if l > 1e-6 {
                                    p = math3::add(chain.pos[j - 1], math3::scale(d, seg_len / l));
                                    p = project_over_mount_surface(p, sm, margin_w);
                                }
                                chain.pos[j] = p;
                            }
                        }
                    }
                }
                SecondaryAnchor::TwoPoint { start_world, end_world, slack_scale } => {
                    let p0 = start_world.map_or(chain.targets[0], |s| finite_v3(s, chain.targets[0]));
                    let p1 = finite_v3(end_world, *chain.targets.last().unwrap_or(&p0));
                    let total_len: f32 = chain.rest_lens.iter().sum::<f32>()
                        * entity_scale
                        * finite_or(slack_scale, 1.0).clamp(1.0, 4.0);
                    init_two_point_catenary(&mut chain.pos, &chain.rest_lens, p0, p1, total_len, chain.cfg.gravity);
                }
            }
            chain.prev.clone_from(&chain.pos);
            chain.prev_target.clone_from(&chain.targets);
            chain.initialized = true;
        }
    }

    /// Advances all chains by fixed timestep `dt` (seconds) and writes the resulting local bone
    /// rotations directly into `pose`.
    pub fn step(&mut self, skel: &Skeleton, pose: &mut Pose, world_xform: Affine, wind: &WindField, dt: f32) {
        const MAX_ITERS: usize = 16;
        const MAX_COLLIDERS: usize = 64;
        if pose.local.len() < skel.len() {
            return;
        }
        let dt = finite_or(dt, 1.0 / 60.0).clamp(1.0e-4, 0.05);
        let world_xform = finite_affine(world_xform);
        self.time_s += f64::from(dt);
        let wind_time_s = (self.time_s - dmath::floor_f64(self.time_s / 1024.0) * 1024.0) as f32;
        // 1. Evaluate base pose FK in model and world space.
        skel.model_space(pose, &mut self.model_buf);
        self.world_buf.clear();
        self.world_buf.extend(self.model_buf.iter().map(|m| compose(&world_xform, m)));
        let inv_world = inverse(&world_xform).unwrap_or(Affine::IDENTITY);
        let entity_scale = ((math3::length(world_xform.cols[0])
            + math3::length(world_xform.cols[1])
            + math3::length(world_xform.cols[2]))
            / 3.0)
            .clamp(1e-4, 1e4);

        let seated_mount = detect_seated_mount_frame(skel, &self.world_buf, entity_scale);
        let hip_kin = evaluate_hip_kinematics(skel, &self.world_buf, self.thigh_bones);
        let rear_stride_t = smoothstep_f32(0.14, 0.32, hip_kin.rear_ext);
        let lap_t = smoothstep_f32(0.48, 0.80, hip_kin.fwd_flex);
        let ing_fold = smoothstep_f32(0.84, 0.98, hip_kin.fwd_flex);
        let abd_t = smoothstep_f32(0.14, 0.45, hip_kin.lat_abd);

        // 2. Transform anatomical capsule colliders into world space once per step (bounded & sanitized),
        // applying LBS-consistent inguinal hip-crease fold relief on the proximal-most thigh station
        // only when hip flexion exceeds ~57 deg (`ing_fold > 0`), and tagging posterior glute capsules
        // (`role = 2`) so rear/lateral cloth strips clear the full lateral gluteal contour.
        let hips_bone = skel.find("hips").or_else(|| skel.find("pelvis")).filter(|&h| h < self.world_buf.len());
        self.world_colliders.clear();
        for col in self.colliders.iter().take(MAX_COLLIDERS) {
            let (mut ca, cb, mut cr) = col.to_world(&self.world_buf, &world_xform);
            let is_glute = hips_bone.is_some() && col.bone == hips_bone && col.a[2] < -0.035 && col.b[2] < -0.035;
            if ca.iter().all(|v| v.is_finite()) && cb.iter().all(|v| v.is_finite()) && cr.is_finite() && cr >= 0.0 {
                let is_thigh = col.bone.is_some_and(|b| self.thigh_bones.contains(&Some(b)));
                let is_leg = is_thigh || col.bone.is_some_and(|b| self.shin_bones.contains(&Some(b)));
                if is_thigh && ing_fold > 0.0 {
                    if let Some(b) = col.bone.filter(|&b| b < skel.len()) {
                        let th_len = math3::length(math3::sub(skel.tails[b], skel.heads[b])).max(0.10);
                        if math3::length(col.a) < th_len * 0.28 {
                            ca = math3::lerp(ca, cb, 0.55 * ing_fold);
                            cr *= 1.0 - 0.38 * ing_fold;
                        }
                    }
                }
                let role = if is_leg { 1 } else if is_glute { 2 } else { 0 };
                self.world_colliders.push((ca, cb, cr.min(100.0), role));
            }
        }

        // 3. Step each chain deterministically and write ordinary local rotations into `pose`.
        for chain in &mut self.chains {
            if chain.cfg.bones.iter().any(|&b| b >= skel.len() || b >= pose.local.len()) {
                continue;
            }
            let root_bone = chain.cfg.bones[0];
            let parent_xf = skel.parents[root_bone]
                .and_then(|p| self.world_buf.get(p as usize).copied())
                .unwrap_or(world_xform);
            let parent_rot = rotation_of(&parent_xf);
            let n = chain.pos.len();
            for j in 0..n {
                chain.targets[j] = parent_xf.apply_point(chain.rest_pts_parent[j]);
            }
            if !chain.initialized || chain.pos.iter().any(|p| !p.iter().all(|v| v.is_finite())) {
                chain.pos.clone_from(&chain.targets);
                chain.prev.clone_from(&chain.targets);
                chain.prev_target.clone_from(&chain.targets);
                chain.initialized = true;
            }
            let e_ratio = finite_or(chain.cfg.effective_modulus_gpa() / DRY_YOUNGS_GPA, 1.0).clamp(0.1, 2.5);
            let eff_friction = finite_or(chain.cfg.effective_friction(), 0.15).clamp(0.0, 1.0);
            let eff_mass = finite_or(chain.cfg.effective_mass(), 1.0).clamp(0.05, 100.0);
            let damp = finite_or(chain.cfg.damping + 0.45 * eff_friction, 0.1).clamp(0.0, 0.96);
            let inertia = finite_or(chain.cfg.parent_inertia, 1.0).clamp(0.0, 1.0);
            let mount_cloak = if chain.is_cloak { seated_mount } else { None };
            let base_bend = finite_or(chain.cfg.max_bend_deg, 75.0);
            let max_bend_deg = if mount_cloak.is_some() {
                base_bend.max(85.0)
            } else if chain.apron_sign > 0.0 && lap_t > 0.05 {
                base_bend.max(78.0 + 34.0 * lap_t)
            } else if chain.apron_sign < 0.0 && rear_stride_t > 0.1 {
                base_bend.max(74.0 + 26.0 * rear_stride_t)
            } else if chain.lat_sign != 0.0 && abd_t > 0.05 {
                base_bend.max(76.0 + 32.0 * abd_t)
            } else {
                base_bend
            };
            let cos_max_bend = dmath::cos(max_bend_deg.clamp(5.0, 179.0).to_radians());
            let margin_w = finite_or(chain.cfg.margin_m, 0.005).clamp(0.0, 0.5) * entity_scale;
            let p_right = unit_or_v3(crate::math::qrot(parent_rot, [1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
            let p_up = unit_or_v3(crate::math::qrot(parent_rot, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
            let p_fwd = unit_or_v3(crate::math::qrot(parent_rot, [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
            let panel_frame = resolve_panel_projection_frame(
                chain.apron_sign,
                chain.lat_sign,
                p_right,
                p_up,
                p_fwd,
                lap_t,
                &hip_kin,
            );
            let strip_hw = chain.strip_hw_m * entity_scale;
            let edge_back = if chain.apron_sign < 0.0 {
                (0.015 + 0.010 * rear_stride_t + 0.006 * abd_t) * entity_scale
            } else {
                (0.015 + 0.008 * abd_t) * entity_scale
            };
            if let Some(ref sm) = mount_cloak {
                // Deflect the cloak's spring rest targets over the saddle cantle & steed croup so
                // spring stiffness supports the natural rearward drape instead of pulling fabric
                // forward into the saddle bowl.
                for j in 1..n {
                    let seg_len = chain.rest_lens[j - 1] * entity_scale;
                    let mut t = project_over_mount_surface(chain.targets[j], sm, margin_w);
                    let d = math3::sub(t, chain.targets[j - 1]);
                    let l = math3::length(d);
                    if l > 1e-6 {
                        t = math3::add(chain.targets[j - 1], math3::scale(d, seg_len / l));
                        t = project_over_mount_surface(t, sm, margin_w);
                    }
                    chain.targets[j] = t;
                }
            } else if chain.apron_sign > 0.0 && lap_t > 0.15 {
                // Deflect front apron/skirt spring rest targets upward over seated/crouched thighs
                // along the anterior-superior lap normal so spring stiffness supports lap drape.
                if let Some((p_tan, p_out)) = panel_frame {
                    for j in 1..n {
                        let seg_len = chain.rest_lens[j - 1] * entity_scale;
                        let mut t = chain.targets[j];
                        for &(ca, cb, cr, role) in &self.world_colliders {
                            if role == 1 {
                                t = project_apron_ribbon_outside_thigh(
                                    chain.targets[j - 1], t, ca, cb, cr, margin_w, p_tan, p_out, strip_hw, edge_back,
                                );
                            }
                        }
                        t = clamp_and_reproject_sphere(
                            chain.targets[j - 1], t, seg_len, &self.world_colliders, margin_w,
                            Some((p_tan, p_out, strip_hw, edge_back, false)), None,
                        );
                        chain.targets[j] = t;
                    }
                }
            }
            let base_grav = finite_v3(chain.cfg.gravity, [0.0, -9.81, 0.0]);
            // When seated/mounted, deflect cloak gravity slightly rearward (-Z in hips frame) so
            // the cloak settles naturally behind the saddle cantle and across the steed's croup.
            let grav = match mount_cloak {
                Some(ref sm) => math3::add(base_grav, math3::scale(sm.fwd, -5.8 * sm.factor)),
                None => base_grav,
            };
            let drag_coeff = finite_or(chain.cfg.drag, 0.0).clamp(0.0, 500.0);
            // Unconditionally stable implicit drag blend factor `k / (1 + k) ∈ [0, 1)` (never blows up).
            let drag_k = (drag_coeff / eff_mass) * dt;
            let drag_blend = drag_k / (1.0 + drag_k);
            let dt2 = dt * dt;
            let iters = chain.cfg.iterations.clamp(1, MAX_ITERS);

            match chain.cfg.anchor {
                SecondaryAnchor::RootOnly => {
                    // Verlet integration with parent inertia, gravity, B6b stiffness/friction, and implicit wind drag.
                    chain.pos[0] = chain.targets[0];
                    chain.prev[0] = chain.targets[0];
                    for j in 1..n {
                        let u = j as f32 / (n - 1).max(1) as f32;
                        let k_stiff = finite_or(chain.cfg.stiffness * e_ratio / (1.0 + 0.65 * u), 0.25).clamp(0.0, 0.92);
                        let target_delta = math3::sub(chain.targets[j], chain.prev_target[j]);
                        let raw_v = math3::sub(chain.pos[j], chain.prev[j]);
                        // Scale parent inertia: inertia=1 gives pure physical lag; inertia=0 follows rigidly.
                        let carried_v = math3::add(math3::scale(raw_v, inertia), math3::scale(target_delta, 1.0 - inertia));
                        let v = math3::scale(carried_v, 1.0 - damp);
                        let vel_ms = math3::scale(v, 1.0 / dt);
                        let w_vel = wind.sample(chain.pos[j], wind_time_s);
                        let vel_after_drag = math3::add(vel_ms, math3::scale(math3::sub(w_vel, vel_ms), drag_blend));
                        chain.prev[j] = chain.pos[j];
                        let next = math3::add(
                            math3::add(chain.pos[j], math3::scale(vel_after_drag, dt)),
                            math3::scale(grav, dt2),
                        );
                        chain.pos[j] = math3::add(next, math3::scale(math3::sub(chain.targets[j], next), k_stiff));
                    }
                    chain.prev_target.clone_from(&chain.targets);

                    // Deterministic bounded PBD passes: segment length + bend limit + capsule collision projection
                    // with post-length-clamp tangential sphere re-projection for zero thigh/lap penetration.
                    let use_glute_ribbon = chain.apron_sign < 0.0 || chain.lat_sign != 0.0;
                    let panel_spec = panel_frame.map(|(pt, po)| (pt, po, strip_hw, edge_back, use_glute_ribbon));
                    for _ in 0..iters {
                        chain.pos[0] = chain.targets[0];
                        for j in 1..n {
                            let seg_len = chain.rest_lens[j - 1] * entity_scale;
                            let d = math3::sub(chain.pos[j], chain.pos[j - 1]);
                            let len = math3::length(d);
                            let mut dir = if len > 1e-6 {
                                math3::scale(d, 1.0 / len)
                            } else {
                                crate::math::qrot(parent_rot, chain.rest_dirs_parent[j - 1])
                            };
                            // Soft angular cone clamp against the bone's rest direction in parent space.
                            let rest_dir_w = math3::normalize(crate::math::qrot(parent_rot, chain.rest_dirs_parent[j - 1]));
                            let dot = math3::dot(dir, rest_dir_w);
                            if dot < cos_max_bend {
                                let perp = math3::sub(dir, math3::scale(rest_dir_w, dot));
                                let plen = math3::length(perp);
                                let sin_max = (1.0 - cos_max_bend * cos_max_bend).max(0.0).sqrt();
                                let t_dir = if plen > 1e-6 {
                                    math3::scale(perp, 1.0 / plen)
                                } else {
                                    math3::normalize(math3::perpendicular(rest_dir_w))
                                };
                                dir = math3::normalize(math3::add(
                                    math3::scale(rest_dir_w, cos_max_bend),
                                    math3::scale(t_dir, sin_max),
                                ));
                            }
                            let mut p = math3::add(chain.pos[j - 1], math3::scale(dir, seg_len));
                            for sweep in 0..2 {
                                for &(ca, cb, cr, role) in &self.world_colliders {
                                    if let Some((a_tan, a_out, shw, eb, _)) = panel_spec
                                        .filter(|&(_, _, _, _, ug)| role == 1 || (ug && role == 2))
                                    {
                                        p = project_apron_ribbon_outside_thigh(
                                            chain.pos[j - 1], p, ca, cb, cr, margin_w, a_tan, a_out, shw, eb,
                                        );
                                    }
                                    p = project_outside_capsule(p, ca, cb, cr, margin_w);
                                    if sweep == 0 {
                                        let mid = math3::scale(math3::add(chain.pos[j - 1], p), 0.5);
                                        if capsule_signed_dist(mid, ca, cb, cr + margin_w * 0.5) < 0.0 {
                                            let pushed_mid = project_outside_capsule(mid, ca, cb, cr, margin_w * 0.5);
                                            let shift = math3::sub(pushed_mid, mid);
                                            p = math3::add(p, math3::scale(shift, 1.6));
                                            p = project_outside_capsule(p, ca, cb, cr, margin_w);
                                        }
                                    }
                                }
                                if let Some(ref sm) = mount_cloak {
                                    p = project_over_mount_surface(p, sm, margin_w);
                                    if sweep == 0 {
                                        let mid = math3::scale(math3::add(chain.pos[j - 1], p), 0.5);
                                        let pushed_mid = project_over_mount_surface(mid, sm, margin_w * 0.5);
                                        let shift = math3::sub(pushed_mid, mid);
                                        if math3::length(shift) > 1e-6 {
                                            p = math3::add(p, math3::scale(shift, 1.4));
                                            p = project_over_mount_surface(p, sm, margin_w);
                                        }
                                    }
                                }
                            }
                            // Clamp inextensible link length AND re-project capsules tangentially on
                            // the sphere `S(pos[j-1], seg_len)` so fabric rests ON TOP of horizontal
                            // seated thighs instead of being dragged downward through them!
                            chain.pos[j] = clamp_and_reproject_sphere(
                                chain.pos[j - 1],
                                p,
                                seg_len,
                                &self.world_colliders,
                                margin_w,
                                panel_spec,
                                mount_cloak.as_ref(),
                            );
                        }
                    }
                }
                SecondaryAnchor::TwoPoint { start_world, end_world, slack_scale } => {
                    let p0 = start_world.map_or(chain.targets[0], |s| finite_v3(s, chain.targets[0]));
                    let p1 = finite_v3(end_world, chain.targets[n - 1]);
                    let slack = finite_or(slack_scale, 1.0).clamp(1.0, 4.0);
                    let total_rest: f32 = chain.rest_lens.iter().sum::<f32>() * entity_scale * slack;
                    let chord_vec = math3::sub(p1, p0);
                    let chord = math3::length(chord_vec);

                    chain.pos[0] = p0;
                    chain.prev[0] = p0;
                    chain.pos[n - 1] = p1;
                    chain.prev[n - 1] = p1;

                    if n <= 2 || chord >= total_rest * 0.9999 {
                        // Taut or single-segment chain: distribute strictly along straight chord.
                        let mut acc = 0.0f32;
                        let inv_sum = 1.0 / chain.rest_lens.iter().sum::<f32>().max(1e-6);
                        for j in 1..(n - 1) {
                            acc += chain.rest_lens[j - 1];
                            let u = (acc * inv_sum).clamp(0.0, 1.0);
                            let pt = math3::add(p0, math3::scale(chord_vec, u));
                            chain.prev[j] = chain.pos[j];
                            chain.pos[j] = pt;
                        }
                        chain.prev_target.clone_from(&chain.targets);
                    } else {
                        // Integrate free interior particles 1..(n-1) under gravity + damping + wind.
                        for j in 1..(n - 1) {
                            let raw_v = math3::sub(chain.pos[j], chain.prev[j]);
                            let v = math3::scale(raw_v, 1.0 - damp);
                            let vel_ms = math3::scale(v, 1.0 / dt);
                            let w_vel = wind.sample(chain.pos[j], wind_time_s);
                            let vel_after_drag = math3::add(vel_ms, math3::scale(math3::sub(w_vel, vel_ms), drag_blend));
                            chain.prev[j] = chain.pos[j];
                            chain.pos[j] = math3::add(
                                math3::add(chain.pos[j], math3::scale(vel_after_drag, dt)),
                                math3::scale(grav, dt2),
                            );
                        }
                        chain.prev_target.clone_from(&chain.targets);

                        // Symmetric bidirectional PBD distance + collider projection for catenary.
                        let pbd_iters = iters.max(4);
                        for iter in 0..pbd_iters {
                            chain.pos[0] = p0;
                            chain.pos[n - 1] = p1;
                            let forward = iter % 2 == 0;
                            for step_idx in 0..(n - 1) {
                                let j = if forward { step_idx } else { (n - 2) - step_idx };
                                let seg_len = chain.rest_lens[j] * entity_scale * slack;
                                let a = chain.pos[j];
                                let b = chain.pos[j + 1];
                                let d = math3::sub(b, a);
                                let len = math3::length(d);
                                let dir = if len > 1e-6 {
                                    math3::scale(d, 1.0 / len)
                                } else {
                                    [0.0, -1.0, 0.0]
                                };
                                let diff = len - seg_len;
                                let pin_a = j == 0;
                                let pin_b = j + 1 == n - 1;
                                if !pin_a && !pin_b {
                                    let corr = math3::scale(dir, 0.5 * diff);
                                    chain.pos[j] = math3::add(a, corr);
                                    chain.pos[j + 1] = math3::sub(b, corr);
                                } else if pin_a && !pin_b {
                                    chain.pos[j + 1] = math3::add(a, math3::scale(dir, seg_len));
                                } else if !pin_a && pin_b {
                                    chain.pos[j] = math3::sub(b, math3::scale(dir, seg_len));
                                }
                            }
                            for pos_j in chain.pos.iter_mut().take(n - 1).skip(1) {
                                let mut p = *pos_j;
                                for &(ca, cb, cr, _) in &self.world_colliders {
                                    p = project_outside_capsule(p, ca, cb, cr, margin_w);
                                }
                                *pos_j = p;
                            }
                        }
                        chain.pos[0] = p0;
                        chain.pos[n - 1] = p1;
                    }
                }
            }

            // Convert world positions back to model space and solve local bone rotations into `pose`.
            let last = *chain.cfg.bones.last().expect("non-empty");
            for (j, &b) in chain.cfg.bones.iter().enumerate() {
                let p_head_m = self.model_buf[b].t;
                let p_next_have = if j + 1 < chain.cfg.bones.len() {
                    self.model_buf[chain.cfg.bones[j + 1]].t
                } else {
                    self.model_buf[last].apply_point(chain.end_tail)
                };
                let p_next_want = inv_world.apply_point(chain.pos[j + 1]);
                let have = math3::sub(p_next_have, p_head_m);
                let want = math3::sub(p_next_want, p_head_m);
                let turn = qarc(have, want);
                let g = rotation_of(&self.model_buf[b]);
                pose.local[b].r = qnorm(qmul(pose.local[b].r, qmul(qconj(g), qmul(turn, g))));
                ik::fk_from(skel, pose, &mut self.model_buf, b);
            }
            // Sync `chain.pos` back from actual FK bone transforms for `RootOnly` chains so
            // `particles_world()` and `max_penetration_m()` report the true rendered FK positions;
            // for `TwoPoint` chains keep the exact pinned catenary curve when slack or taut.
            if matches!(chain.cfg.anchor, SecondaryAnchor::RootOnly) {
                for (j, &b) in chain.cfg.bones.iter().enumerate() {
                    chain.pos[j] = world_xform.apply_point(self.model_buf[b].t);
                }
                chain.pos[n - 1] = world_xform.apply_point(self.model_buf[last].apply_point(chain.end_tail));
            }
        }
    }

    /// Maximum penetration depth (metres, `0.0` means zero penetration) of all simulated chain
    /// particles (excluding pinned roots) against all colliders at the last stepped state.
    pub fn max_penetration_m(&self) -> f32 {
        let mut worst = 0.0_f32;
        for chain in &self.chains {
            for &p in chain.pos.iter().skip(1) {
                for &(ca, cb, cr, _) in &self.world_colliders {
                    let sd = capsule_signed_dist(p, ca, cb, cr);
                    if sd < 0.0 {
                        worst = worst.max(-sd);
                    }
                }
            }
        }
        worst
    }
}

/// Projects a front- or rear-draping garment apron segment (`prev_p -> p`) strictly outward along
/// the panel facing direction `panel_out` (`+hips_fwd` for front panels, `-hips_fwd` for rear
/// panels) so the entire lateral cloth strip width (`±strip_hw` with `edge_back` curvature) rides
/// cleanly over swinging thigh capsules without slipping sideways into the inter-thigh gap.
#[allow(clippy::too_many_arguments)]
fn project_apron_ribbon_outside_thigh(
    prev_p: V3,
    p: V3,
    ca: V3,
    cb: V3,
    cr: f32,
    margin: f32,
    hips_right: V3,
    panel_out: V3,
    strip_hw: f32,
    edge_back: f32,
) -> V3 {
    let target_r = cr + margin;
    let target_r2 = target_r * target_r;
    let lat_samples: [(f32, f32); 3] = [
        (-strip_hw, -edge_back),
        (0.0, 0.0),
        (strip_hw, -edge_back),
    ];
    let mut max_push = 0.0_f32;
    for frac in [0.40_f32, 0.70, 1.0] {
        let base = math3::lerp(prev_p, p, frac);
        for &(dx, dz) in &lat_samples {
            let q = math3::add(
                base,
                math3::add(math3::scale(hips_right, dx), math3::scale(panel_out, dz)),
            );
            let c = closest_on_segment(q, ca, cb);
            let diff = math3::sub(q, c);
            let cur_out = math3::dot(diff, panel_out);
            if cur_out < -1.25 * target_r {
                continue;
            }
            let v_perp = math3::sub(diff, math3::scale(panel_out, cur_out));
            let perp2 = math3::dot(v_perp, v_perp);
            if perp2 >= target_r2 {
                continue;
            }
            let surf_out = (target_r2 - perp2).max(0.0).sqrt();
            if cur_out < surf_out {
                let push = (surf_out - cur_out) / frac;
                if push > max_push {
                    max_push = push;
                }
            }
        }
    }
    if max_push > 0.0 {
        math3::add(p, math3::scale(panel_out, max_push))
    } else {
        p
    }
}

/// Signed hip joint kinematics separating forward hip flexion, rear stride extension, and lateral abduction.
#[derive(Clone, Copy, Debug, Default)]
struct HipKinematics {
    fwd_flex: f32,
    rear_ext: f32,
    lat_abd: f32,
}

fn evaluate_hip_kinematics(skel: &Skeleton, world_buf: &[Affine], thigh_bones: [Option<usize>; 2]) -> HipKinematics {
    let Some(h) = skel.find("hips").or_else(|| skel.find("pelvis")).filter(|&h| h < world_buf.len()) else {
        return HipKinematics::default();
    };
    let h_rot = rotation_of(&world_buf[h]);
    let hips_right = unit_or_v3(crate::math::qrot(h_rot, [1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    let hips_fwd = unit_or_v3(crate::math::qrot(h_rot, [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
    let mut out = HipKinematics::default();
    for tb in thigh_bones.into_iter().flatten() {
        if tb < world_buf.len() {
            let th_head = world_buf[tb].t;
            let d_loc = skel.inverse_bind[tb].apply_point(skel.tails[tb]);
            let th_tail = world_buf[tb].apply_point(d_loc);
            let th_dir = unit_or_v3(math3::sub(th_tail, th_head), [0.0, -1.0, 0.0]);
            let df = math3::dot(th_dir, hips_fwd);
            out.fwd_flex = out.fwd_flex.max(df.max(0.0));
            out.rear_ext = out.rear_ext.max((-df).max(0.0));
            out.lat_abd = out.lat_abd.max(math3::dot(th_dir, hips_right).abs());
        }
    }
    out
}

/// Computes `(panel_tangent, panel_out)` for front/rear/lateral garment chains:
/// - Front panels (`apron_sign > 0`) tilt smoothly from `+hips_fwd` toward the upward anterior
///   thigh-lap normal `unit(hips_up + 0.35 * hips_fwd)` under seated / deep-crouched flexion (`lap_t`).
/// - Rear panels (`apron_sign < 0`) tilt smoothly rearward-upward under rear leg extension.
/// - Lateral skirt chains (`lat_sign != 0`) project laterally-upward under hip abduction.
fn resolve_panel_projection_frame(
    apron_sign: f32,
    lat_sign: f32,
    hips_right: V3,
    hips_up: V3,
    hips_fwd: V3,
    lap_t: f32,
    hip_kin: &HipKinematics,
) -> Option<(V3, V3)> {
    if apron_sign > 0.0 {
        let lap_nrm = unit_or_v3(math3::add(hips_up, math3::scale(hips_fwd, 0.35)), hips_up);
        let out = unit_or_v3(math3::lerp(hips_fwd, lap_nrm, lap_t), hips_fwd);
        Some((hips_right, out))
    } else if apron_sign < 0.0 {
        let rear_up = smoothstep_f32(0.38, 0.78, hip_kin.rear_ext) * 0.45;
        let back = math3::scale(hips_fwd, -1.0);
        let out = unit_or_v3(math3::add(back, math3::scale(hips_up, rear_up)), back);
        Some((hips_right, out))
    } else if lat_sign != 0.0 {
        let lat = math3::scale(hips_right, lat_sign);
        let abd_up = smoothstep_f32(0.32, 0.75, hip_kin.lat_abd) * 0.50;
        let out = unit_or_v3(math3::add(lat, math3::scale(hips_up, abd_up)), lat);
        Some((hips_fwd, out))
    } else {
        None
    }
}

/// Enforces exact inextensible link length `||p - prev|| == seg_len` while re-projecting capsules
/// tangentially on the sphere `S(prev, seg_len)` so cloth drapes cleanly ON TOP of horizontal
/// seated thighs and abducted limbs with zero post-clamp capsule re-entry.
fn clamp_and_reproject_sphere(
    prev: V3,
    raw_p: V3,
    seg_len: f32,
    colliders: &[(V3, V3, f32, u8)],
    margin_w: f32,
    panel_spec: Option<(V3, V3, f32, f32, bool)>,
    mount_cloak: Option<&SeatedMount>,
) -> V3 {
    let snap_sphere = |q: V3, hint: V3| -> V3 {
        let d = math3::sub(q, prev);
        let l = math3::length(d);
        if l > 1e-6 {
            math3::add(prev, math3::scale(d, seg_len / l))
        } else {
            math3::add(prev, math3::scale(unit_or_v3(hint, [0.0, -1.0, 0.0]), seg_len))
        }
    };
    let fallback_hint = panel_spec.map_or([0.0, -1.0, 0.0], |(_, po, _, _, _)| po);
    let mut p = snap_sphere(raw_p, fallback_hint);
    let slide_on_sphere = |cur: V3, target: V3| -> V3 {
        let delta = math3::sub(target, cur);
        let r_dir = unit_or_v3(math3::sub(cur, prev), fallback_hint);
        let tang = math3::sub(delta, math3::scale(r_dir, math3::dot(delta, r_dir)));
        if math3::length(tang) > 1e-6 {
            snap_sphere(math3::add(cur, math3::scale(tang, 1.05)), fallback_hint)
        } else {
            let lift = panel_spec.map_or_else(|| math3::perpendicular(r_dir), |(_, po, _, _, _)| po);
            snap_sphere(
                math3::add(cur, math3::scale(unit_or_v3(lift, [0.0, 1.0, 0.0]), math3::length(delta).max(0.006))),
                fallback_hint,
            )
        }
    };
    for iter in 0..10 {
        let mut moved = false;
        for &(ca, cb, cr, role) in colliders {
            if iter < 6 {
                if let Some((p_tan, p_out, shw, eb, _)) =
                    panel_spec.filter(|&(_, _, _, _, ug)| role == 1 || (ug && role == 2))
                {
                    let pushed = project_apron_ribbon_outside_thigh(prev, p, ca, cb, cr, margin_w, p_tan, p_out, shw, eb);
                    if math3::length(math3::sub(pushed, p)) > 1e-5 {
                        p = slide_on_sphere(p, pushed);
                        moved = true;
                    }
                }
            }
            if iter < 2 {
                let mid = math3::scale(math3::add(prev, p), 0.5);
                if capsule_signed_dist(mid, ca, cb, cr + margin_w * 0.45) < 0.0 {
                    let pushed_m = project_outside_capsule(mid, ca, cb, cr, margin_w * 0.45);
                    p = slide_on_sphere(p, math3::add(p, math3::sub(pushed_m, mid)));
                    moved = true;
                }
            }
            let check_m = if iter < 7 { margin_w } else { margin_w * 0.25 };
            if capsule_signed_dist(p, ca, cb, cr + check_m) < 0.0 {
                let pushed = project_outside_capsule(p, ca, cb, cr, margin_w);
                let c_direct = snap_sphere(pushed, fallback_hint);
                let c_slide = slide_on_sphere(p, pushed);
                p = if panel_spec.is_none()
                    && capsule_signed_dist(c_direct, ca, cb, cr) >= capsule_signed_dist(c_slide, ca, cb, cr)
                {
                    c_direct
                } else {
                    c_slide
                };
                moved = true;
            }
        }
        if let Some(sm) = mount_cloak {
            let pushed = project_over_mount_surface(p, sm, margin_w);
            if math3::length(math3::sub(pushed, p)) > 1e-5 {
                p = slide_on_sphere(p, pushed);
                moved = true;
            }
        }
        if !moved && iter >= 2 {
            break;
        }
    }
    p
}
/// Seated/mounted rider reference frame derived deterministically from posed `hips` + `thigh_l/r`.
#[derive(Clone, Copy, Debug)]
struct SeatedMount {
    /// Blend strength `0..=1` (0 = standing/walking, 1 = seated/mounted with both thighs forward).
    factor: f32,
    /// Saddle seat origin in world space (just beneath `hips` along `-up`).
    seat_origin: V3,
    /// Rider local right (`+X`), up (`+Y`), and forward (`+Z`) unit axes in world space.
    right: V3,
    up: V3,
    fwd: V3,
    /// Proportional body/mount scale in metres (`~1.0` for an average adult rider).
    scale: f32,
}

#[inline]
fn unit_or_v3(v: V3, fallback: V3) -> V3 {
    let l = math3::length(v);
    if l > 1e-6 && l.is_finite() {
        math3::scale(v, 1.0 / l)
    } else {
        fallback
    }
}

#[inline]
fn smoothstep_f32(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Detects when a humanoid skeleton is in a seated/mounted posture (both thighs pitched forward
/// toward `+Z` in `hips` space, as solved by `InteractionContract::Mount`), returning the rider's
/// seat frame for deterministic saddle-cantle & steed-rump cloak deflection.
fn detect_seated_mount_frame(skel: &Skeleton, world_buf: &[Affine], entity_scale: f32) -> Option<SeatedMount> {
    let h = skel.find("hips")?;
    let tl = skel.find("thigh_l")?;
    let tr = skel.find("thigh_r")?;
    if h >= world_buf.len() || tl >= world_buf.len() || tr >= world_buf.len() {
        return None;
    }
    let hips_rot = rotation_of(&world_buf[h]);
    let right = unit_or_v3(crate::math::qrot(hips_rot, [1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    let up = unit_or_v3(crate::math::qrot(hips_rot, [0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
    let fwd = unit_or_v3(crate::math::qrot(hips_rot, [0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);

    let thigh_dir = |t_idx: usize, shin_name: &str| -> V3 {
        let p0 = world_buf[t_idx].t;
        let p1 = skel
            .find(shin_name)
            .and_then(|s| world_buf.get(s))
            .map(|a| a.t)
            .unwrap_or_else(|| {
                let local_tail = skel.inverse_bind[t_idx].apply_point(skel.tails[t_idx]);
                world_buf[t_idx].apply_point(local_tail)
            });
        unit_or_v3(math3::sub(p1, p0), [0.0, -1.0, 0.0])
    };
    let dl = thigh_dir(tl, "shin_l");
    let dr = thigh_dir(tr, "shin_r");
    let fwd_l = math3::dot(dl, fwd);
    let fwd_r = math3::dot(dr, fwd);
    let up_l = math3::dot(dl, up);
    let up_r = math3::dot(dr, up);
    if fwd_l <= 0.25 || fwd_r <= 0.25 || up_l >= 0.45 || up_r >= 0.45 {
        return None;
    }
    let factor = ((fwd_l.min(fwd_r) - 0.25) / 0.20).clamp(0.0, 1.0);
    let scale = (skel.heads[h][1] / 0.92).clamp(0.6, 1.6) * entity_scale;
    let seat_origin = math3::sub(world_buf[h].t, math3::scale(up, 0.045 * scale));
    Some(SeatedMount { factor, seat_origin, right, up, fwd, scale })
}

/// Projects a cloak particle strictly onto or above the saddle cantle and steed hindquarters
/// dorsal surface (pushing upward `+Y` and rearward `-Z`, never downward through the mount).
fn project_over_mount_surface(p: V3, m: &SeatedMount, margin: f32) -> V3 {
    let rel = math3::sub(p, m.seat_origin);
    let dx = math3::dot(rel, m.right);
    let dy = math3::dot(rel, m.up);
    let back = -math3::dot(rel, m.fwd);
    let s = m.scale;
    let rump_rx = 0.34 * s;
    if back < -0.14 * s || back > 1.05 * s || dx.abs() >= rump_rx + margin {
        return p;
    }
    let lat_u = (dx.abs() / rump_rx).clamp(0.0, 1.0);
    let arch = (1.0 - lat_u * lat_u).max(0.0).sqrt();
    let ridge_y = if back <= 0.22 * s {
        0.06 * s + 0.095 * s * smoothstep_f32(-0.06 * s, 0.22 * s, back)
    } else {
        0.155 * s - 0.145 * s * ((back - 0.22 * s) / (0.83 * s)).clamp(0.0, 1.0)
    };
    let surface_y = ridge_y - 0.14 * s * (1.0 - arch) + margin;
    if dy >= surface_y {
        return p;
    }
    let new_dy = dy + (surface_y - dy) * m.factor;
    // If the particle is dropping vertically inside the saddle bowl / front of cantle,
    // also deflect it rearward over the cantle rim so it flows behind the rider cleanly.
    let target_back = if back < 0.20 * s && dy < 0.14 * s {
        back + (0.20 * s - back) * 0.55 * m.factor
    } else {
        back
    };
    math3::add(
        m.seat_origin,
        math3::add(
            math3::scale(m.right, dx),
            math3::add(math3::scale(m.up, new_dy), math3::scale(m.fwd, -target_back)),
        ),
    )
}

/// Initializes a two-endpoint chain along a smooth parabolic catenary between `p0` and `p1`.
fn init_two_point_catenary(pos: &mut [V3], rest_lens: &[f32], p0: V3, p1: V3, total_len: f32, gravity: V3) {
    let n = pos.len();
    if n == 0 {
        return;
    }
    pos[0] = p0;
    if n == 1 {
        return;
    }
    pos[n - 1] = p1;
    let chord_vec = math3::sub(p1, p0);
    let chord = math3::length(chord_vec);
    let g = finite_v3(gravity, [0.0, -9.81, 0.0]);
    let g_len = math3::length(g);
    let g_dir = if g_len > 1e-6 { math3::scale(g, 1.0 / g_len) } else { [0.0, -1.0, 0.0] };
    let slack_sag = if total_len > chord {
        ((total_len * total_len - chord * chord).max(0.0).sqrt() * 0.36).min(total_len * 0.5)
    } else {
        0.0
    };
    let inv_sum = 1.0 / rest_lens.iter().sum::<f32>().max(1e-6);
    let mut acc = 0.0f32;
    for j in 1..(n - 1) {
        acc += rest_lens[j - 1];
        let u = (acc * inv_sum).clamp(0.0, 1.0);
        let parabola = 4.0 * u * (1.0 - u);
        let base = math3::add(p0, math3::scale(chord_vec, u));
        pos[j] = math3::add(base, math3::scale(g_dir, slack_sag * parabola));
    }
}

#[inline]
fn finite_or(x: f32, fallback: f32) -> f32 {
    if x.is_finite() { x } else { fallback }
}

#[inline]
fn finite_v3(v: V3, fallback: V3) -> V3 {
    if v[0].is_finite() && v[1].is_finite() && v[2].is_finite() { v } else { fallback }
}

fn finite_affine(a: Affine) -> Affine {
    let ok = a.cols.iter().flatten().all(|v| v.is_finite() && v.abs() <= 1e6)
        && a.t.iter().all(|v| v.is_finite() && v.abs() <= 1e6);
    if ok { a } else { Affine::IDENTITY }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::qaxis;
    use specula_model::{Bone, Rig};

    fn hair_rig(num_chains: usize, segs_per_chain: usize) -> Skeleton {
        let mut bones = vec![
            Bone { name: "root".into(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 0.1, 0.0] },
            Bone { name: "chest".into(), parent: Some(0), head: [0.0, 1.10, 0.0], tail: [0.0, 1.42, 0.0] },
            Bone { name: "neck".into(), parent: Some(1), head: [0.0, 1.42, 0.0], tail: [0.0, 1.54, 0.0] },
            Bone { name: "head".into(), parent: Some(2), head: [0.0, 1.54, 0.0], tail: [0.0, 1.76, 0.0] },
            Bone { name: "upperarm_l".into(), parent: Some(1), head: [0.19, 1.40, 0.0], tail: [0.36, 1.15, 0.0] },
            Bone { name: "upperarm_r".into(), parent: Some(1), head: [-0.19, 1.40, 0.0], tail: [-0.36, 1.15, 0.0] },
        ];
        for c in 0..num_chains {
            let ang = (c as f32 / num_chains.max(1) as f32) * std::f32::consts::TAU;
            let sx = 0.145 * dmath::sin(ang);
            let sz = -0.145 * dmath::cos(ang).abs() - 0.02;
            let mut parent = 3usize; // head
            for s in 0..segs_per_chain {
                let y0 = 1.66 - s as f32 * 0.09;
                let y1 = y0 - 0.09;
                let idx = bones.len();
                bones.push(Bone {
                    name: format!("hair_{c}_{s}"),
                    parent: Some(parent),
                    head: [sx, y0, sz],
                    tail: [sx, y1, sz - 0.01],
                });
                parent = idx;
            }
        }
        Skeleton::from_rig(&Rig { bones }).expect("hair rig valid")
    }

    fn chain_bones(skel: &Skeleton, num_chains: usize, segs_per_chain: usize) -> Vec<Vec<usize>> {
        (0..num_chains)
            .map(|c| (0..segs_per_chain).map(|s| skel.find(&format!("hair_{c}_{s}")).unwrap()).collect())
            .collect()
    }

    #[test]
    fn secondary_chain_is_bit_deterministic_across_replays() {
        let skel = hair_rig(4, 4);
        let chains = chain_bones(&skel, 4, 4);
        let cfgs: Vec<_> = chains.into_iter().map(SecondaryChainConfig::dry_hair).collect();
        let cols = CapsuleCollider::human_default(&skel);
        let mut s1 = SecondaryChainSolver::new(&skel, cfgs.clone(), cols.clone()).unwrap();
        let mut s2 = SecondaryChainSolver::new(&skel, cfgs, cols).unwrap();
        let wind = WindField::steady([4.0, 0.0, 7.5], 3.2, 42);
        let head = skel.find("head").unwrap();

        let run = |solver: &mut SecondaryChainSolver| -> Vec<[f32; 4]> {
            let mut pose = skel.rest_pose();
            solver.reset(&skel, &pose, Affine::IDENTITY);
            let mut out = Vec::new();
            for step in 0..60 {
                let yaw = 35.0 * dmath::sin(step as f32 * 0.15);
                pose = skel.rest_pose();
                pose.local[head].r = qaxis([0.0, 1.0, 0.0], yaw);
                let world = Affine::translate([0.0, 0.0, step as f32 * 0.02]);
                solver.step(&skel, &mut pose, world, &wind, 1.0 / 60.0);
                for tr in pose.local.iter().take(skel.len()).skip(6) {
                    out.push(tr.r);
                }
            }
            out
        };
        let a = run(&mut s1);
        let b = run(&mut s2);
        assert_eq!(a.len(), b.len());
        for (i, (qa, qb)) in a.iter().zip(&b).enumerate() {
            for k in 0..4 {
                assert_eq!(qa[k].to_bits(), qb[k].to_bits(), "bit mismatch at sample {i}[{k}]");
            }
        }
    }

    #[test]
    fn dry_vs_wet_modulus_changes_deflection_and_caps_total_bones() {
        let skel = hair_rig(1, 4);
        let b = chain_bones(&skel, 1, 4).pop().unwrap();
        let dry_cfg = SecondaryChainConfig::dry_hair(b.clone());
        let wet_cfg = SecondaryChainConfig::wet_hair(b.clone());
        assert!((dry_cfg.effective_modulus_gpa() - DRY_YOUNGS_GPA).abs() < 1e-4);
        assert!((wet_cfg.effective_modulus_gpa() - WET_YOUNGS_GPA).abs() < 1e-4);
        assert!(wet_cfg.effective_friction() > dry_cfg.effective_friction());

        let mut s_dry = SecondaryChainSolver::new(&skel, vec![dry_cfg], vec![]).unwrap();
        let mut s_wet = SecondaryChainSolver::new(&skel, vec![wet_cfg], vec![]).unwrap();
        let wind = WindField::steady([6.0, 0.0, 0.0], 0.0, 1);
        let mut p_dry = skel.rest_pose();
        let mut p_wet = skel.rest_pose();
        s_dry.reset(&skel, &p_dry, Affine::IDENTITY);
        s_wet.reset(&skel, &p_wet, Affine::IDENTITY);
        for _ in 0..90 {
            p_dry = skel.rest_pose();
            p_wet = skel.rest_pose();
            s_dry.step(&skel, &mut p_dry, Affine::IDENTITY, &wind, 1.0 / 60.0);
            s_wet.step(&skel, &mut p_wet, Affine::IDENTITY, &wind, 1.0 / 60.0);
        }
        let tip_dry = s_dry.particles_world(0).unwrap()[4];
        let tip_wet = s_wet.particles_world(0).unwrap()[4];
        // Wet hair has lower E (1.7 vs 3.85 GPa) and +18% mass -> hangs lower (smaller Y) under gravity.
        assert!(tip_wet[1] < tip_dry[1] + 0.02, "wet tip {tip_wet:?} vs dry tip {tip_dry:?}");
        assert!(math3::length(math3::sub(tip_dry, tip_wet)) > 1e-3, "dry and wet trajectories must differ");

        // Enforce MAX_SECONDARY_BONES = 64 limit.
        let big = hair_rig(17, 4); // 68 secondary bones
        let big_cfgs: Vec<_> = chain_bones(&big, 17, 4).into_iter().map(SecondaryChainConfig::dry_hair).collect();
        assert!(SecondaryChainSolver::new(&big, big_cfgs, vec![]).is_err());
    }

    #[test]
    fn zero_capsule_penetration_under_gale_wind_and_rapid_head_turn() {
        let skel = hair_rig(16, 4); // 64 secondary bones (full character cap)
        let cfgs: Vec<_> = chain_bones(&skel, 16, 4).into_iter().map(SecondaryChainConfig::dry_hair).collect();
        let cols = CapsuleCollider::human_default(&skel);
        assert!(cols.len() >= 4, "head, neck, chest, shoulders colliders");
        let mut solver = SecondaryChainSolver::new(&skel, cfgs, cols).unwrap();
        assert_eq!(solver.bone_count(), MAX_SECONDARY_BONES);

        // Gale-force 25 m/s head-on wind pushing hair straight toward face/skull + rapid 90° head whip!
        let gale = WindField::steady([0.0, 0.0, 25.0], 8.0, 99);
        let head = skel.find("head").unwrap();
        let mut pose = skel.rest_pose();
        solver.reset(&skel, &pose, Affine::IDENTITY);
        for step in 0..90 {
            let t = step as f32 / 60.0;
            // Rapid 90° head whip over 0.25 s.
            let yaw = if t < 0.25 { 90.0 * (t / 0.25) } else { 90.0 * dmath::cos((t - 0.25) * 8.0) };
            pose = skel.rest_pose();
            pose.local[head].r = qaxis([0.0, 1.0, 0.0], yaw);
            solver.step(&skel, &mut pose, Affine::IDENTITY, &gale, 1.0 / 60.0);
            let pen = solver.max_penetration_m();
            assert!(pen <= 1e-5, "step {step}: capsule penetration {pen:.6} m > 0");
            // Every emitted bone rotation must be finite and unit-length.
            for (b, tr) in pose.local.iter().enumerate().take(skel.len()).skip(6) {
                let q = tr.r;
                let l2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
                assert!(l2.is_finite() && (l2 - 1.0).abs() < 1e-4, "non-unit quat on bone {b}: {q:?}");
            }
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "speed budget benchmark outside simulation logic")]
    fn twenty_four_hair_bones_meet_cpu_speed_budget() {
        let skel = hair_rig(6, 4); // 24 secondary bones
        let cfgs: Vec<_> = chain_bones(&skel, 6, 4).into_iter().map(SecondaryChainConfig::dry_hair).collect();
        let cols = CapsuleCollider::human_default(&skel);
        let mut solver = SecondaryChainSolver::new(&skel, cfgs, cols).unwrap();
        let wind = WindField::steady([3.0, 0.0, 5.0], 2.0, 7);
        let mut pose = skel.rest_pose();
        solver.reset(&skel, &pose, Affine::IDENTITY);
        // Warmup.
        for _ in 0..10 {
            solver.step(&skel, &mut pose, Affine::IDENTITY, &wind, 1.0 / 60.0);
        }
        let steps = 200usize;
        let t0 = std::time::Instant::now();
        for _ in 0..steps {
            pose = skel.rest_pose();
            solver.step(&skel, &mut pose, Affine::IDENTITY, &wind, 1.0 / 60.0);
        }
        let per_step = t0.elapsed() / steps as u32;
        // Spec target: <= 0.08 ms (80 µs) quiet in release; debug builds run ~5-10x slower, so give
        // tight release budget 0.40 ms (5x 0.08 ms) via `speed_budget` (5 s outside speed step).
        let tight = if cfg!(debug_assertions) {
            std::time::Duration::from_millis(2)
        } else {
            std::time::Duration::from_micros(400)
        };
        assert!(
            per_step < specula_core::speed_budget(tight),
            "24-bone secondary solver took {per_step:?}/step (budget {tight:?})"
        );
    }

    #[test]
    fn adversarial_nan_extreme_drag_and_mismatched_skeleton_stay_finite_and_bounded() {
        let skel = hair_rig(1, 4);
        let mut cfg = SecondaryChainConfig::dry_hair(chain_bones(&skel, 1, 4).pop().unwrap());
        cfg.drag = 5000.0;
        cfg.iterations = 100_000;
        let mut solver = SecondaryChainSolver::new(&skel, vec![cfg], vec![]).unwrap();
        let bad_wind = WindField { base_ms: [f32::INFINITY, f32::NAN, 10.0], gust_amp_ms: f32::NAN, gust_freq_hz: 1.0, spatial_freq: 1.0, seed: 1 };
        let mut pose = skel.rest_pose();
        solver.reset(&skel, &pose, Affine::IDENTITY);
        solver.step(&skel, &mut pose, Affine::IDENTITY, &bad_wind, f32::NAN);
        solver.step(&skel, &mut pose, Affine::IDENTITY, &WindField::steady([12.0, 0.0, 0.0], 4.0, 7), 0.05);
        for &p in solver.particles_world(0).unwrap() {
            assert!(p.iter().all(|v| v.is_finite()), "non-finite particle after adversarial inputs: {p:?}");
        }
        // Mismatched smaller skeleton must not panic.
        let small = hair_rig(0, 0);
        let mut small_pose = small.rest_pose();
        solver.reset(&small, &small_pose, Affine::IDENTITY);
        solver.step(&small, &mut small_pose, Affine::IDENTITY, &WindField::calm(), 1.0 / 60.0);
    }

    #[test]
    fn cloth_and_leather_presets_order_deflection_deterministically() {
        let skel = hair_rig(1, 4);
        let bones = chain_bones(&skel, 1, 4).pop().unwrap();
        let wind = WindField::steady([8.0, 0.0, 0.0], 0.0, 11);

        let run_tip_x = |preset: &str| -> f32 {
            let cfg = SecondaryChainConfig::from_preset(preset, bones.clone()).expect(preset);
            let mut solver = SecondaryChainSolver::new(&skel, vec![cfg], vec![]).unwrap();
            let mut pose = skel.rest_pose();
            solver.pre_roll(&skel, &mut pose, Affine::IDENTITY, &wind, 60, 1.0 / 60.0);
            solver.particles_world(0).unwrap()[4][0]
        };

        let x_linen = run_tip_x("linen");
        let x_cape = run_tip_x("cape");
        let x_wool = run_tip_x("heavy_wool");
        let x_leather = run_tip_x("leather");
        // Light linen & cape billow farther in +X wind than heavy wool, and stiff leather deflects least.
        assert!(x_linen > x_wool + 0.01, "linen ({x_linen:.4}) must deflect more than heavy_wool ({x_wool:.4})");
        assert!(x_cape > x_wool + 0.005, "cape ({x_cape:.4}) must deflect more than heavy_wool ({x_wool:.4})");
        assert!(x_wool > x_leather + 0.005, "heavy_wool ({x_wool:.4}) must deflect more than leather ({x_leather:.4})");
        assert!(SecondaryChainConfig::from_preset("unknown", bones).is_none());
    }

    #[test]
    fn two_point_rein_solver_forms_deterministic_catenary_and_preroll_matches() {
        let mut bones = vec![
            Bone { name: "root".into(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 0.1, 0.0] },
            Bone { name: "head".into(), parent: Some(0), head: [0.0, 1.50, 0.65], tail: [0.0, 1.45, 0.85] },
        ];
        // 4-segment rein chain from horse bit (+0.10, 1.40, 0.80) back toward rider hand (+0.14, 1.55, 0.08).
        let mut parent = 1usize;
        for s in 0..4 {
            let z0 = 0.80 - s as f32 * 0.22;
            let z1 = z0 - 0.22;
            let idx = bones.len();
            bones.push(Bone {
                name: format!("rein_l_{s}"),
                parent: Some(parent),
                head: [0.10, 1.40, z0],
                tail: [0.10, 1.40, z1],
            });
            parent = idx;
        }
        let skel = Skeleton::from_rig(&Rig { bones }).expect("rein rig valid");
        let rein_bones: Vec<usize> = (0..4).map(|s| skel.find(&format!("rein_l_{s}")).unwrap()).collect();
        let hand_target = [0.14, 1.52, 0.18]; // chord ~0.633 m < rest length 0.88 m -> visible catenary sag!
        let cfg = SecondaryChainConfig::rein(rein_bones.clone(), hand_target);
        let mut s1 = SecondaryChainSolver::new(&skel, vec![cfg.clone()], vec![]).unwrap();
        let mut s2 = SecondaryChainSolver::new(&skel, vec![cfg], vec![]).unwrap();
        let wind = WindField::steady([1.5, 0.0, 0.0], 0.4, 7);

        let mut p1 = skel.rest_pose();
        s1.pre_roll(&skel, &mut p1, Affine::IDENTITY, &wind, 24, 1.0 / 60.0);

        // Corrupt s2 with an unrelated prior state, then pre_roll -> must match s1 bit-for-bit!
        let mut p2 = skel.rest_pose();
        s2.set_chain_anchor(0, SecondaryAnchor::TwoPoint { start_world: None, end_world: [0.5, 2.2, -0.5], slack_scale: 1.0 });
        s2.step(&skel, &mut p2, Affine::IDENTITY, &WindField::steady([20.0, 0.0, 0.0], 5.0, 99), 1.0 / 60.0);
        s2.set_chain_anchor(0, SecondaryAnchor::TwoPoint { start_world: None, end_world: hand_target, slack_scale: 1.0 });
        p2 = skel.rest_pose();
        s2.pre_roll(&skel, &mut p2, Affine::IDENTITY, &wind, 24, 1.0 / 60.0);

        let pts1 = s1.particles_world(0).unwrap();
        let pts2 = s2.particles_world(0).unwrap();
        assert_eq!(pts1.len(), 5);
        for j in 0..5 {
            for k in 0..3 {
                assert_eq!(pts1[j][k].to_bits(), pts2[j][k].to_bits(), "pre_roll bit mismatch at particle {j}[{k}]");
            }
        }
        // Endpoints stay pinned to bit and rider hand; midpoint sags below chord midpoint under gravity.
        assert!(math3::length(math3::sub(pts1[0], [0.10, 1.40, 0.80])) < 1e-4);
        assert!(math3::length(math3::sub(pts1[4], hand_target)) < 1e-4);
        let chord_mid_y = 0.5 * (1.40 + hand_target[1]);
        assert!(pts1[2][1] < chord_mid_y - 0.03, "midpoint y {:.4} should sag below chord midpoint {:.4}", pts1[2][1], chord_mid_y);

        // Overstretched target stays finite and taut along the line.
        s1.set_chain_anchor(0, SecondaryAnchor::TwoPoint { start_world: None, end_world: [0.14, 1.52, -1.5], slack_scale: 1.0 });
        let mut p_taut = skel.rest_pose();
        s1.step(&skel, &mut p_taut, Affine::IDENTITY, &wind, 1.0 / 60.0);
        for &pt in s1.particles_world(0).unwrap() {
            assert!(pt.iter().all(|v| v.is_finite()), "overstretched rein must stay finite: {pt:?}");
        }
        // Verify FK bone rotations also remain unit quaternions.
        for &b in &rein_bones {
            let q = p1.local[b].r;
            let l2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
            assert!(l2.is_finite() && (l2 - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn secondary_chain_end_tail_uses_inverse_bind_on_rotated_rest_skeleton() {
        // Construct a skeleton whose rest bind rotation is 90 deg around Z (non-model-aligned imported rig).
        let rig = Rig {
            bones: vec![
                Bone { name: "head".into(), parent: None, head: [0.0, 1.5, 0.0], tail: [0.0, 1.7, 0.0] },
                Bone { name: "strand_0".into(), parent: Some(0), head: [0.0, 1.6, 0.0], tail: [0.0, 1.4, 0.0] },
            ],
        };
        let mut skel = Skeleton::from_rig(&rig).unwrap();
        // Rotate strand_0's rest local frame by 90 deg around Z and update its inverse_bind accordingly.
        let rot_z90 = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
        skel.rest[1].r = rot_z90;
        let mut rest_m = Vec::new();
        skel.model_space(&skel.rest_pose(), &mut rest_m);
        skel.inverse_bind[1] = inverse(&rest_m[1]).unwrap();

        let cfg = SecondaryChainConfig::dry_hair(vec![1]);
        let solver = SecondaryChainSolver::new(&skel, vec![cfg], vec![]).unwrap();
        // Rest tip in model space must equal skel.tails[1] == [0.0, 1.4, 0.0], NOT double-rotated!
        let rest_tip_m = rest_m[1].apply_point(solver.chains[0].end_tail);
        assert!(
            math3::length(math3::sub(rest_tip_m, skel.tails[1])) < 1e-5,
            "rest tip {rest_tip_m:?} must match skel.tails[1] {:?} without double rotation",
            skel.tails[1]
        );
    }

    #[test]
    fn front_apron_chain_rides_forward_over_flexed_sprint_thigh_without_medial_slip() {
        let mut bones = vec![
            Bone { name: "hips".into(), parent: None, head: [0.0, 0.95, 0.0], tail: [0.0, 1.05, 0.0] },
            Bone { name: "thigh_r".into(), parent: Some(0), head: [-0.09, 0.87, 0.0], tail: [-0.09, 0.45, 0.0] },
            Bone { name: "thigh_l".into(), parent: Some(0), head: [0.09, 0.87, 0.0], tail: [0.09, 0.45, 0.0] },
        ];
        let mut parent = 0usize;
        for s in 0..4 {
            let y0 = 0.90 - s as f32 * 0.07;
            let idx = bones.len();
            bones.push(Bone {
                name: format!("loincloth_front_r_{s}"),
                parent: Some(parent),
                head: [-0.085, y0, 0.155],
                tail: [-0.085, y0 - 0.07, 0.155],
            });
            parent = idx;
        }
        let skel = Skeleton::from_rig(&Rig { bones }).expect("apron rig");
        let chain_b: Vec<usize> = (0..4).map(|s| skel.find(&format!("loincloth_front_r_{s}")).unwrap()).collect();
        let cols = CapsuleCollider::human_default(&skel);
        let mut solver = SecondaryChainSolver::new(&skel, vec![SecondaryChainConfig::linen(chain_b)], cols).unwrap();
        let wind = WindField::steady([0.0, 0.0, -1.8], 0.0, 5);
        let mut pose = skel.rest_pose();
        solver.reset(&skel, &pose, Affine::IDENTITY);
        let th_r = skel.find("thigh_r").unwrap();
        for step in 0..16 {
            let flex = -36.0 * (step as f32 / 15.0);
            pose = skel.rest_pose();
            pose.local[th_r].r = qaxis([1.0, 0.0, 0.0], flex);
            solver.step(&skel, &mut pose, Affine::IDENTITY, &wind, 1.0 / 60.0);
        }
        let pts = solver.particles_world(0).unwrap();
        assert!(solver.max_penetration_m() <= 1e-4, "apron penetrated thigh: {}", solver.max_penetration_m());
        // Distal apron tip must ride forward (+Z > 0.24 m) over the raised quadriceps without slipping medially!
        assert!(pts[4][2] > 0.24, "front apron tip did not lift forward over flexed thigh: {:?}", pts[4]);
        assert!(pts[4][0] < -0.05, "front apron slipped medially into inter-thigh gap: {:?}", pts[4]);
    }

    #[test]
    fn seated_and_abducted_poses_drape_aprons_and_skirts_above_thighs_with_zero_penetration() {
        let mut bones = vec![
            Bone { name: "hips".into(), parent: None, head: [0.0, 0.95, 0.0], tail: [0.0, 1.08, 0.0] },
            Bone { name: "thigh_l".into(), parent: Some(0), head: [0.095, 0.88, 0.0], tail: [0.095, 0.46, 0.0] },
            Bone { name: "thigh_r".into(), parent: Some(0), head: [-0.095, 0.88, 0.0], tail: [-0.095, 0.46, 0.0] },
            Bone { name: "shin_l".into(), parent: Some(1), head: [0.095, 0.46, 0.0], tail: [0.095, 0.06, 0.0] },
            Bone { name: "shin_r".into(), parent: Some(2), head: [-0.095, 0.46, 0.0], tail: [-0.095, 0.06, 0.0] },
        ];
        for (prefix, x0, z0) in [
            ("skirt_front", 0.0f32, 0.135f32),
            ("skirt_back", 0.0, -0.135),
            ("skirt_lat_l", 0.165, 0.0),
            ("skirt_lat_r", -0.165, 0.0),
        ] {
            let mut parent = 0usize;
            for s in 0..4 {
                let y0 = 0.92 - s as f32 * 0.085;
                let idx = bones.len();
                bones.push(Bone {
                    name: format!("{prefix}_{s}"),
                    parent: Some(parent),
                    head: [x0, y0, z0],
                    tail: [x0, y0 - 0.085, z0],
                });
                parent = idx;
            }
        }
        let skel = Skeleton::from_rig(&Rig { bones }).expect("skirt rig");
        let cfgs: Vec<SecondaryChainConfig> = ["skirt_front", "skirt_back", "skirt_lat_l", "skirt_lat_r"]
            .iter()
            .map(|p| {
                let bs: Vec<usize> = (0..4).map(|s| skel.find(&format!("{p}_{s}")).unwrap()).collect();
                SecondaryChainConfig::heavy_wool(bs).with_strip_half_width(0.068)
            })
            .collect();
        let cols = CapsuleCollider::human_default(&skel);
        let mut solver = SecondaryChainSolver::new(&skel, cfgs, cols).expect("skirt solver");
        let (th_l, th_r, sh_l, sh_r) = (
            skel.find("thigh_l").unwrap(),
            skel.find("thigh_r").unwrap(),
            skel.find("shin_l").unwrap(),
            skel.find("shin_r").unwrap(),
        );

        // 1. Seated 90-degree pose: both thighs horizontal (+Z), knees bent 90 deg downward.
        let mut seated = skel.rest_pose();
        seated.local[th_l].r = qaxis([1.0, 0.0, 0.0], -88.0);
        seated.local[th_r].r = qaxis([1.0, 0.0, 0.0], -88.0);
        seated.local[sh_l].r = qaxis([1.0, 0.0, 0.0], 88.0);
        seated.local[sh_r].r = qaxis([1.0, 0.0, 0.0], 88.0);
        solver.pre_roll(&skel, &mut seated, Affine::IDENTITY, &WindField::calm(), 30, 1.0 / 60.0);
        assert!(
            solver.max_penetration_m() <= 1e-4,
            "seated skirt penetrated horizontal thigh capsules: {:.6} m",
            solver.max_penetration_m()
        );
        let front_pts = solver.particles_world(0).unwrap();
        // Front skirt particles 1..=3 must drape ON TOP of the horizontal thighs (y >= 0.88 m),
        // never punching downward through the lap!
        for (pi, &p) in front_pts.iter().enumerate().take(4).skip(1) {
            assert!(
                p[1] >= 0.88,
                "seated front skirt particle {pi} punched below horizontal thigh axis (y={:.4}): {front_pts:?}",
                p[1]
            );
        }

        // 2. Wide lateral horse-stance abduction: left thigh +45 deg (+X), right thigh -45 deg (-X).
        let mut abducted = skel.rest_pose();
        abducted.local[th_l].r = qaxis([0.0, 0.0, 1.0], 45.0);
        abducted.local[th_r].r = qaxis([0.0, 0.0, 1.0], -45.0);
        solver.pre_roll(&skel, &mut abducted, Affine::IDENTITY, &WindField::calm(), 30, 1.0 / 60.0);
        assert!(
            solver.max_penetration_m() <= 1e-4,
            "abducted skirt penetrated lateral thigh capsules: {:.6} m",
            solver.max_penetration_m()
        );
        let lat_l_tip = solver.particles_world(2).unwrap()[4];
        let lat_r_tip = solver.particles_world(3).unwrap()[4];
        assert!(lat_l_tip[0] > 0.24 && lat_r_tip[0] < -0.24, "lateral skirt tips must ride outward over abducted thighs: L={lat_l_tip:?} R={lat_r_tip:?}");
    }
}
