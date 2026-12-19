//! Historical M4 exit replay and review helper (`examen m4-exit`).
//!
//! Ported from `scripts/m4_exit.py`. Keeps the 33 map-1 graveyard props, their 3 sibling groups,
//! the 3 look-decision galleries, and the `--review` / `--after-approval` entry points in pure
//! Rust so the Python script can be retired while preserving the historical record and replay tool.
//!
//! ```text
//! cargo run -p specula-examen -- m4-exit --list
//! cargo run -p specula-examen -- m4-exit --review [--out DIR] [--exe PATH] [--port 7871]
//! cargo run -p specula-examen -- m4-exit --after-approval [--out DIR] [--exe PATH] [--port 7871]
//! ```

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use specula_core::Json;

use crate::cli::Args;
use crate::native::mcp::{exe_path, ProcEngine};
use crate::run::{absolute_path, root, target_dir};

pub const WORLD: &str = "m4_exit";
pub const PROPS_ROOT: &str = "/props/graveyard";
pub const DRAFTS_REL: &str = "evals/m4_exit_drafts";

/// The 33 map-1 graveyard props: `(name, x, z, yaw_deg)`.
pub const PROPS: &[(&str, f64, f64, f64)] = &[
    // The old north cemetery.
    ("mausoleum_domed", -0.5, -17.0, 0.0),
    ("statue_angel", -3.6, -15.0, 15.0),
    ("statue_mourner", 3.0, -15.0, -20.0),
    ("grave_obelisk", -4.4, -18.6, 0.0),
    ("lantern_dead", 4.0, -18.6, 0.0),
    ("chest_tomb", -7.4, -16.4, 90.0),
    ("column_broken", 7.2, -16.4, 30.0),
    ("gate_iron", -7.4, -19.2, 0.0),
    ("crypt_door", 8.2, -19.3, 0.0),
    ("pediment_fallen", 6.6, -14.8, -10.0),
    // The gravedigger's west corner.
    ("candle_shrine", -15.0, -9.0, 60.0),
    ("grave_bell", -12.0, -5.0, 90.0),
    ("grave_mound", -12.0, -9.0, 0.0),
    ("gravedigger_tools", -9.4, -10.2, 20.0),
    ("wheelbarrow", -15.0, -5.6, 35.0),
    ("coffin_open", -17.4, -2.6, 0.0),
    ("coffin_closed", -14.6, -1.4, 80.0),
    ("lantern_post", -10.0, -2.6, 0.0),
    ("rune_obelisk", -18.0, -10.2, 20.0),
    // The east memorial garden.
    ("brazier_tripod", 10.6, -8.0, 0.0),
    ("stone_bench", 16.0, -8.0, 180.0),
    ("urn_funeral", 12.6, -4.0, 0.0),
    ("urn_toppled", 17.0, -4.4, 40.0),
    ("candle_cluster", 14.6, -1.0, -15.0),
    ("wreath_stand", 11.0, 0.6, -30.0),
    ("headstone_skull", 18.0, 0.2, -10.0),
    ("grave_cross_iron", 16.0, 2.6, 5.0),
    // The south graves.
    ("headstone_broken", -6.0, 10.0, 10.0),
    ("grave_marker_wood", -4.0, 12.4, -5.0),
    ("bone_pile", -16.0, 10.0, 30.0),
    ("ribcage_buried", -14.0, 12.6, 90.0),
    ("fence_iron_corner", 2.0, 10.0, 0.0),
    ("fence_iron_broken", 6.6, 10.2, 0.0),
];

pub const GROUPS: &[(&str, &[&str])] = &[
    (
        "monuments",
        &[
            "mausoleum_domed", "statue_angel", "statue_mourner", "lantern_dead", "grave_obelisk",
            "column_broken", "rune_obelisk", "crypt_door", "candle_shrine", "lantern_post", "gate_iron",
        ],
    ),
    (
        "grave_markers",
        &[
            "grave_cross_iron", "grave_marker_wood", "headstone_broken", "headstone_skull",
            "urn_funeral", "wreath_stand", "candle_cluster", "fence_iron_corner",
            "fence_iron_broken", "grave_bell", "brazier_tripod",
        ],
    ),
    (
        "low_pieces",
        &[
            "chest_tomb", "coffin_closed", "coffin_open", "grave_mound", "bone_pile",
            "ribcage_buried", "urn_toppled", "gravedigger_tools", "wheelbarrow",
            "pediment_fallen", "stone_bench",
        ],
    ),
];

pub const GALLERIES: &[(&str, &str, &str, f64)] = &[
    ("m4_brazier_tripod", "brazier_tripod", "lit", 1.0),
    ("m4_rune_obelisk", "rune_obelisk", "runes", 0.0),
    ("m4_statue_angel", "statue_angel", "wings", 0.85),
];

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
        let e = entry.map_err(|err| err.to_string())?;
        let p = e.path();
        let target = dst.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &target)?;
        } else {
            std::fs::copy(&p, &target).map_err(|err| format!("{}: {err}", target.display()))?;
        }
    }
    Ok(())
}

fn cmd_review(out: &Path, exe: &Path, port: u64, adapter: &str, size: &str, seed: u64) -> Result<i32, String> {
    let sub_path = out.join("submission.json");
    let sub = Json::parse(&std::fs::read_to_string(&sub_path).map_err(|e| format!("{}: {e}", sub_path.display()))?)
        .map_err(|e| format!("{}: {e:?}", sub_path.display()))?;
    let sid = sub.get("id").and_then(Json::as_u64).ok_or_else(|| "submission.json missing id".to_owned())?;
    let assets_s = out.join("assets").to_string_lossy().into_owned();
    let cap_s = out.join("captures").to_string_lossy().into_owned();
    let wld_s = out.join("worlds").to_string_lossy().into_owned();
    let sav_s = out.join("saves").to_string_lossy().into_owned();
    let trc_s = out.join("trace").to_string_lossy().into_owned();
    let seed_s = seed.to_string();
    let eng_args = [
        "--adapter", adapter, "--size", size, "--assets", &assets_s, "--captures", &cap_s,
        "--worlds", &wld_s, "--world", WORLD, "--saves", &sav_s, "--trace", &trc_s,
        "--lead", "director", "--reviewer", "artdir", "--reviewer", "debugger",
        "--", "--seed", &seed_s, "--mute", "--title", "off",
    ];
    let eng = ProcEngine::start(exe, port, &out.join("engine_review.log"), &eng_args, out)?;
    let mut director = eng.mcp("m4exit-director")?;
    let tok = out.join("tokens/director.token");
    director.hello("director", "director", Some(&tok))?;
    let item = director.json("review_list", Json::obj([("id", Json::Num(sid as f64))]))?;
    let status = item.get("status").and_then(Json::as_str).unwrap_or("unknown");
    println!("submission #{sid}: {status}");
    if status == "pending" {
        let _ = director.call_json("review_screen", Json::obj([("action", Json::from("show")), ("id", Json::Num(sid as f64))]))?;
        println!("waiting for owner decision at the window (Ctrl+C to stop)...");
        loop {
            let cur = director.json("review_list", Json::obj([("id", Json::Num(sid as f64))]))?;
            let st = cur.get("status").and_then(Json::as_str).unwrap_or("pending");
            if st != "pending" {
                println!("decided: {st}");
                let _ = director.call("world_save", Json::obj([] as [(&str, Json); 0]));
                break;
            }
            thread::sleep(Duration::from_secs(2));
        }
    }
    director.close();
    drop(eng);
    Ok(0)
}

fn cmd_after_approval(out: &Path, exe: &Path, port: u64, adapter: &str, seed: u64, headless: bool) -> Result<i32, String> {
    let sub_path = out.join("submission.json");
    let sub = Json::parse(&std::fs::read_to_string(&sub_path).map_err(|e| format!("{}: {e}", sub_path.display()))?)
        .map_err(|e| format!("{}: {e:?}", sub_path.display()))?;
    let sid = sub.get("id").and_then(Json::as_u64).ok_or_else(|| "submission.json missing id".to_owned())?;
    let play = out.join("play");
    let _ = std::fs::remove_dir_all(&play);
    copy_dir(&out.join("worlds").join(WORLD), &play.join("worlds").join(WORLD))?;
    let ast_s = out.join("assets").to_string_lossy().into_owned();
    let cap_s = play.join("captures").to_string_lossy().into_owned();
    let wld_s = play.join("worlds").to_string_lossy().into_owned();
    let sav_s = play.join("saves").to_string_lossy().into_owned();
    let trc_s = play.join("trace").to_string_lossy().into_owned();
    let perf_s = root().join("perf.example.toml").to_string_lossy().into_owned();
    let seed_s = seed.to_string();
    let mut eng_args = vec![
        "--adapter", adapter, "--size", "1280x720", "--perf", &perf_s,
        "--assets", &ast_s, "--captures", &cap_s, "--worlds", &wld_s, "--world", WORLD,
        "--saves", &sav_s, "--trace", &trc_s, "--lead", "director",
    ];
    if headless {
        eng_args.push("--headless");
    }
    eng_args.extend(["--", "--seed", &seed_s, "--mute", "--rules", "lex", "--title", "off"]);
    let eng = ProcEngine::start(exe, port, &play.join("engine.log"), &eng_args, &play)?;
    let mut mcp = eng.mcp("m4-exit-play")?;
    mcp.hello("director", "director", None)?;
    let item = mcp.json("review_list", Json::obj([("id", Json::Num(sid as f64)), ("response_format", Json::from("detailed"))]))?;
    let status = item.get("status").and_then(Json::as_str).unwrap_or("unknown");
    let q = mcp.json(
        "world_query",
        Json::obj([
            ("path_prefix", Json::from(PROPS_ROOT)),
            ("fields", Json::arr([Json::from("path")])),
            ("limit", Json::Num(100.0)),
        ]),
    )?;
    let promoted = q
        .get("items")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter(|e| e.get("path").and_then(Json::as_str).is_some_and(|p| p.starts_with(&format!("{PROPS_ROOT}/")))).count())
        .unwrap_or(0);
    println!("submission #{sid}: status={status}, promoted={promoted}/{}", PROPS.len());
    let ok = status == "approved" && promoted == PROPS.len();
    mcp.close();
    drop(eng);
    Ok(i32::from(!ok))
}

#[cfg(test)]
fn draft_path(name: &str) -> PathBuf {
    root().join(DRAFTS_REL).join(format!("{name}.v1.json"))
}

pub fn main(mut args: Args) -> i32 {
    let parsed = (|| -> Result<_, String> {
        let list = args.flag("--list");
        let review = args.flag("--review");
        let after = args.flag("--after-approval");
        let headless = args.flag("--headless");
        let port = args.number("--port", 7871)?;
        let seed = args.number("--seed", 7)?;
        let adapter = args.value("--adapter")?.unwrap_or_else(|| "integrated".to_owned());
        let size = args.value("--size")?.unwrap_or_else(|| "1600x900".to_owned());
        let raw_out = args.value("--out")?.map(PathBuf::from).unwrap_or_else(|| target_dir().join("m4-exit"));
        let out = absolute_path(&raw_out);
        let exe = args.value("--exe")?.map(PathBuf::from).unwrap_or_else(|| exe_path("sepulcra", true));
        args.done()?;
        Ok((list, review, after, headless, port, seed, adapter, size, out, exe))
    })();
    let (list, review, after, headless, port, seed, adapter, size, out, exe) = match parsed {
        Ok(p) => p,
        Err(e) => {
            println!("{e}");
            return 2;
        }
    };
    if list {
        println!("{} props, {} groups, {} galleries (drafts in {DRAFTS_REL})", PROPS.len(), GROUPS.len(), GALLERIES.len());
        for (name, x, z, yaw) in PROPS {
            println!("  {name:20} at ({x:>6.1}, {z:>6.1}) yaw {yaw:>5.0}");
        }
        return 0;
    }
    let res = if after {
        cmd_after_approval(&out, &exe, port, &adapter, seed, headless)
    } else if review {
        cmd_review(&out, &exe, port, &adapter, &size, seed)
    } else {
        println!(
            "m4_exit phase 1 is a historical milestone proof (map 1 has shipped all {} graveyard props since M5).\n\
             Use --list to inspect the canonical prop set, --review to reopen an archived submission window,\n\
             or --after-approval to verify a promoted world.",
            PROPS.len()
        );
        Ok(0)
    };
    match res {
        Ok(code) => code,
        Err(e) => {
            println!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_33_props_and_groups_are_complete() {
        assert_eq!(PROPS.len(), 33);
        let grouped: usize = GROUPS.iter().map(|(_, ns)| ns.len()).sum();
        assert_eq!(grouped, 33);
        assert_eq!(GALLERIES.len(), 3);
        assert!(draft_path("rune_obelisk").is_file(), "expected {}", draft_path("rune_obelisk").display());
    }
}
