//! Sight's ID buffer: which draws cover which pixels of an offscreen capture.
//!
//! [`crate::Gpu::render_with_ids`] renders a frame as usual and, in the same submission, three
//! more graph passes declared after the frame's own (so the frame's image is unchanged bit for
//! bit). Every count is **reproducible**: identical frames give identical numbers.
//!
//! - `id_buffer`, one rendering instance with its own D32 depth, over the frame's visible draw
//!   records (`shaders/ids.vert`):
//!   1. **opaque** draws (`Material::Lit`) write the caller's id into an `R32_UINT` image, depth
//!      tested and written: each pixel ends with its nearest opaque draw, as in the scene (ties go
//!      to the first drawn, as in the scene). Counted on the CPU (below);
//!   2. **insert**: blended draws (glass, blob shadows, lava lamps), depth tested against that
//!      opaque depth and never writing it, put the id of every fragment the scene shows
//!      ([`faces_for`]: all of them, except the lava lamp's, which mirror `shade_lava_lamp`'s only
//!      `discard`) into their pixel's **set of the [`SEEN_SLOTS`] smallest ids**: unordered slots
//!      `(capture epoch << SEEN_ID_BITS) | id`, changed only by `atomicCompSwap`, at most one
//!      successful swap per id and pixel whatever the arrival order: an id claims the first free
//!      slot, or replaces the largest of a full set when smaller (the replaced id is out for
//!      good), or is out itself; ids out of a set are marked *incomplete* (a plain flag store, no
//!      counting). A slot only ever decreases within a capture, so the final set is the K smallest
//!      ids whatever order the GPU runs the fragments in. Slots tagged with another capture's epoch
//!      count as free, so they are never cleared between captures (only when new or when the
//!      12-bit epoch wraps: clearing 16 bytes a pixel costs an iGPU many milliseconds at 2048²).
//!      Frames without blended draws skip all of this;
//!   3. **raster**, every draw again with no depth test and the same face rules, marks each id
//!      rasterized at all (one flag): an id with no visible pixel but rasterized fragments was
//!      hidden by something (`occluded`); one never rasterized was sub-pixel or culled.
//!
//!   **Occluders** ([`crate::Gpu::render_with_ids_occluded`]: a game's opaque interface panels,
//!   drawn over the frame as overlay quads) come first: `vkCmdClearAttachments` sets the ID depth
//!   to the near plane inside each rectangle, so steps 1 and 2 (depth tested, strictly nearer)
//!   count nothing there, while step 3 (no depth test) still marks what lies under them as
//!   rasterized: an entity entirely under a panel is `occluded`, one partly under it counts only
//!   its uncovered pixels. The id image stays 0 (no id) there. One clear per rectangle, before
//!   any draw; nothing else changes, and without occluders nothing is recorded.
//! - `id_resolve` (depth only, read): a full-screen pass counts each id of each pixel's final set
//!   once (pixels and min/max box, with atomics: sums and extremes don't depend on order; only
//!   pixels on the edge of an id's region touch the atomics, as runs and extremes, because
//!   contended atomics are what iGPUs are slowest at: see `perf/README.md`). An *incomplete* id
//!   (more than [`SEEN_SLOTS`] blended ids overlapped at some pixel and it wasn't among the
//!   smallest) keeps the count and box of the pixels where it is in the set: **lower bounds**,
//!   reported `approx`. Which ids those are, and their counts, follow from the final sets, so this
//!   is reproducible too, and no pass counts per fragment or contends on one address per
//!   fragment: the cost grows with layers × pixels like the scene's own blended overdraw (about
//!   as much again), never serialised. Ids at or above 2^[`SEEN_ID_BITS`] never fit a slot:
//!   0 pixels, approx.
//! - `id_copy` copies the opaque ids to one shared host-visible buffer, and the stats to a small
//!   host buffer. The opaque ids are counted on the CPU in place, run-length per row, in parallel
//!   for big images ([`IdCounts`]).
//!
//! So any number of layers of one id at a pixel (both faces of a shell, a concave cup or torus,
//! the camera inside a glass box, glass's two passes) counts that pixel once, exactly, while at
//! most [`SEEN_SLOTS`] different blended ids overlap there. Glass behind glass is counted; glass
//! hides nothing by depth (only in the paint order: "Covers" below). A blended model whose
//! own glass lies over its own opaque part counts that pixel in both. Blended materials count their whole mesh: a lava lamp its proxy box, a
//! blob shadow its quad (including its faded corners). (Earlier attempts chose faces by mesh
//! topology, or kept only the first ids to arrive; the first broke on seams, concave shells and
//! cameras inside glass, the second on order.)
//!
//! The blended steps need `fragmentStoresAndAtomics` (every desktop GPU and the Steam Deck);
//! without it (or with [`crate::Gpu::set_ids_count_blended`] off) blended draws go uncounted: ids
//! with blended draws report `counted: false` and `rasterized` is unknown
//! ([`IdCounts::blended_counted`]).
//!
//! Memory: the id image and its depth are graph images *shared by every target*, sized up to a
//! bucket ([`bucket_for`]: the largest capture so far, rounded up to 256 px) and rendered with a
//! render area of the capture's size; the readback is one buffer for all targets, and so are the
//! slots (16 bytes per pixel of the bucket, exactly, once a capture has blended draws; counted
//! as render targets, for the `Gpu`'s life). So caching
//! four capture sizes costs one set, not four.
//!
//! The stats buffer and the slots are private to these passes (the graph has no fragment-storage
//! access kind): `id_buffer` clears the stats (and the slots when needed) and makes the clears
//! visible to fragment shaders; `id_resolve` makes the inserts visible to the resolve; `id_copy`
//! makes the counts visible to the copy and the copy to the host. Offscreen renders are
//! synchronous, so nothing earlier still uses them.
//!
//! **The scene's streams and discards, mirrored.** Every ID pipeline that draws meshes shares
//! `shaders/ids_vert.glsl` in the scene's four stream variants (plain, skinned, textured, both:
//! `PipelineKey::Ids { skinned, textured }`), chosen per batch exactly as the scene chooses them.
//! Skinned meshes are posed in `id_model()` from the frame's bone palettes as `mesh_vert.glsl`
//! poses them; the skinned and textured ID pipelines are built in the background with the scene's
//! variants (`render::id_keys`), never in a frame, and until they are ready their draws are
//! skipped, as the scene skips them. Textured draws cut alpha-masked texels (`cut_out` in
//! `ids.spesh`) in the opaque pass and in `shown()`. Hair uses the same subpixel
//! coverage and opaque core cutoff as shading; translucent wisps do not own depth.
//! Anything new that moves vertices
//! (morphs, wind) or discards fragments must be mirrored here, or the ID buffer disagrees with
//! the image.
//!
//! **2D items** (sprites, tile chunks, vector shapes) take ids too: `render_with_ids`'s ids list
//! the mesh draws then the 2D draws, and each step draws the 2D plan's batches after its meshes,
//! with the scene's own vertex code and texel cuts (`ids_sprite.glsl`, `ids_shape.frag`, sharing
//! `sprite_vert.glsl` / `sprite_texel.glsl` / `shape_vert.glsl` with the scene): cutouts write
//! opaque ids (depth tested "or equal" and written, as in the scene), blended items and shapes
//! join the id sets, and every item marks itself rasterized. Their shaders find the capture's
//! buffers through an [`IdParams2d`] pointer in the 2D push constants' padding.
//!
//! **Covers: the colour pass's order** (M5 gpuwork). Blended surfaces write no depth, so in the
//! image a later draw paints over an earlier one wherever it passes the depth test: glass drawn
//! after every 2D item covers text in front of it, a 2D item on a higher layer covers one on a
//! lower layer even from behind. The depth-ordered steps above can't see that, so every record
//! has a **draw number** in the colour pass's order (opaque meshes 0; the 2D items 1.. in their
//! sorted order; the blended meshes after them in theirs; water last), uploaded after the ids
//! with each id's **last** number (its records' largest). Fragments that paint over what lies under
//! them — blended 2D items and shapes at alpha >= 0.9 (as `ui_occluders`' panels), glass of
//! opacity >= 0.9 (its body: thin glass's Fresnel rim is left out), and cutout items where they ended up in front (drawn again in
//! the insert step with depth *equal*) — raise their pixel's **cover** to their number
//! (`atomicMax` of `(epoch << 20) | number`, one word per pixel after the sets, so order-free and
//! never cleared). An id counts at a pixel only when its last number is at least the pixel's
//! cover: the resolve skips covered set members (and treats them as absent for the edges), and the
//! CPU's opaque count reads the covers' host copy (`id_copy` copies them) and leaves covered
//! opaque ids out. A covered id with no pixel left was still rasterized: `occluded`. Frames
//! without blended draws (or without fragment atomics) write and read no covers.
//!
//! **What covers, and what doesn't** (review R1 of m5-gpuwork: "sight follows the paint order"
//! said more than this does):
//! - Covers: blended 2D items and shapes, text glyph interiors, cutout 2D where it ended up in
//!   front, and glass, each at alpha or opacity **0.9 or more**.
//! - Never covers, whatever is painted: the lava lamp material, water, blob shadows, and
//!   anything under 0.9. A lava lamp in front of a text hid 15% of it in the picture while its
//!   `visible_px` stayed whole.
//! - **0.9 is a cliff.** Glass at 0.89 over a text leaves it unreadable in the picture (about
//!   11% contrast) and fully counted; at 0.90 the text has 0 px and is `occluded`. `visible_px`
//!   says which pixels are the subject's own or seen through something; it does not say the
//!   subject can be read. For legibility, measure the picture (`ui_check`'s contrast rule, the
//!   studio's measures), not the count.
//!
//! The window path never declares these passes.

use crate::batch::Plan;
use crate::format::{Extent2D, Final, ImageDesc, ImageUsageFlags, PixelFormat, Prior, SyncStage};
use crate::frame_plan::{FrameGraph, FramePass, DEPTH_FORMAT};
use crate::graph::{Load, Res};
use crate::MemoryKind;

/// The opaque id image's format.
pub const ID_FORMAT: PixelFormat = PixelFormat::R32Uint;
/// Bytes per pixel of the id image and its readback.
pub const BYTES_PER_PIXEL: u64 = 4;
/// `u32`s per id in the stats buffer; must match `STATS_STRIDE` in `shaders/ids.glsl`.
pub const STATS_STRIDE: usize = 7;
/// Shared id images grow in steps of this many pixels per side.
pub const BUCKET: u32 = 256;

/// The ID pipelines (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdPass {
    /// `id_buffer`: opaque ids into the image.
    Opaque,
    /// `id_buffer`: blended ids into the per-pixel sets.
    Insert,
    /// `id_buffer`: rasterized-at-all flags.
    Raster,
    /// `id_resolve`: counts the sets (full screen).
    Resolve,
}

/// Push constants of the ID pipelines; must match `Push` in `shaders/ids.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IdPush {
    pub frame: u64,
    pub draws: u64,
    pub ids: u64,
    pub stats: u64,
    /// The per-pixel "ids already counted here" slots (see the module docs).
    pub seen: u64,
    /// Which fragments the scene shows (`FACES_*`), per batch.
    pub faces: u32,
    /// Pixels per row of the capture (indexes `seen`).
    pub width: u32,
    /// This capture's tag in `seen` (1..=[`MAX_EPOCH`]).
    pub epoch: u32,
    /// Rows of the capture.
    pub height: u32,
    /// The frame's bone palettes (skinned draws; `FrameUpload::bones_address`).
    pub bones: u64,
    /// Where the draw numbers start in the id upload (see "Covers" in the module docs): record
    /// `r`'s at `ids[seq_at + r]`, id `i`'s last at `ids[2 seq_at + i - 1]`.
    pub seq_at: u32,
    /// 1: covers are written and honoured (the frame has blended draws to count).
    pub cover: u32,
}


/// What the 2D ID shaders read through their push constants' padding; must match `IdParams` in
/// `shaders/sprite.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IdParams2d {
    pub ids: u64,
    pub stats: u64,
    pub seen: u64,
    pub width: u32,
    pub epoch: u32,
    pub height: u32,
    pub seq_at: u32,
    pub cover: u32,
    pub pad: u32,
}

/// Every fragment the rasteriser produces is shown: opaque draws, glass (the scene draws its back
/// faces, then its front faces), blob shadows.
pub const FACES_ALL: u32 = 0;
/// The lava lamp's proxy box, as `shade_lava_lamp` shades it (its only `discard`): near faces, or
/// far faces when the camera is inside the box.
pub const FACES_LAVA: u32 = 2;
/// A flag beside the faces: the batch is `Lit` meshes, whose records may carry a wind term (they
/// sway and fade as in the scene: `ids_vert.glsl`, `ids_opaque.glsl`, `ids_count.glsl`). Other
/// materials' records use those bits for themselves (terrain levels, water strength).
pub const FACES_FOLIAGE: u32 = 4;
/// A flag beside the faces: glass, which paints over what lies under it where it is about opaque
/// (`ids_count.glsl` mirrors `shade_glass`'s alpha; see "Covers").
pub const FACES_COVER_GLASS: u32 = 8;
/// The largest draw number (`SEQ_MASK` in `shaders/ids_core.glsl`): later draws share it.
pub const MAX_SEQ: u32 = (1 << 20) - 1;
/// Words per pixel in the sets buffer: the [`SEEN_SLOTS`] slots, and (after every pixel's slots)
/// the pixel's cover.
pub const SEEN_WORDS: u64 = SEEN_SLOTS + 1;
/// Blended ids kept per pixel: the smallest [`SEEN_SLOTS`], in `u32` slots (16 bytes a pixel).
pub const SEEN_SLOTS: u64 = 4;
/// Bits of a slot holding the id (`SEEN_ID_BITS` in `shaders/ids.glsl`); the rest tag the capture.
pub const SEEN_ID_BITS: u32 = 20;
/// Captures before the slot tags wrap (and the slots are cleared once).
pub const MAX_EPOCH: u32 = (1 << (32 - SEEN_ID_BITS)) - 1;

/// The fragments of `material` the scene shows, mirroring `mesh.frag`'s `discard`s exactly
/// (glass discards per pass, but its two passes together show every fragment).
pub fn faces_for(material: crate::Material) -> u32 {
    match material {
        crate::Material::LavaLamp => FACES_LAVA,
        crate::Material::Terrain | crate::Material::Water => FACES_ALL,
        _ => FACES_ALL,
    }
}

/// Per-render ID capture inputs passed into internal offscreen render paths.
#[derive(Clone, Copy, Debug)]
pub(crate) struct IdCapture<'a> {
    pub ids: &'a [u32],
    pub occluders: &'a [[u32; 4]],
    pub depth: bool,
}

/// The ID passes' resources in a frame's graph.
#[derive(Clone, Copy, Debug, Default)]
pub struct IdRes {
    pub ids: Res,
    pub depth: Res,
    pub readback: Res,
    pub depth_readback: Option<Res>,
}

/// The shared id images' size for a capture of `extent`, given the bucket so far: never smaller
/// than before (so alternating capture sizes never reallocate), rounded up to [`BUCKET`].
pub fn bucket_for(extent: Extent2D, previous: (u32, u32)) -> (u32, u32) {
    let up = |v: u32| v.div_ceil(BUCKET).max(1) * BUCKET;
    (previous.0.max(up(extent.width)), previous.1.max(up(extent.height)))
}

/// Declares the ID passes after the frame's own passes in `g`; the id images are `bucket` sized.
/// When `want_depth` is true, `id_copy` also copies `ids_depth` (`D32_SFLOAT`) into a host-visible
/// readback buffer.
pub fn declare(g: &mut FrameGraph, extent: Extent2D, bucket: (u32, u32), want_depth: bool) -> IdRes {
    let ids = g.shared("ids", ImageDesc::color(ID_FORMAT, bucket.0, bucket.1, MemoryKind::RenderTargets));
    let depth = g.shared(
        "ids_depth",
        ImageDesc {
            usage: ImageUsageFlags::TRANSFER_SRC,
            ..ImageDesc::depth(DEPTH_FORMAT, bucket.0, bucket.1, MemoryKind::RenderTargets)
        },
    );
    g.pass("id_buffer", FramePass::IdBuffer).color(ids, Load::Clear).depth(depth, Load::Clear);
    g.pass("id_resolve", FramePass::IdResolve).depth_read(depth);
    let bytes = extent.width as u64 * extent.height as u64 * BYTES_PER_PIXEL;
    let readback = g.import_buffer("id_readback", bytes, Prior::Discard { after: SyncStage::Host }, Final::HostRead);
    let depth_readback = want_depth
        .then(|| g.import_buffer("id_depth_readback", bytes, Prior::Discard { after: SyncStage::Host }, Final::HostRead));
    let copy = g.pass("id_copy", FramePass::IdCopy).transfer_src(ids).transfer_dst(readback);
    if let Some(depth_buf) = depth_readback {
        copy.transfer_src(depth).transfer_dst(depth_buf);
    }
    IdRes { ids, depth, readback, depth_readback }
}

/// The id of each draw record, in record order (`plan.entries`), from one id per draw.
pub fn record_ids(plan: &Plan, draw_ids: &[u32], out: &mut Vec<u32>) {
    out.clear();
    out.extend(plan.entries.iter().map(|&(i, _)| draw_ids.get(i).copied().unwrap_or(0)));
}

/// What one id covers in a capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdCoverage {
    /// `opaque_pixels + blended_pixels`.
    pub pixels: u64,
    /// Pixels where it is the nearest opaque surface.
    pub opaque_pixels: u64,
    /// Front-facing blended pixels in front of the nearest opaque surface.
    pub blended_pixels: u64,
    /// Inclusive pixel bounds of those pixels (meaningless when `pixels` is 0).
    pub min: [u32; 2],
    pub max: [u32; 2],
    /// Any fragment of it the scene shows was rasterized (depth ignored); `None` when unknown
    /// (blended draws not counted).
    pub rasterized: Option<bool>,
    /// All of its draws were counted. False for ids with blended draws when blended draws aren't
    /// counted (no fragment atomics): then its pixels are unknown, not zero.
    pub counted: bool,
    /// Its blended pixels and box are **lower bounds**: at some pixel more than [`SEEN_SLOTS`]
    /// blended ids overlapped and it wasn't among the smallest, so that pixel isn't counted for
    /// it (nor are any of an id at or above 2^[`SEEN_ID_BITS`]). Reproducible all the same.
    pub approx: bool,
}

impl Default for IdCoverage {
    fn default() -> Self {
        IdCoverage {
            pixels: 0,
            opaque_pixels: 0,
            blended_pixels: 0,
            min: [u32::MAX; 2],
            max: [0; 2],
            rasterized: Some(false),
            counted: true,
            approx: false,
        }
    }
}

impl IdCoverage {
    fn add_run(&mut self, x0: u32, x1: u32, y: u32) {
        let n = u64::from(x1 - x0 + 1);
        self.pixels += n;
        self.opaque_pixels += n;
        self.min = [self.min[0].min(x0), self.min[1].min(y)];
        self.max = [self.max[0].max(x1), self.max[1].max(y)];
        self.rasterized = Some(true);
    }

    fn merge(&mut self, o: &IdCoverage) {
        self.pixels += o.pixels;
        self.opaque_pixels += o.opaque_pixels;
        self.blended_pixels += o.blended_pixels;
        self.min = [self.min[0].min(o.min[0]), self.min[1].min(o.min[1])];
        self.max = [self.max[0].max(o.max[0]), self.max[1].max(o.max[1])];
        self.rasterized = Some(self.rasterized == Some(true) || o.rasterized == Some(true));
    }

    /// Adds one id's stats record (see `shaders/ids.glsl`).
    pub(crate) fn add_blended(&mut self, s: &[u32]) {
        let px = u64::from(s[0]);
        self.approx |= s[6] != 0;
        if px > 0 {
            let (min, max) = ([!s[1], !s[2]], [s[3], s[4]]);
            self.pixels += px;
            self.blended_pixels += px;
            self.min = [self.min[0].min(min[0]), self.min[1].min(min[1])];
            self.max = [self.max[0].max(max[0]), self.max[1].max(max[1])];
        }
        if s[5] != 0 || px > 0 || s[6] != 0 {
            self.rasterized = Some(true);
        }
    }
}

/// [`crate::Gpu::id_coverage`]'s answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdCounts {
    /// Index `id - 1`.
    pub per_id: Vec<IdCoverage>,
    /// Blended draws were counted (fragment atomics available).
    pub blended_counted: bool,
}

/// The opaque ids of an ID render, rows top to bottom (0 = none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdImage {
    pub width: u32,
    pub height: u32,
    pub ids: Vec<u32>,
}

impl IdImage {
    /// Opaque coverage of ids `1..=max_id` (index `id - 1`); ids above are ignored.
    pub fn coverage(&self, max_id: u32) -> Vec<IdCoverage> {
        coverage(&self.ids, self.width, max_id)
    }
}

/// Images at least this big are counted on several threads.
const PARALLEL_PIXELS: usize = 1 << 18;

/// Opaque coverage of `ids` (rows `width` wide) for ids `1..=max_id`: runs of one id along a row
/// are added at once (and runs of 0 skipped), in parallel row bands for big images.
pub fn coverage(ids: &[u32], width: u32, max_id: u32) -> Vec<IdCoverage> {
    coverage_covered(ids, width, max_id, None)
}

/// A capture's covers (see "Covers" in the module docs), for the opaque count: pixel `p`'s
/// opaque id counts only when no draw numbered after its last painted over `p`.
pub struct Covers<'a> {
    /// Per pixel: `(epoch << 20) | draw number` (another epoch's: none).
    pub covers: &'a [u32],
    /// Per id (`id - 1`): its last draw number.
    pub last_seq: &'a [u32],
    pub epoch: u32,
}

impl Covers<'_> {
    /// `id` at pixel `i`, or 0 when it was painted over there.
    fn shown(&self, id: u32, i: usize) -> u32 {
        if id == 0 {
            return 0;
        }
        let v = self.covers.get(i).copied().unwrap_or(0);
        let seq = if v >> 20 == self.epoch { v & MAX_SEQ } else { 0 };
        let last = self.last_seq.get((id - 1) as usize).copied().unwrap_or(0);
        if seq > last {
            0
        } else {
            id
        }
    }
}

/// [`coverage`], with the opaque ids `covers` hides left out.
pub fn coverage_covered(ids: &[u32], width: u32, max_id: u32, covers: Option<&Covers>) -> Vec<IdCoverage> {
    let w = width as usize;
    if w == 0 || ids.is_empty() {
        return vec![IdCoverage::default(); max_id as usize];
    }
    let rows = ids.len() / w;
    let threads = if ids.len() >= PARALLEL_PIXELS {
        std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8).min(rows)
    } else {
        1
    };
    if threads <= 1 {
        return coverage_rows(ids, w, 0, max_id, covers);
    }
    let band = rows.div_ceil(threads);
    let parts: Vec<Vec<IdCoverage>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let (r0, r1) = (t * band, ((t + 1) * band).min(rows));
                let slice = &ids[r0 * w..r1 * w];
                s.spawn(move || coverage_rows(slice, w, r0 as u32, max_id, covers))
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("counting thread")).collect()
    });
    let mut out = vec![IdCoverage::default(); max_id as usize];
    for part in parts {
        for (o, p) in out.iter_mut().zip(&part) {
            if p.pixels > 0 {
                o.merge(p);
            }
        }
    }
    out
}

fn coverage_rows(ids: &[u32], w: usize, first_row: u32, max_id: u32, covers: Option<&Covers>) -> Vec<IdCoverage> {
    let mut out = vec![IdCoverage::default(); max_id as usize];
    for (y, row) in ids.chunks_exact(w).enumerate() {
        let y = first_row + y as u32;
        let at = y as usize * w;
        let id_at = |x: usize| covers.map_or(row[x], |c| c.shown(row[x], at + x));
        let mut x = 0;
        while x < w {
            let id = id_at(x);
            let start = x;
            x += 1;
            while x < w && id_at(x) == id {
                x += 1;
            }
            if id != 0 && id <= max_id {
                out[(id - 1) as usize].add_run(start as u32, (x - 1) as u32, y);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_ids_follow_the_plan() {
        let mut plan = Plan::default();
        plan.entries = vec![(2, 0), (0, 0), (1, 0), (1, 1)];
        let mut out = Vec::new();
        record_ids(&plan, &[10, 11, 12], &mut out);
        assert_eq!(out, [12, 10, 11, 11], "glass draws twice (back then front faces), with its id both times");
        record_ids(&plan, &[7], &mut out);
        assert_eq!(out, [0, 7, 0, 0], "missing ids count as none");
    }

    #[test]
    fn buckets_only_grow_in_steps() {
        let e = |w, h| Extent2D { width: w, height: h };
        assert_eq!(bucket_for(e(960, 540), (0, 0)), (1024, 768));
        assert_eq!(bucket_for(e(320, 240), (1024, 768)), (1024, 768), "a smaller capture reuses the images");
        assert_eq!(bucket_for(e(2048, 100), (1024, 768)), (2048, 768));
        assert_eq!(bucket_for(e(1, 1), (0, 0)), (256, 256));
    }

    fn naive(ids: &[u32], w: u32, max_id: u32) -> Vec<IdCoverage> {
        let mut out = vec![IdCoverage::default(); max_id as usize];
        for (i, &id) in ids.iter().enumerate() {
            if id != 0 && id <= max_id {
                out[(id - 1) as usize].add_run(i as u32 % w, i as u32 % w, i as u32 / w);
            }
        }
        out
    }

    #[test]
    fn run_length_and_parallel_counts_match_pixel_by_pixel() {
        for (w, h) in [(37u32, 23u32), (1024, 300)] {
            let mut seed = 12345u64;
            let mut next = |n: u32| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((seed >> 33) % u64::from(n)) as u32
            };
            let mut ids = Vec::new();
            let mut o = 0;
            for _ in 0..w * h {
                if next(5) == 0 {
                    o = next(7);
                }
                ids.push(o);
            }
            assert!(ids.len() < PARALLEL_PIXELS || w == 1024);
            assert_eq!(coverage(&ids, w, 5), naive(&ids, w, 5), "{w}x{h}");
        }
        let img = IdImage { width: 3, height: 1, ids: vec![1, 0, 1] };
        let c = img.coverage(1);
        assert_eq!((c[0].pixels, c[0].min, c[0].max), (2, [0, 0], [2, 0]));
    }

    #[test]
    fn blended_stats_add_to_coverage() {
        let mut c = IdCoverage::default();
        c.add_run(10, 19, 5);
        c.add_blended(&[30, !2, !4, 12, 9, 1, 0]);
        assert_eq!((c.pixels, c.opaque_pixels, c.blended_pixels, c.min, c.max), (40, 10, 30, [2, 4], [19, 9]));
        let mut hidden = IdCoverage::default();
        hidden.add_blended(&[0, 0, 0, 0, 0, 1, 0]);
        assert_eq!((hidden.pixels, hidden.rasterized), (0, Some(true)), "rasterized but nothing visible: occluded");
    }

    #[test]
    fn face_rules_mirror_the_scene() {
        use crate::Material::*;
        assert_eq!([faces_for(Glass), faces_for(BlobShadow), faces_for(LavaLamp), faces_for(Lit), faces_for(Hair)], [FACES_ALL, FACES_ALL, FACES_LAVA, FACES_ALL, FACES_ALL]);
        // Pushed out of some pixel's set: a lower bound, reported as counted.
        let mut c = IdCoverage::default();
        c.add_blended(&[60, !10, !10, 19, 19, 0, 1]);
        assert_eq!((c.blended_pixels, c.pixels, c.approx, c.rasterized), (60, 60, true, Some(true)));
    }
}
