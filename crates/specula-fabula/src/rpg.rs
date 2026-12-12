//! Genre-agnostic optional RPG progression (`specula.rpg.v1`, `assets/rpg.json`): attributes,
//! overflow-checked monotonic integer XP curve, safe integer/fixed-point derived-stat AST (zero
//! division-by-zero and zero cycles), perks/ability unlocks, and equipment slot bonuses.

use crate::report::{check_unknown_keys, join_path, opt_i32, opt_id, parse_i32, parse_json_bounded, require_format, valid_id, Line, Problem, MAX_FILE_BYTES, MAX_ID_LEN};
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const FORMAT: &str = "specula.rpg.v1";
pub const MAX_LEVEL: i32 = 999;
pub const MAX_XP: i64 = 1_000_000_000_000;
pub const MAX_ATTRIBUTES: usize = 32;
pub const MAX_DERIVED: usize = 64;
pub const MAX_EXPR_NODES: usize = 64;
pub const MAX_EXPR_DEPTH: usize = 8;
pub const MAX_PERKS: usize = 128;
pub const MAX_PERK_REQS: usize = 8;
pub const MAX_SLOTS: usize = 16;
pub const MAX_EQUIP_ITEMS: usize = 256;
pub const ALLOWED_SCALES: [i32; 4] = [1, 10, 100, 1000];
const MAX_CONST: i64 = 1_000_000_000;
const MAX_DIVISOR: i64 = 1_000_000;

/// One genre-agnostic base attribute definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeDef {
    pub name: Line,
    pub base: i32,
    pub min: i32,
    pub max: i32,
    pub per_level: i32,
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
                if *d == 0 {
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

/// One derived stat definition backed by a safe integer/fixed-point AST.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedDef {
    pub name: Line,
    pub expr: Expr,
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub scale: i32,
}

/// One unlockable perk or passive bonus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerkDef {
    pub name: Line,
    pub description: Line,
    pub min_level: i32,
    pub cost: i32,
    pub requires: Vec<String>,
    pub attr_req: BTreeMap<String, i32>,
    pub bonuses: BTreeMap<String, i32>,
    pub unlocks_ability: Option<String>,
}

/// Stat bonus granted while an item is equipped in a named slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipBonus {
    pub slot: String,
    pub min_level: i32,
    pub bonuses: BTreeMap<String, i32>,
}

/// Parsed `specula.rpg.v1` progression definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rpg {
    pub max_level: i32,
    pub start_level: i32,
    pub xp_curve: Vec<i64>,
    pub points_per_level: i32,
    pub perk_points_per_level: i32,
    pub attributes: BTreeMap<String, AttributeDef>,
    pub derived: BTreeMap<String, DerivedDef>,
    pub perks: BTreeMap<String, PerkDef>,
    pub equipment_slots: BTreeMap<String, Line>,
    pub equipment_bonuses: BTreeMap<String, EquipBonus>,
}

impl Rpg {
    /// Parses `assets/rpg.json` with strict schema, XP-curve, AST, and cap checks.
    pub fn parse(file: &str, text: &str) -> Result<Rpg, Vec<Problem>> {
        let doc = parse_json_bounded(file, text, MAX_FILE_BYTES).map_err(|p| vec![*p])?;
        let Some(root) = doc.as_object() else {
            return Err(vec![Problem::error(file, "not_an_object", "", "RPG file must be a JSON object")]);
        };
        let mut problems = check_unknown_keys(
            file,
            "",
            root,
            &["format", "max_level", "start_level", "xp_curve", "points_per_level", "perk_points_per_level", "attributes", "derived", "perks", "equipment_slots", "equipment_bonuses"],
        );
        if let Some(p) = require_format(file, &doc, FORMAT) {
            problems.push(p);
        }
        let max_level = parse_i32(doc.get("max_level"), file, "max_level", 1, MAX_LEVEL).unwrap_or_else(|p| {
            problems.push(*p);
            1
        });
        let start_level = opt_i32(doc.get("start_level"), file, "start_level", (1, max_level), 1, &mut problems);
        let xp_curve = parse_xp_curve(file, doc.get("xp_curve"), max_level as usize, &mut problems);
        let points_per_level = opt_i32(doc.get("points_per_level"), file, "points_per_level", (0, 100), 0, &mut problems);
        let perk_points_per_level = opt_i32(doc.get("perk_points_per_level"), file, "perk_points_per_level", (0, 10), 0, &mut problems);
        let attributes = parse_attributes(file, doc.get("attributes"), &mut problems);
        let derived = parse_derived(file, doc.get("derived"), &attributes, &mut problems);
        let perks = parse_perks(file, doc.get("perks"), max_level, &mut problems);
        let equipment_slots = parse_slots(file, doc.get("equipment_slots"), &mut problems);
        let equipment_bonuses = parse_equip_bonuses(file, doc.get("equipment_bonuses"), max_level, &mut problems);
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Rpg { max_level, start_level, xp_curve, points_per_level, perk_points_per_level, attributes, derived, perks, equipment_slots, equipment_bonuses })
    }

    /// Validates cross-references and checks for cycles in derived stats and perk prerequisites.
    pub fn validate(&self, file: &str) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut derived_deps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, def) in &self.derived {
            let mut refs = BTreeSet::new();
            def.expr.vars(&mut refs);
            let mut deps = Vec::new();
            for var in refs {
                if var == "level" || self.attributes.contains_key(&var) {
                    continue;
                }
                if let Some((k, _)) = self.derived.get_key_value(var.as_str()) {
                    deps.push(k.as_str());
                } else {
                    problems.push(Problem::error(file, "unknown_stat", &format!("derived.{id}.expr"), format!("derived stat \"{id}\" references unknown stat \"{var}\"")));
                }
            }
            derived_deps.insert(id.as_str(), deps);
        }
        for cyclic in find_cyclic_nodes(&derived_deps) {
            problems.push(Problem::error(file, "derived_cycle", &format!("derived.{cyclic}"), format!("derived stat \"{cyclic}\" is part of a circular dependency cycle")));
        }

        let mut perk_deps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, perk) in &self.perks {
            let at = format!("perks.{id}");
            let mut deps = Vec::new();
            for req in &perk.requires {
                if let Some((k, _)) = self.perks.get_key_value(req.as_str()) {
                    deps.push(k.as_str());
                } else {
                    problems.push(Problem::error(file, "unknown_perk", &join_path(&at, "requires"), format!("perk \"{id}\" requires unknown perk \"{req}\"")));
                }
            }
            for attr in perk.attr_req.keys().filter(|a| !self.attributes.contains_key(*a)) {
                problems.push(Problem::error(file, "unknown_attribute", &format!("{at}.attr_req.{attr}"), format!("perk \"{id}\" requires unknown attribute \"{attr}\"")));
            }
            for stat in perk.bonuses.keys().filter(|s| !self.attributes.contains_key(*s) && !self.derived.contains_key(*s)) {
                problems.push(Problem::error(file, "unknown_stat", &format!("{at}.bonuses.{stat}"), format!("perk \"{id}\" grants bonus to unknown stat \"{stat}\"")));
            }
            perk_deps.insert(id.as_str(), deps);
        }
        for cyclic in find_cyclic_nodes(&perk_deps) {
            problems.push(Problem::error(file, "perk_cycle", &format!("perks.{cyclic}"), format!("perk \"{cyclic}\" is part of a circular prerequisite cycle")));
        }

        for (item, equip) in &self.equipment_bonuses {
            let at = format!("equipment_bonuses.{item}");
            if !self.equipment_slots.contains_key(&equip.slot) {
                problems.push(Problem::error(file, "unknown_slot", &join_path(&at, "slot"), format!("equipment item \"{item}\" targets unknown slot \"{}\"", equip.slot)));
            }
            for stat in equip.bonuses.keys().filter(|s| !self.attributes.contains_key(*s) && !self.derived.contains_key(*s)) {
                problems.push(Problem::error(file, "unknown_stat", &format!("{at}.bonuses.{stat}"), format!("equipment item \"{item}\" grants bonus to unknown stat \"{stat}\"")));
            }
        }
        problems
    }

    /// Resolves the character level (`1..=max_level`) for a given total XP amount.
    pub fn level_for_xp(&self, xp: i64) -> i32 {
        let clamped = xp.max(0);
        let mut level = 1i32;
        for (idx, &threshold) in self.xp_curve.iter().enumerate() {
            if clamped >= threshold {
                level = (idx + 1) as i32;
            } else {
                break;
            }
        }
        level.clamp(1, self.max_level)
    }
}

/// Deterministic Kahn's topological sort returning every node involved in (or blocked by) a cycle.
fn find_cyclic_nodes<'a>(deps: &BTreeMap<&'a str, Vec<&'a str>>) -> Vec<&'a str> {
    let mut indegree: BTreeMap<&'a str, usize> = BTreeMap::new();
    let mut rev: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    for (&node, edges) in deps {
        indegree.insert(node, edges.len());
        for &dep in edges {
            rev.entry(dep).or_default().push(node);
        }
    }
    let mut queue: VecDeque<&'a str> = indegree.iter().filter(|(_, &deg)| deg == 0).map(|(&n, _)| n).collect();
    let mut visited = 0usize;
    while let Some(node) = queue.pop_front() {
        visited += 1;
        for &dep in rev.get(node).into_iter().flatten() {
            if let Some(deg) = indegree.get_mut(dep) {
                *deg = deg.saturating_sub(1);
                if *deg == 0 {
                    queue.push_back(dep);
                }
            }
        }
    }
    if visited == deps.len() {
        return Vec::new();
    }
    indegree.into_iter().filter(|(_, deg)| *deg > 0).map(|(n, _)| n).collect()
}

fn parse_xp_curve(file: &str, v: Option<&Json>, max_level: usize, problems: &mut Vec<Problem>) -> Vec<i64> {
    let Some(items) = v.and_then(Json::as_array) else {
        problems.push(Problem::error(file, "bad_xp_curve", "xp_curve", "\"xp_curve\" must be a list of strictly increasing integer XP thresholds"));
        return Vec::new();
    };
    if items.len() != max_level {
        problems.push(Problem::error(file, "xp_curve_length", "xp_curve", format!("\"xp_curve\" has {} entries, but \"max_level\" is {max_level}", items.len())));
        return Vec::new();
    }
    let mut curve = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let at = format!("xp_curve[{i}]");
        let Some(xp) = item.as_i64().filter(|n| (0..=MAX_XP).contains(n)) else {
            problems.push(Problem::error(file, "bad_xp", &at, format!("XP threshold must be an integer in 0..={MAX_XP}")));
            return Vec::new();
        };
        if i == 0 && xp != 0 {
            problems.push(Problem::error(file, "xp_curve_start", &at, "level 1 threshold xp_curve[0] must be 0"));
        }
        if curve.last().is_some_and(|&prev| xp <= prev) {
            problems.push(Problem::error(file, "xp_curve_not_monotonic", &at, format!("xp_curve[{i}] ({xp}) must be strictly greater than the previous level's threshold")));
        }
        curve.push(xp);
    }
    curve
}

fn parse_attributes(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> BTreeMap<String, AttributeDef> {
    let mut out = BTreeMap::new();
    let Some(pairs) = v.and_then(Json::as_object).filter(|p| !p.is_empty() && p.len() <= MAX_ATTRIBUTES) else {
        problems.push(Problem::error(file, "bad_attributes", "attributes", format!("RPG file must define 1..={MAX_ATTRIBUTES} attributes")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("attributes.{id}");
        if !valid_id(id, MAX_ID_LEN) || matches!(id.as_str(), "level" | "xp") {
            problems.push(Problem::error(file, "bad_id", &at, "attribute id must match [a-z][a-z0-9_]{0,63} and cannot be \"level\" or \"xp\""));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("attribute \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "attribute definition must be a JSON object"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["name", "base", "min", "max", "per_level"]));
        let Ok(name) = Line::parse(entry.get("name"), file, &join_path(&at, "name")).map_err(|p| problems.push(*p)) else { continue };
        let Ok(min) = parse_i32(entry.get("min"), file, &join_path(&at, "min"), -1_000_000, 1_000_000).map_err(|p| problems.push(*p)) else { continue };
        let Ok(max) = parse_i32(entry.get("max"), file, &join_path(&at, "max"), -1_000_000, 1_000_000).map_err(|p| problems.push(*p)) else { continue };
        if min > max {
            problems.push(Problem::error(file, "bad_range", &at, format!("attribute \"{id}\" min ({min}) exceeds max ({max})")));
            continue;
        }
        let Ok(base) = parse_i32(entry.get("base"), file, &join_path(&at, "base"), min, max).map_err(|p| problems.push(*p)) else { continue };
        let per_level = opt_i32(entry.get("per_level"), file, &join_path(&at, "per_level"), (-10_000, 10_000), 0, problems);
        out.insert(id.clone(), AttributeDef { name, base, min, max, per_level });
    }
    out
}

fn parse_derived(file: &str, v: Option<&Json>, attrs: &BTreeMap<String, AttributeDef>, problems: &mut Vec<Problem>) -> BTreeMap<String, DerivedDef> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= MAX_DERIVED) else {
        problems.push(Problem::error(file, "bad_derived", "derived", format!("\"derived\" must be an object of at most {MAX_DERIVED} stats")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("derived.{id}");
        if !valid_id(id, MAX_ID_LEN) || matches!(id.as_str(), "level" | "xp") || attrs.contains_key(id) {
            problems.push(Problem::error(file, "bad_id", &at, format!("derived stat id \"{id}\" is invalid or collides with an attribute/built-in")));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("derived stat \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "derived stat must be a JSON object"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["name", "expr", "min", "max", "scale"]));
        let Ok(name) = Line::parse(entry.get("name"), file, &join_path(&at, "name")).map_err(|p| problems.push(*p)) else { continue };
        let scale = match entry.get("scale").filter(|j| !j.is_null()) {
            None => 1,
            Some(j) => match j.as_i64().and_then(|n| i32::try_from(n).ok()).filter(|s| ALLOWED_SCALES.contains(s)) {
                Some(s) => s,
                None => {
                    problems.push(Problem::error(file, "bad_scale", &join_path(&at, "scale"), "\"scale\" must be 1, 10, 100 or 1000"));
                    1
                }
            },
        };
        let min = entry.get("min").filter(|j| !j.is_null()).and_then(|j| parse_i32(Some(j), file, &join_path(&at, "min"), -1_000_000, 1_000_000).map_err(|p| problems.push(*p)).ok());
        let max = entry.get("max").filter(|j| !j.is_null()).and_then(|j| parse_i32(Some(j), file, &join_path(&at, "max"), -1_000_000, 1_000_000).map_err(|p| problems.push(*p)).ok());
        if min.zip(max).is_some_and(|(lo, hi)| lo > hi) {
            problems.push(Problem::error(file, "bad_range", &at, format!("derived stat \"{id}\" min exceeds max")));
        }
        let mut budget = MAX_EXPR_NODES;
        match entry.get("expr") {
            None => problems.push(Problem::error(file, "missing_expr", &join_path(&at, "expr"), "derived stat requires an \"expr\" AST")),
            Some(j) => match parse_expr(file, &join_path(&at, "expr"), j, 0, &mut budget) {
                Ok(expr) => {
                    out.insert(id.clone(), DerivedDef { name, expr, min, max, scale });
                }
                Err(p) => problems.push(*p),
            },
        }
    }
    out
}

fn parse_expr(file: &str, at: &str, v: &Json, depth: usize, budget: &mut usize) -> Result<Expr, Box<Problem>> {
    if depth > MAX_EXPR_DEPTH {
        return Err(Box::new(Problem::error(file, "expr_too_deep", at, format!("expression nests deeper than {MAX_EXPR_DEPTH} levels"))));
    }
    if *budget == 0 {
        return Err(Box::new(Problem::error(file, "expr_too_large", at, format!("expression exceeds {MAX_EXPR_NODES} AST nodes"))));
    }
    *budget -= 1;
    let Some(pairs) = v.as_object().filter(|o| o.len() == 1) else {
        return Err(Box::new(Problem::error(file, "bad_expr", at, "expression node must be a single-key object (const, var, add, sub, mul, div, div_or, min, max, clamp)")));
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

fn parse_int_map(file: &str, at: &str, v: Option<&Json>, max_entries: usize, range: (i32, i32), problems: &mut Vec<Problem>) -> BTreeMap<String, i32> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= max_entries) else {
        problems.push(Problem::error(file, "not_an_object", at, format!("expected an object of at most {max_entries} integer entries")));
        return out;
    };
    for (k, val) in pairs {
        let k_at = join_path(at, k);
        if !valid_id(k, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &k_at, "stat id must match [a-z][a-z0-9_]{0,63}"));
        } else if out.contains_key(k) {
            problems.push(Problem::error(file, "duplicate_key", &k_at, format!("stat \"{k}\" is listed twice")));
        } else if let Ok(n) = parse_i32(Some(val), file, &k_at, range.0, range.1).map_err(|p| problems.push(*p)) {
            out.insert(k.clone(), n);
        }
    }
    out
}

fn parse_perks(file: &str, v: Option<&Json>, max_level: i32, problems: &mut Vec<Problem>) -> BTreeMap<String, PerkDef> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= MAX_PERKS) else {
        problems.push(Problem::error(file, "bad_perks", "perks", format!("\"perks\" must be an object of at most {MAX_PERKS} perks")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("perks.{id}");
        if !valid_id(id, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "perk id must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("perk \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "perk definition must be a JSON object"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["name", "description", "min_level", "cost", "requires", "attr_req", "bonuses", "unlocks_ability"]));
        let Ok(name) = Line::parse(entry.get("name"), file, &join_path(&at, "name")).map_err(|p| problems.push(*p)) else { continue };
        let Ok(description) = Line::parse(entry.get("description"), file, &join_path(&at, "description")).map_err(|p| problems.push(*p)) else { continue };
        let min_level = opt_i32(entry.get("min_level"), file, &join_path(&at, "min_level"), (1, max_level), 1, problems);
        let cost = opt_i32(entry.get("cost"), file, &join_path(&at, "cost"), (0, 100), 1, problems);
        let mut requires = Vec::new();
        if let Some(reqs) = entry.get("requires").filter(|j| !j.is_null()) {
            match reqs.as_array().filter(|list| list.len() <= MAX_PERK_REQS) {
                Some(list) => {
                    let mut seen = BTreeSet::new();
                    for (i, r) in list.iter().enumerate() {
                        let req_at = format!("{at}.requires[{i}]");
                        if let Some(s) = opt_id(Some(r), file, &req_at, "prerequisite perk id", problems) {
                            if seen.insert(s.clone()) {
                                requires.push(s);
                            } else {
                                problems.push(Problem::error(file, "duplicate_prereq", &req_at, format!("perk \"{id}\" lists prerequisite \"{s}\" more than once")));
                            }
                        }
                    }
                }
                None => problems.push(Problem::error(file, "bad_requires", &join_path(&at, "requires"), format!("\"requires\" must be a list of at most {MAX_PERK_REQS} perk ids"))),
            }
        }
        let attr_req = parse_int_map(file, &join_path(&at, "attr_req"), entry.get("attr_req"), MAX_ATTRIBUTES, (-1_000_000, 1_000_000), problems);
        let bonuses = parse_int_map(file, &join_path(&at, "bonuses"), entry.get("bonuses"), MAX_ATTRIBUTES + MAX_DERIVED, (-100_000, 100_000), problems);
        let unlocks_ability = opt_id(entry.get("unlocks_ability"), file, &join_path(&at, "unlocks_ability"), "ability id", problems);
        out.insert(id.clone(), PerkDef { name, description, min_level, cost, requires, attr_req, bonuses, unlocks_ability });
    }
    out
}

fn parse_slots(file: &str, v: Option<&Json>, problems: &mut Vec<Problem>) -> BTreeMap<String, Line> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= MAX_SLOTS) else {
        problems.push(Problem::error(file, "bad_slots", "equipment_slots", format!("\"equipment_slots\" must be an object of at most {MAX_SLOTS} slots")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("equipment_slots.{id}");
        if !valid_id(id, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "slot id must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("equipment slot \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "equipment slot must be {name}"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["name"]));
        if let Ok(name) = Line::parse(entry.get("name"), file, &join_path(&at, "name")).map_err(|p| problems.push(*p)) {
            out.insert(id.clone(), name);
        }
    }
    out
}

fn parse_equip_bonuses(file: &str, v: Option<&Json>, max_level: i32, problems: &mut Vec<Problem>) -> BTreeMap<String, EquipBonus> {
    let mut out = BTreeMap::new();
    let Some(val) = v.filter(|j| !j.is_null()) else { return out };
    let Some(pairs) = val.as_object().filter(|p| p.len() <= MAX_EQUIP_ITEMS) else {
        problems.push(Problem::error(file, "bad_equipment_bonuses", "equipment_bonuses", format!("\"equipment_bonuses\" must be an object of at most {MAX_EQUIP_ITEMS} items")));
        return out;
    };
    for (id, entry) in pairs {
        let at = format!("equipment_bonuses.{id}");
        if !valid_id(id, MAX_ID_LEN) {
            problems.push(Problem::error(file, "bad_id", &at, "equipment item id must match [a-z][a-z0-9_]{0,63}"));
            continue;
        }
        if out.contains_key(id) {
            problems.push(Problem::error(file, "duplicate_key", &at, format!("equipment item \"{id}\" is defined twice")));
            continue;
        }
        let Some(obj) = entry.as_object() else {
            problems.push(Problem::error(file, "not_an_object", &at, "equipment bonus must be {slot, min_level?, bonuses}"));
            continue;
        };
        problems.extend(check_unknown_keys(file, &at, obj, &["slot", "min_level", "bonuses"]));
        let Some(slot) = opt_id(entry.get("slot"), file, &join_path(&at, "slot"), "equipment \"slot\"", problems) else {
            if entry.get("slot").is_none_or(Json::is_null) {
                problems.push(Problem::error(file, "bad_id", &join_path(&at, "slot"), "equipment \"slot\" is required"));
            }
            continue;
        };
        let min_level = opt_i32(entry.get("min_level"), file, &join_path(&at, "min_level"), (1, max_level), 1, problems);
        let bonuses = parse_int_map(file, &join_path(&at, "bonuses"), entry.get("bonuses"), MAX_ATTRIBUTES + MAX_DERIVED, (-100_000, 100_000), problems);
        out.insert(id.clone(), EquipBonus { slot, min_level, bonuses });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "format": "specula.rpg.v1",
      "max_level": 4,
      "start_level": 1,
      "xp_curve": [0, 100, 250, 500],
      "points_per_level": 2,
      "attributes": {
        "grit": { "name": { "key": "stat.grit", "text": "Grit" }, "base": 5, "min": 1, "max": 50, "per_level": 1 }
      },
      "derived": {
        "max_hp": {
          "name": { "key": "stat.max_hp", "text": "Max HP" },
          "expr": { "add": [{ "const": 50 }, { "mul": [{ "var": "grit" }, { "const": 10 }] }] }
        },
        "half_hp": {
          "name": { "key": "stat.half_hp", "text": "Half HP" },
          "expr": { "div": [{ "var": "max_hp" }, 2] }
        }
      },
      "perks": {
        "ward_mastery": {
          "name": { "key": "perk.ward", "text": "Ward Mastery" },
          "description": { "key": "perk.ward.desc", "text": "Unlocks Ward." },
          "min_level": 2,
          "unlocks_ability": "ward"
        }
      }
    }"#;

    #[test]
    fn parses_valid_rpg_and_evaluates_expr_safely() {
        let rpg = Rpg::parse("assets/rpg.json", SAMPLE).unwrap();
        assert!(rpg.validate("assets/rpg.json").is_empty());
        assert_eq!((rpg.level_for_xp(0), rpg.level_for_xp(250), rpg.level_for_xp(9_999)), (1, 3, 4));
        assert_eq!(rpg.derived["max_hp"].expr.eval(&|k| (k == "grit").then_some(5)), Ok(100));
        let div_or = Expr::DivOr(Box::new(Expr::Const(10)), Box::new(Expr::Const(0)), Box::new(Expr::Const(7)));
        assert_eq!(div_or.eval(&|_| None), Ok(7));
    }

    #[test]
    fn rejects_non_monotonic_xp_div_by_zero_and_derived_cycles() {
        let non_mono = SAMPLE.replace("[0, 100, 250, 500]", "[0, 250, 250, 500]");
        assert!(Rpg::parse("r.json", &non_mono).unwrap_err().iter().any(|p| p.code == "xp_curve_not_monotonic"));
        let div0 = SAMPLE.replace(r#"[{ "var": "max_hp" }, 2]"#, r#"[{ "var": "max_hp" }, 0]"#);
        assert!(Rpg::parse("r.json", &div0).unwrap_err().iter().any(|p| p.code == "bad_divisor"));
        let cyclic = SAMPLE.replace(r#"{ "var": "grit" }"#, r#"{ "var": "half_hp" }"#);
        let rpg = Rpg::parse("r.json", &cyclic).unwrap();
        assert!(rpg.validate("r.json").iter().any(|p| p.code == "derived_cycle"));

        // Duplicate keys, duplicate prereqs, null scale, and equipment bonus on derived stat.
        let dup_attr = SAMPLE.replace(
            r#""grit": { "name": { "key": "stat.grit", "text": "Grit" }, "base": 5, "min": 1, "max": 50, "per_level": 1 }"#,
            r#""grit": { "name": { "key": "stat.grit", "text": "Grit" }, "base": 5, "min": 1, "max": 50 }, "grit": { "name": { "key": "stat.grit", "text": "Grit" }, "base": 5, "min": 1, "max": 50 }"#,
        );
        assert!(Rpg::parse("r.json", &dup_attr).unwrap_err().iter().any(|p| p.code == "duplicate_key"));

        let dup_req = SAMPLE.replace(r#""min_level": 2,"#, r#""min_level": 2, "requires": ["ward_mastery", "ward_mastery"],"#);
        assert!(Rpg::parse("r.json", &dup_req).unwrap_err().iter().any(|p| p.code == "duplicate_prereq"));

        let with_equip = SAMPLE.replace(
            r#""unlocks_ability": "ward"
        }
      }
    }"#,
            r#""unlocks_ability": "ward"
        }
      },
      "equipment_slots": { "charm": { "name": { "key": "slot.charm", "text": "Charm" } } },
      "equipment_bonuses": { "heart_charm": { "slot": "charm", "bonuses": { "max_hp": 25 } } }
    }"#,
        )
        .replace(r#""name": { "key": "stat.max_hp", "text": "Max HP" },"#, r#""name": { "key": "stat.max_hp", "text": "Max HP" }, "scale": null,"#);
        let rpg_eq = Rpg::parse("r.json", &with_equip).unwrap();
        assert!(rpg_eq.validate("r.json").is_empty());
    }
}
