//! Step 9 and 10 of C.2: the aids to choose the points by inspection on, the sheets and the
//! emitted tables.

use std::path::{Path, PathBuf};

use super::aptatio::Pose;
use super::mensurae::{Ball, Number, Rim};
use super::puncta::{Found, Inspected, Ours, Surf};
use super::{Log, Prepared};

/// The pose with what it was fitted from, for the pose's sheet and its table.
pub struct Posed<'a> {
    pub ours: &'a Ours,
    /// The points as first read, before the turn.
    pub first: &'a Found,
    pub pose: &'a Pose,
    /// The keys of the points the pose used, in the order of `from` and `to`.
    pub used: &'a [&'static str],
    /// The reference's points `(y, z)` before the turn, and ours, paired by place.
    pub from: &'a [[f64; 2]],
    pub to: &'a [[f64; 2]],
}

/// The aids to choose the points by inspection on.
pub fn aids(p: &Prepared, s: &Surf, ins: Option<&Inspected>, out: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let _ = (p, s, ins, out, written);
    log.say("aids: not built yet".to_owned());
    Ok(())
}

/// Step 9's sheets: not built here (builder 10a3's).
#[allow(clippy::too_many_arguments)]
pub fn sheets(p: &Prepared, s: &Surf, f: &Found, ins: &Inspected, numbers: &[Number], ball: &Ball, rim: &Rim, posed: &Posed, out: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let _ = (p, s, f, ins, numbers, ball, rim, posed, out, written);
    log.say("step 9, the sheets: not built: builder 10a3".to_owned());
    Ok(())
}

/// Step 10's tables: not built here (builder 10a3's).
#[allow(clippy::too_many_arguments)]
pub fn emit(p: &Prepared, s: &Surf, f: &Found, ins: &Inspected, numbers: &[Number], ball: &Ball, posed: &Posed, pivot: super::textura::V3, emit: &Path, log: &mut Log, written: &mut Vec<PathBuf>) -> Result<(), String> {
    let _ = (p, s, f, ins, numbers, ball, posed, pivot, emit, written);
    log.say("step 10, the emitted tables: not built: builder 10a3".to_owned());
    Ok(())
}
