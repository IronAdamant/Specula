//! Domain-2 anatomical hero foot builder: 8 tarsal/metatarsal rings (`f_calc_back`..`f_web`),
//! 4-zone rounded sidewalls, Alabi 2016 interdigital web commissure saddles, 5 direct 8-to-8
//! pole-free toes with yaw convergence, and recessed curved 3D toenail plates.

use crate::homo::tier_lod::FootWebLayout;

use super::super::*;
use super::{LEG_SEAM_K, LEG_U0, LEG_U1};

#[allow(clippy::too_many_arguments)]
pub(super) fn append_hero_foot(
    mesh: &mut BodyQuadMesh,
    nails: &mut BodyQuadMesh,
    ankle_ring: [usize; 12],
    v_ankle: f64,
    sk: &MorphedSkeleton,
    foot: &pes::Foot,
    ankle_r: f64,
    skin_c: Rgba,
    l_foot: u16,
) {
    let hx = sk.heel[0];
    let hz = sk.heel[2];
    let fw = &[(BONE_FOOT_L, 1.0)];
    let half_b = foot.breadth * 0.5;
    let heel_hw = half_b * 0.66;
    let foot_s = foot.length / 0.260;
    let ankle_heel_w = &[(BONE_SHIN_L, 0.20), (BONE_FOOT_L, 0.80)];
    let foot_lay = FootWebLayout::of(foot);

    let fl = foot.length;
    let instep_dome = FootWebLayout::instep_dome;
    let medial_arch_y = |t: f64, z_bell: f64| FootWebLayout::medial_arch_y(fl, t, z_bell);
    let x_ball = foot_lay.x_ball_10;
    let z_ball_col = |i: usize| foot_lay.z_ball_10[i];
    let z_ball_at_t = |t: f64| foot_lay.z_ball_at_t(hz, t);
    let z_heel_top_base = (sk.ankle[2] + ankle_r * 1.05).max(sk.ankle[2] + 0.125 * fl);

    // Helper: emits a closed 4-zone rounded-sidewall foot ring (`N_P` plantar + 2 lat sidewall +
    // `N_P` dorsal + 2 med sidewall = `2 * N_P + 4` verts) with strict outward CCW winding.
    let push_4zone_ring = |mesh: &mut BodyQuadMesh,
                           v_uv: f64,
                           bot_pts: &[D3],
                           top_pts: &[D3],
                           side_bulge: f64,
                           w_top: &[(u8, f64)]| -> Vec<usize> {
        let np = bot_pts.len();
        debug_assert_eq!(np, top_pts.len());
        let total = 2 * np + 4;
        let mut r = Vec::with_capacity(total);
        let u_of = |idx: usize| LEG_U0 + (LEG_U1 - LEG_U0) * (idx as f64 / total as f64);
        // Zone 1: plantar (medial -> lateral, 0..np)
        for (i, &p) in bot_pts.iter().enumerate() {
            r.push(mesh.push_vert(BVert::new_uv(p, skin_c, fw, [u_of(i), v_uv])));
        }
        // Zone 2: smooth rounded lateral border ascending gently from the grounded lateral sole.
        let (bl, tl) = (bot_pts[np - 1], top_pts[np - 1]);
        let p_lat0 = [
            bl[0] + 0.45 * side_bulge,
            bl[1] + 0.16 * (tl[1] - bl[1]),
            bl[2] + 0.20 * (tl[2] - bl[2]),
        ];
        let p_lat1 = [
            bl[0] + 0.55 * side_bulge,
            bl[1] + 0.58 * (tl[1] - bl[1]),
            bl[2] + 0.60 * (tl[2] - bl[2]),
        ];
        r.push(mesh.push_vert(BVert::new_uv(p_lat0, skin_c, fw, [u_of(np), v_uv])));
        r.push(mesh.push_vert(BVert::new_uv(p_lat1, skin_c, fw, [u_of(np + 1), v_uv])));
        // Zone 3: dorsal (lateral -> medial, np+2..2*np+2)
        for j in 0..np {
            let p = top_pts[np - 1 - j];
            r.push(mesh.push_vert(BVert::new_uv(p, skin_c, w_top, [u_of(np + 2 + j), v_uv])));
        }
        // Zone 4: medial sidewall ascending inward from `bot_pts[0]` to `top_pts[0]` with zero
        // medial overhang so `u <= 0.10` tracks the true plantar medial arch margin `bot_pts[0]`.
        let (bm, tm) = (bot_pts[0], top_pts[0]);
        let p_med0 = lerp3(bm, tm, 0.64);
        let p_med1 = lerp3(bm, tm, 0.24);
        r.push(mesh.push_vert(BVert::new_uv(p_med0, skin_c, fw, [u_of(2 * np + 2), v_uv])));
        r.push(mesh.push_vert(BVert::new_uv(p_med1, skin_c, fw, [u_of(2 * np + 3), v_uv])));
        r
    };

    // Ring F1 (`f_calc_back`, 12 verts): true vertical rounded calcaneal heel bulb seated flush at
    // `y = 0.0` directly behind `sk.ankle` (killing the old 83 mm diagonal heel wedge!).
    let f_calc_back = {
        let mut r = [0usize; 12];
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let round_back = dmath::sin_cos_deg(t * 180.0).0;
            let x_b = hx + (-heel_hw + 2.0 * heel_hw * t);
            let zb = hz + 0.045 * fl * (1.0 - round_back) - 0.022 * fl * round_back;
            let heel_y = if i == 0 { 0.0018 * foot_s } else { 0.0 };
            let x_t = hx + (-heel_hw * 1.03 + 2.06 * heel_hw * t);
            let yt = sk.ankle[1] * (0.64 - 0.10 * t) + 0.008 * fl * round_back;
            let zt = z_heel_top_base + 0.012 * fl * round_back;
            let ub = LEG_U0 + (LEG_U1 - LEG_U0) * (i as f64 / 12.0);
            let ut = LEG_U0 + (LEG_U1 - LEG_U0) * ((11 - i) as f64 / 12.0);
            r[i] = mesh.push_vert(BVert::new_uv([x_b, heel_y, zb], skin_c, fw, [ub, 0.084]));
            r[11 - i] = mesh.push_vert(BVert::new_uv([x_t, yt, zt], skin_c, ankle_heel_w, [ut, 0.084]));
        }
        r
    };
    push_limb_strip(mesh, ankle_ring, f_calc_back, LEG_SEAM_K, LEG_U0, LEG_U1, v_ankle, 0.084, l_foot);

    // Ring F2 (`f_calc_mid`, 16 verts via splits `[5, 11]`): introduces 2 rounded lateral & 2
    // rounded medial sidewall verts; anterior weight-bearing calcaneal pad seated flush at `y = 0.0`.
    let f_calc_mid = {
        let mut bot = Vec::with_capacity(6);
        let mut top = Vec::with_capacity(6);
        let w_s = 0.70;
        for i in 0..6 {
            let t = i as f64 / 5.0;
            let x = hx + (-half_b + 2.0 * half_b * t) * w_s;
            let zb = hz + 0.17 * fl;
            let yb = if i == 0 { 0.0012 * foot_s } else { 0.0 };
            let zt = z_heel_top_base + 0.18 * (z_ball_at_t(t) - z_heel_top_base);
            let yt = sk.ankle[1] * (0.55 - 0.11 * t) + 0.014 * fl * instep_dome(t);
            let med_tuck = 0.04 * half_b * (1.0 - smoothstep_f64(0.0, 0.35, t));
            bot.push([x, yb, zb]);
            top.push([x * 0.98 + hx * 0.02 + med_tuck, yt, zt]);
        }
        push_4zone_ring(mesh, 0.076, &bot, &top, 0.055 * heel_hw, fw)
    };
    push_ring_expand(mesh, &f_calc_back, &f_calc_mid, &[5, 11], LEG_U0, LEG_U1, 0.084, 0.076, |_| l_foot);

    // Ring F3 (`f_instep`, 20 verts via splits `[2, 10]`): expands plantar & dorsal 6 -> 8 verts;
    // medial longitudinal arch begins rising smoothly ahead of the calcaneus, high medial instep ridge.
    let f_instep = {
        let mut bot = Vec::with_capacity(8);
        let mut top = Vec::with_capacity(8);
        let w_s = 0.78;
        let z_bell = 0.56;
        for i in 0..8 {
            let t = i as f64 / 7.0;
            let waist_in = 0.12 * half_b * z_bell * (1.0 - smoothstep_f64(0.0, 0.45, t));
            let med_tuck = 0.07 * half_b * (1.0 - smoothstep_f64(0.0, 0.35, t));
            let x = hx + (-half_b + 2.0 * half_b * t) * w_s + waist_in;
            let zb = hz + 0.30 * fl;
            let yb = medial_arch_y(t, z_bell);
            let zt = z_heel_top_base + 0.38 * (z_ball_at_t(t) - z_heel_top_base);
            let yt = sk.ankle[1] * (0.47 - 0.11 * t) + 0.016 * fl * instep_dome(t);
            bot.push([x, yb, zb]);
            top.push([hx + (-half_b + 2.0 * half_b * t) * (w_s - 0.01) + waist_in + med_tuck, yt, zt]);
        }
        push_4zone_ring(mesh, 0.068, &bot, &top, 0.050 * half_b, fw)
    };
    push_ring_expand(mesh, &f_calc_mid, &f_instep, &[2, 10], LEG_U0, LEG_U1, 0.076, 0.068, |_| l_foot);

    // Ring F4 (`f_navicular`, 24 verts via splits `[3, 13]`): peak ~17 mm medial arch, grounded
    // lateral border (`y = 0.0` for `t >= 0.54`), medial waist indent, 5th-MTP styloid flare, and
    // skewed medial instep crest peaking at `t = 0.28`.
    let f_navicular: [usize; 24] = {
        let mut bot = Vec::with_capacity(10);
        let mut top = Vec::with_capacity(10);
        let w_s = 0.84;
        let z_bell = 1.00;
        for (i, &xb) in x_ball.iter().enumerate() {
            let t = i as f64 / 9.0;
            let waist_in = 0.16 * half_b * (1.0 - smoothstep_f64(0.0, 0.42, t));
            let styloid = 0.04 * half_b * smoothstep_f64(0.70, 1.0, t);
            let med_tuck = 0.08 * half_b * (1.0 - smoothstep_f64(0.0, 0.35, t));
            let x = hx + xb * w_s + waist_in + styloid;
            let zb = hz + 0.42 * fl;
            let yb = medial_arch_y(t, z_bell);
            let zt = z_heel_top_base + 0.50 * (hz + z_ball_col(i) - z_heel_top_base);
            let yt = foot.heights[2] * 1.12 * (1.0 - t) + foot.heights[3] * 1.04 * t + 0.014 * fl * instep_dome(t);
            bot.push([x, yb, zb]);
            top.push([hx + xb * (w_s - 0.01) + waist_in + 0.6 * styloid + med_tuck, yt, zt]);
        }
        push_4zone_ring(mesh, 0.061, &bot, &top, 0.046 * half_b, fw).try_into().expect("24-vert navicular")
    };
    push_ring_expand(mesh, &f_instep, &f_navicular, &[3, 13], LEG_U0, LEG_U1, 0.068, 0.061, |_| l_foot);

    // Ring F5 (`f_arch`, 28 verts via splits `[3, 15]`): expands plantar & dorsal `10 -> 12` cols;
    // distal medial arch slope toward 1st-MTP head.
    let (x_15, z_ball_15, z_web_15) = foot_lay.hero_cols_15(fl);
    let f_arch: [usize; 28] = {
        let mut bot = Vec::with_capacity(12);
        let mut top = Vec::with_capacity(12);
        let w_s = 0.90;
        let z_bell = 0.82;
        for i in 0..12 {
            let t = i as f64 / 11.0;
            let xb = -half_b + foot.breadth * t;
            let waist_in = 0.09 * half_b * (1.0 - smoothstep_f64(0.0, 0.40, t));
            let med_tuck = 0.08 * half_b * (1.0 - smoothstep_f64(0.0, 0.35, t));
            let x = hx + xb * w_s + waist_in;
            let zb = hz + 0.52 * fl;
            let yb = medial_arch_y(t, z_bell);
            let zt = z_heel_top_base + 0.66 * (z_ball_at_t(t) - z_heel_top_base);
            let yt = foot.heights[2] * 0.98 * (1.0 - t) + foot.heights[3] * 0.96 * t + 0.008 * fl * instep_dome(t);
            bot.push([x, yb, zb]);
            top.push([hx + xb * (w_s - 0.01) + waist_in + med_tuck, yt, zt]);
        }
        push_4zone_ring(mesh, 0.055, &bot, &top, 0.042 * half_b, fw).try_into().expect("28-vert arch")
    };
    push_ring_expand(mesh, &f_navicular, &f_arch, &[3, 15], LEG_U0, LEG_U1, 0.061, 0.055, |_| l_foot);

    // Helper for 32-vertex 15-column forefoot rings (`15` plantar `0..15` + `1` lat mid-flank `15`
    // + `15` dorsal `16..31` + `1` med mid-flank `31`), matching the 5 × 8-vertex toe sockets.
    let push_32_ring = |mesh: &mut BodyQuadMesh, v_uv: f64, bot_pts: &[D3; 15], top_pts: &[D3; 15], side_bulge: f64, is_web: bool| -> [usize; 32] {
        let mut r = [0usize; 32];
        let u_of = |idx: usize| LEG_U0 + (LEG_U1 - LEG_U0) * (idx as f64 / 32.0);
        for i in 0..15 {
            r[i] = mesh.push_vert(BVert::new_uv(bot_pts[i], skin_c, fw, [u_of(i), v_uv]));
            r[30 - i] = mesh.push_vert(BVert::new_uv(top_pts[i], skin_c, fw, [u_of(30 - i), v_uv]));
        }
        let mut p_lat = lerp3(bot_pts[14], top_pts[14], if is_web { 0.48 } else { 0.38 });
        p_lat[0] += if is_web { side_bulge } else { 0.55 * side_bulge };
        r[15] = mesh.push_vert(BVert::new_uv(p_lat, skin_c, fw, [u_of(15), v_uv]));
        let mut p_med = lerp3(bot_pts[0], top_pts[0], if is_web { 0.48 } else { 0.38 });
        if is_web {
            p_med[0] -= side_bulge;
        }
        r[31] = mesh.push_vert(BVert::new_uv(p_med, skin_c, fw, [u_of(31), v_uv]));
        r
    };

    // Ring F6 (`f_meta`, 32 verts via splits `[4, 18]`): mid-metatarsal transition smoothly
    // descending into the 15-column MTP ball (`max quad valence <= 5`, zero sidewall UV twist).
    let f_meta: [usize; 32] = {
        let mut bot = [[0.0; 3]; 15];
        let mut top = [[0.0; 3]; 15];
        let w_s = 0.96;
        let z_bell = 0.25;
        for i in 0..15 {
            let t = i as f64 / 14.0;
            let med_tuck = 0.06 * half_b * (1.0 - smoothstep_f64(0.0, 0.35, t));
            let x = hx + x_15[i] * w_s;
            let z_bi = hz + z_ball_15[i];
            let zb = 0.50 * (hz + 0.52 * fl) + 0.50 * z_bi;
            let yb = medial_arch_y(t, z_bell);
            let zt = z_heel_top_base + 0.83 * (z_bi - z_heel_top_base);
            let yt = foot.heights[2] * 0.90 * (1.0 - t) + foot.heights[3] * 0.92 * t + 0.005 * fl * instep_dome(t);
            bot[i] = [x, yb, zb];
            top[i] = [x + med_tuck, yt, zt];
        }
        push_32_ring(mesh, 0.049, &bot, &top, 0.036 * half_b, false)
    };
    push_ring_expand(mesh, &f_arch, &f_meta, &[4, 18], LEG_U0, LEG_U1, 0.055, 0.049, |_| l_foot);

    // Ring F7 (`f_ball`, 32 verts): broad weight-bearing MTP ball pad grounded flush at `y = 0.0`
    // with continuous ~18–24° dorsal ramp from `f_arch` -> `f_meta` -> `f_ball` -> `f_web`!
    let f_ball: [usize; 32] = {
        let mut bot = [[0.0; 3]; 15];
        let mut top = [[0.0; 3]; 15];
        for i in 0..15 {
            let t = i as f64 / 14.0;
            let med_tuck = 0.03 * half_b * (1.0 - smoothstep_f64(0.0, 0.35, t));
            let x = hx + x_15[i];
            let z = hz + z_ball_15[i];
            let yt = foot.heights[2] * 0.80 * (1.0 - t) + foot.heights[3] * 0.84 * t + 0.0024 * fl * instep_dome(t);
            bot[i] = [x, 0.0, z];
            top[i] = [x + med_tuck, yt, z];
        }
        push_32_ring(mesh, 0.043, &bot, &top, 0.030 * half_b, false)
    };
    push_limb_strip(mesh, f_meta, f_ball, 0, LEG_U0, LEG_U1, 0.049, 0.043, l_foot);

    // Ring F8 (`f_web`, 32 verts): Alabi 2016 interdigital web commissure ring strictly distal of
    // `f_ball`, with natural plantar digital crease elevation above the weight-bearing MTP ball pad
    // and pre-rounded dorsal arches feeding 5 pole-free toes.
    let toe_heights = foot_lay.toe_heights;
    let f_web: [usize; 32] = {
        let mut bot = [[0.0; 3]; 15];
        let mut top = [[0.0; 3]; 15];
        for i in 0..15 {
            let toe_k = i / 3;
            let sub_c = i % 3;
            let x = hx + x_15[i];
            let z = hz + z_web_15[i];
            let th_k = toe_heights[toe_k];
            let yb = if sub_c == 1 { 0.0014 * foot_s } else { 0.0020 * foot_s };
            let yt = if sub_c == 1 { th_k * 1.04 } else { th_k * 0.93 };
            bot[i] = [x, yb, z];
            top[i] = [x, yt, z];
        }
        push_32_ring(mesh, 0.036, &bot, &top, 0.016 * half_b, true)
    };
    push_limb_strip(mesh, f_ball, f_web, 0, LEG_U0, LEG_U1, 0.043, 0.036, l_foot);

    // 4 × 2-quad sloped inter-toe web saddles closing Webs 1–4 (`c_l = 3*w + 2`, `c_r = 3*w + 3`)
    // and providing dedicated mid-height flank vertices for 5 disjoint 8-vertex toe sockets!
    let mut m_lat = [0usize; 5];
    let mut m_med = [0usize; 5];
    m_med[0] = f_web[31];
    m_lat[4] = f_web[15];
    for w in 0..4 {
        let c_l = 3 * w + 2;
        let c_r = c_l + 1;
        let u0 = LEG_U0 + (LEG_U1 - LEG_U0) * (c_l as f64 / 32.0);
        let u1 = LEG_U0 + (LEG_U1 - LEG_U0) * (c_r as f64 / 32.0);
        let pl = add(lerp3(mesh.verts[f_web[c_l]].pos, mesh.verts[f_web[30 - c_l]].pos, 0.50), [-0.0004 * foot_s, 0.0, 0.0006 * foot_s]);
        let pr = add(lerp3(mesh.verts[f_web[c_r]].pos, mesh.verts[f_web[30 - c_r]].pos, 0.50), [0.0004 * foot_s, 0.0, 0.0006 * foot_s]);
        let vl = mesh.push_vert(BVert::new_uv(pl, skin_c, fw, [u0, 0.0345]));
        let vr = mesh.push_vert(BVert::new_uv(pr, skin_c, fw, [u1, 0.0345]));
        m_lat[w] = vl;
        m_med[w + 1] = vr;
        mesh.push_quad_uv([f_web[c_l], f_web[c_r], vr, vl], [[u0, 0.036], [u1, 0.036], [u1, 0.0345], [u0, 0.0345]], l_foot);
        mesh.push_quad_uv([vl, vr, f_web[30 - c_r], f_web[30 - c_l]], [[u0, 0.0345], [u1, 0.0345], [u1, 0.033], [u0, 0.033]], l_foot);
    }

    // --- 5 Hero 8-Sided Plump Kissing Toes (Direct 8-to-8 Pole-Free Sockets) with Natural Yaw
    // Convergence, Sagittal Flexion Curl, Flush `y = 0.0` Distal Pulp & Recessed Toenails ---
    let l_foot_toes = mesh.intern_loop("foot.toes");
    let toenail_color: Rgba = [
        (skin_c[0] * 1.03).clamp(0.0, 1.0),
        (skin_c[1] * 0.94).clamp(0.0, 1.0),
        (skin_c[2] * 0.93).clamp(0.0, 1.0),
        1.0,
    ];
    let toenail_r_m = [0.0115, 0.0064, 0.0056, 0.0049, 0.0042];
    const TOE_YAW_DEG: [f64; 5] = [2.4, 0.0, -1.6, -3.2, -4.8];
    const TOE_DIST_PITCH_DEG: [f64; 5] = [-2.0, -11.0, -12.0, -13.0, -14.0];

    for (k, toe) in foot.toes.iter().enumerate() {
        let c = 3 * k;
        let sock8 = [
            f_web[c],
            f_web[c + 1],
            f_web[c + 2],
            m_lat[k],
            f_web[30 - (c + 2)],
            f_web[30 - (c + 1)],
            f_web[30 - c],
            m_med[k],
        ];
        let col_lo = hx + x_15[c];
        let col_hi = hx + x_15[c + 2];
        let col_w = (col_hi - col_lo).abs();
        let tx0 = 0.5 * (col_lo + col_hi);

        let is_hallux = k == 0;
        let th = toe_heights[k];
        let hh = th * 0.49;
        let hw = 0.506 * col_w;

        let z_base_lo = mesh.verts[sock8[0]].pos[2].min(mesh.verts[sock8[2]].pos[2]);
        let z_base_hi = mesh.verts[sock8[0]].pos[2].max(mesh.verts[sock8[2]].pos[2]);
        let z_tip_target = hz + toe.tip + 0.0012 * foot_s;
        let z_r0 = (z_base_lo + 0.22 * (z_tip_target - z_base_lo)).max(z_base_hi + 0.0020 * foot_s);
        let z_end = z_tip_target.max(z_r0 + 0.008 * foot_s);
        let z_span = z_end - z_r0;

        let (sy, cy) = dmath::sin_cos_deg(TOE_YAW_DEG[k]);
        let out_dir = [sy, 0.0, cy];
        let u_prox = [cy, 0.0, -sy];
        let v_prox = [0.0, 1.0, 0.0];

        let (sp, cp) = dmath::sin_cos_deg(TOE_DIST_PITCH_DEG[k]);
        let d_dist = unit([sy * cp, sp, cy * cp]);
        let u_dist = u_prox;
        let v_dist = unit(cross(u_dist, d_dist));
        let v_dist = if v_dist[1] >= 0.0 { v_dist } else { scale(v_dist, -1.0) };
        let cos_p = v_dist[1].abs().max(0.85);

        let x_at = |z: f64| tx0 + (z - z_base_lo) * (sy / cy);
        let z_kn = z_r0 + z_span * 0.38;
        let z_nf = z_r0 + z_span * (if is_hallux { 0.67 } else { 0.58 });
        let z_tp = z_r0 + z_span * (if is_hallux { 0.83 } else { 0.79 });

        let hv_web = hh * 0.94;
        let hv_kn = hh * 0.93;
        let hv_nf = hh * (if is_hallux { 0.88 } else { 0.89 });
        let hv_tp = hh * 0.78;
        let hw_nf = hw * 1.05;
        let hw_tp = hw * (if is_hallux { 0.88 } else { 0.86 });

        let y_web = 0.92 * hv_web + 0.0018 * foot_s;
        let y_kn = 0.90 * hv_kn + 0.0008 * foot_s;
        let y_nf = 0.98 * hv_nf * cos_p - 0.0003 * foot_s;
        let y_tp = 0.80 * hv_tp * cos_p + 0.0001 * foot_s;

        let tu0 = LEG_U0 + (LEG_U1 - LEG_U0) * (k as f64 / 5.0);
        let tu1 = LEG_U0 + (LEG_U1 - LEG_U0) * ((k + 1) as f64 / 5.0);
        if is_hallux {
            let hallux_rings = [
                OctaRing::new([x_at(z_r0), y_web, z_r0], u_prox, v_prox, hw * 0.96, hv_web, manus::DigitRingKind::WebCollar),
                OctaRing::new([x_at(z_kn), y_kn, z_kn], u_prox, v_prox, hw * 1.00, hv_kn, manus::DigitRingKind::Knuckle),
                OctaRing::new([x_at(z_nf), y_nf, z_nf], u_dist, v_dist, hw_nf, hv_nf, manus::DigitRingKind::NailFold),
                OctaRing::tip([x_at(z_tp), y_tp, z_tp], u_dist, v_dist, hw_tp, hv_tp, d_dist, (z_end - z_tp) / cy),
            ];
            extrude_octa_digit_direct(mesh, sock8, out_dir, &hallux_rings, skin_c, fw, [tu0, tu1], [0.035, 0.016], topo_skin::NO_DIGIT, &[], &[], |_| l_foot_toes);
        } else {
            let lesser_rings = [
                OctaRing::new([x_at(z_r0), y_web, z_r0], u_prox, v_prox, hw * 0.98, hv_web, manus::DigitRingKind::WebCollar),
                OctaRing::new([x_at(z_nf), y_nf, z_nf], u_dist, v_dist, hw_nf, hv_nf, manus::DigitRingKind::NailFold),
                OctaRing::tip([x_at(z_tp), y_tp, z_tp], u_dist, v_dist, hw_tp, hv_tp, d_dist, (z_end - z_tp) / cy),
            ];
            extrude_octa_digit_direct(mesh, sock8, out_dir, &lesser_rings, skin_c, fw, [tu0, tu1], [0.035, 0.016], topo_skin::NO_DIGIT, &[], &[], |_| l_foot_toes);
        }

        // Zero-overhang recessed curved 3D toenail plate aligned to the distal toe frame
        // (`nail_w ≈ 62–68%` of subdivided distal toe width -> `nail_width_ratio <= 0.72 <= 0.85`).
        let z_ip = z_r0 + z_span * (if is_hallux { 0.46 } else { 0.50 });
        let p_toe_ip = [x_at(z_ip), y_nf + (z_nf - z_ip) * (-sp / cp.max(0.5)), z_ip];
        let toe_dist_len = ((z_end - z_ip) / (cy * cp).max(0.7)).max(0.005 * foot_s);
        let nail_w = 1.42 * hw_nf;
        let u_nail = unit(cross(d_dist, v_dist)); // medial (-X) matching `emit_nail_plate_grid` winding
        if is_hallux {
            emit_nail_plate_grid::<3, 3>(
                nails, p_toe_ip, d_dist, u_nail, v_dist,
                toe_dist_len, hv_nf * 0.90, nail_w, toenail_r_m[k] * foot_s, toenail_color, fw,
                [tu0 + 0.002, tu1 - 0.002], [0.028, 0.017], "foot.nails", VertexTopoTag::NONE,
            );
        } else {
            emit_nail_plate_grid::<2, 2>(
                nails, p_toe_ip, d_dist, u_nail, v_dist,
                toe_dist_len, hv_nf * 0.90, nail_w, toenail_r_m[k] * foot_s, toenail_color, fw,
                [tu0 + 0.002, tu1 - 0.002], [0.028, 0.017], "foot.nails", VertexTopoTag::NONE,
            );
        }
    }
}
