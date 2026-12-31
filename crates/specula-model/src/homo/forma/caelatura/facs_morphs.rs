//! Procedural landmark-anchored 3D FACS blendshapes (`facs_morphs`) and full 60-atomic +
//! 13-corrective [`BlendshapeLibrary`] baker (`aaa_sight_retopo_blendshape_plan.md` §7A–7C).
//!
//! Generates:
//! 1. **Legacy 10-channel `Vec<MorphTarget>`** (`FACS_MORPH_NAMES` + `GRIP_MORPH_NAMES`) for 100%
//!    backward compatibility with `facial_deform.rs` and existing showcase/sight callers.
//! 2. **Full 73-shape [`BlendshapeLibrary`]** aligned 1:1 with `specula_anim::facial::blendshape`:
//!    - All **60 split Left/Right atomic shapes** (56 facial ARKit-52 + FACS superset + 4 hand
//!      PSD `handGripPadL/R`, `thumbOpposeWebL/R`) with strict mirror symmetry and smooth
//!      `0..4 mm` midline falloff (zero centerline seam).
//!    - All **13 nonlinear elastic corrective combination shapes** solved via `elastic_face.rs`
//!      (including spherical eyeball-drape blink `eyeBlinkL/R` / `corr_blinkL_squintL/R` and
//!      coupled multi-phase elastic shout `corr_jawOpen_upperUp_lowerDown` with curved elliptical
//!      dental-arch sliding and buccal cheek recruitment).
//!
//! Strictly deterministic `f64` (`dmath`), zero `HashMap`/`HashSet`, zero `unsafe`.

use std::collections::BTreeMap;

use crate::dmath;
use crate::homo::caput::HeadLandmarks;
use crate::math3::V3;
use crate::morph::{BlendshapeLibrary, MorphDelta, MorphTarget, ATOMIC_SHAPES, FACS_MORPH_NAMES};

#[inline]
fn gauss(x: f64, c: f64, s: f64) -> f64 {
    let t = (x - c) / s.max(1e-6);
    let q = -0.5 * t * t;
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn gauss2(x: f64, y: f64, cx: f64, cy: f64, sx: f64, sy: f64) -> f64 {
    let tx = (x - cx) / sx.max(1e-6);
    let ty = (y - cy) / sy.max(1e-6);
    let q = -0.5 * (tx * tx + ty * ty);
    if q < -18.0 { 0.0 } else { dmath::exp_f64(q) }
}

#[inline]
fn ss(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Extracts [`HeadLandmarks`] from emitted model landmarks when facial landmarks are present.
pub(crate) fn extract_head_landmarks(landmarks: &[crate::recipe::ModelLandmark]) -> Option<HeadLandmarks> {
    let find_lm = |name: &str| -> Option<&crate::recipe::ModelLandmark> {
        landmarks.iter().find(|m| m.name == name)
    };
    let lm_pt = |name: &str| -> Option<[f64; 3]> {
        find_lm(name).map(|m| [f64::from(m.pos[0]), f64::from(m.pos[1]), f64::from(m.pos[2])])
    };
    let lm_rad = |name: &str| -> Option<f64> {
        find_lm(name).map(|m| f64::from(m.radius_m)).filter(|&r| r.is_finite() && r > 1e-5)
    };
    let dist3 = |a: [f64; 3], b: [f64; 3]| -> f64 {
        let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        lm_pt("head.face.sellion"),
        lm_pt("head.face.glabella"),
        lm_pt("head.nose.tip"),
        lm_pt("head.nose.ala_l"),
        lm_pt("head.face.subnasale"),
    ) else {
        return None;
    };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        lm_pt("head.eye_l.inner"),
        lm_pt("head.eye_l.outer"),
        lm_pt("head.eye_l.lower"),
        lm_pt("head.eye_l.upper"),
    ) else {
        return None;
    };
    let (Some(cheek), Some(gon), Some(pog), Some(ul), Some(ll), Some(stom), Some(mc)) = (
        lm_pt("head.cheek_l.apex"),
        lm_pt("head.jaw.gonion_l"),
        lm_pt("head.chin.pogonion"),
        lm_pt("head.mouth.upper_mid"),
        lm_pt("head.mouth.lower_mid"),
        lm_pt("head.mouth.stomion"),
        lm_pt("head.mouth.corner_l"),
    ) else {
        return None;
    };
    let menton = lm_pt("head.face.menton").unwrap_or([0.0, pog[1] - 0.010, pog[2] - 0.010]);
    let explicit_vertex = lm_pt("head.vertex").or_else(|| lm_pt("head.face.vertex"));
    let vertex = explicit_vertex.unwrap_or([0.0, glab[1] + 0.090, glab[2] - 0.08]);
    let head_h = (vertex[1] - menton[1]).max(0.10);
    // Recover exact `HeadLandmarks::face_scale` when emitted by `landmarks.rs`, otherwise derive
    // from measured skull height (`vertex.y - menton.y` ~ 0.2301..0.2315 m on a 1.80 m adult).
    let face_scale = if explicit_vertex.is_some() {
        lm_rad("head.eyes_mid")
            .map(|r| r / 0.032)
            .unwrap_or(head_h / 0.2301)
    } else {
        head_h / 0.2301
    }
    .clamp(0.5, 1.8);
    let brow_pk = lm_pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * face_scale, glab[2]]);
    let brow_in = lm_pt("head.brow_l.inner").unwrap_or([ei[0] * 0.65, brow_pk[1] - 0.003 * face_scale, glab[2]]);
    let brow_out = lm_pt("head.brow_l.outer").unwrap_or([eo[0] + 0.008 * face_scale, brow_pk[1] - 0.004 * face_scale, eo[2]]);
    let pupil_l = lm_pt("head.eye_l.pupil")
        .unwrap_or([0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (eu[2] + el[2])]);

    let mut points = BTreeMap::new();
    for m in landmarks {
        let n = m.name.as_str();
        if n.starts_with("head.")
            && !matches!(
                n,
                "head.vertex"
                    | "head.face.vertex"
                    | "head.eyes_mid"
                    | "head.hair.trichion"
                    | "head.neck_base"
            )
        {
            points.insert(m.name.clone(), [f64::from(m.pos[0]), f64::from(m.pos[1]), f64::from(m.pos[2])]);
        }
    }
    for (k, v) in [
        ("head.face.sellion", sel),
        ("head.face.glabella", glab),
        ("head.nose.tip", tip),
        ("head.nose.ala_l", ala),
        ("head.face.subnasale", sub),
        ("head.eye_l.inner", ei),
        ("head.eye_l.outer", eo),
        ("head.eye_l.lower", el),
        ("head.eye_l.upper", eu),
        ("head.eye_l.pupil", pupil_l),
        ("head.cheek_l.apex", cheek),
        ("head.jaw.gonion_l", gon),
        ("head.chin.pogonion", pog),
        ("head.face.menton", menton),
        ("head.mouth.upper_mid", ul),
        ("head.mouth.lower_mid", ll),
        ("head.mouth.stomion", stom),
        ("head.mouth.corner_l", mc),
        ("head.brow_l.peak", brow_pk),
        ("head.brow_l.inner", brow_in),
        ("head.brow_l.outer", brow_out),
    ] {
        points.entry(k.to_owned()).or_insert(v);
    }

    let head_origin = lm_pt("bone.head")
        .or_else(|| lm_pt("body.head"))
        .or_else(|| match (lm_pt("head.face.tragion_l"), lm_pt("head.face.tragion_r")) {
            (Some(tl), Some(tr)) => Some([0.5 * (tl[0] + tr[0]), 0.5 * (tl[1] + tr[1]), 0.5 * (tl[2] + tr[2])]),
            (Some(tl), None) => Some([0.0, tl[1], tl[2]]),
            _ => None,
        })
        .unwrap_or([0.0, sel[1], gon[2]]);

    let neck_head = lm_pt("bone.neck")
        .or_else(|| lm_pt("body.neck"))
        .or_else(|| lm_pt("head.neck_base").map(|nb| [nb[0], menton[1] - 0.02 * face_scale, nb[2]]))
        .unwrap_or([0.0, menton[1] - 0.02 * face_scale, gon[2]]);

    let neck_bottom_y = lm_pt("head.neck_base")
        .map(|p| p[1])
        .or_else(|| {
            let nh = lm_pt("bone.neck").or_else(|| lm_pt("body.neck"))?;
            let supra = lm_pt("bone.chest")
                .or_else(|| lm_pt("body.chest"))
                .map_or(nh[1] - 0.30 * head_h, |c| c[1]);
            Some((0.5 * (nh[1] + supra)).min(menton[1] - 0.16 * head_h))
        })
        .unwrap_or(menton[1] - 0.25 * head_h);

    let neck_mid_radius = lm_rad("head.neck_base").unwrap_or(0.058 * face_scale);
    let neck_base_half = [neck_mid_radius * (0.064 / 0.058), neck_mid_radius * (0.060 / 0.058)];

    let head_hx = lm_rad("head.vertex")
        .unwrap_or_else(|| lm_pt("head.face.zygion_l").map_or(0.076 * face_scale, |z| z[0].abs() * 1.08));
    let head_hz = (glab[2] - head_origin[2]).max(head_hx).clamp(0.065 * face_scale, 0.140 * face_scale);

    let eye_radius = lm_rad("head.eye_l.pupil")
        .or_else(|| lm_rad("head.eye_r.pupil"))
        .or_else(|| {
            let dz = pupil_l[2] - eo[2];
            (dz > 0.004 * face_scale && dz < 0.030 * face_scale).then_some(dz)
        })
        .unwrap_or(0.012 * face_scale);
    let eye_opening = ((eo[0] - ei[0]) * (eo[0] - ei[0]) + (eo[1] - ei[1]) * (eo[1] - ei[1]))
        .sqrt()
        .max((eo[0] - ei[0]).abs());
    let eye_height = (eu[1] - el[1]).abs();

    let ear_length = lm_pt("head.ear_l.top")
        .zip(lm_pt("head.ear_l.bottom"))
        .or_else(|| lm_pt("head.ear_r.top").zip(lm_pt("head.ear_r.bottom")))
        .map(|(t, b)| dist3(t, b))
        .filter(|&d| d > 0.020)
        .unwrap_or(0.062 * face_scale);
    let ear_breadth = lm_rad("head.ear_l.rim")
        .or_else(|| lm_rad("head.ear_r.rim"))
        .map(|r| 2.0 * r)
        .or_else(|| {
            lm_pt("head.ear_l.front")
                .zip(lm_pt("head.ear_l.back"))
                .or_else(|| lm_pt("head.ear_r.front").zip(lm_pt("head.ear_r.back")))
                .map(|(f, b)| dist3(f, b))
                .filter(|&d| d > 0.010)
        })
        .unwrap_or(0.032 * face_scale);
    let ear_protrusion = lm_pt("head.ear_l.rim")
        .zip(lm_pt("head.ear_l.front").or_else(|| lm_pt("head.face.tragion_l")))
        .or_else(|| {
            lm_pt("head.ear_r.rim")
                .zip(lm_pt("head.ear_r.front").or_else(|| lm_pt("head.face.tragion_r")))
        })
        .map(|(rim, base)| (rim[0].abs() - base[0].abs()).max(0.005 * face_scale))
        .unwrap_or(0.018 * face_scale);

    Some(HeadLandmarks {
        points,
        head_origin,
        vertex,
        neck_head,
        neck_base_half,
        neck_mid_radius,
        neck_bottom_y,
        head_half: [head_hx, head_hz],
        head_square: 2.0,
        eye_radius,
        eye_opening,
        eye_height,
        nose_root: 0.014 * face_scale,
        ear_length,
        ear_breadth,
        ear_protrusion,
        ear_thickness: 0.006 * face_scale,
        face_scale,
    })
}

/// Returns `true` when `material` is treated as primary facial/body skin by FACS blendshape
/// generation (excluding hair, beard, pilus, eyes, oral/teeth/tongue/gingiva, nails, and garments).
pub(crate) fn is_skin_material(material: &str) -> bool {
    let m = material.to_ascii_lowercase();
    !(m.contains("hair")
        || m.contains("beard")
        || m.contains("pilus")
        || m.contains("eye")
        || m.contains("oral")
        || m.contains("teeth")
        || m.contains("tooth")
        || m.contains("tongue")
        || m.contains("gingiva")
        || m.contains("mouth")
        || m.contains("nail")
        || m.contains("cloth")
        || m.contains("linen")
        || m.contains("leather")
        || m.contains("bronze"))
}

/// Identifies primary skin-material vertices (excluding hair, beard, eyes, teeth, and garments).
fn skin_vertex_mask(mesh: &crate::mesh::MeshData) -> Vec<bool> {
    let mut is_skin_v = vec![false; mesh.positions.len()];
    for part in &mesh.parts {
        if !is_skin_material(&part.material) {
            continue;
        }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for &vi in &mesh.indices[s0..e0] {
            if (vi as usize) < is_skin_v.len() {
                is_skin_v[vi as usize] = true;
            }
        }
    }
    is_skin_v
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AttachKind {
    Brow,
    Lash,
    Beard,
}

pub(super) fn classify_attach_part(mat: &str) -> Option<AttachKind> {
    let m = mat.to_ascii_lowercase();
    if m.contains("brow") {
        Some(AttachKind::Brow)
    } else if m.contains("lash") {
        Some(AttachKind::Lash)
    } else if m.contains("beard")
        || m.contains("barba")
        || m.contains("mustache")
        || m.contains("stache")
        || m.contains("stubble")
    {
        Some(AttachKind::Beard)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct SkinHostTri {
    v: [usize; 3],
    p: [[f64; 3]; 3],
    centroid: [f64; 3],
    w_jaw: f64,
    is_upper_lid: bool,
    is_lower_lid: bool,
    is_lower_lip: bool,
    is_neck: bool,
}

#[derive(Clone, Copy)]
pub(super) struct AttachBinding {
    pub(super) vert: usize,
    pub(super) tri: [usize; 3],
    pub(super) bary: [f64; 3],
    pub(super) kind: AttachKind,
}

/// Compact classification tag for Stage-4b wrap cache keying (kind + card/mass flags).
pub(crate) fn attach_part_tag(mat: &str) -> Option<u8> {
    let kind = classify_attach_part(mat)?;
    let ml = mat.to_ascii_lowercase();
    let k = match kind { AttachKind::Brow => 1u8, AttachKind::Lash => 2, AttachKind::Beard => 3 };
    Some(k | (u8::from(ml.contains("card")) << 2) | (u8::from(ml.contains("mass")) << 3))
}

/// Returns the sorted, deduplicated list of vertex indices belonging to facial attachment parts
/// (`Brow`, `Lash`, `Beard`). Strictly ascending order makes `binary_search` an order-preserving
/// bijection between assembled vertex indices and compact `0..len` indices.
pub(crate) fn collect_facial_attach_verts(mesh: &crate::mesh::MeshData) -> Vec<u32> {
    let nv = mesh.positions.len();
    let mut verts = Vec::new();
    for part in &mesh.parts {
        if classify_attach_part(&part.material).is_none() {
            continue;
        }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for &vi in &mesh.indices[s0..e0] {
            if (vi as usize) < nv {
                verts.push(vi);
            }
        }
    }
    verts.sort_unstable();
    verts.dedup();
    verts
}

/// Precomputed facial skin-to-attachment barycentric bindings shared identically between
/// `sync_facial_attachment_skin_weights` (LBS) and `build_facs_morphs_and_library_for_model`
/// (blendshape delta transfer), preventing any split-brain between bone weights and morph deltas.
pub(crate) struct FacialAttachBindings(Vec<AttachBinding>);

impl FacialAttachBindings {
    /// Feeds body-relative and compact-attachment-relative binding tuples into `h` so Stage-4b
    /// cache keys stay invariant to vertex-index shifts from unrelated scalp hair/garments/props.
    /// Returns `false` if any binding references vertices outside the body or `attach_verts`.
    pub(crate) fn hash_relative_into(
        &self,
        h: &mut specula_core::hash::StableHasher,
        body_vertex_offset: u32,
        body_vertex_count: usize,
        attach_verts: &[u32],
    ) -> bool {
        let body_start = body_vertex_offset as usize;
        let body_end = body_start + body_vertex_count;
        h.write_u64(self.0.len() as u64);
        for b in &self.0 {
            let Ok(cv) = attach_verts.binary_search(&(b.vert as u32)) else {
                return false;
            };
            h.write_u32(cv as u32);
            for &t in &b.tri {
                if t < body_start || t >= body_end {
                    return false;
                }
                h.write_u32((t - body_start) as u32);
            }
            for &w in &b.bary {
                h.write_f64(w + 0.0);
            }
            h.write_u8(match b.kind {
                AttachKind::Brow => 1,
                AttachKind::Lash => 2,
                AttachKind::Beard => 3,
            });
        }
        true
    }
}

pub(super) fn closest_pt_tri_bary_f64(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> (f64, [f64; 3]) {
    let sub = |u: [f64; 3], v: [f64; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let d2_bary = |w0: f64, w1: f64, w2: f64| -> (f64, [f64; 3]) {
        let q = [
            w0 * a[0] + w1 * b[0] + w2 * c[0],
            w0 * a[1] + w1 * b[1] + w2 * c[1],
            w0 * a[2] + w1 * b[2] + w2 * c[2],
        ];
        let d = sub(p, q);
        (dot(d, d), [w0, w1, w2])
    };
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return d2_bary(1.0, 0.0, 0.0);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return d2_bary(0.0, 1.0, 0.0);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-20);
        return d2_bary(1.0 - v, v, 0.0);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return d2_bary(0.0, 0.0, 1.0);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-20);
        return d2_bary(1.0 - w, 0.0, w);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20);
        return d2_bary(0.0, 1.0 - w, w);
    }
    let inv = 1.0 / (va + vb + vc).max(1e-20);
    let v = vb * inv;
    let w = vc * inv;
    d2_bary(1.0 - v - w, v, w)
}

/// Computes deterministic barycentric host-skin triangle bindings for facial attachment parts
/// (`brows`, `lashes`, `beard`, `mustache` — strictly excluding cranial scalp hair).
fn build_facial_attachment_bindings(
    mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    rig: Option<&crate::rig::Rig>,
    is_skin_v: &[bool],
) -> Vec<AttachBinding> {
    let has_attach = mesh.parts.iter().any(|p| classify_attach_part(&p.material).is_some());
    if !has_attach || mesh.positions.is_empty() || mesh.indices.len() < 3 {
        return Vec::new();
    }
    let nv = mesh.positions.len();
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
    let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
    let ei = lm.points.get("head.eye_l.inner").copied().unwrap_or([0.016 * s, stom[1] + 0.068 * s, stom[2] - 0.012 * s]);
    let eu = lm.points.get("head.eye_l.upper").copied().unwrap_or([0.031 * s, ei[1] + 0.006 * s, ei[2] + 0.004 * s]);
    let el = lm.points.get("head.eye_l.lower").copied().unwrap_or([0.031 * s, ei[1] - 0.005 * s, ei[2] + 0.003 * s]);
    let eye_mid_y = 0.5 * (eu[1] + el[1]);
    let y_min = lm.neck_bottom_y - 0.04 * s;
    let y_max = lm.vertex[1] + 0.015 * s;

    let jaw_ids: Vec<u8> = rig.map_or_else(Vec::new, |r| {
        ["jaw", "chin", "lip_lo", "tongue"]
            .iter()
            .filter_map(|&nm| r.bones.iter().position(|b| b.name == nm).map(|i| i as u8))
            .collect()
    });
    let has_skin = mesh.joints.len() == nv && mesh.weights.len() == nv;
    let vert_jaw_w = |vi: usize| -> f64 {
        if !has_skin || jaw_ids.is_empty() {
            return if f64::from(mesh.positions[vi][1]) < stom[1] { 1.0 } else { 0.0 };
        }
        let mut w = 0.0;
        for k in 0..4 {
            if jaw_ids.contains(&mesh.joints[vi][k]) {
                w += f64::from(mesh.weights[vi][k]) / 255.0;
            }
        }
        w
    };

    // 1. Collect valid facial skin triangles (excluding oral cavity & eye socket backwalls).
    let mut host_tris: Vec<SkinHostTri> = Vec::new();
    let mut has_upper_lid_loop = false;
    let mut has_lower_lid_loop = false;
    let mut grid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
    let cell = 0.010 * s;
    let cell_of = |p: [f64; 3]| -> (i32, i32, i32) {
        (
            dmath::floor_f64(p[0] / cell) as i32,
            dmath::floor_f64(p[1] / cell) as i32,
            dmath::floor_f64(p[2] / cell) as i32,
        )
    };
    for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) {
            continue;
        }
        let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref());
        if matches!(lp, Some("face.oral_cavity" | "face.eye_socket")) {
            continue;
        }
        let pa = mesh.positions[a].map(f64::from);
        let pb = mesh.positions[b].map(f64::from);
        let pc = mesh.positions[c].map(f64::from);
        let cent = [
            (pa[0] + pb[0] + pc[0]) / 3.0,
            (pa[1] + pb[1] + pc[1]) / 3.0,
            (pa[2] + pb[2] + pc[2]) / 3.0,
        ];
        if cent[1] < y_min || cent[1] > y_max {
            continue;
        }
        let w_jaw = (vert_jaw_w(a) + vert_jaw_w(b) + vert_jaw_w(c)) / 3.0;
        let is_upper_lid = lp == Some("face.eyelid_upper");
        let is_lower_lid = lp == Some("face.eyelid_lower");
        if is_upper_lid { has_upper_lid_loop = true; }
        if is_lower_lid { has_lower_lid_loop = true; }
        let is_lower_lip = lp == Some("face.mouth_lower_lip");
        // Exclude static lower neck/throat below `menton - 18 mm` (matching `craft_v3_beard`)
        // so hanging 44 mm chin beard locks always anchor to mandibular/submental jaw skin.
        let is_neck = cent[1] < menton[1] - 0.018 * s;
        let idx = host_tris.len();
        host_tris.push(SkinHostTri {
            v: [a, b, c],
            p: [pa, pb, pc],
            centroid: cent,
            w_jaw,
            is_upper_lid,
            is_lower_lid,
            is_lower_lip,
            is_neck,
        });
        grid.entry(cell_of(cent)).or_default().push(idx);
    }
    if host_tris.is_empty() {
        return Vec::new();
    }

    type TriHit = (usize, [f64; 3], f64);
    let find_best_tri = |p: [f64; 3], max_r: f64, pred: &dyn Fn(&SkinHostTri) -> bool| -> Option<TriHit> {
        let (cx, cy, cz) = cell_of(p);
        let max_r2 = max_r * max_r;
        let mut best: Option<TriHit> = None;
        let max_rad = (dmath::ceil_f64(max_r / cell) as i32).clamp(1, 7);
        for rad in 1..=max_rad {
            for dz in -rad..=rad {
                for dy in -rad..=rad {
                    for dx in -rad..=rad {
                        if rad > 1 && dx.abs().max(dy.abs()).max(dz.abs()) < rad {
                            continue;
                        }
                        if let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                            for &tid in bucket {
                                let ht = &host_tris[tid];
                                if !pred(ht) {
                                    continue;
                                }
                                let (d2, bary) = closest_pt_tri_bary_f64(p, ht.p[0], ht.p[1], ht.p[2]);
                                if d2 <= max_r2 && best.is_none_or(|(_, _, bd2)| d2 < bd2) {
                                    best = Some((tid, bary, d2));
                                }
                            }
                        }
                    }
                }
            }
            let bound = (rad as f64 - 0.5).max(0.0) * cell;
            if best.is_some_and(|(_, _, bd2)| bd2 <= bound * bound) {
                break;
            }
        }
        best
    };

    // 2. Bind each facial attachment part (component-aware for cards vs continuous shells).
    let mut bindings: Vec<AttachBinding> = Vec::new();
    let mut seen_global = vec![false; nv];
    for part in &mesh.parts {
        let Some(kind) = classify_attach_part(&part.material) else { continue };
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        let mut local_verts: Vec<usize> = Vec::new();
        let mut adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for tri in mesh.indices[s0..e0].as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv { continue; }
            for &v in &[a, b, c] {
                if !seen_global[v] {
                    seen_global[v] = true;
                    local_verts.push(v);
                }
            }
            adj.entry(a).or_default().extend_from_slice(&[b, c]);
            adj.entry(b).or_default().extend_from_slice(&[a, c]);
            adj.entry(c).or_default().extend_from_slice(&[a, b]);
        }
        if local_verts.is_empty() {
            continue;
        }
        // Extract connected components inside this part (isolates individual hair cards `<= 64` verts).
        let mut visited: BTreeMap<usize, bool> = BTreeMap::new();
        let mut comps: Vec<Vec<usize>> = Vec::new();
        for &start in &local_verts {
            if visited.get(&start).copied().unwrap_or(false) { continue; }
            let mut stack = vec![start];
            let mut comp = Vec::new();
            visited.insert(start, true);
            while let Some(u) = stack.pop() {
                comp.push(u);
                if let Some(nbs) = adj.get(&u) {
                    for &w in nbs {
                        if !visited.get(&w).copied().unwrap_or(false) {
                            visited.insert(w, true);
                            stack.push(w);
                        }
                    }
                }
            }
            comps.push(comp);
        }

        for comp in comps {
            let is_card = comp.len() <= 64 && !part.material.to_ascii_lowercase().contains("mass");
            let (top_y, bot_y, min_x, max_x) = comp.iter().fold(
                (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY),
                |(ty, by, lx, hx), &v| {
                    let p = mesh.positions[v].map(f64::from);
                    (ty.max(p[1]), by.min(p[1]), lx.min(p[0]), hx.max(p[0]))
                },
            );
            // Distinguish true upper-lip mustache cards (`bot_y >= stom - 5.5 mm`) from multi-segment
            // trans-commissure perioral modiolus curtain cards (`top_y >= stom + 2 mm` AND
            // `bot_y <= stom - 5.5 mm`, `DISC-C6`): central philtrum mustache vertices never bind
            // across the mouth slit onto `is_lower_lip`, whereas lateral modiolus curtain stations
            // bind continuously per-vertex across `(w_head, w_jaw)` (`0.0 -> 1.0`) with zero cliff!
            let card_is_modiolus_curtain = kind == AttachKind::Beard
                && is_card
                && (max_x - min_x) <= 0.024 * s
                && top_y >= stom[1] + 0.002 * s
                && bot_y <= stom[1] - 0.0055 * s;
            let card_is_mustache = kind == AttachKind::Beard && is_card && !card_is_modiolus_curtain && {
                let (mut ax_sum, mut ry_sum, mut rz_sum, mut rn) = (0.0, 0.0, 0.0, 0usize);
                for &v in &comp {
                    let p = mesh.positions[v].map(f64::from);
                    if p[1] >= top_y - 0.002 * s {
                        ax_sum += p[0].abs();
                        ry_sum += p[1];
                        rz_sum += p[2];
                        rn += 1;
                    }
                }
                let inv_n = 1.0 / rn.max(1) as f64;
                let (root_ax, root_y, root_z) = (ax_sum * inv_n, ry_sum * inv_n, rz_sum * inv_n);
                (max_x - min_x) <= 0.036 * s
                    && root_y > stom[1] - 0.002 * s
                    && root_y <= stom[1] + 0.026 * s
                    && root_ax <= mc[0] * 1.16
                    && root_z >= mc[2] - 0.016 * s
            };

            let mut comp_hits: Vec<(usize, Option<TriHit>)> = Vec::with_capacity(comp.len());
            for &v in &comp {
                let p = mesh.positions[v].map(f64::from);
                let same_side = |ht: &SkinHostTri| -> bool {
                    if p[0].abs() <= 1e-4 { true } else { ht.centroid[0] * p[0] >= -0.0005 * s }
                };
                let hit = match kind {
                    AttachKind::Brow => find_best_tri(p, 0.018 * s, &|ht| {
                        !ht.is_neck && ht.centroid[1] >= eu[1] - 0.004 * s && same_side(ht)
                    }),
                    AttachKind::Lash => {
                        let upper = p[1] >= eye_mid_y - 0.0015 * s;
                        let strictly_same = |ht: &SkinHostTri| ht.centroid[0] * p[0] > 0.0;
                        let primary = find_best_tri(p, 0.014 * s, &|ht| {
                            strictly_same(ht)
                                && if upper {
                                    if has_upper_lid_loop { ht.is_upper_lid } else { ht.centroid[1] >= eye_mid_y - 0.001 * s }
                                } else if has_lower_lid_loop {
                                    ht.is_lower_lid
                                } else {
                                    ht.centroid[1] < eye_mid_y + 0.001 * s
                                }
                        });
                        primary.or_else(|| find_best_tri(p, 0.018 * s, &|ht| !ht.is_neck && strictly_same(ht)))
                    }
                    AttachKind::Beard => {
                        let radius = 0.065 * s;
                        let is_central_mustache = if is_card {
                            card_is_mustache && p[0].abs() <= mc[0] * 0.90
                        } else {
                            p[1] >= stom[1] + 0.003 * s
                                && p[0].abs() <= mc[0] - 0.002 * s
                                && p[2] >= mc[2] - 0.014 * s
                        };
                        if is_central_mustache {
                            find_best_tri(p, radius, &|ht| {
                                !ht.is_neck && !ht.is_lower_lip && ht.w_jaw < 0.46 && same_side(ht)
                            })
                        } else if is_card && card_is_mustache {
                            // Lateral mustache wing (`|x| > 0.90 * mc[0]`): keep upper stations off
                            // `is_lower_lip` without any discontinuous `w_jaw < 0.42` Voronoi cliff!
                            find_best_tri(p, radius, &|ht| {
                                !ht.is_neck && (!ht.is_lower_lip || p[1] < stom[1] - 0.001 * s) && same_side(ht)
                            })
                        } else if card_is_modiolus_curtain && p[0].abs() <= mc[0] * 0.92 && p[1] >= stom[1] + 0.001 * s {
                            find_best_tri(p, radius, &|ht| !ht.is_neck && !ht.is_lower_lip && same_side(ht))
                        } else {
                            find_best_tri(p, radius, &|ht| !ht.is_neck && same_side(ht))
                        }
                    }
                };
                comp_hits.push((v, hit));
            }

            // Cheek/jaw beard card vertices within `<= 16 mm` of skin and above `menton - 4 mm`
            // (and ALL stations of trans-commissure modiolus curtain ribbons above `menton - 4 mm`)
            // bind directly to their nearest valid cheek/jaw skin triangle rather than snapping
            // wholesale onto a single mandibular root hit.
            let sub_menton_y = menton[1] - 0.004 * s;
            let near_r2 = if card_is_modiolus_curtain {
                (0.024 * s) * (0.024 * s)
            } else {
                (0.016 * s) * (0.016 * s)
            };
            let hang_r2 = (0.014 * s) * (0.014 * s);
            let mandib_hit = if kind == AttachKind::Beard && is_card {
                comp_hits
                    .iter()
                    .filter_map(|&(_, h)| h)
                    .filter(|h| h.2 <= near_r2)
                    .min_by(|a, b| {
                        host_tris[a.0].centroid[1]
                            .total_cmp(&host_tris[b.0].centroid[1])
                            .then_with(|| a.2.total_cmp(&b.2))
                    })
                    .or_else(|| {
                        comp_hits
                            .iter()
                            .filter_map(|&(_, h)| h)
                            .min_by(|a, b| a.2.total_cmp(&b.2))
                    })
            } else {
                None
            };
            for (v, hit_opt) in comp_hits {
                let py = f64::from(mesh.positions[v][1]);
                let is_hanging_tip = kind == AttachKind::Beard
                    && is_card
                    && ((py < sub_menton_y && hit_opt.is_none_or(|h| h.2 > hang_r2))
                        || hit_opt.is_none_or(|h| h.2 > near_r2));
                let chosen = if is_hanging_tip {
                    mandib_hit.or(hit_opt)
                } else {
                    hit_opt.or(mandib_hit)
                };
                if let Some((tid, bary, _)) = chosen {
                    bindings.push(AttachBinding { vert: v, tri: host_tris[tid].v, bary, kind });
                }
            }
        }
    }
    bindings
}

/// Synchronizes `BONE_JAW` / facial skin weights on beard/mustache attachment vertices directly
/// from their host facial skin triangle so `solve_hybrid` (and pure LBS) moves beard + cheek/jaw
/// skin in 100% lockstep with zero jaw-open shear or detached islands, returning the computed
/// bindings for reuse by [`build_facs_morphs_and_library_for_model`].
pub(crate) fn sync_facial_attachment_skin_weights(
    mesh: &mut crate::mesh::MeshData,
    landmarks: &[crate::recipe::ModelLandmark],
    head_landmarks: Option<&HeadLandmarks>,
    rig: Option<&crate::rig::Rig>,
) -> Option<FacialAttachBindings> {
    let nv = mesh.positions.len();
    if !mesh.parts.iter().any(|p| classify_attach_part(&p.material).is_some()) {
        return None;
    }
    let fallback_lm;
    let lm = match head_landmarks {
        Some(h) => h,
        None => {
            fallback_lm = extract_head_landmarks(landmarks)?;
            &fallback_lm
        }
    };
    let is_skin_v = skin_vertex_mask(mesh);
    let bindings = build_facial_attachment_bindings(mesh, lm, rig, &is_skin_v);
    if bindings.is_empty() {
        return None;
    }
    if mesh.joints.len() == nv && mesh.weights.len() == nv {
        let src_joints = mesh.joints.clone();
        let src_weights = mesh.weights.clone();
        let s = lm.face_scale.max(0.5);
        let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
        let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
        let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
        let mut is_lo_lip_v = vec![false; nv];
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            if mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) == Some("face.mouth_lower_lip") {
                for &vi in tri { if (vi as usize) < nv { is_lo_lip_v[vi as usize] = true; } }
            }
        }
        let kcell = 0.008 * s;
        let kkey = |p: [f64; 3]| (
            dmath::floor_f64(p[0] / kcell) as i32,
            dmath::floor_f64(p[1] / kcell) as i32,
            dmath::floor_f64(p[2] / kcell) as i32,
        );
        let mut sk_kgrid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
        for (sv, &sk) in is_skin_v.iter().enumerate().take(nv) {
            if !sk { continue; }
            let p = mesh.positions[sv].map(f64::from);
            if p[1] >= menton[1] - 0.016 * s && p[1] <= stom[1] + 0.034 * s && p[0].abs() <= 0.078 * s {
                sk_kgrid.entry(kkey(p)).or_default().push(sv);
            }
        }
        let kr = 0.0075 * s;
        let kr2 = kr * kr;
        for b in &bindings {
            // Sync LBS bone skinning weights from the bound host skin triangle for ALL facial
            // attachments (`Beard`, `Brow`, `Lash`), plus smooth 7.5 mm 3D Wendland kernel
            // interpolation across the perioral modiolus & cheek border (`DISC-C6`) so multi-segment
            // curtain stations inherit continuous `(w_head, w_jaw)` ramps with zero Voronoi step!
            let mut tri_acc: BTreeMap<u8, f64> = BTreeMap::new();
            for (k, &sv) in b.tri.iter().enumerate() {
                let bw = b.bary[k];
                if bw <= 1e-8 { continue; }
                for slot in 0..4 {
                    let w = f64::from(src_weights[sv][slot]);
                    if w > 0.0 {
                        *tri_acc.entry(src_joints[sv][slot]).or_insert(0.0) += bw * w;
                    }
                }
            }
            let p = mesh.positions[b.vert].map(f64::from);
            let mut acc = tri_acc.clone();
            if b.kind == AttachKind::Beard
                && p[1] >= menton[1] - 0.008 * s
                && p[1] <= stom[1] + 0.028 * s
                && p[0].abs() <= 0.070 * s
            {
                let skip_lo = p[0].abs() <= mc[0] * 0.88 && p[1] >= stom[1] - 0.001 * s;
                let (cx, cy, cz) = kkey(p);
                let mut kern_acc: BTreeMap<u8, f64> = BTreeMap::new();
                let mut kw_sum = 0.0f64;
                for dz in -1..=1 {
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            if let Some(bucket) = sk_kgrid.get(&(cx + dx, cy + dy, cz + dz)) {
                                for &sv in bucket {
                                    if skip_lo && is_lo_lip_v[sv] { continue; }
                                    let sp = mesh.positions[sv].map(f64::from);
                                    if p[0].abs() > 1e-4 && sp[0] * p[0] < -0.0005 * s { continue; }
                                    let d2 = (p[0] - sp[0]) * (p[0] - sp[0])
                                        + (p[1] - sp[1]) * (p[1] - sp[1])
                                        + (p[2] - sp[2]) * (p[2] - sp[2]);
                                    if d2 < kr2 {
                                        let u = 1.0 - d2 / kr2;
                                        let kw = u * u;
                                        kw_sum += kw;
                                        for slot in 0..4 {
                                            let w = f64::from(src_weights[sv][slot]);
                                            if w > 0.0 {
                                                *kern_acc.entry(src_joints[sv][slot]).or_insert(0.0) += kw * w;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let tri_sum: f64 = tri_acc.values().sum();
                let kern_sum: f64 = kern_acc.values().sum();
                if kw_sum > 1e-6 && tri_sum > 1e-6 && kern_sum > 1e-6 {
                    acc.clear();
                    for (&jb, &tw) in &tri_acc {
                        *acc.entry(jb).or_insert(0.0) += 0.35 * (tw / tri_sum) * 255.0;
                    }
                    for (&jb, &kw) in &kern_acc {
                        *acc.entry(jb).or_insert(0.0) += 0.65 * (kw / kern_sum) * 255.0;
                    }
                }
            }
            if acc.is_empty() {
                continue;
            }
            let mut pairs: Vec<(u8, f64)> = acc.into_iter().collect();
            pairs.sort_by(|a, c| c.1.total_cmp(&a.1).then_with(|| a.0.cmp(&c.0)));
            pairs.truncate(4);
            let sum: f64 = pairs.iter().map(|(_, w)| *w).sum();
            if sum <= 1e-6 {
                continue;
            }
            let mut out_j = [0u8; 4];
            let mut out_w = [0u8; 4];
            let mut rem: i32 = 255;
            let last = pairs.len() - 1;
            for (i, &(bone, w)) in pairs.iter().enumerate() {
                out_j[i] = bone;
                if i == last {
                    out_w[i] = rem.clamp(0, 255) as u8;
                } else {
                    let q = (dmath::round_f64(w / sum * 255.0) as i32).clamp(0, rem);
                    out_w[i] = q as u8;
                    rem -= q;
                }
            }
            mesh.joints[b.vert] = out_j;
            mesh.weights[b.vert] = out_w;
        }
    }
    Some(FacialAttachBindings(bindings))
}

/// Builds the legacy 10-channel procedural morphs (`FACS_MORPH_NAMES` + `GRIP_MORPH_NAMES`) on
/// `mesh` (preserved for backward compatibility).
#[allow(dead_code, reason = "kept for backward-compatible callers; recipe.rs uses build_facs_morphs_and_library_for_model")]
pub(crate) fn build_facs_morphs_for_model(
    mesh: &crate::mesh::MeshData,
    landmarks: &[crate::recipe::ModelLandmark],
    rig: Option<&crate::rig::Rig>,
) -> Vec<MorphTarget> {
    build_facs_morphs_and_library_for_model(mesh, landmarks, rig, None).0
}

/// Precomputed Stage-4a body-local FACS rest deltas (legacy 10-channel morphs + full 66-atomic
/// & 13-corrective [`BlendshapeLibrary`]), indexed strictly into the body-only assembled sub-mesh
/// (`0..body_vertex_count`), with ZERO dependence on hair, beard, brows, lashes, garments, props,
/// or materials.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BodyFacsRestDeltas {
    pub(crate) legacy: Vec<MorphTarget>,
    pub(crate) library: BlendshapeLibrary,
    pub(crate) body_vertex_count: usize,
}

impl BodyFacsRestDeltas {
    /// Reclaims excess `Vec` over-allocation before retaining in the byte-budgeted stage cache.
    pub(crate) fn shrink_to_fit(&mut self) {
        self.legacy.shrink_to_fit();
        for m in &mut self.legacy {
            m.deltas.shrink_to_fit();
        }
        self.library.atomic.shrink_to_fit();
        for m in &mut self.library.atomic {
            m.deltas.shrink_to_fit();
        }
        self.library.correctives.shrink_to_fit();
        for c in &mut self.library.correctives {
            c.drivers.shrink_to_fit();
            c.deltas.shrink_to_fit();
        }
    }

    /// Exact heap byte footprint for strict byte-budgeted stage caching.
    pub(crate) fn heap_bytes(&self) -> usize {
        let mt_bytes = |m: &MorphTarget| {
            m.name.capacity() + m.deltas.capacity() * std::mem::size_of::<MorphDelta>()
        };
        let mut bytes = self.legacy.capacity() * std::mem::size_of::<MorphTarget>();
        for m in &self.legacy {
            bytes += mt_bytes(m);
        }
        bytes += self.library.atomic.capacity() * std::mem::size_of::<MorphTarget>();
        for m in &self.library.atomic {
            bytes += mt_bytes(m);
        }
        bytes += self.library.correctives.capacity() * std::mem::size_of::<crate::morph::CorrectiveTarget>();
        for c in &self.library.correctives {
            bytes += c.name.capacity()
                + c.drivers.capacity() * std::mem::size_of::<crate::morph::CorrectiveDriver>()
                + c.deltas.capacity() * std::mem::size_of::<MorphDelta>();
        }
        bytes
    }
}

/// Compact Stage-4b attachment-only morph deltas (`Brow`/`Lash`/`Beard`), indexed by compact
/// facial-attachment vertex ID (`0..attach_verts.len()`). Avoids duplicating Stage-4a body deltas
/// (~200–600 KB instead of ~25 MB per cached wrap entry) and stays invariant to vertex shifts from
/// unrelated scalp hair, garments, or props.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AttachmentFacsDeltas {
    pub(crate) legacy: Vec<Vec<MorphDelta>>,
    pub(crate) atomic: Vec<Vec<MorphDelta>>,
    pub(crate) correctives: Vec<Vec<MorphDelta>>,
}

impl AttachmentFacsDeltas {
    /// Exact heap byte footprint for strict byte-budgeted stage caching.
    pub(crate) fn heap_bytes(&self) -> usize {
        let vec_bytes = |vv: &[Vec<MorphDelta>]| -> usize {
            std::mem::size_of_val(vv)
                + vv.iter().map(|v| v.capacity() * std::mem::size_of::<MorphDelta>()).sum::<usize>()
        };
        vec_bytes(&self.legacy) + vec_bytes(&self.atomic) + vec_bytes(&self.correctives) + 64
    }
}

/// Extracts ONLY the post-Stage-4a attachment delta suffixes from a Stage-4b output, remapping
/// assembled vertex indices into compact `0..attach_verts.len()` indices. Returns `None` if any
/// attachment vertex overlaps the body range or falls outside `attach_verts`.
pub(crate) fn extract_attachment_deltas(
    stage4a: &BodyFacsRestDeltas,
    body_vertex_offset: u32,
    legacy: &[MorphTarget],
    library: &BlendshapeLibrary,
    attach_verts: &[u32],
) -> Option<AttachmentFacsDeltas> {
    let body_end = body_vertex_offset.checked_add(stage4a.body_vertex_count as u32)?;
    if attach_verts.iter().any(|&v| v >= body_vertex_offset && v < body_end) {
        return None;
    }
    if legacy.len() != stage4a.legacy.len()
        || library.atomic.len() != stage4a.library.atomic.len()
        || library.correctives.len() != stage4a.library.correctives.len()
    {
        return None;
    }
    let slice_compact = |full: &[MorphDelta], base_len: usize| -> Option<Vec<MorphDelta>> {
        if full.len() < base_len {
            return None;
        }
        let suffix = &full[base_len..];
        let mut out = Vec::with_capacity(suffix.len());
        for d in suffix {
            let cv = attach_verts.binary_search(&d.vert).ok()? as u32;
            out.push(MorphDelta { vert: cv, dpos: d.dpos, dnrm: d.dnrm });
        }
        out.shrink_to_fit();
        Some(out)
    };
    let mut leg_out = Vec::with_capacity(legacy.len());
    for (m, base) in legacy.iter().zip(&stage4a.legacy) {
        leg_out.push(slice_compact(&m.deltas, base.deltas.len())?);
    }
    let mut atm_out = Vec::with_capacity(library.atomic.len());
    for (m, base) in library.atomic.iter().zip(&stage4a.library.atomic) {
        atm_out.push(slice_compact(&m.deltas, base.deltas.len())?);
    }
    let mut cor_out = Vec::with_capacity(library.correctives.len());
    for (c, base) in library.correctives.iter().zip(&stage4a.library.correctives) {
        cor_out.push(slice_compact(&c.deltas, base.deltas.len())?);
    }
    Some(AttachmentFacsDeltas { legacy: leg_out, atomic: atm_out, correctives: cor_out })
}

/// Composes cached Stage-4a body deltas (offset by `body_vertex_offset`) with cached Stage-4b
/// attachment-only deltas (remapped through `attach_verts`), producing bit-identical morphs in ~2 ms.
pub(crate) fn compose_stage4a_with_cached_attachments(
    stage4a: &BodyFacsRestDeltas,
    body_vertex_offset: u32,
    cached: &AttachmentFacsDeltas,
    attach_verts: &[u32],
) -> (Vec<MorphTarget>, Option<BlendshapeLibrary>) {
    let merge_one = |base: &[MorphDelta], extra: &[MorphDelta]| -> Vec<MorphDelta> {
        let mut out = Vec::with_capacity(base.len() + extra.len());
        if body_vertex_offset == 0 {
            out.extend_from_slice(base);
        } else {
            for d in base {
                out.push(MorphDelta { vert: d.vert + body_vertex_offset, dpos: d.dpos, dnrm: d.dnrm });
            }
        }
        for d in extra {
            out.push(MorphDelta { vert: attach_verts[d.vert as usize], dpos: d.dpos, dnrm: d.dnrm });
        }
        out
    };
    let legacy: Vec<MorphTarget> = stage4a.legacy.iter().zip(&cached.legacy)
        .map(|(m, ex)| MorphTarget { name: m.name.clone(), deltas: merge_one(&m.deltas, ex) })
        .collect();
    let atomic: Vec<MorphTarget> = stage4a.library.atomic.iter().zip(&cached.atomic)
        .map(|(m, ex)| MorphTarget { name: m.name.clone(), deltas: merge_one(&m.deltas, ex) })
        .collect();
    let correctives: Vec<crate::morph::CorrectiveTarget> = stage4a.library.correctives.iter().zip(&cached.correctives)
        .map(|(c, ex)| crate::morph::CorrectiveTarget {
            name: c.name.clone(),
            drivers: c.drivers.clone(),
            deltas: merge_one(&c.deltas, ex),
        })
        .collect();
    (legacy, Some(BlendshapeLibrary { atomic, correctives }))
}

/// Stage 4a: computes all legacy + 66-atomic + 13-corrective elastic PBD FACS morph deltas in
/// **body-local vertex indices** strictly from the body-only sub-mesh (`body_mesh`), head
/// landmarks, and base body rig — with ZERO dependence on hair, beard, brows, lashes, garments,
/// props, or materials.
pub(crate) fn build_body_facs_rest_deltas(
    body_mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    base_rig: Option<&crate::rig::Rig>,
) -> Option<BodyFacsRestDeltas> {
    if !lm.points.contains_key("head.face.sellion") || !lm.points.contains_key("head.mouth.stomion") {
        return None;
    }
    let is_skin_v = skin_vertex_mask(body_mesh);

    // 1 & 2. Legacy 8 FACS + full 66-atomic/13-corrective BlendshapeLibrary are 100% independent
    //        after hand/body PSD extraction — solve both elastic PBD pipelines concurrently via
    //        `std::thread::scope` with deterministic merge order (100% bit-exact!).
    let mut legacy = build_facs_morphs(&body_mesh.positions, &body_mesh.normals, lm);
    let (grip_l, grip_r) = base_rig
        .map(|r| build_grip_pad_pair(body_mesh, r, &is_skin_v))
        .unwrap_or_else(|| (Vec::new(), Vec::new()));
    let grip_l_leg = grip_l.clone();
    let grip_r_leg = grip_r.clone();

    let (eye_centers, eye_radii) = super::elastic_face::measure_eyeball_spheres(body_mesh, lm);
    let mut atomic = build_atomic_66_shapes(body_mesh, lm, base_rig, &is_skin_v, eye_centers[0], eye_radii[0]);
    // Inject hand PSD targets into slots 56..60 (`handGripPadL/R`, `thumbOpposeWebL/R`)
    // and body PSD targets into slots 60..66 (`wristTwistPadL/R`, `shoulderRaisePadL/R`, `hipFlexPadL/R`).
    atomic[56].deltas = grip_l;
    atomic[57].deltas = grip_r;
    if let Some(r) = base_rig {
        let (web_l, web_r) = build_thumb_oppose_web_pair(body_mesh, r, &is_skin_v);
        atomic[58].deltas = web_l;
        atomic[59].deltas = web_r;
        let [wrist_l, wrist_r, shoulder_l, shoulder_r, hip_l, hip_r] =
            build_body_psd_6_shapes(body_mesh, r, &is_skin_v);
        atomic[60].deltas = wrist_l;
        atomic[61].deltas = wrist_r;
        atomic[62].deltas = shoulder_l;
        atomic[63].deltas = shoulder_r;
        atomic[64].deltas = hip_l;
        atomic[65].deltas = hip_r;
    }
    for mt in &mut atomic {
        mt.deltas.retain(|d| is_skin_v.get(d.vert as usize).copied().unwrap_or(false));
    }

    let (mut correctives, ()) = crate::build_pool::join(
        || super::elastic_face::solve_blendshape_library_elastic(body_mesh, lm, base_rig, &is_skin_v, &mut atomic),
        || {
            super::elastic_face::relax_facs_morphs_elastic(body_mesh, lm, base_rig, &is_skin_v, &mut legacy);
            if !grip_l_leg.is_empty() {
                legacy.push(MorphTarget { name: "grip_pad_l".to_owned(), deltas: grip_l_leg });
            }
            if !grip_r_leg.is_empty() {
                legacy.push(MorphTarget { name: "grip_pad_r".to_owned(), deltas: grip_r_leg });
            }
            for mt in &mut legacy {
                mt.deltas.retain(|d| is_skin_v.get(d.vert as usize).copied().unwrap_or(false));
            }
        },
    );

    // 2a. Seal the `__specula_oral` seam 100% watertight on EVERY morph target (`legacy`, `atomic`,
    //     `correctives`): copy exact `(dpos, dnrm)` from each coincident outer `m_roll` vertex
    //     (`dist_sq < 1e-10`) onto `__specula_oral` `ring 0` and smoothly attenuate interior
    //     collar vertices by rest distance from `m_roll` so deep throat stays anchored.
    let oral_ring0 = propagate_oral_boundary_morphs(
        body_mesh,
        &is_skin_v,
        lm.face_scale.max(0.5),
        &mut legacy,
        &mut atomic,
        &mut correctives,
    );

    // 2b. Contract the lateral buccal walls of the separate `__specula_oral` submesh (`ring >= 1`
    //     strictly — NEVER pulling `ring 0` away from `m_roll`!) inward & slightly backward during
    //     pursed mouth shapes (`mouthFunnel`, `mouthPucker`, and their `corr_jawOpen_*` correctives),
    //     merged & deduplicated cleanly by `vert` index against `propagate_oral_boundary_morphs`.
    tuck_oral_cavity_for_pursed_shapes(body_mesh, lm, &oral_ring0, &mut atomic, &mut correctives);

    let mut out = BodyFacsRestDeltas {
        legacy,
        library: BlendshapeLibrary { atomic, correctives },
        body_vertex_count: body_mesh.positions.len(),
    };
    out.shrink_to_fit();
    Some(out)
}

/// Stage 4b: fast post-assembly pass that remaps cached body-local Stage-4a FACS deltas by
/// `body_vertex_offset` into `assembled_mesh` (`lods[0]`) and executes surface-frame wrap
/// transfer (`pilus_wrap::transfer_wrapped_deltas`), AU4 brow cushion, and posed-LBS beard
/// clearance (`enforce_beard_posed_skin_clearance` / `pilus_wrap::enforce_cheek_jaw_posed_wrap_clearance`)
/// on the current beard/brow/lash attachments.
pub(crate) fn remap_and_wrap_facs_to_assembled(
    stage4a: &BodyFacsRestDeltas,
    body_vertex_offset: u32,
    assembled_mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    rig: Option<&crate::rig::Rig>,
    precomputed_attach: Option<&FacialAttachBindings>,
) -> (Vec<MorphTarget>, Option<BlendshapeLibrary>) {
    let mut legacy = stage4a.legacy.clone();
    let mut atomic = stage4a.library.atomic.clone();
    let mut correctives = stage4a.library.correctives.clone();

    if body_vertex_offset != 0 {
        for mt in &mut legacy {
            for d in &mut mt.deltas {
                d.vert += body_vertex_offset;
            }
        }
        for mt in &mut atomic {
            for d in &mut mt.deltas {
                d.vert += body_vertex_offset;
            }
        }
        for ct in &mut correctives {
            for d in &mut ct.deltas {
                d.vert += body_vertex_offset;
            }
        }
    }

    let is_skin_v = skin_vertex_mask(assembled_mesh);

    // 3. Deterministic surface-frame wrapped skin-to-attachment morph-delta transfer onto facial
    //    attachments (`brows`, `lashes`, `beard`, `mustache`; strictly excluding cranial scalp hair).
    let owned_bindings;
    let bindings: &[AttachBinding] = match precomputed_attach {
        Some(b) => &b.0,
        None => {
            owned_bindings = build_facial_attachment_bindings(assembled_mesh, lm, rig, &is_skin_v);
            &owned_bindings
        }
    };
    if !bindings.is_empty() {
        let nv = assembled_mesh.positions.len();
        let s = lm.face_scale.max(0.5);
        let wrap_data = super::pilus_wrap::build_wrap_skin_data(assembled_mesh, &is_skin_v, bindings);
        let mut all_delta_vecs: Vec<&mut Vec<MorphDelta>> = Vec::with_capacity(legacy.len() + atomic.len() + correctives.len());
        for mt in &mut legacy { all_delta_vecs.push(&mut mt.deltas); }
        for mt in &mut atomic { all_delta_vecs.push(&mut mt.deltas); }
        for ct in &mut correctives { all_delta_vecs.push(&mut ct.deltas); }
        crate::build_pool::parallel_slices_mut(&mut all_delta_vecs, 1, 12, |_, chunk| {
            let mut scratch = vec![([0.0f32; 3], [0.0f32; 3]); nv];
            let mut touched = Vec::with_capacity(4096);
            for deltas in chunk {
                super::pilus_wrap::transfer_wrapped_deltas(assembled_mesh, &wrap_data, bindings, s, deltas, &mut scratch, &mut touched);
            }
        });
        // Continuous spatial Wendland morph-delta smoothing across overlapping perioral/modiolus/cheek
        // beard cards (`DISC-C6`): prevents adjacent cards straddling host-triangle edges from
        // scissoring apart into 1–5 px tear slits during `SHOUTING RAGE` or `Viseme::O`, while
        // keeping central upper-lip mustache (`y >= stom`) decoupled from central lower-lip chin
        // (`y < stom`) inside `|x| <= 0.88 * mc[0]` and touching ONLY attachment suffix entries.
        {
            let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
            let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
            let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
            let sr = 0.0068 * s;
            let sr2 = sr * sr;
            let scell = sr;
            let skey = |p: [f64; 3]| (
                dmath::floor_f64(p[0] / scell) as i32,
                dmath::floor_f64(p[1] / scell) as i32,
                dmath::floor_f64(p[2] / scell) as i32,
            );
            let mut pverts: Vec<usize> = Vec::new();
            let mut pgrid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
            for b in bindings {
                if b.kind != AttachKind::Beard { continue; }
                let p = assembled_mesh.positions[b.vert].map(f64::from);
                if p[1] >= menton[1] - 0.008 * s && p[1] <= stom[1] + 0.028 * s && p[0].abs() <= 0.068 * s {
                    let idx = pverts.len();
                    pverts.push(b.vert);
                    pgrid.entry(skey(p)).or_default().push(idx);
                }
            }
            if pverts.len() >= 2 {
                let mut nbs: Vec<Vec<(usize, f32)>> = vec![Vec::new(); pverts.len()];
                let mut is_pvert = vec![usize::MAX; nv];
                for (i, &vi) in pverts.iter().enumerate() {
                    is_pvert[vi] = i;
                    let pi = assembled_mesh.positions[vi].map(f64::from);
                    let (cx, cy, cz) = skey(pi);
                    let ci_slit = pi[0].abs() <= mc[0] * 0.88;
                    let ci_up = pi[1] >= stom[1];
                    for dz in -1..=1 {
                        for dy in -1..=1 {
                            for dx in -1..=1 {
                                if let Some(bucket) = pgrid.get(&(cx + dx, cy + dy, cz + dz)) {
                                    for &j in bucket {
                                        if i == j { continue; }
                                        let pj = assembled_mesh.positions[pverts[j]].map(f64::from);
                                        if pi[0].abs() > 1e-4 && pi[0] * pj[0] < -0.0004 * s { continue; }
                                        if (ci_slit || pj[0].abs() <= mc[0] * 0.88) && (ci_up != (pj[1] >= stom[1])) {
                                            continue;
                                        }
                                        let d2 = (pi[0] - pj[0]) * (pi[0] - pj[0])
                                            + (pi[1] - pj[1]) * (pi[1] - pj[1])
                                            + (pi[2] - pj[2]) * (pi[2] - pj[2]);
                                        if d2 < sr2 && nbs[i].len() < 64 {
                                            let u = 1.0 - d2 / sr2;
                                            nbs[i].push((j, (u * u) as f32));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let smooth_deltas = |deltas: &mut [MorphDelta]| {
                    let mut cur = vec![[0.0f32; 3]; pverts.len()];
                    let mut slot = vec![usize::MAX; pverts.len()];
                    let mut any = false;
                    for (di, d) in deltas.iter().enumerate() {
                        let vi = d.vert as usize;
                        if vi < nv && is_pvert[vi] != usize::MAX {
                            let pi = is_pvert[vi];
                            cur[pi] = d.dpos;
                            slot[pi] = di;
                            any = true;
                        }
                    }
                    if !any { return; }
                    for (i, &di) in slot.iter().enumerate() {
                        if di == usize::MAX || nbs[i].is_empty() { continue; }
                        let (mut sx, mut sy, mut sz, mut sw) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                        for &(j, w) in &nbs[i] {
                            sx += cur[j][0] * w;
                            sy += cur[j][1] * w;
                            sz += cur[j][2] * w;
                            sw += w;
                        }
                        if sw > 1e-5 {
                            let inv = 1.0 / sw;
                            deltas[di].dpos[0] = cur[i][0] * 0.58 + (sx * inv) * 0.42;
                            deltas[di].dpos[1] = cur[i][1] * 0.58 + (sy * inv) * 0.42;
                            deltas[di].dpos[2] = cur[i][2] * 0.58 + (sz * inv) * 0.42;
                        }
                    }
                };
                for mt in &mut atomic { smooth_deltas(&mut mt.deltas); }
                for ct in &mut correctives { smooth_deltas(&mut ct.deltas); }
            }
        }
        // Subtle anterior (+Z) furrow cushion on 3D brow cards (`AttachKind::Brow`) during
        // `browDownL/R` (AU4) so brow hairs stay cleanly ahead of corrugated supraorbital skin
        // during heavy `SHOUTING RAGE` (`brows_shout.host_poking_out_pct <= 2.5%`, `au4_float <= 2.4 mm`).
        {
            let s = lm.face_scale.max(0.5);
            let mut is_brow_v = vec![false; nv];
            for part in &assembled_mesh.parts {
                if classify_attach_part(&part.material) != Some(AttachKind::Brow) {
                    continue;
                }
                let s0 = part.first_index as usize;
                let e0 = (s0 + part.index_count as usize).min(assembled_mesh.indices.len());
                for &vi in &assembled_mesh.indices[s0..e0] {
                    if (vi as usize) < nv {
                        is_brow_v[vi as usize] = true;
                    }
                }
            }
            for mt in atomic.iter_mut().filter(|m| m.name == "browDownL" || m.name == "browDownR") {
                for d in &mut mt.deltas {
                    let vi = d.vert as usize;
                    if vi < nv && is_brow_v[vi] {
                        let drop_w = (f64::from(-d.dpos[1]) / (0.0040 * s)).clamp(0.0, 1.0);
                        let ax = f64::from(assembled_mesh.positions[vi][0]).abs();
                        let med_t = ((ax - 0.011 * s) / (0.008 * s)).clamp(0.0, 1.0);
                        let med_w = 1.0 - med_t * med_t * (3.0 - 2.0 * med_t);
                        // Gentle forward clearance cushion keeping 3D brow cards ahead of the
                        // +3.8 mm corrugated belly without floating roots (`au4_root_float <= 3 mm`).
                        d.dpos[2] += ((0.00045 + 0.00040 * med_w) * s * drop_w) as f32;
                    }
                }
            }
            if let Some(leg_au4) = legacy.get_mut(1) {
                for d in &mut leg_au4.deltas {
                    let vi = d.vert as usize;
                    if vi < nv && is_brow_v[vi] {
                        let drop_w = (f64::from(-d.dpos[1]) / (0.0024 * s)).clamp(0.0, 1.0);
                        d.dpos[2] += (0.00075 * s * drop_w) as f32;
                    }
                }
            }
        }
        if let Some(r) = rig {
            enforce_beard_posed_skin_clearance(assembled_mesh, lm, r, &is_skin_v, bindings, &mut atomic, &mut correctives);
        }
    }

    let library = BlendshapeLibrary { atomic, correctives };
    (legacy, Some(library))
}

/// Builds BOTH the legacy 10-channel `Vec<MorphTarget>` AND the full 73-shape
/// [`BlendshapeLibrary`] (60 split L/R atomic shapes + 13 nonlinear elastic corrective combos)
/// in a single deterministic pass on `lods[0]` using an explicit [`HeadLandmarks`].
pub(crate) fn build_facs_morphs_and_library_with_head_landmarks(
    mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    rig: Option<&crate::rig::Rig>,
    precomputed_attach: Option<&FacialAttachBindings>,
) -> (Vec<MorphTarget>, Option<BlendshapeLibrary>) {
    let Some(stage4a) = build_body_facs_rest_deltas(mesh, lm, rig) else {
        return (Vec::new(), None);
    };
    remap_and_wrap_facs_to_assembled(&stage4a, 0, mesh, lm, rig, precomputed_attach)
}

/// Builds BOTH the legacy 10-channel `Vec<MorphTarget>` AND the full 73-shape
/// [`BlendshapeLibrary`] (60 split L/R atomic shapes + 13 nonlinear elastic corrective combos)
/// in a single deterministic pass on `lods[0]`, extracting [`HeadLandmarks`] from `landmarks`.
pub(crate) fn build_facs_morphs_and_library_for_model(
    mesh: &crate::mesh::MeshData,
    landmarks: &[crate::recipe::ModelLandmark],
    rig: Option<&crate::rig::Rig>,
    precomputed_attach: Option<&FacialAttachBindings>,
) -> (Vec<MorphTarget>, Option<BlendshapeLibrary>) {
    let Some(lm) = extract_head_landmarks(landmarks) else {
        return (Vec::new(), None);
    };
    build_facs_morphs_and_library_with_head_landmarks(mesh, &lm, rig, precomputed_attach)
}

/// Deterministic orthonormal triangle TBN frame `(t, b, n)` in `f64`.
#[inline]
fn tri_tbn_frame(pa: [f64; 3], pb: [f64; 3], pc: [f64; 3]) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
    let e1 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
    let e2 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
    let l1 = (e1[0] * e1[0] + e1[1] * e1[1] + e1[2] * e1[2]).sqrt();
    if l1 <= 1e-12 {
        return None;
    }
    let t = [e1[0] / l1, e1[1] / l1, e1[2] / l1];
    let cr = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let ln = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
    if ln <= 1e-12 {
        return None;
    }
    let n = [cr[0] / ln, cr[1] / ln, cr[2] / ln];
    let b = [n[1] * t[2] - n[2] * t[1], n[2] * t[0] - n[0] * t[2], n[0] * t[1] - n[1] * t[0]];
    Some((t, b, n))
}

/// Seals the `__specula_oral` (`TAG_ORAL`) submesh 100% watertight against the outer face mesh's
/// `m_roll` boundary on every morph target (`legacy`, `atomic`, `correctives`):
/// - Identifies `__specula_oral` `ring 0` vertices geometrically coincident (`dist_sq < 1e-10`)
///   with outer skin (`is_skin_v`) vertices.
/// - Copies exact `(dpos, dnrm)` onto `ring 0` (`1.00×`), and smoothly attenuates interior rings
///   (`ring 1..=3`) by rest Euclidean distance from `m_roll` so the immediate `m_roll -> m_cav`
///   collar tracks at `~0.82–0.92×` (zero vertical sawtooth wall in SHOUT) while deep pharynx
///   stays anchored at `0.0×`.
fn propagate_oral_boundary_morphs(
    mesh: &crate::mesh::MeshData,
    is_skin_v: &[bool],
    face_scale: f64,
    legacy: &mut [MorphTarget],
    atomic: &mut [MorphTarget],
    correctives: &mut [crate::morph::CorrectiveTarget],
) -> Vec<bool> {
    let nv = mesh.positions.len();
    let mut is_oral_v = vec![false; nv];
    let mut oral_adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut any_oral = false;
    for part in &mesh.parts {
        if !part.material.to_ascii_lowercase().contains("oral") {
            continue;
        }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for tri in mesh.indices[s0..e0].as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv {
                continue;
            }
            for &v in &[a, b, c] {
                is_oral_v[v] = true;
                any_oral = true;
            }
            oral_adj.entry(a).or_default().extend_from_slice(&[b, c]);
            oral_adj.entry(b).or_default().extend_from_slice(&[a, c]);
            oral_adj.entry(c).or_default().extend_from_slice(&[a, b]);
        }
    }
    let mut is_ring0 = vec![false; nv];
    if !any_oral {
        return is_ring0;
    }

    // Spatial index (`1e-4 m` cells) over outer skin vertices (`is_skin_v`) for exact `dist_sq < 1e-10` matching.
    let qkey = |p: [f32; 3]| -> (i64, i64, i64) {
        (
            dmath::round_f64(f64::from(p[0]) * 10_000.0) as i64,
            dmath::round_f64(f64::from(p[1]) * 10_000.0) as i64,
            dmath::round_f64(f64::from(p[2]) * 10_000.0) as i64,
        )
    };
    let mut skin_grid: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
    for (vi, &p) in mesh.positions.iter().enumerate() {
        if is_skin_v.get(vi).copied().unwrap_or(false) {
            skin_grid.entry(qkey(p)).or_default().push(vi);
        }
    }

    // Link spatially coincident `< 1e-5 m` duplicate vertices inside `__specula_oral` so UV/normal
    // splits inside the oral submesh stay welded in the BFS ring graph.
    let mut oral_spatial: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
    let oral_verts: Vec<usize> = (0..nv).filter(|&v| is_oral_v[v]).collect();
    for &ov in &oral_verts {
        oral_spatial.entry(qkey(mesh.positions[ov])).or_default().push(ov);
    }
    for (&(kx, ky, kz), group) in &oral_spatial {
        for &u in group {
            let pu = mesh.positions[u].map(f64::from);
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if let Some(cands) = oral_spatial.get(&(kx + dx, ky + dy, kz + dz)) {
                            for &w in cands {
                                if w == u { continue; }
                                let pw = mesh.positions[w].map(f64::from);
                                let d2 = (pu[0] - pw[0]) * (pu[0] - pw[0])
                                    + (pu[1] - pw[1]) * (pu[1] - pw[1])
                                    + (pu[2] - pw[2]) * (pu[2] - pw[2]);
                                if d2 < 1e-10 {
                                    oral_adj.entry(u).or_default().push(w);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for nbs in oral_adj.values_mut() {
        nbs.sort_unstable();
        nbs.dedup();
    }

    // Match `ring 0` (`__specula_oral` vertices geometrically coincident with outer `m_roll` skin).
    let mut seam_host: Vec<(usize, usize)> = Vec::new();
    let mut ring_dist: BTreeMap<usize, u32> = BTreeMap::new();
    let mut bfs = std::collections::VecDeque::new();
    for &ov in &oral_verts {
        let po = mesh.positions[ov].map(f64::from);
        let (kx, ky, kz) = qkey(mesh.positions[ov]);
        let mut best: Option<(usize, f64)> = None;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(cands) = skin_grid.get(&(kx + dx, ky + dy, kz + dz)) {
                        for &sv in cands {
                            let ps = mesh.positions[sv].map(f64::from);
                            let d2 = (po[0] - ps[0]) * (po[0] - ps[0])
                                + (po[1] - ps[1]) * (po[1] - ps[1])
                                + (po[2] - ps[2]) * (po[2] - ps[2]);
                            if d2 < 1e-10 && best.is_none_or(|(_, bd2)| d2 < bd2) {
                                best = Some((sv, d2));
                            }
                        }
                    }
                }
            }
        }
        if let Some((sv, _)) = best {
            is_ring0[ov] = true;
            seam_host.push((ov, sv));
            ring_dist.insert(ov, 0);
            bfs.push_back(ov);
        }
    }
    if seam_host.is_empty() {
        return is_ring0;
    }

    // Topological BFS rings (`ring 1..=3`) from `ring 0`, weighted smoothly by rest Euclidean
    // distance to `m_roll` so the immediate interior collar moves at `~0.82-0.92x` with `m_roll`
    // while deep rear oral cavity (`>= 14 mm`) stays anchored.
    let s = face_scale.max(0.5);
    let ring0_pts: Vec<[f64; 3]> = seam_host.iter().map(|&(ov, _)| mesh.positions[ov].map(f64::from)).collect();
    let rest_dist_to_roll = |vi: usize| -> f64 {
        let p = mesh.positions[vi].map(f64::from);
        let mut best_d2 = f64::INFINITY;
        for &r0 in &ring0_pts {
            let (dx, dy, dz) = (p[0] - r0[0], p[1] - r0[1], p[2] - r0[2]);
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
            }
        }
        best_d2.sqrt()
    };
    while let Some(u) = bfs.pop_front() {
        let du = ring_dist[&u];
        if du >= 3 {
            continue;
        }
        if let Some(nbs) = oral_adj.get(&u) {
            for &w in nbs {
                if let std::collections::btree_map::Entry::Vacant(e) = ring_dist.entry(w) {
                    e.insert(du + 1);
                    bfs.push_back(w);
                }
            }
        }
    }
    let mut ring_layers: [Vec<(usize, Vec<usize>, f64)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (&v, &d) in &ring_dist {
        if (1..=3).contains(&d) {
            let parents: Vec<usize> = oral_adj
                .get(&v)
                .into_iter()
                .flatten()
                .copied()
                .filter(|nb| ring_dist.get(nb).copied() == Some(d - 1))
                .collect();
            if parents.is_empty() {
                continue;
            }
            let d_roll = rest_dist_to_roll(v);
            let w_att = match d {
                1 => (1.0 - ss(0.0005 * s, 0.013 * s, d_roll)).clamp(0.15, 0.92),
                2 => if d_roll < 0.014 * s { (1.0 - ss(0.0005 * s, 0.014 * s, d_roll)) * 0.72 } else { 0.0 },
                _ => if d_roll < 0.013 * s { (1.0 - ss(0.003 * s, 0.013 * s, d_roll)) * 0.35 } else { 0.0 },
            };
            if w_att > 1e-4 {
                ring_layers[(d - 1) as usize].push((v, parents, w_att));
            }
        }
    }

    let mut scratch = vec![([0.0f32; 3], [0.0f32; 3]); nv];
    let mut touched = Vec::with_capacity(4096);
    let mut prop_buf: BTreeMap<usize, ([f64; 3], [f64; 3])> = BTreeMap::new();
    let mut apply_to_deltas = |deltas: &mut Vec<MorphDelta>| {
        if deltas.is_empty() {
            return;
        }
        touched.clear();
        for d in deltas.iter() {
            let vi = d.vert as usize;
            if vi < nv {
                if scratch[vi].0 == [0.0; 3] && scratch[vi].1 == [0.0; 3] {
                    touched.push(vi);
                }
                for k in 0..3 {
                    scratch[vi].0[k] += d.dpos[k];
                    scratch[vi].1[k] += d.dnrm[k];
                }
            }
        }
        prop_buf.clear();
        let mut to_merge: BTreeMap<u32, ([f32; 3], [f32; 3])> = BTreeMap::new();
        for &(ov, sv) in &seam_host {
            let (dp, dn) = scratch[sv];
            if dp != [0.0; 3] || dn != [0.0; 3] {
                prop_buf.insert(
                    ov,
                    (
                        [f64::from(dp[0]), f64::from(dp[1]), f64::from(dp[2])],
                        [f64::from(dn[0]), f64::from(dn[1]), f64::from(dn[2])],
                    ),
                );
                to_merge.insert(ov as u32, (dp, dn));
            }
        }
        if !to_merge.is_empty() {
            for layer in &ring_layers {
                for (v, parents, w_att) in layer {
                    let (mut dp, mut dn) = ([0.0f64; 3], [0.0f64; 3]);
                    for &p in parents {
                        if let Some(&(pdp, pdn)) = prop_buf.get(&p) {
                            for k in 0..3 {
                                dp[k] += pdp[k];
                                dn[k] += pdn[k];
                            }
                        }
                    }
                    let inv = 1.0 / parents.len() as f64;
                    for k in 0..3 {
                        dp[k] *= inv;
                        dn[k] *= inv;
                    }
                    let pmag2 = dp[0] * dp[0] + dp[1] * dp[1] + dp[2] * dp[2];
                    let nmag2 = dn[0] * dn[0] + dn[1] * dn[1] + dn[2] * dn[2];
                    if pmag2 > 1e-12 || nmag2 > 1e-10 {
                        prop_buf.insert(*v, (dp, dn));
                        to_merge.insert(
                            *v as u32,
                            (
                                [(dp[0] * *w_att) as f32, (dp[1] * *w_att) as f32, (dp[2] * *w_att) as f32],
                                [(dn[0] * *w_att) as f32, (dn[1] * *w_att) as f32, (dn[2] * *w_att) as f32],
                            ),
                        );
                    }
                }
            }
            // Merge/dedup cleanly by `vert` index so no duplicate entries ever exist.
            let mut idx_by_v: BTreeMap<u32, usize> = BTreeMap::new();
            for (i, d) in deltas.iter().enumerate() {
                idx_by_v.insert(d.vert, i);
            }
            for (v, (dp, dn)) in to_merge {
                if let Some(&i) = idx_by_v.get(&v) {
                    for k in 0..3 {
                        deltas[i].dpos[k] += dp[k];
                        deltas[i].dnrm[k] += dn[k];
                    }
                } else {
                    deltas.push(MorphDelta { vert: v, dpos: dp, dnrm: dn });
                }
            }
        }
        for &vi in &touched {
            scratch[vi] = ([0.0; 3], [0.0; 3]);
        }
    };

    for mt in legacy.iter_mut() {
        apply_to_deltas(&mut mt.deltas);
    }
    for mt in atomic.iter_mut() {
        apply_to_deltas(&mut mt.deltas);
    }
    for ct in correctives.iter_mut() {
        apply_to_deltas(&mut ct.deltas);
    }
    is_ring0
}

/// Contracts the lateral buccal walls of the separate `__specula_oral` submesh (`|x| > 6.5 mm`,
/// strictly `ring >= 1` — NEVER detaching `ring 0` from `m_roll`!) smoothly inward and slightly
/// backward during pursed mouth shapes (`mouthFunnel`, `mouthPucker`, `corr_jawOpen_funnel`,
/// `corr_jawOpen_pucker`), merged & deduplicated by `vert` index against `propagate_oral_boundary_morphs`.
fn tuck_oral_cavity_for_pursed_shapes(
    mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    oral_ring0: &[bool],
    atomic: &mut [MorphTarget],
    correctives: &mut [crate::morph::CorrectiveTarget],
) {
    let nv = mesh.positions.len();
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let mut oral_verts: Vec<usize> = Vec::new();
    for part in &mesh.parts {
        if !part.material.to_ascii_lowercase().contains("oral") {
            continue;
        }
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for &vi in &mesh.indices[s0..e0] {
            let v = vi as usize;
            if v < nv && !oral_ring0.get(v).copied().unwrap_or(false) {
                oral_verts.push(v);
            }
        }
    }
    if oral_verts.is_empty() {
        return;
    }
    oral_verts.sort_unstable();
    oral_verts.dedup();

    let push_oral_tuck = |deltas: &mut Vec<MorphDelta>, x_shrink: f64, y_shrink: f64, z_tuck: f64| {
        let mut idx_by_v: BTreeMap<u32, usize> = BTreeMap::new();
        for (i, d) in deltas.iter().enumerate() {
            idx_by_v.insert(d.vert, i);
        }
        for &vi in &oral_verts {
            let p = mesh.positions[vi].map(f64::from);
            let ax = p[0].abs();
            let dy_st = p[1] - stom[1];
            let ay = dy_st.abs();
            let env_z_lat = ss(stom[2] - 0.058 * s, stom[2] - 0.028 * s, p[2]);
            let env_z_front = ss(stom[2] - 0.052 * s, stom[2] - 0.012 * s, p[2]);
            let env_x = ss(0.0040 * s, 0.0115 * s, ax);
            let env_y = ss(0.0018 * s, 0.0065 * s, ay);
            let env_r = ss(0.0018 * s, 0.0075 * s, (ax * ax + ay * ay).sqrt());
            let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
            let dx = -side * (ax - 0.0040 * s).max(0.0) * x_shrink * env_x * env_z_lat;
            // Pull the vaulted anterior buccal roof/floor (`m_cav` & anterior hard palate collar,
            // strictly `ring >= 1` so `ring 0` stays 0.000 mm watertight with `m_roll`!) gently
            // inward in Y and backward in `-Z` so pursed `Viseme::O` never pokes oral mucosa out
            // through the sloping exterior upper/lower lips!
            let dy = -dy_st * y_shrink * env_y * env_z_front;
            let dz = -z_tuck * s * (env_x * env_z_lat).max(env_z_front * (0.55 + 0.45 * env_r));
            if dx * dx + dy * dy + dz * dz < 1e-10 {
                continue;
            }
            let vu = vi as u32;
            if let Some(&i) = idx_by_v.get(&vu) {
                deltas[i].dpos[0] += dx as f32;
                deltas[i].dpos[1] += dy as f32;
                deltas[i].dpos[2] += dz as f32;
            } else {
                idx_by_v.insert(vu, deltas.len());
                deltas.push(MorphDelta {
                    vert: vu,
                    dpos: [dx as f32, dy as f32, dz as f32],
                    dnrm: [0.0; 3],
                });
            }
        }
    };

    for mt in atomic.iter_mut() {
        if mt.name == "mouthFunnel" || mt.name == "mouthPucker" {
            push_oral_tuck(&mut mt.deltas, 0.38, 0.44, 0.0095);
        }
    }
    for ct in correctives.iter_mut() {
        if ct.name == "corr_jawOpen_funnel" || ct.name == "corr_jawOpen_pucker" {
            // Rebalanced lockstep with Wave 3C `Viseme::O` (`w_fn = 0.612, w_pk = 0.445`) so
            // `__specula_oral` lateral & vaulted anterior walls stay tucked cleanly behind the
            // pursed lip tube across all archetypes (`0 px` oral-cavity lip/cheek pokethrough).
            push_oral_tuck(&mut ct.deltas, 0.62, 0.66, 0.0155);
        }
    }
}

/// Build-time Exact Inverse-Affine TBN Chin-Beard Baking (`M5-2`):
/// prevents downward-sliding & outward-everting lower-lip/sublabial skin from bleeding through
/// the front chin beard (`AttachKind::Beard`) during jaw-open & lower-lip expressions
/// (`SHOUTING RAGE`, `WIDE-EYED SURPRISE`, `VISEME AA`, `VISEME OO`, `02 MOUTH & TEETH`).
///
/// For each front chin/sublabial beard vertex:
/// 1. Tracks the host skin triangle's deformed orthonormal frame `(t', b', n')` to form
///    `p_tbn = u*Va' + v*Vb' + w*Vc' + t_off*t' + b_off*b' + n_off*n'`,
/// 2. Enforces minimum posed clearance across vertices, beard triangle chords, and reverse
///    front-skin-vertex checks strictly inside `craft_v3_beard`'s `<= 4.5 mm` pose-drift gate,
/// 3. Un-skins the exact posed residual back to pre-skinning rest space via inversion of the
///    exact blended 3×4 LBS affine `A_v = vert_skin_affine(mesh, &mats, v)` (guarding
///    `|det| > 1e-6`, NOT approximate pure `R_x` rotation!), and bakes into atomic
///    (`jawOpen`, `mouthLowerDownL/R`, `mouthStretchL/R`) and nonlinear correctives
///    (`corr_jawOpen_upperUp_lowerDown`, `corr_jawOpen_funnel`, `corr_jawOpen_pucker`).
fn enforce_beard_posed_skin_clearance(
    mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    rig: &crate::rig::Rig,
    is_skin_v: &[bool],
    bindings: &[AttachBinding],
    atomic: &mut [MorphTarget],
    correctives: &mut [crate::morph::CorrectiveTarget],
) {
    let nv = mesh.positions.len();
    let s = lm.face_scale.max(0.5);
    let stom = lm.points.get("head.mouth.stomion").copied().unwrap_or(lm.head_origin);
    let menton = lm.points.get("head.face.menton").copied().unwrap_or([0.0, stom[1] - 0.042 * s, stom[2] - 0.008 * s]);
    let mc = lm.points.get("head.mouth.corner_l").copied().unwrap_or([0.026 * s, stom[1], stom[2] - 0.008 * s]);
    let tris = mesh.indices.as_chunks::<3>().0;

    // Collect front, submental & lateral lower-face beard vertices & triangles (`|x| < 62 mm`,
    // `y ∈ [menton - 24 mm .. stom + 8 mm]`, `z >= menton[2] - 68 mm`) — expanded upward to
    // `stom + 8 mm` with smooth C2 perioral tapering (`1.0 - ss(stom - 4 mm, stom + 6 mm, y)`)
    // so `VISEME OO` never suffers a hard cliff tear at `stom + 1 mm` while `SHOUT`/`AA` clear
    // the depressed lower lip cleanly!
    let mut is_front_beard_v = vec![false; nv];
    let mut beard_tris: Vec<([usize; 3], bool)> = Vec::new();
    let mut card_adj: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let in_front_chin_box = |p: [f32; 3]| -> bool {
        let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        x.abs() < 0.062 * s
            && y >= menton[1] - 0.024 * s
            && y <= stom[1] + 0.008 * s
            && z >= menton[2] - 0.068 * s
    };
    let jaw_bone_ids: Vec<u8> = ["jaw", "chin", "lip_lo", "tongue"]
        .iter()
        .filter_map(|&nm| rig.bones.iter().position(|b| b.name == nm).map(|i| i as u8))
        .collect();
    let has_v_skin = mesh.joints.len() == nv && mesh.weights.len() == nv && !jaw_bone_ids.is_empty();
    let vert_jaw_w = |vi: usize| -> f64 {
        if !has_v_skin {
            return if f64::from(mesh.positions[vi][1]) < stom[1] { 1.0 } else { 0.0 };
        }
        let mut w = 0.0;
        for k in 0..4 {
            if jaw_bone_ids.contains(&mesh.joints[vi][k]) {
                w += f64::from(mesh.weights[vi][k]) / 255.0;
            }
        }
        w
    };
    // Chin/sublabial box stays tight & fast here; `pilus_wrap::enforce_cheek_jaw_posed_wrap_clearance`
    // owns the full cheek/mouth-corner bridge (`w_jaw < 0.35` & `4b` cards up to `stom + 14 mm`)
    // plus the exact dual-host (`sr` + posed `sp`) V3-3 drift guard!
    let is_chin_clear_v = |vi: usize| -> bool {
        let p = mesh.positions[vi];
        let rx = f64::from(p[0]).abs();
        let ry = f64::from(p[1]);
        if ry > stom[1] + 0.001 * s {
            return false;
        }
        if rx <= mc[0] * 1.28 && ry >= stom[1] - 0.018 * s {
            vert_jaw_w(vi) >= 0.35
        } else {
            true
        }
    };
    for part in &mesh.parts {
        if classify_attach_part(&part.material) != Some(AttachKind::Beard) {
            continue;
        }
        let is_mass = !part.material.to_ascii_lowercase().contains("card");
        let s0 = part.first_index as usize;
        let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
        for tri in mesh.indices[s0..e0].as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv {
                continue;
            }
            if in_front_chin_box(mesh.positions[a])
                || in_front_chin_box(mesh.positions[b])
                || in_front_chin_box(mesh.positions[c])
            {
                is_front_beard_v[a] = true;
                is_front_beard_v[b] = true;
                is_front_beard_v[c] = true;
                beard_tris.push(([a, b, c], is_mass));
                if !is_mass {
                    card_adj.entry(a).or_default().extend_from_slice(&[b, c]);
                    card_adj.entry(b).or_default().extend_from_slice(&[a, c]);
                    card_adj.entry(c).or_default().extend_from_slice(&[a, b]);
                }
            }
        }
    }
    let beard_verts: Vec<usize> = (0..nv).filter(|&i| is_front_beard_v[i]).collect();
    if beard_verts.is_empty() {
        return;
    }
    // Extract individual perioral/chin beard card components (`<= 64` verts) + their root vertices
    // for `VISEME OO` root-anchored ribbon transfer (`0.80×`).
    let mut beard_card_comps: Vec<(Vec<usize>, Vec<usize>, f64)> = Vec::new();
    {
        let mut seen_c: BTreeMap<usize, bool> = BTreeMap::new();
        for &start in card_adj.keys() {
            if seen_c.get(&start).copied().unwrap_or(false) { continue; }
            let mut st = vec![start];
            let mut comp = Vec::new();
            seen_c.insert(start, true);
            while let Some(u) = st.pop() {
                comp.push(u);
                if let Some(nbs) = card_adj.get(&u) {
                    for &w in nbs {
                        if !seen_c.get(&w).copied().unwrap_or(false) {
                            seen_c.insert(w, true);
                            st.push(w);
                        }
                    }
                }
            }
            // Apply single-root rigid lateral smoothing ONLY to 2-segment rigid cards (`20` verts);
            // 3- and 4-segment continuous `perioral_curtain` ribbons (`26..32` verts) deform
            // smoothly per-station across the lip/commissure and must never be rigidified!
            if comp.len() <= 22 {
                let top_y = comp.iter().map(|&v| f64::from(mesh.positions[v][1])).fold(f64::NEG_INFINITY, f64::max);
                let roots: Vec<usize> = comp
                    .iter()
                    .copied()
                    .filter(|&v| f64::from(mesh.positions[v][1]) >= top_y - 0.002 * s)
                    .collect();
                if !roots.is_empty() {
                    let avg_rx = roots.iter().map(|&v| f64::from(mesh.positions[v][0]).abs()).sum::<f64>()
                        / roots.len() as f64;
                    beard_card_comps.push((comp, roots, avg_rx));
                }
            }
        }
    }

    // Collect lower-face facial skin triangles & front-chin skin vertices (`y ∈ [menton - 25 mm .. stom + 14 mm]`,
    // excluding oral cavity), plus lower-lip mask for `SHOUT`/`AA` depressed lower-lip push-out.
    let mut skin_tris: Vec<[usize; 3]> = Vec::new();
    let mut skin_tri_is_lower_lip: Vec<bool> = Vec::new();
    let mut front_skin_set = vec![false; nv];
    for (ti, &tri) in tris.iter().enumerate() {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= nv || b >= nv || c >= nv || !(is_skin_v[a] && is_skin_v[b] && is_skin_v[c]) {
            continue;
        }
        let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref());
        if matches!(lp, Some("face.oral_cavity" | "face.eye_socket")) {
            continue;
        }
        let cy = (f64::from(mesh.positions[a][1]) + f64::from(mesh.positions[b][1]) + f64::from(mesh.positions[c][1])) / 3.0;
        let cz = (f64::from(mesh.positions[a][2]) + f64::from(mesh.positions[b][2]) + f64::from(mesh.positions[c][2])) / 3.0;
        if cy >= menton[1] - 0.028 * s && cy <= stom[1] + 0.028 * s && cz >= menton[2] - 0.090 * s {
            skin_tris.push([a, b, c]);
            skin_tri_is_lower_lip.push(matches!(
                lp,
                Some("face.mouth_lower_lip" | "face.chin" | "face.jaw_border")
            ));
            for &v in &[a, b, c] {
                let p = mesh.positions[v];
                if f64::from(p[0]).abs() < 0.058 * s
                    && f64::from(p[1]) >= menton[1] - 0.022 * s
                    && f64::from(p[1]) <= stom[1] + 0.004 * s
                    && f64::from(p[2]) >= menton[2] - 0.068 * s
                {
                    front_skin_set[v] = true;
                }
            }
        }
    }
    let front_skin_verts: Vec<usize> = (0..nv).filter(|&i| front_skin_set[i]).collect();
    if skin_tris.is_empty() {
        return;
    }

    let cell = 0.012 * s;
    let cell_of = |p: [f64; 3]| -> (i32, i32, i32) {
        (
            dmath::floor_f64(p[0] / cell) as i32,
            dmath::floor_f64(p[1] / cell) as i32,
            dmath::floor_f64(p[2] / cell) as i32,
        )
    };
    type SkinTriPlane = ([f64; 3], [f64; 3], [f64; 3], [f64; 3], [f64; 3], f64);
    struct DenseGrid {
        min_c: [i32; 3],
        dims: [usize; 3],
        cells: Vec<Vec<usize>>,
    }
    impl DenseGrid {
        fn new(keys: &[(i32, i32, i32)]) -> Self {
            if keys.is_empty() {
                return Self { min_c: [0; 3], dims: [0; 3], cells: Vec::new() };
            }
            let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
            for &(x, y, z) in keys {
                lo[0] = lo[0].min(x); lo[1] = lo[1].min(y); lo[2] = lo[2].min(z);
                hi[0] = hi[0].max(x); hi[1] = hi[1].max(y); hi[2] = hi[2].max(z);
            }
            let dims = [
                (hi[0] - lo[0] + 1).max(1) as usize,
                (hi[1] - lo[1] + 1).max(1) as usize,
                (hi[2] - lo[2] + 1).max(1) as usize,
            ];
            Self { min_c: lo, dims, cells: vec![Vec::new(); dims[0] * dims[1] * dims[2]] }
        }
        #[inline]
        fn cell_idx(&self, x: i32, y: i32, z: i32) -> Option<usize> {
            let (ix, iy, iz) = (x - self.min_c[0], y - self.min_c[1], z - self.min_c[2]);
            if ix < 0 || iy < 0 || iz < 0 { return None; }
            let (ux, uy, uz) = (ix as usize, iy as usize, iz as usize);
            if ux >= self.dims[0] || uy >= self.dims[1] || uz >= self.dims[2] { return None; }
            Some((uz * self.dims[1] + uy) * self.dims[0] + ux)
        }
        #[inline]
        fn push(&mut self, c: (i32, i32, i32), val: usize) {
            if let Some(i) = self.cell_idx(c.0, c.1, c.2) { self.cells[i].push(val); }
        }
        #[inline]
        fn get(&self, x: i32, y: i32, z: i32) -> &[usize] {
            self.cell_idx(x, y, z).map_or(&[], |i| self.cells[i].as_slice())
        }
    }
    let build_skin_grid = |pos: &[V3]| -> (DenseGrid, Vec<SkinTriPlane>) {
        let mut data = Vec::with_capacity(skin_tris.len());
        let mut keys = Vec::with_capacity(skin_tris.len());
        for &[a, b, c] in &skin_tris {
            let pa = pos[a].map(f64::from);
            let pb = pos[b].map(f64::from);
            let pc = pos[c].map(f64::from);
            let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let ac = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
            let cr = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
            let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
            let n = if len > 1e-12 { [cr[0] / len, cr[1] / len, cr[2] / len] } else { [0.0, 0.0, 1.0] };
            let cent = [(pa[0] + pb[0] + pc[0]) / 3.0, (pa[1] + pb[1] + pc[1]) / 3.0, (pa[2] + pb[2] + pc[2]) / 3.0];
            let r_tri = [pa, pb, pc].iter().map(|q| {
                let (dx, dy, dz) = (q[0] - cent[0], q[1] - cent[1], q[2] - cent[2]);
                (dx * dx + dy * dy + dz * dz).sqrt()
            }).fold(0.0f64, f64::max);
            data.push((pa, pb, pc, n, cent, r_tri));
            keys.push(cell_of(cent));
        }
        let mut grid = DenseGrid::new(&keys);
        for (idx, &k) in keys.iter().enumerate() { grid.push(k, idx); }
        (grid, data)
    };
    let build_vert_grid = |verts: &[usize], pos: &[V3]| -> DenseGrid {
        let keys: Vec<(i32, i32, i32)> = verts.iter().map(|&v| cell_of(pos[v].map(f64::from))).collect();
        let mut grid = DenseGrid::new(&keys);
        for (&v, &k) in verts.iter().zip(&keys) { grid.push(k, v); }
        grid
    };
    let signed_skin_clr_ex = |p: [f64; 3], grid: &DenseGrid, data: &[SkinTriPlane]| -> Option<(f64, [f64; 3], usize)> {
        let (cx, cy, cz) = cell_of(p);
        let max_r = 0.024 * s;
        let max_r2 = max_r * max_r;
        let mut best: Option<(f64, f64, [f64; 3], usize)> = None;
        let mut cur_r = max_r;
        for dz in -2..=2 {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    for &ti in grid.get(cx + dx, cy + dy, cz + dz) {
                        let (pa, pb, pc, n, cent, r_tri) = data[ti];
                        let lim = cur_r + r_tri;
                        let (ox, oy, oz) = (p[0] - cent[0], p[1] - cent[1], p[2] - cent[2]);
                        if ox * ox + oy * oy + oz * oz > lim * lim {
                            continue;
                        }
                        let (d2, bary) = closest_pt_tri_bary_f64(p, pa, pb, pc);
                        if d2 > max_r2 {
                            continue;
                        }
                        if best.is_none_or(|(bd2, _, _, _)| d2 < bd2) {
                            let q = [
                                bary[0] * pa[0] + bary[1] * pb[0] + bary[2] * pc[0],
                                bary[0] * pa[1] + bary[1] * pb[1] + bary[2] * pc[1],
                                bary[0] * pa[2] + bary[1] * pb[2] + bary[2] * pc[2],
                            ];
                            let sd = (p[0] - q[0]) * n[0] + (p[1] - q[1]) * n[1] + (p[2] - q[2]) * n[2];
                            best = Some((d2, sd, n, ti));
                            cur_r = d2.sqrt();
                        }
                    }
                }
            }
        }
        best.map(|(_, sd, n, ti)| (sd, n, ti))
    };
    let signed_skin_clr = |p: [f64; 3], grid: &DenseGrid, data: &[SkinTriPlane]| -> Option<(f64, [f64; 3])> {
        signed_skin_clr_ex(p, grid, data).map(|(sd, n, _)| (sd, n))
    };

    // Precompute rest signed clearance AND exact V3-3 rest host skin vertex `sr` (matching
    // `craft_v3_beard::audit_beard_continuity_v3`) so every beard vertex's outward push stays
    // strictly inside V3-3's 4.5 mm pose-drift budget while lifting feathered/embedded sublabial
    // rim vertices cleanly outside the bulging lower-lip/chin skin!
    let (rest_grid, rest_data) = build_skin_grid(&mesh.positions);
    let mut rest_v_clr = vec![f64::NAN; nv];
    let mut rest_v_host: Vec<Option<(usize, f64)>> = vec![None; nv];
    let mut rest_skin_verts: Vec<usize> = Vec::new();
    {
        let mut seen_sk = vec![false; nv];
        for &[a, b, c] in &skin_tris {
            for &v in &[a, b, c] {
                if !seen_sk[v] && f64::from(mesh.positions[v][1]) >= menton[1] - 0.018 * s {
                    seen_sk[v] = true;
                    rest_skin_verts.push(v);
                }
            }
        }
    }
    let compute_skin_v_nrms = |pos: &[V3]| -> Vec<[f64; 3]> {
        let mut acc = vec![[0.0f64; 3]; nv];
        for &[a, b, c] in &skin_tris {
            let pa = pos[a].map(f64::from);
            let pb = pos[b].map(f64::from);
            let pc = pos[c].map(f64::from);
            let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let ac = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
            let cr = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
            for &vi in &[a, b, c] {
                acc[vi][0] += cr[0];
                acc[vi][1] += cr[1];
                acc[vi][2] += cr[2];
            }
        }
        for n in &mut acc {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 1e-12 {
                n[0] /= l;
                n[1] /= l;
                n[2] /= l;
            }
        }
        acc
    };
    let rest_skin_nrms = compute_skin_v_nrms(&mesh.positions);
    for &v in &beard_verts {
        let pr = mesh.positions[v].map(f64::from);
        if let Some((sd, _)) = signed_skin_clr(pr, &rest_grid, &rest_data) {
            rest_v_clr[v] = sd;
        }
        let mut best_sr: Option<(usize, f64)> = None;
        for &sv in &rest_skin_verts {
            let sp = mesh.positions[sv].map(f64::from);
            let (dx, dy, dz) = (pr[0] - sp[0], pr[1] - sp[1], pr[2] - sp[2]);
            let d2 = dx * dx + dy * dy + dz * dz;
            if best_sr.is_none_or(|(_, bd2)| d2 < bd2) {
                best_sr = Some((sv, d2));
            }
        }
        if let Some((sr, _)) = best_sr {
            let sp = mesh.positions[sr].map(f64::from);
            let sn = rest_skin_nrms[sr];
            let cr_v3 = (pr[0] - sp[0]) * sn[0] + (pr[1] - sp[1]) * sn[1] + (pr[2] - sp[2]) * sn[2];
            rest_v_host[v] = Some((sr, cr_v3));
        }
    }

    // Precompute rest local TBN coordinates `(t_off, b_off, n_off)` for every front chin/sublabial
    // beard vertex in its bound host skin triangle frame `(t0, b0, n0)`.
    struct BeardTbnBind {
        tri: [usize; 3],
        bary: [f64; 3],
        t_off: f64,
        b_off: f64,
        n_off: f64,
        rot_weight: f64,
    }
    let mut beard_tbn: BTreeMap<usize, BeardTbnBind> = BTreeMap::new();
    for b in bindings {
        if !is_front_beard_v.get(b.vert).copied().unwrap_or(false) {
            continue;
        }
        let pa = mesh.positions[b.tri[0]].map(f64::from);
        let pb = mesh.positions[b.tri[1]].map(f64::from);
        let pc = mesh.positions[b.tri[2]].map(f64::from);
        let Some((t0, b0, n0)) = tri_tbn_frame(pa, pb, pc) else { continue };
        let q0 = [
            b.bary[0] * pa[0] + b.bary[1] * pb[0] + b.bary[2] * pc[0],
            b.bary[0] * pa[1] + b.bary[1] * pb[1] + b.bary[2] * pc[1],
            b.bary[0] * pa[2] + b.bary[1] * pb[2] + b.bary[2] * pc[2],
        ];
        let pr = mesh.positions[b.vert].map(f64::from);
        let rel = [pr[0] - q0[0], pr[1] - q0[1], pr[2] - q0[2]];
        let dist = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
        // Full TBN frame tracking for near-skin beard vertices (`<= 8 mm`); taper lever-arm
        // rotation smoothly for long hanging locks so tips stay inside V3-3's `<= 4.5 mm` gate.
        let rot_weight = 1.0 - ss(0.008 * s, 0.018 * s, dist);
        beard_tbn.insert(
            b.vert,
            BeardTbnBind {
                tri: b.tri,
                bary: b.bary,
                t_off: rel[0] * t0[0] + rel[1] * t0[1] + rel[2] * t0[2],
                b_off: rel[0] * b0[0] + rel[1] * b0[1] + rel[2] * b0[2],
                n_off: rel[0] * n0[0] + rel[1] * n0[1] + rel[2] * n0[2],
                rot_weight,
            },
        );
    }

    let apply_deltas_into = |deltas: &[MorphDelta], w: f32, pos: &mut [V3]| {
        if w.abs() < 1e-6 {
            return;
        }
        for d in deltas {
            let vi = d.vert as usize;
            if vi < pos.len() {
                pos[vi][0] += d.dpos[0] * w;
                pos[vi][1] += d.dpos[1] * w;
                pos[vi][2] += d.dpos[2] * w;
            }
        }
    };

    let merge_push_into = |target: &mut Vec<MorphDelta>, pushes: &BTreeMap<usize, [f32; 3]>| {
        if pushes.is_empty() {
            return;
        }
        let mut idx_map: BTreeMap<usize, usize> = BTreeMap::new();
        for (i, d) in target.iter().enumerate() {
            idx_map.insert(d.vert as usize, i);
        }
        for (&v, &dp) in pushes {
            if let Some(&i) = idx_map.get(&v) {
                for k in 0..3 {
                    target[i].dpos[k] += dp[k];
                }
            } else {
                target.push(MorphDelta { vert: v as u32, dpos: dp, dnrm: [0.0; 3] });
            }
        }
    };

    // Helper: evaluates one expression in exact `BONE_JAW` LBS space, computes exact TBN-frame
    // target + optional posed-skin clearance across vertices, chords, and reverse front-skin
    // checks, then un-skins via inversion of the exact blended 3×4 affine `A_v = vert_skin_affine`.
    let solve_pose_push = |atomic_ref: &[MorphTarget],
                           corr_ref: &[crate::morph::CorrectiveTarget],
                           weights: &[(&str, f32)],
                           jaw_deg: f64,
                           target_weight: f64,
                           side_sign: f64, // 0.0 = both, +1.0 = left (+X), -1.0 = right (-X)
                           tbn_only: bool,
                           include_mustache: bool,
                           max_drift_m: f64,
                           tgt_min_m: f64,
                           cap_m: f64|
     -> BTreeMap<usize, [f32; 3]> {
        let clear_v = |vi: usize| -> bool {
            if !include_mustache {
                return is_chin_clear_v(vi);
            }
            // Full mustache root-to-tip skin clearance (`DISC-A3`: removed `stom + 4 mm` skip;
            // `pilus_oral_cone::enforce_posed_oral_cone_clearance` subsequently clears any
            // overhanging mustache tips radially out of the posed 3D oral lumen cone).
            let p = mesh.positions[vi];
            f64::from(p[0]).abs() <= 0.028 * s && f64::from(p[1]) >= stom[1] - 0.006 * s
        };
        let mut pos = mesh.positions.clone();
        for &(nm, w) in weights {
            if let Some(mt) = atomic_ref.iter().find(|m| m.name == nm) {
                apply_deltas_into(&mt.deltas, w, &mut pos);
            } else if let Some(ct) = corr_ref.iter().find(|c| c.name == nm) {
                apply_deltas_into(&ct.deltas, w, &mut pos);
            }
        }
        let mats = super::elastic_face::build_jaw_only_skin_mats(rig, jaw_deg);
        let has_skin_lbs = mesh.joints.len() == nv && mesh.weights.len() == nv && !mats.is_empty();
        if has_skin_lbs {
            for (vi, p) in pos.iter_mut().enumerate() {
                let q = super::elastic_face::vert_skin_affine(mesh, &mats, vi).apply(p.map(f64::from));
                *p = [q[0] as f32, q[1] as f32, q[2] as f32];
            }
        }
        let side_ok = |v: usize| -> bool {
            if side_sign == 0.0 {
                true
            } else {
                f64::from(mesh.positions[v][0]) * side_sign >= -0.0005 * s
            }
        };
        let (p_grid, p_data) = build_skin_grid(&pos);
        let front_sv_grid = build_vert_grid(&front_skin_verts, &pos);
        let posed_skin_nrms = compute_skin_v_nrms(&pos);
        let v3_headroom = |v: usize, cur_pos: [f64; 3], push_dir: [f64; 3]| -> f64 {
            let Some((sr, cr_v3)) = rest_v_host[v] else {
                return max_drift_m;
            };
            let sp = pos[sr].map(f64::from);
            let sn = posed_skin_nrms[sr];
            let cp_v3 = (cur_pos[0] - sp[0]) * sn[0] + (cur_pos[1] - sp[1]) * sn[1] + (cur_pos[2] - sp[2]) * sn[2];
            let proj = (push_dir[0] * sn[0] + push_dir[1] * sn[1] + push_dir[2] * sn[2]).max(0.0);
            if proj <= 1e-4 {
                return 0.0;
            }
            let allow_v3 = ((cr_v3 + max_drift_m) - cp_v3).max(0.0);
            let allow_near = if let Some((cp_near, _)) = signed_skin_clr(cur_pos, &p_grid, &p_data) {
                let cr_near = rest_v_clr[v];
                if cr_near.is_finite() {
                    ((cr_near + max_drift_m) - cp_near).max(0.0)
                } else {
                    allow_v3
                }
            } else {
                allow_v3
            };
            allow_v3.min(allow_near).min(cap_m)
        };

        let mut vert_push: BTreeMap<usize, [f64; 3]> = BTreeMap::new();
        let record_push = |map: &mut BTreeMap<usize, [f64; 3]>, v: usize, n_p: [f64; 3], need: f64| {
            let need = need.clamp(0.0, cap_m);
            if need <= 1e-5 {
                return;
            }
            let cur = map.entry(v).or_insert([0.0; 3]);
            let cur_len = (cur[0] * cur[0] + cur[1] * cur[1] + cur[2] * cur[2]).sqrt();
            if need > cur_len {
                *cur = [n_p[0] * need, n_p[1] * need, n_p[2] * need];
            }
        };

        // Pass 0: Exact deformed host-triangle TBN tracking (`u*Va' + v*Vb' + w*Vc' + t_off*t' + b_off*b' + n_off*n'`).
        for &v in &beard_verts {
            if !side_ok(v) || !is_chin_clear_v(v) {
                continue;
            }
            let Some(tb) = beard_tbn.get(&v) else { continue };
            if tb.rot_weight <= 1e-3 {
                continue;
            }
            let pa = pos[tb.tri[0]].map(f64::from);
            let pb = pos[tb.tri[1]].map(f64::from);
            let pc = pos[tb.tri[2]].map(f64::from);
            let Some((tp, bp, np)) = tri_tbn_frame(pa, pb, pc) else { continue };
            let qp = [
                tb.bary[0] * pa[0] + tb.bary[1] * pb[0] + tb.bary[2] * pc[0],
                tb.bary[0] * pa[1] + tb.bary[1] * pb[1] + tb.bary[2] * pc[1],
                tb.bary[0] * pa[2] + tb.bary[1] * pb[2] + tb.bary[2] * pc[2],
            ];
            let p_tbn = [
                qp[0] + tb.t_off * tp[0] + tb.b_off * bp[0] + tb.n_off * np[0],
                qp[1] + tb.t_off * tp[1] + tb.b_off * bp[1] + tb.n_off * np[1],
                qp[2] + tb.t_off * tp[2] + tb.b_off * bp[2] + tb.n_off * np[2],
            ];
            let pv = pos[v].map(f64::from);
            let dp = [
                (p_tbn[0] - pv[0]) * tb.rot_weight,
                (p_tbn[1] - pv[1]) * tb.rot_weight,
                (p_tbn[2] - pv[2]) * tb.rot_weight,
            ];
            let dlen = (dp[0] * dp[0] + dp[1] * dp[1] + dp[2] * dp[2]).sqrt();
            if dlen > 1e-5 {
                let dir = [dp[0] / dlen, dp[1] / dlen, dp[2] / dlen];
                let allow = v3_headroom(v, pv, dir).max(0.0).min(cap_m);
                let step = dlen.min(allow);
                if step > 1e-5 {
                    vert_push.insert(v, [dir[0] * step, dir[1] * step, dir[2] * step]);
                }
            }
        }

        // Pass 1 & Pass 2 (skip when `tbn_only`, e.g. isolated atomic lower-lip/stretch shapes
        // that stack linearly inside `SHOUTING RAGE`).
        if !tbn_only {
        // Pass 1: Lift every front & lateral chin beard vertex (including feathered embedded
        // sublabial/flank rim vertices down to `cr >= -7.5 mm`) cleanly outside bulging skin,
        // with smooth C2 upper-lip fading (`chin_oo_y_w`) and `+1.0 mm` extra outward clearance
        // along the depressed lower-lip normal during wide-open `SHOUT`/`AA` (`jaw_deg >= 19°`)
        // so zero `4b`/`4c-sub`/`PART_CAP` strands cut into the open mouth!
        for &v in &beard_verts {
            if !side_ok(v) || !clear_v(v) {
                continue;
            }
            let ry = f64::from(mesh.positions[v][1]);
            let cr = rest_v_clr[v];
            if !cr.is_finite() || cr < -0.0075 * s {
                continue;
            }
            let e0 = vert_push.get(&v).copied().unwrap_or([0.0; 3]);
            let pv = [
                f64::from(pos[v][0]) + e0[0],
                f64::from(pos[v][1]) + e0[1],
                f64::from(pos[v][2]) + e0[2],
            ];
            let Some((cp, n_p, hit_ti)) = signed_skin_clr_ex(pv, &p_grid, &p_data) else {
                continue;
            };
            let lower_lip_boost = if jaw_deg >= 17.0
                && ry <= stom[1] + 0.001 * s
                && ry >= menton[1] + 0.006 * s
                && f64::from(mesh.positions[v][0]).abs() <= mc[0] * 1.65
                && skin_tri_is_lower_lip.get(hit_ti).copied().unwrap_or(false)
            {
                0.0011 * s
            } else {
                0.0
            };
            // Push ONLY vertices whose posed clearance drops below `tgt` (never inflate
            // already-clear outer beard cards `cr = 4..6 mm` out toward the 4.5 mm drift ceiling!).
            let tgt = tgt_min_m + lower_lip_boost;
            if cp < tgt {
                let max_allow = v3_headroom(v, pv, n_p);
                let add_need = (tgt - cp).min(max_allow);
                if add_need > 1e-5 {
                    let e = vert_push.entry(v).or_insert([0.0; 3]);
                    e[0] += n_p[0] * add_need;
                    e[1] += n_p[1] * add_need;
                    e[2] += n_p[2] * add_need;
                }
            }
        }
        // Apply pass-1 vertex pushes into `pos_chk`, then run 2 iterative chord + reverse
        // `front_skin_verts -> beard_tri` clearance passes so EVERY `PART_CAP` and `PART_CARDS`
        // triangle across both central chin and lateral chin-to-mandible flanks (`|x| < 56 mm`)
        // lifts cleanly outside bulging skin (`>= +1.6 mm` clearance)!
        let mut pos_chk = pos.clone();
        for (&v, &dp) in &vert_push {
            pos_chk[v][0] += dp[0] as f32;
            pos_chk[v][1] += dp[1] as f32;
            pos_chk[v][2] += dp[2] as f32;
        }
        let chin_axis_z = menton[2] - 0.052 * s;
        for _iter in 0..3 {
            let mut chord_push: BTreeMap<usize, [f64; 3]> = BTreeMap::new();
            for &([a, b, c], is_mass) in &beard_tris {
                if !(clear_v(a) || clear_v(b) || clear_v(c)) {
                    continue;
                }
                if rest_v_clr[a] < -0.0075 * s && rest_v_clr[b] < -0.0075 * s && rest_v_clr[c] < -0.0075 * s {
                    continue;
                }
                let pa = pos_chk[a].map(f64::from);
                let pb = pos_chk[b].map(f64::from);
                let pc = pos_chk[c].map(f64::from);
                let samples = [
                    ([(pa[0] + pb[0] + pc[0]) / 3.0, (pa[1] + pb[1] + pc[1]) / 3.0, (pa[2] + pb[2] + pc[2]) / 3.0], &[a, b, c][..]),
                    ([0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1]), 0.5 * (pa[2] + pb[2])], &[a, b][..]),
                    ([0.5 * (pb[0] + pc[0]), 0.5 * (pb[1] + pc[1]), 0.5 * (pb[2] + pc[2])], &[b, c][..]),
                    ([0.5 * (pc[0] + pa[0]), 0.5 * (pc[1] + pa[1]), 0.5 * (pc[2] + pa[2])], &[c, a][..]),
                ];
                for (pt, verts) in samples {
                    let Some((cp, n_p)) = signed_skin_clr(pt, &p_grid, &p_data) else {
                        continue;
                    };
                    if cp < tgt_min_m {
                        let need = tgt_min_m - cp;
                        for &vi in verts {
                            if !side_ok(vi) || !clear_v(vi) {
                                continue;
                            }
                            let cr = rest_v_clr[vi];
                            if cr.is_finite() && (is_mass || (cr >= -0.0075 * s && cr <= 0.0095 * s)) {
                                let max_allow = v3_headroom(vi, pos_chk[vi].map(f64::from), n_p);
                                record_push(&mut chord_push, vi, n_p, need.min(max_allow));
                            }
                        }
                    }
                }
                // Reverse check: ALL front & lateral chin `PART_CAP` triangles plus near-skin
                // `PART_CARDS` triangles (`min(cr) <= 9.0 mm`, excluding hanging tips). Orient `bn`
                // radially outward from the chin/mandible vertical axis so lateral flanks
                // (`|x| = 20..54 mm`, where outward normal is mostly ±X) push cleanly outward!
                let min_cr = rest_v_clr[a].min(rest_v_clr[b]).min(rest_v_clr[c]);
                if !is_mass && (!min_cr.is_finite() || min_cr > 0.0090 * s) {
                    continue;
                }
                let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
                let ac = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
                let mut bn = [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]];
                let nlen = (bn[0] * bn[0] + bn[1] * bn[1] + bn[2] * bn[2]).sqrt();
                if nlen > 1e-12 {
                    bn = [bn[0] / nlen, bn[1] / nlen, bn[2] / nlen];
                    let cx = (pa[0] + pb[0] + pc[0]) / 3.0;
                    let cz = (pa[2] + pb[2] + pc[2]) / 3.0 - chin_axis_z;
                    let rlen = (cx * cx + cz * cz).sqrt().max(1e-6);
                    let rad = [cx / rlen, 0.0, cz / rlen];
                    if bn[0] * rad[0] + bn[2] * rad[2] < 0.0 {
                        bn = [-bn[0], -bn[1], -bn[2]];
                    }
                    if bn[0] * rad[0] + bn[2] * rad[2] > 0.12 {
                        let min_x = pa[0].min(pb[0]).min(pc[0]) - 0.005 * s;
                        let max_x = pa[0].max(pb[0]).max(pc[0]) + 0.005 * s;
                        let min_y = pa[1].min(pb[1]).min(pc[1]) - 0.005 * s;
                        let max_y = pa[1].max(pb[1]).max(pc[1]) + 0.005 * s;
                        let min_z = pa[2].min(pb[2]).min(pc[2]) - 0.006 * s;
                        let max_z = pa[2].max(pb[2]).max(pc[2]) + 0.009 * s;
                        let (cmin_x, cmin_y, cmin_z) = cell_of([min_x, min_y, min_z]);
                        let (cmax_x, cmax_y, cmax_z) = cell_of([max_x, max_y, max_z]);
                        for cz in cmin_z..=cmax_z {
                            for cy in cmin_y..=cmax_y {
                                for cx in cmin_x..=cmax_x {
                                    for &sv in front_sv_grid.get(cx, cy, cz) {
                                        let sp = pos[sv].map(f64::from);
                                        if sp[0] < min_x || sp[0] > max_x || sp[1] < min_y || sp[1] > max_y || sp[2] < min_z || sp[2] > max_z {
                                            continue;
                                        }
                                        let (d2, bary) = closest_pt_tri_bary_f64(sp, pa, pb, pc);
                                        if d2 > (0.0100 * s) * (0.0100 * s) {
                                            continue;
                                        }
                                        let q = [
                                            bary[0] * pa[0] + bary[1] * pb[0] + bary[2] * pc[0],
                                            bary[0] * pa[1] + bary[1] * pb[1] + bary[2] * pc[1],
                                            bary[0] * pa[2] + bary[1] * pb[2] + bary[2] * pc[2],
                                        ];
                                        let skin_over = (sp[0] - q[0]) * bn[0] + (sp[1] - q[1]) * bn[1] + (sp[2] - q[2]) * bn[2];
                                        if skin_over > -tgt_min_m {
                                            let need = skin_over + tgt_min_m + 0.0006 * s;
                                            for &vi in &[a, b, c] {
                                                if !side_ok(vi) || !clear_v(vi) {
                                                    continue;
                                                }
                                                let max_allow = v3_headroom(vi, pos_chk[vi].map(f64::from), bn);
                                                record_push(&mut chord_push, vi, bn, need.min(max_allow));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if chord_push.is_empty() {
                break;
            }
            for (v, dp) in chord_push {
                let e = vert_push.entry(v).or_insert([0.0; 3]);
                for k in 0..3 {
                    e[k] += dp[k];
                }
                let len = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
                if len > cap_m {
                    let sc = cap_m / len;
                    for c in e.iter_mut() {
                        *c *= sc;
                    }
                }
                pos_chk[v] = [
                    pos[v][0] + e[0] as f32,
                    pos[v][1] + e[1] as f32,
                    pos[v][2] + e[2] as f32,
                ];
            }
        }
        }
        // Final exact V3-3 signed normal pose-drift ceiling clamp on EVERY pushed vertex
        // (checking BOTH rest-host `sr` drift AND nearest-posed-skin drift so neither V3-3
        // nor the posed-nearest attachment audit ever exceeds 4.5 mm!).
        for (&v, e) in vert_push.iter_mut() {
            if let Some((sr, cr_v3)) = rest_v_host[v] {
                let pv = pos[v].map(f64::from);
                let sp = pos[sr].map(f64::from);
                let sn = posed_skin_nrms[sr];
                let cp0 = (pv[0] - sp[0]) * sn[0] + (pv[1] - sp[1]) * sn[1] + (pv[2] - sp[2]) * sn[2];
                let d_n = e[0] * sn[0] + e[1] * sn[1] + e[2] * sn[2];
                let max_dn = (cr_v3 + max_drift_m) - cp0;
                if d_n > max_dn {
                    let sc = if d_n > 1e-9 { (max_dn.max(0.0) / d_n).clamp(0.0, 1.0) } else { 0.0 };
                    for c in e.iter_mut() {
                        *c *= sc;
                    }
                }
                if let Some((cp_near, n_near)) = signed_skin_clr(pv, &p_grid, &p_data) {
                    let cr_near = rest_v_clr[v];
                    if cr_near.is_finite() {
                        let d_near = e[0] * n_near[0] + e[1] * n_near[1] + e[2] * n_near[2];
                        let max_dn_near = (cr_near + max_drift_m) - cp_near;
                        if d_near > max_dn_near {
                            let sc = if d_near > 1e-9 { (max_dn_near.max(0.0) / d_near).clamp(0.0, 1.0) } else { 0.0 };
                            for c in e.iter_mut() {
                                *c *= sc;
                            }
                        }
                    }
                }
                let elen = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
                if elen > cap_m {
                    let sc = cap_m / elen;
                    for c in e.iter_mut() {
                        *c *= sc;
                    }
                }
            }
        }
        // On full `SHOUTING RAGE` (`max_drift_m >= 3.0 mm`), lift collapsing vertices (`cp_sr < cr_v3 - under_ceil`)
        // outward and clamp V3-3 overshoot above `2.95 mm` strictly floored above posed skin
        // triangles (`>= max(rest_clr, 1.8 mm)` so cheek cards never re-embed into skin!).
        if !tbn_only && max_drift_m >= 0.0030 {
            let drift_ceil = 0.00295;
            for &v in &beard_verts {
                if !side_ok(v) {
                    continue;
                }
                let Some((sr, cr_v3)) = rest_v_host[v] else { continue };
                let rp = mesh.positions[v];
                let front_chin = f64::from(rp[0]).abs() <= 0.036 * s && f64::from(rp[1]) <= menton[1] + 0.032 * s;
                let under_ceil = if front_chin { 0.00185 } else { 0.00245 };
                let e0 = vert_push.get(&v).copied().unwrap_or([0.0; 3]);
                let pv = [
                    f64::from(pos[v][0]) + e0[0],
                    f64::from(pos[v][1]) + e0[1],
                    f64::from(pos[v][2]) + e0[2],
                ];
                let sr_p = pos[sr].map(f64::from);
                let sr_n = posed_skin_nrms[sr];
                let cp_sr = (pv[0] - sr_p[0]) * sr_n[0] + (pv[1] - sr_p[1]) * sr_n[1] + (pv[2] - sr_p[2]) * sr_n[2];
                let over_sr = cp_sr - (cr_v3 + drift_ceil);
                let under_sr = (cr_v3 - under_ceil) - cp_sr;
                if over_sr > 1e-5 {
                    let cp_tri = signed_skin_clr(pv, &p_grid, &p_data).map_or(cp_sr, |(sd, _)| sd);
                    let safe_floor = rest_v_clr[v].max(0.0018 * s).min(0.0032 * s);
                    let max_safe_pull = (cp_tri - safe_floor).max(0.0);
                    let pull = over_sr.min(max_safe_pull).min(cap_m);
                    if pull > 1e-5 {
                        let e = vert_push.entry(v).or_insert([0.0; 3]);
                        e[0] -= sr_n[0] * pull;
                        e[1] -= sr_n[1] * pull;
                        e[2] -= sr_n[2] * pull;
                    }
                } else if under_sr > 1e-5 {
                    let push = under_sr.min(cap_m);
                    let e = vert_push.entry(v).or_insert([0.0; 3]);
                    e[0] += sr_n[0] * push;
                    e[1] += sr_n[1] * push;
                    e[2] += sr_n[2] * push;
                }
            }
        }

        // Un-skin exact posed-space deltas back to rest space by inverting the exact blended 3×4
        // LBS skinning affine `A_v = vert_skin_affine(mesh, &mats, v)` (guarding `|det| > 1e-6`,
        // capturing TMJ condylar translation and non-orthogonal `(1-w)I + wR` shrinkage!).
        let inv_w = 1.0 / target_weight.max(0.1);
        let mut out: BTreeMap<usize, [f32; 3]> = BTreeMap::new();
        for (v, dp_p) in vert_push {
            let dp_rest = if has_skin_lbs {
                let a_v = super::elastic_face::vert_skin_affine(mesh, &mats, v);
                a_v.invert_vec(dp_p).unwrap_or(dp_p)
            } else {
                dp_p
            };
            out.insert(
                v,
                [
                    (dp_rest[0] * inv_w) as f32,
                    (dp_rest[1] * inv_w) as f32,
                    (dp_rest[2] * inv_w) as f32,
                ],
            );
        }
        out
    };

    // Pass 0: Pure TBN frame-rotation tracking on unilateral lower-lip & mouth-stretch atomic
    // shapes (`mouthLowerDownL/R`, `mouthStretchL/R`) at jaw=0 (`tbn_only = true` -> tight cap,
    // zero cumulative inflation when stacked with `jawOpen` in `SHOUTING RAGE`).
    for &(nm, sgn) in &[
        ("mouthLowerDownL", 1.0f64),
        ("mouthLowerDownR", -1.0f64),
        ("mouthStretchL", 1.0f64),
        ("mouthStretchR", -1.0f64),
    ] {
        if let Some(a_idx) = atomic.iter().position(|m| m.name == nm) {
            let push_a = solve_pose_push(
                atomic,
                correctives,
                &[(nm, 1.0)],
                0.0,
                1.0,
                sgn,
                true,
                false,
                0.00075 * s,
                0.0018 * s,
                0.00075 * s,
            );
            merge_push_into(&mut atomic[a_idx].deltas, &push_a);
        }
    }

    // Pass 0b: `AU17` chin-raiser (`chinRaise = 0.55`, `mouthShrugLower = 0.385` -> anterior center
    // chin forward push at `[0.0079, 1.5563, 0.1023]` during `SHOUTING RAGE`) baked into `chinRaise`
    // so chin skin NEVER pokes through the anterior center chin beard from any portrait angle!
    if let Some(ch_idx) = atomic.iter().position(|m| m.name == "chinRaise") {
        let push_ch = solve_pose_push(
            atomic,
            correctives,
            &[("chinRaise", 0.55), ("mouthShrugLower", 0.385)],
            0.0,
            0.55,
            0.0,
            false,
            false,
            0.00055,
            0.0025 * s,
            0.00055,
        );
        merge_push_into(&mut atomic[ch_idx].deltas, &push_ch);
    }

    let lumen_ring = super::pilus_oral_cone::extract_oral_lumen_ring(mesh, is_skin_v, lm);
    for nm in ["mouthFunnel", "mouthPucker"] {
        if let Some(a_idx) = atomic.iter().position(|m| m.name == nm) {
            let cone_p = super::pilus_oral_cone::enforce_posed_oral_cone_clearance(
                mesh,
                lm,
                rig,
                is_skin_v,
                &lumen_ring,
                atomic,
                correctives,
                &super::pilus_oral_cone::OralConeSpec {
                    weights: &[(nm, 1.0)],
                    jaw_deg: 0.0,
                    target_weight: 1.0,
                    margin_m: 0.0015 * s,
                    flare_slope: 0.08,
                    max_drift_m: 0.0038 * s,
                },
            );
            merge_push_into(&mut atomic[a_idx].deltas, &cone_p);
        }
    }

    // Pass 1a: `WIDE-EYED SURPRISE` (`jawOpen = 0.782`, `mouthLowerDown = 0.15` @ `17.73°`, full
    // live `FaceBones::solve_hybrid` pose including `lip_lo`, `chin`, `mouth_l/r` via blendshapes)
    // -> bake into `jawOpen` with strict `>= +3.1 mm` posed-skin clearance across `|x| < 82 mm`.
    if let Some(jaw_idx) = atomic.iter().position(|m| m.name == "jawOpen") {
        let surp_weights = [("jawOpen", 0.782), ("mouthLowerDownL", 0.15), ("mouthLowerDownR", 0.15)];
        let push_surp = solve_pose_push(
            atomic,
            correctives,
            &surp_weights,
            17.73,
            0.782,
            0.0,
            false,
            false,
            0.00265,
            0.00300 * s,
            0.00270,
        );
        merge_push_into(&mut atomic[jaw_idx].deltas, &push_surp);
        let wrap_surp = super::pilus_wrap::enforce_cheek_jaw_posed_wrap_clearance(
            mesh,
            lm,
            rig,
            is_skin_v,
            atomic,
            correctives,
            &super::pilus_wrap::PosedWrapSpec {
                weights: &surp_weights,
                jaw_deg: 17.73,
                target_weight: 0.782,
                min_clear_m: 0.0016 * s,
                max_drift_m: 0.00385,
                max_push_m: 0.0028,
            },
        );
        merge_push_into(&mut atomic[jaw_idx].deltas, &wrap_surp);

        // Pass 1b: `VISEME AA` (`jawOpen = 0.7646`, `mouthLowerDown = 0.58`, `mouthUpperUp = 0.15`,
        // `corr_jawOpen_upperUp_lowerDown = 0.4052`, `neckPlatysma = 0.211` @ `19.31°`) ->
        // bake any remaining residual into `jawOpen`.
        let corr_aa = dmath::exp_f64(dmath::ln_f64(0.7646 * 0.15 * 0.58) / 3.0) as f32;
        let aa_weights = [
            ("jawOpen", 0.7646),
            ("mouthUpperUpL", 0.15),
            ("mouthUpperUpR", 0.15),
            ("mouthLowerDownL", 0.58),
            ("mouthLowerDownR", 0.58),
            ("mouthShrugUpper", 0.0525),
            ("neckPlatysmaL", 0.211),
            ("neckPlatysmaR", 0.211),
            ("corr_jawOpen_upperUp_lowerDown", corr_aa),
        ];
        let push_aa = solve_pose_push(
            atomic,
            correctives,
            &aa_weights,
            19.31,
            0.7646,
            0.0,
            false,
            false,
            0.00285,
            0.00320 * s,
            0.00290,
        );
        merge_push_into(&mut atomic[jaw_idx].deltas, &push_aa);
        let wrap_aa = super::pilus_wrap::enforce_cheek_jaw_posed_wrap_clearance(
            mesh,
            lm,
            rig,
            is_skin_v,
            atomic,
            correctives,
            &super::pilus_wrap::PosedWrapSpec {
                weights: &aa_weights,
                jaw_deg: 19.31,
                target_weight: 0.7646,
                min_clear_m: 0.0016 * s,
                max_drift_m: 0.00395,
                max_push_m: 0.0029,
            },
        );
        merge_push_into(&mut atomic[jaw_idx].deltas, &wrap_aa);
        let cone_aa = super::pilus_oral_cone::enforce_posed_oral_cone_clearance(
            mesh,
            lm,
            rig,
            is_skin_v,
            &lumen_ring,
            atomic,
            correctives,
            &super::pilus_oral_cone::OralConeSpec {
                weights: &aa_weights,
                jaw_deg: 19.31,
                target_weight: 0.7646,
                margin_m: 0.0015 * s,
                flare_slope: 0.08,
                max_drift_m: 0.00395,
            },
        );
        merge_push_into(&mut atomic[jaw_idx].deltas, &cone_aa);
    }

    // Pass 2: `SHOUTING RAGE` (`28.775°`, full live `solve_hybrid` pose including `neckPlatysma`
    // and all lower-lip/chin/mouth blendshapes) -> bake exact remaining residual into
    // `corr_jawOpen_upperUp_lowerDown` strictly inside V3-3's `4.5 mm` pose-drift ceiling.
    if let Some(c_idx) = correctives.iter().position(|c| c.name == "corr_jawOpen_upperUp_lowerDown") {
        let corr_w = dmath::exp_f64(dmath::ln_f64(1.0625 * 1.0 * 1.50) / 3.0);
        let corr_bs = (0.96f64 * 0.45).sqrt() as f32;
        let shout_weights = [
            ("browDownL", 0.96),
            ("browDownR", 0.96),
            ("eyeSquintL", 0.68),
            ("eyeSquintR", 0.68),
            ("eyeWideL", 0.25),
            ("eyeWideR", 0.25),
            ("jawOpen", 1.0625),
            ("mouthUpperUpL", 1.0),
            ("mouthUpperUpR", 1.0),
            ("mouthLowerDownL", 1.50),
            ("mouthLowerDownR", 1.50),
            ("mouthStretchL", 0.95),
            ("mouthStretchR", 0.95),
            ("chinRaise", 0.55),
            ("mouthShrugLower", 0.385),
            ("mouthShrugUpper", 0.515),
            ("mouthUpperLipTighten", 0.3325),
            ("cheekSquintL", 0.238),
            ("cheekSquintR", 0.238),
            ("noseSneerL", 0.45),
            ("noseSneerR", 0.45),
            ("nostrilFlare", 1.128),
            ("neckPlatysmaL", 1.37),
            ("neckPlatysmaR", 1.37),
            ("corr_browDownL_sneerL", corr_bs),
            ("corr_browDownR_sneerR", corr_bs),
            ("corr_jawOpen_upperUp_lowerDown", corr_w as f32),
        ];
        let push_shout = solve_pose_push(
            atomic,
            correctives,
            &shout_weights,
            28.775,
            corr_w,
            0.0,
            false,
            false,
            0.00352,
            0.00435 * s,
            0.00358,
        );
        merge_push_into(&mut correctives[c_idx].deltas, &push_shout);
        let wrap_shout = super::pilus_wrap::enforce_cheek_jaw_posed_wrap_clearance(
            mesh,
            lm,
            rig,
            is_skin_v,
            atomic,
            correctives,
            &super::pilus_wrap::PosedWrapSpec {
                weights: &shout_weights,
                jaw_deg: 28.775,
                target_weight: corr_w,
                min_clear_m: 0.00265 * s,
                max_drift_m: 0.00405,
                max_push_m: 0.0040,
            },
        );
        merge_push_into(&mut correctives[c_idx].deltas, &wrap_shout);
        let cone_shout = super::pilus_oral_cone::enforce_posed_oral_cone_clearance(
            mesh,
            lm,
            rig,
            is_skin_v,
            &lumen_ring,
            atomic,
            correctives,
            &super::pilus_oral_cone::OralConeSpec {
                weights: &shout_weights,
                jaw_deg: 28.775,
                target_weight: corr_w,
                margin_m: 0.0015 * s,
                flare_slope: 0.08,
                max_drift_m: 0.00405,
            },
        );
        merge_push_into(&mut correctives[c_idx].deltas, &cone_shout);
        let coh_shout = super::pilus_wrap::enforce_posed_perioral_shingle_cohesion(
            mesh,
            lm,
            rig,
            is_skin_v,
            atomic,
            correctives,
            &super::pilus_wrap::PosedWrapSpec {
                weights: &shout_weights,
                jaw_deg: 28.775,
                target_weight: corr_w,
                min_clear_m: 0.0020 * s,
                max_drift_m: 0.00405,
                max_push_m: 0.0040,
            },
            true,
        );
        merge_push_into(&mut correctives[c_idx].deltas, &coh_shout);
    }

    // Pass 3: `VISEME OO` (`9.985°`, `jawOpen = 0.441`, `jawForward = 0.2125`, `mouthFunnel = 0.85`,
    // `mouthPucker = 0.45` — exact lockstep with `viseme.rs`, `blendshape.rs`, `elastic_face.rs`) ->
    // first prevent pursed-chin X-crossover / inside-out folding on anterior chin beard vertices,
    // then partition exact posed-skin clearance cleanly across `corr_jawOpen_funnel` (52%) and
    // `corr_jawOpen_pucker` (48%).
    if let (Some(fn_idx), Some(pk_idx)) = (
        correctives.iter().position(|c| c.name == "corr_jawOpen_funnel"),
        correctives.iter().position(|c| c.name == "corr_jawOpen_pucker"),
    ) {
        use super::elastic_face::{
            VISEME_O_FUNNEL, VISEME_O_JAW_DEG, VISEME_O_JAW_FORWARD, VISEME_O_JAW_OPEN, VISEME_O_PUCKER,
        };
        let w_fn = (VISEME_O_JAW_OPEN * VISEME_O_FUNNEL).sqrt();
        let w_pk = (VISEME_O_JAW_OPEN * VISEME_O_PUCKER).sqrt();
        // Enforce C2-smoothed lateral X ordering (`sign(rx) * px >= 0.62 * |rx|` matching the
        // outer-perioral skin floor so chin beard glides smoothly WITH the rounded lower lip!)
        // PLUS laterally-smoothed `0.85×` root-anchored ribbon transfer on individual perioral
        // and chin beard cards so `VISEME OO` keeps adjacent beard cards overlapping with zero
        // vertical dark tear slits!
        {
            let mut pos_oo = mesh.positions.clone();
            for &(nm, w) in &[
                ("jawOpen", VISEME_O_JAW_OPEN as f32),
                ("jawForward", VISEME_O_JAW_FORWARD as f32),
                ("mouthFunnel", VISEME_O_FUNNEL as f32),
                ("mouthPucker", VISEME_O_PUCKER as f32),
            ] {
                if let Some(mt) = atomic.iter().find(|m| m.name == nm) {
                    apply_deltas_into(&mt.deltas, w, &mut pos_oo);
                }
            }
            apply_deltas_into(&correctives[fn_idx].deltas, w_fn as f32, &mut pos_oo);
            apply_deltas_into(&correctives[pk_idx].deltas, w_pk as f32, &mut pos_oo);
            let mut x_fn: BTreeMap<usize, [f32; 3]> = BTreeMap::new();
            let mut x_pk: BTreeMap<usize, [f32; 3]> = BTreeMap::new();
            for &v in &beard_verts {
                let ry = f64::from(mesh.positions[v][1]);
                let y_w = (1.0 - ss(stom[1] - 0.003 * s, stom[1] + 0.002 * s, ry))
                    * ss(0.18, 0.45, vert_jaw_w(v));
                if y_w <= 1e-4 {
                    continue;
                }
                let rx = f64::from(mesh.positions[v][0]);
                let ax = rx.abs();
                let px = f64::from(pos_oo[v][0]);
                let dx_raw = if ax <= 0.0005 * s {
                    -px
                } else {
                    let side = if rx > 0.0 { 1.0 } else { -1.0 };
                    let min_abs = 0.56 * ax;
                    if side * px < min_abs {
                        side * min_abs - px
                    } else {
                        0.0
                    }
                };
                let dx_fix = dx_raw * y_w;
                if dx_fix.abs() > 1e-5 {
                    pos_oo[v][0] += dx_fix as f32;
                    x_fn.insert(v, [(dx_fix * 0.52 / w_fn) as f32, 0.0, 0.0]);
                    x_pk.insert(v, [(dx_fix * 0.48 / w_pk) as f32, 0.0, 0.0]);
                }
            }
            // Compute per-card root displacement + signed root center strictly on chin/corner
            // beard cards (`y <= stom + 2 mm`, NEVER mixing mustache cards with jaw-lowered chin
            // cards!), then run 4 passes of lateral neighbor smoothing so overhanging corner cards
            // move as ONE continuous shingle curtain with zero `<= 5 px` tear slits!
            let card_oo_y_w = |y: f64| -> f64 {
                1.0 - ss(stom[1] - 0.002 * s, stom[1] + 0.004 * s, y)
            };
            let mut card_roots: Vec<([f64; 3], f64, f64, f64)> = Vec::with_capacity(beard_card_comps.len());
            for (_, roots, _) in &beard_card_comps {
                let mut d_root = [0.0f64; 3];
                let mut root_x_sum = 0.0f64;
                let mut root_y_sum = 0.0f64;
                for &rv in roots {
                    for k in 0..3 {
                        d_root[k] += f64::from(pos_oo[rv][k]) - f64::from(mesh.positions[rv][k]);
                    }
                    root_x_sum += f64::from(mesh.positions[rv][0]);
                    root_y_sum += f64::from(mesh.positions[rv][1]);
                }
                let inv_r = 1.0 / roots.len() as f64;
                for c in &mut d_root {
                    *c *= inv_r;
                }
                card_roots.push((d_root, root_x_sum * inv_r, root_y_sum * inv_r, card_oo_y_w(root_y_sum * inv_r)));
            }
            let n_cards = card_roots.len();
            for _pass in 0..4 {
                let prev: Vec<[f64; 3]> = card_roots.iter().map(|c| c.0).collect();
                for i in 0..n_cards {
                    let (_, xi, yi, wy_i) = card_roots[i];
                    if wy_i <= 1e-4 || xi.abs() > 0.062 * s { continue; }
                    let mut sum_d = [prev[i][0], prev[i][1], prev[i][2]];
                    let mut sum_w = 1.0f64;
                    for (j, &dj) in prev.iter().enumerate() {
                        if i == j { continue; }
                        let (_, xj, yj, wy_j) = card_roots[j];
                        if wy_j <= 1e-4 { continue; }
                        if xi * xj < -1e-6 { continue; }
                        let dx = (xi - xj).abs();
                        let dy = (yi - yj).abs();
                        if dx < 0.022 * s && dy < 0.018 * s {
                            let w = (1.0 - dx / (0.022 * s)) * (1.0 - dy / (0.018 * s)) * 0.72;
                            for k in 0..3 { sum_d[k] += dj[k] * w; }
                            sum_w += w;
                        }
                    }
                    for k in 0..3 {
                        card_roots[i].0[k] = sum_d[k] / sum_w;
                    }
                }
            }
            for (ci, (comp, _, avg_rx)) in beard_card_comps.iter().enumerate() {
                let x_env = 1.0 - ss(0.052 * s, 0.066 * s, *avg_rx);
                if x_env <= 1e-4 {
                    continue;
                }
                let (d_root, _, _, card_y_env) = card_roots[ci];
                let blend = 0.90 * x_env * card_y_env;
                if blend <= 1e-4 {
                    continue;
                }
                for &v in comp {
                    let cur_d = [
                        f64::from(pos_oo[v][0]) - f64::from(mesh.positions[v][0]),
                        f64::from(pos_oo[v][1]) - f64::from(mesh.positions[v][1]),
                        f64::from(pos_oo[v][2]) - f64::from(mesh.positions[v][2]),
                    ];
                    let mut corr_d = [
                        (d_root[0] - cur_d[0]) * blend,
                        (d_root[1] - cur_d[1]) * blend,
                        (d_root[2] - cur_d[2]) * blend,
                    ];
                    let clen = (corr_d[0] * corr_d[0] + corr_d[1] * corr_d[1] + corr_d[2] * corr_d[2]).sqrt();
                    if clen <= 1e-5 {
                        continue;
                    }
                    let max_rib = 0.0080 * s;
                    if clen > max_rib {
                        let sc = max_rib / clen;
                        for c in &mut corr_d { *c *= sc; }
                    }
                    for k in 0..3 {
                        pos_oo[v][k] += corr_d[k] as f32;
                    }
                    let e_fn = x_fn.entry(v).or_insert([0.0; 3]);
                    let e_pk = x_pk.entry(v).or_insert([0.0; 3]);
                    for k in 0..3 {
                        e_fn[k] += (corr_d[k] * 0.52 / w_fn) as f32;
                        e_pk[k] += (corr_d[k] * 0.48 / w_pk) as f32;
                    }
                }
            }
            // Also run 3 passes of lateral neighbor smoothing on UPPER mustache cards (`y >= stom + 4 mm`,
            // completely disjoint from chin cards so mustache and chin never mix!) so pursed upper-lip
            // mustache cards glide as one continuous shingle curtain with zero inter-card tear slits!
            let mut must_roots: Vec<([f64; 3], f64, f64, f64)> = Vec::with_capacity(beard_card_comps.len());
            for (_, roots, _) in &beard_card_comps {
                let mut d_root = [0.0f64; 3];
                let mut root_x_sum = 0.0f64;
                let mut root_y_sum = 0.0f64;
                for &rv in roots {
                    for k in 0..3 {
                        d_root[k] += f64::from(pos_oo[rv][k]) - f64::from(mesh.positions[rv][k]);
                    }
                    root_x_sum += f64::from(mesh.positions[rv][0]);
                    root_y_sum += f64::from(mesh.positions[rv][1]);
                }
                let inv_r = 1.0 / roots.len() as f64;
                for c in &mut d_root {
                    *c *= inv_r;
                }
                let ry_avg = root_y_sum * inv_r;
                let mw = ss(stom[1] + 0.0035 * s, stom[1] + 0.0075 * s, ry_avg);
                must_roots.push((d_root, root_x_sum * inv_r, ry_avg, mw));
            }
            for _pass in 0..3 {
                let prev: Vec<[f64; 3]> = must_roots.iter().map(|c| c.0).collect();
                for i in 0..n_cards {
                    let (_, xi, yi, wy_i) = must_roots[i];
                    if wy_i <= 1e-4 || xi.abs() > 0.044 * s { continue; }
                    let mut sum_d = [prev[i][0], prev[i][1], prev[i][2]];
                    let mut sum_w = 1.0f64;
                    for (j, &dj) in prev.iter().enumerate() {
                        if i == j { continue; }
                        let (_, xj, yj, wy_j) = must_roots[j];
                        if wy_j <= 1e-4 { continue; }
                        if xi * xj < -1e-6 { continue; }
                        let dx = (xi - xj).abs();
                        let dy = (yi - yj).abs();
                        if dx < 0.016 * s && dy < 0.012 * s {
                            let w = (1.0 - dx / (0.016 * s)) * (1.0 - dy / (0.012 * s)) * 0.65;
                            for k in 0..3 { sum_d[k] += dj[k] * w; }
                            sum_w += w;
                        }
                    }
                    for k in 0..3 {
                        must_roots[i].0[k] = sum_d[k] / sum_w;
                    }
                }
            }
            for (ci, (comp, _, avg_rx)) in beard_card_comps.iter().enumerate() {
                let x_env = 1.0 - ss(0.036 * s, 0.048 * s, *avg_rx);
                let (d_root, _, _, mw) = must_roots[ci];
                let blend = 0.60 * x_env * mw;
                if blend <= 1e-4 { continue; }
                for &v in comp {
                    let vy = f64::from(mesh.positions[v][1]);
                    // Protect hanging lower mustache tips right above the oral opening (`vy >= stom + 3.5 mm`).
                    let tip_guard = ss(stom[1] + 0.0025 * s, stom[1] + 0.0060 * s, vy);
                    let vb = blend * tip_guard;
                    if vb <= 1e-4 { continue; }
                    let cur_d = [
                        f64::from(pos_oo[v][0]) - f64::from(mesh.positions[v][0]),
                        f64::from(pos_oo[v][1]) - f64::from(mesh.positions[v][1]),
                        f64::from(pos_oo[v][2]) - f64::from(mesh.positions[v][2]),
                    ];
                    // Smooth strictly in lateral `X` (never pushing lower mustache fringes forward
                    // in `+Z` or downward in `-Y`, which would overhang the portrait-camera oral O!).
                    let mut corr_d = [
                        (d_root[0] - cur_d[0]) * vb,
                        0.0,
                        0.0,
                    ];
                    let clen = (corr_d[0] * corr_d[0] + corr_d[1] * corr_d[1] + corr_d[2] * corr_d[2]).sqrt();
                    if clen <= 1e-5 { continue; }
                    let max_rib = 0.0042 * s;
                    if clen > max_rib {
                        let sc = max_rib / clen;
                        for c in &mut corr_d { *c *= sc; }
                    }
                    for k in 0..3 {
                        pos_oo[v][k] += corr_d[k] as f32;
                    }
                    let e_fn = x_fn.entry(v).or_insert([0.0; 3]);
                    let e_pk = x_pk.entry(v).or_insert([0.0; 3]);
                    for k in 0..3 {
                        e_fn[k] += (corr_d[k] * 0.52 / w_fn) as f32;
                        e_pk[k] += (corr_d[k] * 0.48 / w_pk) as f32;
                    }
                }
            }
            merge_push_into(&mut correctives[fn_idx].deltas, &x_fn);
            merge_push_into(&mut correctives[pk_idx].deltas, &x_pk);
        }
        let oo_weights = [
            ("jawOpen", VISEME_O_JAW_OPEN as f32),
            ("jawForward", VISEME_O_JAW_FORWARD as f32),
            ("mouthFunnel", VISEME_O_FUNNEL as f32),
            ("mouthPucker", VISEME_O_PUCKER as f32),
            ("corr_jawOpen_funnel", w_fn as f32),
            ("corr_jawOpen_pucker", w_pk as f32),
        ];
        let merge_oo = |corr: &mut [crate::morph::CorrectiveTarget], push_oo: BTreeMap<usize, [f32; 3]>| {
            if !push_oo.is_empty() {
                let mut p_fn = BTreeMap::new();
                let mut p_pk = BTreeMap::new();
                for (v, dp) in push_oo {
                    let s_fn = (0.52 / w_fn) as f32;
                    let s_pk = (0.48 / w_pk) as f32;
                    p_fn.insert(v, [dp[0] * s_fn, dp[1] * s_fn, dp[2] * s_fn]);
                    p_pk.insert(v, [dp[0] * s_pk, dp[1] * s_pk, dp[2] * s_pk]);
                }
                merge_push_into(&mut corr[fn_idx].deltas, &p_fn);
                merge_push_into(&mut corr[pk_idx].deltas, &p_pk);
            }
        };
        // Stage 1: Chin & lower-corner beard clearance (`include_mustache = false`).
        // Merge Stage 1 before solving Stage 2 so upper-mustache vertices are never double-pushed.
        let push_oo_chin = solve_pose_push(
            atomic,
            correctives,
            &oo_weights,
            VISEME_O_JAW_DEG,
            1.0,
            0.0,
            false,
            false,
            0.00330 * s,
            0.00305 * s,
            0.00340 * s,
        );
        merge_oo(correctives, push_oo_chin);
        // Stage 2: Full mustache clearance (`ry >= stom - 6 mm`), followed by Stage-4b 3D
        // oral-aperture lumen frustum projection (`pilus_oral_cone`, `DISC-A3`) so zero mustache
        // or perioral beard tips overhang `oral_all` across `HOMO_V7_RECIPE` (`build = -0.25`),
        // `ANCIENT_SPEARMAN` (`build = -0.10`), and `Borin` (`build = +0.85`).
        let push_oo_must = solve_pose_push(
            atomic,
            correctives,
            &oo_weights,
            VISEME_O_JAW_DEG,
            1.0,
            0.0,
            false,
            true,
            0.00280 * s,
            0.00280 * s,
            0.00290 * s,
        );
        merge_oo(correctives, push_oo_must);
        let coh_oo = super::pilus_wrap::enforce_posed_perioral_shingle_cohesion(
            mesh,
            lm,
            rig,
            is_skin_v,
            atomic,
            correctives,
            &super::pilus_wrap::PosedWrapSpec {
                weights: &oo_weights,
                jaw_deg: VISEME_O_JAW_DEG,
                target_weight: 1.0,
                min_clear_m: 0.0019 * s,
                max_drift_m: 0.00405,
                max_push_m: 0.0035,
            },
            false,
        );
        merge_oo(correctives, coh_oo);
        let cone_oo = super::pilus_oral_cone::enforce_posed_oral_cone_clearance(
            mesh,
            lm,
            rig,
            is_skin_v,
            &lumen_ring,
            atomic,
            correctives,
            &super::pilus_oral_cone::OralConeSpec {
                weights: &oo_weights,
                jaw_deg: VISEME_O_JAW_DEG,
                target_weight: 1.0,
                margin_m: 0.0016 * s,
                flare_slope: 0.09,
                max_drift_m: 0.00405,
            },
        );
        merge_oo(correctives, cone_oo);
    }
}

// =============================================================================================
// Body PSD Shapes (`wristTwistPadL/R`, `shoulderRaisePadL/R`, `hipFlexPadL/R` — slots 60..66)
// =============================================================================================

/// Builds sculpted volume-preserving body PSD morph targets (`60..66`):
/// - `wristTwistPadL/R`: fills the radial wrist / thumb-base pinch crease during spear grip.
/// - `shoulderRaisePadL/R`: preserves deltoid cap fullness during arm elevation / `RUN CHARGE`.
/// - `hipFlexPadL/R`: preserves trochanteric/glute contour & smooths inguinal fold on gait flex.
fn build_body_psd_6_shapes(
    mesh: &crate::mesh::MeshData,
    rig: &crate::rig::Rig,
    is_skin_v: &[bool],
) -> [Vec<MorphDelta>; 6] {
    if mesh.joints.len() != mesh.positions.len() || mesh.weights.len() != mesh.positions.len() {
        return Default::default();
    }
    let to_d3 = |p: [f32; 3]| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
    let sub3 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let norm3 = |a: [f64; 3]| dot3(a, a).sqrt();
    let unit3 = |a: [f64; 3]| {
        let l = norm3(a);
        if l > 1e-9 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
    };
    let bone_idx = |name: &str| rig.bones.iter().position(|b| b.name == name);

    // 1. `wristTwistPadL/R` (60/61): radial wrist & thumb-base pinch volume preservation.
    let build_wrist = |suffix: &str, side_sign: f64| -> Vec<MorphDelta> {
        let (Some(fi), Some(hi)) = (
            bone_idx(&format!("forearm_{suffix}")),
            bone_idx(&format!("hand_{suffix}")),
        ) else {
            return Vec::new();
        };
        let t1i = bone_idx(&format!("thumb_1_{suffix}"));
        let ii = bone_idx(&format!("index_1_{suffix}"));
        let pi = bone_idx(&format!("pinky_1_{suffix}"));
        let f_head = to_d3(rig.bones[fi].head);
        let h_head = to_d3(rig.bones[hi].head);
        let h_tail = to_d3(rig.bones[hi].tail);
        let forearm_ax = unit3(sub3(h_head, f_head));
        let wrist_scale = (norm3(sub3(h_tail, h_head)) / 0.090).clamp(0.5, 1.8);
        let rad_dir = match (ii, pi) {
            (Some(i_b), Some(p_b)) => unit3(sub3(to_d3(rig.bones[i_b].head), to_d3(rig.bones[p_b].head))),
            _ => [0.0, 0.0, 1.0],
        };
        let crease_c = match t1i {
            Some(tb) => {
                let th = to_d3(rig.bones[tb].head);
                [0.55 * h_head[0] + 0.45 * th[0], 0.55 * h_head[1] + 0.45 * th[1], 0.55 * h_head[2] + 0.45 * th[2]]
            }
            None => h_head,
        };
        let allowed: Vec<u8> = [Some(fi), Some(hi), t1i].into_iter().flatten().map(|i| i as u8).collect();
        let mut deltas = Vec::new();
        for (vi, &pf) in mesh.positions.iter().enumerate() {
            if !is_skin_v.get(vi).copied().unwrap_or(false) { continue; }
            let p = to_d3(pf);
            if p[0] * side_sign <= 0.02 { continue; }
            let mut w_w = 0.0f64;
            for (k, &jb) in mesh.joints[vi].iter().enumerate() {
                if allowed.contains(&jb) {
                    w_w += f64::from(mesh.weights[vi][k]) / 255.0;
                }
            }
            if w_w < 0.20 { continue; }
            let n = to_d3(mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]));
            let rel_w = sub3(p, h_head);
            let ax_t = dot3(rel_w, forearm_ax);
            let g_wrist = gauss(ax_t, 0.002 * wrist_scale, 0.024 * wrist_scale);
            let d_crease = norm3(sub3(p, crease_c));
            let g_crease = gauss(d_crease, 0.0, 0.026 * wrist_scale);
            let rad_align = ss(-0.15, 0.65, dot3(n, rad_dir));
            let env = (0.45 * g_wrist + 0.55 * g_crease * (0.45 + 0.55 * rad_align)) * w_w.min(1.0);
            let lift = 0.0026 * wrist_scale * env;
            if lift < 2e-5 { continue; }
            let dpos = [
                (n[0] * lift + rad_dir[0] * 0.0006 * wrist_scale * g_crease * rad_align) as f32,
                (n[1] * lift + rad_dir[1] * 0.0006 * wrist_scale * g_crease * rad_align) as f32,
                (n[2] * lift + rad_dir[2] * 0.0006 * wrist_scale * g_crease * rad_align) as f32,
            ];
            let dnrm = [
                (rad_dir[0] * 0.08 * env) as f32,
                (rad_dir[1] * 0.08 * env) as f32,
                (rad_dir[2] * 0.08 * env) as f32,
            ];
            deltas.push(MorphDelta { vert: vi as u32, dpos, dnrm });
        }
        deltas
    };

    // 2. `shoulderRaisePadL/R` (62/63): deltoid cap fullness & axillary pinch preservation.
    let build_shoulder = |suffix: &str, side_sign: f64| -> Vec<MorphDelta> {
        let Some(ui) = bone_idx(&format!("upperarm_{suffix}")) else { return Vec::new() };
        let ci = bone_idx("chest");
        let si = bone_idx(&format!("shoulder_{suffix}")).or_else(|| bone_idx(&format!("clavicle_{suffix}")));
        let u_head = to_d3(rig.bones[ui].head);
        let u_tail = to_d3(rig.bones[ui].tail);
        let arm_scale = (norm3(sub3(u_tail, u_head)) / 0.30).clamp(0.5, 1.8);
        let deltoid_c = [u_head[0] + side_sign * 0.022 * arm_scale, u_head[1] + 0.014 * arm_scale, u_head[2]];
        let allowed: Vec<u8> = [Some(ui), si, ci].into_iter().flatten().map(|i| i as u8).collect();
        let mut deltas = Vec::new();
        for (vi, &pf) in mesh.positions.iter().enumerate() {
            if !is_skin_v.get(vi).copied().unwrap_or(false) { continue; }
            let p = to_d3(pf);
            if p[0] * side_sign < 0.055 * arm_scale { continue; }
            let mut w_s = 0.0f64;
            for (k, &jb) in mesh.joints[vi].iter().enumerate() {
                if allowed.contains(&jb) {
                    w_s += f64::from(mesh.weights[vi][k]) / 255.0;
                }
            }
            if w_s < 0.20 { continue; }
            let n = to_d3(mesh.normals.get(vi).copied().unwrap_or([0.0, 1.0, 0.0]));
            let d_cap = norm3(sub3(p, deltoid_c));
            let g_cap = gauss(d_cap, 0.0, 0.064 * arm_scale) * ss(0.065 * arm_scale, 0.125 * arm_scale, p[0] * side_sign);
            let cap_dir = ss(-0.15, 0.70, n[1] * 0.65 + (n[0] * side_sign) * 0.75);
            let lift = 0.0045 * arm_scale * g_cap * (0.35 + 0.65 * cap_dir) * w_s.min(1.0);
            if lift < 2e-5 { continue; }
            let dpos = [(n[0] * lift) as f32, (n[1] * lift + 0.0012 * arm_scale * g_cap * cap_dir) as f32, (n[2] * lift) as f32];
            let dnrm = [(side_sign * 0.06 * g_cap) as f32, (0.08 * g_cap * cap_dir) as f32, 0.0];
            deltas.push(MorphDelta { vert: vi as u32, dpos, dnrm });
        }
        deltas
    };

    // 3. `hipFlexPadL/R` (64/65): trochanteric/glute contour & anterior inguinal fold support.
    let build_hip = |suffix: &str, side_sign: f64| -> Vec<MorphDelta> {
        let Some(ti) = bone_idx(&format!("thigh_{suffix}")) else { return Vec::new() };
        let hi = bone_idx("hips").or_else(|| bone_idx("pelvis"));
        let t_head = to_d3(rig.bones[ti].head);
        let t_tail = to_d3(rig.bones[ti].tail);
        let leg_scale = (norm3(sub3(t_tail, t_head)) / 0.42).clamp(0.5, 1.8);
        let hip_c = [t_head[0] + side_sign * 0.025 * leg_scale, t_head[1] - 0.015 * leg_scale, t_head[2]];
        let allowed: Vec<u8> = [Some(ti), hi].into_iter().flatten().map(|i| i as u8).collect();
        let mut deltas = Vec::new();
        for (vi, &pf) in mesh.positions.iter().enumerate() {
            if !is_skin_v.get(vi).copied().unwrap_or(false) { continue; }
            let p = to_d3(pf);
            if p[0] * side_sign < 0.006 * leg_scale { continue; }
            let mut w_h = 0.0f64;
            for (k, &jb) in mesh.joints[vi].iter().enumerate() {
                if allowed.contains(&jb) {
                    w_h += f64::from(mesh.weights[vi][k]) / 255.0;
                }
            }
            if w_h < 0.20 { continue; }
            let n = to_d3(mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, -1.0]));
            let d_hip = norm3(sub3(p, hip_c));
            let side_ramp = ss(0.006 * leg_scale, 0.045 * leg_scale, p[0] * side_sign);
            let g_hip = gauss(d_hip, 0.0, 0.088 * leg_scale) * side_ramp;
            let glute_w = ss(-0.10, 0.65, -n[2] * 0.70 + (n[0] * side_sign) * 0.55);
            let inguin_w = ss(0.15, 0.75, n[2]) * gauss(p[1] - t_head[1], -0.010 * leg_scale, 0.045 * leg_scale);
            let lift = (0.0040 * glute_w + 0.0022 * inguin_w) * leg_scale * g_hip * w_h.min(1.0);
            if lift < 2e-5 { continue; }
            let dpos = [(n[0] * lift) as f32, (n[1] * lift) as f32, (n[2] * lift) as f32];
            let dnrm = [(side_sign * 0.05 * g_hip) as f32, 0.0, (-0.06 * g_hip * glute_w) as f32];
            deltas.push(MorphDelta { vert: vi as u32, dpos, dnrm });
        }
        deltas
    };

    [
        build_wrist("l", 1.0),
        build_wrist("r", -1.0),
        build_shoulder("l", 1.0),
        build_shoulder("r", -1.0),
        build_hip("l", 1.0),
        build_hip("r", -1.0),
    ]
}

// =============================================================================================
// Hand PSD Shapes (`handGripPadL/R` & `thumbOpposeWebL/R`)
// =============================================================================================

fn build_grip_pad_pair(
    mesh: &crate::mesh::MeshData,
    rig: &crate::rig::Rig,
    is_skin_v: &[bool],
) -> (Vec<MorphDelta>, Vec<MorphDelta>) {
    if mesh.joints.len() != mesh.positions.len() || mesh.weights.len() != mesh.positions.len() {
        return (Vec::new(), Vec::new());
    }
    let build_one = |suffix: &str, side_sign: f64| -> Vec<MorphDelta> {
        let bone_idx = |name: &str| rig.bones.iter().position(|b| b.name == name);
        let (Some(hi), Some(ii), Some(mi), Some(pi)) = (
            bone_idx(&format!("hand_{suffix}")),
            bone_idx(&format!("index_1_{suffix}")),
            bone_idx(&format!("middle_1_{suffix}")),
            bone_idx(&format!("pinky_1_{suffix}")),
        ) else {
            return Vec::new();
        };
        let to_d3 = |p: [f32; 3]| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
        let sub3 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross3 = |a: [f64; 3], b: [f64; 3]| [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let unit3 = |a: [f64; 3]| {
            let l = dot3(a, a).sqrt();
            if l > 1e-9 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
        };

        let (h_head, i_head, m_head, p_head) = (
            to_d3(rig.bones[hi].head),
            to_d3(rig.bones[ii].head),
            to_d3(rig.bones[mi].head),
            to_d3(rig.bones[pi].head),
        );
        let ri = bone_idx(&format!("ring_1_{suffix}"));
        let t1i = bone_idx(&format!("thumb_1_{suffix}"));
        let h_ax = unit3(sub3(m_head, h_head));
        let palm_len = dot3(sub3(m_head, h_head), sub3(m_head, h_head)).sqrt().max(0.045);
        let hand_scale = (palm_len / 0.092).clamp(0.5, 1.8);
        let rad_ax = unit3(sub3(i_head, p_head));
        let half_palm_w = (dot3(sub3(i_head, p_head), rad_ax).abs() * 0.5).max(0.022 * hand_scale);
        let mut palm_in = unit3(cross3(h_ax, rad_ax));
        if palm_in[0] * side_sign > 0.0 {
            palm_in = [-palm_in[0], -palm_in[1], -palm_in[2]];
        }
        let dorsal_ax = [-palm_in[0], -palm_in[1], -palm_in[2]];

        #[derive(Clone, Copy)]
        struct GripSeg { bone: u8, head: [f64; 3], tail: [f64; 3], pad_dir: [f64; 3], flat_m: f64 }
        let mut segs: Vec<GripSeg> = Vec::new();
        let mut mcp_pts: Vec<[f64; 3]> = Vec::new();
        let mut pip_pts: Vec<[f64; 3]> = Vec::new();
        for &(stem, flat_m) in &[
            ("index_1", 0.00070), ("index_2", 0.00130), ("index_3", 0.00010),
            ("middle_1", 0.00110), ("middle_2", 0.00130), ("middle_3", 0.00145),
            ("ring_1", 0.00060), ("ring_2", 0.00125), ("ring_3", 0.00025),
            ("pinky_1", 0.00095), ("pinky_2", 0.00115), ("pinky_3", 0.00010),
            ("thumb_1", 0.00095), ("thumb_2", 0.00145), ("thumb_3", 0.00025),
        ] {
            let Some(bi) = bone_idx(&format!("{stem}_{suffix}")) else { continue };
            let head = to_d3(rig.bones[bi].head);
            let tail = to_d3(rig.bones[bi].tail);
            if matches!(stem, "index_1" | "middle_1" | "ring_1" | "pinky_1") {
                mcp_pts.push(head);
            } else if matches!(stem, "index_2" | "middle_2" | "ring_2" | "pinky_2") {
                pip_pts.push(head);
            }
            let ax = unit3(sub3(tail, head));
            let base_dir = if stem.starts_with("thumb") {
                let toward_idx = sub3(i_head, head);
                unit3([
                    toward_idx[0] * 0.7 + palm_in[0] * 0.3,
                    toward_idx[1] * 0.7 + palm_in[1] * 0.3,
                    toward_idx[2] * 0.7 + palm_in[2] * 0.3,
                ])
            } else {
                palm_in
            };
            let proj = dot3(base_dir, ax);
            let pad_dir = unit3([base_dir[0] - ax[0] * proj, base_dir[1] - ax[1] * proj, base_dir[2] - ax[2] * proj]);
            segs.push(GripSeg { bone: bi as u8, head, tail, pad_dir, flat_m });
        }
        let palm_bones: Vec<u8> = [Some(hi), Some(ii), Some(mi), ri, Some(pi), t1i]
            .into_iter()
            .flatten()
            .map(|b| b as u8)
            .collect();
        let all_hand_bones: Vec<u8> = palm_bones
            .iter()
            .copied()
            .chain(segs.iter().map(|s| s.bone))
            .collect();
        let thenar_c = match t1i {
            Some(tb) => {
                let th = to_d3(rig.bones[tb].head);
                let tt = to_d3(rig.bones[tb].tail);
                [
                    0.35 * h_head[0] + 0.35 * th[0] + 0.30 * tt[0],
                    0.35 * h_head[1] + 0.35 * th[1] + 0.30 * tt[1],
                    0.35 * h_head[2] + 0.35 * th[2] + 0.30 * tt[2],
                ]
            }
            None => [
                0.65 * h_head[0] + 0.35 * i_head[0],
                0.65 * h_head[1] + 0.35 * i_head[1],
                0.65 * h_head[2] + 0.35 * i_head[2],
            ],
        };
        let hypo_c = [
            0.52 * h_head[0] + 0.48 * p_head[0],
            0.52 * h_head[1] + 0.48 * p_head[1],
            0.52 * h_head[2] + 0.48 * p_head[2],
        ];
        // Palmar-radial cupping direction rotating the 4th/5th metacarpal arch around the pole shaft.
        let cup_dir = unit3([
            palm_in[0] * 0.90 + rad_ax[0] * 0.43,
            palm_in[1] * 0.90 + rad_ax[1] * 0.43,
            palm_in[2] * 0.90 + rad_ax[2] * 0.43,
        ]);

        let mut deltas = Vec::new();
        for (vi, &pf) in mesh.positions.iter().enumerate() {
            if !is_skin_v.get(vi).copied().unwrap_or(false) { continue; }
            let mut w_all = 0.0f64;
            let mut w_palm = 0.0f64;
            let mut best_w = 0.0f64;
            let mut best_seg = None;
            for (k, &jb) in mesh.joints[vi].iter().enumerate() {
                let w = f64::from(mesh.weights[vi][k]) / 255.0;
                if w <= 1e-4 { continue; }
                if all_hand_bones.contains(&jb) { w_all += w; }
                if palm_bones.contains(&jb) { w_palm += w; }
                if w > best_w {
                    if let Some(seg) = segs.iter().find(|s| s.bone == jb) {
                        best_w = w;
                        best_seg = Some(*seg);
                    }
                }
            }
            if w_all < 0.25 { continue; }
            let p = to_d3(pf);
            let n = to_d3(mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]));
            let mut dp = [0.0f64; 3];
            let mut dn = [0.0f64; 3];

            // 1. Volar finger/thumb pad flattening against the shaft.
            if let Some(GripSeg { head, tail, pad_dir, flat_m, .. }) = best_seg {
                if best_w >= 0.35 {
                    let volar = dot3(n, pad_dir);
                    if volar > 0.20 {
                        let ab = sub3(tail, head);
                        let t = (dot3(sub3(p, head), ab) / dot3(ab, ab).max(1e-10)).clamp(0.0, 1.0);
                        let pad_env = dmath::sin_cos_deg(180.0 * t.clamp(0.05, 0.95)).0.max(0.0).sqrt();
                        let k = ss(0.20, 0.80, volar) * pad_env * best_w.min(1.0);
                        let compress = flat_m * k;
                        for c in 0..3 {
                            dp[c] -= pad_dir[c] * compress;
                            dn[c] += (pad_dir[c] - n[c]) * (0.25 * k);
                        }
                    }
                }
            }

            // 2. CMC IV–V palmar cupping (`2.2 mm` ring / `4.0 mm` pinky palmar-radial shift
            //    bringing the ulnar metacarpal arch smoothly around the spear shaft without
            //    over-driving the hypothenar heel into thick `35 mm` shafts).
            let along = dot3(sub3(p, h_head), h_ax) / palm_len;
            if w_palm >= 0.25 && (0.12..=1.18).contains(&along) {
                let u_uln = dot3(sub3(p, m_head), [-rad_ax[0], -rad_ax[1], -rad_ax[2]]) / half_palm_w;
                if u_uln > 0.02 {
                    let along_cup = ss(0.14, 0.78, along) * (1.0 - ss(1.06, 1.18, along));
                    // Smooth ramp: 0 at middle ray (`u_uln=0`), `2.2 mm` at ring (`u_uln=0.52`),
                    // `4.0 mm` at pinky (`u_uln=1.0`).
                    let u_cl = u_uln.clamp(0.0, 1.15);
                    let cup_mm = 0.0022 * ss(0.02, 0.52, u_cl) + 0.0018 * ss(0.42, 1.00, u_cl);
                    let cup_m = cup_mm * hand_scale * along_cup * w_palm.min(1.0);
                    for c in 0..3 {
                        dp[c] += cup_dir[c] * cup_m;
                    }
                }
            }

            // 3. Dorsal MCP (`+1.8 mm`) & PIP (`+1.3 mm`) bony condyle lift under grip flexion.
            let dorsal_align = ss(0.20, 0.72, dot3(n, dorsal_ax));
            if dorsal_align > 1e-4 {
                let mut mcp_g = 0.0f64;
                for &mc_p in &mcp_pts {
                    let d = sub3(p, mc_p);
                    mcp_g = mcp_g.max(gauss(dot3(d, d).sqrt(), 0.0, 0.0095 * hand_scale));
                }
                let mut pip_g = 0.0f64;
                for &pp_p in &pip_pts {
                    let d = sub3(p, pp_p);
                    pip_g = pip_g.max(gauss(dot3(d, d).sqrt(), 0.0, 0.0075 * hand_scale));
                }
                let lift = (0.0018 * mcp_g + 0.0013 * pip_g) * hand_scale * dorsal_align * w_all.min(1.0);
                if lift > 1e-5 {
                    for c in 0..3 {
                        dp[c] += dorsal_ax[c] * lift;
                        dn[c] += dorsal_ax[c] * (0.14 * (mcp_g + 0.75 * pip_g) * dorsal_align);
                    }
                }
            }

            // 4. Palmar thenar & hypothenar heel squash (`+3.5 mm` cushion spread on shaft load,
            //    extending smoothly across the distal hypothenar pad `along <= 0.94` so thick
            //    35 mm shafts compress the fleshy ulnar palm cleanly without skin penetration).
            let palmar_align = ss(0.12, 0.68, dot3(n, palm_in));
            if w_palm >= 0.25 && palmar_align > 1e-4 && (0.06..=0.96).contains(&along) {
                let along_th = ss(0.06, 0.14, along) * (1.0 - ss(0.66, 0.78, along));
                let along_hy = ss(0.06, 0.14, along) * (1.0 - ss(0.78, 0.96, along));
                let dt = sub3(p, thenar_c);
                let g_th = gauss(dot3(dt, dt).sqrt(), 0.0, 0.024 * hand_scale) * along_th;
                let dh = sub3(p, hypo_c);
                let g_hy = gauss(dot3(dh, dh).sqrt(), 0.0, 0.026 * hand_scale) * along_hy;
                let pad_w = w_palm.min(1.0) * palmar_align;
                if g_th > 1e-3 {
                    let sq = 0.0035 * hand_scale * g_th * pad_w;
                    for c in 0..3 {
                        dp[c] += (rad_ax[c] * 0.65 - palm_in[c] * 0.45 - h_ax[c] * 0.20) * sq;
                    }
                }
                if g_hy > 1e-3 {
                    let sq = 0.0035 * hand_scale * g_hy * pad_w;
                    for c in 0..3 {
                        dp[c] += (-rad_ax[c] * 0.55 - palm_in[c] * 0.62 - h_ax[c] * 0.18) * sq;
                    }
                }
                // Concave central palmar arch cushion: gently brings the recessed center palm
                // (`|u_uln| <= 0.72`, `along ∈ [0.18, 0.98]`) forward onto thick 35 mm handles
                // without affecting the ulnar hypothenar heel (`g_hy`) or finger cross-sections.
                let u_uln_c = dot3(sub3(p, m_head), [-rad_ax[0], -rad_ax[1], -rad_ax[2]]) / half_palm_w;
                let w_ctr_lat = 1.0 - ss(0.30, 0.72, u_uln_c.abs());
                let w_ctr_len = ss(0.18, 0.36, along) * (1.0 - ss(0.84, 0.98, along));
                let w_ctr = w_ctr_lat * w_ctr_len * pad_w;
                if w_ctr > 1e-3 {
                    let fill_m = 0.0036 * hand_scale * w_ctr;
                    for c in 0..3 {
                        dp[c] += palm_in[c] * fill_m;
                    }
                }
            }

            if dot3(dp, dp).sqrt() < 2e-5 { continue; }
            deltas.push(MorphDelta {
                vert: vi as u32,
                dpos: dp.map(|v| v as f32),
                dnrm: dn.map(|v| v as f32),
            });
        }
        deltas
    };
    (build_one("l", 1.0), build_one("r", -1.0))
}

/// Builds pose-space deformation shapes (`thumbOpposeWebL/R`) sculpting the widened thenar eminence
/// roll and 1st dorsal interosseous compression across `along = 0.15..0.68` when the thumb opposes.
fn build_thumb_oppose_web_pair(
    mesh: &crate::mesh::MeshData,
    rig: &crate::rig::Rig,
    is_skin_v: &[bool],
) -> (Vec<MorphDelta>, Vec<MorphDelta>) {
    if mesh.joints.len() != mesh.positions.len() || mesh.weights.len() != mesh.positions.len() {
        return (Vec::new(), Vec::new());
    }
    let build_one = |suffix: &str, side_sign: f64| -> Vec<MorphDelta> {
        let bone_idx = |name: &str| rig.bones.iter().position(|b| b.name == name);
        let (Some(hi), Some(t1i), Some(t2i), Some(ii), Some(mi), Some(pi)) = (
            bone_idx(&format!("hand_{suffix}")),
            bone_idx(&format!("thumb_1_{suffix}")),
            bone_idx(&format!("thumb_2_{suffix}")),
            bone_idx(&format!("index_1_{suffix}")),
            bone_idx(&format!("middle_1_{suffix}")),
            bone_idx(&format!("pinky_1_{suffix}")),
        ) else {
            return Vec::new();
        };
        let to_d3 = |p: [f32; 3]| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
        let sub3 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot3 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross3 = |a: [f64; 3], b: [f64; 3]| [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let unit3 = |a: [f64; 3]| {
            let l = dot3(a, a).sqrt();
            if l > 1e-9 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
        };

        let h_head = to_d3(rig.bones[hi].head);
        let t1_tail = to_d3(rig.bones[t1i].tail);
        let i_head = to_d3(rig.bones[ii].head);
        let m_head = to_d3(rig.bones[mi].head);
        let p_head = to_d3(rig.bones[pi].head);

        let palm_len = dot3(sub3(m_head, h_head), sub3(m_head, h_head)).sqrt().max(0.045);
        let h_ax = unit3(sub3(m_head, h_head));
        let rad_ax = unit3(sub3(i_head, p_head));
        let palm_w = dot3(sub3(i_head, p_head), rad_ax).abs().max(0.045);
        let mut palm_in = unit3(cross3(h_ax, rad_ax));
        if palm_in[0] * side_sign > 0.0 {
            palm_in = [-palm_in[0], -palm_in[1], -palm_in[2]];
        }
        let dorsal_ax = [-palm_in[0], -palm_in[1], -palm_in[2]];
        let hand_scale = (palm_len / 0.095).clamp(0.5, 1.8);
        let web_c = [
            0.52 * t1_tail[0] + 0.48 * i_head[0],
            0.52 * t1_tail[1] + 0.48 * i_head[1],
            0.52 * t1_tail[2] + 0.48 * i_head[2],
        ];
        let allowed = [hi as u8, t1i as u8, t2i as u8, ii as u8];

        let mut deltas = Vec::new();
        for (vi, &pf) in mesh.positions.iter().enumerate() {
            if !is_skin_v.get(vi).copied().unwrap_or(false) { continue; }
            let mut w_hand = 0.0f64;
            for (k, &jb) in mesh.joints[vi].iter().enumerate() {
                if allowed.contains(&jb) {
                    w_hand += f64::from(mesh.weights[vi][k]) / 255.0;
                }
            }
            if w_hand < 0.25 { continue; }
            let p = to_d3(pf);
            let n = to_d3(mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]));
            let along = dot3(sub3(p, h_head), h_ax) / palm_len;
            let u_rad = dot3(sub3(p, m_head), rad_ax) / palm_w;

            // Widened `along = 0.15..0.68` palmar thenar roll & 1st dorsal interosseous mound.
            let along_env = ss(0.11, 0.22, along) * (1.0 - ss(0.60, 0.74, along));
            let rad_thenar = ss(-0.08, 0.32, u_rad) * (1.0 - ss(0.88, 1.25, u_rad));
            let g_thenar = along_env * rad_thenar * ss(0.05, 0.65, dot3(n, palm_in));

            let rad_inteross = ss(0.12, 0.42, u_rad) * (1.0 - ss(0.95, 1.32, u_rad));
            let g_inteross = along_env * rad_inteross * ss(0.05, 0.65, dot3(n, dorsal_ax));

            let dw = sub3(p, web_c);
            let g_web = gauss(dot3(dw, dw).sqrt(), 0.0, 0.022 * hand_scale);
            let w_tot = w_hand.min(1.0);

            let bulge = 0.0030 * hand_scale * g_thenar * w_tot;
            let dor_comp = 0.0022 * hand_scale * g_inteross * w_tot;
            let relief = 0.0014 * hand_scale * g_web * w_tot;
            let dp = [
                palm_in[0] * bulge - rad_ax[0] * (0.40 * bulge)
                    + dorsal_ax[0] * dor_comp
                    + (h_ax[0] * 0.45 - palm_in[0] * 0.55) * relief,
                palm_in[1] * bulge - rad_ax[1] * (0.40 * bulge)
                    + dorsal_ax[1] * dor_comp
                    + (h_ax[1] * 0.45 - palm_in[1] * 0.55) * relief,
                palm_in[2] * bulge - rad_ax[2] * (0.40 * bulge)
                    + dorsal_ax[2] * dor_comp
                    + (h_ax[2] * 0.45 - palm_in[2] * 0.55) * relief,
            ];
            if dot3(dp, dp).sqrt() < 2e-5 { continue; }
            let dn = [
                (palm_in[0] * 0.16 * g_thenar * w_tot + dorsal_ax[0] * 0.14 * g_inteross * w_tot) as f32,
                (palm_in[1] * 0.16 * g_thenar * w_tot + dorsal_ax[1] * 0.14 * g_inteross * w_tot) as f32,
                (palm_in[2] * 0.16 * g_thenar * w_tot + dorsal_ax[2] * 0.14 * g_inteross * w_tot) as f32,
            ];
            deltas.push(MorphDelta { vert: vi as u32, dpos: dp.map(|v| v as f32), dnrm: dn });
        }
        deltas
    };
    (build_one("l", 1.0), build_one("r", -1.0))
}

// =============================================================================================
// Full 66 Split L/R Atomic Shape Baker (`ATOMIC_SHAPES[0..66]`)
// =============================================================================================

/// Builds the 56 facial atomic shapes (`0..56`) plus empty hand/body PSD slots (`56..66`) in exact
/// [`ATOMIC_SHAPES`] order with bit-exact L/R mirror symmetry.
fn build_atomic_66_shapes(
    mesh: &crate::mesh::MeshData,
    lm: &HeadLandmarks,
    rig: Option<&crate::rig::Rig>,
    is_skin_v: &[bool],
    eye_c_l: [f64; 3],
    eye_r_l: f64,
) -> Vec<MorphTarget> {
    let mut targets: Vec<MorphTarget> = ATOMIC_SHAPES
        .iter()
        .map(|&name| MorphTarget { name: name.to_owned(), deltas: Vec::new() })
        .collect();

    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        pt("head.face.sellion"), pt("head.face.glabella"), pt("head.nose.tip"),
        pt("head.nose.ala_l"), pt("head.face.subnasale"),
    ) else { return targets; };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.eye_l.inner"), pt("head.eye_l.outer"), pt("head.eye_l.lower"), pt("head.eye_l.upper"),
    ) else { return targets; };
    let (Some(cheek), Some(gon), Some(pog), Some(ul), Some(ll), Some(stom), Some(mc)) = (
        pt("head.cheek_l.apex"), pt("head.jaw.gonion_l"), pt("head.chin.pogonion"),
        pt("head.mouth.upper_mid"), pt("head.mouth.lower_mid"), pt("head.mouth.stomion"),
        pt("head.mouth.corner_l"),
    ) else { return targets; };

    let s = lm.face_scale.max(0.5);
    let menton = pt("head.face.menton").unwrap_or([0.0, pog[1] - 0.014 * s, pog[2] - 0.008 * s]);
    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * s, glab[2]]);
    let brow_in = pt("head.brow_l.inner").unwrap_or([ei[0] * 0.65, brow_pk[1] - 0.003 * s, glab[2]]);
    let brow_out = pt("head.brow_l.outer").unwrap_or([eo[0] + 0.008 * s, brow_pk[1] - 0.004 * s, eo[2]]);
    let y_min = lm.neck_bottom_y - 0.035 * s;
    let y_max = lm.vertex[1] + 0.010 * s;
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);
    let eye_open_h = (eu[1] - el[1]).max(0.006 * s);
    let y_mid_canthus = 0.5 * (ei[1] + eo[1]);

    // TMJ jaw pivot + per-vertex jaw-open weight (uses smoothed rig skin weights when rigged).
    let jaw_pivot = rig
        .and_then(|r| r.bones.iter().find(|b| b.name == "jaw"))
        .map(|b| [0.0, f64::from(b.head[1]), f64::from(b.head[2])])
        .unwrap_or([0.0, gon[1] + 0.042 * s, gon[2] - 0.008 * s]);
    let jaw_bone_ids: Vec<u8> = rig.map_or_else(Vec::new, |r| {
        ["jaw", "lip_lo", "chin", "tongue"]
            .iter()
            .filter_map(|&nm| r.bones.iter().position(|b| b.name == nm).map(|i| i as u8))
            .collect()
    });
    let mouth_bone_ids: Vec<u8> = rig.map_or_else(Vec::new, |r| {
        ["mouth_l", "mouth_r"]
            .iter()
            .filter_map(|&nm| r.bones.iter().position(|b| b.name == nm).map(|i| i as u8))
            .collect()
    });
    let has_skin = mesh.joints.len() == mesh.positions.len()
        && mesh.weights.len() == mesh.positions.len()
        && !jaw_bone_ids.is_empty();

    let (jaw_sin, jaw_cos) = dmath::sin_cos_deg(10.8);

    // Helper: spherical rotation of `p` around horizontal +X axis through `eye_c` by angle `theta`
    // (positive theta rotates +Y down toward +Z over the corneal dome).
    let sphere_rot_x = |p: [f64; 3], ec: [f64; 3], theta: f64| -> [f64; 3] {
        let (st, ct) = dmath::sin_cos_f64(theta);
        let vy = p[1] - ec[1];
        let vz = p[2] - ec[2];
        let ny = vy * ct - vz * st;
        let nz = vy * st + vz * ct;
        [0.0, ny - vy, nz - vz]
    };

    for (vi, &pf) in mesh.positions.iter().enumerate() {
        if !is_skin_v.get(vi).copied().unwrap_or(false) { continue; }
        let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
        if p[1] < y_min || p[1] > y_max || p[2] < gon[2] - 0.055 * s { continue; }
        let nf = mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]);
        let n = [f64::from(nf[0]), f64::from(nf[1]), f64::from(nf[2])];
        let ax = p[0].abs();
        let on_mid = ax < 1e-4;
        let front = ss(-0.15, 0.35, n[2]);
        let z_face = ss(gon[2] - 0.028 * s, gon[2] + 0.012 * s, p[2]);
        // Smooth jaw-bone influence (`0` on upper lip, `~0.4` at corner, `1` on lower lip/chin)
        // cleanly separates tightly-sealed upper vs lower vermilions (`0.10 mm` rest gap).
        let (wj_vert, wm_vert) = if has_skin {
            let (mut wj, mut wm) = (0.0, 0.0);
            for k in 0..4 {
                let b = mesh.joints[vi][k];
                let w = f64::from(mesh.weights[vi][k]) / 255.0;
                if jaw_bone_ids.contains(&b) { wj += w; }
                if mouth_bone_ids.contains(&b) { wm += w; }
            }
            (wj, wm)
        } else {
            (1.0 - ss(stom[1] - 0.002 * s, stom[1] + 0.002 * s, p[1]), 0.0)
        };
        let lo_lip_sep = ss(0.28, 0.68, wj_vert);
        let up_lip_sep = 1.0 - lo_lip_sep;

        let mut push_d = |idx: usize, mut dp: [f64; 3], mut dn: [f64; 3], lock_mid_x: bool| {
            if lock_mid_x && on_mid {
                dp[0] = 0.0;
                dn[0] = 0.0;
            }
            let mag = (dp[0] * dp[0] + dp[1] * dp[1] + dp[2] * dp[2]).sqrt();
            if mag > 1.5e-5 {
                targets[idx].deltas.push(MorphDelta {
                    vert: vi as u32,
                    dpos: [dp[0] as f32, dp[1] as f32, dp[2] as f32],
                    dnrm: [dn[0] as f32, dn[1] as f32, dn[2] as f32],
                });
            }
        };

        // ---- A. PAIRED LEFT (+1) / RIGHT (-1) SHAPES (strictly mirrored via ONE formula) ----
        for &(side, s_off) in &[(1.0f64, 0usize), (-1.0f64, 1usize)] {
            let x_s = p[0] * side;
            // Strict lateral mask: strictly 0 on midline and opposite half, C1 ramp over 0..4 mm.
            let m_lat = ss(0.0, 0.004 * s, x_s);
            // Partition-of-unity midline split: m_mid(+x) + m_mid(-x) == 1.0 across -4..+4 mm.
            let m_mid = ss(-0.004 * s, 0.004 * s, x_s);
            let ec = [eye_c_l[0] * side, eye_c_l[1], eye_c_l[2]];

            // 0/1: browDownL / browDownR (mid_split) — pivoted corrugator-procerus fury vector field
            // around `x_piv = brow_pk.x + 6 mm`: `-9.5 mm` medial head plunge, `-3.5 mm` peak drop,
            // `+1.0 mm` lateral tail hold/lift (`-18°..-20°` fury V-angle), `-4.4 mm/side` medial
            // knitting, `+3.8 mm` forward +Z corrugator belly shelf (`x ∈ [9, 24] mm`), `-2.4 mm`
            // twin vertical glabellar valleys (`x = ±6.0 mm`), `+1.4 mm` central pillow (`x = 0`),
            // and `-2.2 mm` horizontal procerus fold (`y = sel.y + 2 mm`).
            if m_mid > 1e-4 && p[1] >= sel[1] - 0.008 * s && p[1] <= glab[1] + 0.056 * s && x_s <= eo[0] + 0.028 * s {
                let x_piv = brow_pk[0] + 0.006 * s;
                let y_e = ss(sel[1] - 0.008 * s, sel[1] + 0.002 * s, p[1])
                    * (1.0 - ss(glab[1] + 0.036 * s, glab[1] + 0.056 * s, p[1]));
                let sigma_y = if p[1] >= brow_pk[1] { 0.026 * s } else { 0.015 * s };
                let g_y = gauss(p[1], brow_pk[1] - 0.001 * s, sigma_y) * front * y_e;
                let y_lid_guard = if x_s > ei[0] - 0.004 * s {
                    ss(eu[1] - 0.001 * s, eu[1] + 0.006 * s, p[1])
                } else {
                    1.0
                };
                let med_zone = 1.0 - ss(brow_in[0] * 0.85, x_piv + 0.002 * s, x_s);
                let pk_zone = gauss(x_s, brow_pk[0] - 0.005 * s, 0.010 * s);
                let lat_zone = ss(x_piv - 0.005 * s, brow_out[0] - 0.002 * s, x_s)
                    * (1.0 - ss(brow_out[0] + 0.008 * s, brow_out[0] + 0.024 * s, x_s));
                let knit_env = ss(0.0015 * s, 0.0075 * s, x_s)
                    * (1.0 - ss(brow_pk[0] - 0.002 * s, brow_out[0] + 0.008 * s, x_s))
                    * g_y * y_lid_guard * m_mid;
                // Strictly clamp twin "11" glabellar valleys & central pillow to the lower glabella
                // (`y ∈ [sel.y, glab.y + 18 mm]`, fading cleanly to `0.0` by `glab.y + 22 mm`) so
                // vertical frown lines NEVER cut up into the middle/upper forehead!
                let glab_11_y = ss(sel[1] - 0.003 * s, sel[1] + 0.002 * s, p[1])
                    * (1.0 - ss(glab[1] + 0.015 * s, glab[1] + 0.022 * s, p[1]));
                let corr_belly = gauss2(x_s, p[1], 0.0165 * s, brow_pk[1] - 0.001 * s, 0.0088 * s, 0.0095 * s)
                    * ss(0.0075 * s, 0.0110 * s, x_s)
                    * front * y_e * (1.0 - ss(glab[1] + 0.016 * s, glab[1] + 0.024 * s, p[1])) * y_lid_guard * m_mid;
                let glab_v = gauss2(x_s, p[1], 0.0060 * s, glab[1] + 0.004 * s, 0.0026 * s, 0.0075 * s)
                    * front * glab_11_y * m_mid;
                let glab_pil = gauss2(x_s, p[1], 0.0, glab[1] + 0.003 * s, 0.0032 * s, 0.0070 * s)
                    * front * glab_11_y * m_mid;
                let proc = gauss2(x_s, p[1], 0.0, sel[1] + 0.002 * s, 0.013 * s, 0.0032 * s)
                    * front * glab_11_y * m_mid;
                let dx = side * (-0.0050 * knit_env) * s;
                let dy = (-0.0090 * med_zone - 0.0024 * pk_zone + 0.0013 * lat_zone) * s * g_y * y_lid_guard * m_mid;
                let dz = (0.0038 * corr_belly - 0.0024 * glab_v + 0.0014 * glab_pil - 0.0022 * proc) * s;
                push_d(s_off, [dx, dy, dz], [side * 0.22 * (corr_belly - glab_v), -0.20 * proc, 0.0], false);
            }

            // 3/4: browOuterUpL / browOuterUpR (lateral) — smooth wide frontalis lift (furrows in wrinkle atlas).
            if m_lat > 1e-4 && p[1] >= eu[1] + 0.003 * s && p[1] <= glab[1] + 0.074 * s && x_s >= ei[0] * 0.45 {
                let g = gauss2(x_s, p[1], 0.45 * brow_pk[0] + 0.55 * brow_out[0], brow_pk[1] + 0.008 * s, 0.026 * s, 0.026 * s)
                    * ss(ei[0] * 0.45, ei[0] + 0.007 * s, x_s)
                    * ss(eu[1] + 0.003 * s, brow_pk[1] - 0.001 * s, p[1])
                    * (1.0 - ss(glab[1] + 0.052 * s, glab[1] + 0.072 * s, p[1]))
                    * front * m_lat;
                if g > 1e-4 {
                    push_d(3 + s_off, [side * 0.0003 * s * g, 0.0028 * s * g, -0.0007 * s * g], [0.0; 3], false);
                }
            }

            // 5..18: Eye shapes (all strict lateral `m_lat > 0`, x_s > 0)
            if m_lat > 1e-4 && p[1] >= cheek[1] - 0.016 * s && p[1] <= brow_pk[1] + 0.016 * s
                && x_s >= ei[0] - 0.016 * s && x_s <= eo[0] + 0.022 * s && p[2] >= ec[2] - 0.012 * s
            {
                let z_lid = ss(ec[2] - 0.007 * s, ec[2] + 0.004 * s, p[2]);
                let tx = ((x_s - ei[0]) / (eo[0] - ei[0]).max(0.012 * s)).clamp(0.0, 1.0);
                let c_arch = dmath::sin_cos_f64(dmath::PI * tx).0.max(0.0);
                let tx_w = ((x_s - (ei[0] - 0.0055 * s)) / ((eo[0] + 0.0065 * s) - (ei[0] - 0.0055 * s)).max(0.016 * s)).clamp(0.0, 1.0);
                let c_wide = dmath::sin_cos_f64(dmath::PI * tx_w).0.max(0.0);
                // Level-horizon kissing closure: drive upper and lower palpebral margins to ONE
                // flat meeting height `y_meet` across the central fissure (`tx ∈ [0.22..0.78]`)
                // while sealing medial/lateral canthus wings cleanly, neutralizing canthal tilt
                // so `up_min_y - lo_max_y ∈ +0.04..+0.20 mm` AND `L_px == 0` simultaneously!
                let c_canthus = ss(0.00, 0.04, tx_w) * (1.0 - ss(0.96, 1.00, tx_w));
                let y_split = lerp(ei[1], eo[1], tx) + (0.5 * (eu[1] + el[1]) - y_mid_canthus) * c_arch;
                let is_up = p[1] >= y_split - 0.0005 * s;
                let v_up = if is_up { 1.0 - ss(eu[1] - 0.0005 * s, brow_pk[1] + 0.008 * s, p[1]) } else { 0.0 };
                let v_lo = if !is_up { ss(cheek[1] - 0.008 * s, el[1] + 0.0005 * s, p[1]) } else { 0.0 };
                let r_drape = (eye_r_l + 0.0024 * s).max(0.011 * s);

                // 5/6: eyeBlinkL / eyeBlinkR — anatomical monotonic tarsal-plate spherical drape
                //      with flat-center palpebral horizon `y_meet(tx)` and flush Z-convergence:
                //      lash margin (`eye_lash`/`eye_lid`) takes full closure travel while the
                //      pretarsal fold (`eye_tarsal`) tapers monotonically away from the seam so
                //      neither lid overhangs in Z or crosses in Y (`lid_gap_mm ∈ [0.02, 0.16] mm`,
                //      `border_depth_step <= 1.0 mm`, `0 px` leak across all 9 cone angles).
                {
                    let y_meet_ctr = 0.24 * eu[1] + 0.76 * el[1];
                    let y_canth_line = lerp(ei[1], eo[1], tx);
                    let arch_flat = ss(0.00, 0.18, tx) * (1.0 - ss(0.82, 1.00, tx));
                    let y_meet = lerp(y_canth_line, y_meet_ctr, arch_flat);
                    let y_lash_u = y_canth_line + (eu[1] - y_mid_canthus) * 0.82 * c_arch;
                    let y_lash_l = y_canth_line + (el[1] - y_mid_canthus) * 0.98 * c_arch;
                    let z_blink = ss(ec[2] - 0.011 * s, ec[2] - 0.001 * s, p[2]);
                    let r_eff = (p[2] - ec[2]).max(r_drape);
                    let dp = if is_up {
                        let y_ref = p[1].min(y_lash_u);
                        let v_fade = 1.0 - ss(y_lash_u, brow_pk[1] + 0.010 * s, p[1]);
                        let v_margin = 1.0 - ss(y_lash_u, y_lash_u + 0.0026 * s, p[1]);
                        let dy_drop = (y_ref - (y_meet + 0.00004 * s)).max(0.0)
                            * v_fade * c_canthus * z_blink * m_lat;
                        let theta = (dy_drop / r_eff).min(0.95 * eye_open_h / r_drape);
                        let mut d = sphere_rot_x(p, ec, theta);
                        // Gentle lash-margin drape over cornea without puffing `eye_tarsal` into a visor.
                        d[2] += 0.00085 * s * dmath::sin_cos_f64(theta).0.abs() * (0.20 + 0.80 * v_margin);
                        d
                    } else {
                        let y_ref = p[1].max(y_lash_l);
                        let v_fade = ss(cheek[1] - 0.008 * s, y_lash_l, p[1]);
                        let v_margin = ss(y_lash_l - 0.0020 * s, y_lash_l - 0.0002 * s, p[1]);
                        let dy_lift = ((y_meet - 0.00004 * s) - y_ref).max(0.0)
                            * v_fade * c_canthus * z_blink * m_lat;
                        let theta = -(dy_lift / r_eff).min(0.65 * eye_open_h / r_drape);
                        let mut d = sphere_rot_x(p, ec, theta);
                        // Subtle symmetric lower lash-margin cushion (no excess Z bulge on `eye_tarsal`).
                        d[2] += 0.00055 * s * dmath::sin_cos_f64(theta).0.abs() * v_margin;
                        d
                    };
                    push_d(5 + s_off, dp, [0.0; 3], false);
                }

                // 7/8: eyeSquintL / eyeSquintR (AU7 orbicularis lid tightener, calibrated for 1.2x peak)
                {
                    let dp = if is_up {
                        let theta = (0.09 * eye_open_h / r_drape) * v_up * c_wide * z_lid * m_lat;
                        sphere_rot_x(p, ec, theta)
                    } else {
                        let theta = -(0.21 * eye_open_h / r_drape) * v_lo * c_wide * z_lid * m_lat;
                        let mut d = sphere_rot_x(p, ec, theta);
                        d[0] += -side * 0.0005 * s * v_lo * ss(0.55, 1.0, tx) * z_lid * m_lat;
                        d[2] += 0.0003 * s * v_lo * c_wide * z_lid * m_lat;
                        d
                    };
                    push_d(7 + s_off, dp, [0.0, 0.10 * v_lo * c_wide * z_lid * m_lat, 0.0], false);
                }

                // 9/10: eyeWideL / eyeWideR (AU5 upper lid retract into supratarsal crease)
                {
                    let dp = if is_up {
                        let theta = -(0.21 * eye_open_h / r_drape) * v_up * c_wide * z_lid * m_lat;
                        sphere_rot_x(p, ec, theta)
                    } else {
                        let theta = (0.06 * eye_open_h / r_drape) * v_lo * c_wide * z_lid * m_lat;
                        sphere_rot_x(p, ec, theta)
                    };
                    push_d(9 + s_off, dp, [0.0; 3], false);
                }

                // 11/12: eyeLookUpL / eyeLookUpR (gaze-up lid follow-through)
                {
                    let theta = if is_up {
                        -(0.22 * eye_open_h / r_drape) * v_up * c_wide * z_lid * m_lat
                    } else {
                        -(0.10 * eye_open_h / r_drape) * v_lo * c_wide * z_lid * m_lat
                    };
                    push_d(11 + s_off, sphere_rot_x(p, ec, theta), [0.0; 3], false);
                }

                // 13/14: eyeLookDownL / eyeLookDownR (gaze-down spherical upper-lid follow)
                {
                    let mut d = if is_up {
                        let theta = (0.42 * eye_open_h / r_drape) * v_up * c_wide * z_lid * m_lat;
                        let mut r = sphere_rot_x(p, ec, theta);
                        r[2] += 0.00045 * s * dmath::sin_cos_f64(theta).0.abs();
                        r
                    } else {
                        let theta = (0.12 * eye_open_h / r_drape) * v_lo * c_wide * z_lid * m_lat;
                        sphere_rot_x(p, ec, theta)
                    };
                    let _ = &mut d;
                    push_d(13 + s_off, d, [0.0; 3], false);
                }

                // 15/16: eyeLookInL / eyeLookInR (medial corneal bulge shift)
                {
                    let g_in = gauss2(x_s, p[1], ei[0] + 0.35 * (eo[0] - ei[0]), y_split, eye_rx * 0.75, 0.009 * s) * z_lid * m_lat;
                    push_d(15 + s_off, [-side * 0.0007 * s * g_in, 0.0, 0.00055 * s * g_in], [0.0; 3], false);
                }

                // 17/18: eyeLookOutL / eyeLookOutR (lateral corneal bulge shift)
                {
                    let g_out = gauss2(x_s, p[1], ei[0] + 0.65 * (eo[0] - ei[0]), y_split, eye_rx * 0.75, 0.009 * s) * z_lid * m_lat;
                    push_d(17 + s_off, [side * 0.0007 * s * g_out, 0.0, 0.00055 * s * g_out], [0.0; 3], false);
                }
            }

            // 20/21: cheekSquintL / cheekSquintR (AU6 malar lift + lower-lid roll + crow's-feet, lateral)
            if m_lat > 1e-4 && p[1] >= cheek[1] - 0.026 * s && p[1] <= eo[1] + 0.015 * s && x_s >= ei[0] - 0.008 * s {
                let z_eye = ss(ec[2] - 0.014 * s, ec[2] + 0.004 * s, p[2]);
                let env_x = ss(ei[0] - 0.007 * s, ei[0] + 0.005 * s, x_s);
                let env_y = ss(cheek[1] - 0.024 * s, cheek[1] - 0.008 * s, p[1])
                    * (1.0 - ss(eo[1] + 0.004 * s, eo[1] + 0.014 * s, p[1]));
                let mound = gauss2(x_s, p[1], cheek[0] + 0.002 * s, cheek[1] + 0.004 * s, 0.024 * s, 0.017 * s) * z_eye * env_x * env_y * m_lat;
                let lo_roll = gauss2(x_s, p[1], ec[0].abs(), el[1] - 0.0032 * s, eye_rx * 0.95, 0.0042 * s) * z_eye * env_x * env_y * m_lat;
                let mut crow = 0.0f64;
                if x_s >= eo[0] && x_s <= eo[0] + 0.018 * s {
                    let rx = x_s - eo[0];
                    let ry = p[1] - eo[1];
                    let r_e = ss(0.001 * s, 0.005 * s, rx) * (1.0 - ss(0.012 * s, 0.017 * s, rx));
                    for slope in [-0.466_f64, 0.0, 0.466] {
                        crow = crow.max(gauss(ry, rx * slope, 0.0018 * s));
                    }
                    crow *= r_e * front * z_eye * m_lat;
                }
                let dx = side * (0.0007 * mound) * s;
                let dy = (0.0028 * mound + 0.0009 * lo_roll) * s;
                let dz = (0.0018 * mound + 0.0006 * lo_roll - 0.0004 * crow) * s;
                push_d(20 + s_off, [dx, dy, dz], [0.0, 0.12 * lo_roll, 0.0], false);
            }

            // 22/23: noseSneerL / noseSneerR (AU9 nasalis bridge & alar lift, lateral — strictly
            // masked out of the lower eyelid & medial canthus so sneer never spikes eyelid_lower!).
            if m_lat > 1e-4 && p[1] >= sub[1] - 0.010 * s && p[1] <= sel[1] + 0.005 * s && x_s <= ala[0] * 1.95 {
                let clear_eye = 1.0
                    - ss(el[1] - 0.014 * s, el[1] - 0.005 * s, p[1])
                        * ss(ei[0] - 0.007 * s, ei[0] + 0.002 * s, x_s);
                let env = ss(sub[1] - 0.009 * s, sub[1], p[1])
                    * (1.0 - ss(sel[1] - 0.004 * s, sel[1] + 0.005 * s, p[1]))
                    * (1.0 - ss(ala[0] * 1.30, ala[0] * 1.90, x_s))
                    * clear_eye
                    * front
                    * m_lat;
                let bunny = gauss2(x_s, p[1], 0.0085 * s, 0.45 * tip[1] + 0.55 * sel[1], 0.0085 * s, 0.011 * s) * env;
                let wing = gauss2(x_s, p[1], ala[0], sub[1] + 0.005 * s, 0.010 * s, 0.009 * s) * env;
                let dx = side * (0.0014 * wing) * s;
                let dy = (0.0025 * wing + 0.0015 * bunny) * s;
                let dz = (0.0005 * wing - 0.00055 * bunny) * s;
                push_d(22 + s_off, [dx, dy, dz], [0.0, -0.10 * bunny, 0.0], false);
            }

            // Perioral L/R shapes (33..50)
            if p[1] >= menton[1] - 0.010 * s && p[1] <= cheek[1] + 0.018 * s && z_face > 1e-4 {
                let z_mouth = ss(gon[2] - 0.010 * s, mc[2] - 0.004 * s, p[2]);
                let z_lip = ss(stom[2] - 0.022 * s, stom[2] - 0.006 * s, p[2]);
                let t_nl = ((sub[1] + 0.004 * s - p[1]) / (sub[1] + 0.004 * s - (stom[1] - 0.006 * s)).max(0.015 * s)).clamp(0.0, 1.0);
                let nl_x = (ala[0] * 1.10) * (1.0 - t_nl) + (mc[0] + 0.011 * s) * t_nl;
                let nl_env = ss(stom[1] - 0.014 * s, stom[1] + 0.002 * s, p[1])
                    * (1.0 - ss(sub[1] + 0.004 * s, cheek[1] + 0.010 * s, p[1]))
                    * z_mouth;

                // 33/34: mouthSmileL / mouthSmileR (strict lateral, curved posterolateral modiolus
                //        slide along the dental arch + soft lateral cheek/buccal fold roll)
                if m_lat > 1e-4 {
                    let g_c = gauss2(x_s, p[1], mc[0] * 0.98, stom[1], 0.020 * s, 0.017 * s) * z_mouth * m_lat;
                    let mod_tuck = gauss2(x_s, p[1], mc[0] * 1.04, stom[1] + 0.001 * s, 0.014 * s, 0.012 * s) * z_mouth * m_lat;
                    let nl_g = gauss(x_s, nl_x, 0.0054 * s) * nl_env * m_lat;
                    let nl_c = gauss(x_s, nl_x + 0.0105 * s, 0.0115 * s) * nl_env * m_lat;
                    let buc_roll = gauss2(x_s, p[1], mc[0] + 0.016 * s, stom[1] + 0.010 * s, 0.018 * s, 0.016 * s) * z_mouth * m_lat;
                    let dx = side * (0.0034 * g_c + 0.0005 * mod_tuck + 0.0014 * nl_c) * s;
                    let dy = (0.0044 * g_c + 0.0020 * nl_c + 0.0009 * buc_roll) * s;
                    let dz = (-0.0026 * g_c - 0.0010 * mod_tuck - 0.0009 * nl_g + 0.0014 * nl_c + 0.0011 * buc_roll) * s;
                    push_d(33 + s_off, [dx, dy, dz], [side * 0.14 * (nl_c - nl_g), 0.0, 0.0], false);
                }

                // 35/36: mouthFrownL / mouthFrownR (strict lateral)
                if m_lat > 1e-4 {
                    let g_f = gauss2(x_s, p[1], mc[0] * 0.94, stom[1] - 0.003 * s, 0.017 * s, 0.016 * s) * z_mouth * m_lat;
                    push_d(35 + s_off, [-side * 0.0006 * s * g_f, -0.0032 * s * g_f, -0.0009 * s * g_f], [0.0; 3], false);
                }

                // 37/38: mouthDimpleL / mouthDimpleR (strict lateral)
                if m_lat > 1e-4 {
                    let g_c = gauss2(x_s, p[1], mc[0], stom[1], 0.015 * s, 0.013 * s) * z_mouth * m_lat;
                    let g_d = gauss2(x_s, p[1], mc[0] + 0.014 * s, stom[1] + 0.002 * s, 0.008 * s, 0.009 * s) * z_mouth * m_lat;
                    push_d(37 + s_off, [side * 0.0021 * s * g_c, 0.0003 * s * g_c, (-0.0017 * g_c - 0.0011 * g_d) * s], [0.0; 3], false);
                }

                // 39/40: mouthStretchL / mouthStretchR (strict lateral, crisp taut posterolateral
                //        corner pull along the curved dental arch + cheek/buccal tension)
                if m_lat > 1e-4 {
                    let g_s = gauss2(x_s, p[1], mc[0] * 1.02, stom[1] - 0.001 * s, 0.022 * s, 0.018 * s) * z_mouth * m_lat;
                    let arch_wrap = ss(mc[0] * 0.65, mc[0] * 1.08, x_s);
                    let buc = gauss2(x_s, p[1], 0.52 * mc[0] + 0.48 * gon[0], stom[1] + 0.003 * s, 0.026 * s, 0.022 * s)
                        * ss(mc[0] * 0.65, mc[0] * 1.15, x_s) * z_mouth * m_lat;
                    let dx = side * (0.0026 * g_s + 0.0010 * buc) * s;
                    let dy = (-0.0005 * g_s - 0.0004 * buc) * s;
                    let dz = (-(0.0026 + 0.0004 * arch_wrap) * g_s - 0.0009 * buc) * s;
                    push_d(39 + s_off, [dx, dy, dz], [0.0; 3], false);
                }

                // 45/46: mouthPressL / mouthPressR (mid_split)
                if m_mid > 1e-4 {
                    let up_l = gauss(p[1], 0.5 * (ul[1] + stom[1]), 0.0065 * s) * ss(stom[1] - 0.001 * s, stom[1] + 0.003 * s, p[1]);
                    let lo_l = gauss(p[1], 0.5 * (ll[1] + stom[1]), 0.0065 * s) * (1.0 - ss(stom[1] - 0.003 * s, stom[1] + 0.001 * s, p[1]));
                    let x_env = (1.0 - ss(mc[0] * 0.85, mc[0] * 1.30, x_s)) * z_lip * m_mid;
                    let dy = (-0.0014 * up_l + 0.0014 * lo_l) * x_env * s;
                    let dz = -0.0012 * (up_l + lo_l) * x_env * s;
                    push_d(45 + s_off, [0.0, dy, dz], [0.0; 3], false);
                }

                // 47/48: mouthLowerDownL / mouthLowerDownR (mid_split, AU16 lower lip depress + buccal,
                // calibrated cleanly for 1.50x weight in full shouting_rage)
                if m_mid > 1e-4 {
                    let ll_y = gauss(p[1], 0.5 * (ll[1] + stom[1]) - 0.001 * s, 0.0105 * s)
                        * ss(pog[1] - 0.012 * s, pog[1] + 0.002 * s, p[1])
                        * lo_lip_sep;
                    let ll_x = (1.0 - ss(mc[0] * 0.88, mc[0] * 1.45, x_s)) * z_lip * m_mid;
                    let ll_can = gauss(x_s, 0.0185 * s, 0.0145 * s) * ll_y * z_lip * m_mid;
                    let buc = gauss2(x_s, p[1], 0.52 * mc[0] + 0.48 * gon[0], 0.56 * stom[1] + 0.44 * cheek[1], 0.026 * s, 0.024 * s)
                        * ss(mc[0] * 0.65, mc[0] * 1.15, x_s)
                        * (1.0 - ss(cheek[1] + 0.004 * s, el[1] - 0.004 * s, p[1]))
                        * z_mouth * m_lat;
                    let can_lat = ss(0.004 * s, 0.014 * s, x_s);
                    // Extra central incisor lip reveal stays strictly medial (`x < 19 mm`) so
                    // it exposes max mandibular teeth without shearing the 0.25 mm mouth corner!
                    let incisor_c = 1.0 - ss(0.012 * s, 0.020 * s, x_s);
                    let dx = side * (0.0011 * ll_can * can_lat - 0.0011 * buc) * s;
                    let dy = -((0.0026 + 0.00265 * incisor_c) * ll_y * ll_x + 0.0012 * ll_can + 0.0020 * buc) * s;
                    let dz = ((0.0007 + 0.00050 * incisor_c) * ll_y * ll_x - 0.0008 * buc) * s;
                    push_d(47 + s_off, [dx, dy, dz], [0.0, -0.10 * ll_y * ll_x, 0.0], false);
                }

                // 49/50: mouthUpperUpL / mouthUpperUpR (AU10 levator labii superioris + canine sneer
                //        arch: sharp unilateral active-side canine lift with tight +/-2.5 mm midline
                //        partition so unilateral sneer AU9_R+AU10_R lifts ONLY the right upper lip!).
                let m_mid_lip = ss(-0.0025 * s, 0.0025 * s, x_s);
                if m_mid_lip > 1e-4 {
                    let ul_y = gauss(p[1], 0.5 * (ul[1] + stom[1]), 0.0095 * s)
                        * (1.0 - ss(sub[1] - 0.003 * s, sub[1] + 0.005 * s, p[1]))
                        * up_lip_sep;
                    let ul_x = (1.0 - ss(mc[0] * 0.90, mc[0] * 1.45, x_s)) * z_lip * m_mid_lip;
                    let can_lat = ss(0.002 * s, 0.011 * s, x_s);
                    let incisor_c = 1.0 - ss(0.012 * s, 0.020 * s, x_s);
                    let can = gauss(x_s, 0.0165 * s, 0.0135 * s) * ul_y * z_lip * can_lat;
                    let nl_g = gauss(x_s, nl_x, 0.0052 * s) * nl_env * m_lat;
                    let nl_c = gauss(x_s, nl_x + 0.0105 * s, 0.0110 * s) * nl_env * m_lat;
                    let dx = side * (0.0014 * can + 0.0010 * nl_c) * s;
                    let dy = ((0.0030 + 0.0011 * incisor_c) * ul_y * ul_x + 0.0029 * can + 0.0018 * nl_c) * s;
                    let dz = ((0.0006 + 0.0002 * incisor_c) * ul_y * ul_x + 0.0004 * can - 0.0012 * nl_g + 0.0010 * nl_c) * s;
                    push_d(49 + s_off, [dx, dy, dz], [side * (0.14 * nl_c - 0.14 * nl_g), 0.12 * ul_y * ul_x, 0.0], false);
                }
            }

            // 53/54: neckPlatysmaL / neckPlatysmaR (strict lateral oblique SCM cords; anterior
            //        laryngeal throat `x_s < 16 mm` damped free of sinusoidal platysma ripples,
            //        with real analytical posed surface normal deltas `dnrm` for `DISC-B2`!)
            if m_lat > 1e-4 && p[1] >= y_min && p[1] <= gon[1] + 0.012 * s && x_s <= gon[0] * 1.15 {
                let eval_plat = |px_s: f64, py: f64| -> (f64, f64) {
                    let ye = ss(y_min + 0.005 * s, y_min + 0.025 * s, py)
                        * (1.0 - ss(menton[1] - 0.006 * s, gon[1] + 0.010 * s, py))
                        * ss(-0.30, 0.25, n[2])
                        * m_lat;
                    if ye <= 1e-6 {
                        return (0.0, 0.0);
                    }
                    let ty = ((gon[1] - py) / (gon[1] - y_min).max(0.05 * s)).clamp(0.0, 1.0);
                    let x_scm = (gon[0] * 0.90) * (1.0 - ty) + (0.015 * s) * ty;
                    let ant_clear = ss(0.014 * s, 0.022 * s, px_s);
                    let scm = gauss(px_s, x_scm, 0.0075 * s)
                        - 0.55 * ant_clear * gauss(px_s, x_scm - 0.011 * s, 0.0060 * s);
                    let (sp, _) = dmath::sin_cos_f64((px_s / (0.014 * s)) * 2.0 * dmath::PI);
                    let plat = sp * ss(0.016 * s, 0.028 * s, px_s) * (1.0 - ss(gon[0] * 0.72, gon[0] * 1.05, px_s)) * front;
                    ((0.0019 * scm + 0.00060 * plat) * s * ye, -0.0004 * s * ye)
                };
                let (out_m, dy_m) = eval_plat(x_s, p[1]);
                if out_m.abs() > 1e-7 || dy_m.abs() > 1e-7 {
                    let eps = 0.0003 * s;
                    let nh = (n[0] * n[0] + n[2] * n[2]).sqrt().max(1e-6);
                    let t_az = [n[2] / nh, 0.0, -n[0] / nh];
                    let t_up_raw = [-n[1] * (n[0] / nh), nh, -n[1] * (n[2] / nh)];
                    let tul = (t_up_raw[0] * t_up_raw[0] + t_up_raw[1] * t_up_raw[1] + t_up_raw[2] * t_up_raw[2]).sqrt().max(1e-6);
                    let t_up = [t_up_raw[0] / tul, t_up_raw[1] / tul, t_up_raw[2] / tul];
                    let dxs_az = side * t_az[0] * eps;
                    let (oa_p, dya_p) = eval_plat((x_s + dxs_az).max(0.0), p[1]);
                    let (oa_m, dya_m) = eval_plat((x_s - dxs_az).max(0.0), p[1]);
                    let dp_az = [n[0] * (oa_p - oa_m), dya_p - dya_m, n[2] * (oa_p - oa_m)];
                    let g_az = (dp_az[0] * n[0] + dp_az[1] * n[1] + dp_az[2] * n[2]) / (2.0 * eps);
                    let dxs_up = side * t_up[0] * eps;
                    let dy_up = t_up[1] * eps;
                    let (ou_p, dyu_p) = eval_plat((x_s + dxs_up).max(0.0), p[1] + dy_up);
                    let (ou_m, dyu_m) = eval_plat((x_s - dxs_up).max(0.0), p[1] - dy_up);
                    let dp_up = [n[0] * (ou_p - ou_m), dyu_p - dyu_m, n[2] * (ou_p - ou_m)];
                    let g_up = (dp_up[0] * n[0] + dp_up[1] * n[1] + dp_up[2] * n[2]) / (2.0 * eps);
                    let nx = n[0] - g_az * t_az[0] - g_up * t_up[0];
                    let ny = n[1] - g_az * t_az[1] - g_up * t_up[1];
                    let nz = n[2] - g_az * t_az[2] - g_up * t_up[2];
                    let nl = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-9);
                    let dnrm = [nx / nl - n[0], ny / nl - n[1], nz / nl - n[2]];
                    push_d(53 + s_off, [n[0] * out_m, dy_m, n[2] * out_m], dnrm, false);
                }
            }
        }

        // ---- B. CENTER SYMMETRIC & ASYMMETRIC BILATERAL SHAPES ----

        // 2: browInnerUp (center) — smooth frontalis lift (furrows in wrinkle atlas).
        if p[1] >= sel[1] && p[1] <= glab[1] + 0.074 * s && ax <= eo[0] * 0.82 && front > 1e-4 {
            let g = gauss2(ax, p[1], 0.006 * s, brow_in[1] + 0.010 * s, 0.025 * s, 0.028 * s)
                * ss(sel[1], glab[1] + 0.002 * s, p[1])
                * (1.0 - ss(glab[1] + 0.052 * s, glab[1] + 0.072 * s, p[1]))
                * front;
            if g > 1e-4 {
                push_d(2, [0.0, 0.0028 * s * g, -0.0007 * s * g], [0.0; 3], true);
            }
        }

        // 19: cheekPuff (center symmetric buccinator inflation)
        if p[1] >= menton[1] + 0.005 * s && p[1] <= el[1] - 0.004 * s && ax >= mc[0] * 0.65 && z_face > 1e-4 {
            let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
            let cx = 0.45 * mc[0] + 0.55 * gon[0];
            let cy = 0.52 * stom[1] + 0.48 * cheek[1];
            let g = gauss2(ax, p[1], cx, cy, 0.024 * s, 0.022 * s)
                * ss(mc[0] * 0.68, mc[0] * 1.15, ax)
                * (1.0 - ss(cheek[1] + 0.006 * s, el[1] - 0.004 * s, p[1]))
                * z_face;
            push_d(19, [side * 0.0042 * s * g, 0.0004 * s * g, 0.0032 * s * g], [0.0; 3], true);
        }

        // 24..27: Jaw shapes (`jawOpen`, `jawForward`, `jawLeft`, `jawRight`)
        if p[1] <= cheek[1] + 0.010 * s && p[1] >= y_min {
            let w_jaw_raw = if has_skin {
                // Blend smoothly across lower lip & commissure following caput/rete.rs concentric jaw weights.
                let y_neck_f = ss(y_min + 0.008 * s, menton[1] - 0.015 * s, p[1]);
                ((wj_vert + 0.30 * wm_vert) * y_neck_f).clamp(0.0, 1.0)
            } else {
                let y_m = (1.0 - ss(stom[1] - 0.003 * s, stom[1] + 0.016 * s, p[1]))
                    * ss(y_min + 0.008 * s, menton[1] - 0.012 * s, p[1]);
                let z_m = ss(gon[2] - 0.024 * s, gon[2] + 0.018 * s, p[2]);
                let x_m = 1.0 - ss(gon[0] * 0.88, gon[0] * 1.25, ax);
                (y_m * z_m * x_m).clamp(0.0, 1.0)
            };

            if w_jaw_raw > 1e-4 || (has_skin && z_face > 1e-4) {
                // 24: jawOpen — when rigged, `BONE_JAW` drives the rigid TMJ hinge + condylar glide
                //     in 100% lockstep across jaw skin, lower teeth & chin beard (zero double
                //     rotation!), so `jawOpen` seeds ONLY the elastic buccal-cheek stretch & taut
                //     commissure drape solved in `BONE_JAW`-skinned space by `elastic_face.rs`.
                if has_skin {
                    let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
                    let z_m = ss(gon[2] - 0.012 * s, mc[2] - 0.006 * s, p[2]);
                    let buc = gauss2(ax, p[1], 0.48 * mc[0] + 0.52 * gon[0], 0.56 * stom[1] + 0.44 * cheek[1], 0.028 * s, 0.026 * s)
                        * ss(mc[0] * 0.55, mc[0] * 1.10, ax)
                        * (1.0 - ss(cheek[1] + 0.006 * s, el[1] - 0.004 * s, p[1]))
                        * z_m;
                    let comm = gauss2(ax, p[1], mc[0] * 0.96, stom[1] - 0.002 * s, 0.014 * s, 0.014 * s) * z_m;
                    let dx = side * (-0.0015 * buc - 0.0005 * comm) * s;
                    let dy = (-0.0020 * buc - 0.0006 * comm) * s;
                    let dz = (-0.0010 * buc - 0.0008 * comm) * s;
                    push_d(24, [dx, dy, dz], [0.0; 3], true);
                } else {
                    // Unrigged fallback: analytic TMJ hinge + condylar glide.
                    let vy = p[1] - jaw_pivot[1];
                    let vz = p[2] - jaw_pivot[2];
                    let rot_dy = (vy * jaw_cos - vz * jaw_sin) - vy;
                    let rot_dz = (vy * jaw_sin + vz * jaw_cos) - vz;
                    let dy = (rot_dy - 0.0016 * s) * w_jaw_raw;
                    let dz = (rot_dz + 0.0046 * s) * w_jaw_raw;
                    push_d(24, [0.0, dy, dz], [0.0; 3], true);
                }

                // 25: jawForward
                if w_jaw_raw > 1e-4 {
                    let w_jf = w_jaw_raw * ss(gon[2] - 0.012 * s, mc[2] - 0.018 * s, p[2]);
                    push_d(25, [0.0, 0.0005 * s * w_jf, 0.0044 * s * w_jf], [0.0; 3], true);

                    // 26: jawLeft (+X) & 27: jawRight (-X)
                    let w_jl = w_jaw_raw * ss(gon[2] - 0.012 * s, mc[2] - 0.018 * s, p[2]);
                    push_d(26, [0.0046 * s * w_jl, 0.0, -0.0004 * s * w_jl], [0.0; 3], false);
                    push_d(27, [-0.0046 * s * w_jl, 0.0, -0.0004 * s * w_jl], [0.0; 3], false);
                }
            }
        }

        // 28..32, 41..44, 51, 52, 55: Center lip, chin & nostril shapes
        if z_face > 1e-4 && p[1] >= menton[1] - 0.010 * s && p[1] <= tip[1] + 0.010 * s {
            let z_lip = ss(stom[2] - 0.024 * s, stom[2] - 0.006 * s, p[2]);
            let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
            let up_lip = gauss(p[1], 0.5 * (ul[1] + stom[1]), 0.008 * s)
                * ss(stom[1] - 0.002 * s, stom[1] + 0.0025 * s, p[1])
                * (1.0 - ss(sub[1] - 0.002 * s, sub[1] + 0.004 * s, p[1]))
                * (1.0 - ss(mc[0] * 0.85, mc[0] * 1.35, ax))
                * z_lip;
            let lo_lip = gauss(p[1], 0.5 * (ll[1] + stom[1]), 0.0085 * s)
                * (1.0 - ss(stom[1] - 0.0025 * s, stom[1] + 0.002 * s, p[1]))
                * ss(pog[1] - 0.006 * s, pog[1] + 0.004 * s, p[1])
                * (1.0 - ss(mc[0] * 0.85, mc[0] * 1.35, ax))
                * z_lip;

            // 28: mouthClose
            push_d(28, [0.0, (0.0036 * lo_lip - 0.0018 * up_lip) * s, 0.0005 * (up_lip + lo_lip) * s], [0.0; 3], true);

            // 29: mouthFunnel (AU22 polar stomion perioral ring — broad C2 cheek fade, zero trench!)
            {
                let z_oo = ss(mc[2] - 0.028 * s, mc[2] - 0.004 * s, p[2]);
                let dy_st = p[1] - stom[1];
                let r_st = (ax * ax + (1.08 * dy_st) * (1.08 * dy_st)).sqrt();
                let cos_th = (ax / r_st.max(1e-6)).clamp(0.0, 1.0);
                let buccal_r = gauss(r_st, 0.0, 0.032 * s) * (1.0 - ss(0.020 * s, 0.066 * s, ax));
                let lip_r = gauss(r_st, 0.0, 0.024 * s);
                let y_broad = ss(pog[1] - 0.018 * s, ll[1] - 0.002 * s, p[1])
                    * (1.0 - ss(sub[1] - 0.004 * s, sub[1] + 0.006 * s, p[1]));
                let nose_clear = 1.0 - ss(sub[1] - 0.004 * s, sub[1] + 0.006 * s, p[1]) * (1.0 - ss(0.018 * s, 0.036 * s, ax));
                let pinch_r = buccal_r * ss(0.0065 * s, 0.020 * s, r_st) * (0.30 + 0.70 * cos_th * cos_th) * y_broad * nose_clear * z_oo;
                let lat_wrap = (up_lip + lo_lip) * ss(mc[0] * 0.36, mc[0] * 0.86, ax);
                // Smooth broad horizontal purse-in without a sharp negative-Z corner notch so
                // `viseme_oo` narrows the oral aperture cleanly while keeping the annular perioral
                // normal ring C2-smooth (`hf_harmonic_ratio <= 0.30`).
                let dx = -side * (0.00440 * pinch_r + 0.00195 * lat_wrap) * s;
                let dy = (-0.00050 * up_lip + 0.00035 * lo_lip) * s;
                let dz = (0.0026 * up_lip + 0.0034 * lo_lip + 0.0014 * lip_r * y_broad * nose_clear * z_lip) * s;
                push_d(29, [dx, dy, dz], [0.0; 3], true);
            }

            // 30: mouthPucker (AU18 polar stomion circular purse-string — broad C2 cheek fade!)
            {
                let z_oo = ss(mc[2] - 0.028 * s, mc[2] - 0.004 * s, p[2]);
                let dy_st = p[1] - stom[1];
                let r_st = (ax * ax + (1.08 * dy_st) * (1.08 * dy_st)).sqrt();
                let cos_th = (ax / r_st.max(1e-6)).clamp(0.0, 1.0);
                let buccal_r = gauss(r_st, 0.0, 0.032 * s) * (1.0 - ss(0.020 * s, 0.066 * s, ax));
                let lip_r = gauss(r_st, 0.0, 0.024 * s);
                let y_broad = ss(pog[1] - 0.018 * s, ll[1] - 0.002 * s, p[1])
                    * (1.0 - ss(sub[1] - 0.004 * s, sub[1] + 0.006 * s, p[1]));
                let nose_clear = 1.0 - ss(sub[1] - 0.004 * s, sub[1] + 0.006 * s, p[1]) * (1.0 - ss(0.018 * s, 0.036 * s, ax));
                let pinch_r = buccal_r * ss(0.0065 * s, 0.020 * s, r_st) * (0.30 + 0.70 * cos_th * cos_th) * y_broad * nose_clear * z_oo;
                let lat_wrap = (up_lip + lo_lip) * ss(mc[0] * 0.36, mc[0] * 0.86, ax);
                let dx = -side * (0.0039 * pinch_r + 0.0017 * lat_wrap) * s;
                let dy = (-0.00045 * up_lip + 0.00080 * lo_lip) * s;
                let dz = (0.0028 * up_lip + 0.0036 * lo_lip + 0.0014 * lip_r * y_broad * nose_clear * z_lip) * s;
                push_d(30, [dx, dy, dz], [0.0; 3], true);
            }

            // 31: mouthLeft (+X) & 32: mouthRight (-X)
            {
                let g_m = gauss2(ax, p[1], 0.0, stom[1], mc[0] * 1.35, 0.020 * s) * z_lip;
                push_d(31, [0.0034 * s * g_m, 0.0, -0.0004 * s * g_m], [0.0; 3], false);
                push_d(32, [-0.0034 * s * g_m, 0.0, -0.0004 * s * g_m], [0.0; 3], false);
            }

            // 41: mouthRollLower (invert lower vermilion inward/upward)
            push_d(41, [0.0, 0.0011 * s * lo_lip, -0.0016 * s * lo_lip], [0.0; 3], true);
            // 42: mouthRollUpper (invert upper vermilion inward/downward)
            push_d(42, [0.0, -0.0011 * s * up_lip, -0.0016 * s * up_lip], [0.0; 3], true);
            // 43: mouthShrugLower
            push_d(43, [0.0, 0.0018 * s * lo_lip, 0.0009 * s * lo_lip], [0.0; 3], true);
            // 44: mouthShrugUpper
            push_d(44, [0.0, 0.0015 * s * up_lip, 0.0008 * s * up_lip], [0.0; 3], true);
            // 51: mouthUpperLipTighten (AU23)
            push_d(51, [side * 0.0004 * s * up_lip * ss(0.0, 0.008 * s, ax), -0.0007 * s * up_lip, -0.0010 * s * up_lip], [0.0; 3], true);

            // 52: chinRaise (AU17 mentalis)
            {
                let g_ch = gauss2(ax, p[1], 0.0, pog[1] + 0.004 * s, 0.026 * s, 0.020 * s)
                    * ss(menton[1] - 0.006 * s, pog[1], p[1])
                    * (1.0 - ss(ll[1], stom[1] + 0.002 * s, p[1]))
                    * z_lip;
                push_d(52, [0.0, 0.0024 * s * g_ch, 0.0012 * s * g_ch], [0.0; 3], true);
            }

            // 55: nostrilFlare (dilator naris — calibrated for 1.13x weight in shouting_rage on fine nostril rim)
            {
                let g_nf = gauss2(ax, p[1], ala[0], sub[1] + 0.004 * s, 0.0120 * s, 0.0110 * s)
                    * ss(0.003 * s, 0.010 * s, ax)
                    * front;
                push_d(55, [side * 0.00072 * s * g_nf, 0.00035 * s * g_nf, 0.00028 * s * g_nf], [0.0; 3], true);
            }
        }
    }

    targets
}

// =============================================================================================
// Legacy 8-Channel Procedural FACS Blendshapes (`FACS_MORPH_NAMES`)
// =============================================================================================

/// Builds the legacy 8 procedural FACS blendshapes on the finalized body/head triangle mesh
/// vertices `(positions, normals)` anchored strictly to `lm`.
pub(crate) fn build_facs_morphs(
    positions: &[V3],
    normals: &[V3],
    lm: &HeadLandmarks,
) -> Vec<MorphTarget> {
    let pt = |name: &str| lm.points.get(name).copied();
    let (Some(sel), Some(glab), Some(tip), Some(ala), Some(sub)) = (
        pt("head.face.sellion"), pt("head.face.glabella"), pt("head.nose.tip"),
        pt("head.nose.ala_l"), pt("head.face.subnasale"),
    ) else { return Vec::new(); };
    let (Some(ei), Some(eo), Some(el), Some(eu)) = (
        pt("head.eye_l.inner"), pt("head.eye_l.outer"), pt("head.eye_l.lower"), pt("head.eye_l.upper"),
    ) else { return Vec::new(); };
    let (Some(cheek), Some(gon), Some(pog), Some(ul), Some(ll), Some(stom), Some(mc)) = (
        pt("head.cheek_l.apex"), pt("head.jaw.gonion_l"), pt("head.chin.pogonion"),
        pt("head.mouth.upper_mid"), pt("head.mouth.lower_mid"), pt("head.mouth.stomion"),
        pt("head.mouth.corner_l"),
    ) else { return Vec::new(); };
    let brow_pk = pt("head.brow_l.peak").unwrap_or([0.5 * (ei[0] + eo[0]), eu[1] + 0.015 * lm.face_scale, glab[2]]);
    let s = lm.face_scale.max(0.5);
    let y_min = lm.neck_bottom_y + 0.015 * s;
    let y_max = lm.vertex[1];
    let eye_c = [0.5 * (ei[0] + eo[0]), 0.5 * (eu[1] + el[1]), 0.5 * (ei[2] + eo[2])];
    let eye_rx = (0.5 * (eo[0] - ei[0])).max(0.012 * s);

    let mut targets: Vec<MorphTarget> = FACS_MORPH_NAMES
        .iter()
        .map(|&name| MorphTarget { name: name.to_owned(), deltas: Vec::new() })
        .collect();

    for (vi, &pf) in positions.iter().enumerate() {
        let p = [f64::from(pf[0]), f64::from(pf[1]), f64::from(pf[2])];
        if p[1] < y_min || p[1] > y_max || p[2] < gon[2] - 0.028 * s { continue; }
        let nf = normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]);
        let n = [f64::from(nf[0]), f64::from(nf[1]), f64::from(nf[2])];
        let front = ss(-0.15, 0.35, n[2]);
        let z_face = ss(gon[2] - 0.022 * s, gon[2] + 0.012 * s, p[2]);
        if z_face < 1e-4 { continue; }
        let ax = p[0].abs();
        let side = if p[0] >= 0.0 { 1.0 } else { -1.0 };
        let on_mid = ax < 1e-4;

        let mut push_d = |idx: usize, mut dp: [f64; 3], mut dn: [f64; 3]| {
            if on_mid { dp[0] = 0.0; dn[0] = 0.0; }
            if (dp[0] * dp[0] + dp[1] * dp[1] + dp[2] * dp[2]).sqrt() > 1.5e-5 {
                targets[idx].deltas.push(MorphDelta {
                    vert: vi as u32,
                    dpos: [dp[0] as f32, dp[1] as f32, dp[2] as f32],
                    dnrm: [dn[0] as f32, dn[1] as f32, dn[2] as f32],
                });
            }
        };

        // 0. AU1+AU2: Frontal brow raise + horizontal forehead furrows.
        if p[1] >= brow_pk[1] && p[1] <= glab[1] + 0.070 * s && ax <= eo[0] + 0.030 * s {
            let env = ss(brow_pk[1] + 0.001 * s, brow_pk[1] + 0.012 * s, p[1])
                * (1.0 - ss(glab[1] + 0.045 * s, glab[1] + 0.068 * s, p[1]))
                * (1.0 - ss(eo[0] * 0.72, eo[0] + 0.026 * s, ax)) * front;
            if env > 1e-3 {
                let (sw, cw) = dmath::sin_cos_f64(((p[1] - (brow_pk[1] + 0.010 * s)) / (0.011 * s)) * 2.0 * dmath::PI);
                push_d(0, [0.0, 0.0018 * s * env, (-0.0008 - 0.00075 * sw) * s * env], [0.0, -0.18 * cw * env, 0.0]);
            }
        }

        // 1. AU4: Twin glabellar corrugator furrows + procerus crease (strictly lower glabella).
        if p[1] >= sel[1] - 0.008 * s && p[1] <= glab[1] + 0.024 * s && ax <= 0.038 * s {
            let xy_fade = (1.0 - ss(0.022 * s, 0.036 * s, ax))
                * ss(sel[1] - 0.007 * s, sel[1] + 0.001 * s, p[1])
                * (1.0 - ss(glab[1] + 0.015 * s, glab[1] + 0.022 * s, p[1]));
            let gy = gauss(p[1], glab[1] + 0.004 * s, 0.0075 * s) * front * xy_fade;
            let groove = gauss(ax, 0.0045 * s, 0.0024 * s) * gy;
            let mid_ridge = gauss(ax, 0.0, 0.0026 * s) * gy;
            let outer_ridge = gauss(ax, 0.0100 * s, 0.0052 * s) * gy;
            let proc_crease = gauss2(ax, p[1], 0.0, sel[1] + 0.003 * s, 0.012 * s, 0.0028 * s) * front * xy_fade;
            let dz = (-0.0022 * groove + 0.0004 * mid_ridge - 0.0008 * outer_ridge - 0.0015 * proc_crease) * s;
            push_d(1, [-side * 0.0010 * s * outer_ridge, -0.0011 * s * (groove + 0.55 * outer_ridge), dz], [side * 0.24 * (outer_ridge - groove), -0.20 * proc_crease, 0.0]);
        }

        // 2. AU5: Upper eyelid supratarsal tuck.
        if p[1] >= el[1] && p[1] <= brow_pk[1] + 0.006 * s && ax >= ei[0] - 0.010 * s && ax <= eo[0] + 0.012 * s {
            let z_lid = ss(eye_c[2] - 0.006 * s, eye_c[2] + 0.006 * s, p[2]);
            let tx = ((ax - ei[0]) / (eo[0] - ei[0]).max(0.012 * s)).clamp(0.0, 1.0);
            let arch = (4.0 * tx * (1.0 - tx)).max(0.0).sqrt();
            let env_x = ss(ei[0] - 0.007 * s, ei[0] + 0.004 * s, ax) * (1.0 - ss(eo[0] - 0.002 * s, eo[0] + 0.010 * s, ax));
            let env_y = ss(eu[1] - 0.005 * s, eu[1] + 0.001 * s, p[1]) * (1.0 - ss(brow_pk[1] - 0.003 * s, brow_pk[1] + 0.005 * s, p[1]));
            let tuck = gauss(p[1], eu[1] + (0.0055 + 0.0015 * arch) * s, 0.0036 * s) * env_x * env_y * z_lid;
            let rim = gauss(p[1], eu[1] + 0.0012 * s, 0.0028 * s) * env_x * env_y * z_lid;
            push_d(2, [0.0, (0.0008 * rim + 0.0006 * tuck) * s, (-0.0011 * tuck - 0.0003 * rim) * s], [0.0, 0.15 * tuck, 0.0]);
        }

        // 3. AU6: Cheek squint.
        if p[1] >= cheek[1] - 0.022 * s && p[1] <= eo[1] + 0.014 * s && ax >= ei[0] - 0.010 * s {
            let z_eye = ss(eye_c[2] - 0.012 * s, eye_c[2] + 0.004 * s, p[2]);
            let env_y = ss(cheek[1] - 0.020 * s, cheek[1] - 0.008 * s, p[1]) * (1.0 - ss(eo[1] + 0.004 * s, eo[1] + 0.013 * s, p[1]));
            let env_x = ss(ei[0] - 0.009 * s, ei[0] + 0.002 * s, ax);
            let cheek_mound = gauss2(ax, p[1], cheek[0] + 0.003 * s, cheek[1] + 0.004 * s, 0.022 * s, 0.015 * s) * z_eye * env_y * env_x;
            let lo_roll = gauss2(ax, p[1], eye_c[0], el[1] - 0.0032 * s, eye_rx * 0.95, 0.0038 * s) * z_eye * env_y * env_x;
            let mut crow = 0.0f64;
            if ax >= eo[0] && ax <= eo[0] + 0.018 * s {
                let (rx, ry) = (ax - eo[0], p[1] - eo[1]);
                let r_env = ss(0.001 * s, 0.005 * s, rx) * (1.0 - ss(0.012 * s, 0.017 * s, rx));
                for slope in [-0.466_f64, 0.0, 0.466] { crow = crow.max(gauss(ry, rx * slope, 0.0018 * s)); }
                crow *= r_env * front * z_eye;
            }
            push_d(3, [0.0, (0.0026 * cheek_mound + 0.0014 * lo_roll) * s, (0.0016 * cheek_mound + 0.0008 * lo_roll - 0.0008 * crow) * s], [0.0, 0.14 * lo_roll, 0.0]);
        }

        // 4. AU9: Nose wrinkle.
        if p[1] >= sub[1] - 0.008 * s && p[1] <= sel[1] + 0.010 * s && ax <= ala[0] * 2.1 {
            let env = ss(sub[1] - 0.007 * s, sub[1], p[1]) * (1.0 - ss(sel[1], sel[1] + 0.009 * s, p[1]))
                * (1.0 - ss(ala[0] * 1.45, ala[0] * 2.05, ax)) * front;
            let bunny = gauss2(ax, p[1], 0.009 * s, 0.5 * (tip[1] + sel[1]), 0.007 * s, 0.010 * s) * env;
            let wing = gauss2(ax, p[1], ala[0], sub[1] + 0.005 * s, 0.007 * s, 0.007 * s) * env;
            let (sw, _) = dmath::sin_cos_f64(((p[1] - tip[1]) / (0.0065 * s)) * 2.0 * dmath::PI);
            push_d(4, [side * 0.0014 * wing * s, (0.0018 * wing + 0.0012 * bunny) * s, (-0.0008 * sw * bunny + 0.0007 * wing) * s], [0.0, -0.16 * sw * bunny, 0.0]);
        }

        // 5. AU10: Upper-lip snarl + nasolabial + upper buccal.
        {
            let z_mouth = ss(gon[2] - 0.010 * s, mc[2] - 0.004 * s, p[2]);
            let z_lip = ss(stom[2] - 0.022 * s, stom[2] - 0.006 * s, p[2]);
            let ul_y_env = gauss(p[1], 0.5 * (ul[1] + stom[1]), 0.0085 * s)
                * ss(stom[1] - 0.0055 * s, stom[1] + 0.0020 * s, p[1])
                * (1.0 - ss(sub[1] - 0.0035 * s, sub[1] + 0.004 * s, p[1]));
            let canine_band = 1.0 - ss(mc[0] * 0.90, mc[0] * 1.45, ax);
            let canine_peak = gauss(ax, 0.0195 * s, 0.0135 * s) * ul_y_env * z_lip;
            let lip_sleek = ul_y_env * canine_band * z_lip;
            let t_nl = ((sub[1] + 0.005 * s - p[1]) / (sub[1] + 0.005 * s - (stom[1] - 0.004 * s)).max(0.015 * s)).clamp(0.0, 1.0);
            let nl_x = (ala[0] * 1.08) * (1.0 - t_nl) + (mc[0] + 0.009 * s) * t_nl;
            let nl_env = ss(stom[1] - 0.012 * s, stom[1] + 0.003 * s, p[1]) * (1.0 - ss(sub[1] + 0.004 * s, cheek[1] + 0.008 * s, p[1])) * z_mouth;
            let nl_groove = gauss(ax, nl_x, 0.0048 * s) * nl_env;
            let nl_cheek = gauss(ax, nl_x + 0.0105 * s, 0.0105 * s) * nl_env;
            let upper_buccal = gauss2(ax, p[1], cheek[0] + 0.006 * s, 0.5 * (stom[1] + cheek[1]) + 0.004 * s, 0.026 * s, 0.018 * s) * z_mouth;
            let dx = side * (0.0018 * canine_peak + 0.0010 * nl_cheek - 0.0012 * upper_buccal) * s;
            let dy = (0.0020 * canine_peak + 0.0009 * lip_sleek + 0.0014 * nl_cheek - 0.0010 * upper_buccal) * s;
            let dz = (-0.0010 * lip_sleek - 0.0015 * nl_groove + 0.0014 * nl_cheek - 0.0008 * upper_buccal) * s;
            push_d(5, [dx, dy, dz], [side * (0.20 * nl_cheek - 0.18 * nl_groove), 0.10 * lip_sleek, 0.0]);
        }

        // 6. AU12: Smile fold.
        {
            let z_mouth = ss(gon[2] - 0.010 * s, mc[2] - 0.004 * s, p[2]);
            let t_nl = ((sub[1] + 0.003 * s - p[1]) / (sub[1] + 0.003 * s - (stom[1] - 0.006 * s)).max(0.015 * s)).clamp(0.0, 1.0);
            let nl_x = (ala[0] * 1.10) * (1.0 - t_nl) + (mc[0] + 0.012 * s) * t_nl;
            let nl_env = ss(stom[1] - 0.014 * s, stom[1] + 0.002 * s, p[1]) * (1.0 - ss(sub[1] + 0.004 * s, cheek[1] + 0.010 * s, p[1])) * z_mouth;
            let nl_groove = gauss(ax, nl_x, 0.0048 * s) * nl_env;
            let nl_cheek = gauss(ax, nl_x + 0.0105 * s, 0.0100 * s) * nl_env;
            let dimple = gauss2(ax, p[1], mc[0] + 0.015 * s, stom[1] + 0.002 * s, 0.0065 * s, 0.0075 * s) * z_mouth;
            let corner_thin = gauss2(ax, p[1], mc[0], stom[1], 0.009 * s, 0.0060 * s) * z_mouth;
            push_d(
                6,
                [side * (0.0015 * nl_cheek + 0.0012 * corner_thin) * s, (0.0020 * nl_cheek + 0.0012 * corner_thin) * s, (-0.0010 * nl_groove - 0.0009 * dimple + 0.0016 * nl_cheek - 0.0011 * corner_thin) * s],
                [side * 0.18 * (nl_cheek - nl_groove), 0.0, 0.0],
            );
        }

        // 7. AU16+AU25: Lower-lip depress + buccal cheek recruitment.
        {
            let z_mouth = ss(gon[2] - 0.014 * s, mc[2] - 0.006 * s, p[2]);
            let z_lip = ss(stom[2] - 0.022 * s, stom[2] - 0.006 * s, p[2]);
            let ll_y = gauss(p[1], 0.5 * (ll[1] + stom[1]) - 0.001 * s, 0.0090 * s)
                * (1.0 - ss(stom[1] - 0.0020 * s, stom[1] + 0.0050 * s, p[1]))
                * ss(pog[1] - 0.010 * s, pog[1] + 0.002 * s, p[1]);
            let ll_x = 1.0 - ss(mc[0] * 0.88, mc[0] * 1.45, ax);
            let ll_canine = gauss(ax, 0.0205 * s, 0.0135 * s) * ll_y * z_lip;
            let w_ll = ll_y * ll_x * z_lip;
            let buccal = gauss2(ax, p[1], 0.52 * mc[0] + 0.48 * gon[0], 0.55 * stom[1] + 0.45 * cheek[1], 0.028 * s, 0.026 * s)
                * ss(mc[0] * 0.65, mc[0] * 1.15, ax)
                * (1.0 - ss(cheek[1] + 0.004 * s, el[1] - 0.004 * s, p[1]))
                * z_mouth;
            push_d(
                7,
                [side * (0.0024 * ll_canine - 0.0028 * buccal) * s, -(0.0014 * w_ll + 0.0026 * ll_canine + 0.0052 * buccal) * s, (-0.0010 * w_ll - 0.0014 * buccal) * s],
                [0.0, -0.10 * w_ll, 0.0],
            );
        }
    }

    targets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math3;
    use crate::morph::{ATOMIC_SHAPE_COUNT, CORRECTIVE_SHAPE_COUNT, CORRECTIVE_SHAPE_NAMES};
    use crate::recipe::{build, BuildParams};
    use crate::style::Style;

    fn build_ancient_spearman_body() -> crate::Model {
        let style_json = r##"{
            "style": "test_spearman",
            "materials": {
                "skin_warrior": {
                    "color": "#b3907c",
                    "roughness": 0.92,
                    "specular": 0.22
                }
            }
        }"##;
        let recipe_json = r##"{
            "recipe": 1,
            "name": "ancient_spearman_test",
            "lods": [],
            "rig": {
                "homo": {
                    "sex": "male",
                    "stature": 1.80,
                    "build": -0.25,
                    "age": 20,
                    "traits": { "shoulders": 0.58, "chest": 1.10, "waist": -1.35, "hips": -0.75, "biceps": 1.15, "neck": 0.85 },
                    "overrides": {
                        "eye.spacing": 0.064, "eye.opening": 0.0288, "eye.height": 0.0104,
                        "nose.length": 0.054, "nose.projection": 0.0160, "nose.breadth": 0.035,
                        "mouth.breadth": 0.052, "mouth.red_upper": 0.0095, "mouth.red_lower": 0.0120,
                        "mouth.upper_protrusion": 0.0067, "mouth.lower_protrusion": 0.0030, "mouth.sulcus_depth": 0.0052,
                        "jaw.breadth": 0.114, "brow.ridge": 0.009, "cheek.prominence": 0.013
                    },
                    "expressions_full": true,
                    "hands": true
                }
            },
            "parts": [{
                "name": "body",
                "material": "skin_warrior",
                "shape": {
                    "op": "homo_body",
                    "sex": "male",
                    "stature": 1.80,
                    "build": -0.25,
                    "age": 20,
                    "traits": { "shoulders": 0.58, "chest": 1.10, "waist": -1.35, "hips": -0.75, "biceps": 1.15, "neck": 0.85 },
                    "overrides": {
                        "eye.spacing": 0.064, "eye.opening": 0.0288, "eye.height": 0.0104,
                        "nose.length": 0.054, "nose.projection": 0.0160, "nose.breadth": 0.035,
                        "mouth.breadth": 0.052, "mouth.red_upper": 0.0095, "mouth.red_lower": 0.0120,
                        "mouth.upper_protrusion": 0.0067, "mouth.lower_protrusion": 0.0030, "mouth.sulcus_depth": 0.0052,
                        "jaw.breadth": 0.114, "brow.ridge": 0.009, "cheek.prominence": 0.013
                    },
                    "subdiv": 1,
                    "head_detail": true,
                    "muscle": 0.85,
                    "expressions_full": true,
                    "hands": true,
                    "surface_tier": "atlas",
                    "atlas_size": 256
                }
            }]
        }"##;
        let style = Style::parse(style_json).expect("parse style");
        build(recipe_json, &BuildParams::new(&style)).expect("build ancient_spearman")
    }

    fn measure_face_strain_and_area(
        mesh: &crate::MeshData,
        lm: &HeadLandmarks,
        is_skin: &[bool],
        rest: &[V3],
        posed: &[V3],
    ) -> (f32, f32, String) {
        let s = lm.face_scale as f32;
        let y_min = lm.neck_bottom_y as f32 - 0.01 * s;
        let y_max = lm.vertex[1] as f32 + 0.01 * s;
        let mut max_strain = 0.0f32;
        let mut min_area = f32::INFINITY;
        let mut worst_s_info = String::new();
        let mut worst_a_info = String::new();
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if !(is_skin[a] && is_skin[b] && is_skin[c]) { continue; }
            let cy = (rest[a][1] + rest[b][1] + rest[c][1]) / 3.0;
            if cy < y_min || cy > y_max { continue; }
            let (r0, r1, r2) = (rest[a], rest[b], rest[c]);
            let (p0, p1, p2) = (posed[a], posed[b], posed[c]);
            let re = [
                math3::length(math3::sub(r1, r0)),
                math3::length(math3::sub(r2, r1)),
                math3::length(math3::sub(r0, r2)),
            ];
            let r_area = 0.5 * math3::length(math3::cross(math3::sub(r1, r0), math3::sub(r2, r0)));
            if re[0] <= 1e-5 || re[1] <= 1e-5 || re[2] <= 1e-5 || r_area <= 1e-10 { continue; }
            let pe = [
                math3::length(math3::sub(p1, p0)),
                math3::length(math3::sub(p2, p1)),
                math3::length(math3::sub(p0, p2)),
            ];
            let mut ts = 0.0f32;
            for k in 0..3 {
                ts = ts.max((pe[k] - re[k]).abs() / re[k] * 100.0);
            }
            let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("none");
            let rc = [(r0[0] + r1[0] + r2[0]) / 3.0, cy, (r0[2] + r1[2] + r2[2]) / 3.0];
            if ts > max_strain {
                max_strain = ts;
                worst_s_info = format!(
                    "s={ts:.1}%@{}[{a},{b},{c}] re=({:.2},{:.2},{:.2}) pe=({:.2},{:.2},{:.2}) r0=({:.4},{:.4},{:.4}) r1=({:.4},{:.4},{:.4}) r2=({:.4},{:.4},{:.4}) p0=({:.4},{:.4},{:.4}) p1=({:.4},{:.4},{:.4}) p2=({:.4},{:.4},{:.4})",
                    lp, re[0]*1000.0, re[1]*1000.0, re[2]*1000.0,
                    pe[0]*1000.0, pe[1]*1000.0, pe[2]*1000.0,
                    r0[0], r0[1], r0[2], r1[0], r1[1], r1[2], r2[0], r2[1], r2[2],
                    p0[0], p0[1], p0[2], p1[0], p1[1], p1[2], p2[0], p2[1], p2[2]
                );
            }
            let p_area = 0.5 * math3::length(math3::cross(math3::sub(p1, p0), math3::sub(p2, p0)));
            let ar = p_area / r_area;
            if ar < min_area {
                min_area = ar;
                worst_a_info = format!("a={ar:.3}@{}({:.3},{:.3},{:.3})", lp, rc[0], rc[1], rc[2]);
            }
        }
        (max_strain, min_area, format!("[{worst_s_info}; {worst_a_info}]"))
    }

    /// Measures `(min_all_anterior_clear_mm, min_draping_eyelid_clear_mm)` over the eyeball globes
    /// (excluding the recessed rear `face.eye_socket` backwall behind `eye_c[2] - 2 mm`).
    fn measure_eyeball_min_clearance_mm(
        mesh: &crate::MeshData,
        lm: &HeadLandmarks,
        is_skin: &[bool],
        posed: &[V3],
    ) -> (f32, f32) {
        let (centers, radii) = super::super::elastic_face::measure_eyeball_spheres(mesh, lm);
        let nv = posed.len();
        let (mut has_sock, mut has_outer) = (vec![false; nv], vec![false; nv]);
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let is_sock = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) == Some("face.eye_socket");
            for &v in tri {
                let vi = v as usize;
                if vi < nv {
                    if is_sock { has_sock[vi] = true; } else { has_outer[vi] = true; }
                }
            }
        }
        let (mut min_all, mut min_drape) = (f32::INFINITY, f32::INFINITY);
        for (vi, &p) in posed.iter().enumerate() {
            if !is_skin[vi] || (has_sock[vi] && !has_outer[vi]) { continue; }
            let side = if p[0] >= 0.0 { 0 } else { 1 };
            let c = centers[side];
            let r = radii[side];
            if f64::from(mesh.positions[vi][2]) < c[2] - 0.002 { continue; }
            let dx = f64::from(p[0]) - c[0];
            let dy = f64::from(p[1]) - c[1];
            let dz = f64::from(p[2]) - c[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist < r + 0.025 {
                let cl_mm = ((dist - r) * 1000.0) as f32;
                min_all = min_all.min(cl_mm);
                let rest_v = mesh.positions[vi];
                let (rx, ry, rz) = (f64::from(rest_v[0]) - c[0], f64::from(rest_v[1]) - c[1], f64::from(rest_v[2]) - c[2]);
                let rd = (rx * rx + ry * ry + rz * rz).sqrt();
                let rest_cl_mm = ((rd - r) * 1000.0) as f32;
                let moved_mm = math3::length(math3::sub(p, rest_v)) * 1000.0;
                if moved_mm > 0.4 && rest_cl_mm >= 0.65 {
                    min_drape = min_drape.min(cl_mm);
                }
            }
        }
        (min_all, min_drape)
    }

    fn closest_pt_tri_f32(p: V3, a: V3, b: V3, c: V3) -> (f32, V3) {
        let d2 = |q: V3| { let d = math3::sub(p, q); math3::dot(d, d) };
        let (ab, ac, ap) = (math3::sub(b, a), math3::sub(c, a), math3::sub(p, a));
        let (d1, d2a) = (math3::dot(ab, ap), math3::dot(ac, ap));
        if d1 <= 0.0 && d2a <= 0.0 { return (math3::dot(ap, ap), a); }
        let bp = math3::sub(p, b);
        let (d3, d4) = (math3::dot(ab, bp), math3::dot(ac, bp));
        if d3 >= 0.0 && d4 <= d3 { return (math3::dot(bp, bp), b); }
        let vc = d1 * d4 - d3 * d2a;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let q = math3::add(a, math3::scale(ab, d1 / (d1 - d3).max(1e-20)));
            return (d2(q), q);
        }
        let cp = math3::sub(p, c);
        let (d5, d6) = (math3::dot(ab, cp), math3::dot(ac, cp));
        if d6 >= 0.0 && d5 <= d6 { return (math3::dot(cp, cp), c); }
        let vb = d5 * d2a - d1 * d6;
        if vb <= 0.0 && d2a >= 0.0 && d6 <= 0.0 {
            let q = math3::add(a, math3::scale(ac, d2a / (d2a - d6).max(1e-20)));
            return (d2(q), q);
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            let q = math3::add(b, math3::scale(math3::sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-20)));
            return (d2(q), q);
        }
        let inv = 1.0 / (va + vb + vc).max(1e-20);
        let q = math3::add(a, math3::add(math3::scale(ab, vb * inv), math3::scale(ac, vc * inv)));
        (d2(q), q)
    }

    /// Matches `specula_sight::passes::elastic_audit::measure_dental_clearance` 1-to-1: checks outer
    /// perioral lip/commissure/buccal/nasolabial vertices (excluding inner `face.oral_cavity`
    /// mucosa and vertices outside `[tmin[1], tmax[1]]`) against exact labial tooth triangles.
    fn measure_dental_clip_mm(mesh: &crate::MeshData, is_skin: &[bool], posed: &[V3]) -> (f32, String) {
        let nv = posed.len();
        let mut is_tooth = vec![false; nv];
        let mut is_perioral = vec![false; nv];
        let mut is_oral = vec![false; nv];
        let mut nrms = vec![[0.0f32; 3]; nv];
        for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= nv || b >= nv || c >= nv { continue; }
            if let Some(lp) = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) {
                if lp.contains("oral_cavity") || lp.contains("oral") || lp.contains("mucosa") {
                    is_oral[a] = true; is_oral[b] = true; is_oral[c] = true;
                } else if lp.contains("mouth_upper_lip")
                    || lp.contains("mouth_lower_lip")
                    || lp.contains("mouth_commissure")
                    || lp.contains("cheek_buccal")
                    || lp.contains("nasolabial")
                {
                    is_perioral[a] = true; is_perioral[b] = true; is_perioral[c] = true;
                }
            }
            let n = math3::cross(math3::sub(posed[b], posed[a]), math3::sub(posed[c], posed[a]));
            nrms[a] = math3::add(nrms[a], n); nrms[b] = math3::add(nrms[b], n); nrms[c] = math3::add(nrms[c], n);
        }
        let mut tooth_tris = Vec::new();
        for part in &mesh.parts {
            let m = part.material.to_ascii_lowercase();
            // Match `specula_sight::passes::semantic_optical::classify_semantic_submesh`:
            // `__specula_oral` is `MouthInterior` (inner oral lining sealed watertight to `m_roll`),
            // NOT `SemanticClass::Teeth`!
            let tooth_part = m.contains("teeth") || m.contains("tooth") || m.contains("enamel") || m.contains("dental");
            if !tooth_part { continue; }
            let s0 = part.first_index as usize;
            let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
            for tri in mesh.indices[s0..e0].as_chunks::<3>().0 {
                let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if a < nv && b < nv && c < nv {
                    is_tooth[a] = true; is_tooth[b] = true; is_tooth[c] = true;
                    tooth_tris.push([a, b, c]);
                }
            }
        }
        let teeth_ids: Vec<usize> = (0..nv).filter(|&i| is_tooth[i]).collect();
        if teeth_ids.is_empty() { return (0.0, String::new()); }
        let (mut tmin, mut tmax, mut sx) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], 0.0f64);
        for &ti in &teeth_ids { tmin = math3::vmin(tmin, posed[ti]); tmax = math3::vmax(tmax, posed[ti]); sx += f64::from(posed[ti][0]); }
        let (cx, z_cut) = ((sx / teeth_ids.len() as f64) as f32, tmin[2] + 0.35 * (tmax[2] - tmin[2]));
        let mut labial = Vec::new();
        for &[a, b, c] in &tooth_tris {
            let (pa, pb, pc) = (posed[a], posed[b], posed[c]);
            let tn = math3::normalize(math3::cross(math3::sub(pb, pa), math3::sub(pc, pa)));
            if math3::length(tn) < 0.5 || tn[2] < 0.15 { continue; }
            let ctr = math3::scale(math3::add(math3::add(pa, pb), pc), 1.0 / 3.0);
            let radial = math3::normalize([ctr[0] - cx, 0.0, ctr[2] - (tmin[2] - 0.010)]);
            if ctr[2] < z_cut && math3::dot(tn, radial) < 0.25 { continue; }
            if math3::dot(tn, radial) < 0.15 { continue; }
            labial.push(([pa, pb, pc], tn));
        }
        let mut max_clip = 0.0f32;
        let mut info = String::new();
        for (si, &skin) in is_skin.iter().enumerate() {
            if !skin || !is_perioral[si] || is_oral[si] { continue; }
            let p = posed[si];
            if p[0] < tmin[0] - 0.004 || p[0] > tmax[0] + 0.004 || p[1] < tmin[1] || p[1] > tmax[1]
                || p[2] < tmin[2] - 0.015 || p[2] > tmax[2] + 0.025 { continue; }
            let sn = math3::normalize(nrms[si]);
            if math3::length(sn) > 0.5 && sn[2] < 0.15 { continue; }
            let mut best = (f32::INFINITY, [0.0f32; 3], [0.0f32, 0.0, 1.0]);
            for &([pa, pb, pc], tn) in &labial {
                let (d2, q) = closest_pt_tri_f32(p, pa, pb, pc);
                if d2 < best.0 { best = (d2, q, tn); }
            }
            if (p[0] - best.1[0]).abs() <= 0.004 && (p[1] - best.1[1]).abs() <= 0.003 {
                let c_mm = math3::dot(math3::sub(p, best.1), best.2) * 1000.0;
                if c_mm < 0.0 && -c_mm > max_clip {
                    max_clip = -c_mm;
                    let r = mesh.positions[si];
                    info = format!(
                        "vi={si} r=({:.4},{:.4},{:.4}) p=({:.4},{:.4},{:.4}) sn=({:.2},{:.2},{:.2}) tp=({:.4},{:.4},{:.4}) tn=({:.2},{:.2},{:.2})",
                        r[0], r[1], r[2], p[0], p[1], p[2], sn[0], sn[1], sn[2],
                        best.1[0], best.1[1], best.1[2], best.2[0], best.2[1], best.2[2]
                    );
                }
            }
        }
        (max_clip, info)
    }

    #[test]
    fn ancient_spearman_builds_all_60_atomic_13_correctives_with_mirror_symmetry_and_elastic_gates() {
        let model = build_ancient_spearman_body();
        let mesh = &model.lods[0];
        let rig = model.rig.as_ref().expect("ancient_spearman rig");
        let lib = model.extras.blendshapes.as_ref().expect("BlendshapeLibrary built on ancient_spearman");
        let lm = extract_head_landmarks(&model.extras.landmarks).expect("head landmarks");
        let is_skin = skin_vertex_mask(mesh);

        // 1. Exact canonical counts & names (60 atomic + 13 corrective = 73) + zero NaN/Inf.
        assert_eq!(lib.atomic.len(), ATOMIC_SHAPE_COUNT);
        assert_eq!(lib.correctives.len(), CORRECTIVE_SHAPE_COUNT);
        for (i, &name) in ATOMIC_SHAPES.iter().enumerate() {
            assert_eq!(lib.atomic[i].name, name);
            for d in &lib.atomic[i].deltas {
                assert!(d.dpos.iter().chain(&d.dnrm).all(|v| v.is_finite()), "non-finite delta in {name}");
            }
        }
        for (i, &name) in CORRECTIVE_SHAPE_NAMES.iter().enumerate() {
            assert_eq!(lib.correctives[i].name, name);
            assert!(!lib.correctives[i].deltas.is_empty(), "corrective {name} must have non-empty residual deltas");
            for d in &lib.correctives[i].deltas {
                assert!(d.dpos.iter().chain(&d.dnrm).all(|v| v.is_finite()), "non-finite delta in {name}");
            }
        }
        // Legacy 10-channel morphs & split L/R 6-zone wrinkle atlas remain populated.
        assert!(model.extras.morphs.len() >= 10, "legacy 8 FACS + 2 grip morphs preserved");
        assert!(!model.extras.wrinkle_maps.is_empty(), "legacy 4-zone wrinkle atlas preserved");
        assert!(!model.extras.wrinkle_maps_lr.is_empty(), "6-zone split L/R wrinkle atlas populated");

        // 2. Strict L/R mirror symmetry across every paired L/R atomic & corrective shape.
        for pair in [
            ("browDownL", "browDownR"), ("browOuterUpL", "browOuterUpR"),
            ("eyeBlinkL", "eyeBlinkR"), ("eyeSquintL", "eyeSquintR"), ("eyeWideL", "eyeWideR"),
            ("cheekSquintL", "cheekSquintR"), ("noseSneerL", "noseSneerR"),
            ("mouthSmileL", "mouthSmileR"), ("mouthFrownL", "mouthFrownR"),
            ("mouthStretchL", "mouthStretchR"), ("mouthLowerDownL", "mouthLowerDownR"),
            ("mouthUpperUpL", "mouthUpperUpR"), ("neckPlatysmaL", "neckPlatysmaR"),
            ("handGripPadL", "handGripPadR"), ("thumbOpposeWebL", "thumbOpposeWebR"),
            ("wristTwistPadL", "wristTwistPadR"), ("shoulderRaisePadL", "shoulderRaisePadR"),
            ("hipFlexPadL", "hipFlexPadR"),
        ] {
            let ml = lib.find_atomic(pair.0).expect(pair.0);
            let mr = lib.find_atomic(pair.1).expect(pair.1);
            assert!(!ml.deltas.is_empty(), "{} must have non-empty deltas", pair.0);
            assert_eq!(ml.deltas.len(), mr.deltas.len(), "L/R delta count mismatch for {:?}", pair);
            let sum_l: f64 = ml.deltas.iter().map(|d| f64::from(math3::length(d.dpos))).sum();
            let sum_r: f64 = mr.deltas.iter().map(|d| f64::from(math3::length(d.dpos))).sum();
            let tol = if pair.0.starts_with("thumb")
                || pair.0.starts_with("hand")
                || pair.0.starts_with("wrist")
                || pair.0.starts_with("shoulder")
                || pair.0.starts_with("hip")
            {
                2e-3
            } else {
                1e-4
            };
            assert!((sum_l - sum_r).abs() / sum_l.max(1e-6) < tol, "L/R mirror energy mismatch for {:?}: {sum_l} vs {sum_r}", pair);
        }
        for pair in [
            ("corr_jawOpen_smileL", "corr_jawOpen_smileR"),
            ("corr_blinkL_squintL", "corr_blinkR_squintR"),
            ("corr_browDownL_sneerL", "corr_browDownR_sneerR"),
            ("corr_smileL_cheekSquintL", "corr_smileR_cheekSquintR"),
            ("corr_gripL_thumbL", "corr_gripR_thumbR"),
        ] {
            let cl = lib.find_corrective(pair.0).expect(pair.0);
            let cr = lib.find_corrective(pair.1).expect(pair.1);
            assert_eq!(cl.deltas.len(), cr.deltas.len(), "corrective L/R count mismatch for {:?}", pair);
        }

        // 3. Unilateral `mouthSmileL` and `eyeBlinkL` move ONLY the left side (max |right disp| < 0.1 mm).
        for shape in ["mouthSmileL", "eyeBlinkL"] {
            let mut w = BTreeMap::new();
            w.insert(shape.to_owned(), 1.0);
            let mut pos = mesh.positions.clone();
            lib.eval_library_cpu(&w, &mut pos, None);
            if shape == "eyeBlinkL" {
                super::super::elastic_face::apply_eyelid_skin_to_positions(mesh, rig, 1.0, 0.0, &mut pos);
            }
            let mut max_left_mm = 0.0f32;
            let mut max_right_mm = 0.0f32;
            for (vi, (&r, &p)) in mesh.positions.iter().zip(&pos).enumerate() {
                if !is_skin[vi] { continue; }
                let d_mm = math3::length(math3::sub(p, r)) * 1000.0;
                if r[0] > 1e-4 { max_left_mm = max_left_mm.max(d_mm); }
                else if r[0] < -1e-4 { max_right_mm = max_right_mm.max(d_mm); }
            }
            assert!(max_left_mm > 2.0, "{shape} must deform left side meaningfully (got {max_left_mm:.2} mm)");
            assert!(max_right_mm < 0.1, "{shape} spilled onto right side ({max_right_mm:.4} mm >= 0.1 mm)");
        }

        // Helper matching `specula_sight::passes::temporal_sight::measure_sphere_pen_mm` 1-to-1!
        let measure_temporal_eye_pen = |posed: &[V3]| -> f32 {
            let nv = posed.len();
            let mut is_eye = vec![false; nv];
            for part in &mesh.parts {
                if part.material.to_ascii_lowercase().contains("eye") {
                    let s0 = part.first_index as usize;
                    let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
                    for &vi in &mesh.indices[s0..e0] {
                        if (vi as usize) < nv { is_eye[vi as usize] = true; }
                    }
                }
            }
            let eye_ids: Vec<usize> = (0..nv).filter(|&i| is_eye[i]).collect();
            let mut max_pen = 0.0f32;
            for &side in &[1.0f32, -1.0f32] {
                let (mut sum, mut n) = ([0.0f64; 3], 0u32);
                for &ei in &eye_ids {
                    let p = posed[ei];
                    if p[0] * side > 0.005 { sum[0] += f64::from(p[0]); sum[1] += f64::from(p[1]); sum[2] += f64::from(p[2]); n += 1; }
                }
                if n < 6 { continue; }
                let c = [(sum[0] / n as f64) as f32, (sum[1] / n as f64) as f32, (sum[2] / n as f64) as f32];
                let mut r_sum = 0.0f64;
                for &ei in &eye_ids {
                    let p = posed[ei];
                    if p[0] * side > 0.005 { r_sum += f64::from(math3::length(math3::sub(p, c))); }
                }
                let rad = (r_sum / n as f64) as f32;
                for (si, &skin) in is_skin.iter().enumerate() {
                    if !skin { continue; }
                    let p = posed[si];
                    if p[0] * side > 0.004 && p[2] > c[2] + 0.002 {
                        let d = math3::length(math3::sub(p, c));
                        if d < rad - 0.0004 {
                            max_pen = max_pen.max((rad - d) * 1000.0);
                        }
                    }
                }
            }
            max_pen
        };
        let rest_temporal_eye_base = measure_temporal_eye_pen(&mesh.positions);

        // 4. Blink gate (`eyeBlinkL + eyeBlinkR` across u = 0.25, 0.5, 0.75, 1.0):
        //    strain <= 45%, min_tri_area_ratio >= 0.50, cornea clearance >= +0.6 mm,
        //    AND exact temporal_sight `eye_lid_pen_mm == 0.00 mm` across u = 0.25..1.0!
        for &u in &[0.25f32, 0.50, 0.75, 1.0] {
            let mut w = BTreeMap::new();
            w.insert("eyeBlinkL".into(), u);
            w.insert("eyeBlinkR".into(), u);
            let mut pos = mesh.positions.clone();
            let mut nrm = mesh.normals.clone();
            lib.eval_library_cpu(&w, &mut pos, Some(&mut nrm));
            super::super::elastic_face::apply_eyelid_skin_to_positions(mesh, rig, f64::from(u), f64::from(u), &mut pos);
            let (strain, min_area, info) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos);
            let (all_cl, drape_cl) = measure_eyeball_min_clearance_mm(mesh, &lm, &is_skin, &pos);
            let temp_pen = (measure_temporal_eye_pen(&pos) - rest_temporal_eye_base).max(0.0);
            assert!(strain <= 45.0, "blink u={u}: strain {strain:.2}% > 45% ({info})");
            assert!(min_area >= 0.50, "blink u={u}: min_tri_area_ratio {min_area:.3} < 0.50 ({info})");
            assert!(all_cl > 0.35, "blink u={u}: anterior eyeball clip ({all_cl:.3} mm <= 0.35 mm)");
            assert!(drape_cl >= 0.60, "blink u={u}: draping eyelid cornea clearance {drape_cl:.3} mm < 0.60 mm");
            assert!(temp_pen <= 0.02, "blink u={u}: temporal eye_lid_pen_mm {temp_pen:.3} mm > 0.02 mm");
        }

        // 4b. Blink + cheekSquint corrective (`corr_blinkL_squintL/R`) keeps eyeball clear & strain bounded!
        {
            let mut w = BTreeMap::new();
            w.insert("eyeBlinkL".into(), 1.0);
            w.insert("eyeBlinkR".into(), 1.0);
            w.insert("cheekSquintL".into(), 1.0);
            w.insert("cheekSquintR".into(), 1.0);
            let mut pos = mesh.positions.clone();
            lib.eval_library_cpu(&w, &mut pos, None);
            super::super::elastic_face::apply_eyelid_skin_to_positions(mesh, rig, 1.0, 1.0, &mut pos);
            let (strain, min_area, info) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos);
            let (all_cl, drape_cl) = measure_eyeball_min_clearance_mm(mesh, &lm, &is_skin, &pos);
            assert!(strain <= 45.0, "blink+squint strain {strain:.2}% > 45% ({info})");
            assert!(min_area >= 0.50, "blink+squint min_area {min_area:.3} < 0.50 ({info})");
            assert!(all_cl > 0.35, "blink+squint anterior eyeball clip ({all_cl:.3} mm <= 0.35 mm)");
            assert!(drape_cl >= 0.60, "blink+squint draping eye clearance {drape_cl:.3} mm < 0.60 mm");
        }

        // 5. Shout & jaw_wide gates (`BONE_JAW(28.8°)` lockstep + linear geometric-mean mid-blend!):
        //    strain <= 52%, mid-blend shout_2 <= 40%, min_tri_area_ratio >= 0.45,
        //    dental_arch_clip_mm == 0.0, temporal eye_lid_pen_mm == 0.00 mm!
        {
            // First verify `surprise` (`jawOpen=0.782, mouthLowerDown=0.15 + BONE_JAW(17.73°)`).
            let mut w_su = BTreeMap::new();
            w_su.insert("jawOpen".into(), 0.782);
            w_su.insert("mouthLowerDownL".into(), 0.15);
            w_su.insert("mouthLowerDownR".into(), 0.15);
            let mut pos_su = mesh.positions.clone();
            lib.eval_library_cpu(&w_su, &mut pos_su, None);
            if let Some(rig) = model.rig.as_ref() {
                super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, 17.73, &mut pos_su);
            }
            let (su_strain, su_area, su_info) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos_su);
            let (su_clip, su_cinfo) = measure_dental_clip_mm(mesh, &is_skin, &pos_su);
            assert!(su_clip <= 0.001, "surprise dental_clip {su_clip:.3} mm > 0.0 mm ({su_cinfo})");
            assert!(su_strain <= 50.0, "surprise strain {su_strain:.2}% > 50% ({su_info})");
            assert!(su_area >= 0.45, "surprise min_area {su_area:.3} < 0.45 ({su_info})");

            // Next verify `jaw_wide` (`jawOpen=1.07, mouthLowerDown=0.475 + BONE_JAW(28.8°)`).
            let mut w_jw = BTreeMap::new();
            w_jw.insert("jawOpen".into(), 1.07);
            w_jw.insert("mouthLowerDownL".into(), 0.475);
            w_jw.insert("mouthLowerDownR".into(), 0.475);
            let mut pos_jw = mesh.positions.clone();
            lib.eval_library_cpu(&w_jw, &mut pos_jw, None);
            if let Some(rig) = model.rig.as_ref() {
                super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, 28.8, &mut pos_jw);
            }
            let (jw_strain, jw_area, jw_info) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos_jw);
            let (jw_clip, jw_cinfo) = measure_dental_clip_mm(mesh, &is_skin, &pos_jw);
            assert!(jw_clip <= 0.001, "jaw_wide dental_clip {jw_clip:.3} mm > 0.0 mm ({jw_cinfo})");
            assert!(jw_strain <= 55.0, "jaw_wide strain {jw_strain:.2}% > 55% ({jw_info})");
            assert!(jw_area >= 0.42, "jaw_wide min_area {jw_area:.3} < 0.42 ({jw_info})");

            // Full `shouting_rage` stack (`u = 1.0` @ `28.8°`) AND mid-blend `shout_2` (`u = 0.5` @ `14.99°`)!
            let build_shout_weights = |u: f32| -> BTreeMap<String, f32> {
                let mut w = BTreeMap::new();
                w.insert("browDownL".into(), 0.96 * u);
                w.insert("browDownR".into(), 0.96 * u);
                w.insert("eyeSquintL".into(), 0.68 * u);
                w.insert("eyeSquintR".into(), 0.68 * u);
                w.insert("eyeWideL".into(), 0.25 * u);
                w.insert("eyeWideR".into(), 0.25 * u);
                w.insert("cheekSquintL".into(), 0.238 * u);
                w.insert("cheekSquintR".into(), 0.238 * u);
                w.insert("jawOpen".into(), 1.0625 * u);
                w.insert("mouthUpperUpL".into(), 1.0 * u);
                w.insert("mouthUpperUpR".into(), 1.0 * u);
                w.insert("mouthLowerDownL".into(), 1.50 * u);
                w.insert("mouthLowerDownR".into(), 1.50 * u);
                w.insert("mouthStretchL".into(), 0.95 * u);
                w.insert("mouthStretchR".into(), 0.95 * u);
                w.insert("chinRaise".into(), 0.55 * u);
                w.insert("mouthShrugLower".into(), 0.385 * u);
                w.insert("mouthShrugUpper".into(), 0.515 * u);
                w.insert("mouthUpperLipTighten".into(), 0.3325 * u);
                w.insert("noseSneerL".into(), 0.45 * u);
                w.insert("noseSneerR".into(), 0.45 * u);
                w.insert("nostrilFlare".into(), 1.128 * u);
                w
            };
            // Verify ALL intermediate temporal shout frames (`u = 0.25, 0.50, 0.75`) + full (`u = 1.0`)!
            let mut shout_diag = Vec::new();
            for &(u_sh, jaw_deg) in &[(0.25f32, 7.19375f64), (0.50, 14.3875), (0.75, 21.58125), (1.00, 28.775)] {
                let w_mid = build_shout_weights(u_sh);
                let mut pos_m = mesh.positions.clone();
                lib.eval_library_cpu(&w_mid, &mut pos_m, None);
                if let Some(rig) = model.rig.as_ref() {
                    super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, jaw_deg, &mut pos_m);
                }
                let (m_strain, m_area, m_info) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos_m);
                let (m_clip, _m_cinfo) = measure_dental_clip_mm(mesh, &is_skin, &pos_m);
                let m_eye_pen = (measure_temporal_eye_pen(&pos_m) - rest_temporal_eye_base).max(0.0);
                let corr_w = lib.resolve_weights(&w_mid)[ATOMIC_SHAPE_COUNT];
                shout_diag.push(format!(
                    "u={u_sh:.2}(jaw={jaw_deg:.2}°,cw={corr_w:.4}): strain={m_strain:.2}% area={m_area:.3} clip={m_clip:.3}mm eye_pen={m_eye_pen:.3}mm [{m_info}]"
                ));
            }
            for &(u_sh, jaw_deg) in &[(0.25f32, 7.19375f64), (0.50, 14.3875), (0.75, 21.58125)] {
                let w_mid = build_shout_weights(u_sh);
                let mut pos_m = mesh.positions.clone();
                lib.eval_library_cpu(&w_mid, &mut pos_m, None);
                if let Some(rig) = model.rig.as_ref() {
                    super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, jaw_deg, &mut pos_m);
                }
                let (m_strain, m_area, _) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos_m);
                let (m_clip, m_cinfo) = measure_dental_clip_mm(mesh, &is_skin, &pos_m);
                let m_eye_pen = (measure_temporal_eye_pen(&pos_m) - rest_temporal_eye_base).max(0.0);
                assert!(m_strain <= 40.0, "shout (u={u_sh}) strain {m_strain:.2}% > 40%\n{}", shout_diag.join("\n"));
                assert!(m_area >= 0.45, "shout (u={u_sh}) min_area {m_area:.3} < 0.45\n{}", shout_diag.join("\n"));
                assert!(m_clip <= 0.001, "shout (u={u_sh}) dental_clip {m_clip:.3} mm > 0.0 mm ({m_cinfo})\n{}", shout_diag.join("\n"));
                assert!(m_eye_pen <= 0.02, "shout (u={u_sh}) temporal eye_lid_pen_mm {m_eye_pen:.3} mm > 0.02 mm\n{}", shout_diag.join("\n"));
            }
            let w = build_shout_weights(1.0);
            let mut pos = mesh.positions.clone();
            let mut nrm = mesh.normals.clone();
            lib.eval_library_cpu(&w, &mut pos, Some(&mut nrm));
            if let Some(rig) = model.rig.as_ref() {
                super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, 28.775, &mut pos);
            }
            let (strain, min_area, info) = measure_face_strain_and_area(mesh, &lm, &is_skin, &mesh.positions, &pos);
            let (dental_clip, clip_info) = measure_dental_clip_mm(mesh, &is_skin, &pos);
            let shout_eye_pen = (measure_temporal_eye_pen(&pos) - rest_temporal_eye_base).max(0.0);
            let mut max_mid_x_mm = 0.0f32;
            for (vi, (&r, &p)) in mesh.positions.iter().zip(&pos).enumerate() {
                if is_skin[vi] && r[0].abs() < 1e-4 {
                    max_mid_x_mm = max_mid_x_mm.max(p[0].abs() * 1000.0);
                }
            }
            assert!(max_mid_x_mm < 0.05, "shout midline X drift {max_mid_x_mm:.4} mm >= 0.05 mm");
            assert!(strain <= 52.0, "shout strain {strain:.2}% > 52% ({info})");
            assert!(min_area >= 0.45, "shout min_tri_area_ratio {min_area:.3} < 0.45 ({info})");
            assert!(dental_clip <= 0.001, "shout dental_arch_clip_mm {dental_clip:.3} mm > 0.0 mm ({clip_info})");
            assert!(shout_eye_pen <= 0.02, "shout temporal eye_lid_pen_mm {shout_eye_pen:.3} mm > 0.02 mm");
            // Verify dramatic anatomical shout mouth opening >= 28 mm!
            let stom = lm.points["head.mouth.stomion"];
            let (mut up_y, mut lo_y) = (f32::NEG_INFINITY, f32::INFINITY);
            for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let Some(lp) = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
                for &v in tri {
                    let vi = v as usize;
                    if mesh.positions[vi][0].abs() < 0.008 && mesh.positions[vi][2] > (stom[2] as f32) - 0.010 {
                        if lp == "face.mouth_upper_lip" { up_y = up_y.max(pos[vi][1]); }
                        if lp == "face.mouth_lower_lip" { lo_y = lo_y.min(pos[vi][1]); }
                    }
                }
            }
            let mouth_open_mm = (up_y - lo_y) * 1000.0;
            assert!(mouth_open_mm >= 28.0, "shout mouth opening too small ({mouth_open_mm:.2} mm < 28.0 mm)");
            // Verify natural buccal cheek recruitment (buccal region moves meaningfully > 1.5 mm).
            let mut buccal_sum = 0.0f64;
            let mut buccal_n = 0usize;
            for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                if mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) == Some("face.cheek_buccal") {
                    for &v in tri {
                        let vi = v as usize;
                        buccal_sum += f64::from(math3::length(math3::sub(pos[vi], mesh.positions[vi]))) * 1000.0;
                        buccal_n += 1;
                    }
                }
            }
            let buccal_mean_mm = if buccal_n > 0 { buccal_sum / buccal_n as f64 } else { 0.0 };
            if buccal_n > 0 {
                assert!(buccal_mean_mm >= 1.5, "shout buccal cheek recruitment too weak ({buccal_mean_mm:.2} mm)");
            }
        }

        // 5b. Quantitative checks for Wink closure, Unilateral Right Sneer asymmetry, and Viseme OO!
        {
            // Wink (eyeBlinkL = 1.0): central upper & lower eyelid rims close tightly over pupil!
            let mut w_wink = BTreeMap::new();
            w_wink.insert("eyeBlinkL".into(), 1.0);
            let mut pos_w = mesh.positions.clone();
            lib.eval_library_cpu(&w_wink, &mut pos_w, None);
            super::super::elastic_face::apply_eyelid_skin_to_positions(mesh, rig, 1.0, 0.0, &mut pos_w);
            let pupil_l = lm.points["head.eye_l.pupil"];
            let (mut up_rest_y, mut lo_rest_y) = (f32::INFINITY, f32::NEG_INFINITY);
            let (mut up_wink_y, mut lo_wink_y) = (f32::INFINITY, f32::NEG_INFINITY);
            for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let Some(lp) = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
                if lp != "face.eyelid_upper" && lp != "face.eyelid_lower" { continue; }
                for &v in tri {
                    let vi = v as usize;
                    let r = mesh.positions[vi];
                    if (f64::from(r[0]) - pupil_l[0]).abs() < 0.0045 && f64::from(r[2]) > pupil_l[2] - 0.008 {
                        if lp == "face.eyelid_upper" {
                            up_rest_y = up_rest_y.min(r[1]);
                            up_wink_y = up_wink_y.min(pos_w[vi][1]);
                        } else {
                            lo_rest_y = lo_rest_y.max(r[1]);
                            lo_wink_y = lo_wink_y.max(pos_w[vi][1]);
                        }
                    }
                }
            }
            let rest_eye_gap_mm = (up_rest_y - lo_rest_y) * 1000.0;
            let wink_eye_gap_mm = (up_wink_y - lo_wink_y) * 1000.0;
            assert!(
                wink_eye_gap_mm <= 0.45,
                "wink failed to seal upper+lower lash lines completely: rest_gap={rest_eye_gap_mm:.2} mm, wink_gap={wink_eye_gap_mm:.2} mm"
            );

            // Unilateral Right Sneer (`noseSneerR = 1.45, mouthUpperUpR = 1.25`): right upper lip
            // rises strongly while left upper lip (`x > +5 mm`) stays flat!
            let mut w_sn = BTreeMap::new();
            w_sn.insert("noseSneerR".into(), 1.45);
            w_sn.insert("mouthUpperUpR".into(), 1.25);
            let mut pos_sn = mesh.positions.clone();
            lib.eval_library_cpu(&w_sn, &mut pos_sn, None);
            let (mut max_r_lift_mm, mut max_l_lift_mm) = (0.0f32, 0.0f32);
            for (vi, (&r, &p)) in mesh.positions.iter().zip(&pos_sn).enumerate() {
                if !is_skin[vi] { continue; }
                let dy_mm = (p[1] - r[1]) * 1000.0;
                if r[0] < -0.005 { max_r_lift_mm = max_r_lift_mm.max(dy_mm); }
                else if r[0] > 0.005 { max_l_lift_mm = max_l_lift_mm.max(dy_mm.abs()); }
            }
            assert!(max_r_lift_mm >= 3.0, "right sneer lift too weak ({max_r_lift_mm:.2} mm)");
            assert!(max_l_lift_mm < 0.35, "right sneer leaked onto left side ({max_l_lift_mm:.2} mm)");

            // Viseme OO (`mouthFunnel=0.85, mouthPucker=0.45, jawOpen=0.441, jawForward=0.2125 + BONE_JAW(9.985°)`):
            // pinches mouth corners >= 12 mm total, protrudes trumpet >= 7.0 mm +Z, rolls upper
            // vermilion down & lower vermilion up covering teeth, with strain <= 50% & 0.0 mm clip!
            use super::super::elastic_face::{
                VISEME_O_FUNNEL, VISEME_O_JAW_DEG, VISEME_O_JAW_FORWARD, VISEME_O_JAW_OPEN, VISEME_O_PUCKER,
            };
            let mut w_oo = BTreeMap::new();
            w_oo.insert("mouthFunnel".into(), VISEME_O_FUNNEL as f32);
            w_oo.insert("mouthPucker".into(), VISEME_O_PUCKER as f32);
            w_oo.insert("jawOpen".into(), VISEME_O_JAW_OPEN as f32);
            w_oo.insert("jawForward".into(), VISEME_O_JAW_FORWARD as f32);
            let mut pos_oo = mesh.positions.clone();
            lib.eval_library_cpu(&w_oo, &mut pos_oo, None);
            if let Some(rig) = model.rig.as_ref() {
                super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, VISEME_O_JAW_DEG, &mut pos_oo);
            }
            let (oo_clip, oo_cinfo) = measure_dental_clip_mm(mesh, &is_skin, &pos_oo);
            // Enforce §4.1 (`DISC-A2`) Anisotropic Physiological Membrane Metric on `Viseme::O`:
            // non-sphincter outer facial skin stays strictly within isotropic `<= 50%` edge strain,
            // while perioral sphincter loops (`face.mouth_*`) satisfy `lam_u in [0.24, 1.50]`,
            // `lam_v in [rad_lo, 1.55]`, `area >= 0.27`, and zero triangle inversions.
            {
                let stom_f = lm.points["head.mouth.stomion"].map(|v| v as f32);
                let cl_f = lm.points["head.mouth.corner_l"].map(|v| v as f32);
                let half_mw = cl_f[0].abs().max(0.015);
                let s_f = lm.face_scale as f32;
                let (y_lo, y_hi) = (lm.neck_bottom_y as f32 - 0.01 * s_f, lm.vertex[1] as f32 + 0.01 * s_f);
                let (mut outer_min_er, mut outer_max_er, mut outer_min_a, mut sph_min_a) =
                    (f32::INFINITY, 0.0f32, f32::INFINITY, f32::INFINITY);
                let (mut outer_info, mut sph_info) = (String::new(), String::new());
                for (ti, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                    let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    if !(is_skin[a] && is_skin[b] && is_skin[c]) { continue; }
                    let (r0, r1, r2) = (mesh.positions[a], mesh.positions[b], mesh.positions[c]);
                    let cy = (r0[1] + r1[1] + r2[1]) / 3.0;
                    if cy < y_lo || cy > y_hi { continue; }
                    let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("none");
                    if lp == "face.oral_cavity" || lp == "face.eye_socket" { continue; }
                    let re = [
                        math3::length(math3::sub(r1, r0)),
                        math3::length(math3::sub(r2, r1)),
                        math3::length(math3::sub(r0, r2)),
                    ];
                    let rn_raw = math3::cross(math3::sub(r1, r0), math3::sub(r2, r0));
                    let r_area = 0.5 * math3::length(rn_raw);
                    if re[0] <= 1e-5 || re[1] <= 1e-5 || re[2] <= 1e-5 || r_area <= 1e-10 { continue; }
                    let (p0, p1, p2) = (pos_oo[a], pos_oo[b], pos_oo[c]);
                    let pe = [
                        math3::length(math3::sub(p1, p0)),
                        math3::length(math3::sub(p2, p1)),
                        math3::length(math3::sub(p0, p2)),
                    ];
                    let pn_raw = math3::cross(math3::sub(p1, p0), math3::sub(p2, p0));
                    let p_area = 0.5 * math3::length(pn_raw);
                    let ar = p_area / r_area;
                    let is_sph = matches!(lp, "face.mouth_upper_lip" | "face.mouth_lower_lip" | "face.mouth_commissure");
                    if is_sph {
                        if ar < sph_min_a {
                            sph_min_a = ar;
                            sph_info = format!("{lp}[{a},{b},{c}] ar={ar:.3}");
                        }
                        let rn = math3::scale(rn_raw, 1.0 / (2.0 * r_area));
                        let c_rest = [(r0[0] + r1[0] + r2[0]) / 3.0, cy, (r0[2] + r1[2] + r2[2]) / 3.0];
                        let dx = c_rest[0] - stom_f[0];
                        let eps = 0.04 * half_mw;
                        let dy_raw = c_rest[1] - stom_f[1];
                        let dy = if dy_raw.abs() >= eps { dy_raw }
                            else if lp == "face.mouth_upper_lip" { eps }
                            else if lp == "face.mouth_lower_lip" { -eps }
                            else if dy_raw >= 0.0 { eps } else { -eps };
                        let f = 0.98 * half_mw;
                        let n2 = |x: f32, y: f32| { let l = (x * x + y * y).sqrt(); if l > 1e-6 { (x / l, y / l) } else { (0.0, 1.0) } };
                        let ((u1x, u1y), (u2x, u2y)) = (n2(dx + f, dy), n2(dx - f, dy));
                        let (rx, ry) = n2(u1x + u2x, u1y + u2y);
                        let u_3d = [-ry, rx, 0.0];
                        let u_proj = math3::sub(u_3d, math3::scale(rn, math3::dot(u_3d, rn)));
                        let (dr1, dr2) = (math3::sub(r1, r0), math3::sub(r2, r0));
                        let t_u = if math3::length(u_proj) > 1e-5 { math3::normalize(u_proj) } else { math3::normalize(dr1) };
                        let t_v = math3::normalize(math3::cross(rn, t_u));
                        let (u1, v1, u2, v2) = (math3::dot(dr1, t_u), math3::dot(dr1, t_v), math3::dot(dr2, t_u), math3::dot(dr2, t_v));
                        let det = u1 * v2 - u2 * v1;
                        if det.abs() > 1e-9 {
                            let inv_d = 1.0 / det;
                            let (dp1, dp2) = (math3::sub(p1, p0), math3::sub(p2, p0));
                            let fu = math3::scale(math3::sub(math3::scale(dp1, v2), math3::scale(dp2, v1)), inv_d);
                            let fv = math3::scale(math3::sub(math3::scale(dp2, u1), math3::scale(dp1, u2)), inv_d);
                            let (lu, lv) = (math3::length(fu), math3::length(fv));
                            let w_mod = if lp == "face.mouth_commissure" { 1.0 } else { ((dx.abs() / half_mw - 0.84) / 0.16).clamp(0.0, 1.0) };
                            let (lam_u, lam_v) = if w_mod <= 1e-4 { (lu, lv) } else {
                                let (c11, c22, c12) = (math3::dot(fu, fu), math3::dot(fv, fv), math3::dot(fu, fv));
                                let disc = ((c11 - c22) * (c11 - c22) + 4.0 * c12 * c12).max(0.0).sqrt();
                                let (smin, smax) = ((0.5 * (c11 + c22 - disc)).max(0.0).sqrt(), (0.5 * (c11 + c22 + disc)).max(0.0).sqrt());
                                (lu * (1.0 - w_mod) + smin * w_mod, lv * (1.0 - w_mod) + smax * w_mod)
                            };
                            let rad_lo = if lam_u <= 1.0 { 0.78 } else { 0.78 / dmath::exp(0.55 * dmath::ln(lam_u)) };
                            assert!(
                                (0.24..=1.50).contains(&lam_u) && (rad_lo..=1.55).contains(&lam_v),
                                "Viseme OO sphincter bounds violated on {lp}[{a},{b},{c}]: lam_u={lam_u:.3}, lam_v={lam_v:.3} (rad_lo={rad_lo:.3})"
                            );
                        }
                    } else {
                        let ers = [pe[0] / re[0], pe[1] / re[1], pe[2] / re[2]];
                        let emin = ers[0].min(ers[1]).min(ers[2]);
                        let emax = ers[0].max(ers[1]).max(ers[2]);
                        if emin < outer_min_er || emax > outer_max_er {
                            outer_min_er = outer_min_er.min(emin);
                            outer_max_er = outer_max_er.max(emax);
                            outer_info = format!("{lp}[{a},{b},{c}] er=[{emin:.3},{emax:.3}]");
                        }
                        if ar < outer_min_a { outer_min_a = ar; }
                    }
                }
                assert!(
                    outer_min_er >= 0.50 && outer_max_er <= 1.58,
                    "Viseme OO outer skin edge ratio [{outer_min_er:.3}, {outer_max_er:.3}] outside [0.50, 1.58] ({outer_info})"
                );
                assert!(outer_min_a >= 0.32, "Viseme OO outer skin min_area {outer_min_a:.3} < 0.32");
                assert!(sph_min_a >= 0.27, "Viseme OO sphincter min_area {sph_min_a:.3} < 0.27 ({sph_info})");
            }
            assert!(oo_clip <= 0.001, "Viseme OO dental_clip {oo_clip:.3} mm > 0.0 mm ({oo_cinfo})");
            let mc_l = lm.points["head.mouth.corner_l"];
            let stom = lm.points["head.mouth.stomion"];
            let mut pos_jaw_rest = mesh.positions.clone();
            if let Some(rig) = model.rig.as_ref() {
                super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, VISEME_O_JAW_DEG, &mut pos_jaw_rest);
            }
            let (mut corner_pinch_l_mm, mut lip_protrude_jaw_mm, mut lip_protrude_world_mm) = (0.0f32, 0.0f32, 0.0f32);
            for (vi, ((&r, &rj), &p)) in mesh.positions.iter().zip(&pos_jaw_rest).zip(&pos_oo).enumerate() {
                if !is_skin[vi] { continue; }
                let dx_c = (f64::from(r[0]) - mc_l[0]).abs();
                let dy_c = (f64::from(r[1]) - mc_l[1]).abs();
                if dx_c < 0.006 && dy_c < 0.006 && f64::from(r[2]) > mc_l[2] - 0.008 {
                    corner_pinch_l_mm = corner_pinch_l_mm.max((r[0] - p[0]) * 1000.0);
                }
                if r[0].abs() < 0.012 && (f64::from(r[1]) - stom[1]).abs() < 0.012 && f64::from(r[2]) > stom[2] - 0.010 {
                    lip_protrude_jaw_mm = lip_protrude_jaw_mm.max((p[2] - rj[2]) * 1000.0);
                    lip_protrude_world_mm = lip_protrude_world_mm.max((p[2] - r[2]) * 1000.0);
                }
            }
            assert!(
                corner_pinch_l_mm * 2.0 >= 12.0,
                "Viseme OO total corner pinch too weak ({:.2} mm < 12.0 mm)",
                corner_pinch_l_mm * 2.0
            );
            assert!(
                lip_protrude_jaw_mm >= 6.2 && lip_protrude_world_mm >= 3.8,
                "Viseme OO anterior lip protrusion too weak (jaw_rel={lip_protrude_jaw_mm:.2} mm, world_rel={lip_protrude_world_mm:.2} mm)"
            );
        }

        // 6. Split L/R wrinkle atlas on the baked model creases strictly the active side.
        let wm_lr = model.extras.wrinkle_maps_lr.values().next().expect("wrinkle_maps_lr entry");
        let n = wm_lr.size as usize;
        let base_nrm: Vec<u8> = [128u8, 128, 255, 255].repeat(n * n);
        let base_orm: Vec<u8> = [240u8, 150, 0, 255].repeat(n * n);
        let (out_nrm, out_orm) = wm_lr.composite_normal_orm_lr(
            &base_nrm,
            &base_orm,
            [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0], // ONLY left crowsfeet + left nasolabial!
        );
        let (mut l_changed, mut r_changed) = (0usize, 0usize);
        for i in 0..(n * n) {
            let b = i * 4;
            let ml = wm_lr.zones_extra[b + 2];
            let diff = out_nrm[b..b + 3] != base_nrm[b..b + 3] || out_orm[b] != base_orm[b];
            if ml >= 240 && diff { l_changed += 1; }
            if ml <= 15 && diff { r_changed += 1; }
        }
        assert!(l_changed > 20, "baked wrinkle_maps_lr must crease active left side (changed={l_changed})");
        assert_eq!(r_changed, 0, "baked wrinkle_maps_lr must not crease inactive right side (changed={r_changed})");
    }

    #[test]
    fn facial_attachments_track_brows_lashes_beard_and_viseme_oo() {
        let style_json = r##"{
            "style": "test_attach",
            "materials": {
                "skin_warrior": { "color": "#b3907c", "roughness": 0.92, "specular": 0.22 },
                "hair_dark": { "color": "#211610", "roughness": 0.72, "specular": 0.14 },
                "beard_dark": { "color": "#231711", "roughness": 0.76, "specular": 0.12 }
            }
        }"##;
        let recipe_json = r##"{
            "recipe": 1,
            "name": "attach_diag",
            "lods": [],
            "rig": { "homo": { "sex": "male", "stature": 1.80, "build": -0.15, "age": 22, "expressions_full": true, "hands": true } },
            "parts": [
                {
                    "name": "body", "material": "skin_warrior",
                    "shape": {
                        "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.15, "age": 22,
                        "subdiv": 1, "head_detail": true, "muscle": 0.85, "stubble": 0.72,
                        "expressions_full": true, "hands": true,
                        "surface_tier": "atlas", "atlas_size": 256
                    }
                },
                {
                    "name": "hair", "material": "hair_dark",
                    "shape": { "op": "pilus", "host": "body", "style": "short_crop", "cards": true, "length": 0.055, "curl": "II", "density": 1.35, "volume": 1.05, "lod": 0, "seed": 41 }
                },
                {
                    "name": "brows", "material": "hair_dark",
                    "shape": { "op": "pilus", "host": "body", "style": "brows", "cards": true, "density": 1.35, "volume": 0.92, "lod": 0, "seed": 47 }
                },
                {
                    "name": "lashes", "material": "hair_dark",
                    "shape": { "op": "pilus", "host": "body", "style": "lashes", "lod": 0, "seed": 53 }
                },
                {
                    "name": "beard", "material": "beard_dark",
                    "shape": { "op": "pilus", "host": "body", "style": "full_beard", "cards": true, "length": 0.044, "curl": "III", "density": 1.35, "volume": 1.02, "lod": 0, "seed": 43 }
                }
            ]
        }"##;
        let style = Style::parse(style_json).expect("style");
        let model = build(recipe_json, &BuildParams::new(&style)).expect("build");
        let mesh = &model.lods[0];
        let lib = model.extras.blendshapes.as_ref().expect("lib");
        let rig = model.rig.as_ref().expect("rig");
        let lm = extract_head_landmarks(&model.extras.landmarks).expect("lm");
        let is_skin = skin_vertex_mask(mesh);

        // Diagnostic 1: check trichion socket + wet enamel materials.
        assert!(model.extras.landmarks.iter().any(|l| l.name == "head.hair.trichion"));
        let teeth_mat = model.materials.iter().find(|(n, _)| n == "__specula_teeth").map(|(_, m)| m);
        let gum_mat = model.materials.iter().find(|(n, _)| n == "__specula_mouth_tongue").map(|(_, m)| m);
        let oral_mat = model.materials.iter().find(|(n, _)| n == "__specula_oral").map(|(_, m)| m);
        assert!(teeth_mat.is_some_and(|m| (m.roughness - 0.12).abs() < 1e-4 && (m.specular - 0.78).abs() < 1e-4));
        assert!(gum_mat.is_some_and(|m| (m.roughness - 0.17).abs() < 1e-4 && (m.specular - 0.60).abs() < 1e-4));
        assert!(oral_mat.is_some_and(|m| (m.roughness - 0.19).abs() < 1e-4 && (m.specular - 0.55).abs() < 1e-4));

        // Diagnostic 2: beard pose drift breakdown on shouting_rage.
        let mut w_sh = BTreeMap::new();
        for (k, v) in [
            ("browDownL", 0.96), ("browDownR", 0.96), ("eyeSquintL", 0.68), ("eyeSquintR", 0.68),
            ("eyeWideL", 0.25), ("eyeWideR", 0.25), ("cheekSquintL", 0.238), ("cheekSquintR", 0.238),
            ("jawOpen", 1.0625), ("mouthUpperUpL", 1.0), ("mouthUpperUpR", 1.0),
            ("mouthLowerDownL", 1.50), ("mouthLowerDownR", 1.50), ("mouthStretchL", 0.95), ("mouthStretchR", 0.95),
            ("chinRaise", 0.55), ("mouthShrugLower", 0.385), ("mouthShrugUpper", 0.515),
            ("mouthUpperLipTighten", 0.3325), ("noseSneerL", 0.45), ("noseSneerR", 0.45), ("nostrilFlare", 1.128),
        ] { w_sh.insert(k.to_owned(), v); }
        let mut pos_sh = mesh.positions.clone();
        lib.eval_library_cpu(&w_sh, &mut pos_sh, None);
        super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, 28.775, &mut pos_sh);

        let menton = lm.points["head.face.menton"];
        let stom = lm.points["head.mouth.stomion"];
        let tris = mesh.indices.as_chunks::<3>().0;
        let comp_nrms = |ps: &[V3]| -> Vec<V3> {
            let mut acc = vec![[0.0f32; 3]; ps.len()];
            for &t in tris {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                let n = math3::cross(math3::sub(ps[b], ps[a]), math3::sub(ps[c], ps[a]));
                acc[a] = math3::add(acc[a], n); acc[b] = math3::add(acc[b], n); acc[c] = math3::add(acc[c], n);
            }
            acc.into_iter().map(math3::normalize).collect()
        };
        let n_rest = comp_nrms(&mesh.positions);
        let n_sh = comp_nrms(&pos_sh);
        let skin_ids: Vec<usize> = (0..mesh.positions.len())
            .filter(|&i| is_skin[i] && f64::from(mesh.positions[i][1]) >= menton[1] - 0.14 && f64::from(mesh.positions[i][1]) <= stom[1] + 0.14)
            .collect();
        let nearest_clr = |p: V3, ps: &[V3], ns: &[V3]| -> (f32, usize) {
            let mut best = (f32::INFINITY, 0usize);
            for &si in &skin_ids {
                let d = math3::sub(p, ps[si]);
                let d2 = math3::dot(d, d);
                if d2 < best.0 { best = (d2, si); }
            }
            (math3::dot(math3::sub(p, ps[best.1]), ns[best.1]) * 1000.0, best.1)
        };
        let jaw_b = rig.bones.iter().position(|b| b.name == "jaw").unwrap_or(0) as u8;
        let chin_b = rig.bones.iter().position(|b| b.name == "chin").unwrap_or(jaw_b as usize) as u8;
        let wj_of = |vi: usize| -> f32 {
            (0..4).filter(|&k| mesh.joints[vi][k] == jaw_b || mesh.joints[vi][k] == chin_b)
                .map(|k| f32::from(mesh.weights[vi][k]) / 255.0).sum()
        };
        let mut worst: Vec<(f32, String)> = Vec::new();
        let mut drift_gt = 0usize;
        let mut drift_below_menton = 0usize;
        let mut drift_above_menton = 0usize;
        let mut drift_switched_host = 0usize;
        for part in &mesh.parts {
            if classify_attach_part(&part.material) != Some(AttachKind::Beard) { continue; }
            let s0 = part.first_index as usize;
            let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
            let mut seen = BTreeMap::new();
            for &vi in &mesh.indices[s0..e0] {
                let v = vi as usize;
                if seen.insert(v, true).is_some() { continue; }
                let (cr, sr) = nearest_clr(mesh.positions[v], &mesh.positions, &n_rest);
                let (cp, sp) = nearest_clr(pos_sh[v], &pos_sh, &n_sh);
                let dr = (cp - cr).abs();
                if dr > 4.5 {
                    drift_gt += 1;
                    if f64::from(mesh.positions[v][1]) < menton[1] { drift_below_menton += 1; } else { drift_above_menton += 1; }
                    if (wj_of(sr) - wj_of(sp)).abs() > 0.25 { drift_switched_host += 1; }
                    if worst.len() < 15 {
                        worst.push((dr, format!(
                            "{} v={v} r=({:.1},{:.1},{:.1})mm_rel_m cr={cr:.1} cp={cp:.1} wj={:.2} sr_wj={:.2} sp_wj={:.2} sr_y={:.1} sp_y={:.1}",
                            if part.material.contains("cards") { "card" } else { "mass" },
                            mesh.positions[v][0]*1000.0,
                            (f64::from(mesh.positions[v][1]) - menton[1])*1000.0,
                            (f64::from(mesh.positions[v][2]) - menton[2])*1000.0,
                            wj_of(v), wj_of(sr), wj_of(sp),
                            (f64::from(mesh.positions[sr][1]) - menton[1])*1000.0,
                            (f64::from(mesh.positions[sp][1]) - menton[1])*1000.0,
                        )));
                    }
                }
            }
        }
        // 3. 3D brows move >= 3.5 mm downward on `browDownL/R`, and cranial scalp hair stays static.
        {
            let mut w_au4 = BTreeMap::new();
            w_au4.insert("browDownL".into(), 1.0);
            w_au4.insert("browDownR".into(), 1.0);
            let mut pos_au4 = mesh.positions.clone();
            lib.eval_library_cpu(&w_au4, &mut pos_au4, None);
            let inner_x = lm.points["head.brow_l.inner"][0].abs() as f32;
            let (mut brow_drops, mut max_scalp_mm) = (Vec::new(), 0.0f32);
            for part in &mesh.parts {
                let s0 = part.first_index as usize;
                let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
                let kind = classify_attach_part(&part.material);
                let is_scalp = kind.is_none() && part.material.to_ascii_lowercase().contains("hair");
                let mut seen = BTreeMap::new();
                for &vi in &mesh.indices[s0..e0] {
                    let v = vi as usize;
                    if seen.insert(v, true).is_some() { continue; }
                    if kind == Some(AttachKind::Brow) && mesh.positions[v][0].abs() <= inner_x + 0.018 {
                        brow_drops.push((mesh.positions[v][1] - pos_au4[v][1]) * 1000.0);
                    } else if is_scalp {
                        max_scalp_mm = max_scalp_mm.max(math3::length(math3::sub(pos_au4[v], mesh.positions[v])) * 1000.0);
                    }
                }
            }
            assert!(!brow_drops.is_empty(), "expected 3D brow vertices");
            let mean_drop = brow_drops.iter().sum::<f32>() / brow_drops.len() as f32;
            assert!(mean_drop >= 3.5, "3D brow AU4 medial drop {mean_drop:.2} mm < 3.5 mm");
            assert!(max_scalp_mm < 1e-3, "cranial scalp hair must stay static (moved {max_scalp_mm:.4} mm)");
        }

        // 4. 3D upper lashes track `eyeBlinkL` 1:1 (error <= 0.8 mm) with 0 right-lash spill.
        {
            let mut w_wk = BTreeMap::new();
            w_wk.insert("eyeBlinkL".into(), 1.0);
            let mut pos_wk = mesh.positions.clone();
            lib.eval_library_cpu(&w_wk, &mut pos_wk, None);
            let pupil_l = lm.points["head.eye_l.pupil"];
            let mut up_lid = Vec::new();
            for (ti, &t) in tris.iter().enumerate() {
                if mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) == Some("face.eyelid_upper") {
                    for &vi in &t {
                        let v = vi as usize;
                        if mesh.positions[v][0] > 0.005 { up_lid.push(v); }
                    }
                }
            }
            up_lid.sort_unstable();
            up_lid.dedup();
            let (mut err_sum, mut cnt, mut max_right_lash_mm) = (0.0f64, 0usize, 0.0f32);
            for part in &mesh.parts {
                if classify_attach_part(&part.material) != Some(AttachKind::Lash) { continue; }
                let s0 = part.first_index as usize;
                let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
                let mut seen = BTreeMap::new();
                for &vi in &mesh.indices[s0..e0] {
                    let v = vi as usize;
                    if seen.insert(v, true).is_some() { continue; }
                    let r = mesh.positions[v];
                    if r[0] < -0.005 {
                        max_right_lash_mm = max_right_lash_mm.max(math3::length(math3::sub(pos_wk[v], r)) * 1000.0);
                    } else if r[0] > 0.005 && f64::from(r[1]) >= pupil_l[1] - 0.002 {
                        let hv = *up_lid.iter().min_by(|&&a, &&b| {
                            let da = math3::sub(r, mesh.positions[a]);
                            let db = math3::sub(r, mesh.positions[b]);
                            math3::dot(da, da).total_cmp(&math3::dot(db, db))
                        }).expect("upper lid host");
                        let exp_d = math3::sub(pos_wk[hv], mesh.positions[hv]);
                        let act_d = math3::sub(pos_wk[v], r);
                        err_sum += f64::from(math3::length(math3::sub(act_d, exp_d)) * 1000.0);
                        cnt += 1;
                    }
                }
            }
            assert!(cnt > 0, "expected left upper lash vertices");
            let mean_err = (err_sum / cnt as f64) as f32;
            assert!(mean_err <= 0.80, "3D upper lash follow error {mean_err:.2} mm > 0.80 mm");
            assert!(max_right_lash_mm < 0.10, "eyeBlinkL spilled onto right lashes ({max_right_lash_mm:.3} mm)");
        }

        // 5. Above-menton beard & mustache track host facial skin with 0 vertices drifting > 4.5 mm.
        assert_eq!(
            drift_above_menton,
            0,
            "above-menton beard/mustache must stay locked to skin on shout (worst={:?})",
            &worst[..worst.len().min(6)]
        );

        // 6. Viseme::O covers BOTH upper & lower incisors AND opens a genuinely round central
        //    trumpet aperture (`ap_h >= 7.5 mm`, `aspect ∈ [0.65, 1.15]`, zero X-crushing).
        use super::super::elastic_face::{
            VISEME_O_FUNNEL, VISEME_O_JAW_DEG, VISEME_O_JAW_FORWARD, VISEME_O_JAW_OPEN, VISEME_O_PUCKER,
        };
        let mut w_oo = BTreeMap::new();
        w_oo.insert("mouthFunnel".into(), VISEME_O_FUNNEL as f32);
        w_oo.insert("mouthPucker".into(), VISEME_O_PUCKER as f32);
        w_oo.insert("jawOpen".into(), VISEME_O_JAW_OPEN as f32);
        w_oo.insert("jawForward".into(), VISEME_O_JAW_FORWARD as f32);
        let mut pos_oo = mesh.positions.clone();
        lib.eval_library_cpu(&w_oo, &mut pos_oo, None);
        super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, VISEME_O_JAW_DEG, &mut pos_oo);
        let (mut up_t_min, mut lo_t_max) = (f32::INFINITY, f32::NEG_INFINITY);
        for part in &mesh.parts {
            if part.material != "__specula_teeth" { continue; }
            let s0 = part.first_index as usize;
            let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
            for &vi in &mesh.indices[s0..e0] {
                let v = vi as usize;
                if pos_oo[v][0].abs() <= 0.012 {
                    if wj_of(v) < 0.5 { up_t_min = up_t_min.min(pos_oo[v][1]); }
                    else { lo_t_max = lo_t_max.max(pos_oo[v][1]); }
                }
            }
        }
        let (mut up_lip_min, mut lo_lip_max) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut up_v, mut lo_v, mut cm_v) = (0usize, 0usize, 0usize);
        let mut comm_min_abs_x = f32::INFINITY;
        for (ti, &t) in tris.iter().enumerate() {
            let Some(lp) = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()) else { continue };
            if lp != "face.mouth_upper_lip" && lp != "face.mouth_lower_lip" && lp != "face.mouth_commissure" { continue; }
            for &vi in &t {
                let v = vi as usize;
                let p = pos_oo[v];
                if lp == "face.mouth_upper_lip" {
                    if p[0].abs() <= 0.009 && p[1] < up_lip_min { up_lip_min = p[1]; up_v = v; }
                } else if lp == "face.mouth_lower_lip" {
                    if p[0].abs() <= 0.009 && p[1] > lo_lip_max { lo_lip_max = p[1]; lo_v = v; }
                } else if p[0].abs() > 0.002 && p[0].abs() < comm_min_abs_x {
                    comm_min_abs_x = p[0].abs(); cm_v = v;
                }
            }
        }
        let ap_h_mm = (up_lip_min - lo_lip_max) * 1000.0;
        let inner_w_mm = if comm_min_abs_x.is_finite() { comm_min_abs_x * 2000.0 } else { 0.0 };
        let aspect = if inner_w_mm > 0.5 { ap_h_mm / inner_w_mm } else { 0.0 };
        assert!(
            up_lip_min <= up_t_min + 1e-4,
            "Viseme::O upper lip ({:.2} mm) must cover upper incisors ({:.2} mm)",
            up_lip_min * 1000.0, up_t_min * 1000.0
        );
        assert!(
            lo_lip_max >= lo_t_max - 1e-4,
            "Viseme::O lower lip ({:.2} mm) must cover lower incisors ({:.2} mm)",
            lo_lip_max * 1000.0, lo_t_max * 1000.0
        );
        assert!(
            ap_h_mm >= 8.5 && (11.0..=18.5).contains(&inner_w_mm) && (0.65..=1.15).contains(&aspect),
            "Viseme::O must form a round open trumpet (not keyhole slit): ap_h={ap_h_mm:.2}mm inner_w={inner_w_mm:.2}mm aspect={aspect:.2} up={:.2}(v{up_v} rx={:.1} px={:.1} pz={:.1}) lo={:.2}(v{lo_v} rx={:.1} px={:.1} pz={:.1}) cm(v{cm_v} rx={:.1} px={:.1}) up_t={:.2} lo_t={:.2}",
            up_lip_min * 1000.0, mesh.positions[up_v][0]*1000.0, pos_oo[up_v][0]*1000.0, pos_oo[up_v][2]*1000.0,
            lo_lip_max * 1000.0, mesh.positions[lo_v][0]*1000.0, pos_oo[lo_v][0]*1000.0, pos_oo[lo_v][2]*1000.0,
            mesh.positions[cm_v][0]*1000.0, pos_oo[cm_v][0]*1000.0,
            up_t_min * 1000.0, lo_t_max * 1000.0
        );

        // 7. SHOUTING RAGE exposes BOTH upper and lower anterior teeth cleanly.
        let (mut sh_up_t_lo, mut sh_up_t_hi, mut sh_lo_t_lo, mut sh_lo_t_hi) =
            (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
        let mut sh_up_z_max = f32::NEG_INFINITY;
        for part in &mesh.parts {
            if part.material != "__specula_teeth" { continue; }
            let s0 = part.first_index as usize;
            let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
            for &vi in &mesh.indices[s0..e0] {
                let v = vi as usize;
                let p = pos_sh[v];
                if p[0].abs() <= 0.012 {
                    if wj_of(v) < 0.5 {
                        sh_up_t_lo = sh_up_t_lo.min(p[1]);
                        sh_up_t_hi = sh_up_t_hi.max(p[1]);
                        sh_up_z_max = sh_up_z_max.max(p[2]);
                    } else {
                        sh_lo_t_lo = sh_lo_t_lo.min(p[1]);
                        sh_lo_t_hi = sh_lo_t_hi.max(p[1]);
                    }
                }
            }
        }
        let split_y = 0.5 * (sh_up_t_lo + sh_lo_t_hi);
        let (mut sh_up_lip, mut sh_lo_lip) = (f32::INFINITY, f32::NEG_INFINITY);
        for (vi, &p) in pos_sh.iter().enumerate() {
            if !is_skin[vi] { continue; }
            if p[0].abs() <= 0.012 && p[1] >= sh_lo_t_lo - 0.024 && p[1] <= sh_up_t_hi + 0.024 && p[2] >= sh_up_z_max - 0.008 {
                if p[1] >= split_y { sh_up_lip = sh_up_lip.min(p[1]); }
                else { sh_lo_lip = sh_lo_lip.max(p[1]); }
            }
        }
        let up_exp_mm = (sh_up_lip.min(sh_up_t_hi) - sh_up_t_lo.max(sh_lo_lip)).max(0.0) * 1000.0;
        let lo_exp_mm = (sh_lo_t_hi.min(sh_up_lip) - sh_lo_lip.max(sh_lo_t_lo)).max(0.0) * 1000.0;
        assert!(
            up_exp_mm >= 3.0 && lo_exp_mm >= 0.5,
            "SHOUTING RAGE must expose both upper & lower teeth: up_exp={up_exp_mm:.2}mm lo_exp={lo_exp_mm:.2}mm (sh_up_lip={:.2} sh_lo_lip={:.2} lo_t_hi={:.2})",
            sh_up_lip * 1000.0, sh_lo_lip * 1000.0, sh_lo_t_hi * 1000.0
        );
        let _ = (&worst, drift_gt, drift_below_menton, drift_switched_host);
    }

    /// Sight v6 C2: verifies `0.00 mm` max seam gap between outer skin `m_roll` and `__specula_oral`
    /// `ring 0` across `SHOUT`, `AA`, `OO`, `SMILE`, `SNEER`, and `SMIRK`, plus zero duplicate
    /// vertex entries in any morph target.
    #[test]
    fn oral_cavity_seam_is_watertight_across_expressions() {
        use crate::recipe::{build, BuildParams};
        use crate::style::Style;
        let style = Style::parse(r##"{
            "style": "oral_seam",
            "materials": { "skin": { "color": "#bd8f73", "roughness": 0.92, "specular": 0.22 } }
        }"##).expect("style");
        let recipe = r##"{
            "recipe": 1,
            "name": "oral_seam_test",
            "lods": [],
            "rig": { "homo": { "sex": "male", "stature": 1.80, "build": 0.45, "expressions_full": true, "hands": true } },
            "parts": [{
                "name": "body",
                "material": "skin",
                "shape": {
                    "op": "homo_body", "sex": "male", "stature": 1.80, "build": 0.45,
                    "muscle": 0.72, "subdiv": 1, "head_detail": true,
                    "hands": true, "expressions_full": true
                }
            }]
        }"##;
        let model = build(recipe, &BuildParams::new(&style)).expect("build");
        let mesh = &model.lods[0];
        let lib = model.extras.blendshapes.as_ref().expect("blendshapes");
        let rig = model.rig.as_ref().expect("rig");
        let is_skin = skin_vertex_mask(mesh);

        // 1. Zero duplicate `vert` indices in any atomic or corrective target.
        for mt in &lib.atomic {
            let mut seen = BTreeMap::new();
            for d in &mt.deltas {
                assert!(seen.insert(d.vert, true).is_none(), "duplicate vert {} in atomic '{}'", d.vert, mt.name);
            }
        }
        for ct in &lib.correctives {
            let mut seen = BTreeMap::new();
            for d in &ct.deltas {
                assert!(seen.insert(d.vert, true).is_none(), "duplicate vert {} in corrective '{}'", d.vert, ct.name);
            }
        }

        // 2. Match every `__specula_oral` `ring 0` vertex to its coincident outer `m_roll` vertex.
        let mut oral_verts = Vec::new();
        for part in &mesh.parts {
            if !part.material.to_ascii_lowercase().contains("oral") { continue; }
            let s0 = part.first_index as usize;
            let e0 = (s0 + part.index_count as usize).min(mesh.indices.len());
            for &vi in &mesh.indices[s0..e0] {
                oral_verts.push(vi as usize);
            }
        }
        oral_verts.sort_unstable();
        oral_verts.dedup();
        let mut seam_pairs: Vec<(usize, usize)> = Vec::new();
        for &ov in &oral_verts {
            let po = mesh.positions[ov].map(f64::from);
            let mut best: Option<(usize, f64)> = None;
            for (sv, &ps_f) in mesh.positions.iter().enumerate() {
                if !is_skin[sv] { continue; }
                let ps = ps_f.map(f64::from);
                let d2 = (po[0] - ps[0]) * (po[0] - ps[0])
                    + (po[1] - ps[1]) * (po[1] - ps[1])
                    + (po[2] - ps[2]) * (po[2] - ps[2]);
                if d2 < 1e-10 && best.is_none_or(|(_, bd2)| d2 < bd2) {
                    best = Some((sv, d2));
                }
            }
            if let Some((sv, _)) = best {
                seam_pairs.push((ov, sv));
            }
        }
        assert!(seam_pairs.len() >= 16, "expected >= 16 oral ring 0 seam pairs, got {}", seam_pairs.len());

        // 3. Assert 0.00 mm max seam gap across SHOUT, AA, OO, SMILE, SNEER, SMIRK.
        type ExprCase<'a> = (&'a str, f64, &'a [(&'a str, f32)]);
        let expressions: [ExprCase<'_>; 6] = [
            ("SHOUT", 28.775, &[
                ("jawOpen", 1.0625), ("mouthUpperUpL", 1.0), ("mouthUpperUpR", 1.0),
                ("mouthLowerDownL", 1.50), ("mouthLowerDownR", 1.50),
                ("mouthStretchL", 0.95), ("mouthStretchR", 0.95),
            ]),
            ("AA", 19.31, &[
                ("jawOpen", 0.7646), ("mouthUpperUpL", 0.15), ("mouthUpperUpR", 0.15),
                ("mouthLowerDownL", 0.58), ("mouthLowerDownR", 0.58),
            ]),
            ("OO", super::super::elastic_face::VISEME_O_JAW_DEG, &[
                ("jawOpen", super::super::elastic_face::VISEME_O_JAW_OPEN as f32),
                ("jawForward", super::super::elastic_face::VISEME_O_JAW_FORWARD as f32),
                ("mouthFunnel", super::super::elastic_face::VISEME_O_FUNNEL as f32),
                ("mouthPucker", super::super::elastic_face::VISEME_O_PUCKER as f32),
            ]),
            ("SMILE", 3.5, &[
                ("mouthSmileL", 1.0), ("mouthSmileR", 1.0), ("cheekSquintL", 0.85), ("cheekSquintR", 0.85),
                ("jawOpen", 0.15),
            ]),
            ("SNEER", 4.0, &[
                ("noseSneerL", 0.95), ("noseSneerR", 0.95), ("mouthUpperUpL", 0.80), ("mouthUpperUpR", 0.80),
                ("mouthLowerDownL", 0.25), ("mouthLowerDownR", 0.25),
            ]),
            ("SMIRK", 2.0, &[
                ("mouthSmileL", 0.90), ("mouthDimpleL", 0.75), ("mouthUpperUpL", 0.35),
            ]),
        ];
        for (name, jaw_deg, weights) in expressions {
            let w: BTreeMap<String, f32> = weights.iter().map(|&(k, v)| (k.to_owned(), v)).collect();
            let mut pos = mesh.positions.clone();
            lib.eval_library_cpu(&w, &mut pos, None);
            super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, jaw_deg, &mut pos);
            let mut max_gap_mm = 0.0f64;
            for &(ov, sv) in &seam_pairs {
                let d = math3::sub(pos[ov], pos[sv]);
                let gap_mm = f64::from(math3::length(d)) * 1000.0;
                if gap_mm > max_gap_mm {
                    max_gap_mm = gap_mm;
                }
            }
            assert!(
                max_gap_mm < 1e-3,
                "{name}: oral ring 0 seam gap {max_gap_mm:.4} mm >= 0.001 mm"
            );
        }
    }

    /// Wave 3C: verifies anterior laryngeal throat (`|x| < 16 mm`) has zero sinusoidal
    /// `neckPlatysma` ripples while preserving clean oblique lateral SCM cords, and locks
    /// `elastic_face` TMJ + `Viseme::O` constants to exact specification values.
    #[test]
    fn anterior_platysma_damped_and_tmj_viseme_o_constants_match() {
        use super::super::elastic_face::{
            TMJ_GLIDE_Y, TMJ_GLIDE_Z, TMJ_PHASE1_DEG, TMJ_PHASE2_SLOPE, TMJ_REF_RAW_DEG,
            VISEME_O_FUNNEL, VISEME_O_JAW_DEG, VISEME_O_JAW_FORWARD, VISEME_O_JAW_OPEN,
            VISEME_O_PUCKER,
        };
        assert!((TMJ_PHASE1_DEG - 8.0).abs() < 1e-12);
        assert!((TMJ_PHASE2_SLOPE - 0.601).abs() < 1e-12);
        assert!((TMJ_REF_RAW_DEG - 28.8).abs() < 1e-12);
        assert!((TMJ_GLIDE_Y - (-0.0062)).abs() < 1e-12);
        assert!((TMJ_GLIDE_Z - 0.0105).abs() < 1e-12);
        assert!((VISEME_O_JAW_DEG - 9.985).abs() < 1e-12);
        assert!((VISEME_O_JAW_OPEN - 0.441).abs() < 1e-12);
        assert!((VISEME_O_JAW_FORWARD - 0.2125).abs() < 1e-12);
        assert!((VISEME_O_FUNNEL - 0.85).abs() < 1e-12);
        assert!((VISEME_O_PUCKER - 0.45).abs() < 1e-12);

        let model = build_ancient_spearman_body();
        let mesh = &model.lods[0];
        let lm = extract_head_landmarks(&model.extras.landmarks).expect("head landmarks");
        let lib = model.extras.blendshapes.as_ref().expect("blendshapes");
        let is_skin = skin_vertex_mask(mesh);
        let s = lm.face_scale.max(0.5);
        let gon = lm.points["head.jaw.gonion_l"];
        let pog = lm.points["head.chin.pogonion"];
        let menton_y = pog[1] - 0.012 * s;

        let mut w_plat = BTreeMap::new();
        w_plat.insert("neckPlatysmaL".into(), 1.0);
        w_plat.insert("neckPlatysmaR".into(), 1.0);
        let mut pos_p = mesh.positions.clone();
        lib.eval_library_cpu(&w_plat, &mut pos_p, None);

        let mut max_ant_out_mm = 0.0f64;
        let mut max_scm_out_mm = 0.0f64;
        let mut ant_seen = 0usize;
        let mut scm_seen = 0usize;
        for (vi, (&r, &p)) in mesh.positions.iter().zip(&pos_p).enumerate() {
            if !is_skin[vi] { continue; }
            let y = f64::from(r[1]);
            if y < lm.neck_bottom_y + 0.010 * s || y > menton_y - 0.006 * s { continue; }
            let n = mesh.normals.get(vi).copied().unwrap_or([0.0, 0.0, 1.0]);
            if n[2] < 0.10 { continue; }
            let ax = f64::from(r[0]).abs();
            let d = math3::sub(p, r);
            let out_mm = f64::from(math3::dot(d, n)).abs() * 1000.0;
            if ax < 0.0155 * s {
                ant_seen += 1;
                max_ant_out_mm = max_ant_out_mm.max(out_mm);
            } else if ax >= 0.022 * s && ax <= gon[0] * 0.95 {
                scm_seen += 1;
                max_scm_out_mm = max_scm_out_mm.max(out_mm);
            }
        }
        assert!(ant_seen >= 10 && scm_seen >= 10, "expected neck vertices (ant={ant_seen}, scm={scm_seen})");
        assert!(
            max_ant_out_mm <= 0.45,
            "anterior throat (|x| < 15.5 mm) must be free of platysma ripples (got {max_ant_out_mm:.3} mm)"
        );
        assert!(
            max_scm_out_mm >= 0.90,
            "oblique lateral SCM cords must stay active during shout (got {max_scm_out_mm:.3} mm)"
        );
    }

    /// Wave 3C CPU `D5` lower-lip annular buckling & aperture check mirroring live-Vulkan
    /// `audit_annular_normal_buckling` on the exact Spearman `500×480` `fov_y = 24°` portrait camera
    /// (`eye=[0, 1.675, 0.65] -> target=[0, 1.645, 0.04]`): catches lower-lip accordion Z-pleats
    /// deterministically on CPU in < 1 s before running live-Vulkan showcase verification!
    #[test]
    fn viseme_oo_lower_lip_annular_buckling_cpu_gate() {
        use super::super::elastic_face::{
            VISEME_O_FUNNEL, VISEME_O_JAW_DEG, VISEME_O_JAW_FORWARD, VISEME_O_JAW_OPEN,
            VISEME_O_PUCKER,
        };
        let style_json = r##"{
            "style": "test_oo_d5",
            "materials": {
                "skin_warrior": { "color": "#b3907c", "roughness": 0.92, "specular": 0.22 },
                "beard_dark": { "color": "#231711", "roughness": 0.76, "specular": 0.12 }
            }
        }"##;
        let recipe_json = r##"{
            "recipe": 1,
            "name": "oo_d5_diag",
            "lods": [],
            "rig": {
                "homo": {
                    "sex": "male", "stature": 1.80, "build": -0.10, "age": 20,
                    "traits": {
                        "shoulders": 0.90, "chest": 1.15, "waist": -1.35, "hips": -0.75,
                        "biceps": 1.15, "neck": 0.85, "thighs": 0.95, "calves": 0.95
                    },
                    "overrides": {
                        "torso_waist": 0.91, "torso_hips": 0.92,
                        "eye.spacing": 0.064, "eye.opening": 0.0288, "eye.height": 0.0104, "eye.tilt": 3.5,
                        "nose.length": 0.054, "nose.projection": 0.0160, "nose.breadth": 0.035, "nose.root": 0.014,
                        "mouth.breadth": 0.052, "mouth.red_upper": 0.0095, "mouth.red_lower": 0.0120,
                        "mouth.upper_protrusion": 0.0067, "mouth.lower_protrusion": 0.0030, "mouth.sulcus_depth": 0.0052,
                        "jaw.breadth": 0.114, "brow.ridge": 0.009, "brow.length": 0.0442, "cheek.prominence": 0.013,
                        "ear.length": 0.0642, "ear.tilt": 15.0, "ear.protrusion": 0.018, "iris_ratio": 0.475
                    },
                    "expressions_full": true, "hands": true
                }
            },
            "parts": [
                {
                    "name": "body", "material": "skin_warrior",
                    "shape": {
                        "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.10, "age": 20,
                        "traits": {
                            "shoulders": 0.90, "chest": 1.15, "waist": -1.35, "hips": -0.75,
                            "biceps": 1.15, "neck": 0.85, "thighs": 0.95, "calves": 0.95
                        },
                        "overrides": {
                            "torso_waist": 0.91, "torso_hips": 0.92,
                            "eye.spacing": 0.064, "eye.opening": 0.0288, "eye.height": 0.0104, "eye.tilt": 3.5,
                            "nose.length": 0.054, "nose.projection": 0.0160, "nose.breadth": 0.035, "nose.root": 0.014,
                            "mouth.breadth": 0.052, "mouth.red_upper": 0.0095, "mouth.red_lower": 0.0120,
                            "mouth.upper_protrusion": 0.0067, "mouth.lower_protrusion": 0.0030, "mouth.sulcus_depth": 0.0052,
                            "jaw.breadth": 0.114, "brow.ridge": 0.009, "brow.length": 0.0442, "cheek.prominence": 0.013,
                            "ear.length": 0.0642, "ear.tilt": 15.0, "ear.protrusion": 0.018, "iris_ratio": 0.475
                        },
                        "subdiv": 1, "head_detail": true, "muscle": 0.95, "stubble": 0.72,
                        "expressions_full": true, "hands": true,
                        "surface_tier": "atlas", "atlas_size": 256
                    }
                },
                {
                    "name": "beard", "material": "beard_dark",
                    "shape": { "op": "pilus", "host": "body", "style": "full_beard", "cards": true, "length": 0.044, "curl": "III", "density": 1.35, "volume": 1.02, "lod": 0, "seed": 43 }
                }
            ]
        }"##;
        let style = Style::parse(style_json).expect("style");
        let model = build(recipe_json, &BuildParams::new(&style)).expect("build");
        let mesh = &model.lods[0];
        let rig = model.rig.as_ref().expect("rig");
        let lib = model.extras.blendshapes.as_ref().expect("blendshapes");
        let mut w_oo = BTreeMap::new();
        w_oo.insert("jawOpen".into(), VISEME_O_JAW_OPEN as f32);
        w_oo.insert("jawForward".into(), VISEME_O_JAW_FORWARD as f32);
        w_oo.insert("mouthFunnel".into(), VISEME_O_FUNNEL as f32);
        w_oo.insert("mouthPucker".into(), VISEME_O_PUCKER as f32);
        let mut pos = mesh.positions.clone();
        let mut nrms = mesh.normals.clone();
        lib.eval_library_cpu(&w_oo, &mut pos, Some(&mut nrms));
        super::super::elastic_face::apply_jaw_skin_to_positions(mesh, rig, VISEME_O_JAW_DEG, &mut pos);
        super::super::elastic_face::apply_jaw_skin_to_normals(mesh, rig, VISEME_O_JAW_DEG, &mut nrms);

        // Exact live-Vulkan `v5_viseme_oo` portrait camera (`384×384`, `fov_y = 24°`).
        let (w, h) = (384usize, 384usize);
        let eye = [0.0f64, 1.675, 0.65];
        let tgt = [0.0f64, 1.645, 0.04];
        let fwd = {
            let d = [tgt[0] - eye[0], tgt[1] - eye[1], tgt[2] - eye[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            [d[0] / l, d[1] / l, d[2] / l]
        };
        let cam_r = {
            let c = [fwd[1] * 0.0 - fwd[2] * 1.0, fwd[2] * 0.0 - fwd[0] * 0.0, fwd[0] * 1.0 - fwd[1] * 0.0];
            let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            [c[0] / l, c[1] / l, c[2] / l]
        };
        let cam_u = [
            cam_r[1] * fwd[2] - cam_r[2] * fwd[1],
            cam_r[2] * fwd[0] - cam_r[0] * fwd[2],
            cam_r[0] * fwd[1] - cam_r[1] * fwd[0],
        ];
        let fy = (h as f64 * 0.5) / dmath::tan_f64(12.0 * core::f64::consts::PI / 180.0);
        let proj = |p: [f32; 3]| -> Option<[f64; 3]> {
            let d = [f64::from(p[0]) - eye[0], f64::from(p[1]) - eye[1], f64::from(p[2]) - eye[2]];
            let z = d[0] * fwd[0] + d[1] * fwd[1] + d[2] * fwd[2];
            if z <= 0.05 { return None; }
            let x = (d[0] * cam_r[0] + d[1] * cam_r[1] + d[2] * cam_r[2]) * (fy / z) + w as f64 * 0.5;
            let y = -(d[0] * cam_u[0] + d[1] * cam_u[1] + d[2] * cam_u[2]) * (fy / z) + h as f64 * 0.5;
            Some([x, y, z])
        };

        // Classify each triangle: 1 = skin, 2 = oral/tongue, 3 = teeth, 4 = beard/hair.
        let mut tri_cls = vec![0u8; mesh.indices.len() / 3];
        for part in &mesh.parts {
            let mat = part.material.to_ascii_lowercase();
            let c = if mat == "__specula_teeth" || mat.contains("teeth") {
                3u8
            } else if mat == "__specula_oral" || mat == "__specula_mouth_tongue" || mat.contains("oral") || mat.contains("tongue") {
                2u8
            } else if mat.contains("skin") {
                1u8
            } else if mat.contains("beard") || mat.contains("__pilus_") {
                4u8
            } else {
                0u8
            };
            if c == 0 { continue; }
            let t0 = (part.first_index / 3) as usize;
            let t1 = ((part.first_index + part.index_count) / 3) as usize;
            for ti in t0..t1.min(tri_cls.len()) { tri_cls[ti] = c; }
        }

        // Rasterize lower-face + cheek ROI (`x ∈ [72..312]`, `y ∈ [180..332]`) with flat geometric normals.
        let (rx0, ry0, rw, rh) = (72usize, 180usize, 240usize, 152usize);
        let mut zbuf = vec![f64::INFINITY; rw * rh];
        let mut cbuf = vec![0u8; rw * rh];
        let mut nbuf = vec![[0.0f64; 3]; rw * rh];
        let mut tbuf = vec![usize::MAX; rw * rh];
        let mut zbuf_nb = vec![f64::INFINITY; rw * rh];
        let mut cbuf_nb = vec![0u8; rw * rh];
        let mut nbuf_nb = vec![[0.0f64; 3]; rw * rh];
        let mut tbuf_nb = vec![usize::MAX; rw * rh];
        let tris = mesh.indices.as_chunks::<3>().0;
        for (ti, &t) in tris.iter().enumerate() {
            let cls = tri_cls[ti];
            if cls == 0 { continue; }
            let (v0, v1, v2) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let (p0, p1, p2) = (pos[v0], pos[v1], pos[v2]);
            let (vn0, vn1, vn2) = (
                nrms[v0].map(f64::from),
                nrms[v1].map(f64::from),
                nrms[v2].map(f64::from),
            );
            let (Some(s0), Some(s1), Some(s2)) = (proj(p0), proj(p1), proj(p2)) else { continue };
            let min_x = s0[0].min(s1[0]).min(s2[0]);
            let max_x = s0[0].max(s1[0]).max(s2[0]);
            let min_y = s0[1].min(s1[1]).min(s2[1]);
            let max_y = s0[1].max(s1[1]).max(s2[1]);
            if max_x < rx0 as f64 || min_x >= (rx0 + rw) as f64 || max_y < ry0 as f64 || min_y >= (ry0 + rh) as f64 { continue; }
            let e1 = [f64::from(p1[0] - p0[0]), f64::from(p1[1] - p0[1]), f64::from(p1[2] - p0[2])];
            let e2 = [f64::from(p2[0] - p0[0]), f64::from(p2[1] - p0[1]), f64::from(p2[2] - p0[2])];
            let gn = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let gl = (gn[0] * gn[0] + gn[1] * gn[1] + gn[2] * gn[2]).sqrt();
            if gl < 1e-12 { continue; }
            let fn_geo = [gn[0] / gl, gn[1] / gl, gn[2] / gl];
            // Match `specula-gpu` Vulkan forward pipeline (`VK_CULL_MODE_NONE` in `pipelines.rs`).
            let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
            if area.abs() < 1e-6 { continue; }
            let inv_a = 1.0 / area;
            let ix0 = (dmath::floor_f64(min_x) as isize).max(rx0 as isize) as usize;
            let ix1 = (dmath::ceil_f64(max_x) as isize).min((rx0 + rw - 1) as isize) as usize;
            let iy0 = (dmath::floor_f64(min_y) as isize).max(ry0 as isize) as usize;
            let iy1 = (dmath::ceil_f64(max_y) as isize).min((ry0 + rh - 1) as isize) as usize;
            for py in iy0..=iy1 {
                let fy_p = py as f64 + 0.5;
                for px in ix0..=ix1 {
                    let fx_p = px as f64 + 0.5;
                    let w0 = ((s1[0] - fx_p) * (s2[1] - fy_p) - (s1[1] - fy_p) * (s2[0] - fx_p)) * inv_a;
                    let w1 = ((s2[0] - fx_p) * (s0[1] - fy_p) - (s2[1] - fy_p) * (s0[0] - fx_p)) * inv_a;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 { continue; }
                    let inv_z = w0 / s0[2] + w1 / s1[2] + w2 / s2[2];
                    let z = 1.0 / inv_z;
                    let idx = (py - ry0) * rw + (px - rx0);
                    if z < zbuf[idx] || (cls != 4 && z < zbuf_nb[idx]) {
                        let nx = w0 * vn0[0] + w1 * vn1[0] + w2 * vn2[0];
                        let ny = w0 * vn0[1] + w1 * vn1[1] + w2 * vn2[1];
                        let nz = w0 * vn0[2] + w1 * vn1[2] + w2 * vn2[2];
                        let nl = (nx * nx + ny * ny + nz * nz).sqrt();
                        let n = if nl > 1e-12 { [nx / nl, ny / nl, nz / nl] } else { fn_geo };
                        if z < zbuf[idx] {
                            zbuf[idx] = z;
                            cbuf[idx] = cls;
                            nbuf[idx] = n;
                            tbuf[idx] = ti;
                        }
                        if cls != 4 && z < zbuf_nb[idx] {
                            zbuf_nb[idx] = z;
                            cbuf_nb[idx] = cls;
                            nbuf_nb[idx] = n;
                            tbuf_nb[idx] = ti;
                        }
                    }
                }
            }
        }

        // Oral cavity bbox + teeth count + elliptical annulus 72-bin `dot(N_geo, t_world)` (erode beard 4 px).
        let (mut ox0, mut oy0, mut ox1, mut oy1, mut teeth_px, mut oral_px) = (rw, rh, 0usize, 0usize, 0u32, 0u32);
        let mut masked = vec![false; rw * rh];
        for ly in 0..rh {
            for lx in 0..rw {
                let c = cbuf[ly * rw + lx];
                if c == 3 { teeth_px += 1; }
                if c == 2 || c == 3 {
                    oral_px += 1;
                    ox0 = ox0.min(lx); oy0 = oy0.min(ly);
                    ox1 = ox1.max(lx); oy1 = oy1.max(ly);
                }
                if c == 4 {
                    for dy in -4isize..=4 {
                        for dx in -4isize..=4 {
                            if dx * dx + dy * dy > 16 { continue; }
                            let (nx, ny) = (lx as isize + dx, ly as isize + dy);
                            if nx >= 0 && ny >= 0 && (nx as usize) < rw && (ny as usize) < rh {
                                masked[ny as usize * rw + nx as usize] = true;
                            }
                        }
                    }
                }
            }
        }
        assert!(oral_px >= 40 && ox1 > ox0 && oy1 > oy0, "expected visible oral aperture (oral_px={oral_px})");
        let aspect = (ox1 - ox0 + 1) as f64 / (oy1 - oy0 + 1) as f64;
        let (cx, cy, rx, ry) = (
            ox0 as f64 + (ox1 - ox0 + 1) as f64 * 0.5,
            oy0 as f64 + (oy1 - oy0 + 1) as f64 * 0.5,
            ((ox1 - ox0 + 1) as f64 * 0.5).max(1.0),
            ((oy1 - oy0 + 1) as f64 * 0.5).max(1.0),
        );
        const NBINS: usize = 72;
        let (mut bsum, mut bcnt) = ([0.0f64; NBINS], [0u32; NBINS]);
        let mut b_worst: [(f64, usize, usize, usize); NBINS] = [(0.0, usize::MAX, 0, 0); NBINS];
        for ly in 0..rh {
            for lx in 0..rw {
                let idx = ly * rw + lx;
                if masked[idx] || cbuf[idx] != 1 { continue; }
                let (dx, dy) = (lx as f64 + 0.5 - cx, ly as f64 + 0.5 - cy);
                let e = ((dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)).sqrt();
                if e <= 1e-6 { continue; }
                let d_px = (dx * dx + dy * dy).sqrt() * (1.0 - 1.0 / e);
                if !(4.0..=14.0).contains(&d_px) { continue; }
                let mut ang = dmath::atan2_f64(dy, dx);
                if ang < 0.0 { ang += 2.0 * core::f64::consts::PI; }
                let b = (dmath::floor_f64(ang / (2.0 * core::f64::consts::PI) * NBINS as f64) as usize) % NBINS;
                let (sa, ca) = dmath::sin_cos_f64(ang);
                let tw = [
                    cam_r[0] * -sa + cam_u[0] * -ca,
                    cam_r[1] * -sa + cam_u[1] * -ca,
                    cam_r[2] * -sa + cam_u[2] * -ca,
                ];
                let n = nbuf[idx];
                // Match live Vulkan 8-bit RGBA8 `geo_normals` AOV quantization (`(u8 / 255) * 2 - 1`).
                let q8 = |v: f64| -> f64 {
                    let b = dmath::round_f64(((v * 0.5 + 0.5).clamp(0.0, 1.0)) * 255.0);
                    (b / 255.0) * 2.0 - 1.0
                };
                let nq_raw = [q8(n[0]), q8(n[1]), q8(n[2])];
                let nql = (nq_raw[0] * nq_raw[0] + nq_raw[1] * nq_raw[1] + nq_raw[2] * nq_raw[2]).sqrt().max(1e-6);
                let nq = [nq_raw[0] / nql, nq_raw[1] / nql, nq_raw[2] / nql];
                let d_nt = nq[0] * tw[0] + nq[1] * tw[1] + nq[2] * tw[2];
                bsum[b] += d_nt;
                bcnt[b] += 1;
                if d_nt.abs() > b_worst[b].0.abs() {
                    b_worst[b] = (d_nt, tbuf[idx], rx0 + lx, ry0 + ly);
                }
            }
        }
        // Also evaluate unmasked skin-only 38-bin lower arc (matching alpha-cutout mustache/beard
        // exposure in live Vulkan `d5_viseme_oo_v7`, where `valid_bins ≈ 38`!).
        let (mut usum, mut ucnt) = ([0.0f64; NBINS], [0u32; NBINS]);
        for ly in 0..rh {
            for lx in 0..rw {
                let idx = ly * rw + lx;
                if cbuf[idx] != 1 { continue; }
                let (dx, dy) = (lx as f64 + 0.5 - cx, ly as f64 + 0.5 - cy);
                let e = ((dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)).sqrt();
                if e <= 1e-6 { continue; }
                let d_px = (dx * dx + dy * dy).sqrt() * (1.0 - 1.0 / e);
                if !(4.0..=14.0).contains(&d_px) { continue; }
                let mut ang = dmath::atan2_f64(dy, dx);
                if ang < 0.0 { ang += 2.0 * core::f64::consts::PI; }
                let b = (dmath::floor_f64(ang / (2.0 * core::f64::consts::PI) * NBINS as f64) as usize) % NBINS;
                let (sa, ca) = dmath::sin_cos_f64(ang);
                let tw = [
                    cam_r[0] * -sa + cam_u[0] * -ca,
                    cam_r[1] * -sa + cam_u[1] * -ca,
                    cam_r[2] * -sa + cam_u[2] * -ca,
                ];
                let n = nbuf[idx];
                let q8 = |v: f64| -> f64 {
                    let bv = dmath::round_f64(((v * 0.5 + 0.5).clamp(0.0, 1.0)) * 255.0);
                    (bv / 255.0) * 2.0 - 1.0
                };
                let nq_raw = [q8(n[0]), q8(n[1]), q8(n[2])];
                let nql = (nq_raw[0] * nq_raw[0] + nq_raw[1] * nq_raw[1] + nq_raw[2] * nq_raw[2]).sqrt().max(1e-6);
                let nq = [nq_raw[0] / nql, nq_raw[1] / nql, nq_raw[2] / nql];
                usum[b] += nq[0] * tw[0] + nq[1] * tw[1] + nq[2] * tw[2];
                ucnt[b] += 1;
            }
        }
        let uvals: Vec<f64> = (0..NBINS).map(|b| if ucnt[b] > 0 { usum[b] / f64::from(ucnt[b]) } else { 0.0 }).collect();
        // Evaluate contiguous unmasked arcs matching live-Vulkan `audit_annular_normal_buckling`!
        let vals: Vec<f64> = (0..NBINS).map(|b| if bcnt[b] > 0 { bsum[b] / f64::from(bcnt[b]) } else { 0.0 }).collect();
        let mut skin_eroded = vec![false; rw * rh];
        for ly in 0..rh {
            for lx in 0..rw {
                if cbuf[ly * rw + lx] != 1 { continue; }
                let mut ok = true;
                'er: for dy in -4isize..=4 {
                    for dx in -4isize..=4 {
                        if dx * dx + dy * dy > 16 { continue; }
                        let (nx, ny) = (lx as isize + dx, ly as isize + dy);
                        if nx < 0 || ny < 0 || (nx as usize) >= rw || (ny as usize) >= rh || cbuf[ny as usize * rw + nx as usize] != 1 {
                            ok = false;
                            break 'er;
                        }
                    }
                }
                skin_eroded[ly * rw + lx] = ok;
            }
        }
        let (mut cheek_max_deg, mut cmx, mut cmy) = (0.0f64, 0usize, 0usize);
        let c_lx1 = (rx0 + ox0).saturating_sub(28);
        let c_rx0 = rx0 + ox1 + 28;
        for ly in 2..(rh - 2) {
            for lx in 2..(rw - 2) {
                let gx = rx0 + lx;
                let gy = ry0 + ly;
                if !(208..=265).contains(&gy) || (gx >= c_lx1 && gx <= c_rx0) { continue; }
                let idx = ly * rw + lx;
                if !skin_eroded[idx] { continue; }
                let n0 = nbuf[idx];
                for &(dx, dy) in &[(1isize, 0isize), (0, 1)] {
                    let nidx = ((ly as isize + dy) as usize) * rw + (lx as isize + dx) as usize;
                    if !skin_eroded[nidx] { continue; }
                    let n1 = nbuf[nidx];
                    let d = (n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2]).clamp(-1.0, 1.0);
                    let ang_deg = dmath::acos_f64(d) * 180.0 / core::f64::consts::PI;
                    if ang_deg > cheek_max_deg { cheek_max_deg = ang_deg; cmx = gx; cmy = gy; }
                }
            }
        }
        let eval_arc_on = |vsrc: &[f64], arc: &[usize]| -> (f64, usize, f64, f64, f64) {
            let (mut mj, mut mjb, mut d2_out, mut hf_out, mut pk_out) = (0.0f64, 0usize, 0.0f64, 0.0f64, 0.0f64);
            for i in 0..arc.len().saturating_sub(1) {
                let j = (vsrc[arc[i + 1]] - vsrc[arc[i]]).abs();
                if j > mj { mj = j; mjb = arc[i + 1]; }
            }
            let m = arc.len();
            if m >= 8 {
                let av: Vec<f64> = arc.iter().map(|&b| vsrc[b]).collect();
                let mut d2s = 0.0;
                for i in 1..(m - 1) { let d2 = av[i + 1] - 2.0 * av[i] + av[i - 1]; d2s += d2 * d2; }
                d2_out = d2s / (m - 2) as f64;
                let xm = 0.5 * (m - 1) as f64;
                let ym = av.iter().sum::<f64>() / m as f64;
                let (mut sxx, mut sxy) = (0.0, 0.0);
                for (i, &y) in av.iter().enumerate() { let dx = i as f64 - xm; sxx += dx * dx; sxy += dx * (y - ym); }
                let sl = if sxx > 1e-12 { sxy / sxx } else { 0.0 };
                let mut pk = 0.0f64;
                let det: Vec<f64> = av.iter().enumerate().map(|(i, &y)| { let r = (y - ym) - sl * (i as f64 - xm); pk = pk.max(r.abs()); r }).collect();
                pk_out = pk;
                if pk > 0.04 {
                    let denom = (m - 1) as f64;
                    let win: Vec<f64> = det.iter().enumerate().map(|(i, &r)| r * 0.5 * (1.0 - dmath::cos_f64(2.0 * core::f64::consts::PI * i as f64 / denom))).collect();
                    let m_min = (dmath::ceil_f64(5.0 * m as f64 / NBINS as f64) as usize).max(2);
                    let (mut tot, mut hf) = (0.0, 0.0);
                    for k in 1..=(m / 2) {
                        let (mut re, mut im, freq) = (0.0, 0.0, 2.0 * core::f64::consts::PI * k as f64 / m as f64);
                        for (i, &wv) in win.iter().enumerate() {
                            let (sn, cs) = dmath::sin_cos_f64(freq * i as f64);
                            re += wv * cs; im -= wv * sn;
                        }
                        let e = re * re + im * im; tot += e; if k >= m_min { hf += e; }
                    }
                    if tot > 1e-12 { hf_out = (hf / tot).clamp(0.0, 1.0); }
                }
            }
            (mj, mjb, hf_out, d2_out, pk_out)
        };
        // Extract longest contiguous unmasked arc (matching `audit_annular_normal_buckling`!).
        let mut best_arc: Vec<usize> = Vec::new();
        let mut cur_arc: Vec<usize> = Vec::new();
        for (b, &cnt) in bcnt.iter().enumerate() {
            if cnt > 0 {
                cur_arc.push(b);
            } else {
                if cur_arc.len() > best_arc.len() { best_arc = cur_arc.clone(); }
                cur_arc.clear();
            }
        }
        if cur_arc.len() > best_arc.len() { best_arc = cur_arc; }
        let (max_jump, max_jump_bin, best_hf, best_d2, best_pk) = eval_arc_on(&vals, &best_arc);
        // Also audit the full 38-bin lower arc `[71, 0..=36]` on unmasked skin (`uvals`) so
        // alpha-cutout mustache/corner exposure in live Vulkan is verified on CPU!
        let mut arc38: Vec<usize> = Vec::new();
        let mut cur38: Vec<usize> = Vec::new();
        for &b in &[71usize, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36] {
            if ucnt[b] > 0 { cur38.push(b); } else { if cur38.len() > arc38.len() { arc38 = cur38.clone(); } cur38.clear(); }
        }
        if cur38.len() > arc38.len() { arc38 = cur38; }
        let (u_mj, u_mjb, u_hf, u_d2, u_pk) = eval_arc_on(&uvals, &arc38);
        let lo_vals: Vec<String> = arc38.iter().map(|&b| format!("{b}:{:+.3}", uvals[b])).collect();
        let mut diag = String::new();
        for &db in &[10usize, 12, 17, 18, 24, 27] {
            let (dv, ti, gx, gy) = b_worst[db];
            if ti < tris.len() {
                let t = tris[ti];
                let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("?");
                let p0 = pos[t[0] as usize];
                diag.push_str(&format!(" b{db}:dv={dv:+.2}@({gx},{gy})t{ti}[{lp}]({:.1},{:.1},{:.1})", p0[0]*1000.0, p0[1]*1000.0, p0[2]*1000.0));
            }
        }
        // Also evaluate skin-only 72-bin ring (no opaque beard cards, matching alpha-cutout
        // mustache/beard transparency in live Vulkan `d5_viseme_oo_v7`, where `valid_bins ≈ 65`!).
        let (mut ssum, mut scnt) = ([0.0f64; NBINS], [0u32; NBINS]);
        let mut s_worst: [(f64, usize, usize, usize); NBINS] = [(0.0, usize::MAX, 0, 0); NBINS];
        for ly in 0..rh {
            for lx in 0..rw {
                let idx = ly * rw + lx;
                if cbuf_nb[idx] != 1 { continue; }
                let (dx, dy) = (lx as f64 + 0.5 - cx, ly as f64 + 0.5 - cy);
                let e = ((dx / rx) * (dx / rx) + (dy / ry) * (dy / ry)).sqrt();
                if e <= 1e-6 { continue; }
                let d_px = (dx * dx + dy * dy).sqrt() * (1.0 - 1.0 / e);
                if !(4.0..=14.0).contains(&d_px) { continue; }
                let mut ang = dmath::atan2_f64(dy, dx);
                if ang < 0.0 { ang += 2.0 * core::f64::consts::PI; }
                let b = (dmath::floor_f64(ang / (2.0 * core::f64::consts::PI) * NBINS as f64) as usize) % NBINS;
                let (sa, ca) = dmath::sin_cos_f64(ang);
                let tw = [
                    cam_r[0] * -sa + cam_u[0] * -ca,
                    cam_r[1] * -sa + cam_u[1] * -ca,
                    cam_r[2] * -sa + cam_u[2] * -ca,
                ];
                let n = nbuf_nb[idx];
                let q8 = |v: f64| -> f64 {
                    let bv = dmath::round_f64(((v * 0.5 + 0.5).clamp(0.0, 1.0)) * 255.0);
                    (bv / 255.0) * 2.0 - 1.0
                };
                let nq_raw = [q8(n[0]), q8(n[1]), q8(n[2])];
                let nql = (nq_raw[0] * nq_raw[0] + nq_raw[1] * nq_raw[1] + nq_raw[2] * nq_raw[2]).sqrt().max(1e-6);
                let nq = [nq_raw[0] / nql, nq_raw[1] / nql, nq_raw[2] / nql];
                let d_nt = nq[0] * tw[0] + nq[1] * tw[1] + nq[2] * tw[2];
                ssum[b] += d_nt;
                scnt[b] += 1;
                if d_nt.abs() > s_worst[b].0.abs() {
                    s_worst[b] = (d_nt, tbuf_nb[idx], rx0 + lx, ry0 + ly);
                }
            }
        }
        let svals: Vec<f64> = (0..NBINS).map(|b| if scnt[b] > 0 { ssum[b] / f64::from(scnt[b]) } else { 0.0 }).collect();
        let up_arc: Vec<usize> = (37..=70).filter(|&b| scnt[b] > 0).collect();
        let (up_mj, up_mjb, up_hf, up_d2, up_pk) = eval_arc_on(&svals, &up_arc);
        let up_vals: Vec<String> = up_arc.iter().map(|&b| format!("{b}:{:+.3}", svals[b])).collect();
        let mut up_diag = String::new();
        for &db in &[38usize, 44, 50, 53, 54, 58, 64, 69] {
            let (dv, ti, gx, gy) = s_worst[db];
            if ti < tris.len() {
                let t = tris[ti];
                let lp = mesh.tri_loops.get(ti).and_then(|o| o.as_deref()).unwrap_or("?");
                let p0 = pos[t[0] as usize];
                let r0 = mesh.positions[t[0] as usize];
                up_diag.push_str(&format!(
                    " b{db}:dv={dv:+.2}@({gx},{gy})t{ti}[{lp}]p({:.1},{:.1},{:.1})r({:.1},{:.1},{:.1})",
                    p0[0] * 1000.0, p0[1] * 1000.0, p0[2] * 1000.0,
                    r0[0] * 1000.0, r0[1] * 1000.0, r0[2] * 1000.0,
                ));
            }
        }
        let mut nb_oral_px = 0u32;
        for &c in &cbuf_nb { if c == 2 || c == 3 { nb_oral_px += 1; } }
        // Exact Euclidean midpoint-contour circularity (`4π·A/P² >= 0.66`) matching `audit_aperture_circularity`!
        let mut ap_mask = vec![false; rw * rh];
        for i in 0..(rw * rh) {
            if cbuf[i] == 2 || cbuf[i] == 3 { ap_mask[i] = true; }
        }
        let mut ap_vis = vec![false; rw * rh];
        let mut primary_ap: Vec<usize> = Vec::new();
        for start in 0..(rw * rh) {
            if !ap_mask[start] || ap_vis[start] { continue; }
            let mut comp = Vec::new();
            let mut q = vec![start];
            ap_vis[start] = true;
            while let Some(u) = q.pop() {
                comp.push(u);
                let (ux, uy) = (u % rw, u / rw);
                for (nx, ny) in [
                    (ux.wrapping_sub(1), uy), (ux + 1, uy),
                    (ux, uy.wrapping_sub(1)), (ux, uy + 1),
                ] {
                    if nx < rw && ny < rh {
                        let v = ny * rw + nx;
                        if ap_mask[v] && !ap_vis[v] { ap_vis[v] = true; q.push(v); }
                    }
                }
            }
            if comp.len() > primary_ap.len() { primary_ap = comp; }
        }
        let mut pmask = vec![false; rw * rh];
        for &u in &primary_ap { pmask[u] = true; }
        let is_p = |x: isize, y: isize| x >= 0 && y >= 0 && (x as usize) < rw && (y as usize) < rh && pmask[y as usize * rw + x as usize];
        let mut ne_ap: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
        for y in 0..rh {
            for x in 0..rw {
                if !pmask[y * rw + x] { continue; }
                let (xi, yi) = (x as isize, y as isize);
                if !is_p(xi, yi - 1) { ne_ap.entry((x + 1, y)).or_default().push((x, y)); }
                if !is_p(xi - 1, yi) { ne_ap.entry((x, y)).or_default().push((x, y + 1)); }
                if !is_p(xi, yi + 1) { ne_ap.entry((x, y + 1)).or_default().push((x + 1, y + 1)); }
                if !is_p(xi + 1, yi) { ne_ap.entry((x + 1, y + 1)).or_default().push((x + 1, y)); }
            }
        }
        let mut ap_circ = 0.0f64;
        if let Some(&st) = ne_ap.keys().next() {
            let mut used_e = std::collections::BTreeSet::new();
            let mut best_area = 0.0f64;
            let keys: Vec<_> = ne_ap.keys().copied().collect();
            let _ = st;
            for k in keys {
                while let Some(nx) = ne_ap.get(&k).and_then(|v| v.iter().copied().find(|&w| !used_e.contains(&(k, w)))) {
                    let (mut lp, mut prev, mut cur) = (vec![k], k, nx);
                    used_e.insert((k, nx));
                    while cur != k {
                        lp.push(cur);
                        let Some(cands) = ne_ap.get(&cur) else { break };
                        let (dx, dy) = (cur.0 as isize - prev.0 as isize, cur.1 as isize - prev.1 as isize);
                        let Some(w) = cands.iter().copied().filter(|&w| !used_e.contains(&(cur, w))).min_by_key(|&w| {
                            let d = (w.0 as isize - cur.0 as isize, w.1 as isize - cur.1 as isize);
                            if d == (-dy, dx) { 0u8 } else if d == (dx, dy) { 1 } else { 2 }
                        }) else { break };
                        used_e.insert((cur, w));
                        prev = cur;
                        cur = w;
                    }
                    if lp.len() >= 4 {
                        let sm: Vec<[f64; 2]> = (0..lp.len()).map(|i| {
                            let (a, b) = (lp[i], lp[(i + 1) % lp.len()]);
                            [0.5 * (a.0 + b.0) as f64, 0.5 * (a.1 + b.1) as f64]
                        }).collect();
                        let a_p = 0.5 * (0..sm.len()).map(|i| {
                            let (p, q) = (sm[i], sm[(i + 1) % sm.len()]);
                            p[0] * q[1] - q[0] * p[1]
                        }).sum::<f64>().abs();
                        if a_p > best_area {
                            best_area = a_p;
                            let perim: f64 = (0..sm.len()).map(|i| {
                                let (p, q) = (sm[i], sm[(i + 1) % sm.len()]);
                                ((q[0] - p[0]) * (q[0] - p[0]) + (q[1] - p[1]) * (q[1] - p[1])).sqrt()
                            }).sum();
                            let area = (primary_ap.len() as f64).min(a_p);
                            if perim > 1e-6 { ap_circ = (4.0 * core::f64::consts::PI * area) / (perim * perim); }
                        }
                    }
                }
            }
        }
        let mut ap_ascii = String::new();
        for y in oy0..=oy1 {
            for x in ox0..=ox1 {
                ap_ascii.push(if pmask[y * rw + x] { '#' } else { '.' });
            }
            ap_ascii.push('/');
        }
        assert!(
            teeth_px == 0 && best_arc.len() >= 12 && max_jump <= 0.25 && best_hf <= 0.30 && best_d2 <= 0.0030
                && u_mj <= 0.25 && u_hf <= 0.30 && u_d2 <= 0.0030
                && up_mj <= 0.25 && up_hf <= 0.30 && up_d2 <= 0.0030
                && (0.68..=1.38).contains(&aspect) && ap_circ >= 0.66,
            "CPU D5 viseme_oo n_raw (384x384 ANCIENT_SPEARMAN, arc={}/u_arc={}/up_arc={}) failed: teeth_px={teeth_px} oral_px={oral_px} nb_oral_px={nb_oral_px} box={}x{} aspect={aspect:.3} circ={ap_circ:.4} ap={ap_ascii} cheek_max_deg={cheek_max_deg:.2}@({cmx},{cmy}) masked(mj={max_jump:.4}@b{max_jump_bin} hf={best_hf:.4} d2={best_d2:.5} pk={best_pk:.4}) unmasked38(mj={u_mj:.4}@b{u_mjb} hf={u_hf:.4} d2={u_d2:.5} pk={u_pk:.4}) upper34(mj={up_mj:.4}@b{up_mjb} hf={up_hf:.4} d2={up_d2:.5} pk={up_pk:.4}) ubins=[{}] upbins=[{}]{diag}{up_diag}",
            best_arc.len(), arc38.len(), up_arc.len(), ox1 - ox0 + 1, oy1 - oy0 + 1, lo_vals.join(" "), up_vals.join(" ")
        );
    }

    #[test]
    fn stage4a_4b_split_is_bit_identical_to_monolithic_full_mesh() {
        let style_json = r##"{
            "style": "split_parity",
            "materials": {
                "skin_warrior": { "color": "#b3907c", "roughness": 0.92, "specular": 0.22 },
                "hair_dark":    { "color": "#261c16", "roughness": 0.42, "specular": 0.25 },
                "beard_dark":   { "color": "#241a14", "roughness": 0.46, "specular": 0.22 },
                "cloth_tunic":  { "color": "#554438", "roughness": 0.86, "specular": 0.12 }
            }
        }"##;
        // Put hair & tunic BEFORE body so `body_vertex_offset > 0` is exercised as well!
        let recipe_json = r#"{
            "recipe": 1, "name": "split_parity_hero", "lods": [],
            "rig": { "homo": { "sex": "male", "stature": 1.80, "build": -0.15, "age": 22, "expressions_full": true, "hands": true } },
            "parts": [
                { "name": "hair",   "material": "hair_dark",    "shape": { "op": "pilus", "host": "body", "style": "short_crop", "cards": true, "length": 0.055, "curl": "II", "density": 0.80, "volume": 1.02, "lod": 0, "seed": 41 } },
                { "name": "belt",   "material": "cloth_tunic",  "shape": { "op": "garment", "preset": "belt", "host": "body", "ease_m": 0.012, "color": "cloth_tunic" } },
                { "name": "body",   "material": "skin_warrior", "shape": { "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.15, "age": 22, "subdiv": 0, "head_detail": true, "muscle": 0.85, "stubble": 0.72, "expressions_full": true, "hands": true, "surface_tier": "atlas", "atlas_size": 256 } },
                { "name": "brows",  "material": "hair_dark",    "shape": { "op": "pilus", "host": "body", "style": "brows", "cards": true, "density": 0.85, "volume": 0.92, "lod": 0, "seed": 47 } },
                { "name": "lashes", "material": "hair_dark",    "shape": { "op": "pilus", "host": "body", "style": "lashes", "lod": 0, "seed": 53 } },
                { "name": "beard",  "material": "beard_dark",   "shape": { "op": "pilus", "host": "body", "style": "full_beard", "cards": true, "length": 0.044, "curl": "III", "density": 0.80, "volume": 1.00, "lod": 0, "seed": 43 } }
            ]
        }"#;
        let style = Style::parse(style_json).expect("style");
        let rec = crate::Recipe::parse(recipe_json, &style).expect("parse");
        let model = crate::build_recipe_uncached(&rec, &BuildParams { geometry_only: true, ..BuildParams::new(&style) }).expect("build");
        let body_corpus = specula_corpus::Body::with_build(
            specula_corpus::Sex::Male,
            f64::from(1.80_f32),
            f64::from(-0.15_f32),
        )
        .expect("corpus")
        .with_age(f64::from(22.0_f32))
        .expect("age");
        let man = crate::homo::Homo::new(&body_corpus, &crate::homo::SHAPING);
        let built_body = crate::homo::forma::build_styled(
            &man,
            0,
            &crate::homo::forma::BodyStyleOverrides {
                head_detail: true,
                muscle: f64::from(0.85_f32),
                expressions_full: true,
                hands: true,
                ..Default::default()
            },
        )
        .expect("built_body");
        let attach_bindings = sync_facial_attachment_skin_weights(
            &mut model.lods[0].clone(),
            &model.extras.landmarks,
            Some(&built_body.head_landmarks),
            model.rig.as_ref(),
        );
        let (mono_legacy, mono_lib) = build_facs_morphs_and_library_with_head_landmarks(
            &model.lods[0],
            &built_body.head_landmarks,
            model.rig.as_ref(),
            attach_bindings.as_ref(),
        );
        let mono_lib = mono_lib.expect("monolithic library");
        let split_lib = model.extras.blendshapes.as_ref().expect("split library");

        let assert_deltas = |label: &str, a: &[MorphDelta], b: &[MorphDelta]| {
            assert_eq!(a.len(), b.len(), "{label}: delta len mismatch");
            for (da, db) in a.iter().zip(b.iter()) {
                assert_eq!(da.vert, db.vert, "{label}: vert mismatch");
                assert_eq!(da.dpos.map(f32::to_bits), db.dpos.map(f32::to_bits), "{label}: dpos bits mismatch at v={}", da.vert);
                assert_eq!(da.dnrm.map(f32::to_bits), db.dnrm.map(f32::to_bits), "{label}: dnrm bits mismatch at v={}", da.vert);
            }
        };
        assert_eq!(model.extras.morphs.len(), mono_legacy.len());
        for (sa, ma) in model.extras.morphs.iter().zip(&mono_legacy) {
            assert_eq!(sa.name, ma.name);
            assert_deltas(&sa.name, &sa.deltas, &ma.deltas);
        }
        assert_eq!(split_lib.atomic.len(), mono_lib.atomic.len());
        for (sa, ma) in split_lib.atomic.iter().zip(&mono_lib.atomic) {
            assert_eq!(sa.name, ma.name);
            assert_deltas(&sa.name, &sa.deltas, &ma.deltas);
        }
        assert_eq!(split_lib.correctives.len(), mono_lib.correctives.len());
        for (sc, mc) in split_lib.correctives.iter().zip(&mono_lib.correctives) {
            assert_eq!(sc.name, mc.name);
            assert_deltas(&sc.name, &sc.deltas, &mc.deltas);
        }
    }

    #[test]
    fn extract_head_landmarks_matches_built_body_head_landmarks_at_true_scale() {
        let style = Style::parse(r##"{
            "style": "disc_a1_scale",
            "materials": { "skin": { "color": "#bd8f73", "roughness": 0.90 } }
        }"##)
        .expect("style");
        let recipe_json = r##"{
            "recipe": 1,
            "name": "disc_a1_180",
            "lods": [],
            "rig": { "homo": { "sex": "male", "stature": 1.80, "build": 0.0, "age": 25 } },
            "parts": [{
                "name": "body",
                "material": "skin",
                "shape": { "op": "homo_body", "sex": "male", "stature": 1.80, "build": 0.0, "age": 25, "subdiv": 0 }
            }]
        }"##;
        let model = build(recipe_json, &BuildParams { geometry_only: true, ..BuildParams::new(&style) })
            .expect("build homo_body 1.80m");
        let lm = extract_head_landmarks(&model.extras.landmarks).expect("extract_head_landmarks");

        let body_corpus = specula_corpus::Body::with_build(
            specula_corpus::Sex::Male,
            f64::from(1.80_f32),
            f64::from(0.0_f32),
        )
        .expect("corpus")
        .with_age(f64::from(25.0_f32))
        .expect("age");
        let man = crate::homo::Homo::new(&body_corpus, &crate::homo::SHAPING);
        let built = crate::homo::forma::build_styled(&man, 0, &crate::homo::forma::BodyStyleOverrides::default())
            .expect("built_body");

        let menton_y = lm.points["head.face.menton"][1];
        let head_h = lm.vertex[1] - menton_y;
        eprintln!(
            "DISC-A1 measurement (1.80 m adult male): vertex.y={:.6} menton.y={:.6} head_h={:.6} m extracted.face_scale={:.6} built.face_scale={:.6}",
            lm.vertex[1], menton_y, head_h, lm.face_scale, built.head_landmarks.face_scale,
        );
        assert!(
            (lm.face_scale - built.head_landmarks.face_scale).abs() < 1e-3,
            "face_scale mismatch: extracted={} vs built={}",
            lm.face_scale,
            built.head_landmarks.face_scale
        );
        assert!(
            (lm.vertex[1] - built.head_landmarks.vertex[1]).abs() < 1e-4,
            "vertex.y mismatch: extracted={} vs built={}",
            lm.vertex[1],
            built.head_landmarks.vertex[1]
        );
        assert!(
            (0.98..=1.02).contains(&lm.face_scale),
            "face_scale must be ~1.000 (never 1.12+!), got {}",
            lm.face_scale
        );
        assert!(
            (lm.eye_radius - built.head_landmarks.eye_radius).abs() < 1e-4,
            "eye_radius mismatch: extracted={} vs built={}",
            lm.eye_radius,
            built.head_landmarks.eye_radius
        );
        assert!(
            (lm.neck_bottom_y - built.head_landmarks.neck_bottom_y).abs() < 1e-4,
            "neck_bottom_y mismatch: extracted={} vs built={}",
            lm.neck_bottom_y,
            built.head_landmarks.neck_bottom_y
        );
        assert!(
            (lm.ear_length - built.head_landmarks.ear_length).abs() < 1e-4
                && (lm.ear_breadth - built.head_landmarks.ear_breadth).abs() < 1e-4
                && (lm.ear_protrusion - built.head_landmarks.ear_protrusion).abs() < 1e-4,
            "ear metrics mismatch: extracted=({:.5}, {:.5}, {:.5}) vs built=({:.5}, {:.5}, {:.5})",
            lm.ear_length,
            lm.ear_breadth,
            lm.ear_protrusion,
            built.head_landmarks.ear_length,
            built.head_landmarks.ear_breadth,
            built.head_landmarks.ear_protrusion,
        );
        assert_eq!(lm.points.len(), built.head_landmarks.points.len(), "all 54 head landmark points must be preserved");
        for (k, &bp) in &built.head_landmarks.points {
            let ep = lm.points.get(k).copied().unwrap_or_else(|| panic!("missing point '{k}'"));
            for axis in 0..3 {
                assert!(
                    (ep[axis] - bp[axis]).abs() < 1e-4,
                    "point '{k}'[{axis}] mismatch: extracted={} vs built={}",
                    ep[axis],
                    bp[axis]
                );
            }
        }
    }
}
