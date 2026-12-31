//! Standard (`15 × 11`) and Hero (`17 × 14`) torso quad-mesh grid emission, skinning weights,
//! and neck-collar weld.

use super::ring_strips::torso_grid_loop;
use super::torso_rings::GROIN_RISE;
use super::super::*;

/// `(trunk_low_rows_0..2, neck_base_row_ids, arm_r0_ids, trunk_rows)` emitted by [`emit_torso_quad_grid`].
pub(super) type TorsoGridOut = ([[usize; COLS]; 3], [usize; COLS], Vec<usize>, Vec<Vec<usize>>);

fn torso_vert_weights(r: usize, c: usize, m_k: f64) -> Vec<(u8, f64)> {
    let on_armhole = (7..=10).contains(&r) && (4..=6).contains(&c);
    let near_armhole_side = (7..=10).contains(&r) && (c == 3 || c == 7);
    match r {
        0 => {
            if (2..=8).contains(&c) {
                vec![(BONE_HIPS, 0.48), (BONE_THIGH_L, 0.52)]
            } else if c == 1 || c == 9 {
                vec![(BONE_HIPS, 0.60), (BONE_THIGH_L, 0.40)]
            } else {
                vec![(BONE_HIPS, 0.72), (BONE_THIGH_L, 0.14), (BONE_THIGH_R, 0.14)]
            }
        }
        1 => {
            if (2..=8).contains(&c) {
                vec![(BONE_HIPS, 0.73), (BONE_THIGH_L, 0.27)]
            } else if c == 1 || c == 9 {
                vec![(BONE_HIPS, 0.80), (BONE_THIGH_L, 0.20)]
            } else {
                vec![(BONE_HIPS, 0.88), (BONE_THIGH_L, 0.06), (BONE_THIGH_R, 0.06)]
            }
        }
        2 => vec![(BONE_HIPS, 0.94), (BONE_SPINE, 0.06)],
        3 => vec![(BONE_HIPS, 0.65), (BONE_SPINE, 0.35)],
        4 => vec![(BONE_HIPS, 0.25), (BONE_SPINE, 0.75)],
        5 => vec![(BONE_HIPS, 0.12), (BONE_SPINE, 0.72), (BONE_CHEST, 0.16)],
        6 => {
            if (4..=6).contains(&c) {
                vec![(BONE_SPINE, 0.29), (BONE_CHEST, 0.58), (BONE_UPPERARM_L, 0.13)]
            } else if c == 7 {
                // Posterior axillary fold (latissimus dorsi): mild upper-arm falloff under row 7 col 7.
                vec![(BONE_SPINE, 0.35), (BONE_CHEST, 0.63), (BONE_UPPERARM_L, 0.02)]
            } else {
                vec![(BONE_SPINE, 0.36), (BONE_CHEST, 0.64)]
            }
        }
        7 => {
            if on_armhole {
                let u = if c == 4 || c == 5 { 0.28 + 0.08 * m_k } else { 0.24 + 0.12 * m_k };
                vec![(BONE_CHEST, 1.0 - u), (BONE_UPPERARM_L, u)]
            } else if near_armhole_side {
                vec![(BONE_SPINE, 0.08), (BONE_CHEST, 0.80), (BONE_UPPERARM_L, 0.12)]
            } else if c == 8 {
                vec![(BONE_SPINE, 0.12), (BONE_CHEST, 0.84), (BONE_UPPERARM_L, 0.04)]
            } else {
                vec![(BONE_SPINE, 0.12), (BONE_CHEST, 0.88)]
            }
        }
        8..=10 => {
            if on_armhole {
                let u = if c == 4 || c == 5 { 0.46 + 0.02 * m_k } else { 0.40 + 0.08 * m_k };
                vec![(BONE_CHEST, 1.0 - u), (BONE_UPPERARM_L, u)]
            } else if c == 3 {
                vec![(BONE_CHEST, 0.78), (BONE_UPPERARM_L, 0.22)]
            } else if near_armhole_side {
                vec![(BONE_CHEST, 0.80), (BONE_UPPERARM_L, 0.20)]
            } else if c == 2 || c == 8 {
                vec![(BONE_CHEST, 0.94), (BONE_UPPERARM_L, 0.06)]
            } else {
                vec![(BONE_CHEST, 1.0)]
            }
        }
        11 => {
            if c == 4 || c == 5 {
                vec![(BONE_CHEST, 0.64), (BONE_NECK, 0.08), (BONE_UPPERARM_L, 0.28)]
            } else if c == 6 {
                vec![(BONE_CHEST, 0.68), (BONE_NECK, 0.08), (BONE_UPPERARM_L, 0.24)]
            } else if c == 3 || c == 7 {
                vec![(BONE_CHEST, 0.84), (BONE_NECK, 0.08), (BONE_UPPERARM_L, 0.08)]
            } else {
                vec![(BONE_CHEST, 0.92), (BONE_NECK, 0.08)]
            }
        }
        12 => {
            if (4..=6).contains(&c) {
                vec![(BONE_CHEST, 0.72), (BONE_NECK, 0.18), (BONE_UPPERARM_L, 0.10)]
            } else {
                vec![(BONE_CHEST, 0.82), (BONE_NECK, 0.18)]
            }
        }
        13 => vec![(BONE_CHEST, 0.68), (BONE_NECK, 0.32)],
        _ => vec![(BONE_CHEST, 0.50), (BONE_NECK, 0.50)],
    }
}

fn row0_groin_weights(c: usize, m_k: f64) -> Vec<(u8, f64)> {
    if (1..=9).contains(&c) && GROIN_RISE[c] > 0.0 {
        let w_thigh = if c == 1 || c == 9 { 0.40 } else { 0.52 } - 0.14 * GROIN_RISE[c];
        vec![(BONE_HIPS, 1.0 - w_thigh), (BONE_THIGH_L, w_thigh)]
    } else {
        torso_vert_weights(0, c, m_k)
    }
}

/// Emits the solved `+X` half-torso quad grid onto `mesh` and welds its top row to `collar`.
pub(super) fn emit_torso_quad_grid(
    mesh: &mut BodyQuadMesh,
    tpos: &[[D3; COLS]; TORSO_ROWS],
    collar: &[usize; COLS],
    skin_c: Rgba,
    head_detail: bool,
    m_k: f64,
    l_neck: u16,
) -> TorsoGridOut {
    const AZ: [f64; COLS] = TORSO_AZ;
    // Torso UVs: u ∈ [0.50, 0.99] (seamless front midline u = 0.50, posterior midline seam u = 0.99),
    // v ∈ [0.34, 0.66] flowing seamlessly into head collar at v = 0.68.
    let torso_uv = |r: usize, c: usize| -> [f64; 2] {
        [
            0.50 + 0.49 * (AZ[c] / 180.0),
            0.34 + 0.32 * (r as f64 / (TORSO_ROWS - 1) as f64),
        ]
    };

    if !head_detail {
        // Standard crowd/game LOD (`HALF_BODY_OWN_QUADS = 671` preserved bit-exact!).
        let mut tgid = [[usize::MAX; COLS]; TORSO_ROWS];
        for r in 0..TORSO_ROWS {
            for c in 0..COLS {
                if c == 5 && (r == 8 || r == 9) {
                    continue;
                }
                let wgt = if r == 0 { row0_groin_weights(c, m_k) } else { torso_vert_weights(r, c, m_k) };
                tgid[r][c] = mesh.push_vert(BVert::new_uv(tpos[r][c], skin_c, &wgt, torso_uv(r, c)));
            }
        }
        let in_armhole = |c: usize, r: usize| (4..6).contains(&c) && (7..10).contains(&r);
        for r in 0..(TORSO_ROWS - 1) {
            for c in 0..(COLS - 1) {
                if in_armhole(c, r) {
                    continue;
                }
                let lp = mesh.intern_loop(torso_grid_loop(r, c));
                mesh.push_quad([tgid[r][c], tgid[r][c + 1], tgid[r + 1][c + 1], tgid[r + 1][c]], lp);
            }
        }
        for c in 0..(COLS - 1) {
            mesh.push_quad([tgid[TORSO_ROWS - 1][c], tgid[TORSO_ROWS - 1][c + 1], collar[c + 1], collar[c]], l_neck);
        }
        let arm_r0 = vec![
            tgid[7][4], tgid[7][5], tgid[7][6],
            tgid[8][6], tgid[9][6], tgid[10][6],
            tgid[10][5], tgid[10][4],
            tgid[9][4], tgid[8][4],
        ];
        let trunk_rows: Vec<Vec<usize>> = (0..=7).map(|r| tgid[r].to_vec()).collect();
        return ([tgid[0], tgid[1], tgid[2]], tgid[TORSO_ROWS - 1], arm_r0, trunk_rows);
    }

    // Domain 1 Hero Torso Cage (`17 rows × 14 half-columns`, 26 verts/ring across rows 3..=13,
    // 3×3 armhole -> 12-vert `arm_r0`, dedicated quad loops for infrapectoral shelf, deltopectoral
    // groove, costal arch, rectus intersections, scapular spine, and latissimus border).
    const HERO_COLS: usize = 14;
    const COL_U_HERO: [f64; HERO_COLS] = [
        0.0, 0.72, 1.50, 2.32, 3.16, 4.00, 4.6666666667, 5.3333333333, 6.00, 6.90, 7.82, 8.72, 9.45, 10.0,
    ];
    const HERO_ROW_MAP: [(usize, usize, f64); 17] = [
        (0, 0, 0.0),   // 0: pelvis/crotch (11 cols)
        (1, 1, 0.0),   // 1: seat (11 cols)
        (2, 2, 0.0),   // 2: hip (11 cols)
        (3, 3, 0.0),   // 3: iliac crest / lower ab (14 cols)
        (4, 4, 0.0),   // 4: waist / omphalion (14 cols)
        (4, 5, 0.78),  // 5: mid-upper rectus intersection (14 cols)
        (5, 6, 0.54),  // 6: costal arch & latissimus border (14 cols)
        (6, 6, 0.0),   // 7: infrapectoral sulcus `body.pec_sulcus` (14 cols)
        (6, 7, 0.50),  // 8: curved lower pectoral shelf (14 cols)
        (7, 7, 0.0),   // 9: chest apex / armhole floor (14 cols)
        (8, 8, 0.0),   // 10: axilla / scapular spine (14 cols)
        (9, 9, 0.0),   // 11: shoulder / upper pec (14 cols)
        (10, 10, 0.0), // 12: acromion / clavicle / armhole top (14 cols)
        (11, 11, 0.0), // 13: lower trapezius (14 cols)
        (12, 12, 0.0), // 14: mid trapezius (11 cols)
        (13, 13, 0.0), // 15: upper trapezius / SCM (11 cols)
        (14, 14, 0.0), // 16: neck base -> collar (11 cols)
    ];
    let sample_row_11 = |row: &[D3; COLS], u: f64| -> D3 {
        let u = u.clamp(0.0, (COLS - 1) as f64);
        let i = (dmath::floor_f64(u) as usize).min(COLS - 2);
        let t = u - i as f64;
        if t <= 1e-12 {
            return row[i];
        }
        if (1.0 - t) <= 1e-12 {
            return row[i + 1];
        }
        let pt = |idx: isize| -> D3 {
            if idx < 0 {
                let p = row[1];
                [-p[0], p[1], p[2]]
            } else if idx >= COLS as isize {
                let p = row[COLS - 2];
                [-p[0], p[1], p[2]]
            } else {
                row[idx as usize]
            }
        };
        let (p0, p1, p2, p3) = (pt(i as isize - 1), pt(i as isize), pt(i as isize + 1), pt(i as isize + 2));
        let t2 = t * t;
        let t3 = t2 * t;
        let mut out = [0.0; 3];
        for k in 0..3 {
            out[k] = 0.5
                * ((2.0 * p1[k])
                    + (-p0[k] + p2[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3);
        }
        out
    };
    let sample_wgt = |r0: usize, r1: usize, rt: f64, u: f64| -> Vec<(u8, f64)> {
        let u = u.clamp(0.0, (COLS - 1) as f64);
        let c0 = (dmath::floor_f64(u) as usize).min(COLS - 2);
        let c1 = c0 + 1;
        let ct = u - c0 as f64;
        let mut acc = [0.0f64; BONE_COUNT];
        let mut add_w = |r: usize, c: usize, factor: f64| {
            if factor <= 1e-12 {
                return;
            }
            for &(b, w) in &torso_vert_weights(r, c, m_k) {
                acc[b as usize] += w * factor;
            }
        };
        add_w(r0, c0, (1.0 - rt) * (1.0 - ct));
        add_w(r0, c1, (1.0 - rt) * ct);
        add_w(r1, c0, rt * (1.0 - ct));
        add_w(r1, c1, rt * ct);
        acc.iter().enumerate().filter(|&(_, &w)| w > 1e-9).map(|(b, &w)| (b as u8, w)).collect()
    };
    let hero_uv = |s_f: f64, u: f64| -> [f64; 2] {
        let u = u.clamp(0.0, (COLS - 1) as f64);
        let c0 = (dmath::floor_f64(u) as usize).min(COLS - 2);
        let ct = u - c0 as f64;
        let az = AZ[c0] + ct * (AZ[c0 + 1] - AZ[c0]);
        [0.50 + 0.49 * (az / 180.0), 0.34 + 0.32 * (s_f / (TORSO_ROWS - 1) as f64)]
    };

    let mut hrows: Vec<Vec<usize>> = Vec::with_capacity(17);
    for (hr, &(r0, r1, rt)) in HERO_ROW_MAP.iter().enumerate() {
        let s_f = r0 as f64 + rt * (r1 as f64 - r0 as f64);
        if hr <= 2 || hr >= 14 {
            let mut row = Vec::with_capacity(COLS);
            for (c, &tp) in tpos[r0].iter().enumerate() {
                let wgt = if hr == 0 { row0_groin_weights(c, m_k) } else { torso_vert_weights(r0, c, m_k) };
                row.push(mesh.push_vert(BVert::new_uv(tp, skin_c, &wgt, torso_uv(r0, c))));
            }
            hrows.push(row);
        } else {
            let mut row = vec![usize::MAX; HERO_COLS];
            for (c, &u) in COL_U_HERO.iter().enumerate() {
                if (hr == 10 || hr == 11) && (c == 6 || c == 7) {
                    continue;
                }
                let mut pos = if rt <= 1e-12 {
                    sample_row_11(&tpos[r0], u)
                } else {
                    lerp3(sample_row_11(&tpos[r0], u), sample_row_11(&tpos[r1], u), rt)
                };
                if c == 0 || c == HERO_COLS - 1 {
                    pos[0] = 0.0;
                }
                let wgt = sample_wgt(r0, r1, rt, u);
                row[c] = mesh.push_vert(BVert::new_uv(pos, skin_c, &wgt, hero_uv(s_f, u)));
            }
            hrows.push(row);
        }
    }

    let blend_vert = |mesh: &mut BodyQuadMesh, ids: &[usize], ws: &[f64], midline: bool| -> usize {
        let mut pos = [0.0; 3];
        let mut w = [0.0f64; BONE_COUNT];
        let mut col = [0.0f32; 4];
        let mut uv = [0.0; 2];
        for (&id, &wt) in ids.iter().zip(ws) {
            let v = &mesh.verts[id];
            for k in 0..3 { pos[k] += v.pos[k] * wt; }
            for k in 0..BONE_COUNT { w[k] += v.weights[k] * wt; }
            for k in 0..4 { col[k] += v.color[k] * wt as f32; }
            uv[0] += v.uv[0] * wt;
            uv[1] += v.uv[1] * wt;
        }
        if midline {
            pos[0] = 0.0;
        }
        mesh.push_vert(BVert { pos, color: col, weights: w, uv, on_midline: midline })
    };

    for hr in 0..2 {
        for c in 0..(COLS - 1) {
            let lp = mesh.intern_loop(torso_grid_loop(hr, c));
            mesh.push_quad([hrows[hr][c], hrows[hr][c + 1], hrows[hr + 1][c + 1], hrows[hr + 1][c]], lp);
        }
    }
    // Row 2 (11 cols) -> Row 3 (14 cols): pure-quad `1 -> 3` lateral split + `1 -> 2` back-midline diamond.
    {
        let (b, t) = (&hrows[2], &hrows[3]);
        for c in 0..4 {
            let lp = mesh.intern_loop("torso.abdomen");
            mesh.push_quad([b[c], b[c + 1], t[c + 1], t[c]], lp);
        }
        {
            let lp = mesh.intern_loop("torso.abdomen");
            let q1 = blend_vert(mesh, &[b[4], b[5], t[5]], &[0.35, 0.15, 0.50], false);
            let q2 = blend_vert(mesh, &[b[4], b[5], t[6]], &[0.15, 0.35, 0.50], false);
            mesh.push_quad([b[4], b[5], q2, q1], lp);
            mesh.push_quad([b[4], q1, t[5], t[4]], lp);
            mesh.push_quad([q1, q2, t[6], t[5]], lp);
            mesh.push_quad([q2, b[5], t[7], t[6]], lp);
        }
        for c in 5..9 {
            let lp = mesh.intern_loop(if c <= 5 { "torso.abdomen" } else { "torso.glute" });
            let tc = c + 2;
            mesh.push_quad([b[c], b[c + 1], t[tc + 1], t[tc]], lp);
        }
        {
            let lp = mesh.intern_loop("torso.glute");
            let m = blend_vert(mesh, &[b[10], t[13]], &[0.50, 0.50], true);
            let q = blend_vert(mesh, &[b[9], b[10], t[12], t[13]], &[0.25, 0.20, 0.35, 0.20], false);
            mesh.push_quad([b[9], b[10], m, q], lp);
            mesh.push_quad([b[9], q, t[12], t[11]], lp);
            mesh.push_quad([q, m, t[13], t[12]], lp);
        }
    }
    let hero_loop = |hr: usize, c: usize| -> &'static str {
        if (7..=10).contains(&hr) && c == 0 {
            return "body.sternal_valley";
        }
        if hr == 7 && (1..=4).contains(&c) {
            return "body.pec_sulcus";
        }
        if (9..=11).contains(&hr) && c == 4 {
            return "body.deltopectoral";
        }
        if (3..=10).contains(&hr) && c == 12 {
            return "body.spinal_furrow";
        }
        match hr {
            12 => if (5..=7).contains(&c) { "torso.deltoid" } else { "torso.trapezius" },
            9..=11 => if c < 5 { "torso.pectoral" } else { "torso.scapula" },
            7..=8 => if c <= 5 { "torso.pectoral" } else { "torso.latissimus" },
            5..=6 => if c <= 5 { "torso.abdomen" } else { "torso.latissimus" },
            _ => if c <= 6 { "torso.abdomen" } else { "torso.lumbar" },
        }
    };
    for hr in 3..13 {
        for c in 0..(HERO_COLS - 1) {
            if (9..12).contains(&hr) && (5..8).contains(&c) {
                continue;
            }
            let lp = mesh.intern_loop(hero_loop(hr, c));
            mesh.push_quad([hrows[hr][c], hrows[hr][c + 1], hrows[hr + 1][c + 1], hrows[hr + 1][c]], lp);
        }
    }
    // Row 13 (14 cols) -> Row 14 (11 cols): strictly inside `torso.trapezius`.
    {
        let (b, t) = (&hrows[13], &hrows[14]);
        let lp = mesh.intern_loop("torso.trapezius");
        for c in 0..4 {
            mesh.push_quad([b[c], b[c + 1], t[c + 1], t[c]], lp);
        }
        {
            let q1 = blend_vert(mesh, &[b[5], t[4], t[5]], &[0.50, 0.35, 0.15], false);
            let q2 = blend_vert(mesh, &[b[6], t[4], t[5]], &[0.50, 0.15, 0.35], false);
            mesh.push_quad([b[4], b[5], q1, t[4]], lp);
            mesh.push_quad([b[5], b[6], q2, q1], lp);
            mesh.push_quad([b[6], b[7], t[5], q2], lp);
            mesh.push_quad([t[4], q1, q2, t[5]], lp);
        }
        for c in 5..9 {
            let bc = c + 2;
            mesh.push_quad([b[bc], b[bc + 1], t[c + 1], t[c]], lp);
        }
        {
            let m = blend_vert(mesh, &[b[13], t[10]], &[0.50, 0.50], true);
            let q = blend_vert(mesh, &[b[12], b[13], t[9], t[10]], &[0.35, 0.20, 0.25, 0.20], false);
            mesh.push_quad([b[11], b[12], q, t[9]], lp);
            mesh.push_quad([b[12], b[13], m, q], lp);
            mesh.push_quad([t[9], q, m, t[10]], lp);
        }
    }
    for hr in 14..16 {
        let lp = mesh.intern_loop("torso.trapezius");
        for c in 0..(COLS - 1) {
            mesh.push_quad([hrows[hr][c], hrows[hr][c + 1], hrows[hr + 1][c + 1], hrows[hr + 1][c]], lp);
        }
    }
    for c in 0..(COLS - 1) {
        mesh.push_quad([hrows[16][c], hrows[16][c + 1], collar[c + 1], collar[c]], l_neck);
    }

    let arm_r0 = vec![
        hrows[9][5], hrows[9][6], hrows[9][7], hrows[9][8],
        hrows[10][8], hrows[11][8], hrows[12][8],
        hrows[12][7], hrows[12][6], hrows[12][5],
        hrows[11][5], hrows[10][5],
    ];
    let trunk_rows: Vec<Vec<usize>> = (0..=9).map(|hr| hrows[hr].clone()).collect();
    let low: [[usize; COLS]; 3] = [
        std::array::from_fn(|c| hrows[0][c]),
        std::array::from_fn(|c| hrows[1][c]),
        std::array::from_fn(|c| hrows[2][c]),
    ];
    let r12: [usize; COLS] = std::array::from_fn(|c| hrows[16][c]);
    (low, r12, arm_r0, trunk_rows)
}
