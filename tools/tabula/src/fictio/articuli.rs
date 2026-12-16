//! The joints: each bone's head and tail of MakeHuman's default rig (`base/rig.default.json`)
//! placed on a made body, as the rig file says to place them:
//!
//! - `CUBE`: the mean of the eight vertices of the joint cube named (`joint-...`, a helper vertex
//!   group of the base mesh, which the targets move with the body);
//! - `VERTEX`: the vertex named;
//! - `MEAN`: the mean of the vertices named.
//!
//! The rule is the lead's reading of the rig file (its strategies and their fields), held against
//! the delivery's `JOINTS.csv` by the real-files test: MPFB's code is not read here. The rig's
//! `default_position` (Blender's frame, metres: MakeHuman's `(x, -z, y) / 10`) is kept for a check
//! on the base mesh.

use specula_core::json::Json;

use super::crudum::Raw;
use super::Error;

/// The most bones read (the default rig has 163).
pub const MAX_BONES: usize = 1024;
/// The most vertices a `MEAN` end may name.
pub const MAX_MEAN: usize = 64;

/// How one end of a bone is placed.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// The mean of a joint cube's vertices: the group's name and its vertices.
    Cube(String, Vec<u32>),
    Vertex(u32),
    Mean(Vec<u32>),
}

impl Place {
    /// Where it is on `positions`.
    pub fn at(&self, positions: &[[f64; 3]]) -> [f64; 3] {
        let mean = |vs: &[u32]| {
            let mut m = [0.0; 3];
            for &v in vs {
                for k in 0..3 {
                    m[k] += positions[v as usize][k];
                }
            }
            m.map(|c| c / vs.len() as f64)
        };
        match self {
            Place::Cube(_, vs) | Place::Mean(vs) => mean(vs),
            Place::Vertex(v) => positions[*v as usize],
        }
    }
    /// The words of the rule for this end.
    pub fn said(&self) -> String {
        match self {
            Place::Cube(n, _) => format!("cube {n}"),
            Place::Vertex(v) => format!("vertex {v}"),
            Place::Mean(vs) => format!("mean of {}", vs.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")),
        }
    }
}

/// One bone of the rig.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    /// Empty for a root.
    pub parent: String,
    pub head: Place,
    pub tail: Place,
    /// The rig file's own positions, MakeHuman's frame (decimetres).
    pub head_default: [f64; 3],
    pub tail_default: [f64; 3],
}

/// A bone placed on a body: its head and tail in MakeHuman's frame (decimetres).
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub name: String,
    pub parent: String,
    pub head: [f64; 3],
    pub tail: [f64; 3],
    /// How its ends were placed ([`Place::said`]).
    pub rule: String,
}

/// Blender's frame, metres, to MakeHuman's, decimetres.
fn from_blender(p: [f64; 3]) -> [f64; 3] {
    [p[0] * 10.0, p[2] * 10.0, -p[1] * 10.0]
}

fn place(raw: &Raw, bone: &str, end: &Json, n: usize) -> Result<(Place, [f64; 3]), Error> {
    let bad = |m: String| Error::new("rig_json", format!("{bone}: {m}"), &[]);
    let default = end
        .get("default_position")
        .and_then(Json::as_array)
        .filter(|a| a.len() == 3)
        .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?]))
        .ok_or_else(|| bad("no default_position of three numbers".to_owned()))?;
    let vertex = |j: &Json| -> Result<u32, Error> {
        let v = j.as_u64().ok_or_else(|| bad("a vertex index is not a whole number".to_owned()))?;
        if v as usize >= n {
            return Err(Error::new("index_past_mesh", format!("{bone}: vertex {v} is past the mesh's {n}"), &[("index", v as f64), ("vertices", n as f64)]));
        }
        Ok(v as u32)
    };
    let p = match end.get("strategy").and_then(Json::as_str) {
        Some("CUBE") => {
            let name = end.get("cube_name").and_then(Json::as_str).ok_or_else(|| bad("a CUBE end with no cube_name".to_owned()))?;
            let vs = raw.group(name).ok_or_else(|| Error::new("rig_cube_missing", format!("{bone}: no vertex group {name:?}"), &[]))?;
            if vs.len() != 8 {
                return Err(Error::new("rig_cube_vertices", format!("{bone}: the cube {name} has {} vertices, not 8", vs.len()), &[("vertices", vs.len() as f64)]));
            }
            Place::Cube(name.to_owned(), vs.to_vec())
        }
        Some("VERTEX") => Place::Vertex(vertex(end.get("vertex_index").ok_or_else(|| bad("a VERTEX end with no vertex_index".to_owned()))?)?),
        Some("MEAN") => {
            let list = end.get("vertex_indices").and_then(Json::as_array).ok_or_else(|| bad("a MEAN end with no vertex_indices".to_owned()))?;
            if list.is_empty() || list.len() > MAX_MEAN {
                return Err(bad(format!("a MEAN end of {} vertices (1 to {MAX_MEAN})", list.len())));
            }
            Place::Mean(list.iter().map(vertex).collect::<Result<_, _>>()?)
        }
        other => return Err(Error::new("rig_strategy", format!("{bone}: strategy {other:?} (CUBE, VERTEX and MEAN are read)"), &[])),
    };
    Ok((p, from_blender(default)))
}

/// Reads the rig file's bones, each end tied to the base mesh's groups and vertices.
pub fn rig_from_json(raw: &Raw, j: &Json) -> Result<Vec<Bone>, Error> {
    let bones = j.as_object().ok_or_else(|| Error::new("rig_json", "the rig is not an object", &[]))?;
    if bones.len() > MAX_BONES {
        return Err(Error::new("rig_too_large", format!("{} bones; at most {MAX_BONES}", bones.len()), &[("count", bones.len() as f64)]));
    }
    let n = raw.base.positions.len();
    let mut out = Vec::new();
    for (name, b) in bones {
        let head = b.get("head").ok_or_else(|| Error::new("rig_json", format!("{name}: no head"), &[]))?;
        let tail = b.get("tail").ok_or_else(|| Error::new("rig_json", format!("{name}: no tail"), &[]))?;
        let (head, head_default) = place(raw, name, head, n)?;
        let (tail, tail_default) = place(raw, name, tail, n)?;
        let parent = b.get("parent").and_then(Json::as_str).unwrap_or("").to_owned();
        out.push(Bone { name: name.clone(), parent, head, tail, head_default, tail_default });
    }
    for b in &out {
        if !b.parent.is_empty() && !out.iter().any(|p| p.name == b.parent) {
            return Err(Error::new("rig_parent", format!("{}: its parent {:?} is no bone of the rig", b.name, b.parent), &[]));
        }
    }
    Ok(out)
}

/// Reads `base/rig.default.json` of the folder.
pub fn open(raw: &Raw) -> Result<Vec<Bone>, Error> {
    let text = super::read_text_capped(&raw.dir.join("base").join("rig.default.json"), super::crudum::MAX_JSON)?;
    rig_from_json(raw, &super::parse_json(&text, "rig.default.json")?)
}

/// Every bone placed on `positions`.
pub fn place_all(rig: &[Bone], positions: &[[f64; 3]]) -> Vec<Placed> {
    rig.iter().map(|b| Placed { name: b.name.clone(), parent: b.parent.clone(), head: b.head.at(positions), tail: b.tail.at(positions), rule: format!("head {}; tail {}", b.head.said(), b.tail.said()) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_is_a_cube_s_mean_a_vertex_or_a_mean() {
        let pos = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 4.0, 0.0], [2.0, 4.0, 6.0]];
        assert_eq!(Place::Mean(vec![0, 1, 2, 3]).at(&pos), [1.0, 2.0, 1.5]);
        assert_eq!(Place::Vertex(2).at(&pos), [0.0, 4.0, 0.0]);
        assert_eq!(Place::Cube("joint-x".to_owned(), vec![1, 3]).at(&pos), [2.0, 2.0, 3.0]);
        // Blender's (x, y, z) metres is MakeHuman's (x, z, -y) decimetres.
        assert_eq!(from_blender([0.1, -0.2, 0.3]), [1.0, 3.0, 2.0]);
    }
}
