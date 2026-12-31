//! Initial 15-row ANSUR II superellipse torso cross-sections, anatomical relief contours,
//! chest-row Catmull-Clark sag compensation, and waist girth fitting.

use super::shoulder_axilla::AZ_GIRDLE;
use super::super::*;

// ESTIMATE (FORM_MEND 2.3, set by the clay pictures and the reference board): how far row 0
// rises at each column along the groin's line (1 at the outside of the hip), as a share of
// `groin_lift`, nine tenths of the way from the crotch's row to the hip's; under the
// buttock (c = 8, 9) a little below the row, and at the cleft (c = 10) above it.
pub(super) const GROIN_RISE: [f64; COLS] = [0.0, 0.18, 0.45, 0.72, 0.92, 1.0, 0.92, 0.70, -0.25, -0.20, 0.30];
// ESTIMATE (FORM_MEND 2.3, see where they are used; set by the clay pictures from behind and
// above, against the MakeHuman reference board): where the back's columns of rows 0 to 3 lie
// across, as shares of the row's half breadth, and how far each is drawn toward the ellipse.
pub(super) const BACK_X: [f64; COLS] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.90, 0.52, 0.20, 0.0];
pub(super) const BACK_ROUND: [f64; COLS] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.80, 0.55, 0.0, 0.0];

/// Measured trunk dimensions, landmark heights, and shaping amplitudes consumed by the 15-row
/// superellipse cross-section specification and initial ring synthesizer.
pub(super) struct TorsoRingParams {
    pub(super) is_female: bool,
    pub(super) s_h: f64,
    pub(super) trunk_scale: f64,
    pub(super) subdiv: u32,
    pub(super) hip_rx: f64,
    pub(super) seat_rz: f64,
    pub(super) waist_rx: f64,
    pub(super) waist_rz: f64,
    pub(super) chest_rx: f64,
    pub(super) chest_rz: f64,
    pub(super) chest_half_depth: f64,
    pub(super) biacromial_rx: f64,
    pub(super) p_hip: f64,
    pub(super) p_waist: f64,
    pub(super) n_chest: f64,
    pub(super) nb_rx: f64,
    pub(super) nb_rz: f64,
    pub(super) neck_z: f64,
    pub(super) bust_amp: f64,
    pub(super) glute_amp: f64,
    pub(super) m_k: f64,
    pub(super) m_male: f64,
    pub(super) y_crotch: f64,
    pub(super) y_buttock_posed: f64,
    pub(super) y_chest: f64,
    pub(super) y_axilla: f64,
    pub(super) y_rows: [f64; TORSO_ROWS],
    pub(super) hip_z: f64,
    pub(super) thigh_round: f64,
    pub(super) inner_x: f64,
    pub(super) target_waist_girth: f64,
    pub(super) arm0_bot: [[f64; 3]; 3],
}

impl TorsoRingParams {
    /// Returns `(rx, rz_front, rz_back, squareness, z_shift)` for torso row `r` (`0..TORSO_ROWS`).
    pub(super) fn row_spec(&self, r: usize) -> (f64, f64, f64, f64, f64) {
        let is_female = self.is_female;
        let (hip_rx, seat_rz, waist_rx, waist_rz) = (self.hip_rx, self.seat_rz, self.waist_rx, self.waist_rz);
        let (chest_rx, chest_rz, biacromial_rx) = (self.chest_rx, self.chest_rz, self.biacromial_rx);
        let (p_hip, p_waist, n_chest) = (self.p_hip, self.p_waist, self.n_chest);
        let (nb_rx, nb_rz, neck_z) = (self.nb_rx, self.nb_rz, self.neck_z);
        let (glute_amp, m_male) = (self.glute_amp, self.m_male);

        // MEASURED radii/squareness on rows 1, 4, 7; ESTIMATE proportional sagittal S-curve offsets
        // and anatomical transitions (costal arch, IMF / lower pec border, clavicular shelf).
        match r {
            0 => (hip_rx * 0.96, seat_rz * 0.91, seat_rz * 1.06, p_hip, -0.042 * seat_rz),
            1 => (hip_rx * 1.00, seat_rz * 0.98, seat_rz * 1.10 - 0.35 * glute_amp, p_hip, -0.058 * seat_rz),
            2 => (hip_rx * 1.00, seat_rz * 0.97, seat_rz * 1.06, p_hip, -0.028 * seat_rz),
            3 => (
                0.52 * hip_rx + 0.48 * waist_rx,
                0.46 * seat_rz + 0.54 * waist_rz,
                0.48 * seat_rz + 0.52 * waist_rz,
                p_waist,
                0.034 * waist_rz,
            ),
            4 => (
                waist_rx,
                waist_rz * if is_female { 1.00 } else { 1.02 },
                waist_rz * if is_female { 0.98 } else { 0.99 },
                if is_female { p_waist } else { (p_waist + 0.15).min(4.0) },
                if is_female { 0.068 } else { 0.056 } * waist_rz,
            ),
            // FORM_MEND 2.2: rows 5 and 6 carry the chest's solved breadth (`chest_rx`, the skin's)
            // down to the MEASURED waist as one outline, the wedge; their exponent goes from the
            // waist's to the chest wall's (the same, unless the chest was held to the caliper's
            // breadth and made rounder). They were laid toward the caliper's breadth and an ellipse.
            5 => {
                let wf_f = 0.60 - 0.12 * m_male;
                let wf_b = 0.56 + 0.06 * m_male;
                (
                    0.62 * waist_rx + 0.38 * chest_rx,
                    wf_f * waist_rz + (1.0 - wf_f) * chest_rz,
                    wf_b * waist_rz + (1.0 - wf_b) * chest_rz,
                    0.65 * p_waist + 0.35 * n_chest,
                    (0.052 + 0.006 * m_male) * chest_rz,
                )
            }
            6 => {
                let wf_f = if is_female { 0.46 } else { 0.34 - 0.16 * m_male };
                let wf_b = 0.26 + 0.16 * m_male;
                (
                    0.24 * waist_rx + 0.76 * chest_rx,
                    wf_f * waist_rz + (1.0 - wf_f) * chest_rz,
                    wf_b * waist_rz + (1.0 - wf_b) * chest_rz,
                    0.25 * p_waist + 0.75 * n_chest,
                    (if is_female { 0.024 } else { 0.032 + 0.036 * m_male }) * chest_rz,
                )
            }
            // Row 7 is the chest wall (`chest_rule`), set again by the solve below.
            // On muscular bodies where `truncus::stage` (`TracedTrunk`) runs up to `armpit`,
            // align the Row 7..10 sagittal Z-centerline smoothly with `TracedTrunk`'s natural
            // thoracic kyphosis (`zc ≈ -12 mm`) so the `upper_fade` handoff (`y = 1.30..1.37 m`)
            // has ZERO `+25 mm` anterior/posterior Z-step shelf while holding exact chest depth/girth!
            7 => (chest_rx, self.chest_half_depth, self.chest_half_depth, n_chest, (0.110 - 0.210 * m_male) * chest_rz),
            8 => (
                chest_rx,
                chest_rz * if is_female { 0.89 } else { 0.94 },
                chest_rz * if is_female { 1.06 } else { 1.12 },
                n_chest,
                (0.060 - 0.140 * m_male) * chest_rz,
            ),
            // Rows 9..=14: full posterior thoracic depth preserved on muscular males (Domain 1:
            // removed `-0.18..-0.30 * m_male` posterior `rz_back` flattening on rows 8–10).
            9 => (
                (biacromial_rx * if is_female { 0.94 } else { 0.96 }).max(chest_rx * 0.98),
                chest_rz * if is_female { 0.78 } else { 0.85 },
                chest_rz * if is_female { 0.98 } else { 1.06 },
                if is_female { 2.15 } else { 2.20 },
                (-0.040 * m_male) * chest_rz + neck_z * (0.14 * m_male),
            ),
            10 => (
                biacromial_rx * if is_female { 0.83 } else { 0.84 },
                chest_rz * if is_female { 0.62 } else { 0.68 },
                chest_rz * if is_female { 0.84 } else { 0.90 },
                2.1,
                (-0.018 * m_male) * chest_rz + neck_z * if is_female { 0.42 } else { 0.24 + 0.08 * m_male },
            ),
            11 => {
                let rx_sh = 0.97 * biacromial_rx;
                let rzf10 = chest_rz * if is_female { 0.58 } else { 0.68 };
                let rzb10 = chest_rz * if is_female { 0.84 } else { 0.90 };
                let wf = if is_female { 0.40 } else { 0.62 };
                (
                    0.66 * rx_sh + 0.34 * nb_rx * 1.05,
                    wf * rzf10 + (1.0 - wf) * nb_rz * 1.03,
                    0.62 * rzb10 + 0.38 * nb_rz * 1.02,
                    2.05,
                    (-0.008 * m_male) * chest_rz + neck_z * if is_female { 0.60 } else { 0.44 + 0.06 * m_male },
                )
            }
            12 => {
                let rx_sh = 0.97 * biacromial_rx;
                let rzf10 = chest_rz * if is_female { 0.58 } else { 0.68 };
                let rzb10 = chest_rz * if is_female { 0.84 } else { 0.90 };
                let wf = if is_female { 0.16 } else { 0.36 };
                (
                    0.38 * rx_sh + 0.62 * nb_rx * 1.04,
                    wf * rzf10 + (1.0 - wf) * nb_rz * 1.03,
                    0.34 * rzb10 + 0.66 * nb_rz * 1.02,
                    2.02,
                    (-0.003 * m_male) * chest_rz + neck_z * if is_female { 0.80 } else { 0.64 + 0.04 * m_male },
                )
            }
            13 => {
                let rx_sh = 0.97 * biacromial_rx;
                let rzf10 = chest_rz * if is_female { 0.56 } else { 0.68 };
                let rzb10 = chest_rz * if is_female { 0.84 } else { 0.90 };
                let wf = if is_female { 0.0 } else { 0.16 };
                (
                    0.16 * rx_sh + 0.84 * nb_rx * 1.03,
                    wf * rzf10 + (1.0 - wf) * nb_rz * if is_female { 1.00 } else { 1.02 },
                    0.14 * rzb10 + 0.86 * nb_rz * 1.02,
                    2.0,
                    neck_z * if is_female { 0.94 } else { 0.84 },
                )
            }
            _ => (
                nb_rx * 1.01,
                nb_rz * if is_female { 0.99 } else { 1.01 },
                nb_rz * 1.01,
                2.0,
                neck_z * if is_female { 0.98 } else { 0.95 },
            ),
        }
    }
}

/// Synthesizes the initial 15-row torso coordinate grid (`tpos` and `row_z_off`), applies chest
/// row 7 Catmull-Clark vertical sag compensation, and fits the measured waist girth on rows 4 & 3.
pub(super) fn lay_initial_torso_rings(
    p: &TorsoRingParams,
) -> ([[D3; COLS]; TORSO_ROWS], [f64; TORSO_ROWS]) {
    const AZ: [f64; COLS] = TORSO_AZ;
    // ESTIMATE: how far each column of row 0 is moved onto the thigh's root: fully at the side,
    // less in front (a soft groin, not a crease), little at the back's outer corner (the fold
    // under the buttock fades out toward the side) and fully under the buttock's middle.
    const ROOT_BLEND: [f64; COLS] = [0.0, 0.80, 0.70, 0.70, 0.85, 1.0, 1.0, 0.35, 0.85, 0.85, 0.0];
    // ESTIMATE (FORM_MEND 2.2, from the side: the small of the back comes in above the buttocks):
    // how far each row from the crotch to under the chest sits forward of where it was, as a
    // share of the MEASURED waist's half depth, so the back's line comes in at the waist with
    // every depth held. Compared with the MakeHuman reference board's level cuts (the back at
    // the waist about 2.6 % of stature in front of the back at the buttock; ours was 1.7 %).
    const LUMBAR_SHIFT: [f64; TORSO_ROWS] = [0.0, 0.0, 0.0, 0.05, 0.10, 0.07, 0.03, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

    let is_female = p.is_female;
    let (s_h, trunk_scale) = (p.s_h, p.trunk_scale);
    let (hip_rx, seat_rz, waist_rz, chest_rz, nb_rz) = (p.hip_rx, p.seat_rz, p.waist_rz, p.chest_rz, p.nb_rz);
    let (bust_amp, glute_amp, m_k, m_male) = (p.bust_amp, p.glute_amp, p.m_k, p.m_male);
    let y_rows = p.y_rows;

    let groin_lift = 0.9 * (y_rows[2] - y_rows[0]);
    // How much room there is between the crotch and the buttock's MEASURED height (1 at the
    // least spacing of rows 0 and 1 or more). Where the buttock is lower than that (legs short
    // for the stature), the fold under it falls to the thigh's top, so behind, row 0 stays on
    // the seat and the buttock's measured depth reaches down to where it is measured.
    let seat_room = ((p.y_buttock_posed - p.y_crotch) / (0.042 * s_h * trunk_scale)).clamp(0.0, 1.0);
    // The thigh's root, which row 0 (the leg's first ring) is laid round: from beside the midline
    // (`root_in`) out to the hip's outline, as deep as a superellipse of the MEASURED thigh girth
    // that broad (ESTIMATE: squareness 2.5, centred on the hip's joint so the buttock stands
    // behind the thigh (FORM_MEND 2.2), swollen 3 % over the ring under it so the leg narrows
    // from its root, but not in front, where the thigh's front rolls into the groin's crease
    // under it and a swollen root stood as a ridge across the front).
    let root_in = 0.55 * p.inner_x;
    let root_a = 0.5 * (hip_rx - root_in).max(0.02 * s_h);
    const ROOT_P: f64 = 2.5;
    let root_b = crate::homo::other_half_of(root_a, 2.0 * dmath::PI * p.thigh_round, ROOT_P).clamp(0.85 * root_a, 1.40 * root_a);
    let root_c = [0.5 * (hip_rx + root_in), p.hip_z + 0.0 * root_b];
    let on_root = |x: f64, z: f64| -> (f64, f64) {
        let (dx, dz) = (x - root_c[0], z - root_c[1]);
        let b = root_b;
        let pw = |v: f64| if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * ROOT_P) };
        let s = pw((dx / root_a).abs()) + pw((dz / b).abs());
        let t = if s <= 1e-12 { 1.0 } else { dmath::exp_f64(-dmath::ln_f64(s) / ROOT_P) };
        (root_c[0] + dx * t * 1.03, root_c[1] + dz * t * if dz > 0.0 { 1.0 } else { 1.03 })
    };

    let mut tpos = [[[0.0; 3]; COLS]; TORSO_ROWS];
    let mut row_z_off = [0.0; TORSO_ROWS];
    for r in 0..TORSO_ROWS {
        let (rx, rzf, rzb, sq, z_off) = p.row_spec(r);
        row_z_off[r] = z_off + LUMBAR_SHIFT[r] * waist_rz;
        let y = y_rows[r];
        for c in 0..COLS {
            // Smoothly transition column azimuths across rows 11..=13 from `AZ_GIRDLE` (row 10)
            // back to `TORSO_AZ` / `NECK_AZ` (row 14 & collar), eliminating the 22 deg quad shear.
            let az = match r {
                11 => 0.67 * AZ_GIRDLE[c] + 0.33 * AZ[c],
                12 => 0.34 * AZ_GIRDLE[c] + 0.66 * AZ[c],
                13 => 0.12 * AZ_GIRDLE[c] + 0.88 * AZ[c],
                _ => AZ[c],
            };
            let rz = if az <= 90.0 { rzf } else { rzb };
            let (mut x, mut z) = superellipse_pt(rx, rz, sq, az);
            if c == 0 || c == COLS - 1 {
                x = 0.0;
            }
            if r <= 3 && (7..=9).contains(&c) {
                // FORM_MEND 2.3: two buttocks, each a round mass, with the cleft between.
                let xt = BACK_X[c];
                let pw = |v: f64, e: f64| if v <= 1e-12 { 0.0 } else { dmath::exp_f64(dmath::ln_f64(v) * e) };
                let z_sq = pw(1.0 - pw(xt, sq), 1.0 / sq);
                let z_el = (1.0 - xt * xt).max(0.0).sqrt();
                let (xn, zn) = (xt * rx, -rz * (z_sq + (z_el - z_sq) * BACK_ROUND[c]));
                let k = if r == 3 { 0.5 } else { 1.0 };
                x += (xn - x) * k;
                z += (zn - z) * k;
            }
            z += z_off + LUMBAR_SHIFT[r] * waist_rz;
            let mut y_adj = y;
            // FORM_MEND 2.3: no level hem. Row 0 is the leg's first ring, laid round the thigh's root.
            if r <= 2 && (1..=9).contains(&c) {
                let y0 = y_rows[0] + groin_lift * GROIN_RISE[c];
                let y1 = y_rows[1].max(y0 + 0.45 * (y_rows[1] - y_rows[0]));
                y_adj = match r {
                    0 => y0,
                    1 => y1,
                    _ => y_rows[2].max(y1 + 0.45 * (y_rows[2] - y_rows[1])),
                };
                if r == 0 {
                    let (xr, zr) = on_root(x, z);
                    let blend = ROOT_BLEND[c] * if c >= 7 { seat_room } else { 1.0 };
                    x += (xr - x) * blend;
                    z += (zr - z) * blend;
                }
            }
            if r == 0 && c == 10 {
                y_adj += groin_lift * GROIN_RISE[c];
                z += 0.60 * glute_amp + 0.20 * seat_rz;
            }
            if r == 10 {
                if (3..=8).contains(&c) {
                    let bell = dmath::sin_cos_deg(az).0.max(0.0);
                    y_adj -= 0.011 * s_h * trunk_scale * bell * bell;
                }
                let cage_clav = 1.0 - 0.25 * m_k;
                if c == 0 {
                    z -= 0.028 * chest_rz * cage_clav;
                    y_adj -= 0.003 * s_h * trunk_scale * cage_clav;
                } else if (1..=3).contains(&c) {
                    let clav = if is_female { 0.024 } else { 0.034 } * chest_rz * cage_clav;
                    z += clav * if c == 2 { 1.0 } else { 0.72 };
                }
            }
            if r == 12 || r == 13 {
                let scm_k = (if r == 12 { 0.75 } else { 1.0 }) * (1.0 - 0.25 * m_k);
                if c == 0 {
                    z -= 0.024 * nb_rz * scm_k;
                } else if c == 1 || c == 2 {
                    z += (if is_female { 0.024 } else { 0.032 }) * nb_rz * scm_k * if c == 1 { 1.0 } else { 0.65 };
                }
            }
            if r == 7 && is_female && (1..=3).contains(&c) {
                let bell = if c == 2 { 1.0 } else { 0.62 };
                y_adj -= 0.85 * bust_amp * bell;
            } else if r == 7 && !is_female && (1..=3).contains(&c) {
                let drop = match c {
                    1 => 0.003,
                    2 => 0.004,
                    _ => 0.000,
                };
                y_adj -= drop * s_h * trunk_scale;
            } else if r == 8 && c == 10 {
                z += (if is_female { 0.050 } else { 0.070 }) * chest_rz;
            } else if r == 9 && c == 10 {
                z += (if is_female { 0.044 } else { 0.042 }) * chest_rz;
            } else if r == 8 && is_female && (1..=3).contains(&c) {
                z -= 0.10 * chest_rz * if c == 2 { 1.0 } else { 0.75 };
            } else if r == 6 && is_female && (1..=3).contains(&c) {
                let bell = if c == 2 { 1.0 } else { 0.72 };
                z -= 0.14 * chest_rz * bell;
            } else if r == 6 && !is_female && (1..=3).contains(&c) {
                let keep = 1.0 - 0.25 * m_male;
                match c {
                    1 => {
                        y_adj += 0.009 * s_h * trunk_scale * keep;
                        z -= 0.026 * chest_rz * keep;
                    }
                    2 => {
                        y_adj += 0.002 * s_h * trunk_scale * keep;
                        z -= 0.038 * chest_rz * keep;
                    }
                    _ => {
                        y_adj += 0.016 * s_h * trunk_scale * keep;
                        z -= 0.018 * chest_rz * keep;
                    }
                }
            } else if r == 6 && c == 10 {
                z += (if is_female { 0.060 } else { 0.085 }) * chest_rz * (1.0 - 0.15 * m_k);
            } else if r == 5 && c == 10 {
                z += (if is_female { 0.065 } else { 0.085 }) * waist_rz * (1.0 - 0.15 * m_k);
            } else if r == 4 && c >= 8 {
                let lord = if is_female { 0.082 * waist_rz } else { 0.052 * waist_rz };
                z += lord * if c == 10 { 1.28 } else { 0.90 };
            } else if r == 4 && !is_female && c <= 2 {
                z -= if c == 0 { 0.025 } else { 0.008 } * waist_rz;
            } else if r == 3 && c == 10 {
                z += (if is_female { 0.060 } else { 0.052 }) * waist_rz;
            } else if r == 2 && (7..=9).contains(&c) {
                z -= 0.42 * glute_amp * [0.0, 1.0, 0.6][c - 7];
            } else if r == 2 && c == 10 {
                z += 0.38 * glute_amp + 0.10 * seat_rz;
            } else if r == 1 && (7..=9).contains(&c) {
                z -= glute_amp * [0.1, 1.0, 0.75][c - 7];
            } else if r == 1 && c == 10 {
                z += 0.55 * glute_amp + 0.20 * seat_rz;
            }
            tpos[r][c] = [x, y_adj, z];
        }
    }

    // Vertical Catmull-Clark sag compensation on chest row 7 when `subdiv > 0` so the subdivided
    // chest ring sits squarely at `y = y_chest` instead of sagging toward lower IMF row 6.
    if p.subdiv > 0 {
        let max_lift = 0.42 * (p.y_axilla - p.y_chest).max(0.0);
        for c in 0..COLS {
            let y_top = match c {
                4 => 0.5 * (tpos[8][4][1] + p.arm0_bot[0][1]),
                5 => p.arm0_bot[1][1],
                6 => 0.5 * (tpos[8][6][1] + p.arm0_bot[2][1]),
                _ => tpos[8][c][1],
            };
            let y_want = tpos[7][c][1];
            let y_ctrl = (y_want - 0.125 * tpos[6][c][1] - 0.125 * y_top) / 0.75;
            tpos[7][c][1] = y_ctrl.clamp(y_want - 0.015 * s_h, y_want + max_lift);
        }
    }

    // 1) The waist's girth (MEASURED), fitted on row 4 as subdivided between rows 3 and 5, row 3
    // moved by a third of its factor.
    let scale_row = |row: &mut [D3; COLS], z_mid: f64, k: f64| {
        for pt in row.iter_mut() {
            pt[0] *= k;
            pt[2] = z_mid + (pt[2] - z_mid) * k;
        }
    };
    for _ in 0..3 {
        let got = torso_ring_girth(&tpos[3], &tpos[4], &tpos[5], p.subdiv);
        if got > 1e-6 {
            let k = (p.target_waist_girth / got).clamp(0.94, 1.14);
            scale_row(&mut tpos[4], row_z_off[4], k);
            scale_row(&mut tpos[3], row_z_off[3], 1.0 + 0.35 * (k - 1.0));
        }
    }

    (tpos, row_z_off)
}
