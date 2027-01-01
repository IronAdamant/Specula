//! The rules of [`crate::build::vet`] over `cargo metadata` output.
//!
//! `cargo metadata` lists the module's whole workspace, but the module's library build compiles
//! only the packages Cargo selects and what they reach through the resolve graph. It selects the
//! module's own package, unless the module is a workspace root whose `default-members` name
//! others (`cargo build` runs with no `-p`). Build code elsewhere in the workspace (another
//! member's `build.rs`, a dev-dependency) never runs, so it refuses nothing. The graph is read
//! strictly: anything missing or of another shape refuses the build (`metadata_failed`), since
//! what can't be read can't be cleared.

use crate::fix;
use specula_core::Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Engine crates that call the operating system (windows, input, the GPU, audio, sockets, the
/// loader). A module may not depend on them: through them it could read the window's keyboard
/// or the clipboard outside the engine's rules (docs/design/GAMEPLAY_MODULES.md).
pub const OS_CRATES: &[&str] = &["specula-sys", "specula-platform", "specula-input", "specula-gpu", "specula-audio", "specula-protocol", "specula-logic", "specula"];

const MAX_GRAPH_PACKAGES: usize = 4096;

type Refusal = (&'static str, String);

struct Package<'a> {
    id: &'a str,
    name: &'a str,
    manifest: &'a str,
    source: Option<&'a str>,
    targets: Vec<Target<'a>>,
}

struct Target<'a> {
    kinds: Vec<&'a str>,
    source_path: &'a str,
}

/// A resolved dependency of one package, by the kinds of edge it has.
struct Edge<'a> {
    package_id: &'a str,
    normal: bool,
    build: bool,
}

struct Metadata<'a> {
    packages: Vec<Package<'a>>,
    index: BTreeMap<&'a str, usize>,
    nodes: BTreeMap<&'a str, Vec<Edge<'a>>>,
    default_members: Vec<&'a str>,
}

fn malformed(what: impl std::fmt::Display) -> Refusal {
    ("metadata_failed", format!("cargo metadata can't be checked: {what}"))
}

fn text<'a>(value: &'a Json, key: &str) -> Result<&'a str, Refusal> {
    value.get(key).and_then(Json::as_str).filter(|s| !s.is_empty()).ok_or_else(|| malformed(format_args!("a `{key}` string is missing")))
}

fn list<'a>(value: &'a Json, key: &str) -> Result<&'a [Json], Refusal> {
    value.get(key).and_then(Json::as_array).ok_or_else(|| malformed(format_args!("a `{key}` array is missing")))
}

fn filled_list<'a>(value: &'a Json, key: &str) -> Result<&'a [Json], Refusal> {
    let items = list(value, key)?;
    if items.is_empty() {
        return Err(malformed(format_args!("a `{key}` array is empty")));
    }
    Ok(items)
}

/// `value[key]`, which must be there and be a string or null.
fn optional_text<'a>(value: &'a Json, key: &str) -> Result<Option<&'a str>, Refusal> {
    match value.get(key) {
        Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => Ok(Some(s)),
        _ => Err(malformed(format_args!("a `{key}` field is missing or not a string or null"))),
    }
}

fn parse_package(value: &Json) -> Result<Package<'_>, Refusal> {
    let mut targets = Vec::new();
    for target in filled_list(value, "targets")? {
        let kinds = filled_list(target, "kind")?.iter().map(Json::as_str).collect::<Option<Vec<_>>>();
        let kinds = kinds.ok_or_else(|| malformed("a target kind is not a string"))?;
        targets.push(Target { kinds, source_path: text(target, "src_path")? });
    }
    Ok(Package { id: text(value, "id")?, name: text(value, "name")?, manifest: text(value, "manifest_path")?, source: optional_text(value, "source")?, targets })
}

fn parse_edge(value: &Json) -> Result<Edge<'_>, Refusal> {
    let mut edge = Edge { package_id: text(value, "pkg")?, normal: false, build: false };
    for kind in filled_list(value, "dep_kinds")? {
        match optional_text(kind, "kind")? {
            None => edge.normal = true,
            Some("build") => edge.build = true,
            Some("dev") => {}
            Some(other) => return Err(malformed(format_args!("unknown dependency kind `{other}`"))),
        }
    }
    Ok(edge)
}

impl<'a> Metadata<'a> {
    fn parse(meta: &'a Json) -> Result<Metadata<'a>, Refusal> {
        let packages = list(meta, "packages")?.iter().map(parse_package).collect::<Result<Vec<_>, _>>()?;
        let mut index = BTreeMap::new();
        for (at, package) in packages.iter().enumerate() {
            if index.insert(package.id, at).is_some() {
                return Err(malformed(format_args!("package {} is listed twice", package.id)));
            }
        }
        let resolve = meta.get("resolve").ok_or_else(|| malformed("there is no resolve graph"))?;
        let mut nodes = BTreeMap::new();
        for node in list(resolve, "nodes")? {
            let id = text(node, "id")?;
            let edges = list(node, "deps")?.iter().map(parse_edge).collect::<Result<Vec<_>, _>>()?;
            if nodes.insert(id, edges).is_some() {
                return Err(malformed(format_args!("the resolve graph has two nodes for {id}")));
            }
        }
        let default_members = list(meta, "workspace_default_members")?.iter().map(Json::as_str).collect::<Option<Vec<_>>>();
        let default_members = default_members.ok_or_else(|| malformed("a default member is not a string"))?;
        Ok(Metadata { packages, index, nodes, default_members })
    }

    fn package(&self, id: &str) -> Result<&Package<'a>, Refusal> {
        let at = self.index.get(id).ok_or_else(|| malformed(format_args!("package {id} is not among the packages")))?;
        Ok(&self.packages[*at])
    }

    /// The package of `manifest`.
    fn module(&self, manifest: &Path) -> Result<&Package<'a>, Refusal> {
        let manifest = fix::canonical(manifest);
        let mut own = self.packages.iter().filter(|p| fix::canonical(Path::new(p.manifest)) == manifest);
        let (Some(module), None) = (own.next(), own.next()) else {
            return Err(malformed("it doesn't list the module's own package exactly once"));
        };
        Ok(module)
    }

    /// `found`, then every package those reach through normal dependencies and, with
    /// `build_dependencies`, build dependencies. Dev-only edges are never followed.
    fn reached<'s>(&'s self, mut found: Vec<&'s Package<'a>>, build_dependencies: bool) -> Result<Vec<&'s Package<'a>>, Refusal> {
        let mut next = 0;
        while let Some(package) = found.get(next).copied() {
            next += 1;
            let edges = self.nodes.get(package.id).ok_or_else(|| malformed(format_args!("the resolve graph has no node for {}", package.id)))?;
            for edge in edges.iter().filter(|e| e.normal || (build_dependencies && e.build)) {
                if found.iter().any(|p| p.id == edge.package_id) {
                    continue;
                }
                if found.len() >= MAX_GRAPH_PACKAGES {
                    return Err(malformed(format_args!("the module's dependency graph has more than {MAX_GRAPH_PACKAGES} packages: too many to check")));
                }
                found.push(self.package(edge.package_id)?);
            }
        }
        Ok(found)
    }
}

/// What Cargo may build for the module at `manifest`: every listed package is a path crate under
/// one of `roots` (dev-dependencies and other members included: zero third-party crates), and the
/// module's package, the workspace's default members and the normal and build dependencies of all
/// of those have no build script and no proc-macro target.
pub fn check_metadata(meta: &Json, manifest: &Path, roots: &[PathBuf]) -> Result<(), Refusal> {
    let metadata = Metadata::parse(meta)?;
    let roots: Vec<PathBuf> = roots.iter().map(|r| fix::canonical(r)).collect();
    for Package { name, manifest, source, .. } in &metadata.packages {
        if let Some(source) = source {
            return Err(("third_party_crate", format!("package '{name}' comes from {source}: modules may depend only on path crates in the project (zero third-party crates)")));
        }
        let canonical = fix::canonical(Path::new(manifest));
        if !roots.iter().any(|r| canonical.starts_with(r)) {
            let list: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
            return Err(("outside_root", format!("package '{name}' ({manifest}) is outside the project ({})", list.join(" or "))));
        }
    }
    let mut selected = vec![metadata.module(manifest)?];
    for id in &metadata.default_members {
        if !selected.iter().any(|p| p.id == *id) {
            selected.push(metadata.package(id)?);
        }
    }
    for package in metadata.reached(selected, true)? {
        let name = package.name;
        for Target { kinds, source_path } in &package.targets {
            if kinds.contains(&"custom-build") {
                return Err(("build_script", format!("package '{name}' has a build script ({source_path}); nothing in a module's build may run code at build time: remove it")));
            }
            if kinds.contains(&"proc-macro") {
                return Err(("proc_macro", format!("package '{name}' is a proc-macro crate ({source_path}); modules may not use proc-macros (they run code at build time)")));
            }
        }
    }
    Ok(())
}

/// What a module can reach outside the engine's API, before Cargo runs: its normal dependencies
/// (not its dev-dependencies, which never reach the library) may not include an [`OS_CRATES`]
/// crate (`os_crate`). The sources are checked after the build, over every file rustc compiled
/// ([`crate::build::check_compiled`]). A lint, not a sandbox: see [`crate::build`].
pub fn check_reach(meta: &Json, manifest: &Path) -> Result<(), Refusal> {
    let metadata = Metadata::parse(meta)?;
    for package in metadata.reached(vec![metadata.module(manifest)?], false)?.into_iter().skip(1) {
        let name = package.name;
        if OS_CRATES.contains(&name) {
            return Err((
                "os_crate",
                format!("the module depends on {name}, an engine crate that calls the operating system; modules reach the world, input and sound through specula-sdk's Cx only (depend on specula-sdk)"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: &str = r#"{"kind": null}"#;
    const DEV: &str = r#"{"kind": "dev"}"#;
    const BUILD: &str = r#"{"kind": "build"}"#;

    fn root() -> PathBuf {
        fix::canonical(&std::env::temp_dir())
    }

    fn manifest_of(name: &str) -> PathBuf {
        root().join(name).join("Cargo.toml")
    }

    fn package(name: &str, source: &str, kind: &str) -> String {
        let folder = root().join(name).display().to_string().replace('\\', "/");
        format!(r#"{{"id": "{name}", "name": "{name}", "source": {source}, "manifest_path": "{folder}/Cargo.toml", "targets": [{{"kind": ["{kind}"], "src_path": "{folder}/x.rs"}}]}}"#)
    }

    fn library(name: &str) -> String {
        package(name, "null", "lib")
    }

    fn node(id: &str, deps: &[(&str, &str)]) -> String {
        let deps: Vec<String> = deps.iter().map(|(to, kinds)| format!(r#"{{"pkg": "{to}", "dep_kinds": [{kinds}]}}"#)).collect();
        format!(r#"{{"id": "{id}", "deps": [{}]}}"#, deps.join(","))
    }

    fn text_of(packages: &[String], nodes: &[String]) -> String {
        format!(r#"{{"packages": [{}], "resolve": {{"nodes": [{}]}}, "workspace_default_members": ["m"]}}"#, packages.join(","), nodes.join(","))
    }

    fn checked(text: &str) -> Result<(), &'static str> {
        check_metadata(&Json::parse(text).unwrap(), &manifest_of("m"), &[root()]).map_err(|e| e.0)
    }

    /// `m` with the given edges, `helper` depending on `target`, and `target` of kind `kind`.
    fn graph(module_deps: &[(&str, &str)], kind: &str) -> String {
        text_of(
            &[library("m"), library("helper"), package("target", "null", kind)],
            &[node("m", module_deps), node("helper", &[("target", NORMAL)]), node("target", &[])],
        )
    }

    #[test]
    fn build_code_counts_only_where_the_modules_library_reaches_it() {
        for (kind, code) in [("custom-build", "build_script"), ("proc-macro", "proc_macro")] {
            assert_eq!(checked(&graph(&[], kind)), Ok(()), "another member of the workspace");
            assert_eq!(checked(&graph(&[("target", DEV)], kind)), Ok(()), "a dev-dependency");
            assert_eq!(checked(&graph(&[("target", NORMAL)], kind)), Err(code));
            assert_eq!(checked(&graph(&[("target", BUILD)], kind)), Err(code));
            assert_eq!(checked(&graph(&[("helper", NORMAL)], kind)), Err(code), "transitive");
            assert_eq!(checked(&graph(&[("target", &format!("{DEV},{NORMAL}"))], kind)), Err(code), "dev and normal");
        }
        assert_eq!(checked(&text_of(&[package("m", "null", "custom-build")], &[node("m", &[])])), Err("build_script"), "the module's own");
        for (member, code) in [("target", "custom-build"), ("helper", "custom-build")] {
            let selected = graph(&[], code).replacen(r#""workspace_default_members": ["m"]"#, &format!(r#""workspace_default_members": ["{member}"]"#), 1);
            assert_eq!(checked(&selected), Err("build_script"), "cargo builds the default member {member}");
        }
    }

    #[test]
    fn every_listed_package_is_a_path_crate_in_the_project() {
        let registry = package("itoa", r#""registry+https://github.com/rust-lang/crates.io-index""#, "lib");
        let text = text_of(&[library("m"), registry], &[node("m", &[]), node("itoa", &[])]);
        let refused = check_metadata(&Json::parse(&text).unwrap(), &manifest_of("m"), &[root()]).unwrap_err();
        assert_eq!(refused.0, "third_party_crate", "even when nothing depends on it");
        assert!(refused.1.contains("itoa"), "{}", refused.1);
        let far = library("far").replace(&root().display().to_string().replace('\\', "/"), "/somewhere/else");
        assert_eq!(checked(&text_of(&[library("m"), far], &[node("m", &[])])), Err("outside_root"));
    }

    #[test]
    fn metadata_that_cannot_be_read_refuses_the_build() {
        let good = graph(&[("helper", NORMAL)], "lib");
        assert_eq!(checked(&good), Ok(()));
        let breaks = [
            (r#""packages""#, r#""parcels""#),
            (r#""resolve""#, r#""unresolved""#),
            (r#""nodes""#, r#""knots""#),
            (r#""workspace_default_members""#, r#""defaults""#),
            (r#""workspace_default_members": ["m"]"#, r#""workspace_default_members": [1]"#),
            (r#""workspace_default_members": ["m"]"#, r#""workspace_default_members": ["absent"]"#),
            (r#""id": "helper", "deps""#, r#""id": "other", "deps""#),
            (r#""pkg": "helper""#, r#""pkg": "absent""#),
            (r#""pkg": "helper""#, r#""package": "helper""#),
            (r#""deps": []"#, r#""dependencies": []"#),
            (r#""dep_kinds": [{"kind": null}]"#, r#""dep_kinds": []"#),
            (r#""dep_kinds""#, r#""kinds""#),
            (r#"{"kind": null}"#, r#"{}"#),
            (r#"{"kind": null}"#, r#"{"kind": "later"}"#),
            (r#"{"kind": null}"#, r#"{"kind": 1}"#),
            (r#""targets""#, r#""goals""#),
            (r#""targets": [{"#, r#""targets": [], "was": [{"#),
            (r#""kind": ["lib"]"#, r#""kind": []"#),
            (r#""kind": ["lib"]"#, r#""kind": [7]"#),
            (r#""kind": ["lib"]"#, r#""kind": "lib""#),
            (r#""src_path""#, r#""path""#),
            (r#""source": null, "#, ""),
            (r#""source": null"#, r#""source": 3"#),
            (r#""name": "helper""#, r#""name": null"#),
            (r#""manifest_path""#, r#""manifest""#),
            (r#""id": "helper", "name""#, r#""id": "m", "name""#),
            (r#""id": "helper", "deps""#, r#""id": "m", "deps""#),
        ];
        for (from, to) in breaks {
            assert!(good.contains(from), "the case `{from}` changes nothing");
            assert_eq!(checked(&good.replacen(from, to, 1)), Err("metadata_failed"), "`{from}` -> `{to}`");
        }
        assert_eq!(checked(&good.replacen(r#""resolve": {"#, r#""resolve": null, "was": {"#, 1)), Err("metadata_failed"));
        assert_eq!(checked(&text_of(&[library("other")], &[node("other", &[])])), Err("metadata_failed"), "the module isn't listed");
    }

    #[test]
    fn modules_may_not_depend_on_os_crates() {
        let names = ["m", "helper", "specula", "specula-platform"];
        let reach = |module_deps: &[(&str, &str)], helper_deps: &[(&str, &str)]| {
            let nodes = [node("m", module_deps), node("helper", helper_deps), node("specula", &[]), node("specula-platform", &[])];
            let text = text_of(&names.map(library), &nodes);
            check_reach(&Json::parse(&text).unwrap(), &manifest_of("m")).map_err(|e| e.0)
        };
        assert_eq!(reach(&[("helper", NORMAL), ("specula", DEV)], &[]), Ok(()), "tests may link the engine");
        assert_eq!(reach(&[("specula-platform", NORMAL)], &[]), Err("os_crate"));
        assert_eq!(reach(&[("helper", NORMAL)], &[("specula", NORMAL)]), Err("os_crate"));
    }
}
