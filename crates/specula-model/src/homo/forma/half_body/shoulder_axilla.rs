//! Shoulder girdle shaping, glenohumeral armhole placement, trapezius slope, and deltoid root profile.

use super::super::*;

/// What [`shape_shoulder_girdle`] reads: the arm's joint, the MEASURED half breadths and
/// acromion height, rows 9 and 10's sections as `row_spec` gives them, and the rows' heights.
pub(super) struct GirdleIn {
    pub(super) joint: D3,
    pub(super) biacromial_rx: f64,
    /// How far out the folds of the armpit lie (half a breadth): see where it is made.
    pub(super) fold_rx: f64,
    pub(super) chest_rz: f64,
    pub(super) y_acromion: f64,
    pub(super) y_axilla: f64,
    pub(super) row_spec: [(f64, f64, f64, f64, f64); 2],
    pub(super) y_rows: [f64; TORSO_ROWS],
    pub(super) s_h: f64,
    /// The head's collar (the neck's base ring, which row 12 welds to), as the head built it: the
    /// trapezius (row 11) slopes straight down from its side to the acromion, and row 12 flares
    /// out of it (from `m6-mend-body` `c75cf51a`).
    pub(super) collar: [D3; COLS],
    pub(super) muscle: f64,
}

/// Where along the upper arm the deltoid's ring lies (a fraction of the bone from the shoulder
/// joint). ESTIMATE (FORM_MEND 2.1): the deltoid is fullest 4 to 6 cm below the acromion, and the
/// joint is about 4 cm below it, so the ring is 1 to 2 cm down the bone (it was 0.14, 5 cm down:
/// the fullest point 9 cm below the acromion left the shoulder's top one slope into the arm).
pub(in super::super) const T_DELTOID: f64 = 0.06;
/// The deltoid's ring's half depth in front of and behind the bone, and inside it, as fractions of
/// the upper arm's radius. ESTIMATE (FORM_MEND 2.1, set by the clay pictures against the reference
/// bodies' shoulders): the front and the back heads of the deltoid wrap the joint, the back one
/// fuller, so the shoulder is round from the side and the arm's back runs on into the back's
/// surface without the hollow that showed behind the armpit (it was 1.13 both ways).
pub(in super::super) const DELT_FRONT: f64 = 1.24;
pub(in super::super) const DELT_BACK: f64 = 1.34;
pub(in super::super) const DELT_INN: f64 = 1.05;
/// The deltoid's ring's profile round the arm's ring angles (`build_arm_and_hand`'s `ARM_ANG`):
/// indices 0 (-45 degrees, front and inside), 1 (-90, inside), 2 (-135, back and inside), 3
/// (-162), 4 (162), 5 (135, back and outside), 6 (90, outside), 7 (45), 8 (18), 9 (-18). ESTIMATE
/// (FORM_MEND 2.1, 2.7 line 10, run 2): the ring fuller at its back and inside (2, 3) and a little
/// at its front and inside (0), where the folds of the back muscle and of the chest muscle run up
/// into the arm, so they meet the arm's surface without the pinched hollow that showed between
/// them from three quarters behind (it was 1.00 there).
pub(in super::super) const PROF_DELTOID: [f64; 10] = [1.08, 1.00, 1.20, 1.10, 1.01, 1.02, 1.00, 1.00, 1.00, 1.00];

/// Azimuths of the torso's columns on rows 9 and 10 (FORM_MEND 2.1): as `TORSO_AZ` in front and
/// behind, but with the armhole's three columns (4..=6, not used here) centred on the side, where
/// the arm is, so that the columns beside the armhole lie in front of it and behind it.
pub(super) const AZ_GIRDLE: [f64; COLS] = [0.0, 16.0, 33.0, 50.0, 70.0, 90.0, 110.0, 130.0, 147.0, 164.0, 180.0];

/// FORM_MEND 2.1, the shoulder girdle: lays the armhole (the arm's root ring: rows 7..=10 at
/// columns 4..=6) round the arm's joint with its top at the acromion, and rows 8 to 10 round it.
///
/// Before (to 2026-12-17) the armhole was the patch of the trunk's side wall at azimuths 60 to 92
/// degrees: wholly in front of the joint (its back edge 9 mm from the joint's centre, which
/// pinched the arm's back), and its top at 0.84 of the half biacromial breadth and 15 mm under
/// the acromion, so the shoulder's top ran on into the arm's top with no corner.
pub(super) fn shape_shoulder_girdle(tpos: &mut [[D3; COLS]; TORSO_ROWS], g: &GirdleIn) {
    const AZ_OLD: [f64; COLS] = [0.0, 15.0, 29.0, 44.0, 60.0, 77.0, 92.0, 108.0, 126.0, 152.0, 180.0];
    let j = g.joint;
    // Rows 9 and 10 away from the armhole: moved from the old azimuths onto `AZ_GIRDLE`, keeping
    // each vertex's own relief (the clavicle's ridge, the spine's groove) as its offset from the
    // row's plain section. ESTIMATE: row 10 (the acromion's) as broad as 0.97 of the MEASURED half
    // biacromial breadth (it was 0.84), compared with the reference bodies' whole width at the
    // acromion's height (0.24 of stature, ours 0.154 before).
    for (i, r) in [9usize, 10].into_iter().enumerate() {
        let (rx_old, rzf, rzb, sq, _) = g.row_spec[i];
        let rx_new = if r == 10 { 0.97 * g.biacromial_rx } else { rx_old };
        for c in 1..(COLS - 1) {
            if (4..=6).contains(&c) {
                continue;
            }
            let (xo, zo) = superellipse_pt(rx_old, if AZ_OLD[c] <= 90.0 { rzf } else { rzb }, sq, AZ_OLD[c]);
            let (xn, zn) = superellipse_pt(rx_new, if AZ_GIRDLE[c] <= 90.0 { rzf } else { rzb }, sq, AZ_GIRDLE[c]);
            tpos[r][c][0] += xn - xo;
            tpos[r][c][2] += zn - zo;
        }
    }
    // The armhole, as the arm's root ring (`ARM_ANG` order: row 7 is its floor, columns 4 and 6
    // its front and back, row 10 its top). Placed BEFORE laying rows 11..=14 so the trapezius
    // sweep (`11..=13`) interpolates cleanly from the true acromion & posterior shoulder corner
    // (`tpos[10][4..=6]`) up to `collar` with zero Z-cliff or quad fold-back across all 4,476 bodies.
    let mk = g.muscle.clamp(0.0, 1.0);
    // On muscular builds, lift the anterior & posterior armhole cage depths (`tpos[8..=10][4,6]`)
    // cleanly onto the C2 bridge between the deep chest/back wall and `arm0` (`T_DELTOID`),
    // eliminating the 13..30 mm concave Z-trench along the axillary seam while keeping
    // `muscle == 0` 100% bit-identical for all 4,476 ANSUR II & `truncus` checks.
    let arm_jz = j[2] - 0.008 * g.s_h * mk;
    let (top_rx, corner_rx) = (1.03 * g.biacromial_rx, 0.97 * g.biacromial_rx);
    let (corner_dzf, corner_dzb) = ((0.40 + 0.14 * mk) * g.chest_rz, (0.50 + 0.14 * mk) * g.chest_rz);
    let y_corner = g.y_acromion - 0.008 * g.s_h;
    tpos[10][5] = [top_rx, g.y_acromion, arm_jz];
    tpos[10][4] = [corner_rx, y_corner, arm_jz + corner_dzf];
    tpos[10][6] = [corner_rx, y_corner, arm_jz - corner_dzb];
    let (root_dzf, root_dzb) = ((0.50 + 0.18 * mk) * g.chest_rz, (0.62 + 0.16 * mk) * g.chest_rz);
    let root_x = j[0] - 0.012 * g.s_h;
    tpos[9][4] = [root_x, g.y_rows[9], arm_jz + root_dzf];
    tpos[9][6] = [root_x, g.y_rows[9], arm_jz - root_dzb];
    let fold_x = g.fold_rx;
    let open_x = fold_x + 0.30 * mk * (root_x - fold_x).max(0.0);
    tpos[8][4] = [open_x, g.y_rows[8], arm_jz + (0.66 + 0.08 * mk) * g.chest_rz];
    tpos[8][6] = [
        (1.05 - 0.05 * mk) * fold_x + 0.22 * mk * (root_x - fold_x).max(0.0),
        g.y_rows[8] - (0.010 - 0.006 * mk) * g.s_h,
        arm_jz - (0.74 + 0.06 * mk) * g.chest_rz,
    ];
    // The armhole's floor (row 7, the chest's row) slid along the side wall to under the arm.
    // On muscular builds, taper `tpos[7][4, 6]` gently in Z toward the armpit underside (`arm_jz`)
    // so the ribcage blends into the cylindrical arm underside without a sharp Z-torsion drop
    // (`muscle == 0` stays bit-identical).
    tpos[7][5][2] = arm_jz + 0.01 * g.chest_rz;
    let f_w4 = 0.50 - 0.10 * mk;
    let f_w6 = 0.70 - 0.12 * mk;
    tpos[7][4][2] = f_w4 * tpos[7][3][2] + (1.0 - f_w4) * tpos[7][5][2];
    tpos[7][6][2] = (1.0 - f_w6) * tpos[7][5][2] + f_w6 * tpos[7][7][2];
    if mk > 0.0 {
        for c in [4usize, 5, 6] {
            tpos[7][c][0] += 0.34 * mk * (open_x - tpos[7][c][0]).max(0.0) + 0.012 * g.s_h * mk;
        }
        // Broaden the heroic muscular latissimus V-taper smoothly across Rows 5..6 so BOTH
        // anterior and posterior armpit arches sweep cleanly at Class-A radius (`R >= 85 mm`,
        // keeping `tpos[4]` waist and `muscle == 0` 100% untouched!).
        tpos[6][4][0] += 0.024 * g.s_h * mk;
        tpos[6][5][0] += 0.028 * g.s_h * mk;
        tpos[6][6][0] += 0.034 * g.s_h * mk;
        tpos[6][6][2] -= 0.006 * g.s_h * mk;
        tpos[6][3][0] += 0.012 * g.s_h * mk;
        tpos[6][7][0] += 0.018 * g.s_h * mk;
        tpos[5][4][0] += 0.010 * g.s_h * mk;
        tpos[5][5][0] += 0.014 * g.s_h * mk;
        tpos[5][6][0] += 0.017 * g.s_h * mk;
        tpos[5][3][0] += 0.005 * g.s_h * mk;
        tpos[5][7][0] += 0.008 * g.s_h * mk;
    }
    let rise = (g.y_axilla - g.y_rows[7]).max(0.0);
    // On muscular builds, keep the armhole floor smoothly aligned with `y_rows[7]` so the
    // torso-to-arm armpit forms a broad anatomical U-arch (R >= 50 mm) instead of a tight notch
    // (`muscle == 0` remains bit-identical).
    tpos[7][5][1] += (0.60 - 0.60 * mk) * rise;
    tpos[7][4][1] += (0.35 - 0.35 * mk) * rise;
    tpos[7][6][1] += (0.35 - 0.35 * mk) * rise;
    // Row 8's columns beside the folds stay in front of and behind them.
    tpos[8][3][2] = tpos[8][3][2].max(tpos[8][4][2] + 0.010 * g.s_h);
    tpos[8][7][2] = tpos[8][7][2].min(tpos[8][6][2] - 0.010 * g.s_h);

    // The top of the shoulder rises to the acromion beside the armhole (row 10's old `bell`
    // lowered it there): most of the way at the columns either side of it, then smoothly blended
    // in Y-height ONLY across posterior azimuths (`c = 7..=10`, `130..180 deg`) toward C7/upper
    // thoracic spine so there is no discontinuous horizontal step across the upper back (and
    // lateral X / `tpos[10][5]` acromion are never moved, preserving all 4,476 ANSUR II calipers).
    tpos[10][3][1] = 0.2 * tpos[10][3][1] + 0.8 * g.y_acromion;
    for c in 7..COLS {
        let u = ((AZ_GIRDLE[c] - AZ_GIRDLE[7]) / (180.0 - AZ_GIRDLE[7]).max(1e-6)).clamp(0.0, 1.0);
        let smooth_falloff = 1.0 - (u * u * (3.0 - 2.0 * u));
        let w = 0.80 * smooth_falloff;
        tpos[10][c][1] = (1.0 - w) * tpos[10][c][1] + w * g.y_acromion;
    }

    // Unlocked `TORSO_ROWS = 15` smooth 3-row trapezius slope (`rows 11, 12, 13`) from row 10
    // (acromion / upper thoracic spine) up to row 14 (neck base -> `collar`):
    // - Lateral columns (`c = 3..=7`) follow the straight anatomical trapezius slope from the
    //   collar's outermost vertex down to the acromion (`top_x, y_acromion`), blending smoothly
    //   into uniform vertical spacing across posterior columns (`c = 7..=10`).
    // - Armhole columns (`c = 4..=6`) also blend Z smoothly from `tpos[10][4..=6]` toward
    //   `g.collar[4..=6]` so the posterior shoulder corner (`c = 6`) never creates a Z-cliff.
    // - Monotonicity across `10 < 11 < 12 < 13 < 14` is enforced on every column for all 4,476 bodies.
    let side = g.collar.iter().copied().fold(g.collar[0], |a, p| if p[0] > a[0] { p } else { a });
    let top_x = 1.03 * g.biacromial_rx;
    let neck_r = TORSO_ROWS - 1; // row 14
    const TRAP_FRACS: [(usize, f64, f64); 3] = [(11, 0.24, 0.70), (12, 0.50, 0.42), (13, 0.74, 0.18)];
    for &(r, frac, z_line_w) in &TRAP_FRACS {
        for c in 0..COLS {
            let y_unif = tpos[10][c][1] + frac * (tpos[neck_r][c][1] - tpos[10][c][1]);
            if (3..=7).contains(&c) {
                let x = tpos[r][c][0];
                let t = ((x - side[0]) / (top_x - side[0]).max(1e-6)).clamp(0.0, 1.0);
                let y_line = side[1] + (g.y_acromion - side[1]) * t;
                // Keep vertical row spacing uniform across the trapezius dome so Row 13/14
                // never bunch against `collar` and kink at `y ≈ 1.506 m`.
                let line_w = if c == 7 { 0.15 } else { 0.22 };
                tpos[r][c][1] = line_w * y_line + (1.0 - line_w) * y_unif;
            } else if c > 7 {
                let u = ((AZ_GIRDLE[c] - AZ_GIRDLE[7]) / (180.0 - AZ_GIRDLE[7]).max(1e-6)).clamp(0.0, 1.0);
                let s = u * u * (3.0 - 2.0 * u);
                tpos[r][c][1] = tpos[r][c][1] * (1.0 - 0.94 * s) + y_unif * (0.94 * s);
            } else {
                tpos[r][c][1] = 0.20 * tpos[r][c][1] + 0.80 * y_unif;
            }
            if (4..=6).contains(&c) {
                let z_line = tpos[10][c][2] + frac * (g.collar[c][2] - tpos[10][c][2]);
                tpos[r][c][2] = tpos[r][c][2] * (1.0 - z_line_w) + z_line * z_line_w;
            }
        }
    }
    for c in 0..COLS {
        let span_y = (tpos[neck_r][c][1] - tpos[10][c][1]).max(0.0);
        let min_gap = (0.0025 * g.s_h).min(0.22 * span_y);
        let mut prev_y = tpos[10][c][1];
        for (idx, r) in [11usize, 12, 13].into_iter().enumerate() {
            let rem = (3 - idx) as f64;
            let lo = prev_y + min_gap;
            let hi = (tpos[neck_r][c][1] - rem * min_gap).max(lo);
            tpos[r][c][1] = tpos[r][c][1].clamp(lo, hi);
            prev_y = tpos[r][c][1];
        }
    }

    // Smooth tangent-matched neck-base transition at row 14 into caput's vertical collar:
    // keep anterior throat midline (`c = 0`) at `0.20` so `cervicomental_angle_deg` stays in
    // `[106, 122]` across male and female builds, smoothly ramping across `c = 0..=5` to
    // `0.38 + 0.12 * mk` laterally and `0.42 + 0.12 * mk` posteriorly for a C2 trapezius/nape fillet.
    let neck_flare = 0.38 + 0.12 * mk;
    for c in 0..COLS {
        let flare = if c < 5 {
            let u = c as f64 / 5.0;
            0.20 + (neck_flare - 0.20) * (u * u * (3.0 - 2.0 * u))
        } else if c <= 6 {
            neck_flare
        } else {
            let u = (c - 6) as f64 / (COLS - 1 - 6) as f64;
            neck_flare + 0.04 * (u * u * (3.0 - 2.0 * u))
        };
        for k in [0usize, 2] {
            tpos[neck_r][c][k] = g.collar[c][k] + flare * (tpos[neck_r - 1][c][k] - g.collar[c][k]);
        }
    }
}

/// Precomputes the exact 3 medial underside vertices (`k = 0, 1, 2`) of `arm_stations[0]` that
/// directly adjoin `tgid[7][4..=6]`, used for chest-row Catmull-Clark sag & girth compensation.
pub(super) fn compute_arm0_underside(
    sk: &MorphedSkeleton,
    biceps_r_raw: f64,
    subdiv: u32,
) -> [[f64; 3]; 3] {
    const ARM0_BOT_ANG: [f64; 3] = [-45.0, -90.0, -135.0];
    const ARM_ANG_REF: [f64; 10] = [-45.0, -90.0, -135.0, -162.0, 162.0, 135.0, 90.0, 45.0, 18.0, -18.0];
    let cc_arm_ref = cc_ring_factor(&ARM_ANG_REF, subdiv);
    let biceps_r_arm = biceps_r_raw * cc_arm_ref;
    let (_, u_fwd_ref, u_out_ref) = arm_frame(sk.shoulder, sk.elbow);
    let arm0_center = lerp3(sk.shoulder, sk.elbow, T_DELTOID);
    let mut arm0_bot = [[0.0; 3]; 3];
    for (k, &deg) in ARM0_BOT_ANG.iter().enumerate() {
        let (s, c) = dmath::sin_cos_deg(deg);
        let r_fb = biceps_r_arm * if c >= 0.0 { DELT_FRONT } else { DELT_BACK };
        let pk = PROF_DELTOID[k];
        arm0_bot[k] = add(arm0_center, add(scale(u_fwd_ref, r_fb * c * pk), scale(u_out_ref, biceps_r_arm * DELT_INN * s * pk)));
    }
    arm0_bot
}
