//! Fast targeted live-Vulkan snapshot & visual diff runner (`examen sight-snap`).
//!
//! Pure Rust with zero link to `specula` or `specula-sight`:
//! - `--target showcase [--shot <name>]`: runs `ancient_spearman_showcase` via
//!   `SPECULA_SHOWCASE_ONLY` and `SPECULA_ANCIENT_SPEARMAN_OUT`.
//! - `--target <recipe>`: drives headless `specula` via `ProcEngine` + MCP (`model_build`,
//!   `world_spawn`, `sight_frame` / `sight_aov`).
//! - `--baseline <dir>`: emits 3x1 `[BEFORE | AFTER | AMPLIFIED DELTA]` PNG strips and
//!   `sight_snap_diff.json` (pixel diff stats + flattened JSON metric deltas).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png::{self, Image};
use specula_core::{base64, Json};

use crate::cli::Args;
use crate::native::at;
use crate::native::mcp::{body_json, exe_path, first_text, ProcEngine};
use crate::run::{absolute_path, root, said, target_dir};

const USAGE: &str = "\
usage: examen sight-snap --target <recipe|showcase> [--shot <name>] [--out <dir>] [--baseline <dir>]
                         [--port <u16>] [--release] [--no-build] [--width <u32>] [--height <u32>]
  --target TARGET   `showcase` (ancient_spearman_showcase) or a recipe JSON path.
  --shot NAME       Showcase shot (all, action, face, expressions, macro, clay, turnaround, hair,
                    hand, aov, visemes, shout_ab, diagnostic) or recipe view/AOV (front,
                    three_quarter, side, back, top, aov, human_portrait, clay, geo_clay, normals,
                    geo_normals, curvature, stripes, albedo, orm).
  --out DIR         Output dir (default: target/ancient_spearman_showcase or target/sight_snap/<stem>).
  --baseline DIR    Baseline dir of PNGs/JSONs to diff against (diff_*.png + sight_snap_diff.json).
  --port P          Headless specula port (default: 7795).  --release / --no-build / --width / --height
";

const FORM_SHOTS: &[&str] = &["clay", "normals", "curvature", "stripes", "albedo", "roughness", "cavity_ao", "diffuse_sss", "specular"];
const AOV_SINGLE_SHOTS: &[&str] = &["geo_clay", "geo_normals", "orm", "albedo_no_alpha"];
const SEAM_PX: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapTarget { Showcase, Recipe(String) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapConfig {
    pub target: SnapTarget, pub shot: Option<String>, pub out: PathBuf, pub baseline: Option<PathBuf>,
    pub port: u16, pub release: bool, pub no_build: bool, pub width: u32, pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageDiffStats {
    pub width: u32, pub height: u32, pub dimensions_match: bool, pub total_px: u64,
    pub changed_px: u64, pub changed_px_ratio: f64, pub mean_abs_diff: f64, pub p99_abs_diff: f64, pub max_abs_diff: u8,
}

fn recipe_stem(target: &str) -> String {
    let name = Path::new(target).file_name().and_then(|s| s.to_str()).unwrap_or("recipe");
    let stem = name.strip_suffix(".recipe.json").or_else(|| name.strip_suffix(".json")).unwrap_or(name);
    let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') { c } else { '_' }).collect();
    if clean.is_empty() { "recipe".to_owned() } else { clean }
}

pub fn parse_args(mut args: Args) -> Result<Option<SnapConfig>, String> {
    if args.flag("--help") || args.flag("-h") { return Ok(None); }
    let raw = args.value("--target")?.ok_or_else(|| "--target <recipe|showcase> is required".to_owned())?;
    let trimmed = raw.trim();
    if trimmed.is_empty() { return Err("--target must not be empty".to_owned()); }
    let target = if trimmed.eq_ignore_ascii_case("showcase") { SnapTarget::Showcase } else { SnapTarget::Recipe(trimmed.to_owned()) };
    let shot = match args.value("--shot")? {
        Some(s) if s.trim().is_empty() => return Err("--shot must not be empty".to_owned()),
        Some(s) => Some(s.trim().to_owned()),
        None => None,
    };
    let default_out = match &target {
        SnapTarget::Showcase => target_dir().join("ancient_spearman_showcase"),
        SnapTarget::Recipe(r) => target_dir().join("sight_snap").join(recipe_stem(r)),
    };
    let out = absolute_path(&args.value("--out")?.map(PathBuf::from).unwrap_or(default_out));
    let baseline = args.value("--baseline")?.map(|p| absolute_path(Path::new(&p)));
    let (port, w, h) = (args.number("--port", 7795)?, args.number("--width", 512)?, args.number("--height", 512)?);
    if !(1..=65535).contains(&port) { return Err(format!("--port must be in 1..=65535, got {port}")); }
    if !(64..=2048).contains(&w) || !(64..=2048).contains(&h) { return Err(format!("--width/--height must be 64..=2048, got {w}x{h}")); }
    let (release, no_build) = (args.flag("--release"), args.flag("--no-build"));
    args.done()?;
    Ok(Some(SnapConfig { target, shot, out, baseline, port: port as u16, release, no_build, width: w as u32, height: h as u32 }))
}

fn round4(v: f64) -> f64 { (v * 10_000.0).round() / 10_000.0 }

fn heat_pixel(d: u8) -> [u8; 4] {
    if d <= 2 { return [14, 16, 20, 255]; }
    let t = (f64::from(d) * 6.0 / 255.0).clamp(0.0, 1.0);
    if t < 0.5 {
        let u = t * 2.0;
        [(40.0 + 215.0 * u) as u8, (180.0 + 60.0 * u) as u8, (235.0 * (1.0 - u)) as u8, 255]
    } else {
        let u = (t - 0.5) * 2.0;
        [255, (240.0 * (1.0 - u)) as u8, (40.0 * u) as u8, 255]
    }
}

fn sample_rgba(img: &Image, x: u32, y: u32) -> Option<[u8; 4]> {
    (x < img.width && y < img.height).then(|| {
        let i = ((y as usize) * (img.width as usize) + (x as usize)) * 4;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]]
    })
}

/// Builds a 3x1 `[BEFORE | AFTER | AMPLIFIED DELTA]` RGBA8 strip and exact pixel diff stats.
pub fn compose_diff_strip(before: &Image, after: &Image) -> (Image, ImageDiffStats) {
    let (w, h) = (before.width.max(after.width), before.height.max(after.height));
    let dimensions_match = before.width == after.width && before.height == after.height;
    let out_w = w.saturating_mul(3).saturating_add(SEAM_PX * 2);
    let mut rgba = [40u8, 44, 52, 255].repeat((out_w as usize) * (h as usize));
    let mut hist = [0u64; 256];
    let (mut sum_rgb, mut changed_px, mut max_abs_diff) = (0u64, 0u64, 0u8);
    let total_px = u64::from(w) * u64::from(h);
    let put = |buf: &mut [u8], x: u32, y: u32, c: [u8; 4]| {
        let o = ((y as usize) * (out_w as usize) + (x as usize)) * 4;
        buf[o..o + 4].copy_from_slice(&c);
    };
    for y in 0..h {
        for x in 0..w {
            let (b, a) = (sample_rgba(before, x, y), sample_rgba(after, x, y));
            put(&mut rgba, x, y, b.unwrap_or([24, 24, 28, 255]));
            put(&mut rgba, w + SEAM_PX + x, y, a.unwrap_or([24, 24, 28, 255]));
            let (dm, ds) = match (b, a) {
                (Some(bp), Some(ap)) => {
                    let (dr, dg, db) = (bp[0].abs_diff(ap[0]), bp[1].abs_diff(ap[1]), bp[2].abs_diff(ap[2]));
                    (dr.max(dg).max(db), u64::from(dr) + u64::from(dg) + u64::from(db))
                }
                _ => (255u8, 765u64),
            };
            hist[usize::from(dm)] += 1;
            sum_rgb += ds;
            if dm > 2 { changed_px += 1; }
            max_abs_diff = max_abs_diff.max(dm);
            put(&mut rgba, (w + SEAM_PX) * 2 + x, y, heat_pixel(dm));
        }
    }
    let rank = (total_px.saturating_mul(99) / 100).min(total_px.saturating_sub(1));
    let (mut acc, mut p99) = (0u64, 0u8);
    for (bin, &cnt) in hist.iter().enumerate() { acc += cnt; if acc > rank { p99 = bin as u8; break; } }
    let denom = total_px.max(1) as f64;
    let stats = ImageDiffStats {
        width: w, height: h, dimensions_match, total_px, changed_px,
        changed_px_ratio: round4(changed_px as f64 / denom),
        mean_abs_diff: round4(sum_rgb as f64 / (denom * 3.0)), p99_abs_diff: f64::from(p99), max_abs_diff,
    };
    (Image { width: out_w, height: h, rgba }, stats)
}

fn flatten_numbers(val: &Json, prefix: &str, out: &mut BTreeMap<String, f64>) {
    match val {
        Json::Num(n) if n.is_finite() => { out.insert(prefix.to_owned(), *n); }
        Json::Obj(pairs) => for (k, v) in pairs {
            let next = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
            flatten_numbers(v, &next, out);
        },
        Json::Arr(items) => for (i, v) in items.iter().enumerate() { flatten_numbers(v, &format!("{prefix}[{i}]"), out); },
        _ => {}
    }
}

/// Flattened numeric leaf comparison between two JSON documents, including disjoint key counts.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonMetricDiff {
    pub deltas: Vec<(String, f64, f64, f64)>,
    pub missing_in_after: usize,
    pub missing_in_before: usize,
}

/// Flattens numeric leaves in both JSON documents and returns matched `(key, before, after, delta)`
/// plus `missing_in_after` / `missing_in_before` counts when keys are disjoint.
pub fn compare_json_metrics(before: &Json, after: &Json) -> JsonMetricDiff {
    let (mut b_map, mut a_map) = (BTreeMap::new(), BTreeMap::new());
    flatten_numbers(before, "", &mut b_map);
    flatten_numbers(after, "", &mut a_map);
    let (mut deltas, mut missing_in_after) = (Vec::new(), 0usize);
    for (k, bv) in &b_map {
        match a_map.get(k) {
            Some(&av) => deltas.push((k.clone(), *bv, av, round4(av - *bv))),
            None => missing_in_after += 1,
        }
    }
    let missing_in_before = a_map.keys().filter(|k| !b_map.contains_key(*k)).count();
    JsonMetricDiff { deltas, missing_in_after, missing_in_before }
}

fn list_files_with_ext(dir: &Path, ext: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = entry.map_err(|e| e.to_string())?.path();
        if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some(ext) {
            if let Some(n) = p.file_name().and_then(|s| s.to_str()) { names.push(n.to_owned()); }
        }
    }
    names.sort();
    Ok(names)
}

/// Compares matching PNGs and JSON metric files between `baseline` and `current`.
pub fn diff_directories(baseline: &Path, current: &Path) -> Result<Json, String> {
    if !baseline.is_dir() { return Err(format!("--baseline directory not found: {}", baseline.display())); }
    let mut imgs = Vec::new();
    for name in list_files_with_ext(current, "png")? {
        let bp = baseline.join(&name);
        if name.starts_with("diff_") || !bp.is_file() { continue; }
        let b_img = png::decode(&std::fs::read(&bp).map_err(|e| format!("{}: {e}", bp.display()))?).map_err(|e| format!("{}: {e}", bp.display()))?;
        let a_img = png::decode(&std::fs::read(current.join(&name)).map_err(|e| format!("{name}: {e}"))?).map_err(|e| format!("{name}: {e}"))?;
        let (strip, st) = compose_diff_strip(&b_img, &a_img);
        let dp = current.join(format!("diff_{name}"));
        std::fs::write(&dp, png::encode_rgba8(strip.width, strip.height, &strip.rgba, Level::Fastest)).map_err(|e| format!("{}: {e}", dp.display()))?;
        imgs.push(Json::obj([
            ("file", Json::from(name.as_str())), ("diff_png", Json::from(dp.display().to_string())),
            ("dimensions_match", Json::from(st.dimensions_match)), ("mean_abs_diff", Json::from(st.mean_abs_diff)),
            ("p99_abs_diff", Json::from(st.p99_abs_diff)), ("max_abs_diff", Json::from(u64::from(st.max_abs_diff))),
            ("changed_px", Json::from(st.changed_px)), ("total_px", Json::from(st.total_px)),
            ("changed_px_ratio", Json::from(st.changed_px_ratio)),
        ]));
    }
    let mut metrics = Vec::new();
    for name in list_files_with_ext(current, "json")? {
        let bp = baseline.join(&name);
        if name == "sight_snap_diff.json" || !bp.is_file() { continue; }
        let (Ok(bt), Ok(at_s)) = (std::fs::read_to_string(&bp), std::fs::read_to_string(current.join(&name))) else { continue; };
        let (Ok(bj), Ok(aj)) = (Json::parse(&bt), Json::parse(&at_s)) else { continue; };
        let cmp = compare_json_metrics(&bj, &aj);
        let deltas: Vec<Json> = cmp.deltas.into_iter().filter(|(_, _, _, d)| d.abs() > 1e-6)
            .map(|(k, bv, av, d)| Json::obj([("key", Json::from(k)), ("before", Json::from(bv)), ("after", Json::from(av)), ("delta", Json::from(d))])).collect();
        metrics.push(Json::obj([
            ("file", Json::from(name.as_str())), ("changed_metrics", Json::Arr(deltas)),
            ("missing_in_after", Json::from(cmp.missing_in_after)), ("missing_in_before", Json::from(cmp.missing_in_before)),
        ]));
    }
    let report = Json::obj([
        ("schema", Json::from("specula.sight_snap_diff.v1")), ("baseline", Json::from(baseline.display().to_string())),
        ("current", Json::from(current.display().to_string())), ("images", Json::Arr(imgs)), ("metrics", Json::Arr(metrics)),
    ]);
    let rp = current.join("sight_snap_diff.json");
    std::fs::write(&rp, report.to_pretty()).map_err(|e| format!("{}: {e}", rp.display()))?;
    Ok(report)
}

fn resolve_recipe_mount(target: &str) -> Result<(PathBuf, String, String), String> {
    let direct = PathBuf::from(target);
    let path = if direct.is_file() { absolute_path(&direct) } else {
        let under = root().join(target);
        if under.is_file() { under } else { return Err(format!("recipe file not found: {target}")); }
    };
    let mut assets_dir = path.parent().ok_or_else(|| format!("recipe has no parent: {}", path.display()))?.to_path_buf();
    for anc in path.ancestors().skip(1) {
        if anc.file_name().and_then(|s| s.to_str()) == Some("assets") { assets_dir = anc.to_path_buf(); break; }
        if anc.join("style.json").is_file() || anc.join("style.toml").is_file() { assets_dir = anc.to_path_buf(); }
    }
    let rel = path.strip_prefix(&assets_dir).map_err(|_| format!("{} not inside {}", path.display(), assets_dir.display()))?.to_string_lossy().replace('\\', "/");
    Ok((assets_dir, rel, recipe_stem(target)))
}

fn read_vec3(v: &Json) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}
fn vec3(v: [f64; 3]) -> Json { Json::arr(v.into_iter().map(Json::Num)) }

fn camera_for_bounds(lo: [f64; 3], hi: [f64; 3], angle: &str) -> ([f64; 3], [f64; 3], f64) {
    let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let h = [(hi[0] - lo[0]) * 0.5, (hi[1] - lo[1]) * 0.5, (hi[2] - lo[2]) * 0.5];
    let r = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt().max(0.05);
    let fov = 36.0_f64;
    let dist = (r / (fov * 0.5).to_radians().sin()) * 1.35;
    let d: [f64; 3] = match angle { "front" => [0.0, 0.10, 1.0], "side" => [1.0, 0.10, 0.0], "back" => [0.0, 0.16, -1.0], "top" => [0.0, 0.96, 0.28], _ => [0.55, 0.28, 0.80] };
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    ([c[0] + dist * d[0] / l, c[1] + dist * d[1] / l, c[2] + dist * d[2] / l], c, fov)
}

fn extract_tool_image_and_json(result: &Json) -> Result<(Vec<u8>, Json), String> {
    let packet = body_json(result)?;
    if let Some(b64) = result.get("content").and_then(Json::as_array)
        .and_then(|a| a.iter().find(|c| c.get("type").and_then(Json::as_str) == Some("image")))
        .and_then(|c| c.get("data")).and_then(Json::as_str)
    {
        return Ok((base64::decode(b64).map_err(|e| format!("tool image base64: {e}"))?, packet));
    }
    let path = at(&packet, "image.path").and_then(Json::as_str).ok_or_else(|| format!("tool output missing image: {}", first_text(result).unwrap_or("")))?;
    Ok((std::fs::read(path).map_err(|e| format!("{path}: {e}"))?, packet))
}

fn run_showcase(cfg: &SnapConfig) -> Result<(), String> {
    std::fs::create_dir_all(&cfg.out).map_err(|e| format!("{}: {e}", cfg.out.display()))?;
    let started = Instant::now();
    let mut cmd = Command::new("cargo");
    cmd.args(["test", "-p", "specula", "--test", "ancient_spearman_showcase"]);
    if cfg.release { cmd.arg("--release"); }
    cmd.args(["--", "--nocapture"]).current_dir(root()).env("SPECULA_ANCIENT_SPEARMAN_OUT", &cfg.out)
        .stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
    if let Some(shot) = &cfg.shot { cmd.env("SPECULA_SHOWCASE_ONLY", shot); } else { cmd.env_remove("SPECULA_SHOWCASE_ONLY"); }
    let status = cmd.status().map_err(|e| format!("spawn cargo test: {e}"))?;
    let elapsed = started.elapsed().as_secs_f64();
    if !status.success() { return Err(format!("ancient_spearman_showcase exited with {status} after {elapsed:.1}s")); }
    let pngs: Vec<String> = list_files_with_ext(&cfg.out, "png")?.into_iter().filter(|n| !n.starts_with("diff_")).collect();
    println!("sight-snap showcase PASS in {elapsed:.1}s ({} PNGs in {}):", pngs.len(), cfg.out.display());
    for p in &pngs { println!("  {}", cfg.out.join(p).display()); }
    if let Some(base) = &cfg.baseline { print_diff_summary(&diff_directories(base, &cfg.out)?, &cfg.out); }
    Ok(())
}

fn ensure_specula_bin(release: bool) -> Result<PathBuf, String> {
    let mut args = vec!["cargo", "build", "-p", "specula"];
    if release { args.push("--release"); }
    let Some((code, _)) = said(&args, &root(), Duration::from_secs(600)) else { return Err("building specula timed out".to_owned()); };
    if code != 0 { return Err(format!("`{}` exited with {code}", args.join(" "))); }
    Ok(exe_path("specula", release))
}

fn run_recipe(cfg: &SnapConfig, target: &str) -> Result<(), String> {
    let started = Instant::now();
    let (assets_dir, recipe_rel, stem) = resolve_recipe_mount(target)?;
    let exe = if cfg.no_build {
        let p = exe_path("specula", cfg.release);
        if !p.is_file() { return Err(format!("{} not found (omit --no-build)", p.display())); }
        p
    } else { ensure_specula_bin(cfg.release)? };
    std::fs::create_dir_all(&cfg.out).map_err(|e| format!("{}: {e}", cfg.out.display()))?;
    let own = |sub: &str| cfg.out.join(sub).to_string_lossy().into_owned();
    let (assets_s, caps_s, worlds_s, cache_s, trace_s) = (assets_dir.to_string_lossy().into_owned(), own("captures"), own("worlds"), own("cache"), own("trace"));
    let mut eng = ProcEngine::start(&exe, u64::from(cfg.port), &cfg.out.join("engine.log"),
        &["--headless", "--assets", &assets_s, "--captures", &caps_s, "--worlds", &worlds_s, "--cache", &cache_s, "--trace", &trace_s], &root())?;
    let shot = cfg.shot.as_deref().unwrap_or("three_quarter").to_ascii_lowercase();
    let res = (|| -> Result<PathBuf, String> {
        let mut mcp = eng.mcp("sight-snap")?;
        mcp.hello("sight_snap", "builder", None)?;
        let _ = mcp.json("tools_activate", Json::obj([("tools", Json::arr([Json::from("sight_lab")])), ("schemas", Json::from(false))]));
        let _ = mcp.json("time_control", Json::obj([("action", Json::from("pause"))]));
        mcp.call("world_env", Json::obj([
            ("sun_direction", vec3([-0.55, 0.62, 0.56])), ("sun_color", Json::from("#fff2df")), ("sun_intensity", Json::from(1.8)),
            ("ambient_color", Json::from("#9ab0cc")), ("ambient_intensity", Json::from(0.32)), ("background", Json::from("#242933")),
            ("tonemap", Json::from(true)), ("fxaa", Json::from(true)),
        ]))?;
        let built = mcp.json("model_build", Json::obj([("recipe", Json::from(recipe_rel.as_str()))]))?;
        let lo = at(&built, "bounds.min").and_then(read_vec3).unwrap_or([-0.5, 0.0, -0.5]);
        let hi = at(&built, "bounds.max").and_then(read_vec3).unwrap_or([0.5, 1.0, 0.5]);
        mcp.call("world_spawn", Json::obj([("name", Json::from("subject")), ("shape", Json::from("model")), ("recipe", Json::from(recipe_rel.as_str())), ("position", vec3([0.0, 0.0, 0.0]))]))?;
        let (eye, tgt, fov) = camera_for_bounds(lo, hi, &shot);
        let is_aov = shot == "aov" || shot == "human_portrait" || shot.starts_with("aov:") || AOV_SINGLE_SHOTS.contains(&shot.as_str());
        let (png_bytes, capture_json, tag) = if is_aov {
            let mut fields = vec![("eye", vec3(eye)), ("target", vec3(tgt)), ("fov_y_deg", Json::from(fov)),
                ("width", Json::from(cfg.width.min(1024))), ("height", Json::from(cfg.height.min(1024))), ("time_s", Json::from(0.0))];
            if shot == "human_portrait" { fields.push(("preset", Json::from("human_portrait"))); }
            else if let Some(list) = shot.strip_prefix("aov:") {
                let chs: Vec<Json> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(Json::from).collect();
                if !chs.is_empty() { fields.push(("channels", Json::Arr(chs))); }
            } else if AOV_SINGLE_SHOTS.contains(&shot.as_str()) { fields.push(("channels", Json::arr([Json::from(shot.as_str())]))); }
            let (png, pkt) = extract_tool_image_and_json(&mcp.call("sight_aov", Json::obj(fields))?)?;
            (png, pkt, shot.replace([':', ','], "_"))
        } else {
            let mut fields = vec![("eye", vec3(eye)), ("target", vec3(tgt)), ("fov_y_deg", Json::from(fov)),
                ("width", Json::from(cfg.width)), ("height", Json::from(cfg.height)), ("time_s", Json::from(0.0))];
            if FORM_SHOTS.contains(&shot.as_str()) { fields.push(("form", Json::from(shot.as_str()))); }
            let (png, pkt) = mcp.frame_bytes(Json::obj(fields))?;
            (png, pkt, shot.replace('/', "_"))
        };
        mcp.close();
        let (png_path, json_path) = (cfg.out.join(format!("{stem}_{tag}.png")), cfg.out.join(format!("{stem}_{tag}.json")));
        std::fs::write(&png_path, png_bytes).map_err(|e| format!("{}: {e}", png_path.display()))?;
        let report = Json::obj([("recipe", Json::from(recipe_rel.as_str())), ("shot", Json::from(tag.as_str())), ("model_build", built), ("capture", capture_json)]);
        std::fs::write(&json_path, report.to_pretty()).map_err(|e| format!("{}: {e}", json_path.display()))?;
        Ok(png_path)
    })();
    let (_, log) = eng.stop()?;
    let png_path = res?;
    println!("sight-snap recipe PASS in {:.1}s (validation_errors={:?}): {}", started.elapsed().as_secs_f64(), ProcEngine::validation_errors(&log), png_path.display());
    if let Some(base) = &cfg.baseline { print_diff_summary(&diff_directories(base, &cfg.out)?, &cfg.out); }
    Ok(())
}

fn print_diff_summary(diff: &Json, out: &Path) {
    let imgs = diff.get("images").and_then(Json::as_array).unwrap_or(&[]);
    println!("baseline diff ({} matched image(s), report: {}):", imgs.len(), out.join("sight_snap_diff.json").display());
    for im in imgs {
        let name = im.get("file").and_then(Json::as_str).unwrap_or("?");
        let mean = im.get("mean_abs_diff").and_then(Json::as_f64).unwrap_or(0.0);
        let p99 = im.get("p99_abs_diff").and_then(Json::as_f64).unwrap_or(0.0);
        let ratio = im.get("changed_px_ratio").and_then(Json::as_f64).unwrap_or(0.0);
        println!("  {name}: mean_abs={mean:.3} p99={p99:.1} changed_px_ratio={ratio:.4}");
    }
}

pub fn main(args: Args) -> i32 {
    let cfg = match parse_args(args) {
        Ok(Some(c)) => c,
        Ok(None) => { print!("{USAGE}"); return 0; }
        Err(e) => { println!("sight-snap: {e}"); return 2; }
    };
    let res = match &cfg.target { SnapTarget::Showcase => run_showcase(&cfg), SnapTarget::Recipe(r) => run_recipe(&cfg, r) };
    match res { Ok(()) => 0, Err(e) => { println!("sight-snap: {e}"); 1 } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_args(list: &[&str]) -> Args { Args::new(list.iter().map(|s| (*s).to_owned()).collect()) }

    #[test]
    fn parse_args_supports_showcase_recipe_defaults_and_rejects_bad_flags() {
        assert_eq!(parse_args(mk_args(&["--help"])), Ok(None));
        assert!(parse_args(mk_args(&[])).is_err());
        assert!(parse_args(mk_args(&["--target", "showcase", "--port", "0"])).is_err());
        assert!(parse_args(mk_args(&["--target", "showcase", "--width", "32"])).is_err());
        let sc = parse_args(mk_args(&["--target", "showcase", "--shot", "clay", "--release", "--baseline", "target/base"])).unwrap().expect("sc");
        assert_eq!(sc.target, SnapTarget::Showcase);
        assert_eq!(sc.shot.as_deref(), Some("clay"));
        assert!(sc.release && !sc.no_build && sc.port == 7795 && sc.out.ends_with("ancient_spearman_showcase"));
        assert!(sc.baseline.as_ref().is_some_and(|p| p.ends_with(Path::new("target").join("base"))));
        let rc = parse_args(mk_args(&["--target", "assets/hero.recipe.json", "--port", "7799", "--width", "640", "--height", "480", "--no-build"])).unwrap().expect("rc");
        assert_eq!(rc.target, SnapTarget::Recipe("assets/hero.recipe.json".to_owned()));
        assert_eq!((rc.port, rc.width, rc.height, rc.no_build), (7799, 640, 480, true));
        assert!(rc.out.ends_with(Path::new("sight_snap").join("hero")));
    }

    #[test]
    fn visual_diff_strip_roundtrips_png_and_detects_modifications() {
        let (w, h) = (16u32, 12u32);
        let base_px = [60u8, 80, 100, 255].repeat((w * h) as usize);
        let mut mod_px = base_px.clone();
        for y in 2..6usize {
            for x in 3..7usize { mod_px[(y * (w as usize) + x) * 4..(y * (w as usize) + x) * 4 + 4].copy_from_slice(&[200, 80, 100, 255]); }
        }
        let img_a = png::decode(&png::encode_rgba8(w, h, &base_px, Level::Fastest)).expect("base");
        let img_b = png::decode(&png::encode_rgba8(w, h, &mod_px, Level::Fastest)).expect("mod");
        let (same_strip, same_st) = compose_diff_strip(&img_a, &img_a);
        assert_eq!((same_strip.width, same_strip.height, same_st.changed_px), (w * 3 + SEAM_PX * 2, h, 0));
        assert_eq!((same_st.mean_abs_diff, same_st.p99_abs_diff), (0.0, 0.0));
        let (diff_strip, diff_st) = compose_diff_strip(&img_a, &img_b);
        assert_eq!(diff_st.changed_px, 16);
        assert!(diff_st.dimensions_match && diff_st.changed_px_ratio > 0.08 && diff_st.mean_abs_diff > 3.0 && diff_st.p99_abs_diff >= 140.0);
        let re = png::decode(&png::encode_rgba8(diff_strip.width, diff_strip.height, &diff_strip.rgba, Level::Fastest)).expect("strip");
        assert_eq!((re.width, re.height), (w * 3 + SEAM_PX * 2, h));
    }

    #[test]
    fn json_metric_deltas_and_directory_diff_emit_report_and_strip() {
        let b = Json::obj([("audit", Json::obj([("score", Json::from(0.8)), ("bugs", Json::from(2))])), ("arr", Json::arr([Json::from(10), Json::from(20)])), ("old_only", Json::from(1))]);
        let a = Json::obj([("audit", Json::obj([("score", Json::from(0.95)), ("bugs", Json::from(0))])), ("arr", Json::arr([Json::from(10), Json::from(25)])), ("new_only", Json::from(2)), ("new_two", Json::from(3))]);
        let cmp = compare_json_metrics(&b, &a);
        assert_eq!((cmp.missing_in_after, cmp.missing_in_before), (1, 2));
        assert!(cmp.deltas.iter().any(|(k, _, _, d)| k == "audit.score" && (*d - 0.15).abs() < 1e-4));
        assert!(cmp.deltas.iter().any(|(k, _, _, d)| k == "audit.bugs" && (*d + 2.0).abs() < 1e-4));
        assert!(cmp.deltas.iter().any(|(k, _, _, d)| k == "arr[1]" && (*d - 5.0).abs() < 1e-4));
        assert!(FORM_SHOTS.contains(&"curvature") && FORM_SHOTS.contains(&"stripes") && !FORM_SHOTS.contains(&"silhouette"));
        assert!(USAGE.contains("action") && USAGE.contains("diagnostic") && USAGE.contains("all"));
        let tmp = std::env::temp_dir().join(format!("examen-sight-snap-diff-{}", std::process::id()));
        let (base_dir, cur_dir) = (tmp.join("base"), tmp.join("cur"));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&base_dir).unwrap();
        std::fs::create_dir_all(&cur_dir).unwrap();
        let px_a = [40u8, 40, 40, 255].repeat(64);
        let mut px_b = px_a.clone();
        px_b[0..4].copy_from_slice(&[220, 40, 40, 255]);
        std::fs::write(base_dir.join("shot.png"), png::encode_rgba8(8, 8, &px_a, Level::Fastest)).unwrap();
        std::fs::write(cur_dir.join("shot.png"), png::encode_rgba8(8, 8, &px_b, Level::Fastest)).unwrap();
        std::fs::write(base_dir.join("metrics.json"), b.to_pretty()).unwrap();
        std::fs::write(cur_dir.join("metrics.json"), a.to_pretty()).unwrap();
        let rep = diff_directories(&base_dir, &cur_dir).expect("diff_directories");
        assert!(cur_dir.join("diff_shot.png").is_file() && cur_dir.join("sight_snap_diff.json").is_file());
        assert_eq!(at(&rep, "images.0.changed_px").and_then(Json::as_u64), Some(1));
        assert_eq!(at(&rep, "metrics.0.changed_metrics").and_then(Json::as_array).map(<[Json]>::len), Some(3));
        assert_eq!(at(&rep, "metrics.0.missing_in_after").and_then(Json::as_u64), Some(1));
        assert_eq!(at(&rep, "metrics.0.missing_in_before").and_then(Json::as_u64), Some(2));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
