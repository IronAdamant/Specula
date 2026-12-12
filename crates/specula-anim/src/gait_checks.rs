//! Gait-specific motion checks (`footfalls` and `stride`), validating measured foot-ground
//! contact timing and Alexander & Jayes dynamic-similarity stride scaling (C2 §1, §3; C3 §7;
//! C6 §5; C7 §2–§3).
//!
//! Both checks run only when a clip declares [`crate::clip::GaitMeta`] (via `pattern` or `froude`
//! on a `gait` generator spec, or an explicit `"gait"` object on a keyed clip), leaving legacy
//! non-pattern clips untouched.

use crate::checks::{feet_of, foot_tracks, sample_clip, Ctx, FootTrack, MotionRules, Report, Sampled};
use crate::gait_patterns;
use crate::math::{frac, math3};
use crate::set::{AnimSet, ClipId};
use crate::skeleton::Skeleton;

/// Default maximum pairwise relative touchdown phase error (cycles) for `footfalls`.
pub const FOOTFALLS_PHASE: f32 = 0.10;
/// Default maximum per-foot duty factor error (fraction of cycle) for `footfalls`.
pub const FOOTFALLS_DUTY: f32 = 0.12;
/// Default maximum fractional stride error `|stride - expected| / expected` for Froude `stride`.
pub const STRIDE_RATIO: f32 = 0.50;

/// Wraps a cyclic phase difference into `[-0.5, 0.5)`.
fn wrap_half(x: f32) -> f32 {
    let mut d = frac(x + 0.5) - 0.5;
    if d >= 0.5 {
        d -= 1.0;
    }
    d
}

/// Topmost bone of the leg chain containing `foot`, stopping just below the shared hub bone
/// (`root`, `hips`, `chest`, `thorax`, etc. — any ancestor with more than one child).
fn leg_root(skel: &Skeleton, foot: usize) -> usize {
    let mut children = vec![0usize; skel.len()];
    for p in skel.parents.iter().flatten() {
        children[*p as usize] += 1;
    }
    let mut cur = foot;
    while let Some(p) = skel.parents[cur] {
        let pi = p as usize;
        if pi == 0 || children[pi] > 1 {
            break;
        }
        cur = pi;
    }
    cur
}

/// Infers hip/withers height from the skeleton's leg roots above the shared rest ground plane.
fn infer_hip_height(skel: &Skeleton, feet: &[usize]) -> f32 {
    if feet.is_empty() {
        return skel.heads.iter().chain(&skel.tails).map(|p| p[1]).fold(0.0f32, f32::max).max(0.05) * 0.5;
    }
    let ground = feet.iter().map(|&f| skel.heads[f][1].min(skel.tails[f][1])).fold(f32::MAX, f32::min);
    let sum: f32 = feet.iter().map(|&f| (skel.heads[leg_root(skel, f)][1] - ground).max(0.01)).sum();
    (sum / feet.len() as f32).max(0.05)
}

/// Infers mean straightened leg length from each foot bone up to its [`leg_root`].
fn infer_leg_length(skel: &Skeleton, feet: &[usize]) -> f32 {
    if feet.is_empty() {
        return infer_hip_height(skel, feet);
    }
    let mut sum = 0.0f32;
    for &f in feet {
        let top = leg_root(skel, f);
        let mut len = math3::length(math3::sub(skel.tails[f], skel.heads[f]));
        let mut cur = f;
        while cur != top {
            let Some(p) = skel.parents[cur] else { break };
            let pi = p as usize;
            len += math3::length(math3::sub(skel.heads[cur], skel.heads[pi]));
            cur = pi;
        }
        sum += len.max(0.01);
    }
    (sum / feet.len() as f32).max(0.05)
}

/// Classifies a set of contact bones into canonical gait keys (`lh`/`lf`/`rh`/`rf`, `l`/`r`,
/// `l1..r4`), using bone names first and leg-root `(x, z)` geometry as fallback.
fn classify_bones(skel: &Skeleton, bones: &[usize]) -> Vec<&'static str> {
    let entries: Vec<(&str, [f32; 3])> = bones.iter().map(|&b| (skel.names[b].as_str(), skel.heads[leg_root(skel, b)])).collect();
    gait_patterns::classify_legs(&entries)
}

/// Measures the longest contiguous cyclic ground-contact interval of one foot track:
/// returns `(touchdown_phase in [0, 1), duty_fraction in (0, 1))`, or `None` if the foot never
/// touches down or never lifts cleanly off the ground.
fn measure_contact(tr: &FootTrack, dt: f32, contact_m: f32, v_thresh: f32) -> Option<(f32, f32)> {
    let m = tr.frames.len().saturating_sub(1);
    if m < 4 {
        return None;
    }
    let (mut min_h, mut max_h) = (f32::MAX, f32::MIN);
    for &(_, h) in tr.frames.iter().take(m) {
        min_h = min_h.min(h);
        max_h = max_h.max(h);
    }
    let lift_span = max_h - min_h;
    // A foot that stays frozen on the floor (lift < 4 mm) or hovers above contact_m has no valid step.
    if lift_span < 0.004 || min_h > contact_m {
        return None;
    }
    let floor_h = min_h.max(0.0);
    let h_thresh = (floor_h + (0.22 * lift_span).max(0.003)).min(contact_m);
    let mut on = Vec::with_capacity(m);
    let mut on_count = 0usize;
    for k in 0..m {
        let ((p, hp), (q, hq)) = (tr.frames[k], tr.frames[k + 1]);
        let h = 0.5 * (hp + hq);
        let v = math3::length([q[0] - p[0], 0.0, q[2] - p[2]]) / dt.max(1e-6);
        let c = h <= h_thresh && v <= v_thresh;
        if c {
            on_count += 1;
        }
        on.push(c);
    }
    if on_count == 0 || on_count == m {
        return None;
    }
    let gap = on.iter().position(|&c| !c)?;
    let (mut best_start, mut best_len) = (0usize, 0usize);
    let (mut cur_start, mut cur_len) = (0usize, 0usize);
    for step in 0..m {
        let idx = (gap + step) % m;
        if on[idx] {
            if cur_len == 0 {
                cur_start = idx;
            }
            cur_len += 1;
            if cur_len > best_len {
                best_start = cur_start;
                best_len = cur_len;
            }
        } else {
            cur_len = 0;
        }
    }
    (best_len > 0).then(|| (best_start as f32 / m as f32, best_len as f32 / m as f32))
}

/// Resolves expected `(bone_index, expected_phase, expected_duty)` tuples for `footfalls`.
fn resolve_expected(set: &AnimSet, id: ClipId) -> Option<Vec<(usize, f32, f32)>> {
    let clip = set.clip(id);
    let meta = clip.gait.as_ref()?;
    let skel = &set.skeleton;
    let pat = meta.pattern.as_deref().and_then(gait_patterns::pattern);
    let mut bones: Vec<usize> = Vec::new();
    let mut leg_duties: Vec<Option<f32>> = Vec::new();
    let mut leg_phases: Vec<f32> = Vec::new();
    if !meta.legs.is_empty() {
        for l in &meta.legs {
            let b = skel.find(&l.bone)?;
            bones.push(b);
            leg_duties.push(Some(l.duty));
            leg_phases.push(l.phase);
        }
    } else {
        bones = feet_of(set, None, Some(id));
        leg_duties.resize(bones.len(), None);
        leg_phases.resize(bones.len(), 0.0);
    }
    if bones.len() < 2 {
        return None;
    }
    if let Some(p) = pat {
        if !p.accepts_legs(bones.len()) {
            return None;
        }
        let keys = classify_bones(skel, &bones);
        let table = p.phases_for(bones.len());
        let h = meta.hip_height.unwrap_or_else(|| infer_hip_height(skel, &bones));
        let cycle = meta.froude.map(|fr| gait_patterns::froude_cycle(fr, h, p.walk));
        let mut out = Vec::with_capacity(bones.len());
        for (i, &b) in bones.iter().enumerate() {
            let exp_phase = table.iter().find(|&&(k, _)| k == keys[i]).map_or(leg_phases[i], |&(_, ph)| ph);
            let exp_duty = leg_duties[i]
                .or_else(|| cycle.map(|c| if gait_patterns::is_fore_key(keys[i]) { c.duty_fore } else { c.duty_hind }))
                .unwrap_or(p.default_duty);
            out.push((b, exp_phase, exp_duty));
        }
        Some(out)
    } else if !meta.legs.is_empty() {
        Some(bones.into_iter().zip(leg_phases).zip(leg_duties).map(|((b, ph), d)| (b, ph, d.unwrap_or(0.6))).collect())
    } else {
        None
    }
}

/// Checks measured foot-ground contact order, relative phases, and duty factors against a clip's
/// declared gait metadata.
pub(crate) fn footfalls(ctx: &Ctx, id: ClipId, s: &Sampled, tracks: &[FootTrack], mesh: Option<&specula_model::MeshData>, out: &mut Report) {
    let clip = ctx.set.clip(id);
    if clip.gait.is_none() || clip.duration <= 0.0 || s.heads.len() < 5 {
        return;
    }
    let Some(expected) = resolve_expected(ctx.set, id) else {
        out.skipped.push("footfalls: clip gait metadata has fewer than two matching leg bones".into());
        return;
    };
    let all_present = expected.iter().all(|&(b, _, _)| tracks.iter().any(|t| t.bone == b));
    let owned_tracks: Vec<FootTrack>;
    let used_tracks: &[FootTrack] = if all_present {
        tracks
    } else {
        let bones: Vec<usize> = expected.iter().map(|&(b, _, _)| b).collect();
        owned_tracks = foot_tracks(ctx.set, s, &bones, mesh);
        &owned_tracks
    };
    let v_thresh = (0.35 * clip.speed()).max(0.25);
    let mut measured: Vec<Option<(f32, f32)>> = Vec::with_capacity(expected.len());
    let mut missing_contact = 0usize;
    let mut first_missing: Option<usize> = None;
    for &(bone, _, _) in &expected {
        let tr = used_tracks.iter().find(|t| t.bone == bone);
        let m = tr.and_then(|t| measure_contact(t, s.dt, ctx.rules.contact_m, v_thresh));
        if m.is_none() {
            missing_contact += 1;
            if first_missing.is_none() {
                first_missing = Some(bone);
            }
        }
        measured.push(m);
    }
    if missing_contact > 0 {
        let detail = vec![
            ("phase_err", 1.0),
            ("duty_err", 1.0),
            ("duty_limit", ctx.rules.footfalls_duty),
            ("order_ok", 0.0),
            ("feet_checked", expected.len() as f32),
            ("missing_contact", missing_contact as f32),
        ];
        ctx.check(out, "footfalls", 1.0, "cycle", None, first_missing, detail);
        return;
    }
    // Pairwise relative touchdown phase error (invariant to global cycle offset).
    let (mut worst_phase, mut worst_phase_bone) = (0.0f32, expected[0].0);
    for i in 0..expected.len() {
        let (td_i, _) = measured[i].expect("checked");
        for j in (i + 1)..expected.len() {
            let (td_j, _) = measured[j].expect("checked");
            let d_meas = td_j - td_i;
            let d_exp = expected[j].1 - expected[i].1;
            let err = wrap_half(d_meas - d_exp).abs();
            if err > worst_phase {
                worst_phase = err;
                worst_phase_bone = expected[j].0;
            }
        }
    }
    // Cyclic footfall order check on every triple separated by >= 0.08 cycles.
    let mut order_ok = true;
    for i in 0..expected.len() {
        let (td_i, _) = measured[i].expect("checked");
        let exp_i = expected[i].1;
        for j in 0..expected.len() {
            if j == i {
                continue;
            }
            let e_ij = frac(expected[j].1 - exp_i);
            if !(0.08..=0.92).contains(&e_ij) {
                continue;
            }
            let (td_j, _) = measured[j].expect("checked");
            let m_ij = frac(td_j - td_i);
            for k in (j + 1)..expected.len() {
                if k == i {
                    continue;
                }
                let e_ik = frac(expected[k].1 - exp_i);
                let e_jk = frac(expected[k].1 - expected[j].1);
                if !(0.08..=0.92).contains(&e_ik) || !(0.08..=0.92).contains(&e_jk) {
                    continue;
                }
                let (td_k, _) = measured[k].expect("checked");
                let m_ik = frac(td_k - td_i);
                if (e_ij < e_ik) != (m_ij < m_ik) {
                    order_ok = false;
                }
            }
        }
    }
    // Per-foot duty factor error.
    let (mut worst_duty, mut worst_duty_bone) = (0.0f32, expected[0].0);
    for (i, &(bone, _, exp_duty)) in expected.iter().enumerate() {
        let (_, duty_m) = measured[i].expect("checked");
        let err = (duty_m - exp_duty).abs();
        if err > worst_duty {
            worst_duty = err;
            worst_duty_bone = bone;
        }
    }
    let duty_scale = ctx.rules.footfalls_phase / ctx.rules.footfalls_duty.max(1e-4);
    let scaled_duty = worst_duty * duty_scale;
    let (mut value, worst_bone) = if scaled_duty > worst_phase {
        (scaled_duty, worst_duty_bone)
    } else {
        (worst_phase, worst_phase_bone)
    };
    if !order_ok {
        value = value.max(ctx.rules.footfalls_phase + 0.01);
    }
    let detail = vec![
        ("phase_err", worst_phase),
        ("duty_err", worst_duty),
        ("duty_limit", ctx.rules.footfalls_duty),
        ("order_ok", if order_ok { 1.0 } else { 0.0 }),
        ("feet_checked", expected.len() as f32),
        ("missing_contact", 0.0),
    ];
    ctx.check(out, "footfalls", value, "cycle", None, Some(worst_bone), detail);
}

/// Checks a clip's declared stride (`clip.distance`) against hip/leg height for its Froude
/// number or gait pattern (Alexander & Jayes C2 §3).
pub(crate) fn stride(ctx: &Ctx, id: ClipId, out: &mut Report) {
    let clip = ctx.set.clip(id);
    let Some(meta) = clip.gait.as_ref() else { return };
    if clip.distance <= 0.0 || (meta.froude.is_none() && meta.pattern.is_none()) {
        return;
    }
    let skel = &ctx.set.skeleton;
    let feet: Vec<usize> = if !meta.legs.is_empty() {
        meta.legs.iter().filter_map(|l| skel.find(&l.bone)).collect()
    } else {
        feet_of(ctx.set, None, Some(id))
    };
    let pat = meta.pattern.as_deref().and_then(gait_patterns::pattern);
    if let Some(fr) = meta.froude {
        let h = meta.hip_height.unwrap_or_else(|| infer_hip_height(skel, &feet));
        let walk = pat.map_or(fr < 0.5, |p| p.walk);
        let expected = gait_patterns::froude_cycle(fr, h, walk).stride;
        let ratio_err = (clip.distance - expected).abs() / expected.max(1e-4);
        let detail = vec![("stride_m", clip.distance), ("expected_m", expected), ("hip_height_m", h), ("froude", fr)];
        ctx.check(out, "stride", ratio_err, "ratio", None, None, detail);
    } else if let Some(p) = pat {
        let ref_m = if p.uses_leg_length() {
            infer_leg_length(skel, &feet)
        } else {
            meta.hip_height.unwrap_or_else(|| infer_hip_height(skel, &feet))
        };
        let ratio = clip.distance / ref_m.max(1e-4);
        let [lo, hi] = p.stride_band;
        let excess = if ratio < lo {
            (lo - ratio) / lo.max(1e-4)
        } else if ratio > hi {
            (ratio - hi) / hi.max(1e-4)
        } else {
            0.0
        };
        let detail = vec![("stride_m", clip.distance), ("ref_m", ref_m), ("stride_over_ref", ratio), ("band_low", lo), ("band_high", hi)];
        ctx.check_at(out, "stride", excess, 0.0, "ratio", None, None, detail);
    }
}

/// Standalone `footfalls` check for one clip of `set`.
pub fn check_footfalls(set: &AnimSet, rig: &str, id: ClipId, rules: &MotionRules, mesh: Option<&specula_model::MeshData>) -> Report {
    let clip = set.clip(id);
    let mut out = Report::default();
    if clip.gait.is_none() {
        out.skipped.push("footfalls: clip declares no gait pattern or metadata".into());
        return out;
    }
    let ctx = Ctx { set, rules, subject: format!("{rig}/{}", clip.name), also: Vec::new() };
    let s = sample_clip(set, id, rules.sample_hz);
    let feet = feet_of(set, None, Some(id));
    let tracks = foot_tracks(set, &s, &feet, mesh);
    footfalls(&ctx, id, &s, &tracks, mesh, &mut out);
    out
}

/// Standalone `stride` check for one clip of `set`.
pub fn check_stride(set: &AnimSet, rig: &str, id: ClipId, rules: &MotionRules) -> Report {
    let clip = set.clip(id);
    let mut out = Report::default();
    if clip.gait.is_none() || clip.distance <= 0.0 {
        out.skipped.push("stride: clip declares no travelling gait pattern or Froude number".into());
        return out;
    }
    let ctx = Ctx { set, rules, subject: format!("{rig}/{}", clip.name), also: Vec::new() };
    stride(&ctx, id, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_track(min_h: f32, lift: f32, td: f32, duty: f32, steps: usize) -> FootTrack {
        let mut frames = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let s = k as f32 / steps as f32;
            let p = frac(s - td);
            let h = if p < duty {
                min_h
            } else {
                let q = (p - duty) / (1.0 - duty);
                min_h + lift * specula_core::dmath::sin(std::f32::consts::PI * q)
            };
            frames.push(([0.0, h, 0.0], h));
        }
        FootTrack { bone: 0, frames }
    }

    #[test]
    fn measure_contact_handles_elevated_mesh_sole_and_rejects_hover_or_frozen() {
        // Real skinned mesh whose lowest sole sits at 1.0 cm above y = 0 with a 4.0 cm lift:
        // must still measure touchdown phase and duty cleanly (no false missing_contact).
        let tr = synthetic_track(0.010, 0.040, 0.25, 0.60, 60);
        let (td, duty) = measure_contact(&tr, 1.0 / 60.0, 0.025, 0.5).expect("elevated valid sole should detect contact");
        assert!(wrap_half(td - 0.25).abs() < 0.06, "td={td}");
        assert!((duty - 0.60).abs() < 0.08, "duty={duty}");

        // Hovering foot above contact_m (5.0 cm) must fail contact detection.
        let hover = synthetic_track(0.050, 0.060, 0.0, 0.60, 60);
        assert!(measure_contact(&hover, 1.0 / 60.0, 0.025, 0.5).is_none());

        // Frozen foot (lift < 4 mm) must fail contact detection.
        let frozen = synthetic_track(0.0, 0.001, 0.0, 0.60, 60);
        assert!(measure_contact(&frozen, 1.0 / 60.0, 0.025, 0.5).is_none());
    }
}
