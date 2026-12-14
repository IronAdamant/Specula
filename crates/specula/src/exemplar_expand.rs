//! Kind-to-recipe expansion for `specula-exemplaria` (`*.kind.json` assets).
//!
//! Kept separate from `exemplar_tools.rs` so stripped shipping runtimes without the `agent`
//! feature can still build procedural `.kind.json` assets in [`crate::models::Library`].

use specula_exemplaria::{expand, Kind, Resolved, Roles};
use specula_model::{ErrorCode, RecipeError, Style};
use std::collections::BTreeMap;

/// The style's presets for a kind's roles ([`Style::scoped_role`] for the kind's name and its
/// stream origin, falling back to unscoped [`Style::role`]).
struct ByStyle<'a> {
    style: &'a Style,
    kind: &'a str,
    origin: Option<&'a str>,
}

impl<'a> ByStyle<'a> {
    fn for_resolved(style: &'a Style, r: &'a Resolved) -> Self {
        let origin = r.stream_key();
        Self { style, kind: &r.kind.name, origin: (origin != r.kind.name).then_some(origin) }
    }
}

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        if let Some(p) = self.style.scoped_role(self.kind, role) {
            return Ok(p.to_string());
        }
        if let Some(origin) = self.origin {
            if let Some(p) = self.style.scoped_role(origin, role) {
                return Ok(p.to_string());
            }
        }
        self.style.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

/// A kind file's error as a recipe's (its code in the message).
fn recipe_error(e: &specula_exemplaria::Error) -> RecipeError {
    let code = match e.code {
        "json" => ErrorCode::Json,
        "missing_field" | "no_source" => ErrorCode::MissingField,
        "unknown_field" => ErrorCode::UnknownField,
        "wrong_type" | "bad_name" | "control_character" | "duplicate_key" | "two_sources" => ErrorCode::WrongType,
        "role_unresolved" => ErrorCode::UnknownMaterial,
        "base_not_found" | "unknown_plan" => ErrorCode::UnknownAsset,
        "base_too_deep" | "base_cycle" => ErrorCode::IncludeCycle,
        "unknown_name" | "base_other_plan" => ErrorCode::UnknownName,
        "too_large" | "too_many" | "reach_too_dear" => ErrorCode::Limit,
        _ => ErrorCode::OutOfRange,
    };
    let near = if e.near.is_empty() { String::new() } else { format!(" (nearest: {})", e.near.join(", ")) };
    let out = RecipeError::new(e.path.as_str(), code, format!("[{}] {}{near}", e.code, e.message));
    match (&e.reach, &e.relation) {
        (Some(r), _) => out.with_numbers(r.worst, if r.worst < r.bound[0] { r.bound[0] } else { r.bound[1] }),
        (None, Some(b)) => out.with_numbers(b.sum, b.margin),
        (None, None) => out,
    }
}

/// Whether a recipe path or file stem is a kind (`x.kind.json`, stem `x.kind`).
pub fn is_kind(path_or_stem: &str) -> bool {
    path_or_stem.ends_with(".kind.json") || path_or_stem.ends_with(".kind")
}

/// The name a kind's file gives it: `x` for `.../x.kind.json` (`None`: not a kind file's path).
fn file_stem(file: &str) -> Option<&str> {
    file.rsplit('/').next()?.strip_suffix(".kind.json")
}

/// A kind's name is its file's (`x.kind.json` holds the kind `x`).
fn named_as_its_file(kind: &Kind, file: Option<&str>) -> Result<(), RecipeError> {
    match file {
        Some(stem) if stem != kind.name => Err(RecipeError::new(
            "name",
            ErrorCode::WrongType,
            format!(
                "[name_not_file] the kind in {stem}.kind.json is named '{}': a kind's name is its file's name (a scatter item, a base and the project find it by the file), so rename the file or the kind",
                kind.name
            ),
        )),
        _ => Ok(()),
    }
}

/// A kind's text with its base found by `base_text` (the base's name → its file's text).
fn resolved(text: &str, base_text: &dyn Fn(&str) -> Option<String>, file: Option<&str>) -> Result<Resolved, RecipeError> {
    let kind = Kind::parse(text).map_err(|e| recipe_error(&e))?;
    named_as_its_file(&kind, file)?;
    let base = match &kind.base {
        Some(b) => match base_text(b) {
            Some(t) => Some(Kind::parse(&t).map_err(|e| recipe_error(&specula_exemplaria::Error { path: format!("base ({b}).{}", e.path), ..e }))?),
            None => None,
        },
        None => None,
    };
    specula_exemplaria::resolve(&kind, base.as_ref()).map_err(|e| recipe_error(&e))
}

/// The recipe and anims texts a kind writes at `seed` in `style`.
pub fn expand_for_build(text: &str, library: &BTreeMap<String, String>, seed: Option<u64>, style: &Style, from: &str) -> Result<(String, Option<String>), RecipeError> {
    let r = resolved(text, &|b| library.get(&format!("{b}.kind")).cloned(), file_stem(from))?;
    let x = expand(&r, seed, &ByStyle::for_resolved(style, &r), from).map_err(|e| recipe_error(&e))?;
    Ok((x.recipe, x.anims))
}

/// The kinds a build's recipe folder holds, written as specimens for a scatter item that names a
/// `kind` (`{"kind": "box_creature", "variants": 32}`).
#[derive(Debug)]
pub struct FolderKinds<'a> {
    pub library: &'a BTreeMap<String, String>,
    /// The recipe being built (what each specimen's text says it was written for).
    pub from: &'a str,
}

impl specula_model::Specimens for FolderKinds<'_> {
    fn specimen(&self, name: &str, seed: u64, style: &Style) -> Result<String, RecipeError> {
        let text = self.library.get(&format!("{name}.kind")).ok_or_else(|| {
            let kinds: Vec<&str> = self.library.keys().filter_map(|k| k.strip_suffix(".kind")).collect();
            let near = specula_exemplaria::words::nearest(name, kinds.iter().copied(), 3);
            RecipeError::new(
                "",
                ErrorCode::UnknownAsset,
                format!(
                    "no kind '{name}' beside this recipe (a kind is a {name}.kind.json in the recipe's folder: exemplar_take copies one from the library){}",
                    if near.is_empty() { String::new() } else { format!("; nearest: {}", near.join(", ")) }
                ),
            )
        })?;
        let r = resolved(text, &|b| self.library.get(&format!("{b}.kind")).cloned(), Some(name))?;
        expand(&r, Some(seed), &ByStyle::for_resolved(style, &r), &format!("{} ({name})", self.from))
            .map(|x| x.recipe)
            .map_err(|e| recipe_error(&e))
    }
}

/// A kind checked as a recipe is at a spawn or a write: parsed, resolved over its base, and
/// written at its mean in `style` (every role resolved).
pub fn check_kind(text: &str, base_text: &dyn Fn(&str) -> Option<String>, style: &Style, from: &str) -> Result<String, RecipeError> {
    let r = resolved(text, base_text, file_stem(from))?;
    expand(&r, None, &ByStyle::for_resolved(style, &r), from).map(|x| x.recipe).map_err(|e| recipe_error(&e))
}
