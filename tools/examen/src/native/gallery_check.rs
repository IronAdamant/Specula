//! `gallery_check`: live check of galleries, the pick flow, the preference store, reference
//! boards and the style configurator (`docs/design/GALLERIES.md`), dogfooded on Sepulcra in the
//! real window — ported from `scripts/gallery_check.py`.
//!
//! Drives the gallery screen through `specula_platform::probe` (hands-off posted window messages
//! only: `window_of`, `shot`, `click`, `right_click`, `key`, `character`). Never moves the real
//! pointer, takes focus, or declares raw Win32 imports.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use specula_core::deflate::Level;
use specula_core::png;
use specula_core::Json;
use specula_platform::probe::{self, Outside};

use super::mcp::{copy_tree, exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";
const TASTE_TOOLS: &[&str] = &[
    "gallery_create",
    "gallery_get",
    "gallery_delete",
    "gallery_list",
    "gallery_open",
    "gallery_close",
    "gallery_wait",
    "gallery_decide",
    "gallery_round",
    "gallery_apply",
    "taste_query",
    "taste_suggest",
    "board_measure",
    "board_check",
    "style_onboard",
];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn parse_hex_rgb(hex: &str) -> Option<[f64; 3]> {
    let s = hex.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([f64::from(r), f64::from(g), f64::from(b)])
}

fn oklab(hexc: &str) -> Option<[f64; 3]> {
    let rgb = parse_hex_rgb(hexc)?;
    let lin = |c: f64| {
        let v = c / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    Some([
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ])
}

fn oklab_l(hexc: &str) -> f64 {
    oklab(hexc).map_or(0.0, |v| v[0])
}

/// Smallest Oklab distance between any two `#rrggbb` strings.
fn min_gap(colours: &[&str]) -> f64 {
    let labs: Vec<[f64; 3]> = colours.iter().filter_map(|c| oklab(c)).collect();
    let mut best = f64::INFINITY;
    for i in 0..labs.len() {
        for j in (i + 1)..labs.len() {
            let d = ((labs[i][0] - labs[j][0]).powi(2)
                + (labs[i][1] - labs[j][1]).powi(2)
                + (labs[i][2] - labs[j][2]).powi(2))
            .sqrt();
            if d < best {
                best = d;
            }
        }
    }
    if best.is_finite() { best } else { 0.0 }
}

fn rgb_chroma(hexc: &str) -> i32 {
    let Some(rgb) = parse_hex_rgb(hexc) else {
        return 0;
    };
    let (r, g, b) = (rgb[0] as i32, rgb[1] as i32, rgb[2] as i32);
    r.max(g).max(b) - r.min(g).min(b)
}

fn wait_for<T>(
    timeout: Duration,
    step: Duration,
    mut pred: impl FnMut() -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if let Some(v) = pred()? {
            return Ok(Some(v));
        }
        std::thread::sleep(step);
    }
    pred()
}

fn disk_text(path: &Path, want: Option<&str>, timeout: Duration) -> String {
    let _ = wait_for(timeout, Duration::from_millis(150), || {
        let Ok(t) = std::fs::read_to_string(path) else {
            return Ok(None);
        };
        Ok(match want {
            Some(w) if !t.contains(w) => None,
            _ => Some(t),
        })
    });
    std::fs::read_to_string(path).unwrap_or_default()
}

fn refused_check(t: &mut Tally<'_>, m: &mut Mcp, tool: &str, args: Json) -> Result<Json, String> {
    let (is_err, parsed) = m.call_json(tool, args)?;
    if !is_err {
        let snippet: String = parsed.to_string().chars().take(300).collect();
        t.check(false, format!("{tool} should have been refused: {snippet}"));
        return Ok(empty_obj());
    }
    Ok(parsed)
}

fn moonlit_reference(path: &Path, w: u32, h: u32) -> Result<(), String> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let (wf, hf) = (f64::from(w), f64::from(h));
    for y in 0..h {
        let t = f64::from(y) / hf;
        for x in 0..w {
            let (mut r, mut g, mut b) = if t < 0.62 {
                (10.0 + 26.0 * t, 16.0 + 34.0 * t, 34.0 + 60.0 * t)
            } else {
                (
                    28.0 - 10.0 * (t - 0.62),
                    32.0 - 10.0 * (t - 0.62),
                    44.0 - 14.0 * (t - 0.62),
                )
            };
            let d = ((f64::from(x) - wf * 0.72).powi(2) + (f64::from(y) - hf * 0.22).powi(2)).sqrt();
            if d < 13.0 {
                r = 214.0;
                g = 222.0;
                b = 242.0;
            } else if d < 40.0 {
                let k = (40.0 - d) / 27.0 * 0.35;
                r += (200.0 - r) * k;
                g += (200.0 - g) * k;
                b += (200.0 - b) * k;
            }
            rgba.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }
    std::fs::write(path, png::encode_rgba8(w, h, &rgba, Level::Default))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn screenshot(hwnd: Outside, path: &Path) -> bool {
    let Ok(shot) = probe::shot(hwnd) else {
        return false;
    };
    let mut rgba = Vec::with_capacity(shot.bgra.len());
    let mut seen = BTreeSet::new();
    for (i, p) in shot.bgra.as_chunks::<4>().0.iter().enumerate() {
        let rgb = [p[2], p[1], p[0]];
        if i % 97 == 0 {
            seen.insert(rgb);
        }
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    let _ = std::fs::write(path, png::encode_rgba8(shot.width, shot.height, &rgba, Level::Fast));
    seen.len() > 2
}

fn rect_of(screen: &Json, widget: &str) -> Option<[f64; 4]> {
    let a = at(screen, &format!("rects.{widget}"))?.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
        a.get(3)?.as_f64()?,
    ])
}

fn click_rect(hwnd: Outside, r: [f64; 4], right: bool, fx: f64, fy: f64) {
    let x = (r[0] + r[2] * fx) as i32;
    let y = (r[1] + r[3] * fy) as i32;
    if right {
        let _ = probe::right_click(hwnd, x, y);
    } else {
        let _ = probe::click(hwnd, x, y);
    }
    std::thread::sleep(Duration::from_millis(120));
}

fn press_key(hwnd: Outside, vk: u32) {
    let _ = probe::key(hwnd, (vk, 0), true);
    std::thread::sleep(Duration::from_millis(50));
    let _ = probe::key(hwnd, (vk, 0), false);
    std::thread::sleep(Duration::from_millis(80));
}

fn type_text(hwnd: Outside, text: &str) {
    for ch in text.chars() {
        let _ = probe::character(hwnd, ch);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(100));
}

struct Window {
    hwnd: Outside,
    out: PathBuf,
    shots: Vec<String>,
}

impl Window {
    fn new(hwnd: Outside, out: &Path) -> Self {
        Window {
            hwnd,
            out: out.to_path_buf(),
            shots: Vec::new(),
        }
    }

    fn screen(&self, lead: &mut Mcp, gid: &str) -> Result<Json, String> {
        let g = lead.json("gallery_get", Json::obj([("id", Json::from(gid))]))?;
        Ok(g.get("screen").cloned().unwrap_or_else(empty_obj))
    }

    fn ready(&self, lead: &mut Mcp, gid: &str, round_n: u64) -> Result<Json, String> {
        let s = wait_for(Duration::from_secs(45), Duration::from_millis(150), || {
            let g = lead.json("gallery_get", Json::obj([("id", Json::from(gid))]))?;
            let s = g.get("screen").cloned().unwrap_or_else(empty_obj);
            let ok = g.get("rounds").and_then(Json::as_u64) == Some(round_n)
                && text(&g, "status") == Some("open")
                && s.get("open").and_then(Json::as_bool) == Some(true)
                && s.get("sheet_shown").and_then(Json::as_bool) == Some(true)
                && s.get("round").and_then(Json::as_u64) == Some(round_n)
                && rect_of(&s, "tile0").is_some();
            Ok(ok.then_some(s))
        })?;
        // The screen refuses presses on what has only just appeared.
        std::thread::sleep(Duration::from_millis(700));
        match s {
            Some(v) => Ok(v),
            None => self.screen(lead, gid),
        }
    }

    fn press(&self, t: &mut Tally<'_>, lead: &mut Mcp, gid: &str, widget: &str) -> Result<(), String> {
        let sc = self.screen(lead, gid)?;
        let Some(r) = rect_of(&sc, widget) else {
            t.check(false, format!("{widget} isn't on the screen"));
            return Ok(());
        };
        click_rect(self.hwnd, r, false, 0.5, 0.5);
        std::thread::sleep(Duration::from_millis(250));
        Ok(())
    }

    fn shot(&mut self, name: &str) -> bool {
        let p = self.out.join(format!("window_{:02}_{name}.png", self.shots.len()));
        let ok = screenshot(self.hwnd, &p);
        self.shots.push(p.to_string_lossy().into_owned());
        ok
    }
}

fn view_of(assets: &Path) -> Result<Json, String> {
    let raw = disk_text(
        &assets.join("taste").join("galleries").join("moonlight.json"),
        Some("eye"),
        Duration::from_secs(8),
    );
    let g = Json::parse(&raw).map_err(|e| format!("moonlight.json: {e}"))?;
    let s = at(&g, "subject.scene").ok_or_else(|| "moonlight.json missing subject.scene".to_owned())?;
    Ok(Json::obj([
        ("eye", s.get("eye").cloned().unwrap_or(num_arr(&[0.0; 3]))),
        ("target", s.get("target").cloned().unwrap_or(num_arr(&[0.0; 3]))),
        ("fov_y_deg", s.get("fov_y_deg").cloned().unwrap_or(Json::Num(45.0))),
    ]))
}

fn wait_open(m: &mut Mcp, gid: &str, timeout: Duration) -> Result<Json, String> {
    Ok(wait_for(timeout, Duration::from_millis(150), || {
        let x = m.json("gallery_get", Json::obj([("id", Json::from(gid))]))?;
        Ok((text(&x, "status") == Some("open") && x.get("round").is_some()).then_some(x))
    })?
    .unwrap_or_else(empty_obj))
}

fn variant_values(g: &Json) -> Vec<Json> {
    at(g, "round.variants")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|v| v.get("values").cloned()).collect())
        .unwrap_or_default()
}

fn moonlight(t: &mut Tally<'_>, lead: &mut Mcp, win: &mut Window, assets: &Path, report: &mut Json) -> Result<(), String> {
    t.cx.say("\n-- moonlight: the pick flow at the window --");
    let space = Json::arr([
        Json::obj([
            ("name", Json::from("moon")),
            ("target", Json::from("light.key_color")),
            ("kind", Json::from("colour")),
            ("base", Json::from("#d0d9f0")),
            ("spread", Json::obj([("l", Json::Num(0.1)), ("c", Json::Num(0.06)), ("h", Json::Num(60.0))])),
            ("apply", Json::obj([("file", Json::from("style.toml")), ("toml", Json::from("stage.game.key_color"))])),
        ]),
        Json::obj([
            ("name", Json::from("strength")),
            ("target", Json::from("light.key_intensity")),
            ("min", Json::Num(0.3)),
            ("max", Json::Num(1.0)),
            ("default", Json::Num(0.55)),
            ("apply", Json::obj([("file", Json::from("style.toml")), ("toml", Json::from("stage.game.key_intensity"))])),
        ]),
        Json::obj([
            ("name", Json::from("fog")),
            ("target", Json::from("fog.density")),
            ("min", Json::Num(0.0)),
            ("max", Json::Num(0.04)),
            ("default", Json::Num(0.012)),
        ]),
    ]);
    let g = lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("moonlight")),
            ("title", Json::from("Which moonlight?")),
            ("subject", Json::obj([("scene", Json::obj([("camera", Json::from("window"))]))])),
            ("space", space),
            ("open", Json::Bool(true)),
        ]),
    )?;
    let n_vars = at(&g, "round.variants").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(
        g.get("rounds").and_then(Json::as_u64) == Some(1) && n_vars == 9,
        format!("round 1 of the moonlight gallery: 9 variants ({:?}, {:?})", text(&g, "status"), g.get("problem")),
    );
    let sheet_exists = text(&g, "round.sheet").is_some_and(|p| Path::new(p).is_file());
    t.check(sheet_exists, "its sheet and packet are in the captures folder");
    let lights: BTreeSet<String> = at(&g, "round.variants")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| at(v, "measures.value_mean").map(Json::to_string))
                .collect()
        })
        .unwrap_or_default();
    t.check(lights.len() >= 5, format!("the variants differ (value_mean of {} distinct)", lights.len()));
    t.check(g.get("warning").is_none_or(|w| matches!(w, Json::Null)), format!("no two tiles render alike ({:?})", g.get("warning")));
    report.set("moonlight_round1_cost", g.get("render_cost").cloned().unwrap_or(Json::Null));
    let chips: Vec<String> = g
        .get("chips")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    t.check(chips.iter().any(|c| c == "darker") && chips.iter().any(|c| c == "foggier"), format!("chips offered: {chips:?}"));

    let s = win.ready(lead, "moonlight", 1)?;
    win.shot("moonlight_round1");
    let ps = lead.json("play_state", empty_obj())?;
    t.check(
        ps.get("paused").and_then(Json::as_bool) == Some(true),
        format!("the game pauses while the gallery screen holds the window (paused={:?})", ps.get("paused")),
    );
    if let Some(r4) = rect_of(&s, "tile4") {
        click_rect(win.hwnd, r4, false, 0.5, 0.5);
    }
    std::thread::sleep(Duration::from_millis(300));
    t.check(
        win.screen(lead, "moonlight")?.get("selected").and_then(Json::as_u64) == Some(4),
        "a click on the 5th tile selects it",
    );
    win.press(t, lead, "moonlight", "gl_edit")?;
    t.check(
        win.screen(lead, "moonlight")?.get("editing").and_then(Json::as_bool) == Some(true),
        "\"This one, with edits\" opens the note and the chips",
    );
    type_text(win.hwnd, "colder, less purple");
    let k = chips.iter().position(|c| c == "darker").unwrap_or(usize::MAX);
    t.check(k < 6, "the darker chip is on the screen");
    if k < 6 {
        win.press(t, lead, "moonlight", &format!("gl_k{k}"))?;
    }
    let st = win.screen(lead, "moonlight")?;
    let chips_on: Vec<&str> = st
        .get("chips_on")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    t.check(
        st.get("note").is_none()
            && st.get("note_redacted").and_then(Json::as_bool) == Some(true)
            && st.get("note_chars").is_none()
            && chips_on == ["darker"],
        format!("typed note (redacted for the lead, its length too) and the darker chip: {:?} {chips_on:?}", st.get("note")),
    );
    win.shot("moonlight_edit");
    let picked_moon = at(&g, "round.variants.4.values.moon").and_then(Json::as_str).unwrap_or("").to_owned();
    win.press(t, lead, "moonlight", "gl_send")?;
    let g2 = lead.json(
        "gallery_wait",
        Json::obj([
            ("id", Json::from("moonlight")),
            ("after", g.get("seq").cloned().unwrap_or(Json::Num(0.0))),
            ("timeout_s", Json::Num(25.0)),
        ]),
    )?;
    let d1_g = lead.json("gallery_get", Json::obj([("id", Json::from("moonlight")), ("round", Json::Num(1.0))]))?;
    let d1 = at(&d1_g, "round.decision").cloned().unwrap_or_else(empty_obj);
    let d1_chips: Vec<&str> = d1
        .get("chips")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    t.check(
        text(&d1, "kind") == Some("edit")
            && text(&d1, "note") == Some("colder, less purple")
            && d1_chips == ["darker"]
            && text(&d1, "by") == Some("window:owner"),
        format!("round 1's decision: edit with the note and chip, by the window ({d1})"),
    );
    let inc_idx = at(&g2, "round.incumbent").and_then(Json::as_u64);
    t.check(
        g2.get("rounds").and_then(Json::as_u64) == Some(2) && inc_idx.is_some(),
        format!("round 2 is made around the pick ({:?})", text(&g2, "status")),
    );
    let inc_moon = inc_idx
        .and_then(|i| at(&g2, &format!("round.variants.{i}.values.moon")))
        .and_then(Json::as_str)
        .unwrap_or("");
    t.check(inc_moon == picked_moon, "the pick is shown again in round 2 (the incumbent)");
    let darker = at(&g2, "round.variants")
        .and_then(Json::as_array)
        .is_some_and(|arr| {
            arr.iter().all(|v| {
                let m = at(v, "values.moon").and_then(Json::as_str).unwrap_or("");
                oklab_l(m) <= oklab_l(&picked_moon) + 0.004
            })
        });
    t.check(darker, "darker: no variant of round 2 is lighter than the pick");

    // Round 2: None of these.
    win.ready(lead, "moonlight", 2)?;
    win.shot("moonlight_round2");
    win.press(t, lead, "moonlight", "gl_none")?;
    let g3 = lead.json(
        "gallery_wait",
        Json::obj([
            ("id", Json::from("moonlight")),
            ("after", g2.get("seq").cloned().unwrap_or(Json::Num(0.0))),
            ("timeout_s", Json::Num(25.0)),
        ]),
    )?;
    let d2 = lead.json("gallery_get", Json::obj([("id", Json::from("moonlight")), ("round", Json::Num(2.0))]))?;
    t.check(
        g3.get("rounds").and_then(Json::as_u64) == Some(3)
            && text(&d2, "round.decision.kind") == Some("none"),
        "\"None of these\" makes round 3",
    );

    // Round 3: breadcrumb back to round 1.
    win.ready(lead, "moonlight", 3)?;
    win.press(t, lead, "moonlight", "gl_c0")?;
    let g4 = lead.json(
        "gallery_wait",
        Json::obj([
            ("id", Json::from("moonlight")),
            ("after", g3.get("seq").cloned().unwrap_or(Json::Num(0.0))),
            ("timeout_s", Json::Num(25.0)),
        ]),
    )?;
    let r1 = variant_values(&g);
    let r4 = variant_values(&g4);
    t.check(
        g4.get("rounds").and_then(Json::as_u64) == Some(4) && r4 == r1,
        "the breadcrumb shows round 1's variants again, as round 4",
    );

    // Round 4: right-click dislike (round stays open), digit 3, "This one".
    let s4 = win.ready(lead, "moonlight", 4)?;
    if let Some(tile1) = rect_of(&s4, "tile1") {
        click_rect(win.hwnd, tile1, true, 0.3, 0.6);
    }
    std::thread::sleep(Duration::from_millis(400));
    let g4b = lead.json("gallery_get", Json::obj([("id", Json::from("moonlight"))]))?;
    t.check(
        text(&g4b, "status") == Some("open")
            && at(&g4b, "round.dislikes.0.variant").and_then(Json::as_u64) == Some(1),
        "a right-click marks variant 2 disliked; the round stays open",
    );
    press_key(win.hwnd, 0x33); // '3'
    std::thread::sleep(Duration::from_millis(300));
    t.check(
        win.screen(lead, "moonlight")?.get("selected").and_then(Json::as_u64) == Some(2),
        "the digit 3 selects the 3rd variant",
    );
    win.shot("moonlight_round4_selected");

    // Tallest view: editing on round 4 fits 1280x800.
    win.press(t, lead, "moonlight", "gl_edit")?;
    std::thread::sleep(Duration::from_millis(400));
    let se = win.screen(lead, "moonlight")?;
    let lowest = se
        .get("rects")
        .and_then(|r| match r {
            Json::Obj(m) => Some(m),
            _ => None,
        })
        .map(|m| {
            m.iter()
                .filter_map(|(_, v)| {
                    let a = v.as_array()?;
                    Some(a.get(1)?.as_f64()? + a.get(3)?.as_f64()?)
                })
                .fold(0.0_f64, f64::max)
        })
        .unwrap_or(0.0);
    t.check(
        se.get("editing").and_then(Json::as_bool) == Some(true) && lowest > 0.0 && lowest <= 800.0,
        format!("editing on round 4 fits the 1280x800 window (lowest widget ends at y {lowest})"),
    );
    win.shot("moonlight_round4_edit");
    win.press(t, lead, "moonlight", "gl_cancel")?;
    std::thread::sleep(Duration::from_millis(400));
    win.press(t, lead, "moonlight", "gl_accept")?;
    let g5 = wait_for(Duration::from_secs(10), Duration::from_millis(150), || {
        let j = lead.json("gallery_get", Json::obj([("id", Json::from("moonlight"))]))?;
        Ok((text(&j, "status") == Some("accepted")).then_some(j))
    })?;
    let r1_2_moon = r1.get(2).and_then(|v| text(v, "moon")).unwrap_or("").to_owned();
    t.check(
        g5.as_ref().and_then(|j| text(j, "accepted.moon")) == Some(r1_2_moon.as_str()),
        "\"This one\" accepts it",
    );
    win.shot("moonlight_accepted");
    let a = lead.json("gallery_apply", Json::obj([("id", Json::from("moonlight"))]))?;
    let needle = format!("key_color = \"{r1_2_moon}\"");
    let toml = disk_text(&assets.join("style.toml"), Some(&needle), Duration::from_secs(8));
    t.check(
        a.get("files").is_some_and(|f| f.as_array().is_some_and(|x| !x.is_empty())) && toml.contains(&needle),
        format!("gallery_apply writes the accepted moon into style.toml ({r1_2_moon})"),
    );
    t.check(toml.contains("[motion]") && toml.contains("[palette]"), "the rest of style.toml is kept");
    let hist = lead.json("world_history", Json::obj([("limit", Json::Num(40.0))]))?;
    report.set(
        "moonlight",
        Json::obj([
            ("accepted", g5.as_ref().and_then(|j| j.get("accepted")).cloned().unwrap_or(Json::Null)),
            ("applied", a),
        ]),
    );
    let hist_s = hist.to_string();
    t.check(
        hist_s.contains("assets/taste/galleries/moonlight.json") && hist_s.contains("window:owner"),
        "decisions are journaled (as window:owner) on the gallery's file",
    );
    Ok(())
}

fn agents(t: &mut Tally<'_>, eng: &ProcEngine, lead: &mut Mcp, owner: &mut Mcp) -> Result<(), String> {
    t.cx.say("\n-- other agents and the human's picks --");
    let mut mal = eng.mcp("mallory")?;
    mal.hello("mallory", "builder", None)?;
    let sp = Json::arr([Json::obj([
        ("name", Json::from("strength")),
        ("target", Json::from("light.key_intensity")),
        ("min", Json::Num(0.3)),
        ("max", Json::Num(1.0)),
        ("default", Json::Num(0.55)),
        ("apply", Json::obj([("file", Json::from("style.toml")), ("toml", Json::from("stage.game.key_intensity"))])),
    ])]);
    lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("vic")),
            ("subject", Json::obj([("stage", empty_obj())])),
            ("space", sp.clone()),
        ]),
    )?;
    wait_open(lead, "vic", Duration::from_secs(60))?;
    owner.json(
        "gallery_decide",
        Json::obj([
            ("id", Json::from("vic")),
            ("round", Json::Num(1.0)),
            ("decision", Json::from("accept")),
            ("variant", Json::Num(2.0)),
        ]),
    )?;
    let picked = lead
        .json("gallery_get", Json::obj([("id", Json::from("vic"))]))?
        .get("accepted")
        .cloned()
        .unwrap_or(Json::Null);
    for f in ["taste/galleries/vic.json", "Taste/galleries/vic.json", "./taste/galleries/vic.json"] {
        let evsp = Json::arr([Json::obj([
            ("name", Json::from("n")),
            ("target", Json::from("light.key_intensity")),
            ("min", Json::Num(0.0)),
            ("max", Json::Num(8.0)),
            ("step", Json::Num(1.0)),
            ("apply", Json::obj([("file", Json::from(f)), ("json", Json::from("rounds[0].decision.variant"))])),
        ])]);
        let e = refused_check(
            t,
            &mut mal,
            "gallery_create",
            Json::obj([
                ("id", Json::from("evil")),
                ("subject", Json::obj([("stage", empty_obj())])),
                ("space", evsp),
            ]),
        )?;
        let code = text(&e, "error").unwrap_or("");
        t.check(
            matches!(code, "reserved" | "bad_space" | "invalid_argument") && e.to_string().contains("taste"),
            format!("a gallery can't apply into taste state ({f}: {code})"),
        );
    }
    let f = mal.json("project_read", Json::obj([("path", Json::from("assets/taste/galleries/vic.json"))]))?;
    let mut forged = Json::parse(text(&f, "text").unwrap_or("{}")).unwrap_or_else(|_| empty_obj());
    if let Some(d) = at(&forged, "rounds.0.decision").cloned() {
        let mut d2 = d;
        d2.set("variant", Json::Num(3.0));
        if let Some(Json::Arr(rounds)) = forged.get("rounds").cloned() {
            let mut rounds = rounds;
            if let Some(r0) = rounds.first_mut() {
                r0.set("decision", d2);
            }
            forged.set("rounds", Json::Arr(rounds));
        }
    }
    let e = refused_check(
        t,
        &mut mal,
        "project_write",
        Json::obj([
            ("path", Json::from("assets/taste/galleries/vic.json")),
            ("text", Json::Str(format!("{}\n", forged.to_pretty()))),
            ("expect_version", f.get("version").cloned().unwrap_or(Json::Null)),
        ]),
    )?;
    t.check(
        text(&e, "error") == Some("reserved"),
        format!("project_write can't touch taste state ({:?})", text(&e, "error")),
    );
    let after_vic = lead
        .json("gallery_get", Json::obj([("id", Json::from("vic"))]))?
        .get("accepted")
        .cloned()
        .unwrap_or(Json::Null);
    t.check(!matches!(picked, Json::Null) && after_vic == picked, format!("the owner's pick on vic stands ({picked})"));

    lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("g3")),
            ("subject", Json::obj([("stage", empty_obj())])),
            ("space", sp.clone()),
        ]),
    )?;
    wait_open(lead, "g3", Duration::from_secs(60))?;
    let e = refused_check(
        t,
        &mut mal,
        "gallery_round",
        Json::obj([
            ("id", Json::from("g3")),
            ("variants", Json::arr([Json::obj([("strength", Json::Num(0.3))]), Json::obj([("strength", Json::Num(0.31))])])),
        ]),
    )?;
    t.check(text(&e, "error") == Some("not_allowed"), format!("a builder can't replace the lead's round ({:?})", text(&e, "error")));
    owner.json(
        "gallery_decide",
        Json::obj([
            ("id", Json::from("g3")),
            ("round", Json::Num(1.0)),
            ("decision", Json::from("edit")),
            ("variant", Json::Num(0.0)),
            ("note", Json::from("the owner's private words")),
        ]),
    )?;
    let h = mal.json(
        "world_history",
        Json::obj([("path_prefix", Json::from("/project/assets/taste/galleries/g3.json")), ("limit", Json::Num(20.0))]),
    )?;
    let own_ids: Vec<Json> = h
        .get("entries")
        .or_else(|| h.get("history"))
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|x| text(x, "by") == Some("owner-proxy"))
                .filter_map(|x| x.get("id").cloned())
                .collect()
        })
        .unwrap_or_default();
    if t.check(!own_ids.is_empty(), "the owner's pick is journaled") {
        let last_id = own_ids.last().cloned().unwrap_or(Json::Null);
        let e = refused_check(
            t,
            &mut mal,
            "world_undo",
            Json::obj([("ids", Json::arr([last_id])), ("force", Json::Bool(true))]),
        )?;
        let code = text(&e, "error").unwrap_or("");
        t.check(
            matches!(code, "not_yours" | "force_needs_lead"),
            format!("nobody force-undoes the owner's pick ({code})"),
        );
    }
    let q = lead.json("taste_query", Json::obj([("gallery", Json::from("g3"))]))?;
    let has_note = q
        .get("records")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|r| text(r, "note") == Some("the owner's private words")));
    t.check(has_note, "the pick and its note are still there");

    let e = refused_check(t, &mut mal, "claim_take", Json::obj([("path", Json::from("/project/assets/taste")), ("lease_s", Json::Num(60.0))]))?;
    t.check(text(&e, "error") == Some("reserved"), format!("no agent claims taste state ({:?})", text(&e, "error")));
    mal.json("claim_take", Json::obj([("path", Json::from("/project/assets")), ("lease_s", Json::Num(60.0))]))?;
    lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("g4")),
            ("subject", Json::obj([("stage", empty_obj())])),
            ("space", sp),
        ]),
    )?;
    wait_open(lead, "g4", Duration::from_secs(60))?;
    let (d_err, d) = owner.call_json(
        "gallery_decide",
        Json::obj([
            ("id", Json::from("g4")),
            ("round", Json::Num(1.0)),
            ("decision", Json::from("edit")),
            ("variant", Json::Num(1.0)),
            ("note", Json::from("darker")),
        ]),
    )?;
    t.check(!d_err && d.get("error").is_none(), format!("the owner picks under a builder's claim on the assets folder ({:?})", d.get("error")));
    mal.json("claim_release", Json::obj([("all", Json::Bool(true))]))?;

    let e = refused_check(t, lead, "project_delete", Json::obj([("path", Json::from("assets/taste/galleries/g3.json"))]))?;
    t.check(text(&e, "error") == Some("reserved"), format!("project_delete refuses taste state ({:?})", text(&e, "error")));
    let e = refused_check(t, &mut mal, "gallery_delete", Json::obj([("id", Json::from("g3"))]))?;
    t.check(text(&e, "error") == Some("not_allowed"), format!("a builder can't delete the lead's gallery ({:?})", text(&e, "error")));
    let d = lead.json("gallery_delete", Json::obj([("id", Json::from("g3"))]))?;
    t.check(d.get("deleted").and_then(Json::as_bool) == Some(true), "the lead deletes it");
    let e = refused_check(t, lead, "gallery_get", Json::obj([("id", Json::from("g3"))]))?;
    t.check(text(&e, "error") == Some("gallery_not_found"), "and it is gone");
    if let Some(j) = d.get("journal").cloned() {
        lead.json("world_undo", Json::obj([("ids", Json::arr([j]))]))?;
        let g = lead.json("gallery_get", Json::obj([("id", Json::from("g3"))]))?;
        let rounds = g.get("rounds").and_then(Json::as_u64).unwrap_or(0);
        t.check(
            text(&g, "id") == Some("g3") && rounds >= 1,
            format!("undoing the delete brings it back at once (the cache follows the files: rounds {rounds})"),
        );
    }
    for gid in ["vic", "g3", "g4"] {
        let _ = lead.json("gallery_delete", Json::obj([("id", Json::from(gid))]));
    }
    mal.close();
    Ok(())
}

fn headstones(
    t: &mut Tally<'_>,
    lead: &mut Mcp,
    owner: &mut Mcp,
    reviewer: &mut Mcp,
    assets: &Path,
    report: &mut Json,
) -> Result<(), String> {
    t.cx.say("\n-- headstone proportions: picks by an agent speaking for the owner --");
    let space = Json::arr([
        Json::obj([("name", Json::from("width")), ("target", Json::from("scale.x")), ("min", Json::Num(0.75)), ("max", Json::Num(1.4)), ("default", Json::Num(1.0))]),
        Json::obj([("name", Json::from("height")), ("target", Json::from("scale.y")), ("min", Json::Num(0.75)), ("max", Json::Num(1.4)), ("default", Json::Num(1.0))]),
    ]);
    let mut g = lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("headstones")),
            ("title", Json::from("Headstone proportions")),
            ("subject", Json::obj([("recipe", Json::from("recipes/tombstone.json")), ("rig", Json::from("game"))])),
            ("space", space),
            ("variants", Json::Num(6.0)),
        ]),
    )?;
    let n_vars = at(&g, "round.variants").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(
        g.get("rounds").and_then(Json::as_u64) == Some(1) && n_vars == 6,
        format!("a 6-variant recipe gallery on the stage ({:?})", g.get("problem")),
    );
    let no = refused_check(
        t,
        lead,
        "gallery_decide",
        Json::obj([
            ("id", Json::from("headstones")),
            ("round", Json::Num(1.0)),
            ("decision", Json::from("accept")),
            ("variant", Json::Num(0.0)),
        ]),
    )?;
    t.check(text(&no, "error") == Some("owner_only"), "a lead can't pick for the human (owner_only)");
    let seq = g.get("seq").cloned().unwrap_or(Json::Num(0.0));
    owner.json(
        "gallery_decide",
        Json::obj([
            ("id", Json::from("headstones")),
            ("round", Json::Num(1.0)),
            ("decision", Json::from("edit")),
            ("variant", Json::Num(3.0)),
            ("chips", Json::arr([Json::from("bigger")])),
            ("note", Json::from("taller and narrower")),
        ]),
    )?;
    g = lead.json(
        "gallery_wait",
        Json::obj([("id", Json::from("headstones")), ("after", seq), ("timeout_s", Json::Num(25.0))]),
    )?;
    let r1 = lead.json("gallery_get", Json::obj([("id", Json::from("headstones")), ("round", Json::Num(1.0))]))?;
    let w = at(&r1, "round.variants.3.values.width").and_then(Json::as_f64).unwrap_or(1.0);
    let h = at(&r1, "round.variants.3.values.height").and_then(Json::as_f64).unwrap_or(1.0);
    for (k, (dw, dh, final_pick)) in [(0.02, 0.0, false), (-0.02, 0.02, true)].iter().enumerate() {
        let near = Json::arr([
            Json::obj([("width", Json::Num(w)), ("height", Json::Num(h))]),
            Json::obj([("width", Json::Num(round4(w + dw))), ("height", Json::Num(round4(h + dh)))]),
            Json::obj([("width", Json::Num(round4(w + 0.2))), ("height", Json::Num(h))]),
            Json::obj([("width", Json::Num(w)), ("height", Json::Num(round4((h - 0.25).max(0.75))))]),
        ]);
        let r = lead.json("gallery_round", Json::obj([("id", Json::from("headstones")), ("variants", near)]))?;
        t.check(text(&r, "status") == Some("rendering"), format!("the agent's own round {} ({r})", k + 1));
        let want_round = r.get("round").and_then(Json::as_u64);
        if let Some(next_g) = wait_for(Duration::from_secs(30), Duration::from_millis(150), || {
            let j = lead.json("gallery_get", Json::obj([("id", Json::from("headstones"))]))?;
            let ok = text(&j, "status") == Some("open")
                && text(&j, "round.made") == Some("agent")
                && j.get("rounds").and_then(Json::as_u64) == want_round;
            Ok(ok.then_some(j))
        })? {
            g = next_g;
        }
        owner.json(
            "gallery_decide",
            Json::obj([
                ("id", Json::from("headstones")),
                ("round", g.get("rounds").cloned().unwrap_or(Json::Num(1.0))),
                ("decision", Json::from(if *final_pick { "accept" } else { "edit" })),
                ("variant", Json::Num(1.0)),
            ]),
        )?;
        if !final_pick {
            g = lead.json(
                "gallery_wait",
                Json::obj([
                    ("id", Json::from("headstones")),
                    ("after", g.get("seq").cloned().unwrap_or(Json::Num(0.0))),
                    ("timeout_s", Json::Num(25.0)),
                ]),
            )?;
        }
    }
    let sug = lead.json("taste_suggest", Json::obj([("action", Json::from("list"))]))?;
    let ours: Vec<Json> = sug
        .get("suggestions")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|s| matches!(text(s, "target"), Some("scale.x" | "scale.y")))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let whats: Vec<&str> = ours.iter().filter_map(|s| text(s, "what")).collect();
    t.check(
        !ours.is_empty() && text(&ours[0], "kind") == Some("prior"),
        format!("three distinct agreeing picks suggest a prior ({whats:?})"),
    );
    report.set("headstones_cost", g.get("render_cost").cloned().unwrap_or(Json::Null));
    if let Some(first) = ours.first() {
        let sub = lead.json(
            "taste_suggest",
            Json::obj([("action", Json::from("submit")), ("id", first.get("id").cloned().unwrap_or(Json::Null))]),
        )?;
        t.check(text(&sub, "state") == Some("submitted"), "the suggestion goes to the review queue");
        let sid = sub.get("submission").cloned().unwrap_or(Json::Null);
        let no = refused_check(
            t,
            reviewer,
            "review_decide",
            Json::obj([("ids", Json::arr([sid.clone()])), ("verdict", Json::from("approved")), ("note", Json::from("yes"))]),
        )?;
        let no_s: String = no.to_string().chars().take(160).collect();
        t.check(text(&no, "results.0.error") == Some("owner_only"), format!("a reviewer can't approve a taste result ({no_s})"));
        let dec = owner.json(
            "review_decide",
            Json::obj([("ids", Json::arr([sid])), ("verdict", Json::from("approved")), ("note", Json::from("yes"))]),
        )?;
        let applied = at(&dec, "results.0.applied").cloned().unwrap_or_else(empty_obj);
        t.check(text(&applied, "state") == Some("applied"), format!("the owner approving it writes it ({applied})"));
        let target = text(first, "target").unwrap_or("");
        let pri = disk_text(&assets.join("style").join("priors.json"), Some(target), Duration::from_secs(8));
        t.check(pri.contains(target), "the prior is in style/priors.json (tracked: an approved result)");
    }
    let q = lead.json("taste_query", Json::obj([("subject", Json::from("tombstone"))]))?;
    let has_note = q
        .get("records")
        .and_then(Json::as_array)
        .is_some_and(|arr| arr.iter().any(|r| text(r, "note") == Some("taller and narrower")));
    t.check(
        q.get("total").and_then(Json::as_u64) == Some(3) && has_note,
        format!("the preference store has the three decisions and the note ({:?})", q.get("total")),
    );
    Ok(())
}

fn cant_afford(t: &mut Tally<'_>, lead: &mut Mcp, win: &mut Window, assets: &Path, report: &mut Json) -> Result<(), String> {
    t.cx.say("\n-- the \"can't afford\" colour on the HUD's panel --");
    let space = Json::arr([Json::obj([
        ("name", Json::from("cant_afford")),
        ("target", Json::from("ui.cant_afford")),
        ("kind", Json::from("colour")),
        ("base", Json::from("#b3a78f")),
        ("spread", Json::obj([("l", Json::Num(0.14)), ("c", Json::Num(0.06)), ("h", Json::Num(50.0))])),
        ("apply", Json::obj([("file", Json::from("ui/theme.json")), ("json", Json::from("colors.cant_afford"))])),
    ])]);
    let subject = Json::obj([(
        "ui",
        Json::obj([
            ("panel", Json::from("#2b3038")),
            ("camera", Json::from("window")),
            (
                "lines",
                Json::arr([
                    Json::obj([("text", Json::from("Rune pillar  120")), ("color", Json::from("#ece6d6"))]),
                    Json::obj([("text", Json::from("Not enough dust")), ("color", Json::from("$cant_afford"))]),
                    Json::obj([("text", Json::from("Dust 80")), ("color", Json::from("#b9b2a1"))]),
                ]),
            ),
        ]),
    )]);
    let g = lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("cant_afford")),
            ("title", Json::from("Which colour says \"can't afford\"?")),
            ("subject", subject),
            ("space", space),
            ("open", Json::Bool(true)),
        ]),
    )?;
    t.check(g.get("rounds").and_then(Json::as_u64) == Some(1), format!("the ui gallery's round 1 ({:?})", g.get("problem")));
    let vars = at(&g, "round.variants").and_then(Json::as_array).unwrap_or(&[]);
    let ratios: Vec<f64> = vars
        .iter()
        .filter_map(|v| {
            at(v, "measures.text")
                .and_then(Json::as_array)?
                .iter()
                .find(|x| text(x, "text") == Some("Not enough dust"))
                .and_then(|x| x.get("contrast_ratio").and_then(Json::as_f64))
        })
        .collect();
    let n = vars.len();
    t.check(ratios.len() == n, format!("each tile reports the label's contrast against the panel ({:?}...)", &ratios[..ratios.len().min(3)]));
    t.check(n >= 5, format!("the round keeps at least 5 tiles that read apart ({n})"));
    if n < 9 {
        let fit_v = at(&g, "round.fit").and_then(Json::as_u64);
        t.check(fit_v == Some(n as u64), format!("a trimmed round says how many fit the style rules (fit {fit_v:?})"));
    }
    let labels: Vec<&str> = vars
        .iter()
        .filter_map(|v| at(v, "values.cant_afford").and_then(Json::as_str))
        .collect();
    let gap = min_gap(&labels);
    t.check(gap >= 0.05, format!("the nine labels read apart (min dE {gap:.3}: {labels:?})"));
    let s = win.ready(lead, "cant_afford", 1)?;
    win.shot("cant_afford_round1");

    let mut readable: Vec<(i32, usize)> = Vec::new();
    for (i, v) in vars.iter().enumerate() {
        let Some(texts) = at(v, "measures.text").and_then(Json::as_array) else {
            continue;
        };
        let dust = texts.iter().find(|x| text(x, "text") == Some("Not enough dust"));
        let normal = texts.iter().find(|x| text(x, "text") == Some("Rune pillar  120"));
        if let (Some(d), Some(nm)) = (dust, normal) {
            let cr = d.get("contrast_ratio").and_then(Json::as_f64).unwrap_or(0.0);
            let dl = d.get("delta_l").and_then(Json::as_f64).unwrap_or(0.0);
            let nl = nm.get("delta_l").and_then(Json::as_f64).unwrap_or(0.0);
            if cr >= 4.5 && dl < nl - 0.02 {
                readable.push((rgb_chroma(text(d, "color").unwrap_or("")), i));
            }
        }
    }
    let best = readable.iter().min().map_or(0, |x| x.1);
    t.check(!readable.is_empty(), format!("some variant is dimmer than the normal text and still readable ({} of 9)", readable.len()));
    if let Some(r) = rect_of(&s, &format!("tile{best}")) {
        click_rect(win.hwnd, r, false, 0.5, 0.5);
    }
    std::thread::sleep(Duration::from_millis(300));
    win.press(t, lead, "cant_afford", "gl_accept")?;
    let g2 = wait_for(Duration::from_secs(10), Duration::from_millis(150), || {
        let j = lead.json("gallery_get", Json::obj([("id", Json::from("cant_afford"))]))?;
        Ok((text(&j, "status") == Some("accepted")).then_some(j))
    })?;
    t.check(g2.is_some(), "accepted at the window");
    let a = lead.json("gallery_apply", Json::obj([("id", Json::from("cant_afford"))]))?;
    let chosen = g2.as_ref().and_then(|j| text(j, "accepted.cant_afford")).unwrap_or("?").to_owned();
    let needle = format!("\"cant_afford\": \"{chosen}\"");
    let theme = disk_text(&assets.join("ui").join("theme.json"), Some("cant_afford"), Duration::from_secs(8));
    t.check(theme.contains(&needle), format!("gallery_apply adds colors.cant_afford = {chosen} to ui/theme.json"));
    for find in [
        r#""color": "fire", "visible": "!affordable""#,
        r#""color": "fire", "visible": "selected && !affordable""#,
    ] {
        lead.json(
            "project_patch",
            Json::obj([
                ("path", Json::from("assets/ui/hud.json")),
                ("ops", Json::arr([Json::obj([("find", Json::from(find)), ("replace", Json::from(find.replace("\"fire\"", "\"cant_afford\"")))])])),
            ]),
        )?;
    }
    report.set("cant_afford", Json::obj([("chosen", Json::from(chosen)), ("applied", a)]));
    Ok(())
}

fn board(t: &mut Tally<'_>, lead: &mut Mcp, assets: &Path, report: &mut Json) -> Result<(), String> {
    t.cx.say("\n-- a reference board --");
    let bdir = assets.join("taste").join("boards").join("moonlit");
    std::fs::create_dir_all(&bdir).map_err(|e| format!("{}: {e}", bdir.display()))?;
    moonlit_reference(&bdir.join("night_sky.png"), 320, 180)?;
    let mut view = view_of(assets)?;
    view.set("width", Json::Num(480.0));
    view.set("height", Json::Num(270.0));
    view.set("ids", Json::Bool(false));
    let f = lead.json("sight_frame", view)?;
    let src = text(&f, "image.path").ok_or_else(|| "sight_frame missing image.path".to_owned())?;
    std::fs::copy(src, bdir.join("sepulcra_now.png"))
        .map_err(|e| format!("copy {src} -> sepulcra_now.png: {e}"))?;
    let m = lead.json("board_measure", Json::obj([("board", Json::from("moonlit"))]))?;
    let img_count = m.get("images").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(
        img_count == 2 && at(&m, "targets.value_p50").is_some(),
        format!("board_measure measures 2 images and writes targets ({:?})", m.get("file")),
    );
    let c = lead.json("board_check", Json::obj([("board", Json::from("moonlit")), ("camera", Json::from("window"))]))?;
    let rules: BTreeSet<&str> = c
        .get("findings")
        .and_then(Json::as_array)
        .map(|arr| arr.iter().filter_map(|x| text(x, "rule")).collect())
        .unwrap_or_default();
    t.check(
        rules.contains("board:moonlit.value_p50") && rules.contains("board:moonlit.palette_distance"),
        format!("board_check reports each measure with its rule ({:?} failed)", c.get("failed")),
    );
    let nope = refused_check(t, lead, "board_check", Json::obj([("board", Json::from("nope")), ("camera", Json::from("window"))]))?;
    t.check(text(&nope, "error") == Some("board_not_found"), "an unmeasured board is refused");
    report.set(
        "board",
        Json::obj([
            ("targets", m.get("targets").cloned().unwrap_or(Json::Null)),
            ("check", c),
        ]),
    );
    Ok(())
}

fn interface_variant_gap(vs: &[Json]) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..vs.len() {
        for j in (i + 1)..vs.len() {
            let mut pair_max = 0.0_f64;
            if let (Json::Obj(a), Json::Obj(b)) = (&vs[i], &vs[j]) {
                for (k, va) in a {
                    let Some(sa) = va.as_str().filter(|s| s.starts_with('#')) else {
                        continue;
                    };
                    if let Some(sb) = b
                        .iter()
                        .find(|(bk, _)| bk == k)
                        .and_then(|(_, bv)| bv.as_str())
                        .filter(|s| s.starts_with('#'))
                    {
                        pair_max = pair_max.max(min_gap(&[sa, sb]));
                    }
                }
            }
            if pair_max < best {
                best = pair_max;
            }
        }
    }
    if best.is_finite() { best } else { 1.0 }
}

fn onboarding(
    t: &mut Tally<'_>,
    lead: &mut Mcp,
    owner: &mut Mcp,
    win: &mut Window,
    assets: &Path,
    report: &mut Json,
) -> Result<(), String> {
    t.cx.say("\n-- the style configurator at the window --");
    let st = lead.json(
        "style_onboard",
        Json::obj([
            ("action", Json::from("start")),
            ("subject", Json::obj([("scene", Json::obj([("camera", Json::from("window"))]))])),
            ("open", Json::Bool(true)),
        ]),
    )?;
    t.check(
        text(&st, "state") == Some("running") && at(&st, "steps.0.gallery").is_some_and(|v| !matches!(v, Json::Null)),
        format!("onboarding starts on step 1 ({:?})", at(&st, "steps.0")),
    );
    for (k, step) in ["base", "light", "atmosphere", "interface"].iter().enumerate() {
        let st = lead.json("style_onboard", Json::obj([("action", Json::from("status"))]))?;
        let gid = text(&st, &format!("steps.{k}.gallery")).unwrap_or("").to_owned();
        if !t.check(!gid.is_empty(), format!("step {} ({step}) has a gallery", k + 1)) {
            return Ok(());
        }
        let s = win.ready(lead, &gid, 1)?;
        win.shot(&format!("onboarding_{step}"));
        if *step == "interface" {
            let gg = lead.json("gallery_get", Json::obj([("id", Json::from(gid.as_str()))]))?;
            let vs = variant_values(&gg);
            let gap = interface_variant_gap(&vs);
            let accents: Vec<&str> = vs.iter().filter_map(|v| text(v, "accent")).collect();
            t.check(
                gap >= 0.05,
                format!("the interface step's variants all read apart (closest pair dE {gap:.3}; accents {accents:?})"),
            );
        }
        let tile = if *step == "base" { 0 } else { 4 };
        if let Some(r) = rect_of(&s, &format!("tile{tile}")) {
            click_rect(win.hwnd, r, false, 0.5, 0.5);
        }
        std::thread::sleep(Duration::from_millis(400));
        win.press(t, lead, &gid, "gl_accept")?;
        let ok = wait_for(Duration::from_secs(6), Duration::from_millis(150), || {
            let j = lead.json("gallery_get", Json::obj([("id", Json::from(gid.as_str()))]))?;
            Ok((text(&j, "status") == Some("accepted")).then_some(true))
        })?
        .unwrap_or(false);
        if !ok {
            let sc = win.screen(lead, &gid)?;
            t.cx.say(format!(
                "     (step {step}: not accepted; screen selected={:?} last_action={:?})",
                sc.get("selected"),
                sc.get("last_action")
            ));
        }
        t.check(ok, format!("step {step}: \"This one\" at the window"));
        if k < 3 {
            let nxt = wait_for(Duration::from_secs(10), Duration::from_millis(150), || {
                let st2 = lead.json("style_onboard", Json::obj([("action", Json::from("status"))]))?;
                Ok(text(&st2, &format!("steps.{}.gallery", k + 1)).map(str::to_owned))
            })?;
            let open = match &nxt {
                Some(n) => win.screen(lead, n)?.get("open").and_then(Json::as_bool) == Some(true),
                None => false,
            };
            t.check(
                nxt.is_some() && open,
                format!("the next step ({nxt:?}) opens on the window by itself"),
            );
        }
    }
    let st = wait_for(Duration::from_secs(10), Duration::from_millis(150), || {
        let j = lead.json("style_onboard", Json::obj([("action", Json::from("status"))]))?;
        Ok((text(&j, "state") == Some("proposed")).then_some(j))
    })?;
    t.check(
        st.as_ref().is_some_and(|j| j.get("submission").is_some_and(|v| !matches!(v, Json::Null))),
        format!("after the last step the result is on the review queue ({st:?})"),
    );
    let before = std::fs::read_to_string(assets.join("style.toml")).unwrap_or_default();
    t.check(!assets.join("style").join("notes.md").exists(), "nothing is written before it is approved");
    if let Some(st) = st {
        let spoof = refused_check(
            t,
            lead,
            "review_submit",
            Json::obj([
                ("title", Json::from("A new iron fence")),
                ("kind", Json::from("changes")),
                ("summary", Json::from("fence")),
                ("batch", Json::from("taste_onboarding")),
                ("journal_since", Json::Num(1.0)),
            ]),
        )?;
        t.check(text(&spoof, "error") == Some("reserved"), format!("taste batches are the taste tools' ({:?})", text(&spoof, "error")));
        let sid = st.get("submission").cloned().unwrap_or(Json::Null);
        let dec = owner.json(
            "review_decide",
            Json::obj([("ids", Json::arr([sid])), ("verdict", Json::from("approved")), ("note", Json::from("this is the look"))]),
        )?;
        t.check(at(&dec, "results.0.applied.style_toml").is_some(), "approving it writes style.toml and the notes");
        let notes = disk_text(&assets.join("style").join("notes.md"), Some("## Base style"), Duration::from_secs(8));
        let after = disk_text(&assets.join("style.toml"), Some("[look]"), Duration::from_secs(8));
        t.check(
            after != before && after.contains("[look]") && after.contains("cant_afford") && after.contains("[motion]"),
            "style.toml has the chosen look, its other tables kept",
        );
        t.check(notes.contains("## Base style") && notes.contains("accepted in round 1"), "the notes say what was chosen");
        let head: String = notes.chars().take(600).collect();
        report.set("onboarding", Json::obj([("style_toml_bytes", Json::Num(after.len() as f64)), ("notes", Json::from(head))]));
    }
    Ok(())
}

fn back_to_back(t: &mut Tally<'_>, lead: &mut Mcp, report: &mut Json) -> Result<(), String> {
    t.cx.say("\n-- gallery rounds back to back --");
    let space = Json::arr([Json::obj([
        ("name", Json::from("width")),
        ("target", Json::from("scale.x")),
        ("min", Json::Num(0.75)),
        ("max", Json::Num(1.4)),
        ("default", Json::Num(1.0)),
    ])]);
    lead.json(
        "gallery_create",
        Json::obj([
            ("id", Json::from("drop")),
            ("title", Json::from("Back to back")),
            ("subject", Json::obj([("recipe", Json::from("recipes/tombstone.json"))])),
            ("space", space),
            ("variants", Json::Num(2.0)),
        ]),
    )?;
    let mut codes: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for k in 0..30usize {
        let w = ((0.8 + 0.01 * k as f64) * 1000.0).round() / 1000.0;
        let (is_err, parsed) = lead.call_json(
            "gallery_round",
            Json::obj([
                ("id", Json::from("drop")),
                ("variants", Json::arr([Json::obj([("width", Json::Num(w))])])),
            ]),
        )?;
        let code = if is_err {
            text(&parsed, "error").unwrap_or("error").to_owned()
        } else {
            "ok".to_owned()
        };
        *codes.entry(code).or_default() += 1;
    }
    let ok_n = codes.get("ok").copied().unwrap_or(0);
    let stale_n = codes.get("stale_round").copied().unwrap_or(0);
    let answered = ok_n + stale_n;
    t.check(
        answered == 30 && ok_n >= 20,
        format!("30 gallery rounds back to back are all answered, none no_answer ({codes:?})"),
    );
    let code_json = Json::Obj(codes.into_iter().map(|(k, v)| (k, Json::Num(v as f64))).collect());
    report.set("back_to_back", code_json);
    let _ = lead.json("gallery_delete", Json::obj([("id", Json::from("drop"))]));
    Ok(())
}

fn find_latest_packet(dir: &Path, name: &str) -> Option<PathBuf> {
    let mut hits: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(dir).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && e.file_name().to_string_lossy().starts_with("run-") {
            let cand = p.join(name);
            if cand.is_file() {
                let mt = std::fs::metadata(&cand)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                hits.push((mt, cand));
            }
        }
    }
    hits.sort_by_key(|(mt, _)| *mt);
    hits.pop().map(|(_, p)| p)
}

fn measure_gaps(p0: &Path, p1: &Path) -> Result<Vec<f64>, String> {
    let j0 = Json::parse(&std::fs::read_to_string(p0).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", p0.display()))?;
    let j1 = Json::parse(&std::fs::read_to_string(p1).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", p1.display()))?;
    let t0 = j0.get("tiles").and_then(Json::as_array).unwrap_or(&[]);
    let t1 = j1.get("tiles").and_then(Json::as_array).unwrap_or(&[]);
    if t0.len() != t1.len() {
        return Ok(vec![1.0]);
    }
    Ok(t0
        .iter()
        .zip(t1.iter())
        .map(|(a, b)| {
            let e0 = at(a, "measures.edge_density").and_then(Json::as_f64).unwrap_or(0.0);
            let e1 = at(b, "measures.edge_density").and_then(Json::as_f64).unwrap_or(0.0);
            let c0 = at(a, "measures.contrast").and_then(Json::as_f64).unwrap_or(0.0);
            let c1 = at(b, "measures.contrast").and_then(Json::as_f64).unwrap_or(0.0);
            round4((e0 - e1).abs() + (c0 - c1).abs())
        })
        .collect())
}

fn restart(t: &mut Tally<'_>, exe: &Path, port: u64, out: &Path, assets: &Path) -> Result<(), String> {
    t.cx.say("\n-- after a restart on a fresh captures folder --");
    let repo = root();
    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures-restart").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let ve;
    {
        let mut eng = ProcEngine::start(
            exe,
            port,
            &out.join("engine-restart.log"),
            &[
                "--adapter", ADAPTER,
                "--size", "1280x800",
                "--assets", &assets_s,
                "--captures", &caps_s,
                "--worlds", &worlds_s,
                "--saves", &saves_s,
                "--lead", "conductor",
                "--owner", "owner-proxy",
                "--reviewer", "critic",
                "--reviewer", "pacer",
                "--reviewer", "pacer2",
                "--",
                "--seed", "7",
                "--mute",
                "--title", "off",
                "--intro", "off",
            ],
            &repo,
        )?;
        let res = (|| -> Result<(), String> {
            let mut lead = eng.mcp("lead")?;
            lead.hello("conductor", "lead", None)?;
            let hwnd = wait_for(Duration::from_secs(15), Duration::from_millis(150), || {
                Ok(probe::window_of(eng.pid()))
            })?
            .ok_or_else(|| "restart engine window not found".to_owned())?;
            let mut win = Window::new(hwnd, out);
            lead.json("gallery_open", Json::obj([("id", Json::from("restart"))]))?;
            let s = win.ready(&mut lead, "restart", 1)?;
            t.check(s.get("sheet_shown").and_then(Json::as_bool) == Some(true), "the open round's sheet is made again and shown");
            let before = find_latest_packet(&out.join("captures"), "gallery-restart-r1.json");
            let after = find_latest_packet(&out.join("captures-restart"), "gallery-restart-r1.json");
            if t.check(before.is_some() && after.is_some(), "both sheets' packets are there") {
                let gaps = measure_gaps(&before.unwrap(), &after.unwrap())?;
                let max_gap = gaps.iter().copied().fold(0.0_f64, f64::max);
                t.check(max_gap <= 0.004, format!("the sheet made again shows the same world (measure gaps {gaps:?})"));
            }
            win.shot("restart_round1");
            if let Some(r) = rect_of(&s, "tile1") {
                click_rect(hwnd, r, false, 0.5, 0.5);
            }
            std::thread::sleep(Duration::from_millis(400));
            win.press(t, &mut lead, "restart", "gl_accept")?;
            let ok = wait_for(Duration::from_secs(10), Duration::from_millis(150), || {
                let j = lead.json("gallery_get", Json::obj([("id", Json::from("restart"))]))?;
                Ok((text(&j, "status") == Some("accepted")).then_some(true))
            })?
            .unwrap_or(false);
            t.check(ok, "and decided at the window");
            lead.close();
            Ok(())
        })();
        let (_, log) = eng.stop()?;
        ve = ProcEngine::validation_errors(&log);
        res?;
    }
    t.check(ve == Some(0), format!("no validation errors after the restart ({ve:?})"));
    Ok(())
}

fn collect_sheets(dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_sheets(&p, out);
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.starts_with("gallery-") && name.ends_with(".png") {
                out.push(name.to_owned());
            }
        }
    }
}

/// Runs `gallery_check`: galleries, pick flow (with right-click dislike), preference store,
/// reference board, style configurator, back-to-back rounds, and restart recovery.
pub fn gallery_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("sepulcra", true);
    let port = cx.port;
    let out = cx.out.clone();
    let repo = root();
    for d in ["assets", "worlds", "saves"] {
        remove_tree(&out.join(d))?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    if let Ok(entries) = std::fs::read_dir(&out) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("window_") && name.ends_with(".png") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let assets = out.join("assets");
    copy_tree(&repo.join("games").join("sepulcra").join("assets"), &assets)?;
    let mut report = empty_obj();
    let mut t = Tally::new(cx);

    let assets_s = assets.to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();
    let saves_s = out.join("saves").to_string_lossy().into_owned();
    let ve;
    {
        let mut eng = ProcEngine::start(
            &exe,
            port,
            &out.join("engine.log"),
            &[
                "--adapter", ADAPTER,
                "--size", "1280x800",
                "--assets", &assets_s,
                "--captures", &caps_s,
                "--worlds", &worlds_s,
                "--saves", &saves_s,
                "--lead", "conductor",
                "--owner", "owner-proxy",
                "--reviewer", "critic",
                "--reviewer", "pacer",
                "--reviewer", "pacer2",
                "--",
                "--seed", "7",
                "--mute",
                "--title", "off",
                "--intro", "off",
            ],
            &repo,
        )?;
        let res = (|| -> Result<(), String> {
            let mut lead = eng.mcp("lead")?;
            let mut owner = eng.mcp("owner")?;
            let mut reviewer = eng.mcp("reviewer")?;
            lead.hello("conductor", "lead", None)?;
            owner.hello("owner-proxy", "owner", None)?;
            reviewer.hello("critic", "reviewer", None)?;
            let tools = lead.tools()?;
            t.check(
                TASTE_TOOLS.iter().all(|name| tools.iter().any(|x| x == name)),
                "the taste tools are listed",
            );
            lead.json("play_new", Json::obj([("seed", Json::Num(7.0))]))?;
            std::thread::sleep(Duration::from_secs(2));
            let Some(hwnd) = wait_for(Duration::from_secs(15), Duration::from_millis(150), || {
                Ok(probe::window_of(eng.pid()))
            })? else {
                t.check(false, "the engine's window is found");
                return Ok(());
            };
            t.check(true, "the engine's window is found");
            let mut win = Window::new(hwnd, &out);
            moonlight(&mut t, &mut lead, &mut win, &assets, &mut report)?;
            agents(&mut t, &eng, &mut lead, &mut owner)?;
            headstones(&mut t, &mut lead, &mut owner, &mut reviewer, &assets, &mut report)?;
            cant_afford(&mut t, &mut lead, &mut win, &assets, &mut report)?;
            board(&mut t, &mut lead, &assets, &mut report)?;
            onboarding(&mut t, &mut lead, &mut owner, &mut win, &assets, &mut report)?;

            lead.json("gallery_close", empty_obj())?;
            std::thread::sleep(Duration::from_millis(500));
            win.shot("hud_after");
            let ps = lead.json("play_state", empty_obj())?;
            t.check(
                ps.get("paused").and_then(Json::as_bool) == Some(false),
                format!("the game resumes when the screen closes (paused={:?})", ps.get("paused")),
            );

            // Fog parameter that shows nothing from above.
            lead.json(
                "gallery_create",
                Json::obj([
                    ("id", Json::from("fog_only")),
                    ("title", Json::from("Fog from above")),
                    ("subject", Json::obj([("scene", Json::obj([("camera", Json::from("window"))]))])),
                    ("space", Json::arr([Json::obj([("name", Json::from("fog")), ("target", Json::from("fog.density")), ("min", Json::Num(0.0)), ("max", Json::Num(0.04))])])),
                    ("variants", Json::Num(4.0)),
                ]),
            )?;
            let r = lead.json(
                "gallery_round",
                Json::obj([
                    ("id", Json::from("fog_only")),
                    (
                        "variants",
                        Json::arr([
                            Json::obj([("fog", Json::Num(0.010))]),
                            Json::obj([("fog", Json::Num(0.011))]),
                            Json::obj([("fog", Json::Num(0.012))]),
                            Json::obj([("fog", Json::Num(0.013))]),
                        ]),
                    ),
                ]),
            )?;
            let want_r = r.get("round").and_then(Json::as_u64);
            let fog = wait_for(Duration::from_secs(30), Duration::from_millis(150), || {
                let j = lead.json("gallery_get", Json::obj([("id", Json::from("fog_only"))]))?;
                Ok((j.get("rounds").and_then(Json::as_u64) == want_r && text(&j, "status") == Some("open")).then_some(j))
            })?
            .unwrap_or_else(empty_obj);
            let alike = at(&fog, "warning.rendered_alike").and_then(Json::as_array).unwrap_or(&[]);
            t.check(
                !alike.is_empty(),
                format!("a parameter that shows nothing is reported (round {:?}, rendered_alike {alike:?})", fog.get("rounds")),
            );

            // Agent's own pause outlasts the gallery screen.
            lead.json("gallery_open", Json::obj([("id", Json::from("fog_only"))]))?;
            wait_for(Duration::from_secs(5), Duration::from_millis(150), || {
                Ok((lead.json("play_state", empty_obj())?.get("paused").and_then(Json::as_bool) == Some(true)).then_some(true))
            })?;
            lead.json("play_control", Json::obj([("paused", Json::Bool(true))]))?;
            lead.json("gallery_close", empty_obj())?;
            std::thread::sleep(Duration::from_millis(600));
            t.check(
                lead.json("play_state", empty_obj())?.get("paused").and_then(Json::as_bool) == Some(true),
                "an agent's own pause outlasts the gallery screen",
            );
            lead.json("play_control", Json::obj([("paused", Json::Bool(false))]))?;
            let resumed = wait_for(Duration::from_secs(5), Duration::from_millis(150), || {
                Ok((lead.json("play_state", empty_obj())?.get("paused").and_then(Json::as_bool) == Some(false)).then_some(true))
            })?
            .unwrap_or(false);
            t.check(resumed, "and it resumes when the agent says");

            let g = lead.json(
                "gallery_create",
                Json::obj([
                    ("id", Json::from("restart")),
                    ("title", Json::from("After a restart")),
                    ("subject", Json::obj([("scene", Json::obj([("camera", Json::from("window"))]))])),
                    ("space", Json::arr([Json::obj([
                        ("name", Json::from("moon")),
                        ("target", Json::from("light.key_color")),
                        ("kind", Json::from("colour")),
                        ("base", Json::from("#d0d9f0")),
                        ("spread", Json::obj([("l", Json::Num(0.1)), ("c", Json::Num(0.06)), ("h", Json::Num(60.0))])),
                    ])])),
                    ("variants", Json::Num(4.0)),
                ]),
            )?;
            t.check(g.get("warning").is_none_or(|w| matches!(w, Json::Null)), format!("a visible parameter's round has no look-alike tiles ({:?})", g.get("warning")));
            t.check(g.get("rounds").and_then(Json::as_u64) == Some(1), "a gallery left open for the restart");

            let mut hud_view = view_of(&assets)?;
            hud_view.set("width", Json::Num(1280.0));
            hud_view.set("height", Json::Num(800.0));
            hud_view.set("include_ui", Json::Bool(true));
            hud_view.set("ids", Json::Bool(false));
            let f = lead.json("sight_frame", hud_view)?;
            if let Some(src) = text(&f, "image.path") {
                std::fs::copy(src, out.join("hud_after.png"))
                    .map_err(|e| format!("copy {src} -> hud_after.png: {e}"))?;
            }
            let q = lead.json("taste_query", Json::obj([("limit", Json::Num(64.0))]))?;
            let total = q.get("total").and_then(Json::as_u64).unwrap_or(0);
            report.set(
                "store",
                Json::obj([
                    ("records", Json::Num(total as f64)),
                    ("galleries", q.get("galleries").cloned().unwrap_or(Json::Null)),
                    ("priors", q.get("priors").cloned().unwrap_or(Json::Null)),
                ]),
            );
            t.check(
                total >= 13,
                format!("the preference store holds every decision ({total} records in {:?} galleries)", q.get("galleries")),
            );
            report.set("window_shots", Json::arr(win.shots.iter().map(|s| Json::from(s.as_str()))));
            back_to_back(&mut t, &mut lead, &mut report)?;

            let info = lead.json("engine_info", Json::obj([("response_format", Json::from("detailed"))]))?;
            let multi = at(&info, "swarm.multi_commit_calls").and_then(Json::as_u64);
            report.set("multi_commit_calls", multi.map_or(Json::Null, |n| Json::Num(n as f64)));
            t.check(multi == Some(0), format!("no tool call committed twice (multi_commit_calls {multi:?})"));
            lead.close();
            owner.close();
            reviewer.close();
            Ok(())
        })();
        let (_, log) = eng.stop()?;
        ve = ProcEngine::validation_errors(&log);
        res?;
    }
    t.check(ve == Some(0), format!("no validation errors ({ve:?})"));
    restart(&mut t, &exe, port, &out, &assets)?;

    report.set("assets", Json::from("<out>/assets"));
    let mut sheets = Vec::new();
    collect_sheets(&out.join("captures"), &mut sheets);
    sheets.sort();
    report.set("sheets", Json::arr(sheets.iter().map(|s| Json::from(s.as_str()))));
    std::fs::write(out.join("report.json"), report.to_pretty())
        .map_err(|e| format!("report.json: {e}"))?;
    t.finish("all gallery checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_distance_and_chroma_behave_as_expected() {
        assert!((oklab_l("#000000") - 0.0).abs() < 1e-6);
        assert!((oklab_l("#ffffff") - 1.0).abs() < 1e-4);
        assert!(oklab_l("#202020") < oklab_l("#b0b0b0"));
        assert!(min_gap(&["#ffffff", "#000000"]) > 0.9);
        assert_eq!(min_gap(&["#808080", "#808080"]), 0.0);
        assert_eq!(rgb_chroma("#808080"), 0);
        assert_eq!(rgb_chroma("#ff0000"), 255);
    }

    #[test]
    fn interface_variant_gap_measures_closest_pair_max_channel() {
        let vs = vec![
            Json::parse(r##"{"accent":"#ff0000","cant_afford":"#202020"}"##).unwrap(),
            Json::parse(r##"{"accent":"#ff0000","cant_afford":"#ffffff"}"##).unwrap(),
        ];
        assert!(interface_variant_gap(&vs) > 0.5);
        let same = vec![
            Json::parse(r##"{"accent":"#505050","cant_afford":"#202020"}"##).unwrap(),
            Json::parse(r##"{"accent":"#505050","cant_afford":"#202020"}"##).unwrap(),
        ];
        assert_eq!(interface_variant_gap(&same), 0.0);
    }

    #[test]
    fn moonlit_reference_writes_valid_png_with_bright_moon() {
        let dir = std::env::temp_dir().join(format!("specula_gallery_ref_{}", std::process::id()));
        let _ = remove_tree(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("night_sky.png");
        moonlit_reference(&p, 320, 180).unwrap();
        let img = png::decode(&std::fs::read(&p).unwrap()).unwrap();
        let _ = remove_tree(&dir);
        assert_eq!((img.width, img.height), (320, 180));
        // Moon centre at (0.72 * 320, 0.22 * 180) = (230, 39) is bright pale blue.
        let i = (39 * 320 + 230) * 4;
        assert_eq!(&img.rgba[i..i + 3], &[214, 222, 242]);
    }

    #[test]
    fn measure_gaps_computes_edge_and_contrast_deltas() {
        let dir = std::env::temp_dir().join(format!("specula_gallery_gap_{}", std::process::id()));
        let _ = remove_tree(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p0 = dir.join("a.json");
        let p1 = dir.join("b.json");
        std::fs::write(&p0, r#"{"tiles":[{"measures":{"edge_density":0.10,"contrast":0.40}}]}"#).unwrap();
        std::fs::write(&p1, r#"{"tiles":[{"measures":{"edge_density":0.102,"contrast":0.401}}]}"#).unwrap();
        let gaps = measure_gaps(&p0, &p1).unwrap();
        let _ = remove_tree(&dir);
        assert_eq!(gaps, vec![0.003]);
    }

    #[test]
    fn rect_of_extracts_four_coords() {
        let sc = Json::parse(r#"{"rects":{"tile0":[10,20,30,40]}}"#).unwrap();
        assert_eq!(rect_of(&sc, "tile0"), Some([10.0, 20.0, 30.0, 40.0]));
        assert_eq!(rect_of(&sc, "tile9"), None);
    }
}
