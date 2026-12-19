//! `text_check`: in-world vector text and MCP text editing live check, ported from
//! `scripts/text_check.py`.
//!
//! 1. Verifies bundled fonts' byte sizes, OS SHA-256 sums (`specula_sys::digest`), and SIL OFL
//!    licence files against `crates/specula-text/fonts/MANIFEST.toml`.
//! 2. On each adapter (`discrete`, `integrated`) in headless mode: spawns Latin, Cyrillic, Greek,
//!    rich-text, CJK fallback, tiny UI-scale and huge ground inscriptions, asserts front/closeup/
//!    grazing/far captures, contrast, rich-text cyan, stroke solidity, `text_edit` typing/selection/
//!    copy/IME compose/commit/history/refusals, glyph store memory, packet monitor cleanliness and
//!    zero validation errors.
//! 3. When the release `sepulcra` binary is present, also runs the optional windowed Sepulcra
//!    phase: epitaphs, title stone, keyboard-focus authority + typing banner over the HUD (via
//!    `specula_platform::probe`, read-only `PrintWindow` shots only), HUD text CPU/GPU budgets, and
//!    zero validation errors.

use std::path::Path;
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png::{self, Image};
use specula_core::Json;
use specula_platform::probe::{self, Shot};

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, short, text, Cx};
use crate::run::root;

const LATIN: &str =
    "Here lies Ada of the north gate, who held the wall for ten long waves and never once looked back.";
const CYRILLIC: &str = "Здесь покоится Иван, сторож ворот: съешь же ещё этих мягких булок.";
const GREEK: &str = "Ἐνθάδε κεῖται Νίκη. Ξεσκεπάζω τὴν ψυχοφθόρα βδελυγμία.";
const CJK: &str = "静かな墓地に月が昇る。風が吹き、鐘が鳴る。";
const RICH: &str = "Press [icon=pad_a] to [b]build[/b] a [color=#3fe0d0]ward[/color]";

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn num_f64(j: &Json, path: &str) -> Option<f64> {
    at(j, path).and_then(Json::as_f64)
}

fn num_u64(j: &Json, path: &str) -> Option<u64> {
    at(j, path).and_then(Json::as_u64)
}

fn flag(j: &Json, path: &str) -> Option<bool> {
    at(j, path).and_then(Json::as_bool)
}

fn read_rect(j: &Json) -> Option<[f64; 4]> {
    let a = j.as_array()?;
    if a.len() < 4 {
        return None;
    }
    Some([
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
    ])
}

fn pixel_rgb(img: &Image, x: usize, y: usize) -> [u8; 3] {
    let i = (y * img.width as usize + x) * 4;
    [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
}

fn is_cyan(rgb: [u8; 3], dr: i32, db: i32) -> bool {
    i32::from(rgb[1]) > i32::from(rgb[0]) + dr && i32::from(rgb[2]) > i32::from(rgb[0]) + db
}

pub fn contrast_in_rect(img: &Image, rect: [f64; 4]) -> i32 {
    let w = img.width as usize;
    let h = img.height as usize;
    let x0 = (rect[0].max(0.0) as usize).min(w);
    let y0 = (rect[1].max(0.0) as usize).min(h);
    let x1 = ((rect[0] + rect[2]).max(0.0) as usize).min(w);
    let y1 = ((rect[1] + rect[3]).max(0.0) as usize).min(h);
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let p = pixel_rgb(img, x, y);
            let lum = (i32::from(p[0]) + i32::from(p[1]) + i32::from(p[2])) / 3;
            lo = lo.min(lum);
            hi = hi.max(lum);
            x += 2;
        }
        y += 2;
    }
    if lo <= hi { hi - lo } else { 0 }
}

fn cyan_count_shot(shot: &Shot, y_start: usize, dr: i32, db: i32) -> usize {
    let w = shot.width as usize;
    let h = shot.height as usize;
    let mut n = 0usize;
    let mut y = y_start;
    while y < h {
        let mut x = 0usize;
        while x < w {
            let i = (y * w + x) * 4;
            if let Some(p) = shot.bgra.get(i..i + 4) {
                let rgb = [p[2], p[1], p[0]];
                if is_cyan(rgb, dr, db) {
                    n += 1;
                }
            }
            x += 2;
        }
        y += 2;
    }
    n
}

fn save_shot_png(window: probe::Outside, path: &Path) -> Result<Shot, String> {
    let shot = probe::shot(window)?;
    let rgba: Vec<u8> = shot
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let encoded = png::encode_rgba8(shot.width, shot.height, &rgba, Level::Fast);
    std::fs::write(path, encoded).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(shot)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FontEntry {
    file: String,
    licence_file: String,
    bytes: u64,
    sha256: String,
}

fn parse_manifest(toml: &str) -> Vec<FontEntry> {
    let mut out = Vec::new();
    let mut cur: Option<FontEntry> = None;
    for raw in toml.lines() {
        let line = raw.trim();
        if line == "[[font]]" {
            if let Some(e) = cur.take() {
                out.push(e);
            }
            cur = Some(FontEntry {
                file: String::new(),
                licence_file: String::new(),
                bytes: 0,
                sha256: String::new(),
            });
        } else if let (Some(entry), Some((k, v))) = (cur.as_mut(), line.split_once('=')) {
            if line.starts_with('#') {
                continue;
            }
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            match key {
                "file" => entry.file = val.to_owned(),
                "licence_file" => entry.licence_file = val.to_owned(),
                "bytes" => entry.bytes = val.parse().unwrap_or(0),
                "sha256" => entry.sha256 = val.to_owned(),
                _ => {}
            }
        }
    }
    if let Some(e) = cur {
        out.push(e);
    }
    out
}

fn fonts_match_manifest(t: &mut Tally<'_>) -> Result<(), String> {
    t.cx.say("fonts:");
    let fonts = root().join("crates").join("specula-text").join("fonts");
    let manifest = std::fs::read_to_string(fonts.join("MANIFEST.toml"))
        .map_err(|e| format!("MANIFEST.toml: {e}"))?;
    let entries = parse_manifest(&manifest);
    t.check(
        entries.len() >= 3,
        format!("the manifest lists {} fonts", entries.len()),
    );
    for e in &entries {
        let data = std::fs::read(fonts.join(&e.file))
            .map_err(|err| format!("{}: {err}", e.file))?;
        let digest = specula_sys::digest::sha256(&data)
            .map_err(|err| format!("sha256 {}: {err}", e.file))?;
        let hex = specula_sys::digest::hex(&digest);
        t.check(
            hex == e.sha256 && data.len() as u64 == e.bytes,
            format!("{}: size and SHA-256 match the manifest", e.file),
        );
        let licence = std::fs::read_to_string(fonts.join(&e.licence_file))
            .map_err(|err| format!("{}: {err}", e.licence_file))?;
        t.check(
            licence.contains("SIL Open Font License"),
            format!("{}: its OFL text ships beside it", e.file),
        );
    }
    Ok(())
}

fn spawn_text(
    m: &mut Mcp,
    path: &str,
    content: &str,
    pos: [f64; 3],
    rot: [f64; 3],
    color: &str,
    extra: Vec<(&str, Json)>,
) -> Result<Json, String> {
    let (parent, name) = path
        .rsplit_once('/')
        .ok_or_else(|| format!("bad text path: {path}"))?;
    let mut text_fields = vec![("text", Json::from(content))];
    text_fields.extend(extra);
    let mut args = vec![
        ("shape", Json::from("text")),
        ("name", Json::from(name)),
        ("position", vec3(pos)),
        ("rotation_deg", vec3(rot)),
        ("color", Json::from(color)),
        ("text", Json::obj(text_fields)),
    ];
    if !parent.is_empty() {
        args.push(("parent", Json::from(parent)));
    }
    m.json("world_spawn", Json::obj(args))
}

fn build_scene(m: &mut Mcp) -> Result<(), String> {
    m.call(
        "world_env",
        Json::obj([
            ("sun_direction", vec3([-0.3, 0.6, 0.75])),
            ("sun_intensity", Json::Num(0.9)),
            ("ambient_intensity", Json::Num(0.35)),
            ("tonemap", Json::Bool(true)),
            ("background", Json::from("#10131a")),
            ("sky", Json::obj([("enabled", Json::Bool(false))])),
        ]),
    )?;
    m.json(
        "world_spawn",
        Json::obj([("shape", Json::from("group")), ("name", Json::from("text"))]),
    )?;
    for (name, x) in [("wall_a", -3.2), ("wall_b", 0.0), ("wall_c", 3.2)] {
        m.json(
            "world_spawn",
            Json::obj([
                ("shape", Json::from("cube")),
                ("name", Json::from(name)),
                ("parent", Json::from("/text")),
                ("position", vec3([x, 1.2, -0.1])),
                ("scale", vec3([3.0, 2.4, 0.2])),
                ("color", Json::from("#8c96a3")),
            ]),
        )?;
    }
    let wide = || {
        vec![
            ("size", Json::Num(0.16)),
            ("max_width", Json::Num(2.6)),
            ("align", Json::from("left")),
            ("lit", Json::Bool(true)),
        ]
    };
    spawn_text(m, "/text/latin", LATIN, [-3.2, 1.5, 0.003], [0.0; 3], "#2b3038", wide())?;
    spawn_text(m, "/text/cyrillic", CYRILLIC, [0.0, 1.5, 0.003], [0.0; 3], "#2b3038", wide())?;
    let mut greek = vec![("font", Json::from("display"))];
    greek.extend(wide());
    spawn_text(m, "/text/greek", GREEK, [3.2, 1.5, 0.003], [0.0; 3], "#2b3038", greek)?;
    spawn_text(
        m,
        "/text/rich",
        RICH,
        [0.0, 0.45, 0.003],
        [0.0; 3],
        "#2b3038",
        vec![
            ("rich", Json::Bool(true)),
            ("size", Json::Num(0.14)),
            ("lit", Json::Bool(true)),
        ],
    )?;
    spawn_text(
        m,
        "/text/cjk",
        CJK,
        [-3.2, 0.4, 0.003],
        [0.0; 3],
        "#2b3038",
        vec![
            ("locale", Json::from("ja")),
            ("size", Json::Num(0.14)),
            ("max_width", Json::Num(2.6)),
            ("lit", Json::Bool(true)),
        ],
    )?;
    spawn_text(
        m,
        "/text/tiny",
        "wave 3/10",
        [3.2, 0.3, 0.003],
        [0.0; 3],
        "#ece6d6",
        vec![("size", Json::Num(0.05))],
    )?;
    spawn_text(
        m,
        "/text/huge",
        "SEPULCRA",
        [0.0, 0.0, 5.0],
        [-90.0, 0.0, 0.0],
        "#3fe0d0",
        vec![("font", Json::from("display")), ("size", Json::Num(3.0))],
    )?;
    spawn_text(
        m,
        "/text/field",
        "Here lies",
        [0.0, 3.0, 0.003],
        [0.0; 3],
        "#ece6d6",
        vec![
            ("size", Json::Num(0.2)),
            ("align", Json::from("left")),
            ("anchor", Json::arr([Json::Num(0.0), Json::Num(0.5)])),
        ],
    )?;
    Ok(())
}

fn find_subject<'a>(frame: &'a Json, path: &str) -> Option<&'a Json> {
    frame
        .get("subjects")
        .and_then(Json::as_array)?
        .iter()
        .find(|s| text(s, "path").or_else(|| text(s, "name")) == Some(path))
}

fn save_frame(
    t: &mut Tally<'_>,
    out: &Path,
    adapter: &str,
    name: &str,
    f: &Json,
) -> Result<Image, String> {
    let src = text(f, "image.path")
        .ok_or_else(|| format!("{adapter}_{name}: missing image.path: {}", short(f)))?;
    let bytes = std::fs::read(src).map_err(|e| format!("{src}: {e}"))?;
    let dst_png = out.join(format!("{adapter}_{name}.png"));
    let dst_json = out.join(format!("{adapter}_{name}.json"));
    std::fs::write(&dst_png, &bytes).map_err(|e| format!("{}: {e}", dst_png.display()))?;
    std::fs::write(&dst_json, f.to_string()).map_err(|e| format!("{}: {e}", dst_json.display()))?;
    if let Some(warnings) = f.get("warnings").and_then(Json::as_array) {
        for w in warnings.iter().filter_map(Json::as_str) {
            if w.to_ascii_lowercase().contains("vulkan") {
                t.check(false, format!("{name}: {w}"));
            }
        }
    }
    png::decode(&bytes).map_err(|e| format!("{}: {e:?}", dst_png.display()))
}

fn frame_args(eye: [f64; 3], target: [f64; 3]) -> Json {
    Json::obj([
        ("eye", vec3(eye)),
        ("target", vec3(target)),
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("max_subjects", Json::Num(64.0)),
        ("time_s", Json::Num(0.0)),
    ])
}

fn run_adapter(
    t: &mut Tally<'_>,
    exe: &Path,
    adapter: &str,
    out: &Path,
    port: u64,
) -> Result<(), String> {
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join(format!("engine_{adapter}.log")),
        &["--headless", "--adapter", adapter, "--captures", &caps_s],
        out,
    )?;
    let res = {
        let mut m = eng.mcp("text_check")?;
        let r = run_adapter_session(t, &mut m, adapter, out);
        m.close();
        r
    };
    let (_, log) = eng.stop()?;
    let errors = ProcEngine::validation_errors(&log);
    t.check(
        errors == Some(0),
        format!("shutdown with {errors:?} validation errors"),
    );
    res
}

fn run_adapter_session(
    t: &mut Tally<'_>,
    m: &mut Mcp,
    adapter: &str,
    out: &Path,
) -> Result<(), String> {
    m.hello("text-check", "builder", None)?;
    let info = m.json("engine_info", empty_obj())?;
    let gpu = text(&info, "gpu.name").unwrap_or("?");
    let val = if flag(&info, "validation") == Some(true) {
        "on"
    } else {
        "OFF"
    };
    t.cx.say(format!("adapter {adapter}: {gpu} (validation {val})"));
    build_scene(m)?;

    // Wait up to 30 s for the CJK fallback face to load on its worker thread.
    let deadline = Instant::now() + Duration::from_secs(30);
    let front = loop {
        let f = m.frame(frame_args([0.0, 1.4, 6.5], [0.0, 1.2, 0.0]))?;
        let cjk_missing = find_subject(&f, "/text/cjk")
            .is_some_and(|s| s.to_string().contains("missing_glyphs"));
        if !cjk_missing || Instant::now() >= deadline {
            break f;
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    let img = save_frame(t, out, adapter, "front", &front)?;
    for p in [
        "/text/latin",
        "/text/cyrillic",
        "/text/greek",
        "/text/rich",
        "/text/cjk",
        "/text/field",
    ] {
        let sub = find_subject(&front, p);
        let on_screen = sub.is_some_and(|s| flag(s, "on_screen") == Some(true));
        t.check(on_screen, format!("{p} is a subject on screen"));
        let Some(s) = sub else {
            continue;
        };
        let lines = num_u64(s, "two_d.lines").unwrap_or(0);
        let missing = at(s, "two_d.missing_glyphs");
        t.check(
            lines >= 1 && missing.is_none(),
            format!("{p}: {lines} lines, no missing glyphs ({missing:?})"),
        );
        let vis = num_u64(s, "visible_px").unwrap_or(0);
        t.check(
            vis > 200,
            format!("{p}: {vis} visible px in sight's ID buffer"),
        );
        if let Some(rect) = s.get("screen").and_then(read_rect) {
            let c = contrast_in_rect(&img, rect);
            t.check(
                c > 40,
                format!("{p}: carved letters show (contrast {c} in its box)"),
            );
        }
    }
    let latin_lines = find_subject(&front, "/text/latin")
        .and_then(|s| num_u64(s, "two_d.lines"))
        .unwrap_or(0);
    t.check(
        latin_lines >= 3,
        "the Latin paragraph wraps by line-break rules",
    );
    if let Some(rich_rect) = find_subject(&front, "/text/rich")
        .and_then(|s| s.get("screen"))
        .and_then(read_rect)
    {
        let x0 = (rich_rect[0].max(0.0) as usize).min(img.width as usize);
        let y0 = (rich_rect[1].max(0.0) as usize).min(img.height as usize);
        let x1 = ((rich_rect[0] + rich_rect[2]).max(0.0) as usize).min(img.width as usize);
        let y1 = ((rich_rect[1] + rich_rect[3]).max(0.0) as usize).min(img.height as usize);
        let mut cyan = 0usize;
        for y in y0..y1 {
            for x in x0..x1 {
                if is_cyan(pixel_rgb(&img, x, y), 50, 40) {
                    cyan += 1;
                }
            }
        }
        t.check(
            cyan > 30,
            format!("rich text: 'ward' is cyan ({cyan} px), over dark carved text"),
        );
    }

    // Close up: a few letters fill the frame.
    let closeup = m.frame(frame_args([-3.9, 1.62, 0.35], [-3.9, 1.62, 0.0]))?;
    let cimg = save_frame(t, out, adapter, "closeup", &closeup)?;
    let latin_vis = find_subject(&closeup, "/text/latin")
        .and_then(|s| num_u64(s, "visible_px"))
        .unwrap_or(0);
    t.check(
        latin_vis > 50_000,
        format!("close up the letters cover {latin_vis} px"),
    );
    let mut dark = 0usize;
    let mut soft = 0usize;
    let mut y = 0usize;
    while y < cimg.height as usize && y < 720 {
        let mut x = 0usize;
        while x < cimg.width as usize && x < 1280 {
            let p = pixel_rgb(&cimg, x, y);
            let sum = u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
            if sum < 200 {
                dark += 1;
            } else if sum < 330 {
                soft += 1;
            }
            x += 4;
        }
        y += 4;
    }
    t.check(
        dark > 2000 && soft < dark,
        format!("close up: solid strokes ({dark} dark samples), thin edges ({soft} in between)"),
    );

    // Grazing angle.
    let grazing = m.frame(frame_args([3.5, 1.5, 0.45], [-3.5, 1.4, 0.0]))?;
    save_frame(t, out, adapter, "grazing", &grazing)?;
    let cyr_vis = find_subject(&grazing, "/text/cyrillic")
        .and_then(|s| num_u64(s, "visible_px"))
        .unwrap_or(0);
    t.check(
        cyr_vis > 100,
        format!("at a grazing angle the Cyrillic paragraph still shows ({cyr_vis} px)"),
    );

    // Far view.
    let far = m.frame(frame_args([0.0, 6.0, 18.0], [0.0, 0.5, -4.0]))?;
    save_frame(t, out, adapter, "far", &far)?;
    let huge_vis = find_subject(&far, "/text/huge")
        .and_then(|s| num_u64(s, "visible_px"))
        .unwrap_or(0);
    t.check(
        huge_vis > 5000,
        format!("the 3 m inscription shows ({huge_vis} px)"),
    );
    t.check(
        find_subject(&far, "/text/tiny").is_some_and(|s| flag(s, "on_screen") == Some(true)),
        "the tiny label is on screen",
    );

    // Typing over MCP.
    let r = m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text/field")),
            (
                "ops",
                Json::arr([
                    Json::obj([("key", Json::from("end"))]),
                    Json::obj([("insert", Json::from(" Ada"))]),
                    Json::obj([
                        ("key", Json::from("left")),
                        ("unit", Json::from("word")),
                        ("select", Json::Bool(true)),
                    ]),
                    Json::obj([("key", Json::from("copy"))]),
                ]),
            ),
        ]),
    )?;
    t.check(
        text(&r, "text") == Some("Here lies Ada")
            && text(&r, "selected") == Some("Ada")
            && text(&r, "copied") == Some("Ada"),
        format!(
            "typed and selected a word: {:?}, selected {:?}, copied {:?}",
            text(&r, "text"),
            text(&r, "selected"),
            text(&r, "copied")
        ),
    );
    let r = m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text/field")),
            (
                "ops",
                Json::arr([
                    Json::obj([("key", Json::from("right"))]),
                    Json::obj([("insert", Json::from(", beloved"))]),
                    Json::obj([("key", Json::from("home"))]),
                    Json::obj([
                        ("key", Json::from("right")),
                        ("unit", Json::from("word")),
                        ("select", Json::Bool(true)),
                    ]),
                ]),
            ),
        ]),
    )?;
    t.check(
        text(&r, "text") == Some("Here lies Ada, beloved")
            && text(&r, "selected") == Some("Here "),
        format!("home, then a word selected: {:?}", text(&r, "selected")),
    );
    let typing = m.frame(frame_args([1.0, 3.0, 2.2], [1.0, 3.0, 0.0]))?;
    let timg = save_frame(t, out, adapter, "typing", &typing)?;
    let mut cyan = 0usize;
    let mut y = 0usize;
    while y < timg.height as usize && y < 720 {
        let mut x = 0usize;
        while x < timg.width as usize && x < 1280 {
            if is_cyan(pixel_rgb(&timg, x, y), 40, 40) {
                cyan += 1;
            }
            x += 2;
        }
        y += 2;
    }
    t.check(cyan > 100, format!("the selection shows in cyan ({cyan} samples)"));

    let r = m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text/field")),
            (
                "ops",
                Json::arr([
                    Json::obj([("key", Json::from("end"))]),
                    Json::obj([("compose", Json::from("やま")), ("caret", Json::Num(6.0))]),
                ]),
            ),
        ]),
    )?;
    t.check(
        text(&r, "composing.text") == Some("やま")
            && text(&r, "text") == Some("Here lies Ada, beloved"),
        "an IME composition shows without entering the text",
    );
    let composing = m.frame(frame_args([1.4, 3.0, 2.4], [1.4, 3.0, 0.0]))?;
    save_frame(t, out, adapter, "composing", &composing)?;

    let r = m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text/field")),
            (
                "ops",
                Json::arr([
                    Json::obj([("commit", Json::from(" 山"))]),
                    Json::obj([("key", Json::from("backspace"))]),
                    Json::obj([("key", Json::from("backspace"))]),
                    Json::obj([("insert", Json::from("!"))]),
                ]),
            ),
        ]),
    )?;
    t.check(
        text(&r, "text") == Some("Here lies Ada, beloved!") && r.get("composing").is_none(),
        format!("commit then backspace: {:?}", text(&r, "text")),
    );

    let hist = m.json(
        "world_history",
        Json::obj([
            ("path_prefix", Json::from("/text/field")),
            ("limit", Json::Num(10.0)),
        ]),
    )?;
    let entry_count = hist
        .get("entries")
        .or_else(|| hist.get("history"))
        .and_then(Json::as_array)
        .map_or(0, <[Json]>::len);
    t.check(
        entry_count >= 4,
        "every text_edit call is one journaled change",
    );

    let (e_cube, cube_msg) = m.call_json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text/wall_a")),
            ("ops", Json::arr([Json::obj([("insert", Json::from("x"))])])),
        ]),
    )?;
    t.check(
        e_cube && cube_msg.to_string().contains("not a text entity"),
        "text_edit refuses a non-text entity with a reason",
    );

    let (e_key, key_msg) = m.call_json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text/field")),
            ("ops", Json::arr([Json::obj([("key", Json::from("teleport"))])])),
        ]),
    )?;
    t.check(
        e_key && key_msg.to_string().contains("ops[0]"),
        "a bad op is refused with its index",
    );

    // Budgets & packet monitor.
    let perf = m.json("perf_frame", empty_obj())?;
    std::fs::write(out.join(format!("{adapter}_perf.json")), perf.to_string())
        .map_err(|e| e.to_string())?;
    let mem = m.json("perf_memory", empty_obj())?;
    let mem_s = mem.to_string();
    std::fs::write(out.join(format!("{adapter}_memory.json")), &mem_s)
        .map_err(|e| e.to_string())?;
    t.check(
        mem_s.contains("\"glyphs\""),
        "perf_memory reports the glyph store",
    );

    let inc = m.json("trace_incidents", empty_obj())?;
    std::fs::write(out.join(format!("{adapter}_incidents.json")), inc.to_string())
        .map_err(|e| e.to_string())?;
    let packet: Vec<&Json> = inc
        .get("incidents")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|i| i.to_string().contains("packet"))
                .collect()
        })
        .unwrap_or_default();
    t.check(
        packet.is_empty(),
        format!(
            "the packet monitor found no subject the frame record contradicts ({}: {:?})",
            packet.len(),
            packet.first()
        ),
    );
    Ok(())
}

fn keyboard(
    t: &mut Tally<'_>,
    eng: &ProcEngine,
    m: &mut Mcp,
    adapter: &str,
    out: &Path,
) -> Result<(), String> {
    m.json(
        "world_spawn",
        Json::obj([
            ("name", Json::from("text_check_field")),
            ("shape", Json::from("text")),
            ("position", vec3([0.0, 40.0, 0.0])),
            ("color", Json::from("#ece6d6")),
            (
                "text",
                Json::obj([
                    ("text", Json::from("Name: ")),
                    ("size", Json::Num(0.6)),
                    ("anchor", Json::arr([Json::Num(0.5), Json::Num(0.5)])),
                    ("editing", Json::obj([("caret", Json::Num(6.0))])),
                ]),
            ),
        ]),
    )?;
    m.json(
        "window_view",
        Json::obj([
            ("eye", vec3([0.0, 40.0, 6.0])),
            ("target", vec3([0.0, 40.0, 0.0])),
        ]),
    )?;
    std::thread::sleep(Duration::from_secs(1));

    {
        let mut b = eng.mcp("text_check_builder")?;
        b.hello("mallory", "builder", None)?;
        let (is_err, body) = b.call_json(
            "text_edit",
            Json::obj([
                ("path", Json::from("/text_check_field")),
                ("ops", Json::arr([])),
                ("window_focus", Json::Bool(true)),
            ]),
        )?;
        let code = text(&body, "error");
        t.check(
            is_err && code == Some("lead_only"),
            format!("a builder can't take the human's keyboard ({code:?})"),
        );
        b.close();
    }
    let sec = m.json("security_incidents", Json::obj([("limit", Json::Num(50.0))]))?;
    let saw_mallory = sec
        .get("events")
        .and_then(Json::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|e| text(e, "class") == Some("incident") && text(e, "agent") == Some("mallory"))
        });
    t.check(saw_mallory, "the builder's try is a security incident");
    m.json(
        "security_clear",
        Json::obj([
            ("all", Json::Bool(true)),
            ("note", Json::from("text_check's builder probe")),
        ]),
    )?;
    {
        let mut o = eng.mcp("text_check_owner")?;
        o.hello("text-check-owner", "owner", None)?;
        o.json(
            "security_allow_lead",
            Json::obj([("agent", Json::from("text-check"))]),
        )?;
        o.close();
    }

    let deadline = Instant::now() + Duration::from_secs(20);
    let hwnd = loop {
        if let Some(w) = probe::window_of(eng.pid()) {
            break w;
        }
        if Instant::now() >= deadline {
            t.check(false, "the Sepulcra window appeared for typing banner check");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    };

    let before = save_shot_png(hwnd, &out.join(format!("sepulcra_{adapter}_keyboard_off.png")))?;
    let r = m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text_check_field")),
            ("ops", Json::arr([])),
            ("window_focus", Json::Bool(true)),
        ]),
    )?;
    t.check(
        flag(&r, "window_focus") == Some(true),
        "the lead points the keyboard at a shown text",
    );
    std::thread::sleep(Duration::from_millis(600));
    let after = save_shot_png(hwnd, &out.join(format!("sepulcra_{adapter}_keyboard_on.png")))?;
    let added = cyan_count_shot(&after, 0, 60, 50) as i64
        - cyan_count_shot(&before, 0, 60, 50) as i64;
    t.check(
        added > 100,
        format!("the window shows the typing banner ({added} more cyan edge samples than before)"),
    );

    // Move field low so banner lands on Sepulcra's bottom HUD panel.
    m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text_check_field")),
            ("ops", Json::arr([])),
            ("window_focus", Json::Bool(false)),
        ]),
    )?;
    m.json(
        "world_set",
        Json::obj([
            ("path", Json::from("/text_check_field")),
            ("position", vec3([0.0, 36.6, 0.0])),
        ]),
    )?;
    std::thread::sleep(Duration::from_millis(600));
    let under =
        save_shot_png(hwnd, &out.join(format!("sepulcra_{adapter}_keyboard_hud_off.png")))?;
    m.json(
        "text_edit",
        Json::obj([
            ("path", Json::from("/text_check_field")),
            ("ops", Json::arr([])),
            ("window_focus", Json::Bool(true)),
        ]),
    )?;
    std::thread::sleep(Duration::from_millis(600));
    let over = save_shot_png(hwnd, &out.join(format!("sepulcra_{adapter}_keyboard_hud_on.png")))?;
    let info = m.json("engine_info", empty_obj())?;
    t.check(
        flag(&info, "window.typing.banner.last") == Some(true),
        format!(
            "engine_info: the banner is the last of the frame's overlay ({})",
            short(at(&info, "window.typing").unwrap_or(&Json::Null))
        ),
    );
    let low_y_over = over.height as usize * 3 / 4;
    let low_y_under = under.height as usize * 3 / 4;
    let low = cyan_count_shot(&over, low_y_over, 60, 50) as i64
        - cyan_count_shot(&under, low_y_under, 60, 50) as i64;
    t.check(
        low > 100,
        format!("the banner draws over the game's bottom panel ({low} more cyan edge samples in the window's lowest quarter)"),
    );

    m.json(
        "world_set",
        Json::obj([
            ("path", Json::from("/text_check_field")),
            ("visible", Json::Bool(false)),
        ]),
    )?;
    std::thread::sleep(Duration::from_millis(600));
    let trace = m.json(
        "trace_query",
        Json::obj([
            ("code", Json::from("text.window_focus_dropped")),
            ("limit", Json::Num(5.0)),
        ]),
    )?;
    t.check(
        trace.to_string().contains("hidden"),
        "hiding the text took the keyboard off it (text.window_focus_dropped: hidden)",
    );
    m.json(
        "world_delete",
        Json::obj([("path", Json::from("/text_check_field"))]),
    )?;
    Ok(())
}

fn sepulcra_args<'a>(adapter: &'a str, caps_s: &'a str) -> [&'a str; 18] {
    [
        "--adapter",
        adapter,
        "--size",
        "1280x720",
        "--captures",
        caps_s,
        "--lead",
        "text-check",
        "--owner",
        "text-check-owner",
        "--",
        "--seed",
        "7",
        "--mute",
        "--title",
        "off",
        "--intro",
        "off",
    ]
}

fn sepulcra(
    t: &mut Tally<'_>,
    exe: &Path,
    adapter: &str,
    out: &Path,
    port: u64,
    frames: u64,
) -> Result<(), String> {
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let args = sepulcra_args(adapter, &caps_s);
    let mut eng = ProcEngine::start(
        exe,
        port,
        &out.join(format!("sepulcra_{adapter}.log")),
        &args,
        out,
    )?;
    let res = {
        let mut m = eng.mcp("text_check")?;
        let r = sepulcra_session(t, &eng, &mut m, adapter, out, frames);
        m.close();
        r
    };
    let (_, log) = eng.stop()?;
    let errors = ProcEngine::validation_errors(&log);
    t.check(
        errors == Some(0),
        format!("sepulcra shutdown with {errors:?} validation errors"),
    );
    res
}

fn sepulcra_session(
    t: &mut Tally<'_>,
    eng: &ProcEngine,
    m: &mut Mcp,
    adapter: &str,
    out: &Path,
    frames: u64,
) -> Result<(), String> {
    for _ in 0..240 {
        let (is_err, _) = m.call_json(
            "agent_hello",
            Json::obj([
                ("name", Json::from("text-check")),
                ("role", Json::from("lead")),
            ]),
        )?;
        if !is_err {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let gpu = text(&m.json("engine_info", empty_obj())?, "gpu.name")
        .unwrap_or("?")
        .to_owned();
    t.cx.say(format!("sepulcra on {adapter}: {gpu}"));

    let q_res = m.json(
        "world_query",
        Json::obj([
            ("tags", Json::arr([Json::from("epitaph")])),
            (
                "fields",
                Json::arr([
                    Json::from("path"),
                    Json::from("world_position"),
                    Json::from("text"),
                ]),
            ),
            ("limit", Json::Num(64.0)),
        ]),
    )?;
    let epitaphs = q_res
        .get("items")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    t.check(
        epitaphs.len() >= 6,
        format!("{} headstones carry epitaphs", epitaphs.len()),
    );
    let t_res = m.json(
        "world_query",
        Json::obj([
            ("tags", Json::arr([Json::from("title_stone")])),
            (
                "fields",
                Json::arr([
                    Json::from("path"),
                    Json::from("world_position"),
                    Json::from("shape"),
                ]),
            ),
            ("limit", Json::Num(8.0)),
        ]),
    )?;
    let titles = t_res
        .get("items")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    t.check(
        titles.iter().any(|i| text(i, "shape") == Some("text")),
        "the title stone carries its words",
    );

    if let Some(first) = epitaphs.first() {
        if let Some(pa) = first.get("world_position").and_then(Json::as_array) {
            if pa.len() >= 3 {
                let p = [
                    pa[0].as_f64().unwrap_or(0.0),
                    pa[1].as_f64().unwrap_or(0.0),
                    pa[2].as_f64().unwrap_or(0.0),
                ];
                for (name, eye) in [
                    ("epitaph_close", [p[0] + 0.15, p[1] + 0.15, p[2] + 0.9]),
                    ("epitaph_wide", [p[0] + 2.5, p[1] + 2.2, p[2] + 5.0]),
                ] {
                    let f = m.frame(frame_args(eye, p))?;
                    save_frame(t, out, adapter, &format!("sepulcra_{name}"), &f)?;
                    let seen: Vec<u64> = f
                        .get("subjects")
                        .and_then(Json::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter(|s| {
                                    text(s, "path").is_some_and(|sp| sp.ends_with("/epitaph"))
                                        && num_u64(s, "visible_px").unwrap_or(0) > 0
                                })
                                .filter_map(|s| num_u64(s, "visible_px"))
                                .collect()
                        })
                        .unwrap_or_default();
                    t.check(
                        !seen.is_empty(),
                        format!(
                            "{name}: {} epitaphs show ({:?} px)",
                            seen.len(),
                            &seen[..seen.len().min(4)]
                        ),
                    );
                }
            }
        }
    }

    for item in &titles {
        if text(item, "shape") == Some("text")
            && text(item, "path").is_some_and(|sp| sp.ends_with("/title"))
        {
            if let Some(pa) = item.get("world_position").and_then(Json::as_array) {
                if pa.len() >= 3 {
                    let p = [
                        pa[0].as_f64().unwrap_or(0.0),
                        pa[1].as_f64().unwrap_or(0.0),
                        pa[2].as_f64().unwrap_or(0.0),
                    ];
                    let f = m.frame(frame_args([p[0] + 0.8, p[1] + 1.2, p[2] + 4.5], p))?;
                    save_frame(t, out, adapter, "sepulcra_title", &f)?;
                    let ipath = text(item, "path").unwrap_or("");
                    let vis = find_subject(&f, ipath)
                        .and_then(|s| num_u64(s, "visible_px"))
                        .unwrap_or(0);
                    t.check(vis > 500, format!("the title shows ({vis} px)"));
                }
            }
        }
    }

    keyboard(t, eng, m, adapter, out)?;

    let hud_frame = m.frame(Json::obj([
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("include_ui", Json::Bool(true)),
        ("max_subjects", Json::Num(8.0)),
    ]))?;
    save_frame(t, out, adapter, "sepulcra_hud", &hud_frame)?;
    m.call("perf_zones", Json::obj([("enabled", Json::Bool(true))]))?;
    std::thread::sleep(Duration::from_secs(1));
    let cap = m.json(
        "perf_capture",
        Json::obj([
            ("frames", Json::Num(frames as f64)),
            ("trace", Json::Bool(false)),
            ("label", Json::from(format!("text_{adapter}").as_str())),
        ]),
    )?;
    let zones = m.json(
        "perf_zones",
        Json::obj([("min_ms", Json::Num(0.0)), ("limit", Json::Num(200.0))]),
    )?;
    let hud_p95 = zones
        .get("zones")
        .and_then(Json::as_array)
        .and_then(|arr| {
            arr.iter().find(|z| {
                text(z, "thread") == Some("main")
                    && text(z, "path").is_some_and(|zp| zp.ends_with("game_overlay"))
            })
        })
        .and_then(|z| num_f64(z, "p95_ms"));
    let overlay_p95 = num_f64(&cap, "gpu_passes_ms.overlay.p95");
    let perf_out = Json::obj([("capture", cap), ("zones", zones)]);
    std::fs::write(
        out.join(format!("sepulcra_{adapter}_perf.json")),
        perf_out.to_string(),
    )
    .map_err(|e| e.to_string())?;
    t.check(
        hud_p95.is_some_and(|v| v < 0.5),
        format!("HUD text CPU p95 {hud_p95:?} ms < 0.5 ms"),
    );
    t.check(
        overlay_p95.is_some_and(|v| v < 0.3),
        format!("HUD GPU (overlay pass) p95 {overlay_p95:?} ms < 0.3 ms"),
    );
    Ok(())
}

pub fn text_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let port = cx.port;
    let mut t = Tally::new(cx);
    fonts_match_manifest(&mut t)?;
    for adapter in ["discrete", "integrated"] {
        run_adapter(&mut t, &exe, adapter, &out, port)?;
    }
    let sep_exe = exe_path("sepulcra", true);
    if sep_exe.is_file() {
        sepulcra(&mut t, &sep_exe, "integrated", &out, port + 1, 300)?;
    }
    t.finish("bundled fonts, vector text across adapters, text_edit, and budgets verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sepulcra_args_bypass_title_and_intro_to_reach_hud() {
        let args = sepulcra_args("integrated", "caps");
        assert!(args.windows(2).any(|w| w == ["--title", "off"]));
        assert!(args.windows(2).any(|w| w == ["--intro", "off"]));
        assert!(args.contains(&"--mute"));
    }

    #[test]
    fn parses_font_manifest_toml() {
        let sample = "\
# comment
[[font]]
file = \"a/A.ttf\"
licence_file = \"a/OFL.txt\"
bytes = 1234
sha256 = \"deadbeef\"
[[font]]
file = \"b/B.ttf\"
licence_file = \"b/OFL.txt\"
bytes = 5678
sha256 = \"cafebabe\"
";
        let got = parse_manifest(sample);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].file, "a/A.ttf");
        assert_eq!(got[0].bytes, 1234);
        assert_eq!(got[0].sha256, "deadbeef");
        assert_eq!(got[1].licence_file, "b/OFL.txt");
    }

    #[test]
    fn cyan_and_contrast_avoid_u8_overflow() {
        assert!(is_cyan([0, 200, 200], 50, 40));
        assert!(!is_cyan([220, 255, 255], 50, 40));
        let img = Image {
            width: 4,
            height: 4,
            rgba: vec![
                10, 10, 10, 255, 250, 250, 250, 255, 10, 10, 10, 255, 250, 250, 250, 255,
                10, 10, 10, 255, 250, 250, 250, 255, 10, 10, 10, 255, 250, 250, 250, 255,
                10, 10, 10, 255, 250, 250, 250, 255, 10, 10, 10, 255, 250, 250, 250, 255,
                10, 10, 10, 255, 250, 250, 250, 255, 10, 10, 10, 255, 250, 250, 250, 255,
            ],
        };
        assert_eq!(contrast_in_rect(&img, [0.0, 0.0, 4.0, 4.0]), 0);
        assert_eq!(contrast_in_rect(&img, [1.0, 0.0, 3.0, 4.0]), 0);
        let mut mixed = img;
        mixed.rgba[8] = 200;
        mixed.rgba[9] = 200;
        mixed.rgba[10] = 200;
        assert_eq!(contrast_in_rect(&mixed, [0.0, 0.0, 4.0, 4.0]), 190);
    }

    #[test]
    fn repo_font_manifest_has_expected_entries() {
        let path = root().join("crates/specula-text/fonts/MANIFEST.toml");
        let text = std::fs::read_to_string(&path).expect("read MANIFEST.toml");
        let entries = parse_manifest(&text);
        assert!(entries.len() >= 3);
        assert!(entries.iter().all(|e| !e.file.is_empty() && e.sha256.len() == 64 && e.bytes > 0));
    }
}
