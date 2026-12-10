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
    assert!(!c.passed && c.limit == 1.0, "{c:?}");
    // At 1.74 m/s the ratio's limit (0.002 of the hub's speed, 0.35 cm/s) is under the floor: the
    // limit is the floor, and the detail says so, with the hub's speed at the worst frame (the
    // clip's travel, in place) and the clip's ground speed.
    let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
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
    assert!(!c.passed && c.limit == ROLLING_CM_S && detail("limit_by_ratio") == 0.0, "{c:?}");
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
    assert!(!c.passed && c.limit == ROLLING_CM_S && detail("limit_by_ratio") == 0.0, "{c:?}");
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
/// clip's mean. Two: the re-check's own probe (a burst to 8 m/s keyed 120 times a second, linear:
/// 28 keys a turn at the top; it read 1.18 cm/s and failed under the mean's limit, the floor), and
/// a burst to 24 m/s keyed 48 times a turn at the top (612 a second, cubic as the generator keys),
/// whose mean (2.4 m/s, a ratio's 0.48 cm/s) leaves the floor as the mean's limit while it reads
/// about 1.9 cm/s where it is fastest. Measured 2026-12-11: 1.12 against 1.57 and 1.92 against
/// 4.40. (Keyed by the turn, the 8 m/s burst reads 0.16 cm/s: under the floor either way.)
#[test]
fn an_exact_stop_and_go_roll_passes() {
    for (peak, hz, interp) in [(8.0, 120, "linear"), (24.0, 612, "cubic")] {
        let c = stop_and_go(peak, hz, interp);
        let detail = |k: &str| c.detail.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).unwrap();
        let mean = 100.0 * 0.1 * peak as f32;
        assert!((detail("ground_speed_cm_s") - mean).abs() < 1e-3, "{peak}: {c:?}");
        // Under the mean's limit it would fail.
        assert!(c.value > ROLLING_CM_S.max(ROLLING_RATIO * mean), "{peak}: {c:?}");
        assert!(c.passed, "{peak}: {c:?}");
        // Where it is worst, the limit is the ratio's, of the hub's speed there.
        let hub = detail("hub_speed_cm_s");
        assert!(detail("limit_by_ratio") == 1.0 && (c.limit - ROLLING_RATIO * hub).abs() < 1e-4 && hub > 0.9 * 100.0 * peak as f32 - 100.0, "{peak}: {c:?}");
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
    assert!(c.passed && c.value < 0.5 * c.limit && (c.limit - ROLLING_RATIO * v).abs() < 1e-3 && detail(&c, "limit_by_ratio") == 1.0, "{c:?}");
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
    assert!((detail(&c, "hub_speed_cm_s") - ground).abs() < 1e-2 && (c.limit - ROLLING_RATIO * ground).abs() < 1e-3, "{c:?}");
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
    assert!(c.passed && c.limit == 1.0, "{c:?}");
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
