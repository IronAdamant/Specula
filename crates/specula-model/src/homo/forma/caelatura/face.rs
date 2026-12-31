//! Slim craniofacial sculpting facade (`caelatura::face`, `<= 150` code LOC).
//!
//! Preserves exact outer entry points called by `forma.rs` ([`apply_face_sculpture`] on
//! pre-subdivision `BodyQuadMesh` and [`apply_face_sculpture_shape`] on post-subdivision
//! [`crate::shape::Shape`]) while delegating single-source sex/age/adipose-aware craniofacial
//! relief and post-sculpt fairing to [`super::craniofacial_relief`] and [`super::fairness_cage`].

use super::craniofacial_relief::{fair_post_sculpt_face, sculpt_craniofacial_positions, CraniofacialParams};
use super::{add, base_normals, scale, BodyQuadMesh};
use crate::homo::caput::HeadLandmarks;
use crate::shape::{canon, Shape, TAG_ORAL};

/// Applies deterministic sex/age/adipose-aware craniofacial relief along base normals on the
/// pre-subdivision `BodyQuadMesh` (used when `head_detail == false` or `subdiv >= 2`).
/// Leaves `muscle == 0.0` ANSUR II baseline meshes bit-for-bit untouched.
pub(in super::super) fn apply_face_sculpture(
    mesh: &mut BodyQuadMesh,
    lm: &HeadLandmarks,
    muscle: f64,
    corpus_body: &specula_corpus::Body,
) {
    let params = CraniofacialParams::from_corpus(corpus_body, muscle);
    if params.muscle <= 1e-4 || mesh.verts.is_empty() {
        return;
    }
    let mut is_oral = vec![false; mesh.verts.len()];
    for (qi, q) in mesh.quads.iter().enumerate() {
        if mesh.quad_tags.get(qi).copied().unwrap_or(0) == TAG_ORAL {
            for &v in q {
                if v < is_oral.len() {
                    is_oral[v] = true;
                }
            }
        }
    }
    let nrms = base_normals(mesh);
    let mut positions: Vec<[f64; 3]> = mesh.verts.iter().map(|v| v.pos).collect();
    let on_mid: Vec<bool> = mesh.verts.iter().map(|v| v.on_midline).collect();
    sculpt_craniofacial_positions(&mut positions, &nrms, &is_oral, &on_mid, lm, &params, None, &[]);
    for (v, p) in mesh.verts.iter_mut().zip(positions) {
        v.pos = p;
    }
}

/// Applies deterministic high-resolution sex/age/adipose-aware craniofacial relief and
/// volume-preserving post-sculpt Taubin fairing directly on the subdivided [`Shape`].
/// Leaves `muscle == 0.0` ANSUR II baseline meshes bit-for-bit untouched.
pub(in super::super) fn apply_face_sculpture_shape(
    shape: &mut Shape,
    lm: &HeadLandmarks,
    muscle: f64,
    corpus_body: &specula_corpus::Body,
    tri_loops: Option<&[Option<String>]>,
) {
    let params = CraniofacialParams::from_corpus(corpus_body, muscle);
    if params.muscle <= 1e-4 || shape.positions.is_empty() {
        return;
    }
    let nv = shape.positions.len();
    let mut is_oral = vec![false; nv];
    let mut n_acc = vec![[0.0f64; 3]; nv];
    let mut positions: Vec<[f64; 3]> = shape
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let on_mid: Vec<bool> = positions.iter().map(|p| p[0].abs() < 1e-5).collect();

    for (ti, &t) in shape.tris.iter().enumerate() {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= nv || b >= nv || c >= nv {
            continue;
        }
        if shape.tags.get(ti).copied().unwrap_or(0) == TAG_ORAL {
            is_oral[a] = true;
            is_oral[b] = true;
            is_oral[c] = true;
        }
        let ab = [
            positions[b][0] - positions[a][0],
            positions[b][1] - positions[a][1],
            positions[b][2] - positions[a][2],
        ];
        let ac = [
            positions[c][0] - positions[a][0],
            positions[c][1] - positions[a][1],
            positions[c][2] - positions[a][2],
        ];
        let fnrm = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            n_acc[idx] = add(n_acc[idx], fnrm);
        }
    }
    let nrms: Vec<[f64; 3]> = n_acc
        .into_iter()
        .map(|n| {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 1e-12 { scale(n, 1.0 / l) } else { [0.0, 0.0, 1.0] }
        })
        .collect();

    sculpt_craniofacial_positions(&mut positions, &nrms, &is_oral, &on_mid, lm, &params, tri_loops, &shape.tris);
    fair_post_sculpt_face(&mut positions, &shape.tris, &is_oral, &on_mid, lm, params.muscle, tri_loops);
    for (dst, src) in shape.positions.iter_mut().zip(positions) {
        *dst = canon([src[0] as f32, src[1] as f32, src[2] as f32]);
    }
    super::fairness_cage::apply_facial_fairness_cages_with_loops(shape, lm, tri_loops);
}
