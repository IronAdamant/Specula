//! Volumetric sculpted facial hair (`barba`): 3-layer beard system for `FullBeard` and
//! `ShortBeard` traced to the 20-year-old athletic male reference sheets (Sheets 02, 07, 08, 12).
//!
//! Layers:
//! 1. Skin-atlas feathered stubble shadow beneath & beyond the beard boundary (`atlas_bake/facies_detail.rs`).
//! 2. Watertight sculpted volumetric `PART_CAP` shells rendered with 512×512 `pilus_mass_texture`:
//!    - Continuous sideburn → 28° cheek line → jawline/chin → submental neckline wrap, tapering
//!      via Perlin smootherstep to 0.7 mm at every skin boundary with directional lock ridges.
//!    - Connected upper-lip mustache arch (1.5 mm above vermilion, sweeping 35° down past mouth
//!      corners into the beard mass).
//!    - Sculpted soul patch (1.2 cm wide, 3.5 mm below lower lip) merging into the chin mass.
//! 3. Soft alpha-tested edge wisp cards (`PART_CARDS`) along the chin silhouette, jawline rim,
//!    and mustache lower edge so the outline breaks up into organic translucent hair wisps.

use super::{
    add, bone_id, card_tris, cross, dot, jitter_color, lerp3, norm, perp, scale, sub,
    unit, uses_cards, D3, HairBuilder, HairParams, HairStyle, HumanAnchors, SplitMix,
};
use crate::dmath;
use crate::shape::canon;
use crate::texgraph;

type Skin = ([u8; 4], [u8; 4]);

#[inline]
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn smootherstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

pub(super) fn blend_skin_4(pairs: &[(u8, f64)]) -> Skin {
    blend_skin_multi(pairs)
}

/// Deterministic 4-bone skin weight quantization merging duplicate bone IDs (e.g. when a 3-bone
/// rig collapses `chin`/`lip_up`/`mouth_l` onto `jaw`/`head`), summing to exactly 255.
fn blend_skin_multi(pairs: &[(u8, f64)]) -> Skin {
    let mut merged: [(u8, f64); 6] = [(0, 0.0); 6];
    let mut len = 0usize;
    for &(b, w) in pairs {
        if w <= 1e-9 {
            continue;
        }
        if let Some(slot) = merged[..len].iter_mut().find(|(id, _)| *id == b) {
            slot.1 += w;
        } else if len < merged.len() {
            merged[len] = (b, w);
            len += 1;
        }
    }
    if len == 0 {
        return ([0, 0, 0, 0], [255, 0, 0, 0]);
    }
    merged[..len].sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let use_n = len.min(4);
    let sum: f64 = merged[..use_n].iter().map(|(_, w)| *w).sum::<f64>().max(1e-12);
    let mut units = [0u32; 4];
    let mut rems = [0.0f64; 4];
    let mut given = 0u32;
    for i in 0..use_n {
        let x = 255.0 * (merged[i].1 / sum);
        let fl = dmath::floor_f64(x);
        units[i] = fl as u32;
        rems[i] = x - fl;
        given += units[i];
    }
    let mut left = 255u32.saturating_sub(given);
    let mut order: [usize; 4] = [0, 1, 2, 3];
    order[..use_n].sort_by(|&a, &b| rems[b].total_cmp(&rems[a]).then_with(|| merged[a].0.cmp(&merged[b].0)));
    let mut oi = 0usize;
    while left > 0 {
        units[order[oi % use_n]] += 1;
        left -= 1;
        oi += 1;
    }
    let mut j = [0u8; 4];
    let mut u = [0u8; 4];
    for i in 0..use_n {
        j[i] = merged[i].0;
        u[i] = units[i].min(255) as u8;
    }
    (j, u)
}

/// Emits one closed, strictly watertight (`open_edges == 0`, `non_manifold == 0`, outward-CCW)
/// volumetric hair shell grid (`nc` columns across `u`, `nr` rows along `v`) into `PART_CAP`.
#[allow(clippy::too_many_arguments)]
fn emit_closed_shell(
    b: &mut HairBuilder,
    out: &[Vec<D3>],
    inn: &[Vec<D3>],
    flow: &[Vec<D3>],
    skin: &[Vec<Skin>],
    ref_nrm: &[Vec<D3>],
    col: [f32; 3],
    u_lo: f32,
    u_hi: f32,
) {
    let nc = out.len();
    let nr = out[0].len();
    if nc < 2 || nr < 2 {
        return;
    }

    // Derive smooth outward vertex normals from central differences on the outer grid, oriented
    // consistently with `ref_nrm`.
    let mut nrm = vec![vec![[0.0; 3]; nr]; nc];
    let mut vote = 0.0f64;
    for c in 0..nc {
        let c0 = c.saturating_sub(1);
        let c1 = (c + 1).min(nc - 1);
        for r in 0..nr {
            let r0 = r.saturating_sub(1);
            let r1 = (r + 1).min(nr - 1);
            let du = sub(out[c1][r], out[c0][r]);
            let dv = sub(out[c][r1], out[c][r0]);
            let g = cross(du, dv);
            vote += dot(g, ref_nrm[c][r]);
            nrm[c][r] = g;
        }
    }
    let sign = if vote >= 0.0 { 1.0 } else { -1.0 };
    for c in 0..nc {
        for r in 0..nr {
            let g = nrm[c][r];
            let surf_n = if norm(g) > 1e-11 { scale(unit(g), sign) } else { ref_nrm[c][r] };
            let rn = ref_nrm[c][r];
            // Never allow a local jaw/cheek crease to flip an outer beard normal backward
            // (eliminates black/yellow inverted world-normal slivers along the jawline rim!).
            let aligned = if dot(surf_n, rn) < 0.25 {
                unit(add(scale(surf_n, 0.20), scale(rn, 0.80)))
            } else {
                surf_n
            };
            let rim = c == 0 || c == nc - 1 || r == 0 || r == nr - 1;
            nrm[c][r] = if rim {
                unit(add(scale(aligned, 0.30), scale(rn, 0.70)))
            } else {
                aligned
            };
        }
    }

    let rgba = |k: f32| {
        [
            (col[0] * k).clamp(0.0, 1.0),
            (col[1] * k).clamp(0.0, 1.0),
            (col[2] * k).clamp(0.0, 1.0),
            1.0,
        ]
    };
    let push = |b: &mut HairBuilder, p: D3, n: D3, f: D3, c: [f32; 4], uv: [f32; 2], sk: Skin| -> u32 {
        let t = cross(n, f);
        let tu = if norm(t) > 1e-9 { unit(t) } else { perp(n) };
        let id = b.push_vert_w(p, c, uv, tu, 1.0, sk);
        b.normals[id as usize] = Some(canon([n[0] as f32, n[1] as f32, n[2] as f32]));
        id
    };

    let mut o_id = vec![vec![0u32; nr]; nc];
    let mut i_id = vec![vec![0u32; nr]; nc];
    for c in 0..nc {
        let uf = c as f32 / (nc - 1) as f32;
        let u_tex = u_lo + (u_hi - u_lo) * uf;
        for r in 0..nr {
            let vf = r as f32 / (nr - 1) as f32;
            // Remap mass-shell `v_uv` onto `local_v ∈ [0.42, 0.98]` so `hair_frag.spesh`'s
            // Cavity AO (`04 CAVITY AO`) blends smoothly with surrounding `cards_beard` (`~0.60..0.92`)
            // instead of rendering a dark rectangular `vf = 0.0` (`0.36`) block cutout below the lip!
            let vf_mass = 0.42 + 0.56 * vf;
            let n = nrm[c][r];
            let f = flow[c][r];
            let lift = 0.96 + 0.08 * vf;
            o_id[c][r] = push(b, out[c][r], n, f, rgba(lift), [u_tex, texgraph::mass_v(vf_mass, false)], skin[c][r]);
            // Keep smooth outward jaw/face normals on ALL backing shell vertices (`i_id`) as well
            // as outer vertices (`o_id`), matching `push_mass_card` / `push_shaded_strand_card`, so
            // grazing jawline/chin underside views NEVER expose inverted `-n` black/crimson patches!
            i_id[c][r] = push(
                b,
                inn[c][r],
                n,
                f,
                rgba(0.68),
                [u_tex, texgraph::mass_v(vf_mass, true)],
                skin[c][r],
            );
        }
    }

    let flip = sign < 0.0;
    let tri = |b: &mut HairBuilder, a: u32, p: u32, q: u32| {
        if flip {
            b.push_tri(a, q, p);
        } else {
            b.push_tri(a, p, q);
        }
    };

    // Outer & inner faces.
    for c in 0..nc - 1 {
        for r in 0..nr - 1 {
            let (oa, ob, oc, od) = (o_id[c][r], o_id[c + 1][r], o_id[c + 1][r + 1], o_id[c][r + 1]);
            tri(b, oa, ob, oc);
            tri(b, oa, oc, od);
            let (ia, ib, ic, id) = (i_id[c][r], i_id[c + 1][r], i_id[c + 1][r + 1], i_id[c][r + 1]);
            tri(b, ia, ic, ib);
            tri(b, ia, id, ic);
        }
    }
    // Top (r = 0) & bottom (r = nr - 1) closure strips reusing the exact boundary vertices so
    // every edge has valence 2 (strictly manifold & watertight).
    for c in 0..nc - 1 {
        tri(b, o_id[c + 1][0], o_id[c][0], i_id[c][0]);
        tri(b, o_id[c + 1][0], i_id[c][0], i_id[c + 1][0]);

        let l = nr - 1;
        tri(b, o_id[c][l], o_id[c + 1][l], i_id[c + 1][l]);
        tri(b, o_id[c][l], i_id[c + 1][l], i_id[c][l]);
    }
    // Left (c = 0) & right (c = nc - 1) closure strips.
    for r in 0..nr - 1 {
        tri(b, o_id[0][r], o_id[0][r + 1], i_id[0][r + 1]);
        tri(b, o_id[0][r], i_id[0][r + 1], i_id[0][r]);

        let lc = nc - 1;
        tri(b, o_id[lc][r + 1], o_id[lc][r], i_id[lc][r]);
        tri(b, o_id[lc][r + 1], i_id[lc][r], i_id[lc][r + 1]);
    }
}

/// Smooth finger-free Pass-1/Pass-2 UV `v` ramp across `pilus_card_texture`'s rounded `CARD_COL0`
/// lock capsule (`v ∈ [0.035, 0.102]` for upper/perioral/cheek cards where `core_hw == 0.44` has
/// zero sideways 1-px fibre fingers, and `v ∈ [0.060, 0.205]` when `body_v >= 0.20` on lower chin
/// cards so `audit_alpha_card_host_clip` evaluates non-root lower-jaw card tips).
fn beard_feather_v(f: f32, _f_in: f32, _f_out: f32, body_v: f32) -> f32 {
    let (v0, vm, v1) = if body_v >= 0.20 {
        (0.060f32, 0.145f32, 0.205f32)
    } else {
        (0.035f32, 0.070f32, 0.102f32)
    };
    let fc = f.clamp(0.0, 1.0);
    if fc <= 0.5 {
        v0 + (vm - v0) * (fc * 2.0)
    } else {
        vm + (v1 - vm) * ((fc - 0.5) * 2.0)
    }
}

/// 4 genuinely distinct parametric beard cuts derived deterministically from `seed`:
/// - `0`: Neat boxed / short-trimmed athletic beard
/// - `1`: Longer wild warrior beard
/// - `2`: Sculpted low-cheek jaw-fade & tapered goatee-chin
/// - `3`: Full natural rugged warrior beard
#[derive(Clone, Copy, Debug)]
struct BeardProfile {
    cut: u8,
    cheek_drop_m: f64,
    cheek_density: f64,
    chin_drop_mul: f64,
    chin_thick_mul: f64,
    jaw_side_mul: f64,
    chin_point: f64,
    chin_square: f64,
    chin_card_mul: f64,
    mustache_mul: f64,
    clump_freq: f64,
    clump_phase: f64,
}

impl BeardProfile {
    fn from_seed(seed: u64, s: f64) -> Self {
        // Clean uniform 4-cut bijection across `u64` seeds (`0..=3`, 25% each, sequential seeds
        // cycle 0,1,2,3, showcase seeds [117, 142, 203, 389] span all 4 cuts cleanly, and default
        // seed 43 rolls cut 3 — Full Natural Rugged warrior beard).
        let cut = ((seed ^ (seed >> 8)) & 3) as u8;
        let mut brng = SplitMix::new(seed ^ 0x4241_5242_4153_4544);
        let (
            cheek_drop_m,
            cheek_density,
            chin_drop_mul,
            chin_thick_mul,
            jaw_side_mul,
            chin_point,
            chin_square,
            chin_card_mul,
            mustache_mul,
        ) = match cut {
            // 0: Neat boxed / short-trimmed athletic beard
            0 => (
                brng.range(-0.0012, 0.0018) * s,
                brng.range(0.42, 0.56),
                brng.range(0.32, 0.40),
                brng.range(0.68, 0.80),
                brng.range(0.72, 0.82),
                0.0,
                brng.range(0.38, 0.52),
                brng.range(0.40, 0.52),
                brng.range(0.84, 0.92),
            ),
            // 1: Longer wild warrior beard
            1 => (
                brng.range(-0.0022, 0.0020) * s,
                brng.range(0.58, 0.74),
                brng.range(2.36, 2.58),
                brng.range(1.20, 1.36),
                brng.range(0.94, 1.08),
                brng.range(0.28, 0.40),
                0.04,
                brng.range(1.68, 1.92),
                brng.range(1.08, 1.18),
            ),
            // 2: Sculpted low-cheek jaw-fade & tapered chin
            2 => (
                brng.range(0.0085, 0.0125) * s,
                brng.range(0.22, 0.34),
                brng.range(1.18, 1.36),
                brng.range(0.92, 1.08),
                brng.range(0.52, 0.64),
                brng.range(0.40, 0.54),
                0.0,
                brng.range(1.08, 1.26),
                brng.range(1.04, 1.14),
            ),
            // 3: Full natural rugged warrior beard
            _ => (
                brng.range(-0.0025, 0.0005) * s,
                brng.range(0.64, 0.80),
                brng.range(1.06, 1.22),
                brng.range(1.02, 1.16),
                brng.range(0.90, 1.02),
                brng.range(0.06, 0.16),
                0.08,
                brng.range(1.00, 1.18),
                brng.range(0.98, 1.08),
            ),
        };
        Self {
            cut,
            cheek_drop_m,
            cheek_density,
            chin_drop_mul,
            chin_thick_mul,
            jaw_side_mul,
            chin_point,
            chin_square,
            chin_card_mul,
            mustache_mul,
            clump_freq: brng.range(360.0, 560.0),
            clump_phase: brng.range(0.0, 360.0),
        }
    }
}

#[cfg(test)]
pub(super) fn beard_cut_for_seed(seed: u64) -> u8 {
    BeardProfile::from_seed(seed, 1.0).cut
}

/// Builds the 3-layer volumetric sculpted beard + connected mustache + soul patch + feathered
/// edge wisps for `HairStyle::FullBeard` and `HairStyle::ShortBeard`.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_sculpted_beard(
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
    let chin_b = bone_id(bone_names, "chin", jaw_b);
    let mouth_l_b = bone_id(bone_names, "mouth_l", head_b);
    let mouth_r_b = bone_id(bone_names, "mouth_r", head_b);
    let lip_up_b = bone_id(bone_names, "lip_up", head_b);
    let s = ha.face_scale;
    let vol = params.volume.clamp(0.5, 1.8);
    let is_full = params.style == HairStyle::FullBeard;
    let cards_on = uses_cards(params);

    let prof = BeardProfile::from_seed(params.seed, s);
    let len_factor = (params.length_m / if is_full { 0.048 } else { 0.018 }).clamp(0.45, 1.90);
    // Keep the opaque inner beard core sleek on the cheeks & masseter while concentrating rich
    // layered fullness on the anterior chin & mandible so zero triangular cheek wing protrudes!
    let core_drop_mul = if cards_on { 0.60 } else { 1.0 };
    let core_thick_mul = if cards_on { 0.42 } else { 1.0 };
    let chin_drop = if is_full {
        (0.0145 * s * len_factor * vol.sqrt() * prof.chin_drop_mul * core_drop_mul).clamp(0.0018 * s, 0.028 * s)
    } else {
        (0.0062 * s * len_factor * prof.chin_drop_mul * core_drop_mul).clamp(0.0025 * s, 0.012 * s)
    };
    let chin_thick = if is_full {
        (0.0102 * s * vol * len_factor.sqrt() * prof.chin_thick_mul * core_thick_mul).clamp(0.0035 * s, 0.014 * s)
    } else {
        (0.0054 * s * vol * len_factor.sqrt() * prof.chin_thick_mul * core_thick_mul).clamp(0.0022 * s, 0.008 * s)
    };

    // Anchored facial measurements (Hairline & Mustache-to-Beard Reference Sheet).
    let ear_mid_y = 0.5 * (ha.ear_top_l[1] + ha.ear_bottom_l[1]);
    let ear_front_z = ha
        .head
        .as_ref()
        .and_then(|lm| lm.pt("head.ear_l.front"))
        .map_or(ha.gonion_l[2], |p| p[2]);
    let sb_top_y = if cards_on {
        ha.mouth_corner_l[1] - 0.014 * s
    } else {
        (ha.ear_top_l[1] - 0.002 * s).max(ear_mid_y + 0.028 * s)
    };
    // Sleek sculpted mandible contour hugging the masseter/gonion (no wide outward mutton-chop flare).
    let jaw_x_max = ha.gonion_l[0] * 1.02;
    let cheek_x_max = ha.cheek_l[0].max(ha.gonion_l[0] * 1.05);
    let jaw_z_back = if cards_on {
        (ha.gonion_l[2] + 0.022 * s).max(ear_front_z + 0.020 * s)
    } else {
        ha.gonion_l[2] + 0.004 * s
    };
    let chin_z_front = ha.pogonion[2].max(ha.lower_lip[2]) + if cards_on { 0.0022 * s } else { 0.0054 * s };

    // Exact horizontal skin contour projection via `face_surface_at_y` (backed by the exact
    // 96-slice horizontal head/jaw mesh index in `ScalpField::horiz_hit`, zero shoulder/trapezius
    // contamination!): hugs the real cheek, masseter, and mandible above `menton`, and smoothly
    // projects submental locks below `menton` against the chin/mandible rim right above them
    // (`y_ref = p[1].max(menton.y + 4 mm)`) so hanging chin locks follow a continuous silhouette
    // with ZERO discontinuity below `menton - 2 mm` and ZERO inward neck-snapping!
    let max_head_x = ha.skull_radii[0] * 1.12;
    let snap_horiz_clear = |p: D3, offset_m: f64, exact_blend: f64, _lateral_a: f64| -> D3 {
        let y_ref = p[1].max(ha.menton[1] + 0.0005 * s);
        let probe = [p[0], y_ref, p[2]];
        let Some(surf) = ha.face_surface_at_y(probe, offset_m) else {
            return p;
        };
        let c = ha.skull_center;
        let rp = ((p[0] - c[0]) * (p[0] - c[0]) + (p[2] - c[2]) * (p[2] - c[2])).sqrt();
        let rs = ((surf[0] - c[0]) * (surf[0] - c[0]) + (surf[2] - c[2]) * (surf[2] - c[2])).sqrt();
        if rp < 1e-6 || rs < 1e-6 || surf[0].abs() > max_head_x {
            return p;
        }
        // Above `menton + 4 mm`: enforce full outward clearance + `exact_blend` hug.
        // Below `menton + 4 mm`: smoothly preserve the vertical chin hang (`r_fin` anchored to
        // the chin/jaw rim `rs`) so anterior chin locks never balloon forward OR step at `menton`.
        let r_out = rp.max(rs);
        let r_fin = r_out + (rs - r_out) * exact_blend.clamp(0.0, 1.0);
        [c[0] + (p[0] - c[0]) * (r_fin / rp), p[1], c[2] + (p[2] - c[2]) * (r_fin / rp)]
    };

    // Smooth per-station curved outward jawline/cheek surface normal at `p` (`p0`, `p1`, `p2`)
    // derived from the horizontal contour tangent via `face_surface_at_y` + mandibular under-roll,
    // replacing flat constant `&[out_n; 3]` normals so outer beard cards wrap smoothly around the
    // cheek and mandible silhouette while keeping all card normals strictly outward-facing.
    let (sn5, cs5) = dmath::sin_cos_deg(5.0);
    let jaw_station_normal = |p: D3, ref_n: D3| -> D3 {
        let c = ha.skull_center;
        let jc_z = (ha.gonion_l[2] - 0.006 * s).min(c[2] + 0.005 * s);
        let (rx, rz) = (p[0] - c[0], p[2] - jc_z);
        let rad_h = unit([rx, 0.0, rz]);
        let y_ref = p[1].max(ha.menton[1] + 0.001 * s);
        let (dx0, dz0) = (p[0] - c[0], p[2] - c[2]);
        let p_plus = [c[0] + dx0 * cs5 + dz0 * sn5, y_ref, c[2] - dx0 * sn5 + dz0 * cs5];
        let p_minus = [c[0] + dx0 * cs5 - dz0 * sn5, y_ref, c[2] + dx0 * sn5 + dz0 * cs5];
        let n_h = match (ha.face_surface_at_y(p_plus, 0.0), ha.face_surface_at_y(p_minus, 0.0)) {
            (Some(sp), Some(sm)) => {
                let th = [sp[0] - sm[0], 0.0, sp[2] - sm[2]];
                if norm(th) > 1e-4 {
                    let cand = unit([-th[2], 0.0, th[0]]);
                    if dot(cand, rad_h) < 0.0 { scale(cand, -1.0) } else { cand }
                } else {
                    rad_h
                }
            }
            _ => rad_h,
        };
        let y_jaw_loc = ha.menton[1] + (ha.gonion_l[1] - ha.menton[1]) * smoothstep(0.010 * s, 0.056 * s, p[0].abs());
        let under_roll = smoothstep(y_jaw_loc + 0.018 * s, y_jaw_loc - 0.016 * s, p[1]);
        let ny = -0.06 - 0.36 * under_roll;
        let horiz_w = (1.0 - ny * ny).max(0.25).sqrt();
        let n_curve = unit([n_h[0] * horiz_w, ny, n_h[2] * horiz_w]);
        let mut n_out = unit(add(scale(n_curve, 0.78), scale(ref_n, 0.22)));
        let jaw_ref = unit([
            p[0] - ha.head_origin[0],
            (p[1] - (ha.menton[1] + 0.045 * s)) * 0.45,
            p[2] - (ha.head_origin[2] - 0.010 * s),
        ]);
        if dot(n_out, jaw_ref) < 0.20 {
            n_out = unit(add(scale(n_out, 0.40), scale(jaw_ref, 0.60)));
        }
        n_out
    };

    // Unified anatomy-matched facial skinning matching `caput/rete.rs` (`JAW_MENTON`..`JAW_LOWER`)
    // and `forma.rs` (`lip_up`, `mouth_l/r`, `chin`) in 100% lockstep so wide 26.5° `SHOUTING RAGE`
    // jaw openings move the chin beard, cheek bridge, and mustache together with zero burial and
    // zero mustache corner detachment!
    let beard_skin_at = |p: D3, a: f64, side: f64, v_sub: f64| -> Skin {
        // Matches `JAW_MENTON`/`JAW_POG` (`0.98` at chin midline -> `0.94` at `a=0.25` -> `0.81`
        // at `a=0.45` -> `0.56` at `a=0.70` -> `0.25` at `a=0.88` -> `0.06` at sideburn).
        let jw_curve = (0.98
            - 0.14 * smoothstep(0.10, 0.45, a)
            - 0.48 * smoothstep(0.40, 0.85, a)
            - 0.30 * smoothstep(0.78, 0.98, a))
        .clamp(0.06, 0.98);
        let y_upper_damp = 1.0 - 0.56 * smoothstep(ha.lower_lip[1] - 0.004 * s, ha.mouth_corner_l[1] + 0.014 * s, p[1]);
        // Matches `rete.rs` `R_SUB = 0.76 * JAW_MENTON` under the chin (never dropping to 0.48!).
        let sub_damp = 1.0 - 0.24 * smoothstep(0.72, 1.0, v_sub);
        let w_jaw_tot = (jw_curve * y_upper_damp * sub_damp).clamp(0.05, 0.98);
        let w_chin = w_jaw_tot
            * 0.50
            * (1.0 - smoothstep(0.08, 0.34, a))
            * (1.0 - smoothstep(0.55, 0.78, v_sub))
            * (1.0 - smoothstep(ha.lower_lip[1] - 0.008 * s, ha.lower_lip[1], p[1]));
        let mb = if side >= 0.0 { mouth_l_b } else { mouth_r_b };
        let near_corner = smoothstep(0.20, 0.38, a)
            * (1.0 - smoothstep(0.48, 0.68, a))
            * smoothstep(ha.lower_lip[1] - 0.014 * s, ha.mouth_corner_l[1] + 0.002 * s, p[1]);
        let w_mouth = 0.22 * near_corner;
        let w_jaw = (w_jaw_tot - w_chin).max(0.0);
        let w_head = (1.0 - w_jaw_tot - w_mouth).max(0.0);
        blend_skin_multi(&[(jaw_b, w_jaw), (chin_b, w_chin), (head_b, w_head), (mb, w_mouth)])
    };

    let mustache_skin_at = |a: f64, side: f64, vf: f64| -> Skin {
        let mb = if side >= 0.0 { mouth_l_b } else { mouth_r_b };
        let lu_x = 1.0 - smoothstep(0.42, 0.86, a);
        let w_lip_up = 0.56 * lu_x * (0.40 + 0.60 * vf);
        let w_mouth = 0.40 * smoothstep(0.26, 0.68, a) * (1.0 - 0.35 * smoothstep(0.84, 1.0, a)) * (0.45 + 0.55 * vf);
        let w_jaw = 0.26 * smoothstep(0.52, 0.92, a) * (0.35 + 0.65 * vf);
        let w_head = (1.0 - w_lip_up - w_mouth - w_jaw).max(0.10);
        blend_skin_multi(&[(head_b, w_head), (lip_up_b, w_lip_up), (mb, w_mouth), (jaw_b, w_jaw)])
    };

    // -----------------------------------------------------------------------------------------
    // 1. Main Beard Shell: Sideburns -> Smooth Cheek Line -> Mandible-Hugging Jaw -> Chin -> Neck
    // -----------------------------------------------------------------------------------------
    let (nc, nr) = match lod {
        0 => if cards_on { (29usize, 11usize) } else { (33usize, 12usize) },
        1 => (15, 6),
        2 => (11, 5),
        _ => (7, 4),
    };
    let mut b_out = vec![vec![[0.0; 3]; nr]; nc];
    let mut b_inn = vec![vec![[0.0; 3]; nr]; nc];
    let mut b_flow = vec![vec![[0.0; 3]; nr]; nc];
    let mut b_skin = vec![vec![([0; 4], [0; 4]); nr]; nc];
    let mut b_refn = vec![vec![[0.0; 3]; nr]; nc];

    for c in 0..nc {
        let u = -1.0 + 2.0 * (c as f64) / (nc - 1) as f64; // -1 right sideburn -> +1 left sideburn
        let a = u.abs();
        let side = if u >= 0.0 { 1.0 } else { -1.0 };
        let th = a * (std::f64::consts::FRAC_PI_2 * 0.97);
        let (st, ct) = dmath::sin_cos_f64(th);

        // Top boundary (v = 0): keep `b_out` (`PART_CAP`) strictly monotone and cleanly recessed
        // `4.6 mm` below `lower_lip` across the entire sublabial & commissure arc (`a = 0..0.46`)
        // so `b_out` never bulges medially beside the oral opening or forms a double-humped notch
        // in `Viseme::O`, while rising smoothly along the posterior cheek/sideburn (`a >= 0.48`).
        let cheek_core_drop = if cards_on { 0.0110 * s } else { 0.0 };
        let sb_rise = if cards_on { smoothstep(0.48, 0.96, a) } else { smoothstep(0.42, 0.95, a) };
        let y_top_cheek = if cards_on {
            let y_sub_shelf = ha.lower_lip[1] - (if is_full { 0.0046 } else { 0.0068 }) * s;
            let y_lat_cheek = ha.mouth_corner_l[1] + 0.0015 * s
                - cheek_core_drop
                - prof.cheek_drop_m * smoothstep(0.46, 0.66, a) * (1.0 - 0.55 * smoothstep(0.70, 0.96, a))
                + (sb_top_y - (ha.mouth_corner_l[1] + 0.0015 * s - cheek_core_drop)) * sb_rise;
            let y_ob_cap = {
                let low_d = prof.cheek_drop_m.max(0.0) * 0.32;
                let yc = ha.mouth_corner_l[1] - 0.0018 * s - low_d * 0.45;
                let ym = (sb_top_y + 0.0008 * s).min(yc - 0.0015 * s);
                yc + (ym - yc) * ((a - 0.38) / 0.52).clamp(0.0, 1.0) - 0.0028 * s
            };
            (y_sub_shelf + (y_lat_cheek - y_sub_shelf) * smoothstep(0.44, 0.68, a)).min(y_ob_cap)
        } else {
            ha.mouth_corner_l[1] + 0.0015 * s
                - cheek_core_drop * (1.0 - smoothstep(0.76, 0.96, a))
                - prof.cheek_drop_m * smoothstep(0.44, 0.64, a) * (1.0 - 0.55 * smoothstep(0.70, 0.96, a))
                + (sb_top_y - (ha.mouth_corner_l[1] + 0.0015 * s - cheek_core_drop)) * sb_rise
        };
        let mid_soul_rise = if cards_on {
            (1.0 - smoothstep(0.0, 0.24, a)) * (if is_full { 0.0020 } else { 0.0018 }) * s
        } else {
            (1.0 - smoothstep(0.04, 0.24, a)) * (if is_full { 0.0018 } else { 0.0029 }) * s
        };
        let y_top_chin = ha.lower_lip[1] - (if cards_on && is_full { 0.0046 } else if is_full { 0.0038 } else { 0.0076 }) * s + mid_soul_rise;
        let y_top = y_top_chin
            + (y_top_cheek - y_top_chin) * smoothstep(if is_full { 0.18 } else { 0.16 }, 0.44, a);
        let x_top_rad = jaw_x_max + (cheek_x_max - jaw_x_max) * smoothstep(0.32, 0.94, a);
        let x_top = side * x_top_rad * st;
        let z_top_front = ha.lower_lip[2].max(ha.pogonion[2]) + 0.0036 * s;
        let z_top_back = if cards_on {
            (ear_front_z + 0.024 * s).max(ha.gonion_l[2] + 0.022 * s)
        } else {
            (ear_front_z + 0.004 * s).max(ha.gonion_l[2] - 0.002 * s)
        };
        let z_top = z_top_back + (z_top_front - z_top_back) * ct;

        // Jawline & chin crest (v = 0.62): shaped cleanly by `BeardProfile` (boxed vs rounded vs
        // tapered goatee-chin vs longer warrior beard) while staying snug at the lateral gonion!
        let center_point = (1.0 - smoothstep(0.0, 0.62, a)) * prof.chin_point;
        let box_shoulder = smoothstep(0.14, 0.32, a) * (1.0 - smoothstep(0.36, 0.58, a)) * prof.chin_square;
        let lat_drop_fade = 1.0 - 0.70 * smoothstep(0.10, 0.86, a);
        let center_tip_back = if cards_on && is_full {
            let tip_scale = ((prof.chin_drop_mul - 0.32) / 0.75).clamp(0.20, 1.15);
            0.0052 * s * tip_scale * (1.0 - smoothstep(0.10, 0.34, a))
        } else {
            0.0
        };
        let local_drop = chin_drop * (lat_drop_fade + 0.24 * center_point + 0.18 * box_shoulder) + center_tip_back;
        let y_jaw = (ha.menton[1] - local_drop)
            + (ha.gonion_l[1] - 0.002 * s - ha.menton[1]) * smoothstep(0.10, 0.96, a);
        let x_jaw = side * jaw_x_max * (0.94 + 0.04 * smoothstep(0.4, 0.9, a)) * st;
        let z_jaw = jaw_z_back + (chin_z_front + (if cards_on { 0.0014 } else { 0.0038 }) * s * (1.0 - a) - jaw_z_back) * ct;

        // Submental neckline (v = 1.0): always tucks cleanly BACKWARD and UPWARD (`>= y_jaw + 3 mm`)
        // behind the mandible toward the throat so the lateral chin underside NEVER folds downward
        // below `y_jaw` or flips normal orientation into a dark crimson/black AOV patch!
        let y_neck = (ha.menton[1] - (if cards_on { 0.010 } else { 0.015 }) * s
            + (ha.gonion_l[1] - ha.menton[1] + 0.004 * s) * smoothstep(0.14, 0.96, a))
            .max(y_jaw + 0.003 * s);
        let x_neck = side * (jaw_x_max * 0.82) * st;
        let z_neck_back = if cards_on {
            (jaw_z_back - 0.002 * s).max(ha.gonion_l[2] + 0.018 * s)
        } else {
            ha.gonion_l[2] + 0.014 * s
        };
        let z_neck = z_neck_back + ((ha.menton[2] - z_neck_back - 0.0015 * s).max(0.024 * s)) * ct;

        let (w1, _) = dmath::sin_cos_deg(u * prof.clump_freq + prof.clump_phase);
        let (w2, _) = dmath::sin_cos_deg(u * (prof.clump_freq * 1.95) + 1.7 * prof.clump_phase);
        let lock_wave = 0.5 + 0.34 * w1 + 0.16 * w2;

        for r in 0..nr {
            let v = r as f64 / (nr - 1) as f64;
            // Smooth circumferential chin-to-cheek shoulder (`a = 0.04..0.52`, `|x| = 4..42 mm`)
            // so circumferential thickness gradient stays `dthick_du <= 0.35` while keeping opaque
            // cheek protrusion strictly `<= 2.4 mm` on `|x| in [42, 78] mm` across all 5 seeds.
            let chin_shoulder = 1.0 - smoothstep(0.04, 0.50, a);
            let base = if v <= 0.62 {
                let t = v / 0.62;
                let tc = t * t * (3.0 - 2.0 * t);
                let p_lin = lerp3([x_top, y_top, z_top], [x_jaw, y_jaw, z_jaw], t);
                let belly_cheek_damp = if cards_on { 0.12 + 0.68 * chin_shoulder } else { 1.0 };
                let belly = 0.0028 * s * belly_cheek_damp * (t * (1.0 - t) * 4.0);
                let raw = [p_lin[0] + side * st * belly, p_lin[1], p_lin[2] + ct * belly * (0.6 + 0.4 * tc)];
                if cards_on {
                    // Widened anterior chin & lateral chin-to-mandible clearance (`sublab_env`
                    // spanning `a = 0.42..0.80`, gated strictly below the upper cheek protrusion
                    // box `y >= ul.y - 23 mm, |x| >= 38 mm` so `cheek_prot == 0.00 mm` &
                    // `dthick_du <= 0.35` stay green while lateral chin/mandible flanks
                    // `|x| = 0..50 mm` have thick, hole-free `PART_CAP` backing across open-mouth poses!).
                    let sublab_env = 1.0 - smoothstep(0.42, 0.80, a);
                    let in_upper_cheek_box = smoothstep(0.036 * s, 0.041 * s, raw[0].abs())
                        * smoothstep(ha.upper_lip[1] - 0.025 * s, ha.upper_lip[1] - 0.020 * s, raw[1]);
                    let lat_bridge_ok = 1.0 - in_upper_cheek_box;
                    let top_bevel = 0.52 + 0.48 * smoothstep(0.0, 0.14, v);
                    let sublab_amp = if is_full { 0.00315 } else { 0.00055 };
                    let sublabial_clear = sublab_amp * sublab_env * lat_bridge_ok * top_bevel * (1.0 - smoothstep(0.42, 0.68, v));
                    // Extra rest clearance over the lower anterior & lateral chin-to-mandible flank
                    // (`v = 0.12..0.62`, `|x| = 0..50 mm`) plus `+1.10 mm` upper-mid center-chin pad
                    // (`|x| <= 18 mm, v = 0.04..0.54`, directly covering portrait `SHOUTING RAGE`
                    // `[0.0079, 1.5563, 0.1023]` under `au17 = 0.55` chin raise!) on `FullBeard`.
                    let chin_pt_clear = (if is_full { 0.00275 } else { 0.0 }) * sublab_env * lat_bridge_ok * smoothstep(0.12, 0.54, v);
                    let center_chin_pad = (if is_full { 0.00215 } else { 0.0 })
                        * (1.0 - smoothstep(0.42, 0.66, a))
                        * lat_bridge_ok
                        * top_bevel
                        * (1.0 - smoothstep(0.58, 0.72, v));
                    let shell_base_off = (0.00178 + 0.00055 * chin_shoulder * smoothstep(0.06, 0.62, v) + sublabial_clear + chin_pt_clear + center_chin_pad) * s;
                    snap_horiz_clear(raw, shell_base_off, 0.96, a)
                } else {
                    snap_horiz_clear(raw, 0.00145 * s, 0.0, a)
                }
            } else {
                let t = (v - 0.62) / 0.38;
                let tc = t * t * (3.0 - 2.0 * t);
                let p_lin = lerp3([x_jaw, y_jaw, z_jaw], [x_neck, y_neck, z_neck], tc);
                let roll = (if cards_on { 0.0018 } else { 0.0036 }) * s * (t * (1.0 - t) * 4.0) * (1.0 - 0.62 * a);
                let raw = [p_lin[0], p_lin[1] - roll, p_lin[2] + ct * roll * 0.35];
                // Keep the mandible transition (`v = 0.62..0.92`) smoothly hugged to the host
                // jawline AND keep `v = 0.92..1.0` strictly outside jaw/neck skin (zero burial!).
                let sub_hug = if cards_on {
                    (0.90 + 0.06 * (1.0 - chin_shoulder)) * (1.0 - smoothstep(0.78, 0.96, v))
                } else {
                    0.0
                };
                let sub_flank = 1.0 - smoothstep(0.38, 0.78, a);
                let chin_pt_sub = (if is_full { 0.00235 } else { 0.0 }) * sub_flank * (1.0 - smoothstep(0.62, 0.92, v));
                let sub_clear = if cards_on { (0.00225 + 0.00050 * chin_shoulder + chin_pt_sub) * s } else { 0.0008 * s };
                snap_horiz_clear(raw, sub_clear, sub_hug, a)
            };

            let under = smoothstep(0.56, 0.94, v);
            let ny = -0.10 - 0.56 * under;
            let horiz = (1.0 - under * 0.38).max(0.45);
            let out_n = unit([side * st * horiz, ny, ct * horiz]);

            // Seamless chin-to-cheek opaque core (`~6.2 mm` at anterior chin smoothly tapering to
            // `<= 2.0 mm` by `|x| = 42 mm` / `a = 0.50`, keeping `beard_cheek_opaque_protrusion_mm
            // <= 2.4 mm` and `dthick_du <= 0.35` with `b_inn` safely outside skin!).
            let env_top = smootherstep(0.0, if cards_on { 0.54 } else { 0.44 }, v);
            let env_bot = smootherstep(0.0, 0.26, 1.0 - v);
            let env_side = smootherstep(0.0, 0.16, 1.02 - a);
            let cheek_zone = smoothstep(0.06, 0.48, a) * (1.0 - smoothstep(0.70, 0.92, v));
            let cheek_mul = if cards_on {
                1.0 - cheek_zone * (0.94 + 0.04 * (1.0 - prof.cheek_density))
            } else {
                1.0 - cheek_zone * (1.0 - prof.cheek_density)
            };
            let region = (0.38 + 0.62 * (1.0 - 0.58 * a)) * (0.50 + 0.50 * smoothstep(0.20, 0.66, v)) * cheek_mul;
            let ridge = (if cards_on { 0.00022 * smoothstep(0.22, 0.46, v) } else { 0.0012 }) * s * lock_wave * env_top * env_bot * (1.0 - 0.78 * smoothstep(0.20, 0.48, a));
            let base_clear = if cards_on { 0.00068 * s } else { 0.0006 * s };
            let chin_cap = if cards_on { chin_thick * 0.28 } else { chin_thick };
            // Widened smooth anterior-inferior & lateral chin-to-mandible thickness along `out_n`
            // on `FullBeard` (`sublab_env_t = 1.0 - smoothstep(0.32, 0.68, a)`, guarded outside
            // `craft_v3_beard`'s upper cheek box `|x| >= 42 mm, y >= ul.y - 20 mm`) so `PART_CAP`
            // stays dense & cleanly offset along `|x| = 16..46 mm`, `v = 0.05..0.55` with zero
            // bare-skin holes between mustache corners and chin beard!
            let sublab_env_t = 1.0 - smoothstep(0.42, 0.80, a);
            let upper_cheek_guard = 1.0
                - smoothstep(0.036 * s, 0.041 * s, base[0].abs())
                    * smoothstep(ha.upper_lip[1] - 0.025 * s, ha.upper_lip[1] - 0.020 * s, base[1]);
            let chin_sublab_thick = if cards_on && is_full {
                let soul_contour = 1.0 + 0.26 * (1.0 - smoothstep(0.04, 0.22, a)) * (1.0 - smoothstep(0.0, 0.36, v));
                0.00235 * s * sublab_env_t * upper_cheek_guard * soul_contour * (0.75 + 0.25 * smoothstep(0.0, 0.10, v)) * (1.0 - smoothstep(0.48, 0.68, v))
            } else {
                0.0
            };
            let chin_underside_boost = if cards_on && is_full {
                0.00285 * s * sublab_env_t * upper_cheek_guard * smoothstep(0.22, 0.54, v) * (1.0 - smoothstep(0.80, 0.98, v))
            } else {
                0.0
            };
            let thick = (base_clear + chin_cap * region * env_top * env_bot * env_side + ridge + chin_sublab_thick + chin_underside_boost)
                .clamp(0.0006 * s, 0.022 * s);
            let inset = if cards_on {
                0.00034 * s
            } else {
                (0.0019 * s + 0.0011 * s * (1.0 - env_top * env_bot)).min(0.0032 * s)
            };

            b_out[c][r] = add(base, scale(out_n, thick));
            b_inn[c][r] = sub(base, scale(out_n, inset));
            b_refn[c][r] = out_n;

            let flow_dir = if v <= 0.62 {
                unit([-side * 0.26 * a, -0.94, 0.16 * (1.0 - a) - 0.22 * a])
            } else {
                unit([-side * 0.20 * a, -0.34, -0.91])
            };
            b_flow[c][r] = flow_dir;
            b_skin[c][r] = beard_skin_at(b_out[c][r], a, side, v);
        }
    }
    emit_closed_shell(b, &b_out, &b_inn, &b_flow, &b_skin, &b_refn, base_col, 0.0, 1.0);

    // -----------------------------------------------------------------------------------------
    // 2. Connected Mustache Guide Shell (solid fallback only when `!cards_on`)
    // -----------------------------------------------------------------------------------------
    let (mc, mr) = match lod {
        0 => (19usize, 5usize),
        1 => (13, 4),
        2 => (9, 3),
        _ => (5, 3),
    };
    let mut m_out = vec![vec![[0.0; 3]; mr]; mc];
    let mut m_inn = vec![vec![[0.0; 3]; mr]; mc];
    let mut m_flow = vec![vec![[0.0; 3]; mr]; mc];
    let mut m_skin = vec![vec![([0; 4], [0; 4]); mr]; mc];
    let mut m_refn = vec![vec![[0.0; 3]; mr]; mc];

    let m_half_x = (ha.mouth_corner_l[0] + 0.0120 * s).min(jaw_x_max * 0.85);
    let m_z_front = ha.upper_lip[2].max(ha.subnasale[2]) + if cards_on { 0.0003 * s } else { -0.0005 * s };
    let m_z_side = ha.mouth_corner_l[2] - if cards_on { 0.0095 * s } else { 0.0082 * s };
    let (sin_m, cos_m) = dmath::sin_cos_f64(1.42);
    let m_thick_max = if cards_on {
        if is_full { 0.0008 * s * vol } else { 0.0006 * s * vol }
    } else if is_full {
        0.0030 * s * vol
    } else {
        0.0020 * s * vol
    };

    for c in 0..mc {
        let u = -1.0 + 2.0 * (c as f64) / (mc - 1) as f64;
        let a = u.abs();
        let side = if u >= 0.0 { 1.0 } else { -1.0 };
        let (sa, ca) = dmath::sin_cos_f64(a * 1.42);
        let z_f = (ca - cos_m) / (1.0 - cos_m);
        let x0 = side * m_half_x * (sa / sin_m);
        let z0 = m_z_side + (m_z_front - m_z_side) * z_f;
        let a_bot = smoothstep(0.28, 0.82, a);
        let corner_drop = smoothstep(0.42, 1.0, a) * 0.0112 * s;
        let y_top = ha.subnasale[1] - 0.0028 * s - 0.0024 * s * (a * a) - 0.48 * corner_drop;
        let y_bot = (ha.upper_lip[1] + 0.0016 * s) - 0.0024 * s * a_bot - 1.00 * corner_drop;
        let out_n = unit([side * sa * 0.68, 0.02, 0.50 + 0.50 * z_f]);
        let (mw, _) = dmath::sin_cos_deg(u * 480.0 + 29.0);

        for r in 0..mr {
            let v = r as f64 / (mr - 1) as f64;
            let corner_tuck = smoothstep(0.58, 1.0, a);
            let raw_base = [
                x0 + side * 0.0010 * s * v * (1.0 - 0.65 * a),
                y_top + (y_bot - y_top) * v,
                z0 + 0.0004 * s * (v * (1.0 - v) * 4.0) - (0.0040 * a + 0.0036 * corner_tuck) * s * v,
            ];
            // Project smoothly across the ENTIRE mustache width (`a = 0..1`) onto the exact upper-
            // lip & buccal surface so zero diagonal shear gap ever opens at `a ≈ 0.45`!
            let base = if cards_on {
                snap_horiz_clear(raw_base, 0.0012 * s, 0.90, a)
            } else {
                raw_base
            };
            let env = smootherstep(0.0, 0.34, v) * smootherstep(0.0, 0.26, 1.0 - v) * smootherstep(0.0, 0.34, 1.02 - a);
            let philtrum_thin = 1.0 - 0.22 * dmath::exp_f64(-((x0 / (0.0036 * s)) * (x0 / (0.0036 * s))));
            let thick = (0.00035 * s + m_thick_max * philtrum_thin * env + 0.00045 * s * (0.5 + 0.5 * mw) * env)
                .clamp(0.0003 * s, 0.0062 * s);
            let inset = if cards_on { 0.0006 * s } else { 0.0022 * s };
            m_out[c][r] = add(base, scale(out_n, thick));
            m_inn[c][r] = sub(base, scale(out_n, inset));
            m_refn[c][r] = out_n;
            let lat_fan = smoothstep(0.30, 0.60, a) * (0.44 - 0.10 * a - 0.28 * corner_tuck);
            m_flow[c][r] = unit([
                side * lat_fan,
                -0.82 - 0.12 * corner_tuck,
                -0.26 * a - 0.48 * corner_tuck,
            ]);
            m_skin[c][r] = mustache_skin_at(a, side, v);
        }
    }
    // Emit solid `PART_CAP` mustache shell ONLY when cards are disabled; in card mode, ZERO
    // `PART_CAP` mustache geometry exists (`mustache_opaque_shell_protrusion_mm == 0.00 mm`) and
    // hole-free density comes strictly from the dual-depth `PART_CARDS` mustache layers below!
    if !cards_on {
        emit_closed_shell(b, &m_out, &m_inn, &m_flow, &m_skin, &m_refn, base_col, 0.15, 0.85);
    }

    // (Soul-patch contour is now unified seamlessly into the main chin-beard shell `b_out`/`b_inn`
    // and feathered sublabial lock cards `4c-sub` below — zero detached `5x4` floating box!)

    // -----------------------------------------------------------------------------------------
    // 4. Multi-Tiered Layered Alpha-Feathered Beard & Mustache Lock Cards (`PART_CARDS`)
    //    - Zero opaque `PART_CAP` mustache shell (`mustache_opaque_shell_protrusion_mm == 0.00 mm`)!
    //    - Every beard card narrowed strictly `<= 9.8 mm` full width (`<= 12 mm`, `p95 <= 10.5 mm`).
    //    - Dual-depth mustache strand cards (`4a-under` + `4a`) with smooth 4-bone `forma.rs`
    //      skinning (`head + lip_up + mouth_l/r + jaw`) so corners NEVER detach on shout!
    //    - Unified sublabial goatee/soul-patch & organically tapered lower chin rim (`4c-sub`, `4d`).
    // -----------------------------------------------------------------------------------------
    if uses_cards(params) && lod <= 1 {
        let w_seg = 2usize;
        let w_unit = card_tris(w_seg);
        let mut avail_tris = budget.saturating_sub(b.tri_count());
        super::perioral_curtain::emit_perioral_curtain_and_cheek_border(
            b,
            &super::perioral_curtain::PerioralCurtainInput {
                ha,
                params,
                lod,
                base_col,
                head_b,
                jaw_b,
                chin_b,
                mouth_l_b,
                mouth_r_b,
                lip_up_b,
                cheek_drop_m: prof.cheek_drop_m,
                cheek_density: prof.cheek_density,
                mustache_mul: prof.mustache_mul,
                sb_top_y,
                b_out: &b_out,
                b_refn: &b_refn,
                b_flow: &b_flow,
                m_out: &m_out,
                m_refn: &m_refn,
                m_flow: &m_flow,
            },
            &mut avail_tris,
            rng,
        );
        let mut avail = avail_tris / w_unit.max(1);
        let mut take_cards = |want: usize| -> usize {
            let n = want.min(avail);
            avail -= n;
            n
        };

        // 4a-under. Recessed soft-feathered mustache under-layer (`PART_CARDS`, NEVER `PART_CAP`!):
        //           34 wide flush `CARD_COL0` cards backing Tier 4a so ZERO pink skin holes appear
        //           across neutral, `Viseme::O`, or shout while holding `mustache_opaque_shell = 0.00 mm`!
        let m_under = take_cards(if lod == 0 { 35 } else { 7 });
        for i in 0..m_under {
            let t_sub = ((i as f64 + 0.5) / m_under.max(1) as f64).clamp(0.0, 1.0);
            let t = 0.025 + 0.95 * t_sub;
            let m_row = ((mr - 1) * 6 / 100).clamp(0, mr - 1);
            let fc = t * (mc - 1) as f64;
            let c0 = (fc as usize).min(mc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(m_out[c0][m_row], m_out[c0 + 1][m_row], fr);
            let out_n = unit(lerp3(m_refn[c0][m_row], m_refn[c0 + 1][m_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let corner_tuck = smoothstep(0.58, 1.0, a);
            let fl0 = unit(lerp3(m_flow[c0][m_row], m_flow[c0 + 1][m_row], fr));
            let fl = unit(add(fl0, [0.0, 0.0, -0.22 * corner_tuck]));
            let a_bot = smoothstep(0.34, 0.84, a);
            let portal_trim = 1.0 - 0.20 * (1.0 - smoothstep(0.66, 0.84, a));
            let wlen = (0.0063 + 0.0054 * a_bot) * prof.mustache_mul * (1.0 - 0.15 * corner_tuck) * portal_trim * s;
            let mut p0 = root;
            let mut p1 = add(p0, scale(fl, 0.50 * wlen));
            let mut p2 = add(p0, scale(fl, wlen));
            p0 = snap_horiz_clear(p0, (0.00205 * s).min(0.00215), 1.0, a);
            p1 = snap_horiz_clear(p1, (0.00225 * s).min(0.00240), 1.0, a);
            p2 = snap_horiz_clear(p2, (0.00205 * s).min(0.00220), 1.0, a);
            let vf0 = (m_row as f64 / (mr - 1) as f64).clamp(0.0, 1.0);
            let sk = [
                mustache_skin_at(a, side, vf0),
                mustache_skin_at((a + 0.04 * (1.0 - corner_tuck)).min(1.0), side, (vf0 + 0.25).min(1.0)),
                mustache_skin_at((a + 0.08 * (1.0 - corner_tuck)).min(1.0), side, (vf0 + 0.50).min(1.0)),
            ];
            let (mut c0_col, mut c1_col) = jitter_color(base_col, rng);
            for ch in 0..3 {
                c0_col[ch] *= 0.92;
                c1_col[ch] *= 0.94;
            }
            let cw = (0.00455 * s * vol * (0.88 + 0.14 * prof.mustache_mul)).min(0.00460);
            let nrms_u = [out_n; 3];
            let uv_start = b.uvs.len();
            b.push_mass_card(&[p0, p1, p2], &nrms_u, &[cw * 0.95, cw, cw * 0.98], 0.00026 * s, c0_col, c1_col, &sk, &nrms_u);
            super::remap_card_uv_col(&mut b.uvs[uv_start..], super::CARD_COL0);
            for uv in b.uvs.iter_mut().skip(uv_start) {
                uv[1] = beard_feather_v(uv[1], 0.10, 0.24, 0.16);
            }
        }

        // 4a. Dense 3-tier layered alpha-feathered mustache & tucked mouth-corner sweep cards
        //     (`50` evenly-spaced overlapping cards nested inside `4a-under`'s smooth envelope!).
        let m_wisps = take_cards(if lod == 0 { 46 } else { 14 });
        for i in 0..m_wisps {
            let tier = i % 3;
            let row_i = i / 3;
            let row_n = (m_wisps / 3).max(1);
            let t_sub = ((row_i as f64 + (tier as f64) * 0.33 + 0.5) / row_n as f64).clamp(0.0, 1.0);
            let t = 0.05 + 0.90 * t_sub;
            let m_row = match tier {
                0 => ((mr - 1) * 14 / 100).clamp(0, mr - 1),
                1 => ((mr - 1) * 24 / 100).clamp(0, mr - 1),
                _ => ((mr - 1) * 34 / 100).clamp(1, mr - 1),
            };
            let fc = t * (mc - 1) as f64;
            let c0 = (fc as usize).min(mc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(m_out[c0][m_row], m_out[c0 + 1][m_row], fr);
            let out_n = unit(lerp3(m_refn[c0][m_row], m_refn[c0 + 1][m_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let corner_tuck = smoothstep(0.58, 1.0, a);
            let fl0 = unit(lerp3(m_flow[c0][m_row], m_flow[c0 + 1][m_row], fr));
            let fl = unit(add(fl0, [0.0, 0.0, -0.24 * corner_tuck]));
            let a_bot = smoothstep(0.34, 0.84, a);
            let portal_trim = 1.0 - 0.24 * (1.0 - smoothstep(0.66, 0.84, a));
            let wlen = (0.0044 + 0.0038 * a_bot) * prof.mustache_mul * (1.0 - 0.18 * corner_tuck) * portal_trim * s;
            let lift0 = match tier {
                0 => 0.0005,
                1 => 0.0010,
                _ => 0.0007,
            } * s * (1.0 - 0.45 * corner_tuck);
            let mut p0 = add(root, scale(out_n, lift0));
            let mut p1 = add(add(p0, scale(fl, 0.52 * wlen)), scale(out_n, 0.0006 * (1.0 - 0.50 * corner_tuck) * s));
            let mut p2 = add(add(p0, scale(fl, wlen)), scale(out_n, (0.0002 - 0.0003 * corner_tuck) * s));
            p0 = snap_horiz_clear(p0, (0.00205 * s).min(0.00215), 1.0, a);
            p1 = snap_horiz_clear(p1, (0.00240 * s).min(0.00255), 1.0, a);
            p2 = snap_horiz_clear(p2, (0.00205 * s).min(0.00220), 1.0, a);
            let vf0 = (m_row as f64 / (mr - 1) as f64).clamp(0.0, 1.0);
            let sk = [
                mustache_skin_at(a, side, vf0),
                mustache_skin_at((a + 0.05 * (1.0 - corner_tuck)).min(1.0), side, (vf0 + 0.28).min(1.0)),
                mustache_skin_at((a + 0.10 * (1.0 - corner_tuck)).min(1.0), side, (vf0 + 0.54).min(1.0)),
            ];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = (match tier {
                0 => 0.0042,
                1 => 0.0044,
                _ => 0.0041,
            } * s * vol * (0.88 + 0.14 * prof.mustache_mul))
                .min(0.00455);
            let nrms_w = [out_n; 3];
            let uv_start = b.uvs.len();
            b.push_mass_card(&[p0, p1, p2], &nrms_w, &[cw * 0.94, cw, cw * 0.96], 0.00030 * s, c0_col, c1_col, &sk, &nrms_w);
            super::remap_card_uv_col(&mut b.uvs[uv_start..], super::CARD_COL0);
            for uv in b.uvs.iter_mut().skip(uv_start) {
                uv[1] = beard_feather_v(uv[1], 0.16, 0.32, 0.15);
            }
        }

        // 4a-bis. Pre-auricular sideburn-to-beard connector cards anchored directly onto `b_out`'s
        // posterior jawline flank (`a = 0.68..0.95`) so sideburn cards never float behind the jaw
        // hinge in the low-jaw-weight ear zone during wide 3/4 `shouting_rage` opens!
        let sb_cards_per_side = take_cards(if lod == 0 { 16 } else { 4 }) / 2;
        for &side in &[1.0_f64, -1.0_f64] {
            for i in 0..sb_cards_per_side {
                let row = i / 3;
                let col = i % 3;
                let fy = (row as f64 + 0.5) / (sb_cards_per_side.div_ceil(3).max(1)) as f64;
                let fa = (col as f64 + 0.5) / 3.0;
                let a_sb = 0.64 + 0.20 * fa;
                let t = (0.5 + 0.5 * side * a_sb).clamp(0.02, 0.98);
                let fc = t * (nc - 1) as f64;
                let c0 = (fc as usize).min(nc - 2);
                let fr = fc - c0 as f64;
                let sb_row = ((nr - 1) * (8 + (fy * 22.0) as usize) / 100).clamp(0, nr - 2);
                let root = lerp3(b_out[c0][sb_row], b_out[c0 + 1][sb_row], fr);
                let out_n = unit(lerp3(b_refn[c0][sb_row], b_refn[c0 + 1][sb_row], fr));
                let fl = unit([side * -0.24, -0.96, 0.06]);
                let wlen = (0.0180 - 0.0020 * fa) * s;
                let y_ob_cap = {
                    let low_d = prof.cheek_drop_m.max(0.0) * 0.32;
                    let y_c = ha.mouth_corner_l[1] - 0.0018 * s - low_d * 0.45;
                    let y_m = (sb_top_y + 0.0008 * s).min(y_c - 0.0015 * s);
                    let f_sb = ((a_sb - 0.38) / 0.52).clamp(0.0, 1.0);
                    y_c + (y_m - y_c) * f_sb - 0.0024 * s
                };
                let p0 = snap_horiz_clear([root[0], (root[1] + (0.0010 - 0.0036 * fy) * s).min(y_ob_cap), root[2]], (0.00192 * s).min(0.00210), 0.99, a_sb);
                let p1 = snap_horiz_clear(add(add(p0, scale(fl, 0.50 * wlen)), scale(out_n, 0.0003 * s)), (0.00205 * s).min(0.00220), 0.98, a_sb);
                let p2 = snap_horiz_clear(add(p0, scale(fl, wlen)), (0.00195 * s).min(0.00210), 0.98, a_sb);
                let sk = [beard_skin_at(p0, a_sb, side, 0.25); 3];
                let (c0_col, c1_col) = jitter_color(base_col, rng);
                let uv_start = b.uvs.len();
                b.push_shaded_strand_card(&[p0, p1, p2], &[out_n; 3], (0.0043 * s * vol).min(0.0046), 0.00028 * s, c0_col, c1_col, &sk);
                super::remap_card_uv_col(&mut b.uvs[uv_start..], super::CARD_COL0);
                for uv in b.uvs.iter_mut().skip(uv_start) {
                    uv[1] = beard_feather_v(uv[1], 0.18, 0.30, 0.15);
                }
            }
        }

        // 4b. 3-Zone sleek cheek-transition & mustache-corner bridge alpha cards:
        //   Zone 0: Narrow soft-alpha short transitional upper-cheek hairs bridging stubble smoothly.
        //   Zone 1: Mustache-corner -> buccal cheek -> sideburn bridge (`mustache_to_beard_gap_mm <= 2.2 mm`).
        //   Zone 2: Mid-cheek shingled density ramp strictly hugging the mandible/masseter with ZERO
        //           outward-flaring lateral spikes (`silhouette_spike_count == 0`).
        // 4b. 2-Zone sleek mid-cheek & commissure-bridge alpha cards (Zone 0 upper oblique feathered
        //     cheek border is now emitted by `perioral_curtain::emit_oblique_cheek_border`):
        let cheek_want = if lod == 0 {
            ((36.0 + 6.0 * prof.cheek_density + 0.5) as usize).clamp(36, 42)
        } else {
            12
        };
        let cheek_n = take_cards(cheek_want);
        let bridge_per_side = (cheek_n / 4).max(1);
        for i in 0..cheek_n {
            let zone = 1 + (i % 2);
            let cheek_row = if zone == 1 {
                ((nr - 1) * 18 / 100).clamp(1, nr - 2)
            } else {
                ((nr - 1) * 28 / 100).clamp(1, nr - 2)
            };
            let t = if zone == 1 {
                let b_idx = i / 2;
                let side_b = if b_idx % 2 == 0 { 1.0 } else { -1.0 };
                let slot = (b_idx / 2) as f64;
                let f_b = ((slot + 0.5) / bridge_per_side as f64).clamp(0.0, 1.0);
                let a_bridge = 0.38 + 0.48 * f_b;
                (0.5 + 0.5 * side_b * a_bridge).clamp(0.06, 0.94)
            } else {
                0.08 + 0.84 * (i as f64 + 0.5) / cheek_n.max(1) as f64
            };
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(b_out[c0][cheek_row], b_out[c0 + 1][cheek_row], fr);
            let out_n = unit(lerp3(b_refn[c0][cheek_row], b_refn[c0 + 1][cheek_row], fr));
            let fl0 = unit(lerp3(b_flow[c0][cheek_row], b_flow[c0 + 1][cheek_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let cheek_span = smoothstep(0.24, 0.46, a) * (1.0 - smoothstep(0.84, 0.96, a));
            let corner_zone = 0.0_f64;
            let lat_flank = smoothstep(0.32, 0.62, a);
            // Flow strictly inward & downward on lateral cheeks/jaw so zero card corners jut out!
            let zone_flow = match zone {
                0 => [-side * (0.18 + 0.14 * lat_flank) * cheek_span, 0.0, -0.12 * cheek_span],
                1 => [-side * (0.16 + 0.14 * lat_flank), -0.06, -0.10],
                _ => [-side * 0.20 * lat_flank, -0.04, -0.10 * lat_flank],
            };
            let fl = unit(add(fl0, zone_flow));
            let zone_len_mul = match zone {
                0 => 0.86,
                1 => 0.96,
                _ => 1.00,
            };
            let wlen = (if is_full { 0.0168 } else { 0.0092 })
                * s
                * zone_len_mul
                * (0.84 + 0.24 * prof.cheek_density)
                * (1.0 - 0.20 * a);
            let low_cheek_f = (prof.cheek_drop_m / (0.010 * s)).clamp(0.0, 1.0);
            let fade_drop = (prof.cheek_drop_m.max(0.0) * 0.40) * smoothstep(0.44, 0.62, a) * cheek_span;
            let corner_lift = 0.0 * corner_zone;
            let cheek_fill_lift = 0.0018 * smoothstep(0.45, 0.80, a) * (1.0 - 0.45 * low_cheek_f) * s;
            let cheek_bridge_y = match zone {
                0 => 0.0004 * cheek_span * s + corner_lift + cheek_fill_lift - fade_drop,
                1 => 0.0006 * cheek_span * s + corner_lift + cheek_fill_lift * 0.6 - fade_drop * 0.5,
                _ => 0.0004 * cheek_span * s + cheek_fill_lift * 0.4 - fade_drop * 0.4,
            };
            let (lift, arch) = match zone {
                0 => (0.0013 * s, 0.0003 * s * (1.0 - 0.65 * lat_flank)),
                1 => (0.0014 * s, 0.0004 * s * (1.0 - 0.65 * lat_flank)),
                _ => (0.0015 * s, 0.0005 * s * (1.0 - 0.70 * lat_flank)),
            };
            let mut p0 = add(add(root, [0.0, cheek_bridge_y, 0.0]), scale(out_n, lift));
            if a < 0.48 {
                let max_corner_y = ha.mouth_corner_l[1] + 0.0005 * s;
                if p0[1] > max_corner_y {
                    p0[1] = max_corner_y;
                }
                let min_corner_x = ha.mouth_corner_l[0] + 0.0052 * s;
                if p0[1] > ha.lower_lip[1] - 0.014 * s && p0[0].abs() < min_corner_x {
                    p0[0] = side * min_corner_x;
                }
            }
            let mut p1 = add(add(p0, scale(fl, 0.50 * wlen)), scale(out_n, arch));
            let mut p2 = add(add(p0, scale(fl, wlen)), scale(out_n, 0.0001 * s));
            let chin_sh = 1.0 - smoothstep(0.14, 0.52, a);
            let card_clr = match zone {
                0 => (0.00175 + 0.0008 * chin_sh) * s,
                1 => (0.00180 + 0.0009 * chin_sh) * s,
                _ => (0.00185 + 0.0010 * chin_sh) * s,
            };
            let lat_tip_tuck = smoothstep(0.38, 0.70, a);
            let p1_clr = (card_clr + 0.00008 * s - 0.00035 * s * lat_tip_tuck).max(0.00168 * s);
            let p2_clr = (card_clr - 0.00045 * s * lat_tip_tuck).max(0.00162 * s);
            if zone == 0 {
                let p0_clr = (card_clr - 0.00025 * s * lat_tip_tuck).clamp(0.00168 * s, 0.00192);
                p0 = snap_horiz_clear(p0, p0_clr, 0.98, a);
            } else {
                let p0_clr = (card_clr - 0.00025 * s * lat_tip_tuck).max(0.00170 * s);
                p0 = snap_horiz_clear(p0, p0_clr, 0.96 + 0.02 * lat_tip_tuck, a);
            }
            p1 = snap_horiz_clear(p1, p1_clr, 0.95 + 0.03 * lat_tip_tuck, a);
            p2 = snap_horiz_clear(p2, p2_clr, 0.95 + 0.03 * lat_tip_tuck, a);
            // Uniform root-anchored skin weight across `(p0, p1, p2)` eliminates `y_upper_damp`
            // root-vs-tip weight shear on jaw open!
            let sk_card = beard_skin_at(p0, a, side, 0.22);
            let sk = [sk_card; 3];
            let (mut c0_col, mut c1_col) = jitter_color(base_col, rng);
            if zone == 0 {
                // Slightly softer transitional tone on upper-cheek hairs bridging skin stubble.
                let lift_t = rng.range(1.06, 1.14) as f32;
                for ch in 0..3 {
                    c0_col[ch] = (c0_col[ch] * lift_t).min(0.95);
                    c1_col[ch] = (c1_col[ch] * lift_t).min(0.95);
                }
            }
            let cw = match zone {
                0 => (0.0042 + 0.0008 * prof.cheek_density) * s * vol * rng.range(0.92, 1.06),
                1 => (0.0042 + 0.0008 * prof.cheek_density) * s * vol * rng.range(0.90, 1.06),
                _ => (0.0040 + 0.0008 * prof.cheek_density) * s * vol * (1.0 - 0.22 * lat_flank) * rng.range(0.88, 1.08),
            }
            .min(0.0048);
            let card_n = [jaw_station_normal(p0, out_n), jaw_station_normal(p1, out_n), jaw_station_normal(p2, out_n)];
            let uv_start = b.uvs.len();
            b.push_shaded_strand_card(&[p0, p1, p2], &card_n, cw, 0.00028 * s, c0_col, c1_col, &sk);
            super::remap_card_uv_col(&mut b.uvs[uv_start..], super::CARD_COL0);
            // Smooth root-and-tip alpha feathering with contiguous lateral overlap along the cheek
            // border (`zone == 0`) so zero 3-5 px bare-skin slits open between adjacent upper-cheek
            // cards (`perioral_tears` & `edge_speckle_px`) while still blending softly into stubble.
            let (f_in, f_out, bv) = if zone == 0 { (0.14f32, 0.24f32, 0.16f32) } else { (0.15, 0.26, 0.18) };
            for uv in b.uvs.iter_mut().skip(uv_start) {
                uv[1] = beard_feather_v(uv[1], f_in, f_out, bv);
            }
        }

        // 4c-sub. Unified sublabial goatee/soul-patch & lateral lower-corner shingled cards
        //         (`|x| <= 46 mm`): blends the central soul-patch smoothly into the chin-beard
        //         contour with unified `beard_skin_at` skinning and narrower `<= 9.6 mm` cards.
        let sublab_n = take_cards(if lod == 0 { 30 } else { 6 });
        for i in 0..sublab_n {
            let is_soul_center = i < 10 && lod == 0;
            let sublab_row = if is_soul_center || i % 2 == 0 {
                ((nr - 1) * 10 / 100).clamp(1, nr - 2)
            } else {
                ((nr - 1) * 20 / 100).clamp(1, nr - 2)
            };
            let t = if is_soul_center {
                let ts = (i as f64 + 0.5) / 10.0;
                0.39 + 0.22 * ts
            } else {
                let idx = i - if lod == 0 { 10 } else { 0 };
                let cnt = sublab_n.saturating_sub(if lod == 0 { 10 } else { 0 }).max(1);
                if lod == 0 {
                    let half = (cnt / 2).max(1);
                    if idx < half {
                        let f = (idx as f64 + 0.5) / half as f64;
                        0.18 + 0.24 * f
                    } else {
                        let rcnt = (cnt - half).max(1);
                        let f = ((idx - half) as f64 + 0.5) / rcnt as f64;
                        0.58 + 0.24 * f
                    }
                } else {
                    let t_sub = (idx as f64 + rng.range(0.18, 0.82)) / cnt as f64;
                    0.20 + 0.60 * t_sub
                }
            };
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(b_out[c0][sublab_row], b_out[c0 + 1][sublab_row], fr);
            let out_n = unit(lerp3(b_refn[c0][sublab_row], b_refn[c0 + 1][sublab_row], fr));
            let fl0 = unit(lerp3(b_flow[c0][sublab_row], b_flow[c0 + 1][sublab_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let fl = unit(add(fl0, [side * 0.02 * a, -0.06, 0.04]));
            let wlen = (if is_soul_center {
                if is_full { 0.0135 } else { 0.0088 }
            } else if is_full {
                0.0165
            } else {
                0.0088
            }) * s;
            let sublab_sh = smoothstep(0.14, 0.28, a) * (1.0 - smoothstep(0.34, 0.64, a));
            let target_clr = if is_soul_center {
                (if is_full { 0.00205 } else { 0.00170 }) * s
            } else {
                let sublab_boost = if is_full { 0.00245 } else { 0.00055 };
                (0.00215 + sublab_boost * sublab_sh) * s
            };
            let p0 = snap_horiz_clear(root, target_clr, 0.96, a);
            let p1 = snap_horiz_clear(add(p0, scale(fl, 0.50 * wlen)), target_clr + 0.00018 * s, 0.95, a);
            let p2 = snap_horiz_clear(add(p0, scale(fl, wlen)), target_clr, 0.94, a);
            let v0 = if is_soul_center { 0.12 } else { 0.18 };
            let sk = [
                beard_skin_at(p0, a, side, v0),
                beard_skin_at(p1, a, side, v0 + 0.14),
                beard_skin_at(p2, a, side, v0 + 0.28),
            ];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = ((if is_soul_center { 0.0040 } else { 0.0046 }) * s * vol * rng.range(0.92, 1.06)).min(0.0048);
            let card_n = [jaw_station_normal(p0, out_n), jaw_station_normal(p1, out_n), jaw_station_normal(p2, out_n)];
            let uv_start = b.uvs.len();
            b.push_shaded_strand_card(&[p0, p1, p2], &card_n, cw, 0.00026 * s, c0_col, c1_col, &sk);
            super::remap_card_uv_col(&mut b.uvs[uv_start..], super::CARD_COL0);
            for uv in b.uvs.iter_mut().skip(uv_start) {
                uv[1] = beard_feather_v(uv[1], if is_soul_center { 0.16 } else { 0.12 }, 0.24, if is_soul_center { 0.18 } else { 0.15 });
            }
        }

        // 4c. Dual-depth mid-jaw & chin shingled outer body lock cards:
        //     Tightly mandible-hugging along the lateral jaw (`a >= 0.40`, zero outward wing!),
        //     building sculpted fullness and seed-driven length across the chin & anterior jaw!
        let mid_n = take_cards(if lod == 0 { 36 } else { 14 });
        for i in 0..mid_n {
            let outer_layer = i % 2 == 1;
            let mid_row = if outer_layer {
                ((nr - 1) * 34 / 100).clamp(1, nr - 2)
            } else {
                ((nr - 1) * 46 / 100).clamp(1, nr - 2)
            };
            let t = 0.06 + 0.88 * (i as f64 + rng.range(0.14, 0.86)) / mid_n.max(1) as f64;
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(b_out[c0][mid_row], b_out[c0 + 1][mid_row], fr);
            let out_n = unit(lerp3(b_refn[c0][mid_row], b_refn[c0 + 1][mid_row], fr));
            let fl0 = unit(lerp3(b_flow[c0][mid_row], b_flow[c0 + 1][mid_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let lat_tuck = smoothstep(0.10, 0.56, a);
            let chin_sh = 1.0 - smoothstep(0.04, 0.56, a);
            let fl = unit(add(
                fl0,
                [
                    -side * (0.22 * lat_tuck + 0.06 * prof.chin_point * a) + rng.range(-0.05, 0.05) * (1.0 - 0.72 * lat_tuck),
                    -0.06 + rng.range(-0.04, 0.04),
                    -0.10 * lat_tuck + rng.range(-0.05, 0.05),
                ],
            ));
            let side_len_scale = (1.0 - 0.22 * lat_tuck) * (0.80 + 0.20 * prof.jaw_side_mul);
            let chin_boost = (1.0 - lat_tuck) * prof.chin_card_mul + lat_tuck * side_len_scale;
            let wlen_4c = if is_full {
                if prof.cut == 1 { 0.0175 } else { 0.0145 }
            } else {
                0.0090
            };
            let wlen = wlen_4c * s * chin_boost * rng.range(0.95, 1.02);
            let arch_damp = 0.22 + 0.78 * chin_sh;
            let lift0 = (if outer_layer { 0.0012 } else { 0.0007 }) * s * arch_damp;
            let arch = (if outer_layer { 0.0014 } else { 0.0008 }) * s * arch_damp;
            // Smooth unified chin-to-cheek radial clearance with subtle masseter/gonion bridge
            // (`a >= 0.52`) so 3/4 `shouting_rage` cheek bulge never slices off the far sideburn!
            let gonion_clr = 0.0009 * smoothstep(0.50, 0.86, a);
            let chin_pt_card = if is_full { 0.00120 * (1.0 - smoothstep(0.28, 0.62, a)) } else { 0.0 };
            let target_clr = (0.0020 + gonion_clr + (if outer_layer { 0.0013 } else { 0.0009 }) * chin_sh + chin_pt_card) * s;
            let lat_outer = smoothstep(0.42, 0.76, a);
            let p0_clr = (target_clr - 0.00035 * s * lat_outer).max(0.00180 * s);
            let p1_clr = (target_clr + 0.00015 * s - 0.00085 * s * lat_outer).max(0.00175 * s);
            let p2_clr = (target_clr - 0.00145 * s * lat_outer).max(0.00160 * s);
            // Smoothly anchor `p0` directly on `b_out` strictly below `menton` (`above_menton -> 0`)
            // while preserving exact chin-skin tracking across the entire chin (`root[1] >= menton`).
            let above_menton = smoothstep(ha.menton[1] - 0.004 * s, ha.menton[1] + 0.001 * s, root[1]);
            let p0 = snap_horiz_clear(
                add(root, scale(out_n, lift0)),
                0.00180 * s + (p0_clr - 0.00180 * s) * above_menton,
                above_menton * (0.96 + 0.02 * lat_outer),
                a,
            );
            let p1 = snap_horiz_clear(add(add(p0, scale(fl, 0.46 * wlen)), scale(out_n, arch)), p1_clr, 0.95 + 0.02 * lat_outer, a);
            let p2 = snap_horiz_clear(add(add(p0, scale(fl, wlen)), scale(out_n, 0.00015 * s)), p2_clr, 0.94 + 0.04 * lat_outer, a);
            // Uniform root-anchored skin weight across `(p0, p1, p2)` eliminates `y_upper_damp`
            // and `sub_damp` root-vs-tip weight shear on `4c` cards during extreme jaw opens!
            let sk_card = beard_skin_at(p0, a, side, if outer_layer { 0.38 } else { 0.46 });
            let sk = [sk_card; 3];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = ((if outer_layer { 0.0038 } else { 0.0044 })
                * s
                * vol
                * (1.0 + 0.12 * chin_sh)
                * (1.0 - 0.30 * lat_tuck)
                * rng.range(0.82, 1.12))
                .min(0.0048);
            let card_n = [jaw_station_normal(p0, out_n), jaw_station_normal(p1, out_n), jaw_station_normal(p2, out_n)];
            let uv_start = b.uvs.len();
            b.push_shaded_strand_card(&[p0, p1, p2], &card_n, cw, 0.00034 * s, c0_col, c1_col, &sk);
            super::remap_card_uv_col(&mut b.uvs[uv_start..], if outer_layer { super::CARD_COL1 } else { super::CARD_COL0 });
            for uv in b.uvs.iter_mut().skip(uv_start) {
                uv[1] = beard_feather_v(uv[1], 0.14, 0.24, 0.22);
            }
        }

        // 4d. Anterior chin & lower jawline layered silhouette locks:
        //     Spans smoothly across `t = 0.18..0.82` (`|u| <= 0.64`) with continuous chin-to-jaw
        //     clearance grading so zero shoulder cliff forms while giving each of the 4 beard
        //     cuts an unmistakable 44 mm bottom silhouette!
        let rim_n = take_cards(if lod == 0 { 30 } else { 8 });
        let rim_row = ((nr - 1) * 44 / 100).clamp(1, nr - 2);
        for i in 0..rim_n {
            let t_sub = (i as f64 + 0.5) / rim_n.max(1) as f64;
            let t = 0.18 + 0.64 * t_sub;
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(b_out[c0][rim_row], b_out[c0 + 1][rim_row], fr);
            let out_n = unit(lerp3(b_refn[c0][rim_row], b_refn[c0 + 1][rim_row], fr));
            let fl0 = unit(lerp3(b_flow[c0][rim_row], b_flow[c0 + 1][rim_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let lat_tuck = smoothstep(0.10, 0.56, a);
            let chin_sh = 1.0 - smoothstep(0.04, 0.70, a);
            let center_splay = 0.02 + 0.03 * smoothstep(0.16, 0.40, a);
            let fl = unit(add(
                fl0,
                [
                    -side * (0.26 * lat_tuck + 0.14 * prof.chin_point * a) + rng.range(-center_splay, center_splay) * (1.0 - 0.70 * lat_tuck),
                    -0.14,
                    -0.10 * lat_tuck + rng.range(-0.04, 0.04),
                ],
            ));
            let shape_mod = 1.0 + 0.34 * prof.chin_point * (1.0 - smoothstep(0.0, 0.32, a))
                + 0.20 * prof.chin_square * smoothstep(0.12, 0.34, a) * (1.0 - smoothstep(0.36, 0.50, a));
            let (cw1, _) = dmath::sin_cos_deg(t_sub * 360.0 * 4.0 + prof.clump_phase);
            let (cw2, _) = dmath::sin_cos_deg(t_sub * 360.0 * 9.3 + 1.618 * prof.clump_phase);
            let wave_mod = if prof.cut == 1 {
                1.0 + 0.16 * cw1 + 0.07 * cw2
            } else {
                1.0 + 0.07 * cw1 + 0.05 * cw2
            };
            // Full chin volume with organic feathered border taper: `p0` anchored tightly on the
            // anterior chin (`rim_row=44%`, `w_jaw=0.96`), lower tips taper smoothly in width &
            // staggered length so the bottom beard contour reads organically instead of clipped tabs.
            let wlen_base = if is_full { 0.0255 } else { 0.0105 };
            let wlen = wlen_base * s * prof.chin_card_mul * shape_mod * wave_mod * (1.0 - 0.56 * a).max(0.24) * rng.range(0.96, 1.02);
            let arch_damp = 0.20 + 0.80 * chin_sh;
            let chin_pt_rim = if is_full { 0.00090 * chin_sh } else { 0.0 };
            let rim_clr = (0.0019 + 0.0013 * chin_sh + chin_pt_rim) * s;
            let p0_clr = (0.00185 + if is_full { 0.00035 * chin_sh } else { 0.0 }) * s;
            // Smoothly anchor `p0` on `b_out` strictly below `menton` while preserving full
            // anterior chin-skin shout coverage (`enclosed_skin_px == 0`) above `menton`.
            let above_menton = smoothstep(ha.menton[1] - 0.004 * s, ha.menton[1] + 0.001 * s, root[1]);
            let p0 = snap_horiz_clear(
                root,
                0.00180 * s + (p0_clr - 0.00180 * s) * above_menton,
                above_menton * 0.98,
                a,
            );
            let raw_p1 = add(add(p0, scale(fl, 0.45 * wlen)), scale(out_n, 0.0008 * s * arch_damp));
            let raw_p2 = add(add(p0, scale(fl, wlen)), scale(out_n, 0.0002 * s));
            let p1 = snap_horiz_clear(raw_p1, rim_clr + 0.00020 * s, 0.95, a);
            let p2 = snap_horiz_clear(raw_p2, rim_clr, 0.94, a);
            let sk_card = beard_skin_at(p0, a, side, 0.56);
            let sk = [sk_card; 3];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let chin_center_w = 1.0 + 0.16 * (1.0 - smoothstep(0.15, 0.45, a));
            let cw = (0.0042 * chin_center_w * s * vol * (1.0 - 0.26 * lat_tuck) * rng.range(0.84, 1.12)).min(0.0048);
            let tip_widths = [cw, (cw * 0.76).max(0.0012 * s), (cw * 0.34).max(0.00065 * s)];
            let card_n = [jaw_station_normal(p0, out_n), jaw_station_normal(p1, out_n), jaw_station_normal(p2, out_n)];
            let uv_start = b.uvs.len();
            b.push_mass_card(&[p0, p1, p2], &card_n, &tip_widths, 0.00032 * s, c0_col, c1_col, &sk, &card_n);
            super::remap_card_uv_col(&mut b.uvs[uv_start..], if i % 3 == 0 { super::CARD_COL2 } else { super::CARD_COL1 });
            // Smooth root-and-tip alpha feathering on hanging chin locks for natural tapered tips.
            for uv in b.uvs.iter_mut().skip(uv_start) {
                uv[1] = beard_feather_v(uv[1], 0.16, 0.38, 0.22);
            }
        }
    }
}
