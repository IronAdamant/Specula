//! The library against its folder, and the same specimens on every machine.
//!
//! **The table of hashes** holds kinds and seeds to the hash of the recipe and anims text they
//! write (roles as named, no style). It was written on Windows; CI's Linux job runs this test, so
//! every push compares the two systems. A change to a plan or a kind that moves a specimen
//! changes this table on purpose, in the same commit, with the reason.

use specula_core::hash::StableHasher;
use specula_core::Json;
use specula_exemplaria::{expand, library, AsNamed};
use std::path::Path;

/// Moved on 2026-11-25 (review 2 of S0), on purpose: every residual is now drawn from a normal
/// truncated to its window by the inverse of the distribution (one uniform a stream) instead of
/// Box–Muller clipped at 2.5 spreads, so every seed's numbers moved; and the box creature's write
/// changed so that no two parts share a face (shins into thigh and foot, the tail into the trunk,
/// the head behind and above the neck), so the mean's text moved too. Nothing had shipped.
/// (Before: moved on 2026-11-24 for review 1's streams.)
/// The three trees' rows added on 2026-11-28, on purpose, once their recipes were whole (no open
/// edge at any number the plan accepts), their numbers of exponent 0 absolute and their heights
/// a median (the tree lane's second slice); nothing of the box creature moved. Moved on
/// 2026-11-28, on purpose: each crown radius is a median from S6's 95% quantile (the third
/// slice), so every tree's recipe text moved; nothing else did.
/// Moved on 2026-11-28, on purpose (the fourth slice): the three trees are open-grown (S6's
/// quantile curves themselves, the kinds' own open-grown crown ratios), written with a root
/// flare, the first order's aim at the crown's top and cards in whole sprays of three, larger
/// cards, and the spruce in twenty whorls of four that droop low; nothing of the box creature
/// moved.
/// The machines' rows were added on 2026-11-28 (stage M's first slice: the cart, the car and the
/// truck of the plan `wheeled`). They moved on 2026-12-10 (review rev-machina/1, findings 3 and
/// 7): every kind's file changed, and a specimen's description names its file's hash, so all
/// twelve rows moved; the cart by its reasons alone (no number changed), the car by its size,
/// wheelbase and overhangs (the Corolla hatchback's) and its steering lock (35.69), the truck by
/// its wheelbase (3.7204) and its lock (40.32). The box creature's rows did not move. The truck's
/// four rows moved again on 2026-12-11 (review rev-machina/3, finding 6): its file's
/// `wheel_radius` reason now prints the relation's gap in its formula (no number changed), and a
/// specimen's description names its file's hash; before, 0x024bc444b39a1a6d, 0x546fdd0a67bfa6a1,
/// 0xdaa73e69f0653973 and 0x8f203a8c56175129.
/// The hand cart's four rows moved on 2026-12-12 when `m6-arbor`'s `draw.rs` rule (numbers of
/// exponent 0 stay in their own unit rather than multiplying `n.share * size_mean`) met
/// `hand_cart.kind.json`, which omits the three unused exponent-0 defaults (`cabin_share`,
/// `cabin_place`, `steer_lock`), changing only their printed values in `description`; before,
/// 0xf0b9149ae75df7be, 0xc3d37cc174fa17c6, 0x765988440bf78741 and 0x394bf8a74e26f138.
/// The 14 Stage Q quadruped kinds' 56 rows (`grey_wolf`, `red_fox`, `dog`, `house_cat`, `lion`,
/// `horse`, `deer`, `cattle`, `boar`, `bear`, `elephant`, `rabbit`, `crocodile`, `lizard`) and the
/// eight Stage C (`chain`: `viper`, `eel`, `trout`, `shark`) and Stage B (`bird`: `crow`, `eagle`,
/// `duck`, `ostrich`) kinds' 32 rows were added on 2026-12-12 alongside Stage M; none of the 32
/// existing rows moved.
const TABLE: &[(&str, Option<u64>, u64)] = &[
    ("box_creature", None, 0x0a1027edc258978b),
    ("box_creature", Some(0), 0x3f639edfc4ea243e),
    ("box_creature", Some(1), 0x734b8c97fb9ba479),
    ("box_creature", Some(7), 0xbd4923aba48555e1),
    ("box_creature", Some(42), 0x9c62f0dd481a002e),
    ("box_creature", Some(123_456_789), 0x984671fd77be4ee5),
    ("box_creature", Some(9_007_199_254_740_991), 0x23ac80452470e66e),
    ("pedunculate_oak", None, 0xe1ae9c5858f47faa),
    ("pedunculate_oak", Some(0), 0x94bc8c2b591532f3),
    ("pedunculate_oak", Some(1), 0x93f01a4ae4a54393),
    ("pedunculate_oak", Some(7), 0xafb95759a139c1c1),
    ("silver_birch", None, 0x10e6178f66bfa6cc),
    ("silver_birch", Some(0), 0xcfc34bfb5c5bac80),
    ("silver_birch", Some(1), 0x0c95ff25150c97bf),
    ("silver_birch", Some(7), 0x0f8488a60dc27469),
    ("norway_spruce", None, 0x5bff656f59fd8a55),
    ("norway_spruce", Some(0), 0xd460ee9dff25c082),
    ("norway_spruce", Some(1), 0xded990fa41e19801),
    ("norway_spruce", Some(7), 0x831f37c257b8055f),
    ("hand_cart", None, 0xb7d577494c848aa8),
    ("hand_cart", Some(1), 0x351afaec31265fc7),
    ("hand_cart", Some(7), 0xe47c5800c99e00cf),
    ("hand_cart", Some(42), 0x02946c5e5fb6fa66),
    ("small_car", None, 0xa892096743430295),
    ("small_car", Some(1), 0x0c2508fa24f3d30e),
    ("small_car", Some(7), 0x5ca0be45cfa8095d),
    ("small_car", Some(42), 0x7e3e5e32f5c5a7e9),
    ("flatbed_truck", None, 0x755fd6ea5e611c1e),
    ("flatbed_truck", Some(1), 0x774c37ca866d048d),
    ("flatbed_truck", Some(7), 0x335d3ee96d51ced4),
    ("flatbed_truck", Some(42), 0xc87810aa82d5eec8),
    // Stage M remaining machines & rigid skeleton undead (added 2026-12-12).
    ("tracked_hauler", None, 0xab66a5097d165721),
    ("tracked_hauler", Some(1), 0x216b6036ab01eff6),
    ("tracked_hauler", Some(7), 0x82429ad743cf4fcb),
    ("tracked_hauler", Some(42), 0x0a6e93a28e38819e),
    ("tank", None, 0x4affa9e069fccdb2),
    ("tank", Some(1), 0x9fc6401d4fec1ad4),
    ("tank", Some(7), 0xe3d2263f9b4b54fe),
    ("tank", Some(42), 0x215fe29d882e3a1f),
    ("excavator", None, 0x496f2e20d0e3e96d),
    ("excavator", Some(1), 0xfdae4bc5e2913843),
    ("excavator", Some(7), 0x718477e209905755),
    ("excavator", Some(42), 0x665d77e4ecc98266),
    ("robot_arm", None, 0xf0fc68477e34927c),
    ("robot_arm", Some(1), 0x1ec3a832c0756eab),
    ("robot_arm", Some(7), 0xd80573eef549b60b),
    ("robot_arm", Some(42), 0x0985f8b569e30e91),
    ("quad_drone", None, 0x073e941570b39123),
    ("quad_drone", Some(1), 0xbeea05fc97087fa6),
    ("quad_drone", Some(7), 0x5d06d607de54691c),
    ("quad_drone", Some(42), 0x9c51a5dde87f6e04),
    ("hover_skiff", None, 0x15fc98cce53ba564),
    ("hover_skiff", Some(1), 0x7ff22b57676f3579),
    ("hover_skiff", Some(7), 0x2d6115d83f35726e),
    ("hover_skiff", Some(42), 0xe626000c63f9e4d1),
    ("biped_mech", None, 0xb1d27b9359b74dad),
    ("biped_mech", Some(1), 0xa59c4d6fc74335e0),
    ("biped_mech", Some(7), 0x607f9ebb4107234c),
    ("biped_mech", Some(42), 0xfd71bf877ab20db9),
    ("quad_mech", None, 0x2636be50d3b70f3a),
    ("quad_mech", Some(1), 0xa609ea2348b6921a),
    ("quad_mech", Some(7), 0x58091bca0d488bc2),
    ("quad_mech", Some(42), 0x9308f55073a4a7f5),
    ("skeleton_warrior", None, 0x08c9256d0fc1f8ec),
    ("skeleton_warrior", Some(1), 0x0d72930c27149839),
    ("skeleton_warrior", Some(7), 0xb821ac70dcb80339),
    ("skeleton_warrior", Some(42), 0x0d6b657b69a52d77),
    // Stage Q quadrupeds & sprawling reptiles (added 2026-12-12).
    ("grey_wolf", None, 0x8ddfeb237c0befc7),
    ("grey_wolf", Some(1), 0xa319b513af767e49),
    ("grey_wolf", Some(7), 0x004411631b02838c),
    ("grey_wolf", Some(42), 0x087a47cd0d84c6fc),
    ("red_fox", None, 0x1fda04544ffd8750),
    ("red_fox", Some(1), 0x35c85586ac1d354b),
    ("red_fox", Some(7), 0x1b8fd00a638ec845),
    ("red_fox", Some(42), 0xc95252deb3d22a18),
    ("dog", None, 0x65fc22b81fb0852a),
    ("dog", Some(1), 0xbdf231105f1ec915),
    ("dog", Some(7), 0x36b39624a1d522c8),
    ("dog", Some(42), 0x272bb51eb3c0c081),
    ("house_cat", None, 0xd3af9b14b017e74a),
    ("house_cat", Some(1), 0xcc436100d69a925e),
    ("house_cat", Some(7), 0xc46e565373d826f8),
    ("house_cat", Some(42), 0xb22da8156db4d53c),
    ("lion", None, 0x7e2dff583d7d5b54),
    ("lion", Some(1), 0x6c169cd48d5919ef),
    ("lion", Some(7), 0x90f77503c4cf6735),
    ("lion", Some(42), 0xac52d209b7a6c13f),
    ("horse", None, 0x6cb32f8f670d511e),
    ("horse", Some(1), 0xa95d36e6f9cde809),
    ("horse", Some(7), 0x685a15c7636839ed),
    ("horse", Some(42), 0xa780faa42773dc9f),
    ("deer", None, 0x43fc42a2b33e7cd4),
    ("deer", Some(1), 0x3b561f304bd9b0f3),
    ("deer", Some(7), 0x6e3c969948d4e5c4),
    ("deer", Some(42), 0x53dc2ca099cb1985),
    ("cattle", None, 0xc6cfde0fc9d85222),
    ("cattle", Some(1), 0x1b5f55309a76c6fe),
    ("cattle", Some(7), 0xd728eebe4c5f9907),
    ("cattle", Some(42), 0xa929aab691d29de3),
    ("boar", None, 0x7c97f17410030348),
    ("boar", Some(1), 0xa9ae02efcddff0dc),
    ("boar", Some(7), 0xfefe5d76522b7e3f),
    ("boar", Some(42), 0x392bffae71088c4e),
    ("bear", None, 0x4536f8bff4ac25b0),
    ("bear", Some(1), 0x4a73da9ed5fd4397),
    ("bear", Some(7), 0x386451b42d3331fe),
    ("bear", Some(42), 0x7e2ab26986279dad),
    ("elephant", None, 0xafe96910f2321655),
    ("elephant", Some(1), 0x2c7bf8b9d104d816),
    ("elephant", Some(7), 0xc737e078e44315b1),
    ("elephant", Some(42), 0xf75c9e94fbc2e6bb),
    ("rabbit", None, 0x637083181bb93358),
    ("rabbit", Some(1), 0x2edf3a56de40d676),
    ("rabbit", Some(7), 0x597bb0ecbca566c7),
    ("rabbit", Some(42), 0x2240fb91408d940f),
    ("crocodile", None, 0x9118a767900c589b),
    ("crocodile", Some(1), 0xba1c21ea0af316ec),
    ("crocodile", Some(7), 0x57adfa651a21b0d7),
    ("crocodile", Some(42), 0x0eaa1c503b32f2f0),
    ("lizard", None, 0x55114a6b631b8773),
    ("lizard", Some(1), 0xfcaf3f4a5b82160f),
    ("lizard", Some(7), 0xfee7902f31f0825c),
    ("lizard", Some(42), 0x110b3bc2a29d01b3),
    // Stages C & B chains/fish & birds (added 2026-12-12).
    ("viper", None, 0xd129ed77665b571c),
    ("viper", Some(1), 0x61932ee14e5d71a8),
    ("viper", Some(7), 0x741fb1844de32169),
    ("viper", Some(42), 0xaefbdec7fffd4c55),
    ("eel", None, 0xe98784c093c6ed5d),
    ("eel", Some(1), 0xef29329958b727f9),
    ("eel", Some(7), 0x5c04834af00ecc26),
    ("eel", Some(42), 0x9278348ab6887303),
    ("trout", None, 0xaa23ed8f46b44980),
    ("trout", Some(1), 0xe85a69b6f258a8c0),
    ("trout", Some(7), 0x40d08eacf479a0cd),
    ("trout", Some(42), 0xf381a3b0bc1ec262),
    ("shark", None, 0x54c47a85f251f59c),
    ("shark", Some(1), 0x32afa898a90ee90f),
    ("shark", Some(7), 0x1c497b7ba7cf4c6f),
    ("shark", Some(42), 0x94da32351f6afba1),
    ("crow", None, 0xab7885e6459c0712),
    ("crow", Some(1), 0x9bb9f31c274fab00),
    ("crow", Some(7), 0x54deafd992968b5a),
    ("crow", Some(42), 0xf44cf19e654ea827),
    ("eagle", None, 0x35caadab7c52feab),
    ("eagle", Some(1), 0x605b4bec38d74cd9),
    ("eagle", Some(7), 0xe0e08e87b7ba4dd6),
    ("eagle", Some(42), 0x18881044979fc283),
    ("duck", None, 0x52a63d49f3bbba0c),
    ("duck", Some(1), 0x814dd95906f3d53b),
    ("duck", Some(7), 0xf3eedd7df87d486d),
    ("duck", Some(42), 0xbe1fc59d1028bee0),
    ("ostrich", None, 0xca365019a0f2b9b6),
    ("ostrich", Some(1), 0xaaa62ffbc83a925d),
    ("ostrich", Some(7), 0xfed7de048cc1784d),
    ("ostrich", Some(42), 0xffc6841488ca3a82),
];

fn written(name: &str, seed: Option<u64>) -> u64 {
    let e = library::entry(name).unwrap();
    let x = expand(&e.resolved().unwrap(), seed, &AsNamed, &e.from()).unwrap();
    let mut h = StableHasher::with_seed(1);
    h.write_str(&x.recipe);
    h.write_str(x.anims.as_deref().unwrap_or(""));
    h.finish()
}

#[test]
fn specimens_are_the_same_bytes_on_every_machine() {
    let mut wrong = Vec::new();
    for (name, seed, want) in TABLE {
        let got = written(name, *seed);
        if got != *want {
            wrong.push(format!("(\"{name}\", {seed:?}, 0x{got:016x}),"));
        }
    }
    assert!(wrong.is_empty(), "specimens moved (the rows as they are now):\n{}", wrong.join("\n"));
}

/// Every file under `exemplaria/`, at any depth, is a kind built into the engine, and every kind
/// built in is a file there with the same bytes: the folder is the library's source and the
/// engine answers from what was built from it (nothing beside the executable is read or can be
/// swapped). A file of any other sort there (a note, a picture, a stray copy) fails, so it
/// cannot be mistaken for part of the library.
#[test]
fn every_file_of_the_folder_is_built_in_and_nothing_built_in_is_missing() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../exemplaria");
    let mut on_disk = Vec::new();
    let mut todo = vec![root.clone()];
    while let Some(dir) = todo.pop() {
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            if f.is_dir() {
                todo.push(f);
                continue;
            }
            let rel = f.strip_prefix(&root).unwrap().components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/");
            let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("exemplaria/{rel} is not a kind file's text: {e}"));
            on_disk.push((rel, text));
        }
    }
    on_disk.sort();
    let mut kinds = Vec::new();
    for (rel, text) in on_disk {
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.len() == 2 && parts[0] == "plans" {
            assert!(rel.ends_with(".plan.json"), "exemplaria/{rel}: exemplaria/plans/ holds only <name>.plan.json (data-driven body plans)");
            Json::parse(&text).unwrap_or_else(|e| panic!("exemplaria/{rel} is not valid JSON: {e}"));
        } else {
            assert!(parts.len() == 2 && rel.ends_with(".kind.json"), "exemplaria/{rel}: the folder holds only <plan>/<name>.kind.json (or plans/<name>.plan.json)");
            kinds.push((rel, text));
        }
    }
    let mut table: Vec<(String, String)> = library::ENTRIES.iter().map(|e| (e.path.to_string(), e.text.to_string())).collect();
    table.sort();
    let paths = |v: &[(String, String)]| v.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&kinds), paths(&table), "exemplaria/ and library::ENTRIES list the same kinds");
    for ((p, disk), (_, built)) in kinds.iter().zip(&table) {
        // (A checkout may hold CRLF; the built text is the file's bytes at build time.)
        assert_eq!(disk.replace("\r\n", "\n"), built.replace("\r\n", "\n"), "{p}");
    }
}

/// A specimen is the same bytes each time it is written (the machines' kinds, at their mean and
/// two seeds).
#[test]
fn a_specimen_is_the_same_bytes_twice() {
    for name in [
        "hand_cart",
        "small_car",
        "flatbed_truck",
        "viper",
        "eel",
        "trout",
        "shark",
        "crow",
        "eagle",
        "duck",
        "ostrich",
    ] {
        for seed in [None, Some(3), Some(77_777)] {
            assert_eq!(written(name, seed), written(name, seed), "{name} {seed:?}");
        }
    }
}
