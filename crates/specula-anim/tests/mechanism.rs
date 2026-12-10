//! The `mechanism` generator: wheels roll by the distance travelled (the `rolling` check holds
//! their contact points still against the ground), steering meets at one centre by Ackermann's
//! geometry, and what cannot be one clip is refused.

use specula_anim::checks::{check_clip, check_rolling, MotionRules, ROLLING_CM_S, ROLLING_RATIO};
use specula_anim::math::euler_of;
use specula_anim::{AnimErrorCode, AnimSet, Skeleton};
use specula_model::{Bone, Rig};

/// A cart: front wheels on knuckles (steered), rear wheels on the root; radius 0.3 m, track
/// 1.2 m, wheelbase 2 m (front axle at z = +1).
fn rig() -> Rig {
    let b = |name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]| Bone { name: name.into(), parent, head, tail };
    Rig {
        bones: vec![
            b("root", None, [0.0; 3], [0.0, 0.1, 0.0]),
            b("knuckle_1l", Some(0), [0.6, 0.3, 1.0], [0.7, 0.3, 1.0]),
            b("wheel_1l", Some(1), [0.6, 0.3, 1.0], [0.7, 0.3, 1.0]),
            b("knuckle_1r", Some(0), [-0.6, 0.3, 1.0], [-0.7, 0.3, 1.0]),
            b("wheel_1r", Some(3), [-0.6, 0.3, 1.0], [-0.7, 0.3, 1.0]),
            b("wheel_2l", Some(0), [0.6, 0.3, -1.0], [0.7, 0.3, -1.0]),
            b("wheel_2r", Some(0), [-0.6, 0.3, -1.0], [-0.7, 0.3, -1.0]),
        ],
    }
}

const WHEELS: &str = r#"[{"bone": "wheel_1l", "radius": 0.3}, {"bone": "wheel_1r", "radius": 0.3}, {"bone": "wheel_2l", "radius": 0.3}, {"bone": "wheel_2r", "radius": 0.3}]"#;

fn set_with(clips: &str) -> Result<AnimSet, specula_anim::AnimError> {
    AnimSet::load(&format!(r#"{{ "anims": 1, "clips": [{clips}] }}"#), Skeleton::from_rig(&rig()).unwrap())
}

#[test]
fn wheels_roll_without_slipping_and_loop() {
    let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 1.1, "wheels": {WHEELS} }}"#)).unwrap();
    let id = set.id("roll").unwrap();
    let clip = set.clip(id);
    // One turn of a 0.3 m wheel a loop, by default.
    assert!((clip.distance - std::f32::consts::TAU * 0.3).abs() < 1e-5, "{}", clip.distance);
    let rules = MotionRules::default();
    let r = check_rolling(&set, "cart", id, &rules);
    let c = &r.checks[0];
    assert!(c.passed && c.value < ROLLING_CM_S, "{c:?}");
    // The ground speed is the clip's own (the wheels' rims move at it, their contact points not).
    assert!(c.detail.iter().any(|(k, v)| *k == "ground_speed_cm_s" && (*v - 100.0 * clip.speed()).abs() < 1e-3), "{c:?}");
    // The generator keys a 1.1 s clip 48 times: one turn, 48 keys a turn.
    assert!(c.detail.iter().any(|(k, v)| *k == "keys_per_turn_least" && (*v - 48.0).abs() < 0.01), "{c:?}");
    let all = check_clip(&set, "cart", id, &rules, None);
    for name in ["ground_penetration", "root_drift", "loop_seam"] {
        let x = all.checks.iter().find(|c| c.check == name).unwrap_or_else(|| panic!("{name} ran: {all:?}"));
        assert!(x.passed, "{x:?}");
    }
    // Two turns a loop, given as a distance.
    let two = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 2.0, "distance": {}, "wheels": {WHEELS} }}"#, 2.0 * std::f32::consts::TAU * 0.3)).unwrap();
    assert!(check_rolling(&two, "cart", two.id("roll").unwrap(), &rules).checks[0].passed);
}

/// A seeded fault: wheels said to be twice their size turn half as fast as the clip travels, so
/// their contact points slide, and `rolling` says so.
#[test]
fn a_wheel_that_turns_too_slowly_slides_and_is_caught() {
    let wrong = WHEELS.replace("0.3", "0.6");
    let set = set_with(&format!(r#"{{ "name": "skid", "kind": "mechanism", "duration": 1.0, "wheels": {wrong} }}"#)).unwrap();
    let id = set.id("skid").unwrap();
    let c = check_rolling(&set, "cart", id, &MotionRules::default()).checks[0].clone();
    // The clip travels 2π·0.6 m in 1 s; a 0.3 m wheel turned for 0.6 m slides at half of it.
    let want = 100.0 * 0.5 * std::f32::consts::TAU * 0.6;
    assert!(!c.passed && (c.value - want).abs() < 0.02 * want, "{c:?} against {want}");
}

/// The limit is 1 cm/s: a wheel declared 5 mm larger than it is (0.305 m on a 0.3 m wheel) slides
/// at about 2.9 cm/s, which a limit of a few cm/s would let through (review rev-machina/1,
/// finding 9: its seed S4, the limit raised to 10, passed every test).
#[test]
fn a_slide_of_three_centimetres_a_second_fails_the_limit() {
    let near = WHEELS.replace("0.3", "0.305");
    let set = set_with(&format!(r#"{{ "name": "slide", "kind": "mechanism", "duration": 1.1, "wheels": {near} }}"#)).unwrap();
    let id = set.id("slide").unwrap();
    let c = check_rolling(&set, "cart", id, &MotionRules::default()).checks[0].clone();
    // The clip travels 2π·0.305 m in 1.1 s; the rim of a 0.3 m wheel turned for it moves 0.3/0.305
    // of that, so the contact point slides at v·0.005/0.305.
    let want = 100.0 * std::f32::consts::TAU * 0.305 / 1.1 * (0.005 / 0.305);
    assert!((c.value - want).abs() < 0.05 * want, "{c:?} against {want}");
    // At 1.74 m/s the ratio's limit (0.002 of the hub's speed, 0.35 cm/s) is under the floor: the
    // limit is the floor, and the detail says so, with the hub's speed at the worst frame (the
    // clip's travel, in place) and the clip's ground speed.
    let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
    // (The limit is raised by what the pose's single precision cannot tell, under 0.0125 cm/s
    // for hubs within a metre of the origin.)
    assert!(!c.passed && (c.limit - detail("precision_cm_s").unwrap() - 1.0).abs() < 1e-6 && detail("precision_cm_s").unwrap() < 0.02, "{c:?}");
    let ground = 100.0 * std::f32::consts::TAU * 0.305 / 1.1;
    assert!((detail("ground_speed_cm_s").unwrap() - ground).abs() < 1e-2, "{c:?}");
    assert!((detail("hub_speed_cm_s").unwrap() - ground).abs() < 1e-2, "{c:?}");
    assert_eq!((detail("floor_cm_s"), detail("ratio"), detail("limit_by_ratio")), (Some(1.0), Some(ROLLING_RATIO), Some(0.0)), "{c:?}");
    assert!(["share", "share_limit_cm_s", "limit_by_share"].iter().all(|k| detail(k).is_none()), "{c:?}");
}

/// A slide of 1.5 cm/s at a walking pace (1.40 m/s on 0.3 m wheels) fails by the floor: the
/// ratio's limit there is 0.28 cm/s, under the floor's 1, so the limit is the floor and
/// `limit_by_ratio` says 0.
#[test]
fn a_slide_of_one_and_a_half_centimetres_a_second_at_walking_pace_fails_by_the_floor() {
    // One turn of a wheel declared 0.30326 m in 1.35 s (1.411 m/s); the 0.3 m wheel turned for it
    // slides at v·0.00326/0.30326, 1.52 cm/s.
    let near = WHEELS.replace("0.3", "0.30326");
    let set = set_with(&format!(r#"{{ "name": "walk", "kind": "mechanism", "duration": 1.35, "wheels": {near} }}"#)).unwrap();
    let c = check_rolling(&set, "cart", set.id("walk").unwrap(), &MotionRules::default()).checks[0].clone();
    let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap();
    let v = 100.0 * std::f32::consts::TAU * 0.30326 / 1.35;
    let want = v * (0.00326 / 0.30326);
    // (At its worst frame the keys' own reading, about 0.1 cm/s at 48 keys a turn, adds to it.)
    assert!(c.value > 0.95 * want && c.value < want + 0.3 && want > 1.45, "{c:?} against {want}");
    assert!((detail("hub_speed_cm_s") - v).abs() < 1e-2 && ROLLING_RATIO * v < 0.3, "{c:?}");
    assert!(!c.passed && (c.limit - detail("precision_cm_s") - ROLLING_CM_S).abs() < 1e-6 && detail("limit_by_ratio") == 0.0, "{c:?}");
}

/// A wheel that turns at rest (a spin on the spot: no travel, the hub still) fails by the floor:
/// its hub's speed is 0, so its limit is the floor, whatever the rim's speed.
#[test]
fn a_wheel_that_spins_on_the_spot_fails_by_the_floor() {
    // Five turns a second on 0.3 m wheels, keyed 48 times a turn: the rim, and the contact point,
    // at 9.4 m/s, whose 0.002 (1.9 cm/s) is over the floor: the limit is the floor because the
    // hub stands still, not because the rim is slow.
    let n = 240;
    let times: Vec<String> = (0..=n).map(|k| format!("{}", k as f32 / n as f32)).collect();
    let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", 1800.0 * k as f32 / n as f32)).collect();
    let tracks: Vec<String> = ["wheel_1l", "wheel_1r", "wheel_2l", "wheel_2r"].iter().map(|b| format!(r#"{{ "bone": "{b}", "channel": "rotation", "interp": "cubic", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","))).collect();
    let set = set_with(&format!(r#"{{ "name": "spin", "duration": 1.0, "loop": "once", "tracks": [{}] }}"#, tracks.join(","))).unwrap();
    let c = check_rolling(&set, "cart", set.id("spin").unwrap(), &MotionRules::default()).checks[0].clone();
    let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap();
    let rim = 100.0 * std::f32::consts::TAU * 0.3 * 5.0;
    assert!(ROLLING_RATIO * rim > 1.5 * ROLLING_CM_S);
    assert!((c.value - rim).abs() < 0.02 * rim, "{c:?} against {rim}");
    assert!(detail("hub_speed_cm_s") < 1e-3 && detail("ground_speed_cm_s") == 0.0, "{c:?}");
    assert!(!c.passed && (c.limit - detail("precision_cm_s") - ROLLING_CM_S).abs() < 1e-6 && detail("limit_by_ratio") == 0.0, "{c:?}");
}

/// Stop and go (review rev-machina/2, finding 2): the cart stands still for 0.8 s, then speeds up
/// evenly to `peak` m/s at 1.0 s, carried in its root and turned in its wheels (an exact roll),
/// keyed `hz` times a second with `interp` keys.
fn stop_and_go(peak: f64, hz: usize, interp: &str) -> specula_anim::checks::Check {
    let r = 0.3f64;
    let a = peak / 0.2;
    let x = |t: f64| if t <= 0.8 { 0.0 } else { 0.5 * a * (t - 0.8) * (t - 0.8) };
    let at = |k: usize| k as f64 / hz as f64;
    let times: Vec<String> = (0..=hz).map(|k| format!("{}", at(k))).collect();
    let turn: Vec<String> = (0..=hz).map(|k| format!("[{}, 0, 0]", (x(at(k)) / r).to_degrees())).collect();
    let mut tracks: Vec<String> = ["wheel_1l", "wheel_1r", "wheel_2l", "wheel_2r"].iter().map(|b| format!(r#"{{ "bone": "{b}", "channel": "rotation", "interp": "{interp}", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","))).collect();
    let root: Vec<String> = (0..=hz).map(|k| format!("[0, 0, {}]", x(at(k)))).collect();
    tracks.push(format!(r#"{{ "bone": "root", "channel": "translation", "interp": "{interp}", "times": [{}], "values": [{}] }}"#, times.join(","), root.join(",")));
    let set = set_with(&format!(r#"{{ "name": "go", "duration": 1.0, "loop": "once", "distance": {}, "tracks": [{}] }}"#, x(1.0), tracks.join(","))).unwrap();
    check_rolling(&set, "cart", set.id("go").unwrap(), &MotionRules::default()).checks[0].clone()
}

/// An exact stop-and-go roll passes: the limit follows the hub's speed at the frame, not the
/// clip's mean. Bursts to 16 and 24 m/s keyed by hand 340 and 510 times a second, linear (40 keys
/// a turn at the top, where nlerp's own slip between keys is about 0.001 of the speed): their
/// means (1.6 and 2.4 m/s, a ratio's 0.32 and 0.48 cm/s) leave the floor as the mean's limit,
/// which their reading at the top passes, while it is under the ratio of the hub's speed there.
/// (Since the wheel's turn is read from its rotation, review rev-machina/3, the bursts of the
/// round before, to 8 m/s keyed 120 a second and to 24 m/s cubic at 48 keys a turn, read 1.03 and
/// 0.59 cm/s, the second under the floor; the cubic bursts to 30 and 40 m/s at 48 keys a turn
/// that failed, the builder's doubt 2, read 0.52 against 6.03 and 0.06 against 8.08: the check's
/// own reading was what failed them.) Measured 2026-12-11: 2.16 against 4.01 and 1.96 against
/// 4.81.
#[test]
fn an_exact_stop_and_go_roll_passes() {
    for (peak, hz, interp) in [(20.0, 250, "linear"), (24.0, 300, "linear")] {
        let c = stop_and_go(peak, hz, interp);
        let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap();
        let mean = 100.0 * 0.1 * peak as f32;
        assert!((detail("ground_speed_cm_s") - mean).abs() < 1e-3, "{peak}: {c:?}");
        // Under the mean's limit it would fail.
        assert!(c.value > ROLLING_CM_S.max(ROLLING_RATIO * mean), "{peak}: {c:?}");
        assert!(c.passed, "{peak}: {c:?}");
        // Where it is worst, the limit is the ratio's, of the hub's speed there.
        let hub = detail("hub_speed_cm_s");
        assert!(detail("limit_by_ratio") == 1.0 && (c.limit - detail("precision_cm_s") - ROLLING_RATIO * hub).abs() < 1e-4 && hub > 0.9 * 100.0 * peak as f32 - 100.0, "{peak}: {c:?}");
    }
}

/// At speed the limit is the slip ratio's, `[motion] rolling_ratio` (0.002) of the hub's speed at
/// the frame (the lead's decision of 2026-12-11; a share of the clip's mean speed was removed by
/// review rev-machina/2, and the floor alone failed exact rolls of large fast wheels). At Froude
/// 20 on 0.3 m wheels (7.67 m/s, a limit of 1.53 cm/s), an exact roll keyed 48 times a turn reads
/// under half its limit, and a wheel declared 1.2 mm larger than it is slides at about 3 cm/s and
/// fails (under a ratio of 0.005, 3.8 cm/s, it would pass). `rolling_share` is no rule.
#[test]
fn a_slide_of_three_centimetres_a_second_fails_at_froude_20() {
    let rules = MotionRules::default();
    // One turn of 0.3 m in 0.246 s is Froude 20 (v² = 20 g r), keyed 49.2 times (200 a second).
    let exact = set_with(&format!(r#"{{ "name": "fast", "kind": "mechanism", "duration": 0.246, "rate": 200, "wheels": {WHEELS} }}"#)).unwrap();
    let c = check_rolling(&exact, "cart", exact.id("fast").unwrap(), &rules).checks[0].clone();
    let detail = |c: &specula_anim::checks::Check, k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap();
    let v = 100.0 * std::f32::consts::TAU * 0.3 / 0.246;
    assert!(c.passed && c.value < 0.5 * c.limit && (c.limit - detail(&c, "precision_cm_s") - ROLLING_RATIO * v).abs() < 1e-3 && detail(&c, "limit_by_ratio") == 1.0, "{c:?}");
    let near = WHEELS.replace("0.3", "0.3012");
    let set = set_with(&format!(r#"{{ "name": "slide", "kind": "mechanism", "duration": 0.246, "rate": 200, "wheels": {near} }}"#)).unwrap();
    let c = check_rolling(&set, "cart", set.id("slide").unwrap(), &rules).checks[0].clone();
    // The clip travels 2π·0.3012 m in 0.246 s (7.69 m/s); the rim of a 0.3 m wheel turned for it
    // moves 0.3/0.3012 of that, so the contact point slides at v·0.0012/0.3012; at its worst frame
    // the keys' own reading (under half a centimetre a second at this keying, as above) adds to it.
    let ground = 100.0 * std::f32::consts::TAU * 0.3012 / 0.246;
    let want = ground * (0.0012 / 0.3012);
    assert!((detail(&c, "ground_speed_cm_s") - ground).abs() < 1e-2 && c.value > 0.95 * want && c.value < want + 0.5, "{c:?} against {want}");
    assert!(want > 2.9 && 0.005 * ground > c.value, "a slide a ratio of 0.005 would let through: {} against {}", c.value, 0.005 * ground);
    // Its limit: the ratio of the hub's speed at the worst frame (the clip's travel, in place).
    assert!((detail(&c, "hub_speed_cm_s") - ground).abs() < 1e-2 && (c.limit - detail(&c, "precision_cm_s") - ROLLING_RATIO * ground).abs() < 1e-3, "{c:?}");
    assert!(!c.passed && detail(&c, "limit_by_ratio") == 1.0, "{c:?}");
    let r = check_clip(&set, "cart", set.id("slide").unwrap(), &rules, None);
    assert_eq!(r.failures().map(|c| c.check).collect::<Vec<_>>(), vec!["rolling"], "{r:?}");
    // The share is gone from the rules: an unknown key, and not in their JSON.
    let e = MotionRules::from_toml("[motion]\nrolling_share = 0.005\n", "t").unwrap_err();
    assert_eq!(e.code, specula_anim::AnimErrorCode::UnknownField, "{e}");
    assert!(!rules.to_json().to_string().contains("rolling_share"));
}

/// `[motion] rolling_ratio` is read from a style file (0.002 by default), is in the rules' JSON,
/// and is refused outside 0..1; the unknown-key message names it. A ratio of 0.005 from the file
/// lets the 3 cm/s slide of the test above pass, where the default fails it.
#[test]
fn rolling_ratio_is_read_from_a_style_file_and_refused_out_of_range() {
    assert_eq!(MotionRules::default().rolling_ratio, 0.002);
    let ratio = |r: &MotionRules| r.to_json().get("rolling_ratio").and_then(specula_core::Json::as_f64).map(|v| v as f32);
    assert_eq!(ratio(&MotionRules::default()), Some(0.002));
    let loose = MotionRules::from_toml("[motion]\nrolling_ratio = 0.005\n", "style.toml").unwrap();
    assert_eq!(loose.rolling_ratio, 0.005);
    assert_eq!(ratio(&loose), Some(0.005));
    let near = WHEELS.replace("0.3", "0.3012");
    let set = set_with(&format!(r#"{{ "name": "slide", "kind": "mechanism", "duration": 0.246, "rate": 200, "wheels": {near} }}"#)).unwrap();
    let id = set.id("slide").unwrap();
    assert!(!check_rolling(&set, "cart", id, &MotionRules::default()).checks[0].passed);
    let c = check_rolling(&set, "cart", id, &loose).checks[0].clone();
    assert!(c.passed && c.detail.iter().any(|(k, v)| *k == "ratio" && *v == 0.005), "{c:?}");
    for bad in ["1.5", "-0.001", "\"x\""] {
        let e = MotionRules::from_toml(&format!("[motion]\nrolling_ratio = {bad}\n"), "t").unwrap_err();
        assert!(e.path == "motion.rolling_ratio", "{bad}: {e}");
    }
    assert!(MotionRules::from_toml("[motion]\nrolling_ratio = 1\n", "t").is_ok() && MotionRules::from_toml("[motion]\nrolling_ratio = 0\n", "t").is_ok());
    let e = MotionRules::from_toml("[motion]\nrolling_rate = 0.1\n", "t").unwrap_err();
    assert!(e.message.contains("rolling_cm_s, rolling_ratio"), "{e}");
}

/// A wheel's rotation keyed by hand 12 times a turn (cubic between the keys, as the generator
/// keys), on a roll at Froude 20: `keys_per_turn_least` reads 12, and the roll fails `rolling` by
/// name, since between its keys the wheel's angle leaves the exact one (review rev-machina/2).
#[test]
fn a_roll_keyed_twelve_times_a_turn_fails_and_says_so() {
    let (r, d) = (0.3f32, 0.246f32);
    let n = 12;
    let times: Vec<String> = (0..=n).map(|k| format!("{}", d * k as f32 / n as f32)).collect();
    let values: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", 360.0 * k as f32 / n as f32)).collect();
    let tracks: Vec<String> = ["wheel_1l", "wheel_1r", "wheel_2l", "wheel_2r"].iter().map(|b| format!(r#"{{ "bone": "{b}", "channel": "rotation", "interp": "cubic", "times": [{}], "values": [{}] }}"#, times.join(","), values.join(","))).collect();
    let set = set_with(&format!(r#"{{ "name": "sparse", "duration": {d}, "loop": "once", "distance": {}, "tracks": [{}] }}"#, std::f32::consts::TAU * r, tracks.join(","))).unwrap();
    let id = set.id("sparse").unwrap();
    let r = check_clip(&set, "cart", id, &MotionRules::default(), None);
    let c = r.checks.iter().find(|c| c.check == "rolling").unwrap_or_else(|| panic!("rolling ran: {r:?}"));
    let k = c.detail.iter().find(|(n, _)| *n == "keys_per_turn_least").map(|(_, v)| *v);
    assert!(k.is_some_and(|k| (k - 12.0).abs() < 0.01), "{c:?}");
    assert_eq!(r.failures().map(|c| c.check).collect::<Vec<_>>(), vec!["rolling"], "{r:?}");
}

/// `ground_speed_cm_s` is the clip's `distance` over its duration, whether the clip carries the
/// travel in its root or travels in place (review rev-machina/2, finding 3: it read 0 for a clip
/// with root motion, and no test held it). A roll at 2 m/s on 0.3 m wheels, keyed 120 times a
/// second: both forms read 200 cm/s, about 113 keys a turn, and roll within the floor.
#[test]
fn the_ground_speed_is_the_distance_over_the_duration_with_root_motion_or_in_place() {
    let (dist, dur, n) = (2.0f32, 1.0f32, 120);
    let times: Vec<String> = (0..=n).map(|k| format!("{}", dur * k as f32 / n as f32)).collect();
    let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", (dist * k as f32 / n as f32 / 0.3).to_degrees())).collect();
    let mut tracks: Vec<String> = ["wheel_1l", "wheel_1r", "wheel_2l", "wheel_2r"].iter().map(|b| format!(r#"{{ "bone": "{b}", "channel": "rotation", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","))).collect();
    let in_place = format!(r#"{{ "name": "c", "duration": {dur}, "loop": "once", "distance": {dist}, "tracks": [{}] }}"#, tracks.join(","));
    let root: Vec<String> = (0..=n).map(|k| format!("[0, 0, {}]", dist * k as f32 / n as f32)).collect();
    tracks.push(format!(r#"{{ "bone": "root", "channel": "translation", "times": [{}], "values": [{}] }}"#, times.join(","), root.join(",")));
    let carried = format!(r#"{{ "name": "c", "duration": {dur}, "loop": "once", "distance": {dist}, "tracks": [{}] }}"#, tracks.join(","));
    for (form, clip) in [("in place", in_place), ("root motion", carried)] {
        let set = set_with(&clip).unwrap();
        let id = set.id("c").unwrap();
        let carries = set.clip(id).tracks.iter().any(|t| t.bone == "root" && t.channel == specula_anim::clip::Channel::Translation);
        assert_eq!(carries, form == "root motion", "{form}");
        let c = check_rolling(&set, "cart", id, &MotionRules::default()).checks[0].clone();
        let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap();
        assert!((detail("ground_speed_cm_s") - 200.0).abs() < 1e-3, "{form}: {c:?}");
        // The hub's speed at the worst frame: the root's, or the in-place clip's declared travel.
        assert!((detail("hub_speed_cm_s") - 200.0).abs() < 0.05, "{form}: {c:?}");
        let keys = n as f32 / (dist / (std::f32::consts::TAU * 0.3));
        assert!((detail("keys_per_turn_least") - keys).abs() < 0.01, "{form}: {c:?} against {keys}");
        assert!(c.passed, "{form}: {c:?}");
    }
}

/// `check_clip` carries `rolling`'s `skipped` lines (review rev-machina/2, finding 4: only
/// `check_rolling` was asked): a wheel scaled to nothing is named there.
#[test]
fn check_clip_names_a_wheel_rolling_could_not_follow() {
    let set = set_with(r#"{ "name": "flat", "duration": 1.0, "tracks": [ { "bone": "wheel_1l", "channel": "scale", "times": [0, 1], "values": [0, 0] } ] }"#).unwrap();
    let r = check_clip(&set, "cart", set.id("flat").unwrap(), &MotionRules::default(), None);
    assert!(r.checks.iter().any(|c| c.check == "rolling"), "{r:?}");
    assert!(r.skipped.iter().any(|s| s.starts_with("rolling: 'wheel_1l' not followed")), "{r:?}");
}

/// A wheel scaled to nothing cannot be followed (its matrix has no inverse): it is named in
/// `skipped` and not counted in `wheels_checked`, while the others are measured (review
/// rev-machina/1, finding 8: it was skipped silently and still counted).
#[test]
fn a_wheel_that_cannot_be_followed_is_named_and_not_counted() {
    let set = set_with(r#"{ "name": "flat", "duration": 1.0, "tracks": [ { "bone": "wheel_1l", "channel": "scale", "times": [0, 1], "values": [0, 0] } ] }"#).unwrap();
    let r = check_rolling(&set, "cart", set.id("flat").unwrap(), &MotionRules::default());
    let c = &r.checks[0];
    let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
    assert_eq!((detail("wheels"), detail("wheels_checked")), (Some(4.0), Some(3.0)), "{r:?}");
    assert!(r.skipped.iter().any(|s| s.starts_with("rolling: 'wheel_1l' not followed")), "{r:?}");
    assert!(c.passed, "the three others stand still: {c:?}");
}

/// `check_clip` runs `rolling` on a rig with wheels (review rev-machina/1, finding 2: no engine
/// path ran it), with its limit from `[motion] rolling_cm_s` (1 cm/s by default) and its
/// exemptions from `[motion.allow]`; a rig without wheels gets no `rolling` line at all.
#[test]
fn check_clip_runs_rolling_where_the_rig_has_wheels() {
    let rules = MotionRules::default();
    assert_eq!((rules.rolling_cm_s, ROLLING_CM_S), (1.0, 1.0), "the default limit");
    let roll = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 1.1, "wheels": {WHEELS} }}"#)).unwrap();
    let r = check_clip(&roll, "cart", roll.id("roll").unwrap(), &rules, None);
    let c = r.checks.iter().find(|c| c.check == "rolling").unwrap_or_else(|| panic!("rolling ran: {r:?}"));
    let precision = c.detail.iter().find(|(n, _)| *n == "precision_cm_s").map(|(_, v)| *v).unwrap();
    assert!(c.passed && (c.limit - precision - 1.0).abs() < 1e-6, "{c:?}");
    assert!(r.failures().next().is_none(), "{:?}", r.failures().collect::<Vec<_>>());
    // The skid of the test above fails the clip's checks, by name.
    let wrong = WHEELS.replace("0.3", "0.6");
    let skid = set_with(&format!(r#"{{ "name": "skid", "kind": "mechanism", "duration": 1.0, "wheels": {wrong} }}"#)).unwrap();
    let id = skid.id("skid").unwrap();
    let r = check_clip(&skid, "cart", id, &rules, None);
    assert_eq!(r.failures().map(|c| c.check).collect::<Vec<_>>(), vec!["rolling"], "{r:?}");
    // The limit and the exemptions come from style.toml.
    let loose = MotionRules::from_toml("[motion]\nrolling_cm_s = 200\n", "t").unwrap();
    assert!(check_clip(&skid, "cart", id, &loose, None).passed());
    let allowed = MotionRules::from_toml("[motion.allow]\n\"cart/skid\" = [\"rolling\"]\n", "t").unwrap();
    let r = check_clip(&skid, "cart", id, &allowed, None);
    assert!(r.passed() && r.checks.iter().any(|c| c.check == "rolling" && c.exempt), "{r:?}");
    assert!(MotionRules::from_toml("[motion]\nrolling_cm_s = -1\n", "t").is_err());
    // A rig without wheels (the same bones named hub_*): no rolling, run or skipped.
    let hubs = Rig { bones: rig().bones.into_iter().map(|mut b| { b.name = b.name.replace("wheel", "hub"); b }).collect() };
    let set = AnimSet::load(r#"{ "anims": 1, "clips": [{ "name": "spin", "duration": 1.0, "tracks": [ { "bone": "hub_1l", "channel": "rotation", "times": [0, 1], "values": [[0, 0, 0], [90, 0, 0]] } ] }] }"#, Skeleton::from_rig(&hubs).unwrap()).unwrap();
    let r = check_clip(&set, "cart", set.id("spin").unwrap(), &rules, None);
    assert!(!r.checks.iter().any(|c| c.check == "rolling") && !r.skipped.iter().any(|s| s.starts_with("rolling")), "{r:?}");
}

/// Steering lock to lock: at each lock the inner wheel turns more, and the two front wheels'
/// axles meet the rear axle's line at one point (`cot δo − cot δi = track / wheelbase`).
#[test]
fn steering_meets_at_one_centre_lock_to_lock() {
    let set = set_with(r#"{ "name": "steer", "kind": "mechanism", "duration": 4.0, "steer": { "deg": 30, "centre": -1.0, "reference": 1.0, "knuckles": ["knuckle_1l", "knuckle_1r"] } }"#).unwrap();
    let id = set.id("steer").unwrap();
    let yaw = |bone: &str, t: f32| {
        let mut pose = set.skeleton.rest_pose();
        specula_anim::blend::sample(&set.skeleton, set.clip(id), set.track_bones(id), t, specula_anim::blend::Base::Rest, &mut pose);
        euler_of(pose.local[set.skeleton.find(bone).unwrap()].r)[1].to_radians()
    };
    let cot = |x: f32| specula_core::dmath::cos(x) / specula_core::dmath::sin(x);
    // t = 0: full right lock (the right wheel inner); t = 2: full left lock.
    for (t, inner, outer, sign) in [(0.0, "knuckle_1r", "knuckle_1l", -1.0f32), (2.0, "knuckle_1l", "knuckle_1r", 1.0)] {
        let (i, o) = (sign * yaw(inner, t), sign * yaw(outer, t));
        assert!(i > 30f32.to_radians() && 30f32.to_radians() > o && o > 0.0, "t {t}: inner {i}, outer {o}");
        assert!((cot(o) - cot(i) - 1.2 / 2.0).abs() < 2e-3, "t {t}: {} against {}", cot(o) - cot(i), 0.6);
    }
    // Straight ahead halfway between, and the wheels do not spin while it steers.
    assert!(yaw("knuckle_1l", 1.0).abs() < 1e-3 && yaw("knuckle_1r", 3.0).abs() < 1e-3);
    assert!(set.track_bones(id).iter().all(|&b| set.skeleton.names[b as usize].starts_with("knuckle")));
}

#[test]
fn what_cannot_be_one_clip_is_refused() {
    let code = |spec: &str| set_with(spec).map(|_| ()).unwrap_err();
    // A loop whose wheels would not make whole turns.
    let e = code(&format!(r#"{{ "name": "x", "kind": "mechanism", "duration": 1.0, "distance": 1.0, "wheels": {WHEELS} }}"#));
    assert_eq!(e.code, AnimErrorCode::OutOfRange, "{e}");
    assert!(e.path.ends_with("distance") && e.message.contains("whole turns"), "{e}");
    // (Played once, any distance.)
    assert!(set_with(&format!(r#"{{ "name": "x", "kind": "mechanism", "duration": 1.0, "loop": "once", "distance": 1.0, "wheels": {WHEELS} }}"#)).is_ok());
    // Steering while travelling.
    let e = code(&format!(r#"{{ "name": "x", "kind": "mechanism", "duration": 1.0, "wheels": {WHEELS}, "steer": {{ "deg": 20, "reference": 1.0, "centre": -1.0, "knuckles": ["knuckle_1l"] }} }}"#));
    assert!(e.message.contains("either steers or travels"), "{e}");
    // A lock past where the turn's centre reaches a wheel (tan 80° · 0.6 m > 2 m).
    let e = code(r#"{ "name": "x", "kind": "mechanism", "duration": 1.0, "steer": { "deg": 80, "reference": 1.0, "centre": -1.0, "knuckles": ["knuckle_1l"] } }"#);
    assert!(e.message.contains("smaller lock"), "{e}");
    // A reference behind the centre, and a wheel with no radius.
    assert!(code(r#"{ "name": "x", "kind": "mechanism", "duration": 1.0, "steer": { "deg": 20, "reference": -2.0, "knuckles": ["knuckle_1l"] } }"#).message.contains("ahead"));
    assert_eq!(code(r#"{ "name": "x", "kind": "mechanism", "duration": 1.0, "wheels": [{"bone": "wheel_1l"}] }"#).code, AnimErrorCode::MissingField);
}

/// A rig of four wheels of radius `r` on a root, each within 3.2 r + 0.2 m of the origin (the
/// re-check's rig, review rev-machina/3).
fn rig_of(r: f32) -> Rig {
    let b = |name: &str, head: [f32; 3], tail: [f32; 3]| Bone { name: name.into(), parent: if name == "root" { None } else { Some(0) }, head, tail };
    let (x, z) = (2.0 * r + 0.1, 3.0 * r + 0.2);
    Rig {
        bones: vec![
            b("root", [0.0; 3], [0.0, 0.1, 0.0]),
            b("wheel_1l", [x, r, z], [x + 0.5 * r, r, z]),
            b("wheel_1r", [-x, r, z], [-x - 0.5 * r, r, z]),
            b("wheel_2l", [x, r, -z], [x + 0.5 * r, r, -z]),
            b("wheel_2r", [-x, r, -z], [-x - 0.5 * r, r, -z]),
        ],
    }
}

const FOUR: [&str; 4] = ["wheel_1l", "wheel_1r", "wheel_2l", "wheel_2r"];

/// A roll keyed by hand on `rig_of(r)`: `path(t)` is the root's place along +z (carried in the
/// root with `root`, or travelled in place, the clip's `distance` over its duration), `rim(t)` the
/// distance the wheels' rims have turned through (the path itself for an exact roll), keyed
/// `hz` times a second (linear: nlerp), with the root `rise` m/s upwards.
fn hand_roll(r: f64, dur: f64, hz: usize, root: bool, rise: f64, path: &dyn Fn(f64) -> f64, rim: &dyn Fn(f64) -> f64) -> specula_anim::checks::Report {
    let n = specula_core::dmath::ceil_f64(hz as f64 * dur) as usize;
    let at = |k: usize| dur * k as f64 / n as f64;
    let times: Vec<String> = (0..=n).map(|k| format!("{}", at(k))).collect();
    let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", (rim(at(k)) / r).to_degrees() % 360.0)).collect();
    let mut tracks: Vec<String> = FOUR.iter().map(|b| format!(r#"{{ "bone": "{b}", "channel": "rotation", "interp": "linear", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","))).collect();
    if root {
        let p: Vec<String> = (0..=n).map(|k| format!("[0, {}, {}]", rise * at(k), path(at(k)))).collect();
        tracks.push(format!(r#"{{ "bone": "root", "channel": "translation", "interp": "linear", "times": [{}], "values": [{}] }}"#, times.join(","), p.join(",")));
    }
    let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "c", "duration": {dur}, "loop": "once", "distance": {}, "tracks": [{}] }} ] }}"#, path(dur) - path(0.0), tracks.join(","));
    let set = AnimSet::load(&text, Skeleton::from_rig(&rig_of(r as f32)).unwrap()).unwrap();
    check_rolling(&set, "hand", set.id("c").unwrap(), &MotionRules::default())
}

fn detail_of(c: &specula_anim::checks::Check, k: &str) -> f32 {
    c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap_or_else(|| panic!("no {k}: {c:?}"))
}

/// Exact rolls of fast-spinning wheels pass and read under a tenth of their limit (review
/// rev-machina/3, finding 1: a rim point followed across the ±1 ms interval read a slip of about
/// v(ωε)²/6 on an exact roll whatever its keys, and failed past ω = 110 rad/s). The wheel's turn
/// is now read from its rotation across the interval, exact for a constant ω: 0.3 m wheels at
/// 40 m/s (133 rad/s; the old reading 11.9 cm/s against 8) and at 120 km/h (6.88 against 6.67),
/// and a toy car's 2 cm wheels at 3 m/s (150 rad/s; 1.13 against 1), in place and carried in
/// the root, keyed 360 and 180 times a turn by hand.
#[test]
fn exact_rolls_of_fast_wheels_read_under_a_tenth_of_their_limit() {
    for (r, v, hz) in [(0.3f64, 40.0f64, 7640usize), (0.3, 33.34, 6370), (0.02, 3.0, 4300)] {
        for root in [false, true] {
            let rep = hand_roll(r, 1.0, hz, root, 0.0, &|t| v * t, &|t| v * t);
            let c = &rep.checks[0];
            assert!(c.passed && c.value < 0.1 * c.limit, "r {r} at {v} m/s, root {root}: {c:?}");
            assert!((detail_of(c, "hub_speed_cm_s") - 100.0 * v as f32).abs() < 0.01 * 100.0 * v as f32, "r {r} at {v} m/s, root {root}: {c:?}");
        }
    }
}

/// The generator's own roll of a 5 cm wheel in 0.05 s at its most keys a second, 960 (48 keys a
/// turn, every limit kept; 126 rad/s): it read 1.64 cm/s against 1.26 and failed (review
/// rev-machina/3); its slip is now its keys' own, 0.017 cm/s against 1.26 (measured 2026-12-11).
#[test]
fn the_generators_fastest_roll_passes() {
    let wheels: Vec<String> = FOUR.iter().map(|b| format!(r#"{{ "bone": "{b}", "radius": 0.05 }}"#)).collect();
    let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "roll", "kind": "mechanism", "duration": 0.05, "rate": 960, "wheels": [{}] }} ] }}"#, wheels.join(","));
    let set = AnimSet::load(&text, Skeleton::from_rig(&rig_of(0.05)).unwrap()).unwrap();
    let c = check_rolling(&set, "toy", set.id("roll").unwrap(), &MotionRules::default()).checks[0].clone();
    assert!((detail_of(&c, "keys_per_turn_least") - 48.0).abs() < 0.01, "{c:?}");
    assert!(c.passed && c.value < 0.1 * c.limit, "{c:?}");
}

/// A wheel that turns the wrong way (backwards at the speed of the roll) slides at twice the
/// ground speed, and fails.
#[test]
fn a_wheel_that_turns_the_wrong_way_fails() {
    let rep = hand_roll(0.3, 1.0, 120, false, 0.0, &|t| 2.0 * t, &|t| -2.0 * t);
    let c = &rep.checks[0];
    assert!(!c.passed && (c.value - 400.0).abs() < 4.0, "{c:?}");
}

/// A wheel that may turn half a turn or more across the check's interval is not judged, never
/// passed: it is named in `skipped`, left out of `wheels_checked` and counted in
/// `wheels_too_fast` (a wheel keyed by hand at 1,800 rad/s, past π / 2 ms = 1,571).
#[test]
fn a_wheel_too_fast_to_read_is_named_and_not_judged() {
    let n = 2000;
    let times: Vec<String> = (0..=n).map(|k| format!("{}", k as f64 / n as f64)).collect();
    // 0.9 rad a key at 2,000 keys a second: 1,800 rad/s.
    let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", (0.9 * k as f64).to_degrees() % 360.0)).collect();
    let track = format!(r#"{{ "bone": "wheel_1l", "channel": "rotation", "interp": "linear", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","));
    let set = set_with(&format!(r#"{{ "name": "blur", "duration": 1.0, "loop": "once", "tracks": [{track}] }}"#)).unwrap();
    let r = check_rolling(&set, "cart", set.id("blur").unwrap(), &MotionRules::default());
    let c = &r.checks[0];
    assert!(r.skipped.iter().any(|s| s.starts_with("rolling: 'wheel_1l' not judged")), "{r:?}");
    assert_eq!((detail_of(c, "wheels"), detail_of(c, "wheels_checked"), detail_of(c, "wheels_too_fast")), (4.0, 3.0, 1.0), "{r:?}");
    // The three others stand still and pass; the fast one is not among what passed.
    assert!(c.passed && c.bone.as_deref() != Some("wheel_1l"), "{c:?}");
    // At 1,000 rad/s (under half a turn across 2 ms) the same wheel is judged, and fails.
    let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", (0.5 * k as f64).to_degrees() % 360.0)).collect();
    let track = format!(r#"{{ "bone": "wheel_1l", "channel": "rotation", "interp": "linear", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","));
    let set = set_with(&format!(r#"{{ "name": "spin", "duration": 1.0, "loop": "once", "tracks": [{track}] }}"#)).unwrap();
    let r = check_rolling(&set, "cart", set.id("spin").unwrap(), &MotionRules::default());
    let c = &r.checks[0];
    assert!(!c.passed && (c.value - 30_000.0).abs() < 600.0 && detail_of(c, "wheels_checked") == 4.0, "{r:?}");
}

/// A clip whose wheels are all too fast to read keeps its `rolling` line (machina/8, item 4): it
/// is never passed, its value the fastest wheel's bound on its turn (1,800 rad/s keyed by hand)
/// against the most the check reads, π / 2 ms = 1,571 rad/s, in rad/s, with `wheels_checked` 0
/// and `wheels_too_fast` 4, and each wheel named in `skipped`.
#[test]
fn a_clip_whose_wheels_are_all_too_fast_keeps_its_rolling_line() {
    let n = 2000;
    let times: Vec<String> = (0..=n).map(|k| format!("{}", k as f64 / n as f64)).collect();
    let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", (0.9 * k as f64).to_degrees() % 360.0)).collect();
    let tracks: Vec<String> = FOUR.iter().map(|b| format!(r#"{{ "bone": "{b}", "channel": "rotation", "interp": "linear", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","))).collect();
    let set = set_with(&format!(r#"{{ "name": "blur", "duration": 1.0, "loop": "once", "tracks": [{}] }}"#, tracks.join(","))).unwrap();
    let r = check_rolling(&set, "cart", set.id("blur").unwrap(), &MotionRules::default());
    assert_eq!(r.checks.len(), 1, "{r:?}");
    let c = &r.checks[0];
    assert!(c.check == "rolling" && c.unit == "rad/s" && !c.passed, "{c:?}");
    assert!((c.limit - std::f32::consts::PI / 2e-3).abs() < 1.0 && c.value >= 1_700.0 && c.value <= 1_900.0, "{c:?}");
    assert_eq!((detail_of(c, "wheels"), detail_of(c, "wheels_checked"), detail_of(c, "wheels_too_fast")), (4.0, 0.0, 4.0), "{c:?}");
    assert_eq!(r.skipped.iter().filter(|s| s.contains("not judged")).count(), 4, "{r:?}");
    assert!(!r.skipped.iter().any(|s| s.contains("no wheel could be followed")), "{r:?}");
}

/// The hub's speed is taken in the ground plane (review rev-machina/3, finding 5, seed K3): a hub
/// that also rises (20 m/s up, 10 m/s ahead) has a limit of 0.002 of 10 m/s, 2 cm/s, and a 3 cm/s
/// slide fails it (against 0.002 of its speed in space, 4.47 cm/s, it would pass). Its exact roll
/// passes, read under a tenth of its limit: the lever to the contact point is the frame's own
/// (taken at t − ε, the hub's rise would turn it and read 67 cm/s).
#[test]
fn the_hubs_speed_is_taken_in_the_ground_plane() {
    let exact = hand_roll(0.3, 0.5, 1000, true, 20.0, &|t| 10.0 * t, &|t| 10.0 * t);
    let c = &exact.checks[0];
    assert!(c.passed && c.value < 0.1 * c.limit, "{c:?}");
    let slide = hand_roll(0.3, 0.5, 1000, true, 20.0, &|t| 10.0 * t, &|t| 9.97 * t);
    let c = &slide.checks[0];
    assert!((detail_of(c, "hub_speed_cm_s") - 1000.0).abs() < 1.0, "{c:?}");
    assert!(!c.passed && (c.value - 3.0).abs() < 0.2 && (c.limit - detail_of(c, "precision_cm_s") - 2.0).abs() < 0.01, "{c:?}");
}

/// The worst frame is the greatest slip over its limit, not the greatest slip (review
/// rev-machina/3, finding 5, seed K1): a roll carried in its root slides 2 cm/s at 1 m/s for half
/// a second (over the floor, 1 cm/s) and then 3 cm/s at 20 m/s (under 0.002 of it, 4 cm/s). It
/// fails at the slow frame.
#[test]
fn the_worst_frame_is_the_greatest_slip_over_its_limit() {
    let path = |t: f64| if t <= 0.5 { t } else { 0.5 + 20.0 * (t - 0.5) };
    let slid = |t: f64| if t <= 0.5 { 0.02 * t } else { 0.01 + 0.03 * (t - 0.5) };
    let rep = hand_roll(0.3, 1.0, 2000, true, 0.0, &path, &|t| path(t) - slid(t));
    let c = &rep.checks[0];
    assert!(!c.passed && c.at_s.is_some_and(|t| t < 0.5) && (c.value - 2.0).abs() < 0.2, "{c:?}");
    assert!((c.limit - detail_of(c, "precision_cm_s") - 1.0).abs() < 1e-4 && detail_of(c, "limit_by_ratio") == 0.0, "{c:?}");
}

/// `keys_per_turn_least` is the least over the wheels (review rev-machina/3, finding 5, seed K7):
/// one wheel keyed 24 times a turn and three keyed 96 times read 24.
#[test]
fn keys_per_turn_least_is_the_least_over_the_wheels() {
    let (r, dur) = (0.3f64, 1.0f64);
    let keyed = |b: &str, n: usize| {
        let times: Vec<String> = (0..=n).map(|k| format!("{}", dur * k as f64 / n as f64)).collect();
        let turn: Vec<String> = (0..=n).map(|k| format!("[{}, 0, 0]", 360.0 * k as f64 / n as f64)).collect();
        format!(r#"{{ "bone": "{b}", "channel": "rotation", "times": [{}], "values": [{}] }}"#, times.join(","), turn.join(","))
    };
    let tracks: Vec<String> = [("wheel_1l", 24), ("wheel_1r", 96), ("wheel_2l", 96), ("wheel_2r", 96)].iter().map(|&(b, n)| keyed(b, n)).collect();
    let set = set_with(&format!(r#"{{ "name": "c", "duration": {dur}, "loop": "once", "distance": {}, "tracks": [{}] }}"#, std::f64::consts::TAU * r, tracks.join(","))).unwrap();
    let c = check_rolling(&set, "cart", set.id("c").unwrap(), &MotionRules::default()).checks[0].clone();
    assert!((detail_of(&c, "keys_per_turn_least") - 24.0).abs() < 0.01, "{c:?}");
}

/// A root far from the origin (review rev-machina/3, finding 2): the pose's single precision
/// cannot tell a slip under one f32 step over the half interval (61 µm at 1,000 m over 1 ms:
/// 6.1 cm/s), so the limit there is raised by it, `precision_cm_s` says it, and a note says
/// where the root is. Exact rolls of a 0.3 m wheel at 990 to 1,000 m at 1 m/s and at 900 to
/// 980 m at 8 m/s pass (they read 2.41 against 1 and 5.17 against 1.61 and failed); a 10 cm/s
/// slide at 990 m still fails. Near the origin (hubs within 0.8 m) the term is 0.006 cm/s, under a
/// hundredth of the floor, and twice that, 0.012, at the clip's first and last frame (where the
/// difference is one-sided, over ε), and there is no note.
#[test]
fn a_root_far_from_the_origin_raises_the_limit_by_its_precision_and_says_so() {
    for (z0, v) in [(990.0f64, 1.0f64), (900.0, 8.0)] {
        let rep = hand_roll(0.3, 10.0, 360, true, 0.0, &|t| z0 + v * t, &|t| v * t);
        let c = &rep.checks[0];
        let precision = detail_of(c, "precision_cm_s");
        assert!(c.passed && precision > 3.0 && precision < 13.0, "{z0} m at {v} m/s: {c:?}");
        assert!(rep.notes.iter().any(|n| n.contains("m from the origin") && n.contains("keep a clip's root near its origin")), "{z0}: {rep:?}");
    }
    let rep = hand_roll(0.3, 10.0, 360, true, 0.0, &|t| 990.0 + t, &|t| 0.9 * t);
    let c = &rep.checks[0];
    assert!(!c.passed && c.value > 8.0 && c.value < 16.0, "a 10 cm/s slide at 990 m: {c:?}");
    // Near the origin: wheels of 0.2 m, hubs within 0.8 m of it, in place and with root motion.
    for root in [false, true] {
        let rep = hand_roll(0.2, 1.0, 360, root, 0.0, &|t| 0.15 * t, &|t| 0.15 * t);
        let c = &rep.checks[0];
        assert!(c.passed && detail_of(c, "precision_cm_s") < 0.0125 * ROLLING_CM_S && rep.notes.is_empty(), "root {root}: {rep:?}");
    }
}

/// A mechanism with no `rate` keys its fastest wheel at least 48 times a turn (review
/// rev-machina/3, finding 3: 10 turns of a 0.3 m wheel in 2 s were keyed 6 times a turn by the
/// default rate and slid 41 cm/s; in 1.1 s, 4.8 times and 106 cm/s): 480 intervals, as the
/// rate the wheeled plan says for its own rolls (`gen::keys_a_turn_rate`) would key them. Where
/// `MAX_RATE` holds a roll under 48 a turn (30 turns in a second: 32 a turn at 960 a second), the
/// clip and `rolling` say so.
#[test]
fn a_mechanism_with_no_rate_keys_its_fastest_wheel_48_times_a_turn() {
    let rules = MotionRules::default();
    for dur in [2.0f32, 1.1] {
        let dist = 10.0 * std::f32::consts::TAU * 0.3;
        let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": {dur}, "loop": "once", "distance": {dist}, "wheels": {WHEELS} }}"#)).unwrap();
        let id = set.id("roll").unwrap();
        let c = check_rolling(&set, "cart", id, &rules).checks[0].clone();
        let k = detail_of(&c, "keys_per_turn_least");
        assert!(c.passed && (48.0 - 1e-3..49.0).contains(&k), "10 turns in {dur} s: {c:?}");
        assert!(set.clip(id).notes.is_empty(), "{:?}", set.clip(id).notes);
    }
    assert_eq!(specula_anim::gen::keys_a_turn_rate(10.0, 2.0), Some(240.0));
    assert_eq!(specula_anim::gen::keys_a_turn_rate(1.0, 1.1), None);
    let dist = 30.0 * std::f32::consts::TAU * 0.3;
    let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 1.0, "loop": "once", "distance": {dist}, "wheels": {WHEELS} }}"#)).unwrap();
    let id = set.id("roll").unwrap();
    assert!(set.clip(id).notes.iter().any(|n| n.starts_with("keyed 960 times a second")), "{:?}", set.clip(id).notes);
    let r = check_rolling(&set, "cart", id, &rules);
    assert!((detail_of(&r.checks[0], "keys_per_turn_least") - 32.0).abs() < 0.1, "{r:?}");
    assert!(r.notes.iter().any(|n| n.starts_with("rolling: clip 'roll' keyed 960 times a second")), "{r:?}");
}

/// A rate that would make more keys than a track holds (`clip::MAX_KEYS`, 8,192) is refused at
/// the spec, by `rate` and the duration, before anything is generated (review rev-machina/3,
/// finding 4: a two-bone rig at rate 960 for 10 s, inside the work limit, was generated and then
/// refused under `clips[0].tracks[0].times`, a path the spec does not have).
#[test]
fn a_rate_that_makes_too_many_keys_is_refused_at_the_spec() {
    let b = |name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]| Bone { name: name.into(), parent, head, tail };
    let rig = Rig { bones: vec![b("root", None, [0.0; 3], [0.0, 0.1, 0.0]), b("wheel_1l", Some(0), [0.6, 0.3, 1.0], [0.7, 0.3, 1.0])] };
    let spec = |dur: f32| format!(r#"{{ "anims": 1, "clips": [ {{ "name": "roll", "kind": "mechanism", "duration": {dur}, "rate": 960, "wheels": [{{"bone": "wheel_1l", "radius": 0.3}}] }} ] }}"#);
    let e = AnimSet::load(&spec(10.0), Skeleton::from_rig(&rig).unwrap()).unwrap_err();
    assert_eq!(e.code, AnimErrorCode::Limit, "{e}");
    assert!(e.path.ends_with("rate") && e.message.contains("9601 keys a track at 960 keys a second over 10 s"), "{e}");
    assert!(AnimSet::load(&spec(8.0), Skeleton::from_rig(&rig).unwrap()).is_ok());
}

/// A track of `bone`'s `channel`, keyed `interp` at `times` (s) with `values` (each a JSON array).
fn track_of(bone: &str, channel: &str, interp: &str, times: &[f64], values: &[String]) -> String {
    let times: Vec<String> = times.iter().map(|t| format!("{t}")).collect();
    format!(r#"{{ "bone": "{bone}", "channel": "{channel}", "interp": "{interp}", "times": [{}], "values": [{}] }}"#, times.join(","), values.join(","))
}

/// `wheels_too_fast`, 0 where the detail leaves it out (no wheel too fast).
fn too_fast(c: &specula_anim::checks::Check) -> f32 {
    c.detail.iter().find(|(n, _)| *n == "wheels_too_fast").map_or(0.0, |(_, v)| *v)
}

/// An exact roll under a turned parent (review rev-machina/4, finding 2, seed ORDER: the wheel's
/// angular velocity taken in its own body frame, `R₀ᵀR₁`, not in the model's, `R₁R₀ᵀ`; no test
/// turned a wheel's parent). The root is yawed 30° and 77° and carries the travel along its
/// heading at 10 m/s; the 0.3 m wheels roll about their own x axis, which the yaw turns. The
/// exact roll passes, read under a tenth of its limit (the re-check read 0.043 and 0.019 cm/s
/// against 2); a 1% slide keyed in (the rims at 0.99 of the travel) reads about 10 cm/s against
/// the ratio's 2 and fails. Read in the body frame, the wheel's spin would point along the
/// unturned x axis, across the heading, and the exact roll would read a slip of half its speed
/// or more.
#[test]
fn an_exact_roll_under_a_yawed_root_passes_and_a_one_percent_slide_fails() {
    use specula_core::dmath::{cos_f64, sin_f64};
    let (r, v, dur, n) = (0.3f64, 10.0f64, 1.0f64, 2000usize);
    let times: Vec<f64> = (0..=n).map(|k| dur * k as f64 / n as f64).collect();
    for yaw in [30.0f64, 77.0] {
        let y = yaw.to_radians();
        let heading = [sin_f64(y), cos_f64(y)];
        let turned = format!("[0, {}, 0, {}]", sin_f64(0.5 * y), cos_f64(0.5 * y));
        for rim in [1.0f64, 0.99] {
            let deg: Vec<String> = times.iter().map(|&t| format!("[{}, 0, 0]", (rim * v * t / r).to_degrees() % 360.0)).collect();
            let mut tracks: Vec<String> = FOUR.iter().map(|b| track_of(b, "rotation", "linear", &times, &deg)).collect();
            tracks.push(track_of("root", "rotation", "linear", &[0.0, dur], &[turned.clone(), turned.clone()]));
            tracks.push(track_of("root", "translation", "linear", &[0.0, dur], &["[0, 0, 0]".into(), format!("[{}, 0, {}]", heading[0] * v * dur, heading[1] * v * dur)]));
            let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "c", "duration": {dur}, "loop": "once", "distance": {}, "tracks": [{}] }} ] }}"#, v * dur, tracks.join(","));
            let set = AnimSet::load(&text, Skeleton::from_rig(&rig_of(r as f32)).unwrap()).unwrap();
            let rep = check_rolling(&set, "yawed", set.id("c").unwrap(), &MotionRules::default());
            let c = &rep.checks[0];
            assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (4.0, 0.0), "yaw {yaw}, rim {rim}: {rep:?}");
            assert!((detail_of(c, "hub_speed_cm_s") - 1000.0).abs() < 1.0, "yaw {yaw}, rim {rim}: {c:?}");
            if rim == 1.0 {
                assert!(c.passed && c.value < 0.1 * c.limit, "the exact roll at yaw {yaw}: {c:?}");
            } else {
                // The slide: 1% of 10 m/s; its limit the ratio's, 0.002 of 10 m/s.
                assert!(!c.passed && c.value > 9.0 && c.value < 11.0, "a 1% slide at yaw {yaw}: {c:?}");
                assert!(detail_of(c, "limit_by_ratio") == 1.0 && (c.limit - detail_of(c, "precision_cm_s") - 2.0).abs() < 0.01, "a 1% slide at yaw {yaw}: {c:?}");
            }
        }
    }
}

/// An exact roll in place on `rig_of(r)`: the wheels turn at `omega` rad/s for `dur` seconds,
/// keyed `keys_a_turn` times a turn with `interp` keys, and the clip declares the travel `omega r`.
fn spin(r: f64, dur: f64, omega: f64, keys_a_turn: f64, interp: &str) -> specula_anim::checks::Report {
    let n = specula_core::dmath::ceil_f64(omega * dur / std::f64::consts::TAU * keys_a_turn) as usize;
    let times: Vec<f64> = (0..=n).map(|k| dur * k as f64 / n as f64).collect();
    let deg: Vec<String> = times.iter().map(|&t| format!("[{}, 0, 0]", (omega * t).to_degrees() % 360.0)).collect();
    let tracks: Vec<String> = FOUR.iter().map(|b| track_of(b, "rotation", interp, &times, &deg)).collect();
    let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "c", "duration": {dur}, "loop": "once", "distance": {}, "tracks": [{}] }} ] }}"#, omega * r * dur, tracks.join(","));
    let set = AnimSet::load(&text, Skeleton::from_rig(&rig_of(r as f32)).unwrap()).unwrap();
    check_rolling(&set, "spin", set.id("c").unwrap(), &MotionRules::default())
}

/// A wheel's angle across the interval is read by `atan2`, which tells turns up to half a turn
/// (review rev-machina/4, finding 2, seed ASIN: read by `asin`, a turn past a quarter reads as
/// its supplement, and no test turned a wheel past a quarter turn across a mid-clip interval).
/// 2 cm wheels turning 0.45 of a turn across the 2 ms interval (1,414 rad/s), keyed 160 times a
/// turn: every wheel is judged, none is too fast, and the roll passes (the re-check read 0.015
/// cm/s). Read by `asin`, 2.83 rad would read 0.31, and the roll a slip of 25 m/s.
#[test]
fn a_wheel_turning_045_of_a_turn_across_the_interval_is_judged_and_passes() {
    let omega = 0.45 * std::f64::consts::TAU / 2e-3;
    let rep = spin(0.02, 0.2, omega, 160.0, "linear");
    let c = &rep.checks[0];
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (4.0, 0.0), "{rep:?}");
    assert!(c.unit == "cm/s" && c.passed && c.value < 0.1 * c.limit, "{c:?}");
}

/// The too-fast bound on cubic keys (review rev-machina/4, finding 2, seed HALFC: the bound not
/// doubled, a quaternion's arc taken for the rotation's angle). Every generated clip is cubic,
/// and the fast tests keyed linear. 2 cm wheels keyed cubic 600 times a turn: at 0.51 of a turn
/// across the 2 ms interval every wheel is skipped and named, the line in rad/s; at 0.49 every
/// wheel is judged (the bound over the dense keys is about 1% over the turn) and the roll passes.
/// Not doubled, the bound at 0.51 would read about a quarter turn and judge the wheels.
#[test]
fn a_cubic_wheel_past_half_a_turn_across_the_interval_is_skipped_and_under_it_judged() {
    let at = |turn: f64| spin(0.02, 0.05, turn * std::f64::consts::TAU / 2e-3, 600.0, "cubic");
    let past = at(0.51);
    let c = &past.checks[0];
    assert_eq!(past.skipped.iter().filter(|s| s.contains("not judged")).count(), 4, "{past:?}");
    assert!(c.unit == "rad/s" && !c.passed && too_fast(c) == 4.0, "{c:?}");
    let under = at(0.49);
    let c = &under.checks[0];
    assert!(under.skipped.is_empty(), "{under:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (4.0, 0.0), "{under:?}");
    assert!(c.unit == "cm/s" && c.passed, "{c:?}");
}

/// The cubic bound takes `|h′|`'s bound at the window's far end, `u_b` (review rev-machina/4,
/// finding 2, seed CUBUA: taken at the near end, `u_a`, it is no bound where the curve speeds
/// up). A wheel keyed cubic swings 170° and back every 0.8 ms around 0.5 s, each swing starting
/// and ending at rest (the keys before and after each swing are equal, so Catmull–Rom's tangents
/// there are zero): across the check's interval at 0.5 s it turns through more than 340°, and is
/// skipped and named. Taken at `u_a`, where each swing starts at rest, the bound over the
/// interval reads under a hundredth of a radian, and the wheel would be judged.
#[test]
fn a_cubic_wheel_that_swings_from_rest_past_half_a_turn_is_skipped() {
    let times = [0.0, 0.49905, 0.49985, 0.50065, 0.50145, 1.0];
    let deg: Vec<String> = [0.0, 0.0, 170.0, 0.0, 170.0, 170.0].iter().map(|d| format!("[{d}, 0, 0]")).collect();
    let set = set_with(&format!(r#"{{ "name": "swing", "duration": 1.0, "loop": "once", "tracks": [{}] }}"#, track_of("wheel_1l", "rotation", "cubic", &times, &deg))).unwrap();
    let r = check_rolling(&set, "cart", set.id("swing").unwrap(), &MotionRules::default());
    let c = &r.checks[0];
    assert!(r.skipped.iter().any(|s| s.starts_with("rolling: 'wheel_1l' not judged")), "{r:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (3.0, 1.0), "{r:?}");
}

/// Step keys turn by their jumps (review rev-machina/4, finding 2, seed STEP0: the jumps not
/// counted, and no test keyed a wheel by steps). A wheel keyed `step` jumps 120° at 0.4995 s and
/// 120° more at 0.5005 s, both inside the check's interval at 0.5 s: 240°, past half a turn, so
/// it is skipped and named. With its jumps not counted it would be judged.
#[test]
fn a_step_keyed_wheel_that_jumps_past_half_a_turn_across_the_interval_is_skipped() {
    let times = [0.0, 0.4995, 0.5005, 1.0];
    let deg: Vec<String> = [0.0, 120.0, 240.0, 240.0].iter().map(|d| format!("[{d}, 0, 0]")).collect();
    let set = set_with(&format!(r#"{{ "name": "jump", "duration": 1.0, "loop": "once", "tracks": [{}] }}"#, track_of("wheel_1l", "rotation", "step", &times, &deg))).unwrap();
    let r = check_rolling(&set, "cart", set.id("jump").unwrap(), &MotionRules::default());
    let c = &r.checks[0];
    assert!(r.skipped.iter().any(|s| s.starts_with("rolling: 'wheel_1l' not judged")), "{r:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (3.0, 1.0), "{r:?}");
}

/// A wheel turns with its ancestors (review rev-machina/4, finding 2, seed CHAIN: only the
/// wheel's own track counted in the bound, and no test turned a wheel's parent fast). The cart's
/// front-left wheel turns a quarter turn in the second on its knuckle, which yaws at 1,800 rad/s
/// (3.6 rad across the 2 ms interval, past half a turn): the wheel is skipped and named. Counted
/// by its own track alone, it would be judged.
#[test]
fn a_slow_wheel_under_a_fast_turning_parent_is_skipped() {
    let n = 2000;
    let times: Vec<f64> = (0..=n).map(|k| k as f64 / n as f64).collect();
    let yaw: Vec<String> = (0..=n).map(|k| format!("[0, {}, 0]", (0.9 * k as f64).to_degrees() % 360.0)).collect();
    let knuckle = track_of("knuckle_1l", "rotation", "linear", &times, &yaw);
    let wheel = track_of("wheel_1l", "rotation", "linear", &[0.0, 1.0], &["[0, 0, 0]".into(), "[90, 0, 0]".into()]);
    let set = set_with(&format!(r#"{{ "name": "whirl", "duration": 1.0, "loop": "once", "tracks": [{knuckle}, {wheel}] }}"#)).unwrap();
    let r = check_rolling(&set, "cart", set.id("whirl").unwrap(), &MotionRules::default());
    let c = &r.checks[0];
    assert!(r.skipped.iter().any(|s| s.starts_with("rolling: 'wheel_1l' not judged")), "{r:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (3.0, 1.0), "{r:?}");
}

/// Mid-clip frames are judged up to the bound (review rev-machina/4, finding 2: the fast tests'
/// worst frame was an end frame, where the interval is one-sided, 1 ms). 2 cm wheels keyed 160
/// times a turn at 1,400 rad/s (2.8 rad across the 2 ms interval at every mid-clip frame) are
/// all judged and pass, read under a tenth of their limit. Just past the bound, at 1,573 rad/s
/// (3.146 rad across 2 ms, against π / 2 ms = 1,570.8 rad/s), every wheel is skipped and the
/// line fails in rad/s, its value the wheels' bound and its limit π / 2 ms.
#[test]
fn exact_rolls_near_1400_rad_s_are_judged_mid_clip_and_past_the_bound_all_are_skipped() {
    let near = spin(0.02, 0.2, 1400.0, 160.0, "linear");
    let c = &near.checks[0];
    assert!(near.skipped.is_empty(), "{near:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (4.0, 0.0), "{near:?}");
    assert!(c.unit == "cm/s" && c.passed && c.value < 0.1 * c.limit, "{c:?}");
    let past = spin(0.02, 0.2, 1573.0, 160.0, "linear");
    let c = &past.checks[0];
    assert_eq!(past.skipped.iter().filter(|s| s.contains("not judged")).count(), 4, "{past:?}");
    assert_eq!((detail_of(c, "wheels_checked"), too_fast(c)), (0.0, 4.0), "{past:?}");
    assert!(c.unit == "rad/s" && !c.passed && (c.limit - std::f32::consts::PI / 2e-3).abs() < 0.5, "{c:?}");
    assert!(c.value > 1_571.0 && c.value < 1_576.0, "{c:?}");
}

/// With wheels of two radii and no `rate`, the generator keys the smallest wheel, the fastest
/// turner, 48 times a turn (review rev-machina/4, finding 2, seed RADMAX: keyed by the largest,
/// and every test had wheels of one radius). Rear wheels of 0.15 m and front wheels of 0.3 m
/// over 10 turns of the front ones in 2 s: the rear make 20 turns, keyed at 480 a second, 961
/// keys a track (48 a turn of the rear wheels). By the largest it would key 240 a second, 481
/// keys, 24 a turn of the rear wheels.
#[test]
fn a_mechanism_with_two_radii_and_no_rate_keys_its_smallest_wheel_48_times_a_turn() {
    let mixed = r#"[{"bone": "wheel_1l", "radius": 0.3}, {"bone": "wheel_1r", "radius": 0.3}, {"bone": "wheel_2l", "radius": 0.15}, {"bone": "wheel_2r", "radius": 0.15}]"#;
    let dist = 10.0 * std::f32::consts::TAU * 0.3;
    let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 2.0, "loop": "once", "distance": {dist}, "wheels": {mixed} }}"#)).unwrap();
    let clip = set.clip(set.id("roll").unwrap());
    let wheels: Vec<usize> = clip.tracks.iter().filter(|t| t.bone.starts_with("wheel")).map(|t| t.keys.times.len()).collect();
    assert_eq!(wheels, vec![961; 4], "{:?}", clip.tracks.iter().map(|t| (&t.bone, t.keys.times.len())).collect::<Vec<_>>());
    assert!(clip.notes.is_empty(), "{:?}", clip.notes);
}

/// `check_clip` carries the clip's notes that `rolling` gives (review rev-machina/4, finding 2,
/// seed NOTEDROP: only `check_rolling`'s notes were asked). 30 turns of a 0.3 m wheel in a
/// second with no `rate`, held by `MAX_RATE` at 960 keys a second (32 a turn): the clip's note
/// reaches `check_clip`'s result as `rolling`'s.
#[test]
fn check_clip_carries_the_note_of_a_roll_held_under_48_keys_a_turn() {
    let dist = 30.0 * std::f32::consts::TAU * 0.3;
    let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 1.0, "loop": "once", "distance": {dist}, "wheels": {WHEELS} }}"#)).unwrap();
    let r = check_clip(&set, "cart", set.id("roll").unwrap(), &MotionRules::default(), None);
    assert!(r.checks.iter().any(|c| c.check == "rolling"), "{r:?}");
    assert!(r.notes.iter().any(|n| n.starts_with("rolling: clip 'roll' keyed 960 times a second")), "{r:?}");
}

/// The key intervals of the default every generator uses, `round(duration × clamp(48/duration,
/// 30, 120))` in f32 (EXEMPLARIA.md, "The rolling check's limit", D5: `n₀`).
fn n0(duration: f32) -> usize {
    specula_core::dmath::round(duration * (48.0 / duration).clamp(30.0, specula_anim::gen::DEFAULT_RATE_MOST)) as usize
}

/// The key intervals of `bone`'s track in `clip`.
fn intervals(clip: &specula_anim::Clip, bone: &str) -> usize {
    clip.tracks.iter().find(|t| t.bone == bone).map(|t| t.keys.times.len() - 1).unwrap_or_else(|| panic!("no track of {bone}"))
}

/// A mechanism with no `rate` keys its fastest wheel at least 48 times a turn, to a millionth
/// (EXEMPLARIA.md, "The rolling check's limit", D5; review rev-machina/4, finding 5: 10.005 turns
/// in 2 s were keyed 480 times, 47.976 a turn). 10.005 turns in 2 s get 481 intervals (48.08 a
/// turn). Over the re-check's sweep (2 to 31.2 turns by 0.0731, in 1.1, 2 and 3.7 s, on the
/// 7-bone cart), each clip either keys at least `48 N (1 − 10⁻⁶)` intervals, the fewest that do
/// (or `n₀`), with no note, or is held at 960 a second and says so (126 of the 1,200). Seed:
/// `round` for the ceiling (480 at 10.005).
#[test]
fn a_mechanism_with_no_rate_keys_every_turn_48_times() {
    let roll = |turns: f64, dur: f32| {
        let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": {dur}, "loop": "once", "distance": {}, "wheels": {WHEELS} }}"#, turns * std::f64::consts::TAU * 0.3)).unwrap();
        set.clip(set.id("roll").unwrap()).clone()
    };
    let c = roll(10.005, 2.0);
    assert_eq!(intervals(&c, "wheel_1l"), 481, "10.005 turns in 2 s");
    assert!(c.notes.is_empty(), "{:?}", c.notes);
    let mut held = 0;
    for i in 0..400 {
        let turns = 2.0 + f64::from(i) * 0.0731;
        for dur in [1.1f32, 2.0, 3.7] {
            let c = roll(turns, dur);
            let n = intervals(&c, "wheel_1l");
            let wanted = 48.0 * turns * (1.0 - 1e-6);
            // On the 7-bone cart in at most 3.7 s, 960 a second (at most 3,552) is the least
            // limit until the work's 3,427, which 3.7 s reaches; the sweep's 31.2 turns want
            // 1,497 at most, so only 960 a second holds it (the work and the track are held by
            // the next test).
            let cap = specula_core::dmath::round(dur * 960.0) as usize;
            if c.notes.is_empty() {
                assert!(n as f64 >= wanted && n >= n0(dur), "{turns} turns in {dur} s: {n} intervals, {} a turn", n as f64 / turns);
                assert!(n == n0(dur) || ((n - 1) as f64) < wanted, "{turns} turns in {dur} s: {n} intervals, more than the fewest that key 48 a turn");
            } else {
                held += 1;
                assert!(n == cap && (n as f64) < wanted, "{turns} turns in {dur} s: {n} intervals against the cap {cap}: {:?}", c.notes);
                assert!(c.notes.len() == 1 && c.notes[0].starts_with("keyed 960 times a second, the most a generator keys"), "{:?}", c.notes);
            }
        }
    }
    // The limit is met by the sweep (it would hold nothing of the note otherwise): 126 clips.
    assert!(held > 0, "held by 960 a second {held} times");
}

/// A mechanism with no `rate` is held under the track's and the clip's work limits, never
/// refused by a rate it did not set (EXEMPLARIA.md, D5's worked cases; review rev-machina/4,
/// finding 5). A 2-bone rig, 20 s, 1,000 m on a 0.3 m wheel (530.52 turns; 48 N = 25,465):
/// `n_cap = min(19,200, 8,191, 11,999) = 8,191`, keyed 409.55 a second, 15.4 a turn, and the
/// note names the track's 8,192 keys. A 5-bone rig, 10 s, 200 m (106.10 turns; 48 N = 5,093):
/// `n_cap = min(9,600, 8,191, 4,799) = 4,799`, 479.9 a second, 45.2 a turn, and the note names
/// the 24,000 frames × bones a clip. Seeds: the work cap left out, the track cap left out (each
/// then refused), the note left out. (`rolling` is printed, not asserted: on 2026-12-11 the first
/// failed, 12.04 against 10.02 cm/s, and the second passed, 0.86 against 4.01, where the text
/// says either fails.)
#[test]
fn a_mechanism_with_no_rate_is_held_under_the_track_and_work_limits() {
    let b = |name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]| Bone { name: name.into(), parent, head, tail };
    let two = Rig { bones: vec![b("root", None, [0.0; 3], [0.0, 0.1, 0.0]), b("wheel_1l", Some(0), [0.6, 0.3, 1.0], [0.7, 0.3, 1.0])] };
    let rules = MotionRules::default();
    for (rig, dur, dist, wheels, want, says, per_second) in [
        (two, 20.0f32, 1000.0f64, r#"[{"bone": "wheel_1l", "radius": 0.3}]"#.to_string(), 8191usize, "as many as a track's 8192 keys allow", "keyed 409.55 times a second"),
        (rig_of(0.3), 10.0, 200.0, WHEELS.to_string(), 4799, "as many as the 24000 frames × bones a clip allows (5 bones)", "keyed 479.9 times a second"),
    ] {
        let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "roll", "kind": "mechanism", "duration": {dur}, "loop": "once", "distance": {dist}, "wheels": {wheels} }} ] }}"#);
        let set = AnimSet::load(&text, Skeleton::from_rig(&rig).unwrap()).unwrap_or_else(|e| panic!("{dur} s, {dist} m: refused: {e}"));
        let id = set.id("roll").unwrap();
        let clip = set.clip(id);
        assert_eq!(intervals(clip, "wheel_1l"), want, "{dur} s, {dist} m");
        assert!(clip.notes.len() == 1 && clip.notes[0].starts_with(&format!("{per_second}, {says}: ")), "{dur} s, {dist} m: {:?}", clip.notes);
        let turns = dist / (std::f64::consts::TAU * 0.3);
        let r = check_rolling(&set, "held", id, &rules);
        let k = detail_of(&r.checks[0], "keys_per_turn_least");
        assert!((f64::from(k) - want as f64 / turns).abs() < 0.01, "{dur} s, {dist} m: {k} keys a turn: {r:?}");
        assert!(r.notes.iter().any(|n| n.starts_with(&format!("rolling: clip 'roll' {per_second}"))), "{r:?}");
        println!("{dur} s, {dist} m: {want} intervals, {k} keys a turn; rolling {} at {} against {} {}", if r.checks[0].passed { "passes" } else { "fails" }, r.checks[0].value, r.checks[0].limit, r.checks[0].unit);
    }
}

/// A given `rate` past a track's keys is still refused at `rate` (EXEMPLARIA.md, D5: "the
/// `MAX_KEYS` refusal stays for a given `rate`"): the 2-bone roll of 1,000 m in 20 s at 960 a
/// second would make 19,201 keys a track; and a given rate under 48 a turn keeps its count.
/// Seed: the default key count taken with a given rate too (the refusal still holds, the given
/// rate's count being the rule's floor; the 30-a-second roll is keyed 481 times and fails).
#[test]
fn a_given_rate_is_still_refused_by_name() {
    let b = |name: &str, parent: Option<usize>, head: [f32; 3], tail: [f32; 3]| Bone { name: name.into(), parent, head, tail };
    let rig = Rig { bones: vec![b("root", None, [0.0; 3], [0.0, 0.1, 0.0]), b("wheel_1l", Some(0), [0.6, 0.3, 1.0], [0.7, 0.3, 1.0])] };
    let text = r#"{ "anims": 1, "clips": [ { "name": "roll", "kind": "mechanism", "duration": 20, "rate": 960, "loop": "once", "distance": 1000, "wheels": [{"bone": "wheel_1l", "radius": 0.3}] } ] }"#;
    let e = AnimSet::load(text, Skeleton::from_rig(&rig).unwrap()).unwrap_err();
    assert_eq!(e.code, AnimErrorCode::Limit, "{e}");
    assert!(e.path.ends_with("rate") && e.message.contains("19201 keys a track at 960 keys a second over 20 s"), "{e}");
    // A given rate keeps its own count, under 48 a turn too (the rule is the default's): 10.005
    // turns in 2 s at 30 a second are 60 intervals, with no note.
    let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": 2, "rate": 30, "loop": "once", "distance": {}, "wheels": {WHEELS} }}"#, 10.005 * std::f64::consts::TAU * 0.3)).unwrap();
    let c = set.clip(set.id("roll").unwrap());
    assert!(intervals(c, "wheel_1l") == 60 && c.notes.is_empty(), "{} intervals, {:?}", intervals(c, "wheel_1l"), c.notes);
}

/// The wheeled plan's rolls keep their keys (EXEMPLARIA.md, D5: "the plan's rolls stay at
/// `n₀`"): a one-turn roll with no `rate` (the plan writes one only under 0.4 s) at every
/// duration the plan writes from 0.4 s, by its ratio's step (a ten-thousandth) to 0.6 s, by
/// thousandths to 2 s and by tenths to 60 s, keys `n₀` intervals, the default every generator
/// uses: as the plan writes it (looping, the distance one turn of the first wheel), and with
/// the turn's distance written in decimal as single precision prints it (`2πr` read back as
/// 1.000000004 turns: the factor `1 − 10⁻⁶` keeps it at 48 intervals, not 49). Seeds:
/// `⌈duration × rate⌉` for the count (about half the rolls of 0.4 to 1.6 s key 49); the
/// factor left out; `n₀` left out of the greatest.
#[test]
fn the_plans_rolls_keep_their_keys() {
    // Written as the plan writes them: the double nearest the decimal (a whole number of steps
    // over the steps in a second), read by the generator in single precision.
    let mut durations: Vec<f64> = (4000..6000).map(|k| f64::from(k) / 1e4).collect();
    durations.extend((600..2000).map(|k| f64::from(k) / 1e3));
    durations.extend((20..=600).map(|k| f64::from(k) / 10.0));
    let decimal = std::f32::consts::TAU * 0.3;
    let mut moved = Vec::new();
    for d in durations {
        let n_0 = n0(d as f32);
        for distance in [String::new(), format!(r#", "distance": {decimal}"#)] {
            let set = set_with(&format!(r#"{{ "name": "roll", "kind": "mechanism", "duration": {d}{distance}, "wheels": {WHEELS} }}"#)).unwrap();
            let n = intervals(set.clip(set.id("roll").unwrap()), "wheel_1l");
            if n != n_0 {
                moved.push((d, distance.is_empty(), n, n_0));
            }
        }
    }
    assert!(moved.is_empty(), "{} rolls moved off n0 (duration, as the plan writes it, intervals, n0), the first: {:?}", moved.len(), &moved[..moved.len().min(8)]);
}

// ---------------------------------------------------------------------------------------------
// Build item 2 of "The rolling check's limit" (EXEMPLARIA.md): every rotation the generator
// writes is its exact rotation rounded to f32 once.

/// A quaternion in f64, `[x, y, z, w]`; the reference below is the test's own arithmetic.
type Q64 = [f64; 4];

fn mul64(a: Q64, b: Q64) -> Q64 {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// The rotation by `rad` about the model's axis `axis` (0 x, 1 y, 2 z), exact in f64.
fn about(axis: usize, rad: f64) -> Q64 {
    let mut q = [0.0, 0.0, 0.0, specula_core::dmath::cos_f64(rad / 2.0)];
    q[axis] = specula_core::dmath::sin_f64(rad / 2.0);
    q
}

/// Half the step between single-precision numbers at `x` (the step above `|x|` rounded, which is
/// never less than the step the rounding used).
fn half_step(x: f64) -> f64 {
    let f = x.abs() as f32;
    f64::from(f32::from_bits(f.to_bits() + 1) - f) / 2.0
}

/// Every rotation key of `bone` is `exact(t)` at its stored time rounded to f32 once (within half
/// a step of it, plus 10⁻¹⁵ for the f64 arithmetic, with either sign); a loop's last key is its
/// first or its negation, bit for bit. The keys checked and the worst error as a share of what is allowed.
fn rounded_once(set: &AnimSet, clip: &str, bone: &str, exact: &dyn Fn(f64) -> Q64) -> (usize, f64) {
    let c = set.clip(set.id(clip).unwrap());
    let tr = c.tracks.iter().find(|t| t.bone == bone && t.channel == specula_anim::Channel::Rotation).unwrap_or_else(|| panic!("{clip}: no rotation track on {bone}"));
    let mut worst = 0.0f64;
    for (k, (&t, v)) in tr.keys.times.iter().zip(&tr.keys.values).enumerate() {
        let e = exact(f64::from(t));
        let dot: f64 = (0..4).map(|i| f64::from(v[i]) * e[i]).sum();
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        for i in 0..4 {
            let want = sign * e[i];
            let off = (f64::from(v[i]) - want).abs();
            assert!(off <= half_step(want) + 1e-15, "{clip}: {bone} key {k} at {t} s, component {i}: {} against the exact {want:e} rounded once ({} half steps off)", v[i], off / half_step(want));
            worst = worst.max(off / (half_step(want) + 1e-15));
        }
    }
    if c.looping == specula_anim::LoopMode::Loop {
        let (first, last) = (tr.keys.values[0], *tr.keys.values.last().unwrap());
        let bits = |q: [f32; 4]| q.map(f32::to_bits);
        assert!(bits(last) == bits(first) || bits(last) == bits(first.map(|x| -x)), "{clip}: {bone}'s last key {last:?} is neither its first {first:?} nor its negation, bit for bit");
    }
    (tr.keys.values.len(), worst)
}

/// Build item 2 (EXEMPLARIA.md, "The rolling check's limit", D1, "Rounded once is false"): each
/// key's components are its exact rotation's rounded to f32 once. Its reference is computed and
/// composed in f64 here, from the spec's single-precision numbers and the stored key times, by the
/// text's formulas: a wheel at `θ = distance · (t/duration) / radius` (a 170-turn roll played
/// once), a loop's at `2πN · t/duration` (one, two and three turns: its last key is its first, or
/// for odd N its negation); a knuckle at Ackermann's angle `atan2(a sin δ, A cos δ − x sin δ)`,
/// `δ = −lock cos(2π · cycles · t/duration)`; a wobble at `deg · sin(2π(cycles · t/duration +
/// phase))`; a bone's rotations composed in the order they are applied (spin then wobble,
/// Ackermann then wobble). Seeds (machina/13): θ in f32; the half-angle's sine and cosine in f32;
/// bake's f32 `qnorm` kept on unit keys; a loop's angle from `distance/radius`; `ackermann` in
/// f32; a wobble's `qaxis` in f32; the composition by `qmul` in f32: each fails here.
#[test]
fn the_mechanism_keys_are_their_exact_rotations_rounded_once() {
    use std::f64::consts::TAU;
    let wheel = |b: &str, r: f32| format!(r#"{{ "bone": "{b}", "radius": {r} }}"#);
    let mut report = Vec::new();
    // A roll of 170 turns of a 0.37 m wheel in 10 s, played once.
    let r = 0.37f32;
    let d = 170.0 * std::f32::consts::TAU * r;
    let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "far", "kind": "mechanism", "duration": 10, "loop": "once", "distance": {d}, "wheels": [{}, {}] }} ] }}"#, wheel("wheel_1l", r), wheel("wheel_2r", r));
    let set = AnimSet::load(&text, Skeleton::from_rig(&rig_of(r)).unwrap()).unwrap();
    assert_eq!(set.clip(set.id("far").unwrap()).distance, d);
    for b in ["wheel_1l", "wheel_2r"] {
        report.push(("far", b, rounded_once(&set, "far", b, &|t| about(0, f64::from(d) * (t / 10.0) / f64::from(r)))));
    }
    // Loops of one turn (no distance), two and three turns, of 0.3 m wheels in 1.3 s.
    for n in [1u32, 2, 3] {
        let distance = if n == 1 { String::new() } else { format!(r#", "distance": {}"#, n as f32 * std::f32::consts::TAU * 0.3) };
        let set = set_with(&format!(r#"{{ "name": "loop", "kind": "mechanism", "duration": 1.3{distance}, "wheels": {WHEELS} }}"#)).unwrap();
        for b in ["wheel_1r", "wheel_2l"] {
            report.push(("loop", b, rounded_once(&set, "loop", b, &|t| about(0, TAU * f64::from(n) * t / f64::from(1.3f32)))));
        }
    }
    // A steer clip (30° lock to lock twice a loop), the left knuckle wobbling about z as it
    // steers: Ackermann then wobble.
    let set = set_with(r#"{ "name": "steer", "kind": "mechanism", "duration": 4.0, "steer": { "deg": 30, "cycles": 2, "centre": -1.0, "reference": 1.0, "knuckles": ["knuckle_1l", "knuckle_1r"] }, "wobble": [{ "bone": "knuckle_1l", "axis": "z", "deg": 7.5, "cycles": 3, "phase": 0.1 }] }"#).unwrap();
    let ackermann = |t: f64, x: f64, z: f64| {
        let delta = -30f64.to_radians() * specula_core::dmath::cos_f64(TAU * 2.0 * t / 4.0);
        let (a, span) = (z - -1.0, 1.0 - -1.0);
        let (s, c) = (specula_core::dmath::sin_f64(delta), specula_core::dmath::cos_f64(delta));
        specula_core::dmath::atan2_f64(a * s, span * c - x * s)
    };
    let wobble = |t: f64, deg: f64, cycles: f64, phase: f64| (deg * specula_core::dmath::sin_f64(TAU * (cycles * (t / 4.0) + phase))).to_radians();
    let phase = f64::from(0.1f32);
    report.push(("steer", "knuckle_1l", rounded_once(&set, "steer", "knuckle_1l", &|t| mul64(about(1, ackermann(t, f64::from(0.6f32), 1.0)), about(2, wobble(t, 7.5, 3.0, phase))))));
    report.push(("steer", "knuckle_1r", rounded_once(&set, "steer", "knuckle_1r", &|t| about(1, ackermann(t, f64::from(-0.6f32), 1.0)))));
    // A wobble clip: a mechanism that only wobbles a bone, about x.
    let set = set_with(r#"{ "name": "shake", "kind": "mechanism", "duration": 4.0, "wobble": [{ "bone": "wheel_2r", "axis": "x", "deg": -23.3, "cycles": 5, "phase": 0.37 }] }"#).unwrap();
    let (deg, phase) = (f64::from(-23.3f32), f64::from(0.37f32));
    report.push(("shake", "wheel_2r", rounded_once(&set, "shake", "wheel_2r", &|t| about(0, wobble(t, deg, 5.0, phase)))));
    // A spin with a wobble on the same bone (one turn of 0.3 m wheels in 4 s, the left front
    // wheel wobbling about y twice a loop): spin then wobble.
    let set = set_with(&format!(r#"{{ "name": "spin", "kind": "mechanism", "duration": 4.0, "wheels": {WHEELS}, "wobble": [{{ "bone": "wheel_1l", "axis": "y", "deg": 4.25, "cycles": 2, "phase": 0.0 }}] }}"#)).unwrap();
    report.push(("spin", "wheel_1l", rounded_once(&set, "spin", "wheel_1l", &|t| mul64(about(0, TAU * t / 4.0), about(1, wobble(t, 4.25, 2.0, 0.0))))));
    report.push(("spin", "wheel_2r", rounded_once(&set, "spin", "wheel_2r", &|t| about(0, TAU * t / 4.0))));
    for (clip, bone, (keys, worst)) in &report {
        eprintln!("{clip} {bone}: {keys} keys, the worst {worst:.3} of what is allowed (half a step plus 1e-15) from its exact value");
    }
}

/// A loop whose distance is off whole turns by the most `WHOLE` allows (0.999 × 10⁻³ turns,
/// either way) is accepted, and today's check reads it under its limit. Under the loop's angle
/// `2πN · t/duration` (build item 2) the difference is a real slip spread over the clip, at most
/// `10⁻³/N` of the speed, where before it fell hidden in the seam's last key interval
/// (EXEMPLARIA.md, D1). 0.3 m wheels, one to three turns in 0.05 to 10 s, keyed 48 times a turn
/// (the 0.05 s turn 48 times in all, held by the 960 a second); the share of the limit is
/// printed (the re-check measured at most 0.81 at 48 keys a turn or more, read in f64; this
/// reads through the f32 player, as `rolling` does until build item 5).
#[test]
fn a_loop_off_whole_turns_by_whole_passes() {
    let mut worst = (0.0f32, String::new());
    for (n, dur) in [(1u32, 0.05f32), (1, 0.1), (1, 0.4), (1, 1.6), (1, 10.0), (2, 0.1), (2, 1.6), (3, 0.2), (3, 2.0)] {
        for sign in [1.0f64, -1.0] {
            let turns = f64::from(n) + sign * 0.999e-3;
            let d = std::f64::consts::TAU * 0.3 * turns;
            let wheels: Vec<String> = FOUR.iter().map(|b| format!(r#"{{ "bone": "{b}", "radius": 0.3 }}"#)).collect();
            let text = format!(r#"{{ "anims": 1, "clips": [ {{ "name": "roll", "kind": "mechanism", "duration": {dur}, "distance": {d}, "wheels": [{}] }} ] }}"#, wheels.join(","));
            let set = AnimSet::load(&text, Skeleton::from_rig(&rig_of(0.3)).unwrap()).unwrap_or_else(|e| panic!("N {n} in {dur} s off by {sign}: {e}"));
            let c = check_rolling(&set, "off", set.id("roll").unwrap(), &MotionRules::default()).checks[0].clone();
            let row = format!("N {n} in {dur} s, turns {turns}: {} against {} cm/s, keys a turn {}", c.value, c.limit, detail_of(&c, "keys_per_turn_least"));
            eprintln!("{row}: {:.3} of the limit", c.value / c.limit);
            assert!(c.passed && c.value < c.limit, "{row}: {c:?}");
            if c.value / c.limit > worst.0 {
                worst = (c.value / c.limit, row);
            }
        }
    }
    eprintln!("the most: {:.3} of the limit, {}", worst.0, worst.1);
}
