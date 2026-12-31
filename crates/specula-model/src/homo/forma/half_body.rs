//! Half-body cage synthesis orchestrating head-collar weld, ANSUR II torso ring solving,
//! shoulder girdle shaping, crotch saddle closure, and limb branch attachment.

use super::*;

mod pelvis_chest_fit;
mod ring_strips;
mod shoulder_axilla;
mod torso_grid;
mod torso_rings;

use pelvis_chest_fit::{fit_pelvis_chest_and_girdle, PelvisChestFitIn};
pub(super) use ring_strips::{
    normalize_ring_perimeter, push_limb_strip, push_ring_expand, push_ring_reduce,
};
use shoulder_axilla::compute_arm0_underside;
pub(super) use shoulder_axilla::{DELT_BACK, DELT_FRONT, DELT_INN, PROF_DELTOID, T_DELTOID};
use torso_grid::emit_torso_quad_grid;
use torso_rings::{lay_initial_torso_rings, TorsoRingParams};

/// Internal result of [`build_half_body`].
pub(super) struct HalfBodyCage {
    pub(super) mesh: BodyQuadMesh,
    /// Disjoint crisp `NC = 3, NR = 4` `TAG_NAIL` plates (fingernails + hero toenails) appended
    /// directly after skin Catmull-Clark subdivision so free edges stay sharp and total Hero
    /// `body + eyes` tris stay comfortably under `65_000`.
    pub(super) nails: BodyQuadMesh,
    /// Each vertex's zone: the head's (`caput::cage_zone`), `"off-grid"` for the body's own.
    pub(super) zones: Vec<Option<&'static str>>,
    pub(super) pins: Vec<(usize, D3)>,
    pub(super) seam_y_bounds: Vec<(usize, f64, f64)>,
    pub(super) hand_l: HandFrame,
    /// The seams' rings and radii the relief reads (left half's cage ids).
    pub(super) places: caelatura::ReliefPlaces,
    /// The trunk's cage rows and heights (read only by the trunk's stage).
    pub(super) trunk: truncus::TrunkCageHalf,
}

/// Builds the `+X` half-body pure-quad control cage welded 1-to-1 onto `open_head.collar`.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_half_body(
    man: &Homo,
    sk: &MorphedSkeleton,
    hand: &manus::Hand,
    foot: &pes::Foot,
    lm: &HeadLandmarks,
    open_head: &caput::OpenHalfHead,
    skin_c: Rgba,
    subdiv: u32,
    style: &BodyStyleOverrides,
) -> Result<HalfBodyCage, FormaError> {
    let body = man.body();
    let is_female = body.sex() == Sex::Female;
    let s_h = body.stature() / 1.70;
    let dim = |name: &'static str| -> Result<f64, FormaError> {
        body.dimension(name).map(|mm| mm / 1000.0).ok_or(FormaError::Dimension { name })
    };
    let round = |name: &'static str| -> Result<f64, FormaError> { Ok(dim(name)? / (2.0 * dmath::PI)) };
    let posed_y = |name: &'static str| -> Result<f64, FormaError> { Ok(dim(name)? - man.drop) };

    let mut mesh = BodyQuadMesh::default();
    let mut nails = BodyQuadMesh::default();

    // --- 1. Append open-bottom +X half-head from caput (remapping [neck, head, jaw] -> [4, 5, 18]) ---
    let map_head_uv = |uv: [f64; 2]| -> [f64; 2] {
        let u_local = ((uv[0] - 0.50) * 2.0).clamp(0.0, 1.0);
        [0.50 + 0.49 * u_local, 0.68 + 0.30 * (1.0 - uv[1].clamp(0.0, 1.0))]
    };
    let mut head_vmap = Vec::with_capacity(open_head.verts.len());
    for &(pos, col, [wn, wh, wj], huv, on_mid) in &open_head.verts {
        let mut v = BVert::new_uv(pos, col, &[(BONE_NECK, wn), (BONE_HEAD, wh), (BONE_JAW, wj)], map_head_uv(huv));
        v.on_midline = on_mid;
        head_vmap.push(mesh.push_vert(v));
    }
    let head_loop_map: Vec<u16> = open_head
        .loop_names
        .iter()
        .map(|name| mesh.intern_loop(name))
        .collect();
    for (fi, (&q, &quv)) in open_head.quads.iter().zip(&open_head.quad_uvs).enumerate() {
        let tag = open_head.quad_tags.get(fi).copied().unwrap_or(TAG_FACE);
        let lp = open_head
            .quad_loops
            .get(fi)
            .copied()
            .and_then(|id| head_loop_map.get(id as usize).copied())
            .unwrap_or(caput::LOOP_NONE);
        mesh.push_quad_uv_tag(q.map(|id| head_vmap[id]), quv.map(map_head_uv), tag, lp);
    }
    let collar: [usize; COLS] = open_head.collar.map(|id| head_vmap[id]);
    for &vid in &collar {
        mesh.verts[vid].weights = [0.0; BONE_COUNT];
        mesh.verts[vid].weights[BONE_CHEST as usize] = 0.28;
        mesh.verts[vid].weights[BONE_NECK as usize] = 0.72;
    }
    let pins: Vec<(usize, D3)> = open_head.pins.iter().map(|&(vid, tgt)| (head_vmap[vid], tgt)).collect();
    let seam_y_bounds: Vec<(usize, f64, f64)> = open_head.seam_y_bounds.iter().map(|&(vid, lo, hi)| (head_vmap[vid], lo, hi)).collect();

    // --- 2. Build & Solve Torso Grid (TORSO_ROWS = 15 x COLS, row 14 welds directly to `collar`) ---
    let hip_a = dim("hip_breadth")? * 0.5;
    let seat_b = dim("buttock_depth")? * 0.5;
    let waist_a = dim("waist_breadth")? * 0.5;
    let waist_b = dim("waist_depth")? * 0.5;
    let chest_a = dim("chest_breadth")? * 0.5;
    let chest_b = dim("chest_depth")? * 0.5;
    let hip_girth = dim("buttock_circumference")?;
    let waist_girth = dim("waist_circumference")?;
    let chest_girth = dim("chest_circumference")?;

    let p_hip = super::super::squareness(hip_a, seat_b, hip_girth).clamp(2.0, 4.0);
    let p_waist = super::super::squareness(waist_a, waist_b, waist_girth).clamp(2.0, 4.0);
    let chest = chest_rule(body).ok_or(FormaError::Dimension { name: "chest_breadth" })?;
    let n_chest = chest.exponent;

    let hip_rx = hip_a * style.torso_width[2];
    let seat_rz = seat_b;
    let waist_rx = waist_a * style.torso_width[1];
    let waist_rz = waist_b;
    let chest_rx = 0.5 * chest.breadth * style.torso_width[0];
    let chest_cal_rx = chest_a * style.torso_width[0];
    let chest_rz = chest_b;
    let biacromial_rx = dim("biacromial_breadth")? * 0.5 * style.torso_width[0];
    let bideltoid_rx = dim("bideltoid_breadth")? * 0.5 * style.torso_width[0];

    let styled_girth = |a: f64, b: f64, tw: f64, p: f64, measured: f64| -> f64 {
        if (tw - 1.0).abs() < 1e-6 {
            measured
        } else {
            let p0 = super::super::perimeter(a, b, p).max(1e-6);
            measured * (super::super::perimeter(a * tw, b, p) / p0)
        }
    };
    let target_hip_girth = styled_girth(hip_a, seat_b, style.torso_width[2], p_hip, hip_girth);
    let target_waist_girth = styled_girth(waist_a, waist_b, style.torso_width[1], p_waist, waist_girth);
    let target_chest_girth = styled_girth(0.5 * chest.breadth, chest_b, style.torso_width[0], n_chest, chest_girth);

    let y_crotch = sk.trunk_y(posed_y("crotch_height")?);
    let y_buttock_posed = sk.trunk_y(posed_y("buttock_height")?);
    let y_seat = y_buttock_posed.max(y_crotch + 0.042 * s_h * style.trunk_scale);
    let y_hip_meas = sk.trunk_y(posed_y("hip_height")?);
    let y_hip = y_hip_meas.max(y_seat + 0.032 * s_h * style.trunk_scale);
    let y_waist = sk.trunk_y(posed_y("waist_height_omphalion")?).max(y_hip + 0.055 * s_h * style.trunk_scale);
    let y_chest = sk.trunk_y(posed_y("chest_height")?).max(y_waist + 0.088 * s_h * style.trunk_scale);
    let span_wc = (y_chest - y_waist).max(0.088 * s_h * style.trunk_scale);
    let imf_drop = if is_female { 0.065 } else { 0.055 } * s_h * style.trunk_scale;
    let y_imf = (y_chest - imf_drop).clamp(y_waist + 0.48 * span_wc, y_chest - 0.028 * s_h * style.trunk_scale);
    let y_costal = y_waist + 0.48 * (y_imf - y_waist);
    let y_shoulder = sk.shoulder[1].max(y_chest + 0.055 * s_h * style.trunk_scale);
    let y_axilla = (0.48 * y_chest + 0.52 * y_shoulder)
        .clamp(y_chest + 0.025 * s_h * style.trunk_scale, y_shoulder - 0.025 * s_h * style.trunk_scale);
    let y_acromion = sk.trunk_y(posed_y("acromial_height")?).max(y_shoulder + 0.030 * s_h * style.trunk_scale);
    let collar_y = lm.neck_bottom_y;
    let y_acro_safe = y_acromion
        .min(collar_y - 0.042 * s_h * style.trunk_scale)
        .max(y_shoulder + 0.014 * s_h * style.trunk_scale)
        .min(collar_y - 0.016 * s_h * style.trunk_scale);
    let span_neck = collar_y - y_acro_safe;
    let y_r11 = y_acro_safe + 0.20 * span_neck;
    let y_r12 = y_acro_safe + 0.42 * span_neck;
    let y_r13 = y_acro_safe + 0.64 * span_neck;
    let y_r14 = y_acro_safe + 0.84 * span_neck;

    let y_rows: [f64; TORSO_ROWS] = [
        y_crotch + 0.016 * s_h * style.trunk_scale,
        y_seat,
        y_hip,
        0.5 * (y_hip + y_waist),
        y_waist,
        y_costal,
        y_imf,
        y_chest,
        y_axilla,
        y_shoulder,
        y_acro_safe,
        y_r11,
        y_r12,
        y_r13,
        y_r14,
    ];

    let nb_rx = lm.neck_base_half[0];
    let nb_rz = lm.neck_base_half[1];
    let neck_z = lm.neck_head[2];
    let bust_amp = if is_female { 0.145 * chest_rz } else { 0.048 * chest_rz };
    let glute_amp = if is_female { 0.115 * seat_rz } else { 0.078 * seat_rz };
    let m_k = style.muscle.clamp(0.0, 1.0);
    let m_male = if is_female { 0.0 } else { m_k };

    let thigh_round = round("thigh_circumference")? * style.limb_slender;
    let inner_x = (0.108 * hip_rx).clamp(0.012 * s_h, 0.025 * s_h);
    let (biceps_rel, forearm_rel) = if (style.head_detail || style.muscle > 1e-6) && body.sex() == Sex::Male {
        (0.96, 0.96)
    } else {
        relaxed_arm_ratios(body.sex())
    };
    let biceps_r_raw = round("biceps_circumference_flexed")? * biceps_rel * style.limb_slender;
    let forearm_r_raw = round("forearm_circumference_flexed")? * forearm_rel * style.limb_slender;
    let wrist_r_raw = round("wrist_circumference")? * style.limb_slender;
    let palm_hw_raw = dim("hand_breadth")? * 0.5 * style.limb_slender;
    let arm0_bot = compute_arm0_underside(sk, biceps_r_raw, subdiv);

    let cr_f: D3 = [0.0, y_crotch + 0.005 * s_h, seat_rz * 0.74];
    let cr_m: D3 = [0.0, y_crotch, 0.0];
    let cr_b: D3 = [0.0, y_crotch + 0.008 * s_h, -seat_rz * 0.38];
    let th_f: D3 = [inner_x, y_crotch + 0.007 * s_h, seat_rz * 0.78];
    let th_m: D3 = [inner_x, y_crotch + 0.002 * s_h, 0.0];
    let th_b: D3 = [inner_x, y_crotch + 0.010 * s_h, -seat_rz * 0.46];
    let thigh_bone = man.bones.iter().find(|b| b.name == "thigh_l");
    let t_furrow = thigh_bone
        .and_then(|b| b.stations.iter().find(|s| s.what == "thigh").map(|s| s.t))
        .unwrap_or(0.18)
        .clamp(0.08, 0.35);
    let t_lower = thigh_bone
        .and_then(|b| b.stations.iter().find(|s| s.what == "knee (lower thigh)").map(|s| s.t))
        .unwrap_or(0.76)
        .clamp(0.62, 0.86);
    let thigh_r_raw = round("thigh_circumference")? * style.limb_slender;
    let lower_thigh_r_raw = round("lower_thigh_circumference")? * style.limb_slender;
    let calf_r_raw = round("calf_circumference")? * style.limb_slender;
    let ankle_r_raw = round("ankle_circumference")? * style.limb_slender;
    let malleoli_rx_raw = dim("bimalleolar_breadth")? * 0.5 * style.limb_slender;

    let ring_params = TorsoRingParams {
        is_female,
        s_h,
        trunk_scale: style.trunk_scale,
        subdiv,
        hip_rx,
        seat_rz,
        waist_rx,
        waist_rz,
        chest_rx,
        chest_rz,
        chest_half_depth: chest.half_depth,
        biacromial_rx,
        p_hip,
        p_waist,
        n_chest,
        nb_rx,
        nb_rz,
        neck_z,
        bust_amp,
        glute_amp,
        m_k,
        m_male,
        y_crotch,
        y_buttock_posed,
        y_chest,
        y_axilla,
        y_rows,
        hip_z: sk.hip[2],
        thigh_round,
        inner_x,
        target_waist_girth,
        arm0_bot,
    };
    let (mut tpos, row_z_off) = lay_initial_torso_rings(&ring_params);

    let hip_x_leg = fit_pelvis_chest_and_girdle(
        &mut tpos,
        &row_z_off,
        &ring_params,
        &PelvisChestFitIn {
            sk,
            foot,
            sex: body.sex(),
            skin_c,
            collar_pos: std::array::from_fn(|c| mesh.verts[collar[c]].pos),
            cr_f,
            cr_m,
            cr_b,
            th_f,
            th_m,
            th_b,
            t_furrow,
            t_lower,
            thigh_r_raw,
            lower_thigh_r_raw,
            calf_r_raw,
            ankle_r_raw,
            malleoli_rx_raw,
            y_hip_meas,
            y_acromion_girdle: y_acromion.min(y_r14 - 0.016 * s_h * style.trunk_scale),
            y_axilla_girdle: sk.trunk_y(posed_y("axilla_height")?).min(y_rows[8] - 0.010 * s_h * style.trunk_scale),
            chest_cal_rx,
            target_hip_girth,
            target_chest_girth,
        },
    );

    let l_neck = mesh.intern_loop("face.neck");
    let l_abdomen = mesh.intern_loop("torso.abdomen");
    let l_glute = mesh.intern_loop("torso.glute");
    let (trunk_low, row12_ids, arm_r0_vec, trunk_rows_vec) =
        emit_torso_quad_grid(&mut mesh, &tpos, &collar, skin_c, style.head_detail, m_k, l_neck);

    // --- 3. Crotch / Perineum Curved Anatomical Saddle -> 12-Vertex Left Thigh Loop ---
    let c_wgt = &[(BONE_HIPS, 0.72), (BONE_THIGH_L, 0.14), (BONE_THIGH_R, 0.14)];
    let c_f = mesh.push_vert(BVert::new_uv(cr_f, skin_c, c_wgt, [0.50, 0.32]));
    let c_m = mesh.push_vert(BVert::new_uv(cr_m, skin_c, c_wgt, [0.50, 0.31]));
    let c_b = mesh.push_vert(BVert::new_uv(cr_b, skin_c, c_wgt, [0.99, 0.32]));
    let t_f = mesh.push_vert(BVert::new_uv(th_f, skin_c, &[(BONE_HIPS, 0.64), (BONE_THIGH_L, 0.36)], [0.54, 0.32]));
    let t_m = mesh.push_vert(BVert::new_uv(th_m, skin_c, &[(BONE_HIPS, 0.66), (BONE_THIGH_L, 0.34)], [0.54, 0.31]));
    let t_b = mesh.push_vert(BVert::new_uv(th_b, skin_c, &[(BONE_HIPS, 0.64), (BONE_THIGH_L, 0.36)], [0.95, 0.32]));

    mesh.push_quad([trunk_low[0][1], trunk_low[0][0], c_f, t_f], l_abdomen);
    mesh.push_quad([t_f, c_f, c_m, t_m], l_abdomen);
    mesh.push_quad([t_m, c_m, c_b, t_b], l_glute);
    mesh.push_quad([trunk_low[0][10], trunk_low[0][9], t_b, c_b], l_glute);

    let leg_r0: [usize; 12] = [
        t_f, t_m, t_b,
        trunk_low[0][9], trunk_low[0][8], trunk_low[0][7], trunk_low[0][6], trunk_low[0][5], trunk_low[0][4], trunk_low[0][3], trunk_low[0][2], trunk_low[0][1],
    ];

    // --- 4. Leg Tube (12-vertex rings: hip -> knee -> ankle) + Foot & 5 Distinct Toes ---
    let (knee_ring, thigh_top) = build_leg_and_foot(
        &mut mesh,
        &mut nails,
        leg_r0,
        sk,
        foot,
        y_crotch,
        hip_x_leg,
        s_h,
        t_furrow,
        t_lower,
        subdiv,
        thigh_r_raw,
        lower_thigh_r_raw,
        calf_r_raw,
        ankle_r_raw,
        malleoli_rx_raw,
        inner_x,
        skin_c,
        style.head_detail,
    );

    // --- 5. Arm Tube (10-vert standard / 12-vert hero rings) + Palm & 5 Distinct Fingers ---
    let chest_wall_rx = tpos[7].iter().map(|p| p[0]).fold(0.0f64, f64::max);
    let hand_l = build_arm_and_hand(
        &mut mesh,
        &mut nails,
        &arm_r0_vec,
        sk,
        hand,
        subdiv,
        bideltoid_rx,
        biceps_r_raw,
        forearm_r_raw,
        wrist_r_raw,
        palm_hw_raw,
        chest_wall_rx,
        y_chest,
        y_axilla,
        s_h * style.trunk_scale,
        skin_c,
        style.head_detail,
        style.muscle,
    );

    let places = caelatura::ReliefPlaces {
        leg_r0,
        arm_r0: arm_r0_vec.clone(),
        knee: knee_ring,
        row12: row12_ids,
        r_thigh_top: thigh_r_raw,
        r_knee: 0.93 * lower_thigh_r_raw,
        r_arm_root: 1.10 * biceps_r_raw,
        r_neck: 0.5 * (nb_rz + 0.6 * chest_rz),
        y_r11: y_r13,
        y_r12: y_r14,
        trunk_low,
        thigh_top,
    };

    let trunk = truncus::TrunkCageHalf {
        rows: trunk_rows_vec,
        arm_root: arm_r0_vec,
        heights: truncus::CageHeights {
            crotch: y_crotch,
            seat: y_seat,
            navel: y_waist,
            chest: y_chest,
            armpit: y_axilla,
            s_h: s_h * style.trunk_scale,
        },
    };
    let mut zones: Vec<Option<&'static str>> = vec![Some("off-grid"); mesh.verts.len()];
    for (id, &z) in open_head.zones.iter().enumerate() {
        zones[head_vmap[id]] = z;
    }
    Ok(HalfBodyCage { mesh, nails, zones, pins, seam_y_bounds, hand_l, places, trunk })
}
