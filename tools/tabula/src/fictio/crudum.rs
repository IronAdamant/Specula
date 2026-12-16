//! The raw folder: MakeHuman's base mesh, its vertex groups, the macro rule's breakpoints and the
//! shape targets, read from a folder laid out as the delivery lays it out
//! (`base/base.obj`, `base/basemesh_vertex_groups.json`, `macro-rule/macro.json`, `targets/`),
//! and a body made from sliders.

use std::path::{Path, PathBuf};

use specula_core::json::Json;

use super::mixtura::{self, Macro, Sliders};
use super::obj::{self, Obj};
use super::{scopus, Error};

/// The base mesh's own count (19,158: 13,380 of the body and 5,778 of helpers); another count is
/// another mesh, and the rule's targets would not fit it.
pub const BASE_VERTICES: usize = 19_158;
/// The vertex group that is the body (every other vertex is a helper).
pub const BODY_GROUP: &str = "body";
/// The most vertex groups and ranges read from the groups file.
pub const MAX_GROUPS: usize = 1024;
pub const MAX_RANGES: usize = 100_000;
/// The largest JSON file read from the folder (the groups file is 82 KB, the rig 126 KB).
pub const MAX_JSON: u64 = 8 << 20;
/// The most targets one body's stack may load.
pub const MAX_STACK: usize = 256;

/// The folder, read.
pub struct Raw {
    pub dir: PathBuf,
    pub base: Obj,
    /// Vertex groups: a name and its vertices, ascending.
    pub groups: Vec<(String, Vec<u32>)>,
    pub rule: Macro,
}

/// A body made from sliders: every vertex of the base mesh, at its MakeHuman index, in the base
/// mesh's units and frame (decimetres, Y up, facing +Z), not grounded.
#[derive(Clone, Debug)]
pub struct Body {
    pub sliders: Sliders,
    pub stack: Vec<(String, f64)>,
    pub positions: Vec<[f64; 3]>,
}

impl Raw {
    /// Reads the folder.
    pub fn open(dir: &Path) -> Result<Raw, Error> {
        let base = obj::open(&dir.join("base").join("base.obj"), &obj::Limits::default())?;
        if base.positions.len() != BASE_VERTICES {
            return Err(Error::new(
                "base_vertices",
                format!("base.obj has {} vertices; MakeHuman's base mesh has {BASE_VERTICES}", base.positions.len()),
                &[("vertices", base.positions.len() as f64), ("expected", BASE_VERTICES as f64)],
            ));
        }
        let text = super::read_text_capped(&dir.join("base").join("basemesh_vertex_groups.json"), MAX_JSON)?;
        let groups = groups_from_json(&super::parse_json(&text, "basemesh_vertex_groups.json")?, base.positions.len())?;
        if !groups.iter().any(|(n, _)| n == BODY_GROUP) {
            return Err(Error::new("no_body_group", "the vertex groups have no \"body\"", &[]));
        }
        let text = super::read_text_capped(&dir.join("macro-rule").join("macro.json"), MAX_JSON)?;
        let rule = Macro::from_json(&super::parse_json(&text, "macro.json")?)?;
        Ok(Raw { dir: dir.to_path_buf(), base, groups, rule })
    }

    /// The vertices of the group `name`.
    pub fn group(&self, name: &str) -> Option<&[u32]> {
        self.groups.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_slice())
    }

    /// The body made from `s`: the stack by the rule, each target read, base plus the sum.
    pub fn build(&self, s: &Sliders) -> Result<Body, Error> {
        let stack = mixtura::stack(&self.rule, s)?;
        if stack.len() > MAX_STACK {
            return Err(Error::new("stack_too_long", format!("{} targets; at most {MAX_STACK}", stack.len()), &[("count", stack.len() as f64)]));
        }
        let dir = self.dir.join("targets");
        let n = self.base.positions.len();
        let targets = stack.iter().map(|(name, _)| scopus::load(&dir, name, n)).collect::<Result<Vec<_>, Error>>()?;
        let pairs: Vec<(&scopus::Target, f64)> = targets.iter().zip(&stack).map(|(t, (_, w))| (t, *w)).collect();
        let positions = mixtura::blend(&self.base.positions, &pairs);
        Ok(Body { sliders: s.clone(), stack, positions })
    }

    /// The body's own triangles: the faces of the `.obj` group `body`, each corner a vertex of the
    /// vertex group `body` (refused otherwise). No helper face is in it.
    pub fn body_triangles(&self) -> Result<Vec<[u32; 3]>, Error> {
        let g = self.base.group(BODY_GROUP).ok_or_else(|| Error::new("no_body_group", "base.obj has no face group \"body\"", &[]))?;
        let body = self.group(BODY_GROUP).unwrap_or(&[]);
        let mut is_body = vec![false; self.base.positions.len()];
        for &v in body {
            is_body[v as usize] = true;
        }
        let mut out = Vec::new();
        for (k, f) in self.base.faces.iter().enumerate().filter(|(_, f)| f.group == g) {
            if let Some(&v) = f.v[..usize::from(f.corners)].iter().find(|&&v| !is_body[v as usize]) {
                return Err(Error::new("body_face_off_body", format!("face {k} of the group body has vertex {v}, not in the body's vertex group"), &[("face", k as f64), ("vertex", f64::from(v))]));
            }
            out.extend(f.triangles());
        }
        Ok(out)
    }
}

/// Reads the vertex groups' JSON: a name and a list of inclusive `[first, last]` ranges.
pub fn groups_from_json(j: &Json, vertices: usize) -> Result<Vec<(String, Vec<u32>)>, Error> {
    let bad = |m: String| Error::new("groups_json", m, &[]);
    let obj = j.as_object().ok_or_else(|| bad("not an object".to_owned()))?;
    if obj.len() > MAX_GROUPS {
        return Err(Error::new("groups_too_many", format!("{} groups; at most {MAX_GROUPS}", obj.len()), &[("count", obj.len() as f64)]));
    }
    let mut ranges_read = 0usize;
    let mut out = Vec::new();
    for (name, list) in obj {
        let list = list.as_array().ok_or_else(|| bad(format!("{name}: not a list of ranges")))?;
        ranges_read += list.len();
        if ranges_read > MAX_RANGES {
            return Err(Error::new("groups_too_many", format!("more than {MAX_RANGES} ranges"), &[("limit", MAX_RANGES as f64)]));
        }
        let mut seen = vec![false; vertices];
        let mut verts = Vec::new();
        for r in list {
            let pair = r.as_array().filter(|p| p.len() == 2).ok_or_else(|| bad(format!("{name}: a range is not [first, last]")))?;
            let (a, b) = (pair[0].as_u64(), pair[1].as_u64());
            let (Some(a), Some(b)) = (a, b) else { return Err(bad(format!("{name}: a range's ends are not whole numbers"))) };
            if a > b || b as usize >= vertices {
                return Err(Error::new(
                    "index_past_mesh",
                    format!("{name}: the range {a} to {b} is reversed or past the mesh's {vertices} vertices"),
                    &[("first", a as f64), ("last", b as f64), ("vertices", vertices as f64)],
                ));
            }
            for v in a..=b {
                if !std::mem::replace(&mut seen[v as usize], true) {
                    verts.push(v as u32);
                }
            }
        }
        verts.sort_unstable();
        out.push((name.clone(), verts));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_read_their_ranges_and_refuse_one_past_the_mesh() {
        let j = Json::parse(r#"{"body":[[0,2],[5,5]],"joint-x":[[3,4]]}"#).unwrap();
        let g = groups_from_json(&j, 6).unwrap();
        assert_eq!(g, [("body".to_owned(), vec![0, 1, 2, 5]), ("joint-x".to_owned(), vec![3, 4])]);
        assert_eq!(groups_from_json(&j, 5).unwrap_err().code, "index_past_mesh");
        assert_eq!(groups_from_json(&Json::parse(r#"{"a":[[3,1]]}"#).unwrap(), 6).unwrap_err().code, "index_past_mesh");
        assert_eq!(groups_from_json(&Json::parse(r#"{"a":[[1]]}"#).unwrap(), 6).unwrap_err().code, "groups_json");
    }
}
