//! The entries, one file a family (as `specula-formae/src/forms/`): a new entry is one row in its
//! family's list, and the whole-table tests test it by its being there.

use crate::table::{Alias, Entry};
use specula_core::Json;

mod blood;
mod explosion;
pub(crate) mod fire;
mod fulgur;
mod legacy;
mod smoke;
mod sparks;

/// The families' lists, in catalogue order.
pub(crate) const LISTS: [&[Entry]; 7] = [fire::ENTRIES, smoke::ENTRIES, explosion::ENTRIES, sparks::ENTRIES, fulgur::ENTRIES, legacy::ENTRIES, blood::ENTRIES];

/// Every alias.
pub(crate) const ALIASES: &[Alias] = &[
    Alias { name: "torch", of: "fire", sets: &[("radius", 0.08), ("height", 1.2), ("carried", 1.0)] },
    Alias { name: "campfire", of: "fire", sets: &[("radius", 0.35), ("smoke", 0.3), ("embers", 0.3)] },
    Alias { name: "bonfire", of: "fire", sets: &[("radius", 1.6), ("smoke", 0.4), ("embers", 0.6)] },
    Alias { name: "brazier", of: "fire", sets: &[] },
    Alias { name: "blast", of: "explosion", sets: &[] },
    Alias { name: "boom", of: "explosion", sets: &[] },
    Alias { name: "grenade", of: "explosion", sets: &[("radius", 1.2), ("debris", 16.0)] },
    Alias { name: "sky_lightning", of: "lightning", sets: &[("reach", 24.0), ("strikes", 2.0), ("branches", 4.0)] },
    Alias { name: "lightning_shot", of: "lightning", sets: &[("reach", 10.0), ("strikes", 1.0), ("width", 0.025), ("branches", 1.0)] },
    Alias { name: "arc_lightning", of: "arc", sets: &[("reach", 4.0), ("width", 0.03), ("branches", 2.0)] },
    Alias { name: "zap", of: "arc", sets: &[] },
    Alias { name: "electric", of: "arc", sets: &[("branches", 2.0)] },
    Alias { name: "lightning_stream", of: "arc", sets: &[("reach", 8.0), ("width", 0.08), ("branches", 3.0)] },
    Alias { name: "aura", of: "motes", sets: &[] },
    Alias { name: "glimmer", of: "motes", sets: &[("rate", 3.0)] },
    Alias { name: "ghost_trail", of: "trail", sets: &[] },
    Alias { name: "hit", of: "impact", sets: &[] },
];

/// Which parts of an entry are blood or gore, by entry: its emitters by name, and `"decal"` for
/// its decal. The project's gore setting leaves them out (`off`, and unset), recolours them
/// (recoloured) or keeps them (`on`); every other part plays whatever the setting
/// (docs/design/EFFECTUS.md, "Gore is the project owner's choice"). An entry with blood (a
/// `blood_hit`) adds its row here; a test holds every name to a part the entry has.
pub(crate) const GORE: &[(&str, &[&str])] = &[("blood_hit", &["spray", "drops", "mist", "chunks", "decal"])];

/// A built-in effect's JSON exactly as Scintilla's library holds it (the old built-ins compose
/// from it, so at their defaults they are what they were).
pub(crate) fn builtin(name: &str) -> Json {
    let (_, text) = specula_scintilla::library::BUILTIN.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no built-in effect {name}"));
    Json::parse(text).expect("a built-in effect is JSON")
}

/// Parses an entry's template (a fault of the entry if it is not JSON).
pub(crate) fn template(text: &str) -> Json {
    Json::parse(text).unwrap_or_else(|e| panic!("an entry's template: {e}"))
}
