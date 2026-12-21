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
    add, blend_skin, bone_id, card_tris, cross, dot, jitter_color, lerp3, norm, perp, scale, sub,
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
            // Blend softly toward the face's outward normal along the feathered rim so the thin
            // perimeter catches light identically to the cheek/jaw skin (no dark step line).
            let rim = c == 0 || c == nc - 1 || r == 0 || r == nr - 1;
            nrm[c][r] = if rim {
                unit(add(scale(surf_n, 0.35), scale(ref_nrm[c][r], 0.65)))
            } else {
                surf_n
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
            let n = nrm[c][r];
            let f = flow[c][r];
            let lift = 0.96 + 0.08 * vf;
            o_id[c][r] = push(b, out[c][r], n, f, rgba(lift), [u_tex, texgraph::mass_v(vf, false)], skin[c][r]);
            i_id[c][r] = push(
                b,
                inn[c][r],
                scale(n, -1.0),
                f,
                rgba(0.68),
                [u_tex, texgraph::mass_v(vf, true)],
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
    let lip_lo_b = bone_id(bone_names, "lip_lo", jaw_b);
    let s = ha.face_scale;
    let vol = params.volume.clamp(0.5, 1.8);
    let is_full = params.style == HairStyle::FullBeard;
    let cards_on = uses_cards(params);

    // Seed-driven beard individuality (Fix 6: T-zone chin/mustache denser ~107 hairs/cm² vs
    // cheeks ~56–64 hairs/cm², seed-varied cheek line drop, cheek density, chin taper & lock rhythm).
    let mut brng = SplitMix::new(params.seed ^ 0x4241_5242_4153_4544);
    let cheek_drop_m = brng.range(-0.0035, 0.0085) * s;
    let cheek_density = brng.range(0.26, 0.80);
    let chin_taper = brng.range(0.76, 1.26);
    let len_jitter = brng.range(0.84, 1.22);
    let clump_freq = brng.range(360.0, 560.0);
    let clump_phase = brng.range(0.0, 360.0);

    let len_factor = ((params.length_m * len_jitter) / if is_full { 0.048 } else { 0.018 }).clamp(0.45, 1.90);
    // When alpha-feathered cards are enabled, keep the opaque inner beard core sleek so 300+
    // multi-tiered individual lock cards build the outer beard volume & shaggy silhouette!
    let core_drop_mul = if cards_on { 0.78 } else { 1.0 };
    let core_thick_mul = if cards_on { 0.56 } else { 1.0 };
    let chin_drop = if is_full {
        (0.0135 * s * len_factor * vol.sqrt() * chin_taper * core_drop_mul).clamp(0.006 * s, 0.024 * s)
    } else {
        (0.006 * s * len_factor * chin_taper * core_drop_mul).clamp(0.003 * s, 0.012 * s)
    };
    let chin_thick = if is_full {
        (0.0108 * s * vol * len_factor.sqrt() * core_thick_mul).clamp(0.004 * s, 0.015 * s)
    } else {
        (0.0056 * s * vol * len_factor.sqrt() * core_thick_mul).clamp(0.0025 * s, 0.009 * s)
    };

    // Anchored facial measurements (Hairline & Mustache-to-Beard Reference Sheet).
    let ear_mid_y = 0.5 * (ha.ear_top_l[1] + ha.ear_bottom_l[1]);
    // True anterior ear attachment (`head.ear_l.front` tragus crease) so sideburns & pre-auricular
    // fade cards sit strictly in front of the ear pinna (zero ear poke-through, full temple cover).
    let ear_front_z = ha
        .head
        .as_ref()
        .and_then(|lm| lm.pt("head.ear_l.front"))
        .map_or(ha.gonion_l[2], |p| p[2]);
    // Sideburn rises smoothly to upper-ear level so the 18–22 mm temple-to-sideburn fade meets
    // the scalp hair cleanly with no bald gap in front of the ear.
    let sb_top_y = (ha.ear_top_l[1] - 0.002 * s).max(ear_mid_y + 0.028 * s);
    // Sleek sculpted masculine jawline hugging the gonion/masseter cleanly while smoothly widening
    // toward the zygomatic/temple contour at the sideburns so upper-cheek & sideburn edges never
    // sink inside the face skin or flare laterally off the cheeks.
    let jaw_x_max = ha.gonion_l[0] * 0.985;
    let cheek_x_max = ha.cheek_l[0].max(ha.gonion_l[0] * 1.035);
    let jaw_z_back = ha.gonion_l[2] + 0.004 * s;
    // Account for post-subdivision sculpted pogonion chin pad (+2.8 mm) so the anterior chin
    // never pokes through the beard shell at rest OR during wide shouts!
    let chin_z_front = ha.pogonion[2].max(ha.lower_lip[2]) + 0.0056 * s;
    let snap_horiz_clear = |p: D3, offset_m: f64, exact_blend: f64| -> D3 {
        if p[1] < ha.menton[1] + 0.006 * s {
            return p;
        }
        let Some(surf) = ha.face_surface_at_y(p, offset_m) else {
            return p;
        };
        let c = ha.skull_center;
        let rp = ((p[0] - c[0]) * (p[0] - c[0]) + (p[2] - c[2]) * (p[2] - c[2])).sqrt();
        let rs = ((surf[0] - c[0]) * (surf[0] - c[0]) + (surf[2] - c[2]) * (surf[2] - c[2])).sqrt();
        if rp < 1e-6 || rs < 1e-6 {
            return p;
        }
        let r_out = rp.max(rs);
        let r_fin = r_out + (rs - r_out) * exact_blend.clamp(0.0, 1.0);
        [c[0] + (p[0] - c[0]) * (r_fin / rp), p[1], c[2] + (p[2] - c[2]) * (r_fin / rp)]
    };

    // -----------------------------------------------------------------------------------------
    // 1. Main Beard Shell: Sideburns -> 28° Cheek Line -> Jawline -> Chin -> Submental Neckline
    // -----------------------------------------------------------------------------------------
    let (nc, nr) = match lod {
        0 => if cards_on { (23usize, 9usize) } else { (33usize, 12usize) },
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

        // Top boundary (v = 0): recess opaque beard core cleanly below the upper cheek line when
        // cards are active so feathered cheek-stubble & 68 sparse alpha cards handle the cheek fade
        // instead of an abrupt solid dark mask glued onto the cheeks (Sheets 09, 11, 20).
        let cheek_core_drop = if cards_on { 0.0095 * s } else { 0.0 };
        let sb_rise = if cards_on { smoothstep(0.46, 0.96, a) } else { smoothstep(0.42, 0.95, a) };
        let y_top_cheek = ha.mouth_corner_l[1] + 0.0020 * s
            - cheek_core_drop * (1.0 - smoothstep(0.76, 0.96, a))
            - cheek_drop_m * (1.0 - 0.55 * smoothstep(0.68, 0.96, a))
            + (sb_top_y - (ha.mouth_corner_l[1] + 0.0020 * s)) * sb_rise;
        let mid_soul_rise = (1.0 - smoothstep(0.06, 0.24, a)) * 0.0026 * s;
        let y_top_chin = ha.lower_lip[1] - 0.0080 * s + mid_soul_rise;
        let y_top = y_top_chin + (y_top_cheek - y_top_chin) * smoothstep(0.22, 0.50, a);
        let x_top_rad = jaw_x_max + (cheek_x_max - jaw_x_max) * smoothstep(0.32, 0.94, a);
        let x_top = side * x_top_rad * st;
        let z_top_front = ha.lower_lip[2].max(ha.pogonion[2]) + 0.0036 * s;
        let z_top_back = (ear_front_z + 0.004 * s).max(ha.gonion_l[2] - 0.002 * s);
        let z_top = z_top_back + (z_top_front - z_top_back) * ct;

        // Jawline & chin crest (v = 0.62): follows mandible cleanly.
        let y_jaw = (ha.menton[1] - chin_drop * (1.0 - 0.58 * smoothstep(0.25, 0.92, a)))
            + (ha.gonion_l[1] - 0.004 * s - ha.menton[1]) * smoothstep(0.18, 0.98, a);
        let x_jaw = side * jaw_x_max * (0.97 + 0.03 * smoothstep(0.4, 0.9, a)) * st;
        let z_jaw = jaw_z_back + (chin_z_front + 0.0042 * s * (1.0 - a) - jaw_z_back) * ct;

        // Submental neckline (v = 1.0): sits cleanly outside the throat/neck cylinder even when
        // the jaw opens wide in shout (prevents rear under-chin burial into the neck).
        let y_neck = ha.menton[1] - 0.015 * s + (ha.gonion_l[1] - ha.menton[1] + 0.002 * s) * smoothstep(0.28, 1.0, a);
        let x_neck = side * (jaw_x_max * 0.84) * st;
        let z_neck = (ha.gonion_l[2] + 0.014 * s) + (ha.menton[2] - ha.gonion_l[2] - 0.004 * s).max(0.022 * s) * ct;

        // Seed-varied lock ridge rhythm matched to the 33-column jawline mesh.
        let (w1, _) = dmath::sin_cos_deg(u * clump_freq + clump_phase);
        let (w2, _) = dmath::sin_cos_deg(u * (clump_freq * 1.95) + 1.7 * clump_phase);
        let lock_wave = 0.5 + 0.34 * w1 + 0.16 * w2;

        for r in 0..nr {
            let v = r as f64 / (nr - 1) as f64;
            // Piecewise quadratic-smooth spine from cheek/top -> jaw/chin crest -> submental neckline.
            let base = if v <= 0.62 {
                let t = v / 0.62;
                let tc = t * t * (3.0 - 2.0 * t);
                let p_lin = lerp3([x_top, y_top, z_top], [x_jaw, y_jaw, z_jaw], t);
                // Convex chin/jaw belly damped on upper cheeks in card mode so opaque core stays
                // flush inside feathered cheek cards (`beard_cheek_opaque_protrusion_mm <= 2.4 mm`).
                let belly_cheek_damp = if cards_on { 1.0 - 0.86 * smoothstep(0.28, 0.72, a) } else { 1.0 };
                let belly = 0.0038 * s * belly_cheek_damp * (t * (1.0 - t) * 4.0);
                let raw = [p_lin[0] + side * st * belly, p_lin[1], p_lin[2] + ct * belly * (0.6 + 0.4 * tc)];
                // Seat the cheek, sideburn, and lateral jawline smoothly onto the exact host face
                // contour across the entire lateral flank (`v <= 0.62`, `a >= 0.20`) so zero bare
                // cheek skin pokes through AND zero triangular mutton-chop wing flares off the jaw!
                let cheek_hug = if cards_on {
                    smoothstep(0.18, 0.36, a)
                } else {
                    0.0
                };
                snap_horiz_clear(raw, 0.0, cheek_hug)
            } else {
                let t = (v - 0.62) / 0.38;
                let tc = t * t * (3.0 - 2.0 * t);
                let p_lin = lerp3([x_jaw, y_jaw, z_jaw], [x_neck, y_neck, z_neck], tc);
                // Smooth under-chin roll.
                let roll = 0.0045 * s * (t * (1.0 - t) * 4.0) * (1.0 - 0.5 * a);
                [p_lin[0], p_lin[1] - roll, p_lin[2] + ct * roll * 0.35]
            };

            // Outward normal turns smoothly from lateral-anterior on cheek/chin to downward under jaw.
            let under = smoothstep(0.56, 0.94, v);
            let ny = -0.10 - 0.84 * under;
            let horiz = (1.0 - under * 0.55).max(0.25);
            let out_n = unit([side * st * horiz, ny, ct * horiz]);

            // Feathered Perlin smootherstep thickness: denser at chin/jaw T-zone (~107 hairs/cm²)
            // and seated trim (`0.75..1.65 mm`) right outside the exact cheek/sideburn contour
            // when `cards_on == true`, so neither bare cheek skin pokes through NOR does an
            // opaque shell bulge (`beard_cheek_opaque_protrusion_mm <= 2.4 mm`).
            let env_top = smootherstep(0.0, if cards_on { 0.56 } else { 0.44 }, v);
            let env_bot = smootherstep(0.0, 0.26, 1.0 - v);
            let env_side = smootherstep(0.0, 0.16, 1.02 - a);
            let cheek_zone = smoothstep(0.20, 0.50, a) * (1.0 - smoothstep(0.52, 0.74, v));
            let cheek_mul = if cards_on {
                1.0 - cheek_zone * (0.86 + 0.08 * (1.0 - cheek_density))
            } else {
                1.0 - cheek_zone * (1.0 - cheek_density)
            };
            let region = (0.35 + 0.65 * (1.0 - 0.54 * a)) * (0.50 + 0.50 * smoothstep(0.20, 0.66, v)) * cheek_mul;
            // Keep shell ridge gentle so staggered alpha lock cards drive irregular breakup
            // rather than periodic sinusoidal vertical ribbing.
            let ridge = (if cards_on { 0.00035 } else { 0.0013 }) * s * lock_wave * env_top * env_bot;
            let base_clear = if cards_on { 0.00085 * s } else { 0.0006 * s };
            let thick = (base_clear + chin_thick * region * env_top * env_bot * env_side + ridge)
                .clamp(0.0007 * s, 0.022 * s);
            // Seat inner surface cleanly inside facial skin so zero gap appears from any angle.
            let inset = (0.0020 * s + 0.0012 * s * (1.0 - env_top * env_bot)).min(0.0034 * s);

            b_out[c][r] = add(base, scale(out_n, thick));
            b_inn[c][r] = sub(base, scale(out_n, inset));
            b_refn[c][r] = out_n;

            // Hair growth flow: 45° back-down on cheeks, 75° forward-down on chin, curving under jaw.
            let flow_dir = if v <= 0.62 {
                unit([-side * 0.24 * a, -0.94, 0.18 * (1.0 - a) - 0.20 * a])
            } else {
                unit([-side * 0.18 * a, -0.32, -0.92])
            };
            b_flow[c][r] = flow_dir;

            // Anterior chin tracks `jaw_b` + `chin_b`; rear submental throat edge (`v > 0.72`)
            // relaxes gently back toward `head_b` so wide jaw drops don't drive the rear beard
            // shell backwards into the static neck cylinder.
            let front_chin = 1.0 - smoothstep(0.28, 0.58, a);
            let throat_relax = smoothstep(0.70, 1.0, v) * 0.52;
            let chin_pad_w = front_chin * smoothstep(0.06, 0.28, v) * (1.0 - smoothstep(0.56, 0.78, v)) * 0.65;
            if chin_pad_w > 0.05 {
                b_skin[c][r] = blend_skin(jaw_b, chin_b, chin_pad_w);
            } else {
                let lat_jaw = (1.0 - smoothstep(0.58, 0.96, a)) * smoothstep(0.06, 0.36, v);
                let jaw_w = ((0.14 + 0.82 * lat_jaw + 0.84 * front_chin) * (1.0 - throat_relax)).clamp(0.10, 1.0);
                b_skin[c][r] = blend_skin(head_b, jaw_b, jaw_w);
            }
        }
    }
    emit_closed_shell(b, &b_out, &b_inn, &b_flow, &b_skin, &b_refn, base_col, 0.0, 1.0);

    // -----------------------------------------------------------------------------------------
    // 2. Connected Mustache Shell (Hairline & Mustache-to-Beard Reference Sheet: 1.5 mm lip
    //    root clearance, 6.0 mm × 2.5 mm central philtrum dip, 38° / 14 mm mouth-corner sweep
    //    with 11 mm overlap seamlessly joining the cheek/jaw beard mass).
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

    let m_half_x = (ha.mouth_corner_l[0] + 0.0095 * s).min(jaw_x_max * 0.84);
    // Seat mustache guide snugly over the post-subdivision upper lip & philtrum (~3.5..5.0 mm
    // signed clearance, 0% buried) while curving outer corners smoothly back along the cheek
    // contour so corners tuck into the cheek beard instead of jutting sideways during shouts.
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
        let mb = if side > 0.0 { mouth_l_b } else { mouth_r_b };
        let (sa, ca) = dmath::sin_cos_f64(a * 1.42);
        let z_f = (ca - cos_m) / (1.0 - cos_m);
        let x0 = side * m_half_x * (sa / sin_m);
        let z0 = m_z_side + (m_z_front - m_z_side) * z_f;
        // Central philtrum dip (6.0 mm wide, 2.5 mm deep) + 38° downward sweep seated flush into
        // the cheek beard (no protruding handlebar corners).
        let philtrum_dip_y = dmath::exp_f64(-((x0 / (0.0032 * s)) * (x0 / (0.0032 * s)))) * 0.0022 * s;
        let corner_drop = smoothstep(0.46, 1.0, a) * 0.0125 * s;
        let y_top = ha.subnasale[1] - 0.0024 * s - philtrum_dip_y - 0.0038 * s * a - 0.48 * corner_drop;
        let y_bot = (ha.upper_lip[1] + 0.0006 * s) - 0.0034 * s * a - 1.15 * corner_drop;
        let out_n = unit([side * sa * 0.68, 0.02, 0.50 + 0.50 * z_f]);
        let (mw, _) = dmath::sin_cos_deg(u * 480.0 + 29.0);

        for r in 0..mr {
            let v = r as f64 / (mr - 1) as f64;
            let cheek_wrap = smoothstep(0.42, 0.92, a);
            let corner_tuck = smoothstep(0.58, 1.0, a);
            let raw_base = [
                x0 + side * 0.0010 * s * v * (1.0 - 0.65 * a),
                y_top + (y_bot - y_top) * v,
                z0 + 0.0004 * s * (v * (1.0 - v) * 4.0) - (0.0040 * a + 0.0036 * corner_tuck) * s * v,
            ];
            let base = if cards_on && cheek_wrap > 0.01 {
                snap_horiz_clear(raw_base, 0.0020 * s, cheek_wrap * 0.92)
            } else {
                raw_base
            };
            let env = smootherstep(0.0, 0.34, v) * smootherstep(0.0, 0.26, 1.0 - v) * smootherstep(0.0, 0.34, 1.02 - a);
            let philtrum_thin = 1.0 - 0.30 * dmath::exp_f64(-((x0 / (0.0036 * s)) * (x0 / (0.0036 * s))));
            let thick = (0.00035 * s + m_thick_max * philtrum_thin * env + 0.00045 * s * (0.5 + 0.5 * mw) * env)
                .clamp(0.0003 * s, 0.0062 * s);
            let inset = 0.0022 * s;
            m_out[c][r] = add(base, scale(out_n, thick));
            m_inn[c][r] = sub(base, scale(out_n, inset));
            m_refn[c][r] = out_n;
            // 38° outward-downward sweep merging into the cheek/jaw beard; past `a > 0.58` curve
            // cleanly inward (`-Z`) & downward along the cheek contour so outer corners tuck
            // snugly into the cheek beard with zero protruding handlebar spikes.
            m_flow[c][r] = unit([
                side * (0.52 - 0.10 * a - 0.34 * corner_tuck),
                -0.78 - 0.14 * corner_tuck,
                -0.26 * a - 0.48 * corner_tuck,
            ]);
            let lat_w = smoothstep(0.22, 0.52, a);
            m_skin[c][r] = blend_skin(lip_up_b, mb, (0.08 + 0.88 * lat_w).clamp(0.08, 0.96));
        }
    }
    // When alpha-feathered cards are enabled, DO NOT emit an opaque `PART_CAP` mustache tube
    // (`mustache_opaque_shell_protrusion_mm == 0 mm`): the dual-tier directional alpha-card
    // mustache over facial skin stubble provides crisp, natural upper-lip hair with zero
    // opaque dark bar edge. Solid-mode fallback (`!cards_on`) keeps the watertight shell.
    if !cards_on {
        emit_closed_shell(b, &m_out, &m_inn, &m_flow, &m_skin, &m_refn, base_col, 0.15, 0.85);
    }

    // -----------------------------------------------------------------------------------------
    // 3. Sculpted Soul Patch (Sheet 12: 1.2 cm wide, 3.5 mm below lower lip -> merges into chin)
    // -----------------------------------------------------------------------------------------
    if lod <= 1 {
        let (sc, sr) = if lod == 0 { (5usize, 4usize) } else { (4, 3) };
        let mut s_out = vec![vec![[0.0; 3]; sr]; sc];
        let mut s_inn = vec![vec![[0.0; 3]; sr]; sc];
        let mut s_flow = vec![vec![[0.0; 3]; sr]; sc];
        let mut s_skin = vec![vec![([0; 4], [0; 4]); sr]; sc];
        let mut s_refn = vec![vec![[0.0; 3]; sr]; sc];
        let sp_z = ha.lower_lip[2].max(ha.pogonion[2]) + 0.0006 * s;
        for c in 0..sc {
            let u = -1.0 + 2.0 * (c as f64) / (sc - 1) as f64;
            let a = u.abs();
            for r in 0..sr {
                let v = r as f64 / (sr - 1) as f64;
                let base = [
                    u * 0.0072 * s * (1.0 - 0.18 * v),
                    ha.lower_lip[1] - 0.0036 * s - 0.0125 * s * v,
                    sp_z - 0.0014 * s * a * a + 0.0012 * s * v,
                ];
                let out_n = unit([u * 0.18, -0.06, 0.98]);
                let env = smootherstep(0.0, 0.30, v) * smootherstep(0.0, 0.25, 1.0 - v) * smootherstep(0.0, 0.30, 1.02 - a);
                let thick = 0.0005 * s + (if is_full { 0.0046 } else { 0.0026 }) * s * vol * env * if cards_on { 0.58 } else { 1.0 };
                s_out[c][r] = add(base, scale(out_n, thick));
                s_inn[c][r] = sub(base, scale(out_n, 0.0015 * s));
                s_refn[c][r] = out_n;
                s_flow[c][r] = unit([0.0, -0.98, 0.15]);
                // Keep soul patch anchored to `jaw_b`/`chin_b` (only subtle 22% `lip_lo_b` at the
                // very top edge) so wide shouts never tear the soul patch downward away from the chin.
                s_skin[c][r] = if r == 0 {
                    blend_skin(jaw_b, lip_lo_b, 0.22)
                } else {
                    blend_skin(jaw_b, chin_b, 0.45 * v)
                };
            }
        }
        emit_closed_shell(b, &s_out, &s_inn, &s_flow, &s_skin, &s_refn, base_col, 0.42, 0.58);
    }

    // -----------------------------------------------------------------------------------------
    // 4. Option B Pillar 3 — Multi-Tiered Layered Alpha-Feathered Beard & Mustache Lock Cards
    //    (PART_CARDS): cheek-line fade, jaw/chin outer body, chin silhouette tips, and dense
    //    mustache/mouth-corner cards so the beard reads as real layered hair, not a clay wedge.
    // -----------------------------------------------------------------------------------------
    if uses_cards(params) && lod <= 1 {
        let w_seg = 2usize;
        let w_unit = card_tris(w_seg);
        let mut avail = budget.saturating_sub(b.tri_count()) / w_unit.max(1);
        let mut take_cards = |want: usize| -> usize {
            let n = want.min(avail);
            avail -= n;
            n
        };

        // 4a. Pure 3-tier layered alpha-feathered mustache & 38° mouth-corner sweep cards FIRST
        // (finer separated individual hair cards so the mustache reads as real hair, not a dark sponge bar).
        let m_wisps = take_cards(if lod == 0 { 76 } else { 20 });
        for i in 0..m_wisps {
            let tier = i % 3;
            let t_sub = (i as f64 + rng.range(0.14, 0.86)) / m_wisps.max(1) as f64;
            let t = 0.02 + 0.96 * t_sub;
            let m_row = match tier {
                0 => ((mr - 1) * 12 / 100).clamp(0, mr - 1),
                1 => ((mr - 1) * 40 / 100).clamp(1, mr - 1),
                _ => ((mr - 1) * 68 / 100).clamp(1, mr - 1),
            };
            let fc = t * (mc - 1) as f64;
            let c0 = (fc as usize).min(mc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(m_out[c0][m_row], m_out[c0 + 1][m_row], fr);
            let out_n = unit(lerp3(m_refn[c0][m_row], m_refn[c0 + 1][m_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let cheek_wrap = smoothstep(0.42, 0.92, a);
            let corner_tuck = smoothstep(0.58, 1.0, a);
            let fl0 = unit(lerp3(m_flow[c0][m_row], m_flow[c0 + 1][m_row], fr));
            let fl = unit(add(
                fl0,
                [
                    rng.range(-0.08, 0.08) * (1.0 - 0.60 * corner_tuck),
                    rng.range(-0.07, 0.05),
                    -0.22 * corner_tuck,
                ],
            ));
            let mb = if u >= 0.0 { mouth_l_b } else { mouth_r_b };
            let philtrum_trim = 1.0 - 0.28 * dmath::exp_f64(-((u / 0.14) * (u / 0.14)));
            // Peak mustache length over the canine/mouth-corner arch (`a ~ 0.58`), tapering outer
            // corners (`a > 0.58`) smoothly inward so corners tuck into the cheek beard cleanly
            // with zero sideways whisker spikes during wide shouts.
            let wlen = (0.0064 + 0.0076 * a) * (1.0 - 0.36 * corner_tuck) * philtrum_trim * s * rng.range(0.82, 1.18);
            let lift0 = match tier {
                0 => 0.0004,
                1 => 0.0009,
                _ => 0.0006,
            } * s * (1.0 - 0.50 * corner_tuck);
            let mut p0 = add(root, scale(out_n, lift0));
            let mut p1 = add(add(p0, scale(fl, 0.52 * wlen)), scale(out_n, 0.0005 * (1.0 - 0.50 * corner_tuck) * s));
            let mut p2 = add(add(p0, scale(fl, wlen)), scale(out_n, (0.0001 - 0.0004 * corner_tuck) * s));
            if cheek_wrap > 0.05 {
                let tuck_w = cheek_wrap * 0.92;
                p0 = snap_horiz_clear(p0, 0.0020 * s, tuck_w);
                p1 = snap_horiz_clear(p1, 0.0022 * s, tuck_w);
                p2 = snap_horiz_clear(p2, 0.0018 * s, tuck_w);
            }
            let lat_w = smoothstep(0.22, 0.52, a);
            let sk = [blend_skin(lip_up_b, mb, (0.08 + 0.88 * lat_w).clamp(0.08, 0.96)); 3];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = match tier {
                0 => 0.0040,
                1 => 0.0046,
                _ => 0.0038,
            } * s * vol;
            b.push_strand_card(&[p0, p1, p2], &[out_n; 3], cw, 0.00032 * s, c0_col, c1_col, &sk);
        }

        // 4a-bis. Pre-auricular temple-to-sideburn feathered fade cards closing the triangular
        // bare skin strip strictly ahead of the upper ear (`z = ear_front + 3..24 mm`,
        // `y = ear_mid..ear_top + 8 mm`) so the scalp hairline flows seamlessly into the sideburn.
        let sb_cards_per_side = take_cards(if lod == 0 { 28 } else { 8 }) / 2;
        for &side in &[1.0_f64, -1.0_f64] {
            let z_ear_f = ear_front_z + 0.002 * s;
            for i in 0..sb_cards_per_side {
                let row = i / 4;
                let col = i % 4;
                let fy = (row as f64 + rng.range(0.15, 0.85)) / (sb_cards_per_side.div_ceil(4).max(1)) as f64;
                let fz = (col as f64 + rng.range(0.15, 0.85)) / 4.0;
                let y0 = (ha.ear_top_l[1] + 0.008 * s) - fy * ((ha.ear_top_l[1] + 0.008 * s) - (ear_mid_y - 0.004 * s));
                let z0 = z_ear_f + (0.002 + 0.022 * fz) * s;
                let dy_s = (y0 - ha.skull_center[1]) / ha.skull_radii[1].max(0.05);
                let dz_s = (z0 - ha.skull_center[2]) / ha.skull_radii[2].max(0.05);
                let rx_f = (1.0 - dy_s * dy_s - dz_s * dz_s).max(0.18).sqrt();
                let x_surf = (ha.skull_radii[0] * rx_f).max(ha.ear_top_l[0] - 0.006 * s) + 0.0018 * s;
                let out_n = unit([side * 0.94, 0.05, 0.32 * fz]);
                let fl = unit([side * -0.04, -0.99, -0.06]);
                let wlen = (0.0155 - 0.0030 * fz) * s * rng.range(0.84, 1.16);
                let p0 = snap_horiz_clear([side * x_surf, y0, z0], 0.0018 * s, 0.90);
                let p1 = snap_horiz_clear(add(add(p0, scale(fl, 0.50 * wlen)), scale(out_n, 0.0007 * s)), 0.0021 * s, 0.90);
                let p2 = snap_horiz_clear(add(add(p0, scale(fl, wlen)), scale(out_n, 0.0002 * s)), 0.0017 * s, 0.90);
                let sk = [blend_skin(head_b, jaw_b, (0.08 + 0.22 * fy).clamp(0.05, 0.35)); 3];
                let (c0_col, c1_col) = jitter_color(base_col, rng);
                b.push_strand_card(&[p0, p1, p2], &[out_n; 3], 0.0058 * s * vol, 0.00032 * s, c0_col, c1_col, &sk);
            }
        }

        // 4b. 3-Zone staggered cheek-transition & mustache-corner bridge alpha cards (72–88 narrow
        // tapered cards at varied angles & heights when `cards_on == true`):
        //   Zone 0: Upper cheek feather along the 28° cheekbone line fading softly into stubble.
        //   Zone 1: Dedicated mustache-outer-corner -> buccal cheek -> sideburn bridge closing the
        //           3/4 clay cheek-to-mustache notch (`mustache_to_beard_gap_mm <= 3.0 mm`).
        //   Zone 2: Mid-cheek density ramp shingling smoothly into lower jawline/chin locks (`4c`).
        // The opaque inner `PART_CAP` shell stays recessed (`beard_cheek_opaque_protrusion_mm <= 2.4 mm`).
        let cheek_want = if lod == 0 {
            ((72.0 + 16.0 * cheek_density + 0.5) as usize).clamp(72, 88)
        } else {
            20
        };
        let cheek_n = take_cards(cheek_want);
        let bridge_per_side = (cheek_n / 6).max(1);
        for i in 0..cheek_n {
            let zone = i % 3;
            let cheek_row = match zone {
                0 => ((nr - 1) * 8 / 100).clamp(0, nr - 2),
                1 => ((nr - 1) * 16 / 100).clamp(1, nr - 2),
                _ => ((nr - 1) * 28 / 100).clamp(1, nr - 2),
            };
            let t = if zone == 1 {
                let b_idx = i / 3;
                let side_b = if b_idx % 2 == 0 { 1.0 } else { -1.0 };
                let slot = (b_idx / 2) as f64;
                let f_b = ((slot + rng.range(0.10, 0.90)) / bridge_per_side as f64).clamp(0.0, 1.0);
                // Slightly denser sampling across the mustache-corner-to-cheek junction (`a = 0.24..0.62`)
                // while carrying smoothly all the way up to the sideburns (`a = 0.94`).
                let a_bridge = 0.24 + 0.70 * (f_b * (0.68 + 0.32 * f_b));
                (0.5 + 0.5 * side_b * a_bridge).clamp(0.03, 0.97)
            } else {
                0.03 + 0.94 * (i as f64 + rng.range(0.10, 0.90)) / cheek_n.max(1) as f64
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
            let cheek_span = smoothstep(0.18, 0.42, a) * (1.0 - smoothstep(0.86, 0.98, a));
            let corner_zone = smoothstep(0.18, 0.32, a) * (1.0 - smoothstep(0.46, 0.66, a));
            let zone_flow = match zone {
                0 => [
                    -side * 0.14 * cheek_span + rng.range(-0.16, 0.16),
                    0.02 + rng.range(-0.07, 0.07),
                    -0.10 * cheek_span + rng.range(-0.08, 0.08),
                ],
                1 => [
                    side * 0.24 * corner_zone - side * 0.08 * (1.0 - corner_zone) + rng.range(-0.14, 0.14),
                    -0.05 + rng.range(-0.06, 0.06),
                    -0.08 + rng.range(-0.08, 0.08),
                ],
                _ => [
                    rng.range(-0.15, 0.15),
                    rng.range(-0.06, 0.06),
                    rng.range(-0.08, 0.08),
                ],
            };
            let fl = unit(add(fl0, zone_flow));
            let zone_len_mul = match zone {
                0 => 0.80,
                1 => 0.94,
                _ => 1.06,
            };
            let wlen = (if is_full { 0.0205 } else { 0.0105 })
                * s
                * zone_len_mul
                * (0.80 + 0.34 * cheek_density)
                * (1.0 - 0.16 * a)
                * rng.range(0.78, 1.24);
            // Organic staggered height lift bridging mustache outer corners -> cheek line -> sideburns
            // with zero geometric cliff while leaving the opaque core recessed below the cheek line.
            let cheek_bridge_y = match zone {
                0 => (0.0092 * cheek_span + 0.0024 * corner_zone + rng.range(-0.0012, 0.0012)) * s,
                1 => (0.0086 * cheek_span + 0.0040 * corner_zone + rng.range(-0.0014, 0.0014)) * s,
                _ => (0.0044 * cheek_span + 0.0016 * corner_zone + rng.range(-0.0012, 0.0012)) * s,
            };
            let (lift, arch) = match zone {
                0 => (0.0014 * s, 0.0009 * s),
                1 => (0.0018 * s, 0.0013 * s),
                _ => (0.0021 * s, 0.0016 * s),
            };
            let mut p0 = add(add(root, [0.0, cheek_bridge_y, 0.0]), scale(out_n, lift));
            // Keep mouth-corner bridge cards clear of the lips/oral opening at rest and during shouts.
            if a < 0.45 {
                let max_corner_y = ha.mouth_corner_l[1] + 0.0032 * s;
                if p0[1] > max_corner_y {
                    p0[1] = max_corner_y;
                }
                let min_corner_x = ha.mouth_corner_l[0] - 0.0005 * s;
                if p0[1] > ha.lower_lip[1] - 0.003 * s && p0[0].abs() < min_corner_x {
                    p0[0] = side * min_corner_x;
                }
            }
            let mut p1 = add(add(p0, scale(fl, 0.50 * wlen)), scale(out_n, arch));
            let mut p2 = add(add(p0, scale(fl, wlen)), scale(out_n, 0.0003 * s));
            // Seat cheek-transition cards cleanly `1.6..2.4 mm` outside the exact cheek/zygomatic
            // skin surface so raising `p0` along `cheek_bridge_y` or sweeping across steep cheek
            // curves never buries cards inside the cheek skin.
            let card_clr = match zone {
                0 => 0.0017 * s,
                1 => 0.0020 * s,
                _ => 0.0022 * s,
            };
            let cheek_snap_w = smoothstep(0.18, 0.36, a);
            if cheek_snap_w > 0.05 {
                p0 = snap_horiz_clear(p0, card_clr, cheek_snap_w * 0.90);
                p1 = snap_horiz_clear(p1, card_clr + 0.0003 * s, cheek_snap_w * 0.80);
                p2 = snap_horiz_clear(p2, card_clr, cheek_snap_w * 0.65);
            } else {
                p0 = snap_horiz_clear(p0, 0.0016 * s, 0.0);
                p1 = snap_horiz_clear(p1, 0.0018 * s, 0.0);
                p2 = snap_horiz_clear(p2, 0.0014 * s, 0.0);
            }
            let base_jaw_w = match zone {
                0 => (0.24 + 0.34 * (1.0 - a)).clamp(0.16, 0.62),
                1 => (0.34 + 0.38 * (1.0 - a)).clamp(0.22, 0.72),
                _ => (0.44 + 0.38 * (1.0 - a)).clamp(0.28, 0.82),
            };
            // Lock anterior chin/lower-lip cards smoothly onto `jaw_b` so wide shouts never leave
            // lagging beard wisps floating over the lower lip below the mandibular incisors!
            let chin_lock = 1.0 - smoothstep(0.18, 0.44, a);
            let jaw_w = (base_jaw_w + (0.94 - base_jaw_w) * chin_lock).clamp(0.16, 0.96);
            let sk = [blend_skin(head_b, jaw_b, jaw_w); 3];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = match zone {
                0 => (0.0032 + 0.0011 * cheek_density) * s * vol * rng.range(0.84, 1.16),
                1 => (0.0038 + 0.0013 * cheek_density) * s * vol * rng.range(0.84, 1.16),
                _ => (0.0048 + 0.0015 * cheek_density) * s * vol * rng.range(0.84, 1.16),
            };
            b.push_strand_card(&[p0, p1, p2], &[out_n; 3], cw, 0.00034 * s, c0_col, c1_col, &sk);
        }

        // 4c. Dual-depth mid-jaw & chin shingled outer body lock cards (96 individualised locks
        // building the visible layered beard surface over the slimmed inner occlusion liner!).
        let mid_n = take_cards(if lod == 0 { 96 } else { 24 });
        for i in 0..mid_n {
            let outer_layer = i % 2 == 1;
            let mid_row = if outer_layer {
                ((nr - 1) * 34 / 100).clamp(1, nr - 2)
            } else {
                ((nr - 1) * 46 / 100).clamp(1, nr - 2)
            };
            let t = 0.04 + 0.92 * (i as f64 + rng.range(0.12, 0.88)) / mid_n.max(1) as f64;
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(b_out[c0][mid_row], b_out[c0 + 1][mid_row], fr);
            let out_n = unit(lerp3(b_refn[c0][mid_row], b_refn[c0 + 1][mid_row], fr));
            let fl0 = unit(lerp3(b_flow[c0][mid_row], b_flow[c0 + 1][mid_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let lat_tuck = smoothstep(0.28, 0.68, a);
            let fl = unit(add(
                fl0,
                [
                    -side * 0.16 * lat_tuck + rng.range(-0.12, 0.12) * (1.0 - 0.55 * lat_tuck),
                    rng.range(-0.06, 0.06),
                    rng.range(-0.08, 0.08),
                ],
            ));
            let wlen = (if is_full { 0.024 } else { 0.011 }) * s * (1.0 - 0.34 * a) * rng.range(0.76, 1.24);
            let arch_damp = 1.0 - 0.60 * lat_tuck;
            let lift0 = (if outer_layer { 0.0020 } else { 0.0010 }) * s * arch_damp;
            let arch = (if outer_layer { 0.0032 } else { 0.0018 }) * s * arch_damp;
            let lat_hug = smoothstep(0.24, 0.58, a) * 0.94;
            let p0 = snap_horiz_clear(add(root, scale(out_n, lift0)), 0.0017 * s, lat_hug);
            let p1 = snap_horiz_clear(add(add(p0, scale(fl, 0.50 * wlen)), scale(out_n, arch)), 0.0021 * s, lat_hug * 0.92);
            let p2 = snap_horiz_clear(add(add(p0, scale(fl, wlen)), scale(out_n, 0.0004 * s * arch_damp)), 0.0016 * s, lat_hug * 0.88);
            let jaw_w = (0.76 - 0.24 * a).clamp(0.45, 0.88);
            let sk = [blend_skin(head_b, jaw_b, jaw_w); 3];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = (if outer_layer { 0.0052 } else { 0.0062 }) * s * vol * (1.0 - 0.22 * lat_tuck) * rng.range(0.82, 1.18);
            b.push_strand_card(&[p0, p1, p2], &[out_n; 3], cw, 0.00040 * s, c0_col, c1_col, &sk);
        }

        // 4d. Chin silhouette & lower jawline shaggy hanging lock tips (68 separated cards breaking
        // up the bottom beard silhouette into organic individualised hair locks while staying
        // tucked inside the jawline `t = 0.16..0.84` so zero slivers dangle into empty air).
        let rim_n = take_cards(if lod == 0 { 68 } else { 16 });
        let rim_row = ((nr - 1) * 58 / 100).clamp(1, nr - 2);
        for i in 0..rim_n {
            let t_sub = (i as f64 + rng.range(0.15, 0.85)) / rim_n.max(1) as f64;
            let t = 0.16 + 0.68 * t_sub;
            let fc = t * (nc - 1) as f64;
            let c0 = (fc as usize).min(nc - 2);
            let fr = fc - c0 as f64;
            let root = lerp3(b_out[c0][rim_row], b_out[c0 + 1][rim_row], fr);
            let out_n = unit(lerp3(b_refn[c0][rim_row], b_refn[c0 + 1][rim_row], fr));
            let fl0 = unit(lerp3(b_flow[c0][rim_row], b_flow[c0 + 1][rim_row], fr));
            let u = -1.0 + 2.0 * t;
            let a = u.abs();
            let side = if u >= 0.0 { 1.0 } else { -1.0 };
            let lat_tuck = smoothstep(0.24, 0.58, a);
            let fl = unit(add(
                fl0,
                [
                    -side * 0.24 * lat_tuck + rng.range(-0.12, 0.12) * (1.0 - 0.65 * lat_tuck),
                    -0.08,
                    rng.range(-0.08, 0.08),
                ],
            ));
            let wlen = (if is_full { 0.021 } else { 0.010 }) * s * (1.0 - 0.56 * a) * rng.range(0.76, 1.22);
            let arch_damp = 1.0 - 0.72 * lat_tuck;
            let lat_hug = smoothstep(0.22, 0.50, a) * 0.96;
            let p0 = snap_horiz_clear(add(root, scale(out_n, 0.0012 * s * arch_damp)), 0.0016 * s, lat_hug);
            let p1 = snap_horiz_clear(add(add(p0, scale(fl, 0.50 * wlen)), scale(out_n, 0.0020 * s * arch_damp)), 0.0019 * s, lat_hug * 0.94);
            let p2 = snap_horiz_clear(add(add(p0, scale(fl, wlen)), scale(out_n, -0.0006 * s)), 0.0014 * s, lat_hug * 0.92);
            let jaw_w = (0.88 - 0.18 * a).clamp(0.62, 0.92);
            let sk = [blend_skin(head_b, jaw_b, jaw_w); 3];
            let (c0_col, c1_col) = jitter_color(base_col, rng);
            let cw = 0.0052 * s * vol * (1.0 - 0.26 * lat_tuck) * rng.range(0.78, 1.18);
            b.push_strand_card(&[p0, p1, p2], &[out_n; 3], cw, 0.00040 * s, c0_col, c1_col, &sk);
        }
    }
}
