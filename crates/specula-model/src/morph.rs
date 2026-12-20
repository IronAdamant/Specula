//! Sparse deterministic per-vertex morph targets (blendshapes) for [`crate::mesh::MeshData`].
//!
//! Designed primarily for landmark-anchored 3D FACS facial blendshapes (glabellar frown folds,
//! eyelid tuck, orbicularis squint, levator-labii snarl, nasolabial smile fold, lower-lip
//! depression) and contact-side grip pad flattening. Sparse delta storage keeps static meshes
//! at zero overhead while allowing exact, deterministic evaluation in both the real-time renderer
//! and CPU diagnostic sight passes.

use std::collections::BTreeMap;

use crate::math3::{self, V3};

/// Canonical 8-channel parametric FACS blendshape names (aligned 1:1 with
/// `specula_anim::facial::solve_morph_weights`).
pub const FACS_MORPH_NAMES: [&str; 8] = [
    "au1_2_brow_raise",
    "au4_brow_frown",
    "au5_upper_lid_tuck",
    "au6_cheek_squint",
    "au9_nose_wrinkle",
    "au10_upper_lip_snarl",
    "au12_smile_fold",
    "au16_25_lower_lip_depress",
];

/// Canonical 2-channel hand volar grip-pad flattening morph names (Fix 5).
pub const GRIP_MORPH_NAMES: [&str; 2] = ["grip_pad_l", "grip_pad_r"];

/// All 10 standard runtime morph channels (`FACS_MORPH_NAMES` + `GRIP_MORPH_NAMES`).
pub const ALL_MORPH_NAMES: [&str; 10] = [
    "au1_2_brow_raise",
    "au4_brow_frown",
    "au5_upper_lid_tuck",
    "au6_cheek_squint",
    "au9_nose_wrinkle",
    "au10_upper_lip_snarl",
    "au12_smile_fold",
    "au16_25_lower_lip_depress",
    "grip_pad_l",
    "grip_pad_r",
];

/// Sparse per-vertex position & normal offset for one [`MorphTarget`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphDelta {
    pub vert: u32,
    pub dpos: V3,
    pub dnrm: V3,
}

/// Named sparse morph target (blendshape) aligned to a mesh's vertex indices.
#[derive(Clone, Debug, PartialEq)]
pub struct MorphTarget {
    pub name: String,
    pub deltas: Vec<MorphDelta>,
}

impl MorphTarget {
    /// Returns a copy with every vertex index shifted by `offset` (used by `MeshData::merge`).
    pub fn offset_verts(&self, offset: u32) -> Self {
        Self {
            name: self.name.clone(),
            deltas: self
                .deltas
                .iter()
                .map(|d| MorphDelta { vert: d.vert + offset, dpos: d.dpos, dnrm: d.dnrm })
                .collect(),
        }
    }
}

/// Merges `incoming` morph targets into `dst` (combining targets that share a `name`, shifting
/// vertex indices by `vert_offset`).
pub fn merge_morphs(dst: &mut Vec<MorphTarget>, incoming: &[MorphTarget], vert_offset: u32) {
    for mt in incoming {
        if mt.deltas.is_empty() {
            continue;
        }
        let shifted = mt.offset_verts(vert_offset);
        if let Some(existing) = dst.iter_mut().find(|m| m.name == mt.name) {
            existing.deltas.extend_from_slice(&shifted.deltas);
        } else {
            dst.push(shifted);
        }
    }
}

/// Evaluates `morphs` with named `weights` (`0.0..=1.5`) additively onto `positions` and
/// optionally `normals` (re-normalizing affected normals deterministically).
pub fn apply_morphs(
    morphs: &[MorphTarget],
    weights: &BTreeMap<String, f32>,
    positions: &mut [V3],
    mut normals: Option<&mut [V3]>,
) {
    if morphs.is_empty() || weights.is_empty() {
        return;
    }
    let mut touched = vec![false; positions.len()];
    let mut any_nrm = false;
    for mt in morphs {
        let w = weights.get(&mt.name).copied().unwrap_or(0.0);
        if !w.is_finite() || w.abs() < 1e-5 {
            continue;
        }
        let w = w.clamp(-0.5, 1.5);
        for d in &mt.deltas {
            let vi = d.vert as usize;
            if vi >= positions.len() {
                continue;
            }
            positions[vi] = math3::add(positions[vi], math3::scale(d.dpos, w));
            if let Some(ref mut nrms) = normals {
                if vi < nrms.len() {
                    nrms[vi] = math3::add(nrms[vi], math3::scale(d.dnrm, w));
                    touched[vi] = true;
                    any_nrm = true;
                }
            }
        }
    }
    if any_nrm {
        if let Some(nrms) = normals {
            for (vi, &hit) in touched.iter().enumerate() {
                if hit && vi < nrms.len() {
                    let len = math3::length(nrms[vi]);
                    if len > 1e-6 {
                        nrms[vi] = math3::scale(nrms[vi], 1.0 / len);
                    }
                }
            }
        }
    }
}
