//! An independent structural check of exported GLBs (it reads the bytes itself rather than
//! through our importer, so the exporter isn't only judged by its own reader): container and
//! padding, views inside the buffer, accessor alignment and bounds, POSITION / time min-max,
//! attribute targets and counts, unit normals and rotations, weights summing to one with no
//! repeated weighted joint, index ranges and targets, affine inverse binds, joints in the scene
//! under the skin's skeleton, unique animation channels, increasing times, output counts.
//! Ported from the glTF lane review's Python checker.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use specula_anim::{AnimSet, Skeleton};
use specula_core::Json;
use specula_gltf::{export_glb, ExportInput};
use specula_model::{build, BuildParams, Style};

struct Glb {
    doc: Json,
    bin: Vec<u8>,
}

fn u(v: Option<&Json>) -> usize {
    v.and_then(Json::as_u64).unwrap_or(0) as usize
}

fn arr<'a>(v: &'a Json, k: &str) -> &'a [Json] {
    v.get(k).and_then(Json::as_array).unwrap_or(&[])
}

fn ctype(c: usize) -> (usize, bool) {
    match c {
        5120 | 5121 => (1, c == 5120),
        5122 | 5123 => (2, c == 5122),
        5125 | 5126 => (4, false),
        _ => (0, false),
    }
}

fn dims(t: &str) -> usize {
    match t {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        _ => 0,
    }
}

/// Elements of accessor `ai` as f64 (no normalization: raw component values).
fn read(g: &Glb, ai: usize, errs: &mut Vec<String>) -> Vec<Vec<f64>> {
    let a = &arr(&g.doc, "accessors")[ai];
    let c = u(a.get("componentType"));
    let (cs, _) = ctype(c);
    let n = dims(a.get("type").and_then(Json::as_str).unwrap_or(""));
    let v = &arr(&g.doc, "bufferViews")[u(a.get("bufferView"))];
    let off = u(v.get("byteOffset")) + u(a.get("byteOffset"));
    if cs == 0 || !off.is_multiple_of(cs) {
        errs.push(format!("accessor {ai} misaligned"));
        return Vec::new();
    }
    let elem = n * cs;
    let stride = v.get("byteStride").map_or(elem, |s| u(Some(s)));
    let count = u(a.get("count"));
    if u(a.get("byteOffset")) + stride * (count - 1) + elem > u(v.get("byteLength")) {
        errs.push(format!("accessor {ai} overruns its view"));
        return Vec::new();
    }
    (0..count)
        .map(|k| {
            (0..n)
                .map(|j| {
                    let p = off + k * stride + j * cs;
                    let b = &g.bin[p..p + cs];
                    match c {
                        5120 => b[0] as i8 as f64,
                        5121 => b[0] as f64,
                        5122 => i16::from_le_bytes([b[0], b[1]]) as f64,
                        5123 => u16::from_le_bytes([b[0], b[1]]) as f64,
                        5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                        _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                    }
                })
                .collect()
        })
        .collect()
}

fn minmax(g: &Glb, ai: usize, errs: &mut Vec<String>) {
    let a = &arr(&g.doc, "accessors")[ai];
    let (Some(lo), Some(hi)) = (a.get("min").and_then(Json::as_array), a.get("max").and_then(Json::as_array)) else {
        errs.push(format!("accessor {ai} lacks min/max"));
        return;
    };
    let vals = read(g, ai, errs);
    for c in 0..lo.len() {
        let l = vals.iter().map(|v| v[c]).fold(f64::MAX, f64::min);
        let h = vals.iter().map(|v| v[c]).fold(f64::MIN, f64::max);
        if lo[c].as_f64().map(|x| x as f32 as f64) != Some(l) || hi[c].as_f64().map(|x| x as f32 as f64) != Some(h) {
            errs.push(format!("accessor {ai} min/max mismatch"));
        }
    }
}

fn unit_bad(v: &[f64], tol: f64) -> bool {
    (v.iter().map(|x| x * x).sum::<f64>().sqrt() - 1.0).abs() > tol
}

fn check(bytes: &[u8]) -> Vec<String> {
    let mut errs = Vec::new();
    let le = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
    if le(0) != 0x4654_6C67 || le(4) != 2 || le(8) != bytes.len() {
        errs.push("header".into());
    }
    let (jl, jt) = (le(12), le(16));
    if jt != 0x4E4F_534A || jl % 4 != 0 {
        errs.push("JSON chunk type/length".into());
    }
    let doc = Json::parse(std::str::from_utf8(&bytes[20..20 + jl]).unwrap().trim_end_matches(' ')).unwrap();
    let p = 20 + jl;
    let mut bin = Vec::new();
    if p < bytes.len() {
        let (bl, bt) = (le(p), le(p + 4));
        if bt != 0x004E_4942 || bl % 4 != 0 || p + 8 + bl != bytes.len() {
            errs.push("BIN chunk".into());
        }
        bin = bytes[p + 8..p + 8 + bl].to_vec();
    }
    let b0 = &arr(&doc, "buffers")[0];
    let blen = u(b0.get("byteLength"));
    if b0.get("uri").is_some() || !(blen <= bin.len() && bin.len() < blen + 4) || bin[blen..].iter().any(|&b| b != 0) {
        errs.push("buffer 0 vs BIN chunk".into());
    }
    for v in arr(&doc, "bufferViews") {
        if u(v.get("byteLength")) < 1 || u(v.get("byteOffset")) + u(v.get("byteLength")) > blen {
            errs.push("view empty or past the buffer".into());
        }
    }
    let g = Glb { doc, bin };
    let accs = arr(&g.doc, "accessors");
    let views = arr(&g.doc, "bufferViews");
    let mut users: BTreeMap<usize, usize> = BTreeMap::new();
    for a in accs {
        if u(a.get("count")) < 1 {
            errs.push("accessor count 0".into());
        }
        *users.entry(u(a.get("bufferView"))).or_default() += 1;
    }
    let nodes = arr(&g.doc, "nodes");
    let mut parent = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        for c in arr(n, "children") {
            if parent.insert(u(Some(c)), i).is_some() {
                errs.push("node with two parents".into());
            }
        }
        if let Some(r) = n.get("rotation").and_then(Json::as_array) {
            if unit_bad(&r.iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>(), 5e-6) {
                errs.push(format!("node {i} rotation not unit"));
            }
        }
    }
    let scene = &arr(&g.doc, "scenes")[u(g.doc.get("scene"))];
    let mut in_scene = BTreeSet::new();
    let mut st: Vec<usize> = arr(scene, "nodes").iter().map(|x| u(Some(x))).collect();
    if st.iter().any(|r| parent.contains_key(r)) {
        errs.push("scene root has a parent".into());
    }
    while let Some(x) = st.pop() {
        in_scene.insert(x);
        st.extend(arr(&nodes[x], "children").iter().map(|c| u(Some(c))));
    }
    let skins = arr(&g.doc, "skins");
    for m in arr(&g.doc, "meshes") {
        for pr in arr(m, "primitives") {
            let at = pr.get("attributes").and_then(Json::as_object).unwrap();
            let attr = |k: &str| at.iter().find(|(n, _)| n == k).map(|(_, v)| u(Some(v)));
            let counts: BTreeSet<usize> = at.iter().map(|(_, v)| u(accs[u(Some(v))].get("count"))).collect();
            if counts.len() != 1 {
                errs.push("attribute counts differ".into());
            }
            let pos = attr("POSITION").unwrap();
            let nv = u(accs[pos].get("count"));
            minmax(&g, pos, &mut errs);
            for (k, v) in at {
                let ai = u(Some(v));
                let view = &views[u(accs[ai].get("bufferView"))];
                if !matches!(view.get("target").map(|t| u(Some(t))), None | Some(34962)) {
                    errs.push(format!("{k} view target"));
                }
                if !(u(view.get("byteOffset")) + u(accs[ai].get("byteOffset"))).is_multiple_of(4) {
                    errs.push(format!("{k} not 4-byte aligned"));
                }
                if users[&u(accs[ai].get("bufferView"))] > 1 && view.get("byteStride").is_none() {
                    errs.push("shared attribute view without byteStride".into());
                }
            }
            let bad = read(&g, attr("NORMAL").unwrap(), &mut errs).iter().filter(|n| unit_bad(n, 4e-4)).count();
            if bad > 0 {
                errs.push(format!("{bad} non-unit normals"));
            }
            if let Some(c) = attr("COLOR_0") {
                if read(&g, c, &mut errs).iter().flatten().any(|x| !(0.0..=1.0).contains(x)) {
                    errs.push("colour out of 0..1".into());
                }
            }
            if let (Some(wa), Some(ja)) = (attr("WEIGHTS_0"), attr("JOINTS_0")) {
                let nj = arr(&skins[0], "joints").len();
                for (w, j) in read(&g, wa, &mut errs).iter().zip(read(&g, ja, &mut errs)) {
                    let used: Vec<u64> = j.iter().zip(w).filter(|(_, w)| **w > 0.0).map(|(j, _)| *j as u64).collect();
                    if w.iter().sum::<f64>() != 255.0 || used.iter().collect::<BTreeSet<_>>().len() != used.len() || j.iter().any(|&x| x as usize >= nj) {
                        errs.push("bad skin weights or joints".into());
                    }
                }
            }
            let ia = u(pr.get("indices"));
            if views[u(accs[ia].get("bufferView"))].get("target").map(|t| u(Some(t))) != Some(34963) {
                errs.push("index view target".into());
            }
            let idx = read(&g, ia, &mut errs);
            if idx.iter().any(|x| x[0] as usize >= nv) || !idx.len().is_multiple_of(3) || (u(accs[ia].get("componentType")) == 5123 && idx.iter().any(|x| x[0] == 65535.0)) {
                errs.push("bad indices".into());
            }
        }
    }
    for s in skins {
        let joints: Vec<usize> = arr(s, "joints").iter().map(|j| u(Some(j))).collect();
        let ibm = read(&g, u(s.get("inverseBindMatrices")), &mut errs);
        if ibm.len() != joints.len() || ibm.iter().any(|m| (m[3], m[7], m[11], m[15]) != (0.0, 0.0, 0.0, 1.0)) {
            errs.push("inverse bind matrices".into());
        }
        let sk = s.get("skeleton").map(|x| u(Some(x)));
        for &j in &joints {
            if !in_scene.contains(&j) {
                errs.push("joint not in the scene".into());
            }
            if let Some(sk) = sk {
                let mut x = j;
                while x != sk {
                    match parent.get(&x) {
                        Some(&p) => x = p,
                        None => break,
                    }
                }
                if x != sk {
                    errs.push("skeleton is not a common root".into());
                }
            }
        }
    }
    for an in arr(&g.doc, "animations") {
        let mut seen = BTreeSet::new();
        for c in arr(an, "channels") {
            let t = c.get("target").unwrap();
            let path = t.get("path").and_then(Json::as_str).unwrap();
            if !seen.insert((u(t.get("node")), path.to_string())) {
                errs.push("duplicate channel".into());
            }
            let s = &arr(an, "samplers")[u(c.get("sampler"))];
            let input = u(s.get("input"));
            minmax(&g, input, &mut errs);
            let times: Vec<f64> = read(&g, input, &mut errs).iter().map(|v| v[0]).collect();
            if times[0] < 0.0 || times.windows(2).any(|w| w[1] <= w[0]) {
                errs.push("key times".into());
            }
            let out = read(&g, u(s.get("output")), &mut errs);
            let cubic = s.get("interpolation").and_then(Json::as_str) == Some("CUBICSPLINE");
            if out.len() != times.len() * if cubic { 3 } else { 1 } {
                errs.push("output count".into());
            }
            if path == "rotation" {
                let vals: Vec<&Vec<f64>> = if cubic { out.iter().skip(1).step_by(3).collect() } else { out.iter().collect() };
                if vals.iter().any(|v| unit_bad(v, 5e-6)) {
                    errs.push("rotation output not unit".into());
                }
            }
            if out.iter().flatten().any(|x| !x.is_finite()) {
                errs.push("non-finite output".into());
            }
        }
    }
    errs.sort();
    errs.dedup();
    errs
}

#[test]
fn every_sepulcra_export_is_structurally_valid() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets");
    let style = Style::parse(&std::fs::read_to_string(root.join("style.json")).unwrap()).unwrap();
    let mut lib = BTreeMap::new();
    for e in std::fs::read_dir(root.join("recipes")).unwrap() {
        let p = e.unwrap().path();
        lib.insert(p.file_stem().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(&p).unwrap());
    }
    let mut checked = 0;
    for (name, text) in &lib {
        if text.contains("\"texgraph\"") {
            continue; // a texture graph that recipes use, not a recipe
        }
        let model = build(text, &BuildParams { library: Some(&lib), ..BuildParams::new(&style) }).unwrap();
        let set = model.rig.as_ref().and_then(|r| std::fs::read_to_string(root.join(format!("anims/{name}.json"))).ok().map(|a| AnimSet::load(&a, Skeleton::from_rig(r).unwrap()).unwrap()));
        let clips: Vec<_> = set.as_ref().map(|s| s.clips().map(|(_, c)| c.clone()).collect()).unwrap_or_default();
        for lod in 0..model.lods.len() {
            let glb = export_glb(&ExportInput { model: &model, lod, skeleton: set.as_ref().map(|s| &s.skeleton), clips: &clips }).unwrap();
            let errs = check(&glb);
            assert!(errs.is_empty(), "{name} lod {lod}: {errs:?}");
            checked += 1;
        }
    }
    assert!(checked >= 15);
}

fn sepulcra_library() -> (Style, BTreeMap<String, String>) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets");
    let style = Style::parse(&std::fs::read_to_string(root.join("style.json")).unwrap()).unwrap();
    let mut lib = BTreeMap::new();
    for e in std::fs::read_dir(root.join("recipes")).unwrap() {
        let p = e.unwrap().path();
        lib.insert(p.file_stem().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(&p).unwrap());
    }
    (style, lib)
}

fn sepulcra(name: &str) -> specula_model::Model {
    let (style, lib) = sepulcra_library();
    build(&lib[name], &BuildParams { library: Some(&lib), ..BuildParams::new(&style) }).unwrap()
}

/// The file's JSON, checked first by the structural checker.
fn doc_of(model: &specula_model::Model) -> Json {
    let glb = export_glb(&ExportInput::new(model)).unwrap();
    let errs = check(&glb);
    assert!(errs.is_empty(), "{errs:?}");
    let jl = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    Json::parse(std::str::from_utf8(&glb[20..20 + jl]).unwrap().trim_end()).unwrap()
}

fn material<'a>(doc: &'a Json, name: &str) -> &'a Json {
    arr(doc, "materials").iter().find(|m| m.get("name").and_then(Json::as_str) == Some(name)).unwrap_or_else(|| panic!("no material {name}"))
}

/// What a material and a primitive say about textures and wind weights, which a round trip
/// can't see (the importer reads either form back the same). Mutation testing of the export
/// lane found every one of these lines unchecked:
/// - a cut-out set is `MASK` at its cutoff, and an opaque set says no alpha mode at all;
/// - `_WIND` is there only when some vertex has a weight other than 1;
/// - a set's emissive image is written only when a preset drawn with that set emits, and only
///   the materials that emit name it.
#[test]
fn materials_and_primitives_say_what_their_textures_and_weights_are() {
    // The grass: one baked cut-out set.
    let grass = sepulcra("grass_patch");
    let (key, set) = grass.extras.textures.first().cloned().expect("grass_patch is drawn with a baked texture set");
    assert!(set.alpha_cutoff > 0.0, "the grass set is a cut-out");
    let doc = doc_of(&grass);
    let m = material(&doc, &key);
    assert_eq!(m.get("alphaMode").and_then(Json::as_str), Some("MASK"));
    assert!((m.get("alphaCutoff").and_then(Json::as_f64).unwrap() - set.alpha_cutoff as f64).abs() < 1e-6);
    // The same set, opaque: no alpha mode (glTF's default is OPAQUE), and no cutoff.
    let mut opaque = grass.clone();
    let mut solid = (*set).clone();
    solid.alpha_cutoff = 0.0;
    opaque.extras.textures[0].1 = std::sync::Arc::new(solid);
    let doc = doc_of(&opaque);
    let m = material(&doc, &key);
    assert!(m.get("alphaMode").is_none() && m.get("alphaCutoff").is_none(), "{m}");

    // Wind weights: their own attribute, only when a vertex has one.
    let wind_of = |doc: &Json| arr(doc, "meshes")[0].get("primitives").and_then(Json::as_array).unwrap().iter().map(|p| p.get("attributes").and_then(|a| a.get("_WIND")).map(|a| u(Some(a)))).collect::<Vec<_>>();
    let mut still = sepulcra("tombstone");
    for c in &mut still.lods[0].colors {
        c[3] = 255;
    }
    assert!(wind_of(&doc_of(&still)).iter().all(Option::is_none), "no vertex has a weight: no _WIND");
    let mut swaying = still.clone();
    swaying.lods[0].colors[0][3] = 51;
    let doc = doc_of(&swaying);
    let wind = wind_of(&doc);
    assert!(wind.iter().all(Option::is_some), "one weight is enough: {wind:?}");
    let acc = &arr(&doc, "accessors")[wind[0].unwrap()];
    assert_eq!((acc.get("type").and_then(Json::as_str), u(acc.get("count"))), (Some("SCALAR"), swaying.lods[0].colors.len()));

    // Emission. Two materials of one model, each drawn with a set of its own that has an
    // emissive image; only the first material's preset emits.
    let (style, lib) = sepulcra_library();
    let mut two = lib.keys().filter(|n| !lib[*n].contains("\"texgraph\"")).map(|n| build(&lib[n], &BuildParams { library: Some(&lib), ..BuildParams::new(&style) }).unwrap()).find(|m| m.extras.textures.is_empty() && m.rig.is_none() && m.lods[0].parts.iter().map(|p| &p.material).collect::<BTreeSet<_>>().len() >= 2).expect("a Sepulcra model with two materials and no textures");
    let names: Vec<String> = two.lods[0].parts.iter().map(|p| p.material.clone()).collect::<BTreeSet<_>>().into_iter().take(2).collect();
    let (glowing, dull) = (names[0].clone(), names[1].clone());
    let baked = |name: &str, hash: u64| {
        let mut t = (*set).clone();
        (t.name, t.hash, t.alpha_cutoff) = (name.to_owned(), hash, 0.0);
        t.emissive = Some(vec![200; t.base_color.len()]);
        std::sync::Arc::new(t)
    };
    let emit = |m: &mut specula_model::Model, name: &str, e: f32| m.materials.iter_mut().find(|(n, _)| n == name).unwrap().1.emissive = e;
    let per_set = 2 + usize::from(set.normal.is_some());
    two.extras.textures = vec![(glowing.clone(), baked("ember", 11)), (dull.clone(), baked("ash", 22))];
    emit(&mut two, &glowing, 2.0);
    emit(&mut two, &dull, 0.0);
    let doc = doc_of(&two);
    let image_names: Vec<&str> = arr(&doc, "images").iter().filter_map(|i| i.get("name").and_then(Json::as_str)).collect();
    assert!(material(&doc, &glowing).get("emissiveTexture").is_some() && material(&doc, &dull).get("emissiveTexture").is_none(), "{doc}");
    assert!(image_names.contains(&"ember_emissive") && !image_names.contains(&"ash_emissive"), "{image_names:?}");
    assert_eq!(image_names.len(), 2 * per_set + 1, "{image_names:?}");
    // Neither emits: no emissive image at all.
    emit(&mut two, &glowing, 0.0);
    let doc = doc_of(&two);
    assert_eq!(arr(&doc, "images").len(), 2 * per_set);
    assert!(material(&doc, &glowing).get("emissiveTexture").is_none());
    // Both drawn with ONE set, and one emits: the image is written once, and only the
    // material that emits names it.
    two.extras.textures = vec![(glowing.clone(), baked("ember", 11)), (dull.clone(), baked("ember", 11))];
    emit(&mut two, &glowing, 2.0);
    let doc = doc_of(&two);
    assert_eq!(arr(&doc, "images").len(), per_set + 1);
    assert!(material(&doc, &glowing).get("emissiveTexture").is_some() && material(&doc, &dull).get("emissiveTexture").is_none(), "{doc}");
}

/// The checker itself catches broken files.
#[test]
fn the_checker_finds_defects() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets");
    let style = Style::parse(&std::fs::read_to_string(root.join("style.json")).unwrap()).unwrap();
    let text = std::fs::read_to_string(root.join("recipes/tombstone.json")).unwrap();
    let model = build(&text, &BuildParams::new(&style)).unwrap();
    let glb = export_glb(&ExportInput::new(&model)).unwrap();
    assert!(check(&glb).is_empty());
    let jl = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let mut doc = Json::parse(std::str::from_utf8(&glb[20..20 + jl]).unwrap().trim_end()).unwrap();
    let Json::Obj(pairs) = &mut doc else { unreachable!() };
    let Json::Arr(accs) = &mut pairs.iter_mut().find(|(k, _)| k == "accessors").unwrap().1 else { unreachable!() };
    let n = accs[1].get("count").and_then(Json::as_u64).unwrap();
    accs[1].set("count", Json::from(n + 1)); // NORMAL now overruns its view
    let mut text = doc.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut out = glb[..12].to_vec();
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&glb[16..20]);
    out.extend_from_slice(&text);
    out.extend_from_slice(&glb[20 + jl..]);
    let total = out.len() as u32;
    out[8..12].copy_from_slice(&total.to_le_bytes());
    let errs = check(&out);
    assert!(errs.contains(&"accessor 1 overruns its view".to_string()) && errs.contains(&"attribute counts differ".to_string()), "{errs:?}");
}

#[test]
fn hand_measurements_are_not_attachments_unless_declared() {
    let mut model = sepulcra("dread_cavalier");
    let stations = ["hand_l.lateral.index_1", "hand_r.volar.pinky_3", "hand_l.dorsal.thumb_2", "hand_r.mcp_pad.ring"];
    let has_node = |doc: &Json, name: &str| {
        arr(doc, "nodes").iter().any(|n| n.get("name").and_then(Json::as_str) == Some(name))
    };
    let doc = doc_of(&model);
    for station in stations {
        assert!(model.extras.landmarks.iter().any(|l| l.name == station));
        assert!(!has_node(&doc, station), "{station} is a measurement, not a socket");
    }
    let index = model.extras.landmarks.iter().position(|l| l.name == stations[0]).unwrap();
    model.extras.declared_sockets.push(index);
    assert!(has_node(&doc_of(&model), stations[0]), "explicit sockets must survive");
}

/// Recipe landmarks/sockets (`hilt.grip`, `blade.tip`, `saddle.seat`, `AP_*`, etc.) are exported
/// as glTF socket nodes and imported back by `GlbCodec` as `AssetIR::sockets`.
#[test]
fn exported_recipe_landmarks_roundtrip_into_asset_ir_sockets() {
    use specula_asset_ir::{AssetImporter, ImportOptions};
    use specula_gltf::GlbCodec;

    // 1. Unrigged weapon with prop sockets (`hilt.grip`, `blade.tip`).
    let blade = sepulcra("ossuary_runeblade");
    assert!(blade.extras.landmarks.len() >= 2, "runeblade should declare sockets");
    let blade_glb = export_glb(&ExportInput::new(&blade)).unwrap();
    assert!(check(&blade_glb).is_empty());
    let blade_ir = GlbCodec
        .import(&blade_glb, &BTreeMap::new(), &ImportOptions::default())
        .expect("import runeblade GLB")
        .asset;
    assert_eq!(
        blade_ir.sockets.len(),
        blade.extras.landmarks.len(),
        "unrigged socket_count must match model landmarks"
    );
    let blade_names: BTreeSet<&str> = blade_ir.sockets.iter().map(|s| s.name.as_str()).collect();
    assert!(blade_names.contains("hilt.grip") && blade_names.contains("blade.tip"), "{blade_names:?}");

    // 2. Rigged mount with bone-parented attachment sockets (`saddle.seat`, `bridle.rein_l`, etc.)
    //    exports attachment sockets while omitting interior anatomical inspection landmarks (`bone.*`, `mouth.*`).
    let steed = sepulcra("dread_steed");
    assert!(!steed.extras.landmarks.is_empty());
    let steed_glb = export_glb(&ExportInput::new(&steed)).unwrap();
    assert!(check(&steed_glb).is_empty());
    let steed_ir = GlbCodec
        .import(&steed_glb, &BTreeMap::new(), &ImportOptions::default())
        .expect("import dread_steed GLB")
        .asset;
    assert_eq!(
        steed_ir.sockets.len(),
        8,
        "dread_steed should export its 8 equestrian attachment sockets (4 saddle + 4 bridle)"
    );
    let seat = steed_ir
        .sockets
        .iter()
        .find(|s| s.name == "saddle.seat")
        .expect("saddle.seat socket imported");
    assert!(seat.parent_joint.is_some(), "bone-bound landmark must preserve parent_joint");
    assert!(
        !steed_ir.sockets.iter().any(|s| s.name.starts_with("bone.") || s.name.starts_with("mouth.")),
        "interior anatomical inspection landmarks must not be exported as attachment sockets"
    );
}
