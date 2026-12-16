//! A reference model read from a GLB through `specula-gltf` (FORM_MEND 1): every mesh the
//! scene places, listed, and the ones asked for gathered as they are stored (no skinning).

use std::path::Path;

use specula_gltf::doc::{self, Local, Loaded};
use specula_gltf::{accessor, Limits};

use super::sectio::Figure;
use super::Refused;

/// One mesh as the scene places it.
#[derive(Clone, Debug)]
pub struct Instance {
    pub node: usize,
    pub mesh: usize,
    pub mesh_name: String,
    pub node_name: String,
    /// A skinned mesh's node transform is ignored (glTF 2.0, 3.7.3.3): it is taken as stored.
    pub skinned: bool,
    /// Column-major, the node's place in the scene.
    pub world: [f64; 16],
    pub triangles: usize,
    pub vertices: usize,
}

impl Instance {
    pub fn line(&self, i: usize) -> String {
        format!(
            "#{i} mesh {:?} (mesh {}) on node {:?} (node {}): {} triangles, {} vertices{}",
            self.mesh_name,
            self.mesh,
            self.node_name,
            self.node,
            self.triangles,
            self.vertices,
            if self.skinned { ", skinned (taken as stored)" } else { "" }
        )
    }
}

/// A GLB or glTF file, read, and the meshes its scene places.
pub struct Glb {
    loaded: Loaded,
    pub instances: Vec<Instance>,
    pub notes: Vec<String>,
    /// The most vertices and triangles gathered into one figure (the reader's limits).
    pub max_vertices: usize,
    pub max_triangles: usize,
}

const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn local(l: &Local) -> [f64; 16] {
    match *l {
        Local::Matrix(m) => m.map(f64::from),
        Local::Trs { t, r, s } => {
            let [x, y, z, w] = r.map(f64::from);
            let rot = [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
                [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
                [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
            ];
            let mut m = IDENTITY;
            for c in 0..3 {
                for r in 0..3 {
                    m[c * 4 + r] = rot[r][c] * f64::from(s[c]);
                }
                m[12 + c] = f64::from(t[c]);
            }
            m
        }
    }
}

fn apply(m: &[f64; 16], p: [f64; 3]) -> [f64; 3] {
    let mut o = [0.0; 3];
    for (r, v) in o.iter_mut().enumerate() {
        *v = m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r];
    }
    o
}

/// How deep a node tree is walked (the reader's own limit is checked first).
const MAX_DEPTH: usize = 64;

/// Reads the file and lists the meshes its scene places.
pub fn open(path: &Path) -> Result<Glb, String> {
    let limits = Limits::default();
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > limits.max_file_bytes {
        return Err(format!("{}: {} bytes; the reader's limit is {}", path.display(), meta.len(), limits.max_file_bytes));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read(&bytes, path.parent(), &limits).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads a GLB or glTF file's bytes (`base`: where its outside buffers are) and lists the meshes
/// its scene places. Each node is walked once: a node reached a second time (one with two
/// parents, or listed twice) is refused, so a file shaped to be walked many times over cannot
/// hang the tool or grow its list without bound.
pub fn read(bytes: &[u8], base: Option<&Path>, limits: &Limits) -> Result<Glb, String> {
    let mut warnings = Vec::new();
    let loaded = doc::load(bytes, base, limits, &mut warnings).map_err(|e| e.to_json().to_string())?;
    let mut notes: Vec<String> = warnings.iter().map(|w| w.to_json().to_string()).collect();
    let d = &loaded.doc;
    let roots: Vec<usize> = match d.scene.or(if d.scenes.is_empty() { None } else { Some(0) }) {
        Some(s) => d.scenes[s].nodes.clone(),
        None => {
            notes.push("the file has no scene: every node that is no one's child is taken".to_owned());
            let mut child = vec![false; d.nodes.len()];
            for n in &d.nodes {
                for &c in &n.children {
                    child[c] = true;
                }
            }
            (0..d.nodes.len()).filter(|&i| !child[i]).collect()
        }
    };
    let mut instances = Vec::new();
    let mut seen = vec![false; d.nodes.len()];
    let mut stack: Vec<(usize, [f64; 16], usize)> = roots.iter().rev().map(|&n| (n, IDENTITY, 0)).collect();
    while let Some((n, parent, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(Refused::new("node_too_deep", format!("node {n} lies deeper than {MAX_DEPTH}"), &[("node", n as f64), ("limit", MAX_DEPTH as f64)]).into());
        }
        if std::mem::replace(&mut seen[n], true) {
            return Err(Refused::new(
                "node_reached_twice",
                format!("node {n} is reached a second time (a node has one parent and is placed once)"),
                &[("node", n as f64)],
            )
            .into());
        }
        let node = &d.nodes[n];
        let world = mul(&parent, &local(&node.local));
        if let Some(m) = node.mesh {
            let mesh = &d.meshes[m];
            let (mut triangles, mut vertices) = (0, 0);
            for p in &mesh.primitives {
                let pos = p.attributes.iter().find(|(s, _)| s == "POSITION").map(|&(_, a)| d.accessors[a].count).unwrap_or(0);
                let idx = p.indices.map_or(pos, |a| d.accessors[a].count);
                vertices += pos;
                triangles += match p.mode {
                    4 => idx / 3,
                    5 | 6 => idx.saturating_sub(2),
                    _ => 0,
                };
            }
            instances.push(Instance {
                node: n,
                mesh: m,
                mesh_name: mesh.name.clone().unwrap_or_default(),
                node_name: node.name.clone().unwrap_or_default(),
                skinned: node.skin.is_some(),
                world,
                triangles,
                vertices,
            });
        }
        for &c in node.children.iter().rev() {
            stack.push((c, world, depth + 1));
        }
    }
    Ok(Glb { loaded, instances, notes, max_vertices: limits.max_vertices, max_triangles: limits.max_triangles })
}

impl Glb {
    /// Which instances a `--mesh` list names: each item an instance's number (`#k`), or a mesh's or
    /// a node's name (case ignored). An empty list takes the instance with the most triangles.
    pub fn pick(&self, names: &[String]) -> Result<Vec<usize>, String> {
        if self.instances.is_empty() {
            return Err("the file places no mesh".to_owned());
        }
        if names.is_empty() {
            let most = (0..self.instances.len()).max_by_key(|&i| (self.instances[i].triangles, usize::MAX - i)).unwrap_or(0);
            return Ok(vec![most]);
        }
        let mut out = Vec::new();
        for name in names {
            let n = name.trim_start_matches('#');
            let found: Vec<usize> = match n.parse::<usize>() {
                Ok(k) if k < self.instances.len() => vec![k],
                _ => (0..self.instances.len())
                    .filter(|&i| self.instances[i].mesh_name.eq_ignore_ascii_case(n) || self.instances[i].node_name.eq_ignore_ascii_case(n))
                    .collect(),
            };
            if found.is_empty() {
                return Err(format!("--mesh {name:?} names no mesh of the file"));
            }
            for f in found {
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
        Ok(out)
    }

    /// The triangles of the instances `picks`, in the scene's place (a skinned mesh as stored).
    pub fn figure(&self, picks: &[usize]) -> Result<(Figure, Vec<String>), String> {
        let d = &self.loaded.doc;
        let bufs = &self.loaded.buffers;
        let mut fig = Figure::default();
        let mut notes = Vec::new();
        for &k in picks {
            let inst = &self.instances[k];
            let start = fig.tris.len();
            for (pi, p) in d.meshes[inst.mesh].primitives.iter().enumerate() {
                let path = format!("meshes[{}].primitives[{pi}]", inst.mesh);
                if !matches!(p.mode, 4..=6) {
                    notes.push(format!("{path}: mode {} is not triangles; left out", p.mode));
                    continue;
                }
                let Some(&(_, pa)) = p.attributes.iter().find(|(s, _)| s == "POSITION") else {
                    notes.push(format!("{path}: no POSITION; left out"));
                    continue;
                };
                let pos = accessor::floats(d, bufs, pa, &path).map_err(|e| e.to_json().to_string())?;
                if !pos.len().is_multiple_of(3) {
                    return Err(format!("{path}: POSITION is not three numbers a vertex"));
                }
                let n = pos.len() / 3;
                let idx: Vec<u32> = match p.indices {
                    Some(a) => accessor::uints(d, bufs, a, &path).map_err(|e| e.to_json().to_string())?,
                    None => (0..n as u32).collect(),
                };
                if let Some(bad) = idx.iter().find(|&&i| i as usize >= n) {
                    return Err(format!("{path}: index {bad} past its {n} vertices"));
                }
                let new_tris = if p.mode == 4 { idx.len() / 3 } else { idx.len().saturating_sub(2) };
                let (verts, tris) = (fig.positions.len() + n, fig.tris.len() + new_tris);
                if verts > self.max_vertices || tris > self.max_triangles {
                    return Err(Refused::new(
                        "too_much_geometry",
                        format!("{path}: the meshes picked gather {verts} vertices and {tris} triangles; the limits are {} and {}", self.max_vertices, self.max_triangles),
                        &[("vertices", verts as f64), ("triangles", tris as f64), ("max_vertices", self.max_vertices as f64), ("max_triangles", self.max_triangles as f64)],
                    )
                    .into());
                }
                let base = fig.positions.len() as u32;
                for v in pos.as_chunks::<3>().0 {
                    let p = [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])];
                    fig.positions.push(if inst.skinned { p } else { apply(&inst.world, p) });
                }
                let tri = |a: u32, b: u32, c: u32| [base + a, base + b, base + c];
                match p.mode {
                    4 => fig.tris.extend(idx.as_chunks::<3>().0.iter().map(|t| tri(t[0], t[1], t[2]))),
                    5 => fig.tris.extend((2..idx.len()).map(|i| if i % 2 == 0 { tri(idx[i - 2], idx[i - 1], idx[i]) } else { tri(idx[i - 1], idx[i - 2], idx[i]) })),
                    _ => fig.tris.extend((2..idx.len()).map(|i| tri(idx[0], idx[i - 1], idx[i]))),
                }
            }
            let det = {
                let m = &inst.world;
                m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2])
            };
            if !inst.skinned && det < 0.0 {
                notes.push(format!("#{k}: its node mirrors; its triangles' winding is turned back"));
                for t in &mut fig.tris[start..] {
                    t.swap(1, 2);
                }
            }
        }
        if fig.tris.is_empty() {
            return Err("the meshes picked hold no triangles".to_owned());
        }
        Ok((fig, notes))
    }
}

#[cfg(test)]
mod tests {
    use super::super::sectio::tests::boxed;
    use super::*;

    /// A GLB of two meshes: a box on a node that scales it by 2 and moves it by (1, 2, 3), and
    /// a lone triangle.
    fn glb() -> Vec<u8> {
        glb_scaled("[2,2,2]")
    }

    /// [`glb`] with the box's node scaled by `scale` (a JSON array).
    fn glb_scaled(scale: &str) -> Vec<u8> {
        let mut b = Figure::default();
        boxed(&mut b, [-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
        let mut bin = Vec::new();
        for p in &b.positions {
            for v in p {
                bin.extend_from_slice(&(*v as f32).to_le_bytes());
            }
        }
        for t in &b.tris {
            for i in t {
                bin.extend_from_slice(&(*i as u16).to_le_bytes());
            }
        }
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(bin.len(), 204);
        let json = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
"nodes":[{"mesh":0,"name":"big","translation":[1,2,3],"scale":[2,2,2]},{"mesh":1,"name":"small"}],
"meshes":[{"name":"boxA","primitives":[{"attributes":{"POSITION":0},"indices":1}]},{"name":"tri","primitives":[{"attributes":{"POSITION":2}}]}],
"buffers":[{"byteLength":204}],
"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":96},{"buffer":0,"byteOffset":96,"byteLength":72},{"buffer":0,"byteOffset":168,"byteLength":36}],
"accessors":[{"bufferView":0,"componentType":5126,"count":8,"type":"VEC3","min":[-0.5,-0.5,-0.5],"max":[0.5,0.5,0.5]},
{"bufferView":1,"componentType":5123,"count":36,"type":"SCALAR"},
{"bufferView":2,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}]}"#;
        let json = json.replace(r#""scale":[2,2,2]"#, &format!(r#""scale":{scale}"#));
        let mut j = json.as_bytes().to_vec();
        while !j.len().is_multiple_of(4) {
            j.push(b' ');
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&((12 + 8 + j.len() + 8 + bin.len()) as u32).to_le_bytes());
        out.extend_from_slice(&(j.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&j);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }

    fn nodes(json_nodes: &str, scene: &str) -> Result<Glb, String> {
        let json = format!(r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":{scene}}}],"nodes":{json_nodes}}}"#);
        read(json.as_bytes(), None, &Limits::default())
    }

    #[test]
    fn a_node_reached_twice_is_refused_and_a_deep_shared_tree_ends_at_once() {
        // A tree: fine.
        assert!(nodes(r#"[{"children":[1,2]},{},{}]"#, "[0]").is_ok());
        // Two nodes share a child: refused, naming it.
        let e = nodes(r#"[{"children":[2]},{"children":[2]},{}]"#, "[0,1]").err().expect("refused");
        assert!(e.contains("\"code\":\"node_reached_twice\"") && e.contains("\"node\":2"), "{e}");
        // A root listed twice.
        let e = nodes(r#"[{}]"#, "[0,0]").err().expect("refused");
        assert!(e.contains("node_reached_twice"), "{e}");
        // Thirty levels in which each pair of nodes shares the next pair (2^31 paths when every
        // path is walked): refused at the second visit.
        let mut list = Vec::new();
        for i in 0..30 {
            let next = if i < 29 { format!(r#"{{"children":[{},{}]}}"#, 2 * i + 2, 2 * i + 3) } else { "{}".to_owned() };
            list.push(next.clone());
            list.push(next);
        }
        let e = nodes(&format!("[{}]", list.join(",")), "[0,1]").err().expect("refused");
        assert!(e.contains("node_reached_twice"), "{e}");
    }

    #[test]
    fn a_mirroring_node_has_its_winding_turned_back() {
        // Signed volume: positive for a closed figure wound outward.
        let volume = |f: &Figure| -> f64 {
            f.tris
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| f.positions[i as usize]);
                    a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
                })
                .sum()
        };
        for (scale, mirrors) in [("[2,2,2]", false), ("[-2,2,2]", true)] {
            let dir = std::env::temp_dir().join(format!("tabula-form-board-mirror-{}-{mirrors}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("box.glb");
            std::fs::write(&path, glb_scaled(scale)).unwrap();
            let g = open(&path).unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
            let (fig, notes) = g.figure(&[0]).unwrap();
            assert_eq!(notes.iter().any(|n| n.contains("mirrors")), mirrors, "{notes:?}");
            assert!((volume(&fig) / 6.0 - 8.0).abs() < 1e-9, "{scale}: volume {}", volume(&fig) / 6.0);
        }
    }

    #[test]
    fn the_geometry_gathered_has_a_ceiling() {
        let dir = std::env::temp_dir().join(format!("tabula-form-board-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two.glb");
        std::fs::write(&path, glb()).unwrap();
        let mut g = open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(g.figure(&[0, 1]).is_ok());
        g.max_vertices = 10;
        let e = g.figure(&[0, 1]).err().expect("refused");
        assert!(e.contains("\"code\":\"too_much_geometry\"") && e.contains("\"vertices\":11"), "{e}");
        g.max_vertices = 11;
        g.max_triangles = 12;
        assert!(g.figure(&[0, 1]).err().expect("refused").contains("\"triangles\":13"));
        assert!(g.figure(&[0]).is_ok());
    }

    #[test]
    fn a_glb_lists_its_meshes_and_gives_the_one_asked_for_in_its_place() {
        let dir = std::env::temp_dir().join(format!("tabula-form-board-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two.glb");
        std::fs::write(&path, glb()).unwrap();
        let g = open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(g.instances.len(), 2);
        assert_eq!((g.instances[0].mesh_name.as_str(), g.instances[0].node_name.as_str()), ("boxA", "big"));
        assert_eq!((g.instances[0].triangles, g.instances[0].vertices), (12, 8));
        assert_eq!((g.instances[1].triangles, g.instances[1].vertices), (1, 3));
        assert!(g.instances[0].line(0).contains("12 triangles"));
        // By default the one with the most triangles; else by number or by name.
        assert_eq!(g.pick(&[]).unwrap(), [0]);
        assert_eq!(g.pick(&["tri".to_owned()]).unwrap(), [1]);
        assert_eq!(g.pick(&["#1".to_owned(), "BIG".to_owned()]).unwrap(), [1, 0]);
        assert!(g.pick(&["nothing".to_owned()]).is_err());
        let (fig, notes) = g.figure(&[0]).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(fig.tris.len(), 12);
        let (lo, hi) = fig.bounds().unwrap();
        assert_eq!((lo, hi), ([0.0, 1.0, 2.0], [2.0, 3.0, 4.0]));
        let (both, _) = g.figure(&[0, 1]).unwrap();
        assert_eq!((both.tris.len(), both.positions.len()), (13, 11));
    }
}
