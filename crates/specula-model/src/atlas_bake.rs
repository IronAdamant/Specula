//! Deterministic procedural anatomical UV-atlas baker (`docs/design/REALISM_SIGHT_HANDLES.md`
//! §2.2–2.3): human skin, eyes and creature coats baked into RGBA8 PBR [`TextureSet`]s.
//!
//! **How a bake works, from first principles.** A character's mesh already carries clean,
//! non-overlapping `[0..1]²` UV islands (`homo::forma`, `homo::caput`, `nervus::planum_data`).
//! Every texel of the atlas is the image of at most one surface point, so the baker:
//! 1. *rasterizes* each triangle in UV space and interpolates the 3D position, normal, vertex
//!    colour, oral tag, cavity and texel footprint at the texel centre (a "G-buffer");
//! 2. *dilates* the islands by [`GUTTER`] texels (each empty texel copies its first covered
//!    neighbour in a fixed order) so mipmaps never bleed background across seams;
//! 3. *shades* each texel from its 3D point relative to anatomical landmarks (the rules live in
//!    `atlas_bake/layers.rs`), so the look follows the body through every morph and scale;
//! 4. turns the per-texel micro height into a tangent-space normal map (x = +u, y = towards the
//!    top row, as [`TextureSet::normal`]) and packs glTF ORM (`R` cavity AO, `G` roughness,
//!    `B` metallic 0).
//!
//! **Determinism (F2).** Only IEEE basic operations, `sqrt`, [`crate::dmath`] and integer hashes;
//! rows are split by index across threads and written in place (the `texgraph` pattern), so the
//! bits never depend on the thread count. Background texels have alpha 0, island texels 255.

use std::collections::BTreeMap;
use std::sync::Arc;

use specula_core::hash::StableHasher;

use crate::dmath;
use crate::math3::{self, V3};
use crate::shape::{Rgba, Shape, TAG_NAIL, TAG_ORAL};
use crate::texgraph::TextureSet;

mod facies_detail;
mod layers;
pub mod wrinkle;

pub use crate::knobs::{SurfaceTier, ATLAS_SIZES};

/// Most entries an [`AtlasCache`] keeps (least recently used goes first).
pub const MAX_ATLAS_CACHE: usize = 64;
/// Most triangles one bake rasterizes.
pub const MAX_ATLAS_TRIS: usize = 1 << 21;
/// Most landmarks one skin bake reads.
pub const MAX_ATLAS_LANDMARKS: usize = 256;
/// UV island gutter, in texels, filled by dilation.
pub const GUTTER: usize = 4;

/// The concrete tier and atlas size: an explicit tier always wins; `Auto` is `Atlas` on a
/// discrete adapter and `Parts` otherwise. Size: `atlas_size` when it is one of
/// [`ATLAS_SIZES`], else 512 for `Atlas` and 256 for `Parts`.
pub fn resolve_tier(tier: SurfaceTier, adapter_is_discrete: bool, atlas_size: Option<u32>) -> (SurfaceTier, u32) {
    let tier = match tier {
        SurfaceTier::Auto if adapter_is_discrete => SurfaceTier::Atlas,
        SurfaceTier::Auto => SurfaceTier::Parts,
        t => t,
    };
    let default = if tier == SurfaceTier::Atlas { 512 } else { 256 };
    (tier, atlas_size.filter(|s| ATLAS_SIZES.contains(s)).unwrap_or(default))
}

/// What a creature's coat is made of (micro normals and roughness of [`bake_creature_atlas`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CoatKind {
    #[default]
    Fur,
    Scales,
    Feathers,
    Chitin,
    Hide,
}

impl CoatKind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "fur" => Self::Fur,
            "scales" => Self::Scales,
            "feathers" => Self::Feathers,
            "chitin" => Self::Chitin,
            "hide" => Self::Hide,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fur => "fur",
            Self::Scales => "scales",
            Self::Feathers => "feathers",
            Self::Chitin => "chitin",
            Self::Hide => "hide",
        }
    }
}

/// The knobs of a bake. `threads` changes only the speed, never the bits (and is not hashed).
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasConfig {
    pub tier: SurfaceTier,
    /// One of [`ATLAS_SIZES`].
    pub size: u32,
    pub seed: u64,
    /// Freckle/mottling intensity 0..1 (0.15 realistic, 0 anime).
    pub freckles: f32,
    /// Hemoglobin flush intensity 0..1.
    pub blush: f32,
    /// Pore size multiplier 0.25..4.
    pub pore_scale: f32,
    /// Feathered facial beard/stubble follicle shadow intensity 0..1 (0.0 clean-shaven).
    pub stubble: f32,
    pub coat_kind: CoatKind,
    pub threads: usize,
}

impl Default for AtlasConfig {
    fn default() -> Self {
        AtlasConfig { tier: SurfaceTier::Auto, size: 512, seed: 0, freckles: 0.15, blush: 0.5, pore_scale: 1.0, stubble: 0.0, coat_kind: CoatKind::Fur, threads: 1 }
    }
}

impl AtlasConfig {
    pub fn validate(&self) -> Result<(), AtlasError> {
        check_size(self.size)?;
        for (field, value, min, max) in [("freckles", self.freckles, 0.0, 1.0), ("blush", self.blush, 0.0, 1.0), ("pore_scale", self.pore_scale, 0.25, 4.0), ("stubble", self.stubble, 0.0, 1.0)] {
            if !(min..=max).contains(&value) {
                return Err(AtlasError::Range { field, value, min, max });
            }
        }
        Ok(())
    }
}

/// Why a bake was refused (machine-readable, AGENTS rule 5).
#[derive(Clone, Debug, PartialEq)]
pub enum AtlasError {
    /// Not one of [`ATLAS_SIZES`].
    Size(u32),
    Range { field: &'static str, value: f32, min: f32, max: f32 },
    /// A per-vertex or per-triangle slice of the wrong length.
    Length { field: &'static str, expected: usize, got: usize },
    /// A triangle names a vertex that does not exist.
    Index { tri: usize, vertex: u32 },
    Limit { field: &'static str, limit: usize, got: usize },
}

impl std::fmt::Display for AtlasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Size(s) => write!(f, "atlas size {s} is not one of 256, 512, 1024"),
            Self::Range { field, value, min, max } => write!(f, "{field} = {value} is outside {min}..={max}"),
            Self::Length { field, expected, got } => write!(f, "{field} has {got} entries, expected {expected}"),
            Self::Index { tri, vertex } => write!(f, "triangle {tri} names missing vertex {vertex}"),
            Self::Limit { field, limit, got } => write!(f, "{field}: {got} is over the limit {limit}"),
        }
    }
}

impl std::error::Error for AtlasError {}

/// A named anatomical point (Lane 2's `ModelLandmark` maps onto this: name, rest position,
/// radius). `radius_m` 0 means "use the anatomical default".
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasLandmark {
    pub name: String,
    pub pos: [f32; 3],
    pub radius_m: f32,
}

/// The mesh a bake reads. `normals` and `colors` are per vertex or empty (normals are then
/// area-weighted from the triangles, colours white); `tags` per triangle or empty.
#[derive(Clone, Copy, Debug)]
pub struct AtlasMesh<'a> {
    pub positions: &'a [V3],
    pub normals: &'a [V3],
    /// sRGB vertex colours.
    pub colors: &'a [Rgba],
    pub tris: &'a [[u32; 3]],
    /// Face-varying corner UVs, one triple per triangle.
    pub tri_uvs: &'a [[[f32; 2]; 3]],
    /// Per-triangle [`crate::shape`] tags ([`TAG_ORAL`] marks the mouth interior).
    pub tags: &'a [u8],
}

impl<'a> AtlasMesh<'a> {
    /// A [`Shape`] and its face-varying UVs (`BuiltBody::body_tri_uvs`, `BuiltHead::head_tri_uvs`,
    /// `BuiltPlanBody::body_tri_uvs`).
    pub fn of_shape(shape: &'a Shape, tri_uvs: &'a [[[f32; 2]; 3]]) -> Self {
        AtlasMesh { positions: &shape.positions, normals: &[], colors: &shape.colors, tris: &shape.tris, tri_uvs, tags: &shape.tags }
    }

    fn check(&self) -> Result<(), AtlasError> {
        let (nv, nt) = (self.positions.len(), self.tris.len());
        if nt > MAX_ATLAS_TRIS {
            return Err(AtlasError::Limit { field: "tris", limit: MAX_ATLAS_TRIS, got: nt });
        }
        for (field, got, expected, optional) in [("normals", self.normals.len(), nv, true), ("colors", self.colors.len(), nv, true), ("tri_uvs", self.tri_uvs.len(), nt, false), ("tags", self.tags.len(), nt, true)] {
            if got != expected && !(optional && got == 0) {
                return Err(AtlasError::Length { field, expected, got });
            }
        }
        for (tri, t) in self.tris.iter().enumerate() {
            if let Some(&vertex) = t.iter().find(|&&v| v as usize >= nv) {
                return Err(AtlasError::Index { tri, vertex });
            }
        }
        Ok(())
    }
}

/// The look of a human skin bake.
#[derive(Clone, Copy, Debug)]
pub struct SkinLook<'a> {
    pub landmarks: &'a [AtlasLandmark],
    /// sRGB skin tone (its luminance sets the Fitzpatrick melanin level).
    pub skin_base: Rgba,
    pub lip_color: Rgba,
    /// Anime skin: no pores, no freckles, no mottling (cel-smooth).
    pub style_anime: bool,
}

/// Content key of a bake: canonical geometry, UVs, tags, colours, landmarks, look, tier, size
/// and seed (`kind` names the baker, e.g. `"skin"`, `"creature"`). `threads` is not hashed.
pub fn atlas_key(kind: &str, mesh: &AtlasMesh, look: Option<&SkinLook>, cfg: &AtlasConfig) -> u64 {
    let mut h = StableHasher::with_seed(0x6174_6c61_735f_6b79);
    h.write_str(kind);
    for list in [mesh.positions, mesh.normals] {
        h.write_u64(list.len() as u64);
        list.iter().flatten().for_each(|&v| h.write_f32(v + 0.0));
    }
    h.write_u64(mesh.colors.len() as u64);
    mesh.colors.iter().flatten().for_each(|&v| h.write_f32(v + 0.0));
    h.write_u64(mesh.tris.len() as u64);
    mesh.tris.iter().flatten().for_each(|&i| h.write_u32(i));
    mesh.tri_uvs.iter().flatten().flatten().for_each(|&v| h.write_f32(v + 0.0));
    h.write_bytes(mesh.tags);
    if let Some(l) = look {
        h.write_u64(l.landmarks.len() as u64);
        for m in l.landmarks {
            h.write_str(&m.name);
            m.pos.iter().chain([&m.radius_m]).for_each(|&v| h.write_f32(v + 0.0));
        }
        l.skin_base.iter().chain(&l.lip_color).for_each(|&v| h.write_f32(v + 0.0));
        h.write_bool(l.style_anime);
    }
    h.write_str(cfg.tier.name());
    h.write_u32(cfg.size);
    h.write_u64(cfg.seed);
    [cfg.freckles, cfg.blush, cfg.pore_scale, cfg.stubble].iter().for_each(|&v| h.write_f32(v + 0.0));
    h.write_str(cfg.coat_kind.as_str());
    h.finish()
}

/// Content key of an eye bake (same inputs as [`bake_eye_atlas`]).
pub fn eye_atlas_key(iris_color: Rgba, sclera_color: Rgba, iris_ratio: f32, size: u32, seed: u64) -> u64 {
    let mut h = StableHasher::with_seed(0x6579_655f_6b79);
    iris_color.iter().chain(&sclera_color).chain([&iris_ratio]).for_each(|&v| h.write_f32(v + 0.0));
    h.write_u32(size);
    h.write_u64(seed);
    h.finish()
}

/// Bounded content-hash cache of bakes: a repeated build or look iteration reuses the `Arc`.
#[derive(Debug)]
pub struct AtlasCache {
    map: BTreeMap<u64, (u64, Arc<TextureSet>)>,
    tick: u64,
    cap: usize,
}

impl Default for AtlasCache {
    fn default() -> Self {
        AtlasCache::new(MAX_ATLAS_CACHE)
    }
}

impl AtlasCache {
    /// Keeps at most `cap` entries (clamped to 1..=[`MAX_ATLAS_CACHE`]).
    pub fn new(cap: usize) -> Self {
        AtlasCache { map: BTreeMap::new(), tick: 0, cap: cap.clamp(1, MAX_ATLAS_CACHE) }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn get(&self, key: u64) -> Option<Arc<TextureSet>> {
        self.map.get(&key).map(|e| e.1.clone())
    }

    /// Returns the cached bake for `key` and marks it most-recently used.
    pub fn touch(&mut self, key: u64) -> Option<Arc<TextureSet>> {
        self.tick += 1;
        let e = self.map.get_mut(&key)?;
        e.0 = self.tick;
        Some(e.1.clone())
    }

    /// The cached bake for `key`, or runs `bake` and keeps its result (evicting the least
    /// recently used entry when full; ties never happen, every touch takes a new tick).
    pub fn get_or_bake<E>(&mut self, key: u64, bake: impl FnOnce() -> Result<TextureSet, E>) -> Result<Arc<TextureSet>, E> {
        self.tick += 1;
        if let Some(e) = self.map.get_mut(&key) {
            e.0 = self.tick;
            return Ok(e.1.clone());
        }
        let set = Arc::new(bake()?);
        let victim = (self.map.len() >= self.cap).then(|| self.map.iter().min_by_key(|(_, e)| e.0).map(|(k, _)| *k)).flatten();
        if let Some(old) = victim {
            self.map.remove(&old);
        }
        self.map.insert(key, (self.tick, set.clone()));
        Ok(set)
    }

    /// Inserts a pre-baked entry under `key` (evicting LRU if full) and returns the stored `Arc`.
    pub fn insert(&mut self, key: u64, set: Arc<TextureSet>) -> Arc<TextureSet> {
        self.tick += 1;
        if let Some(e) = self.map.get_mut(&key) {
            e.0 = self.tick;
            return e.1.clone();
        }
        let victim = (self.map.len() >= self.cap).then(|| self.map.iter().min_by_key(|(_, e)| e.0).map(|(k, _)| *k)).flatten();
        if let Some(old) = victim {
            self.map.remove(&old);
        }
        self.map.insert(key, (self.tick, set.clone()));
        set
    }
}

/// Process-wide content-hash cache shared across recipe builds so repeated builds and look tweaks
/// reuse identical skin, eye, creature-coat, and `pilus` strand-card atlases without re-baking.
pub fn shared_atlas_cache() -> &'static std::sync::Mutex<AtlasCache> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<AtlasCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(AtlasCache::default()))
}

/// Looks up `key` in [`shared_atlas_cache`] (updating LRU recency on hit); on a miss, runs `bake`
/// *without* holding the cache lock so concurrent model builds never serialize on one another,
/// then inserts the result.
pub fn get_or_bake_shared<E>(key: u64, bake: impl FnOnce() -> Result<TextureSet, E>) -> Result<Arc<TextureSet>, E> {
    {
        let mut cache = shared_atlas_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.touch(key) {
            return Ok(hit);
        }
    }
    let set = Arc::new(bake()?);
    let mut cache = shared_atlas_cache().lock().unwrap_or_else(|e| e.into_inner());
    Ok(cache.insert(key, set))
}

/// One rasterized texel: the surface point it shows. `ring` 0 = background, 1 = inside an
/// island, `k + 1` = filled by dilation pass `k`.
#[derive(Clone, Copy, Debug, Default)]
struct Texel {
    p: V3,
    n: V3,
    c: Rgba,
    uv: [f32; 2],
    /// Metres of surface per texel (isotropic area footprint).
    fp: f32,
    /// Worst-axis Jacobian footprint `max(fp, |dp/du|, |dp/dv|)` for isotropic 3D pore Nyquist AA.
    fp_max: f32,
    /// Interpolated vertex concavity (> 0 in creases).
    cav: f32,
    oral: bool,
    ring: u8,
}

/// A shaded texel: sRGB albedo, micro height (m), cavity AO and roughness (0..1).
#[derive(Clone, Copy, Debug, Default)]
struct Shaded {
    albedo: Rgba,
    height: f32,
    ao: f32,
    rough: f32,
}

/// Human skin atlas of [`SkinLook`] over `mesh` (`homo_body`, `homo_head`).
pub fn bake_human_skin_atlas(mesh: &AtlasMesh, look: &SkinLook, cfg: &AtlasConfig) -> Result<TextureSet, AtlasError> {
    cfg.validate()?;
    if look.landmarks.len() > MAX_ATLAS_LANDMARKS {
        return Err(AtlasError::Limit { field: "landmarks", limit: MAX_ATLAS_LANDMARKS, got: look.landmarks.len() });
    }
    let skin = layers::Skin::new(look, cfg);
    bake_mesh("atlas_skin", mesh, cfg, look.skin_base, 1.15, &|t| skin.shade(t))
}

/// Creature coat atlas over `mesh` (`body_plan`), coat from `cfg.coat_kind`.
pub fn bake_creature_atlas(mesh: &AtlasMesh, cfg: &AtlasConfig) -> Result<TextureSet, AtlasError> {
    cfg.validate()?;
    let mean = mean_color(mesh.colors);
    bake_mesh("atlas_creature", mesh, cfg, mean, 0.45, &|t| layers::creature(t, cfg.coat_kind, cfg.seed))
}

/// Eye atlas in `homo::caput`'s polar UVs (u azimuth, v = polar angle / 180°, v = 0 the pupil
/// pole). `iris_ratio` is clamped to caput's 0.25..0.65.
pub fn bake_eye_atlas(iris_color: Rgba, sclera_color: Rgba, iris_ratio: f32, size: u32, seed: u64) -> Result<TextureSet, AtlasError> {
    check_size(size)?;
    if !iris_ratio.is_finite() {
        return Err(AtlasError::Range { field: "iris_ratio", value: iris_ratio, min: 0.25, max: 0.65 });
    }
    let s = size as usize;
    let iris_v = dmath::asin(iris_ratio.clamp(0.25, 0.65)) / std::f32::consts::PI;
    let px: Vec<(Shaded, [f32; 3])> = rows(s, 4, &|y, row: &mut [(Shaded, [f32; 3])]| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = layers::eye(((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32), iris_color, sclera_color, iris_v, seed);
        }
    });
    let n: Vec<[f32; 3]> = px.iter().map(|p| p.1).collect();
    let sh: Vec<Shaded> = px.iter().map(|p| p.0).collect();
    Ok(pack("atlas_eye", size, &sh, &n, &vec![1u8; s * s], (s * s) as u64 * 30))
}

fn check_size(size: u32) -> Result<(), AtlasError> {
    if ATLAS_SIZES.contains(&size) { Ok(()) } else { Err(AtlasError::Size(size)) }
}

fn mean_color(colors: &[Rgba]) -> Rgba {
    let mut m = [0.0f32; 4];
    colors.iter().for_each(|c| (0..4).for_each(|i| m[i] += c[i]));
    let k = 1.0 / colors.len().max(1) as f32;
    if colors.is_empty() { [0.5, 0.5, 0.5, 1.0] } else { [m[0] * k, m[1] * k, m[2] * k, 1.0] }
}

/// Bakes the companion 4-zone procedural dynamic FACS wrinkle height atlas (`forehead`, `glabella`,
/// `crowsfeet`, `nasolabial`) aligned 1:1 to a human skin UV atlas.
pub fn bake_skin_wrinkle_atlas(
    mesh: &AtlasMesh,
    landmarks: &[AtlasLandmark],
    cfg: &AtlasConfig,
) -> Result<wrinkle::WrinkleAtlas, AtlasError> {
    mesh.check()?;
    let s = cfg.size as usize;
    let mut g = rasterize(mesh, s, cfg.threads, [0.5, 0.5, 0.5, 1.0]);
    for pass in 1..=GUTTER as u8 {
        let src = g;
        g = rows(s, cfg.threads, &|y, row: &mut [Texel]| layers::dilate_row(&src, s, y, pass, row));
    }
    let h = landmarks
        .iter()
        .find(|m| m.name == "head.face.vertex")
        .zip(landmarks.iter().find(|m| m.name == "head.face.menton"))
        .map_or(0.12f32, |(v, m)| ((v.pos[1] - m.pos[1]) * 0.52).clamp(0.06, 0.25));
    let encoded: Vec<[u8; 4]> = rows(s, cfg.threads, &|y, row: &mut [[u8; 4]]| {
        for (x, o) in row.iter_mut().enumerate() {
            let t = &g[y * s + x];
            if t.ring == 0 {
                *o = [128, 128, 128, 128];
            } else {
                let q = [t.p[0].abs(), t.p[1], t.p[2]];
                let n = [if t.p[0] < 0.0 { -t.n[0] } else { t.n[0] }, t.n[1], t.n[2]];
                *o = wrinkle::WrinkleAtlas::encode(wrinkle::WrinkleAtlas::eval_point(landmarks, h, q, n));
            }
        }
    });
    let mut zones = Vec::with_capacity(s * s * 4);
    for px in encoded {
        zones.extend_from_slice(&px);
    }
    Ok(wrinkle::WrinkleAtlas { size: cfg.size, zones })
}

/// Rasterize, dilate, shade, derive normals, pack. `gain` scales micro height into slope.
fn bake_mesh(name: &str, mesh: &AtlasMesh, cfg: &AtlasConfig, background: Rgba, gain: f32, shade: &(dyn Fn(&Texel) -> Shaded + Sync)) -> Result<TextureSet, AtlasError> {
    mesh.check()?;
    let s = cfg.size as usize;
    let mut g = rasterize(mesh, s, cfg.threads, background);
    for pass in 1..=GUTTER as u8 {
        let src = g;
        g = rows(s, cfg.threads, &|y, row: &mut [Texel]| layers::dilate_row(&src, s, y, pass, row));
    }
    let bg = Shaded { albedo: background, height: 0.0, ao: 1.0, rough: 0.5 };
    let sh: Vec<Shaded> = rows(s, cfg.threads, &|y, row: &mut [Shaded]| {
        for (x, o) in row.iter_mut().enumerate() {
            let t = &g[y * s + x];
            *o = if t.ring == 0 { bg } else { shade(t) };
        }
    });
    let normals: Vec<[f32; 3]> = rows(s, cfg.threads, &|y, row: &mut [[f32; 3]]| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = layers::height_normal(&g, &sh, s, x, y, gain);
        }
    });
    let rings: Vec<u8> = g.iter().map(|t| t.ring).collect();
    Ok(pack(name, cfg.size, &sh, &normals, &rings, (s * s) as u64 * 60 + mesh.tris.len() as u64 * 8))
}

fn to8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn pack(name: &str, size: u32, sh: &[Shaded], normals: &[[f32; 3]], rings: &[u8], work: u64) -> TextureSet {
    let n = sh.len();
    let (mut base, mut nrm, mut mr) = (Vec::with_capacity(n * 4), Vec::with_capacity(n * 4), Vec::with_capacity(n * 4));
    for ((s, v), &r) in sh.iter().zip(normals).zip(rings) {
        base.extend_from_slice(&[to8(s.albedo[0]), to8(s.albedo[1]), to8(s.albedo[2]), if r == 0 { 0 } else { 255 }]);
        nrm.extend_from_slice(&[to8(v[0] * 0.5 + 0.5), to8(v[1] * 0.5 + 0.5), to8(v[2] * 0.5 + 0.5), 255]);
        mr.extend_from_slice(&[to8(s.ao), to8(s.rough), 0, 255]);
    }
    let mut h = StableHasher::with_seed(0x0061_746c_6173);
    h.write_str(name);
    h.write_u32(size);
    [&base, &nrm, &mr].iter().for_each(|b| h.write_bytes(b));
    TextureSet { name: name.to_string(), size, base_color: base, normal: Some(nrm), metallic_roughness: mr, emissive: None, alpha_cutoff: 0.0, hash: h.finish(), work }
}

/// Runs `f(row index, row)` over every row on up to `threads` threads; rows in order.
fn rows<T: Send + Clone + Default>(size: usize, threads: usize, f: &(dyn Fn(usize, &mut [T]) + Sync)) -> Vec<T> {
    let mut out = vec![T::default(); size * size];
    let threads = threads.clamp(1, 16).min(size);
    let per = size.div_ceil(threads);
    #[allow(clippy::disallowed_methods, reason = "rows split by index, each written in place: the result is the same at any thread count or timing")]
    std::thread::scope(|sc| {
        for (c, chunk) in out.chunks_mut(per * size).enumerate() {
            sc.spawn(move || {
                for (r, row) in chunk.chunks_mut(size).enumerate() {
                    f(c * per + r, row);
                }
            });
        }
    });
    out
}

/// Per-vertex normals (given, or area-weighted) and concavity: how far the mean neighbour sits
/// above the tangent plane, per mean edge length (> 0 in a crease, < 0 on a ridge).
fn vertex_fields(mesh: &AtlasMesh) -> (Vec<V3>, Vec<f32>) {
    let nv = mesh.positions.len();
    let (mut nrm, mut sum, mut len, mut cnt) = (vec![[0.0f32; 3]; nv], vec![[0.0f32; 3]; nv], vec![0.0f32; nv], vec![0u32; nv]);
    for (ti, t) in mesh.tris.iter().enumerate() {
        if mesh.tags.get(ti) == Some(&TAG_NAIL) {
            continue;
        }
        let p = t.map(|i| mesh.positions[i as usize]);
        let fnrm = math3::cross(math3::sub(p[1], p[0]), math3::sub(p[2], p[0]));
        for k in 0..3 {
            let (i, a, b) = (t[k] as usize, p[(k + 1) % 3], p[(k + 2) % 3]);
            nrm[i] = math3::add(nrm[i], fnrm);
            sum[i] = math3::add(sum[i], math3::add(a, b));
            len[i] += math3::length(math3::sub(a, p[k])) + math3::length(math3::sub(b, p[k]));
            cnt[i] += 2;
        }
    }
    let nrm: Vec<V3> = if mesh.normals.len() == nv { mesh.normals.to_vec() } else { nrm.into_iter().map(math3::normalize).collect() };
    let cav = (0..nv).map(|i| {
        if cnt[i] == 0 || len[i] <= 0.0 {
            return 0.0;
        }
        let mean = math3::scale(sum[i], 1.0 / cnt[i] as f32);
        math3::dot(nrm[i], math3::sub(mean, mesh.positions[i])) / (len[i] / cnt[i] as f32)
    });
    let cav = cav.collect();
    (nrm, cav)
}

/// UV-space rasterization into the G-buffer: triangles binned by row (in index order, so a
/// later triangle wins a shared texel on every thread count), rows filled in parallel.
fn rasterize(mesh: &AtlasMesh, s: usize, threads: usize, fallback_color: Rgba) -> Vec<Texel> {
    let (vn, vc) = vertex_fields(mesh);
    let sf = s as f32;
    let px: Vec<[[f32; 2]; 3]> = mesh.tri_uvs.iter().map(|t| t.map(|uv| [uv[0] * sf - 0.5, uv[1] * sf - 0.5])).collect();
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); s];
    let mut fp = vec![0.0f32; mesh.tris.len()];
    let mut fp_max = vec![0.0f32; mesh.tris.len()];
    for (t, q) in px.iter().enumerate() {
        if mesh.tags.get(t) == Some(&TAG_NAIL) {
            continue;
        }
        let area_px = 0.5 * ((q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]));
        if !area_px.is_finite() || area_px.abs() <= 1e-9 {
            continue;
        }
        let p = mesh.tris[t].map(|i| mesh.positions[i as usize]);
        let (e1, e2) = (math3::sub(p[1], p[0]), math3::sub(p[2], p[0]));
        let (du1, dv1, du2, dv2) = (q[1][0] - q[0][0], q[1][1] - q[0][1], q[2][0] - q[0][0], q[2][1] - q[0][1]);
        let inv_det = 0.5 / area_px;
        let len_u = math3::length([
            (dv2 * e1[0] - dv1 * e2[0]) * inv_det,
            (dv2 * e1[1] - dv1 * e2[1]) * inv_det,
            (dv2 * e1[2] - dv1 * e2[2]) * inv_det,
        ]);
        let len_v = math3::length([
            (du1 * e2[0] - du2 * e1[0]) * inv_det,
            (du1 * e2[1] - du2 * e1[1]) * inv_det,
            (du1 * e2[2] - du2 * e1[2]) * inv_det,
        ]);
        let fp_iso = (0.5 * math3::length(math3::cross(e1, e2)) / area_px.abs()).sqrt();
        // Keep isotropic `fp` for 1D directional shading (e.g. dorsal hand tendons) and store
        // worst-axis `fp_max` so anisotropic UV islands band-limit isotropic 3D pores along both axes.
        fp[t] = fp_iso;
        fp_max[t] = fp_iso.max(len_u).max(len_v);
        let (lo, hi) = (q[0][1].min(q[1][1]).min(q[2][1]), q[0][1].max(q[1][1]).max(q[2][1]));
        let (y0, y1) = (dmath::ceil(lo).max(0.0) as usize, dmath::floor(hi).min(sf - 1.0));
        if y1 < 0.0 {
            continue;
        }
        (y0..=y1 as usize).for_each(|y| bins[y].push(t as u32));
    }
    rows(s, threads, &|y, row: &mut [Texel]| {
        let yc = y as f32;
        for &t in &bins[y] {
            let (t, q) = (t as usize, &px[t as usize]);
            let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
            let (lo, hi) = (q[0][0].min(q[1][0]).min(q[2][0]), q[0][0].max(q[1][0]).max(q[2][0]));
            let (x0, x1) = (dmath::ceil(lo).max(0.0), dmath::floor(hi).min(sf - 1.0));
            if x1 < x0 {
                continue;
            }
            for (x, dst) in row.iter_mut().enumerate().take(x1 as usize + 1).skip(x0 as usize) {
                let xc = x as f32;
                let w0 = ((q[2][0] - q[1][0]) * (yc - q[1][1]) - (q[2][1] - q[1][1]) * (xc - q[1][0])) / area;
                let w1 = ((q[0][0] - q[2][0]) * (yc - q[2][1]) - (q[0][1] - q[2][1]) * (xc - q[2][0])) / area;
                let w = [w0, w1, 1.0 - w0 - w1];
                if w.iter().any(|&v| v < -1e-5) {
                    continue;
                }
                let v = mesh.tris[t].map(|i| i as usize);
                let mix3 = |a: V3, b: V3, c: V3| [a[0] * w[0] + b[0] * w[1] + c[0] * w[2], a[1] * w[0] + b[1] * w[1] + c[1] * w[2], a[2] * w[0] + b[2] * w[1] + c[2] * w[2]];
                let col = |i: usize| mesh.colors.get(i).copied().unwrap_or(fallback_color);
                let (c0, c1, c2) = (col(v[0]), col(v[1]), col(v[2]));
                let c = [0, 1, 2, 3].map(|k| c0[k] * w[0] + c1[k] * w[1] + c2[k] * w[2]);
                *dst = Texel {
                    p: mix3(mesh.positions[v[0]], mesh.positions[v[1]], mesh.positions[v[2]]),
                    n: math3::normalize(mix3(vn[v[0]], vn[v[1]], vn[v[2]])),
                    c,
                    uv: [(xc + 0.5) / sf, (yc + 0.5) / sf],
                    fp: fp[t],
                    fp_max: fp_max[t],
                    cav: vc[v[0]] * w[0] + vc[v[1]] * w[1] + vc[v[2]] * w[2],
                    oral: mesh.tags.get(t) == Some(&TAG_ORAL),
                    ring: 1,
                };
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_resolve_and_parse() {
        assert_eq!(resolve_tier(SurfaceTier::Auto, true, None), (SurfaceTier::Atlas, 512));
        assert_eq!(resolve_tier(SurfaceTier::Auto, false, None), (SurfaceTier::Parts, 256));
        assert_eq!(resolve_tier(SurfaceTier::Parts, true, None), (SurfaceTier::Parts, 256));
        assert_eq!(resolve_tier(SurfaceTier::Atlas, false, Some(1024)), (SurfaceTier::Atlas, 1024));
        assert_eq!(resolve_tier(SurfaceTier::Atlas, false, Some(300)), (SurfaceTier::Atlas, 512));
        for t in [SurfaceTier::Auto, SurfaceTier::Parts, SurfaceTier::Atlas] {
            assert_eq!(SurfaceTier::parse(t.name()), Some(t));
        }
        for c in [CoatKind::Fur, CoatKind::Scales, CoatKind::Feathers, CoatKind::Chitin, CoatKind::Hide] {
            assert_eq!(CoatKind::parse(c.as_str()), Some(c));
        }
        assert_eq!(SurfaceTier::parse("ultra"), None);
    }

    #[test]
    fn config_is_validated() {
        assert!(AtlasConfig::default().validate().is_ok());
        assert_eq!(AtlasConfig { size: 300, ..Default::default() }.validate(), Err(AtlasError::Size(300)));
        assert!(matches!(AtlasConfig { freckles: f32::NAN, ..Default::default() }.validate(), Err(AtlasError::Range { field: "freckles", .. })));
        let mesh = AtlasMesh { positions: &[[0.0; 3]], normals: &[], colors: &[], tris: &[[0, 0, 3]], tri_uvs: &[[[0.0; 2]; 3]], tags: &[] };
        assert_eq!(mesh.check(), Err(AtlasError::Index { tri: 0, vertex: 3 }));
    }

    #[test]
    fn cache_evicts_least_recently_used() {
        let mut c = AtlasCache::new(2);
        let set = |n: u32| move || bake_eye_atlas([0.3, 0.2, 0.1, 1.0], [0.9; 4], 0.44, 256, n as u64);
        let a = c.get_or_bake(1, set(1)).unwrap();
        c.get_or_bake(2, set(2)).unwrap();
        assert!(Arc::ptr_eq(&a, &c.get_or_bake(1, set(9)).unwrap()));
        c.get_or_bake(3, set(3)).unwrap();
        assert_eq!(c.len(), 2);
        assert!(c.get(2).is_none() && c.get(1).is_some());
    }

    #[test]
    fn phase9_eye_and_skin_atlases_satisfy_ao_roughness_and_normal_targets() {
        use crate::homo::caput::{self, HeadLandmarks};
        use crate::homo::{Homo, SHAPING};
        use specula_corpus::{Body, Sex};

        // 1. Eye atlas: superior upper-lid AO drop >= 0.30 in ORM.R, glossy cornea (0.035),
        //    satin sclera (0.20), crisp dark limbal ring, caruncle (v=0.89, 0.22) and wet tear-line
        //    meniscus (v=0.97, 0.26..=0.28).
        let eye = bake_eye_atlas([0.30, 0.20, 0.13, 1.0], [0.93, 0.91, 0.88, 1.0], 0.44, 256, 7).expect("eye");
        let s = eye.size as usize;
        let sample_mr = |u: f32, v: f32| -> [u8; 4] {
            let (x, y) = (((u * s as f32) as usize).min(s - 1), ((v * s as f32) as usize).min(s - 1));
            let o = (y * s + x) * 4;
            [eye.metallic_roughness[o], eye.metallic_roughness[o + 1], eye.metallic_roughness[o + 2], eye.metallic_roughness[o + 3]]
        };
        // Superior visible sclera (`u = 0.25 => sin(TAU*u) = +1`, `v = 0.22`) vs inferior (`u = 0.75`).
        let sup_ao = f32::from(sample_mr(0.25, 0.22)[0]) / 255.0;
        let inf_ao = f32::from(sample_mr(0.75, 0.22)[0]) / 255.0;
        let ao_drop = (inf_ao - sup_ao) / inf_ao.max(1e-4);
        assert!(ao_drop >= 0.30, "upper_lid_eyeball_ao_drop {ao_drop:.3} < 0.30 (sup={sup_ao:.3} inf={inf_ao:.3})");
        assert!(eye.metallic_roughness.chunks(4).all(|p| p[2] == 0), "eye is dielectric everywhere");
        let meniscus_mr = sample_mr(0.50, 0.97);
        assert!((66..=72).contains(&meniscus_mr[1]), "wet tear meniscus roughness {} not in 0.26..=0.28", meniscus_mr[1] as f32 / 255.0);
        let caruncle_mr = sample_mr(0.50, 0.89);
        assert!((51..=61).contains(&caruncle_mr[1]), "caruncle roughness {} not ~0.22", caruncle_mr[1] as f32 / 255.0);

        // 2. Skin atlas on real homo_head: roughness stays strictly in 0.30..=0.595, forehead & cheek
        //    roughness std >= 0.018 / >= 0.016, and facial micro-normal gradient energy >= 0.018.
        let man = Homo::new(&Body::typical(Sex::Male), &SHAPING);
        let lm = HeadLandmarks::of_default(&man).expect("lm");
        let head = caput::build(&lm, 1);
        let lms: Vec<AtlasLandmark> = lm
            .points
            .iter()
            .map(|(n, p)| AtlasLandmark { name: n.clone(), pos: [p[0] as f32, p[1] as f32, p[2] as f32], radius_m: 0.0 })
            .collect();
        let mesh = AtlasMesh::of_shape(&head.head, &head.head_tri_uvs);
        let look = SkinLook { landmarks: &lms, skin_base: [0.76, 0.59, 0.49, 1.0], lip_color: [0.62, 0.40, 0.37, 1.0], style_anime: false };
        let cfg = AtlasConfig { tier: SurfaceTier::Atlas, size: 512, seed: 11, threads: 4, ..AtlasConfig::default() };
        let skin = bake_human_skin_atlas(&mesh, &look, &cfg).expect("skin bake");
        assert!(
            skin.metallic_roughness
                .chunks(4)
                .zip(skin.base_color.chunks(4))
                .filter(|(_, b)| b[3] == 255)
                .all(|(m, _)| (66..=153).contains(&m[1])),
            "all filled skin/oral roughness must stay inside 0.26..=0.60"
        );
        // Rasterize once to classify forehead vs cheek texels directly in 3D landmark space.
        let g = rasterize(&mesh, 512, 4, look.skin_base);
        assert!(
            g.iter()
                .enumerate()
                .filter(|(_, t)| t.ring == 1 && !t.oral)
                .all(|(idx, _)| (76..=153).contains(&skin.metallic_roughness[idx * 4 + 1])),
            "non-oral skin roughness must stay strictly inside 0.30..=0.595"
        );
        let glabella_y = lm.pt("head.face.glabella").unwrap()[1] as f32;
        let stomion_y = lm.pt("head.mouth.stomion").unwrap()[1] as f32;
        let sellion_z = lm.pt("head.face.sellion").unwrap()[2] as f32;
        let (mut fh_s, mut fh_q, mut fh_n) = (0.0f64, 0.0f64, 0u32);
        let (mut ck_s, mut ck_q, mut ck_n) = (0.0f64, 0.0f64, 0u32);
        let (mut grad_s, mut grad_n) = (0.0f64, 0u32);
        let nrm = skin.normal.as_ref().expect("normal");
        for y in 0..512usize {
            for x in 0..512usize {
                let idx = y * 512 + x;
                let t = &g[idx];
                if t.ring != 1 || t.oral || t.p[2] < sellion_z - 0.06 {
                    continue;
                }
                let r = f64::from(skin.metallic_roughness[idx * 4 + 1]) / 255.0;
                if t.p[1] > glabella_y + 0.005 && t.p[1] < glabella_y + 0.055 && t.p[0].abs() < 0.055 {
                    fh_s += r;
                    fh_q += r * r;
                    fh_n += 1;
                } else if t.p[1] > stomion_y && t.p[1] < glabella_y - 0.008 && t.p[0].abs() < 0.060 {
                    ck_s += r;
                    ck_q += r * r;
                    ck_n += 1;
                }
                if x + 1 < 512 && y + 1 < 512 && g[idx + 1].ring == 1 && g[idx + 512].ring == 1 {
                    let dec = |i: usize| {
                        let o = i * 4;
                        [f64::from(nrm[o]) / 127.5 - 1.0, f64::from(nrm[o + 1]) / 127.5 - 1.0, f64::from(nrm[o + 2]) / 127.5 - 1.0]
                    };
                    let (n0, nx, ny) = (dec(idx), dec(idx + 1), dec(idx + 512));
                    let d2 = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]) + (a[2] - b[2]) * (a[2] - b[2]);
                    grad_s += (d2(nx, n0) + d2(ny, n0)).sqrt();
                    grad_n += 1;
                }
            }
        }
        let std_of = |s: f64, q: f64, n: u32| -> f64 {
            let m = s / f64::from(n.max(1));
            (q / f64::from(n.max(1)) - m * m).max(0.0).sqrt()
        };
        let fh_std = std_of(fh_s, fh_q, fh_n);
        let ck_std = std_of(ck_s, ck_q, ck_n);
        let grad_e = grad_s / f64::from(grad_n.max(1));
        assert!(fh_n > 200 && fh_std >= 0.018, "forehead_roughness_std {fh_std:.4} < 0.018 (n={fh_n})");
        assert!(ck_n > 200 && ck_std >= 0.016, "cheek_roughness_std {ck_std:.4} < 0.016 (n={ck_n})");
        assert!(grad_n > 500 && grad_e >= 0.018, "skin_normal_grad_energy {grad_e:.4} < 0.018 (n={grad_n})");
    }
}
