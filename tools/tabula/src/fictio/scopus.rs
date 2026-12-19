//! A MakeHuman shape target (`.target`, or `.target.gz` in a gzip member): a line a moved vertex,
//! `index dx dy dz`, in the base mesh's units and frame (decimetres, Y up, facing +Z). A vertex
//! not listed does not move. Empty lines and lines starting with `#` or `"` are passed over.

use std::path::{Path, PathBuf};

use super::{gzip, Error};

/// The largest `.target.gz` read (the largest of MakeHuman's 1,022 is a few hundred kilobytes).
pub const MAX_FILE: u64 = 16 << 20;

/// One shape target.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub index: Vec<u32>,
    pub offset: Vec<[f64; 3]>,
}

/// Reads a target's text for a mesh of `vertices` vertices: each index below it and listed once.
pub fn parse(text: &str, vertices: usize) -> Result<Target, Error> {
    let mut t = Target::default();
    let mut seen = vec![false; vertices];
    for (k, raw) in text.lines().enumerate() {
        let line = k + 1;
        let s = raw.trim();
        if s.is_empty() || s.starts_with('#') || s.starts_with('"') {
            continue;
        }
        let words: Vec<&str> = s.split_whitespace().collect();
        if words.len() != 4 {
            return Err(Error::new("target_line", format!("line {line}: {} words (an index and three offsets are read)", words.len()), &[("line", line as f64)]));
        }
        let i: usize = words[0].parse().map_err(|_| Error::new("target_line", format!("line {line}: index {:?} is not a whole number", words[0]), &[("line", line as f64)]))?;
        if i >= vertices {
            return Err(Error::new(
                "index_past_mesh",
                format!("line {line}: vertex {i} is past the mesh's {vertices}"),
                &[("line", line as f64), ("index", i as f64), ("vertices", vertices as f64)],
            ));
        }
        if std::mem::replace(&mut seen[i], true) {
            return Err(Error::new("target_index_twice", format!("line {line}: vertex {i} is listed a second time"), &[("line", line as f64), ("index", i as f64)]));
        }
        let mut o = [0.0; 3];
        for (c, w) in words[1..].iter().enumerate() {
            o[c] = match w.parse::<f64>() {
                Ok(v) if v.is_finite() => v,
                _ => return Err(Error::new("target_number", format!("line {line}: {w:?} is not a finite number"), &[("line", line as f64)])),
            };
        }
        t.index.push(i as u32);
        t.offset.push(o);
    }
    Ok(t)
}

/// A target's name is a path under the targets folder, `group/name` (`macrodetails/height/...`):
/// lower-case letters, digits, `-`, `_` and `/`, no empty part, at most 200 characters. Nothing
/// else is looked for, so a name cannot reach outside the folder.
pub fn name_ok(name: &str) -> bool {
    name.len() <= 200
        && !name.is_empty()
        && name.split('/').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'))
}

/// The file of the target `name` under `dir`: `NAME.target.gz`, or `NAME.target`.
pub fn find(dir: &Path, name: &str) -> Result<PathBuf, Error> {
    if !name_ok(name) {
        return Err(Error::new("target_name", format!("{name:?} is not a target's name (lower-case letters, digits, - and _, parts joined by /)"), &[]));
    }
    for ext in [".target.gz", ".target"] {
        let p = dir.join(format!("{name}{ext}"));
        if p.is_file() {
            return Ok(p);
        }
    }
    Err(Error::new("target_missing", format!("no file for the target {name:?} (.target.gz or .target) in the targets folder"), &[]))
}

/// Reads the target `name` from `dir` for a mesh of `vertices` vertices.
pub fn load(dir: &Path, name: &str, vertices: usize) -> Result<Target, Error> {
    let path = find(dir, name)?;
    let bytes = super::read_capped(&path, MAX_FILE).map_err(|e| e.within(name))?;
    let bytes = if path.extension().is_some_and(|e| e == "gz") { gzip::gunzip(&bytes, gzip::MAX_OUT).map_err(|e| e.within(name))? } else { bytes };
    let text = String::from_utf8(bytes).map_err(|e| Error::new("not_utf8", format!("{name}: not UTF-8 at byte {}", e.utf8_error().valid_up_to()), &[]))?;
    parse(&text, vertices).map_err(|e| e.within(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_reads_its_lines() {
        let t = parse("# made here\n\"quoted\n0 .032 -.113 .201\n\n7 1 2 -3\n", 8).unwrap();
        assert_eq!(t.index, [0, 7]);
        assert_eq!(t.offset, [[0.032, -0.113, 0.201], [1.0, 2.0, -3.0]]);
    }

    #[test]
    fn an_index_past_the_mesh_and_other_faults_are_refused() {
        let e = parse("0 0 0 0\n8 1 1 1\n", 8).unwrap_err();
        assert_eq!((e.code, e.number("index"), e.number("vertices"), e.number("line")), ("index_past_mesh", Some(8.0), Some(8.0), Some(2.0)));
        assert_eq!(parse("3 0 0 0\n3 1 1 1\n", 8).unwrap_err().code, "target_index_twice");
        assert_eq!(parse("3 0 0\n", 8).unwrap_err().code, "target_line");
        assert_eq!(parse("3 0 0 0 0\n", 8).unwrap_err().code, "target_line");
        assert_eq!(parse("-1 0 0 0\n", 8).unwrap_err().code, "target_line");
        assert_eq!(parse("3 0 inf 0\n", 8).unwrap_err().code, "target_number");
    }

    #[test]
    fn names_stay_inside_the_folder() {
        assert!(name_ok("macrodetails/height/female-young-averagemuscle-averageweight-maxheight"));
        assert!(name_ok("breast/female-old-minmuscle-maxweight-maxcup-minfirmness"));
        for bad in ["", "../x", "a//b", "/abs", "a/./b", "Up", "a\\b", "c:x"] {
            assert!(!name_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_gzipped_target_is_read_from_a_folder() {
        let dir = std::env::temp_dir().join(format!("tabula-scopus-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("g")).unwrap();
        std::fs::write(dir.join("g/t-incr.target.gz"), crate::fictio::gzip::tests::make(b"1 0.5 0 0\n", None, false)).unwrap();
        std::fs::write(dir.join("g/plain.target"), "0 0 0 1\n").unwrap();
        let t = load(&dir, "g/t-incr", 2).unwrap();
        assert_eq!((t.index.as_slice(), t.offset.as_slice()), ([1u32].as_slice(), [[0.5, 0.0, 0.0]].as_slice()));
        assert_eq!(load(&dir, "g/plain", 2).unwrap().index, [0]);
        assert_eq!(load(&dir, "g/none", 2).unwrap_err().code, "target_missing");
        assert_eq!(load(&dir, "g/t-incr", 1).unwrap_err().code, "index_past_mesh");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
