//! `gpuwork_check`: M5 gpuwork live check (sight follows the paint order, and `world_load` reads
//! on a worker), ported from `scripts/gpuwork_check.py`.
//!
//! 1. **Covers.** A text field faces the camera; behind it, in turn, opaque glass and a 2D shape
//!    on a higher z layer paint over it (blended draws write no depth): `sight_frame` must report
//!    the field at 0 visible px and occluded, matching the rendered pixels. Wide capitals on a
//!    higher z layer paint over part of it: image and sight lose about the same share. See-through
//!    glass (opacity 0.3) behind it hides nothing.
//! 2. **`world_load` at 5,000 cubes, three times.** The engine thread's longest `engine.stall`
//!    peak for `world_load` stays under 60 ms.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

use specula_core::png;
use specula_core::Json;

use super::mcp::{exe_path, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};

const ADAPTER: &str = "integrated";
/// The field's colour, `#ece6d6`.
const FIELD: [u8; 3] = [236, 230, 214];
const COLOUR_TOL: u8 = 30;
const STALL_LIMIT_MS: f64 = 60.0;
const CUBE_COUNT: usize = 5000;
const BATCH_CHUNK: usize = 1000;

struct Cover {
    label: &'static str,
    file_stem: &'static str,
    is_partial_text: bool,
    spec: Json,
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn opaque_glass_spec(opacity: f64) -> Json {
    Json::obj([
        ("shape", Json::from("cube")),
        ("name", Json::from("cover")),
        ("position", num_arr(&[0.0, 0.0, -0.7])),
        ("scale", num_arr(&[5.0, 3.0, 0.1])),
        ("material", Json::from("glass")),
        ("opacity", Json::Num(opacity)),
        ("color", Json::from("#406080")),
    ])
}

fn cover_specs() -> Vec<Cover> {
    vec![
        Cover {
            label: "opaque glass behind the field",
            file_stem: "cover_cube_glass",
            is_partial_text: false,
            spec: opaque_glass_spec(1.0),
        },
        Cover {
            label: "a 2D shape on a higher z layer behind it",
            file_stem: "cover_shape2d_flat",
            is_partial_text: false,
            spec: Json::obj([
                ("shape", Json::from("shape2d")),
                ("name", Json::from("cover")),
                ("position", num_arr(&[0.0, 0.0, -0.7])),
                (
                    "shape2d",
                    Json::obj([
                        (
                            "items",
                            Json::arr([Json::obj([
                                ("rect", num_arr(&[-2.5, -1.5, 5.0, 3.0])),
                                ("fill", Json::from("#406080")),
                            ])]),
                        ),
                        ("z_layer", Json::Num(5.0)),
                    ]),
                ),
            ]),
        },
        Cover {
            label: "a text on a higher z layer behind it",
            file_stem: "cover_text_flat",
            is_partial_text: true,
            spec: Json::obj([
                ("shape", Json::from("text")),
                ("name", Json::from("cover")),
                ("position", num_arr(&[0.0, 0.0, -0.7])),
                ("color", Json::from("#406080")),
                (
                    "text",
                    Json::obj([
                        ("text", Json::from("WMWMW")),
                        ("size", Json::Num(1.6)),
                        ("anchor", num_arr(&[0.5, 0.5])),
                        ("z_layer", Json::Num(5.0)),
                    ]),
                ),
            ]),
        },
    ]
}

fn parse_box(val: Option<&Json>) -> Option<[i64; 4]> {
    let a = val?.as_array()?;
    Some([
        a.first()?.as_f64()? as i64,
        a.get(1)?.as_f64()? as i64,
        a.get(2)?.as_f64()? as i64,
        a.get(3)?.as_f64()? as i64,
    ])
}

/// Counts pixels within `COLOUR_TOL` per channel of `FIELD` inside `screen_box` of a decoded PNG.
fn field_pixels_in(img: &png::Image, screen_box: [i64; 4]) -> usize {
    let (w, h) = (img.width as i64, img.height as i64);
    let [x0, y0, bw, bh] = screen_box;
    let xs = x0.max(0);
    let ys = y0.max(0);
    let xe = (x0 + bw).min(w);
    let ye = (y0 + bh).min(h);
    let mut n = 0usize;
    for y in ys..ye {
        let row_off = (y as usize) * (img.width as usize) * 4;
        for x in xs..xe {
            let i = row_off + (x as usize) * 4;
            let p = &img.rgba[i..i + 3];
            if p[0].abs_diff(FIELD[0]) <= COLOUR_TOL
                && p[1].abs_diff(FIELD[1]) <= COLOUR_TOL
                && p[2].abs_diff(FIELD[2]) <= COLOUR_TOL
            {
                n += 1;
            }
        }
    }
    n
}

fn field_pixels(png_bytes: &[u8], screen_box: [i64; 4]) -> Result<usize, String> {
    let img = png::decode(png_bytes).map_err(|e| format!("decode capture PNG: {e}"))?;
    Ok(field_pixels_in(&img, screen_box))
}

fn find_subject<'a>(packet: &'a Json, path: &str) -> Option<&'a Json> {
    packet
        .get("subjects")
        .and_then(Json::as_array)?
        .iter()
        .find(|s| text(s, "path") == Some(path))
}

fn subject_box(subj: Option<&Json>) -> [i64; 4] {
    subj.and_then(|s| parse_box(s.get("screen_box_exact")).or_else(|| parse_box(s.get("screen_box"))))
        .unwrap_or([0, 0, 480, 320])
}

fn shot(m: &mut Mcp, out: &Path, label: &str) -> Result<(Vec<u8>, Json), String> {
    let view = Json::obj([
        ("eye", num_arr(&[0.0, 0.0, 6.0])),
        ("target", num_arr(&[0.0, 0.0, 0.0])),
        ("width", Json::Num(480.0)),
        ("height", Json::Num(320.0)),
        ("max_subjects", Json::Num(20.0)),
    ]);
    let (png_bytes, packet) = m.frame_bytes(view)?;
    let png_path = out.join(format!("{label}.png"));
    let json_path = out.join(format!("{label}.json"));
    std::fs::write(&png_path, &png_bytes).map_err(|e| format!("{}: {e}", png_path.display()))?;
    std::fs::write(&json_path, packet.to_pretty())
        .map_err(|e| format!("{}: {e}", json_path.display()))?;
    Ok((png_bytes, packet))
}

fn check_covers(m: &mut Mcp, out: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    t.cx.say("1. sight follows the paint order");
    m.call(
        "world_env",
        Json::obj([
            ("background", Json::from("#101418")),
            ("sky", Json::obj([("enabled", Json::Bool(false))])),
            ("ambient_intensity", Json::Num(0.8)),
            ("sun_intensity", Json::Num(0.6)),
        ]),
    )?;
    m.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("text")),
            ("name", Json::from("field")),
            ("position", num_arr(&[0.0, 0.0, 0.0])),
            ("color", Json::from("#ece6d6")),
            (
                "text",
                Json::obj([
                    ("text", Json::from("Here lies")),
                    ("size", Json::Num(0.6)),
                    ("anchor", num_arr(&[0.5, 0.5])),
                ]),
            ),
        ]),
    )?;

    let (png, packet) = shot(m, out, "field_alone")?;
    let f = find_subject(&packet, "/field");
    let full = f
        .and_then(|s| s.get("visible_px"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    t.check(
        f.is_some() && full > 100,
        format!("the field alone shows ({:?} px)", f.and_then(|s| s.get("visible_px"))),
    );
    let screen_box = subject_box(f);
    let alone = field_pixels(&png, screen_box)?;
    t.check(alone > 50, format!("...in its colour in the image ({alone} px)"));

    for cover in cover_specs() {
        m.json("world_spawn", cover.spec)?;
        let (png, packet) = shot(m, out, cover.file_stem)?;
        let f = find_subject(&packet, "/field");
        let shown = field_pixels(&png, screen_box)?;
        let px = f.and_then(|s| s.get("visible_px")).and_then(Json::as_u64);
        if cover.is_partial_text {
            let px_val = px.unwrap_or(0);
            t.check(
                shown > 0 && shown < alone && px.is_some() && px_val > 0 && px_val < full,
                format!(
                    "{}: the image shows {shown} of {alone} px of the field, sight {px_val} of {full} px",
                    cover.label
                ),
            );
            let img_share = if alone > 0 {
                shown as f64 / alone as f64
            } else {
                0.0
            };
            let sight_share = px_val as f64 / full.max(1) as f64;
            t.check(
                px_val > 0 && (img_share - sight_share).abs() < 0.25,
                format!(
                    "{}: ...about the same share ({img_share:.2} in the image, {sight_share:.2} in sight)",
                    cover.label
                ),
            );
        } else {
            let occluded = f.and_then(|s| s.get("occluded")).and_then(Json::as_bool);
            t.check(
                shown == 0,
                format!(
                    "{}: the image shows none of the field ({shown} px of its colour)",
                    cover.label
                ),
            );
            t.check(
                f.is_some() && px == Some(0) && occluded == Some(true),
                format!(
                    "{}: sight says 0 px, occluded (visible_px={px:?}, occluded={occluded:?})",
                    cover.label
                ),
            );
        }
        m.json("world_delete", Json::obj([("path", Json::from("/cover"))]))?;
    }

    m.json("world_spawn", opaque_glass_spec(0.3))?;
    let (_png, packet) = shot(m, out, "cover_seethrough_glass")?;
    let f = find_subject(&packet, "/field");
    let vis = f
        .and_then(|s| s.get("visible_px"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    t.check(
        f.is_some() && vis > 100,
        format!(
            "see-through glass behind hides nothing ({:?} px)",
            f.and_then(|s| s.get("visible_px"))
        ),
    );
    m.json("world_delete", Json::obj([("path", Json::from("/cover"))]))?;
    m.json("world_delete", Json::obj([("path", Json::from("/field"))]))?;
    Ok(())
}

fn incident_ids(resp: &Json) -> BTreeSet<String> {
    resp.get("incidents")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.get("id").map(|id| id.as_str().map_or_else(|| id.to_string(), str::to_owned)))
                .collect()
        })
        .unwrap_or_default()
}

fn new_world_load_incident_ids(resp: &Json, before: &BTreeSet<String>) -> Vec<String> {
    resp.get("incidents")
        .and_then(Json::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let id = s
                        .get("id")
                        .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))?;
                    if before.contains(&id) {
                        return None;
                    }
                    let summary = text(s, "summary").unwrap_or("");
                    summary.contains("world_load").then_some(id)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn check_loads(m: &mut Mcp, t: &mut Tally<'_>) -> Result<Json, String> {
    t.cx.say("2. world_load reads on a worker");
    let mut n = 0usize;
    while n < CUBE_COUNT {
        let k = (CUBE_COUNT - n).min(BATCH_CHUNK);
        let ops: Vec<Json> = (0..k)
            .map(|i| {
                let idx = n + i;
                Json::obj([
                    ("op", Json::from("spawn")),
                    ("shape", Json::from("cube")),
                    ("name", Json::from(format!("c{idx}"))),
                    (
                        "position",
                        num_arr(&[(idx % 50) as f64 * 1.5, 0.0, (idx / 50) as f64 * 1.5]),
                    ),
                ])
            })
            .collect();
        m.json("world_batch", Json::obj([("ops", Json::Arr(ops))]))?;
        n += k;
    }
    m.json(
        "world_save",
        Json::obj([
            ("name", Json::from("gpuwork_load")),
            ("overwrite", Json::Bool(true)),
        ]),
    )?;
    let before_resp = m.json(
        "trace_incidents",
        Json::obj([
            ("code", Json::from("engine.stall")),
            ("limit", Json::Num(50.0)),
        ]),
    )?;
    let before = incident_ids(&before_resp);
    let mut times = Vec::with_capacity(3);
    for _ in 0..3 {
        let t0 = Instant::now();
        let r = m.json(
            "world_load",
            Json::obj([
                ("name", Json::from("gpuwork_load")),
                ("force", Json::Bool(true)),
            ]),
        )?;
        times.push(round1(t0.elapsed().as_secs_f64() * 1000.0));
        let entities = at(&r, "entities").and_then(Json::as_u64);
        t.check(
            entities == Some(CUBE_COUNT as u64),
            format!("world_load loaded {entities:?} entities"),
        );
    }
    let after_resp = m.json(
        "trace_incidents",
        Json::obj([
            ("code", Json::from("engine.stall")),
            ("limit", Json::Num(50.0)),
        ]),
    )?;
    let mut peaks = Vec::new();
    for id in new_world_load_incident_ids(&after_resp, &before) {
        let id_arg = match id.parse::<f64>() {
            Ok(num) => Json::Num(num),
            Err(_) => Json::from(id.as_str()),
        };
        let detail = m.json("trace_incident", Json::obj([("id", id_arg)]))?;
        peaks.push(detail.get("peak_ms").and_then(Json::as_f64).unwrap_or(0.0));
    }
    let worst = peaks.iter().copied().fold(0.0_f64, f64::max);
    t.cx.say(format!(
        "  world_load calls {times:?} ms; engine-thread stalls {peaks:?}"
    ));
    t.check(
        worst < STALL_LIMIT_MS,
        format!("world_load's longest engine-thread stall {worst} ms (< {STALL_LIMIT_MS})"),
    );
    Ok(Json::obj([
        ("calls_ms", num_arr(&times)),
        ("stall_peaks_ms", num_arr(&peaks)),
    ]))
}

/// Runs `gpuwork_check`: sight paint-order occlusion and worker-thread `world_load` stall check.
pub fn gpuwork_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    let port = cx.port;
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let worlds_s = out.join("worlds").to_string_lossy().into_owned();

    let mut t = Tally::new(cx);
    let world_load_report;
    let val_errors;
    {
        let mut eng = ProcEngine::start(
            &exe,
            port,
            &out.join("engine.log"),
            &[
                "--headless",
                "--adapter",
                ADAPTER,
                "--captures",
                &caps_s,
                "--worlds",
                &worlds_s,
                "--lead",
                "lee",
            ],
            &out,
        )?;
        let res = (|| -> Result<Json, String> {
            let mut m = eng.mcp("lee")?;
            m.hello("lee", "lead", None)?;
            check_covers(&mut m, &out, &mut t)?;
            let wl = check_loads(&mut m, &mut t)?;
            m.close();
            Ok(wl)
        })();
        let (_, log) = eng.stop()?;
        val_errors = ProcEngine::validation_errors(&log);
        world_load_report = res?;
    }
    t.check(
        val_errors == Some(0),
        format!("no validation errors ({val_errors:?})"),
    );

    let report = Json::obj([
        ("world_load", world_load_report),
        (
            "failures",
            Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))),
        ),
    ]);
    let report_path = out.join("report.json");
    std::fs::write(&report_path, report.to_pretty())
        .map_err(|e| format!("{}: {e}", report_path.display()))?;

    t.finish("PASSED: sight follows the paint order; world_load reads on a worker".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_pixels_counts_matching_colour_inside_box() {
        let (w, h) = (10u32, 8u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let set = |buf: &mut [u8], x: u32, y: u32, c: [u8; 3]| {
            let i = ((y * w + x) * 4) as usize;
            buf[i] = c[0];
            buf[i + 1] = c[1];
            buf[i + 2] = c[2];
            buf[i + 3] = 255;
        };
        set(&mut rgba, 2, 2, FIELD); // exact, inside
        set(&mut rgba, 3, 2, [206, 200, 184]); // diff exactly 30, inside
        set(&mut rgba, 4, 2, [205, 200, 184]); // diff 31, rejected
        set(&mut rgba, 0, 0, FIELD); // outside box
        let img = png::Image { width: w, height: h, rgba };
        assert_eq!(field_pixels_in(&img, [1, 1, 5, 4]), 2);
        // Box extending past image bounds clamps safely.
        assert_eq!(field_pixels_in(&img, [-2, -2, 4, 4]), 1);
    }

    #[test]
    fn subject_lookup_and_box_fallback() {
        let packet = Json::parse(
            r#"{"subjects":[
                {"path":"/other","screen_box":[1,2,3,4]},
                {"path":"/field","screen_box_exact":[10,20,30,40],"screen_box":[0,0,100,100]}
            ]}"#,
        )
        .unwrap();
        let f = find_subject(&packet, "/field");
        assert_eq!(subject_box(f), [10, 20, 30, 40]);
        let o = find_subject(&packet, "/other");
        assert_eq!(subject_box(o), [1, 2, 3, 4]);
        assert_eq!(subject_box(find_subject(&packet, "/missing")), [0, 0, 480, 320]);
    }

    #[test]
    fn cover_specs_have_expected_shapes_and_layers() {
        let covers = cover_specs();
        assert_eq!(covers.len(), 3);
        assert_eq!(covers[0].file_stem, "cover_cube_glass");
        assert!(!covers[0].is_partial_text);
        assert_eq!(at(&covers[0].spec, "opacity").and_then(Json::as_f64), Some(1.0));
        assert_eq!(covers[1].file_stem, "cover_shape2d_flat");
        assert_eq!(at(&covers[1].spec, "shape2d.z_layer").and_then(Json::as_f64), Some(5.0));
        assert_eq!(covers[2].file_stem, "cover_text_flat");
        assert!(covers[2].is_partial_text);
        assert_eq!(text(&covers[2].spec, "text.text"), Some("WMWMW"));
        assert_eq!(at(&covers[2].spec, "text.z_layer").and_then(Json::as_f64), Some(5.0));
    }

    #[test]
    fn stall_peak_filter_skips_prior_and_unrelated_incidents() {
        let before_j = Json::parse(r#"{"incidents":[{"id":1,"summary":"world_load old"}]}"#).unwrap();
        let before = incident_ids(&before_j);
        let after_j = Json::parse(
            r#"{"incidents":[
                {"id":1,"summary":"world_load old"},
                {"id":2,"summary":"sight_frame stall"},
                {"id":3,"summary":"world_load gpuwork_load"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(new_world_load_incident_ids(&after_j, &before), vec!["3".to_owned()]);
    }
}
