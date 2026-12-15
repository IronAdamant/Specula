//! Frustum culling, draw ordering and instancing batches: pure functions over a [`FrameDesc`].
//!
//! The renderer turns a frame's draw list into a [`Plan`]: which (draw, pass) entries are drawn, in
//! which order, and how consecutive entries merge into instanced draw calls. Per-draw records are
//! written to the GPU in `entries` order, so a batch is a contiguous range of records.

use crate::frame_plan::camera_position;
use crate::{FrameDesc, Material, MeshId, Vertex};

/// A bounding sphere in a mesh's object space, and its box's half extents (around `center`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub center: [f32; 3],
    pub radius: f32,
    pub half: [f32; 3],
}

/// Sphere around the vertices' axis-aligned box centre that contains every vertex.
pub fn mesh_bounds(vertices: &[Vertex]) -> Bounds {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v.position[k]);
            hi[k] = hi[k].max(v.position[k]);
        }
    }
    if vertices.is_empty() || !lo.iter().chain(&hi).all(|x| x.is_finite()) {
        // Never cull what we cannot bound.
        return Bounds { center: [0.0; 3], radius: f32::INFINITY, half: [f32::INFINITY; 3] };
    }
    let center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let r2 = vertices
        .iter()
        .map(|v| {
            let d = [v.position[0] - center[0], v.position[1] - center[1], v.position[2] - center[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        })
        .fold(0.0f32, f32::max);
    Bounds { center, radius: r2.sqrt(), half: [(hi[0] - lo[0]) * 0.5, (hi[1] - lo[1]) * 0.5, (hi[2] - lo[2]) * 0.5] }
}

/// `bounds`' box placed by `model`: the world box around it (low, high corners).
pub fn world_box(model: &[f32; 16], bounds: Bounds) -> ([f32; 3], [f32; 3]) {
    let c = bounds.center;
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for i in 0..3 {
        let centre = model[i] * c[0] + model[4 + i] * c[1] + model[8 + i] * c[2] + model[12 + i];
        let ext = model[i].abs() * bounds.half[0] + model[4 + i].abs() * bounds.half[1] + model[8 + i].abs() * bounds.half[2];
        lo[i] = centre - ext;
        hi[i] = centre + ext;
    }
    (lo, hi)
}

/// `bounds` placed by `model`: world centre and a radius covering any scale or shear.
pub fn world_sphere(model: &[f32; 16], bounds: Bounds) -> ([f32; 3], f32) {
    let c = bounds.center;
    let center = [
        model[0] * c[0] + model[4] * c[1] + model[8] * c[2] + model[12],
        model[1] * c[0] + model[5] * c[1] + model[9] * c[2] + model[13],
        model[2] * c[0] + model[6] * c[1] + model[10] * c[2] + model[14],
    ];
    // The 3×3 part stretches a vector by at most σ_max, and σ_max² (the largest eigenvalue of MᵀM)
    // is at most any row sum of |MᵀM| (Gershgorin) and at most the squared Frobenius norm. With
    // orthogonal columns (rotation × scale) the first bound is exact: the largest column length.
    let col = |i: usize| [model[i * 4], model[i * 4 + 1], model[i * 4 + 2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (a, b, cc) = (col(0), col(1), col(2));
    let (ab, bc, ac) = (dot(a, b).abs(), dot(b, cc).abs(), dot(a, cc).abs());
    let gershgorin = (dot(a, a) + ab + ac).max(dot(b, b) + ab + bc).max(dot(cc, cc) + ac + bc);
    let frobenius = dot(a, a) + dot(b, b) + dot(cc, cc);
    (center, bounds.radius * gershgorin.min(frobenius).sqrt())
}

/// The planes of a view frustum, from a `view_proj` in Vulkan clip conventions (−w ≤ x, y ≤ w,
/// 0 ≤ z ≤ w). Works for standard and reversed Z, finite or infinite far planes: degenerate
/// planes (an infinite far plane) are dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    /// `(n, d)` with |n| = 1: a point p is inside when n·p + d ≥ 0. The first `count` are used.
    planes: [[f32; 4]; 6],
    count: usize,
}

impl Frustum {
    pub fn from_view_proj(m: &[f32; 16]) -> Frustum {
        let row = |r: usize| [m[r] as f64, m[4 + r] as f64, m[8 + r] as f64, m[12 + r] as f64];
        let (x, y, z, w) = (row(0), row(1), row(2), row(3));
        let add = |a: [f64; 4], b: [f64; 4], s: f64| [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2], a[3] + s * b[3]];
        let candidates = [add(w, x, 1.0), add(w, x, -1.0), add(w, y, 1.0), add(w, y, -1.0), z, add(w, z, -1.0)];
        let mut f = Frustum { planes: [[0.0; 4]; 6], count: 0 };
        for p in candidates {
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            // A zero normal is a plane at infinity (or a degenerate matrix): it bounds nothing.
            if len > 1e-12 && p.iter().all(|v| v.is_finite()) {
                f.planes[f.count] = [(p[0] / len) as f32, (p[1] / len) as f32, (p[2] / len) as f32, (p[3] / len) as f32];
                f.count += 1;
            }
        }
        f
    }

    /// False only when the sphere is certainly outside one plane. NaN inputs count as visible.
    pub fn sphere_visible(&self, center: [f32; 3], radius: f32) -> bool {
        // A small margin keeps rounding from ever culling something that touches the view.
        let margin = radius * 1e-3 + 1e-4;
        !self.planes[..self.count].iter().any(|p| {
            let dist = p[0] * center[0] + p[1] * center[1] + p[2] * center[2] + p[3];
            dist < -(radius + margin)
        })
    }
}

/// Consecutive entries drawn with one instanced call: records `first .. first + count`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    pub mesh: MeshId,
    pub material: Material,
    /// Glass: 0 = back faces, 1 = front faces; 0 for everything else.
    pub pass: u32,
    /// Its draws name bone palettes ([`crate::DrawItem::skin`]).
    pub skinned: bool,
    /// Its draws are `Lit` or `Hair` with material textures ([`textured`]).
    pub textured: bool,
    pub first: u32,
    pub count: u32,
}

/// A draw that uses the textured pipeline (on a mesh with UVs): `Lit` or `Hair` with any material
/// texture set. Other draws of the same mesh keep the plain pipeline (and their vertex colours).
pub fn textured(d: &crate::DrawItem) -> bool {
    matches!(d.material, Material::Lit | Material::Hair) && d.surface.textures != crate::MaterialTextures::NONE
}

/// What to draw this frame. Reuse one `Plan` across frames ([`plan_into`]): its vectors keep
/// their capacity, so planning allocates nothing once warm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// (draw index, pass) in record order.
    pub entries: Vec<(usize, u32)>,
    pub batches: Vec<Batch>,
    /// Draws skipped by frustum culling.
    pub culled: u32,
    /// Sort scratch: visible opaque draws as keys, visible blended draws as (distance², index).
    opaque_keys: Vec<OpaqueKey>,
    blended_keys: Vec<(f32, usize)>,
    /// Opaque batches to order near to far: (alpha-cutout, skinned, textured, nearest distance²
    /// bits, material, mesh, first key, keys).
    opaque_groups: Vec<OpaqueGroup>,
}

/// An opaque draw's sort key ([`opaque_key`]).
type OpaqueKey = (bool, u32, u32, bool, bool, u32, usize);
/// An opaque batch to order: (alpha-cutout, skinned, textured, nearest distance² bits, material,
/// mesh, first key, keys).
type OpaqueGroup = (bool, bool, bool, u32, u32, u32, usize, usize);

/// Sort key for opaque draws: alpha-cutout or not, material (and so pipeline), mesh, skinned or
/// not, then near to far (early depth rejection hides what is behind instead of shading it
/// twice), then list position. `dist2` is non-negative or NaN, so its bits order like its value
/// (NaN last).
fn opaque_key(d: &crate::DrawItem, dist2: f32, index: usize) -> OpaqueKey {
    (crate::shadow::masked(d), d.material as u32, d.mesh.0, d.skin.is_some(), textured(d), dist2.to_bits(), index)
}

/// The largest column length of a model matrix: at least the scale the shaders sway a draw's
/// wind term in (`frame.glsl` `wind_scale`), so culling reaches as far as the sway can.
fn column_scale(m: &[f32; 16]) -> f32 {
    let col = |c: usize| (m[c * 4] * m[c * 4] + m[c * 4 + 1] * m[c * 4 + 1] + m[c * 4 + 2] * m[c * 4 + 2]).sqrt();
    let s = col(0).max(col(1)).max(col(2));
    if s.is_finite() { s } else { 1.0 }
}

/// The world-space sphere a draw is culled (and cast as a shadow) with: its own
/// [`crate::DrawItem::bounds`] when given; else its mesh's sphere `bounds` placed by its model
/// matrix, except for skinned draws, whose pose can reach anywhere: never culled.
pub fn draw_sphere(d: &crate::DrawItem, bounds: Bounds) -> ([f32; 3], f32) {
    if let Some(b) = d.bounds {
        if b.iter().all(|v| v.is_finite()) && b[3] >= 0.0 {
            return ([b[0], b[1], b[2]], b[3] + d.surface.wind.reach() * column_scale(&d.model));
        }
    }
    let (c, r) = world_sphere(&d.model, bounds);
    // A swaying draw reaches past its mesh by its sway in the strongest wind.
    (c, if d.skin.is_some() { f32::INFINITY } else { r + d.surface.wind.reach() * column_scale(&d.model) })
}

/// Cull, order and batch `frame`'s draws. `bounds` gives a mesh's object-space sphere (`None` =
/// never cull it).
///
/// Order: opaque draws first, grouped by (material, mesh) so equal ones batch, near to far within
/// a batch (by bounding-sphere centre), and the batches themselves near to far by their nearest
/// draw within each pipeline variant (plain, skinned, textured), so hidden surfaces fail the
/// depth test early instead of being shaded and then covered (on the iGPU most of a busy scene's
/// fragment cost is that overdraw). Alpha-cutout batches (foliage) come after every other opaque
/// one: their shader discards, so they can't reject what they cover early, but what covers them
/// is already in the depth buffer and rejects their fragments before they are shaded. Depth
/// testing makes their order irrelevant except for exactly coplanar overlaps. Then blended draws
/// far to near by model origin; glass appears twice, back faces (pass 0) then front faces (pass 1).
/// Blended draws sharing an origin are nested shells listed outermost first: all their back faces
/// in list order, then their front faces in reverse, so an inner liquid sits inside its glass.
/// Blended entries keep this order exactly and batch only when adjacent.
#[cfg(test)]
pub fn plan(frame: &FrameDesc, bounds: impl Fn(MeshId) -> Option<Bounds>) -> Plan {
    let mut out = Plan::default();
    plan_into(frame, bounds, &mut out);
    out
}

/// [`plan`] into `out`, reusing its storage (no allocation once its vectors are large enough).
pub fn plan_into(frame: &FrameDesc, bounds: impl Fn(MeshId) -> Option<Bounds>, out: &mut Plan) {
    let frustum = Frustum::from_view_proj(&frame.view_proj);
    let c = camera_position(&frame.view_proj);
    let mut culled = 0u32;
    let Plan { entries, batches, opaque_keys: opaque, blended_keys: blended, opaque_groups: groups, .. } = out;
    entries.clear();
    batches.clear();
    opaque.clear();
    blended.clear();
    groups.clear();
    for (i, d) in frame.draws.iter().enumerate() {
        let (center, keep) = match bounds(d.mesh) {
            Some(b) => {
                let (center, r) = draw_sphere(d, b);
                (center, frustum.sphere_visible(center, r))
            }
            None => ([d.model[12], d.model[13], d.model[14]], true),
        };
        if !keep {
            culled += 1;
        } else if d.material.blended() {
            // Blended order uses the model origin (where the object is), not the bounds' centre.
            let m = &d.model;
            let v = [m[12] - c[0], m[13] - c[1], m[14] - c[2]];
            blended.push((v[0] * v[0] + v[1] * v[1] + v[2] * v[2], i));
        } else {
            let v = [center[0] - c[0], center[1] - c[1], center[2] - c[2]];
            // `abs` only clears the sign of a NaN, so every NaN sorts last.
            let dist2 = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).abs();
            opaque.push(opaque_key(d, dist2, i));
        }
    }

    // Both sorts are in place (no allocation) and total: keys end in the list index, so equal
    // distances keep list order exactly as a stable sort would.
    opaque.sort_unstable();
    // Batches near to far within each pipeline variant (a batch's first key is its nearest draw).
    let mut start = 0;
    while start < opaque.len() {
        let k = opaque[start];
        let len = opaque[start..].iter().take_while(|o| (o.0, o.1, o.2, o.3, o.4) == (k.0, k.1, k.2, k.3, k.4)).count();
        groups.push((k.0, k.3, k.4, k.5, k.1, k.2, start, len));
        start += len;
    }
    groups.sort_unstable();
    for g in groups.iter() {
        entries.extend(opaque[g.6..g.6 + g.7].iter().map(|k| (k.6, 0)));
    }
    blended.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1))); // far to near
    for group in blended.chunk_by(|a, b| a.0 == b.0) {
        entries.extend(group.iter().map(|&(_, i)| (i, 0)));
        let glass = group.iter().rev().filter(|&&(_, i)| frame.draws[i].material == Material::Glass);
        entries.extend(glass.map(|&(_, i)| (i, 1)));
    }

    for (n, &(i, pass)) in entries.iter().enumerate() {
        let d = &frame.draws[i];
        let (skinned, tex) = (d.skin.is_some(), textured(d));
        match batches.last_mut() {
            Some(b) if b.mesh == d.mesh && b.material == d.material && b.pass == pass && b.skinned == skinned && b.textured == tex => {
                b.count += 1
            }
            _ => batches.push(Batch { mesh: d.mesh, material: d.material, pass, skinned, textured: tex, first: n as u32, count: 1 }),
        }
    }
    out.culled = culled;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DrawItem;

    const IDENTITY: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

    fn at(x: f32, y: f32, z: f32) -> [f32; 16] {
        let mut m = IDENTITY;
        m[12] = x;
        m[13] = y;
        m[14] = z;
        m
    }

    fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
        let mut o = [0.0; 16];
        for c in 0..4 {
            for r in 0..4 {
                o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
            }
        }
        o
    }

    /// Camera at (0, 0, z) looking down −Z, 90° vertical FOV, square aspect.
    fn camera(z: f32, reverse_z: bool) -> [f32; 16] {
        let (near, far) = (0.05f32, 100.0f32);
        let proj = if reverse_z {
            [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, near, 0.0]
        } else {
            [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, far / (near - far), -1.0, 0.0, 0.0, near * far / (near - far), 0.0]
        };
        mul(&proj, &at(0.0, 0.0, -z))
    }

    const UNIT: Bounds = Bounds { center: [0.0; 3], radius: 0.87, half: [0.5; 3] };

    #[test]
    fn mesh_bounds_cover_every_vertex() {
        let v = |x: f32, y: f32, z: f32| Vertex::new([x, y, z], [0.0; 3]);
        let b = mesh_bounds(&[v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), v(0.0, 4.0, 0.0), v(2.0, 4.0, 0.0)]);
        assert_eq!(b.center, [1.0, 2.0, 0.0]);
        assert!((b.radius - 5f32.sqrt()).abs() < 1e-6);
        assert_eq!(mesh_bounds(&[]).radius, f32::INFINITY);
        assert_eq!(mesh_bounds(&[v(f32::NAN, 0.0, 0.0)]).radius, f32::INFINITY);
    }

    #[test]
    fn world_boxes_follow_rotation_and_scale() {
        // A 2 x 2 x 2 box scaled 3 in x and turned 90 degrees about y: 2 wide in x, 6 deep in z.
        let m = [0.0, 0.0, -3.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 1.0];
        let (lo, hi) = world_box(&m, Bounds { center: [0.0; 3], radius: 1.8, half: [1.0; 3] });
        assert_eq!((lo, hi), ([9.0, -1.0, -3.0], [11.0, 1.0, 3.0]));
    }

    #[test]
    fn world_sphere_follows_scale_and_shear() {
        let mut m = at(1.0, 2.0, 3.0);
        m[0] = 2.0;
        m[5] = 3.0;
        let (c, r) = world_sphere(&m, Bounds { center: [1.0, 1.0, 0.0], radius: 1.0, half: [0.5; 3] });
        assert_eq!(c, [3.0, 5.0, 3.0]);
        assert_eq!(r, 3.0, "largest axis scale");
        // A shear (x += y) stretches some vectors by the golden ratio, more than any column's
        // length (√2): the bound must cover that.
        let mut s = IDENTITY;
        s[4] = 1.0;
        let (_, r) = world_sphere(&s, Bounds { center: [0.0; 3], radius: 1.0, half: [0.5; 3] });
        let golden = (1.0 + 5f32.sqrt()) / 2.0;
        assert!(r >= golden && (r - 3f32.sqrt()).abs() < 1e-6, "{r}");
    }

    #[test]
    fn frustum_culls_in_both_depth_modes() {
        for reverse_z in [false, true] {
            let f = Frustum::from_view_proj(&camera(0.0, reverse_z));
            let vis = |x: f32, y: f32, z: f32| f.sphere_visible([x, y, z], 0.5);
            assert!(vis(0.0, 0.0, -5.0), "ahead");
            assert!(!vis(0.0, 0.0, 5.0), "behind (reverse_z={reverse_z})");
            assert!(!vis(20.0, 0.0, -5.0), "far right");
            assert!(!vis(0.0, -20.0, -5.0), "far below");
            assert!(vis(5.3, 0.0, -5.0), "straddles the right plane");
            assert!(!vis(5.8, 0.0, -5.0), "just outside the right plane");
            assert!(vis(0.0, 0.0, -0.3), "straddles the near plane");
            assert_eq!(vis(0.0, 0.0, -1000.0), reverse_z, "beyond the far plane only with a finite far");
        }
        // Infinite far plane: dropped, so 5 planes remain.
        assert_eq!(Frustum::from_view_proj(&camera(0.0, true)).count, 5);
        // A zero matrix bounds nothing.
        assert!(Frustum::from_view_proj(&[0.0; 16]).sphere_visible([1e9, 0.0, 0.0], 0.0));
    }

    #[test]
    fn nan_spheres_are_never_culled() {
        let f = Frustum::from_view_proj(&camera(0.0, true));
        assert!(f.sphere_visible([f32::NAN, 0.0, 0.0], 1.0));
        assert!(f.sphere_visible([0.0, 0.0, 5.0], f32::NAN));
    }

    fn draw(mesh: u32, model: [f32; 16], material: Material) -> DrawItem {
        let mut d = DrawItem::new(MeshId(mesh), model, [1.0; 4]);
        d.material = material;
        d
    }

    #[test]
    fn opaque_draws_sort_by_mesh_and_batch() {
        let draws = [
            draw(2, at(0.0, 0.0, -3.0), Material::Lit),
            draw(1, at(1.0, 0.0, -3.0), Material::Lit),
            draw(2, at(2.0, 0.0, -3.0), Material::Lit),
            draw(1, at(3.0, 0.0, -3.0), Material::Lit),
            draw(1, at(0.0, 0.0, 9.0), Material::Lit), // behind the camera
        ];
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), reverse_z: true, ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        assert_eq!(p.culled, 1);
        // Mesh 2's nearest draw (x = 0) is nearer than mesh 1's (x = 1): its batch goes first.
        assert_eq!(p.entries, vec![(0, 0), (2, 0), (1, 0), (3, 0)]);
        assert_eq!(
            p.batches,
            vec![
                Batch { mesh: MeshId(2), material: Material::Lit, pass: 0, skinned: false, textured: false, first: 0, count: 2 },
                Batch { mesh: MeshId(1), material: Material::Lit, pass: 0, skinned: false, textured: false, first: 2, count: 2 },
            ]
        );
        // Without bounds nothing is culled.
        assert_eq!(plan(&frame, |_| None).culled, 0);
    }

    #[test]
    fn opaque_batches_draw_near_to_far_and_keep_instancing() {
        // A far ground (mesh 9) listed first, near props of two meshes after it.
        let draws = [
            draw(9, at(0.0, 0.0, -40.0), Material::Lit),
            draw(1, at(0.0, 0.0, -8.0), Material::Lit),
            draw(2, at(0.0, 0.0, -4.0), Material::Lit),
            draw(1, at(1.0, 0.0, -20.0), Material::Lit),
        ];
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), reverse_z: true, ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        assert_eq!(p.entries, vec![(2, 0), (1, 0), (3, 0), (0, 0)]);
        // Three batches, mesh 1's two draws still one instanced call.
        assert_eq!(p.batches.iter().map(|b| (b.mesh.0, b.count)).collect::<Vec<_>>(), vec![(2, 1), (1, 2), (9, 1)]);
    }

    /// Review R1 (major 2): alpha-cutout batches (foliage) draw after every other opaque batch,
    /// even when they are nearer, so what covers them rejects their fragments by depth before
    /// their discarding shader runs.
    #[test]
    fn cutout_batches_draw_after_the_opaque_ones() {
        let mut grass = draw(5, at(0.0, 0.0, -2.0), Material::Lit);
        grass.surface.textures.base_color = Some(crate::TextureId(1));
        grass.surface.textures.alpha_cutoff = 0.5;
        let mut leaf = grass;
        leaf.model = at(0.0, 0.0, -30.0);
        // Textured but not cut out: an ordinary opaque draw.
        let mut tiled = draw(6, at(0.0, 0.0, -25.0), Material::Lit);
        tiled.surface.textures.base_color = Some(crate::TextureId(2));
        let draws = [grass, draw(1, at(0.0, 0.0, -20.0), Material::Lit), leaf, tiled, draw(2, at(0.0, 0.0, -40.0), Material::Lit)];
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), reverse_z: true, ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        assert_eq!(p.entries, vec![(1, 0), (4, 0), (3, 0), (0, 0), (2, 0)]);
        // The two cutout draws are still one instanced batch.
        assert_eq!(p.batches.iter().map(|b| (b.mesh.0, b.count)).collect::<Vec<_>>(), vec![(1, 1), (2, 1), (6, 1), (5, 2)]);
    }

    #[test]
    fn opaque_instances_draw_near_to_far() {
        // Listed far to near (the worst case for early depth rejection); a NaN model sorts last.
        let mut nan = at(0.0, 0.0, -1.0);
        nan[12] = f32::NAN;
        let draws = [
            draw(1, at(0.0, 0.0, -9.0), Material::Lit),
            draw(1, nan, Material::Lit),
            draw(1, at(0.0, 0.0, -6.0), Material::Lit),
            draw(1, at(0.0, 0.0, -3.0), Material::Lit),
            draw(1, at(0.0, 0.0, -3.0), Material::Lit), // a tie keeps list order
        ];
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        assert_eq!(p.entries, vec![(3, 0), (4, 0), (2, 0), (0, 0), (1, 0)]);
        assert_eq!(p.batches.len(), 1);
    }

    #[test]
    fn blended_draws_follow_opaque_far_to_near() {
        let draws = [
            draw(1, at(0.0, 0.0, -2.0), Material::Glass),
            draw(1, at(0.0, 0.0, -1.0), Material::Lit),
            draw(1, at(0.0, 0.0, -5.0), Material::LavaLamp),
        ];
        let frame = FrameDesc { draws: &draws, ..Default::default() };
        assert_eq!(plan(&frame, |_| Some(UNIT)).entries, vec![(1, 0), (2, 0), (0, 0), (0, 1)]);
    }

    #[test]
    fn nested_glass_shells_draw_inner_inside_outer() {
        let outer = draw(1, IDENTITY, Material::Glass);
        let draws = [outer, outer];
        let frame = FrameDesc { draws: &draws, view_proj: camera(5.0, true), ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        assert_eq!(p.entries, vec![(0, 0), (1, 0), (1, 1), (0, 1)]);
        // Adjacent equal entries batch; instances keep their order on the GPU.
        assert_eq!(p.batches.iter().map(|b| (b.pass, b.first, b.count)).collect::<Vec<_>>(), vec![(0, 0, 2), (1, 2, 2)]);
    }

    #[test]
    fn blended_draws_batch_only_when_adjacent() {
        // Far to near: shadow A (z −9), glass (z −6), shadow B (z −3): A and B must not merge.
        let draws = [
            draw(7, at(0.0, 0.0, -3.0), Material::BlobShadow),
            draw(8, at(0.0, 0.0, -6.0), Material::Glass),
            draw(7, at(0.0, 0.0, -9.0), Material::BlobShadow),
            draw(7, at(0.0, 0.0, -9.5), Material::BlobShadow),
        ];
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        assert_eq!(p.entries, vec![(3, 0), (2, 0), (1, 0), (1, 1), (0, 0)]);
        let shape: Vec<_> = p.batches.iter().map(|b| (b.mesh.0, b.pass, b.count)).collect();
        assert_eq!(shape, vec![(7, 0, 2), (8, 0, 1), (8, 1, 1), (7, 0, 1)]);
    }

    #[test]
    fn reused_plan_matches_fresh_and_keeps_its_storage() {
        let mixed: Vec<DrawItem> = (0..300)
            .map(|i| {
                let material = [Material::Lit, Material::Glass, Material::BlobShadow][i % 3];
                draw((i % 4) as u32, at((i % 17) as f32 - 8.0, 0.0, -((i % 23) as f32) - 2.0), material)
            })
            .collect();
        let few = [draw(1, at(0.0, 0.0, -3.0), Material::Glass), draw(2, at(0.0, 0.0, 9.0), Material::Lit)];
        let vp = camera(0.0, true);
        let mut reused = Plan::default();
        for draws in [&mixed[..], &few[..], &mixed[..]] {
            let frame = FrameDesc { draws, view_proj: vp, ..Default::default() };
            plan_into(&frame, |_| Some(UNIT), &mut reused);
            let fresh = plan(&frame, |_| Some(UNIT));
            assert_eq!((&reused.entries, &reused.batches, reused.culled), (&fresh.entries, &fresh.batches, fresh.culled));
        }
        // Warm: planning the big frame again does not grow any vector.
        let caps = |p: &Plan| [p.entries.capacity(), p.batches.capacity(), p.opaque_keys.capacity(), p.blended_keys.capacity()];
        let before = caps(&reused);
        plan_into(&FrameDesc { draws: &mixed, view_proj: vp, ..Default::default() }, |_| Some(UNIT), &mut reused);
        assert_eq!(caps(&reused), before);
    }

    #[test]
    fn skinned_draws_batch_apart_and_cull_by_their_posed_bounds() {
        let mut posed = draw(1, at(0.0, 0.0, -5.0), Material::Lit);
        posed.skin = Some(0);
        let mut posed2 = draw(1, at(1.0, 0.0, -5.0), Material::Lit);
        posed2.skin = Some(20);
        let draws = [draw(1, at(0.5, 0.0, -5.0), Material::Lit), posed, posed2];
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), ..Default::default() };
        let p = plan(&frame, |_| Some(UNIT));
        let shape: Vec<_> = p.batches.iter().map(|b| (b.skinned, b.count)).collect();
        assert_eq!(shape, vec![(false, 1), (true, 2)], "one mesh, two batches: plain and skinned");
        let small = |_| Some(Bounds { center: [0.0; 3], radius: 0.5, half: [0.25; 3] });
        let culled = |d: DrawItem| plan(&FrameDesc { draws: &[d], view_proj: camera(0.0, true), ..Default::default() }, small).culled;
        // Far outside the right plane at rest: culled.
        let mut edge = draw(1, at(30.0, 0.0, -5.0), Material::Lit);
        assert_eq!(culled(edge), 1);
        // Skinned without bounds: its pose could be anywhere, so it is never culled.
        edge.skin = Some(0);
        assert_eq!(culled(edge), 0);
        // With posed bounds: culled or drawn by those (the pose reached back into view).
        edge.bounds = Some([30.0, 0.0, -5.0, 0.5]);
        assert_eq!(culled(edge), 1);
        edge.bounds = Some([0.0, 0.0, -5.0, 0.5]);
        assert_eq!(culled(edge), 0);
    }

    #[test]
    fn ten_thousand_equal_cubes_are_one_batch() {
        let draws: Vec<DrawItem> =
            (0..10_000).map(|i| draw(3, at((i % 100) as f32 * 0.1 - 5.0, (i / 100) as f32 * 0.1 - 5.0, -20.0), Material::Lit)).collect();
        let frame = FrameDesc { draws: &draws, view_proj: camera(0.0, true), ..Default::default() };
        let p = plan(&frame, |_| Some(Bounds { center: [0.0; 3], radius: 0.05, half: [0.03; 3] }));
        assert_eq!((p.culled, p.entries.len(), p.batches.len()), (0, 10_000, 1));
        assert_eq!(p.batches[0].count, 10_000);
    }
}
