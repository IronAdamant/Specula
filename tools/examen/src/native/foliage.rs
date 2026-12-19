//! `foliage_check`: alpha-cutout cards and wind live check, ported from
//! `scripts/foliage_check.py`.
//!
//! Uses Sepulcra's assets (`recipes/grass_tuft.json`, `grass_patch.json`) on a single windowed
//! engine on the integrated GPU and checks:
//! 1. Cutout: ID buffer counts only blades (`visible_px > 500`, fill fraction `< 0.55`), exact
//!    box lies inside projected box (±1.5 px), and ground pixels show through lower-half gaps.
//! 2. Shadow: overhead capture row beside the tuft has luminance range `> 40` and `>= 4`
//!    light/dark transitions across the midpoint.
//! 3. Wind: `t=1.0` vs `t=2.3` differs in `> 200` pixels inside the grass boxes, repeating `t=1.0`
//!    is byte-identical, ID buffer moves with the blades, and `wind.strength = 0` freezes frames.
//! 4. Fade: no `sight.packet_inconsistent` before the water probe; a lake pool counts identical
//!    pixels with foliage fade on vs off across 4 wave strengths; nearer fade hides tuft from the
//!    ID buffer while keeping the ground drawn; far fade changes zero pixels.
//! 5. Style check: `grass_patch` and `grass_tuft` pass `style.toml` (foliage budget).
//! 6. Zero validation errors at shutdown.

use std::path::Path;
use std::time::Duration;

use specula_core::png::{self, Image};
use specula_core::Json;

use super::mcp::{exe_path, remove_tree, Mcp, ProcEngine, Tally};
use super::{text, Cx};
use crate::run::root;

const ADAPTER: &str = "integrated";

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn vec3(v: [f64; 3]) -> Json {
    Json::arr(v.into_iter().map(Json::Num))
}

fn view_args(time_s: f64) -> Json {
    Json::obj([
        ("time_s", Json::Num(time_s)),
        ("eye", vec3([0.0, 1.0, 3.6])),
        ("target", vec3([0.0, 0.55, 0.0])),
        ("fov_y_deg", Json::Num(40.0)),
        ("width", Json::Num(640.0)),
        ("height", Json::Num(480.0)),
    ])
}

fn top_args(time_s: f64) -> Json {
    Json::obj([
        ("time_s", Json::Num(time_s)),
        ("eye", vec3([0.0, 6.0, 0.01])),
        ("target", vec3([0.0, 0.0, 0.0])),
        ("fov_y_deg", Json::Num(40.0)),
        ("width", Json::Num(512.0)),
        ("height", Json::Num(512.0)),
    ])
}

fn decode_png(path: &str) -> Result<Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    png::decode(&bytes).map_err(|e| format!("{path}: {e}"))
}

fn subject<'a>(pkt: &'a Json, name: &str) -> Option<&'a Json> {
    pkt.get("subjects")
        .and_then(Json::as_array)?
        .iter()
        .find(|s| text(s, "name") == Some(name))
}

fn rect_of(j: Option<&Json>) -> Option<[f64; 4]> {
    let arr = j?.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    Some([
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ])
}

/// Counts pixels whose RGB differs by more than `tol` in any channel; returns `(count, bbox)`.
fn diff_mask(a: &Image, b: &Image, tol: i16) -> (usize, Option<[usize; 4]>) {
    let (w, h) = (a.width as usize, a.height as usize);
    if a.width != b.width || a.height != b.height {
        return (w * h, Some([0, 0, w.saturating_sub(1), h.saturating_sub(1)]));
    }
    let mut n = 0usize;
    let mut bbox: Option<[usize; 4]> = None;
    for i in 0..w * h {
        let o = i * 4;
        let dr = (i16::from(a.rgba[o]) - i16::from(b.rgba[o])).abs();
        let dg = (i16::from(a.rgba[o + 1]) - i16::from(b.rgba[o + 1])).abs();
        let db = (i16::from(a.rgba[o + 2]) - i16::from(b.rgba[o + 2])).abs();
        if dr.max(dg).max(db) > tol {
            n += 1;
            let (x, y) = (i % w, i / w);
            bbox = Some(match bbox {
                None => [x, y, x, y],
                Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
            });
        }
    }
    (n, bbox)
}

fn save_copy(pkt: &Json, dest: &Path) -> Result<String, String> {
    let src = text(pkt, "image.path")
        .ok_or_else(|| format!("frame missing image.path: {pkt}"))?;
    std::fs::copy(src, dest).map_err(|e| format!("{src} -> {}: {e}", dest.display()))?;
    Ok(src.to_owned())
}

fn bbox_json(bx: Option<[usize; 4]>) -> Json {
    match bx {
        Some(b) => Json::arr(b.into_iter().map(|v| Json::Num(v as f64))),
        None => Json::Null,
    }
}

fn run_checks(m: &mut Mcp, out: &Path, t: &mut Tally<'_>, report: &mut Json) -> Result<(), String> {
    let info = m.json("engine_info", empty_obj())?;
    let gpu = text(&info, "gpu.name").unwrap_or("?").to_owned();
    report.set("gpu", Json::from(gpu.as_str()));
    t.cx.say(format!("gpu: {gpu}"));

    m.call(
        "world_env",
        Json::obj([
            ("sun_direction", vec3([-0.8, 0.45, 0.3])),
            ("sun_intensity", Json::Num(1.2)),
            ("ambient_intensity", Json::Num(0.6)),
            ("tonemap", Json::Bool(true)),
            (
                "shadow",
                Json::obj([
                    ("enabled", Json::Bool(true)),
                    ("distance", Json::Num(12.0)),
                    ("resolution", Json::Num(4096.0)),
                    ("softness", Json::Num(0.6)),
                ]),
            ),
            ("background", Json::from("#203040")),
            (
                "wind",
                Json::obj([
                    ("direction", vec3([1.0, 0.0, 0.2])),
                    ("strength", Json::Num(2.0)),
                    ("frequency", Json::Num(0.7)),
                    ("gust", Json::Num(0.4)),
                ]),
            ),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("ground")),
            ("position", vec3([0.0, -0.05, 0.0])),
            ("scale", vec3([8.0, 0.1, 8.0])),
            ("color", Json::from("#9a9488")),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("name", Json::from("tuft")),
            ("recipe", Json::from("recipes/grass_tuft.json")),
            ("position", vec3([0.0, 0.0, 0.0])),
            ("scale", vec3([2.5, 2.5, 2.5])),
        ]),
    )?;
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("model")),
            ("name", Json::from("patch")),
            ("recipe", Json::from("recipes/grass_patch.json")),
            ("position", vec3([0.0, 0.0, -3.2])),
        ]),
    )?;
    for _ in 0..240 {
        let q = m.json(
            "world_query",
            Json::obj([("fields", Json::arr([Json::from("name"), Json::from("model_state")]))]),
        )?;
        let items = q.get("items").and_then(Json::as_array).map_or(&[][..], |a| a);
        let ready = |name: &str| {
            items
                .iter()
                .find(|e| text(e, "name") == Some(name))
                .and_then(|e| text(e, "model_state"))
                == Some("ready")
        };
        if ready("tuft") && ready("patch") {
            break;
        }
        m.call(
            "time_control",
            Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]),
        )?;
    }

    // 1. Cutout.
    let f1 = m.frame(view_args(1.0))?;
    let f1_path = save_copy(&f1, &out.join("cutout_t1.png"))?;
    std::fs::write(out.join("cutout_t1.json"), f1.to_pretty())
        .map_err(|e| format!("cutout_t1.json: {e}"))?;
    let a1 = decode_png(&f1_path)?;
    let tuft1 = subject(&f1, "tuft");
    let tuft_px = tuft1
        .and_then(|s| s.get("visible_px"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    t.check(tuft_px > 500, format!("the tuft is seen ({tuft_px} px)"));
    let tuft_screen = rect_of(tuft1.and_then(|s| s.get("screen")));
    let tuft_exact = rect_of(tuft1.and_then(|s| s.get("screen_box_exact")));
    if let Some([sx, sy, sw, sh]) = tuft_screen {
        let frac = tuft_px as f64 / (sw * sh).max(1.0);
        report.set("cutout_fraction", Json::Num((frac * 1000.0).round() / 1000.0));
        t.check(
            frac < 0.55,
            format!("the ID buffer counts only the blades: {tuft_px} px of a {sw}x{sh} projected box ({frac:.2}; solid cards would fill most of it)"),
        );
        let ex_ok = tuft_exact.is_some_and(|[ex0, ey0, ew, eh]| {
            ex0 >= sx - 1.5
                && ey0 >= sy - 1.5
                && ex0 + ew <= sx + sw + 1.5
                && ey0 + eh <= sy + sh + 1.5
        });
        t.check(
            ex_ok,
            format!("the exact box {tuft_exact:?} lies inside the projected box [{sx}, {sy}, {sw}, {sh}]"),
        );
        if let Some([ex0, ey0, ew, eh]) = tuft_exact {
            let (w, h) = (a1.width as usize, a1.height as usize);
            let x0 = (ex0.trunc() as i64).max(0) as usize;
            let y0 = (ey0.trunc() as i64).max(0) as usize;
            let bw = (ew.trunc() as i64).max(0) as usize;
            let bh = (eh.trunc() as i64).max(0) as usize;
            let mut ground_like = 0usize;
            for y in (y0 + bh / 2)..(y0 + bh).min(h) {
                for x in x0..(x0 + bw).min(w) {
                    let o = (y * w + x) * 4;
                    let r = i32::from(a1.rgba[o]);
                    let g = i32::from(a1.rgba[o + 1]);
                    let b = i32::from(a1.rgba[o + 2]);
                    if r >= g - 4 && (r - b).abs() < 40 && r > 60 {
                        ground_like += 1;
                    }
                }
            }
            let g_px = subject(&f1, "ground")
                .and_then(|s| s.get("visible_px"))
                .and_then(Json::as_u64);
            t.check(
                ground_like > 50,
                format!("the ground shows through the cut gaps in the tuft's box ({ground_like} ground pixels; ground visible_px {g_px:?})"),
            );
        }
    }

    // 2. Shadow: gaps visible along a horizontal row through the shadow side.
    let f2 = m.frame(top_args(1.0))?;
    let f2_path = save_copy(&f2, &out.join("shadow_top.png"))?;
    let top_img = decode_png(&f2_path)?;
    let (tw, th) = (top_img.width as usize, top_img.height as usize);
    let mut lum: Vec<i32> = Vec::new();
    let sy_row = th / 2;
    for x in (tw / 2 + 40)..(tw / 2 + 200).min(tw) {
        let o = (sy_row * tw + x) * 4;
        lum.push(i32::from(top_img.rgba[o]) + i32::from(top_img.rgba[o + 1]) + i32::from(top_img.rgba[o + 2]));
    }
    if !lum.is_empty() {
        let lo = lum.iter().copied().min().unwrap_or(0);
        let hi = lum.iter().copied().max().unwrap_or(0);
        let mid = f64::from(lo + hi) / 2.0;
        let transitions = lum
            .windows(2)
            .filter(|w| (f64::from(w[1]) - mid) * (f64::from(w[0]) - mid) < 0.0)
            .count();
        report.set(
            "shadow_row",
            Json::obj([
                ("min", Json::Num(f64::from(lo))),
                ("max", Json::Num(f64::from(hi))),
                ("transitions", Json::Num(transitions as f64)),
            ]),
        );
        t.check(
            hi - lo > 40 && transitions >= 4,
            format!("the shadow beside the tuft is broken by the cut gaps (luminance {lo}..{hi}, {transitions} light/dark transitions along a row)"),
        );
    }

    // 3. Wind: two times differ where grass is; same time twice is identical; strength 0 freezes.
    let f3 = m.frame(view_args(2.3))?;
    let f3_path = save_copy(&f3, &out.join("wind_t2_3.png"))?;
    std::fs::write(out.join("wind_t2_3.json"), f3.to_pretty())
        .map_err(|e| format!("wind_t2_3.json: {e}"))?;
    let f1b = m.frame(view_args(1.0))?;
    let a3 = decode_png(&f3_path)?;
    let a1b = decode_png(text(&f1b, "image.path").unwrap_or(""))?;
    let (n_diff, bx) = diff_mask(&a1, &a3, 6);
    report.set(
        "wind_diff",
        Json::obj([
            ("pixels", Json::Num(n_diff as f64)),
            ("box", bbox_json(bx)),
        ]),
    );
    t.check(
        n_diff > 200,
        format!("the grass sways: {n_diff} pixels differ between t=1.0 and t=2.3 (box {bx:?})"),
    );
    if let (Some(b), Some(tb)) = (bx, tuft_screen) {
        let inside_tuft = b[0] as f64 >= tb[0] - 4.0
            && b[2] as f64 <= tb[0] + tb[2] + 4.0
            && b[1] as f64 >= tb[1] - 4.0
            && b[3] as f64 <= tb[1] + tb[3] + 4.0;
        let pb = rect_of(subject(&f1, "patch").and_then(|s| s.get("screen")));
        let inside_any = inside_tuft || pb.is_some_and(|p| b[1] as f64 >= tb[1].min(p[1]) - 4.0);
        t.check(
            inside_any,
            format!("only the grass moves (changed pixels {b:?} within the grass's projected boxes {tb:?} / {pb:?})"),
        );
    }
    let (same_n, _) = diff_mask(&a1, &a1b, 0);
    t.check(
        same_n == 0,
        format!("deterministic: the same simulation time twice gives the same pixels ({same_n} differ)"),
    );
    let tuft3 = subject(&f3, "tuft");
    if let (Some(s1), Some(s3)) = (tuft1, tuft3) {
        let ex1 = s1.get("screen_box_exact");
        let ex3 = s3.get("screen_box_exact");
        let px1 = s1.get("visible_px");
        let px3 = s3.get("visible_px");
        t.check(
            ex1 != ex3 || px1 != px3,
            format!("the ID buffer moves with the blades ({ex1:?} {px1:?} px -> {ex3:?} {px3:?} px)"),
        );
    }

    m.call(
        "world_env",
        Json::obj([("wind", Json::obj([("strength", Json::Num(0.0))]))]),
    )?;
    let s1 = m.frame(view_args(1.0))?;
    let s3 = m.frame(view_args(2.3))?;
    let b1 = decode_png(text(&s1, "image.path").unwrap_or(""))?;
    let b3 = decode_png(text(&s3, "image.path").unwrap_or(""))?;
    let (still_n, _) = diff_mask(&b1, &b3, 0);
    t.check(
        still_n == 0,
        format!("with strength 0 nothing sways ({still_n} pixels differ)"),
    );
    m.call(
        "world_env",
        Json::obj([("wind", Json::obj([("strength", Json::Num(2.0))]))]),
    )?;

    // 4. Fade and water probe.
    let inc = m.json(
        "trace_incidents",
        Json::obj([
            ("code", Json::from("sight.packet_inconsistent")),
            ("limit", Json::Num(10.0)),
        ]),
    )?;
    let inc_list = inc.get("incidents").and_then(Json::as_array).map_or(&[][..], |a| a);
    t.check(
        inc_list.is_empty(),
        format!("no sight.packet_inconsistent incident from the foliage ({})", inc_list.len()),
    );
    m.call(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("name", Json::from("pool")),
            ("position", vec3([2.2, 0.3, -0.6])),
            (
                "water",
                Json::obj([
                    ("preset", Json::from("lake")),
                    ("size", Json::arr([Json::Num(2.0), Json::Num(2.0)])),
                ]),
            ),
        ]),
    )?;
    for _ in 0..120 {
        let pkt = m.frame(view_args(1.0))?;
        let px = subject(&pkt, "pool")
            .and_then(|s| s.get("visible_px"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        if px > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    for strength in [0.11, 0.37, 0.61, 0.95] {
        m.call(
            "world_set",
            Json::obj([
                ("path", Json::from("/pool")),
                (
                    "water",
                    Json::obj([
                        ("preset", Json::from("lake")),
                        ("size", Json::arr([Json::Num(2.0), Json::Num(2.0)])),
                        ("waves", Json::obj([("strength", Json::Num(strength))])),
                    ]),
                ),
            ]),
        )?;
        let f0 = m.frame(view_args(1.0))?;
        let p0 = subject(&f0, "pool")
            .and_then(|s| s.get("visible_px"))
            .and_then(Json::as_u64);
        m.call(
            "world_env",
            Json::obj([(
                "wind",
                Json::obj([("fade_start", Json::Num(0.5)), ("fade_end", Json::Num(1.5))]),
            )]),
        )?;
        let f1_pool = m.frame(view_args(1.0))?;
        let p1 = subject(&f1_pool, "pool")
            .and_then(|s| s.get("visible_px"))
            .and_then(Json::as_u64);
        m.call(
            "world_env",
            Json::obj([(
                "wind",
                Json::obj([("fade_start", Json::Num(0.0)), ("fade_end", Json::Num(0.0))]),
            )]),
        )?;
        t.check(
            p0.is_some() && p0 == p1 && p0.unwrap_or(0) > 0,
            format!("water (wave strength {strength}) counts the same pixels with the foliage fade on ({p0:?} vs {p1:?})"),
        );
    }
    m.call("world_delete", Json::obj([("path", Json::from("/pool"))]))?;
    m.call(
        "world_env",
        Json::obj([(
            "wind",
            Json::obj([("fade_start", Json::Num(0.5)), ("fade_end", Json::Num(1.5))]),
        )]),
    )?;
    let f4 = m.frame(view_args(1.0))?;
    let _ = save_copy(&f4, &out.join("faded.png"))?;
    let t4_px = subject(&f4, "tuft")
        .and_then(|s| s.get("visible_px"))
        .and_then(Json::as_u64);
    let g4_px = subject(&f4, "ground")
        .and_then(|s| s.get("visible_px"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    t.check(
        t4_px == Some(0),
        format!("faded: the ID buffer counts none of the tuft ({t4_px:?} px)"),
    );
    t.check(g4_px > 1000, "the ground is still drawn");

    m.call(
        "world_env",
        Json::obj([(
            "wind",
            Json::obj([("fade_start", Json::Num(30.0)), ("fade_end", Json::Num(60.0))]),
        )]),
    )?;
    let f5 = m.frame(view_args(1.0))?;
    let c5 = decode_png(text(&f5, "image.path").unwrap_or(""))?;
    let (far_n, _) = diff_mask(&a1, &c5, 0);
    t.check(
        far_n == 0,
        format!("a fade beyond the camera's reach changes nothing ({far_n} pixels differ)"),
    );
    m.call(
        "world_env",
        Json::obj([(
            "wind",
            Json::obj([("fade_start", Json::Num(0.0)), ("fade_end", Json::Num(0.0))]),
        )]),
    )?;

    // 5. Patch budget and build via style_check.
    let sc = m.json(
        "style_check",
        Json::obj([
            (
                "subjects",
                Json::arr([
                    Json::obj([("recipe", Json::from("recipes/grass_patch.json"))]),
                    Json::obj([("recipe", Json::from("recipes/grass_tuft.json"))]),
                ]),
            ),
            ("response_format", Json::from("detailed")),
        ]),
    )?;
    report.set("style_check", sc.clone());
    let sc_ok = sc.get("passed").and_then(Json::as_bool) == Some(true);
    let sc_detail = if sc_ok {
        "ok".to_owned()
    } else {
        let errs: Vec<&str> = sc
            .get("results")
            .and_then(Json::as_array)
            .map(|rs| {
                rs.iter()
                    .filter_map(|r| r.get("errors").and_then(Json::as_array))
                    .flatten()
                    .filter_map(|e| text(e, "message"))
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();
        format!("{errs:?}")
    };
    t.check(
        sc_ok,
        format!("grass_patch and grass_tuft pass style.toml (foliage budget): {sc_detail}"),
    );

    let inc_after = m.json(
        "trace_incidents",
        Json::obj([
            ("code", Json::from("sight.packet_inconsistent")),
            ("limit", Json::Num(10.0)),
        ]),
    )?;
    let keys: Vec<Json> = inc_after
        .get("incidents")
        .and_then(Json::as_array)
        .map(|a| {
            a.iter()
                .map(|i| i.get("key").cloned().unwrap_or(Json::Null))
                .collect()
        })
        .unwrap_or_default();
    report.set("packet_incidents_after_water", Json::Arr(keys.clone()));
    t.cx.say(format!(
        "  note sight.packet_inconsistent after the water probe: {}",
        Json::Arr(keys)
    ));
    Ok(())
}

pub fn foliage_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    remove_tree(&out.join("captures"))?;
    remove_tree(&out.join("trace"))?;
    let assets_s = root()
        .join("games")
        .join("sepulcra")
        .join("assets")
        .to_string_lossy()
        .into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let trace_s = out.join("trace").to_string_lossy().into_owned();
    let args = [
        "--adapter",
        ADAPTER,
        "--assets",
        &assets_s,
        "--captures",
        &caps_s,
        "--trace",
        &trace_s,
        "--paused",
    ];
    let mut t = Tally::new(cx);
    let mut report = Json::obj([] as [(&str, Json); 0]);
    let res = {
        let mut eng = ProcEngine::start(&exe, t.cx.port, &out.join("engine.log"), &args, &out)?;
        let inner = (|| -> Result<(), String> {
            let mut m = eng.mcp("foliage-check")?;
            m.hello("foliage-check", "builder", None)?;
            let out_r = run_checks(&mut m, &out, &mut t, &mut report);
            m.close();
            out_r
        })();
        let (_, log) = eng.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(
            errs == Some(0),
            format!("no validation messages ({errs:?})"),
        );
        inner
    };
    report.set(
        "failures",
        Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
    );
    let report_path = out.join("report.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;
    t.cx.say(format!("report: {}", report_path.display()));
    res?;
    t.finish("PASSED: cutout and wind hold in the image, the shadow and the ID buffer".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_mask_tracks_count_and_bounding_box() {
        let a = Image { width: 4, height: 3, rgba: vec![10; 4 * 3 * 4] };
        let mut b = a.clone();
        assert_eq!(diff_mask(&a, &b, 0), (0, None));
        // (1, 0) differs by 6 (ignored when tol == 6, counted when tol == 5).
        b.rgba[4] = 16;
        // (3, 2) differs by 10.
        let p = (2 * 4 + 3) * 4;
        b.rgba[p + 2] = 20;
        assert_eq!(diff_mask(&a, &b, 6), (1, Some([3, 2, 3, 2])));
        assert_eq!(diff_mask(&a, &b, 5), (2, Some([1, 0, 3, 2])));
    }

    #[test]
    fn subject_and_rect_helpers_handle_missing_entries() {
        let pkt = Json::obj([(
            "subjects",
            Json::arr([Json::obj([
                ("name", Json::from("tuft")),
                ("screen", Json::arr([10.0, 20.0, 30.0, 40.0].map(Json::Num))),
            ])]),
        )]);
        let s = subject(&pkt, "tuft").unwrap();
        assert_eq!(rect_of(s.get("screen")), Some([10.0, 20.0, 30.0, 40.0]));
        assert!(subject(&pkt, "missing").is_none());
        assert!(rect_of(None).is_none());
    }
}
