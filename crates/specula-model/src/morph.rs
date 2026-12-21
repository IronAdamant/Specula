//! Sparse deterministic per-vertex morph targets and scalable [`BlendshapeLibrary`]
//! (`aaa_sight_retopo_blendshape_plan.md` §7A–7D) for [`crate::mesh::MeshData`].
//!
//! Preserves 100% backward compatibility with the legacy 10-channel [`ALL_MORPH_NAMES`] API
//! (`FACS_MORPH_NAMES` + `GRIP_MORPH_NAMES`, [`merge_morphs`], [`apply_morphs`]) while adding:
//! - Full 60-channel split Left/Right atomic vocabulary ([`ATOMIC_SHAPES`]: 56 facial ARKit-52 +
//!   FACS superset + 4 hand PSD shapes), aligned 1:1 with `specula_anim::facial::blendshape`.
//! - 13 nonlinear multiplicative corrective combination shapes ([`CorrectiveTarget`],
//!   [`CORRECTIVE_SHAPE_NAMES`]) evaluated as `∏_k driver_k(weights)`.
//! - [`BlendshapeLibrary::eval_library_cpu`] matching `specula_gpu::morph::eval_morph_cpu` and
//!   `morph_eval.spesh` step-for-step in strict ascending shape index order.
//! - [`BlendshapeLibrary::to_per_vertex_deltas`] packing all atomic + corrective shapes into
//!   deterministic `(shape_id, dpos, dnrm)` per-vertex slices ready for `Gpu::upload_morph_source`.

use std::collections::BTreeMap;

use crate::dmath;
use crate::math3::{self, V3};

/// Canonical 8-channel legacy parametric FACS blendshape names (aligned 1:1 with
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

/// Canonical 2-channel legacy hand volar grip-pad flattening morph names.
pub const GRIP_MORPH_NAMES: [&str; 2] = ["grip_pad_l", "grip_pad_r"];

/// All 10 legacy runtime morph channels (`FACS_MORPH_NAMES` + `GRIP_MORPH_NAMES`).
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

/// Number of canonical split Left/Right atomic facial blendshapes (ARKit-52 + FACS superset).
pub const FACIAL_ATOMIC_COUNT: usize = 56;
/// Number of body/hand pose-space deformation (PSD) atomic shapes.
pub const HAND_PSD_COUNT: usize = 4;
/// Total canonical atomic shapes (`56` facial + `4` hand PSD = `60`).
pub const ATOMIC_SHAPE_COUNT: usize = FACIAL_ATOMIC_COUNT + HAND_PSD_COUNT;
/// Number of canonical nonlinear corrective combination shapes (`11` facial + `2` hand = `13`).
pub const CORRECTIVE_SHAPE_COUNT: usize = 13;

/// Canonical split Left/Right atomic blendshape vocabulary (`56` facial + `4` hand PSD = `60`),
/// aligned 1:1 with `specula_anim::facial::blendshape::ATOMIC_SHAPES`.
pub const ATOMIC_SHAPES: [&str; ATOMIC_SHAPE_COUNT] = [
    // Brows (5)
    "browDownL",
    "browDownR",
    "browInnerUp",
    "browOuterUpL",
    "browOuterUpR",
    // Eyes & Gaze-Lid Follow-Through (14)
    "eyeBlinkL",
    "eyeBlinkR",
    "eyeSquintL",
    "eyeSquintR",
    "eyeWideL",
    "eyeWideR",
    "eyeLookUpL",
    "eyeLookUpR",
    "eyeLookDownL",
    "eyeLookDownR",
    "eyeLookInL",
    "eyeLookInR",
    "eyeLookOutL",
    "eyeLookOutR",
    // Cheeks & Nose (5)
    "cheekPuff",
    "cheekSquintL",
    "cheekSquintR",
    "noseSneerL",
    "noseSneerR",
    // Jaw (4)
    "jawOpen",
    "jawForward",
    "jawLeft",
    "jawRight",
    // Lips & Mouth (24)
    "mouthClose",
    "mouthFunnel",
    "mouthPucker",
    "mouthLeft",
    "mouthRight",
    "mouthSmileL",
    "mouthSmileR",
    "mouthFrownL",
    "mouthFrownR",
    "mouthDimpleL",
    "mouthDimpleR",
    "mouthStretchL",
    "mouthStretchR",
    "mouthRollLower",
    "mouthRollUpper",
    "mouthShrugLower",
    "mouthShrugUpper",
    "mouthPressL",
    "mouthPressR",
    "mouthLowerDownL",
    "mouthLowerDownR",
    "mouthUpperUpL",
    "mouthUpperUpR",
    "mouthUpperLipTighten",
    // Neck & Chin (4)
    "chinRaise",
    "neckPlatysmaL",
    "neckPlatysmaR",
    "nostrilFlare",
    // Body / Hand PSD (4)
    "handGripPadL",
    "handGripPadR",
    "thumbOpposeWebL",
    "thumbOpposeWebR",
];

/// Canonical 13 nonlinear corrective combination shape names, aligned 1:1 with
/// `specula_anim::facial::blendshape::CORRECTIVE_SHAPES`.
pub const CORRECTIVE_SHAPE_NAMES: [&str; CORRECTIVE_SHAPE_COUNT] = [
    "corr_jawOpen_upperUp_lowerDown",
    "corr_jawOpen_smileL",
    "corr_jawOpen_smileR",
    "corr_blinkL_squintL",
    "corr_blinkR_squintR",
    "corr_browDownL_sneerL",
    "corr_browDownR_sneerR",
    "corr_jawOpen_funnel",
    "corr_jawOpen_pucker",
    "corr_smileL_cheekSquintL",
    "corr_smileR_cheekSquintR",
    "corr_gripL_thumbL",
    "corr_gripR_thumbR",
];

/// Sparse per-vertex position & normal offset for one [`MorphTarget`] or [`CorrectiveTarget`].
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

/// One multiplicative factor in a [`CorrectiveTarget`]'s driver formula.
///
/// Mirrors `specula_anim::facial::blendshape::CorrectiveFactor` by shape name so corrective
/// residuals evaluate identically from atomic weight maps on both CPU and GPU paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CorrectiveDriver {
    /// Reads a single atomic shape weight `weights[name]` (default `0.0`, clamped to `0.0..=1.5`).
    Single(String),
    /// Reads the bilateral mean `0.5 * (weights[left] + weights[right])` (each clamped to `0.0..=1.5`).
    MeanPair(String, String),
}

impl CorrectiveDriver {
    /// Evaluates this factor against `weights`, clamping inputs to `0.0..=1.5` (non-finite → `0.0`).
    #[inline]
    pub fn eval(&self, weights: &BTreeMap<String, f32>) -> f32 {
        let read = |name: &str| -> f32 {
            let v = weights.get(name).copied().unwrap_or(0.0);
            if v.is_finite() { v.clamp(0.0, 1.5) } else { 0.0 }
        };
        match self {
            CorrectiveDriver::Single(n) => read(n),
            CorrectiveDriver::MeanPair(l, r) => 0.5 * (read(l) + read(r)),
        }
    }
}

/// Nonlinear corrective combination morph target whose weight is the product of its [`drivers`]
/// (unless explicitly overridden by `weights.get(&self.name)`).
///
/// Stores the exact residual delta `P_elastic(A + B ...) - (P_rest + Δ_A + Δ_B ...)` so linear
/// summation of atomic shapes plus `w_corr * deltas` reproduces the exact elastic surface.
#[derive(Clone, Debug, PartialEq)]
pub struct CorrectiveTarget {
    pub name: String,
    pub drivers: Vec<CorrectiveDriver>,
    pub deltas: Vec<MorphDelta>,
}

impl CorrectiveTarget {
    /// Returns a copy with every vertex index shifted by `offset`.
    pub fn offset_verts(&self, offset: u32) -> Self {
        Self {
            name: self.name.clone(),
            drivers: self.drivers.clone(),
            deltas: self
                .deltas
                .iter()
                .map(|d| MorphDelta { vert: d.vert + offset, dpos: d.dpos, dnrm: d.dnrm })
                .collect(),
        }
    }

    /// Evaluates the effective corrective weight in `0.0..=1.5`: uses an explicit `weights[name]`
    /// entry when provided, otherwise computes the deterministic geometric mean
    /// `(∏_k driver_k(weights))^(1/k)` (`0.0` if any driver is `<= 0.0`), matching
    /// `specula_anim::facial::blendshape::CorrectiveRule::evaluate` bit-for-bit.
    #[inline]
    pub fn eval_weight(&self, weights: &BTreeMap<String, f32>) -> f32 {
        if let Some(&explicit) = weights.get(&self.name) {
            return if explicit.is_finite() { explicit.clamp(0.0, 1.5) } else { 0.0 };
        }
        if self.drivers.is_empty() {
            return 0.0;
        }
        let mut prod = 1.0f64;
        for d in &self.drivers {
            let w = d.eval(weights);
            if !w.is_finite() || w <= 0.0 {
                return 0.0;
            }
            prod *= f64::from(w);
        }
        let val = match self.drivers.len() {
            1 => prod,
            2 => prod.sqrt(),
            k => dmath::exp_f64(dmath::ln_f64(prod) / (k as f64)),
        };
        let f = val as f32;
        if f.is_finite() { f.clamp(0.0, 1.5) } else { 0.0 }
    }
}

/// One packed per-vertex sparse blendshape delta `(shape_id, dpos, dnrm)` matching
/// `specula_gpu::MorphDeltaInput`.
pub type PerVertexMorphDelta = (u32, V3, V3);

/// Scalable, name-indexed library of split Left/Right atomic blendshapes and nonlinear
/// corrective combination targets.
///
/// Shape indices `0..N` are assigned deterministically: `0..atomic.len()` for [`Self::atomic`]
/// followed by `atomic.len()..N` for [`Self::correctives`]. Both [`Self::eval_library_cpu`] and
/// [`Self::to_per_vertex_deltas`] accumulate deltas in that exact ascending index order so CPU
/// evaluation matches the GPU compute shader (`morph_eval.spesh`) bit-for-bit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlendshapeLibrary {
    pub atomic: Vec<MorphTarget>,
    pub correctives: Vec<CorrectiveTarget>,
}

impl BlendshapeLibrary {
    /// Returns `true` when both atomic and corrective lists are empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.atomic.is_empty() && self.correctives.is_empty()
    }

    /// Total number of shapes (`atomic.len() + correctives.len()`).
    #[inline]
    pub fn shape_count(&self) -> usize {
        self.atomic.len() + self.correctives.len()
    }

    /// Deterministic ordered list of all shape names (`atomic` followed by `correctives`).
    pub fn shape_names(&self) -> Vec<String> {
        let mut names = Vec::with_capacity(self.shape_count());
        for a in &self.atomic {
            names.push(a.name.clone());
        }
        for c in &self.correctives {
            names.push(c.name.clone());
        }
        names
    }

    /// Looks up an atomic target by name.
    pub fn find_atomic(&self, name: &str) -> Option<&MorphTarget> {
        self.atomic.iter().find(|m| m.name == name)
    }

    /// Looks up a corrective target by name.
    pub fn find_corrective(&self, name: &str) -> Option<&CorrectiveTarget> {
        self.correctives.iter().find(|c| c.name == name)
    }

    /// Resolves a named weight map into a dense weight slice aligned 1:1 with shape indices `0..N`
    /// (ready for `Gpu::dispatch_morph`). Atomic weights clamp to `-0.5..=1.5`; corrective weights
    /// evaluate their multiplicative driver formula (or explicit override) in `0.0..=1.5`.
    pub fn resolve_weights(&self, weights: &BTreeMap<String, f32>) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.shape_count());
        for mt in &self.atomic {
            let w = weights.get(&mt.name).copied().unwrap_or(0.0);
            let w = if w.is_finite() { w.clamp(-0.5, 1.5) } else { 0.0 };
            out.push(if w.abs() < 1e-6 { 0.0 } else { w });
        }
        for ct in &self.correctives {
            let w = ct.eval_weight(weights);
            out.push(if w.abs() < 1e-6 { 0.0 } else { w });
        }
        out
    }

    /// Bit-deterministic CPU blendshape evaluator matching `specula_gpu::morph::eval_morph_cpu`
    /// and `morph_eval.spesh` step-for-step (exact ascending shape order `0..N`, `p += w * dpos`,
    /// `n += w * dnrm`, unit re-normalization for `len2 > 1e-20`).
    pub fn eval_library_cpu(
        &self,
        weights: &BTreeMap<String, f32>,
        positions: &mut [V3],
        mut normals: Option<&mut [V3]>,
    ) {
        if self.is_empty() || weights.is_empty() || positions.is_empty() {
            return;
        }
        let resolved = self.resolve_weights(weights);
        if resolved.iter().all(|&w| w == 0.0) {
            return;
        }
        let mut touched = vec![false; positions.len()];
        let mut any_nrm = false;

        let mut apply_deltas = |w: f32, deltas: &[MorphDelta], positions: &mut [V3], normals: &mut Option<&mut [V3]>| {
            if w == 0.0 {
                return;
            }
            for d in deltas {
                let vi = d.vert as usize;
                if vi >= positions.len() {
                    continue;
                }
                positions[vi][0] += w * d.dpos[0];
                positions[vi][1] += w * d.dpos[1];
                positions[vi][2] += w * d.dpos[2];
                if let Some(nrms) = normals.as_deref_mut() {
                    if vi < nrms.len() {
                        nrms[vi][0] += w * d.dnrm[0];
                        nrms[vi][1] += w * d.dnrm[1];
                        nrms[vi][2] += w * d.dnrm[2];
                        touched[vi] = true;
                        any_nrm = true;
                    }
                }
            }
        };

        for (i, mt) in self.atomic.iter().enumerate() {
            apply_deltas(resolved[i], &mt.deltas, positions, &mut normals);
        }
        let base_c = self.atomic.len();
        for (i, ct) in self.correctives.iter().enumerate() {
            apply_deltas(resolved[base_c + i], &ct.deltas, positions, &mut normals);
        }

        if any_nrm {
            if let Some(nrms) = normals {
                for (vi, &hit) in touched.iter().enumerate() {
                    if hit && vi < nrms.len() {
                        let n = nrms[vi];
                        let len2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
                        if len2 > 1e-20 {
                            let inv = 1.0 / len2.sqrt();
                            nrms[vi] = [n[0] * inv, n[1] * inv, n[2] * inv];
                        }
                    }
                }
            }
        }
    }

    /// Packs all atomic (`0..atomic.len()`) and corrective (`atomic.len()..N`) shapes into
    /// deterministic `(shape_names, per_vertex_deltas)` ready for `Gpu::upload_morph_source`.
    ///
    /// Each vertex's `Vec<(u32, V3, V3)>` lists `(shape_id, dpos, dnrm)` in strict ascending
    /// `shape_id` order so GPU accumulation matches [`Self::eval_library_cpu`] bit-for-bit.
    pub fn to_per_vertex_deltas(&self, vert_count: usize) -> (Vec<String>, Vec<Vec<PerVertexMorphDelta>>) {
        let names = self.shape_names();
        let mut per_vert: Vec<Vec<PerVertexMorphDelta>> = vec![Vec::new(); vert_count];

        let mut push_slice = |shape_id: u32, deltas: &[MorphDelta]| {
            for d in deltas {
                let vi = d.vert as usize;
                if vi >= vert_count {
                    continue;
                }
                if !d.dpos.iter().chain(&d.dnrm).all(|v| v.is_finite()) {
                    continue;
                }
                let list = &mut per_vert[vi];
                if let Some(last) = list.last_mut() {
                    if last.0 == shape_id {
                        last.1 = math3::add(last.1, d.dpos);
                        last.2 = math3::add(last.2, d.dnrm);
                        continue;
                    }
                }
                list.push((shape_id, d.dpos, d.dnrm));
            }
        };

        for (i, mt) in self.atomic.iter().enumerate() {
            push_slice(i as u32, &mt.deltas);
        }
        let base_c = self.atomic.len();
        for (i, ct) in self.correctives.iter().enumerate() {
            push_slice((base_c + i) as u32, &ct.deltas);
        }

        (names, per_vert)
    }

    /// Returns a copy with every atomic and corrective vertex index shifted by `offset`.
    pub fn offset_verts(&self, offset: u32) -> Self {
        Self {
            atomic: self.atomic.iter().map(|m| m.offset_verts(offset)).collect(),
            correctives: self.correctives.iter().map(|c| c.offset_verts(offset)).collect(),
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

/// Merges `incoming` [`BlendshapeLibrary`] into `dst` (combining atomic and corrective targets
/// that share a name, shifting every incoming vertex index by `vert_offset`).
pub fn merge_library(dst: &mut BlendshapeLibrary, incoming: &BlendshapeLibrary, vert_offset: u32) {
    merge_morphs(&mut dst.atomic, &incoming.atomic, vert_offset);
    for ct in &incoming.correctives {
        if ct.deltas.is_empty() {
            continue;
        }
        let shifted = ct.offset_verts(vert_offset);
        if let Some(existing) = dst.correctives.iter_mut().find(|c| c.name == ct.name) {
            existing.deltas.extend_from_slice(&shifted.deltas);
        } else {
            dst.correctives.push(shifted);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_eval_matches_gpu_csr_evaluator_bit_for_bit() {
        let lib = BlendshapeLibrary {
            atomic: vec![
                MorphTarget {
                    name: "jawOpen".into(),
                    deltas: vec![
                        MorphDelta { vert: 0, dpos: [0.0, -0.015, -0.002], dnrm: [0.0, -0.1, 0.05] },
                        MorphDelta { vert: 2, dpos: [0.001, -0.008, 0.0], dnrm: [0.02, -0.04, 0.0] },
                    ],
                },
                MorphTarget {
                    name: "mouthUpperUpL".into(),
                    deltas: vec![MorphDelta { vert: 0, dpos: [0.002, 0.004, 0.001], dnrm: [0.05, 0.12, 0.0] }],
                },
                MorphTarget {
                    name: "mouthUpperUpR".into(),
                    deltas: vec![MorphDelta { vert: 1, dpos: [-0.002, 0.004, 0.001], dnrm: [-0.05, 0.12, 0.0] }],
                },
            ],
            correctives: vec![CorrectiveTarget {
                name: "corr_test".into(),
                drivers: vec![
                    CorrectiveDriver::Single("jawOpen".into()),
                    CorrectiveDriver::MeanPair("mouthUpperUpL".into(), "mouthUpperUpR".into()),
                ],
                deltas: vec![MorphDelta { vert: 0, dpos: [0.0, 0.003, 0.004], dnrm: [0.0, 0.06, 0.02] }],
            }],
        };

        let mut weights = BTreeMap::new();
        weights.insert("jawOpen".into(), 0.9);
        weights.insert("mouthUpperUpL".into(), 0.8);
        weights.insert("mouthUpperUpR".into(), 0.4);

        let base_pos: Vec<V3> = vec![[0.01, 1.55, 0.09], [-0.01, 1.55, 0.09], [0.0, 1.52, 0.08]];
        let base_nrm: Vec<V3> = vec![[0.0, 0.0, 1.0]; 3];

        // Evaluate via BlendshapeLibrary::eval_library_cpu
        let mut cpu_pos = base_pos.clone();
        let mut cpu_nrm = base_nrm.clone();
        lib.eval_library_cpu(&weights, &mut cpu_pos, Some(&mut cpu_nrm));

        // Pack into GPU CSR and run specula_gpu::morph::eval_morph_cpu
        let (names, per_vert) = lib.to_per_vertex_deltas(base_pos.len());
        assert_eq!(names, vec!["jawOpen", "mouthUpperUpL", "mouthUpperUpR", "corr_test"]);
        let slices: Vec<&[(u32, V3, V3)]> = per_vert.iter().map(Vec::as_slice).collect();
        let csr = specula_gpu::pack_morph_csr(base_pos.len(), &slices).expect("pack_morph_csr");
        let w_vec = lib.resolve_weights(&weights);
        let exp_corr = (0.9f64 * 0.6f64).sqrt() as f32;
        assert!((w_vec[3] - exp_corr).abs() < 1e-6, "corrective geometric-mean weight = sqrt(0.9 * mean(0.8, 0.4))");
        let base_verts: Vec<specula_gpu::Vertex> = base_pos
            .iter()
            .zip(&base_nrm)
            .map(|(&position, &normal)| specula_gpu::Vertex { position, normal, color: [200, 160, 140, 255] })
            .collect();
        let gpu_verts = specula_gpu::eval_morph_cpu(&base_verts, &csr.ranges, &csr.deltas, &w_vec);

        for i in 0..base_pos.len() {
            assert_eq!(cpu_pos[i][0].to_bits(), gpu_verts[i].position[0].to_bits());
            assert_eq!(cpu_pos[i][1].to_bits(), gpu_verts[i].position[1].to_bits());
            assert_eq!(cpu_pos[i][2].to_bits(), gpu_verts[i].position[2].to_bits());
            assert_eq!(cpu_nrm[i][0].to_bits(), gpu_verts[i].normal[0].to_bits());
            assert_eq!(cpu_nrm[i][1].to_bits(), gpu_verts[i].normal[1].to_bits());
            assert_eq!(cpu_nrm[i][2].to_bits(), gpu_verts[i].normal[2].to_bits());
        }
    }

    #[test]
    fn offset_and_merge_library_shift_indices_cleanly() {
        let mut a = BlendshapeLibrary {
            atomic: vec![MorphTarget {
                name: "eyeBlinkL".into(),
                deltas: vec![MorphDelta { vert: 1, dpos: [0.0, -0.008, 0.001], dnrm: [0.0; 3] }],
            }],
            correctives: vec![CorrectiveTarget {
                name: "corr_blinkL_squintL".into(),
                drivers: vec![
                    CorrectiveDriver::Single("eyeBlinkL".into()),
                    CorrectiveDriver::Single("cheekSquintL".into()),
                ],
                deltas: vec![MorphDelta { vert: 1, dpos: [0.0, 0.001, 0.0], dnrm: [0.0; 3] }],
            }],
        };
        let b = a.clone();
        merge_library(&mut a, &b, 100);
        assert_eq!(a.atomic.len(), 1);
        assert_eq!(a.atomic[0].deltas.len(), 2);
        assert_eq!(a.atomic[0].deltas[1].vert, 101);
        assert_eq!(a.correctives[0].deltas.len(), 2);
        assert_eq!(a.correctives[0].deltas[1].vert, 101);

        let shifted = b.offset_verts(50);
        assert_eq!(shifted.atomic[0].deltas[0].vert, 51);
        assert_eq!(shifted.correctives[0].deltas[0].vert, 51);
    }

    #[test]
    fn canonical_shape_counts_and_uniqueness() {
        use std::collections::BTreeSet;
        assert_eq!(ATOMIC_SHAPES.len(), 60);
        assert_eq!(CORRECTIVE_SHAPE_NAMES.len(), 13);
        let a_set: BTreeSet<&str> = ATOMIC_SHAPES.iter().copied().collect();
        let c_set: BTreeSet<&str> = CORRECTIVE_SHAPE_NAMES.iter().copied().collect();
        assert_eq!(a_set.len(), 60);
        assert_eq!(c_set.len(), 13);
        assert!(a_set.is_disjoint(&c_set));
    }
}
