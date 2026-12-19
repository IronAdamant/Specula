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
/// six-limb foreleg/tail unit lengths, grounding (`0.673`), and six-limb death topple angle.
/// Sixteen Stage M rows moved on 2026-12-12 (adversarial audit Track 4): `excavator` exact unit-
/// vector `boom`/`stick` lengths in `plans/arm.rs`, `biped_mech` exact `forearm` length +
/// `"pattern"`/`"froude"` gait metadata in `plans/walker.rs`, `quad_mech` `"pattern"`/`"froude"`
/// gait metadata in `plans/walker.rs`, and `skeleton_warrior` `"pattern"`/`"froude"` gait
/// metadata in `plans/skeleton.rs` so `footfalls` and `stride` execute non-skipped.
/// Wave 1A Track B (`p6-fix-fauna`, 2026-12-13): added 16 Stage Q rows (`tiger`, `leopard`,
/// `pig`, `rat` -> 78 kinds, 315 rows) and intentionally re-pinned 44 non-`biped` rows:
/// `grey_wolf` (N8: unified fore/hind legs on Samuels 2013 C1 §1.13a), `boar` (removed `"pig"`
/// alias collision), `bear` and `elephant` (N11: C2 §3 non-cursorial `2.7*Fr^0.28` and elephant
/// `2.0*Fr^0.175` stride laws), `spider` (N5: filed tarantula C7 1.15-1.17 segment shares),
/// `meadow_grass` (Stage P: `levels.near: 6`), and the five `water` kinds (N10: Beaufort derived
/// from `wind_speed` and `storm_ocean` `"preset:open_sea"`). All 24 `biped` rows stayed untouched.
/// M6 Part 11b (2026-12-16, Lane C creature anatomy & `pilus` hair/fur): intentionally re-pinned
/// 108 rows across the 27 modified kinds (18 Stage Q quadrupeds, 4 Stage B birds, `humanoid_robot`,
/// and 4 Stage W winged creatures):
/// - Stage Q (`quadruped.rs`, 72 rows): C11 musculature contours (`dorsal_crest`, `ventral_keel`,
///   `flank_tuck`, `shoulder_flare`, `haunch_swell`), landmark-anchored `pilus` manes and tail
///   plumes on `lion` (replacing inflated `"claw"` neck tube) and `horse` (`"center"` dorsal crest
///   mane + longer flowing tail plume + deeper equine jowl), broad-skull lateral eye margin so
///   `lion` eyes emerge cleanly outside the cranium, rounded rear croup taper on `bear`, anatomical
///   lower-mandible `jaw` placement, non-folding upper-leg patch exits (100% ray-parity bone-inside-
///   mesh containment), and digitigrade/plantigrade sole centering (`|min_y| <= 0.40 mm`).
/// - Stage B (`bird.rs`, 16 rows): separated upper/lower openable beaks with closed oral cavities
///   (`b.mouth("jaw", 15, 18, 4, ...)`), avian sternum keel & asymmetric wing airfoil stations,
///   non-folding thigh exit (`duck`/`ostrich`), monotonic S-neck framing (`ostrich`), and per-form
///   sole grounding (`|min_y| <= 0.40 mm`).
/// - Stage F/H2 (`biped.rs`, 4 rows — `humanoid_robot` only): closed chin-guard / helmet overlap and
///   added `clavicle_strut_l/r` connecting shoulders solidly into the chest cuirass (fleshed bipeds
///   untouched).
/// - Stage W (`winged.rs`, 16 rows): `griffin` separated hooked beak + closed oral cavity
///   (`b.mouth("jaw", 17, 20, 4, ...)`), pectoral keel / dorsal crest / haunch contours, asymmetric
///   wing airfoil stations, midfoot paw pads enclosing foot/paw bones (`100%` containment), and
///   sole grounding (`|min_y| <= 0.39 mm`).
///
/// All other 51 kinds (207 rows) remained byte-for-byte unchanged.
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
    ("excavator", None, 0x7ac2f6eb5ce6f7a7),
    ("excavator", Some(1), 0x7131c93962e81716),
    ("excavator", Some(7), 0x37b8b2748db780b9),
    ("excavator", Some(42), 0xca258f260acedb9b),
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
    ("biped_mech", None, 0xe856162ed0b31284),
    ("biped_mech", Some(1), 0xe8b66a458d951190),
    ("biped_mech", Some(7), 0x8bbb8c08db1dd2bf),
    ("biped_mech", Some(42), 0x7fca4d2448989d23),
    ("quad_mech", None, 0x229a9d976717d8a6),
    ("quad_mech", Some(1), 0xb95ee52f9781ace4),
    ("quad_mech", Some(7), 0x7199ded1fbfae269),
    ("quad_mech", Some(42), 0x015624ccda0be5d3),
    ("skeleton_warrior", None, 0x3a59263e39d60c84),
    ("skeleton_warrior", Some(1), 0x7c28420bc55b3a1e),
    ("skeleton_warrior", Some(7), 0x81a53aa21ca59e9c),
    ("skeleton_warrior", Some(42), 0x034d458fa7a7c15b),
    // Stage Q quadrupeds & sprawling reptiles (re-pinned 2026-12-19: Quadruped Form Mend — head_rows, shoulder blades, limb masses, pasterns/toes, jaw containment, equine tail clearance).
    ("grey_wolf", None, 0x1802aec7d60a5cf3),
    ("grey_wolf", Some(1), 0xcff33238a500aa93),
    ("grey_wolf", Some(7), 0xd410834723da2a24),
    ("grey_wolf", Some(42), 0x7d26b6f59387daf4),
    ("red_fox", None, 0xcd9ecb81223a7d01),
    ("red_fox", Some(1), 0xb6686ead6ea6f90b),
    ("red_fox", Some(7), 0xb4e247c8e97adef8),
    ("red_fox", Some(42), 0x24028d9aa34779b4),
    ("dog", None, 0xe5887abdfdca8501),
    ("dog", Some(1), 0x881d4e96a7ebb289),
    ("dog", Some(7), 0x58376fecadc2cbfc),
    ("dog", Some(42), 0x6cb01d58f10aac76),
    ("house_cat", None, 0x6474da210b3ef37d),
    ("house_cat", Some(1), 0xad291a5198b7c3e3),
    ("house_cat", Some(7), 0xe9312a3b91d97b3d),
    ("house_cat", Some(42), 0x423605997f01aad2),
    ("lion", None, 0x7bc9c932b4627a6e),
    ("lion", Some(1), 0xd8168b85bac2abde),
    ("lion", Some(7), 0xe5bd02f2aba6ba5e),
    ("lion", Some(42), 0x5d71cbd75363f63f),
    ("tiger", None, 0xa1c1b59df02fa640),
    ("tiger", Some(1), 0xc293e99681b61748),
    ("tiger", Some(7), 0x4b6552f4426331f1),
    ("tiger", Some(42), 0xf849c3717d79308d),
    ("leopard", None, 0xd7a5b240df7e611b),
    ("leopard", Some(1), 0xb1692d6be7268dac),
    ("leopard", Some(7), 0x960093e058859aa5),
    ("leopard", Some(42), 0x2572870be13b3926),
    ("horse", None, 0xb78a40758ce4760f),
    ("horse", Some(1), 0x0afed5f98b1dee3e),
    ("horse", Some(7), 0xec19ff52beb1ad0b),
    ("horse", Some(42), 0x454ea340dfe181eb),
    ("deer", None, 0x571f768e1786a3a7),
    ("deer", Some(1), 0x8ac8103205fd5e9e),
    ("deer", Some(7), 0xce364714d16f4d5a),
    ("deer", Some(42), 0x613c0a87e91d1237),
    ("cattle", None, 0x912f9c29f69bb2e0),
    ("cattle", Some(1), 0xcc42455e340abf21),
    ("cattle", Some(7), 0xb64b01b494ad6531),
    ("cattle", Some(42), 0x7a1d19a48a4aee94),
    ("boar", None, 0x1d6897c28bba8b8f),
    ("boar", Some(1), 0x3e213328175fc72c),
    ("boar", Some(7), 0x0bc321d0974ddbcd),
    ("boar", Some(42), 0x638131fe39f31b2c),
    ("pig", None, 0xbab3376caa3ee61f),
    ("pig", Some(1), 0x03ea4137280d053b),
    ("pig", Some(7), 0x3a593ddd47fce0c3),
    ("pig", Some(42), 0xc0f7bbe05040cf3c),
    ("bear", None, 0x69df5abf3a6a825a),
    ("bear", Some(1), 0xe93b750ebae95c47),
    ("bear", Some(7), 0x6c52f6f10b9ccf65),
    ("bear", Some(42), 0xb7c293750e4c9450),
    ("elephant", None, 0x6fdba3228b40bccc),
    ("elephant", Some(1), 0xbfb9822450b11c37),
    ("elephant", Some(7), 0xede06cb7a88ac4a6),
    ("elephant", Some(42), 0x013543fa2d200b5c),
    ("rabbit", None, 0xe0cacce2a04755a8),
    ("rabbit", Some(1), 0xb6318aff2a60d7ce),
    ("rabbit", Some(7), 0x05c97987ccca443c),
    ("rabbit", Some(42), 0x4a37c454642ef4be),
    ("rat", None, 0x676a752126ac68cc),
    ("rat", Some(1), 0xee23306173eeb114),
    ("rat", Some(7), 0xf70f1a358a852f13),
    ("rat", Some(42), 0x49cbd6bed8b430bc),
    ("crocodile", None, 0x485932fccacbb3a4),
    ("crocodile", Some(1), 0x18a22fa8d2ce5257),
    ("crocodile", Some(7), 0xfa0ab7f39b5ba992),
    ("crocodile", Some(42), 0xf7ce97dca1732b02),
    ("lizard", None, 0xfb5a53b94facfc1f),
    ("lizard", Some(1), 0x00d3b61505271efc),
    ("lizard", Some(7), 0x9d3af7dbb6096234),
    ("lizard", Some(42), 0x7a5551ad24fa25da),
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
    ("crow", None, 0x724468ae59fd814f),
    ("crow", Some(1), 0xffac8b9a8650b615),
    ("crow", Some(7), 0x59f2c48a8e7f8ffa),
    ("crow", Some(42), 0xe1708c0a65cb3e60),
    ("eagle", None, 0xcfb1d9c1990154f5),
    ("eagle", Some(1), 0x2822e09e56c3616c),
    ("eagle", Some(7), 0x2746a10d7486dec0),
    ("eagle", Some(42), 0xa11236d9befc4b42),
    ("duck", None, 0x8f000f0285cfb315),
    ("duck", Some(1), 0x65ad909e31782413),
    ("duck", Some(7), 0x4fd57da385865aab),
    ("duck", Some(42), 0xc980052f15fb3243),
    ("ostrich", None, 0x7009ecc397e3b578),
    ("ostrich", Some(1), 0xc8fa67eddde87115),
    ("ostrich", Some(7), 0x2bb9a1620dc5473c),
    ("ostrich", Some(42), 0x2a43f32caf273efa),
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
    ("meadow_grass", None, 0x176c680d704560e5),
    ("meadow_grass", Some(0), 0xb378048df1e330db),
    ("meadow_grass", Some(1), 0x071f6e5de2c5baeb),
    ("meadow_grass", Some(7), 0x0e1d2cbc486c5a02),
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
    ("calm_lake", None, 0x306cefd3c0012b37),
    ("calm_lake", Some(0), 0xf5047a0e626838a2),
    ("calm_lake", Some(1), 0x857abe6b7f778fa4),
    ("calm_lake", Some(7), 0x154c1023dfd42917),
    ("coastal_sea", None, 0xb84cc9f767fe4043),
    ("coastal_sea", Some(0), 0x121cfb4117c34fda),
    ("coastal_sea", Some(1), 0xebbebca0845ce3ba),
    ("coastal_sea", Some(7), 0x4c23c4c47823660a),
    ("storm_ocean", None, 0x5957cda9ede7376e),
    ("storm_ocean", Some(0), 0x8777d64b74e116a8),
    ("storm_ocean", Some(1), 0xb43d415afdfbe0c9),
    ("storm_ocean", Some(7), 0xfd26b3abcebdb28a),
    ("mountain_river", None, 0x3d717b5f0669c274),
    ("mountain_river", Some(0), 0x61ef3238f1f455f0),
    ("mountain_river", Some(1), 0x0f25454d193e27bf),
    ("mountain_river", Some(7), 0x005d3f3c2e062368),
    ("waterfall", None, 0x85786b25d5f3d570),
    ("waterfall", Some(0), 0xd6c2adac7d2c8d65),
    ("waterfall", Some(1), 0x641210ff939a1d2c),
    ("waterfall", Some(7), 0x5d4283a2e8e666a7),
    // Stage A arthropods (added 2026-12-12).
    ("ant", None, 0x1957089f743c589f),
    ("ant", Some(1), 0x72c4279f7b1276b5),
    ("ant", Some(7), 0x57aecb3d4782c8dc),
    ("ant", Some(42), 0x13c4e7075f6e9702),
    ("beetle", None, 0x60c5476c9e1cf813),
    ("beetle", Some(1), 0xa1b40aa076bffd77),
    ("beetle", Some(7), 0x435550063cee8baf),
    ("beetle", Some(42), 0x9bec2b5bfbd56c81),
    ("spider", None, 0xf011c175bdd99131),
    ("spider", Some(1), 0xec1daa898c9d2580),
    ("spider", Some(7), 0xe5410d574d1c54b5),
    ("spider", Some(42), 0xfe62019c710adc6b),
    ("crab", None, 0xaf8202cf64185664),
    ("crab", Some(1), 0x31eb8385259d6364),
    ("crab", Some(7), 0x80fee7f0160f0285),
    ("crab", Some(42), 0x1ef5bd1dc2b8855a),
    // Stage F + H2 biped people & derived humanoids (human bipeds re-pinned 2026-12-19: levels.near 16000 -> 24000 for post-head-mend 22,224-tri subdiv-1 mesh).
    ("villager", None, 0x215f9d69f485be35),
    ("villager", Some(1), 0xfde90a407e3a2aaf),
    ("villager", Some(7), 0x77b1a632232ce40d),
    ("villager", Some(42), 0x4fdfbf47b9b132ee),
    ("soldier", None, 0x90901c686b0fa988),
    ("soldier", Some(1), 0x2f377bd58f45de46),
    ("soldier", Some(7), 0x1b6e9cd64c0947bb),
    ("soldier", Some(42), 0x02f18f80340fd0aa),
    ("elder", None, 0xa639401a9dce5659),
    ("elder", Some(1), 0x55cbd872e920b045),
    ("elder", Some(7), 0x2b1c18b22d53c4c3),
    ("elder", Some(42), 0x4edd75768f74cfed),
    ("zombie", None, 0xd02b1321edf3a9c9),
    ("zombie", Some(1), 0xd1ec625443f30cab),
    ("zombie", Some(7), 0x3b19524bfa782d1b),
    ("zombie", Some(42), 0x3af34d8f3759bbb7),
    ("humanoid_robot", None, 0xe11f0928b755acf7),
    ("humanoid_robot", Some(1), 0xdb95265615c37c9a),
    ("humanoid_robot", Some(7), 0x6bb86152c0eb04e2),
    ("humanoid_robot", Some(42), 0xaaf9e1fa98c9219b),
    ("humanoid_alien", None, 0xa91e1fb95c29b0cf),
    ("humanoid_alien", Some(1), 0x527930417a870df6),
    ("humanoid_alien", Some(7), 0x325dfb4fd1678d47),
    ("humanoid_alien", Some(42), 0xc87a7d2bd221a689),
    // Stage W winged & fantasy creatures (re-pinned 2026-12-16: M6 Part 11b separated beaks/jaws, keel contours, midfoot pads).
    ("dragon", None, 0x56012f4eaae60d25),
    ("dragon", Some(1), 0x1c4626dbc1e7ab34),
    ("dragon", Some(7), 0x155918f75c7dcf17),
    ("dragon", Some(42), 0x3f0c10a0991e19aa),
    ("wyvern", None, 0xecde26806574d8a4),
    ("wyvern", Some(1), 0xae6db915179104e1),
    ("wyvern", Some(7), 0x68697e9a2b76b80d),
    ("wyvern", Some(42), 0x6a090cbdb8d8c815),
    ("bat", None, 0xd7196dd144adf2a2),
    ("bat", Some(1), 0x76387191ce823de0),
    ("bat", Some(7), 0x6c5ae14323681b4c),
    ("bat", Some(42), 0x4aab15de10d9155f),
    ("griffin", None, 0xccf6f7df29dcc9f2),
    ("griffin", Some(1), 0xcee4ae7bf8f4fead),
    ("griffin", Some(7), 0xdc49dd6ea70d2f27),
    ("griffin", Some(42), 0xce78254c69c12a64),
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

/// Exact mean and standard deviation of a standard normal truncated to `[a, b]` via 64-step
/// composite Simpson integration (deterministic `dmath::exp_f64`, accurate to < 1e-9).
fn truncated_normal_moments(a: f64, b: f64) -> (f64, f64) {
    let steps = 64usize;
    let h = (b - a) / steps as f64;
    let (mut z, mut m1, mut m2) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..=steps {
        let w = if i == 0 || i == steps {
            1.0
        } else if i % 2 == 1 {
            4.0
        } else {
            2.0
        };
        let x = a + h * i as f64;
        let pdf = specula_core::dmath::exp_f64(-0.5 * x * x);
        z += w * pdf;
        m1 += w * x * pdf;
        m2 += w * x * x * pdf;
    }
    let mu = m1 / z;
    let var = (m2 / z - mu * mu).max(0.0);
    (mu, var.sqrt())
}

/// §11.6: Fast deterministic 1,000-seed statistical spread check across ALL 78 library kinds,
/// verifying drawn size means/SDs and varied trait spreads converge within 10% of nominal
/// truncated-normal expectations (EXEMPLARIA.md A.2, §11.6).
#[test]
fn every_library_kind_1000_seed_spread_converges_within_10_pct() {
    assert_eq!(library::ENTRIES.len(), 78, "expected 78 library kinds (74 + tiger, leopard, pig, rat)");
    assert_eq!(TABLE.len(), 315, "expected 315 pinned specimen rows (7 box_creature + 77 * 4)");
    let n = 1000u64;
    let clip = specula_exemplaria::draw::CLIP_SPREADS;
    let (trait_mu_unit, trait_sd_unit) = truncated_normal_moments(-clip, clip);
    let stats = |xs: &[f64]| -> (f64, f64) {
        let mean = xs.iter().sum::<f64>() / xs.len() as f64;
        let var = xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / xs.len() as f64;
        (mean, var.sqrt())
    };
    let mut problems = Vec::new();
    for entry in library::ENTRIES {
        let r = entry.resolved().unwrap_or_else(|e| panic!("{}: {e}", entry.name()));
        let draws: Vec<_> = (0..n).map(|s| r.draw(Some(s))).collect();

        // 1. Drawn size mean & SD against theoretical truncated normal on `SizeLaw::window`.
        let def = r.plan.size();
        let (s_mean, s_sd, s_range) = match &r.kind.size {
            Some(ks) => (
                ks.mean,
                match (ks.sd, ks.range) {
                    (Some(sd), _) => sd,
                    (None, Some([lo, hi])) => 0.25 * (hi - lo),
                    (None, None) => 0.0,
                },
                ks.range,
            ),
            None => (def.mean, def.sd, None),
        };
        if s_sd > 1e-6 {
            let (mut lo, mut hi) = (s_mean - clip * s_sd, s_mean + clip * s_sd);
            if let Some([a, b]) = s_range {
                lo = lo.max(a);
                hi = hi.min(b);
            }
            let a = (lo - s_mean) / s_sd;
            let b = (hi - s_mean) / s_sd;
            let (mu_u, sd_u) = truncated_normal_moments(a, b);
            let want_mean = s_mean + mu_u * s_sd;
            let want_sd = sd_u * s_sd;
            let vals: Vec<f64> = draws.iter().map(|d| d.size.value).collect();
            let (got_mean, got_sd) = stats(&vals);
            if (got_mean - want_mean).abs() > 0.10 * s_sd {
                problems.push(format!(
                    "{}: size mean {got_mean:.5} vs want {want_mean:.5} (diff > 10% of sd {s_sd:.5})",
                    entry.name()
                ));
            }
            if want_sd > 1e-6 && (got_sd - want_sd).abs() > 0.10 * want_sd {
                problems.push(format!(
                    "{}: size sd {got_sd:.5} vs want {want_sd:.5} (diff > 10%)",
                    entry.name()
                ));
            }
        }

        // 2. Every varied trait's mean (~0) & SD within 10% of truncated-normal nominal spread.
        for td in r.plan.traits() {
            let spread = r.kind.vary.get(td.name).map_or(td.spread, |v| v.spread);
            if spread <= 1e-6 {
                continue;
            }
            let vals: Vec<f64> = draws
                .iter()
                .map(|d| d.traits.iter().find(|x| x.0 == td.name).unwrap().1)
                .collect();
            let (got_mean, got_sd) = stats(&vals);
            let want_mean = trait_mu_unit * spread;
            let want_sd = trait_sd_unit * spread;
            if (got_mean - want_mean).abs() > 0.10 * spread {
                problems.push(format!("{}.{}: trait mean {got_mean:.5} exceeds 10% of spread {spread:.5}", entry.name(), td.name));
            }
            if (got_sd - want_sd).abs() > 0.10 * want_sd {
                problems.push(format!("{}.{}: trait sd {got_sd:.5} vs want {want_sd:.5} (diff > 10%)", entry.name(), td.name));
            }
        }
    }
    assert!(problems.is_empty(), "1,000-seed §11.6 spread failures ({}):\n  {}", problems.len(), problems.join("\n  "));
}
