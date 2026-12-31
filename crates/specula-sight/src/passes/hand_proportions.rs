//! S7-4 pose-invariant 5-digit hand proportions, hand-local palm ratio & web-gap evaluator.
//!
//! Evaluates a single posed hand vertex/skeleton snapshot pose-invariantly across ALL 5 digits:
//! - `palm_len = ||middle_1 - hand||`
//! - Finger lengths as sum of phalanx bone lengths (100% curl/rotation invariant), with distal
//!   skinned vertex projection fallback when `||tail - head|| <= 1e-4` (imported GLTF rigs).
//! - `thumb_free_len` from `thumb_2` (MCP) to tip + `cmc_free_protrusion` outside the palm hull.
//! - Hand-local orthonormal frame `(X_radial, Y_distal, Z_dorsal)` flipping `Z_dorsal` by hand
//!   side (`l`: `cross(X_radial, Y_distal)`, `r`: `cross(Y_distal, X_radial)`) for
//!   `palm_thick / palm_width in [0.27, 0.39]`.
//! - Taper & length cascade (`middle > ring ~= index > pinky`) across all 5 digits.
//! - `inter_finger_web_gap_mm >= 1.2` on rest/open hands (info-only on gripped hands).
//!
//! Strictly deterministic (`specula_core::dmath`, `BTreeMap`, `#![forbid(unsafe_code)]`).

use core::f32::consts::PI;
use std::collections::BTreeMap;

use specula_core::{dmath, Json};
use specula_model::math3;

use crate::anatomical_frame::REF_PALM_LEN_M;
use crate::diagnostic::{sort_hotspots, MeasureSpace, ResponseMode, SightHotspot};
use crate::passes::taper_profile::{analyze_rigged_chain_taper, TaperBounds, TaperProfileReport};

/// Posed 3D hand geometry and skeleton arrays for single-pass [`audit_hand_proportions`].
pub struct HandProportionsInput<'a> {
    pub label: &'a str,
    pub positions: &'a [[f32; 3]],
    pub indices: &'a [u32],
    pub skin_joints: &'a [[u16; 4]],
    pub skin_weights: &'a [[f32; 4]],
    pub bone_names: &'a [String],
    pub bone_heads: &'a [[f32; 3]],
    pub bone_tails: &'a [[f32; 3]],
}

/// Gate thresholds and options for [`audit_hand_proportions`].
#[derive(Clone, Debug)]
pub struct HandProportionsConfig {
    pub side: String,
    pub is_gripped: bool,
    pub slice_count: usize,
    pub r_bound_m: f32,
    pub min_palm_thick_ratio: f32,
    pub max_palm_thick_ratio: f32,
    pub min_middle_to_palm: f32,
    pub max_middle_to_palm: f32,
    pub max_cmc_outside_mm: f32,
    pub max_cmc_protrusion_ratio: f32,
    pub min_web_gap_mm: f32,
    pub check_digit_taper: bool,
}

impl Default for HandProportionsConfig {
    fn default() -> Self {
        Self {
            side: "l".into(),
            is_gripped: false,
            slice_count: 12,
            r_bound_m: 0.022,
            min_palm_thick_ratio: 0.27,
            max_palm_thick_ratio: 0.39,
            min_middle_to_palm: 0.74,
            max_middle_to_palm: 1.05,
            max_cmc_outside_mm: 4.0,
            max_cmc_protrusion_ratio: 0.42,
            min_web_gap_mm: 1.2,
            check_digit_taper: true,
        }
    }
}

/// Per-digit pose-invariant length, curl, and taper summary.
#[derive(Clone, Debug)]
pub struct DigitProportionMetric {
    pub digit: String,
    pub length_mm: f32,
    pub total_chain_mm: f32,
    pub used_skinned_tip_fallback: bool,
    pub curl_deg: f32,
    pub taper: TaperProfileReport,
}

impl DigitProportionMetric {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("digit", Json::from(self.digit.as_str())),
            ("length_mm", Json::from(rn(self.length_mm, 100.0))),
            ("total_chain_mm", Json::from(rn(self.total_chain_mm, 100.0))),
            ("used_skinned_tip_fallback", Json::from(self.used_skinned_tip_fallback)),
            ("curl_deg", Json::from(rn(self.curl_deg, 100.0))),
            ("taper", self.taper.to_json()),
        ])
    }
}

/// Complete single-pass 5-digit hand proportions, palm ratio, and web-gap report.
#[derive(Clone, Debug)]
pub struct HandProportionsReport {
    pub space: MeasureSpace,
    pub label: String,
    pub side: String,
    pub is_gripped: bool,
    pub palm_len_mm: f32,
    pub palm_width_mm: f32,
    pub palm_thick_mm: f32,
    pub palm_thick_to_width: f32,
    pub frame_x_radial: [f32; 3],
    pub frame_y_distal: [f32; 3],
    pub frame_z_dorsal: [f32; 3],
    pub middle_to_palm_ratio: f32,
    pub thumb_free_len_mm: f32,
    pub cmc_outside_palm_mm: f32,
    pub cmc_free_protrusion_mm: f32,
    pub index_to_ring_ratio: f32,
    pub length_cascade_ok: bool,
    pub inter_finger_web_gap_mm: f32,
    pub web_pair_gaps_mm: [f32; 3],
    pub digits: Vec<DigitProportionMetric>,
    pub hotspots: Vec<SightHotspot>,
    pub passed: bool,
    pub failures: Vec<String>,
}

impl HandProportionsReport {
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("space", Json::from(self.space.as_str())),
            ("label", Json::from(self.label.as_str())),
            ("side", Json::from(self.side.as_str())),
            ("is_gripped", Json::from(self.is_gripped)),
            ("palm_len_mm", Json::from(rn(self.palm_len_mm, 100.0))),
            ("palm_width_mm", Json::from(rn(self.palm_width_mm, 100.0))),
            ("palm_thick_mm", Json::from(rn(self.palm_thick_mm, 100.0))),
            ("palm_thick_to_width", Json::from(rn(self.palm_thick_to_width, 1000.0))),
            ("frame_x_radial", Json::arr(self.frame_x_radial.map(|v| Json::from(rn(v, 10000.0))))),
            ("frame_y_distal", Json::arr(self.frame_y_distal.map(|v| Json::from(rn(v, 10000.0))))),
            ("frame_z_dorsal", Json::arr(self.frame_z_dorsal.map(|v| Json::from(rn(v, 10000.0))))),
            ("middle_to_palm_ratio", Json::from(rn(self.middle_to_palm_ratio, 1000.0))),
            ("thumb_free_len_mm", Json::from(rn(self.thumb_free_len_mm, 100.0))),
            ("cmc_outside_palm_mm", Json::from(rn(self.cmc_outside_palm_mm, 100.0))),
            ("cmc_free_protrusion_mm", Json::from(rn(self.cmc_free_protrusion_mm, 100.0))),
            ("index_to_ring_ratio", Json::from(rn(self.index_to_ring_ratio, 1000.0))),
            ("length_cascade_ok", Json::from(self.length_cascade_ok)),
            ("inter_finger_web_gap_mm", Json::from(rn(self.inter_finger_web_gap_mm, 100.0))),
            ("web_pair_gaps_mm", Json::arr(self.web_pair_gaps_mm.map(|v| Json::from(rn(v, 100.0))))),
            ("digits", Json::arr(self.digits.iter().map(DigitProportionMetric::to_json))),
            ("hotspots", Json::arr(self.hotspots.iter().map(SightHotspot::to_json))),
            ("passed", Json::from(self.passed)),
            ("failures", Json::arr(self.failures.iter().map(|s| Json::from(s.as_str())))),
        ])
    }
}

struct DigitChain {
    name: &'static str,
    ids: [u16; 3],
    heads: [[f32; 3]; 3],
    tip: [f32; 3],
    used_fallback: bool,
    seg_lens: [f32; 3],
    curl_deg: f32,
}

/// Evaluates all 5 digits, palm proportions, thumb CMC protrusion, and inter-finger web gap
/// in one pose-invariant pass.
pub fn audit_hand_proportions(
    inp: &HandProportionsInput<'_>,
    cfg: &HandProportionsConfig,
) -> HandProportionsReport {
    let side = if cfg.side.eq_ignore_ascii_case("r") || cfg.side.eq_ignore_ascii_case("right") { "r" } else { "l" };
    if ![
        cfg.r_bound_m, cfg.min_palm_thick_ratio, cfg.max_palm_thick_ratio, cfg.min_middle_to_palm,
        cfg.max_middle_to_palm, cfg.max_cmc_outside_mm, cfg.max_cmc_protrusion_ratio, cfg.min_web_gap_mm,
    ].iter().all(|v| v.is_finite()) {
        return fail_empty(inp.label, side, cfg.is_gripped, "non_finite_config_threshold");
    }
    if inp.positions.is_empty() || inp.bone_names.len() != inp.bone_heads.len() || inp.bone_names.is_empty() {
        return fail_empty(inp.label, side, cfg.is_gripped, "invalid_or_empty_hand_input");
    }
    let name_map: BTreeMap<&str, usize> = inp.bone_names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let find_bone = |cands: &[String]| -> Option<(u16, [f32; 3])> {
        cands.iter().find_map(|c| {
            let &idx = name_map.get(c.as_str())?;
            let h = *inp.bone_heads.get(idx)?;
            (idx <= u16::MAX as usize && is_finite3(h)).then_some((idx as u16, h))
        })
    };
    let Some((hand_id, hand_p)) = find_bone(&[format!("hand_{side}"), format!("wrist_{side}")]) else {
        return fail_empty(inp.label, side, cfg.is_gripped, &format!("missing hand_{side} bone"));
    };
    let mid_hint_len = find_bone(&[format!("middle_1_{side}"), format!("finger_middle_1_{side}")])
        .map_or(0.10, |(_, mp)| math3::length(math3::sub(mp, hand_p)).max(1e-3));

    let defs: [(&'static str, [&str; 3]); 5] = [
        ("thumb", ["thumb", "thumb", "thumb"]),
        ("index", ["index", "finger_index", "index"]),
        ("middle", ["middle", "finger_middle", "middle"]),
        ("ring", ["ring", "finger_ring", "ring"]),
        ("pinky", ["pinky", "little", "finger_pinky"]),
    ];
    let mut chains: Vec<DigitChain> = Vec::with_capacity(5);
    for (label, pf) in defs {
        let mut ids = [0u16; 3];
        let mut heads = [[0.0f32; 3]; 3];
        let mut ok = true;
        for seg in 0..3usize {
            let k = seg + 1;
            let cands = [format!("{}_{k}_{side}", pf[0]), format!("{}_{k}_{side}", pf[1]), format!("{}_{k}_{side}", pf[2])];
            if let Some((bid, hp)) = find_bone(&cands) { ids[seg] = bid; heads[seg] = hp; } else { ok = false; break; }
        }
        if !ok { return fail_empty(inp.label, side, cfg.is_gripped, &format!("missing {label} bones on side '{side}'")); }
        let (tip, used_fallback) = resolve_distal_tip(inp, ids[2], heads[1], heads[2], mid_hint_len);
        let seg_lens = [
            math3::length(math3::sub(heads[1], heads[0])),
            math3::length(math3::sub(heads[2], heads[1])),
            math3::length(math3::sub(tip, heads[2])),
        ];
        if !seg_lens.iter().all(|v| v.is_finite()) {
            return fail_empty(inp.label, side, cfg.is_gripped, &format!("non_finite_{label}_bone_length"));
        }
        let curl_deg = bend_deg(heads[0], heads[1], heads[2]) + bend_deg(heads[1], heads[2], tip);
        chains.push(DigitChain { name: label, ids, heads, tip, used_fallback, seg_lens, curl_deg });
    }

    let (thumb, index, middle, ring, pinky) = (&chains[0], &chains[1], &chains[2], &chains[3], &chains[4]);
    let palm_vec = math3::sub(middle.heads[0], hand_p);
    let palm_len_m = math3::length(palm_vec);
    if !palm_len_m.is_finite() || palm_len_m <= 1e-5 {
        return fail_empty(inp.label, side, cfg.is_gripped, "degenerate_zero_palm_length");
    }
    let s_palm = (palm_len_m / REF_PALM_LEN_M).max(1e-3);
    let eff_r_bound_m = if (cfg.r_bound_m - 0.022).abs() <= 1e-6 { 0.022 * s_palm } else { cfg.r_bound_m };
    let eff_max_cmc_mm = cfg.max_cmc_outside_mm * s_palm;
    let eff_min_web_mm = cfg.min_web_gap_mm * s_palm;
    let y_distal = math3::scale(palm_vec, 1.0 / palm_len_m);
    let rad_raw = math3::sub(index.heads[0], pinky.heads[0]);
    let rad_orth = math3::sub(rad_raw, math3::scale(y_distal, math3::dot(rad_raw, y_distal)));
    let rad_len = math3::length(rad_orth);
    if !rad_len.is_finite() || rad_len <= 1e-5 {
        return fail_empty(inp.label, side, cfg.is_gripped, "degenerate_palm_radial_axis");
    }
    let x_radial = math3::scale(rad_orth, 1.0 / rad_len);
    // Frame-relative dorsal orientation: default from side chirality, then auto-orient against
    // anatomical palmar thumb CMC offset (`dot(thumb_1 - hand, z_dorsal) < 0`) so X-mirrored hands
    // keep true +dorsal even if bone side suffixes were not renamed.
    let z_raw = if side == "r" { math3::cross(y_distal, x_radial) } else { math3::cross(x_radial, y_distal) };
    let mut z_dorsal = math3::normalize(z_raw);
    let thumb_palmar_dot = math3::dot(math3::sub(thumb.heads[0], hand_p), z_dorsal);
    if thumb_palmar_dot > palm_len_m * 0.005 {
        z_dorsal = math3::scale(z_dorsal, -1.0);
    }

    let digit_all_ids: Vec<u16> = chains.iter().flat_map(|c| c.ids).collect();
    let (palm_w_m, palm_t_m, palm_radial_edge_x) = measure_palm_extents(
        inp, hand_id, hand_p, palm_len_m, &digit_all_ids,
        x_radial, y_distal, z_dorsal, index.heads[0], pinky.heads[0],
    );
    let (palm_len_mm, palm_width_mm, palm_thick_mm) = (palm_len_m * 1000.0, palm_w_m * 1000.0, palm_t_m * 1000.0);
    let palm_thick_to_width = palm_thick_mm / palm_width_mm.max(1e-4);

    let thumb_free_len_mm = (thumb.seg_lens[1] + thumb.seg_lens[2]) * 1000.0;
    let x_cmc = math3::dot(math3::sub(thumb.heads[0], hand_p), x_radial);
    let x_mcp = math3::dot(math3::sub(thumb.heads[1], hand_p), x_radial);
    let cmc_outside_palm_mm = (x_cmc - palm_radial_edge_x).max(0.0) * 1000.0;
    let cmc_free_protrusion_mm = (x_mcp - palm_radial_edge_x).max(0.0) * 1000.0;

    let mut digits = Vec::with_capacity(5);
    let mut failures = Vec::new();
    let mut hotspots = Vec::new();
    for ch in &chains {
        let total_mm = (ch.seg_lens[0] + ch.seg_lens[1] + ch.seg_lens[2]) * 1000.0;
        let len_mm = if ch.name == "thumb" { thumb_free_len_mm } else { total_mm };
        let (taper_ids, axis_pts, bounds): (Vec<u16>, Vec<[f32; 3]>, TaperBounds) = if ch.name == "thumb" {
            let b = TaperBounds { min_taper_ratio: 1.15, max_taper_ratio: 1.65, ..Default::default() };
            (vec![ch.ids[0], ch.ids[1], ch.ids[2]], vec![ch.heads[1], ch.heads[2], ch.tip], b)
        } else {
            (ch.ids.to_vec(), vec![ch.heads[0], ch.heads[1], ch.heads[2], ch.tip], TaperBounds::default())
        };
        let taper = analyze_rigged_chain_taper(
            &format!("{}::{}_{side}", inp.label, ch.name),
            inp.positions, inp.indices, inp.skin_joints, inp.skin_weights,
            &taper_ids, &axis_pts, cfg.slice_count, eff_r_bound_m, &bounds,
        );
        if cfg.check_digit_taper && !taper.passed {
            failures.push(format!("{}_{side} taper failed: {}", ch.name, taper.failures.join("; ")));
            let delta = (taper.proximal_to_distal_taper_ratio - bounds.max_taper_ratio)
                .max(bounds.min_taper_ratio - taper.proximal_to_distal_taper_ratio)
                .max(taper.bulbous_tip_ratio - bounds.max_bulbous_tip_ratio);
            hotspots.push(SightHotspot::new("digit_taper", delta, "ratio", ch.heads[2], format!("{}_{side}", ch.name)));
        }
        digits.push(DigitProportionMetric {
            digit: ch.name.into(), length_mm: len_mm, total_chain_mm: total_mm,
            used_skinned_tip_fallback: ch.used_fallback, curl_deg: ch.curl_deg, taper,
        });
    }

    let (idx_l, mid_l, rng_l, pnk_l) = (digits[1].length_mm, digits[2].length_mm, digits[3].length_mm, digits[4].length_mm);
    let middle_to_palm_ratio = mid_l / palm_len_mm.max(1e-4);
    let index_to_ring_ratio = idx_l / rng_l.max(1e-4);
    let length_cascade_ok = mid_l > idx_l && mid_l > rng_l && idx_l > pnk_l && rng_l > pnk_l
        && (0.88..=1.12).contains(&index_to_ring_ratio) && thumb_free_len_mm < mid_l;

    let web_hits = [
        measure_adjacent_web_gap(inp, index, middle),
        measure_adjacent_web_gap(inp, middle, ring),
        measure_adjacent_web_gap(inp, ring, pinky),
    ];
    let web_pair_gaps_mm = [web_hits[0].0, web_hits[1].0, web_hits[2].0];
    let (mut best_web_i, mut inter_finger_web_gap_mm) = (0usize, f32::INFINITY);
    for (i, &(g, _, _)) in web_hits.iter().enumerate() {
        if g < inter_finger_web_gap_mm { inter_finger_web_gap_mm = g; best_web_i = i; }
    }
    let inter_finger_web_gap_mm = if inter_finger_web_gap_mm.is_finite() { inter_finger_web_gap_mm } else { 0.0 };

    if !(cfg.min_palm_thick_ratio..=cfg.max_palm_thick_ratio).contains(&palm_thick_to_width) {
        failures.push(format!("palm_thick_to_width {palm_thick_to_width:.3} outside [{:.2}, {:.2}]", cfg.min_palm_thick_ratio, cfg.max_palm_thick_ratio));
        let d = if palm_thick_to_width > cfg.max_palm_thick_ratio { palm_thick_to_width - cfg.max_palm_thick_ratio } else { palm_thick_to_width - cfg.min_palm_thick_ratio };
        hotspots.push(SightHotspot::new("palm_thick_ratio", d, "ratio", math3::lerp(hand_p, middle.heads[0], 0.5), format!("hand_{side}")));
    }
    if !(cfg.min_middle_to_palm..=cfg.max_middle_to_palm).contains(&middle_to_palm_ratio) {
        failures.push(format!("middle_to_palm_ratio {middle_to_palm_ratio:.3} outside [{:.2}, {:.2}]", cfg.min_middle_to_palm, cfg.max_middle_to_palm));
        let d = if middle_to_palm_ratio > cfg.max_middle_to_palm { middle_to_palm_ratio - cfg.max_middle_to_palm } else { middle_to_palm_ratio - cfg.min_middle_to_palm };
        hotspots.push(SightHotspot::new("middle_to_palm", d, "ratio", middle.tip, format!("middle_{side}")));
    }
    if !length_cascade_ok {
        failures.push(format!("digit length cascade failed (mid={mid_l:.1}, rng={rng_l:.1}, idx={idx_l:.1}, pnk={pnk_l:.1}, th_free={thumb_free_len_mm:.1})"));
        hotspots.push(SightHotspot::new("digit_cascade", (idx_l - mid_l).max(rng_l - mid_l).max(pnk_l - idx_l), "mm", middle.tip, format!("hand_{side}")));
    }
    if cmc_outside_palm_mm > eff_max_cmc_mm {
        failures.push(format!("cmc_outside_palm_mm {cmc_outside_palm_mm:.2} > {eff_max_cmc_mm:.2}"));
        hotspots.push(SightHotspot::new("cmc_outside_palm", cmc_outside_palm_mm - eff_max_cmc_mm, "mm", thumb.heads[0], format!("thumb_{side}")));
    }
    if cmc_free_protrusion_mm > palm_width_mm * cfg.max_cmc_protrusion_ratio {
        failures.push(format!("cmc_free_protrusion_mm {cmc_free_protrusion_mm:.2} > {:.2}", palm_width_mm * cfg.max_cmc_protrusion_ratio));
        hotspots.push(SightHotspot::new("cmc_protrusion", cmc_free_protrusion_mm - palm_width_mm * cfg.max_cmc_protrusion_ratio, "mm", thumb.heads[1], format!("thumb_{side}")));
    }
    if !cfg.is_gripped && inter_finger_web_gap_mm < eff_min_web_mm {
        failures.push(format!("inter_finger_web_gap_mm {inter_finger_web_gap_mm:.2} < {eff_min_web_mm:.2}"));
        let (gap, wpos, wverts) = &web_hits[best_web_i];
        hotspots.push(
            SightHotspot::new("web_gap", gap - eff_min_web_mm, "mm", *wpos, format!("hand_{side}"))
                .with_verts(wverts.clone()),
        );
    }
    sort_hotspots(&mut hotspots, ResponseMode::Full.hotspot_cap());

    HandProportionsReport {
        space: MeasureSpace::Posed,
        label: inp.label.into(), side: side.into(), is_gripped: cfg.is_gripped,
        palm_len_mm, palm_width_mm, palm_thick_mm, palm_thick_to_width,
        frame_x_radial: x_radial, frame_y_distal: y_distal, frame_z_dorsal: z_dorsal,
        middle_to_palm_ratio, thumb_free_len_mm, cmc_outside_palm_mm, cmc_free_protrusion_mm,
        index_to_ring_ratio, length_cascade_ok, inter_finger_web_gap_mm, web_pair_gaps_mm,
        digits, hotspots, passed: failures.is_empty(), failures,
    }
}

fn resolve_distal_tip(inp: &HandProportionsInput<'_>, b3: u16, h2: [f32; 3], h3: [f32; 3], palm_len_m: f32) -> ([f32; 3], bool) {
    let min_bone = (palm_len_m * 0.001).max(1e-5);
    if let Some(&tail) = inp.bone_tails.get(usize::from(b3)) {
        if is_finite3(tail) && math3::length(math3::sub(tail, h3)) > min_bone {
            return (tail, false);
        }
    }
    let max_reach = (palm_len_m * 0.55).max(1e-3);
    let min_reach = palm_len_m * 0.025;
    let max_perp = (palm_len_m * 0.28).max(1e-3);
    let mut dist_pts = Vec::new();
    let (mut acc, mut n) = ([0.0f64; 3], 0usize);
    for (vi, &p) in inp.positions.iter().enumerate() {
        if !is_finite3(p) || vert_weight_sum(inp.skin_joints, inp.skin_weights, vi, &[b3]) < 0.35 { continue; }
        let d = math3::sub(p, h3);
        let len = math3::length(d);
        if len > max_reach { continue; }
        dist_pts.push(p);
        if len > min_reach {
            acc[0] += f64::from(d[0]); acc[1] += f64::from(d[1]); acc[2] += f64::from(d[2]); n += 1;
        }
    }
    // Derive the true posed distal bone axis from skinned distal-phalanx vertices so DIP curl stays invariant.
    let dir = if n >= 3 {
        let mean = [(acc[0] / n as f64) as f32, (acc[1] / n as f64) as f32, (acc[2] / n as f64) as f32];
        let u = math3::normalize(mean);
        if math3::length(u) >= 0.5 { u } else { math3::normalize(math3::sub(h3, h2)) }
    } else {
        math3::normalize(math3::sub(h3, h2))
    };
    if math3::length(dir) < 0.5 { return (h3, true); }
    let mut max_proj = 0.0f32;
    for p in dist_pts {
        let d = math3::sub(p, h3);
        let proj = math3::dot(d, dir);
        let perp = math3::length(math3::sub(d, math3::scale(dir, proj)));
        if proj > max_proj && perp <= max_perp { max_proj = proj; }
    }
    (math3::add(h3, math3::scale(dir, max_proj.max(0.0))), true)
}

#[allow(clippy::too_many_arguments)]
fn measure_palm_extents(
    inp: &HandProportionsInput<'_>, hand_id: u16, hand_p: [f32; 3], palm_len_m: f32,
    digit_ids: &[u16], x_rad: [f32; 3], y_dist: [f32; 3], z_dor: [f32; 3],
    idx_mcp: [f32; 3], pnk_mcp: [f32; 3],
) -> (f32, f32, f32) {
    let x_pnk = math3::dot(math3::sub(pnk_mcp, hand_p), x_rad);
    let x_idx = math3::dot(math3::sub(idx_mcp, hand_p), x_rad);
    let x_pad = ((x_idx - x_pnk).abs() * 0.20).max(palm_len_m * 0.10);
    let (mut xs, mut zs, mut zs_all) = (Vec::new(), Vec::new(), Vec::new());
    for (vi, &p) in inp.positions.iter().enumerate() {
        if !is_finite3(p) { continue; }
        let wh = vert_weight_sum(inp.skin_joints, inp.skin_weights, vi, &[hand_id]);
        let wd = vert_weight_sum(inp.skin_joints, inp.skin_weights, vi, digit_ids);
        if wh < 0.45 || wd > 0.45 { continue; }
        let rel = math3::sub(p, hand_p);
        let (xl, yl, zl) = (math3::dot(rel, x_rad), math3::dot(rel, y_dist), math3::dot(rel, z_dor));
        if yl >= 0.32 * palm_len_m && yl <= 0.90 * palm_len_m { xs.push(xl); }
        if yl >= 0.25 * palm_len_m && yl <= 0.85 * palm_len_m {
            zs_all.push(zl);
            if xl >= x_pnk - x_pad && xl <= x_idx + x_pad { zs.push(zl); }
        }
    }
    xs.sort_by(f32::total_cmp);
    let z_src = if zs.len() >= 4 { &mut zs } else { &mut zs_all };
    z_src.sort_by(f32::total_cmp);
    let (width_m, radial_edge) = if xs.len() >= 4 {
        let (lo, hi) = (xs[0], xs[xs.len() - 1]);
        ((hi - lo).max(1e-4), hi)
    } else {
        let fb = ((x_idx - x_pnk).abs() * 1.35).max(palm_len_m * 0.35);
        (fb, x_idx + x_pad)
    };
    let thick_m = if z_src.len() >= 4 { (z_src[z_src.len() - 1] - z_src[0]).max(0.0) } else { 0.0 };
    (width_m, thick_m, radial_edge)
}

/// Exact vertex-order-invariant branch-and-bound minimum Euclidean distance between adjacent
/// proximal finger shafts (replaces order-sensitive `.step_by(stride)` sampling).
fn measure_adjacent_web_gap(inp: &HandProportionsInput<'_>, a: &DigitChain, b: &DigitChain) -> (f32, [f32; 3], Vec<u32>) {
    let collect = |ch: &DigitChain| -> Vec<(u32, [f32; 3])> {
        let seg = math3::sub(ch.heads[1], ch.heads[0]);
        let len = math3::length(seg);
        if len <= 1e-5 { return Vec::new(); }
        let ax = math3::scale(seg, 1.0 / len);
        let mut pts = Vec::new();
        for (vi, &p) in inp.positions.iter().enumerate() {
            if !is_finite3(p) { continue; }
            if vert_weight_sum(inp.skin_joints, inp.skin_weights, vi, &ch.ids[..2]) < 0.65 { continue; }
            let t = math3::dot(math3::sub(p, ch.heads[0]), ax) / len;
            if (0.22..=0.80).contains(&t) { pts.push((vi as u32, p)); }
        }
        pts
    };
    let (pa, pb) = (collect(a), collect(b));
    let mid_fb = math3::scale(math3::add(a.heads[0], b.heads[0]), 0.5);
    if pa.is_empty() || pb.is_empty() { return (0.0, mid_fb, Vec::new()); }

    let mean_of = |pts: &[(u32, [f32; 3])]| -> [f32; 3] {
        let inv = 1.0 / pts.len() as f64;
        let s = pts.iter().fold([0.0f64; 3], |acc, (_, p)| [acc[0] + f64::from(p[0]), acc[1] + f64::from(p[1]), acc[2] + f64::from(p[2])]);
        [(s[0] * inv) as f32, (s[1] * inv) as f32, (s[2] * inv) as f32]
    };
    let axis = {
        let d = math3::sub(mean_of(&pb), mean_of(&pa));
        let l = math3::length(d);
        if l.is_finite() && l > 1e-6 { math3::scale(d, 1.0 / l) } else { [1.0, 0.0, 0.0] }
    };
    let mut sa: Vec<(f32, u32, [f32; 3])> = pa.into_iter().map(|(vi, p)| (math3::dot(p, axis), vi, p)).collect();
    let mut sb: Vec<(f32, u32, [f32; 3])> = pb.into_iter().map(|(vi, p)| (math3::dot(p, axis), vi, p)).collect();
    sa.sort_by(|x, y| y.0.total_cmp(&x.0).then_with(|| x.1.cmp(&y.1)));
    sb.sort_by(|x, y| x.0.total_cmp(&y.0).then_with(|| x.1.cmp(&y.1)));

    let (mut best_d2, mut best_mid, mut best_vs) = (f32::INFINITY, mid_fb, Vec::new());
    let sb0 = sb[0].0;
    for &(ua, va, x) in &sa {
        let lb_a = (sb0 - ua).max(0.0);
        if lb_a * lb_a >= best_d2 { break; }
        for &(ub, vb, y) in &sb {
            let lb = ub - ua;
            if lb > 0.0 && lb * lb >= best_d2 { break; }
            let (dx, dy, dz) = (f64::from(y[0]) - f64::from(x[0]), f64::from(y[1]) - f64::from(x[1]), f64::from(y[2]) - f64::from(x[2]));
            let d2 = (dx * dx + dy * dy + dz * dz) as f32;
            if d2 < best_d2 {
                best_d2 = d2;
                best_mid = math3::scale(math3::add(x, y), 0.5);
                best_vs = vec![va, vb];
            }
        }
    }
    let gap_mm = if best_d2.is_finite() { best_d2.sqrt() * 1000.0 } else { 0.0 };
    (gap_mm, best_mid, best_vs)
}

fn vert_weight_sum(joints: &[[u16; 4]], weights: &[[f32; 4]], vi: usize, target: &[u16]) -> f32 {
    let (Some(js), Some(ws)) = (joints.get(vi), weights.get(vi)) else { return 0.0 };
    (0..4).filter(|&k| ws[k] > 0.0 && target.contains(&js[k])).map(|k| ws[k]).sum()
}

fn bend_deg(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let (u, v) = (math3::normalize(math3::sub(b, a)), math3::normalize(math3::sub(c, b)));
    if math3::length(u) < 0.5 || math3::length(v) < 0.5 { return 0.0; }
    dmath::acos(math3::dot(u, v).clamp(-1.0, 1.0)) * (180.0 / PI)
}

fn fail_empty(label: &str, side: &str, is_gripped: bool, reason: &str) -> HandProportionsReport {
    HandProportionsReport {
        space: MeasureSpace::Posed,
        label: label.into(), side: side.into(), is_gripped,
        palm_len_mm: 0.0, palm_width_mm: 0.0, palm_thick_mm: 0.0, palm_thick_to_width: 0.0,
        frame_x_radial: [1.0, 0.0, 0.0], frame_y_distal: [0.0, 1.0, 0.0], frame_z_dorsal: [0.0, 0.0, 1.0],
        middle_to_palm_ratio: 0.0, thumb_free_len_mm: 0.0, cmc_outside_palm_mm: 0.0, cmc_free_protrusion_mm: 0.0,
        index_to_ring_ratio: 0.0, length_cascade_ok: false, inter_finger_web_gap_mm: 0.0,
        web_pair_gaps_mm: [0.0; 3], digits: Vec::new(), hotspots: Vec::new(), passed: false, failures: vec![reason.into()],
    }
}

fn is_finite3(p: [f32; 3]) -> bool { p[0].is_finite() && p[1].is_finite() && p[2].is_finite() }
#[inline] fn rn(v: f32, s: f32) -> f64 { if !v.is_finite() || !s.is_finite() || s == 0.0 { 0.0 } else { let sf = f64::from(s); dmath::round_f64(f64::from(v) * sf) / sf } }

#[cfg(test)]
mod se3_scale_tests {
    use super::*;
    use specula_core::math::{Quat, Vec3};

    #[test]
    fn hand_proportions_se3_and_scale_invariance_below_1e4_with_default_config() {
        let (mut pos, mut idx, mut sj, mut sw, mut names, mut heads, mut tails) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut add_b = |n: &str, h: [f32; 3], t: [f32; 3]| {
            let id = names.len() as u16; names.push(n.into()); heads.push(h); tails.push(t); id
        };
        let hand_id = add_b("hand_l", [0.0; 3], [0.0, 0.100, 0.0]);
        for yi in 0..=4 {
            let y = 0.100 * (0.20 + 0.72 * yi as f32 / 4.0);
            for &(x, z) in &[(-0.042, -0.014), (0.0, -0.014), (0.042, -0.014), (0.042, 0.014), (0.0, 0.014), (-0.042, 0.014)] {
                pos.push([x, y, z]); sj.push([hand_id, 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]);
            }
        }
        let mut add_d = |dn: &str, base: [f32; 3], segs: [f32; 3], r0: f32, r1: f32, th: bool| {
            let (mut p, mut bs, mut pts) = (base, [0u16; 3], [base; 4]);
            for s in 0..3 {
                let dir = if th && s == 0 { math3::normalize([0.55, 0.80, -0.22]) } else { [0.0, 1.0, 0.0] };
                let nxt = math3::add(p, math3::scale(dir, segs[s]));
                bs[s] = add_b(&format!("{dn}_{}_l", s + 1), p, nxt); pts[s] = p; pts[s + 1] = nxt; p = nxt;
            }
            let (vb, tot, nseg, mut rings) = (pos.len(), segs[0] + segs[1] + segs[2], 10usize, 0usize);
            for si in 0..3 {
                let ax = math3::normalize(math3::sub(pts[si + 1], pts[si]));
                let uv = if th && si == 0 { math3::normalize(math3::cross(ax, [0.0, 0.0, 1.0])) } else { [1.0, 0.0, 0.0] };
                let (vv, s0): ([f32; 3], f32) = (math3::normalize(math3::cross(ax, uv)), segs[..si].iter().sum());
                for st in (if si == 0 { 0 } else { 1 })..=4 {
                    let rad = r0 + (r1 - r0) * ((s0 + segs[si] * st as f32 / 4.0) / tot).clamp(0.0, 1.0);
                    let ctr = math3::lerp(pts[si], pts[si + 1], st as f32 / 4.0);
                    for k in 0..nseg {
                        let (sn, cs) = dmath::sin_cos((k as f32 / nseg as f32) * 2.0 * PI);
                        pos.push(math3::add(ctr, math3::add(math3::scale(uv, rad * cs), math3::scale(vv, rad * sn))));
                        sj.push([bs[si], 0, 0, 0]); sw.push([1.0, 0.0, 0.0, 0.0]);
                    }
                    rings += 1;
                }
            }
            for ri in 0..(rings - 1) {
                for k in 0..nseg {
                    let (a, b, c, d) = ((vb + ri * nseg + k) as u32, (vb + ri * nseg + (k + 1) % nseg) as u32, (vb + (ri + 1) * nseg + (k + 1) % nseg) as u32, (vb + (ri + 1) * nseg + k) as u32);
                    idx.extend_from_slice(&[a, b, c, a, c, d]);
                }
            }
        };
        add_d("thumb", [0.023, 0.022, -0.004], [0.040, 0.030, 0.021], 0.0120, 0.0068, true);
        add_d("index", [0.029, 0.100, 0.0], [0.039, 0.023, 0.017], 0.0082, 0.0060, false);
        add_d("middle", [0.010, 0.100, 0.0], [0.042, 0.026, 0.018], 0.0082, 0.0060, false);
        add_d("ring", [-0.010, 0.100, 0.0], [0.040, 0.024, 0.017], 0.0082, 0.0060, false);
        add_d("pinky", [-0.029, 0.100, 0.0], [0.032, 0.019, 0.014], 0.0072, 0.0050, false);

        let cfg = HandProportionsConfig::default();
        let r0 = audit_hand_proportions(&HandProportionsInput {
            label: "base", positions: &pos, indices: &idx, skin_joints: &sj, skin_weights: &sw,
            bone_names: &names, bone_heads: &heads, bone_tails: &tails,
        }, &cfg);
        assert!(r0.passed, "base hand must pass: {:?}", r0.failures);

        for (lbl, yaw, pitch, tr, scl) in [
            ("se3_37y_22p_10m", 37.0f32, 22.0f32, [-10.0f32, 4.0, 7.0], 1.0f32),
            ("scale_0.25x", 37.0, 22.0, [-10.0, 4.0, 7.0], 0.25),
            ("scale_2.5x", -33.0, 28.0, [5.0, -6.0, 9.0], 2.5),
        ] {
            let q = Quat::from_euler_xyz_deg(pitch, yaw, -19.0);
            let xf = |p: [f32; 3]| { let v = q.rotate(Vec3::new(p[0] * scl, p[1] * scl, p[2] * scl)); [v.x + tr[0], v.y + tr[1], v.z + tr[2]] };
            let (xp, xh, xt): (Vec<_>, Vec<_>, Vec<_>) = (pos.iter().map(|&p| xf(p)).collect(), heads.iter().map(|&p| xf(p)).collect(), tails.iter().map(|&p| xf(p)).collect());
            let rx = audit_hand_proportions(&HandProportionsInput {
                label: lbl, positions: &xp, indices: &idx, skin_joints: &sj, skin_weights: &sw,
                bone_names: &names, bone_heads: &xh, bone_tails: &xt,
            }, &cfg);
            assert!(rx.passed, "{lbl} must pass unmodified default HandProportionsConfig: {:?}", rx.failures);
            for (k, a, b, denom) in [
                ("palm_len", r0.palm_len_mm, rx.palm_len_mm / scl, r0.palm_len_mm),
                ("thick_ratio", r0.palm_thick_to_width, rx.palm_thick_to_width, r0.palm_thick_to_width),
                ("mid_ratio", r0.middle_to_palm_ratio, rx.middle_to_palm_ratio, r0.middle_to_palm_ratio),
                ("web_gap", r0.inter_finger_web_gap_mm, rx.inter_finger_web_gap_mm / scl, r0.palm_len_mm),
            ] {
                let rel = (a - b).abs() / denom.abs().max(1e-2);
                assert!(rel < 1e-4, "{lbl}/{k}: base={a:.6} got={b:.6} rel={rel:.7}");
            }
        }
    }
}
