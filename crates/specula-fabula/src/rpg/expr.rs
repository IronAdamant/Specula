//! Safe integer/fixed-point expression AST for derived RPG stats.
//!
//! Division by zero is impossible by construction: `Div` accepts only a validated positive integer
//! divisor (`1..=1_000_000`), and `DivOr` falls back cleanly whenever a dynamic denominator is 0.
//! Interval evaluation over attribute and level bounds verifies that expressions cannot overflow
//! `i64` at any reachable character state.

use crate::report::{clamp_i64, join_path, valid_id, Problem, MAX_ID_LEN};
use specula_core::Json;
use std::collections::BTreeSet;

pub const MAX_EXPR_NODES: usize = 64;
pub const MAX_EXPR_DEPTH: usize = 8;
pub(crate) const MAX_CONST: i64 = 1_000_000_000;
pub(crate) const MAX_DIVISOR: i64 = 1_000_000;

/// Closed integer interval `[lo, hi]` used for checked overflow analysis and bounded reachability.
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
        let (mut lo, mut hi) = if den.lo <= 0 && den.hi >= 0 {
            (fallback.lo, fallback.hi)
        } else {
            (i64::MAX, i64::MIN)
        };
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
        if lo_b.hi > hi_b.lo {
            return Err("bad_clamp_bounds");
        }
        let lo = self.lo.max(lo_b.lo).min(hi_b.lo);
        let hi = self.hi.min(hi_b.hi).max(lo_b.hi);
        Ok(Interval::new(lo, hi))
    }

    pub fn clamp_opt(self, min: Option<i32>, max: Option<i32>) -> Interval {
        let min_v = i64::from(min.unwrap_or(i32::MIN));
        let max_v = i64::from(max.unwrap_or(i32::MAX));
        Interval::new(clamp_i64(self.lo, min_v, max_v), clamp_i64(self.hi, min_v, max_v))
    }
}

/// Safe integer/fixed-point expression AST for derived stats (zero division-by-zero by construction).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Const(i64),
    Var(String),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    /// Integer division by a validated positive constant (`1..=1_000_000`).
    Div(Box<Expr>, i64),
    /// Safe dynamic division returning `fallback` when the denominator evaluates to 0.
    DivOr(Box<Expr>, Box<Expr>, Box<Expr>),
    Min(Box<Expr>, Box<Expr>),
    Max(Box<Expr>, Box<Expr>),
    Clamp(Box<Expr>, Box<Expr>, Box<Expr>),
}

impl Expr {
    /// Evaluates the expression using checked `i64` arithmetic.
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

    /// Evaluates a sound closed interval over variable intervals using checked `i64` arithmetic.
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

    /// Collects all variable names referenced by this expression in deterministic sorted order.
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

pub(crate) fn parse_expr(file: &str, at: &str, v: &Json, depth: usize, budget: &mut usize) -> Result<Expr, Box<Problem>> {
    if depth > MAX_EXPR_DEPTH {
        return Err(Box::new(Problem::error(file, "expr_too_deep", at, format!("expression nests deeper than {MAX_EXPR_DEPTH} levels"))));
    }
    if *budget == 0 {
        return Err(Box::new(Problem::error(file, "expr_too_large", at, format!("expression exceeds {MAX_EXPR_NODES} AST nodes"))));
    }
    *budget -= 1;
    let Some(pairs) = v.as_object().filter(|o| o.len() == 1) else {
        return Err(Box::new(Problem::error(
            file,
            "bad_expr",
            at,
            "expression node must be a single-key object (const, var, add, sub, mul, div, div_or, min, max, clamp)",
        )));
    };
    let (op, arg) = &pairs[0];
    let op_at = join_path(at, op);
    match op.as_str() {
        "const" => arg
            .as_i64()
            .filter(|v| (-MAX_CONST..=MAX_CONST).contains(v))
            .map(Expr::Const)
            .ok_or_else(|| Box::new(Problem::error(file, "bad_const", &op_at, format!("\"const\" must be an integer in -{MAX_CONST}..={MAX_CONST}")))),
        "var" => arg
            .as_str()
            .filter(|s| valid_id(s, MAX_ID_LEN))
            .map(|s| Expr::Var(s.to_owned()))
            .ok_or_else(|| Box::new(Problem::error(file, "bad_var", &op_at, "\"var\" must name \"level\", an attribute or a derived stat"))),
        "add" | "sub" | "mul" | "min" | "max" => {
            let Some([a, b]) = arg.as_array() else {
                return Err(Box::new(Problem::error(file, "bad_expr", &op_at, format!("\"{op}\" expects [left, right]"))));
            };
            let lhs = Box::new(parse_expr(file, &format!("{op_at}[0]"), a, depth + 1, budget)?);
            let rhs = Box::new(parse_expr(file, &format!("{op_at}[1]"), b, depth + 1, budget)?);
            Ok(match op.as_str() {
                "add" => Expr::Add(lhs, rhs),
                "sub" => Expr::Sub(lhs, rhs),
                "mul" => Expr::Mul(lhs, rhs),
                "min" => Expr::Min(lhs, rhs),
                _ => Expr::Max(lhs, rhs),
            })
        }
        "div" => {
            let Some([a, d]) = arg.as_array() else {
                return Err(Box::new(Problem::error(file, "bad_expr", &op_at, "\"div\" expects [expr, positive_divisor]")));
            };
            let lhs = Box::new(parse_expr(file, &format!("{op_at}[0]"), a, depth + 1, budget)?);
            let divisor = d
                .as_i64()
                .filter(|n| (1..=MAX_DIVISOR).contains(n))
                .ok_or_else(|| Box::new(Problem::error(file, "bad_divisor", &format!("{op_at}[1]"), format!("\"div\" divisor must be a positive integer constant in 1..={MAX_DIVISOR}"))))?;
            Ok(Expr::Div(lhs, divisor))
        }
        "div_or" | "clamp" => {
            let Some([a, b, c]) = arg.as_array() else {
                return Err(Box::new(Problem::error(file, "bad_expr", &op_at, format!("\"{op}\" expects a 3-element array"))));
            };
            let x = Box::new(parse_expr(file, &format!("{op_at}[0]"), a, depth + 1, budget)?);
            let y = Box::new(parse_expr(file, &format!("{op_at}[1]"), b, depth + 1, budget)?);
            let z = Box::new(parse_expr(file, &format!("{op_at}[2]"), c, depth + 1, budget)?);
            Ok(if op == "div_or" { Expr::DivOr(x, y, z) } else { Expr::Clamp(x, y, z) })
        }
        other => Err(Box::new(Problem::error(file, "unknown_op", &op_at, format!("unknown expression operator \"{other}\"")))),
    }
}
