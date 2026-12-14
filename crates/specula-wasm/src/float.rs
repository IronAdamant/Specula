//! Bit-exact deterministic IEEE-754 floating-point operations for WebAssembly.
//!
//! Guarantees identical bit patterns across every CPU architecture and OS:
//! - Every arithmetic, rounding, `sqrt`, `min`/`max`, and float conversion op normalizes any
//!   NaN result to the canonical quiet NaN (`0x7fc0_0000` for `f32`, `0x7ff8_0000_0000_0000` for
//!   `f64`).
//! - `floor`, `ceil`, `trunc`, `nearest` (round-to-nearest-even), and `sqrt` are implemented purely
//!   with integer bit operations (`u32`/`u64`/`u128`), avoiding all platform `libm` calls banned by
//!   `clippy.toml`.

use crate::error::Trap;

/// Canonical quiet NaN bit pattern for `f32`.
pub const CANON_NAN_F32_BITS: u32 = 0x7fc0_0000;
/// Canonical quiet NaN bit pattern for `f64`.
pub const CANON_NAN_F64_BITS: u64 = 0x7ff8_0000_0000_0000;

/// Canonical quiet NaN `f32`.
pub const CANON_NAN_F32: f32 = f32::from_bits(CANON_NAN_F32_BITS);
/// Canonical quiet NaN `f64`.
pub const CANON_NAN_F64: f64 = f64::from_bits(CANON_NAN_F64_BITS);

const F32_SIGN: u32 = 0x8000_0000;
const F32_INF: u32 = 0x7f80_0000;
const F32_HALF: u32 = 0x3f00_0000;
const F32_ONE: u32 = 0x3f80_0000;
const F32_MANT_BITS: i32 = 23;
const F32_BIAS: i32 = 127;

const F64_SIGN: u64 = 0x8000_0000_0000_0000;
const F64_INF: u64 = 0x7ff0_0000_0000_0000;
const F64_HALF: u64 = 0x3fe0_0000_0000_0000;
const F64_ONE: u64 = 0x3ff0_0000_0000_0000;
const F64_MANT_BITS: i32 = 52;
const F64_BIAS: i32 = 1023;

/// Normalizes any NaN `f32` to [`CANON_NAN_F32`]; leaves all other bit patterns unchanged.
#[inline]
pub fn canon_f32(x: f32) -> f32 {
    if (x.to_bits() & !F32_SIGN) > F32_INF {
        CANON_NAN_F32
    } else {
        x
    }
}

/// Normalizes any NaN `f64` to [`CANON_NAN_F64`]; leaves all other bit patterns unchanged.
#[inline]
pub fn canon_f64(x: f64) -> f64 {
    if (x.to_bits() & !F64_SIGN) > F64_INF {
        CANON_NAN_F64
    } else {
        x
    }
}

// ---------------------------------------------------------------------------
// Sign-bit operations (exact bitwise IEEE-754 semantics)

#[inline]
pub fn f32_abs(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & !F32_SIGN)
}

#[inline]
pub fn f32_neg(x: f32) -> f32 {
    f32::from_bits(x.to_bits() ^ F32_SIGN)
}

#[inline]
pub fn f32_copysign(a: f32, b: f32) -> f32 {
    f32::from_bits((a.to_bits() & !F32_SIGN) | (b.to_bits() & F32_SIGN))
}

#[inline]
pub fn f64_abs(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & !F64_SIGN)
}

#[inline]
pub fn f64_neg(x: f64) -> f64 {
    f64::from_bits(x.to_bits() ^ F64_SIGN)
}

#[inline]
pub fn f64_copysign(a: f64, b: f64) -> f64 {
    f64::from_bits((a.to_bits() & !F64_SIGN) | (b.to_bits() & F64_SIGN))
}

// ---------------------------------------------------------------------------
// Binary arithmetic + WebAssembly min/max

#[inline]
pub fn f32_add(a: f32, b: f32) -> f32 {
    canon_f32(a + b)
}

#[inline]
pub fn f32_sub(a: f32, b: f32) -> f32 {
    canon_f32(a - b)
}

#[inline]
pub fn f32_mul(a: f32, b: f32) -> f32 {
    canon_f32(a * b)
}

#[inline]
pub fn f32_div(a: f32, b: f32) -> f32 {
    canon_f32(a / b)
}

#[inline]
pub fn f32_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        return CANON_NAN_F32;
    }
    if a == 0.0 && b == 0.0 {
        return f32::from_bits(a.to_bits() | b.to_bits());
    }
    if a < b { a } else { b }
}

#[inline]
pub fn f32_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        return CANON_NAN_F32;
    }
    if a == 0.0 && b == 0.0 {
        return f32::from_bits(a.to_bits() & b.to_bits());
    }
    if a > b { a } else { b }
}

#[inline]
pub fn f64_add(a: f64, b: f64) -> f64 {
    canon_f64(a + b)
}

#[inline]
pub fn f64_sub(a: f64, b: f64) -> f64 {
    canon_f64(a - b)
}

#[inline]
pub fn f64_mul(a: f64, b: f64) -> f64 {
    canon_f64(a * b)
}

#[inline]
pub fn f64_div(a: f64, b: f64) -> f64 {
    canon_f64(a / b)
}

#[inline]
pub fn f64_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return CANON_NAN_F64;
    }
    if a == 0.0 && b == 0.0 {
        return f64::from_bits(a.to_bits() | b.to_bits());
    }
    if a < b { a } else { b }
}

#[inline]
pub fn f64_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return CANON_NAN_F64;
    }
    if a == 0.0 && b == 0.0 {
        return f64::from_bits(a.to_bits() & b.to_bits());
    }
    if a > b { a } else { b }
}

// ---------------------------------------------------------------------------
// Pure bit-exact IEEE-754 rounding (trunc, floor, ceil, nearest)

#[derive(Clone, Copy)]
enum RoundMode {
    Trunc,
    Floor,
    Ceil,
    NearestEven,
}

fn round_f32(x: f32, mode: RoundMode) -> f32 {
    let bits = x.to_bits();
    let sign = bits & F32_SIGN;
    let abs = bits & !F32_SIGN;
    if abs > F32_INF {
        return CANON_NAN_F32;
    }
    let exp = (abs >> F32_MANT_BITS) as i32 - F32_BIAS;
    if exp >= F32_MANT_BITS {
        return x;
    }
    if exp < 0 {
        if abs == 0 {
            return x;
        }
        return match mode {
            RoundMode::Trunc => f32::from_bits(sign),
            RoundMode::Floor => {
                if sign == 0 { f32::from_bits(0) } else { f32::from_bits(F32_SIGN | F32_ONE) }
            }
            RoundMode::Ceil => {
                if sign == 0 { f32::from_bits(F32_ONE) } else { f32::from_bits(F32_SIGN) }
            }
            RoundMode::NearestEven => {
                if abs <= F32_HALF { f32::from_bits(sign) } else { f32::from_bits(sign | F32_ONE) }
            }
        };
    }
    let frac_bits = (F32_MANT_BITS - exp) as u32;
    let unit = 1u32 << frac_bits;
    let frac_mask = unit - 1;
    let frac = bits & frac_mask;
    if frac == 0 {
        return x;
    }
    let base = bits & !frac_mask;
    let inc = match mode {
        RoundMode::Trunc => false,
        RoundMode::Floor => sign != 0,
        RoundMode::Ceil => sign == 0,
        RoundMode::NearestEven => {
            let half = 1u32 << (frac_bits - 1);
            if frac > half {
                true
            } else if frac < half {
                false
            } else {
                exp == 0 || (base & unit) != 0
            }
        }
    };
    f32::from_bits(if inc { base + unit } else { base })
}

fn round_f64(x: f64, mode: RoundMode) -> f64 {
    let bits = x.to_bits();
    let sign = bits & F64_SIGN;
    let abs = bits & !F64_SIGN;
    if abs > F64_INF {
        return CANON_NAN_F64;
    }
    let exp = (abs >> F64_MANT_BITS) as i32 - F64_BIAS;
    if exp >= F64_MANT_BITS {
        return x;
    }
    if exp < 0 {
        if abs == 0 {
            return x;
        }
        return match mode {
            RoundMode::Trunc => f64::from_bits(sign),
            RoundMode::Floor => {
                if sign == 0 { f64::from_bits(0) } else { f64::from_bits(F64_SIGN | F64_ONE) }
            }
            RoundMode::Ceil => {
                if sign == 0 { f64::from_bits(F64_ONE) } else { f64::from_bits(F64_SIGN) }
            }
            RoundMode::NearestEven => {
                if abs <= F64_HALF { f64::from_bits(sign) } else { f64::from_bits(sign | F64_ONE) }
            }
        };
    }
    let frac_bits = (F64_MANT_BITS - exp) as u32;
    let unit = 1u64 << frac_bits;
    let frac_mask = unit - 1;
    let frac = bits & frac_mask;
    if frac == 0 {
        return x;
    }
    let base = bits & !frac_mask;
    let inc = match mode {
        RoundMode::Trunc => false,
        RoundMode::Floor => sign != 0,
        RoundMode::Ceil => sign == 0,
        RoundMode::NearestEven => {
            let half = 1u64 << (frac_bits - 1);
            if frac > half {
                true
            } else if frac < half {
                false
            } else {
                exp == 0 || (base & unit) != 0
            }
        }
    };
    f64::from_bits(if inc { base + unit } else { base })
}

#[inline]
pub fn f32_trunc(x: f32) -> f32 {
    round_f32(x, RoundMode::Trunc)
}

#[inline]
pub fn f32_floor(x: f32) -> f32 {
    round_f32(x, RoundMode::Floor)
}

#[inline]
pub fn f32_ceil(x: f32) -> f32 {
    round_f32(x, RoundMode::Ceil)
}

#[inline]
pub fn f32_nearest(x: f32) -> f32 {
    round_f32(x, RoundMode::NearestEven)
}

#[inline]
pub fn f64_trunc(x: f64) -> f64 {
    round_f64(x, RoundMode::Trunc)
}

#[inline]
pub fn f64_floor(x: f64) -> f64 {
    round_f64(x, RoundMode::Floor)
}

#[inline]
pub fn f64_ceil(x: f64) -> f64 {
    round_f64(x, RoundMode::Ceil)
}

#[inline]
pub fn f64_nearest(x: f64) -> f64 {
    round_f64(x, RoundMode::NearestEven)
}

// ---------------------------------------------------------------------------
// Pure bit-exact IEEE-754 square root (correctly rounded to nearest-even)

/// Correctly rounded IEEE-754 `f32` square root via exact `u64` integer square root.
pub fn f32_sqrt(x: f32) -> f32 {
    let bits = x.to_bits();
    let sign = bits & F32_SIGN;
    let abs = bits & !F32_SIGN;
    if abs > F32_INF {
        return CANON_NAN_F32;
    }
    if abs == 0 {
        // sqrt(+0.0) = +0.0, sqrt(-0.0) = -0.0
        return x;
    }
    if sign != 0 {
        return CANON_NAN_F32;
    }
    if abs == F32_INF {
        return x;
    }
    let biased = (abs >> 23) as i32;
    let mant = abs & 0x007f_ffff;
    let (mut m, mut e) = if biased == 0 {
        let bit_pos = 31 - mant.leading_zeros() as i32;
        let shift = 23 - bit_pos;
        ((mant as u64) << shift, 1 - F32_BIAS - shift)
    } else {
        ((1u64 << 23) | (mant as u64), biased - F32_BIAS)
    };
    if (e & 1) != 0 {
        m <<= 1;
        e -= 1;
    }
    let out_biased = ((e >> 1) + F32_BIAS) as u32;
    let radicand = m << 25;
    let q = radicand.isqrt();
    let rem = radicand - q * q;
    let mut sig = q >> 1;
    if (q & 1) != 0 && (rem != 0 || (sig & 1) != 0) {
        sig += 1;
    }
    let out_mant = (sig as u32) & 0x007f_ffff;
    f32::from_bits((out_biased << 23) | out_mant)
}

/// Correctly rounded IEEE-754 `f64` square root via exact `u128` integer square root.
pub fn f64_sqrt(x: f64) -> f64 {
    let bits = x.to_bits();
    let sign = bits & F64_SIGN;
    let abs = bits & !F64_SIGN;
    if abs > F64_INF {
        return CANON_NAN_F64;
    }
    if abs == 0 {
        // sqrt(+0.0) = +0.0, sqrt(-0.0) = -0.0
        return x;
    }
    if sign != 0 {
        return CANON_NAN_F64;
    }
    if abs == F64_INF {
        return x;
    }
    let biased = (abs >> 52) as i32;
    let mant = abs & 0x000f_ffff_ffff_ffff;
    let (mut m, mut e) = if biased == 0 {
        let bit_pos = 63 - mant.leading_zeros() as i32;
        let shift = 52 - bit_pos;
        ((mant as u128) << shift, 1 - F64_BIAS - shift)
    } else {
        ((1u128 << 52) | (mant as u128), biased - F64_BIAS)
    };
    if (e & 1) != 0 {
        m <<= 1;
        e -= 1;
    }
    let out_biased = ((e >> 1) + F64_BIAS) as u64;
    let radicand = m << 54;
    let q = radicand.isqrt();
    let rem = radicand - q * q;
    let mut sig = q >> 1;
    if (q & 1) != 0 && (rem != 0 || (sig & 1) != 0) {
        sig += 1;
    }
    let out_mant = (sig as u64) & 0x000f_ffff_ffff_ffff;
    f64::from_bits((out_biased << 52) | out_mant)
}

// ---------------------------------------------------------------------------
// Float <-> integer and float <-> float conversions

#[inline]
pub fn f32_demote_f64(x: f64) -> f32 {
    canon_f32(x as f32)
}

#[inline]
pub fn f64_promote_f32(x: f32) -> f64 {
    canon_f64(x as f64)
}

#[inline]
pub fn i32_trunc_f32_s(x: f32) -> Result<i32, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if !(-2147483648.0_f32..2147483648.0_f32).contains(&x) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(x as i32)
}

#[inline]
pub fn i32_trunc_f32_u(x: f32) -> Result<i32, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if x <= -1.0_f32 || x >= 4294967296.0_f32 {
        return Err(Trap::IntegerOverflow);
    }
    Ok((x as u32) as i32)
}

#[inline]
pub fn i32_trunc_f64_s(x: f64) -> Result<i32, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if x <= -2147483649.0_f64 || x >= 2147483648.0_f64 {
        return Err(Trap::IntegerOverflow);
    }
    Ok(x as i32)
}

#[inline]
pub fn i32_trunc_f64_u(x: f64) -> Result<i32, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if x <= -1.0_f64 || x >= 4294967296.0_f64 {
        return Err(Trap::IntegerOverflow);
    }
    Ok((x as u32) as i32)
}

#[inline]
pub fn i64_trunc_f32_s(x: f32) -> Result<i64, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if !(-9223372036854775808.0_f32..9223372036854775808.0_f32).contains(&x) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(x as i64)
}

#[inline]
pub fn i64_trunc_f32_u(x: f32) -> Result<i64, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if x <= -1.0_f32 || x >= 18446744073709551616.0_f32 {
        return Err(Trap::IntegerOverflow);
    }
    Ok((x as u64) as i64)
}

#[inline]
pub fn i64_trunc_f64_s(x: f64) -> Result<i64, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if !(-9223372036854775808.0_f64..9223372036854775808.0_f64).contains(&x) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(x as i64)
}

#[inline]
pub fn i64_trunc_f64_u(x: f64) -> Result<i64, Trap> {
    if x.is_nan() {
        return Err(Trap::InvalidConversionToInteger);
    }
    if x <= -1.0_f64 || x >= 18446744073709551616.0_f64 {
        return Err(Trap::IntegerOverflow);
    }
    Ok((x as u64) as i64)
}

// Non-trapping saturating float-to-int conversions (0xFC 0x00..0x07)

#[inline]
pub fn i32_trunc_sat_f32_s(x: f32) -> i32 {
    if x.is_nan() {
        0
    } else if x <= -2147483648.0_f32 {
        i32::MIN
    } else if x >= 2147483648.0_f32 {
        i32::MAX
    } else {
        x as i32
    }
}

#[inline]
pub fn i32_trunc_sat_f32_u(x: f32) -> i32 {
    if x.is_nan() || x <= 0.0_f32 {
        0
    } else if x >= 4294967296.0_f32 {
        u32::MAX as i32
    } else {
        (x as u32) as i32
    }
}

#[inline]
pub fn i32_trunc_sat_f64_s(x: f64) -> i32 {
    if x.is_nan() {
        0
    } else if x <= -2147483648.0_f64 {
        i32::MIN
    } else if x >= 2147483647.0_f64 {
        i32::MAX
    } else {
        x as i32
    }
}

#[inline]
pub fn i32_trunc_sat_f64_u(x: f64) -> i32 {
    if x.is_nan() || x <= 0.0_f64 {
        0
    } else if x >= 4294967295.0_f64 {
        u32::MAX as i32
    } else {
        (x as u32) as i32
    }
}

#[inline]
pub fn i64_trunc_sat_f32_s(x: f32) -> i64 {
    if x.is_nan() {
        0
    } else if x <= -9223372036854775808.0_f32 {
        i64::MIN
    } else if x >= 9223372036854775808.0_f32 {
        i64::MAX
    } else {
        x as i64
    }
}

#[inline]
pub fn i64_trunc_sat_f32_u(x: f32) -> i64 {
    if x.is_nan() || x <= 0.0_f32 {
        0
    } else if x >= 18446744073709551616.0_f32 {
        u64::MAX as i64
    } else {
        (x as u64) as i64
    }
}

#[inline]
pub fn i64_trunc_sat_f64_s(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else if x <= -9223372036854775808.0_f64 {
        i64::MIN
    } else if x >= 9223372036854775808.0_f64 {
        i64::MAX
    } else {
        x as i64
    }
}

#[inline]
pub fn i64_trunc_sat_f64_u(x: f64) -> i64 {
    if x.is_nan() || x <= 0.0_f64 {
        0
    } else if x >= 18446744073709551616.0_f64 {
        u64::MAX as i64
    } else {
        (x as u64) as i64
    }
}
