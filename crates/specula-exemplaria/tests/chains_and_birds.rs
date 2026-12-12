//! Integration tests for Stage C (`chain`: viper, eel, trout, shark) and Stage B (`bird`:
//! crow, eagle, duck, ostrich) plans, kinds, watertight geometry, motion checks, and env-gated
//! deterministic `dmath`-only CPU PNG multi-view visual captures (`SPECULA_P5_CAPTURES`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use specula_anim::blend::{self, Base};
use specula_anim::checks::{check_clip, MotionRules};
use specula_anim::set::AnimSet;
use specula_anim::skeleton::Skeleton;
use specula_anim::skin::skin_into;
use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::hash::StableHasher;
use specula_core::png::encode_rgba8_threads;
use specula_exemplaria::{expand, library, AsNamed, Expansion, Resolved, Roles};
use specula_model::{build, BuildParams, MeshData, Style};

const CHAIN_KINDS: [&str; 4] = ["viper", "eel", "trout", "shark"];
const BIRD_KINDS: [&str; 4] = ["crow", "eagle", "duck", "ostrich"];
const ALL_KINDS: [&str; 8] = ["viper", "eel", "trout", "shark", "crow", "eagle", "duck", "ostrich"];

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

/// Builds a deterministic per-kind style using that kind's own role colour hints so renders match
/// each species's plumage/scales accurately.
fn style_for_kind(res: &Resolved) -> Style {
    let mut mats = Vec::new();
    for r in res.plan.roles() {
        let hex = res.kind.roles.get(r.name).map(String::as_str).unwrap_or(r.hint);
        mats.push(format!(r#""{}": {{ "color": "{}" }}"#, r.name, hex));
    }
    let text = format!(r#"{{ "style": "fauna_test", "materials": {{ {} }} }}"#, mats.join(", "));
    Style::parse(&text).unwrap()
}

fn build_kind(name: &str, seed: Option<u64>) -> (Resolved, Expansion, specula_model::Model) {
    let entry = library::entry(name).unwrap_or_else(|| panic!("missing built-in kind '{name}'"));
    let resolved = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}' failed: {e}"));
    let style = style_for_kind(&resolved);
    let expanded = expand(&resolved, seed, &ByStyle(&style), &entry.from())
        .unwrap_or_else(|e| panic!("expand '{name}' seed {seed:?} failed: {e}"));
    let model = build(&expanded.recipe, &BuildParams::new(&style))
        .unwrap_or_else(|e| panic!("build '{name}' seed {seed:?} failed: {e}"));
    (resolved, expanded, model)
}

/// Checks closed-shell consistency on `mesh`: returns `(open_edges, inconsistent_edges, inverted_components)`.
/// Every closed shell must have `0` open edges, `0` inconsistently-oriented shared edges, and
/// positive signed volume (zero turned/inside-out faces).
fn check_watertight_and_orientation(mesh: &MeshData) -> (usize, usize, usize) {
    let q = |v: f32| dmath::round(v * 20_000.0) as i64;
    let qpos = |idx: u32| -> [i64; 3] {
        let p = mesh.positions[idx as usize];
        [q(p[0]), q(p[1]), q(p[2])]
    };
    let mut pos_id: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let mut vmap = Vec::with_capacity(mesh.positions.len());
    for i in 0..mesh.positions.len() {
        let k = qpos(i as u32);
        let next = pos_id.len();
        let id = *pos_id.entry(k).or_insert(next);
        vmap.push(id);
    }

    // Track directed edge counts `(a, b)` -> (forward_count, backward_count, list of triangle indices).
    let mut edges: BTreeMap<(usize, usize), (usize, usize, Vec<usize>)> = BTreeMap::new();
    let n_tris = mesh.indices.len() / 3;
    let mut tri_verts = Vec::with_capacity(n_tris);
    for t in 0..n_tris {
        let (i0, i1, i2) = (mesh.indices[3 * t], mesh.indices[3 * t + 1], mesh.indices[3 * t + 2]);
        let (a, b, c) = (vmap[i0 as usize], vmap[i1 as usize], vmap[i2 as usize]);
        tri_verts.push((i0, i1, i2));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u == v {
                continue;
            }
            let (lo, hi, fwd) = if u < v { (u, v, true) } else { (v, u, false) };
            let entry = edges.entry((lo, hi)).or_insert_with(|| (0, 0, Vec::new()));
            if fwd {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
            entry.2.push(t);
        }
    }

    let mut open = 0usize;
    let mut inconsistent = 0usize;
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_tris];
    for &(fwd, bwd, ref tris) in edges.values() {
        if fwd + bwd != 2 {
            open += 1;
        } else if fwd != 1 || bwd != 1 {
            inconsistent += 1;
        }
        if tris.len() >= 2 {
            for w in tris.windows(2) {
                adj[w[0]].push(w[1]);
                adj[w[1]].push(w[0]);
            }
        }
    }

    // Connected components: every closed shell must have positive signed volume (outward normals).
    let mut seen = vec![false; n_tris];
    let mut inverted = 0usize;
    for start in 0..n_tris {
        if seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut vol6 = 0.0f64;
        while let Some(t) = stack.pop() {
            let (i0, i1, i2) = tri_verts[t];
            let p0 = mesh.positions[i0 as usize].map(f64::from);
            let p1 = mesh.positions[i1 as usize].map(f64::from);
            let p2 = mesh.positions[i2 as usize].map(f64::from);
            let cx = p1[1] * p2[2] - p1[2] * p2[1];
            let cy = p1[2] * p2[0] - p1[0] * p2[2];
            let cz = p1[0] * p2[1] - p1[1] * p2[0];
            vol6 += p0[0] * cx + p0[1] * cy + p0[2] * cz;
            for &nb in &adj[t] {
                if !seen[nb] {
                    seen[nb] = true;
                    stack.push(nb);
                }
            }
        }
        if vol6 <= 0.0 {
            inverted += 1;
        }
    }

    (open, inconsistent, inverted)
}

#[test]
fn all_eight_chain_and_bird_kinds_resolve_and_draw_uniquely_across_32_seeds() {
    for name in ALL_KINDS {
        let entry = library::entry(name).unwrap_or_else(|| panic!("missing kind '{name}'"));
        let res = entry.resolved().unwrap_or_else(|e| panic!("resolve '{name}' failed: {e}"));
        let mut hashes = BTreeSet::new();
        for seed in 0..32u64 {
            let exp = expand(&res, Some(seed), &AsNamed, &entry.from())
                .unwrap_or_else(|e| panic!("expand '{name}' seed {seed} failed: {e}"));
            let mut h = StableHasher::with_seed(0x5035);
            h.write_str(&exp.recipe);
            h.write_str(exp.anims.as_deref().unwrap_or(""));
            hashes.insert(h.finish());
        }
        assert_eq!(hashes.len(), 32, "kind '{name}' should yield 32 unique specimens across seeds 0..32");
    }
}

#[test]
fn all_eight_kinds_build_watertight_zero_open_edges_and_zero_turned_faces() {
    for name in ALL_KINDS {
        for seed in [None, Some(7)] {
            let (_, _, model) = build_kind(name, seed);
            assert_eq!(model.open_edges, 0, "{name} seed {seed:?}: open_edges = {}", model.open_edges);
            let lod0 = &model.lods[0];
            assert!(lod0.triangle_count() > 200, "{name} too few tris: {}", lod0.triangle_count());
            assert!(lod0.triangle_count() < 25_000, "{name} too many tris: {}", lod0.triangle_count());
            let (open, inconsistent, inverted) = check_watertight_and_orientation(lod0);
            assert_eq!(open, 0, "{name} seed {seed:?}: detected {open} open edges on lod0");
            assert_eq!(inconsistent, 0, "{name} seed {seed:?}: detected {inconsistent} inconsistent/turned edges");
            assert_eq!(inverted, 0, "{name} seed {seed:?}: detected {inverted} inverted closed shells");

            let rig = model.rig.as_ref().unwrap_or_else(|| panic!("{name} missing rig"));
            assert!(lod0.is_skinned(), "{name} lod0 must be skinned");
            for (vi, (j, w)) in lod0.joints.iter().zip(&lod0.weights).enumerate() {
                let sum: u32 = w.iter().map(|&x| u32::from(x)).sum();
                assert_eq!(sum, 255, "{name} vertex {vi} skin weights sum to {sum} != 255");
                for (&bi, &wi) in j.iter().zip(w) {
                    if wi > 0 {
                        assert!((bi as usize) < rig.bones.len(), "{name} vertex {vi} joint {bi} out of bounds");
                    }
                }
            }
            assert!(
                model.bounds.min[1] >= -0.005,
                "{name} seed {seed:?} dips below ground plane: min_y = {}",
                model.bounds.min[1]
            );
        }
    }
}

#[test]
fn all_eight_kinds_pass_motion_checks() {
    for name in ALL_KINDS {
        let (_, exp, model) = build_kind(name, None);
        let rig = model.rig.as_ref().expect("rig");
        let anims_text = exp.anims.as_deref().unwrap_or_else(|| panic!("{name} missing anims"));
        let skel = Skeleton::from_rig(rig).unwrap_or_else(|e| panic!("{name} skeleton failed: {e}"));
        let set = AnimSet::load(anims_text, skel)
            .unwrap_or_else(|e| panic!("{name} anims load failed: {e}"));
        let lod0 = &model.lods[0];
        let mut checked = 0usize;
        for (id, clip) in set.clips() {
            let mut rules = MotionRules::default();
            if matches!(clip.name.as_str(), "fly" | "glide") {
                rules.hover = vec![("*/*".to_string(), [0.0, 250.0])];
            }
            let report = check_clip(&set, name, id, &rules, Some(lod0));
            assert!(
                report.passed(),
                "{name}.{} failed check_clip:\n{report:#?}",
                clip.name
            );
            checked += 1;
        }
        assert!(checked >= 5, "{name} should have at least 5 clips, got {checked}");
    }
}

// ---------------------------------------------------------------------------------------------
// Env-gated deterministic `dmath`-only CPU software rasterizer for visual review captures
// (`SPECULA_P5_CAPTURES=<dir>`).

fn v3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn v3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v3_scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn v3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn v3_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v3_dot(a, a).sqrt();
    if l > 1e-12 { v3_scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

fn srgb_byte(lin: f32) -> u8 {
    let c = lin.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { 12.92 * c } else { 1.055 * dmath::pow(c, 1.0 / 2.4) - 0.055 };
    (dmath::round(s.clamp(0.0, 1.0) * 255.0) as i32).clamp(0, 255) as u8
}

/// Evaluates a mesh at a clip timestamp via exact linear-blend skinning.
fn posed_positions(model: &specula_model::Model, anims_text: &str, clip_name: &str, frac_t: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let lod0 = &model.lods[0];
    let rig = model.rig.as_ref().expect("rig");
    let skel = Skeleton::from_rig(rig).unwrap();
    let set = AnimSet::load(anims_text, skel.clone()).unwrap();
    let id = set.id(clip_name).unwrap_or_else(|| panic!("clip '{clip_name}' not found"));
    let clip = set.clip(id);
    let mut pose = skel.rest_pose();
    blend::sample(&skel, clip, set.track_bones(id), frac_t * clip.duration, Base::Rest, &mut pose);
    let mut world = Vec::new();
    let mut skin = Vec::new();
    skel.model_space(&pose, &mut world);
    skel.skin_matrices(&world, &mut skin);
    let mut pos = Vec::new();
    let mut nor = Vec::new();
    skin_into(lod0, &skin, &mut pos, &mut nor);
    (pos, nor)
}

/// Minimal 5x7 uppercase ASCII bitmap glyphs for clean panel labels.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        '3' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
    }
}

fn draw_label(buf: &mut [u8], w: u32, h: u32, x0: u32, y0: u32, text: &str) {
    let scale = 2u32;
    let pad = 4u32;
    let tw = (text.len() as u32) * 6 * scale + 2 * pad;
    let th = 7 * scale + 2 * pad;
    for dy in 0..th {
        for dx in 0..tw {
            let (px, py) = (x0 + dx, y0 + dy);
            if px < w && py < h {
                let idx = ((py * w + px) * 4) as usize;
                buf[idx] = 28;
                buf[idx + 1] = 32;
                buf[idx + 2] = 38;
                buf[idx + 3] = 255;
            }
        }
    }
    for (ci, ch) in text.chars().enumerate() {
        let g = glyph_5x7(ch.to_ascii_uppercase());
        for (ry, &bits) in g.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = x0 + pad + (ci as u32) * 6 * scale + rx * scale + sx;
                            let py = y0 + pad + (ry as u32) * scale + sy;
                            if px < w && py < h {
                                let idx = ((py * w + px) * 4) as usize;
                                buf[idx] = 242;
                                buf[idx + 1] = 245;
                                buf[idx + 2] = 250;
                                buf[idx + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_panel(
    buf: &mut [u8],
    sheet_w: u32,
    sheet_h: u32,
    ox: u32,
    oy: u32,
    pw: u32,
    ph: u32,
    mesh: &MeshData,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    yaw_deg: f32,
    pitch_deg: f32,
    show_ground: bool,
    label: &str,
) {
    // Clean studio gradient background + crisp 1 px panel border.
    for py in 0..ph {
        let grad = py as f32 / ph.max(1) as f32;
        let bg_r = (230.0 - 24.0 * grad) as u8;
        let bg_g = (236.0 - 22.0 * grad) as u8;
        let bg_b = (244.0 - 18.0 * grad) as u8;
        for px in 0..pw {
            let border = px == 0 || py == 0 || px + 1 == pw || py + 1 == ph;
            let idx = (((oy + py) * sheet_w + (ox + px)) * 4) as usize;
            if border {
                buf[idx] = 120;
                buf[idx + 1] = 130;
                buf[idx + 2] = 144;
                buf[idx + 3] = 255;
            } else {
                buf[idx] = bg_r;
                buf[idx + 1] = bg_g;
                buf[idx + 2] = bg_b;
                buf[idx + 3] = 255;
            }
        }
    }

    // Fit bounding box tightly inside the camera frustum.
    let (mut bmin, mut bmax) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &p in positions {
        for c in 0..3 {
            bmin[c] = bmin[c].min(p[c]);
            bmax[c] = bmax[c].max(p[c]);
        }
    }
    if show_ground {
        bmin[1] = bmin[1].min(0.0);
    }
    let center = v3_scale(v3_add(bmin, bmax), 0.5);
    let mut radius = 0.05f32;
    for &p in positions {
        let d = v3_sub(p, center);
        radius = radius.max(v3_dot(d, d).sqrt());
    }

    let (sy, cy) = dmath::sin_cos(yaw_deg.to_radians());
    let (sp, cp) = dmath::sin_cos(pitch_deg.to_radians());
    let cam_dir = [cp * sy, sp, cp * cy];
    let fov_rad = 34.0f32.to_radians();
    let tan_half = dmath::tan(0.5 * fov_rad);
    let aspect = pw as f32 / ph as f32;
    let dist = (radius * 1.18) / (tan_half * aspect.min(1.0));
    let eye = v3_add(center, v3_scale(cam_dir, dist));
    let fwd = v3_norm(v3_sub(center, eye));
    let up_ref = if fwd[1].abs() > 0.96 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let right = v3_norm(v3_cross(fwd, up_ref));
    let up = v3_cross(right, fwd);
    let focal_y = 0.5 * ph as f32 / tan_half;
    let cx = 0.5 * pw as f32;
    let cy_px = 0.5 * ph as f32;

    let mut zbuf = vec![f32::INFINITY; (pw * ph) as usize];
    let project = |p: [f32; 3]| -> Option<[f32; 3]> {
        let rel = v3_sub(p, eye);
        let z = v3_dot(rel, fwd);
        if z <= 1e-4 {
            return None;
        }
        let x = v3_dot(rel, right);
        let y = v3_dot(rel, up);
        Some([cx + (x / z) * focal_y, cy_px - (y / z) * focal_y, z])
    };

    // Subtle ground-plane grid at y = 0 so ground contact is visually verifiable.
    if show_ground {
        let grid_r = (radius * 1.35).max(0.2);
        let step = grid_r / 4.0;
        let mut draw_seg = |a: [f32; 3], b: [f32; 3]| {
            let (Some(pa), Some(pb)) = (project(a), project(b)) else { return };
            let steps = ((pa[0] - pb[0]).abs().max((pa[1] - pb[1]).abs()) as i32).clamp(1, 512);
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let px = dmath::round(pa[0] + (pb[0] - pa[0]) * t) as i32;
                let py = dmath::round(pa[1] + (pb[1] - pa[1]) * t) as i32;
                let pz = pa[2] + (pb[2] - pa[2]) * t;
                if px > 0 && py > 0 && px < pw as i32 - 1 && py < ph as i32 - 1 {
                    let zi = (py as u32 * pw + px as u32) as usize;
                    if pz < zbuf[zi] {
                        let idx = (((oy + py as u32) * sheet_w + (ox + px as u32)) * 4) as usize;
                        buf[idx] = 178;
                        buf[idx + 1] = 186;
                        buf[idx + 2] = 196;
                    }
                }
            }
        };
        for i in -4..=4 {
            let v = i as f32 * step;
            draw_seg([center[0] - grid_r, 0.0, center[2] + v], [center[0] + grid_r, 0.0, center[2] + v]);
            draw_seg([center[0] + v, 0.0, center[2] - grid_r], [center[0] + v, 0.0, center[2] + grid_r]);
        }
    }

    // Key sun light + cool sky fill + warm rim so dark silhouettes (crow/ostrich) read crisply.
    let key_dir = v3_norm([0.55, 0.72, 0.42]);
    let fill_dir = v3_norm([-0.65, 0.35, -0.55]);

    let n_tris = mesh.indices.len() / 3;
    for t in 0..n_tris {
        let (i0, i1, i2) = (
            mesh.indices[3 * t] as usize,
            mesh.indices[3 * t + 1] as usize,
            mesh.indices[3 * t + 2] as usize,
        );
        let (w0, w1, w2) = (positions[i0], positions[i1], positions[i2]);
        let (Some(p0), Some(p1), Some(p2)) = (project(w0), project(w1), project(w2)) else { continue };
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        if area.abs() < 1e-4 {
            continue;
        }
        let f_norm = v3_norm(v3_cross(v3_sub(w1, w0), v3_sub(w2, w0)));
        let n0 = v3_norm(v3_add(v3_scale(normals[i0], 0.65), v3_scale(f_norm, 0.35)));
        let n1 = v3_norm(v3_add(v3_scale(normals[i1], 0.65), v3_scale(f_norm, 0.35)));
        let n2 = v3_norm(v3_add(v3_scale(normals[i2], 0.65), v3_scale(f_norm, 0.35)));
        let (c0, c1, c2) = (mesh.colors[i0], mesh.colors[i1], mesh.colors[i2]);

        let min_x = (dmath::floor(p0[0].min(p1[0]).min(p2[0])) as i32).max(1);
        let max_x = (dmath::ceil(p0[0].max(p1[0]).max(p2[0])) as i32).min(pw as i32 - 2);
        let min_y = (dmath::floor(p0[1].min(p1[1]).min(p2[1])) as i32).max(1);
        let max_y = (dmath::ceil(p0[1].max(p1[1]).max(p2[1])) as i32).min(ph as i32 - 2);
        let inv_area = 1.0 / area;

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let b0 = ((p1[0] - fx) * (p2[1] - fy) - (p1[1] - fy) * (p2[0] - fx)) * inv_area;
                let b1 = ((p2[0] - fx) * (p0[1] - fy) - (p2[1] - fy) * (p0[0] - fx)) * inv_area;
                let b2 = 1.0 - b0 - b1;
                if b0 < -1e-4 || b1 < -1e-4 || b2 < -1e-4 {
                    continue;
                }
                let z = b0 * p0[2] + b1 * p1[2] + b2 * p2[2];
                let zi = (py as u32 * pw + px as u32) as usize;
                if z >= zbuf[zi] {
                    continue;
                }
                zbuf[zi] = z;

                let n = v3_norm([
                    b0 * n0[0] + b1 * n1[0] + b2 * n2[0],
                    b0 * n0[1] + b1 * n1[1] + b2 * n2[1],
                    b0 * n0[2] + b1 * n1[2] + b2 * n2[2],
                ]);
                let wp = [
                    b0 * w0[0] + b1 * w1[0] + b2 * w2[0],
                    b0 * w0[1] + b1 * w1[1] + b2 * w2[1],
                    b0 * w0[2] + b1 * w1[2] + b2 * w2[2],
                ];
                let view = v3_norm(v3_sub(eye, wp));
                let ndl = v3_dot(n, key_dir).max(0.0);
                let fill = v3_dot(n, fill_dir).max(0.0);
                let rim = dmath::pow((1.0 - v3_dot(n, view).abs()).clamp(0.0, 1.0), 2.5);
                let hemi = 0.5 + 0.5 * n[1];

                let srgb_to_lin = |b: u8| {
                    let s = f32::from(b) / 255.0;
                    dmath::pow(s, 2.2)
                };
                let cr = b0 * srgb_to_lin(c0[0]) + b1 * srgb_to_lin(c1[0]) + b2 * srgb_to_lin(c2[0]);
                let cg = b0 * srgb_to_lin(c0[1]) + b1 * srgb_to_lin(c1[1]) + b2 * srgb_to_lin(c2[1]);
                let cb = b0 * srgb_to_lin(c0[2]) + b1 * srgb_to_lin(c1[2]) + b2 * srgb_to_lin(c2[2]);

                let lr = cr * (0.20 + 0.16 * hemi + 0.78 * ndl + 0.24 * fill) + 0.14 * rim;
                let lg = cg * (0.22 + 0.17 * hemi + 0.76 * ndl + 0.26 * fill) + 0.15 * rim;
                let lb = cb * (0.24 + 0.20 * hemi + 0.72 * ndl + 0.32 * fill) + 0.17 * rim;

                let idx = (((oy + py as u32) * sheet_w + (ox + px as u32)) * 4) as usize;
                buf[idx] = srgb_byte(lr);
                buf[idx + 1] = srgb_byte(lg);
                buf[idx + 2] = srgb_byte(lb);
                buf[idx + 3] = 255;
            }
        }
    }

    draw_label(buf, sheet_w, sheet_h, ox + 8, oy + 8, label);
}

#[test]
fn render_stage_c_and_b_capture_sheets_when_requested() {
    let Ok(dir_env) = std::env::var("SPECULA_P5_CAPTURES") else {
        return;
    };
    if dir_env.trim().is_empty() {
        return;
    }
    let out_dir = PathBuf::from(dir_env);
    std::fs::create_dir_all(&out_dir).expect("create SPECULA_P5_CAPTURES dir");

    let (pw, ph) = (440u32, 300u32);
    let (sheet_w, sheet_h) = (pw * 3, ph * 4);

    // Sheet 1: Stage C — Chains & Fish (`viper`, `eel`, `trout`, `shark`)
    // Col 0: Side profile (rest), Col 1: 3/4 view (rest), Col 2: Top-3/4 active undulation pose.
    let mut sheet_c = vec![255u8; (sheet_w * sheet_h * 4) as usize];
    for (row, &name) in CHAIN_KINDS.iter().enumerate() {
        let (_, exp, model) = build_kind(name, None);
        let lod0 = &model.lods[0];
        let anims = exp.anims.as_deref().unwrap();
        let loco = if name == "viper" { "slither" } else { "swim" };
        let (posed_p, posed_n) = posed_positions(&model, anims, loco, 0.25);
        let oy = row as u32 * ph;
        render_panel(&mut sheet_c, sheet_w, sheet_h, 0, oy, pw, ph, lod0, &lod0.positions, &lod0.normals, 90.0, 6.0, true, &format!("{name} side"));
        render_panel(&mut sheet_c, sheet_w, sheet_h, pw, oy, pw, ph, lod0, &lod0.positions, &lod0.normals, 52.0, 22.0, true, &format!("{name} 3/4"));
        render_panel(&mut sheet_c, sheet_w, sheet_h, pw * 2, oy, pw, ph, lod0, &posed_p, &posed_n, 28.0, 58.0, true, &format!("{name} {loco}"));
    }
    let png_c = encode_rgba8_threads(sheet_w, sheet_h, &sheet_c, Level::Fastest, 1);
    std::fs::write(out_dir.join("c_chains_and_fish.png"), png_c).expect("write c_chains_and_fish.png");

    // Sheet 2: Stage B — Birds Spread & Folded (`crow`, `eagle`, `duck`, `ostrich`)
    // Col 0: Flight spread (`fly` mid-downstroke, or `run` for ostrich),
    // Col 1: Side profile standing folded `idle`, Col 2: 3/4 front standing folded `idle`.
    let mut sheet_b = vec![255u8; (sheet_w * sheet_h * 4) as usize];
    for (row, &name) in BIRD_KINDS.iter().enumerate() {
        let (_, exp, model) = build_kind(name, None);
        let lod0 = &model.lods[0];
        let anims = exp.anims.as_deref().unwrap();
        let (act_clip, act_t, act_ground, act_label) = if name == "ostrich" {
            ("run", 0.25, true, "run")
        } else {
            ("fly", 0.22, false, "spread fly")
        };
        let (act_p, act_n) = posed_positions(&model, anims, act_clip, act_t);
        let (idle_p, idle_n) = posed_positions(&model, anims, "idle", 0.25);
        let oy = row as u32 * ph;
        render_panel(&mut sheet_b, sheet_w, sheet_h, 0, oy, pw, ph, lod0, &act_p, &act_n, 48.0, 24.0, act_ground, &format!("{name} {act_label}"));
        render_panel(&mut sheet_b, sheet_w, sheet_h, pw, oy, pw, ph, lod0, &idle_p, &idle_n, 90.0, 6.0, true, &format!("{name} folded side"));
        render_panel(&mut sheet_b, sheet_w, sheet_h, pw * 2, oy, pw, ph, lod0, &idle_p, &idle_n, 38.0, 18.0, true, &format!("{name} folded 3/4"));
    }
    let png_b = encode_rgba8_threads(sheet_w, sheet_h, &sheet_b, Level::Fastest, 1);
    std::fs::write(out_dir.join("b_birds_spread_and_folded.png"), png_b).expect("write b_birds_spread_and_folded.png");
}
