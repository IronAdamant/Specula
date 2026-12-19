//! `disk_budget_check`: live check of the disk footprint budget, free-space floor, binary assets
//! over MCP, restart protection, review evidence and refusal cleanup (`docs/design/DISK.md`,
//! `docs/design/PROJECT_DATA.md`), ported from `scripts/disk_check.py`.

use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use specula_core::base64;
use specula_core::checksum::crc32;
use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;

use super::mcp::{body_json, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const MIB: usize = 1 << 20;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn set_age_secs(path: &Path, age_secs: u64) {
    let target = SystemTime::now()
        .checked_sub(Duration::from_secs(age_secs))
        .unwrap_or(UNIX_EPOCH);
    if let Ok(f) = std::fs::File::options().write(true).open(path) {
        let _ = f.set_modified(target);
    }
}

/// Solid RGB PNG encoded via `specula_core::png`.
pub fn solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    png::encode_rgba8(w, h, &rgba, Level::Fast)
}

/// Incompressible noisy PNG (deterministic LCG) so chunked uploads move real bytes.
pub fn noisy_png(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut x = seed;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        for _ in 0..3 {
            x = (x.wrapping_mul(1_103_515_245).wrapping_add(12_345)) & 0x7FFF_FFFF;
            rgba.push(((x >> 16) & 0xFF) as u8);
        }
        rgba.push(255);
    }
    png::encode_rgba8(w, h, &rgba, Level::Fast)
}

/// Deterministic mono PCM16 RIFF/WAVE square-wave tone.
pub fn wav_bytes(seconds: f64, rate: u32) -> Vec<u8> {
    let frames = (seconds * f64::from(rate)) as u32;
    let data_bytes = frames * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let hi = ((u64::from(i) * 440 * 2) / u64::from(rate)) % 2 == 1;
        let sample: i16 = if hi { 8000 } else { -8000 };
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Deterministic 1 m cube GLB with normals and solid base colour.
pub fn cube_glb(color: [f64; 3]) -> Vec<u8> {
    let faces: &[([f32; 3], [f32; 3], [f32; 3])] = &[
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let mut pb = Vec::new();
    let mut nb = Vec::new();
    let mut ib = Vec::new();
    let mut vcount = 0u16;
    let mut icount = 0u32;
    for &(n, u, v) in faces {
        let base = vcount;
        for (su, sv) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            for k in 0..3 {
                pb.extend_from_slice(&(0.5 * n[k] + 0.5 * su * u[k] + 0.5 * sv * v[k]).to_le_bytes());
                nb.extend_from_slice(&n[k].to_le_bytes());
            }
            vcount += 1;
        }
        for i in [base, base + 1, base + 2, base, base + 2, base + 3] {
            ib.extend_from_slice(&i.to_le_bytes());
            icount += 1;
        }
    }
    while !ib.len().is_multiple_of(4) {
        ib.push(0);
    }
    let pb_len = pb.len();
    let nb_len = nb.len();
    let mut binary = Vec::with_capacity(pb_len + nb_len + ib.len());
    binary.extend_from_slice(&pb);
    binary.extend_from_slice(&nb);
    binary.extend_from_slice(&ib);
    let doc = Json::obj([
        (
            "asset",
            Json::obj([
                ("version", Json::from("2.0")),
                ("generator", Json::from("disk.rs")),
            ]),
        ),
        ("scene", Json::Num(0.0)),
        ("scenes", Json::arr([Json::obj([("nodes", Json::arr([Json::Num(0.0)]))])])),
        (
            "nodes",
            Json::arr([Json::obj([
                ("mesh", Json::Num(0.0)),
                ("name", Json::from("cube")),
            ])]),
        ),
        (
            "meshes",
            Json::arr([Json::obj([(
                "primitives",
                Json::arr([Json::obj([
                    (
                        "attributes",
                        Json::obj([
                            ("POSITION", Json::Num(0.0)),
                            ("NORMAL", Json::Num(1.0)),
                        ]),
                    ),
                    ("indices", Json::Num(2.0)),
                    ("material", Json::Num(0.0)),
                ])]),
            )])]),
        ),
        (
            "materials",
            Json::arr([Json::obj([(
                "pbrMetallicRoughness",
                Json::obj([
                    (
                        "baseColorFactor",
                        Json::arr([color[0], color[1], color[2], 1.0].into_iter().map(Json::Num)),
                    ),
                    ("metallicFactor", Json::Num(0.0)),
                    ("roughnessFactor", Json::Num(0.7)),
                ]),
            )])]),
        ),
        ("buffers", Json::arr([Json::obj([("byteLength", Json::Num(binary.len() as f64))])])),
        (
            "bufferViews",
            Json::arr([
                Json::obj([
                    ("buffer", Json::Num(0.0)),
                    ("byteOffset", Json::Num(0.0)),
                    ("byteLength", Json::Num(pb_len as f64)),
                    ("target", Json::Num(34962.0)),
                ]),
                Json::obj([
                    ("buffer", Json::Num(0.0)),
                    ("byteOffset", Json::Num(pb_len as f64)),
                    ("byteLength", Json::Num(nb_len as f64)),
                    ("target", Json::Num(34962.0)),
                ]),
                Json::obj([
                    ("buffer", Json::Num(0.0)),
                    ("byteOffset", Json::Num((pb_len + nb_len) as f64)),
                    ("byteLength", Json::Num((icount * 2) as f64)),
                    ("target", Json::Num(34963.0)),
                ]),
            ]),
        ),
        (
            "accessors",
            Json::arr([
                Json::obj([
                    ("bufferView", Json::Num(0.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(f64::from(vcount))),
                    ("type", Json::from("VEC3")),
                    ("min", Json::arr([-0.5, -0.5, -0.5].into_iter().map(Json::Num))),
                    ("max", Json::arr([0.5, 0.5, 0.5].into_iter().map(Json::Num))),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(1.0)),
                    ("componentType", Json::Num(5126.0)),
                    ("count", Json::Num(f64::from(vcount))),
                    ("type", Json::from("VEC3")),
                ]),
                Json::obj([
                    ("bufferView", Json::Num(2.0)),
                    ("componentType", Json::Num(5123.0)),
                    ("count", Json::Num(f64::from(icount))),
                    ("type", Json::from("SCALAR")),
                ]),
            ]),
        ),
    ]);
    let mut j = doc.to_string().into_bytes();
    while !j.len().is_multiple_of(4) {
        j.push(b' ');
    }
    let total = 12 + 8 + j.len() + 8 + binary.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(j.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&j);
    out.extend_from_slice(&(binary.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\x00");
    out.extend_from_slice(&binary);
    out
}

fn make_junction(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

/// Resolves a world-relative review evidence reference (`evidence/<file>`).
pub fn in_evidence(ref_str: &str, world_dir: &Path) -> Option<PathBuf> {
    let rest = ref_str.strip_prefix("evidence/")?;
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    Some(world_dir.join("evidence").join(rest))
}

fn write_perf(path: &Path, pairs: &[(&str, i64)]) -> Result<(), String> {
    let mut text = String::from("[disk]\n");
    for (k, v) in pairs {
        text.push_str(&format!("{k} = {v}\n"));
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn engine_args(work: &Path, perf: &Path) -> Vec<String> {
    vec![
        "--headless".to_owned(),
        "--adapter".to_owned(),
        "integrated".to_owned(),
        "--captures".to_owned(),
        work.join("captures").to_string_lossy().into_owned(),
        "--cache".to_owned(),
        work.join("cache").to_string_lossy().into_owned(),
        "--assets".to_owned(),
        work.join("assets").to_string_lossy().into_owned(),
        "--worlds".to_owned(),
        work.join("worlds").to_string_lossy().into_owned(),
        "--saves".to_owned(),
        work.join("saves").to_string_lossy().into_owned(),
        "--perf".to_owned(),
        perf.to_string_lossy().into_owned(),
        "--lead".to_owned(),
        "disk-lead".to_owned(),
        "--lead".to_owned(),
        "lead2".to_owned(),
        "--lead".to_owned(),
        "ann".to_owned(),
    ]
}

fn upload_chunked(
    m: &mut Mcp,
    path: &str,
    data: &[u8],
    chunk: usize,
    stop_after: Option<usize>,
    expect_version: Option<u64>,
) -> Result<(String, usize), String> {
    let mut pairs = vec![
        ("path", Json::from(path)),
        ("bytes", Json::Num(data.len() as f64)),
        ("crc32", Json::from(format!("{:08x}", crc32(data)).as_str())),
    ];
    if let Some(ev) = expect_version {
        pairs.push(("expect_version", Json::Num(ev as f64)));
    }
    let u = m.json("project_upload", Json::obj(pairs))?;
    let uid = u
        .get("upload")
        .and_then(Json::as_str)
        .ok_or("project_upload missing upload id")?
        .to_owned();
    let mut off = 0usize;
    let mut sent = 0usize;
    while off < data.len() {
        if stop_after.is_some_and(|s| sent >= s) {
            return Ok((uid, off));
        }
        let end = (off + chunk).min(data.len());
        let piece = &data[off..end];
        let r = m.json(
            "project_upload",
            Json::obj([
                ("upload", Json::from(uid.as_str())),
                ("offset", Json::Num(off as f64)),
                ("data", Json::from(base64::encode(piece).as_str())),
                ("chunk_crc32", Json::Num(f64::from(crc32(piece)))),
            ]),
        )?;
        off = r.get("next_offset").and_then(Json::as_u64).unwrap_or(0) as usize;
        sent += 1;
    }
    Ok((uid, off))
}

fn pseudo_random_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.push((x >> 33) as u8);
    }
    out
}

fn make_work_dirs(w: &Path, subdirs: &[&str]) -> Result<(), String> {
    if w.exists() {
        remove_tree(w)?;
    }
    for d in subdirs {
        std::fs::create_dir_all(w.join(d)).map_err(|e| format!("{}: {e}", w.join(d).display()))?;
    }
    Ok(())
}

fn dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn phase_budget(t: &mut Tally<'_>, exe: &Path, port: u64, work: &Path, out: &Path) -> Result<Option<u64>, String> {
    t.cx.say("== 1. budget, warnings, pruning order, protection, scratch cleanup");
    let caps = work.join("captures");
    let old = caps.join("run-1000-4000000003");
    std::fs::create_dir_all(&old).map_err(|e| format!("{}: {e}", old.display()))?;
    let precious = work.join("precious");
    std::fs::create_dir_all(&precious).map_err(|e| format!("{}: {e}", precious.display()))?;
    std::fs::write(precious.join("thesis.docx"), vec![7u8; 4096]).map_err(|e| e.to_string())?;
    let mut seeded = Vec::new();
    for i in 0..4usize {
        let p = old.join(format!("old_{i}.png"));
        std::fs::write(&p, noisy_png(190, 175, (i + 1) as u64)).map_err(|e| e.to_string())?;
        set_age_secs(&p, 3600 * (10 - i as u64));
        seeded.push(p);
    }
    let made_j = make_junction(&old.join("link_out"), &precious);
    t.check(made_j, "a junction inside a capture run points outside the engine's roots");

    let scratch = caps.join("scratch");
    for (name, lease, keep) in [("ann-1-1000-1", 1, false), ("ann-2-1000-1", 2, true), ("their-results", 3, false)] {
        let d = scratch.join(name);
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        std::fs::write(d.join("out.bin"), vec![1u8; 50_000]).map_err(|e| e.to_string())?;
        let marker = Json::obj([
            ("lease", Json::Num(lease as f64)),
            ("owner", Json::from("ann")),
            ("ends_unix", Json::Num(now_unix().saturating_sub(7200) as f64)),
            ("keep", Json::Bool(keep)),
            ("pid", Json::Num(1.0)),
        ]);
        std::fs::write(d.join(".specula-lease"), marker.to_string()).map_err(|e| e.to_string())?;
    }
    let perf = work.join("perf_budget.toml");
    write_perf(&perf, &[("captures_mb", 1), ("free_floor_mb", 0), ("warn_percent", 50), ("scratch_grace_s", 60)])?;
    let args_own = engine_args(work, &perf);
    let args_ref: Vec<&str> = args_own.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port, &out.join("engine_budget.log"), &args_ref, &root())?;
    let avail = {
        let mut lead = eng.mcp("disk-lead")?;
        lead.hello("disk-lead", "lead", None)?;
        let mut a = eng.mcp("disk-ann")?;
        a.hello("ann", "builder", None)?;
        let st = lead.json(
            "disk_status",
            Json::obj([("detailed", Json::Bool(true)), ("measure", Json::Bool(true))]),
        )?;
        t.check(
            at(&st, "categories.captures").is_some(),
            "disk_status reports the engine's use by category",
        );
        let avail = at(&st, "volumes.0.available_mb").and_then(Json::as_u64);
        t.check(
            avail.is_some_and(|v| v > 0),
            format!("free space per volume from the OS ({avail:?} MB)"),
        );
        let info = lead.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?;
        t.check(
            at(&info, "disk.journal_binary_history_mb").is_some(),
            "engine_info.disk is there",
        );
        std::thread::sleep(Duration::from_millis(1500));
        a.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from("staging"))]))?;
        a.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("crate")),
                ("parent", Json::from("/staging")),
            ]),
        )?;
        let sub = a.json(
            "review_submit",
            Json::obj([
                ("title", Json::from("Crate")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging/crate")])),
                ("captures", Json::arr([Json::from(seeded[3].to_string_lossy().as_ref())])),
            ]),
        )?;
        t.check(
            sub.get("id").is_some() || sub.get("submission").is_some(),
            "a review submission names old_3.png",
        );
        std::thread::sleep(Duration::from_millis(1500));
        let mut warned = None;
        for _ in 0..3 {
            let j = body_json(&a.call(
                "sight_frame",
                Json::obj([("width", Json::Num(320.0)), ("height", Json::Num(240.0))]),
            )?)?;
            if let Some(w) = j.get("disk_warning") {
                warned = Some(w.clone());
            }
        }
        t.check(warned.is_none(), "small captures stay under the soft line: no warning");
        let tex = body_json(&a.call(
            "procgen_texture",
            Json::obj([
                ("file", Json::from("recipes/tex_crypt_stone.json")),
                ("size", Json::Num(256.0)),
                ("save", Json::Bool(true)),
                ("name", Json::from("crypt_stone")),
            ]),
        )?)?;
        let w = tex.get("disk_warning");
        t.check(
            w.is_some(),
            "the write that crossed the soft line answered a disk_warning",
        );
        if let Some(w) = w {
            let crossed_caps = w
                .get("crossed")
                .and_then(Json::as_array)
                .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some("captures")));
            t.check(
                text(w, "code") == Some("disk_budget") && crossed_caps && w.get("biggest").is_some(),
                "the warning is structured: code, crossed, biggest",
            );
        }
        let j2 = body_json(&a.call(
            "sight_frame",
            Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]),
        )?)?;
        t.check(j2.get("disk_warning").is_none(), "a session is told once");
        let mut b = eng.mcp("disk-bob")?;
        let jb = b.hello("bob", "builder", None)?;
        t.check(jb.get("disk_warning").is_some(), "every session hears it (bob's first call)");
        let mut c = eng.mcp("disk-carol")?;
        let sight = c.call(
            "sight_frame",
            Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]),
        )?;
        let first_is_img = sight
            .get("content")
            .and_then(Json::as_array)
            .and_then(|arr| arr.first())
            .and_then(|x| x.get("type"))
            .and_then(Json::as_str)
            == Some("image");
        let pkt = body_json(&sight)?;
        t.check(
            first_is_img && pkt.get("disk_warning").is_some(),
            "a session whose first call is sight_frame hears disk_warning on the packet",
        );
        c.close();

        for n in 0..5 {
            let _ = a.call(
                "procgen_texture",
                Json::obj([
                    ("file", Json::from("recipes/tex_crypt_stone.json")),
                    ("size", Json::Num(256.0)),
                    ("save", Json::Bool(true)),
                    ("name", Json::from(format!("crypt_stone_{n}").as_str())),
                ]),
            )?;
        }
        let _ = lead.json("disk_prune", Json::obj([("dry_run", Json::Bool(true))]))?;
        t.check(seeded[1..].iter().all(|p| p.exists()), "a dry run deletes nothing");
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline && seeded[0].exists() {
            std::thread::sleep(Duration::from_secs(1));
        }
        t.check(!seeded[0].exists(), "over budget, the walker pruned the oldest capture first");
        let _ = lead.json("disk_prune", Json::obj([] as [(&str, Json); 0]))?;
        t.check(seeded[3].exists(), "the capture a review submission names is never pruned");
        t.check(precious.join("thesis.docx").exists(), "nothing behind the junction was touched");
        t.check(!scratch.join("ann-1-1000-1").exists(), "expired scratch lease cleaned up");
        t.check(scratch.join("ann-2-1000-1").exists(), "scratch lease with keep: true stays");
        t.check(scratch.join("their-results").exists(), "forged marker in non-lease folder untouched");

        let lease = a.json(
            "lease_take",
            Json::obj([("kind", Json::from("scratch")), ("note", Json::from("disk check"))]),
        )?;
        let ld = PathBuf::from(text(&lease, "dir").unwrap_or(""));
        t.check(ld.join(".specula-lease").is_file(), "a new scratch lease carries its marker");
        let rel = a.json(
            "lease_release",
            Json::obj([
                ("id", lease.get("id").cloned().unwrap_or(Json::Null)),
                ("delete", Json::Bool(true)),
            ]),
        )?;
        t.check(
            !ld.exists() && rel.get("deleted_dirs").is_some(),
            "lease_release {delete: true} removes it",
        );
        let (fe, forced) = a.call_json("disk_prune", Json::obj([("free_mb", Json::Num(1.0))]))?;
        t.check(
            fe && text(&forced, "error") == Some("lead_only"),
            "only the lead may free more than the budget needs",
        );
        let (de, _) = lead.call_json("disk_prune", Json::obj([("dry_run", Json::Bool(true))]))?;
        let (ae, again) = lead.call_json("disk_prune", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            !de && ae && text(&again, "error") == Some("too_soon") && again.get("retry_after_s").is_some(),
            "a real prune starts the 10 s wait (too_soon); a dry run doesn't",
        );
        let st2 = lead.json("disk_status", Json::obj([("detailed", Json::Bool(true))]))?;
        t.check(
            at(&st2, "pruned.files").and_then(Json::as_u64).unwrap_or(0) > 0 && st2.get("prune_log").is_some(),
            "disk_status records what was pruned and why",
        );
        let _ = std::fs::write(out.join("status_budget.json"), st2.to_pretty());
        for mut m in [lead, a, b] {
            m.close();
        }
        avail
    };
    let _ = eng.stop()?;
    Ok(avail)
}

fn phase_floor(t: &mut Tally<'_>, exe: &Path, port: u64, work: &Path, out: &Path, available_mb: u64) -> Result<(), String> {
    t.cx.say("== 2. refused below the free-space floor");
    let perf = work.join("perf_floor.toml");
    let floor = available_mb + 10_240;
    write_perf(&perf, &[("free_floor_mb", floor as i64)])?;
    let mut args_own = engine_args(work, &perf);
    args_own.extend(["--lead".to_owned(), "floor-lead".to_owned()]);
    let args_ref: Vec<&str> = args_own.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port + 1, &out.join("engine_floor.log"), &args_ref, &root())?;
    {
        let mut a = eng.mcp("disk-floor")?;
        a.hello("ann", "builder", None)?;
        let mut fl = eng.mcp("disk-floor-lead")?;
        fl.hello("floor-lead", "lead", None)?;
        let (e, up) = a.call_json(
            "project_upload",
            Json::obj([
                ("path", Json::from("assets/textures/floor.png")),
                ("data", Json::from(base64::encode(&solid_png(8, 8, [9, 9, 9])).as_str())),
            ]),
        )?;
        t.check(e && text(&up, "error") == Some("disk_floor"), "project_upload refused below floor");
        t.check(
            up.get("floor_mb").and_then(Json::as_u64) == Some(floor)
                && up.get("available_mb").is_some()
                && up.get("what_to_delete").is_some(),
            "floor refusal carries numbers and what_to_delete",
        );
        let (e, ls) = a.call_json("lease_take", Json::obj([("kind", Json::from("scratch"))]))?;
        t.check(e && text(&ls, "error") == Some("disk_floor"), "lease_take scratch refused");
        let (e, sv) = a.call_json("save_write", Json::obj([("name", Json::from("floor"))]))?;
        t.check(e && text(&sv, "error") == Some("disk_floor"), "save_write refused");
        let (e, lb) = fl.call_json(
            "logic_build",
            Json::obj([("path", Json::from("games/ambulo")), ("check", Json::Bool(true))]),
        )?;
        t.check(e && text(&lb, "error") == Some("disk_floor"), "logic_build refused before Cargo runs");
        a.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("box"))]))?;
        for n in ["copy1", "copy2"] {
            let (e, ws) = a.call_json("world_save", Json::obj([("name", Json::from(n))]))?;
            t.check(
                e && text(&ws, "error") == Some("disk_floor") && !work.join("worlds").join(n).join("world.json").exists(),
                format!("world_save {n} refused below floor"),
            );
        }
        let f = a.call("sight_frame", Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
        let j = body_json(&f)?;
        let warns = j.get("warnings").map(Json::to_string).unwrap_or_default();
        let has_img = f
            .get("content")
            .and_then(Json::as_array)
            .is_some_and(|c| c.iter().any(|x| x.get("type").and_then(Json::as_str) == Some("image")));
        t.check(
            has_img && warns.contains("disk_floor") && at(&j, "image.path").is_some_and(Json::is_null),
            "sight_frame still answers its image inline, unsaved, saying disk_floor",
        );
        let st = a.json("disk_status", Json::obj([] as [(&str, Json); 0]))?;
        t.check(
            text(&st, "state") == Some("below_floor")
                && st.get("refused").and_then(Json::as_u64).unwrap_or(0) >= 4,
            "disk_status reports below_floor and refusal count",
        );
        let _ = std::fs::write(out.join("status_floor.json"), st.to_pretty());
        a.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn phase_binary(t: &mut Tally<'_>, exe: &Path, port: u64, work: &Path, out: &Path) -> Result<(), String> {
    t.cx.say("== 3. binary assets through the protocol");
    let perf = work.join("perf_binary.toml");
    write_perf(&perf, &[("free_floor_mb", 0)])?;
    let assets = work.join("assets");
    let token_file = out.join("ann.token");
    let args_own = engine_args(work, &perf);
    let args_ref: Vec<&str> = args_own.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port + 2, &out.join("engine_binary.log"), &args_ref, &root())?;
    {
        let mut a = eng.mcp("disk-up-1")?;
        a.hello("ann", "builder", Some(&token_file))?;
        let v1 = noisy_png(160, 120, 7);
        let path = "assets/textures/stone.png";
        let (uid, mut off) = upload_chunked(&mut a, path, &v1, 16 * 1024, Some(2), None)?;
        t.check(off > 0 && off < v1.len(), format!("upload interrupted after {off} of {} bytes", v1.len()));
        a.close();

        let mut a = eng.mcp("disk-up-2")?;
        a.hello("ann", "builder", Some(&token_file))?;
        let st = a.json("project_upload", Json::obj([("upload", Json::from(uid.as_str()))]))?;
        t.check(
            st.get("next_offset").and_then(Json::as_u64) == Some(off as u64)
                && st.get("complete").and_then(Json::as_bool) == Some(false),
            format!("new session resumes from next_offset {off}"),
        );
        let (e, bad) = a.call_json(
            "project_upload",
            Json::obj([
                ("upload", Json::from(uid.as_str())),
                ("offset", Json::Num(0.0)),
                ("data", Json::from(base64::encode(&v1[..100]).as_str())),
            ]),
        )?;
        t.check(
            e && text(&bad, "error") == Some("bad_offset")
                && bad.get("next_offset").and_then(Json::as_u64) == Some(off as u64),
            "wrong offset refused with next_offset",
        );
        let (e, badcrc) = a.call_json(
            "project_upload",
            Json::obj([
                ("upload", Json::from(uid.as_str())),
                ("offset", Json::Num(off as f64)),
                ("data", Json::from(base64::encode(&v1[off..off + 100]).as_str())),
                ("chunk_crc32", Json::Num(1.0)),
            ]),
        )?;
        t.check(e && text(&badcrc, "error") == Some("bad_crc"), "damaged chunk CRC-32 refused");
        while off < v1.len() {
            let end = (off + 48 * 1024).min(v1.len());
            let r = a.json(
                "project_upload",
                Json::obj([
                    ("upload", Json::from(uid.as_str())),
                    ("offset", Json::Num(off as f64)),
                    ("data", Json::from(base64::encode(&v1[off..end]).as_str())),
                ]),
            )?;
            off = r.get("next_offset").and_then(Json::as_u64).unwrap_or(0) as usize;
        }
        let done = a.json(
            "project_upload",
            Json::obj([("upload", Json::from(uid.as_str())), ("commit", Json::Bool(true))]),
        )?;
        t.check(
            done.get("version").and_then(Json::as_u64) == Some(1) && text(&done, "disk") == Some("written"),
            "committed: version 1, written to disk",
        );
        t.check(
            std::fs::read(assets.join("textures/stone.png")).ok().as_deref() == Some(v1.as_slice()),
            "file on disk matches uploaded bytes",
        );
        t.check(
            at(&done, "info.width").and_then(Json::as_u64) == Some(160),
            "PNG decoded (width 160)",
        );
        let rd = a.json("project_read", Json::obj([("path", Json::from(path))]))?;
        t.check(
            text(&rd, "kind") == Some("png")
                && rd.get("bytes").and_then(Json::as_u64) == Some(v1.len() as u64)
                && at(&rd, "info.height").and_then(Json::as_u64) == Some(120)
                && rd.get("data_base64").is_none(),
            "project_read answers metadata by default",
        );
        let chunk = a.json(
            "project_read",
            Json::obj([
                ("path", Json::from(path)),
                ("offset", Json::Num(1000.0)),
                ("length", Json::Num(4096.0)),
            ]),
        )?;
        let got_bytes = text(&chunk, "data_base64").and_then(|s| base64::decode(s).ok());
        t.check(
            got_bytes.as_deref() == Some(&v1[1000..5096])
                && chunk.get("next_offset").and_then(Json::as_u64) == Some(5096),
            "project_read returns requested byte chunk",
        );
        let lst = a.json("project_list", Json::obj([("kind", Json::from("png"))]))?;
        let found = lst.get("files").and_then(Json::as_array).is_some_and(|fs| {
            fs.iter()
                .any(|f| text(f, "path") == Some(path) && f.get("bytes").and_then(Json::as_u64) == Some(v1.len() as u64))
        });
        t.check(found, "project_list lists the PNG with its byte size");
        let hist = a.json("world_history", Json::obj([("response_format", Json::from("detailed"))]))?;
        let htxt = hist.to_string();
        t.check(
            htxt.contains("file_create") && htxt.len() < 64 * 1024,
            "journaled as a pointer, never the raw bytes",
        );

        let v2 = noisy_png(160, 120, 99);
        let (uid2, _) = upload_chunked(&mut a, path, &v2, 48 * 1024, None, Some(1))?;
        a.json("project_upload", Json::obj([("upload", Json::from(uid2.as_str())), ("commit", Json::Bool(true))]))?;
        let rd2 = a.json("project_read", Json::obj([("path", Json::from(path)), ("problems", Json::Bool(false))]))?;
        t.check(
            rd2.get("version").and_then(Json::as_u64) == Some(2)
                && std::fs::read(assets.join("textures/stone.png")).ok().as_deref() == Some(v2.as_slice()),
            "version 2 written",
        );
        let (e, stale) = a.call_json(
            "project_upload",
            Json::obj([
                ("path", Json::from(path)),
                ("data", Json::from(base64::encode(&v1).as_str())),
                ("expect_version", Json::Num(1.0)),
            ]),
        )?;
        t.check(
            e && text(&stale, "error") == Some("stale_version") && stale.get("conflict").is_some(),
            "stale expect_version refused with conflict help",
        );
        a.json("world_undo", Json::obj([("count", Json::Num(1.0))]))?;
        std::thread::sleep(Duration::from_millis(500));
        t.check(
            std::fs::read(assets.join("textures/stone.png")).ok().as_deref() == Some(v1.as_slice()),
            "world_undo restored version 1 bytes on disk",
        );
        let old = a.json(
            "project_read",
            Json::obj([
                ("path", Json::from(path)),
                ("version", Json::Num(2.0)),
                ("offset", Json::Num(0.0)),
                ("length", Json::Num(64.0)),
            ]),
        )?;
        t.check(
            text(&old, "data_base64").and_then(|s| base64::decode(s).ok()).as_deref() == Some(&v2[..64]),
            "project_read {version} reads earlier version bytes",
        );

        // Outside edit imported as `disk`.
        let human = solid_png(32, 32, [200, 40, 40]);
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(assets.join("textures/stone.png"), &human).map_err(|e| e.to_string())?;
        let mut seen_disk = false;
        for _ in 0..30 {
            let r = a.json("project_read", Json::obj([("path", Json::from(path))]))?;
            if text(&r, "modified_by") == Some("disk") {
                seen_disk = at(&r, "info.width").and_then(Json::as_u64) == Some(32);
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        t.check(seen_disk, "an outside edit was imported as disk");

        // Damaged PNG refused.
        let mut bad_png = solid_png(16, 16, [1, 2, 3]);
        let bi = bad_png.len().saturating_sub(20);
        bad_png[bi] ^= 0xFF;
        let (e, inv) = a.call_json(
            "project_upload",
            Json::obj([
                ("path", Json::from("assets/textures/broken.png")),
                ("data", Json::from(base64::encode(&bad_png).as_str())),
            ]),
        )?;
        t.check(
            e && text(&inv, "error") == Some("invalid") && inv.get("problems").is_some(),
            "damaged PNG refused",
        );
        t.check(!assets.join("textures/broken.png").exists(), "damaged PNG never reached disk");
        let (e, txt) = a.call_json(
            "project_write",
            Json::obj([("path", Json::from(path)), ("text", Json::from("hello"))]),
        )?;
        t.check(e && text(&txt, "error") == Some("binary_file"), "project_write refuses binary files");

        // Isolation between agents & content store repair.
        let mut b = eng.mcp("disk-up-bob")?;
        b.hello("bob", "builder", None)?;
        let mine = a.json(
            "project_upload",
            Json::obj([
                ("path", Json::from("assets/textures/mine.png")),
                ("bytes", Json::Num(v1.len() as f64)),
                ("crc32", Json::Num(f64::from(crc32(&v1)))),
            ]),
        )?;
        let mine_id = text(&mine, "upload").unwrap_or("").to_owned();
        let b_empty = b
            .json("disk_status", Json::obj([] as [(&str, Json); 0]))?
            .get("uploads")
            .and_then(Json::as_array)
            .is_none_or(<[Json]>::is_empty);
        let a_has = a
            .json("disk_status", Json::obj([] as [(&str, Json); 0]))?
            .get("uploads")
            .and_then(Json::as_array)
            .is_some_and(|u| !u.is_empty());
        t.check(b_empty && a_has, "disk_status lists only the caller's uploads");
        let (e1, ab) = b.call_json(
            "project_upload",
            Json::obj([("upload", Json::from(mine_id.as_str())), ("abort", Json::Bool(true))]),
        )?;
        let (e2, cm) = b.call_json(
            "project_upload",
            Json::obj([
                ("upload", Json::from(mine_id.as_str())),
                ("offset", Json::Num(0.0)),
                ("data", Json::from(base64::encode(&v1[..10]).as_str())),
            ]),
        )?;
        t.check(
            e1 && e2 && text(&ab, "error") == Some("upload_not_found") && text(&cm, "error") == Some("upload_not_found"),
            "another agent can't abort or continue an upload",
        );
        a.json("project_upload", Json::obj([("upload", Json::from(mine_id.as_str())), ("abort", Json::Bool(true))]))?;
        let _ = a.json("project_read", Json::obj([("path", Json::from(path))]))?;
        let t1 = Instant::now();
        let mut last_w = 0;
        for _ in 0..3 {
            let r = b.json("project_read", Json::obj([("path", Json::from(path))]))?;
            last_w = at(&r, "info.width").and_then(Json::as_u64).unwrap_or(0);
        }
        let avg = t1.elapsed().as_secs_f64() / 3.0;
        t.check(last_w == 32 && avg < 0.2, "metadata reads answer from cached checks");

        let small = solid_png(8, 8, [5, 5, 5]);
        let r = a.json(
            "project_upload",
            Json::obj([
                ("path", Json::from("assets/textures/small.png")),
                ("data", Json::from(base64::encode(&small).as_str())),
            ]),
        )?;
        let content_key = text(&r, "content").unwrap_or("").to_owned();
        let mut blob_path = None;
        for entry in std::fs::read_dir(work.join("cache/content")).into_iter().flatten().flatten() {
            let cand = entry.path().join(&content_key);
            if cand.exists() {
                blob_path = Some(cand);
                break;
            }
        }
        if let Some(blob) = blob_path {
            let mut damaged = small.clone();
            if let Some(last) = damaged.last_mut() {
                *last = b'X';
            }
            let _ = std::fs::write(&blob, &damaged);
            let _ = b.call_json(
                "project_read",
                Json::obj([
                    ("path", Json::from("assets/textures/small.png")),
                    ("problems", Json::Bool(false)),
                    ("bytes", Json::Bool(true)),
                ]),
            )?;
            let r2 = a.json(
                "project_upload",
                Json::obj([
                    ("path", Json::from("assets/textures/small2.png")),
                    ("data", Json::from(base64::encode(&small).as_str())),
                ]),
            )?;
            t.check(
                text(&r2, "content") == Some(content_key.as_str())
                    && std::fs::read(&blob).ok().as_deref() == Some(small.as_slice()),
                "damaged content is repaired by the next upload of the same bytes",
            );
        }
        b.close();

        // WAV and GLB single-call uploads.
        let w = wav_bytes(0.25, 22_050);
        let wv = a.json(
            "project_upload",
            Json::obj([
                ("path", Json::from("assets/sounds/bell.wav")),
                ("data", Json::from(base64::encode(&w).as_str())),
            ]),
        )?;
        t.check(at(&wv, "info.rate").and_then(Json::as_u64) == Some(22_050), "WAV uploaded and checked");
        let g = cube_glb([0.25, 0.75, 0.85]);
        let gl = a.json(
            "project_upload",
            Json::obj([
                ("path", Json::from("assets/models/cube.glb")),
                ("data", Json::from(base64::encode(&g).as_str())),
            ]),
        )?;
        t.check(at(&gl, "info.meshes").and_then(Json::as_u64) == Some(1), "GLB uploaded and imported");
        let mb = a.json("model_build", Json::obj([("recipe", Json::from("models/cube.glb"))]))?;
        t.check(mb.get("error").is_none(), "model_build loads uploaded GLB");
        a.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("model")),
                ("recipe", Json::from("models/cube.glb")),
                ("name", Json::from("cube")),
                ("position", Json::arr([0.0, 0.5, 0.0].into_iter().map(Json::Num))),
                ("rotation_deg", Json::arr([0.0, 30.0, 0.0].into_iter().map(Json::Num))),
            ]),
        )?;
        a.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("ground")),
                ("position", Json::arr([0.0, -0.05, 0.0].into_iter().map(Json::Num))),
                ("scale", Json::arr([6.0, 0.1, 6.0].into_iter().map(Json::Num))),
                ("color", Json::arr([0.35, 0.33, 0.3].into_iter().map(Json::Num))),
            ]),
        )?;
        let f = a.frame(Json::obj([
            ("width", Json::Num(640.0)),
            ("height", Json::Num(420.0)),
            ("eye", Json::arr([2.2, 1.8, 2.6].into_iter().map(Json::Num))),
            ("target", Json::arr([0.0, 0.4, 0.0].into_iter().map(Json::Num))),
        ]))?;
        let cap = text(&f, "image.path").map(PathBuf::from);
        t.check(cap.as_ref().is_some_and(|p| p.exists()), "captured uploaded cube model");
        if let Some(p) = cap {
            let _ = std::fs::copy(&p, out.join("uploaded_cube.png"));
            let pk = p.with_extension("json");
            if pk.exists() {
                let _ = std::fs::copy(&pk, out.join("uploaded_cube.json"));
            }
        }
        let (de, _) = a.call_json("project_delete", Json::obj([("path", Json::from("assets/sounds/bell.wav"))]))?;
        t.check(!de && !assets.join("sounds/bell.wav").exists(), "project_delete removes binary file");
        let st = a.json("disk_status", Json::obj([("detailed", Json::Bool(true))]))?;
        t.check(
            at(&st, "content_store.entries").and_then(Json::as_u64).unwrap_or(0) >= 3,
            "content store holds the versions",
        );
        let _ = std::fs::write(out.join("status_binary.json"), st.to_pretty());
        a.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn phase_restarts(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("== 4. restarts: what a review names survives; over budget for nothing prunes nothing");
    let w = out.join("work_restart");
    make_work_dirs(&w, &["assets", "captures", "cache", "worlds", "saves"])?;
    let old = w.join("captures/run-1000-4000000005");
    std::fs::create_dir_all(&old).map_err(|e| e.to_string())?;
    let oldpng = old.join("reviewed_old.png");
    std::fs::write(&oldpng, solid_png(16, 16, [1, 2, 3])).map_err(|e| e.to_string())?;
    set_age_secs(&oldpng, 7200);
    let p0 = w.join("p0.toml");
    write_perf(&p0, &[("free_floor_mb", 0)])?;
    let mut a0 = engine_args(&w, &p0);
    a0.extend(["--world".to_owned(), "revw".to_owned()]);
    let a0_ref: Vec<&str> = a0.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port, &out.join("engine_restart1.log"), &a0_ref, &root())?;
    {
        let mut a = eng.mcp("disk-rev")?;
        a.hello("ann", "builder", None)?;
        a.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from("staging"))]))?;
        a.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("crate")),
                ("parent", Json::from("/staging")),
            ]),
        )?;
        let f = a.frame(Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
        let frame_path = text(&f, "image.path").unwrap_or("").to_owned();
        a.json(
            "review_submit",
            Json::obj([
                ("title", Json::from("Crate")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging/crate")])),
                (
                    "captures",
                    Json::arr([
                        Json::from(oldpng.to_string_lossy().as_ref()),
                        Json::from(frame_path.as_str()),
                    ]),
                ),
            ]),
        )?;
        a.close();
    }
    let _ = eng.stop()?;
    t.check(w.join("worlds/revw/review.json").exists(), "review queue saved with the world");

    let now = now_unix();
    for k in 0..20u64 {
        let _ = std::fs::create_dir_all(w.join(format!("captures/run-{}-{}", now - 100 + k, 4_000_000_100 + k)));
    }
    let free_mb = specula_sys::disk::space(&w).map_or(10_240, |s| s.available >> 20);
    let p1 = w.join("p1.toml");
    write_perf(&p1, &[("free_floor_mb", (free_mb as f64 * 0.6) as i64), ("capture_min_age_s", 0)])?;
    let mut a1 = engine_args(&w, &p1);
    a1.extend(["--world".to_owned(), "revw".to_owned()]);
    let a1_ref: Vec<&str> = a1.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port + 1, &out.join("engine_restart2.log"), &a1_ref, &root())?;
    {
        let mut b = eng.mcp("disk-rev2")?;
        b.hello("bob", "builder", None)?;
        std::thread::sleep(Duration::from_secs(4));
        let sub = b.json("review_list", Json::obj([("id", Json::Num(1.0))]))?;
        let named: Vec<Option<PathBuf>> = sub
            .get("captures")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|c| text(c, "path").and_then(|p| in_evidence(p, &w.join("worlds/revw"))))
                    .collect()
            })
            .unwrap_or_default();
        t.check(
            named.len() == 2 && named.iter().all(|p| p.as_ref().is_some_and(|p| p.exists())),
            "after restart at low floor, both reviewed captures survive in world evidence",
        );
        b.close();
    }
    let _ = eng.stop()?;

    let big = w.join("worlds/big.bin");
    std::fs::write(&big, vec![0u8; 30 * MIB]).map_err(|e| e.to_string())?;
    let p2 = w.join("p2.toml");
    write_perf(&p2, &[("free_floor_mb", 0), ("total_mb", 20)])?;
    let a2 = engine_args(&w, &p2);
    let a2_ref: Vec<&str> = a2.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port + 2, &out.join("engine_restart3.log"), &a2_ref, &root())?;
    {
        let mut c = eng.mcp("disk-over")?;
        c.hello("cat", "builder", None)?;
        let f = c.frame(Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
        let fresh = PathBuf::from(text(&f, "image.path").unwrap_or(""));
        std::thread::sleep(Duration::from_secs(40));
        let st = c.json("disk_status", Json::obj([("detailed", Json::Bool(true))]))?;
        t.check(fresh.exists(), "over budget because of world files, fresh capture survives 40 s");
        t.check(st.get("warning").is_some(), "the engine warns instead");
        c.close();
    }
    let _ = eng.stop()?;
    let _ = std::fs::remove_file(&big);
    Ok(())
}

fn phase_evidence(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("== 5. review evidence lives with the world");
    let w = out.join("work_evidence");
    make_work_dirs(&w, &["assets", "captures", "cache", "worlds", "saves"])?;
    let p0 = w.join("p0.toml");
    write_perf(&p0, &[("free_floor_mb", 0), ("capture_min_age_s", 0)])?;
    let ev_a = w.join("worlds/alpha/evidence");
    let mut a0 = engine_args(&w, &p0);
    a0.extend(["--world".to_owned(), "alpha".to_owned()]);
    let a0_ref: Vec<&str> = a0.iter().map(String::as_str).collect();
    let (frame, s2_id) = {
        let mut eng = ProcEngine::start(exe, port, &out.join("engine_ev1.log"), &a0_ref, &root())?;
        let res = {
            let mut lead = eng.mcp("ev-lead")?;
            lead.hello("disk-lead", "lead", None)?;
            let mut a = eng.mcp("ev-ann")?;
            a.hello("ann", "builder", None)?;
            a.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from("staging"))]))?;
            a.json(
                "world_spawn",
                Json::obj([
                    ("shape", Json::from("cube")),
                    ("name", Json::from("crate")),
                    ("parent", Json::from("/staging")),
                ]),
            )?;
            let f = a.frame(Json::obj([("width", Json::Num(96.0)), ("height", Json::Num(64.0))]))?;
            let frame = PathBuf::from(text(&f, "image.path").unwrap_or(""));
            let packet = text(&f, "image.packet_path").unwrap_or("").to_owned();
            let s1 = a.json(
                "review_submit",
                Json::obj([
                    ("title", Json::from("Crate")),
                    ("kind", Json::from("asset")),
                    ("paths", Json::arr([Json::from("/staging/crate")])),
                    (
                        "captures",
                        Json::arr([Json::obj([
                            ("path", Json::from(frame.to_string_lossy().as_ref())),
                            ("packet", Json::from(packet.as_str())),
                        ])]),
                    ),
                ]),
            )?;
            let s2 = a.json(
                "review_submit",
                Json::obj([
                    ("title", Json::from("Crate again")),
                    ("kind", Json::from("asset")),
                    ("paths", Json::arr([Json::from("/staging/crate")])),
                    ("captures", Json::arr([Json::from(frame.to_string_lossy().as_ref())])),
                    ("supersedes", s1.get("id").cloned().unwrap_or(Json::Null)),
                ]),
            )?;
            let _ = a.json(
                "critique_add",
                Json::obj([(
                    "items",
                    Json::arr([Json::obj([
                        ("text", Json::from("too plain")),
                        ("severity", Json::from("warning")),
                        ("capture", Json::from(frame.to_string_lossy().as_ref())),
                        ("path", Json::from("/staging/crate")),
                    ])]),
                )]),
            )?;
            let s2_id = s2.get("id").and_then(Json::as_u64).unwrap_or(0);
            let sub = a.json("review_list", Json::obj([("id", Json::Num(s2_id as f64))]))?;
            let kept_ref = text(&sub, "captures.0.path").unwrap_or("");
            let kept = in_evidence(kept_ref, &w.join("worlds/alpha"));
            t.check(
                kept.as_ref().is_some_and(|p| std::fs::read(p).ok() == std::fs::read(&frame).ok()),
                format!("submission copies evidence into world folder ({kept_ref})"),
            );
            let pngs = dir_names(&ev_a).into_iter().filter(|n| n.ends_with(".png")).count();
            t.check(pngs == 1, "same PNG submitted twice is stored as one file");
            for bad_path in [
                root().join("docs/gallery/README.md").to_string_lossy().into_owned(),
                w.join("worlds/alpha/world.json").to_string_lossy().into_owned(),
                r"\\nohost\share\x.png".to_owned(),
            ] {
                let (e, bad) = a.call_json(
                    "review_submit",
                    Json::obj([
                        ("title", Json::from("x")),
                        ("kind", Json::from("asset")),
                        ("paths", Json::arr([Json::from("/staging/crate")])),
                        ("captures", Json::arr([Json::from(bad_path.as_str())])),
                    ]),
                )?;
                t.check(
                    e && text(&bad, "error") == Some("path_not_allowed"),
                    format!("refused as evidence: {bad_path}"),
                );
            }
            lead.json("world_save", Json::obj([("name", Json::from("alpha"))]))?;
            a.close();
            lead.close();
            (frame, s2_id)
        };
        let _ = eng.stop()?;
        res
    };
    t.check(w.join("worlds/alpha/review.json").exists(), "alpha's queue was saved");

    // Rewrite review.json to legacy capture paths to test migration on load.
    let old_run = w.join("captures/run-1000-4000000009");
    std::fs::create_dir_all(&old_run).map_err(|e| e.to_string())?;
    let legacy = old_run.join("legacy.png");
    let legacy_bytes = solid_png(12, 12, [9, 8, 7]);
    std::fs::write(&legacy, &legacy_bytes).map_err(|e| e.to_string())?;
    let gone = old_run.join("gone.png");
    let rj = w.join("worlds/alpha/review.json");
    let mut doc = Json::parse(&std::fs::read_to_string(&rj).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if let Json::Obj(ref mut top) = doc {
        for (k, v) in top.iter_mut() {
            if k == "submissions" {
                if let Json::Arr(subs) = v {
                    for s in subs.iter_mut() {
                        if let Some(Json::Arr(caps)) = s.get("captures").cloned().map(|mut c| {
                            if let Json::Arr(ref mut cs) = c {
                                for item in cs.iter_mut() {
                                    if let Json::Obj(ref mut m) = item {
                                        m.retain(|(mk, _)| mk != "packet");
                                        if let Some((_, pv)) = m.iter_mut().find(|(mk, _)| mk == "path") {
                                            *pv = Json::from(legacy.to_string_lossy().as_ref());
                                        }
                                    }
                                }
                            }
                            c
                        }) {
                            s.set("captures", Json::Arr(caps));
                        }
                    }
                }
            } else if k == "critiques" {
                if let Json::Arr(crits) = v {
                    for c in crits.iter_mut() {
                        c.set("capture", Json::from(gone.to_string_lossy().as_ref()));
                    }
                }
            }
        }
    }
    std::fs::write(&rj, doc.to_pretty()).map_err(|e| e.to_string())?;
    let now = now_unix();
    for k in 0..20u64 {
        let _ = std::fs::create_dir_all(w.join(format!("captures/run-{}-{}", now - 100 + k, 4_000_000_200 + k)));
    }
    let mut eng = ProcEngine::start(exe, port + 1, &out.join("engine_ev2.log"), &a0_ref, &root())?;
    {
        let mut a = eng.mcp("ev-ann2")?;
        a.hello("ann", "builder", None)?;
        let sub = a.json("review_list", Json::obj([("id", Json::Num(s2_id as f64))]))?;
        let migrated = text(&sub, "captures.0.path").and_then(|p| in_evidence(p, &w.join("worlds/alpha")));
        t.check(
            migrated.as_ref().is_some_and(|p| std::fs::read(p).ok().as_deref() == Some(legacy_bytes.as_slice())),
            "old queue capture migrated into evidence on load",
        );
        let crits = a.json("critique_list", Json::obj([] as [(&str, Json); 0]))?;
        let missing = crits
            .get("critiques")
            .and_then(Json::as_array)
            .is_some_and(|arr| arr.iter().any(|c| c.get("capture_missing").and_then(Json::as_bool) == Some(true)));
        t.check(missing, "missing reference is marked capture_missing");
        t.check(!old_run.exists(), "start-up run retention removed old run");
        let mut lead = eng.mcp("ev-lead2")?;
        lead.hello("lead2", "lead", None)?;
        lead.json("world_save", Json::obj([("name", Json::from("beta"))]))?;
        let loaded = lead.json("world_load", Json::obj([("name", Json::from("alpha"))]))?;
        t.check(
            loaded.get("warnings").is_some_and(|x| x.to_string().contains("missing")),
            "world_load warns about missing review evidence",
        );
        std::thread::sleep(Duration::from_millis(1500));
        lead.json("disk_prune", Json::obj([("free_mb", Json::Num(4096.0))]))?;
        t.check(!frame.exists(), "source capture in captures folder was pruned");
        let sub2 = lead.json("review_list", Json::obj([("id", Json::Num(s2_id as f64))]))?;
        let ev = text(&sub2, "captures.0.path").and_then(|p| in_evidence(p, &w.join("worlds/alpha")));
        t.check(
            ev.is_some_and(|p| p.exists()) && at(&sub2, "captures.0.missing").and_then(Json::as_bool) != Some(true),
            "after world_load and prune, reviewed capture stays in alpha's evidence",
        );
        a.close();
        lead.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn phase_robustness(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("== 6. evidence survives an unreadable queue and a copy; copies stay off the engine thread");
    let w = out.join("work_robust");
    make_work_dirs(&w, &["assets", "captures", "cache", "worlds", "saves"])?;
    let p0 = w.join("p0.toml");
    write_perf(&p0, &[("free_floor_mb", 0), ("capture_min_age_s", 0)])?;
    let mut a0 = engine_args(&w, &p0);
    a0.extend(["--world".to_owned(), "w1".to_owned()]);
    let a0_ref: Vec<&str> = a0.iter().map(String::as_str).collect();
    {
        let mut eng = ProcEngine::start(exe, port, &out.join("engine_rb1.log"), &a0_ref, &root())?;
        let mut a = eng.mcp("rb-ann")?;
        a.hello("ann", "builder", None)?;
        a.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from("staging"))]))?;
        let f = a.frame(Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
        let frame = text(&f, "image.path").unwrap_or("").to_owned();
        a.json(
            "review_submit",
            Json::obj([
                ("title", Json::from("Crate")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging")])),
                ("captures", Json::arr([Json::from(frame.as_str())])),
            ]),
        )?;
        a.json("world_save", Json::obj([] as [(&str, Json); 0]))?;
        a.close();
        let _ = eng.stop()?;
    }
    let wd = w.join("worlds/w1");
    let before = dir_names(&wd.join("evidence"));
    for name in &before {
        set_age_secs(&wd.join("evidence").join(name), 7200);
    }
    let w2 = w.join("worlds2");
    super::mcp::copy_tree(&wd, &w2.join("w1"))?;
    let rj = wd.join("review.json");
    let mut doc = Json::parse(&std::fs::read_to_string(&rj).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let fmt = format!("{}2", text(&doc, "format").unwrap_or(""));
    doc.set("format", Json::from(fmt.as_str()));
    std::fs::write(&rj, doc.to_pretty()).map_err(|e| e.to_string())?;
    {
        let _eng = ProcEngine::start(exe, port + 1, &out.join("engine_rb2.log"), &a0_ref, &root())?;
        std::thread::sleep(Duration::from_secs(8));
    }
    let after = dir_names(&wd.join("evidence"));
    let set_aside = dir_names(&wd).iter().any(|n| n.starts_with("review.json.unreadable-"));
    t.check(
        !before.is_empty() && after == before && set_aside,
        "unreadable queue set aside keeps all its evidence",
    );

    let mut args2 = engine_args(&w, &p0);
    if let Some(i) = args2.iter().position(|x| x == "--worlds") {
        args2[i + 1] = w2.to_string_lossy().into_owned();
    }
    args2.extend(["--world".to_owned(), "w1".to_owned()]);
    let a2_ref: Vec<&str> = args2.iter().map(String::as_str).collect();
    {
        let mut eng = ProcEngine::start(exe, port + 2, &out.join("engine_rb3.log"), &a2_ref, &root())?;
        let mut b = eng.mcp("rb-bob")?;
        b.hello("bob", "builder", None)?;
        std::thread::sleep(Duration::from_secs(3));
        let sub = b.json("review_list", Json::obj([("id", Json::Num(1.0))]))?;
        let ref_s = text(&sub, "captures.0.path").unwrap_or("");
        let f = in_evidence(ref_s, &w2.join("w1"));
        t.check(
            f.is_some_and(|p| p.exists()) && at(&sub, "captures.0.missing").and_then(Json::as_bool) != Some(true),
            "copied world keeps its own evidence",
        );
        b.close();
        let _ = eng.stop()?;
    }

    // 32 critiques naming two 16 MiB files: copied once, off the engine thread.
    let mut abig = engine_args(&w, &p0);
    abig.extend(["--world".to_owned(), "big".to_owned()]);
    let abig_ref: Vec<&str> = abig.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port + 3, &out.join("engine_rb4.log"), &abig_ref, &root())?;
    {
        let mut a = eng.mcp("rb-ann2")?;
        a.hello("ann", "lead", None)?;
        let f = a.frame(Json::obj([("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
        let run = PathBuf::from(text(&f, "image.path").unwrap_or(""))
            .parent()
            .unwrap_or(&w)
            .to_path_buf();
        let (big, big2) = (run.join("big.bin"), run.join("big2.bin"));
        std::fs::write(&big, pseudo_random_bytes(16 * MIB, 1)).map_err(|e| e.to_string())?;
        std::fs::write(&big2, pseudo_random_bytes(16 * MIB, 2)).map_err(|e| e.to_string())?;
        let mut b = eng.mcp("rb-bob2")?;
        b.hello("bob", "builder", None)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let poller = std::thread::spawn(move || -> f64 {
            let mut max_s = 0.0f64;
            while !stop_bg.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                let _ = b.json("world_list", Json::obj([] as [(&str, Json); 0]));
                max_s = max_s.max(t0.elapsed().as_secs_f64());
            }
            b.close();
            max_s
        });
        std::thread::sleep(Duration::from_millis(500));
        let items: Vec<Json> = (0..32)
            .map(|i| {
                Json::obj([
                    ("text", Json::from(format!("d{i}").as_str())),
                    ("severity", Json::from("warning")),
                    ("source", Json::from("ann")),
                    ("packet", Json::from(big.to_string_lossy().as_ref())),
                    ("capture", Json::from(big2.to_string_lossy().as_ref())),
                ])
            })
            .collect();
        let (e, _) = a.call_json("critique_add", Json::obj([("items", Json::Arr(items))]))?;
        std::thread::sleep(Duration::from_millis(500));
        stop.store(true, Ordering::Relaxed);
        let max_lat = poller.join().unwrap_or(999.0);
        t.check(!e && max_lat < 1.0, format!("copying evidence never blocks world_list (max {max_lat:.3} s)"));

        let mut fresh_items = Vec::new();
        for i in 0..5u64 {
            let f3 = run.join(format!("fresh{i}.bin"));
            std::fs::write(&f3, pseudo_random_bytes(15 * MIB, 10 + i)).map_err(|e| e.to_string())?;
            fresh_items.push(Json::obj([
                ("text", Json::from(format!("x{i}").as_str())),
                ("severity", Json::from("warning")),
                ("source", Json::from("ann")),
                ("packet", Json::from(f3.to_string_lossy().as_ref())),
            ]));
        }
        let (e, r) = a.call_json("critique_add", Json::obj([("items", Json::Arr(fresh_items))]))?;
        t.check(e && text(&r, "error") == Some("evidence_budget"), "one call copies at most 64 MiB");
        let (e, _) = a.call_json("world_save", Json::obj([("name", Json::from("big2"))]))?;
        t.check(!e, "world_save under a new name answers");
        a.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

fn phase_refusals(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path) -> Result<(), String> {
    t.cx.say("== 7. refused reviews leave nothing behind; playtest evidence capped; recordings measured");
    let w = out.join("work_refusals");
    make_work_dirs(&w, &["assets", "captures", "cache", "worlds", "saves", "cwd"])?;
    let p0 = w.join("p0.toml");
    write_perf(&p0, &[("free_floor_mb", 0), ("capture_min_age_s", 0)])?;
    let ev = w.join("worlds/gamma/evidence");
    let cwd = w.join("cwd");
    let mut a0 = engine_args(&w, &p0);
    a0.extend(["--world".to_owned(), "gamma".to_owned()]);
    let a0_ref: Vec<&str> = a0.iter().map(String::as_str).collect();
    let mut eng = ProcEngine::start(exe, port, &out.join("engine_refusals.log"), &a0_ref, &cwd)?;
    {
        let mut a = eng.mcp("rf-ann")?;
        a.hello("ann", "builder", None)?;
        a.json("world_spawn", Json::obj([("shape", Json::from("group")), ("name", Json::from("staging"))]))?;
        a.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from("crate")),
                ("parent", Json::from("/staging")),
            ]),
        )?;
        let mut frames = Vec::new();
        for i in 0..4 {
            let f = a.frame(Json::obj([
                ("width", Json::Num(f64::from(64 + 8 * i))),
                ("height", Json::Num(64.0)),
            ]))?;
            frames.push(PathBuf::from(text(&f, "image.path").unwrap_or("")));
        }
        let kept = a.json(
            "review_submit",
            Json::obj([
                ("title", Json::from("Kept")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging/crate")])),
                ("captures", Json::arr([Json::from(frames[3].to_string_lossy().as_ref())])),
            ]),
        )?;
        let before = dir_names(&ev);
        t.check(before.len() == 1, "accepted submission keeps its one copy");
        let (e, _) = a.call_json(
            "review_submit",
            Json::obj([
                ("title", Json::from("x")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging/crate")])),
                ("captures", Json::arr([Json::from(frames[0].to_string_lossy().as_ref())])),
                ("bogus", Json::Num(1.0)),
            ]),
        )?;
        t.check(e && dir_names(&ev) == before, "bad argument copies nothing");
        let (e, r) = a.call_json(
            "review_submit",
            Json::obj([
                ("title", Json::from("x")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging/crate")])),
                (
                    "captures",
                    Json::arr(frames[..3].iter().map(|p| Json::from(p.to_string_lossy().as_ref()))),
                ),
                ("journal", Json::arr([Json::Num(424_242.0)])),
            ]),
        )?;
        let orphans1: Vec<String> = dir_names(&ev).into_iter().filter(|n| !before.contains(n)).collect();
        t.check(
            e && text(&r, "error") == Some("journal_not_found") && orphans1.len() == 3,
            "journal_not_found after copying 3 files",
        );
        let fresh = a.frame(Json::obj([("width", Json::Num(100.0)), ("height", Json::Num(72.0))]))?;
        let fresh_p = PathBuf::from(text(&fresh, "image.path").unwrap_or(""));
        let gone_p = fresh_p.parent().unwrap_or(&w).join("gone.png");
        let (e, _) = a.call_json(
            "review_submit",
            Json::obj([
                ("title", Json::from("x")),
                ("kind", Json::from("asset")),
                ("paths", Json::arr([Json::from("/staging/crate")])),
                (
                    "captures",
                    Json::arr([
                        Json::from(fresh_p.to_string_lossy().as_ref()),
                        Json::from(gone_p.to_string_lossy().as_ref()),
                    ]),
                ),
            ]),
        )?;
        let orphans: Vec<String> = dir_names(&ev).into_iter().filter(|n| !before.contains(n)).collect();
        t.check(e && orphans.len() == 4, "later missing file leaves 4th orphan before collection");
        for n in &orphans {
            set_age_secs(&ev.join(n), 7200);
        }
        let deadline = Instant::now() + Duration::from_secs(150);
        while Instant::now() < deadline && orphans.iter().any(|n| ev.join(n).exists()) {
            std::thread::sleep(Duration::from_secs(2));
        }
        let left = dir_names(&ev);
        t.check(
            !orphans.iter().any(|n| left.contains(n)),
            "collection removed every orphan from refused calls",
        );
        let sub = a.json("review_list", Json::obj([("id", kept.get("id").cloned().unwrap_or(Json::Null))]))?;
        let k = text(&sub, "captures.0.path").and_then(|p| in_evidence(p, &w.join("worlds/gamma")));
        t.check(k.is_some_and(|p| p.exists()) && left == before, "accepted submission's copy stays");

        let big = frames[0].parent().unwrap_or(&w).join("big.png");
        let mut big_bytes = solid_png(8, 8, [1, 2, 3]);
        big_bytes.extend_from_slice(&pseudo_random_bytes(5 * MIB, 77));
        std::fs::write(&big, &big_bytes).map_err(|e| e.to_string())?;
        let spec = Json::obj([
            ("name", Json::from("evidence_cap")),
            ("ticks", Json::Num(4.0)),
            (
                "steps",
                Json::arr([
                    Json::obj([
                        ("at", Json::Num(1.0)),
                        ("call", Json::from("review_submit")),
                        (
                            "args",
                            Json::obj([
                                ("title", Json::from("big")),
                                ("kind", Json::from("asset")),
                                ("paths", Json::arr([Json::from("/staging/crate")])),
                                ("captures", Json::arr([Json::from(big.to_string_lossy().as_ref())])),
                            ]),
                        ),
                        ("expect_error", Json::from("evidence_budget")),
                    ]),
                    Json::obj([
                        ("at", Json::Num(2.0)),
                        ("call", Json::from("review_submit")),
                        (
                            "args",
                            Json::obj([
                                ("title", Json::from("small")),
                                ("kind", Json::from("asset")),
                                ("paths", Json::arr([Json::from("/staging/crate")])),
                                ("captures", Json::arr([Json::from(frames[1].to_string_lossy().as_ref())])),
                            ]),
                        ),
                        ("expect", Json::obj([("id", Json::obj([("exists", Json::Bool(true))]))])),
                    ]),
                ]),
            ),
        ]);
        let rep = a.json(
            "playtest_run",
            Json::obj([
                ("spec", spec),
                ("record", Json::from("evidence_cap.json")),
                ("wait_s", Json::Num(20.0)),
            ]),
        )?;
        t.check(
            text(&rep, "status") == Some("passed"),
            "playtest step with 5 MiB capture refused (evidence_budget), small one kept",
        );
        let replay = cwd.join("playtests/evidence_cap.json");
        std::thread::sleep(Duration::from_secs(1));
        let st = a.json(
            "disk_status",
            Json::obj([("detailed", Json::Bool(true)), ("measure", Json::Bool(true))]),
        )?;
        let rec_files = at(&st, "categories.recordings.files").and_then(Json::as_u64).unwrap_or(0);
        let rec_mb = at(&st, "categories.recordings.mb").and_then(Json::as_f64).unwrap_or(0.0);
        t.check(
            replay.is_file() && (rec_files >= 1 || rec_mb > 0.0),
            "playtest replay counted under recordings",
        );
        let mut lead = eng.mcp("rf-lead")?;
        lead.hello("disk-lead", "lead", None)?;
        lead.json("disk_prune", Json::obj([("free_mb", Json::Num(4096.0))]))?;
        t.check(replay.is_file(), "prune never takes a replay");
        lead.close();
        a.close();
    }
    let _ = eng.stop()?;
    Ok(())
}

pub fn disk_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    let work = out.join("work");
    make_work_dirs(
        &work,
        &[
            "assets/textures",
            "assets/models",
            "assets/sounds",
            "assets/recipes",
            "captures",
            "cache",
            "worlds",
            "saves",
        ],
    )?;
    let sep = root().join("games/sepulcra/assets");
    std::fs::copy(sep.join("style.json"), work.join("assets/style.json"))
        .map_err(|e| format!("copy style.json: {e}"))?;
    std::fs::copy(
        sep.join("recipes/tex_crypt_stone.json"),
        work.join("assets/recipes/tex_crypt_stone.json"),
    )
    .map_err(|e| format!("copy tex_crypt_stone.json: {e}"))?;

    let port = cx.port;
    let mut t = Tally::new(cx);
    if let Some(avail) = phase_budget(&mut t, &exe, port, &work, &out)? {
        phase_floor(&mut t, &exe, port, &work, &out, avail)?;
    }
    phase_binary(&mut t, &exe, port, &work, &out)?;
    phase_restarts(&mut t, &exe, port + 3, &out)?;
    phase_evidence(&mut t, &exe, port + 6, &out)?;
    phase_robustness(&mut t, &exe, port + 3, &out)?;
    phase_refusals(&mut t, &exe, port + 7, &out)?;
    t.finish("disk budget, free-space floor, binary uploads, evidence and refusal cleanup verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_png_wav_and_cube_glb_fixtures() {
        let s = solid_png(8, 8, [10, 20, 30]);
        let decoded = png::decode(&s).unwrap();
        assert_eq!((decoded.width, decoded.height), (8, 8));

        let n = noisy_png(16, 16, 7);
        let decoded_n = png::decode(&n).unwrap();
        assert_eq!((decoded_n.width, decoded_n.height), (16, 16));

        let w = wav_bytes(0.1, 22_050);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 2205 * 2);

        let g = cube_glb([0.25, 0.75, 0.85]);
        let (doc, bin, wrong) = super::super::export::read_glb(&g);
        assert!(wrong.is_empty(), "{wrong:?}");
        let (facts, inside) = super::super::export::glb_facts(&doc, &bin);
        assert!(inside.is_empty(), "{inside:?}");
        assert_eq!((facts.triangles, facts.vertices), (12, 24));
    }

    #[test]
    fn parses_world_relative_evidence_refs_only() {
        let wd = Path::new("/worlds/alpha");
        assert_eq!(
            in_evidence("evidence/abc.png", wd),
            Some(wd.join("evidence").join("abc.png"))
        );
        assert_eq!(in_evidence("evidence/sub/abc.png", wd), None);
        assert_eq!(in_evidence("/abs/abc.png", wd), None);
        assert_eq!(in_evidence("evidence/", wd), None);
    }
}
