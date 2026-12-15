//! Shader compiler driver (`examen shaders`): compiles all 58 `.spesh` entry stages under
//! `crates/specula-gpu/shaders/` to SPIR-V 1.6 + MSL 3.x, validates structure and Intel
//! RaptorLake guards, and optionally verifies bit-for-bit `.spv` sync or runs `spirv-val`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::cli;
use crate::run::root;
use specula_shader::resolve::DirLoader;
use specula_shader::{check_raptorlake_guards, compile_source, CompileOptions};

pub const EXPECTED_STAGE_COUNT: usize = 58;

const FALLBACK_SPIRV_VAL_WINDOWS: &str = r"C:\VulkanSDK\1.4.363.0\Bin\spirv-val.exe";

const USAGE: &str = "\
usage: examen shaders [--check] [--dry-run] [--msl-check] [--external-val] [--out DIR]

Compiles all 58 *.vert.spesh / *.frag.spesh stages under crates/specula-gpu/shaders/
to SPIR-V 1.6 + MSL 3.x, runs structural SPIR-V validation and Intel RaptorLake guards,
and writes <stage>.spv files only when bytes change.

Flags:
  --check         Fail if any committed .spv differs bit-for-bit or any legacy
                  .glsl/.sh/.vert/.frag file remains (never modifies .spv files).
  --dry-run       Compile, validate, and emit MSL without modifying committed .spv files.
  --msl-check     Require non-empty MSL 3.x emission for every stage (always verified).
  --external-val  Also run Vulkan SDK spirv-val --target-env vulkan1.3 on every stage.
  --out DIR       Write compiled .spv files (or external-val outputs) into DIR.
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderArgs {
    pub check: bool,
    pub dry_run: bool,
    pub msl_check: bool,
    pub external_val: bool,
    pub out: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShaderReport {
    pub total: usize,
    pub written: usize,
    pub unchanged: usize,
    pub dry_run_checked: usize,
    pub external_validated: usize,
}

pub fn parse_args(mut args: cli::Args) -> Result<Option<ShaderArgs>, String> {
    if args.flag("--help") || args.flag("-h") {
        return Ok(None);
    }
    let check = args.flag("--check");
    let dry_run = args.flag("--dry-run");
    let msl_check = args.flag("--msl-check");
    let external_val = args.flag("--external-val");
    let out = args.value("--out")?.map(PathBuf::from);
    args.done()?;
    Ok(Some(ShaderArgs { check, dry_run, msl_check, external_val, out }))
}

pub fn is_entry_spesh(name: &str) -> bool {
    name.ends_with(".vert.spesh") || name.ends_with(".frag.spesh")
}

pub fn stage_name_from_spesh(name: &str) -> Option<&str> {
    is_entry_spesh(name).then(|| name.strip_suffix(".spesh")).flatten()
}

pub fn spv_file_name(stage_name: &str) -> String {
    format!("{stage_name}.spv")
}

pub fn is_legacy_shader_file(name: &str) -> bool {
    name.ends_with(".glsl")
        || name.ends_with(".sh")
        || name.ends_with(".vert")
        || name.ends_with(".frag")
}

pub fn discover_stages(shaders_dir: &Path) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let entries = std::fs::read_dir(shaders_dir)
        .map_err(|e| format!("could not read {}: {e}", shaders_dir.display()))?;
    let mut spesh_names = Vec::new();
    let mut legacy_names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error in {}: {e}", shaders_dir.display()))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_entry_spesh(name) {
            spesh_names.push(name.to_owned());
        } else if is_legacy_shader_file(name) {
            legacy_names.push(name.to_owned());
        }
    }
    spesh_names.sort();
    legacy_names.sort();
    let paths = spesh_names.into_iter().map(|n| shaders_dir.join(n)).collect();
    Ok((paths, legacy_names))
}

pub fn find_spirv_val() -> Option<PathBuf> {
    if let Some(sdk) = std::env::var_os("VULKAN_SDK") {
        let sdk_dir = PathBuf::from(sdk);
        let candidate = if cfg!(windows) {
            sdk_dir.join("Bin").join("spirv-val.exe")
        } else {
            sdk_dir.join("bin").join("spirv-val")
        };
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if cfg!(windows) {
        let fallback = PathBuf::from(FALLBACK_SPIRV_VAL_WINDOWS);
        if fallback.is_file() {
            return Some(fallback);
        }
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        let exe_name = if cfg!(windows) { "spirv-val.exe" } else { "spirv-val" };
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn run_external_val(spirv_val: &Path, spv_path: &Path) -> Result<(), String> {
    let out = Command::new(spirv_val)
        .args(["--target-env", "vulkan1.3"])
        .arg(spv_path)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", spirv_val.display()))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let detail = match (stdout.is_empty(), stderr.is_empty()) {
        (false, false) => format!("{stdout}\n{stderr}"),
        (false, true) => stdout,
        (true, false) => stderr,
        (true, true) => format!("exit status {}", out.status),
    };
    Err(format!("spirv-val failed: {detail}"))
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, String> {
    if let Ok(existing) = std::fs::read(path) {
        if existing == bytes {
            return Ok(false);
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(true)
}

pub fn run_with_dir(shaders_dir: &Path, args: &ShaderArgs) -> Result<ShaderReport, String> {
    run_with_expected(shaders_dir, args, EXPECTED_STAGE_COUNT)
}

fn run_with_expected(
    shaders_dir: &Path,
    args: &ShaderArgs,
    expected_count: usize,
) -> Result<ShaderReport, String> {
    let (stages, legacy_files) = discover_stages(shaders_dir)?;
    if stages.len() != expected_count {
        return Err(format!(
            "expected {expected_count} entry .spesh stages in {}, found {}",
            shaders_dir.display(),
            stages.len()
        ));
    }

    let spirv_val_bin = if args.external_val {
        Some(find_spirv_val().ok_or_else(|| {
            "external validation requested (--external-val), but spirv-val was not found in VULKAN_SDK, default SDK path, or PATH".to_owned()
        })?)
    } else {
        None
    };

    let scratch_dir = if args.external_val && (args.check || args.dry_run || args.out.is_none()) {
        let dir = std::env::temp_dir().join(format!("examen-shaders-val-{}", std::process::id()));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("create scratch dir {}: {e}", dir.display()))?;
        Some(dir)
    } else {
        None
    };

    let loader = DirLoader::new(shaders_dir);
    let opts = CompileOptions {
        features: BTreeSet::new(),
        emit_msl: true,
        validate_spirv: true,
    };

    let mut report = ShaderReport { total: stages.len(), ..ShaderReport::default() };
    let mut errors = Vec::new();

    if args.check && !legacy_files.is_empty() {
        errors.push(format!(
            "legacy GLSL/shell files remain in {}: {}",
            shaders_dir.display(),
            legacy_files.join(", ")
        ));
    }

    for spesh_path in &stages {
        let file_name = spesh_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("non-UTF8 filename: {}", spesh_path.display()))?;
        let stage_name = stage_name_from_spesh(file_name)
            .ok_or_else(|| format!("unexpected entry shader filename: {file_name}"))?;
        let spv_name = spv_file_name(stage_name);

        let src = match std::fs::read_to_string(spesh_path) {
            Ok(s) => s,
            Err(e) => {
                errors.push(format!("{file_name}: read failed: {e}"));
                continue;
            }
        };

        let compiled = match compile_source(file_name, &src, &opts, &loader) {
            Ok(c) => c,
            Err(e) => {
                errors.push(format!("{file_name}: compile failed: {e}"));
                continue;
            }
        };

        if let Err(e) = check_raptorlake_guards(stage_name, &compiled.spirv) {
            errors.push(format!("{file_name}: RaptorLake guard failed: {e}"));
            continue;
        }

        let msl_ok = compiled.msl.as_deref().is_some_and(|m| !m.trim().is_empty());
        if !msl_ok {
            errors.push(format!("{file_name}: empty MSL 3.x output"));
            continue;
        }

        if let Some(val_bin) = &spirv_val_bin {
            let val_path = if let Some(scratch) = &scratch_dir {
                scratch.join(&spv_name)
            } else if let Some(out_dir) = &args.out {
                out_dir.join(&spv_name)
            } else {
                shaders_dir.join(&spv_name)
            };
            if let Err(e) = write_if_changed(&val_path, &compiled.spirv) {
                errors.push(format!("{file_name}: {e}"));
                continue;
            }
            if let Err(e) = run_external_val(val_bin, &val_path) {
                errors.push(format!("{file_name}: {e}"));
                continue;
            }
            report.external_validated += 1;
        }

        if args.check {
            let committed_path = shaders_dir.join(&spv_name);
            match std::fs::read(&committed_path) {
                Ok(committed) if committed == compiled.spirv => {
                    report.unchanged += 1;
                }
                Ok(committed) => {
                    errors.push(format!(
                        "{spv_name}: out of sync with {file_name} (committed {} bytes != compiled {} bytes)",
                        committed.len(),
                        compiled.spirv.len()
                    ));
                }
                Err(e) => {
                    errors.push(format!("{spv_name}: missing or unreadable ({e})"));
                }
            }
        } else if args.dry_run {
            if let Some(out_dir) = &args.out {
                if let Err(e) = write_if_changed(&out_dir.join(&spv_name), &compiled.spirv) {
                    errors.push(format!("{file_name}: {e}"));
                    continue;
                }
            }
            report.dry_run_checked += 1;
        } else {
            let dest_dir = args.out.as_deref().unwrap_or(shaders_dir);
            match write_if_changed(&dest_dir.join(&spv_name), &compiled.spirv) {
                Ok(true) => report.written += 1,
                Ok(false) => report.unchanged += 1,
                Err(e) => {
                    errors.push(format!("{file_name}: {e}"));
                }
            }
        }
    }

    if let Some(scratch) = scratch_dir {
        let _ = std::fs::remove_dir_all(scratch);
    }

    if !errors.is_empty() {
        return Err(format!(
            "shaders failed with {} error(s):\n  {}",
            errors.len(),
            errors.join("\n  ")
        ));
    }

    Ok(report)
}

pub fn main(args: cli::Args) -> i32 {
    let parsed = match parse_args(args) {
        Ok(Some(a)) => a,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(e) => {
            println!("{e}\n\n{USAGE}");
            return 2;
        }
    };

    let shaders_dir = root().join("crates").join("specula-gpu").join("shaders");
    match run_with_dir(&shaders_dir, &parsed) {
        Ok(r) => {
            let mode = if parsed.check {
                "check"
            } else if parsed.dry_run {
                "dry-run"
            } else {
                "write"
            };
            let ext = if parsed.external_val {
                format!(", external-val {}/{}", r.external_validated, r.total)
            } else {
                String::new()
            };
            println!(
                "shaders [{mode}]: {}/{} ok (written {}, unchanged {}, dry-run {}, msl-check {}{}{})",
                r.total,
                r.total,
                r.written,
                r.unchanged,
                r.dry_run_checked,
                if parsed.msl_check { "explicit" } else { "on" },
                ext,
                parsed
                    .out
                    .as_ref()
                    .map(|p| format!(", out {}", p.display()))
                    .unwrap_or_default()
            );
            0
        }
        Err(e) => {
            println!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_args(list: &[&str]) -> cli::Args {
        cli::Args::new(list.iter().map(|s| (*s).to_owned()).collect())
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("examen-shaders-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cli_flag_parsing() {
        assert_eq!(parse_args(mk_args(&["--help"])), Ok(None));
        assert_eq!(
            parse_args(mk_args(&["--check", "--dry-run", "--msl-check", "--external-val", "--out", "tmp_out"])),
            Ok(Some(ShaderArgs {
                check: true,
                dry_run: true,
                msl_check: true,
                external_val: true,
                out: Some(PathBuf::from("tmp_out")),
            }))
        );
        assert_eq!(
            parse_args(mk_args(&[])),
            Ok(Some(ShaderArgs {
                check: false,
                dry_run: false,
                msl_check: false,
                external_val: false,
                out: None,
            }))
        );
        assert!(parse_args(mk_args(&["--bogus"])).is_err());
        assert!(parse_args(mk_args(&["--out"])).is_err());
    }

    #[test]
    fn discovery_sorts_entries_and_classifies_legacy_files() {
        assert!(is_entry_spesh("mesh.vert.spesh"));
        assert!(is_entry_spesh("mesh.frag.spesh"));
        assert!(!is_entry_spesh("frame.spesh"));
        assert!(!is_entry_spesh("mesh.vert.spv"));
        assert_eq!(stage_name_from_spesh("mesh.vert.spesh"), Some("mesh.vert"));
        assert_eq!(stage_name_from_spesh("frame.spesh"), None);
        assert_eq!(spv_file_name("mesh.frag"), "mesh.frag.spv");

        assert!(is_legacy_shader_file("frame.glsl"));
        assert!(is_legacy_shader_file("build.sh"));
        assert!(is_legacy_shader_file("mesh.vert"));
        assert!(is_legacy_shader_file("mesh.frag"));
        assert!(!is_legacy_shader_file("mesh.vert.spesh"));
        assert!(!is_legacy_shader_file("mesh.vert.spv"));
        assert!(!is_legacy_shader_file(".gitattributes"));

        let dir = scratch_dir("discover");
        std::fs::write(dir.join("z.frag.spesh"), "").unwrap();
        std::fs::write(dir.join("a.vert.spesh"), "").unwrap();
        std::fs::write(dir.join("shared.spesh"), "").unwrap();
        std::fs::write(dir.join("legacy.glsl"), "").unwrap();
        std::fs::write(dir.join("old.vert"), "").unwrap();
        std::fs::write(dir.join("build.sh"), "").unwrap();

        let (stages, legacy) = discover_stages(&dir).unwrap();
        let names: Vec<_> = stages
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["a.vert.spesh", "z.frag.spesh"]);
        assert_eq!(legacy, ["build.sh", "legacy.glsl", "old.vert"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dry_run_write_and_check_pipeline() {
        let dir = scratch_dir("pipeline");
        std::fs::write(
            dir.join("shared.spesh"),
            "fn tint_val() -> vec4 { return vec4(0.25, 0.5, 0.75, 1.0); }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("tri.vert.spesh"),
            "#[out(0)] v_pos: vec2;\n#[stage(vertex)]\nfn main() {\n    v_pos = vec2(0.0, 0.0);\n    set_position(vec4(0.0, 0.0, 0.0, 1.0));\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("tri.frag.spesh"),
            "use shared::*;\n#[out(0)] out_color: vec4;\n#[stage(fragment)]\nfn main() { out_color = tint_val(); }\n",
        )
        .unwrap();

        // Wrong expected count (58) fails clearly.
        let dry_args = ShaderArgs {
            check: false,
            dry_run: true,
            msl_check: true,
            external_val: false,
            out: None,
        };
        let err = run_with_dir(&dir, &dry_args).unwrap_err();
        assert!(err.contains("expected 58 entry .spesh stages"), "{err}");

        // Dry-run does not create .spv files.
        let r = run_with_expected(&dir, &dry_args, 2).unwrap();
        assert_eq!(r, ShaderReport { total: 2, written: 0, unchanged: 0, dry_run_checked: 2, external_validated: 0 });
        assert!(!dir.join("tri.vert.spv").exists());
        assert!(!dir.join("tri.frag.spv").exists());

        // Write mode emits .spv files, and second write is unchanged.
        let write_args = ShaderArgs { dry_run: false, ..dry_args.clone() };
        let r1 = run_with_expected(&dir, &write_args, 2).unwrap();
        assert_eq!(r1.written, 2);
        assert_eq!(r1.unchanged, 0);
        let r2 = run_with_expected(&dir, &write_args, 2).unwrap();
        assert_eq!(r2.written, 0);
        assert_eq!(r2.unchanged, 2);

        // Check mode passes when in sync and no legacy files exist.
        let check_args = ShaderArgs { check: true, ..dry_args.clone() };
        let rc = run_with_expected(&dir, &check_args, 2).unwrap();
        assert_eq!(rc.unchanged, 2);

        // Check mode fails if a committed .spv diverges.
        std::fs::write(dir.join("tri.frag.spv"), b"corrupt").unwrap();
        let diff_err = run_with_expected(&dir, &check_args, 2).unwrap_err();
        assert!(diff_err.contains("out of sync"), "{diff_err}");

        // Restore .spv, then verify check mode fails if a legacy file remains.
        run_with_expected(&dir, &write_args, 2).unwrap();
        std::fs::write(dir.join("legacy.glsl"), "// old").unwrap();
        let leg_err = run_with_expected(&dir, &check_args, 2).unwrap_err();
        assert!(leg_err.contains("legacy GLSL/shell files remain"), "{leg_err}");

        let _ = std::fs::remove_dir_all(dir);
    }
}
