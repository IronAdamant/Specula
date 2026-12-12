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
/// All 67 M6 Part 5 kinds (268 new rows) were added on 2026-12-12: Stage M (9 machine/skeleton
/// kinds, 36 rows), Stage Q (14 quadruped/reptile kinds, 56 rows), Stages C & B (4 chain/fish and
/// 4 bird kinds, 32 rows), Stages T2/P/L/H (7 trees, 5 plants, 5 landforms, 5 water bodies, 88
/// rows), Stage A (4 arthropod kinds, 16 rows), Stages F & H2 (6 biped/humanoid kinds, 24 rows),
/// and Stage W (4 winged kinds, 16 rows); none of the 32 existing rows moved.
/// The 12 Stage C/B/W kinds (48 rows: viper, eel, trout, shark, crow, eagle, duck, ostrich,
/// dragon, wyvern, bat, griffin) moved on 2026-12-12 (adversarial audit Track 3): `chain.rs` and
/// `bird.rs` switched from clamped `<1.6` `square` values to real superellipse exponents
/// (`1.85..2.70`) with flat bird toes (`0.580 * foot_rad`), larger ratite eyes, exact unit-vector
/// wing/leg/pec bones, and `winged.rs` fixed `griffin` `head_length` (`0.38`), membrane `LD3/FL`,
/// six-limb foreleg/tail unit lengths, grounding (`0.673`), and six-limb death topple angle;
/// none of the other 252 rows moved.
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
    // Stages C & B chains/fish & birds (added 2026-12-12; moved 2026-12-12 adversarial Track 3).
    ("viper", None, 0x247e460a31f8609c),
    ("viper", Some(1), 0x40542b9e1c00fd9d),
    ("viper", Some(7), 0x954d74a49c633f66),
    ("viper", Some(42), 0x1e281ce11ac85bb3),
    ("eel", None, 0x4f23e8f43ab5e15d),
    ("eel", Some(1), 0x6225916ad7cc81ad),
    ("eel", Some(7), 0x65038d6296174de9),
    ("eel", Some(42), 0xf555bb256b1eef9d),
    ("trout", None, 0x8d57f0a078b1fdcd),
    ("trout", Some(1), 0x1980519e41799076),
    ("trout", Some(7), 0x018024e3fd3aaeb2),
    ("trout", Some(42), 0x175ec5f20e6f6c6f),
    ("shark", None, 0xcef152cf8f86241d),
    ("shark", Some(1), 0xea0f7b77a5d871cd),
    ("shark", Some(7), 0x1bbb25aa058d7a8e),
    ("shark", Some(42), 0x101ba5345b584c29),
    ("crow", None, 0x582ffbc4fdf46d29),
    ("crow", Some(1), 0x15e1c93ef896f5c4),
    ("crow", Some(7), 0x43923d9c725c3cbe),
    ("crow", Some(42), 0xab1f7b0cc27293ae),
    ("eagle", None, 0x4d943077ed19f8a3),
    ("eagle", Some(1), 0xc7fd776c2b0668ec),
    ("eagle", Some(7), 0xcb47bc9fe2fe2f55),
    ("eagle", Some(42), 0x27af3aa3bf2a7917),
    ("duck", None, 0x14862d3c714d510b),
    ("duck", Some(1), 0xcfafbe93115832a8),
    ("duck", Some(7), 0xca890cc6c2e9422e),
    ("duck", Some(42), 0x06617e8d97a86e7f),
    ("ostrich", None, 0x7ead20abd1ce1457),
    ("ostrich", Some(1), 0xa3552aa85d932178),
    ("ostrich", Some(7), 0x12eb3caa19afce86),
    ("ostrich", Some(42), 0x9978db6f13bd97fc),
    // Stages T2, P, L, H trees, plants, landforms & water (added 2026-12-12).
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
    // Stage A arthropods (added 2026-12-12).
    ("ant", None, 0x4956ecbeefcae4e5),
    ("ant", Some(1), 0xd1b5b713be1b1768),
    ("ant", Some(7), 0x13960f48799de468),
    ("ant", Some(42), 0xa994573eaf66ce18),
    ("beetle", None, 0xfb2bcdb2cd6b7476),
    ("beetle", Some(1), 0x4932e3a3ae0df438),
    ("beetle", Some(7), 0x3848c1fa84721f55),
    ("beetle", Some(42), 0x18ba6ee10f370142),
    ("spider", None, 0xdafa33f426f04f9d),
    ("spider", Some(1), 0xa25a12b74f5db80e),
    ("spider", Some(7), 0x437b8cf31c68e03e),
    ("spider", Some(42), 0x9a7f19dda3735986),
    ("crab", None, 0xaf8202cf64185664),
    ("crab", Some(1), 0x31eb8385259d6364),
    ("crab", Some(7), 0x80fee7f0160f0285),
    ("crab", Some(42), 0x1ef5bd1dc2b8855a),
    // Stage F + H2 biped people & derived humanoids (added 2026-12-12).
    ("villager", None, 0x7d75e8c268497cb5),
    ("villager", Some(1), 0x8c0e99962893055d),
    ("villager", Some(7), 0x6d89474fcc738ca4),
    ("villager", Some(42), 0xf7978a838655c6c8),
    ("soldier", None, 0x26c152738bd84818),
    ("soldier", Some(1), 0x70f09a9c53f2d1e1),
    ("soldier", Some(7), 0x0359c4c4f7832d3b),
    ("soldier", Some(42), 0x68de2d104d867803),
    ("elder", None, 0xc5e7075b90bd558b),
    ("elder", Some(1), 0x9929bc127ab1b029),
    ("elder", Some(7), 0x43df6acc49e773c4),
    ("elder", Some(42), 0x8a5cda7d76d37a4a),
    ("zombie", None, 0x2a85b01b4f540f1a),
    ("zombie", Some(1), 0x44202c542d1dda1e),
    ("zombie", Some(7), 0x56a7de9c73d40513),
    ("zombie", Some(42), 0xa76a5051cdb7346a),
    ("humanoid_robot", None, 0xe05feb7180ebbadd),
    ("humanoid_robot", Some(1), 0x2c3bac2711443238),
    ("humanoid_robot", Some(7), 0x758b7881281689ee),
    ("humanoid_robot", Some(42), 0xd9903b73a1822a40),
    ("humanoid_alien", None, 0xfbf4c47b22f837bb),
    ("humanoid_alien", Some(1), 0xf040dd2036260696),
    ("humanoid_alien", Some(7), 0x9730db963e29f4ff),
    ("humanoid_alien", Some(42), 0x8cccf35b4be62497),
    // Stage W winged & fantasy creatures (added 2026-12-12; moved 2026-12-12 adversarial Track 3).
    ("dragon", None, 0x1e591b28b07c79d2),
    ("dragon", Some(1), 0x06796189d247e6fb),
    ("dragon", Some(7), 0x694680c006932245),
    ("dragon", Some(42), 0xac10c5839b6d4fe1),
    ("wyvern", None, 0xa08bfa170e55853e),
    ("wyvern", Some(1), 0x2acb920ae1183f4e),
    ("wyvern", Some(7), 0xed10d467d8148d27),
    ("wyvern", Some(42), 0x765b1a7db6a8f6ca),
    ("bat", None, 0x5ebc0704225f9681),
    ("bat", Some(1), 0x6a831b9935d72a50),
    ("bat", Some(7), 0x40e43d5bee6c52b0),
    ("bat", Some(42), 0x4df1ca84981e3e3c),
    ("griffin", None, 0xb1fbacfe91c6dbda),
    ("griffin", Some(1), 0xac88728a1cd8bad3),
    ("griffin", Some(7), 0xa76ac379f580874d),
    ("griffin", Some(42), 0x84e12f75001d77f5),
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
        "dragon",
        "wyvern",
        "bat",
        "griffin",
    ] {
        for seed in [None, Some(3), Some(77_777)] {
            assert_eq!(written(name, seed), written(name, seed), "{name} {seed:?}");
        }
    }
}
