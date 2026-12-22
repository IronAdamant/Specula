//! Fail-closed package and target scoping for `examen gate`.
//!
//! As the workspace scales past 50+ crates and 1M+ LOC, rebuilding and running all 300+ test
//! binaries for a gallery screenshot commit or a single-crate change wastes tens of minutes.
//! `Scope::compute` narrows `Tier::Tests` and `Tier::Engine` changes strictly to the targets
//! mathematically affected by the changed paths:
//!
//! - **`Tier::Tests`:** maps each `changed::READ_BY_TESTS` document/folder to the exact test
//!   targets that read it (skipping `clippy` and GPU probes when no Rust changed), maps single
//!   integration tests (`crates/<dir>/tests/<stem>.rs`) to `-p <pkg> --test <stem>`, and maps
//!   `tools/tabula` / `tools/examen` directly to their packages.
//! - **`Tier::Engine`:** parses the workspace `Cargo.toml` dependency graph (pure `std`, zero
//!   external crates) and computes the exact transitive reverse-dependency closure of every
//!   changed crate. Any root config, manifest (`Cargo.toml`/`clippy.toml`), `Cargo.lock`, game,
//!   workflow, `changed.rs`/`scope.rs`, unknown path, or `--all`/`--tier` flag fails closed to
//!   [`Scope::Workspace`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use specula_core::Json;

use crate::changed::{self, Change, Tier, DECIDES_THE_SIZE};

/// Which targets of one workspace package need to be tested and linted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetKind {
    /// Every target of the package (`--lib`, `--bins`, `--tests`, `--examples`, `--benches`, `--doc`).
    All,
    /// Only specific targets within the package (used for surgical `Tier::Tests` runs).
    Selective {
        lib: bool,
        all_tests: bool,
        tests: BTreeSet<String>,
        all_targets_clippy: bool,
    },
}

impl TargetKind {
    fn selective() -> Self {
        Self::Selective { lib: false, all_tests: false, tests: BTreeSet::new(), all_targets_clippy: false }
    }

    fn merge(&mut self, other: Self) {
        match (self, other) {
            (s, Self::All) => *s = Self::All,
            (Self::All, _) => {}
            (
                Self::Selective { lib, all_tests, tests, all_targets_clippy },
                Self::Selective { lib: ol, all_tests: oat, tests: ot, all_targets_clippy: oac },
            ) => {
                *lib |= ol;
                *all_tests |= oat;
                tests.extend(ot);
                *all_targets_clippy |= oac;
                if *all_tests {
                    tests.clear();
                }
            }
        }
    }

    pub fn runs_doctests(&self) -> bool {
        matches!(self, Self::All | Self::Selective { lib: true, .. })
    }
}

/// What slice of the workspace `examen gate` must build, test, and lint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Build and run the entire workspace.
    Workspace,
    /// Build and run only the proven-affected packages/targets.
    Targeted {
        packages: BTreeMap<String, TargetKind>,
        total_workspace_packages: usize,
        run_docs_guards: bool,
        run_gallery_check: bool,
        run_clippy: bool,
        needs_gpu: bool,
        reason: String,
    },
}

impl Scope {
    /// Computes the fail-closed execution scope for `change`. Non-`"change"` runs (`--all`,
    /// `--tier`, `--only`) and `Tier::Docs` always stay [`Scope::Workspace`] (`Tier::Docs` only
    /// schedules the `docs` step anyway).
    pub fn compute(by: &str, change: &Change, root: &Path) -> Self {
        if by != "change" || change.paths.is_empty() || change.tier == Tier::Docs {
            return Self::Workspace;
        }
        let Some(graph) = WorkspaceGraph::load(root) else {
            return Self::Workspace;
        };
        match change.tier {
            Tier::Docs => Self::Workspace,
            Tier::Tests => compute_tests_scope(change, &graph),
            Tier::Engine => compute_engine_scope(change, &graph),
        }
    }

    pub fn needs_gpu(&self) -> bool {
        match self {
            Self::Workspace => true,
            Self::Targeted { needs_gpu, .. } => *needs_gpu,
        }
    }

    pub fn run_clippy(&self) -> bool {
        match self {
            Self::Workspace => true,
            Self::Targeted { run_clippy, .. } => *run_clippy,
        }
    }

    pub fn run_gallery_check(&self) -> bool {
        matches!(self, Self::Targeted { run_gallery_check: true, .. })
    }

    pub fn run_docs_guards(&self) -> bool {
        match self {
            Self::Workspace => false,
            Self::Targeted { run_docs_guards, packages, .. } => *run_docs_guards && !packages.contains_key("specula-examen"),
        }
    }

    pub fn includes_package(&self, pkg: &str) -> bool {
        match self {
            Self::Workspace => true,
            Self::Targeted { packages, .. } => packages.contains_key(pkg),
        }
    }

    pub fn describe(&self) -> Option<String> {
        let Self::Targeted { packages, total_workspace_packages, run_gallery_check, run_clippy, reason, .. } = self else {
            return None;
        };
        let mut parts: Vec<String> = packages
            .iter()
            .map(|(pkg, kind)| match kind {
                TargetKind::All => pkg.clone(),
                TargetKind::Selective { lib, all_tests, tests, all_targets_clippy } => {
                    let mut flags = Vec::new();
                    if *lib { flags.push("--lib".to_owned()); }
                    if *all_tests { flags.push("--tests".to_owned()); }
                    for t in tests { flags.push(format!("--test {t}")); }
                    if flags.is_empty() && *all_targets_clippy { flags.push("--all-targets".to_owned()); }
                    format!("{pkg} ({})", flags.join(" "))
                }
            })
            .collect();
        if *run_gallery_check {
            parts.push("gallery check".to_owned());
        }
        let clip = if *run_clippy { "" } else { "; clippy skipped (no Rust changed)" };
        let preview = if parts.len() <= 6 {
            parts.join(", ")
        } else {
            format!("{}, ... (+{} more)", parts[..5].join(", "), parts.len() - 5)
        };
        Some(format!("scope: targeted ({}/{} packages, {reason}): {preview}{clip}", packages.len(), total_workspace_packages))
    }

    pub fn to_json(&self) -> Json {
        match self {
            Self::Workspace => Json::obj([("kind", Json::Str("workspace".to_owned()))]),
            Self::Targeted { packages, total_workspace_packages, run_docs_guards, run_gallery_check, run_clippy, needs_gpu, reason } => {
                Json::obj([
                    ("kind", Json::Str("targeted".to_owned())),
                    ("reason", Json::Str(reason.clone())),
                    ("packages", Json::arr(packages.keys().cloned().map(Json::Str))),
                    ("total_workspace_packages", Json::Num(*total_workspace_packages as f64)),
                    ("run_docs_guards", Json::Bool(*run_docs_guards)),
                    ("run_gallery_check", Json::Bool(*run_gallery_check)),
                    ("run_clippy", Json::Bool(*run_clippy)),
                    ("needs_gpu", Json::Bool(*needs_gpu)),
                ])
            }
        }
    }
}

/// One exact mapping from a `changed::READ_BY_TESTS` entry to the test targets that read it.
struct DocTestRule {
    prefix_or_path: &'static str,
    /// `(package, lib, tests)`: each test name is passed as `--test <name>`.
    targets: &'static [(&'static str, bool, &'static [&'static str])],
    gallery_check: bool,
    needs_gpu: bool,
}

const fn doc_rule(
    prefix_or_path: &'static str,
    targets: &'static [(&'static str, bool, &'static [&'static str])],
    gallery_check: bool,
    needs_gpu: bool,
) -> DocTestRule {
    DocTestRule { prefix_or_path, targets, gallery_check, needs_gpu }
}

const READ_BY_TESTS_RULES: &[DocTestRule] = &[
    doc_rule("AGENTS.md", &[("specula", false, &["dll_owners"]), ("sepulcra-app", false, &["review"])], false, false),
    doc_rule("docs/gallery/", &[("specula", false, &["gallery"])], true, false),
    doc_rule("docs/fidelity/assets/", &[("specula-studio", false, &["fidelity"]), ("specula-scintilla", false, &["fidelity_stage"])], false, false),
    doc_rule("games/sepulcra/DESIGN.md", &[("sepulcra-app", false, &["prop_cells"])], false, false),
    doc_rule("docs/design/TIMELINE.md", &[("specula", true, &[])], false, true),
    doc_rule("docs/design/FORMAE.md", &[("specula-formae", false, &["doc_table"])], false, false),
    doc_rule("docs/design/PROCEDURAL_MODELLING.md", &[("specula-formae", false, &["doc_table"]), ("specula-model", true, &[])], false, false),
    doc_rule("docs/design/FABRICA.md", &[("specula-model", false, &["homo_bodies", "homo_unheld"])], false, false),
    doc_rule("docs/design/EFFECTUS.md", &[("specula-effectus", true, &["doc_table"])], false, false),
    doc_rule("docs/research/library/", &[("specula-effectus", true, &["doc_table"])], false, false),
];

fn match_doc_rule(path: &str) -> Option<&'static DocTestRule> {
    READ_BY_TESTS_RULES.iter().find(|r| {
        if r.prefix_or_path.ends_with('/') {
            path.starts_with(r.prefix_or_path)
        } else {
            path == r.prefix_or_path
        }
    })
}

fn add_target(map: &mut BTreeMap<String, TargetKind>, pkg: &str, kind: TargetKind) {
    map.entry(pkg.to_owned()).and_modify(|cur| cur.merge(kind.clone())).or_insert(kind);
}

fn apply_doc_rule(rule: &DocTestRule, packages: &mut BTreeMap<String, TargetKind>) {
    for &(pkg, lib, tests) in rule.targets {
        let mut kind = TargetKind::selective();
        if let TargetKind::Selective { lib: l, tests: ts, .. } = &mut kind {
            *l = lib;
            for t in tests {
                ts.insert((*t).to_owned());
            }
        }
        add_target(packages, pkg, kind);
    }
}

fn compute_tests_scope(change: &Change, graph: &WorkspaceGraph) -> Scope {
    let mut packages: BTreeMap<String, TargetKind> = BTreeMap::new();
    let (mut run_docs_guards, mut run_gallery_check, mut run_clippy, mut needs_gpu) = (false, false, false, false);

    for path in &change.paths {
        if changed::tier_of(path) == Tier::Docs {
            run_docs_guards = true;
            continue;
        }
        if let Some(rule) = match_doc_rule(path) {
            apply_doc_rule(rule, &mut packages);
            run_docs_guards = true;
            run_gallery_check |= rule.gallery_check;
            needs_gpu |= rule.needs_gpu;
            continue;
        }
        if path.starts_with("tools/examen/") {
            add_target(&mut packages, "specula-examen", TargetKind::All);
            run_clippy = true;
            continue;
        }
        if path.starts_with("tools/tabula/") {
            add_target(&mut packages, "specula-tabula", TargetKind::All);
            run_clippy = true;
            continue;
        }
        if let Some((pkg, rel)) = graph.package_for_path(path) {
            if let Some(rest) = rel.strip_prefix("tests/") {
                if !rest.ends_with(".rs") {
                    return Scope::Workspace;
                }
                let mut kind = TargetKind::selective();
                if let TargetKind::Selective { all_tests, tests, .. } = &mut kind {
                    if let Some(stem) = rest.strip_suffix(".rs").filter(|s| !s.contains('/')) {
                        tests.insert(stem.to_owned());
                    } else {
                        *all_tests = true;
                    }
                }
                add_target(&mut packages, pkg, kind);
                run_clippy = true;
                needs_gpu = true;
                continue;
            }
            if (rel.starts_with("examples/") || rel.starts_with("benches/")) && rel.ends_with(".rs") {
                add_target(&mut packages, pkg, TargetKind::All);
                run_clippy = true;
                needs_gpu = true;
                continue;
            }
        }
        // Any other Tier::Tests path (evals/, perf/, unlisted docs/*.json, etc.) fails closed.
        return Scope::Workspace;
    }

    if packages.is_empty() {
        return Scope::Workspace;
    }
    Scope::Targeted {
        packages,
        total_workspace_packages: graph.dir_to_pkg.len(),
        run_docs_guards,
        run_gallery_check,
        run_clippy,
        needs_gpu,
        reason: "tests-tier targets".to_owned(),
    }
}

fn compute_engine_scope(change: &Change, graph: &WorkspaceGraph) -> Scope {
    let mut seed_pkgs: BTreeSet<String> = BTreeSet::new();
    let (mut run_docs_guards, mut run_gallery_check) = (false, false);

    for path in &change.paths {
        if DECIDES_THE_SIZE.iter().any(|d| if d.ends_with('/') { path.starts_with(d) } else { path == *d }) {
            return Scope::Workspace;
        }
        if changed::tier_of(path) == Tier::Docs {
            run_docs_guards = true;
            continue;
        }
        if let Some(rule) = match_doc_rule(path) {
            for &(pkg, _, _) in rule.targets {
                seed_pkgs.insert(pkg.to_owned());
            }
            run_docs_guards = true;
            run_gallery_check |= rule.gallery_check;
            continue;
        }
        // Root manifests, lockfiles, toolchain, cargo config, or games always trigger full workspace.
        if path.starts_with("games/")
            || path == "Cargo.toml"
            || path == "Cargo.lock"
            || path == "rust-toolchain.toml"
            || path.starts_with(".cargo/")
            || path.ends_with("/Cargo.toml")
            || path.ends_with("/clippy.toml")
        {
            return Scope::Workspace;
        }
        if let Some((pkg, _)) = graph.package_for_path(path) {
            seed_pkgs.insert(pkg.to_owned());
            continue;
        }
        return Scope::Workspace;
    }

    if seed_pkgs.is_empty() {
        return Scope::Workspace;
    }
    let affected = graph.reverse_closure(&seed_pkgs);
    let total = graph.dir_to_pkg.len();
    if affected.is_empty() || affected.len() >= total {
        return Scope::Workspace;
    }
    let packages = affected.into_iter().map(|p| (p, TargetKind::All)).collect();
    Scope::Targeted {
        packages,
        total_workspace_packages: total,
        run_docs_guards,
        run_gallery_check,
        run_clippy: true,
        needs_gpu: true,
        reason: format!("reverse-dep closure of {}", seed_pkgs.into_iter().collect::<Vec<_>>().join(", ")),
    }
}

/// Workspace package graph parsed directly from `Cargo.toml` manifests (zero third-party crates).
pub struct WorkspaceGraph {
    /// Workspace member relative directory (e.g. `"crates/specula-model"`) -> package name.
    dir_to_pkg: BTreeMap<String, String>,
    /// Package name -> workspace packages that directly depend on it (reverse edges).
    rev_deps: BTreeMap<String, BTreeSet<String>>,
}

impl WorkspaceGraph {
    pub fn load(root: &Path) -> Option<Self> {
        let root_toml = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
        let member_dirs = parse_workspace_members(&root_toml);
        if member_dirs.len() < 20 {
            return None;
        }
        let mut dir_to_pkg = BTreeMap::new();
        let mut raw_manifests = Vec::with_capacity(member_dirs.len());
        for dir in member_dirs {
            let text = std::fs::read_to_string(root.join(&dir).join("Cargo.toml")).ok()?;
            let pkg = parse_package_name(&text)?;
            dir_to_pkg.insert(dir, pkg.clone());
            raw_manifests.push((pkg, text));
        }
        let known: BTreeSet<String> = dir_to_pkg.values().cloned().collect();
        let mut rev_deps: BTreeMap<String, BTreeSet<String>> = known.iter().map(|k| (k.clone(), BTreeSet::new())).collect();
        for (pkg, text) in raw_manifests {
            for dep in parse_workspace_deps(&text, &known) {
                if dep != pkg {
                    rev_deps.entry(dep).or_default().insert(pkg.clone());
                }
            }
        }
        Some(Self { dir_to_pkg, rev_deps })
    }

    fn package_for_path<'a>(&'a self, path: &'a str) -> Option<(&'a str, &'a str)> {
        // Match longest workspace member directory prefix (`dir/`).
        let mut best: Option<(usize, &str, &str)> = None;
        for (dir, pkg) in &self.dir_to_pkg {
            if let Some(rest) = path.strip_prefix(dir.as_str()).and_then(|r| r.strip_prefix('/')) {
                if best.is_none_or(|(b_len, _, _)| dir.len() > b_len) {
                    best = Some((dir.len(), pkg.as_str(), rest));
                }
            }
        }
        best.map(|(_, pkg, rest)| (pkg, rest))
    }

    pub fn reverse_closure(&self, seeds: &BTreeSet<String>) -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        let mut stack: Vec<String> = seeds.iter().cloned().collect();
        while let Some(cur) = stack.pop() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            if let Some(dependents) = self.rev_deps.get(&cur) {
                for d in dependents {
                    if !visited.contains(d) {
                        stack.push(d.clone());
                    }
                }
            }
        }
        visited
    }
}

fn parse_workspace_members(toml: &str) -> Vec<String> {
    let mut members = Vec::new();
    let mut in_members = false;
    for raw in toml.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if !in_members {
            if let Some(rest) = line.strip_prefix("members") {
                if let Some(after_eq) = rest.trim_start().strip_prefix('=') {
                    in_members = true;
                    extract_quoted_paths(after_eq, &mut members);
                    if after_eq.contains(']') {
                        break;
                    }
                }
            }
        } else {
            extract_quoted_paths(line, &mut members);
            if line.contains(']') {
                break;
            }
        }
    }
    members
}

fn extract_quoted_paths(text: &str, out: &mut Vec<String>) {
    for q in text.split('"').skip(1).step_by(2) {
        let norm = q.trim().replace('\\', "/");
        if !norm.is_empty() {
            out.push(norm);
        }
    }
}

fn parse_package_name(toml: &str) -> Option<String> {
    let mut in_pkg = false;
    for raw in toml.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_pkg = line == "[package]";
            continue;
        }
        if in_pkg {
            if let Some(rest) = line.strip_prefix("name") {
                if let Some(after_eq) = rest.trim_start().strip_prefix('=') {
                    if let Some(name) = after_eq.trim().strip_prefix('"').and_then(|s| s.split('"').next()) {
                        if !name.is_empty() {
                            return Some(name.to_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

fn parse_workspace_deps(toml: &str, known: &BTreeSet<String>) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    let mut in_dep_section = false;
    for raw in toml.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') && line.ends_with(']') {
            let sec = line[1..line.len() - 1].trim();
            in_dep_section = sec == "dependencies"
                || sec == "dev-dependencies"
                || sec == "build-dependencies"
                || sec.ends_with(".dependencies")
                || sec.ends_with(".dev-dependencies")
                || sec.ends_with(".build-dependencies");
            continue;
        }
        if !in_dep_section || line.is_empty() {
            continue;
        }
        if let Some((lhs, rhs)) = line.split_once('=') {
            let key = lhs.trim().split('.').next().unwrap_or("").trim().trim_matches('"');
            if known.contains(key) {
                deps.insert(key.to_owned());
            }
            if let Some(pkg_idx) = rhs.find("package") {
                let tail = &rhs[pkg_idx + "package".len()..];
                if let Some(after_eq) = tail.trim_start().strip_prefix('=') {
                    if let Some(real) = after_eq.trim_start().strip_prefix('"').and_then(|s| s.split('"').next()) {
                        if known.contains(real) {
                            deps.insert(real.to_owned());
                        }
                    }
                }
            }
        }
    }
    deps
}

#[cfg(test)]
#[path = "scope_tests.rs"]
mod tests;
