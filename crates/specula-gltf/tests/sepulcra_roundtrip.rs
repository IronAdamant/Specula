//! Every Sepulcra recipe asset (stones at every tier, enemies with their rigs and clips) goes
//! through export → import and comes back equal: identical mesh buffers (content hash), the same
//! material presets, the same bone hierarchy, and the same sampled poses and skinned vertices
//! for every clip.

use std::collections::BTreeMap;
use std::path::PathBuf;

use specula_anim::blend::{self, Base};
use specula_anim::math::Affine;
use specula_anim::{skin_mesh, AnimSet, Skeleton};
use specula_gltf::{export_glb, export_gltf, import_bytes, import_file, ExportInput, Import, ImportOptions};
use specula_model::{build, BuildParams, Model, Style};

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra/assets")
}

fn library() -> (Style, BTreeMap<String, String>) {
    let style = Style::parse(&std::fs::read_to_string(assets().join("style.json")).unwrap()).unwrap();
    let mut lib = BTreeMap::new();
    for e in std::fs::read_dir(assets().join("recipes")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            lib.insert(p.file_stem().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(&p).unwrap());
        }
    }
    (style, lib)
}

/// Every recipe; those with a `tier` parameter at tiers 1..=3.
fn all_models() -> Vec<(String, Model)> {
    let (style, lib) = library();
    let mut out = Vec::new();
    for (name, text) in &lib {
        if text.contains("\"texgraph\"") {
            continue; // a texture graph that recipes use, not a recipe
        }
        let tiered = text.contains("\"tier\"");
        for tier in if tiered { vec![Some(1.0), Some(2.0), Some(3.0)] } else { vec![None] } {
            let vals: Vec<(&str, f64)> = tier.map(|t| vec![("tier", t)]).unwrap_or_default();
            let m = build(text, &BuildParams { values: &vals, library: Some(&lib), ..BuildParams::new(&style) }).unwrap_or_else(|e| panic!("{name}: {e}"));
            out.push((format!("{name}{}", tier.map_or(String::new(), |t| format!(" tier {t}"))), m));
        }
    }
    out
}

fn anim_set(name: &str, model: &Model) -> Option<AnimSet> {
    let text = std::fs::read_to_string(assets().join(format!("anims/{name}.json"))).ok()?;
    let skel = Skeleton::from_rig(model.rig.as_ref()?).unwrap();
    Some(AnimSet::load(&text, skel).unwrap())
}

fn close(a: &Affine, b: &Affine, tol: f32) -> bool {
    (0..3).all(|c| (0..3).all(|k| (a.cols[c][k] - b.cols[c][k]).abs() <= tol) && (a.t[c] - b.t[c]).abs() <= tol)
}

fn pose(set: &AnimSet, name: &str, t: f32) -> Vec<Affine> {
    let id = set.id(name).unwrap();
    let mut p = set.skeleton.rest_pose();
    blend::sample(&set.skeleton, set.clip(id), set.track_bones(id), t, Base::Rest, &mut p);
    let mut m = Vec::new();
    set.skeleton.model_space(&p, &mut m);
    m
}

/// The first difference between two meshes, for failure messages.
fn diff(a: &specula_model::MeshData, b: &specula_model::MeshData) -> String {
    fn first<T: PartialEq + std::fmt::Debug>(name: &str, x: &[T], y: &[T]) -> Option<String> {
        if x.len() != y.len() {
            return Some(format!("{name}: {} vs {} entries", x.len(), y.len()));
        }
        x.iter().zip(y).position(|(p, q)| p != q).map(|i| format!("{name}[{i}]: {:?} vs {:?}", x[i], y[i]))
    }
    first("positions", &a.positions, &b.positions)
        .or_else(|| first("normals", &a.normals, &b.normals))
        .or_else(|| first("colors", &a.colors, &b.colors))
        .or_else(|| first("indices", &a.indices, &b.indices))
        .or_else(|| first("parts", &a.parts, &b.parts))
        .or_else(|| first("joints", &a.joints, &b.joints))
        .or_else(|| first("weights", &a.weights, &b.weights))
        .or_else(|| first("uvs", &a.uvs, &b.uvs))
        .or_else(|| first("tangents", &a.tangents, &b.tangents))
        .unwrap_or_else(|| {
            let pos_bits = a.positions.iter().zip(&b.positions).position(|(p, q)| p.map(f32::to_bits) != q.map(f32::to_bits));
            let nrm_bits = a.normals.iter().zip(&b.normals).position(|(p, q)| p.map(f32::to_bits) != q.map(f32::to_bits));
            let uv_bits = a.uvs.iter().zip(&b.uvs).position(|(p, q)| p.map(f32::to_bits) != q.map(f32::to_bits));
            format!("no value difference (bit diffs: pos={pos_bits:?}, nrm={nrm_bits:?}, uv={uv_bits:?})")
        })
}

/// The mesh of `lod` as the file carries it: the vertices of parts drawn from a baked texture
/// set white, everything else as built.
fn carried(model: &Model, lod: usize) -> specula_model::MeshData {
    let mut mesh = model.lods[lod].clone();
    let textured: Vec<_> = mesh.parts.iter().filter(|p| model.extras.textures.iter().any(|(key, _)| key == &p.material)).cloned().collect();
    for p in &textured {
        for i in p.first_index..p.first_index + p.index_count {
            let v = mesh.indices[i as usize] as usize;
            mesh.colors[v] = [255, 255, 255, mesh.colors[v][3]];
        }
    }
    mesh
}

fn check(label: &str, model: &Model, set: Option<&AnimSet>, imp: &Import) {
    assert!(imp.warnings.is_empty(), "{label}: warnings {:?}", imp.warnings);
    // What the file carries of a part drawn from a baked texture set: white vertices (the
    // engine draws such a part from the texture alone, and glTF would multiply the colour in;
    // the wind's weight, the colour's alpha here, travels in its own attribute and comes back).
    let expected = carried(model, 0);
    let (a, b) = (&expected, &imp.model.lods[0]);
    assert_eq!(a.content_hash(), b.content_hash(), "{label}: mesh differs: {}", diff(a, b));
    // The baked sets themselves are in the file, pixel for pixel, on the materials that use them.
    for (key, set) in &model.extras.textures {
        if !model.lods[0].parts.iter().any(|p| &p.material == key) {
            continue;
        }
        let m = imp.materials.iter().find(|m| &m.name == key).unwrap_or_else(|| panic!("{label}: material {key} is in the file"));
        let image_of = |t: Option<specula_gltf::TextureRef>| t.and_then(|t| imp.textures.get(t.texture)).and_then(|t| t.image).and_then(|i| imp.images.get(i));
        let base = image_of(m.base_color_texture).unwrap_or_else(|| panic!("{label}: {key} has its base colour texture"));
        assert_eq!((base.width, base.height), (set.size, set.size), "{label}: {key}");
        assert!(base.rgba == set.base_color, "{label}: {key}: the base colour image is the baked one, pixel for pixel");
        let mr = image_of(m.metallic_roughness_texture).unwrap_or_else(|| panic!("{label}: {key} has its metallic-roughness texture"));
        assert!(mr.rgba == set.metallic_roughness, "{label}: {key}: metallic-roughness");
        assert_eq!(image_of(m.normal_texture).map(|i| i.rgba == *set.normal.as_ref().unwrap()), set.normal.as_ref().map(|_| true), "{label}: {key}: normal");
        assert_eq!((m.metallic, m.roughness, m.base_color), (1.0, 1.0, [1.0; 4]), "{label}: {key}: the textures carry the values");
        if set.alpha_cutoff > 0.0 {
            assert_eq!((m.alpha_mode, m.alpha_cutoff), (specula_gltf::AlphaMode::Mask, set.alpha_cutoff), "{label}: {key}: a cut-out");
        }
    }
    if model.extras.textures.is_empty() {
        assert!(imp.images.is_empty(), "{label}: no image without a texture set");
    }
    assert_eq!(model.materials, imp.model.materials, "{label}: material presets");
    assert_eq!(model.wind, imp.model.wind, "{label}: the wind term");
    assert!(imp.materials.iter().all(|m| m.from_specula), "{label}");
    match (&model.rig, &imp.model.rig) {
        (None, None) => {}
        (Some(r0), Some(r1)) => {
            assert_eq!(r0.bones.len(), r1.bones.len(), "{label}: bones");
            for (x, y) in r0.bones.iter().zip(&r1.bones) {
                assert_eq!((&x.name, x.parent, x.tail), (&y.name, y.parent, y.tail), "{label}: bone");
                assert!((0..3).all(|k| (x.head[k] - y.head[k]).abs() < 1e-5), "{label}: head of {}", x.name);
            }
        }
        _ => panic!("{label}: rig presence differs"),
    }
    let Some(set) = set else {
        assert!(imp.clips.is_empty());
        return;
    };
    let iset = imp.anim_set().expect("rigged").unwrap_or_else(|e| panic!("{label}: {e}"));
    // Clips without tracks (neutral additive-layer bases) have nothing to export.
    let exported: Vec<_> = set.clips().filter(|(_, c)| !c.tracks.is_empty()).collect();
    assert_eq!(exported.len(), iset.len(), "{label}: clips");
    let (mut worst_joint, mut worst_vertex) = (0.0f32, 0.0f32);
    for ((_, c0), (_, c1)) in exported.into_iter().zip(iset.clips()) {
        assert_eq!((&c0.name, c0.duration, c0.looping, c0.distance), (&c1.name, c1.duration, c1.looping, c1.distance), "{label}: clip");
        assert_eq!((&c0.events, &c0.curves), (&c1.events, &c1.curves), "{label}/{}: events and curves", c0.name);
        assert_eq!(c0.tracks.len(), c1.tracks.len());
        for (t0, t1) in c0.tracks.iter().zip(&c1.tracks) {
            assert_eq!((&t0.bone, t0.channel, t0.keys.interp, &t0.keys.times), (&t1.bone, t1.channel, t1.keys.interp, &t1.keys.times), "{label}/{}", c0.name);
        }
        let steps = 48;
        for s in 0..=steps {
            let t = c0.duration * s as f32 / steps as f32;
            let (p0, p1) = (pose(set, &c0.name, t), pose(&iset, &c1.name, t));
            for (j, (x, y)) in p0.iter().zip(&p1).enumerate() {
                assert!(close(x, y, 1e-4), "{label}/{} t={t}: bone {} {x:?} vs {y:?}", c0.name, set.skeleton.names[j]);
                worst_joint = worst_joint.max((0..3).map(|q| (x.t[q] - y.t[q]).abs()).fold(0.0, f32::max));
            }
            // End to end: the skinned meshes agree.
            let (mut s0, mut s1) = (Vec::new(), Vec::new());
            set.skeleton.skin_matrices(&p0, &mut s0);
            iset.skeleton.skin_matrices(&p1, &mut s1);
            let (m0, m1) = (skin_mesh(a, &s0), skin_mesh(b, &s1));
            for (v0, v1) in m0.positions.iter().zip(&m1.positions) {
                worst_vertex = worst_vertex.max((0..3).map(|q| (v0[q] - v1[q]).abs()).fold(0.0, f32::max));
            }
        }
    }
    assert!(worst_vertex < 1e-4, "{label}: skinned vertices differ by {worst_vertex} m");
    println!("{label}: {} clips, worst joint {worst_joint:.2e} m, worst skinned vertex {worst_vertex:.2e} m", set.len());
}

#[test]
fn every_sepulcra_asset_round_trips_through_glb() {
    let models = all_models();
    assert!(models.len() >= 20, "{} models", models.len());
    let mut rigged = 0;
    for (label, model) in &models {
        let base = label.split(' ').next().unwrap();
        let set = anim_set(base, model);
        let clips: Vec<_> = set.as_ref().map(|s| s.clips().map(|(_, c)| c.clone()).collect()).unwrap_or_default();
        let input = ExportInput { model, lod: 0, skeleton: set.as_ref().map(|s| &s.skeleton), clips: &clips };
        let glb = export_glb(&input).unwrap_or_else(|e| panic!("{label}: {e}"));
        let imp = import_bytes(&glb, None, &ImportOptions { name: Some(model.name.clone()), ..ImportOptions::default() }).unwrap_or_else(|e| panic!("{label}: {e}"));
        check(label, model, set.as_ref(), &imp);
        rigged += usize::from(set.is_some());
        // Lower LODs export too.
        for lod in 1..model.lods.len() {
            let glb = export_glb(&ExportInput { lod, ..input }).unwrap();
            let imp = import_bytes(&glb, None, &ImportOptions::default()).unwrap();
            assert_eq!(imp.model.lods[0].content_hash(), carried(model, lod).content_hash(), "{label} lod {lod}");
        }
    }
    assert_eq!(rigged, 20, "rigged creatures with anim sets");
}

#[test]
fn gltf_with_external_bin_and_embedded_buffers() {
    let (style, lib) = library();
    let model = build(&lib["shambler"], &BuildParams { library: Some(&lib), ..BuildParams::new(&style) }).unwrap();
    let set = anim_set("shambler", &model).unwrap();
    let clips: Vec<_> = set.clips().map(|(_, c)| c.clone()).collect();
    let input = ExportInput { model: &model, lod: 0, skeleton: Some(&set.skeleton), clips: &clips };
    // External .bin in a folder of its own.
    let dir = std::env::temp_dir().join(format!("specula-gltf-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let (json, bin) = export_gltf(&input, Some("sub/shambler%20data.bin")).unwrap();
    std::fs::write(dir.join("shambler.gltf"), &json).unwrap();
    std::fs::write(dir.join("sub/shambler data.bin"), &bin).unwrap();
    let imp = import_file(&dir.join("shambler.gltf"), &ImportOptions::default()).unwrap();
    assert_eq!(imp.model.name, "shambler");
    check("shambler.gltf", &model, Some(&set), &imp);
    // Without a base folder, external files are refused.
    let e = import_bytes(json.as_bytes(), None, &ImportOptions::default()).unwrap_err();
    assert_eq!(e.code, specula_gltf::GltfErrorCode::Uri, "{e}");
    let _ = std::fs::remove_dir_all(&dir);
    // Embedded data URI.
    let (json, bin) = export_gltf(&input, None).unwrap();
    assert!(bin.is_empty() && json.contains("data:application/octet-stream;base64,"));
    let imp = import_bytes(json.as_bytes(), None, &ImportOptions::default()).unwrap();
    check("shambler embedded", &model, Some(&set), &imp);
}

#[test]
fn import_report_is_bounded() {
    let (style, lib) = library();
    let model = build(&lib["wraith"], &BuildParams { library: Some(&lib), ..BuildParams::new(&style) }).unwrap();
    let glb = export_glb(&ExportInput::new(&model)).unwrap();
    let imp = import_bytes(&glb, None, &ImportOptions::default()).unwrap();
    let r = imp.report();
    assert_eq!(r.get("triangles").and_then(|t| t.as_u64()), Some(model.lods[0].triangle_count() as u64));
    assert_eq!(r.get("bones").and_then(|t| t.as_u64()), Some(model.rig.as_ref().unwrap().len() as u64));
    assert!(r.to_string().len() < 8192);
}
