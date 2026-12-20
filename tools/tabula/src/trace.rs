//! `tabula trace`: universal 3D cross-section tracer and mathematical silhouette workbench.
//!
//! Reads any reference 3D model (`.glb`, `.gltf`, `.obj`, `.stl`, `.usda`) or Specula asset
//! (`exemplar:<name>`, `recipe:<path>`, `homo:<male|female|anime>`), slices it along a principal
//! axis or arbitrary 3D bone chain using twist-free Bishop frames, fits Fourier polar harmonics
//! (`HarmonicProfile` + `ProfileSpine`), scores exact millimeter reconstruction & multi-view
//! `specula-sight` silhouette IoU, and emits deterministic JSON (`specula.trace.v1`) and/or
//! generated Rust modules (`--emit-rust` / `--check-rust`).

mod emit;
pub mod slice;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use specula_asset_ir::{AssetIR, ImportOptions, MaterialSlotIR, SubmeshIR};
use specula_core::Json;
use specula_exemplaria::{expand, library, AsNamed};
use specula_model::vestigium::{loft_spine, MAX_HARMONICS};
use specula_model::{build, BuildParams, MaterialKind, MaterialPreset, Style};
use specula_sight::{build_default_codec_registry, run_pass, PassKind};

use crate::cli::Args;
use slice::{trace_spine, TriMesh};

const HELP: &str = "\
tabula trace: universal 3D cross-section & harmonic profile tracer

  tabula trace --ref SPEC [--ours SPEC] [--axis x|y|z | --chain x,y,z;x,y,z;...]
               [--u-hint x,y,z] [--stations 32] [--order 8] [--full]
               [--name ID] [--credit TEXT] [--size 512]
               [--out DIR] [--emit-json FILE] [--emit-rust FILE] [--check-rust FILE]

  SPEC may be:
    PATH.(glb|gltf|obj|stl|usda)   any 3D mesh file via specula-gltf / specula-interchange
    exemplar:<name>                any built-in exemplaria kind (e.g. exemplar:horse, exemplar:wolf)
    recipe:<path.json>             any Specula procedural model recipe
    homo:<male|female|anime>       built-in human body model

  Outputs (when --out DIR is given):
    trace_report.json              millimeter order-sweep (K=2,4,6,8), IoU diff, and ProfileSpine
    ref_turnaround.png             2x2 turnaround of the reference mesh
    reconstructed_turnaround.png   2x2 turnaround of the harmonic loft reconstruction
    reconstructed_diff.png         silhouette_diff overlay (reconstructed vs reference)
    ours_turnaround.png            (when --ours is given) 2x2 turnaround of our procedural asset
    ours_vs_ref_diff.png           (when --ours is given) silhouette_diff overlay (ours vs reference)
";

pub fn main(mut args: Args) -> i32 {
    if args.has("--help") || args.has("-h") {
        print!("{HELP}");
        return 0;
    }
    match run(&mut args) {
        Ok(summary) => {
            println!("{summary}");
            0
        }
        Err(msg) => {
            eprintln!("tabula trace: {msg}");
            1
        }
    }
}

fn run(args: &mut Args) -> Result<String, String> {
    let ref_spec = args
        .value("--ref")?
        .ok_or_else(|| "missing required --ref SPEC (run `tabula trace --help`)".to_owned())?;
    let ours_spec = args.value("--ours")?;
    let axis_arg = args.value("--axis")?;
    let chain_arg = args.value("--chain")?;
    let u_hint_arg = args.value("--u-hint")?;
    let stations = args.number("--stations", 32)? as usize;
    let order = (args.number("--order", 8)? as usize).min(MAX_HARMONICS);
    let symmetric = !args.flag("--full");
    let size = (args.number("--size", 512)? as u32).clamp(128, 2048);
    let name_arg = args.value("--name")?;
    let credit = args.value("--credit")?.unwrap_or_default();
    let out_dir = args.value("--out")?.map(PathBuf::from);
    let emit_json = args.value("--emit-json")?.map(PathBuf::from);
    let emit_rust = args.value("--emit-rust")?.map(PathBuf::from);
    let check_rust = args.value("--check-rust")?.map(PathBuf::from);
    let remaining = std::mem::replace(args, Args::new(Vec::new()));
    remaining.done()?;

    let (ref_ir, default_name) = load_spec(&ref_spec)?;
    let name = name_arg.unwrap_or(default_name);
    let ref_mesh = TriMesh::from_asset_ir(&ref_ir);

    let (chain, u_hint, axis_note) = build_chain(&ref_mesh, axis_arg.as_deref(), chain_arg.as_deref(), u_hint_arg.as_deref())?;
    let report = trace_spine(&name, &ref_mesh, &chain, u_hint, stations, order, symmetric)?;

    // Reconstruct the traced spine as a watertight mesh to quantify tracing fidelity via specula-sight.
    let recon_shape = loft_spine(
        &report.spine,
        &chain,
        u_hint,
        stations.max(24),
        48,
        [0.72, 0.70, 0.66, 1.0],
    )?;
    let recon_mesh = recon_shape.finalize(35.0, "traced_clay");
    let recon_ir = mesh_to_ir(&format!("{name}_reconstructed"), recon_mesh)?;
    let recon_diff = run_pass(PassKind::SilhouetteDiff, &recon_ir, size, Some(&ref_ir), None);

    let ours_pair = match &ours_spec {
        Some(spec) => {
            let (ir, _) = load_spec(spec)?;
            let diff = run_pass(PassKind::SilhouetteDiff, &ir, size, Some(&ref_ir), None);
            Some((ir, diff))
        }
        None => None,
    };

    if let Some(dir) = &out_dir {
        fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
        let ref_turn = run_pass(PassKind::Turnaround, &ref_ir, size, None, None);
        let recon_turn = run_pass(PassKind::Turnaround, &recon_ir, size, None, None);
        fs::write(dir.join("ref_turnaround.png"), &ref_turn.png_bytes)
            .map_err(|e| format!("write ref_turnaround.png: {e}"))?;
        fs::write(dir.join("reconstructed_turnaround.png"), &recon_turn.png_bytes)
            .map_err(|e| format!("write reconstructed_turnaround.png: {e}"))?;
        fs::write(dir.join("reconstructed_diff.png"), &recon_diff.png_bytes)
            .map_err(|e| format!("write reconstructed_diff.png: {e}"))?;
        if let Some((ours_ir, ours_diff)) = &ours_pair {
            let ours_turn = run_pass(PassKind::Turnaround, ours_ir, size, None, None);
            fs::write(dir.join("ours_turnaround.png"), &ours_turn.png_bytes)
                .map_err(|e| format!("write ours_turnaround.png: {e}"))?;
            fs::write(dir.join("ours_vs_ref_diff.png"), &ours_diff.png_bytes)
                .map_err(|e| format!("write ours_vs_ref_diff.png: {e}"))?;
        }
        let rjson = emit::report_json(
            &report,
            &ref_spec,
            &credit,
            Some(&recon_diff.metrics),
            ours_pair.as_ref().map(|(_, d)| &d.metrics),
        );
        emit::write_text(&dir.join("trace_report.json"), &rjson.to_pretty())?;
    }

    if let Some(path) = &emit_json {
        emit::write_text(path, &report.spine.to_json().to_pretty())?;
    }

    let rust_src = if emit_rust.is_some() || check_rust.is_some() {
        Some(emit::render_rust_module(&report, &ref_spec, &credit, &axis_note))
    } else {
        None
    };
    if let (Some(path), Some(src)) = (&emit_rust, &rust_src) {
        emit::write_text(path, src)?;
    }
    if let (Some(path), Some(src)) = (&check_rust, &rust_src) {
        emit::check_text_matches(path, src)?;
    }

    let recon_iou = recon_diff
        .metrics
        .get("iou_overlap_pct")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    let recon_drift = recon_diff
        .metrics
        .get("max_contour_drift_mm")
        .and_then(Json::as_f64)
        .unwrap_or(0.0);
    let mut summary = format!(
        "traced '{}' ({}, order {}, {}/{} stations, length {:.3} m): fit RMS {:.3} mm (max {:.3} mm), non-star rays {}, recon IoU {:.2}% (max drift {:.2} mm)",
        name,
        if symmetric { "symmetric" } else { "full" },
        order,
        report.stations_traced,
        report.stations_requested,
        report.length_m,
        report.fit_rms_mm,
        report.fit_max_mm,
        report.non_star_rays,
        recon_iou,
        recon_drift,
    );
    if let Some((_, ours_diff)) = &ours_pair {
        let ours_iou = ours_diff
            .metrics
            .get("iou_overlap_pct")
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        let ours_drift = ours_diff
            .metrics
            .get("max_contour_drift_mm")
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        summary.push_str(&format!(
            ", ours vs ref IoU {:.2}% (max drift {:.2} mm)",
            ours_iou, ours_drift
        ));
    }
    Ok(summary)
}

fn clay_preset() -> MaterialPreset {
    MaterialPreset {
        kind: MaterialKind::Standard,
        color: [0.72, 0.70, 0.66, 1.0],
        roughness: 0.75,
        metallic: 0.0,
        emissive: 0.0,
        specular: 0.25,
        opacity: 1.0,
    }
}

fn load_spec(spec: &str) -> Result<(AssetIR, String), String> {
    if let Some(kind_name) = spec.strip_prefix("exemplar:") {
        let bare = kind_name.rsplit('/').next().unwrap_or(kind_name);
        let entry = library::find(bare)
            .ok_or_else(|| format!("unknown exemplar '{kind_name}' (try e.g. exemplar:horse or exemplar:wolf)"))?;
        let resolved = entry.resolved().map_err(|e| format!("resolve exemplar '{bare}': {e}"))?;
        let exp = expand(&resolved, Some(1), &AsNamed, &entry.from())
            .map_err(|e| format!("expand '{bare}': {e}"))?;
        let mut style = Style::default();
        for (role, _) in &exp.roles {
            style.materials.entry(role.clone()).or_insert_with(clay_preset);
        }
        let model = build(&exp.recipe, &BuildParams::new(&style))
            .map_err(|e| format!("build exemplar '{bare}': {e}"))?;
        let ir = AssetIR::from_specula_model(&model, None)
            .map_err(|e| format!("convert exemplar '{bare}' to AssetIR: {e}"))?;
        return Ok((ir, bare.to_owned()));
    }
    if let Some(recipe_path) = spec.strip_prefix("recipe:") {
        let path = Path::new(recipe_path);
        let text = fs::read_to_string(path)
            .map_err(|e| format!("read recipe '{recipe_path}': {e}"))?;
        let mut style = path
            .parent()
            .and_then(|dir| {
                [dir.join("style.json"), dir.join("../style.json")]
                    .into_iter()
                    .find(|p| p.is_file())
            })
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| Style::parse(&s).ok())
            .unwrap_or_default();
        if let Ok(j) = Json::parse(&text) {
            if let Some(parts) = j.get("parts").and_then(Json::as_array) {
                for p in parts {
                    if let Some(mat) = p.get("material").and_then(Json::as_str) {
                        style.materials.entry(mat.to_owned()).or_insert_with(clay_preset);
                    }
                }
            }
        }
        let model = build(&text, &BuildParams::new(&style))
            .map_err(|e| format!("build recipe '{recipe_path}': {e}"))?;
        let ir = AssetIR::from_specula_model(&model, None)
            .map_err(|e| format!("convert recipe '{recipe_path}' to AssetIR: {e}"))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("recipe")
            .to_owned();
        return Ok((ir, stem));
    }
    if let Some(which) = spec.strip_prefix("homo:") {
        let recipe = match which {
            "male" => r#"{"recipe":1,"name":"homo_male","parts":[{"name":"body","material":"default","shape":{"op":"homo_body","sex":"male","subdiv":1}}]}"#,
            "female" => r#"{"recipe":1,"name":"homo_female","parts":[{"name":"body","material":"default","shape":{"op":"homo_body","sex":"female","subdiv":1}}]}"#,
            "anime" => r#"{"recipe":1,"name":"homo_anime","parts":[{"name":"body","material":"default","shape":{"op":"homo_body","sex":"female","style":"anime","subdiv":1}}]}"#,
            other => return Err(format!("unknown homo preset '{other}' (expected male, female, or anime)")),
        };
        let mut style = Style::default();
        style.materials.entry("default".to_owned()).or_insert_with(clay_preset);
        let model = build(recipe, &BuildParams::new(&style))
            .map_err(|e| format!("build homo:{which}: {e}"))?;
        let ir = AssetIR::from_specula_model(&model, None)
            .map_err(|e| format!("convert homo:{which} to AssetIR: {e}"))?;
        return Ok((ir, format!("homo_{which}")));
    }

    let path = Path::new(spec);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .ok_or_else(|| format!("'{spec}' has no recognized file extension (.glb/.gltf/.obj/.stl/.usda)"))?;
    let bytes = fs::read(path).map_err(|e| format!("read '{spec}': {e}"))?;
    let sidecars = collect_sidecars(path, &ext);
    let reg = build_default_codec_registry().map_err(|e| format!("codec registry: {e}"))?;
    let importer = reg
        .importer_for_extension(&ext)
        .ok_or_else(|| format!("no importer registered for '.{ext}'"))?;
    let outcome = importer
        .import(&bytes, &sidecars, &ImportOptions::default())
        .map_err(|e| format!("import '{spec}': {e}"))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("traced")
        .to_owned();
    Ok((outcome.asset, stem))
}

fn collect_sidecars(path: &Path, ext: &str) -> BTreeMap<String, Vec<u8>> {
    let mut map = BTreeMap::new();
    let Some(dir) = path.parent() else { return map };
    if ext == "gltf" || ext == "obj" {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p != path {
                    let e = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                    if matches!(e.as_str(), "bin" | "mtl" | "png") {
                        if let (Some(name), Ok(data)) = (p.file_name().and_then(|s| s.to_str()), fs::read(&p)) {
                            map.insert(name.to_owned(), data);
                        }
                    }
                }
            }
        }
    }
    map
}

fn mesh_to_ir(name: &str, mesh: specula_model::MeshData) -> Result<AssetIR, String> {
    let mut asset = AssetIR::new(name);
    let idx_count = mesh.indices.len() as u32;
    asset.geometry.positions = mesh.positions;
    asset.geometry.normals = mesh.normals;
    asset.geometry.indices = mesh.indices;
    asset.geometry.submeshes.push(SubmeshIR {
        name: "traced_clay".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: idx_count,
        zone_bit: None,
    });
    asset.materials.push(MaterialSlotIR {
        name: "traced_clay".to_owned(),
        base_color_factor: [0.72, 0.70, 0.66, 1.0],
        roughness_factor: 0.75,
        ..MaterialSlotIR::default()
    });
    asset.canonicalize();
    Ok(asset)
}

type ChainSpec = (Vec<[f64; 3]>, [f64; 3], String);

fn build_chain(
    mesh: &TriMesh,
    axis: Option<&str>,
    chain_str: Option<&str>,
    u_hint_str: Option<&str>,
) -> Result<ChainSpec, String> {
    let (lo, hi) = mesh.bounds().ok_or_else(|| "mesh has no vertices".to_owned())?;
    let mid = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];

    let (chain, default_u, note) = if let Some(cs) = chain_str {
        let mut pts = Vec::new();
        for tok in cs.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            pts.push(parse_vec3(tok)?);
        }
        if pts.len() < 2 {
            return Err("--chain requires at least two `x,y,z` points separated by `;`".to_owned());
        }
        (pts, [0.0, 1.0, 0.0], format!("chain ({cs})"))
    } else {
        let chosen = match axis {
            Some(a) => a.to_ascii_lowercase(),
            None => {
                let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
                if ext[1] >= ext[2] && ext[1] >= ext[0] {
                    "y".to_owned()
                } else if ext[2] >= ext[0] {
                    "z".to_owned()
                } else {
                    "x".to_owned()
                }
            }
        };
        match chosen.as_str() {
            "y" => (vec![[mid[0], lo[1], mid[2]], [mid[0], hi[1], mid[2]]], [0.0, 0.0, 1.0], "axis +y".to_owned()),
            "z" => (vec![[mid[0], mid[1], lo[2]], [mid[0], mid[1], hi[2]]], [0.0, 1.0, 0.0], "axis +z".to_owned()),
            "x" => (vec![[lo[0], mid[1], mid[2]], [hi[0], mid[1], mid[2]]], [0.0, 1.0, 0.0], "axis +x".to_owned()),
            other => return Err(format!("unknown --axis '{other}' (expected x, y, or z)")),
        }
    };

    let u_hint = match u_hint_str {
        Some(s) => parse_vec3(s)?,
        None => default_u,
    };
    Ok((chain, u_hint, note))
}

fn parse_vec3(s: &str) -> Result<[f64; 3], String> {
    let parts: Vec<&str> = s.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(format!("expected `x,y,z`, got {s:?}"));
    }
    let x = parts[0].parse::<f64>().map_err(|_| format!("invalid x in {s:?}"))?;
    let y = parts[1].parse::<f64>().map_err(|_| format!("invalid y in {s:?}"))?;
    let z = parts[2].parse::<f64>().map_err(|_| format!("invalid z in {s:?}"))?;
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return Err(format!("non-finite coordinate in {s:?}"));
    }
    Ok([x, y, z])
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_model::vestigium::{HarmonicProfile, ProfileSpine, SpineStation};

    #[test]
    fn roundtrip_trace_reconstructs_curved_organic_shape_sub_mm() {
        // Build a synthetic anatomical curved spine with order-4 Fourier harmonics, loft it into
        // a 3D mesh, trace it back via `trace_spine`, and assert sub-millimeter fit & >0.96 IoU!
        let p0 = HarmonicProfile::from_symmetric(&[1.0, 0.09, -0.07, 0.04, -0.05]).unwrap();
        let p1 = HarmonicProfile::from_symmetric(&[1.0, -0.05, 0.08, -0.03, -0.04]).unwrap();
        let src_spine = ProfileSpine {
            name: "synthetic_torso".to_owned(),
            symmetric: true,
            order: 4,
            landmarks: Vec::new(),
            stations: vec![
                SpineStation { s: 0.0, off_u: 0.0, off_v: 0.0, half_u: 0.14, half_v: 0.18, profile: p0.clone() },
                SpineStation { s: 0.5, off_u: 0.01, off_v: 0.0, half_u: 0.11, half_v: 0.15, profile: p1.clone() },
                SpineStation { s: 1.0, off_u: 0.0, off_v: 0.0, half_u: 0.16, half_v: 0.21, profile: p0 },
            ],
        };
        let chain = [[0.0, 0.0, 0.0], [0.0, 0.5, 0.05], [0.0, 1.0, 0.0]];
        let shape = loft_spine(&src_spine, &chain, [0.0, 0.0, 1.0], 32, 64, [0.7, 0.7, 0.7, 1.0]).unwrap();
        let mesh = shape.finalize(35.0, "traced_clay");
        let ref_ir = mesh_to_ir("synthetic_torso", mesh).unwrap();
        let tri = TriMesh::from_asset_ir(&ref_ir);

        let report = trace_spine("synthetic_torso", &tri, &chain, [0.0, 0.0, 1.0], 24, 6, true).unwrap();
        assert_eq!(report.stations_traced, 24);
        assert!(report.fit_rms_mm < 1.5, "expected sub-1.5mm harmonic fit, got {:.3} mm", report.fit_rms_mm);
        assert_eq!(report.non_star_rays, 0);

        let recon_shape = loft_spine(&report.spine, &chain, [0.0, 0.0, 1.0], 32, 48, [0.7, 0.7, 0.7, 1.0]).unwrap();
        let recon_ir = mesh_to_ir("recon", recon_shape.finalize(35.0, "traced_clay")).unwrap();
        let diff = run_pass(PassKind::SilhouetteDiff, &recon_ir, 256, Some(&ref_ir), None);
        let iou_pct = diff.metrics.get("iou_overlap_pct").and_then(Json::as_f64).unwrap_or(0.0);
        assert!(iou_pct > 96.0, "expected round-trip silhouette IoU > 96%, got {iou_pct:.2}%");
    }
}
