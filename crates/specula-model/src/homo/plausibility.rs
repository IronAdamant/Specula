//! Opt-in dimension-aware chi-squared plausibility sanitizer (`plausibility`, `M5-7`).
//!
//! Strictly opt-in for AI/procedural NPC generation and QA auto-shrink — never mutates explicit
//! authored recipes. Evaluates separate body (`d = 13` ANSUR II traits via
//! [`Body::traits_distance`]) and facial (`Face::table()` non-zero-span rows) Mahalanobis
//! ellipsoids against `tau(d) = sqrt(d + 2.33 * sqrt(2 * d))`, shrinking outliers toward neutral
//! defaults and re-verifying [`Face::check`] / [`Body::with_traits`] with up to 5 `0.85x` retries.

use specula_corpus::body::{ALWAYS_A_BODY, TRAIT_LIMIT};
use specula_corpus::{ansur, Body, BodyError};

use crate::homo::facies::{Face, Refused};
use crate::homo::Homo;

/// Maximum multiplicative `0.85x` backoff retries when a relational validity guard still refuses.
pub const MAX_SHRINK_RETRIES: u32 = 5;
/// Per-retry shrink factor applied to remaining deviations toward neutral.
pub const SHRINK_BACKOFF: f64 = 0.85;
/// Minimum span required for a facial row to enter the Mahalanobis ellipsoid (skips `mouth.open`).
const MIN_SPAN: f64 = 1.0e-9;

/// Dimension-aware ~99% chi-squared quantile radius `sqrt(d + 2.33 * sqrt(2 * d))`.
#[inline]
pub fn chi2_radius(dims: usize) -> f64 {
    if dims == 0 {
        return 0.0;
    }
    let d = dims as f64;
    (d + 2.33 * (2.0 * d).sqrt()).sqrt()
}

/// Sanitization outcome for a procedural body's trait vector.
#[derive(Clone, Debug)]
pub struct SanitizedBody {
    pub body: Body,
    pub raw_distance: f64,
    pub final_distance: f64,
    pub threshold: f64,
    pub shrunk: bool,
    pub retries: u32,
}

/// Sanitization outcome for a procedural face's parameters.
#[derive(Clone, Debug)]
pub struct SanitizedFace {
    pub face: Face,
    pub active_dims: usize,
    pub raw_distance: f64,
    pub final_distance: f64,
    pub threshold: f64,
    pub shrunk: bool,
    pub retries: u32,
}

/// Non-age body trait dimension count (`13` orthogonal ANSUR II traits).
pub fn body_trait_dims() -> usize {
    ansur::traits().iter().filter(|(n, _)| *n != "age").count()
}

/// Effective body ellipsoid radius: `min(chi2_radius(13), ALWAYS_A_BODY)`.
pub fn body_plausibility_radius() -> f64 {
    chi2_radius(body_trait_dims()).min(ALWAYS_A_BODY)
}

/// Opt-in sanitizer for an already-constructed [`Body`].
pub fn sanitize_body(body: &Body) -> SanitizedBody {
    let (threshold, raw_distance) = (body_plausibility_radius(), body.traits_distance());
    if raw_distance <= threshold {
        return SanitizedBody { body: body.clone(), raw_distance, final_distance: raw_distance, threshold, shrunk: false, retries: 0 };
    }
    let base = Body::new(body.sex(), body.stature(), body.weight()).unwrap_or_else(|_| Body::typical(body.sex()));
    let base = base.clone().with_age(body.age()).unwrap_or(base);
    let traits: Vec<(&str, f64)> = ansur::traits().iter().filter(|(n, _)| *n != "age").filter_map(|(n, _)| body.trait_value(n).map(|v| (*n, v))).collect();
    sanitize_body_traits(&base, &traits).unwrap_or(SanitizedBody { body: base, raw_distance, final_distance: 0.0, threshold, shrunk: true, retries: MAX_SHRINK_RETRIES })
}

/// Opt-in sanitizer applying a raw procedural trait list onto `base` (`Body`).
///
/// Merges `base`'s existing non-age traits with `traits` into a deduplicated 13-slot array
/// (replacing non-finite inputs with `0.0`), reconstructs from a clean neutral
/// `Body::new(base.sex(), base.stature(), base.weight())` + `with_age(base.age())`, clamps each
/// trait to `[-TRAIT_LIMIT, TRAIT_LIMIT]`, radially projects onto `body_plausibility_radius()`,
/// and shrinks by `0.85x` (max 5 retries) if `Body::with_traits` still rejects a corner case.
pub fn sanitize_body_traits(base: &Body, traits: &[(&str, f64)]) -> Result<SanitizedBody, BodyError> {
    const NON_AGE_SLOTS: usize = 13;
    let threshold = body_plausibility_radius();

    let mut slot_names = [""; NON_AGE_SLOTS];
    let mut slot_vals = [0.0f64; NON_AGE_SLOTS];
    let mut n_slots = 0usize;
    let mut sanitized_any = false;
    for &(name, _) in ansur::traits() {
        if name == "age" {
            continue;
        }
        if n_slots < NON_AGE_SLOTS {
            slot_names[n_slots] = name;
            let bv = base.trait_value(name).unwrap_or(0.0);
            if bv.is_finite() {
                slot_vals[n_slots] = bv;
            } else {
                slot_vals[n_slots] = 0.0;
                sanitized_any = true;
            }
            n_slots += 1;
        }
    }

    let mut age_override: Option<f64> = None;
    for &(name, raw) in traits {
        if name == "age" {
            if raw.is_finite() {
                age_override = Some(raw);
            } else {
                age_override = Some(0.0);
                sanitized_any = true;
            }
            continue;
        }
        let Some(idx) = slot_names[..n_slots].iter().position(|&n| n == name) else {
            return Err(BodyError::UnknownTrait { name: name.to_owned() });
        };
        if raw.is_finite() {
            slot_vals[idx] = raw;
        } else {
            slot_vals[idx] = 0.0;
            sanitized_any = true;
        }
    }

    let mut sum_sq = 0.0f64;
    let mut clamped_any = false;
    for v in &mut slot_vals[..n_slots] {
        let c = v.clamp(-TRAIT_LIMIT, TRAIT_LIMIT);
        clamped_any |= (c - *v).abs() > 1.0e-12;
        *v = c;
        sum_sq += c * c;
    }

    let raw_distance = sum_sq.sqrt();
    let mut scale = if raw_distance > threshold && raw_distance > 1.0e-12 {
        (threshold / raw_distance).min(1.0)
    } else {
        1.0
    };
    let mut shrunk = sanitized_any || clamped_any || scale < 1.0;

    let neutral = Body::new(base.sex(), base.stature(), base.weight())?;
    let clean_base = neutral.clone().with_age(base.age()).unwrap_or(neutral);

    let mut retry = 0u32;
    loop {
        let mut scaled: Vec<(&str, f64)> = Vec::with_capacity(n_slots + usize::from(age_override.is_some()));
        for i in 0..n_slots {
            scaled.push((slot_names[i], slot_vals[i] * scale));
        }
        if let Some(age_v) = age_override {
            scaled.push(("age", age_v));
        }
        match clean_base.clone().with_traits(&scaled) {
            Ok(b) => {
                return Ok(SanitizedBody {
                    final_distance: b.traits_distance(),
                    body: b,
                    raw_distance,
                    threshold,
                    shrunk,
                    retries: retry,
                });
            }
            Err(BodyError::Folded { .. } | BodyError::NotPositive { .. }) if retry < MAX_SHRINK_RETRIES => {
                scale *= SHRINK_BACKOFF;
                shrunk = true;
                retry += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Computes facial Mahalanobis distance `r` and active dimension count `d` relative to
/// `default_face`, deriving scales `(most - least) / 6.0` from [`Face::table`] and strictly
/// skipping zero-span rows (`most - least <= 1e-9`, e.g. `mouth.open`).
pub fn face_mahalanobis_distance(face: &Face, default_face: &Face) -> (f64, usize) {
    let (mut sum_sq, mut active_dims) = (0.0f64, 0usize);
    for (r, d) in face.table().iter().zip(default_face.table().iter()) {
        let span = r.6 - r.5;
        if span <= MIN_SPAN {
            continue;
        }
        let z = (r.2 - d.2) / (span / 6.0);
        sum_sq += z * z;
        active_dims += 1;
    }
    (sum_sq.sqrt(), active_dims)
}

fn face_field_mut<'a>(f: &'a mut Face, feature: &str, number: &str) -> Option<&'a mut f64> {
    Some(match (feature, number) {
        ("face", "scale") => &mut f.scale, ("face", "join") => &mut f.join,
        ("eye", "spacing") => &mut f.eye_spacing, ("eye", "drop") => &mut f.eye_drop,
        ("eye", "radius") => &mut f.eye_radius, ("eye", "set") => &mut f.eye_set,
        ("eye", "opening") => &mut f.eye_opening, ("eye", "height") => &mut f.eye_height,
        ("eye", "tilt") => &mut f.eye_tilt, ("nose", "length") => &mut f.nose_length,
        ("nose", "projection") => &mut f.nose_projection, ("nose", "breadth") => &mut f.nose_breadth,
        ("nose", "root") => &mut f.nose_root, ("mouth", "breadth") => &mut f.mouth_breadth,
        ("mouth", "upper") => &mut f.mouth_upper, ("mouth", "lower") => &mut f.mouth_lower,
        ("mouth", "red_upper") => &mut f.mouth_red_upper, ("mouth", "red_lower") => &mut f.mouth_red_lower,
        ("mouth", "upper_protrusion") => &mut f.mouth_upper_protrusion,
        ("mouth", "lower_protrusion") => &mut f.mouth_lower_protrusion,
        ("mouth", "sulcus_depth") => &mut f.mouth_sulcus_depth,
        ("mouth", "cleft_depth") => &mut f.mouth_cleft_depth, ("mouth", "open") => &mut f.mouth_open,
        ("ear", "length") => &mut f.ear_length, ("ear", "breadth") => &mut f.ear_breadth,
        ("ear", "protrusion") => &mut f.ear_protrusion, ("ear", "tilt") => &mut f.ear_tilt,
        ("ear", "thickness") => &mut f.ear_thickness, ("jaw", "breadth") => &mut f.jaw_breadth,
        ("brow", "ridge") => &mut f.brow_ridge, ("brow", "drop") => &mut f.brow_drop,
        ("brow", "length") => &mut f.brow_length, ("brow", "orbit_height") => &mut f.brow_orbit_height,
        ("brow", "rim_back") => &mut f.brow_rim_back, ("cheek", "prominence") => &mut f.cheek_prominence,
        ("cheek", "drop") => &mut f.cheek_drop, ("chin", "breadth") => &mut f.chin_breadth,
        _ => return None,
    })
}

/// Opt-in sanitizer for a procedural [`Face`], sanitizing non-finite (`NaN`/`Inf`) fields
/// individually before computing [`face_mahalanobis_distance`], projecting outliers into the
/// facial chi-squared ellipsoid, and re-verifying [`Face::check`] with up to 5 `0.85x` backoff
/// retries.
pub fn sanitize_face(man: &Homo, face: &Face) -> Result<SanitizedFace, Refused> {
    let default_face = Face::of(man)?;
    let defs = default_face.table();

    // Sanitize non-finite fields individually so one NaN/Inf never wipes valid authored fields.
    let mut clean_face = face.clone();
    let mut replaced_non_finite = false;
    for (r, d) in face.table().iter().zip(defs.iter()) {
        if !r.2.is_finite() {
            if let Some(slot) = face_field_mut(&mut clean_face, r.0, r.1) {
                *slot = d.2;
                replaced_non_finite = true;
            }
        }
    }

    let (raw_distance, active_dims) = face_mahalanobis_distance(&clean_face, &default_face);
    let threshold = chi2_radius(active_dims);
    if raw_distance <= threshold && clean_face.check().is_ok() {
        return Ok(SanitizedFace {
            face: clean_face,
            active_dims,
            raw_distance,
            final_distance: raw_distance,
            threshold,
            shrunk: replaced_non_finite,
            retries: 0,
        });
    }

    let rows = clean_face.table();
    let mut scale = if raw_distance > threshold && raw_distance > 1.0e-12 {
        (threshold / raw_distance).min(1.0)
    } else {
        1.0
    };
    for retry in 0..=MAX_SHRINK_RETRIES {
        let mut cand = default_face.clone();
        for (r, d) in rows.iter().zip(defs.iter()) {
            if r.6 - r.5 <= MIN_SPAN {
                continue;
            }
            if let Some(slot) = face_field_mut(&mut cand, r.0, r.1) {
                *slot = (d.2 + (r.2 - d.2) * scale).clamp(r.5, r.6);
            }
        }
        if cand.check().is_ok() {
            let (final_distance, _) = face_mahalanobis_distance(&cand, &default_face);
            return Ok(SanitizedFace {
                face: cand,
                active_dims,
                raw_distance,
                final_distance,
                threshold,
                shrunk: true,
                retries: retry,
            });
        }
        scale *= SHRINK_BACKOFF;
    }
    Ok(SanitizedFace {
        face: default_face,
        active_dims,
        raw_distance,
        final_distance: 0.0,
        threshold,
        shrunk: true,
        retries: MAX_SHRINK_RETRIES,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_corpus::Sex;

    #[test]
    fn normal_body_and_face_are_untouched() {
        let body = Body::typical(Sex::Male).with_trait("shoulders", 1.2).unwrap();
        let sb = sanitize_body(&body);
        assert!(!sb.shrunk && sb.retries == 0 && sb.body == body);

        let man = Homo::new(&body, &crate::homo::SHAPING);
        let mut face = Face::of(&man).unwrap();
        face.nose_projection += 0.002;
        let sf = sanitize_face(&man, &face).unwrap();
        assert!(!sf.shrunk && sf.retries == 0 && sf.face == face && sf.active_dims >= 30);
    }

    #[test]
    fn extreme_outliers_shrink_into_plausible_envelope_and_skip_zero_span() {
        let base = Body::typical(Sex::Male);
        let extreme: Vec<(&str, f64)> = ansur::traits().iter().filter(|(n, _)| *n != "age").map(|(n, _)| (*n, 3.0)).collect();
        let sb = sanitize_body_traits(&base, &extreme).unwrap();
        assert!(sb.shrunk && sb.final_distance <= sb.threshold + 1e-6);

        let man = Homo::new(&base, &crate::homo::SHAPING);
        let mut face = Face::of(&man).unwrap();
        face.eye_radius = 0.008; face.eye_opening = 0.058; face.eye_spacing = 0.041;
        face.nose_length = 0.079; face.nose_projection = 0.039; face.nose_breadth = 0.059;
        face.mouth_breadth = 0.079; face.jaw_breadth = 0.159; face.ear_length = 0.089;
        face.ear_protrusion = 0.039; face.brow_ridge = 0.024; face.cheek_prominence = 0.019;
        face.mouth_open = 0.0;
        let sf = sanitize_face(&man, &face).unwrap();
        assert!(sf.shrunk && sf.final_distance.is_finite() && sf.final_distance <= sf.threshold + 1e-6);
        assert_eq!(sf.face.mouth_open, 0.0);
        assert!(sf.face.check().is_ok());
    }

    #[test]
    fn pre_traited_base_duplicate_traits_and_non_finite_inputs_stay_inside_ellipsoid() {
        // Pre-traited base (3 traits at 2.2 SD -> norm ~3.81, already near threshold 4.0)
        // plus 3 additional traits at 2.2 SD MUST merge and shrink together inside threshold.
        let pre = Body::typical(Sex::Male)
            .with_age(32.0)
            .unwrap()
            .with_traits(&[("shoulders", 2.2), ("legs", 2.2), ("hips", 2.2)])
            .unwrap();
        let sb = sanitize_body_traits(&pre, &[("chest", 2.2), ("waist", 2.2), ("arms", 2.2)]).unwrap();
        assert!(sb.shrunk, "merged traits must trigger plausibility scaling");
        assert!(
            sb.final_distance <= sb.threshold + 1e-6,
            "final_distance {} > threshold {}",
            sb.final_distance,
            sb.threshold
        );
        assert!((sb.body.age() - 32.0).abs() < 1e-6, "base age must be preserved");
        // Verify base traits were scaled down uniformly alongside incoming traits.
        let sh = sb.body.trait_value("shoulders").unwrap();
        let ch = sb.body.trait_value("chest").unwrap();
        assert!((sh - ch).abs() < 1e-6 && sh < 2.2, "sh={sh} ch={ch}");

        // Duplicate trait entries: deduplicated (last entry wins, does NOT double-count into norm).
        let neutral = Body::typical(Sex::Female);
        let dup = sanitize_body_traits(
            &neutral,
            &[("shoulders", 2.9), ("shoulders", 2.9), ("shoulders", 1.5)],
        )
        .unwrap();
        assert!(!dup.shrunk && (dup.raw_distance - 1.5).abs() < 1e-9);
        assert!((dup.body.trait_value("shoulders").unwrap() - 1.5).abs() < 1e-9);

        // Non-finite body trait inputs are replaced with 0.0 without failing or wiping finite ones.
        let nan_b = sanitize_body_traits(
            &neutral,
            &[("shoulders", 1.2), ("legs", f64::NAN), ("hips", f64::INFINITY)],
        )
        .unwrap();
        assert!(nan_b.shrunk && nan_b.final_distance.is_finite());
        assert!((nan_b.body.trait_value("shoulders").unwrap() - 1.2).abs() < 1e-9);
        assert_eq!(nan_b.body.trait_value("legs").unwrap(), 0.0);
        assert_eq!(nan_b.body.trait_value("hips").unwrap(), 0.0);

        // Non-finite face field is replaced individually while preserving valid authored fields!
        let man = Homo::new(&neutral, &crate::homo::SHAPING);
        let def_face = Face::of(&man).unwrap();
        let mut face = def_face.clone();
        face.nose_projection = def_face.nose_projection + 0.002;
        face.jaw_breadth = f64::NAN;
        face.mouth_open = f64::INFINITY;
        let sf = sanitize_face(&man, &face).unwrap();
        assert!(sf.shrunk && sf.final_distance.is_finite() && sf.face.check().is_ok());
        assert!((sf.face.jaw_breadth - def_face.jaw_breadth).abs() < 1e-12);
        assert_eq!(sf.face.mouth_open, def_face.mouth_open);
        assert!(
            (sf.face.nose_projection - (def_face.nose_projection + 0.002)).abs() < 1e-12,
            "valid nose_projection must not be wiped when another field is NaN"
        );
    }
}
