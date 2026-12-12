//! Safe integer/fixed-point expression AST for derived RPG stats (`specula.rpg.v1`).
//!
//! Division by zero is impossible by construction: `Div` accepts only a validated positive integer
//! divisor (`1..=1_000_000`), and `DivOr` returns `fallback` whenever the dynamic denominator is 0.
//! Checked `Interval` arithmetic proves at load time that expressions cannot overflow `i64`.

use crate::data::bad;
use specula_sdk::{SdkError, Value};
use std::collections::BTreeSet;

pub const MAX_EXPR_NODES: usize = 64;
pub const MAX_EXPR_DEPTH: usize = 8;
pub const MAX_CONST: i64 = 1_000_000_000;
pub const MAX_DIVISOR: i64 = 1_000_000;

/// Closed integer interval `[lo, hi]` for overflow verification at data load time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub const fn point(v: i64) -> Interval {
        Interval { lo: v, hi: v }
    }

    pub fn new(lo: i64, hi: i64) -> Interval {
        Interval { lo: lo.min(hi), hi: lo.max(hi) }
    }

    pub fn checked_add(self, other: Interval) -> Result<Interval, &'static str> {
        let lo = self.lo.checked_add(other.lo).ok_or("overflow")?;
        let hi = self.hi.checked_add(other.hi).ok_or("overflow")?;
        Ok(Interval { lo, hi })
    }

    pub fn checked_sub(self, other: Interval) -> Result<Interval, &'static str> {
        let lo = self.lo.checked_sub(other.hi).ok_or("overflow")?;
        let hi = self.hi.checked_sub(other.lo).ok_or("overflow")?;
        Ok(Interval { lo, hi })
    }

    pub fn checked_mul(self, other: Interval) -> Result<Interval, &'static str> {
        let corners = [
            self.lo.checked_mul(other.lo).ok_or("overflow")?,
            self.lo.checked_mul(other.hi).ok_or("overflow")?,
            self.hi.checked_mul(other.lo).ok_or("overflow")?,
            self.hi.checked_mul(other.hi).ok_or("overflow")?,
        ];
        let lo = corners.into_iter().min().unwrap_or(0);
        let hi = corners.into_iter().max().unwrap_or(0);
        Ok(Interval { lo, hi })
    }

    pub fn div_pos_const(self, d: i64) -> Result<Interval, &'static str> {
        if d <= 0 {
            return Err("div_by_zero");
        }
        let lo = self.lo.checked_div(d).ok_or("overflow")?;
        let hi = self.hi.checked_div(d).ok_or("overflow")?;
        Ok(Interval::new(lo, hi))
    }

    pub fn div_or(self, den: Interval, fallback: Interval) -> Result<Interval, &'static str> {
        let (mut lo, mut hi) = if den.lo <= 0 && den.hi >= 0 { (fallback.lo, fallback.hi) } else { (i64::MAX, i64::MIN) };
        let mut push_div = |num: Interval, d_lo: i64, d_hi: i64| -> Result<(), &'static str> {
            for n in [num.lo, num.hi] {
                for d in [d_lo, d_hi] {
                    let q = n.checked_div(d).ok_or("overflow")?;
                    lo = lo.min(q);
                    hi = hi.max(q);
                }
            }
            Ok(())
        };
        if den.lo <= 0 && den.hi >= 0 {
            if den.hi >= 1 {
                push_div(self, 1, den.hi)?;
            }
            if den.lo <= -1 {
                push_div(self, den.lo, -1)?;
            }
        } else {
            push_div(self, den.lo, den.hi)?;
        }
        Ok(Interval { lo, hi })
    }

    pub fn clamp_bounds(self, lo_b: Interval, hi_b: Interval) -> Result<Interval, &'static str> {
        if lo_b.lo > hi_b.hi {
            return Err("bad_clamp_bounds");
        }
        let lo = self.lo.max(lo_b.lo).min(hi_b.lo);
        let hi = self.hi.min(hi_b.hi).max(lo_b.hi);
        Ok(Interval::new(lo, hi))
    }

    pub fn clamp_opt(self, min: Option<i32>, max: Option<i32>) -> Interval {
        let min_v = i64::from(min.unwrap_or(i32::MIN));
        let max_v = i64::from(max.unwrap_or(i32::MAX));
        let (lo_b, hi_b) = (min_v.min(max_v), min_v.max(max_v));
        Interval::new(self.lo.clamp(lo_b, hi_b), self.hi.clamp(lo_b, hi_b))
    }
}

/// Safe integer/fixed-point expression AST for derived RPG stats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Const(i64),
    Var(String),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, i64),
    DivOr(Box<Expr>, Box<Expr>, Box<Expr>),
    Min(Box<Expr>, Box<Expr>),
    Max(Box<Expr>, Box<Expr>),
    Clamp(Box<Expr>, Box<Expr>, Box<Expr>),
}

impl Expr {
    pub fn eval(&self, lookup: &dyn Fn(&str) -> Option<i64>) -> Result<i64, &'static str> {
        match self {
            Expr::Const(n) => Ok(*n),
            Expr::Var(name) => lookup(name).ok_or("unknown_var"),
            Expr::Add(a, b) => a.eval(lookup)?.checked_add(b.eval(lookup)?).ok_or("overflow"),
            Expr::Sub(a, b) => a.eval(lookup)?.checked_sub(b.eval(lookup)?).ok_or("overflow"),
            Expr::Mul(a, b) => a.eval(lookup)?.checked_mul(b.eval(lookup)?).ok_or("overflow"),
            Expr::Div(a, d) => {
                if *d <= 0 {
                    return Err("div_by_zero");
                }
                a.eval(lookup)?.checked_div(*d).ok_or("overflow")
            }
            Expr::DivOr(a, b, fb) => {
                let (num, den) = (a.eval(lookup)?, b.eval(lookup)?);
                if den == 0 { fb.eval(lookup) } else { num.checked_div(den).ok_or("overflow") }
            }
            Expr::Min(a, b) => Ok(a.eval(lookup)?.min(b.eval(lookup)?)),
            Expr::Max(a, b) => Ok(a.eval(lookup)?.max(b.eval(lookup)?)),
            Expr::Clamp(x, lo, hi) => {
                let (xv, lv, hv) = (x.eval(lookup)?, lo.eval(lookup)?, hi.eval(lookup)?);
                if lv > hv {
                    return Err("bad_clamp_bounds");
                }
                Ok(xv.clamp(lv, hv))
            }
        }
    }

    pub fn eval_interval(&self, lookup: &dyn Fn(&str) -> Option<Interval>) -> Result<Interval, &'static str> {
        match self {
            Expr::Const(n) => Ok(Interval::point(*n)),
            Expr::Var(name) => lookup(name).ok_or("unknown_var"),
            Expr::Add(a, b) => a.eval_interval(lookup)?.checked_add(b.eval_interval(lookup)?),
            Expr::Sub(a, b) => a.eval_interval(lookup)?.checked_sub(b.eval_interval(lookup)?),
            Expr::Mul(a, b) => a.eval_interval(lookup)?.checked_mul(b.eval_interval(lookup)?),
            Expr::Div(a, d) => a.eval_interval(lookup)?.div_pos_const(*d),
            Expr::DivOr(a, b, fb) => a.eval_interval(lookup)?.div_or(b.eval_interval(lookup)?, fb.eval_interval(lookup)?),
            Expr::Min(a, b) => {
                let (av, bv) = (a.eval_interval(lookup)?, b.eval_interval(lookup)?);
                Ok(Interval { lo: av.lo.min(bv.lo), hi: av.hi.min(bv.hi) })
            }
            Expr::Max(a, b) => {
                let (av, bv) = (a.eval_interval(lookup)?, b.eval_interval(lookup)?);
                Ok(Interval { lo: av.lo.max(bv.lo), hi: av.hi.max(bv.hi) })
            }
            Expr::Clamp(x, lo, hi) => x.eval_interval(lookup)?.clamp_bounds(lo.eval_interval(lookup)?, hi.eval_interval(lookup)?),
        }
    }

    pub fn vars(&self, out: &mut BTreeSet<String>) {
        match self {
            Expr::Const(_) => {}
            Expr::Var(name) => {
                out.insert(name.clone());
            }
            Expr::Div(a, _) => a.vars(out),
            Expr::Add(a, b) | Expr::Sub(a, b) | Expr::Mul(a, b) | Expr::Min(a, b) | Expr::Max(a, b) => {
                a.vars(out);
                b.vars(out);
            }
            Expr::DivOr(a, b, c) | Expr::Clamp(a, b, c) => {
                a.vars(out);
                b.vars(out);
                c.vars(out);
            }
        }
    }
}

pub(crate) fn parse_expr(v: &Value, at: &str, depth: usize, budget: &mut usize) -> Result<Expr, SdkError> {
    if depth > MAX_EXPR_DEPTH {
        return Err(bad(at, &format!("nests deeper than {MAX_EXPR_DEPTH}")));
    }
    if *budget == 0 {
        return Err(bad(at, &format!("exceeds {MAX_EXPR_NODES} AST nodes")));
    }
    *budget -= 1;
    let m = v.as_map().filter(|m| m.len() == 1).ok_or_else(|| bad(at, "must be a single-key expr object"))?;
    let (op, arg) = m.iter().next().expect("one key");
    let op_at = format!("{at}.{op}");
    match op.as_str() {
        "const" => arg
            .as_i64()
            .filter(|n| (-MAX_CONST..=MAX_CONST).contains(n))
            .map(Expr::Const)
            .ok_or_else(|| bad(&op_at, &format!("must be an integer in -{MAX_CONST}..={MAX_CONST}"))),
        "var" => arg
            .as_str()
            .filter(|s| specula_sdk::valid_name(s, 64))
            .map(|s| Expr::Var(s.to_owned()))
            .ok_or_else(|| bad(&op_at, "must name 'level', an attribute, or a derived stat")),
        "add" | "sub" | "mul" | "min" | "max" => {
            let Some([a, b]) = arg.as_list() else {
                return Err(bad(&op_at, "expects [left, right]"));
            };
            let lhs = Box::new(parse_expr(a, &format!("{op_at}[0]"), depth + 1, budget)?);
            let rhs = Box::new(parse_expr(b, &format!("{op_at}[1]"), depth + 1, budget)?);
            Ok(match op.as_str() {
                "add" => Expr::Add(lhs, rhs),
                "sub" => Expr::Sub(lhs, rhs),
                "mul" => Expr::Mul(lhs, rhs),
                "min" => Expr::Min(lhs, rhs),
                _ => Expr::Max(lhs, rhs),
            })
        }
        "div" => {
            let Some([a, d]) = arg.as_list() else {
                return Err(bad(&op_at, "expects [expr, positive_divisor]"));
            };
            let lhs = Box::new(parse_expr(a, &format!("{op_at}[0]"), depth + 1, budget)?);
            let divisor = d
                .as_i64()
                .filter(|n| (1..=MAX_DIVISOR).contains(n))
                .ok_or_else(|| bad(&format!("{op_at}[1]"), &format!("divisor must be in 1..={MAX_DIVISOR}")))?;
            Ok(Expr::Div(lhs, divisor))
        }
        "div_or" | "clamp" => {
            let Some([a, b, c]) = arg.as_list() else {
                return Err(bad(&op_at, "expects a 3-element array"));
            };
            let x = Box::new(parse_expr(a, &format!("{op_at}[0]"), depth + 1, budget)?);
            let y = Box::new(parse_expr(b, &format!("{op_at}[1]"), depth + 1, budget)?);
            let z = Box::new(parse_expr(c, &format!("{op_at}[2]"), depth + 1, budget)?);
            Ok(if op == "div_or" { Expr::DivOr(x, y, z) } else { Expr::Clamp(x, y, z) })
        }
        other => Err(bad(&op_at, &format!("unknown expression operator '{other}'"))),
    }
}
