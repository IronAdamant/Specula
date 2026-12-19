//! `joints_check`: joints and ragdolls live check (physics P4, animation A4), ported from
//! `scripts/joints_check.py`.
//!
//! Builds a joint scene (motorized hinged door, 8-link ball chain, 3 m rope, 45-degree slider,
//! welded boxes), steps deterministically across two engines, asserts joint errors/limits/overlay/
//! explain/undo/replay and cross-run hash parity; then runs a Sepulcra shambler ragdoll check
//! (convex-hull fit, limp knock with filmstrip, cursor-paged joints, motion checks, off/getup,
//! powered hit, invalid-input refusals) and cross-agent path/region claim and `props.joint`
//! reservation probes.

use std::path::Path;

use specula_core::Json;

use super::mcp::{exe_path, first_text, remove_tree, Mcp, ProcEngine, Tally};
use super::{at, text, Cx};
use crate::run::root;

const ADAPTER: &str = "discrete";
const LIMP_TICKS: &[u64] = &[1, 3, 6, 9, 12, 16, 22, 30, 45, 75];
const GETUP_TICKS: &[u64] = &[1, 4, 8, 14, 24];
const POWERED_TICKS: &[u64] = &[1, 3, 6, 10, 20, 40];

fn empty_obj() -> Json {
    Json::obj([] as [(&str, Json); 0])
}

fn num_arr(values: &[f64]) -> Json {
    Json::arr(values.iter().map(|&v| Json::Num(v)))
}

fn write_json(path: &Path, val: &Json) -> Result<(), String> {
    std::fs::write(path, val.to_pretty()).map_err(|e| format!("{}: {e}", path.display()))
}

fn solid(
    name: &str,
    pos: [f64; 3],
    scale: [f64; 3],
    color: &str,
    parent: Option<&str>,
    body: Option<Json>,
) -> Json {
    let mut pairs = vec![
        ("op", Json::from("spawn")),
        ("shape", Json::from("cube")),
        ("name", Json::from(name)),
        ("position", num_arr(&pos)),
        ("scale", num_arr(&scale)),
        ("color", Json::from(color)),
        ("collider", Json::obj([("shape", Json::from("box"))])),
    ];
    if let Some(p) = parent {
        pairs.push(("parent", Json::from(p)));
    }
    if let Some(b) = body {
        pairs.push(("body", b));
    }
    Json::obj(pairs)
}

fn scene_ops() -> Vec<Json> {
    let mut ops = vec![
        solid("floor", [0.0, -0.5, 0.0], [40.0, 1.0, 40.0], "#3a3f47", None, None),
        solid("post", [-6.0, 1.25, 0.0], [0.2, 2.5, 0.2], "#6b6f78", None, None),
        solid(
            "door",
            [-5.45, 1.2, 0.0],
            [0.9, 2.2, 0.08],
            "#8a6a48",
            None,
            Some(Json::obj([
                ("kind", Json::from("dynamic")),
                ("mass", Json::Num(15.0)),
                ("angular_damping", Json::Num(0.5)),
            ])),
        ),
        solid("beam", [-0.2, 6.0, -6.0], [0.4, 0.2, 0.2], "#6b6f78", None, None),
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("group")),
            ("name", Json::from("chain")),
        ]),
    ];
    for i in 0..8usize {
        ops.push(solid(
            &format!("l{i}"),
            [0.2 + 0.4 * i as f64, 6.0, -6.0],
            [0.36, 0.08, 0.08],
            "#b8b0a0",
            Some("/chain"),
            Some(Json::obj([
                ("kind", Json::from("dynamic")),
                ("mass", Json::Num(1.0)),
                ("linear_damping", Json::Num(1.0)),
                ("angular_damping", Json::Num(2.0)),
            ])),
        ));
    }
    ops.extend([
        Json::obj([
            ("op", Json::from("spawn")),
            ("shape", Json::from("sphere")),
            ("name", Json::from("ball")),
            ("position", num_arr(&[7.0, 6.0, -2.0])),
            ("scale", num_arr(&[0.4, 0.4, 0.4])),
            ("color", Json::from("#c05040")),
            ("collider", Json::obj([("shape", Json::from("sphere")), ("radius", Json::Num(0.5))])),
            ("body", Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(3.0))])),
        ]),
        solid(
            "crate",
            [5.0, 3.0, 4.0],
            [0.4, 0.4, 0.4],
            "#a08050",
            None,
            Some(Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(4.0))])),
        ),
        solid(
            "weld_a",
            [-3.0, 3.0, 5.0],
            [0.6, 0.6, 0.6],
            "#7090b0",
            None,
            Some(Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(2.0))])),
        ),
        solid(
            "weld_b",
            [-2.6, 3.3, 5.0],
            [0.6, 0.6, 0.6],
            "#7090b0",
            None,
            Some(Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(2.0))])),
        ),
    ]);
    ops
}

fn joint_specs() -> Vec<Json> {
    let mut specs = vec![
        Json::obj([
            ("kind", Json::from("hinge")),
            ("a", Json::from("/post")),
            ("b", Json::from("/door")),
            ("anchor", num_arr(&[-5.9, 1.2, 0.0])),
            ("axis", num_arr(&[0.0, 1.0, 0.0])),
            ("limit", num_arr(&[0.0, 100.0])),
            ("motor", Json::obj([("speed", Json::Num(60.0)), ("max_force", Json::Num(120.0))])),
        ]),
        Json::obj([
            ("kind", Json::from("ball")),
            ("a", Json::from("/beam")),
            ("b", Json::from("/chain/l0")),
            ("anchor", num_arr(&[0.0, 6.0, -6.0])),
            ("axis", num_arr(&[1.0, 0.0, 0.0])),
        ]),
    ];
    for i in 1..8usize {
        specs.push(Json::obj([
            ("kind", Json::from("ball")),
            ("a", Json::Str(format!("/chain/l{}", i - 1))),
            ("b", Json::Str(format!("/chain/l{i}"))),
            ("anchor", num_arr(&[0.4 * i as f64, 6.0, -6.0])),
            ("axis", num_arr(&[1.0, 0.0, 0.0])),
        ]));
    }
    specs.extend([
        Json::obj([
            ("kind", Json::from("distance")),
            ("a", Json::Null),
            ("b", Json::from("/ball")),
            ("anchor", num_arr(&[4.0, 6.0, -2.0])),
            ("anchor_b", num_arr(&[7.0, 6.0, -2.0])),
            ("length", num_arr(&[0.0, 3.0])),
        ]),
        Json::obj([
            ("kind", Json::from("prismatic")),
            ("a", Json::Null),
            ("b", Json::from("/crate")),
            ("anchor", num_arr(&[5.0, 3.0, 4.0])),
            ("axis", num_arr(&[std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2, 0.0])),
            ("limit", num_arr(&[-0.2, 1.5])),
        ]),
        Json::obj([
            ("kind", Json::from("fixed")),
            ("a", Json::from("/weld_a")),
            ("b", Json::from("/weld_b")),
            ("anchor", num_arr(&[-2.8, 3.15, 5.0])),
        ]),
    ]);
    specs
}

fn joint_view(overlays: &[&str]) -> Json {
    Json::obj([
        ("eye", num_arr(&[2.0, 5.5, 14.0])),
        ("target", num_arr(&[0.0, 2.5, -1.0])),
        ("width", Json::Num(1280.0)),
        ("height", Json::Num(720.0)),
        ("overlays", Json::arr(overlays.iter().map(|&o| Json::from(o)))),
    ])
}

fn ragdoll_view(overlays: &[&str]) -> Json {
    Json::obj([
        ("eye", num_arr(&[3.4, 1.6, 9.6])),
        ("target", num_arr(&[0.0, 0.5, 5.6])),
        ("width", Json::Num(960.0)),
        ("height", Json::Num(540.0)),
        ("overlays", Json::arr(overlays.iter().map(|&o| Json::from(o)))),
    ])
}

fn save_frame(m: &mut Mcp, out: &Path, name: &str, args: Json) -> Result<Json, String> {
    let result = m.call("sight_frame", args)?;
    let content = result
        .get("content")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("sight_frame {name}: missing content array"))?;
    if let Some(b64) = content
        .iter()
        .find(|c| c.get("type").and_then(Json::as_str) == Some("image"))
        .and_then(|c| c.get("data"))
        .and_then(Json::as_str)
    {
        let png = specula_core::base64::decode(b64)
            .map_err(|e| format!("sight_frame {name} base64: {e}"))?;
        std::fs::write(out.join(format!("{name}.png")), png)
            .map_err(|e| format!("{name}.png: {e}"))?;
    }
    let txt = first_text(&result)
        .ok_or_else(|| format!("sight_frame {name}: missing text content"))?;
    let data = Json::parse(txt).map_err(|e| format!("sight_frame {name} JSON: {e}"))?;
    write_json(&out.join(format!("{name}.json")), &data)?;
    Ok(data)
}

fn entity(m: &mut Mcp, path: &str) -> Result<Json, String> {
    let q = m.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from(path)),
            (
                "fields",
                Json::arr([
                    Json::from("id"),
                    Json::from("path"),
                    Json::from("position"),
                    Json::from("world_position"),
                ]),
            ),
            ("limit", Json::Num(8.0)),
        ]),
    )?;
    Ok(q.get("entities")
        .or_else(|| q.get("items"))
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|e| text(e, "path") == Some(path)))
        .cloned()
        .unwrap_or_else(empty_obj))
}

fn find_joint<'a>(listing: &'a Json, b_path: &str) -> Option<&'a Json> {
    listing
        .get("joints")
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|j| text(j, "b.path") == Some(b_path)))
}

fn make_joints(m: &mut Mcp, t: &mut Tally<'_>, label: &str) -> Result<Vec<Json>, String> {
    let mut made = Vec::new();
    for args in joint_specs() {
        let kind = text(&args, "kind").unwrap_or("?").to_owned();
        let b = text(&args, "b").unwrap_or("?").to_owned();
        let (err, r) = m.call_json("physics_joint", args)?;
        t.check(
            !err,
            if !err {
                format!("{label}: physics_joint {kind} {b}")
            } else {
                format!("{label}: physics_joint {kind} {b}: {r}")
            },
        );
        if !err {
            made.push(r);
        }
    }
    let (e1, r1) = m.call_json(
        "physics_joint",
        Json::obj([
            ("kind", Json::from("hinge")),
            ("b", Json::from("/door")),
            ("limit", num_arr(&[50.0, 10.0])),
        ]),
    )?;
    let s1 = r1.to_string();
    t.check(
        e1 && s1.contains("invalid_joint") && s1.contains("low <= high"),
        format!("{label}: a bad limit is refused with why"),
    );

    let (e2, r2) = m.call_json(
        "physics_joint",
        Json::obj([("kind", Json::from("ball")), ("b", Json::from("/floor_missing"))]),
    )?;
    t.check(
        e2 && r2.to_string().contains("not_found"),
        format!("{label}: an unknown body is refused"),
    );

    let (e3, r3) = m.call_json(
        "physics_joint",
        Json::obj([
            ("kind", Json::from("ball")),
            ("a", Json::Null),
            ("b", Json::from("/beam")),
            ("anchor", num_arr(&[0.0, 6.0, -6.0])),
        ]),
    )?;
    t.check(
        !e3 && r3.get("note").is_some(),
        format!("{label}: a joint holding no dynamic body says so ({:?})", r3.get("note")),
    );
    if !e3 {
        if let Some(id) = r3.get("id") {
            let _ = m.call_json(
                "physics_joint",
                Json::obj([("id", id.clone()), ("remove", Json::Bool(true))]),
            );
        }
    }
    Ok(made)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RunHashes {
    world_hash: String,
    physics_hash: String,
}

impl RunHashes {
    fn to_json(&self) -> Json {
        Json::obj([
            ("world_hash", Json::from(self.world_hash.as_str())),
            ("physics_hash", Json::from(self.physics_hash.as_str())),
        ])
    }
}

fn run_joints(m: &mut Mcp, out: &Path, t: &mut Tally<'_>, label: &str) -> Result<RunHashes, String> {
    m.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    let reply = m.json("world_batch", Json::obj([("ops", Json::Arr(scene_ops()))]))?;
    t.check(reply.get("error").is_none(), format!("{label}: scene built"));
    let made = make_joints(m, t, label)?;
    m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(1.0))]))?;
    save_frame(m, out, &format!("{label}_joints_start"), joint_view(&["joints", "colliders"]))?;
    for _ in 0..10 {
        m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(30.0))]))?;
    }
    let listing = m.json("physics_joints", Json::obj([("limit", Json::Num(64.0))]))?;
    write_json(&out.join(format!("{label}_joints.json")), &listing)?;
    let total = listing.get("total").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        total == made.len() as u64 && total == 12,
        format!("{label}: physics_joints lists the {total} joints made"),
    );

    let door = find_joint(&listing, "/door");
    let angle = door.and_then(|j| j.get("angle_deg")).and_then(Json::as_f64).unwrap_or(0.0);
    let past_door = door.and_then(|j| j.get("past_limit_deg")).and_then(Json::as_f64).unwrap_or(9.0);
    t.check(
        (angle - 100.0).abs() < 3.0 && past_door < 2.0,
        format!("{label}: the door's motor opened it to its 100 degree limit ({angle} deg, {past_door} past)"),
    );

    let rope = find_joint(&listing, "/ball");
    let len_m = rope.and_then(|j| j.get("length_m")).and_then(Json::as_f64).unwrap_or(0.0);
    t.check(
        len_m > 2.9 && len_m < 3.03,
        format!("{label}: the rope went taut at 3 m ({len_m})"),
    );

    let slider = find_joint(&listing, "/crate");
    let off_m = slider.and_then(|j| j.get("offset_m")).and_then(Json::as_f64).unwrap_or(0.0);
    let sl_err = slider.and_then(|j| j.get("linear_error_m")).and_then(Json::as_f64).unwrap_or(1.0);
    t.check(
        (off_m - 1.5).abs() < 0.03 && sl_err < 0.01,
        format!("{label}: the crate slid to the rail's end ({off_m} m, {sl_err} m off it)"),
    );

    let weld = find_joint(&listing, "/weld_b");
    let w_lin = weld.and_then(|j| j.get("linear_error_m")).and_then(Json::as_f64).unwrap_or(1.0);
    let w_ang = weld.and_then(|j| j.get("angular_error_deg")).and_then(Json::as_f64).unwrap_or(9.0);
    t.check(
        w_lin < 0.01 && w_ang < 1.0,
        format!("{label}: the weld holds ({w_lin} m, {w_ang} deg)"),
    );

    let tp = entity(m, "/chain/l7")?.get("world_position").cloned();
    let tp_ok = tp.as_ref().and_then(Json::as_array).is_some_and(|a| {
        a.len() >= 2
            && a[0].as_f64().is_some_and(|x| x.abs() < 0.6)
            && a[1].as_f64().is_some_and(|y| y < 3.4)
    });
    t.check(
        tp_ok,
        format!("{label}: the chain hangs down from the beam (last link at {tp:?})"),
    );

    let landing = m.json(
        "physics_check",
        Json::obj([(
            "checks",
            Json::arr([Json::obj([
                ("check", Json::from("joint_error")),
                ("max_m", Json::Num(1.0)),
                ("max_deg", Json::Num(90.0)),
            ])]),
        )]),
    )?;
    if let Some(l0) = at(&landing, "results.0") {
        t.cx.say(format!(
            "  {label}: worst joint error over the whole run: {:?} m, {:?} deg (the weld's landing)",
            l0.get("worst_m"),
            l0.get("worst_deg")
        ));
    }

    let now_tick = m
        .json("time_control", Json::obj([("action", Json::from("info"))]))?
        .get("tick")
        .and_then(Json::as_i64)
        .unwrap_or(0);
    let settled = now_tick - 200;
    let checks = m.json(
        "physics_check",
        Json::obj([
            ("since_tick", Json::Num(settled as f64)),
            (
                "checks",
                Json::arr([
                    Json::obj([
                        ("check", Json::from("joint_error")),
                        ("max_m", Json::Num(0.02)),
                        ("max_deg", Json::Num(3.0)),
                    ]),
                    Json::obj([
                        ("check", Json::from("joint_limits")),
                        ("max_deg", Json::Num(3.0)),
                        ("max_m", Json::Num(0.02)),
                    ]),
                    Json::obj([
                        ("check", Json::from("at_rest")),
                        ("entities", Json::from("/chain")),
                        ("max_speed", Json::Num(0.1)),
                    ]),
                    Json::obj([
                        ("check", Json::from("no_penetration")),
                        ("max_depth", Json::Num(0.03)),
                    ]),
                ]),
            ),
        ]),
    )?;
    write_json(&out.join(format!("{label}_checks.json")), &checks)?;
    if let Some(results) = checks.get("results").and_then(Json::as_array) {
        for r in results {
            let detail: Vec<(String, Json)> = r
                .as_object()
                .map(|p| {
                    p.iter()
                        .filter(|(k, _)| k != "check" && k != "pass")
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let detail_s: String = Json::Obj(detail).to_string().chars().take(200).collect();
            t.check(
                r.get("pass").and_then(Json::as_bool) == Some(true),
                format!("{label}: physics_check {} {detail_s}", text(r, "check").unwrap_or("?")),
            );
        }
    }

    let end = save_frame(m, out, &format!("{label}_joints_end"), joint_view(&["joints"]))?;
    let jo = at(&end, "overlays.joints").cloned().unwrap_or_else(empty_obj);
    let drawn = jo.get("drawn").and_then(Json::as_u64).unwrap_or(0);
    let holding = jo.get("holding").and_then(Json::as_u64).unwrap_or(0);
    let jo_info: Vec<(String, Json)> = jo
        .as_object()
        .map(|p| p.iter().filter(|(k, _)| k != "legend").cloned().collect())
        .unwrap_or_default();
    t.check(
        drawn == 12 && holding >= 11,
        format!("{label}: the joints overlay drew {drawn} joints ({})", Json::Obj(jo_info)),
    );

    let explain = m.json("physics_explain", Json::obj([("path", Json::from("/door"))]))?;
    let exp_joints = explain.get("joints").and_then(Json::as_array).map_or(0, <[Json]>::len);
    t.check(exp_joints == 1, format!("{label}: physics_explain lists the door's joint"));

    let prismatic = made
        .iter()
        .find(|r| text(r, "joint.kind") == Some("prismatic"))
        .ok_or_else(|| format!("{label}: prismatic joint missing from made list"))?;
    let journal = prismatic.get("journal").cloned().unwrap_or(Json::Null);
    let (ue, ub) = m.call_json("world_undo", Json::obj([("ids", Json::arr([journal]))]))?;
    t.check(
        !ue,
        if !ue {
            format!("{label}: world_undo of the slider's joint")
        } else {
            format!("{label}: world_undo of the slider's joint: {ub}")
        },
    );
    m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(30.0))]))?;
    let after = m.json("physics_joints", Json::obj([("limit", Json::Num(64.0))]))?;
    let after_total = after.get("total").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        after_total == 11,
        format!("{label}: the slider's joint is gone after the undo ({after_total} joints)"),
    );

    let hashes = m.json(
        "world_hash",
        Json::obj([("recent", Json::Num(1.0)), ("verify", Json::Bool(true))]),
    )?;
    t.check(
        at(&hashes, "verify.matches").and_then(Json::as_bool) == Some(true),
        format!("{label}: the journal replays the world exactly"),
    );
    Ok(RunHashes {
        world_hash: text(&hashes, "state_hash").unwrap_or("").to_owned(),
        physics_hash: text(&hashes, "physics.state_hash").unwrap_or("").to_owned(),
    })
}

fn capture_filmstrip(
    m: &mut Mcp,
    out: &Path,
    name: &str,
    ticks: &[u64],
    overlays_at: &[u64],
) -> Result<Vec<Json>, String> {
    let mut frames = Vec::with_capacity(ticks.len());
    let mut done = 0u64;
    for &tk in ticks {
        if tk > done {
            m.json(
                "time_control",
                Json::obj([("action", Json::from("step")), ("ticks", Json::Num((tk - done) as f64))]),
            )?;
            done = tk;
        }
        let ov: &[&str] = if overlays_at.contains(&tk) {
            &["joints", "colliders"]
        } else {
            &[]
        };
        frames.push(save_frame(m, out, &format!("ragdoll_{name}_{tk:03}"), ragdoll_view(ov))?);
    }
    Ok(frames)
}

fn part_ragdolls(m: &mut Mcp, out: &Path, t: &mut Tally<'_>) -> Result<Json, String> {
    m.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    m.json(
        "world_batch",
        Json::obj([(
            "ops",
            Json::arr([solid("floor", [0.0, -0.5, 0.0], [40.0, 1.0, 40.0], "#3a3f47", None, None)]),
        )]),
    )?;
    m.call("model_build", Json::obj([("recipe", Json::from("recipes/shambler.json"))]))?;
    m.json(
        "world_spawn",
        Json::obj([
            ("name", Json::from("shambler")),
            ("position", num_arr(&[0.0, 0.0, 5.0])),
            ("shape", Json::from("model")),
            ("recipe", Json::from("recipes/shambler.json")),
            ("scale", num_arr(&[1.2, 1.2, 1.2])),
            (
                "anim",
                Json::obj([
                    ("graph", Json::from("creature")),
                    ("params", Json::obj([("act", Json::from("move")), ("speed", Json::Num(0.9))])),
                ]),
            ),
        ]),
    )?;
    m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(20.0))]))?;

    let fit = m.json(
        "ragdoll_set",
        Json::obj([("path", Json::from("/shambler")), ("fit", Json::from("hulls"))]),
    )?;
    let radii_len = at(&fit, "ragdoll.radii").and_then(Json::as_object).map_or(0, <[(String, Json)]>::len);
    let hulls = at(&fit, "ragdoll.hulls").and_then(Json::as_object).unwrap_or(&[]);
    let hulls_ok = hulls.len() >= 12
        && hulls.iter().all(|(_, pts)| {
            pts.as_array()
                .is_some_and(|a| (4..=16).contains(&a.len()))
        });
    t.check(radii_len >= 12, format!("ragdoll: fit measured {radii_len} radii from the mesh"));
    t.check(
        hulls_ok,
        format!("ragdoll: fit measured {} hulls of 4..16 points", hulls.len()),
    );

    let r = m.json(
        "ragdoll_set",
        Json::obj([
            ("path", Json::from("/shambler")),
            ("mode", Json::from("limp")),
            ("hit", Json::obj([("bone", Json::from("chest")), ("impulse", num_arr(&[0.0, 12.0, -80.0]))])),
        ]),
    )?;
    t.check(
        r.get("graph_param_ragdoll").and_then(Json::as_bool) == Some(true),
        format!("ragdoll: ragdoll_set sets the graph's ragdoll parameter ({:?})", r.get("graph_param_ragdoll")),
    );
    let limp = capture_filmstrip(m, out, "limp", LIMP_TICKS, &[9, 75])?;

    let mut listed = Vec::new();
    let mut cursor: Option<Json> = None;
    let mut pages = 0u64;
    let mut last_total = 0u64;
    while pages < 20 {
        let mut pairs = vec![("ragdolls", Json::Bool(true)), ("limit", Json::Num(4.0))];
        if let Some(c) = cursor.take() {
            pairs.push(("cursor", c));
        }
        let page = m.json("physics_joints", Json::obj(pairs))?;
        last_total = page.get("total").and_then(Json::as_u64).unwrap_or(0);
        if let Some(arr) = page.get("joints").and_then(Json::as_array) {
            listed.extend(arr.iter().cloned());
        }
        pages += 1;
        cursor = page.get("next_cursor").filter(|c| !matches!(c, Json::Null)).cloned();
        if cursor.is_none() {
            break;
        }
    }
    t.check(
        listed.len() as u64 == last_total && listed.len() >= 12,
        format!("ragdoll: its {} joints page through 4 at a time ({pages} pages)", listed.len()),
    );

    let own = m.json("physics_joints", Json::obj([("entity", Json::from("/shambler"))]))?;
    let own_total = own.get("total").and_then(Json::as_u64).unwrap_or(0);
    t.check(
        own_total as usize == listed.len(),
        format!("ragdoll: physics_joints entity=/shambler lists its ragdoll's joints ({own_total})"),
    );

    let info = m.json("ragdoll_info", Json::obj([("path", Json::from("/shambler"))]))?;
    write_json(&out.join("ragdoll_limp_info.json"), &info)?;
    let parts = info.get("parts").and_then(Json::as_array).unwrap_or(&[]);
    let joints = info.get("joints").and_then(Json::as_array).unwrap_or(&[]);
    t.check(
        info.get("active").and_then(Json::as_bool) == Some(true) && parts.len() >= 12,
        format!("ragdoll: {} parts, {} joints", parts.len(), joints.len()),
    );
    let worst = if joints.is_empty() {
        1.0
    } else {
        joints
            .iter()
            .map(|j| j.get("linear_error_m").and_then(Json::as_f64).unwrap_or(0.0))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    t.check(worst < 0.03, format!("ragdoll: its joints hold ({worst} m worst gap)"));
    let past = if joints.is_empty() {
        99.0
    } else {
        joints
            .iter()
            .map(|j| j.get("past_limit_deg").and_then(Json::as_f64).unwrap_or(0.0))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    t.check(past < 4.0, format!("ragdoll: within its joint limits ({past} deg worst)"));
    let asleep = parts.iter().all(|p| {
        if p.get("sleeping").and_then(Json::as_bool) == Some(true) {
            return true;
        }
        let v2: f64 = p
            .get("velocity")
            .and_then(Json::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Json::as_f64)
                    .map(|v| v * v)
                    .sum()
            })
            .unwrap_or(0.0);
        v2.abs() < 0.04
    });
    t.check(asleep, "ragdoll: it came to rest");

    let ch = info.get("checks").cloned().unwrap_or_else(empty_obj);
    let ch_s: String = ch.to_string().chars().take(600).collect();
    t.cx.say(format!("  ragdoll checks ({:?}): {ch_s}", ch.get("measured_by")));
    let ch_list = ch.get("checks").and_then(Json::as_array).unwrap_or(&[]);
    for name in ["ground_penetration", "floating", "pops"] {
        let c = ch_list.iter().find(|c| text(c, "check") == Some(name));
        t.check(
            c.is_some_and(|c| c.get("passed").and_then(Json::as_bool) == Some(true)),
            format!(
                "ragdoll: motion check {name} {:?}",
                c.map(|c| (c.get("value"), c.get("limit"), c.get("unit")))
            ),
        );
    }

    let on_screen = limp
        .last()
        .and_then(|f| f.get("subjects"))
        .and_then(Json::as_array)
        .and_then(|arr| arr.iter().find(|s| text(s, "path") == Some("/shambler")))
        .and_then(|s| s.get("on_screen"))
        .and_then(Json::as_bool)
        == Some(true);
    t.check(on_screen, "ragdoll: the shambler is on screen at the end");

    let pos0 = entity(m, "/shambler")?.get("position").cloned();
    m.json("ragdoll_set", Json::obj([("path", Json::from("/shambler")), ("mode", Json::from("off"))]))?;
    capture_filmstrip(m, out, "getup", GETUP_TICKS, &[])?;
    let pos1 = entity(m, "/shambler")?.get("position").cloned();
    t.check(pos0 != pos1, format!("ragdoll: off moved it under its pelvis ({pos0:?} -> {pos1:?})"));
    let gone = m.json("physics_joints", Json::obj([("ragdolls", Json::Bool(true))]))?;
    let gone_total = gone.get("total").and_then(Json::as_u64).unwrap_or(0);
    t.check(gone_total == 0, format!("ragdoll: off removed its joints ({gone_total} left)"));

    m.json(
        "ragdoll_set",
        Json::obj([
            ("path", Json::from("/shambler")),
            ("mode", Json::from("powered")),
            ("strength", Json::Num(0.6)),
        ]),
    )?;
    m.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(15.0))]))?;
    m.json(
        "ragdoll_set",
        Json::obj([
            ("path", Json::from("/shambler")),
            ("hit", Json::obj([("bone", Json::from("forearm_l")), ("impulse", num_arr(&[0.0, 18.0, -18.0]))])),
        ]),
    )?;
    capture_filmstrip(m, out, "powered", POWERED_TICKS, &[3])?;
    let pinfo = m.json("ragdoll_info", Json::obj([("path", Json::from("/shambler"))]))?;
    write_json(&out.join("ragdoll_powered_info.json"), &pinfo)?;
    t.check(
        text(&pinfo, "mode") == Some("powered") && pinfo.get("active").and_then(Json::as_bool) == Some(true),
        "ragdoll: powered and active",
    );

    let (e_nm, b_nm) = m.call_json(
        "ragdoll_set",
        Json::obj([("path", Json::from("/floor")), ("mode", Json::from("limp"))]),
    )?;
    t.check(e_nm && b_nm.to_string().contains("not_a_model"), "ragdoll: a non-model is refused with why");

    let (e_ub, b_ub) = m.call_json(
        "ragdoll_set",
        Json::obj([
            ("path", Json::from("/shambler")),
            ("hit", Json::obj([("bone", Json::from("tail")), ("impulse", num_arr(&[0.0, 1.0, 0.0]))])),
        ]),
    )?;
    t.check(
        e_ub && b_ub.to_string().contains("unknown_bone"),
        "ragdoll: an unknown bone is refused, listing the bones",
    );

    Ok(Json::obj([
        ("limp_checks", ch),
        ("parts", Json::Num(parts.len() as f64)),
    ]))
}

fn claims_probes(eng: &ProcEngine, t: &mut Tally<'_>) -> Result<(), String> {
    let mut alice = eng.mcp("alice")?;
    let mut mal = eng.mcp("mallory")?;
    alice.hello("alice", "builder", None)?;
    mal.hello("mallory", "builder", None)?;
    alice.json("time_control", Json::obj([("action", Json::from("pause"))]))?;
    alice.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("cfloor")),
            ("position", num_arr(&[0.0, -0.5, 30.0])),
            ("scale", num_arr(&[40.0, 1.0, 40.0])),
            ("collider", Json::obj([("shape", Json::from("box"))])),
        ]),
    )?;
    let a = alice.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("abox")),
            ("position", num_arr(&[0.0, 0.5, 30.0])),
            ("collider", Json::obj([("shape", Json::from("box"))])),
            ("body", Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(5.0))])),
        ]),
    )?;
    let r = alice.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("cube")),
            ("name", Json::from("rbox")),
            ("position", num_arr(&[5.0, 0.5, 35.0])),
            ("collider", Json::obj([("shape", Json::from("box"))])),
            ("body", Json::obj([("kind", Json::from("dynamic")), ("mass", Json::Num(5.0))])),
        ]),
    )?;
    let aid = a.get("id").cloned().unwrap_or(Json::Null);
    let rid = r.get("id").cloned().unwrap_or(Json::Null);
    alice.json("claim_take", Json::obj([("path", Json::from("/abox")), ("lease_s", Json::Num(600.0))]))?;
    alice.json(
        "claim_take",
        Json::obj([
            (
                "region",
                Json::obj([
                    ("min", num_arr(&[3.0, -1.0, 33.0])),
                    ("max", num_arr(&[7.0, 4.0, 37.0])),
                ]),
            ),
            ("lease_s", Json::Num(600.0)),
        ]),
    )?;

    let (e1, o1) = mal.call_json(
        "physics_joint",
        Json::obj([
            ("kind", Json::from("fixed")),
            ("b", aid.clone()),
            ("anchor", num_arr(&[0.0, 6.0, 30.0])),
        ]),
    )?;
    t.check(e1 && o1.to_string().contains("claimed"), "claims: physics_joint on a path-claimed body is refused");

    mal.json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("name", Json::from("mg")),
            ("position", num_arr(&[20.0, 0.0, 20.0])),
        ]),
    )?;
    let (e2, o2) = mal.call_json(
        "physics_joint",
        Json::obj([
            ("kind", Json::from("distance")),
            ("b", rid),
            ("anchor", num_arr(&[5.0, 8.0, 35.0])),
            ("anchor_b", num_arr(&[5.0, 0.5, 35.0])),
            ("length", num_arr(&[0.0, 0.5])),
            ("parent", Json::from("/mg")),
        ]),
    )?;
    t.check(e2 && o2.to_string().contains("claimed"), "claims: physics_joint on a region-claimed body is refused");

    let props_joint = Json::obj([(
        "joint",
        Json::obj([
            ("kind", Json::from("distance")),
            ("a", Json::Null),
            ("b", aid),
            ("anchor_a", num_arr(&[0.0, 8.0, 0.0])),
            ("anchor_b", num_arr(&[0.0, 0.0, 0.0])),
            ("length", num_arr(&[0.0, 0.5])),
        ]),
    )]);
    let (e3, o3) = mal.call_json(
        "world_spawn",
        Json::obj([
            ("shape", Json::from("group")),
            ("name", Json::from("mj")),
            ("position", num_arr(&[20.0, 0.0, 20.0])),
            ("props", props_joint.clone()),
        ]),
    )?;
    t.check(
        e3 && o3.to_string().contains("reserved"),
        "claims: props.joint through world_spawn is reserved for physics_joint",
    );

    let (e4, o4) = mal.call_json(
        "world_set",
        Json::obj([("path", Json::from("/mg")), ("props", props_joint)]),
    )?;
    t.check(
        e4 && o4.to_string().contains("reserved"),
        "claims: props.joint through world_set is reserved",
    );

    mal.json("time_control", Json::obj([("action", Json::from("step")), ("ticks", Json::Num(60.0))]))?;
    for path in ["/abox", "/rbox"] {
        let y = at(&entity(&mut alice, path)?, "position.1")
            .and_then(Json::as_f64)
            .unwrap_or(99.0);
        t.check((y - 0.5).abs() < 0.05, format!("claims: alice's {path} stayed put (y {y})"));
    }
    let joints = mal.json("physics_joints", empty_obj())?;
    let jtotal = joints.get("total").and_then(Json::as_u64).unwrap_or(0);
    t.check(jtotal == 0, format!("claims: no joint got in ({jtotal})"));
    alice.close();
    mal.close();
    Ok(())
}

pub fn joints_check(cx: &mut Cx) -> Result<String, String> {
    let exe = exe_path("specula", false);
    if !exe.is_file() {
        return Err(format!("{} not found (cargo build -p specula)", exe.display()));
    }
    let out = cx.out.clone();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let caps_dir = out.join("captures");
    remove_tree(&caps_dir)?;
    let caps_s = caps_dir.to_string_lossy().into_owned();
    let assets_s = root().join("games/sepulcra/assets").to_string_lossy().into_owned();
    let port = cx.port;

    let mut t = Tally::new(cx);
    let mut runs = Vec::with_capacity(2);
    for i in 0..2 {
        let worlds_s = out.join(format!("worlds{i}")).to_string_lossy().into_owned();
        let args = [
            "--adapter",
            ADAPTER,
            "--captures",
            &caps_s,
            "--worlds",
            &worlds_s,
            "--assets",
            &assets_s,
            "--size",
            "1280x720",
            "--headless",
        ];
        let mut eng = ProcEngine::start(&exe, port, &out.join(format!("engine{i}.log")), &args, &out)?;
        let r = (|| -> Result<RunHashes, String> {
            let mut m = eng.mcp("joints-check")?;
            let h = run_joints(&mut m, &out, &mut t, &format!("run{i}"));
            m.close();
            h
        })();
        let (_, log) = eng.stop()?;
        let errs = ProcEngine::validation_errors(&log);
        t.check(
            matches!(errs, Some(0) | None),
            format!("run{i}: clean shutdown ({errs:?} validation errors)"),
        );
        runs.push(r?);
    }
    t.check(
        !runs[0].world_hash.is_empty() && runs[0] == runs[1],
        format!("two runs end in the same world and physics hashes ({:?})", runs[0]),
    );

    let rag_worlds_s = out.join("worlds-ragdoll").to_string_lossy().into_owned();
    let rag_args = [
        "--adapter",
        ADAPTER,
        "--captures",
        &caps_s,
        "--worlds",
        &rag_worlds_s,
        "--assets",
        &assets_s,
        "--size",
        "1280x720",
        "--headless",
    ];
    let rag;
    let rag_errs;
    {
        let mut eng = ProcEngine::start(&exe, port + 1, &out.join("engine-ragdoll.log"), &rag_args, &out)?;
        let rr = (|| -> Result<Json, String> {
            let mut m = eng.mcp("ragdoll-check")?;
            let out_r = part_ragdolls(&mut m, &out, &mut t)?;
            m.close();
            claims_probes(&eng, &mut t)?;
            Ok(out_r)
        })();
        let (_, log) = eng.stop()?;
        rag_errs = ProcEngine::validation_errors(&log);
        rag = rr?;
    }
    t.check(matches!(rag_errs, Some(0) | None), "ragdoll: clean shutdown");

    let summary = Json::obj([
        ("runs", Json::arr(runs.iter().map(RunHashes::to_json))),
        ("ragdoll", rag),
        ("failures", Json::arr(t.fails.iter().map(|s| Json::from(s.as_str())))),
    ]);
    write_json(&out.join("summary.json"), &summary)?;
    t.finish("joints_check: joints, ragdolls, determinism and claim probes verified".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_ops_and_joint_specs_match_script_counts() {
        let ops = scene_ops();
        // floor, post, door, beam, chain + 8 links + ball, crate, weld_a, weld_b = 17
        assert_eq!(ops.len(), 17);
        assert_eq!(text(&ops[0], "name"), Some("floor"));
        assert_eq!(text(&ops[16], "name"), Some("weld_b"));

        let specs = joint_specs();
        // 1 hinge + 8 ball + 1 distance + 1 prismatic + 1 fixed = 12
        assert_eq!(specs.len(), 12);
        assert_eq!(text(&specs[0], "kind"), Some("hinge"));
        assert_eq!(text(&specs[1], "b"), Some("/chain/l0"));
        assert_eq!(text(&specs[8], "b"), Some("/chain/l7"));
        assert_eq!(text(&specs[9], "kind"), Some("distance"));
        assert_eq!(text(&specs[10], "kind"), Some("prismatic"));
        assert_eq!(text(&specs[11], "kind"), Some("fixed"));
    }

    #[test]
    fn filmstrip_schedules_and_find_joint_match_script() {
        assert_eq!(LIMP_TICKS.len(), 10);
        assert_eq!(GETUP_TICKS.len(), 5);
        assert_eq!(POWERED_TICKS.len(), 6);

        let listing = Json::obj([(
            "joints",
            Json::arr([
                Json::obj([("b", Json::obj([("path", Json::from("/door"))])), ("angle_deg", Json::Num(99.5))]),
                Json::obj([("b", Json::obj([("path", Json::from("/ball"))])), ("length_m", Json::Num(3.0))]),
            ]),
        )]);
        assert_eq!(
            find_joint(&listing, "/door").and_then(|j| j.get("angle_deg")).and_then(Json::as_f64),
            Some(99.5)
        );
        assert!(find_joint(&listing, "/missing").is_none());
    }

    #[test]
    fn run_hashes_equality_requires_both_hashes() {
        let a = RunHashes {
            world_hash: "w1".to_owned(),
            physics_hash: "p1".to_owned(),
        };
        let b = a.clone();
        let c = RunHashes {
            world_hash: "w1".to_owned(),
            physics_hash: "p2".to_owned(),
        };
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(text(&a.to_json(), "physics_hash"), Some("p1"));
    }
}
