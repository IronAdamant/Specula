//! `audio_check`: live check of audio (docs/design/AUDIO.md), ported from `scripts/audio_check.py`.
//!
//! 1. Runs `cargo test --release -j 4 -p specula-audio --test vorbis --test streaming --test sepulcra_music`.
//! 2. Starts release `sepulcra` windowed on the integrated GPU with real audio on a copy of its
//!    assets, verifies `audio_settings` and Sepulcra's 3 duck rules, uploads the 4 Vorbis fixtures
//!    via `project_upload`, decodes them with `audio_preview` against ffmpeg's 16-bit PCM WAV
//!    references, and previews `map1.json`, `victory.json`, and `defeat.json`.
//! 3. Plays a centre run at speed 2: confirms `map1` streams on the music bus, effects play
//!    (>= 20), music integrated loudness is in `[-34, -27]` LUFS, effects p90 stands >= 3 LU above
//!    music p50, no clipping/overs/starvation, true peak <= 0.5 dBTP, audio CPU < 5%, and measures
//!    GPU p95 median over 3 captures of 240 frames.
//! 4. Plays an undefended run until lost: confirms `defeat` sound on `voice`, `defeat` stream on
//!    `music`, music ducks >= 6 LU under the sting, and still zero starvation/clipping.
//! 5. Runs the same centre run with `--audio off` and checks GPU p95 with audio is no worse than
//!    without (within `max(1.5, 0.2 * off)` ms).

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use specula_core::base64;
use specula_core::Json;

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const AGENT: &str = "audio-checker";
const RUN_SECONDS: f64 = 45.0;
const FIXTURES: [&str; 4] = [
    "sweep_mono_22k",
    "stereo_48k",
    "surround_6ch",
    "loud_32k_q10",
];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn db(x: f64) -> f64 {
    if x > 0.0 {
        20.0 * x.log10()
    } else {
        f64::NEG_INFINITY
    }
}

fn percentile(values: &[f64], q: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let idx = ((q * v.len() as f64) as usize).min(v.len() - 1);
    Some(v[idx])
}

/// Parses `(sample_rate, channels, frames, peak)` from a 16-bit PCM WAV reference file.
fn parse_ref_wav(bytes: &[u8]) -> Result<(u32, u16, usize, f64), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF WAVE file".to_owned());
    }
    let mut i = 12usize;
    let mut rate = 0u32;
    let mut ch = 0u16;
    let mut data: Option<&[u8]> = None;
    while i + 8 <= bytes.len() {
        let cid = &bytes[i..i + 4];
        let size = u32::from_le_bytes([
            bytes[i + 4],
            bytes[i + 5],
            bytes[i + 6],
            bytes[i + 7],
        ]) as usize;
        let start = i + 8;
        let end = start.saturating_add(size).min(bytes.len());
        let Some(payload) = bytes.get(start..end) else {
            break;
        };
        if cid == b"fmt " && payload.len() >= 8 {
            ch = u16::from_le_bytes([payload[2], payload[3]]);
            rate = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
        } else if cid == b"data" {
            data = Some(payload);
        }
        i = start.saturating_add(size).saturating_add(size & 1);
    }
    let data = data.ok_or_else(|| "WAV missing data chunk".to_owned())?;
    if ch == 0 || rate == 0 {
        return Err("WAV missing valid fmt chunk".to_owned());
    }
    let mut peak = 0i32;
    let mut count = 0usize;
    for pair in data.as_chunks::<2>().0 {
        let s = i32::from(i16::from_le_bytes(*pair));
        peak = peak.max(s.abs());
        count += 1;
    }
    Ok((rate, ch, count / usize::from(ch), peak as f64 / 32768.0))
}

fn ref_wav(path: &Path) -> Result<(u32, u16, usize, f64), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_ref_wav(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn upload(m: &mut Mcp, path: &str, data: &[u8]) -> Result<Json, String> {
    m.json(
        "project_upload",
        Json::obj([
            ("path", Json::from(path)),
            ("data", Json::Str(base64::encode(data))),
        ]),
    )
}

fn start_sepulcra(
    exe: &Path,
    port: u64,
    out: &Path,
    assets: &Path,
    audio: Option<&str>,
    label: &str,
) -> Result<ProcEngine, String> {
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out
        .join(format!("captures-{label}"))
        .to_string_lossy()
        .into_owned();
    let mut args = vec![
        "--adapter",
        ADAPTER,
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--lead",
        AGENT,
        "--max-fps",
        "60",
    ];
    if let Some(mode) = audio {
        args.extend(["--audio", mode]);
    }
    args.extend(["--", "--seed", "7", "--title", "off", "--intro", "off"]);
    ProcEngine::start(exe, port, &out.join(format!("engine-{label}.log")), &args, out)
}

type CentreSample = (Option<f64>, Option<f64>);

fn centre_run(m: &mut Mcp, seconds: f64, sample: bool) -> Result<Vec<CentreSample>, String> {
    m.call(
        "play_new",
        Json::obj([("seed", Json::from("7")), ("layout", Json::from("centre"))]),
    )?;
    m.call("time_control", Json::obj([("action", Json::from("resume"))]))?;
    m.call(
        "time_control",
        Json::obj([("action", Json::from("scale")), ("scale", Json::Num(2.0))]),
    )?;
    let mut samples = Vec::new();
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < end {
        if sample {
            let lv = m.json(
                "audio_levels",
                Json::obj([
                    ("window_s", Json::Num(0.4)),
                    ("buses", Json::arr([Json::from("music"), Json::from("sfx")])),
                ]),
            )?;
            samples.push((
                at(&lv, "buses.music.momentary_lufs").and_then(Json::as_f64),
                at(&lv, "buses.sfx.momentary_lufs").and_then(Json::as_f64),
            ));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(samples)
}

fn measure_gpu(m: &mut Mcp, label: &str, runs: usize) -> Result<Json, String> {
    let mut p95s: Vec<f64> = Vec::new();
    let mut means: Vec<Json> = Vec::new();
    for i in 0..runs {
        let cap = m.json(
            "perf_capture",
            Json::obj([
                ("frames", Json::Num(240.0)),
                ("trace", Json::Bool(false)),
                ("label", Json::Str(format!("audio_{label}_{i}"))),
            ]),
        )?;
        if let Some(p95) = at(&cap, "gpu_ms.p95").and_then(Json::as_f64) {
            p95s.push(p95);
            means.push(at(&cap, "gpu_ms.mean").cloned().unwrap_or(Json::Null));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let med = percentile(&p95s, 0.5);
    Ok(Json::obj([
        ("p95", med.map_or(Json::Null, Json::Num)),
        ("p95s", Json::arr(p95s.into_iter().map(Json::Num))),
        ("means", Json::Arr(means)),
    ]))
}

fn run_decoder_tests(out: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    t.cx.say("1. decoder fixtures, streaming and music (cargo test --release)");
    let output = Command::new("cargo")
        .args([
            "test",
            "--release",
            "-j",
            "4",
            "-p",
            "specula-audio",
            "--test",
            "vorbis",
            "--test",
            "streaming",
            "--test",
            "sepulcra_music",
        ])
        .current_dir(root())
        .output()
        .map_err(|e| format!("running specula-audio cargo tests: {e}"))?;
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    combined.push_str(&String::from_utf8_lossy(&output.stderr));
    let log_path = out.join("cargo-test.log");
    std::fs::write(&log_path, &combined).map_err(|e| format!("{}: {e}", log_path.display()))?;
    let passed: Vec<&str> = combined
        .lines()
        .filter(|l| l.starts_with("test result:"))
        .collect();
    let ok = output.status.success()
        && !passed.is_empty()
        && passed.iter().all(|l| l.contains(" 0 failed"));
    let label = if passed.is_empty() {
        "no result".to_owned()
    } else {
        passed.join("; ")
    };
    t.check(ok, format!("cargo test: {label}"));
    Ok(())
}

fn run_with_audio(m: &mut Mcp, t: &mut Tally<'_>, summary: &mut Json) -> Result<Option<f64>, String> {
    let fixtures_dir = root()
        .join("crates")
        .join("specula-audio")
        .join("tests")
        .join("data")
        .join("vorbis");
    let settings = m.json("audio_settings", empty_obj())?;
    t.check(
        settings.get("enabled").and_then(Json::as_bool) == Some(true),
        "the engine's audio is on (windowed default)",
    );
    let ducks = settings.get("ducks").and_then(Json::as_array).map_or(&[][..], |a| a);
    let duck_desc: Vec<String> = ducks
        .iter()
        .map(|d| {
            format!(
                "({:?}, {:?}, {:?})",
                text(d, "source"),
                text(d, "target"),
                d.get("depth_db")
            )
        })
        .collect();
    t.check(
        ducks.len() == 3 && ducks.iter().all(|d| text(d, "set_by") == Some("sepulcra")),
        format!("Sepulcra set its duck rules: [{}]", duck_desc.join(", ")),
    );

    // 2. Vorbis fixtures through project_upload + audio_preview.
    let mut previews: Vec<(String, Json)> = Vec::new();
    for name in FIXTURES {
        let rel = format!("assets/music/fixture_{name}.ogg");
        let ogg_path = fixtures_dir.join(format!("{name}.ogg"));
        let ogg_bytes = std::fs::read(&ogg_path).map_err(|e| format!("{}: {e}", ogg_path.display()))?;
        let up = upload(m, &rel, &ogg_bytes)?;
        let p = m.json("audio_preview", Json::obj([("path", Json::from(rel.as_str()))]))?;
        let (rate, ch, frames, peak) = ref_wav(&fixtures_dir.join(format!("{name}.ref.wav")))?;
        previews.push((
            name.to_owned(),
            Json::obj([
                ("upload", up.get("info").cloned().unwrap_or(Json::Null)),
                ("preview", p.clone()),
            ]),
        ));
        let want_s = frames as f64 / f64::from(rate);
        let got_s = p.get("seconds").and_then(Json::as_f64).unwrap_or(-1.0);
        let bad_packets = p.get("bad_packets").and_then(Json::as_u64).unwrap_or(u64::MAX);
        t.check(
            (got_s - want_s).abs() <= 2048.0 / f64::from(rate) + 1e-3 && bad_packets == 0,
            format!("{name}: decoded {got_s:.3} s in the engine (ffmpeg {want_s:.3} s), no bad packets"),
        );
        if ch <= 2 {
            let peak_dbfs = at(&p, "metrics.peak_dbfs").and_then(Json::as_f64).unwrap_or(f64::NAN);
            let ours = 0.0_f64.min(peak_dbfs);
            let ref_db = db(peak);
            t.check(
                (ours - 0.0_f64.min(ref_db)).abs() < 0.2,
                format!("{name}: peak {peak_dbfs} dBFS (ffmpeg's 16-bit decode {ref_db:.2}, clipped at 0)"),
            );
        }
    }
    let map1 = m.json(
        "audio_preview",
        Json::obj([
            ("path", Json::from("assets/music/map1.json")),
            ("seconds", Json::Num(60.0)),
            ("png", Json::Bool(true)),
        ]),
    )?;
    let lap_s = map1.get("lap_s").and_then(Json::as_f64).unwrap_or(-1.0);
    let loop_lufs = map1.get("loop_lufs").and_then(Json::as_f64).unwrap_or(0.0);
    t.check(
        (lap_s - 58.2).abs() < 0.5 && (loop_lufs - (-29.0)).abs() < 0.3,
        format!("map1: lap {lap_s} s, loop {loop_lufs} LUFS (target -29)"),
    );
    previews.push(("map1".to_owned(), map1));

    for cue in ["victory", "defeat"] {
        let c = m.json(
            "audio_preview",
            Json::obj([
                ("path", Json::Str(format!("assets/music/{cue}.json"))),
                ("png", Json::Bool(true)),
            ]),
        )?;
        let clipped = at(&c, "metrics.clipped").and_then(Json::as_u64).unwrap_or(u64::MAX);
        let lufs = at(&c, "metrics.lufs").and_then(Json::as_f64);
        t.check(
            clipped == 0 && lufs.is_some(),
            format!(
                "{cue} cue: {:?} s, {lufs:?} LUFS, picture {:?}",
                c.get("seconds"),
                text(&c, "files.png"),
            ),
        );
        previews.push((cue.to_owned(), c));
    }
    summary.set("previews", Json::Obj(previews));

    // 3. Centre run: music and effects as heard.
    m.call(
        "play_new",
        Json::obj([("seed", Json::from("7")), ("layout", Json::from("centre"))]),
    )?;
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut theme: Option<Json> = None;
    while Instant::now() < deadline {
        let played = m.json(
            "audio_played",
            Json::obj([
                ("seconds", Json::Num(60.0)),
                ("bus", Json::from("music")),
                ("response_format", Json::from("detailed")),
            ]),
        )?;
        if let Some(hit) = played
            .get("plays")
            .and_then(Json::as_array)
            .and_then(|arr| arr.iter().find(|p| text(p, "name") == Some("map1")))
        {
            theme = Some(hit.clone());
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    t.check(
        theme
            .as_ref()
            .is_some_and(|p| text(p, "by") == Some("sepulcra") && text(p, "kind") == Some("stream")),
        format!(
            "map 1's theme streams on the music bus: {}",
            theme.as_ref().map_or_else(|| "[]".to_owned(), Json::to_string)
        ),
    );
    let moments = centre_run(m, RUN_SECONDS, true)?;
    let played = m.json(
        "audio_played",
        Json::obj([("seconds", Json::Num(RUN_SECONDS)), ("limit", Json::Num(200.0))]),
    )?;
    let sfx_pairs: Vec<(String, u64)> = played
        .get("by_name")
        .and_then(Json::as_object)
        .map(|obj| {
            obj.iter()
                .filter(|(k, _)| k.as_str() != "map1")
                .map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    let sfx_total: u64 = sfx_pairs.iter().map(|(_, n)| *n).sum();
    t.check(
        sfx_total >= 20,
        format!(
            "the game's effects played: {:?} plays, {sfx_pairs:?}",
            played.get("matched")
        ),
    );

    let lv = m.json(
        "audio_levels",
        Json::obj([
            ("window_s", Json::Num(30.0_f64.min(RUN_SECONDS))),
            ("spectrum", Json::Bool(true)),
            ("response_format", Json::from("detailed")),
        ]),
    )?;
    summary.set("levels_centre", lv.clone());
    let mi = at(&lv, "buses.music.integrated_lufs").and_then(Json::as_f64);
    let si = at(&lv, "buses.sfx.integrated_lufs").and_then(Json::as_f64);
    t.check(
        mi.is_some_and(|v| (-34.0..=-27.0).contains(&v)),
        format!("music bus at {mi:?} LUFS integrated (piece target -29; ducking lowers it)"),
    );
    let sfx_moments: Vec<f64> = moments.iter().filter_map(|(_, s)| *s).collect();
    let music_moments: Vec<f64> = moments.iter().filter_map(|(mu, _)| *mu).collect();
    let loud = percentile(&sfx_moments, 0.9);
    let bed = percentile(&music_moments, 0.5);
    summary.set(
        "moments",
        Json::obj([
            ("sfx_p90", loud.map_or(Json::Null, Json::Num)),
            ("music_p50", bed.map_or(Json::Null, Json::Num)),
            ("samples", Json::Num(moments.len() as f64)),
            ("sfx_integrated", si.map_or(Json::Null, Json::Num)),
        ]),
    );
    t.check(
        matches!((loud, bed), (Some(l), Some(b)) if l - b >= 3.0),
        format!("effects stand above the music: sfx momentary p90 {loud:?} vs music p50 {bed:?} LUFS (sfx integrated {si:?})"),
    );
    let overs = at(&lv, "buses.master_out.overs").and_then(Json::as_u64).unwrap_or(u64::MAX);
    let clipped = at(&lv, "totals.clipped_samples").and_then(Json::as_u64).unwrap_or(u64::MAX);
    t.check(
        overs == 0 && clipped == 0,
        format!(
            "no clipping: master overs {overs}, clipped samples {clipped}, limiter blocks {:?}",
            at(&lv, "totals.limited_blocks")
        ),
    );
    let total_starved = at(&lv, "totals.stream_starved_frames")
        .and_then(Json::as_u64)
        .unwrap_or(u64::MAX);
    let streams = lv.get("streams").and_then(Json::as_array).map_or(&[][..], |a| a);
    let streams_ok = total_starved == 0
        && streams
            .iter()
            .all(|s| s.get("starved_frames").and_then(Json::as_u64) == Some(0));
    t.check(
        streams_ok,
        format!(
            "no starvation: {:?}",
            streams
                .iter()
                .map(|s| (text(s, "name"), text(s, "state"), s.get("starved_frames").and_then(Json::as_u64)))
                .collect::<Vec<_>>()
        ),
    );
    let tp = at(&lv, "buses.master_out.true_peak_dbtp").and_then(Json::as_f64);
    t.check(
        tp.is_some_and(|v| v <= 0.5),
        format!("master true peak {tp:?} dBTP"),
    );
    let mix_cpu = at(&lv, "device.mix_cpu_percent").and_then(Json::as_f64);
    let worker_cpu = at(&lv, "device.worker_cpu_percent").and_then(Json::as_f64);
    summary.set(
        "audio_cpu",
        Json::obj([
            ("mix_cpu_percent", mix_cpu.map_or(Json::Null, Json::Num)),
            ("worker_cpu_percent", worker_cpu.map_or(Json::Null, Json::Num)),
            ("mix_us_mean", at(&lv, "device.mix_us_mean").cloned().unwrap_or(Json::Null)),
        ]),
    );
    let cpu = mix_cpu.unwrap_or(0.0) + worker_cpu.unwrap_or(0.0);
    t.check(
        cpu < 5.0,
        format!("audio's CPU: mixer {mix_cpu:?} % and worker {worker_cpu:?} % of one core (under 5 %)"),
    );
    let gpu_on = measure_gpu(m, "on", 3)?;
    let gpu_on_p95 = gpu_on.get("p95").and_then(Json::as_f64);
    summary.set("gpu_audio_on", gpu_on.clone());
    t.cx.say(format!("  GPU with audio: p95 median {gpu_on_p95:?} ms ({gpu_on})"));
    let st = m.json("play_state", empty_obj())?;
    summary.set(
        "state_centre",
        Json::obj([
            ("wave", st.get("wave").cloned().unwrap_or(Json::Null)),
            ("audio", st.get("audio").cloned().unwrap_or(Json::Null)),
        ]),
    );

    // 4. Lose a run: defeat sting on voice bus, music ducks and crossfades.
    m.call(
        "play_new",
        Json::obj([("seed", Json::from("7")), ("layout", Json::from("none"))]),
    )?;
    m.call("time_control", Json::obj([("action", Json::from("resume"))]))?;
    m.call(
        "time_control",
        Json::obj([("action", Json::from("scale")), ("scale", Json::Num(16.0))]),
    )?;
    let mut before: Option<f64> = None;
    let mut lost: Option<String> = None;
    let end = Instant::now() + Duration::from_secs(240);
    while Instant::now() < end {
        let st = m.json("play_state", empty_obj())?;
        let outcome = text(&st, "outcome");
        if !matches!(outcome, None | Some("playing") | Some("running")) {
            lost = outcome.map(str::to_owned);
            break;
        }
        let ml = m.json(
            "audio_levels",
            Json::obj([
                ("window_s", Json::Num(0.4)),
                ("buses", Json::arr([Json::from("music")])),
            ]),
        )?;
        if let Some(mu) = at(&ml, "buses.music.momentary_lufs").and_then(Json::as_f64) {
            before = Some(mu);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    t.check(lost.is_some(), format!("the undefended run ended: {lost:?}"));
    let mut samples: Vec<(Option<f64>, Option<f64>)> = Vec::with_capacity(12);
    for _ in 0..12 {
        let lvl = m.json(
            "audio_levels",
            Json::obj([
                ("window_s", Json::Num(0.4)),
                ("buses", Json::arr([Json::from("music"), Json::from("voice")])),
            ]),
        )?;
        samples.push((
            at(&lvl, "buses.music.momentary_lufs").and_then(Json::as_f64),
            at(&lvl, "buses.voice.momentary_lufs").and_then(Json::as_f64),
        ));
        std::thread::sleep(Duration::from_millis(250));
    }
    m.call(
        "time_control",
        Json::obj([("action", Json::from("scale")), ("scale", Json::Num(1.0))]),
    )?;
    std::thread::sleep(Duration::from_secs(3));
    let played = m.json(
        "audio_played",
        Json::obj([
            ("seconds", Json::Num(15.0)),
            ("limit", Json::Num(100.0)),
            ("response_format", Json::from("detailed")),
        ]),
    )?;
    let names: Vec<(String, String, String)> = played
        .get("plays")
        .and_then(Json::as_array)
        .map(|a| {
            a.iter()
                .map(|p| {
                    (
                        text(p, "name").unwrap_or("").to_owned(),
                        text(p, "bus").unwrap_or("").to_owned(),
                        text(p, "kind").unwrap_or("").to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let has_defeat_sting = names
        .iter()
        .any(|(n, b, k)| n == "defeat" && b == "voice" && k == "sound");
    let has_defeat_cue = names
        .iter()
        .any(|(n, b, k)| n == "defeat" && b == "music" && k == "stream");
    t.check(
        has_defeat_sting,
        format!("the defeat sting played on the voice bus: {:?}", &names[..names.len().min(8)]),
    );
    t.check(has_defeat_cue, "the music crossfaded into the defeat cue");
    let lows: Vec<f64> = samples
        .iter()
        .filter_map(|(mu, v)| if v.is_some() { *mu } else { None })
        .collect();
    let min_low = lows.iter().copied().reduce(f64::min);
    t.check(
        matches!((before, min_low), (Some(b), Some(l)) if b - l >= 6.0),
        format!("the music ducked under the sting: {before:?} LUFS before, {min_low:?} under it"),
    );
    summary.set(
        "defeat",
        Json::obj([
            ("before", before.map_or(Json::Null, Json::Num)),
            (
                "during",
                Json::arr(samples.into_iter().map(|(mu, v)| {
                    Json::arr([
                        mu.map_or(Json::Null, Json::Num),
                        v.map_or(Json::Null, Json::Num),
                    ])
                })),
            ),
            (
                "played",
                Json::arr(names.iter().take(20).map(|(n, b, k)| {
                    Json::arr([
                        Json::from(n.as_str()),
                        Json::from(b.as_str()),
                        Json::from(k.as_str()),
                    ])
                })),
            ),
        ]),
    );
    let lv_end = m.json(
        "audio_levels",
        Json::obj([
            ("window_s", Json::Num(60.0)),
            ("response_format", Json::from("detailed")),
        ]),
    )?;
    let end_starved = at(&lv_end, "totals.stream_starved_frames").and_then(Json::as_u64);
    let end_clipped = at(&lv_end, "totals.clipped_samples").and_then(Json::as_u64);
    t.check(
        end_starved == Some(0) && end_clipped == Some(0),
        format!(
            "still no starvation or clipping: {}",
            lv_end.get("totals").map_or_else(|| "null".to_owned(), Json::to_string)
        ),
    );
    Ok(gpu_on_p95)
}

pub fn audio_check(cx: &mut Cx) -> Result<String, String> {
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    remove_tree(&out.join("assets"))?;
    remove_tree(&out.join("captures-audio"))?;
    remove_tree(&out.join("captures-off"))?;
    let mut t = Tally::new(cx);
    let mut summary = Json::obj([("adapter", Json::from(ADAPTER))]);

    run_decoder_tests(&out, &mut t)?;

    let exe = exe_path("sepulcra", true);
    if !exe.is_file() {
        t.check(
            false,
            format!("{} missing: cargo build --release -p sepulcra-app", exe.display()),
        );
        let summary_path = out.join("summary.json");
        summary.set(
            "failures",
            Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
        );
        let _ = std::fs::write(&summary_path, summary.to_pretty());
        return t.finish("audio check".to_owned());
    }
    let assets = out.join("assets");
    copy_tree(&root().join("games").join("sepulcra").join("assets"), &assets)?;

    t.cx.say("2-4. Sepulcra windowed with audio");
    let gpu_on_p95 = {
        let mut eng = start_sepulcra(&exe, t.cx.port, &out, &assets, None, "audio")?;
        let res = (|| -> Result<Option<f64>, String> {
            let mut m = eng.mcp("audio_check")?;
            m.hello(AGENT, "lead", None)?;
            let out_p95 = run_with_audio(&mut m, &mut t, &mut summary)?;
            m.close();
            Ok(out_p95)
        })();
        let (code, _) = eng.stop()?;
        t.check(code == Some(0), format!("engine exited cleanly ({code:?})"));
        res?
    };

    t.cx.say("5. the same run with --audio off (GPU cost)");
    let gpu_off_p95 = {
        let mut eng = start_sepulcra(&exe, t.cx.port + 1, &out, &assets, Some("off"), "off")?;
        let res = (|| -> Result<Option<f64>, String> {
            let mut m = eng.mcp("audio_check_off")?;
            m.hello(AGENT, "lead", None)?;
            let settings = m.json("audio_settings", empty_obj())?;
            t.check(
                settings.get("enabled").and_then(Json::as_bool) == Some(false),
                "--audio off: no audio",
            );
            centre_run(&mut m, RUN_SECONDS, false)?;
            let gpu_off = measure_gpu(&mut m, "off", 3)?;
            let off_p95 = gpu_off.get("p95").and_then(Json::as_f64);
            summary.set("gpu_audio_off", gpu_off.clone());
            t.cx.say(format!("  GPU without audio: p95 median {off_p95:?} ms ({gpu_off})"));
            m.close();
            Ok(off_p95)
        })();
        let _ = eng.stop()?;
        res?
    };
    let gpu_ok = match (gpu_on_p95, gpu_off_p95) {
        (Some(on), Some(off)) => on <= off + 1.5_f64.max(0.2 * off),
        _ => false,
    };
    t.check(
        gpu_ok,
        format!("GPU p95 with audio {gpu_on_p95:?} ms vs without {gpu_off_p95:?} ms (no worse, within 1.5 ms or 20%)"),
    );

    summary.set(
        "failures",
        Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
    );
    let summary_path = out.join("summary.json");
    std::fs::write(&summary_path, summary.to_pretty())
        .map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.cx.say(format!("summary: {}", summary_path.display()));
    t.finish("audio check passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pcm16_wav(rate: u32, ch: u16, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let riff_len = 36 + data_len;
        let mut out = Vec::with_capacity(riff_len as usize + 8);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_len.to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&ch.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(ch) * 2).to_le_bytes());
        out.extend_from_slice(&(ch * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for &s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn parses_wav_reference_and_rejects_bad_headers() {
        let wav = make_pcm16_wav(48_000, 2, &[0, 16_384, -8_192, 0]);
        let (rate, ch, frames, peak) = parse_ref_wav(&wav).unwrap();
        assert_eq!((rate, ch, frames), (48_000, 2, 2));
        assert!((peak - 0.5).abs() < 1e-6);
        assert!(parse_ref_wav(b"nope").is_err());
        assert!(parse_ref_wav(b"RIFF\x00\x00\x00\x00WAVE").is_err());
    }

    #[test]
    fn db_and_percentile_match_script_semantics() {
        assert!((db(1.0) - 0.0).abs() < 1e-9);
        assert!((db(0.5) - (-6.0206)).abs() < 1e-3);
        assert_eq!(db(0.0), f64::NEG_INFINITY);
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[30.0, 10.0, 20.0], 0.5), Some(20.0));
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0, 5.0], 0.9), Some(5.0));
    }
}
