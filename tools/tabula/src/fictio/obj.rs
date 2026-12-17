//! A Wavefront `.obj` reader: `v`, `vt`, `f` (triangles and quads, `v`, `v/vt`, `v/vt/vn` or
//! `v//vn` corners, negative indices counted back) and the `g` and `o` groups. Every other line
//! (`vn`, `s`, `usemtl`, `mtllib`, comments) is passed over; nothing else is needed to read
//! MakeHuman's base mesh and the bodies made from it.

use super::Error;

/// What the reader will read.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_bytes: u64,
    pub max_vertices: usize,
    pub max_uvs: usize,
    pub max_faces: usize,
    pub max_groups: usize,
    /// The longest line, in bytes.
    pub max_line: usize,
}

impl Default for Limits {
    /// MakeHuman's base mesh is 19,158 vertices, 21,334 UVs, 18,486 quads and 139 groups in
    /// 1.7 MB: the limits are several times that.
    fn default() -> Limits {
        Limits { max_bytes: 64 << 20, max_vertices: 200_000, max_uvs: 200_000, max_faces: 200_000, max_groups: 4096, max_line: 4096 }
    }
}

/// One face: three or four corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    /// Vertex indices (from 0); for a triangle the fourth is a copy of the third.
    pub v: [u32; 4],
    /// UV indices (from 0), when every corner gives one.
    pub uv: Option<[u32; 4]>,
    /// 3 or 4.
    pub corners: u8,
    /// The group it was read under ([`Obj::groups`]).
    pub group: u32,
}

impl Face {
    /// Its triangles, a quad `a b c d` as `a b c` and `a c d` (the winding kept).
    pub fn triangles(&self) -> impl Iterator<Item = [u32; 3]> + '_ {
        let [a, b, c, d] = self.v;
        let quad = self.corners == 4;
        std::iter::once([a, b, c]).chain(quad.then_some([a, c, d]))
    }
}

/// A read `.obj`.
#[derive(Clone, Debug, Default)]
pub struct Obj {
    pub positions: Vec<[f64; 3]>,
    pub uvs: Vec<[f64; 2]>,
    pub faces: Vec<Face>,
    /// Group names, in the order first met; a face before any `g` or `o` is in `""`.
    pub groups: Vec<String>,
}

impl Obj {
    /// The group named `name`, if any face was read under it.
    pub fn group(&self, name: &str) -> Option<u32> {
        self.groups.iter().position(|g| g == name).map(|i| i as u32)
    }
}

/// Reads an `.obj` file.
pub fn open(path: &std::path::Path, limits: &Limits) -> Result<Obj, Error> {
    let name = path.file_name().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let text = super::read_text_capped(path, limits.max_bytes)?;
    read(&text, limits).map_err(|e| e.within(&name))
}

fn number(s: Option<&str>, line: usize, what: &str) -> Result<f64, Error> {
    let s = s.ok_or_else(|| Error::new("obj_line", format!("line {line}: {what} has too few numbers"), &[("line", line as f64)]))?;
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        _ => Err(Error::new("obj_number", format!("line {line}: {s:?} is not a finite number"), &[("line", line as f64)])),
    }
}

/// An index of a corner: from 1, or negative counting back from the last read; `count` read so
/// far. Answers the index from 0.
fn index(s: &str, count: usize, line: usize, what: &'static str) -> Result<u32, Error> {
    let i: i64 = s.parse().map_err(|_| Error::new("obj_index", format!("line {line}: {what} index {s:?} is not a whole number"), &[("line", line as f64)]))?;
    let from0 = if i > 0 { i - 1 } else { count as i64 + i };
    if i == 0 || from0 < 0 || from0 >= count as i64 {
        return Err(Error::new(
            "index_past_mesh",
            format!("line {line}: {what} index {i} is outside the {count} read so far"),
            &[("line", line as f64), ("index", i as f64), ("count", count as f64)],
        ));
    }
    Ok(from0 as u32)
}

/// Reads `.obj` text.
pub fn read(text: &str, limits: &Limits) -> Result<Obj, Error> {
    if text.len() as u64 > limits.max_bytes {
        return Err(Error::new("file_too_large", format!("{} bytes; the reader's limit is {}", text.len(), limits.max_bytes), &[("bytes", text.len() as f64), ("limit", limits.max_bytes as f64)]));
    }
    let mut obj = Obj::default();
    let mut group: Option<u32> = None;
    let over = |what: &str, line: usize, limit: usize| {
        Error::new("obj_too_large", format!("line {line}: more {what} than the reader's limit of {limit}"), &[("line", line as f64), ("limit", limit as f64)])
    };
    for (k, raw) in text.lines().enumerate() {
        let line = k + 1;
        if raw.len() > limits.max_line {
            return Err(Error::new("obj_line_too_long", format!("line {line}: {} bytes; the limit is {}", raw.len(), limits.max_line), &[("line", line as f64), ("limit", limits.max_line as f64)]));
        }
        let mut words = raw.split_whitespace();
        match words.next() {
            Some("v") => {
                if obj.positions.len() >= limits.max_vertices {
                    return Err(over("vertices", line, limits.max_vertices));
                }
                let p = [number(words.next(), line, "v")?, number(words.next(), line, "v")?, number(words.next(), line, "v")?];
                obj.positions.push(p);
            }
            Some("vt") => {
                if obj.uvs.len() >= limits.max_uvs {
                    return Err(over("UVs", line, limits.max_uvs));
                }
                obj.uvs.push([number(words.next(), line, "vt")?, number(words.next(), line, "vt")?]);
            }
            Some("f") => {
                if obj.faces.len() >= limits.max_faces {
                    return Err(over("faces", line, limits.max_faces));
                }
                let corners: Vec<&str> = words.collect();
                if !(3..=4).contains(&corners.len()) {
                    return Err(Error::new(
                        "face_corners",
                        format!("line {line}: a face of {} corners (3 or 4 are read)", corners.len()),
                        &[("line", line as f64), ("corners", corners.len() as f64)],
                    ));
                }
                let mut v = [0u32; 4];
                let mut uv = [0u32; 4];
                let mut uvs_given = 0;
                for (c, corner) in corners.iter().enumerate() {
                    let mut parts = corner.split('/');
                    v[c] = index(parts.next().unwrap_or(""), obj.positions.len(), line, "vertex")?;
                    if let Some(t) = parts.next().filter(|t| !t.is_empty()) {
                        uv[c] = index(t, obj.uvs.len(), line, "UV")?;
                        uvs_given += 1;
                    }
                }
                if uvs_given != 0 && uvs_given != corners.len() {
                    return Err(Error::new("face_uvs", format!("line {line}: UVs on some corners and not others"), &[("line", line as f64)]));
                }
                let n = corners.len();
                if n == 3 {
                    v[3] = v[2];
                    uv[3] = uv[2];
                }
                let g = match group {
                    Some(g) => g,
                    None => {
                        obj.groups.push(String::new());
                        let g = (obj.groups.len() - 1) as u32;
                        group = Some(g);
                        g
                    }
                };
                obj.faces.push(Face { v, uv: (uvs_given == n).then_some(uv), corners: n as u8, group: g });
            }
            Some("g") | Some("o") => {
                let name = words.collect::<Vec<_>>().join(" ");
                group = Some(match obj.groups.iter().position(|g| *g == name) {
                    Some(i) => i as u32,
                    None => {
                        if obj.groups.len() >= limits.max_groups {
                            return Err(over("groups", line, limits.max_groups));
                        }
                        obj.groups.push(name);
                        (obj.groups.len() - 1) as u32
                    }
                });
            }
            _ => {}
        }
    }
    Ok(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: &str = "# a quad and a triangle\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 .5\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\ng body\nf 1/1 2/2 3/3 4/4\ng helper-x\nf -4 -3 -2\ns off\nusemtl skin\n";

    #[test]
    fn a_quad_is_four_corners_and_two_triangles() {
        let o = read(SMALL, &Limits::default()).unwrap();
        assert_eq!(o.positions.len(), 4);
        assert_eq!(o.positions[3], [0.0, 1.0, 0.5]);
        assert_eq!(o.uvs.len(), 4);
        assert_eq!(o.groups, ["body", "helper-x"]);
        assert_eq!(o.faces.len(), 2);
        let q = o.faces[0];
        assert_eq!((q.corners, q.v, q.uv, q.group), (4, [0, 1, 2, 3], Some([0, 1, 2, 3]), 0));
        assert_eq!(q.triangles().collect::<Vec<_>>(), [[0, 1, 2], [0, 2, 3]]);
        let t = o.faces[1];
        assert_eq!((t.corners, t.v, t.uv, t.group), (3, [0, 1, 2, 2], None, 1));
        assert_eq!(t.triangles().collect::<Vec<_>>(), [[0, 1, 2]]);
        assert_eq!(o.group("helper-x"), Some(1));
    }

    #[test]
    fn an_index_past_the_mesh_is_refused_by_name() {
        let e = read("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 4\n", &Limits::default()).unwrap_err();
        assert_eq!(e.code, "index_past_mesh");
        assert_eq!((e.number("line"), e.number("index"), e.number("count")), (Some(4.0), Some(4.0), Some(3.0)));
        assert_eq!(read("v 0 0 0\nf 0 1 1\n", &Limits::default()).unwrap_err().code, "index_past_mesh");
        assert_eq!(read("v 0 0 0\nf 1 1 -2\n", &Limits::default()).unwrap_err().code, "index_past_mesh");
        assert_eq!(read("v 0 0 0\nvt 0 0\nf 1/1 1/2 1/1\n", &Limits::default()).unwrap_err().code, "index_past_mesh");
    }

    #[test]
    fn faces_numbers_and_limits_are_held() {
        let l = Limits::default();
        assert_eq!(read("v 0 0 0\nf 1 1 1 1 1\n", &l).unwrap_err().code, "face_corners");
        assert_eq!(read("v 0 0 0\nf 1 1\n", &l).unwrap_err().code, "face_corners");
        assert_eq!(read("v 0 0 nan\n", &l).unwrap_err().code, "obj_number");
        assert_eq!(read("v 0 0\n", &l).unwrap_err().code, "obj_line");
        assert_eq!(read("v 0 0 0\nvt 0 0\nf 1/1 1 1\n", &l).unwrap_err().code, "face_uvs");
        let tight = Limits { max_vertices: 2, ..l };
        assert_eq!(read("v 0 0 0\nv 0 0 0\nv 0 0 0\n", &tight).unwrap_err().code, "obj_too_large");
        let short = Limits { max_line: 8, ..l };
        assert_eq!(read("v 0.000000 0 0\n", &short).unwrap_err().code, "obj_line_too_long");
        // Corners with normals, and with normals and no UV, are read.
        let o = read("v 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 1\nf 1//1 2//1 3//1\n", &l).unwrap();
        assert_eq!((o.faces[0].v, o.faces[0].uv, o.groups.as_slice()), ([0, 1, 2, 2], None, [String::new()].as_slice()));
    }
}
