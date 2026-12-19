//! Independent high-precision oracle for `specula_core::dmath` (f32 functions).
//!
//! Ported from `scripts/dmath_oracle.py`. Reads lines `name arg_bits... [result_bits]` (hex f32
//! bit patterns) and checks each result against the correctly rounded (round to nearest, ties to
//! even) f32 value computed with 512-bit binary floating-point (~154 decimal digits, with 1024-bit
//! refinement near midpoints and exact rationals for integer powers and `log2` of powers of two).
//!
//! ```text
//! cargo test -p specula-core --release dmath::tests::exhaustive -- --ignored --nocapture
//! cargo run -p specula-examen -- dmath-oracle target/dmath-hard.txt
//! ```
//!
//! With `--print`, results are ignored and the correctly rounded bits are printed.

use std::cmp::Ordering;
use std::io::{self, Read};

use crate::cli::Args;

const BASE_PREC: usize = 512;
const HIGH_PREC: usize = 1024;

// --- Unsigned big integer (base 2^32, little-endian, no trailing zero limbs) ---

#[derive(Clone, Debug, PartialEq, Eq)]
struct BigUint(Vec<u32>);

impl BigUint {
    fn zero() -> Self {
        BigUint(Vec::new())
    }
    fn one() -> Self {
        BigUint(vec![1])
    }
    fn from_u64(v: u64) -> Self {
        let mut d = Vec::new();
        if v != 0 {
            d.push(v as u32);
            let hi = (v >> 32) as u32;
            if hi != 0 {
                d.push(hi);
            }
        }
        BigUint(d)
    }
    fn is_zero(&self) -> bool {
        self.0.is_empty()
    }
    fn trim(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }
    fn bit_len(&self) -> usize {
        match self.0.last() {
            None => 0,
            Some(&top) => (self.0.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }
    fn bit(&self, idx: usize) -> bool {
        let limb = idx / 32;
        let bit = idx % 32;
        self.0.get(limb).is_some_and(|w| (w >> bit) & 1 != 0)
    }
    fn cmp_mag(&self, other: &Self) -> Ordering {
        if self.0.len() != other.0.len() {
            return self.0.len().cmp(&other.0.len());
        }
        for (a, b) in self.0.iter().rev().zip(other.0.iter().rev()) {
            if a != b {
                return a.cmp(b);
            }
        }
        Ordering::Equal
    }
    fn add(&self, other: &Self) -> Self {
        let n = self.0.len().max(other.0.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let sum = carry + self.0.get(i).copied().unwrap_or(0) as u64 + other.0.get(i).copied().unwrap_or(0) as u64;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        BigUint(out)
    }
    /// Assumes `self >= other`.
    fn sub(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.0.len());
        let mut borrow = 0i64;
        for (i, &limb) in self.0.iter().enumerate() {
            let diff = limb as i64 - other.0.get(i).copied().unwrap_or(0) as i64 - borrow;
            if diff < 0 {
                out.push((diff + (1i64 << 32)) as u32);
                borrow = 1;
            } else {
                out.push(diff as u32);
                borrow = 0;
            }
        }
        let mut r = BigUint(out);
        r.trim();
        r
    }
    fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return BigUint::zero();
        }
        let mut out = vec![0u32; self.0.len() + other.0.len()];
        for (i, &a) in self.0.iter().enumerate() {
            let a64 = a as u64;
            if a64 == 0 {
                continue;
            }
            let mut carry = 0u64;
            for (j, &b) in other.0.iter().enumerate() {
                let sum = out[i + j] as u64 + a64 * b as u64 + carry;
                out[i + j] = sum as u32;
                carry = sum >> 32;
            }
            out[i + other.0.len()] = (out[i + other.0.len()] as u64 + carry) as u32;
        }
        let mut r = BigUint(out);
        r.trim();
        r
    }
    fn shl(&self, bits: usize) -> Self {
        if self.is_zero() || bits == 0 {
            return self.clone();
        }
        let words = bits / 32;
        let rem = bits % 32;
        let mut out = vec![0u32; words];
        if rem == 0 {
            out.extend_from_slice(&self.0);
        } else {
            let mut carry = 0u32;
            for &w in &self.0 {
                out.push((w << rem) | carry);
                carry = w >> (32 - rem);
            }
            if carry != 0 {
                out.push(carry);
            }
        }
        let mut r = BigUint(out);
        r.trim();
        r
    }
    fn shr(&self, bits: usize) -> Self {
        let words = bits / 32;
        if words >= self.0.len() {
            return BigUint::zero();
        }
        let rem = bits % 32;
        if rem == 0 {
            return BigUint(self.0[words..].to_vec());
        }
        let mut out = Vec::with_capacity(self.0.len() - words);
        for i in words..self.0.len() {
            let hi = self.0.get(i + 1).copied().unwrap_or(0) << (32 - rem);
            out.push((self.0[i] >> rem) | hi);
        }
        let mut r = BigUint(out);
        r.trim();
        r
    }
    fn div_rem_u32(&self, d: u32) -> (Self, u32) {
        let mut q = vec![0u32; self.0.len()];
        let mut rem = 0u64;
        let d64 = d as u64;
        for i in (0..self.0.len()).rev() {
            let cur = (rem << 32) | self.0[i] as u64;
            q[i] = (cur / d64) as u32;
            rem = cur % d64;
        }
        let mut r = BigUint(q);
        r.trim();
        (r, rem as u32)
    }
    /// Knuth-style bit-by-bit / shifted long division (fast enough for ~1500-bit operands).
    fn div_rem(&self, rhs: &Self) -> (Self, Self) {
        assert!(!rhs.is_zero(), "division by zero");
        if self.cmp_mag(rhs) == Ordering::Less {
            return (BigUint::zero(), self.clone());
        }
        if rhs.0.len() == 1 {
            let (q, r) = self.div_rem_u32(rhs.0[0]);
            return (q, BigUint::from_u64(r as u64));
        }
        let mut rem = self.clone();
        let shift_top = self.bit_len() - rhs.bit_len();
        let mut q = BigUint(vec![0u32; shift_top / 32 + 1]);
        let mut d = rhs.shl(shift_top);
        for i in (0..=shift_top).rev() {
            if rem.cmp_mag(&d) != Ordering::Less {
                rem = rem.sub(&d);
                q.0[i / 32] |= 1u32 << (i % 32);
            }
            if i > 0 {
                d = d.shr(1);
            }
        }
        q.trim();
        (q, rem)
    }
    /// Integer square root `floor(sqrt(self))` via Newton's method.
    fn isqrt(&self) -> Self {
        if self.is_zero() {
            return BigUint::zero();
        }
        let mut x = BigUint::one().shl(self.bit_len().div_ceil(2));
        loop {
            let (q, _) = self.div_rem(&x);
            let next = x.add(&q).shr(1);
            if next.cmp_mag(&x) != Ordering::Less {
                return x;
            }
            x = next;
        }
    }
    fn pow_u64(&self, mut exp: u64) -> Self {
        let mut base = self.clone();
        let mut acc = BigUint::one();
        while exp > 0 {
            if exp & 1 == 1 {
                acc = acc.mul(&base);
            }
            exp >>= 1;
            if exp > 0 {
                base = base.mul(&base);
            }
        }
        acc
    }
    /// Round `self` down/nearest-even by dropping the lowest `drop` bits.
    fn shr_round_even(&self, drop: usize) -> (Self, bool) {
        if drop == 0 {
            return (self.clone(), false);
        }
        let bl = self.bit_len();
        if bl == 0 {
            return (BigUint::zero(), false);
        }
        if drop > bl {
            return (BigUint::zero(), false);
        }
        let half = self.bit(drop - 1);
        let sticky = (0..drop - 1).any(|i| self.bit(i));
        let mut q = self.shr(drop);
        let odd = q.bit(0);
        let round_up = half && (sticky || odd);
        if round_up {
            q = q.add(&BigUint::one());
        }
        (q, round_up)
    }
    fn to_u32_lossy(&self) -> u32 {
        self.0.first().copied().unwrap_or(0)
    }
}

// --- High-precision binary floating-point: (-1)^neg * mant * 2^exp ---

#[derive(Clone, Debug)]
struct Bf {
    neg: bool,
    mant: BigUint,
    exp: i64,
}

impl Bf {
    fn zero() -> Self {
        Bf { neg: false, mant: BigUint::zero(), exp: 0 }
    }
    fn is_zero(&self) -> bool {
        self.mant.is_zero()
    }
    fn from_u64(v: u64) -> Self {
        Bf { neg: false, mant: BigUint::from_u64(v), exp: 0 }
    }
    fn from_i64(v: i64) -> Self {
        Bf { neg: v < 0, mant: BigUint::from_u64(v.unsigned_abs()), exp: 0 }
    }
    fn from_f32_bits(bits: u32) -> Self {
        let neg = (bits >> 31) != 0;
        let exp_bits = ((bits >> 23) & 0xFF) as i64;
        let frac = bits & 0x007F_FFFF;
        if exp_bits == 0 && frac == 0 {
            return Bf::zero();
        }
        if exp_bits == 0 {
            return Bf { neg, mant: BigUint::from_u64(frac as u64), exp: -149 };
        }
        let mant = (1u64 << 23) | frac as u64;
        Bf { neg, mant: BigUint::from_u64(mant), exp: exp_bits - 150 }
    }
    fn neg(&self) -> Self {
        if self.is_zero() {
            Bf::zero()
        } else {
            Bf { neg: !self.neg, mant: self.mant.clone(), exp: self.exp }
        }
    }
    fn scale2(&self, k: i64) -> Self {
        if self.is_zero() {
            Bf::zero()
        } else {
            Bf { neg: self.neg, mant: self.mant.clone(), exp: self.exp + k }
        }
    }
    /// Unbiased binary exponent `floor(log2(|self|))`.
    fn msb_exp(&self) -> i64 {
        self.exp + self.mant.bit_len() as i64 - 1
    }
    fn round_to(&self, prec: usize) -> Self {
        let bl = self.mant.bit_len();
        if bl <= prec {
            return self.clone();
        }
        let drop = bl - prec;
        let (m, _) = self.mant.shr_round_even(drop);
        Bf { neg: self.neg && !m.is_zero(), mant: m, exp: self.exp + drop as i64 }
    }
    fn cmp_abs(&self, other: &Self) -> Ordering {
        if self.is_zero() && other.is_zero() {
            return Ordering::Equal;
        }
        if self.is_zero() {
            return Ordering::Less;
        }
        if other.is_zero() {
            return Ordering::Greater;
        }
        let ea = self.msb_exp();
        let eb = other.msb_exp();
        if ea != eb {
            return ea.cmp(&eb);
        }
        let la = self.mant.bit_len();
        let lb = other.mant.bit_len();
        let max_l = la.max(lb);
        self.mant.shl(max_l - la).cmp_mag(&other.mant.shl(max_l - lb))
    }
    fn add(&self, other: &Self, prec: usize) -> Self {
        if self.is_zero() {
            return other.round_to(prec);
        }
        if other.is_zero() {
            return self.round_to(prec);
        }
        // Align to a window covering `prec + 4` bits below the higher operand's MSB.
        let top = self.msb_exp().max(other.msb_exp());
        let min_exp = (self.exp.min(other.exp)).max(top - prec as i64 - 16);
        let shift_add = |x: &Bf| -> (BigUint, bool) {
            if x.exp >= min_exp {
                (x.mant.shl((x.exp - min_exp) as usize), false)
            } else {
                let drop = (min_exp - x.exp) as usize;
                let sticky = drop > x.mant.bit_len()
                    || (0..drop.min(x.mant.bit_len())).any(|i| x.mant.bit(i));
                (x.mant.shr(drop), sticky)
            }
        };
        let (a, sa) = shift_add(self);
        let (b, sb) = shift_add(other);
        let (neg, mut m) = if self.neg == other.neg {
            let mut sum = a.add(&b);
            if sa || sb {
                sum = sum.shl(1).add(&BigUint::one());
                return Bf { neg: self.neg, mant: sum, exp: min_exp - 1 }.round_to(prec);
            }
            return Bf { neg: self.neg, mant: sum, exp: min_exp }.round_to(prec);
        } else {
            match a.cmp_mag(&b) {
                Ordering::Greater => {
                    let diff = a.sub(&b);
                    if sb && !sa {
                        (self.neg, diff.shl(1).sub(&BigUint::one()))
                    } else if sa && !sb {
                        (self.neg, diff.shl(1).add(&BigUint::one()))
                    } else {
                        return Bf { neg: self.neg, mant: diff, exp: min_exp }.round_to(prec);
                    }
                }
                Ordering::Less => {
                    let diff = b.sub(&a);
                    if sa && !sb {
                        (other.neg, diff.shl(1).sub(&BigUint::one()))
                    } else if sb && !sa {
                        (other.neg, diff.shl(1).add(&BigUint::one()))
                    } else {
                        return Bf { neg: other.neg, mant: diff, exp: min_exp }.round_to(prec);
                    }
                }
                Ordering::Equal => {
                    if sa == sb {
                        return Bf::zero();
                    }
                    return Bf { neg: if sa { self.neg } else { other.neg }, mant: BigUint::one(), exp: min_exp - 1 };
                }
            }
        };
        m.trim();
        Bf { neg: neg && !m.is_zero(), mant: m, exp: min_exp - 1 }.round_to(prec)
    }
    fn sub(&self, other: &Self, prec: usize) -> Self {
        self.add(&other.neg(), prec)
    }
    fn mul(&self, other: &Self, prec: usize) -> Self {
        if self.is_zero() || other.is_zero() {
            return Bf::zero();
        }
        Bf {
            neg: self.neg ^ other.neg,
            mant: self.mant.mul(&other.mant),
            exp: self.exp + other.exp,
        }
        .round_to(prec)
    }
    fn div(&self, other: &Self, prec: usize) -> Self {
        assert!(!other.is_zero(), "division by zero");
        if self.is_zero() {
            return Bf::zero();
        }
        let target_bits = prec + 4;
        let la = self.mant.bit_len();
        let lb = other.mant.bit_len();
        let shift = (target_bits + lb).saturating_sub(la);
        let num = self.mant.shl(shift);
        let (mut q, rem) = num.div_rem(&other.mant);
        if !rem.is_zero() {
            q = q.shl(1).add(&BigUint::one());
            Bf {
                neg: self.neg ^ other.neg,
                mant: q,
                exp: self.exp - other.exp - shift as i64 - 1,
            }
            .round_to(prec)
        } else {
            Bf {
                neg: self.neg ^ other.neg,
                mant: q,
                exp: self.exp - other.exp - shift as i64,
            }
            .round_to(prec)
        }
    }
    fn div_u32(&self, d: u32, prec: usize) -> Self {
        self.div(&Bf::from_u64(d as u64), prec)
    }
    fn sqrt(&self, prec: usize) -> Self {
        if self.is_zero() {
            return Bf::zero();
        }
        assert!(!self.neg, "sqrt of negative");
        let target_bits = prec + 4;
        let need_exp = self.exp - 2 * target_bits as i64;
        let even_exp = if need_exp & 1 != 0 { need_exp - 1 } else { need_exp };
        let shift = (self.exp - even_exp) as usize;
        let scaled = self.mant.shl(shift);
        let root = scaled.isqrt();
        let rem = scaled.sub(&root.mul(&root));
        if !rem.is_zero() {
            Bf { neg: false, mant: root.shl(1).add(&BigUint::one()), exp: even_exp / 2 - 1 }.round_to(prec)
        } else {
            Bf { neg: false, mant: root, exp: even_exp / 2 }.round_to(prec)
        }
    }
    /// Nearest integer (round to nearest, ties to even).
    fn round_int(&self) -> Bf {
        if self.is_zero() {
            return Bf::zero();
        }
        if self.exp >= 0 {
            return self.clone();
        }
        let drop = (-self.exp) as usize;
        let (m, _) = self.mant.shr_round_even(drop);
        Bf { neg: self.neg && !m.is_zero(), mant: m, exp: 0 }
    }
    /// Exact conversion to nearest f32 (round to nearest, ties to even).
    fn to_f32_bits(&self) -> u32 {
        if self.is_zero() {
            return 0;
        }
        let sign = if self.neg { 0x8000_0000u32 } else { 0 };
        let e = self.msb_exp();
        if e > 127 {
            return sign | 0x7F80_0000;
        }
        // Shift so bit 0 corresponds to the target f32 ULP: 2^(max(e, -126) - 23).
        let ulp_exp = e.max(-126) - 23;
        let m = if self.exp >= ulp_exp {
            self.mant.shl((self.exp - ulp_exp) as usize)
        } else {
            let drop = (ulp_exp - self.exp) as usize;
            self.mant.shr_round_even(drop).0
        };
        let mut sig = m.to_u32_lossy();
        let mut final_e = e.max(-126);
        if m.bit_len() > 24 {
            // Rounded up to 2^24.
            if e < -126 {
                // Subnormal promoted to smallest normal.
                return sign | 0x0080_0000;
            }
            sig = 1u32 << 23;
            final_e += 1;
        }
        if final_e > 127 {
            return sign | 0x7F80_0000;
        }
        if e < -126 && (sig & (1 << 23)) == 0 {
            return sign | sig;
        }
        let biased = (final_e + 127) as u32;
        sign | (biased << 23) | (sig & 0x007F_FFFF)
    }
    /// Whether `self` is within 2^-(prec-8) of an f32 midpoint (triggers higher precision).
    fn near_f32_midpoint(&self, prec: usize) -> bool {
        if self.is_zero() {
            return false;
        }
        let e = self.msb_exp();
        if !(-150..=127).contains(&e) {
            return false;
        }
        let half_exp = e.max(-126) - 24;
        if self.exp >= half_exp {
            return false;
        }
        let drop = (half_exp - self.exp) as usize;
        let bl = self.mant.bit_len();
        if drop > bl || !self.mant.bit(drop - 1) {
            return false;
        }
        let guard = prec.saturating_sub(40).min(drop - 1);
        (drop - 1 - guard..drop - 1).all(|i| !self.mant.bit(i))
            || (drop - 1 - guard..drop - 1).all(|i| self.mant.bit(i))
    }
}

// --- High-precision transcendental functions ---

fn pi(prec: usize) -> Bf {
    let p = prec + 32;
    let atan_inv = |n: u32| -> Bf {
        let n2 = n * n;
        let mut term = Bf::from_u64(1).div_u32(n, p);
        let mut total = term.clone();
        let mut k = 1u32;
        loop {
            term = term.div_u32(n2, p).neg();
            let add = term.div_u32(2 * k + 1, p);
            if add.is_zero() || add.msb_exp() < -(p as i64) {
                break;
            }
            total = total.add(&add, p);
            k += 1;
        }
        total
    };
    atan_inv(5).scale2(4).sub(&atan_inv(239).scale2(2), p).round_to(prec)
}

fn ln2(prec: usize) -> Bf {
    // ln(2) = 2 * atanh(1/3) = 2 * sum_{k>=0} 1/((2k+1)*3^(2k+1))
    let p = prec + 32;
    let mut term = Bf::from_u64(1).div_u32(3, p);
    let mut total = term.clone();
    let mut k = 1u32;
    loop {
        term = term.div_u32(9, p);
        let add = term.div_u32(2 * k + 1, p);
        if add.is_zero() || add.msb_exp() < -(p as i64) {
            break;
        }
        total = total.add(&add, p);
        k += 1;
    }
    total.scale2(1).round_to(prec)
}

fn sin_cos(x: &Bf, prec: usize) -> (Bf, Bf) {
    let extra = if x.is_zero() { 0 } else { x.msb_exp().max(0) as usize + 64 };
    let p = prec + extra + 32;
    let two_pi = pi(p).scale2(1);
    let q = x.div(&two_pi, p).round_int();
    let r = x.sub(&q.mul(&two_pi, p), p);
    let mut s = Bf::zero();
    let mut c = Bf::from_u64(1);
    let mut term = Bf::from_u64(1);
    let r_abs_max = r.msb_exp().max(0);
    let stop_exp = -(prec as i64 + 48 + r_abs_max);
    for k in 1u32..2000 {
        term = term.mul(&r, p).div_u32(k, p);
        if k % 2 == 1 {
            s = if k % 4 == 1 { s.add(&term, p) } else { s.sub(&term, p) };
        } else {
            c = if k % 4 == 0 { c.add(&term, p) } else { c.sub(&term, p) };
        }
        if term.is_zero() || (k > 4 && term.msb_exp() < stop_exp) {
            break;
        }
    }
    (s.round_to(prec), c.round_to(prec))
}

fn atan(x: &Bf, prec: usize) -> Bf {
    if x.is_zero() {
        return Bf::zero();
    }
    if x.neg {
        return atan(&x.neg(), prec).neg();
    }
    let p = prec + 48;
    let one = Bf::from_u64(1);
    if x.cmp_abs(&one) == Ordering::Greater {
        return pi(p).scale2(-1).sub(&atan(&one.div(x, p), p), p).round_to(prec);
    }
    let mut t = x.clone();
    let mut halvings = 0i64;
    while t.msb_exp() > -4 {
        let denom = one.add(&one.add(&t.mul(&t, p), p).sqrt(p), p);
        t = t.div(&denom, p);
        halvings += 1;
    }
    let t2 = t.mul(&t, p).neg();
    let mut term = t.clone();
    let mut total = t;
    let mut k = 1u32;
    loop {
        term = term.mul(&t2, p);
        let add = term.div_u32(2 * k + 1, p);
        if add.is_zero() || add.msb_exp() < -(p as i64) {
            break;
        }
        total = total.add(&add, p);
        k += 1;
    }
    total.scale2(halvings).round_to(prec)
}

fn asin(x: &Bf, prec: usize) -> Bf {
    let one = Bf::from_u64(1);
    if x.cmp_abs(&one) == Ordering::Equal {
        let half = pi(prec + 16).scale2(-1);
        return if x.neg { half.neg() } else { half }.round_to(prec);
    }
    let p = prec + 48;
    let denom = one.sub(&x.mul(x, p), p).sqrt(p);
    atan(&x.div(&denom, p), p).round_to(prec)
}

fn atan2(y: &Bf, x: &Bf, prec: usize) -> Bf {
    let p = prec + 32;
    if !x.is_zero() {
        let base = atan(&y.div(x, p), p);
        if !x.neg {
            base.round_to(prec)
        } else if !y.neg {
            base.add(&pi(p), p).round_to(prec)
        } else {
            base.sub(&pi(p), p).round_to(prec)
        }
    } else {
        let half = pi(p).scale2(-1);
        if !y.neg { half } else { half.neg() }.round_to(prec)
    }
}

fn exp(x: &Bf, prec: usize) -> Bf {
    if x.is_zero() {
        return Bf::from_u64(1);
    }
    let p = prec + 64;
    let l2 = ln2(p);
    let k_bf = x.div(&l2, p).round_int();
    let k = bf_to_i64_clamped(&k_bf);
    if k > 200 {
        return Bf::from_f32_bits(0x7F7F_FFFF).scale2(10); // overflows f32 -> +inf
    }
    if k < -200 {
        return Bf::zero();
    }
    let r = x.sub(&k_bf.mul(&l2, p), p);
    let mut total = Bf::from_u64(1);
    let mut term = Bf::from_u64(1);
    for n in 1u32..500 {
        term = term.mul(&r, p).div_u32(n, p);
        if term.is_zero() || term.msb_exp() < -(p as i64) {
            break;
        }
        total = total.add(&term, p);
    }
    total.scale2(k).round_to(prec)
}

fn ln(x: &Bf, prec: usize) -> Bf {
    let one = Bf::from_u64(1);
    if x.cmp_abs(&one) == Ordering::Equal && !x.neg {
        return Bf::zero();
    }
    let p = prec + 64;
    // Scale x = m * 2^k with m in [sqrt(1/2), sqrt(2)] (~[0.707, 1.414]).
    let mut k = x.msb_exp();
    let mut m = x.scale2(-k);
    let hi = Bf::from_u64(2).sqrt(p);
    if m.cmp_abs(&hi) == Ordering::Greater {
        m = m.scale2(-1);
        k += 1;
    }
    let y = m.sub(&one, p).div(&m.add(&one, p), p);
    let y2 = y.mul(&y, p);
    let mut term = y.clone();
    let mut sum = y;
    let mut j = 1u32;
    loop {
        term = term.mul(&y2, p);
        let add = term.div_u32(2 * j + 1, p);
        if add.is_zero() || add.msb_exp() < -(p as i64) {
            break;
        }
        sum = sum.add(&add, p);
        j += 1;
    }
    sum.scale2(1).add(&Bf::from_i64(k).mul(&ln2(p), p), p).round_to(prec)
}

fn bf_to_i64_clamped(x: &Bf) -> i64 {
    if x.is_zero() {
        return 0;
    }
    let shifted = if x.exp >= 0 {
        if x.exp + x.mant.bit_len() as i64 > 62 {
            return if x.neg { i64::MIN / 2 } else { i64::MAX / 2 };
        }
        x.mant.shl(x.exp as usize)
    } else {
        x.mant.shr((-x.exp) as usize)
    };
    let mag = shifted.0.first().copied().unwrap_or(0) as u64
        | ((shifted.0.get(1).copied().unwrap_or(0) as u64) << 32);
    let clamped = mag.min((i64::MAX / 2) as u64) as i64;
    if x.neg { -clamped } else { clamped }
}

fn is_exact_int(x: &Bf) -> Option<i64> {
    if x.is_zero() {
        return Some(0);
    }
    // Find lowest set bit.
    let mut tz = 0usize;
    while !x.mant.bit(tz) {
        tz += 1;
    }
    if x.exp + tz as i64 >= 0 {
        let shift = (x.exp + tz as i64) as usize;
        let bl = x.mant.bit_len() - tz;
        if bl + shift > 60 {
            return None;
        }
        let val = x.mant.shr(tz).shl(shift);
        let mag = val.0.first().copied().unwrap_or(0) as u64
            | ((val.0.get(1).copied().unwrap_or(0) as u64) << 32);
        Some(if x.neg { -(mag as i64) } else { mag as i64 })
    } else {
        None
    }
}

fn eval_exact_bits(name: &str, args: &[u32]) -> Result<u32, String> {
    // Handle exact rational cases first (ties-to-even is guaranteed exact).
    match name {
        "exp2" => {
            let x = Bf::from_f32_bits(args[0]);
            if let Some(k) = is_exact_int(&x) {
                if k > 127 {
                    return Ok(0x7F80_0000);
                }
                if k < -149 {
                    return Ok(0);
                }
                return Ok(Bf::from_u64(1).scale2(k).to_f32_bits());
            }
        }
        "log2" => {
            let x = Bf::from_f32_bits(args[0]);
            if !x.is_zero() && !x.neg {
                let mut tz = 0usize;
                while !x.mant.bit(tz) {
                    tz += 1;
                }
                if x.mant.bit_len() - tz == 1 {
                    return Ok(Bf::from_i64(x.exp + tz as i64).to_f32_bits());
                }
            }
        }
        "pow" => {
            let x = Bf::from_f32_bits(args[0]);
            let y = Bf::from_f32_bits(args[1]);
            if let Some(k) = is_exact_int(&y) {
                if k == 0 {
                    return Ok(0x3F80_0000);
                }
                if x.is_zero() {
                    return Ok(if k > 0 { 0 } else { 0x7F80_0000 });
                }
                if k.unsigned_abs() <= 64 && x.mant.bit_len() * (k.unsigned_abs() as usize) <= 4096 {
                    let ak = k.unsigned_abs();
                    let neg = x.neg && (ak & 1 == 1);
                    let num = x.mant.pow_u64(ak);
                    let e = x.exp * k.unsigned_abs() as i64;
                    let mag = if k > 0 {
                        Bf { neg, mant: num, exp: e }
                    } else {
                        let den = Bf { neg: false, mant: num, exp: e };
                        Bf { neg, mant: BigUint::one(), exp: 0 }.div(&den, HIGH_PREC)
                    };
                    return Ok(mag.to_f32_bits());
                }
            }
        }
        _ => {}
    }

    for prec in [BASE_PREC, HIGH_PREC] {
        let v = eval_bf(name, args, prec)?;
        if prec == HIGH_PREC || !v.near_f32_midpoint(prec) {
            return Ok(v.to_f32_bits());
        }
    }
    unreachable!()
}

fn eval_bf(name: &str, args: &[u32], prec: usize) -> Result<Bf, String> {
    let a0 = Bf::from_f32_bits(args[0]);
    let p = prec + 32;
    Ok(match name {
        "sin" => sin_cos(&a0, prec).0,
        "cos" => sin_cos(&a0, prec).1,
        "tan" => {
            let (s, c) = sin_cos(&a0, p);
            s.div(&c, p).round_to(prec)
        }
        "atan" => atan(&a0, prec),
        "asin" => asin(&a0, prec),
        "acos" => pi(p).scale2(-1).sub(&asin(&a0, p), p).round_to(prec),
        "atan2" => atan2(&a0, &Bf::from_f32_bits(args[1]), prec),
        "exp" => exp(&a0, prec),
        "exp2" => exp(&a0.mul(&ln2(p), p), p).round_to(prec),
        "ln" => ln(&a0, prec),
        "log2" => ln(&a0, p).div(&ln2(p), p).round_to(prec),
        "pow" => {
            let a1 = Bf::from_f32_bits(args[1]);
            exp(&a1.mul(&ln(&a0, p), p), p).round_to(prec)
        }
        "hypot" => {
            let a1 = Bf::from_f32_bits(args[1]);
            a0.mul(&a0, p).add(&a1.mul(&a1, p), p).sqrt(p).round_to(prec)
        }
        other => return Err(format!("unknown function {other}")),
    })
}

fn parse_hex_u32(s: &str) -> Result<u32, String> {
    let h = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(h, 16).map_err(|_| format!("invalid hex f32 bit pattern: {s}"))
}

pub fn check_text(text: &str, print_only: bool) -> Result<(usize, usize, Vec<String>), String> {
    let mut checked = 0usize;
    let mut bad = 0usize;
    let mut lines_out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() || parts[0].starts_with('#') {
            continue;
        }
        let name = parts[0];
        let n_args = if matches!(name, "atan2" | "pow" | "hypot") { 2 } else { 1 };
        if parts.len() < 1 + n_args {
            return Err(format!("line too short for {name}: {line}"));
        }
        let inputs: Vec<u32> = parts[1..1 + n_args].iter().map(|p| parse_hex_u32(p)).collect::<Result<_, _>>()?;
        let got = parts.get(1 + n_args).map(|p| parse_hex_u32(p)).transpose()?;
        let want = eval_exact_bits(name, &inputs)?;
        checked += 1;
        if print_only || got.is_none() {
            let args_s: Vec<String> = inputs.iter().map(|b| format!("{b:#010x}")).collect();
            lines_out.push(format!("{name} {} {want:#010x}", args_s.join(" ")));
        } else if let Some(got_b) = got {
            if ((got_b & 0x7FFF_FFFF) != 0 || (want & 0x7FFF_FFFF) != 0) && got_b != want {
                bad += 1;
                let args_s: Vec<String> = inputs.iter().map(|b| format!("{}", f32::from_bits(*b))).collect();
                lines_out.push(format!("WRONG {name}({}) = {got_b:#010x}, correctly rounded {want:#010x}", args_s.join(", ")));
            }
        }
    }
    Ok((checked, bad, lines_out))
}

pub fn main(mut args: Args) -> i32 {
    let parsed = (|| -> Result<_, String> {
        let print_only = args.flag("--print");
        let rest = args.rest();
        if rest.len() > 1 {
            return Err(format!("unexpected extra arguments: {}", rest[1..].join(" ")));
        }
        Ok((print_only, rest.into_iter().next()))
    })();
    let (print_only, file) = match parsed {
        Ok(p) => p,
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    let text = match file {
        Some(path) => match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                println!("{path}: {e}");
                return 2;
            }
        },
        None => {
            let mut buf = String::new();
            if let Err(e) = io::stdin().read_to_string(&mut buf) {
                println!("stdin: {e}");
                return 2;
            }
            buf
        }
    };
    match check_text(&text, print_only) {
        Ok((checked, bad, out)) => {
            for line in out {
                println!("{line}");
            }
            if !print_only {
                println!("{checked} checked, {bad} wrong");
            }
            i32::from(bad > 0)
        }
        Err(e) => {
            println!("{e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exact 17 double-rounding cases from `crates/specula-core/src/dmath/tests.rs`.
    #[test]
    fn matches_all_17_double_rounding_cases() {
        const CASES: [(&str, u32, u32); 17] = [
            ("sin", 0x4619_9998, 0xbeb1_fa5d),
            ("sin", 0xc619_9998, 0x3eb1_fa5d),
            ("cos", 0x5f18_b878, 0x3f7f_14bb),
            ("cos", 0x6115_cb11, 0x3f78_142f),
            ("cos", 0xdf18_b878, 0x3f7f_14bb),
            ("cos", 0xe115_cb11, 0x3f78_142f),
            ("atan", 0x3d8d_6b23, 0x3d8d_31c3),
            ("atan", 0xbd8d_6b23, 0xbd8d_31c3),
            ("acos", 0x3288_85a3, 0x3fc9_0fdb),
            ("acos", 0x3982_6222, 0x3fc9_07b5),
            ("exp2", 0x3b42_9d37, 0x3f80_4385),
            ("exp2", 0xbcf3_a937, 0x3f7a_c6b1),
            ("ln", 0x3c41_3d3a, 0xc08e_158f),
            ("ln", 0x4117_8feb, 0x400f_e5e7),
            ("ln", 0x4c5d_65a5, 0x418f_034b),
            ("ln", 0x65d8_90d3, 0x4254_d1f9),
            ("ln", 0x6f31_a8ec, 0x4284_5a89),
        ];
        for (name, x, want) in CASES {
            let got = eval_exact_bits(name, &[x]).unwrap();
            assert_eq!(got, want, "{name}({x:#010x}): got {got:#010x}, want {want:#010x}");
        }
    }

    #[test]
    fn handles_exact_pow_exp2_log2_hypot_atan2() {
        // 4097.0^2 = 16785409 (exact midpoint between 16785408 and 16785410 -> ties to even 0x4b801000).
        assert_eq!(eval_exact_bits("pow", &[0x4580_0800, 0x4000_0000]).unwrap(), 0x4b80_1000);
        assert_eq!(eval_exact_bits("exp2", &[0x4040_0000]).unwrap(), 0x4100_0000); // 2^3 = 8
        assert_eq!(eval_exact_bits("log2", &[0x4100_0000]).unwrap(), 0x4040_0000); // log2(8) = 3
        assert_eq!(eval_exact_bits("hypot", &[0x4040_0000, 0x4080_0000]).unwrap(), 0x40a0_0000); // 3,4->5
        assert_eq!(eval_exact_bits("atan2", &[0x3f80_0000, 0x0000_0000]).unwrap(), 0x3fc9_0fdb); // pi/2
        let (checked, bad, _) = check_text("exp2 0x40400000 0x41000000\n# comment\n", false).unwrap();
        assert_eq!((checked, bad), (1, 0));
    }
}
