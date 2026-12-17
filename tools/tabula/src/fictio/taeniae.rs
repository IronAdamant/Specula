//! The tapes: MakeHuman's twenty measures (`measure/modelling.json`, the `ME-...` entries with a
//! `measure` list), each a run of vertices. A tape's length is the sum of the straight distances
//! from each vertex of its list to the next, in the list's order (MakeHuman's ruler: a loop's
//! list ends at its first vertex again, and nothing is added to close a list that does not).

use specula_core::json::Json;

use super::Error;

/// The most tapes read, and the most vertices one tape may list.
pub const MAX_TAPES: usize = 64;
pub const MAX_TAPE_VERTICES: usize = 512;
/// `modelling.json` is 80 KB.
pub const MAX_FILE: u64 = 4 << 20;

/// One tape.
#[derive(Clone, Debug, PartialEq)]
pub struct Tape {
    /// `ME-Neck Circ`.
    pub key: String,
    /// `Neck Circum`.
    pub name: String,
    pub vertices: Vec<u32>,
}

impl Tape {
    /// Its length on `positions`, in their units.
    pub fn length(&self, positions: &[[f64; 3]]) -> f64 {
        self.vertices
            .windows(2)
            .map(|w| {
                let (a, b) = (positions[w[0] as usize], positions[w[1] as usize]);
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
            })
            .sum()
    }
    /// Whether its list ends where it began.
    pub fn closed(&self) -> bool {
        self.vertices.len() > 2 && self.vertices.first() == self.vertices.last()
    }
}

/// Reads the tapes from `modelling.json` (every entry with a `measure` list), each index below
/// `vertices`.
pub fn from_json(j: &Json, vertices: usize) -> Result<Vec<Tape>, Error> {
    let obj = j.as_object().ok_or_else(|| Error::new("modelling_json", "not an object", &[]))?;
    let mut out = Vec::new();
    for (key, e) in obj {
        let Some(list) = e.get("measure") else { continue };
        if out.len() >= MAX_TAPES {
            return Err(Error::new("tapes_too_many", format!("more than {MAX_TAPES} tapes"), &[("limit", MAX_TAPES as f64)]));
        }
        let list = list.as_array().filter(|l| (2..=MAX_TAPE_VERTICES).contains(&l.len())).ok_or_else(|| Error::new("modelling_json", format!("{key}: \"measure\" is not a list of 2 to {MAX_TAPE_VERTICES} vertices"), &[]))?;
        let mut vs = Vec::new();
        for v in list {
            let v = v.as_u64().ok_or_else(|| Error::new("modelling_json", format!("{key}: a vertex is not a whole number"), &[]))?;
            if v as usize >= vertices {
                return Err(Error::new("index_past_mesh", format!("{key}: vertex {v} is past the mesh's {vertices}"), &[("index", v as f64), ("vertices", vertices as f64)]));
            }
            vs.push(v as u32);
        }
        let name = e.get("name").and_then(Json::as_str).unwrap_or(key).to_owned();
        out.push(Tape { key: key.clone(), name, vertices: vs });
    }
    Ok(out)
}

/// Reads `measure/modelling.json` of the folder.
pub fn open(dir: &std::path::Path, vertices: usize) -> Result<Vec<Tape>, Error> {
    let text = super::read_text_capped(&dir.join("measure").join("modelling.json"), MAX_FILE)?;
    from_json(&super::parse_json(&text, "modelling.json")?, vertices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tape_sums_its_runs_and_closes_only_as_listed() {
        let pos = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 4.0, 0.0]];
        let open = Tape { key: "k".to_owned(), name: "n".to_owned(), vertices: vec![0, 1, 2] };
        assert_eq!(open.length(&pos), 7.0);
        assert!(!open.closed());
        let shut = Tape { vertices: vec![0, 1, 2, 0], ..open };
        assert_eq!(shut.length(&pos), 12.0);
        assert!(shut.closed());
        let j = Json::parse(r#"{"Other":{"incr":"x"},"ME-A":{"name":"A tape","measure":[0,2,1]}}"#).unwrap();
        let t = from_json(&j, 3).unwrap();
        assert_eq!((t.len(), t[0].key.as_str(), t[0].name.as_str(), t[0].vertices.as_slice()), (1, "ME-A", "A tape", [0u32, 2, 1].as_slice()));
        assert_eq!(from_json(&j, 2).unwrap_err().code, "index_past_mesh");
    }
}
