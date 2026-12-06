//! The skin bound to the bones (`cutis`, skin): a vertex's bone weights from every part's
//! undivided value, by the rule of FABRICA.md, "The skin bound to the bones, derived"
//! (section 2; build item 1). This module is the rule alone, on plain numbers: it takes the
//! vector caro's one interface returns ([`crate::caro::Flesh::part_values_undivided`]: every
//! part, uncull'd, `(part, F, Q, half_width)`), a map from each part to a rig bone, and a
//! [`Tree`] of the rig's bones with their widths, and gives the weights before reduction,
//! after it, and quantised to `unorm8`. It reads no body, no mesh and no tie: the widths are
//! inputs (reading them on the field is build item 2), and its only call into caro is
//! [`crate::caro::join_shares_of`], 7.9 (7)'s projection, at its own widths.
//!
//! **The rule (a tree of joins).** With `β(i)` the bone of part `i`, at a point:
//!
//! - a bone's own value `U_b = min over parts i with β(i) = b of Q_i` (`+∞` with none; the root
//!   has none);
//! - its subtree value `S_b = min(U_b, min over children c of S_c)`;
//! - its children joined at the sibling width `K`: `V_b = J_K(S_c)`, shares `γ_c`;
//! - own against children at the bone's skin width `κ_b`: `(α_b, 1 − α_b)` the shares of
//!   `(U_b, V_b)` at `κ_b` (`α_b = 1` with no children, `0` for the root);
//! - masses down the tree: `M_root = 1`, `M_c = M_b (1 − α_b) γ_c`; **the weight `ω_b = M_b α_b`**.
//!
//! The weights are non-negative and add to one (FABRICA section 2 (1)); for widths above 0 they
//! move by at most `C ‖ΔQ‖_∞` in ℓ1, `C = Σ_{b∈A} 2/κ_b + Σ_{m_b≥2} m_b/K` ([`Tree::values_bound`];
//! section 2 (2), review 9's C2). A width of 0 is taken (it is a step, the field's own at a
//! straight joint), and the bound is then `+∞`.
//!
//! **Four influences.** Where more than four weights are positive, `τ` the fifth greatest and
//! `ω′_b = (ω_b − τ)⁺ / Σ_c (ω_c − τ)⁺`; where at most four, `ω′ = ω`. Where the five greatest
//! are equal (the form `0/0`, a point of discontinuity: T9) the four of the five with the least
//! bone indices take `1/4` each: deterministic, and **not mirror-symmetric** (C10). Then
//! **quantised** by largest remainders: each `255 ω′_b` floored, the units left given to the
//! greatest fractional parts, ties by bone order (the lesser index first): the sum is 255.

use crate::caro;
use crate::dmath::floor_f64;

/// The most bones a tree may have: a rig's (`rig.rs`), whose bone indices are `u8`.
pub const MAX_BONES: usize = 255;
/// The most parts the rule reads: caro's ([`caro::MAX_PARTS`]).
pub const MAX_PARTS: usize = caro::MAX_PARTS;
/// The most children a bone may have: caro's join reads at most [`caro::MAX_PARTS`] values.
pub const MAX_CHILDREN: usize = caro::MAX_PARTS;
/// The most bones a vertex is bound to after reduction.
pub const MAX_INFLUENCES: usize = 4;

/// Why the rule refused its input: a code, the bone or part it is about, and the number that
/// failed.
#[derive(Clone, Debug, PartialEq)]
pub struct CutisError {
    /// `no_bones`, `too_many_bones`, `widths_length`, `bad_width`, `parent_out_of_range`,
    /// `root_count`, `cycle`, `too_many_children`, `too_many_parts`, `unmapped_part`,
    /// `part_on_root`, `parts_count`, `parts_out_of_order`, `bad_value` or `no_finite_value`.
    pub code: &'static str,
    /// The bone the refusal is about, where it is one (`None` with `bad_width` is the sibling
    /// width).
    pub bone: Option<usize>,
    /// The part the refusal is about, where it is one.
    pub part: Option<usize>,
    /// The number that failed, where there is one.
    pub measured: Option<f64>,
}

impl std::fmt::Display for CutisError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cutis: {}", self.code)?;
        if let Some(b) = self.bone {
            write!(f, " (bone {b})")?;
        }
        if let Some(p) = self.part {
            write!(f, " (part {p})")?;
        }
        if let Some(m) = self.measured {
            write!(f, ": {m}")?;
        }
        Ok(())
    }
}

impl std::error::Error for CutisError {}

fn fail(code: &'static str, bone: Option<usize>, part: Option<usize>, measured: Option<f64>) -> CutisError {
    CutisError { code, bone, part, measured }
}

/// The rig's bones as the rule reads them: each bone's parent, each bone's skin width `κ_b`
/// (metres; read only at a bone with an own part and children) and the sibling width `K` (the
/// body's). Made only by [`Tree::new`], which checks it: one root, no cycle, widths finite and
/// at least 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    parent: Vec<Option<usize>>,
    width: Vec<f64>,
    sibling: f64,
    children: Vec<Vec<usize>>,
    /// The root first and every parent before its children (breadth first, children in index
    /// order).
    down: Vec<usize>,
}

fn check_width(w: f64, bone: Option<usize>) -> Result<(), CutisError> {
    if w.is_nan() || w < 0.0 || w == f64::INFINITY {
        return Err(fail("bad_width", bone, None, Some(w)));
    }
    Ok(())
}

impl Tree {
    /// A tree of `parents.len()` bones (at most [`MAX_BONES`]): `parents[b]` is bone `b`'s
    /// parent, `None` for the one root; `widths[b]` its skin width `κ_b`; `sibling` the width
    /// `K` at which a bone's children are joined. Refused: no bones or too many, `widths` of
    /// another length, a width negative, NaN or `+∞` (caro's join has no value at `+∞`), a
    /// parent out of range, other than one root, a cycle (a bone the root does not reach), a
    /// bone with more than [`MAX_CHILDREN`] children.
    pub fn new(parents: &[Option<usize>], widths: &[f64], sibling: f64) -> Result<Tree, CutisError> {
        let n = parents.len();
        if n == 0 {
            return Err(fail("no_bones", None, None, None));
        }
        if n > MAX_BONES {
            return Err(fail("too_many_bones", None, None, Some(n as f64)));
        }
        if widths.len() != n {
            return Err(fail("widths_length", None, None, Some(widths.len() as f64)));
        }
        for (b, &w) in widths.iter().enumerate() {
            check_width(w, Some(b))?;
        }
        check_width(sibling, None)?;
        let mut children = vec![Vec::new(); n];
        let mut roots = Vec::new();
        for (b, p) in parents.iter().enumerate() {
            match *p {
                None => roots.push(b),
                Some(p) if p >= n => return Err(fail("parent_out_of_range", Some(b), None, Some(p as f64))),
                Some(p) if p == b => return Err(fail("cycle", Some(b), None, None)),
                Some(p) => children[p].push(b),
            }
        }
        if roots.len() != 1 {
            return Err(fail("root_count", None, None, Some(roots.len() as f64)));
        }
        if let Some(b) = children.iter().position(|c| c.len() > MAX_CHILDREN) {
            return Err(fail("too_many_children", Some(b), None, Some(children[b].len() as f64)));
        }
        let mut down = Vec::with_capacity(n);
        down.push(roots[0]);
        let mut at = 0;
        while at < down.len() {
            let b = down[at];
            down.extend_from_slice(&children[b]);
            at += 1;
        }
        if down.len() < n {
            let mut seen = vec![false; n];
            for &b in &down {
                seen[b] = true;
            }
            let b = seen.iter().position(|s| !s).unwrap_or(0);
            return Err(fail("cycle", Some(b), None, None));
        }
        Ok(Tree { parent: parents.to_vec(), width: widths.to_vec(), sibling, children, down })
    }

    /// How many bones.
    pub fn bones(&self) -> usize {
        self.parent.len()
    }

    /// The root bone.
    pub fn root(&self) -> usize {
        self.down[0]
    }

    /// Bone `b`'s parent (`None` for the root).
    pub fn parent(&self, b: usize) -> Option<usize> {
        self.parent[b]
    }

    /// Bone `b`'s children, in index order.
    pub fn children(&self, b: usize) -> &[usize] {
        &self.children[b]
    }

    /// Bone `b`'s skin width `κ_b`.
    pub fn width(&self, b: usize) -> f64 {
        self.width[b]
    }

    /// The sibling width `K`.
    pub fn sibling(&self) -> f64 {
        self.sibling
    }

    /// The rule's bound in the values (FABRICA section 2 (2), review 9's C2): for two value
    /// vectors, `‖Δω‖₁ ≤ C ‖ΔQ‖_∞` before reduction, with `C = Σ_{b∈A} 2/κ_b + Σ_{m_b≥2} m_b/K`,
    /// `A` the bones other than the root with an own part (under `map`) and children, `m_b` a
    /// bone's count of children. `+∞` where a width it sums is 0. Refused as [`weights`]
    /// refuses the map.
    pub fn values_bound(&self, map: &[usize]) -> Result<f64, CutisError> {
        let own = self.check_map(map)?;
        let mut c = 0.0f64;
        for b in 0..self.bones() {
            let m = self.children[b].len();
            if own[b] && m > 0 && b != self.root() {
                c += 2.0 / self.width[b];
            }
            if m >= 2 {
                c += m as f64 / self.sibling;
            }
        }
        Ok(c)
    }

    /// Checks a part → bone map; which bones have an own part.
    fn check_map(&self, map: &[usize]) -> Result<Vec<bool>, CutisError> {
        if map.len() > MAX_PARTS {
            return Err(fail("too_many_parts", None, None, Some(map.len() as f64)));
        }
        let mut own = vec![false; self.bones()];
        for (i, &b) in map.iter().enumerate() {
            if b >= self.bones() {
                return Err(fail("unmapped_part", Some(b), Some(i), None));
            }
            if b == self.root() {
                return Err(fail("part_on_root", Some(b), Some(i), None));
            }
            own[b] = true;
        }
        Ok(own)
    }
}

/// One point's weights: before reduction, after it, and quantised.
#[derive(Clone, Debug, PartialEq)]
pub struct Weights {
    /// `ω_b` for every bone, before reduction: at least 0, adding to one (to `f64` rounding).
    pub raw: Vec<f64>,
    /// `ω′_b` for every bone, after the reduction to at most [`MAX_INFLUENCES`]: at least 0,
    /// adding to one.
    pub reduced: Vec<f64>,
    /// The quantised weights' bones, by units falling, ties by bone index; a slot with no units
    /// carries bone 0 (as a mesh's unused slots do).
    pub bones: [u8; MAX_INFLUENCES],
    /// Each slot's `unorm8` units: they add to exactly 255.
    pub units: [u8; MAX_INFLUENCES],
    /// How many `ω_b` were positive before reduction.
    pub influences: usize,
    /// The fifth greatest `ω` where more than four were positive, else 0.
    pub tau: f64,
    /// `Σ_c (ω_c − τ)⁺` where more than four were positive (0 at the `0/0` point), else `None`
    /// (no reduction).
    pub denominator: Option<f64>,
    /// Whether the five greatest were equal (the `0/0` point, defined: the four of the five
    /// with the least bone indices take 1/4 each).
    pub five_way: bool,
}

/// Seeded faults of the rule, for the seeds' tests only.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Faults {
    /// The sibling width taken as 0 (FABRICA section 4: "κ_sib = 0").
    pub sibling_zero: bool,
    /// The reduction without `τ`: the four greatest kept and divided by their sum.
    pub no_tau: bool,
    /// The culled set read: a value above this reach is taken as absent (`+∞`).
    pub culled: Option<f64>,
    /// The quantisation's remainder not given out (each weight floored only).
    pub unfixed: bool,
    /// `F` read in place of `Q`.
    pub f_for_q: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const {
        std::cell::Cell::new(Faults { sibling_zero: false, no_tau: false, culled: None, unfixed: false, f_for_q: false })
    };
}

fn faults() -> Faults {
    #[cfg(test)]
    {
        FAULTS.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        Faults::default()
    }
}

/// Runs `f` with the rule's faults set to `faults` (the seeds' tests).
#[cfg(test)]
pub(crate) fn with_faults<R>(faults: Faults, f: impl FnOnce() -> R) -> R {
    let old = FAULTS.with(|c| c.replace(faults));
    let r = f();
    FAULTS.with(|c| c.set(old));
    r
}

/// The rule at one point (FABRICA section 2). `values` is caro's one interface's vector
/// ([`caro::Flesh::part_values_undivided`]: `(part, F, Q, half_width)` for every part, in
/// order, uncull'd); the rule reads each part's `Q` (in `f64`) and nothing else of it. `map[i]`
/// is part `i`'s bone in `tree`. Work: one pass over the parts and two over the bones, two of
/// caro's joins a bone, one sort of the bones.
///
/// Refused: more than [`MAX_PARTS`] parts; a part mapped to no bone of the tree, or to its
/// root (the root has no flesh); `values` not every part of `map` once in order (a culled
/// vector is refused); a value NaN or `−∞`; no finite value (a `Q` of `+∞` is past every width
/// and takes no share).
pub fn weights(values: &[(usize, f32, f32, f32)], map: &[usize], tree: &Tree) -> Result<Weights, CutisError> {
    let faults = faults();
    tree.check_map(map)?;
    if values.len() != map.len() {
        return Err(fail("parts_count", None, None, Some(values.len() as f64)));
    }
    let n = tree.bones();
    let mut own = vec![f64::INFINITY; n];
    let mut finite = false;
    for (at, &(part, f, q, _)) in values.iter().enumerate() {
        if part != at {
            return Err(fail("parts_out_of_order", None, Some(part), Some(at as f64)));
        }
        let read = if faults.f_for_q { f } else { q };
        if read.is_nan() || read == f32::NEG_INFINITY {
            return Err(fail("bad_value", Some(map[at]), Some(at), Some(f64::from(read))));
        }
        let mut v = f64::from(read);
        if faults.culled.is_some_and(|reach| v > reach) {
            v = f64::INFINITY;
        }
        finite |= v.is_finite();
        let b = map[at];
        own[b] = own[b].min(v);
    }
    if !finite {
        return Err(fail("no_finite_value", None, None, None));
    }

    // Subtree values, children before parents.
    let mut sub = own.clone();
    for &b in tree.down.iter().rev() {
        for &c in &tree.children[b] {
            sub[b] = sub[b].min(sub[c]);
        }
    }

    // Masses down the tree.
    let sibling = if faults.sibling_zero { 0.0 } else { tree.sibling };
    let root = tree.root();
    let mut mass = vec![0.0f64; n];
    mass[root] = 1.0;
    let mut raw = vec![0.0f64; n];
    let mut kid = [0.0f64; MAX_CHILDREN];
    let mut share = [0.0f64; MAX_CHILDREN];
    for &b in &tree.down {
        let m = mass[b];
        let kids = &tree.children[b];
        if kids.is_empty() {
            raw[b] = m;
            continue;
        }
        let k = kids.len();
        for (v, &c) in kid.iter_mut().zip(kids) {
            *v = sub[c];
        }
        let joined = caro::join_shares_of(&kid[..k], sibling, &mut share[..k]);
        let alpha = if b == root {
            0.0
        } else {
            let mut pair = [0.0f64; 2];
            caro::join_shares_of(&[own[b], joined], tree.width[b], &mut pair);
            pair[0]
        };
        raw[b] = m * alpha;
        let rest = m * (1.0 - alpha);
        for (&c, &g) in kids.iter().zip(&share[..k]) {
            mass[c] = rest * g;
        }
    }

    // Four influences.
    let mut order: Vec<usize> = (0..n).filter(|&b| raw[b] > 0.0).collect();
    order.sort_by(|&a, &b| raw[b].total_cmp(&raw[a]).then(a.cmp(&b)));
    let influences = order.len();
    let mut reduced = vec![0.0f64; n];
    let (mut tau, mut denominator, mut five_way) = (0.0, None, false);
    if influences <= MAX_INFLUENCES {
        reduced.copy_from_slice(&raw);
    } else if faults.no_tau {
        let sum: f64 = order[..MAX_INFLUENCES].iter().map(|&b| raw[b]).sum();
        for &b in &order[..MAX_INFLUENCES] {
            reduced[b] = raw[b] / sum;
        }
        denominator = Some(sum);
    } else {
        tau = raw[order[MAX_INFLUENCES]];
        let sum: f64 = order.iter().map(|&b| (raw[b] - tau).max(0.0)).sum();
        denominator = Some(sum);
        if sum > 0.0 {
            for &b in &order {
                reduced[b] = (raw[b] - tau).max(0.0) / sum;
            }
        } else {
            // 0/0: the five greatest are equal; sorted by weight and then bone index, the first
            // four are the four of the five with the least indices.
            five_way = true;
            for &b in &order[..MAX_INFLUENCES] {
                reduced[b] = 0.25;
            }
        }
    }

    // Quantised by largest remainders, ties by bone order.
    let mut slots: Vec<(usize, u32, f64)> = Vec::with_capacity(MAX_INFLUENCES);
    for (b, &w) in reduced.iter().enumerate() {
        if w > 0.0 {
            let x = 255.0 * w;
            let whole = floor_f64(x);
            slots.push((b, whole as u32, x - whole));
        }
    }
    if !faults.unfixed && !slots.is_empty() {
        let given: u32 = slots.iter().map(|s| s.1).sum();
        let mut left = 255u32.saturating_sub(given);
        let mut by_rest: Vec<usize> = (0..slots.len()).collect();
        by_rest.sort_by(|&i, &j| slots[j].2.total_cmp(&slots[i].2).then(slots[i].0.cmp(&slots[j].0)));
        let mut at = 0;
        while left > 0 {
            slots[by_rest[at % by_rest.len()]].1 += 1;
            left -= 1;
            at += 1;
        }
    }
    slots.retain(|s| s.1 > 0);
    slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut bones = [0u8; MAX_INFLUENCES];
    let mut units = [0u8; MAX_INFLUENCES];
    for (i, s) in slots.iter().take(MAX_INFLUENCES).enumerate() {
        bones[i] = s.0 as u8;
        units[i] = s.1.min(255) as u8;
    }
    Ok(Weights { raw, reduced, bones, units, influences, tau, denominator, five_way })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator (the tests' own; no clock, no platform maths).
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.next()
        }
        fn below(&mut self, n: usize) -> usize {
            ((self.next() * n as f64) as usize).min(n - 1)
        }
    }

    /// The vector caro's interface gives, with `F = Q` (a divisor of 1 everywhere).
    fn vals(q: &[f64]) -> Vec<(usize, f32, f32, f32)> {
        q.iter().enumerate().map(|(i, &v)| (i, v as f32, v as f32, 0.0)).collect()
    }

    fn l1(a: &[f64], b: &[f64]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum()
    }

    fn sup(a: &[f64], b: &[f64]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
    }

    /// The `Q` the rule reads, from the vector (as `f64`).
    fn read(v: &[(usize, f32, f32, f32)]) -> Vec<f64> {
        v.iter().map(|t| f64::from(t.2)).collect()
    }

    /// The figure's eighteen bones (FABRICA section 1) and the person's 21 parts on them
    /// (`clavicle_*` → `chest`, `sole_*` → `foot_*`), with the widths of section 2 (the knee
    /// 29.7 mm, the elbow 22.0, the wrist 7.7, the hips 41, the shoulders 23, the trunk's,
    /// the neck's and the ankle's estimates 8 to 10) and `K` = 0.02 m. Bones: 0 root, 1 hips,
    /// 2 spine, 3 chest, 4 neck, 5 head, 6/7 upperarm, 8/9 forearm, 10/11 hand, 12/13 thigh,
    /// 14/15 shin, 16/17 foot.
    fn person() -> (Tree, Vec<usize>) {
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(3),
            Some(3),
            Some(6),
            Some(7),
            Some(8),
            Some(9),
            Some(1),
            Some(1),
            Some(12),
            Some(13),
            Some(14),
            Some(15),
        ];
        let widths = [
            0.0, 0.041, 0.008, 0.023, 0.010, 0.0, 0.022, 0.022, 0.0077, 0.0077, 0.0, 0.0, 0.0297, 0.0297, 0.009, 0.009, 0.0, 0.0,
        ];
        let tree = Tree::new(&parents, &widths, 0.02).unwrap();
        // Parts: hips, spine, chest, clavicle_l, clavicle_r, neck, head, upperarm_l/r,
        // forearm_l/r, hand_l/r, thigh_l/r, shin_l/r, foot_l/r, sole_l/r.
        let map = vec![1, 2, 3, 3, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 16, 17];
        (tree, map)
    }

    /// The person's mirror: bone and part permutations (`_l` ↔ `_r`).
    fn mirror_bone(b: usize) -> usize {
        if b >= 6 {
            if b.is_multiple_of(2) {
                b + 1
            } else {
                b - 1
            }
        } else {
            b
        }
    }
    fn mirror_part(i: usize) -> usize {
        match i {
            3 => 4,
            4 => 3,
            7..=20 => {
                if i % 2 == 1 {
                    i + 1
                } else {
                    i - 1
                }
            }
            _ => i,
        }
    }

    /// `‖Δω‖₁ / (C ‖ΔQ‖_∞)` between two value vectors (before reduction): at most 1 by
    /// section 2 (2). `c` is the tree's bound with the design's widths.
    fn values_ratio(tree: &Tree, map: &[usize], c: f64, a: &[(usize, f32, f32, f32)], b: &[(usize, f32, f32, f32)]) -> f64 {
        let wa = weights(a, map, tree).unwrap();
        let wb = weights(b, map, tree).unwrap();
        let dq = sup(&read(a), &read(b));
        let dw = l1(&wa.raw, &wb.raw);
        if dq == 0.0 {
            return if dw == 0.0 { 0.0 } else { f64::INFINITY };
        }
        dw / (c * dq)
    }

    /// Sum and sign at one point: before reduction, after it, quantised.
    fn sum_and_sign(w: &Weights, tree: &Tree) {
        assert!(w.raw.iter().all(|&x| x >= 0.0));
        assert!((w.raw.iter().sum::<f64>() - 1.0).abs() < 1e-12, "{:?}", w.raw);
        assert!(w.reduced.iter().all(|&x| x >= 0.0));
        assert!((w.reduced.iter().sum::<f64>() - 1.0).abs() < 1e-12, "{:?}", w.reduced);
        assert!(w.reduced.iter().filter(|&&x| x > 0.0).count() <= MAX_INFLUENCES);
        assert_eq!(w.units.iter().map(|&u| u32::from(u)).sum::<u32>(), 255);
        for (&b, &u) in w.bones.iter().zip(&w.units) {
            assert!((b as usize) < tree.bones());
            assert!(u == 0 || b as usize != tree.root(), "a positive weight on the root");
        }
        assert_eq!(w.raw[tree.root()], 0.0);
    }

    #[test]
    fn bad_input_is_refused_by_name() {
        let code = |r: Result<Tree, CutisError>| r.unwrap_err().code;
        assert_eq!(code(Tree::new(&[], &[], 0.02)), "no_bones");
        assert_eq!(code(Tree::new(&vec![Some(0); 256], &[0.0; 256], 0.02)), "too_many_bones");
        assert_eq!(code(Tree::new(&[None, Some(0)], &[0.0], 0.02)), "widths_length");
        assert_eq!(code(Tree::new(&[None, Some(0)], &[0.0, -0.001], 0.02)), "bad_width");
        assert_eq!(code(Tree::new(&[None, Some(0)], &[0.0, f64::NAN], 0.02)), "bad_width");
        assert_eq!(code(Tree::new(&[None, Some(0)], &[0.0, 0.01], f64::NAN)), "bad_width");
        assert_eq!(code(Tree::new(&[None, Some(0)], &[0.0, 0.01], -1.0)), "bad_width");
        assert_eq!(code(Tree::new(&[None, Some(0)], &[0.0, 0.01], f64::INFINITY)), "bad_width");
        assert_eq!(code(Tree::new(&[None, Some(5)], &[0.0, 0.01], 0.02)), "parent_out_of_range");
        assert_eq!(code(Tree::new(&[None, None], &[0.0, 0.01], 0.02)), "root_count");
        assert_eq!(code(Tree::new(&[None, Some(1)], &[0.0, 0.01], 0.02)), "cycle");
        let cyc = Tree::new(&[None, Some(0), Some(3), Some(2)], &[0.0; 4], 0.02).unwrap_err();
        assert_eq!((cyc.code, cyc.bone), ("cycle", Some(2)));
        let mut wide = vec![Some(0); 66];
        wide[0] = None;
        assert_eq!(code(Tree::new(&wide, &[0.0; 66], 0.02)), "too_many_children");

        let tree = Tree::new(&[None, Some(0), Some(1)], &[0.0, 0.01, 0.0], 0.02).unwrap();
        let w = |v: &[(usize, f32, f32, f32)], map: &[usize]| weights(v, map, &tree).unwrap_err();
        let unmapped = w(&vals(&[0.0, 0.0]), &[1, 3]);
        assert_eq!((unmapped.code, unmapped.part), ("unmapped_part", Some(1)));
        assert_eq!(w(&vals(&[0.0, 0.0]), &[1, 0]).code, "part_on_root");
        assert_eq!(w(&vals(&[0.0]), &[1, 2]).code, "parts_count");
        let mut swapped = vals(&[0.0, 0.0]);
        swapped.swap(0, 1);
        assert_eq!(w(&swapped, &[1, 2]).code, "parts_out_of_order");
        assert_eq!(w(&vals(&[0.0, f64::NAN]), &[1, 2]).code, "bad_value");
        assert_eq!(w(&vals(&[0.0, f64::NEG_INFINITY]), &[1, 2]).code, "bad_value");
        assert_eq!(w(&vals(&[f64::INFINITY, f64::INFINITY]), &[1, 2]).code, "no_finite_value");
        assert_eq!(w(&vals(&[0.0; 65]), &[1; 65]).code, "too_many_parts");
        assert_eq!(tree.values_bound(&[1, 3]).unwrap_err().code, "unmapped_part");
        // A Q of +∞ is past every width: taken, with no share.
        let far = weights(&vals(&[0.0, f64::INFINITY]), &[1, 2], &tree).unwrap();
        assert_eq!((far.raw[1], far.raw[2]), (1.0, 0.0));
    }

    #[test]
    fn weights_are_non_negative_and_add_to_one_on_random_trees() {
        let mut g = Lcg(7);
        for _ in 0..200 {
            let n = 2 + g.below(29);
            let parents: Vec<Option<usize>> = (0..n).map(|b| if b == 0 { None } else { Some(g.below(b)) }).collect();
            let widths: Vec<f64> = (0..n).map(|_| g.range(0.002, 0.05)).collect();
            let tree = Tree::new(&parents, &widths, 0.02).unwrap();
            let parts = 1 + g.below(40);
            let map: Vec<usize> = (0..parts).map(|_| 1 + g.below(n - 1)).collect();
            for _ in 0..50 {
                let mut q: Vec<f64> = (0..parts).map(|_| g.range(-0.02, 0.08)).collect();
                // Exact ties now and then.
                if parts > 1 && g.next() < 0.3 {
                    q[1] = q[0];
                }
                let w = weights(&vals(&q), &map, &tree).unwrap();
                sum_and_sign(&w, &tree);
            }
        }
    }

    /// Placed segments on the person (T10): a sibling tie at the hips (the crotch), one at
    /// the chest (the armpit), own against children at the knee, and two parts on one bone
    /// (the chest's and a clavicle's). Each is a base vector and a direction; the segment runs
    /// through the tie in steps of `step` (at most 20 µm in `Q`).
    fn placed() -> Vec<(Vec<f64>, Vec<f64>)> {
        let far = 0.1;
        let mut out = Vec::new();
        // The crotch: the thighs tie, the hips' own and the spine far.
        let mut q = vec![far; 21];
        (q[13], q[14]) = (0.0, 0.0);
        let mut d = vec![0.0; 21];
        (d[13], d[14]) = (1.0, -1.0);
        out.push((q, d));
        // The armpit: the neck's subtree and the left upper arm tie at the chest.
        let mut q = vec![far; 21];
        (q[5], q[7]) = (0.005, 0.005);
        let mut d = vec![0.0; 21];
        (d[5], d[7]) = (-1.0, 1.0);
        out.push((q, d));
        // The knee: the thigh's own and the shin's subtree.
        let mut q = vec![far; 21];
        (q[13], q[15]) = (0.003, 0.003);
        let mut d = vec![0.0; 21];
        (d[13], d[15]) = (1.0, -0.5);
        out.push((q, d));
        // Two parts on the chest: its own and the left clavicle's (a kink, not a step).
        let mut q = vec![far; 21];
        (q[2], q[3], q[1]) = (0.004, 0.004, 0.006);
        let mut d = vec![0.0; 21];
        (d[2], d[3]) = (1.0, -1.0);
        out.push((q, d));
        out
    }

    /// The worst `‖Δω‖₁ / (C ‖ΔQ‖_∞)` over the placed segments (41 steps of 20 µm in `Q`
    /// through each tie) and `random` random segments of at most 20 µm.
    fn worst_values_ratio(random: usize) -> f64 {
        let (tree, map) = person();
        let c = tree.values_bound(&map).unwrap();
        let mut worst = 0.0f64;
        for (q, d) in placed() {
            let at = |t: f64| vals(&q.iter().zip(&d).map(|(x, y)| x + t * y).collect::<Vec<_>>());
            for i in -20..20 {
                let (a, b) = (at(f64::from(i) * 2e-5 + 1e-5), at(f64::from(i + 1) * 2e-5 + 1e-5));
                worst = worst.max(values_ratio(&tree, &map, c, &a, &b));
            }
        }
        let mut g = Lcg(11);
        for _ in 0..random {
            let q: Vec<f64> = (0..21).map(|_| g.range(-0.01, 0.06)).collect();
            let p: Vec<f64> = q.iter().map(|x| x + g.range(-1e-5, 1e-5)).collect();
            worst = worst.max(values_ratio(&tree, &map, c, &vals(&q), &vals(&p)));
        }
        worst
    }

    #[test]
    fn continuity_holds_in_the_values() {
        let (tree, map) = person();
        let c = tree.values_bound(&map).unwrap();
        // C on the person: 2/κ over hips, spine, chest, neck, upper arms, forearms, thighs,
        // shins; 3/K at the hips and at the chest.
        let expect = 2.0 / 0.041 + 2.0 / 0.008 + 2.0 / 0.023 + 2.0 / 0.010 + 2.0 * (2.0 / 0.022 + 2.0 / 0.0077 + 2.0 / 0.0297 + 2.0 / 0.009) + 6.0 / 0.02;
        assert!((c - expect).abs() < 1e-9 * expect, "{c} against {expect}");
        let worst = worst_values_ratio(10_000);
        // Measured 0.114 (a random segment; 0.058 over the placed ones alone); the bound is 1.
        assert!(worst <= 1.0 + 1e-9, "‖Δω‖₁ over C‖ΔQ‖∞: {worst}");
        assert!(worst > 0.0);
    }

    #[test]
    fn seed_sibling_width_zero_fails_the_values_check_at_the_tie() {
        let worst = with_faults(Faults { sibling_zero: true, ..Faults::default() }, || worst_values_ratio(0));
        assert!(worst > 1.0, "the seed passed: {worst}");
    }

    #[test]
    fn seed_the_culled_set_fails_where_a_part_leaves_it() {
        // The hips' own at 0.10, the left thigh's subtree crossing the reach 0.11 (the others
        // far): at the reach the thigh still has a share (κ_hips 41 mm), so dropping it is a step.
        let (tree, map) = person();
        let c = tree.values_bound(&map).unwrap();
        let reach = 0.11;
        let mut q = vec![0.3; 21];
        q[0] = 0.10;
        let at = |t: f64| {
            let mut v = q.clone();
            v[13] = reach + t;
            vals(&v)
        };
        let ratio = |f: Faults| with_faults(f, || values_ratio(&tree, &map, c, &at(-1e-5), &at(1e-5)));
        assert!(ratio(Faults::default()) <= 1.0, "the rule failed its own check");
        let seeded = ratio(Faults { culled: Some(reach), ..Faults::default() });
        assert!(seeded > 1.0, "the seed passed: {seeded}");
    }

    /// The reduction's own bound between two points: with `n = (ω − τ)⁺` and `D = Σ n`
    /// (`D = 1` where nothing was reduced, as `τ = 0` and `Σ ω = 1` there),
    /// `‖n/D − n′/D′‖₁ ≤ ‖Δn‖₁/D + |ΔD|/D ≤ 2‖Δn‖₁/D`, and `‖Δn‖₁ ≤ ‖Δω‖₁ + 8 |Δτ|` (at most
    /// four positive at each end; the positive part and the fifth greatest are 1-Lipschitz),
    /// `|Δτ| ≤ ‖Δω‖_∞`; taking the lesser `D`. The test's own bound: FABRICA section 4 asks the
    /// reduced weights to change "by no more than the bound" and states no bound after reduction.
    fn reduction_ratio(a: &Weights, b: &Weights) -> f64 {
        let d = a.denominator.unwrap_or(1.0).min(b.denominator.unwrap_or(1.0));
        let bound = 2.0 * (l1(&a.raw, &b.raw) + 8.0 * sup(&a.raw, &b.raw)) / d;
        let moved = l1(&a.reduced, &b.reduced);
        if moved <= 1e-12 {
            return 0.0;
        }
        moved / bound
    }

    /// Five leaves under the root, one part each: the five-way body of T9.
    fn five() -> (Tree, Vec<usize>) {
        let tree = Tree::new(&[None, Some(0), Some(0), Some(0), Some(0), Some(0)], &[0.0; 6], 0.02).unwrap();
        (tree, vec![1, 2, 3, 4, 5])
    }

    /// Along a segment where the fourth and the fifth greatest exchange (bones 4 and 5).
    fn worst_exchange_ratio() -> f64 {
        let (tree, map) = five();
        let at = |t: f64| vals(&[0.0, 0.001, 0.002, 0.003 + t, 0.003 - t]);
        let mut worst = 0.0f64;
        for i in -20..20 {
            let a = weights(&at(f64::from(i) * 1e-6 + 5e-7), &map, &tree).unwrap();
            let b = weights(&at(f64::from(i + 1) * 1e-6 + 5e-7), &map, &tree).unwrap();
            assert!(a.influences == 5 && b.influences == 5);
            worst = worst.max(reduction_ratio(&a, &b));
        }
        worst
    }

    #[test]
    fn the_reduction_after_it() {
        let (tree, map) = five();
        // The 0/0 point: the five equal, the four with the least indices take 1/4 each.
        let w = weights(&vals(&[0.003; 5]), &map, &tree).unwrap();
        sum_and_sign(&w, &tree);
        assert!(w.five_way && w.influences == 5 && w.denominator == Some(0.0));
        assert_eq!(w.reduced, vec![0.0, 0.25, 0.25, 0.25, 0.25, 0.0]);
        assert_eq!((w.bones, w.units), ([1, 2, 3, 4], [64, 64, 64, 63]));
        // Deterministic: the same bits every time.
        let again = weights(&vals(&[0.003; 5]), &map, &tree).unwrap();
        assert_eq!(again, w);
        assert!(w.raw.iter().zip(&again.raw).all(|(a, b)| a.to_bits() == b.to_bits()));

        // Through the 0/0 point the reduced weights jump (T9: a point of discontinuity), and
        // away from it, farther than 1e-6 in Q, they hold the reduction's bound.
        let dir = [2.0, 1.0, 0.0, -1.0, -2.0];
        let at = |t: f64| vals(&dir.iter().map(|d| 0.003 + t * d).collect::<Vec<_>>());
        let (below, above) = (weights(&at(-1e-7), &map, &tree).unwrap(), weights(&at(1e-7), &map, &tree).unwrap());
        assert!(l1(&below.reduced, &above.reduced) > 1.0, "no jump at the 0/0 point");
        for i in 1..20 {
            for s in [-1.0, 1.0] {
                let a = weights(&at(s * f64::from(i) * 1e-6), &map, &tree).unwrap();
                let b = weights(&at(s * f64::from(i + 1) * 1e-6), &map, &tree).unwrap();
                sum_and_sign(&a, &tree);
                assert!(!a.five_way);
                assert!(reduction_ratio(&a, &b) <= 1.0 + 1e-9);
            }
        }
        // Where the fourth and fifth exchange the reduction is continuous.
        let worst = worst_exchange_ratio();
        assert!(worst <= 1.0 + 1e-9, "{worst}");
    }

    #[test]
    fn seed_the_reduction_without_tau_fails_after_it() {
        let worst = with_faults(Faults { no_tau: true, ..Faults::default() }, worst_exchange_ratio);
        assert!(worst > 1.0, "the seed passed: {worst}");
    }

    #[test]
    fn quantised_weights_add_to_255_and_the_seed_does_not() {
        let tree = Tree::new(&[None, Some(0), Some(0), Some(0), Some(0)], &[0.0; 5], 0.02).unwrap();
        let map = [1, 2, 3, 4];
        let w = weights(&vals(&[0.0; 4]), &map, &tree).unwrap();
        assert_eq!((w.bones, w.units), ([1, 2, 3, 4], [64, 64, 64, 63]));
        let seeded = with_faults(Faults { unfixed: true, ..Faults::default() }, || weights(&vals(&[0.0; 4]), &map, &tree).unwrap());
        assert_ne!(seeded.units.iter().map(|&u| u32::from(u)).sum::<u32>(), 255, "the seed passed");
    }

    #[test]
    fn mirrored_values_give_mirrored_weights() {
        let (tree, map) = person();
        let mut g = Lcg(3);
        for _ in 0..2_000 {
            let q: Vec<f64> = (0..21).map(|_| g.range(-0.01, 0.06)).collect();
            let m: Vec<f64> = (0..21).map(|i| q[mirror_part(i)]).collect();
            let (a, b) = (weights(&vals(&q), &map, &tree).unwrap(), weights(&vals(&m), &map, &tree).unwrap());
            if a.five_way || b.five_way {
                continue;
            }
            for bone in 0..tree.bones() {
                assert!((a.raw[bone] - b.raw[mirror_bone(bone)]).abs() < 1e-12);
                assert!((a.reduced[bone] - b.reduced[mirror_bone(bone)]).abs() < 1e-12);
            }
            // Quantised alike away from a tie of fractional parts.
            let rests: Vec<f64> = a.reduced.iter().filter(|&&w| w > 0.0).map(|&w| 255.0 * w - floor_f64(255.0 * w)).collect();
            let tie = rests.iter().enumerate().any(|(i, x)| rests[i + 1..].iter().any(|y| (x - y).abs() < 1e-9));
            if !tie {
                let pairs = |w: &Weights, flip: bool| {
                    let mut p: Vec<(usize, u8)> = w.bones.iter().zip(&w.units).filter(|s| *s.1 > 0).map(|(&b, &u)| (if flip { mirror_bone(b as usize) } else { b as usize }, u)).collect();
                    p.sort();
                    p
                };
                assert_eq!(pairs(&a, false), pairs(&b, true));
            }
        }
    }

    #[test]
    fn a_far_value_has_share_zero_with_a_kink_not_a_cut() {
        // A chain: root, a (own 0), b; b's weight is clamp(1/2 + (U − V)/(2κ)).
        // κ = 1/64 m, exact in f32, so that the value read at κ is κ.
        let kappa = 0.015625;
        let tree = Tree::new(&[None, Some(0), Some(1)], &[0.0, kappa, 0.0], 0.02).unwrap();
        let map = [1, 2];
        let c = tree.values_bound(&map).unwrap();
        let wb = |v: f64| weights(&vals(&[0.0, v]), &map, &tree).unwrap().raw[2];
        for i in 0..50 {
            let v = kappa + f64::from(i) * 1e-4;
            assert_eq!(wb(v), 0.0, "a value κ or more above has a share");
        }
        let h = 1e-4;
        assert!((wb(kappa - h) - h / (2.0 * kappa)).abs() < 1e-6);
        // A kink: the slope is −1/(2κ) below κ and 0 above.
        let below = (wb(kappa - h) - wb(kappa - 2.0 * h)) / h;
        let above = (wb(kappa + 2.0 * h) - wb(kappa + h)) / h;
        assert!((below + 1.0 / (2.0 * kappa)).abs() < 1e-3 && above == 0.0);
        // Not a cut: the values' check holds across it.
        for i in -10..10 {
            let a = vals(&[0.0, kappa + f64::from(i) * 2e-5]);
            let b = vals(&[0.0, kappa + f64::from(i + 1) * 2e-5]);
            assert!(values_ratio(&tree, &map, c, &a, &b) <= 1.0);
        }
    }

    #[test]
    fn equal_values_split_half_and_the_ramp_has_its_closed_form() {
        let kappa = 0.025;
        let tree = Tree::new(&[None, Some(0), Some(1)], &[0.0, kappa, 0.0], 0.02).unwrap();
        let map = [1, 2];
        let w = weights(&vals(&[0.004, 0.004]), &map, &tree).unwrap();
        assert_eq!((w.raw[1], w.raw[2]), (0.5, 0.5));
        assert_eq!((w.bones, w.units), ([1, 2, 0, 0], [128, 127, 0, 0]));
        let closed = |u: f64, v: f64| (0.5 + (u - v) / (2.0 * kappa)).clamp(0.0, 1.0);
        let mut g = Lcg(5);
        for _ in 0..1_000 {
            let (u, v) = (g.range(-0.01, 0.04), g.range(-0.01, 0.04));
            let q = vals(&[u, v]);
            let (u, v) = (f64::from(q[0].2), f64::from(q[1].2));
            let w = weights(&q, &map, &tree).unwrap();
            assert!((w.raw[2] - closed(u, v)).abs() < 1e-12);
            assert!((w.raw[1] - (1.0 - closed(u, v))).abs() < 1e-12);
        }
    }

    #[test]
    fn seed_f_read_for_q_misses_the_ramps_closed_form() {
        // The child's part has a divisor of 1.8 (`F = Q / 1.8`); its `Q` is what the ramp's
        // closed form is written in.
        let kappa = 0.025;
        let tree = Tree::new(&[None, Some(0), Some(1)], &[0.0, kappa, 0.0], 0.02).unwrap();
        let map = [1, 2];
        let (u, v) = (0.0f32, 0.01f32);
        let q = [(0, u, u, 0.0), (1, v / 1.8, v, 0.0)];
        let closed = (0.5 + (f64::from(u) - f64::from(v)) / (2.0 * kappa)).clamp(0.0, 1.0);
        assert!((weights(&q, &map, &tree).unwrap().raw[2] - closed).abs() < 1e-12);
        let seeded = with_faults(Faults { f_for_q: true, ..Faults::default() }, || weights(&q, &map, &tree).unwrap().raw[2]);
        assert!((seeded - closed).abs() > 1e-3, "the seed passed");
    }

    #[test]
    fn a_bones_own_surface_far_from_every_other_gets_that_bone_whole() {
        // A three-bone chain a → b → c under the root (T10's hand-made case, on plain values): a
        // point on one bone's surface (`Q = 0`) where every other part reads more than the
        // greatest width above it gives that bone 255. Judged by the widths alone, not by the
        // rule's own condition. (A chain: no join of siblings, which dips under its least by up
        // to `K/2` and so would ask a wider gap.)
        let tree = Tree::new(&[None, Some(0), Some(1), Some(2)], &[0.0, 0.03, 0.02, 0.0], 0.015).unwrap();
        let map = [1, 2, 3];
        let gap = 0.031;
        let mut g = Lcg(9);
        for _ in 0..500 {
            for own in 0..3 {
                let q: Vec<f64> = (0..3).map(|i| if i == own { 0.0 } else { gap + g.range(0.0, 0.05) }).collect();
                let w = weights(&vals(&q), &map, &tree).unwrap();
                assert_eq!((w.bones[0] as usize, w.units[0]), (map[own], 255), "{q:?}");
                // And the next part within half the least width: not whole.
                let mut near = q.clone();
                near[(own + 1) % 3] = 0.01;
                let w = weights(&vals(&near), &map, &tree).unwrap();
                assert!(w.raw[map[own]] < 1.0, "{near:?}");
            }
        }
    }
}
