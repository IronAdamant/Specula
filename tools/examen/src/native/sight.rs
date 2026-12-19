//! `sight_check`: exercises every sight tool, ID-buffer visibility counts, overlays, orbits,
//! compare diffs, posed creatures, 2D sprites, in-flight mesh deletion safety, persistent cameras
//! across restarts, and outlier auto-framing (ported from `scripts/sight_check.py`).

use std::f64::consts::PI;
use std::path::Path;

use specula_core::Json;

use super::mcp::{exe_path, first_text, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ALL_OVERLAYS: &[&str] = &["grid", "axes", "bounds", "labels", "claims", "skeletons", "lods"];

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn str_arr(values: &[&str]) -> Json {
    Json::arr(values.iter().map(|&s| Json::from(s)))
}

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn json_vec3(v: &Json) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

fn json_vec4(v: &Json) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?, a.get(3)?.as_f64()?])
}

fn round3_vec(v: &Json) -> Option<[f64; 3]> {
    let a = json_vec3(v)?;
    Some([round3(a[0]), round3(a[1]), round3(a[2])])
}

fn box_area(b: Option<&Json>) -> f64 {
    b.and_then(json_vec4).map_or(0.0, |v| v[2] * v[3])
}

fn median_f64(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}

fn save_tool(out: &Path, name: &str, result: &Json) -> Result<Json, String> {
    if let Some(content) = result.get("content").and_then(Json::as_array) {
        if let Some(b64) = content
            .iter()
            .find(|c| text(c, "type") == Some("image"))
            .and_then(|c| c.get("data"))
            .and_then(Json::as_str)
        {
            let png = specula_core::base64::decode(b64).map_err(|e| format!("{name} image base64: {e}"))?;
            let png_path = out.join(format!("{name}.png"));
            std::fs::write(&png_path, png).map_err(|e| format!("{}: {e}", png_path.display()))?;
        }
    }
    let txt = first_text(result).ok_or_else(|| format!("{name}: tool result missing text content"))?;
    let data = Json::parse(txt).map_err(|e| format!("{name}: tool text not JSON ({e})"))?;
    let json_path = out.join(format!("{name}.json"));
    std::fs::write(&json_path, data.to_pretty()).map_err(|e| format!("{}: {e}", json_path.display()))?;
    Ok(data)
}

fn subject<'a>(packet: &'a Json, path: &str) -> Option<&'a Json> {
    packet.get("subjects").and_then(Json::as_array)?.iter().find(|s| text(s, "path") == Some(path))
}

fn str_list(v: Option<&Json>) -> Vec<String> {
    v.and_then(Json::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

fn is_truthy(v: Option<&Json>) -> bool {
    match v {
        Some(Json::Bool(b)) => *b,
        Some(Json::Num(n)) => *n != 0.0,
        Some(Json::Str(s)) => !s.is_empty(),
        Some(Json::Arr(a)) => !a.is_empty(),
        Some(Json::Obj(o)) => !o.is_empty(),
        _ => false,
    }
}

fn box_inside(inner: [f64; 4], outer: [f64; 4]) -> bool {
    outer[0] <= inner[0]
        && outer[1] <= inner[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

fn scene_ops() -> Vec<Json> {
    let mut ops = vec![
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("quad")), ("name", Json::from("ground")), ("scale", num_arr(&[30.0, 1.0, 30.0])), ("color", Json::from("#3a3f47"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("wall")), ("position", num_arr(&[0.0, 1.5, 0.0])), ("scale", num_arr(&[6.0, 3.0, 0.4])), ("color", Json::from("#8a8f99"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("hidden_box")), ("position", num_arr(&[0.0, 0.5, -2.5])), ("color", Json::from("#d94f3d"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("low_wall")), ("position", num_arr(&[5.0, 0.5, 0.0])), ("scale", num_arr(&[2.4, 1.0, 0.3])), ("color", Json::from("#7d8590"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("sphere")), ("name", Json::from("peeking_sphere")), ("position", num_arr(&[5.0, 1.0, -1.5])), ("color", Json::from("#e8c547"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("marker")), ("position", num_arr(&[-3.0, 0.5, 4.0])), ("scale", Json::Num(0.8)), ("color", Json::from("#4fa3e0"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("model")), ("name", Json::from("runner")), ("recipe", Json::from("recipes/skeleton_runner.json")), ("position", num_arr(&[-6.0, 0.0, 2.0])), ("rotation_deg", num_arr(&[0.0, 30.0, 0.0]))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("group")), ("name", Json::from("district_east")), ("position", num_arr(&[8.0, 0.0, 6.0]))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("front_pane")), ("position", num_arr(&[-5.5, 1.5, 3.0])), ("scale", num_arr(&[1.6, 1.6, 0.05])), ("material", Json::from("glass")), ("opacity", Json::Num(0.4)), ("color", Json::from("#cfe3ff"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("back_pane")), ("position", num_arr(&[-5.5, 1.5, 1.5])), ("scale", num_arr(&[0.7, 0.7, 0.05])), ("material", Json::from("glass")), ("color", Json::from("#ffd2a6"))]),
    ];
    for i in 0..3usize {
        ops.push(Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("cube")),
            ("path", Json::from(format!("/district_east/house_{i}"))),
            ("position", num_arr(&[i as f64 * 1.6 - 1.6, 0.6, 0.0])),
            ("scale", num_arr(&[1.2, 1.2, 1.2])),
            ("color", Json::from("#b07a4f")),
        ]));
    }
    ops
}

fn check_cameras(
    eng: &ProcEngine,
    builder: &mut Mcp,
    reviewer: &mut Mcp,
    out: &Path,
    t: &mut Tally<'_>,
) -> Result<Json, String> {
    t.cx.say("cameras");
    let cam = builder.json("camera_set", Json::obj([("name", Json::from("overview")), ("eye", num_arr(&[4.0, 9.0, 16.0])), ("target", num_arr(&[0.0, 0.5, 0.0])), ("fov_y_deg", Json::Num(55.0))]))?;
    t.check(cam.get("version").and_then(Json::as_u64) == Some(1) && text(&cam, "owner") == Some("builder_a"), "camera_set creates a camera owned by its caller");
    builder.json("camera_set", Json::obj([("name", Json::from("front")), ("eye", num_arr(&[0.0, 1.0, 12.0])), ("target", num_arr(&[0.0, 1.0, -1.0])), ("fov_y_deg", Json::Num(50.0))]))?;
    let chase = builder.json("camera_set", Json::obj([("name", Json::from("chase")), ("follow", Json::from("/runner")), ("offset", num_arr(&[0.0, 1.6, 4.0])), ("look_offset", num_arr(&[0.0, 1.0, 0.0])), ("local", Json::Bool(true))]))?;
    t.check(chase.get("now").is_some_and(|n| !n.is_null()), "a follow camera resolves to its entity");
    let listed = builder.json("camera_list", empty_obj())?;
    let names: Vec<String> = listed.get("cameras").and_then(Json::as_array).map(|a| a.iter().filter_map(|c| text(c, "name").map(str::to_owned)).collect()).unwrap_or_default();
    t.check(names == ["chase", "front", "overview"], "camera_list lists them by name");
    let del_err = reviewer.refused("camera_delete", Json::obj([("name", Json::from("overview"))]))?;
    t.check(del_err.to_string().contains("camera_not_found"), "another agent cannot delete my camera (it has none by that name)");

    let through_raw = reviewer.call("sight_frame", Json::obj([("camera", Json::from("overview")), ("camera_of", Json::from("builder_a")), ("width", Json::Num(960.0)), ("height", Json::Num(540.0)), ("time_s", Json::Num(1.0))]))?;
    let through = save_tool(out, "frame_reviewer_through_overview", &through_raw)?;
    t.check(text(&through, "camera.source") == Some("named") && text(&through, "camera.of") == Some("builder_a"), "a reviewer looks through builder_a's camera");
    let eye_z = at(&through, "camera.eye.2").and_then(Json::as_f64).unwrap_or(f64::NAN);
    t.check((eye_z - 16.0).abs() < 1e-4, "...and sees from its eye");
    let chase_raw = builder.call("sight_frame", Json::obj([("camera", Json::from("chase")), ("width", Json::Num(640.0)), ("height", Json::Num(480.0)), ("time_s", Json::Num(1.0))]))?;
    let chase_pkt = save_tool(out, "frame_chase", &chase_raw)?;
    t.check(subject(&chase_pkt, "/runner").and_then(|r| r.get("on_screen")).and_then(Json::as_bool) == Some(true), "the chase camera sees the runner");
    builder.json("world_set", Json::obj([("path", Json::from("/runner")), ("position", num_arr(&[-8.0, 0.0, 0.0]))]))?;
    let chase2_raw = builder.call("sight_frame", Json::obj([("camera", Json::from("chase")), ("width", Json::Num(640.0)), ("height", Json::Num(480.0)), ("time_s", Json::Num(1.0))]))?;
    let chase2 = save_tool(out, "frame_chase_after_move", &chase2_raw)?;
    let e1 = at(&chase_pkt, "camera.eye").and_then(json_vec3).unwrap_or([0.0; 3]);
    let e2 = at(&chase2, "camera.eye").and_then(json_vec3).unwrap_or([0.0; 3]);
    let moved = [round3(e2[0] - e1[0]), round3(e2[1] - e1[1]), round3(e2[2] - e1[2])];
    t.check(moved == [-2.0, 0.0, -2.0], format!("the chase camera moved with the runner {moved:?}"));
    t.check(at(&through, "camera.camera_version").and_then(Json::as_u64) == Some(1) && text(&through, "camera.owner") == Some("builder_a"), "the packet names the owner and camera version");

    let mut ann = eng.mcp("sight-check-ann")?;
    ann.json("agent_hello", Json::obj([("name", Json::from("ann"))]))?;
    ann.json("camera_set", Json::obj([("name", Json::from("view")), ("eye", num_arr(&[0.0, 5.0, 5.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?;
    let first = reviewer.frame(Json::obj([("camera", Json::from("view")), ("camera_of", Json::from("ann")), ("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
    let first_v = at(&first, "camera.camera_version").and_then(Json::as_u64);
    ann.close();
    let mut mal = eng.mcp("sight-check-mal")?;
    mal.json("agent_hello", Json::obj([("name", Json::from("ann"))]))?;
    mal.json("camera_set", Json::obj([("name", Json::from("view")), ("eye", num_arr(&[99.0, 5.0, 5.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?;
    let second = reviewer.frame(Json::obj([("camera", Json::from("view")), ("camera_of", Json::from("ann")), ("width", Json::Num(64.0)), ("height", Json::Num(64.0))]))?;
    let second_v = at(&second, "camera.camera_version").and_then(Json::as_u64);
    let second_owner = text(&second, "camera.owner");
    t.check((first_v, second_v, second_owner) == (Some(1), Some(2), Some("ann")), format!("the new holder of the name holds its camera; its version moves on ({first_v:?} -> {second_v:?})"));
    mal.close();
    Ok(Json::obj([("list", listed), ("chase_moved", num_arr(&moved))]))
}

fn check_overlays_and_orbit(builder: &mut Mcp, out: &Path, t: &mut Tally<'_>) -> Result<(Json, Json), String> {
    t.cx.say("overlays");
    let ovl_raw = builder.call("sight_frame", Json::obj([("camera", Json::from("overview")), ("width", Json::Num(1280.0)), ("height", Json::Num(720.0)), ("time_s", Json::Num(1.0)), ("overlays", str_arr(ALL_OVERLAYS)), ("max_subjects", Json::Num(20.0))]))?;
    let ovl = save_tool(out, "frame_overlays_all", &ovl_raw)?;
    let mut drawn = str_list(at(&ovl, "overlays.drawn"));
    drawn.sort();
    let mut expected: Vec<String> = ALL_OVERLAYS.iter().map(|&s| s.to_owned()).collect();
    expected.sort();
    t.check(drawn == expected, format!("every overlay drawn: {drawn:?}"));
    t.check(at(&ovl, "overlays.claims.drawn").and_then(Json::as_u64) == Some(2), "both claims drawn");
    let sk_ent = at(&ovl, "overlays.skeletons.entities").and_then(Json::as_u64);
    let sk_bones = at(&ovl, "overlays.skeletons.bones").and_then(Json::as_u64).unwrap_or(0);
    t.check(sk_ent == Some(1) && sk_bones >= 10, format!("the runner's skeleton drawn ({})", at(&ovl, "overlays.skeletons").map_or_else(|| "null".to_owned(), Json::to_string)));
    t.check(at(&ovl, "overlays.text.placed").and_then(Json::as_u64).unwrap_or(0) > 5, format!("labels placed ({})", at(&ovl, "overlays.text").map_or_else(|| "null".to_owned(), Json::to_string)));
    let plain_raw = builder.call("sight_frame", Json::obj([("camera", Json::from("overview")), ("width", Json::Num(1280.0)), ("height", Json::Num(720.0)), ("time_s", Json::Num(1.0))]))?;
    let plain = save_tool(out, "frame_plain", &plain_raw)?;
    t.check(plain.get("overlays").is_none(), "no overlays unless asked");
    let lods_raw = builder.call("sight_frame", Json::obj([("camera", Json::from("overview")), ("width", Json::Num(960.0)), ("height", Json::Num(540.0)), ("time_s", Json::Num(1.0)), ("overlays", str_arr(&["lods", "labels", "axes"])), ("overlay_entities", str_arr(&["/runner", "/district_east"]))]))?;
    save_tool(out, "frame_overlays_lods_entities", &lods_raw)?;
    let overlays_summary = ovl.get("overlays").cloned().unwrap_or(Json::Null);

    t.cx.say("orbit");
    let orb_raw = builder.call("sight_orbit", Json::obj([("target", Json::from("/runner")), ("views", Json::Num(8.0)), ("elevation_deg", Json::Num(20.0)), ("overlays", str_arr(&["skeletons", "bounds"])), ("time_s", Json::Num(1.0))]))?;
    let orb = save_tool(out, "orbit_runner", &orb_raw)?;
    let views = orb.get("views").and_then(Json::as_array).unwrap_or(&[]);
    let img_w = at(&orb, "image.width").and_then(Json::as_u64).unwrap_or(u64::MAX);
    let img_h = at(&orb, "image.height").and_then(Json::as_u64).unwrap_or(0);
    t.check(views.len() == 8 && img_w <= 2048, format!("8 views on one sheet {img_w}x{img_h}"));
    let azs: Vec<i64> = views.iter().filter_map(|v| v.get("azimuth_deg").and_then(Json::as_i64)).collect();
    t.check(azs == [0, 45, 90, 135, 180, 225, 270, 315], format!("evenly spaced azimuths {azs:?}"));
    let runner_in_all = views.iter().all(|v| v.get("subjects").and_then(Json::as_array).is_some_and(|ss| ss.iter().any(|s| text(s, "path") == Some("/runner"))));
    t.check(runner_in_all, "the runner is in every view");
    let big = builder.call("sight_orbit", Json::obj([("target", Json::from("/runner")), ("views", Json::Num(12.0)), ("max_subjects", Json::Num(20.0)), ("time_s", Json::Num(1.0)), ("overlays", str_arr(ALL_OVERLAYS))]))?;
    let size = first_text(&big).map_or(usize::MAX, str::len);
    t.check(size < 48 * 1024, format!("a 12-view orbit with every overlay answers in {size} bytes"));
    let orbit_summary = Json::obj([
        ("image", orb.get("image").cloned().unwrap_or(Json::Null)),
        ("target", orb.get("target").cloned().unwrap_or(Json::Null)),
        ("distance_m", orb.get("distance_m").cloned().unwrap_or(Json::Null)),
    ]);
    Ok((overlays_summary, orbit_summary))
}

fn check_compare_and_ids(builder: &mut Mcp, reviewer: &mut Mcp, out: &Path, t: &mut Tally<'_>) -> Result<(Json, Json, Json), String> {
    t.cx.say("compare");
    let mark = builder.json("sight_compare", Json::obj([("action", Json::from("mark")), ("name", Json::from("before")), ("camera", Json::from("overview")), ("width", Json::Num(960.0)), ("height", Json::Num(540.0)), ("time_s", Json::Num(1.0))]))?;
    t.check(text(&mark, "marked") == Some("before"), "mark stored");
    builder.json("world_set", Json::obj([("path", Json::from("/marker")), ("position", num_arr(&[-1.0, 0.5, 5.0]))]))?;
    builder.json("world_spawn", Json::obj([("shape", Json::from("sphere")), ("name", Json::from("newcomer")), ("position", num_arr(&[2.0, 0.6, 5.0])), ("color", Json::from("#5ad16a"))]))?;
    builder.json("world_delete", Json::obj([("path", Json::from("/hidden_box"))]))?;
    let diff = save_tool(out, "compare_diff", &builder.call("sight_compare", Json::obj([("action", Json::from("diff")), ("name", Json::from("before"))]))?)?;
    let added = str_list(at(&diff, "subjects.added.items"));
    let removed = str_list(at(&diff, "subjects.removed.items"));
    let moved_paths: Vec<String> = at(&diff, "subjects.moved.items").and_then(Json::as_array).map(|a| a.iter().filter_map(|m| text(m, "path").map(str::to_owned)).collect()).unwrap_or_default();
    let moved_m = at(&diff, "subjects.moved.items.0.world_moved_m").and_then(Json::as_f64).unwrap_or(f64::NAN);
    t.check(added == ["/newcomer"], format!("added: {added:?}"));
    t.check(removed == ["/hidden_box"], format!("removed: {removed:?}"));
    t.check(moved_paths == ["/marker"], format!("moved: {moved_paths:?}"));
    t.check((moved_m - 5.0_f64.sqrt()).abs() < 0.01, "...by sqrt(5) m (2 along x, 1 along z)");
    let pct = at(&diff, "pixels.changed_pct").and_then(Json::as_f64).unwrap_or(0.0);
    let regions_len = at(&diff, "pixels.regions").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(pct > 0.1 && regions_len >= 2, format!("changed pixels and regions: {pct}% in {} regions", at(&diff, "pixels.regions_total").map_or_else(|| "?".to_owned(), Json::to_string)));
    let same = save_tool(out, "compare_diff_again", &builder.call("sight_compare", Json::obj([("action", Json::from("diff")), ("name", Json::from("before"))]))?)?;
    t.check(at(&same, "pixels.changed_pct").and_then(Json::as_f64) == Some(pct), "diffing twice is reproducible");
    let mark_err = reviewer.refused("sight_compare", Json::obj([("action", Json::from("diff")), ("name", Json::from("before"))]))?;
    t.check(mark_err.to_string().contains("mark_not_found"), "marks are per agent");
    builder.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("hidden_box")), ("position", num_arr(&[0.0, 0.5, -2.5])), ("color", Json::from("#d94f3d"))]))?;
    builder.json("world_delete", Json::obj([("path", Json::from("/newcomer"))]))?;
    let cmp_summary = Json::obj([("pixels", diff.get("pixels").cloned().unwrap_or(Json::Null)), ("subjects", diff.get("subjects").cloned().unwrap_or(Json::Null))]);

    t.cx.say("visibility (ID buffer)");
    let front = save_tool(out, "frame_front_visible", &builder.call("sight_frame", Json::obj([("camera", Json::from("front")), ("width", Json::Num(1280.0)), ("height", Json::Num(720.0)), ("time_s", Json::Num(1.0)), ("overlays", str_arr(&["bounds", "labels"])), ("max_subjects", Json::Num(50.0))]))?)?;
    let (hb, ps, mk, fp, bp) = (subject(&front, "/hidden_box"), subject(&front, "/peeking_sphere"), subject(&front, "/marker"), subject(&front, "/front_pane"), subject(&front, "/back_pane"));
    let front_summary = Json::obj([("hidden_box", hb.cloned().unwrap_or(Json::Null)), ("peeking_sphere", ps.cloned().unwrap_or(Json::Null)), ("marker", mk.cloned().unwrap_or(Json::Null)), ("front_pane", fp.cloned().unwrap_or(Json::Null)), ("back_pane", bp.cloned().unwrap_or(Json::Null))]);
    let mut query_summary = Json::Null;
    let has_vis = hb.is_some_and(|x| x.get("visible_px").is_some());
    t.check(has_vis, "captures carry the ID buffer's visible_px");
    if let (true, Some(hb), Some(ps), Some(mk), Some(fp), Some(bp)) = (has_vis, hb, ps, mk, fp, bp) {
        t.check(hb.get("visible_px").and_then(Json::as_u64) == Some(0) && hb.get("no_pixels").and_then(Json::as_bool) == Some(true) && hb.get("occluded").and_then(Json::as_bool) == Some(true), format!("the box behind the wall: 0 visible px, no_pixels, occluded ({hb})"));
        let fp_px = fp.get("visible_px").and_then(Json::as_u64).unwrap_or(0);
        let bp_px = bp.get("visible_px").and_then(Json::as_u64).unwrap_or(0);
        t.check(fp_px > 0 && bp_px > 0 && bp.get("occluded").is_none(), format!("glass behind glass is visible (front {fp_px} px, back {bp_px} px)"));
        let bx = bp.get("screen_box_exact").and_then(json_vec4).unwrap_or([0.0; 4]);
        t.check(bp_px as f64 >= 0.9 * bx[2] * bx[3], "...counted over its whole face, once");
        builder.json("world_set", Json::obj([("path", Json::from("/front_pane")), ("opacity", Json::Num(1.0))]))?;
        let opaque = builder.frame(Json::obj([("camera", Json::from("front")), ("width", Json::Num(1280.0)), ("height", Json::Num(720.0)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(50.0))]))?;
        let bq = subject(&opaque, "/back_pane");
        let shown = bq.and_then(|s| s.get("visible_px")).and_then(Json::as_u64).unwrap_or(0);
        t.check(bq.is_some() && shown > 0 && (shown as f64) < 0.7 * bp_px as f64, format!("opaque glass in front hides the back pane's part behind it ({shown} of {bp_px} px still count)"));
        builder.json("world_set", Json::obj([("path", Json::from("/front_pane")), ("opacity", Json::Num(0.4))]))?;
        let ps_box = ps.get("screen_box_exact").and_then(json_vec4).unwrap_or([0.0; 4]);
        let d = ps_box[2];
        let ps_px = ps.get("visible_px").and_then(Json::as_f64).unwrap_or(0.0);
        let ratio = ps_px / (PI * (d / 2.0) * (d / 2.0));
        t.check(ratio > 0.4 && ratio < 0.6 && (ps_box[3] - d / 2.0).abs() <= 2.0, format!("the peeking sphere shows its top half ({ps_px} px = {ratio:.2} of its disc, box {ps_box:?})"));
        t.check(box_area(mk.get("screen_box_exact")) <= box_area(mk.get("screen")), "exact boxes are never bigger than projected ones");
        let q = builder.json("sight_query", Json::obj([("path", Json::from("/hidden_box")), ("camera", Json::from("front"))]))?;
        t.check(q.get("visible_px").and_then(Json::as_u64) == Some(0) && q.get("occluded").and_then(Json::as_bool) == Some(true), "sight_query: the hidden box is occluded");
        let vis = save_tool(out, "frame_front_visible_only", &builder.call("sight_frame", Json::obj([("camera", Json::from("front")), ("width", Json::Num(1280.0)), ("height", Json::Num(720.0)), ("time_s", Json::Num(1.0)), ("subjects", Json::from("visible"))]))?)?;
        let vis_subs = vis.get("subjects").and_then(Json::as_array).unwrap_or(&[]);
        t.check(vis_subs.iter().all(|s| s.get("visible_px").and_then(Json::as_u64).unwrap_or(0) > 0 || is_truthy(s.get("visible_px_approx"))), "subjects: visible lists only visible ones");
        t.check(!vis_subs.iter().any(|s| text(s, "path") == Some("/hidden_box")), "...and not the hidden box");
        query_summary = q;
    }
    let off = builder.frame(Json::obj([("camera", Json::from("front")), ("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("time_s", Json::Num(1.0)), ("ids", Json::Bool(false)), ("max_subjects", Json::Num(50.0))]))?;
    let off_subs = off.get("subjects").and_then(Json::as_array).unwrap_or(&[]);
    t.check(off.get("id_buffer") == Some(&Json::obj([("off", Json::Bool(true))])) && off_subs.iter().all(|s| s.get("visible_px").is_none()), "ids: false skips the ID buffer");
    Ok((cmp_summary, front_summary, query_summary))
}

fn check_visibility_edges_and_2d(builder: &mut Mcp, out: &Path, t: &mut Tally<'_>) -> Result<(), String> {
    t.cx.say("compare: visibility is not movement");
    builder.json("sight_compare", Json::obj([("action", Json::from("mark")), ("name", Json::from("screen_test")), ("camera", Json::from("front")), ("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("time_s", Json::Num(1.0))]))?;
    builder.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("screen")), ("position", num_arr(&[-1.0, 1.0, 7.0])), ("scale", num_arr(&[2.5, 2.5, 0.2])), ("color", Json::from("#666a70"))]))?;
    let sd = save_tool(out, "compare_screen", &builder.call("sight_compare", Json::obj([("action", Json::from("diff")), ("name", Json::from("screen_test"))]))?)?;
    t.check(at(&sd, "subjects.moved.count").and_then(Json::as_u64) == Some(0), format!("nothing moved when a screen hid the marker ({})", at(&sd, "subjects.moved").map_or_else(|| "null".to_owned(), Json::to_string)));
    let sd_added = str_list(at(&sd, "subjects.added.items"));
    let sd_hidden = str_list(at(&sd, "subjects.became_hidden.items"));
    t.check(sd_added == ["/screen"] && sd_hidden.iter().any(|p| p == "/marker"), format!("the screen was added and the marker became hidden ({sd_added:?}, {sd_hidden:?})"));
    builder.json("world_delete", Json::obj([("path", Json::from("/screen"))]))?;

    t.cx.say("approximate counts: at least, never hidden");
    let cam = |extra: Vec<(&str, Json)>| {
        let mut p = vec![("eye", num_arr(&[0.0, 30.0, 60.0])), ("target", num_arr(&[0.0, 30.0, 0.0])), ("width", Json::Num(320.0)), ("height", Json::Num(240.0)), ("time_s", Json::Num(1.0))];
        p.extend(extra);
        Json::obj(p)
    };
    let spawn_layers: Vec<Json> = (0..4).map(|i| Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from(format!("layer_{i}"))), ("position", num_arr(&[60.0, 30.0, -2.0 - 0.1 * i as f64])), ("scale", num_arr(&[20.0, 20.0, 0.01])), ("material", Json::from("glass")), ("color", Json::from("#ffffff"))])).collect();
    builder.json("world_batch", Json::obj([("ops", Json::Arr(spawn_layers))]))?;
    builder.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("front_glass")), ("position", num_arr(&[0.0, 30.0, 5.0])), ("scale", num_arr(&[2.0, 2.0, 0.01])), ("material", Json::from("glass")), ("color", Json::from("#ff3030"))]))?;
    builder.json("sight_compare", Json::obj([("action", Json::from("mark")), ("name", Json::from("layers")), ("eye", num_arr(&[0.0, 30.0, 60.0])), ("target", num_arr(&[0.0, 30.0, 0.0])), ("width", Json::Num(320.0)), ("height", Json::Num(240.0)), ("time_s", Json::Num(1.0))]))?;
    let move_layers: Vec<Json> = (0..4).map(|i| Json::obj([("op", Json::from("set")), ("path", Json::from(format!("/layer_{i}"))), ("position", num_arr(&[0.0, 30.0, -2.0 - 0.1 * i as f64]))])).collect();
    builder.json("world_batch", Json::obj([("ops", Json::Arr(move_layers))]))?;
    let lf = builder.frame(cam(vec![("max_subjects", Json::Num(50.0))]))?;
    let fg = subject(&lf, "/front_glass");
    t.check(fg.is_some_and(|x| x.get("visible_px_approx").and_then(Json::as_bool) == Some(true) && !is_truthy(x.get("no_pixels")) && !is_truthy(x.get("occluded"))), format!("the front pane's count is approximate, not hidden ({fg:?})"));
    let vis = builder.frame(cam(vec![("max_subjects", Json::Num(50.0)), ("subjects", Json::from("visible"))]))?;
    t.check(subject(&vis, "/front_glass").is_some(), "subjects: visible keeps it");
    let vis_count = at(&vis, "id_buffer.visible").and_then(Json::as_u64).unwrap_or(0);
    t.check(vis_count >= 5, format!("id_buffer.visible counts it ({vis_count})"));
    let ov_ = save_tool(out, "frame_layers_bounds", &builder.call("sight_frame", cam(vec![("max_subjects", Json::Num(50.0)), ("overlays", str_arr(&["bounds"]))]))?)?;
    let truly_hidden = ov_.get("subjects").and_then(Json::as_array).map_or(0u64, |a| a.iter().filter(|s| is_truthy(s.get("no_pixels"))).count() as u64);
    let fully_hidden = at(&ov_, "overlays.bounds.fully_hidden").and_then(Json::as_u64);
    t.check(fully_hidden == Some(truly_hidden), format!("the bounds overlay draws only the truly hidden boxes red ({fully_hidden:?} of {}, {truly_hidden} with no_pixels), not the front pane", at(&ov_, "overlays.bounds.boxes").map_or_else(|| "?".to_owned(), Json::to_string)));
    let ld = save_tool(out, "compare_layers", &builder.call("sight_compare", Json::obj([("action", Json::from("diff")), ("name", Json::from("layers"))]))?)?;
    let ld_hidden = str_list(at(&ld, "subjects.became_hidden.items"));
    t.check(!ld_hidden.iter().any(|p| p == "/front_glass"), format!("compare: not became_hidden ({ld_hidden:?})"));
    let del_layers: Vec<Json> = ["/front_glass", "/layer_0", "/layer_1", "/layer_2", "/layer_3"].iter().map(|&p| Json::obj([("op", Json::from("delete")), ("path", Json::from(p))])).collect();
    builder.json("world_batch", Json::obj([("ops", Json::Arr(del_layers))]))?;

    t.cx.say("posed creatures: the ID buffer and the skeleton follow the animation");
    builder.json("world_set", Json::obj([("path", Json::from("/runner")), ("anim", Json::obj([("clip", Json::from("sprint")), ("speed", Json::Num(1.0))]))]))?;
    let mut poses = Vec::new();
    for time_s in [10.0_f64, 10.2_f64] {
        let pk = save_tool(out, &format!("frame_runner_posed_{time_s:.1}"), &builder.call("sight_frame", Json::obj([("eye", num_arr(&[-6.0, 1.4, 5.5])), ("target", num_arr(&[-6.0, 0.9, 2.0])), ("width", Json::Num(640.0)), ("height", Json::Num(480.0)), ("max_subjects", Json::Num(50.0)), ("time_s", Json::Num(time_s)), ("overlays", str_arr(&["skeletons"]))]))?)?;
        let r = subject(&pk, "/runner").cloned().ok_or_else(|| "posed runner missing".to_owned())?;
        let sk = at(&pk, "overlays.skeletons").cloned().unwrap_or(Json::Null);
        poses.push((r, sk));
    }
    let (a, sk_a) = &poses[0];
    let (b, _) = &poses[1];
    t.check(text(sk_a, "pose") == Some("posed") && sk_a.get("posed").and_then(Json::as_u64) == Some(1), format!("the skeleton overlay draws the pose ({sk_a})"));
    t.check(a.get("screen_box_exact") != b.get("screen_box_exact") || a.get("visible_px") != b.get("visible_px"), format!("the runner's pixels follow its pose ({:?} px {:?} -> {:?} px {:?})", a.get("visible_px"), a.get("screen_box_exact"), b.get("visible_px"), b.get("screen_box_exact")));
    let again_pk = builder.frame(Json::obj([("eye", num_arr(&[-6.0, 1.4, 5.5])), ("target", num_arr(&[-6.0, 0.9, 2.0])), ("width", Json::Num(640.0)), ("height", Json::Num(480.0)), ("max_subjects", Json::Num(50.0)), ("time_s", Json::Num(10.0))]))?;
    let again = subject(&again_pk, "/runner").ok_or_else(|| "runner missing at 10.0 repeat".to_owned())?;
    t.check(again.get("visible_px") == a.get("visible_px") && again.get("screen_box_exact") == a.get("screen_box_exact"), "the same time_s gives the same pixels");
    for s_ in [a, b] {
        let ex = s_.get("screen_box_exact").and_then(json_vec4).unwrap_or([0.0; 4]);
        let pr = s_.get("screen").and_then(json_vec4).unwrap_or([0.0; 4]);
        t.check(box_inside(ex, pr), format!("the posed runner's exact box {ex:?} lies in its projected box {pr:?}"));
    }
    builder.json("world_set", Json::obj([("path", Json::from("/runner")), ("anim", Json::Bool(false))]))?;

    t.cx.say("2D items in the ID buffer (orthographic view_2d)");
    builder.json("world_batch", Json::obj([("ops", Json::arr([
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("sprite")), ("name", Json::from("sprite_behind")), ("position", num_arr(&[100.0, 0.0, 0.0])), ("color", Json::from("#e0c040")), ("sprite", Json::obj([("size", num_arr(&[2.0, 2.0])), ("pivot", num_arr(&[0.5, 0.5])), ("blend", Json::from("cutout"))]))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("cube")), ("name", Json::from("sprite_wall")), ("position", num_arr(&[100.0, 0.0, 1.0])), ("scale", num_arr(&[3.0, 3.0, 0.2])), ("color", Json::from("#606a78"))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("sprite")), ("name", Json::from("sprite_open")), ("position", num_arr(&[104.0, 0.0, 0.0])), ("color", Json::from("#40c0e0")), ("sprite", Json::obj([("size", num_arr(&[2.0, 2.0])), ("pivot", num_arr(&[0.5, 0.5])), ("blend", Json::from("cutout"))]))]),
        Json::obj([("op", Json::from("spawn")), ("shape", Json::from("sprite")), ("name", Json::from("sprite_soft")), ("position", num_arr(&[104.0, 3.0, 0.0])), ("color", Json::from("#ffffff")), ("opacity", Json::Num(0.5)), ("sprite", Json::obj([("size", num_arr(&[2.0, 1.0])), ("pivot", num_arr(&[0.5, 0.5]))]))]),
    ]))]))?;
    let flat = save_tool(out, "frame_2d_ids", &builder.call("sight_frame", Json::obj([("view_2d", Json::obj([("center", num_arr(&[102.0, 1.0])), ("height_m", Json::Num(10.0))])), ("width", Json::Num(320.0)), ("height", Json::Num(320.0)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(50.0))]))?)?;
    let (behind, open_, soft) = (subject(&flat, "/sprite_behind"), subject(&flat, "/sprite_open"), subject(&flat, "/sprite_soft"));
    t.check(behind.is_some_and(|s| s.get("visible_px").and_then(Json::as_u64) == Some(0) && s.get("occluded").and_then(Json::as_bool) == Some(true)), format!("a sprite behind a wall shows 0 pixels, occluded ({behind:?})"));
    t.check(open_.and_then(|s| s.get("visible_px")).and_then(Json::as_u64) == Some(64 * 64), format!("an open sprite counts its pixels ({:?})", open_.and_then(|s| s.get("visible_px"))));
    t.check(soft.and_then(|s| s.get("visible_px")).and_then(Json::as_u64) == Some(64 * 32), format!("a blended sprite counts through the sets ({:?})", soft.and_then(|s| s.get("visible_px"))));
    let del_2d: Vec<Json> = ["/sprite_behind", "/sprite_wall", "/sprite_open", "/sprite_soft"].iter().map(|&p| Json::obj([("op", Json::from("delete")), ("path", Json::from(p))])).collect();
    builder.json("world_batch", Json::obj([("ops", Json::Arr(del_2d))]))?;
    Ok(())
}

fn check_cost_and_inflight_delete(builder: &mut Mcp, other: &mut Mcp, t: &mut Tally<'_>) -> Result<Json, String> {
    t.cx.say("ID buffer cost at 1280x720");
    let mut costs = Vec::with_capacity(6);
    for _ in 0..6 {
        let f = builder.frame(Json::obj([("camera", Json::from("front")), ("width", Json::Num(1280.0)), ("height", Json::Num(720.0)), ("time_s", Json::Num(1.0)), ("max_subjects", Json::Num(1.0))]))?;
        costs.push(f.get("id_buffer").cloned().unwrap_or(Json::Null));
    }
    let samples: Vec<Json> = costs.into_iter().skip(1).collect();
    let mut gpu: Vec<f64> = samples.iter().map(|c| c.get("gpu_ms").and_then(Json::as_f64).unwrap_or(0.0)).collect();
    let mut cpu: Vec<f64> = samples.iter().map(|c| c.get("readback_count_ms").and_then(Json::as_f64).unwrap_or(0.0)).collect();
    let gpu_med = median_f64(&mut gpu);
    let cpu_med = median_f64(&mut cpu);
    let info = builder.json("engine_info", empty_obj())?;
    let gpu_name = text(&info, "gpu.name").unwrap_or("?").to_owned();
    t.cx.say(format!("  {gpu_name}: gpu {gpu_med:.3} ms, readback + count {cpu_med:.3} ms (median of {})", samples.len()));

    t.cx.say("a mesh deleted while a capture renders (the stalls review's use-after-free)");
    let mut vk = Vec::new();
    for r in 0..8usize {
        let prof = Json::arr([num_arr(&[0.0, 0.0]), num_arr(&[0.5 + r as f64 * 0.001, 0.1]), num_arr(&[0.4, 1.5]), num_arr(&[0.0, 1.8])]);
        builder.json("world_spawn", Json::obj([("shape", Json::from("lathe")), ("name", Json::from(format!("doomed{r}"))), ("position", num_arr(&[0.0, 0.0, 0.0])), ("profile", prof), ("segments", Json::Num(256.0))]))?;
        builder.frame(Json::obj([("width", Json::Num(160.0)), ("height", Json::Num(90.0)), ("max_subjects", Json::Num(1.0))]))?;
        let cap_res = std::thread::scope(|s| {
            let h = s.spawn(|| other.frame(Json::obj([("width", Json::Num(1024.0)), ("height", Json::Num(1024.0)), ("eye", num_arr(&[0.0, 6.0, 12.0])), ("target", num_arr(&[0.0, 0.0, 0.0])), ("max_subjects", Json::Num(1.0))])));
            let del = builder.json("world_delete", Json::obj([("path", Json::from(format!("/doomed{r}")))]));
            (h.join(), del)
        });
        cap_res.1?;
        if let Ok(Ok(p)) = cap_res.0 {
            if let Some(ws) = p.get("warnings").and_then(Json::as_array) {
                for w in ws {
                    let ws_s = w.to_string();
                    if ws_s.to_ascii_lowercase().contains("vulkan") {
                        vk.push(ws_s);
                    }
                }
            }
        }
    }
    t.check(vk.is_empty(), format!("no validation message when a capture's mesh is deleted in flight ({:?})", &vk[..vk.len().min(2)]));
    Ok(Json::obj([("gpu", Json::from(gpu_name)), ("gpu_ms_median", Json::Num(gpu_med)), ("readback_count_ms_median", Json::Num(cpu_med)), ("samples", Json::Arr(samples))]))
}

fn persistent_cameras(exe: &Path, port: u64, out: &Path, t: &mut Tally<'_>) -> Result<Json, String> {
    t.cx.say("persistent cameras (two engine runs on one world)");
    let worlds = out.join("worlds");
    remove_tree(&worlds)?;
    let worlds_s = worlds.to_string_lossy().into_owned();
    let caps_s = out.join("captures-cams").to_string_lossy().into_owned();
    let args = ["--headless", "--worlds", &worlds_s, "--world", "cams", "--captures", &caps_s];
    let hash1;
    {
        let mut eng = ProcEngine::start(exe, port, &out.join("engine-cams-1.log"), &args, out)?;
        let res = (|| -> Result<String, String> {
            let mut ann = eng.mcp("cams-ann")?;
            ann.json("agent_hello", Json::obj([("name", Json::from("ann"))]))?;
            let mut human = eng.mcp("cams-human")?;
            human.json("agent_hello", Json::obj([("name", Json::from("human_proxy"))]))?;
            ann.json("world_spawn", Json::obj([("shape", Json::from("cube")), ("name", Json::from("cart")), ("position", num_arr(&[2.0, 0.5, 0.0]))]))?;
            let before = text(&ann.json("world_hash", empty_obj())?, "state_hash").unwrap_or("").to_owned();
            ann.json("camera_set", Json::obj([("name", Json::from("overview")), ("eye", num_arr(&[0.0, 6.0, 12.0])), ("target", num_arr(&[0.0, 0.0, 0.0])), ("fov_y_deg", Json::Num(55.0))]))?;
            let chase = ann.json("camera_set", Json::obj([("name", Json::from("chase")), ("follow", Json::from("/cart")), ("offset", num_arr(&[0.0, 2.0, 5.0])), ("look_offset", num_arr(&[0.0, 0.5, 0.0]))]))?;
            let temp = ann.json("camera_set", Json::obj([("name", Json::from("temp")), ("eye", num_arr(&[9.0, 9.0, 9.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?;
            t.check(chase.get("persisted").and_then(Json::as_bool) == Some(true), "a named agent's camera is saved with the world");
            let mut anon = eng.mcp("cams-anon")?;
            let quick = anon.json("camera_set", Json::obj([("name", Json::from("quick")), ("eye", num_arr(&[1.0, 1.0, 1.0])), ("target", num_arr(&[0.0, 0.0, 0.0]))]))?;
            t.check(quick.get("persisted").and_then(Json::as_bool) == Some(false) && text(&quick, "note").is_some_and(|n| n.contains("agent_hello")), "an unnamed session's camera is for this run only, and the reply says how to keep it");
            t.check(text(&ann.json("world_hash", empty_obj())?, "state_hash") == Some(before.as_str()), "camera edits leave the world hash alone");
            let feed = human.json("world_changes", Json::obj([("since", Json::from("0")), ("limit", Json::Num(50.0))]))?.to_string();
            t.check(feed.contains("@camera/ann/chase") && feed.contains("camera_set"), "other agents see camera changes in world_changes");
            let temp_j = temp.get("journal").cloned().unwrap_or(Json::Null);
            let undone = ann.json("world_undo", Json::obj([("ids", Json::arr([temp_j.clone()]))]))?;
            let names: Vec<String> = ann.json("camera_list", empty_obj())?.get("cameras").and_then(Json::as_array).map(|a| a.iter().filter_map(|c| text(c, "name").map(str::to_owned)).collect()).unwrap_or_default();
            let undone_has = undone.get("undone").and_then(Json::as_array).is_some_and(|a| a.contains(&temp_j));
            t.check(names == ["chase", "overview"] && undone_has, format!("world_undo takes back a camera_set ({names:?}, {:?})", undone.get("undone")));
            let view = human.json("window_view", Json::obj([("camera", Json::from("chase")), ("of", Json::from("ann"))]))?;
            let eye0 = view.get("window_camera").and_then(|w| w.get("eye")).and_then(round3_vec);
            t.check(text(&view, "through.owner") == Some("ann") && eye0 == Some([2.0, 2.5, 5.0]), format!("window_view looks through ann's chase camera ({eye0:?})"));
            ann.json("world_set", Json::obj([("path", Json::from("/cart")), ("position", num_arr(&[-3.0, 0.5, 0.0]))]))?;
            let win = human.json("engine_info", empty_obj())?.get("window").cloned().unwrap_or(Json::Null);
            t.check(at(&win, "camera.eye").and_then(round3_vec) == Some([-3.0, 2.5, 5.0]) && text(&win, "through.owner") == Some("ann") && text(&win, "through.camera") == Some("chase") && win.get("following").and_then(Json::as_bool) == Some(true), format!("...and keeps following it ({win})"));
            let nope_err = human.refused("window_view", Json::obj([("camera", Json::from("nope")), ("of", Json::from("ann"))]))?;
            t.check(nope_err.to_string().contains("camera_not_found"), "window_view refuses a camera that doesn't exist");
            let saved = ann.json("world_save", empty_obj())?;
            t.check(saved.get("files").and_then(Json::as_u64).unwrap_or(0) >= 2, format!("world_save writes the cameras file too ({saved})"));
            let h1 = text(&ann.json("world_hash", empty_obj())?, "state_hash").unwrap_or("").to_owned();
            ann.close();
            human.close();
            anon.close();
            Ok(h1)
        })();
        let _ = eng.stop()?;
        hash1 = res?;
    }
    let mut files: Vec<String> = std::fs::read_dir(worlds.join("cams"))
        .map_err(|e| format!("{}: {e}", worlds.join("cams").display()))?
        .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned()))
        .collect();
    files.sort();
    t.check(files.iter().any(|f| f.starts_with("cameras.")), format!("the world folder holds the cameras ({files:?})"));
    {
        let mut eng = ProcEngine::start(exe, port, &out.join("engine-cams-2.log"), &args, out)?;
        let res = (|| -> Result<(), String> {
            let mut ann = eng.mcp("cams-ann-again")?;
            ann.json("agent_hello", Json::obj([("name", Json::from("ann"))]))?;
            let listed = ann.json("camera_list", empty_obj())?;
            let cams = listed.get("cameras").and_then(Json::as_array).unwrap_or(&[]);
            let mut cam_names: Vec<String> = cams.iter().filter_map(|c| text(c, "name").map(str::to_owned)).collect();
            cam_names.sort();
            let chase = cams.iter().find(|c| text(c, "name") == Some("chase"));
            let overview = cams.iter().find(|c| text(c, "name") == Some("overview"));
            t.check(cam_names == ["chase", "overview"] && chase.and_then(|c| text(c, "follow")) == Some("/cart") && overview.and_then(|c| c.get("version")).and_then(Json::as_u64) == Some(1), format!("after a restart ann holds her cameras again, follow included ({cam_names:?})"));
            t.check(chase.and_then(|c| at(c, "now.eye")).and_then(round3_vec) == Some([-3.0, 2.5, 5.0]), "the follow camera finds the cart where it was saved");
            t.check(text(&ann.json("world_hash", empty_obj())?, "state_hash") == Some(hash1.as_str()), "the reloaded world hashes the same");
            let owners: Vec<String> = ann.json("camera_list", Json::obj([("all", Json::Bool(true))]))?.get("owners").and_then(Json::as_array).map(|a| a.iter().filter_map(|o| text(o, "owner").map(str::to_owned)).collect()).unwrap_or_default();
            t.check(owners == ["ann"], format!("the unnamed session's camera wasn't saved ({owners:?})"));
            let mut other = eng.mcp("cams-reviewer")?;
            other.json("agent_hello", Json::obj([("name", Json::from("checker-r"))]))?;
            let pk = other.frame(Json::obj([("camera", Json::from("overview")), ("camera_of", Json::from("ann")), ("width", Json::Num(320.0)), ("height", Json::Num(240.0)), ("time_s", Json::Num(1.0))]))?;
            t.check(text(&pk, "camera.owner") == Some("ann") && subject(&pk, "/cart").is_some(), "another agent looks through ann's saved camera");
            ann.close();
            other.close();
            Ok(())
        })();
        let _ = eng.stop()?;
        res?;
    }
    Ok(Json::obj([("files", Json::arr(files.iter().map(|s| Json::from(s.as_str()))))]))
}

fn auto_framing(exe: &Path, port: u64, out: &Path, t: &mut Tally<'_>) -> Result<Json, String> {
    t.cx.say("auto-framing with an outlier");
    let caps_s = out.join("captures-framing").to_string_lossy().into_owned();
    let mut eng = ProcEngine::start(exe, port, &out.join("engine-framing.log"), &["--headless", "--captures", &caps_s], out)?;
    let res = (|| -> Result<Json, String> {
        let mut m = eng.mcp("sight-check-framing")?;
        m.json("agent_hello", Json::obj([("name", Json::from("framer")), ("role", Json::from("builder"))]))?;
        for i in 0..9usize {
            m.json("world_spawn", Json::obj([("name", Json::from(format!("c{i}"))), ("shape", Json::from("cube")), ("position", num_arr(&[(i % 3) as f64 * 1.2, 0.5, (i / 3) as f64 * 1.2]))]))?;
        }
        let f0 = m.json("sight_frame", Json::obj([("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("response_format", Json::from("detailed"))]))?;
        m.json("world_spawn", Json::obj([("name", Json::from("far")), ("shape", Json::from("cube")), ("position", num_arr(&[2000.0, 0.5, 0.0]))]))?;
        let f1 = m.json("sight_frame", Json::obj([("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("response_format", Json::from("detailed"))]))?;
        let c4a = subject(&f0, "/c4").and_then(|s| s.get("screen")).cloned();
        let c4b = subject(&f1, "/c4").and_then(|s| s.get("screen")).cloned();
        let far = subject(&f1, "/far").and_then(|s| s.get("screen")).cloned();
        let framing = at(&f1, "camera.framing").cloned().unwrap_or(Json::Null);
        let (sa, sb) = (box_area(c4a.as_ref()), box_area(c4b.as_ref()));
        t.check(sa > 400.0 && sb >= 0.8 * sa, format!("/c4 keeps its size with a cube 2000 m away ({c4a:?} then {c4b:?})"));
        let excl: Vec<String> = framing.get("excluded").and_then(Json::as_array).map(|a| a.iter().filter_map(|e| text(e, "path").map(str::to_owned)).collect()).unwrap_or_default();
        t.check(text(&framing, "reason") == Some("outlier") && framing.get("excluded_count").and_then(Json::as_u64) == Some(1) && excl == ["/far"], format!("the packet names what auto-framing left out ({})", framing.to_string().chars().take(200).collect::<String>()));
        t.check(!is_truthy(at(&f0, "camera.framing")), "nothing is named when nothing was left out");
        let f2 = m.json("sight_frame", Json::obj([("width", Json::Num(640.0)), ("height", Json::Num(360.0)), ("eye", num_arr(&[1000.0, 400.0, 1200.0])), ("target", num_arr(&[1000.0, 0.0, 0.0])), ("response_format", Json::from("detailed"))]))?;
        t.check(!is_truthy(at(&f2, "camera.framing")) && text(&f2, "camera.source") == Some("explicit"), "an explicit camera frames what it is told");
        m.close();
        Ok(Json::obj([("c4_before", c4a.unwrap_or(Json::Null)), ("c4_after", c4b.unwrap_or(Json::Null)), ("far", far.unwrap_or(Json::Null)), ("framing", framing)]))
    })();
    let _ = eng.stop()?;
    res
}

pub fn sight_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    for entry in std::fs::read_dir(&out).map_err(|e| format!("{}: {e}", out.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let p = entry.path();
        if p.is_file() {
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        } else if entry.file_name() == "captures" {
            remove_tree(&p)?;
        }
    }

    let assets_s = root().join("games").join("sepulcra").join("assets").to_string_lossy().into_owned();
    let caps_s = out.join("captures").to_string_lossy().into_owned();
    let mut t = Tally::new(cx);
    let mut summary = empty_obj();
    let main_log;
    {
        let mut eng = ProcEngine::start(&exe, t.cx.port, &out.join("engine.log"), &["--assets", &assets_s, "--captures", &caps_s, "--headless"], &out)?;
        let res = (|| -> Result<(), String> {
            let mut builder = eng.mcp("sight-check")?;
            builder.json("agent_hello", Json::obj([("name", Json::from("builder_a")), ("role", Json::from("builder"))]))?;
            let mut other = eng.mcp("sight-check-b")?;
            other.json("agent_hello", Json::obj([("name", Json::from("builder_b")), ("role", Json::from("builder"))]))?;
            let mut reviewer = eng.mcp("sight-check-review")?;
            reviewer.json("agent_hello", Json::obj([("name", Json::from("checker-r")), ("role", Json::from("checker"))]))?;
            builder.json("world_batch", Json::obj([("ops", Json::Arr(scene_ops()))]))?;
            builder.json("claim_take", Json::obj([("region", Json::obj([("min", num_arr(&[-12.0, 0.0, -12.0])), ("max", num_arr(&[-2.0, 4.0, -2.0]))])), ("note", Json::from("west district"))]))?;
            other.json("claim_take", Json::obj([("path", Json::from("/district_east")), ("note", Json::from("east district"))]))?;
            summary.set("cameras", check_cameras(&eng, &mut builder, &mut reviewer, &out, &mut t)?);
            let (ovl_s, orb_s) = check_overlays_and_orbit(&mut builder, &out, &mut t)?;
            summary.set("overlays", ovl_s);
            summary.set("orbit", orb_s);
            let (cmp_s, front_s, q_s) = check_compare_and_ids(&mut builder, &mut reviewer, &out, &mut t)?;
            summary.set("compare", cmp_s);
            summary.set("front", front_s);
            if !q_s.is_null() {
                summary.set("query_hidden_box", q_s);
            }
            check_visibility_edges_and_2d(&mut builder, &out, &mut t)?;
            summary.set("id_buffer_cost", check_cost_and_inflight_delete(&mut builder, &mut other, &mut t)?);
            builder.close();
            other.close();
            reviewer.close();
            Ok(())
        })();
        let (_, log) = eng.stop()?;
        main_log = log;
        let errors = ProcEngine::validation_errors(&main_log);
        t.check(errors == Some(0), format!("clean shutdown, {errors:?} validation errors"));
        res?;
    }
    let port = t.cx.port;
    summary.set("persistent_cameras", persistent_cameras(&exe, port, &out, &mut t)?);
    summary.set("auto_framing", auto_framing(&exe, port, &out, &mut t)?);
    summary.set("failures", Json::arr(t.fails.iter().map(|s| Json::from(s.as_str()))));
    let summary_path = out.join("summary.json");
    std::fs::write(&summary_path, summary.to_pretty()).map_err(|e| format!("{}: {e}", summary_path.display()))?;
    t.cx.say(format!("{} failure(s); outputs in {}", t.fails.len(), out.display()));
    if main_log.contains("panicked") {
        return Err("engine log mentions a panic".to_owned());
    }
    t.finish("sight check: all checks passed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_ops_contains_expected_entities() {
        let ops = scene_ops();
        assert_eq!(ops.len(), 13);
        assert!(ops.iter().any(|o| text(o, "name") == Some("hidden_box")));
        assert!(ops.iter().any(|o| text(o, "name") == Some("runner")));
        assert!(ops.iter().any(|o| text(o, "path") == Some("/district_east/house_2")));
    }

    #[test]
    fn box_and_median_helpers_match_expectations() {
        assert!(box_inside([10.0, 20.0, 30.0, 40.0], [5.0, 15.0, 50.0, 50.0]));
        assert!(!box_inside([4.0, 20.0, 30.0, 40.0], [5.0, 15.0, 50.0, 50.0]));
        assert_eq!(median_f64(&mut [3.0, 1.0, 5.0, 2.0, 4.0]), 3.0);
        assert_eq!(round3(-1.9999), -2.0);
    }

    #[test]
    fn subject_lookup_and_truthy_semantics() {
        let pkt = Json::obj([("subjects", Json::arr([Json::obj([("path", Json::from("/a")), ("no_pixels", Json::Bool(true))])]))]);
        assert!(subject(&pkt, "/a").is_some());
        assert!(subject(&pkt, "/b").is_none());
        assert!(is_truthy(subject(&pkt, "/a").and_then(|s| s.get("no_pixels"))));
        assert!(!is_truthy(Some(&Json::Null)));
        assert!(!is_truthy(Some(&Json::Bool(false))));
    }
}
