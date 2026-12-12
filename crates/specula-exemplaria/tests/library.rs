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
    ("scots_pine", None, 0x805c67431b2532bc),
    ("scots_pine", Some(0), 0x65e604fd38b35ec8),
    ("scots_pine", Some(1), 0x059b974e6bb1a5fb),
    ("scots_pine", Some(7), 0x9af150ed8d43ae77),
    ("red_maple", None, 0xab9d7d71521b1714),
    ("red_maple", Some(0), 0x3c5e2ce952ed0d0c),
    ("red_maple", Some(1), 0xcf25d0766e6d8a14),
    ("red_maple", Some(7), 0xf06dceed4755fc75),
    ("european_beech", None, 0xe3fbc9217025cfec),
    ("european_beech", Some(0), 0x4e4e233585d25bc1),
    ("european_beech", Some(1), 0x919fec811146a5a0),
    ("european_beech", Some(7), 0xa67259b50f55a106),
    ("weeping_willow", None, 0x41d42092a73629d9),
    ("weeping_willow", Some(0), 0x19e3eb16c30547ec),
    ("weeping_willow", Some(1), 0xe24ce931b028d166),
    ("weeping_willow", Some(7), 0xfcc7cae5458e8547),
    ("date_palm", None, 0xf55eafec29b72605),
    ("date_palm", Some(0), 0xd00a9435212831b7),
    ("date_palm", Some(1), 0xbbf7bc2eca8f528c),
    ("date_palm", Some(7), 0xe164de4523cf1913),
    ("umbrella_acacia", None, 0x1ab5310c50ca08c9),
    ("umbrella_acacia", Some(0), 0x5b4473654c70497b),
    ("umbrella_acacia", Some(1), 0xaafcbe3409abff5c),
    ("umbrella_acacia", Some(7), 0x049527f6ca6432cd),
    ("woodland_shrub", None, 0x8539b9d279640f26),
    ("woodland_shrub", Some(0), 0x1638edd7aa1934be),
    ("woodland_shrub", Some(1), 0x5fc677b84b1c962f),
    ("woodland_shrub", Some(7), 0x0ffe82753a442321),
    ("meadow_grass", None, 0x39653b5e7bd9deb1),
    ("meadow_grass", Some(0), 0x3a07129a5ea39a07),
    ("meadow_grass", Some(1), 0xfb8b7b71c7c978f6),
    ("meadow_grass", Some(7), 0x8d2129890ea05db4),
    ("tall_reed", None, 0x399a9c793a46a5a0),
    ("tall_reed", Some(0), 0xeed64a9f48defe56),
    ("tall_reed", Some(1), 0xeeec7cfb959c8294),
    ("tall_reed", Some(7), 0xcc7f0bb96b0cbbe3),
    ("forest_fern", None, 0x310ac1bc265da04d),
    ("forest_fern", Some(0), 0x17a10d522a3739b4),
    ("forest_fern", Some(1), 0x0e7999b7039b870d),
    ("forest_fern", Some(7), 0x230b1cca8a2638a7),
    ("wildflower", None, 0x782ce586b9768e69),
    ("wildflower", Some(0), 0xdf5f1bedad158951),
    ("wildflower", Some(1), 0x7f747e2340448a9b),
    ("wildflower", Some(7), 0xef67f03849eb82cd),
    ("ground_moss", None, 0xe3db3ecf2cd1c481),
    ("ground_moss", Some(0), 0xbbf46c2e68b46896),
    ("ground_moss", Some(1), 0xcdd22d587805c438),
    ("ground_moss", Some(7), 0xe1ca35d39f2c7b09),
    ("rolling_hills", None, 0x32097c06953a2e2f),
    ("rolling_hills", Some(0), 0x81e656cca3666133),
    ("rolling_hills", Some(1), 0xacd45dda13a9a60c),
    ("rolling_hills", Some(7), 0x9040a012e3563c95),
    ("river_valley", None, 0xbc2fd8735411056b),
    ("river_valley", Some(0), 0xd8ec111d4ca44117),
    ("river_valley", Some(1), 0xad497c99455164cb),
    ("river_valley", Some(7), 0xe2a7b20c040e2cdc),
    ("sand_dune", None, 0x55c6a6c4e29e18ab),
    ("sand_dune", Some(0), 0xa9a00194dc135066),
    ("sand_dune", Some(1), 0x6340035fb3551539),
    ("sand_dune", Some(7), 0x2b9df6efd0376a74),
    ("volcanic_cone", None, 0xe2af9d7569792c53),
    ("volcanic_cone", Some(0), 0x9bc3b801c19d5bd4),
    ("volcanic_cone", Some(1), 0xf82933224702ea19),
    ("volcanic_cone", Some(7), 0x8940ad6931faedc8),
    ("coastal_cliff", None, 0xc019f2723d6be890),
    ("coastal_cliff", Some(0), 0x89b77d4e0e6ef0c8),
    ("coastal_cliff", Some(1), 0x5577526c342ab194),
    ("coastal_cliff", Some(7), 0x55fbfe17c44d2919),
    ("calm_lake", None, 0x43e6c76196bc21e5),
    ("calm_lake", Some(0), 0xc058223ac4c8fb19),
    ("calm_lake", Some(1), 0x18f810ca28638dde),
    ("calm_lake", Some(7), 0x9a726aeda500869f),
    ("coastal_sea", None, 0xce23a4cd64f2bdb4),
    ("coastal_sea", Some(0), 0x8a6e22346133aa32),
    ("coastal_sea", Some(1), 0xd0f0d4bac7375aa0),
    ("coastal_sea", Some(7), 0x59eac73ed9aa5a48),
    ("storm_ocean", None, 0x515e1145bdd54490),
    ("storm_ocean", Some(0), 0xfefca66ed8152753),
    ("storm_ocean", Some(1), 0x402645938011694c),
    ("storm_ocean", Some(7), 0x29135165f3968ac1),
    ("mountain_river", None, 0xf03f6dbad8e468c7),
    ("mountain_river", Some(0), 0x5aae2b2265912765),
    ("mountain_river", Some(1), 0x002482eff8dfd644),
    ("mountain_river", Some(7), 0x85dc236c37c48280),
    ("waterfall", None, 0x07b8a6d3f0fa8ce7),
    ("waterfall", Some(0), 0x5b94c4c709e94a3b),
    ("waterfall", Some(1), 0xbb33ce9f48b36552),
    ("waterfall", Some(7), 0xe31bd96087d28879),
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
    for name in ["hand_cart", "small_car", "flatbed_truck"] {
        for seed in [None, Some(3), Some(77_777)] {
            assert_eq!(written(name, seed), written(name, seed), "{name} {seed:?}");
        }
    }
}
