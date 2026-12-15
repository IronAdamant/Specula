//! Workspace sync guard: verifies all 58 `.vert.spesh` / `.frag.spesh` stages compile cleanly
//! to SPIR-V 1.6 and MSL 3.x, pass Intel RaptorLake structural guards, and match the committed
//! `.spv` binaries bit-for-bit.

use specula_shader::resolve::DirLoader;
use specula_shader::{check_raptorlake_guards, compile_source, CompileOptions};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const EXPECTED_STAGE_COUNT: usize = 58;

fn discover_entry_stages(shaders_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut names = Vec::new();
    let entries = std::fs::read_dir(shaders_dir)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", shaders_dir.display()));
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.ends_with(".vert.spesh") || name.ends_with(".frag.spesh") {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names.into_iter().map(|n| (n.clone(), shaders_dir.join(n))).collect()
}

#[test]
fn all_58_spesh_stages_compile_validate_and_emit_msl() {
    let shaders_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let stages = discover_entry_stages(&shaders_dir);
    assert_eq!(
        stages.len(),
        EXPECTED_STAGE_COUNT,
        "expected {EXPECTED_STAGE_COUNT} entry .spesh stages in {}, found {}",
        shaders_dir.display(),
        stages.len()
    );

    let loader = DirLoader::new(&shaders_dir);
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: true,
        validate_spirv: true,
    };

    for (file_name, spesh_path) in &stages {
        let stage_name = file_name
            .strip_suffix(".spesh")
            .unwrap_or_else(|| panic!("unexpected filename {file_name}"));
        let src = std::fs::read_to_string(spesh_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", spesh_path.display()));
        let compiled = compile_source(file_name, &src, &opts, &loader)
            .unwrap_or_else(|e| panic!("{file_name} compile failed: {e}"));

        check_raptorlake_guards(stage_name, &compiled.spirv)
            .unwrap_or_else(|e| panic!("{file_name} RaptorLake guard failed: {e}"));

        assert!(
            compiled.msl.as_ref().is_some_and(|m| !m.trim().is_empty()),
            "{file_name} produced empty MSL 3.x output"
        );

        let spv_path = shaders_dir.join(format!("{stage_name}.spv"));
        let committed = std::fs::read(&spv_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", spv_path.display()));
        assert_eq!(
            compiled.spirv, committed,
            "{}.spv is out of sync with {file_name}",
            stage_name
        );
    }
}
