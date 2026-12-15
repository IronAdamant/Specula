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
use crate::math3::V3;

/// The most bones a tree may have: a rig's (`rig.rs`), whose bone indices are `u8`.
pub const MAX_BONES: usize = 255;
/// The most parts the rule reads: caro's ([`caro::MAX_PARTS`]).
pub const MAX_PARTS: usize = caro::MAX_PARTS;
/// The most children a bone may have: caro's join reads at most [`caro::MAX_PARTS`] values.
pub const MAX_CHILDREN: usize = caro::MAX_PARTS;
/// The most bones a vertex is bound to after reduction.
pub const MAX_INFLUENCES: usize = 4;
/// Work units ([`crate::work`], ≈ ns on one reference core) charged per vertex bound by
/// [`bind_positions`]: evaluating every part's undivided value and propagating masses down the
/// bone tree.
pub const CUTIS_VERTEX: u64 = 3_000;

/// Work units [`bind_positions`] charges for `vertices` vertices.
pub fn bind_positions_work(vertices: usize) -> u64 {
    (vertices as u64).saturating_mul(CUTIS_VERTEX)
}

/// Why the rule refused its input: a code, the bone or part it is about, and the number that
/// failed.
#[derive(Clone, Debug, PartialEq)]
pub struct CutisError {
    /// `no_bones`, `too_many_bones`, `widths_length`, `bad_width`, `parent_out_of_range`,
    /// `root_count`, `cycle`, `too_many_children`, `too_many_parts`, `unmapped_part`,
    /// `part_on_root`, `parts_count`, `parts_out_of_order`, `bad_value`, `no_finite_value`,
    /// `work_limit` or `cancelled`.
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
    /// Own against children read on the least child's subtree value in place of the children's
    /// join `V_b` (review 11's seed S1).
    pub least_child: bool,
    /// `τ` taken as the fourth greatest in place of the fifth (review 11's seed S2).
    pub tau_fourth: bool,
}

#[cfg(test)]
thread_local! {
    static FAULTS: std::cell::Cell<Faults> = const {
        std::cell::Cell::new(Faults {
            sibling_zero: false,
            no_tau: false,
            culled: None,
            unfixed: false,
            f_for_q: false,
            least_child: false,
            tau_fourth: false,
        })
    };
}

#[cfg(test)]
static FAULTS_ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[inline]
fn faults() -> Faults {
    #[cfg(test)]
    {
        if FAULTS_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return Faults::default();
        }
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
    FAULTS_ACTIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let old = FAULTS.with(|c| c.replace(faults));
    struct Restore(Faults);
    impl Drop for Restore {
        fn drop(&mut self) {
            FAULTS.with(|c| c.set(self.0));
            FAULTS_ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _restore = Restore(old);
    f()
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
            let children = if faults.least_child { kid[..k].iter().copied().fold(f64::INFINITY, f64::min) } else { joined };
            caro::join_shares_of(&[own[b], children], tree.width[b], &mut pair);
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
        tau = raw[order[if faults.tau_fourth { MAX_INFLUENCES - 1 } else { MAX_INFLUENCES }]];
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

/// Reusable scratch buffers for [`bind_positions`] so binding a whole mesh performs zero per-vertex
/// allocations while computing the exact same floating-point operations as [`weights`].
struct BindScratch {
    own: Vec<f64>,
    sub: Vec<f64>,
    mass: Vec<f64>,
    raw: Vec<f64>,
    reduced: Vec<f64>,
    order: Vec<usize>,
    slots: Vec<(usize, u32, f64)>,
    by_rest: Vec<usize>,
}

impl BindScratch {
    fn new(bones: usize) -> Self {
        Self {
            own: vec![f64::INFINITY; bones],
            sub: vec![f64::INFINITY; bones],
            mass: vec![0.0; bones],
            raw: vec![0.0; bones],
            reduced: vec![0.0; bones],
            order: Vec::with_capacity(bones),
            slots: Vec::with_capacity(MAX_INFLUENCES),
            by_rest: Vec::with_capacity(MAX_INFLUENCES),
        }
    }

    /// Evaluates one vertex's quantised `(bones, units)`, bit-identical to [`weights`].
    fn bind_one(&mut self, values: &[(usize, f32, f32, f32)], map: &[usize], tree: &Tree, faults: Faults) -> Result<([u8; MAX_INFLUENCES], [u8; MAX_INFLUENCES]), CutisError> {
        let n = tree.bones();
        self.own.fill(f64::INFINITY);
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
            self.own[b] = self.own[b].min(v);
        }
        if !finite {
            return Err(fail("no_finite_value", None, None, None));
        }

        // Subtree values, children before parents.
        self.sub.copy_from_slice(&self.own);
        for &b in tree.down.iter().rev() {
            for &c in &tree.children[b] {
                self.sub[b] = self.sub[b].min(self.sub[c]);
            }
        }

        // Masses down the tree.
        let sibling = if faults.sibling_zero { 0.0 } else { tree.sibling };
        let root = tree.root();
        self.mass.fill(0.0);
        self.mass[root] = 1.0;
        self.raw.fill(0.0);
        let mut kid = [0.0f64; MAX_CHILDREN];
        let mut share = [0.0f64; MAX_CHILDREN];
        for &b in &tree.down {
            let m = self.mass[b];
            let kids = &tree.children[b];
            if kids.is_empty() {
                self.raw[b] = m;
                continue;
            }
            let k = kids.len();
            for (v, &c) in kid.iter_mut().zip(kids) {
                *v = self.sub[c];
            }
            let joined = caro::join_shares_of(&kid[..k], sibling, &mut share[..k]);
            let alpha = if b == root {
                0.0
            } else {
                let mut pair = [0.0f64; 2];
                let children = if faults.least_child { kid[..k].iter().copied().fold(f64::INFINITY, f64::min) } else { joined };
                caro::join_shares_of(&[self.own[b], children], tree.width[b], &mut pair);
                pair[0]
            };
            self.raw[b] = m * alpha;
            let rest = m * (1.0 - alpha);
            for (&c, &g) in kids.iter().zip(&share[..k]) {
                self.mass[c] = rest * g;
            }
        }

        // Four influences.
        self.order.clear();
        self.order.extend((0..n).filter(|&b| self.raw[b] > 0.0));
        self.order.sort_by(|&a, &b| self.raw[b].total_cmp(&self.raw[a]).then(a.cmp(&b)));
        let influences = self.order.len();
        self.reduced.fill(0.0);
        if influences <= MAX_INFLUENCES {
            self.reduced.copy_from_slice(&self.raw);
        } else if faults.no_tau {
            let sum: f64 = self.order[..MAX_INFLUENCES].iter().map(|&b| self.raw[b]).sum();
            for &b in &self.order[..MAX_INFLUENCES] {
                self.reduced[b] = self.raw[b] / sum;
            }
        } else {
            let tau = self.raw[self.order[if faults.tau_fourth { MAX_INFLUENCES - 1 } else { MAX_INFLUENCES }]];
            let sum: f64 = self.order.iter().map(|&b| (self.raw[b] - tau).max(0.0)).sum();
            if sum > 0.0 {
                for &b in &self.order {
                    self.reduced[b] = (self.raw[b] - tau).max(0.0) / sum;
                }
            } else {
                for &b in &self.order[..MAX_INFLUENCES] {
                    self.reduced[b] = 0.25;
                }
            }
        }

        // Quantised by largest remainders, ties by bone order.
        self.slots.clear();
        for (b, &w) in self.reduced.iter().enumerate() {
            if w > 0.0 {
                let x = 255.0 * w;
                let whole = floor_f64(x);
                self.slots.push((b, whole as u32, x - whole));
            }
        }
        if !faults.unfixed && !self.slots.is_empty() {
            let given: u32 = self.slots.iter().map(|s| s.1).sum();
            let mut left = 255u32.saturating_sub(given);
            self.by_rest.clear();
            self.by_rest.extend(0..self.slots.len());
            self.by_rest.sort_by(|&i, &j| self.slots[j].2.total_cmp(&self.slots[i].2).then(self.slots[i].0.cmp(&self.slots[j].0)));
            let mut at = 0;
            while left > 0 {
                let idx = self.by_rest[at % self.by_rest.len()];
                self.slots[idx].1 += 1;
                left -= 1;
                at += 1;
            }
        }
        self.slots.retain(|s| s.1 > 0);
        self.slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut bones = [0u8; MAX_INFLUENCES];
        let mut units = [0u8; MAX_INFLUENCES];
        for (i, s) in self.slots.iter().take(MAX_INFLUENCES).enumerate() {
            bones[i] = s.0 as u8;
            units[i] = s.1.min(255) as u8;
        }
        Ok((bones, units))
    }
}

/// Quantised skinning buffers `(joints, weights)` for a mesh, matching `MeshData`.
pub type BoundSkin = (Vec<[u8; 4]>, Vec<[u8; 4]>);

/// Species-agnostic skin binding for a mesh's `positions`: evaluates each vertex on `flesh` via
/// [`caro::Flesh::part_values_undivided`] and propagates masses down `tree` using part→bone `map`.
///
/// Charges [`CUTIS_VERTEX`] work units per vertex against [`crate::work::MAX_BUILD`] (checked up
/// front, before allocating) and polls [`crate::work::cancelled`]. Every returned vertex has
/// `units` summing to exactly 255, with bone 0 (the root) always having weight 0; results are
/// bit-identical to calling [`weights`] per vertex.
pub fn bind_positions(positions: &[V3], flesh: &caro::Flesh, map: &[usize], tree: &Tree) -> Result<BoundSkin, CutisError> {
    let faults = faults();
    tree.check_map(map)?;
    if flesh.parts() != map.len() {
        return Err(fail("parts_count", None, None, Some(flesh.parts() as f64)));
    }
    let work = bind_positions_work(positions.len());
    if work > crate::work::MAX_BUILD {
        return Err(fail("work_limit", None, None, Some(work as f64)));
    }
    if crate::work::cancelled() {
        return Err(fail("cancelled", None, None, None));
    }
    let mut joints = Vec::with_capacity(positions.len());
    let mut weights_out = Vec::with_capacity(positions.len());
    let mut scratch = BindScratch::new(tree.bones());
    for (idx, &p) in positions.iter().enumerate() {
        if idx & 255 == 0 && crate::work::cancelled() {
            return Err(fail("cancelled", None, None, None));
        }
        if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
            return Err(fail("bad_value", None, None, None));
        }
        let values = flesh.part_values_undivided(p);
        let (bones, units) = scratch.bind_one(&values, map, tree, faults)?;
        joints.push(bones);
        weights_out.push(units);
    }
    Ok((joints, weights_out))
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

    /// `n = (ω − τ)⁺` and `D = Σ n` at one point (`n = ω`, `D = 1` where nothing was reduced).
    fn kept(w: &Weights) -> (Vec<f64>, f64) {
        match w.denominator {
            Some(d) => (w.raw.iter().map(|&x| (x - w.tau).max(0.0)).collect(), d),
            None => (w.raw.clone(), 1.0),
        }
    }

    /// The reduction's bound between two points (FABRICA section 2 (2), "After reduction", the
    /// engine's own, review 11): `‖Δω′‖₁ ≤ (‖Δn‖₁ + |ΔD|)/D` for either end's `D`, so with the
    /// greater; the chain goes on `≤ 2‖Δn‖₁/min(D, D′) ≤ 10 ‖Δω‖₁ / min(D, D′)` (`‖Δn‖₁ ≤
    /// ‖Δω‖₁ + 8|Δτ|`, `|Δτ| ≤ ‖Δω‖_∞ ≤ ‖Δω‖₁/2`). The ratio is taken against the chain's first
    /// step, the tightest, which implies the text's `10 ‖Δω‖₁ / min(D, D′)`.
    fn reduction_ratio(a: &Weights, b: &Weights) -> f64 {
        let ((na, da), (nb, db)) = (kept(a), kept(b));
        let bound = (l1(&na, &nb) + (da - db).abs()) / da.max(db);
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
        let mut steps = 0.0f64;
        for i in 1..20 {
            for s in [-1.0, 1.0] {
                let a = weights(&at(s * f64::from(i) * 1e-6), &map, &tree).unwrap();
                let b = weights(&at(s * f64::from(i + 1) * 1e-6), &map, &tree).unwrap();
                sum_and_sign(&a, &tree);
                assert!(!a.five_way);
                steps = steps.max(reduction_ratio(&a, &b));
            }
        }
        // Where the fourth and fifth exchange the reduction is continuous.
        let worst = worst_exchange_ratio();
        // Measured against the chain's first step: 2.2e-5 on the steps near the 0/0 point, and
        // 1 at the exchange, where the first step holds with equality (the text's
        // 10 ‖Δω‖₁ / min(D, D′) is looser by the chain's factors).
        assert!(steps <= 1.0 + 1e-9, "{steps}");
        assert!(worst <= 1.0 + 1e-9, "{worst}");
    }

    #[test]
    fn seed_the_reduction_without_tau_fails_after_it() {
        let worst = with_faults(Faults { no_tau: true, ..Faults::default() }, worst_exchange_ratio);
        assert!(worst > 1.0, "the seed passed: {worst}");
    }

    /// Leaves under the root at `Q = i h` (`h` = 1/256 m, exact in `f32`), one part each, the
    /// children joined at `K = k h`. By 7.9 (7), worked by hand: with every share positive,
    /// `λ = (K + Σ d)/n` and `γ_i = (λ − d_i)/K`, so `ω_i = (λ/h − i)/k`. Each case: the `i`,
    /// `k`, `ω` as numerators over `k`, the fifth greatest's numerator, and `ω′` as numerators
    /// over their sum, with the units by largest remainders.
    /// - five, `i` = (0, 1, 2, 3, 5), `k` = 19: `λ = 6h`, `ω` = (6, 5, 4, 3, 1)/19, `τ` = 1/19,
    ///   `n` = (5, 4, 3, 2)/19, `D` = 14/19, `ω′` = (5, 4, 3, 2)/14; `255 ω′` = 91.07, 72.86,
    ///   54.64, 36.43: floors 253, the two units left to the greatest remainders (0.86, 0.64):
    ///   (91, 73, 55, 36).
    /// - six, `i` = (0, 1, 3, 4, 6, 9), `k` = 37: `λ = 10h`, `ω` = (10, 9, 7, 6, 4, 1)/37,
    ///   `τ` = 4/37, `n` = (6, 5, 3, 2)/37, `D` = 16/37, `ω′` = (6, 5, 3, 2)/16; `255 ω′` =
    ///   95.625, 79.6875, 47.8125, 31.875: floors 252, three left to 0.875, 0.8125, 0.6875:
    ///   (95, 80, 48, 32).
    type ReductionCase = (&'static [f64], f64, &'static [f64], f64, &'static [f64], [u8; 4]);
    const REDUCTION_CASES: [ReductionCase; 2] = [
        (&[0.0, 1.0, 2.0, 3.0, 5.0], 19.0, &[6.0, 5.0, 4.0, 3.0, 1.0], 1.0, &[5.0, 4.0, 3.0, 2.0, 0.0], [91, 73, 55, 36]),
        (&[0.0, 1.0, 3.0, 4.0, 6.0, 9.0], 37.0, &[10.0, 9.0, 7.0, 6.0, 4.0, 1.0], 4.0, &[6.0, 5.0, 3.0, 2.0, 0.0, 0.0], [95, 80, 48, 32]),
    ];

    /// The worst difference between the rule's values and the hand-worked ones over
    /// [`REDUCTION_CASES`] (before reduction, `τ`, `D` and after it); the units are asserted
    /// by the test, not here, so that a seed is judged by the values alone.
    fn reduction_values_miss() -> f64 {
        let h = 1.0 / 256.0;
        let mut worst = 0.0f64;
        for &(at, k, omega, tau, reduced, _) in &REDUCTION_CASES {
            let n = at.len();
            let mut parents = vec![Some(0); n + 1];
            parents[0] = None;
            let tree = Tree::new(&parents, &vec![0.0; n + 1], k * h).unwrap();
            let map: Vec<usize> = (1..=n).collect();
            let w = weights(&vals(&at.iter().map(|i| i * h).collect::<Vec<_>>()), &map, &tree).unwrap();
            let kept: f64 = reduced.iter().sum();
            worst = worst.max((w.tau - tau / k).abs());
            worst = worst.max((w.denominator.unwrap_or(f64::NAN) - kept / k).abs());
            for (i, (&o, &r)) in omega.iter().zip(reduced).enumerate() {
                worst = worst.max((w.raw[1 + i] - o / k).abs());
                worst = worst.max((w.reduced[1 + i] - r / kept).abs());
            }
        }
        worst
    }

    #[test]
    fn the_reductions_values_are_the_hand_worked_ones() {
        let miss = reduction_values_miss();
        assert!(miss < 1e-12, "{miss}");
        let h = 1.0 / 256.0;
        for &(at, k, _, _, _, units) in &REDUCTION_CASES {
            let n = at.len();
            let mut parents = vec![Some(0); n + 1];
            parents[0] = None;
            let tree = Tree::new(&parents, &vec![0.0; n + 1], k * h).unwrap();
            let map: Vec<usize> = (1..=n).collect();
            let w = weights(&vals(&at.iter().map(|i| i * h).collect::<Vec<_>>()), &map, &tree).unwrap();
            assert_eq!((w.influences, w.five_way), (n, false));
            assert_eq!((w.bones, w.units), ([1, 2, 3, 4], units));
        }
    }

    #[test]
    fn seed_tau_the_fourth_greatest_misses_the_reductions_values() {
        let miss = with_faults(Faults { tau_fourth: true, ..Faults::default() }, reduction_values_miss);
        assert!(miss > 1e-3, "the seed passed: {miss}");
    }

    /// A fork: root → `a` → `m` leaves; `a` (bone 1) and each leaf have one part, `κ_a` = 3/128 m
    /// (exact in `f32`), the sibling width `k`.
    fn fork(m: usize, k: f64) -> (Tree, Vec<usize>) {
        let mut parents = vec![Some(1); m + 2];
        (parents[0], parents[1]) = (None, Some(0));
        let mut widths = vec![0.0; m + 2];
        widths[1] = FORK_KAPPA;
        (Tree::new(&parents, &widths, k).unwrap(), (1..m + 2).collect())
    }
    const FORK_KAPPA: f64 = 0.0234375;

    /// `Q` = (0, g, …, g) on a fork of `m`.
    fn fork_values(m: usize, g: f64) -> Vec<(usize, f32, f32, f32)> {
        let mut q = vec![g; m + 1];
        q[0] = 0.0;
        vals(&q)
    }

    /// The worst difference between the rule's weights at a fork and section 2's formulas worked
    /// by hand (not by the code under test): `m` children tied at `g` join at
    /// `V = g − K(m − 1)/(2m)` (7.9 (7): `λ = K/m`, the join `λ − K/2 − m(λ²)/(2K)`), each with
    /// share `1/m`; two at `s` and `s + δ` (`δ < K`) join at `s − (K − δ)²/(4K)`, with shares
    /// `1/2 ± δ/(2K)`; own against children `α_a = clamp(1/2 + (V − U_a)/(2κ_a))`, `U_a` = 0;
    /// `ω_a = α_a`, `ω_c = (1 − α_a) γ_c`.
    fn fork_worst_miss() -> f64 {
        let kappa = FORK_KAPPA;
        let mut worst = 0.0f64;
        for (m, k) in [(2usize, 0.015625f64), (3, 0.0234375)] {
            let (tree, map) = fork(m, k);
            let dip = k * (m as f64 - 1.0) / (2.0 * m as f64);
            for at in [0.0, 0.01, 0.02, kappa + 1e-4, kappa + dip - 1e-5, kappa + dip, 0.04] {
                let v = fork_values(m, at);
                let g = f64::from(v[1].2);
                let alpha = (0.5 + (g - dip) / (2.0 * kappa)).clamp(0.0, 1.0);
                let w = weights(&v, &map, &tree).unwrap();
                worst = worst.max((w.raw[1] - alpha).abs());
                for &x in &w.raw[2..2 + m] {
                    worst = worst.max((x - (1.0 - alpha) / m as f64).abs());
                }
            }
        }
        // Two children apart by K/2.
        let k = 0.015625;
        let (tree, map) = fork(2, k);
        let v = vals(&[0.0, 0.01, 0.01 + k / 2.0]);
        let (s, d) = (f64::from(v[1].2), f64::from(v[2].2) - f64::from(v[1].2));
        let joined = s - (k - d) * (k - d) / (4.0 * k);
        let alpha = (0.5 + joined / (2.0 * kappa)).clamp(0.0, 1.0);
        let gamma = 0.5 + d / (2.0 * k);
        let w = weights(&v, &map, &tree).unwrap();
        worst = worst.max((w.raw[1] - alpha).abs());
        worst = worst.max((w.raw[2] - (1.0 - alpha) * gamma).abs());
        worst.max((w.raw[3] - (1.0 - alpha) * (1.0 - gamma)).abs())
    }

    #[test]
    fn a_forks_own_against_its_children_has_its_closed_form() {
        let miss = fork_worst_miss();
        assert!(miss < 1e-12, "{miss}");
        // Review 11's example: κ_a = 23.4375 mm, K = 15.625 mm, two children tied at κ_a + 0.1 mm:
        // ω_a = 1/2 + (κ_a + 0.1 mm − K/4)/(2κ_a) = 0.9188; 255 × 0.9188 = 234.29 and
        // 255 × 0.0406 = 10.35 twice: floors 254, the unit left to the lesser bone of the tie.
        let (tree, map) = fork(2, 0.015625);
        let w = weights(&fork_values(2, FORK_KAPPA + 1e-4), &map, &tree).unwrap();
        assert!((w.raw[1] - 0.9188).abs() < 1e-6, "{}", w.raw[1]);
        assert_eq!((w.bones, w.units), ([1, 2, 3, 0], [234, 11, 10, 0]));
        // ω_a = 1 at exactly κ_a + K/4 (7/256 m) and not 10 µm under; with three children at
        // exactly κ_a + K/3 (K = 3/128 m: 1/32 m).
        for (m, k, at) in [(2, 0.015625, 0.02734375), (3, 0.0234375, 0.03125)] {
            let (tree, map) = fork(m, k);
            let w = weights(&fork_values(m, at), &map, &tree).unwrap();
            assert_eq!((w.raw[1], w.bones[0], w.units[0]), (1.0, 1, 255), "{m} children");
            assert!(weights(&fork_values(m, at - 1e-5), &map, &tree).unwrap().raw[1] < 1.0, "{m} children");
        }
    }

    #[test]
    fn seed_own_against_the_least_child_misses_the_forks_closed_form() {
        let miss = with_faults(Faults { least_child: true, ..Faults::default() }, fork_worst_miss);
        assert!(miss > 1e-3, "the seed passed: {miss}");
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

    #[test]
    fn bind_positions_matches_weights_and_checks_bounds() {
        let ring = |t: f32, r: f32| [t, r, r];
        let bones = vec![
            caro::Bone { forms: Vec::new(), head: [0.0, 0.0, 0.0], tail: [0.0, 0.5, 0.0], side: None, square: 2.0, sections: vec![ring(0.0, 0.1), ring(1.0, 0.08)] },
            caro::Bone { forms: Vec::new(), head: [0.0, 0.5, 0.0], tail: [0.0, 1.0, 0.0], side: None, square: 2.0, sections: vec![ring(0.0, 0.08), ring(1.0, 0.06)] },
        ];
        let flesh = caro::Flesh::jointed(&bones, &[], 0.02, 0.05, &caro::joints_of(&bones, &[None, Some(0)])).unwrap();
        let tree = Tree::new(&[None, Some(0), Some(1)], &[0.0, 0.03, 0.0], 0.02).unwrap();
        let map = [1, 2];
        let pts = [[0.09, 0.25, 0.0], [0.0, 0.5, 0.08], [0.0, 0.75, -0.07], [0.0, 1.04, 0.0], [-0.08, 0.49, 0.01]];
        let (j, w) = bind_positions(&pts, &flesh, &map, &tree).unwrap();
        assert_eq!(j.len(), pts.len());
        assert_eq!(w.len(), pts.len());
        for (i, &p) in pts.iter().enumerate() {
            let ref_w = weights(&flesh.part_values_undivided(p), &map, &tree).unwrap();
            assert_eq!(j[i], ref_w.bones, "vertex {i} joints mismatch");
            assert_eq!(w[i], ref_w.units, "vertex {i} weights mismatch");
            assert_eq!(w[i].iter().map(|&u| u32::from(u)).sum::<u32>(), 255);
            for k in 0..MAX_INFLUENCES {
                assert!(w[i][k] == 0 || j[i][k] != 0, "root bone 0 got positive weight at vertex {i}");
            }
        }
        // Empty positions still validate map and part count.
        assert_eq!(bind_positions(&[], &flesh, &[1], &tree).unwrap_err().code, "parts_count");
        assert_eq!(bind_positions(&[[f32::NAN, 0.0, 0.0]], &flesh, &map, &tree).unwrap_err().code, "bad_value");
    }
}
