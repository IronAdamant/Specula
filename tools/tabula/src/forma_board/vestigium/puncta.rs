//! Step 5 on: the anatomical points, the pose, and what follows from them.

use std::path::{Path, PathBuf};

use super::{Log, Prepared};

/// The points chosen by inspection on the sheets.
pub struct Inspected {}

impl Inspected {
    pub fn parse(_text: &str, _p: &Prepared) -> Result<Inspected, String> {
        Ok(Inspected {})
    }
}

pub fn rest(_p: Prepared, _i: Option<Inspected>, _out: &Path, _emit: &Path, _log: &mut Log, _written: &mut Vec<PathBuf>) -> Result<(), String> {
    Ok(())
}
