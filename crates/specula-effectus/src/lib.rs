//! Specula Effectus (*effectus*, "an effect; what is brought about"): the library of effects
//! (docs/design/EFFECTUS.md). A table of named effects (fire, smoke, explosion, sparks and the
//! rest) that an agent starts from by name and changes by numbers, each composed into what the
//! engine already plays: a Scintilla effect with its light, a decal, a generated sound recipe, a
//! suggested camera shake, and the Elementa behaviour it can start (named, not run).
//!
//! - [`table`]: the entries, their arguments (unit, default, range), colour roles, kinds and
//!   aliases; [`find`] and [`nearest`].
//! - [`args`]: an entry's arguments checked as given.
//! - [`compose()`]: an entry and its arguments to a [`Composite`]; [`Cost`]: what it costs,
//!   measured from what was composed, known before anything is spawned.
//! - [`catalogue`]: the answers an agent reads (the index under 3 KB, rows, one entry).
//! - [`project`]: a project's own effect files.
//! - [`fontes`]: the grammar of a filed id, and the one resolver that checks a cited row against
//!   the research library's files.
//!
//! **Presentation, never simulation.** Nothing here decides anything in a world. **Reproducible
//! anyway:** the same arguments compose the same bytes on every machine (IEEE `+ − × ÷`, `sqrt`
//! and `specula_core::dmath` only; the crate carries the determinism lints).
//!
//! **The eight built-ins are entries.** `fire`, `embers`, `smoke`, `motes`, `trail`, `dust_puff`,
//! `impact` and `sparks` were first built from the effects Scintilla's library holds; their look is
//! the table's to change (a game that keeps the old look carries copies: Sepulcra does).

#![forbid(unsafe_code)]

pub mod args;
pub mod catalogue;
pub mod compose;
pub mod edit;
pub mod fontes;
pub mod heat;
mod entries;
pub mod project;
pub mod sound;
pub mod table;

pub use args::{ArgError, Args, Value};
pub use compose::{compose, compose_unrepaired, cost, BehaviourStart, ComposeError, Composite, Cost, DecalVariants, Gore, Palette, Sound, SoundPart, FLASH_GIVEN, GORE_SET_CALL, GORE_UNSET, RED_GIVEN};
pub use edit::{GoreEdit, GORE_KEEPER};
pub use project::ProjectEffect;
pub use table::{aliases, args_of, entries, entry, families, find, gore_parts, nearest, Alias, Arg, Constant, Entry, Found, Kind, MeasureError, MeasureValue, Narrowed, Nature, Owed, Parts, Role, Source, Unit};

/// Whether the flash governor (stage 1c) exists. Until it does, an entry that flashes by design
/// (lightning, arc) is refused by every public path with `governor_missing` and only its numbers
/// are answered (EFFECTUS.md, "Not shown before the governor, enforced (L2)"). Stage 1c sets it
/// true in the commit that builds the governor.
pub const GOVERNOR: bool = false;

/// The entry is refused until the flash governor exists: it flashes by design and [`GOVERNOR`] is
/// false. Every refusal asks this, never [`Entry::flashes_by_design()`] alone.
pub fn refused_until_governor(e: &Entry) -> bool {
    e.flashes_by_design && !GOVERNOR
}

/// Composes an entry by a word (a name or an alias) with arguments as JSON: the one call most
/// callers need.
pub fn compose_word(word: &str, args: Option<&specula_core::Json>, palette: Option<&Palette>) -> Result<Composite, ComposeError> {
    let found = find(word).map_err(|near| ComposeError {
        code: "unknown_effect".into(),
        field: "effect".into(),
        message: format!("no entry named '{word}'{}", if near.is_empty() { String::new() } else { format!(" (nearest: {})", near.join(", ")) }),
    })?;
    let a = Args::parse(&found, args).map_err(|e| ComposeError { code: e.code.into(), field: e.field.clone(), message: e.to_string() })?;
    compose(&found, &a, palette)
}

#[cfg(test)]
mod tests;
