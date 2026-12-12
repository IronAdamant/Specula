//! The library's entries: the kind files under `exemplaria/` at the repository's root, by plan
//! (`exemplaria/<plan>/<name>.kind.json`), built into the engine so that what it answers and
//! what a test hashes are the same bytes, and nothing beside the executable is read or can be
//! swapped. A test (`tests/library.rs`) holds this table against the folder: any file there
//! (at any depth, of any sort) without its line here, or a line without its file, fails.
//!
//! **Adding a kind**: its file under `exemplaria/<plan>/`, and one line in [`ENTRIES`].

use crate::error::Error;
use crate::kind::Kind;
use crate::plan::{resolve, Resolved};
use crate::words;
use specula_core::hash::StableHasher;

/// A kind file of the library.
#[derive(Debug)]
pub struct Entry {
    /// Its path under `exemplaria/` (`box_creature/box_creature.kind.json`).
    pub path: &'static str,
    pub text: &'static str,
}

/// Every kind of the library.
pub static ENTRIES: &[Entry] = &[
    Entry { path: "box_creature/box_creature.kind.json", text: include_str!("../../../exemplaria/box_creature/box_creature.kind.json") },
    Entry { path: "tree/pedunculate_oak.kind.json", text: include_str!("../../../exemplaria/tree/pedunculate_oak.kind.json") },
    Entry { path: "tree/silver_birch.kind.json", text: include_str!("../../../exemplaria/tree/silver_birch.kind.json") },
    Entry { path: "tree/norway_spruce.kind.json", text: include_str!("../../../exemplaria/tree/norway_spruce.kind.json") },
    Entry { path: "tree/scots_pine.kind.json", text: include_str!("../../../exemplaria/tree/scots_pine.kind.json") },
    Entry { path: "tree/red_maple.kind.json", text: include_str!("../../../exemplaria/tree/red_maple.kind.json") },
    Entry { path: "tree/european_beech.kind.json", text: include_str!("../../../exemplaria/tree/european_beech.kind.json") },
    Entry { path: "tree/weeping_willow.kind.json", text: include_str!("../../../exemplaria/tree/weeping_willow.kind.json") },
    Entry { path: "tree/date_palm.kind.json", text: include_str!("../../../exemplaria/tree/date_palm.kind.json") },
    Entry { path: "tree/umbrella_acacia.kind.json", text: include_str!("../../../exemplaria/tree/umbrella_acacia.kind.json") },
    Entry { path: "tree/woodland_shrub.kind.json", text: include_str!("../../../exemplaria/tree/woodland_shrub.kind.json") },
    Entry { path: "plant/meadow_grass.kind.json", text: include_str!("../../../exemplaria/plant/meadow_grass.kind.json") },
    Entry { path: "plant/tall_reed.kind.json", text: include_str!("../../../exemplaria/plant/tall_reed.kind.json") },
    Entry { path: "plant/forest_fern.kind.json", text: include_str!("../../../exemplaria/plant/forest_fern.kind.json") },
    Entry { path: "plant/wildflower.kind.json", text: include_str!("../../../exemplaria/plant/wildflower.kind.json") },
    Entry { path: "plant/ground_moss.kind.json", text: include_str!("../../../exemplaria/plant/ground_moss.kind.json") },
    Entry { path: "landform/rolling_hills.kind.json", text: include_str!("../../../exemplaria/landform/rolling_hills.kind.json") },
    Entry { path: "landform/river_valley.kind.json", text: include_str!("../../../exemplaria/landform/river_valley.kind.json") },
    Entry { path: "landform/sand_dune.kind.json", text: include_str!("../../../exemplaria/landform/sand_dune.kind.json") },
    Entry { path: "landform/volcanic_cone.kind.json", text: include_str!("../../../exemplaria/landform/volcanic_cone.kind.json") },
    Entry { path: "landform/coastal_cliff.kind.json", text: include_str!("../../../exemplaria/landform/coastal_cliff.kind.json") },
    Entry { path: "water/calm_lake.kind.json", text: include_str!("../../../exemplaria/water/calm_lake.kind.json") },
    Entry { path: "water/coastal_sea.kind.json", text: include_str!("../../../exemplaria/water/coastal_sea.kind.json") },
    Entry { path: "water/storm_ocean.kind.json", text: include_str!("../../../exemplaria/water/storm_ocean.kind.json") },
    Entry { path: "water/mountain_river.kind.json", text: include_str!("../../../exemplaria/water/mountain_river.kind.json") },
    Entry { path: "water/waterfall.kind.json", text: include_str!("../../../exemplaria/water/waterfall.kind.json") },
    Entry { path: "wheeled/hand_cart.kind.json", text: include_str!("../../../exemplaria/wheeled/hand_cart.kind.json") },
    Entry { path: "wheeled/small_car.kind.json", text: include_str!("../../../exemplaria/wheeled/small_car.kind.json") },
    Entry { path: "wheeled/flatbed_truck.kind.json", text: include_str!("../../../exemplaria/wheeled/flatbed_truck.kind.json") },
    Entry { path: "tracked/tracked_hauler.kind.json", text: include_str!("../../../exemplaria/tracked/tracked_hauler.kind.json") },
    Entry { path: "tracked/tank.kind.json", text: include_str!("../../../exemplaria/tracked/tank.kind.json") },
    Entry { path: "arm/excavator.kind.json", text: include_str!("../../../exemplaria/arm/excavator.kind.json") },
    Entry { path: "arm/robot_arm.kind.json", text: include_str!("../../../exemplaria/arm/robot_arm.kind.json") },
    Entry { path: "hover/quad_drone.kind.json", text: include_str!("../../../exemplaria/hover/quad_drone.kind.json") },
    Entry { path: "hover/hover_skiff.kind.json", text: include_str!("../../../exemplaria/hover/hover_skiff.kind.json") },
    Entry { path: "walker/biped_mech.kind.json", text: include_str!("../../../exemplaria/walker/biped_mech.kind.json") },
    Entry { path: "walker/quad_mech.kind.json", text: include_str!("../../../exemplaria/walker/quad_mech.kind.json") },
    Entry { path: "skeleton/skeleton_warrior.kind.json", text: include_str!("../../../exemplaria/skeleton/skeleton_warrior.kind.json") },
    Entry { path: "quadruped/grey_wolf.kind.json", text: include_str!("../../../exemplaria/quadruped/grey_wolf.kind.json") },
    Entry { path: "quadruped/red_fox.kind.json", text: include_str!("../../../exemplaria/quadruped/red_fox.kind.json") },
    Entry { path: "quadruped/dog.kind.json", text: include_str!("../../../exemplaria/quadruped/dog.kind.json") },
    Entry { path: "quadruped/house_cat.kind.json", text: include_str!("../../../exemplaria/quadruped/house_cat.kind.json") },
    Entry { path: "quadruped/lion.kind.json", text: include_str!("../../../exemplaria/quadruped/lion.kind.json") },
    Entry { path: "quadruped/tiger.kind.json", text: include_str!("../../../exemplaria/quadruped/tiger.kind.json") },
    Entry { path: "quadruped/leopard.kind.json", text: include_str!("../../../exemplaria/quadruped/leopard.kind.json") },
    Entry { path: "quadruped/horse.kind.json", text: include_str!("../../../exemplaria/quadruped/horse.kind.json") },
    Entry { path: "quadruped/deer.kind.json", text: include_str!("../../../exemplaria/quadruped/deer.kind.json") },
    Entry { path: "quadruped/cattle.kind.json", text: include_str!("../../../exemplaria/quadruped/cattle.kind.json") },
    Entry { path: "quadruped/boar.kind.json", text: include_str!("../../../exemplaria/quadruped/boar.kind.json") },
    Entry { path: "quadruped/pig.kind.json", text: include_str!("../../../exemplaria/quadruped/pig.kind.json") },
    Entry { path: "quadruped/bear.kind.json", text: include_str!("../../../exemplaria/quadruped/bear.kind.json") },
    Entry { path: "quadruped/elephant.kind.json", text: include_str!("../../../exemplaria/quadruped/elephant.kind.json") },
    Entry { path: "quadruped/rabbit.kind.json", text: include_str!("../../../exemplaria/quadruped/rabbit.kind.json") },
    Entry { path: "quadruped/rat.kind.json", text: include_str!("../../../exemplaria/quadruped/rat.kind.json") },
    Entry { path: "quadruped/crocodile.kind.json", text: include_str!("../../../exemplaria/quadruped/crocodile.kind.json") },
    Entry { path: "quadruped/lizard.kind.json", text: include_str!("../../../exemplaria/quadruped/lizard.kind.json") },
    Entry { path: "chain/viper.kind.json", text: include_str!("../../../exemplaria/chain/viper.kind.json") },
    Entry { path: "chain/eel.kind.json", text: include_str!("../../../exemplaria/chain/eel.kind.json") },
    Entry { path: "chain/trout.kind.json", text: include_str!("../../../exemplaria/chain/trout.kind.json") },
    Entry { path: "chain/shark.kind.json", text: include_str!("../../../exemplaria/chain/shark.kind.json") },
    Entry { path: "bird/crow.kind.json", text: include_str!("../../../exemplaria/bird/crow.kind.json") },
    Entry { path: "bird/eagle.kind.json", text: include_str!("../../../exemplaria/bird/eagle.kind.json") },
    Entry { path: "bird/duck.kind.json", text: include_str!("../../../exemplaria/bird/duck.kind.json") },
    Entry { path: "bird/ostrich.kind.json", text: include_str!("../../../exemplaria/bird/ostrich.kind.json") },
    Entry { path: "arthropod/ant.kind.json", text: include_str!("../../../exemplaria/arthropod/ant.kind.json") },
    Entry { path: "arthropod/beetle.kind.json", text: include_str!("../../../exemplaria/arthropod/beetle.kind.json") },
    Entry { path: "arthropod/spider.kind.json", text: include_str!("../../../exemplaria/arthropod/spider.kind.json") },
    Entry { path: "arthropod/crab.kind.json", text: include_str!("../../../exemplaria/arthropod/crab.kind.json") },
    Entry { path: "biped/villager.kind.json", text: include_str!("../../../exemplaria/biped/villager.kind.json") },
    Entry { path: "biped/soldier.kind.json", text: include_str!("../../../exemplaria/biped/soldier.kind.json") },
    Entry { path: "biped/elder.kind.json", text: include_str!("../../../exemplaria/biped/elder.kind.json") },
    Entry { path: "biped/zombie.kind.json", text: include_str!("../../../exemplaria/biped/zombie.kind.json") },
    Entry { path: "biped/humanoid_robot.kind.json", text: include_str!("../../../exemplaria/biped/humanoid_robot.kind.json") },
    Entry { path: "biped/humanoid_alien.kind.json", text: include_str!("../../../exemplaria/biped/humanoid_alien.kind.json") },
    Entry { path: "winged/dragon.kind.json", text: include_str!("../../../exemplaria/winged/dragon.kind.json") },
    Entry { path: "winged/wyvern.kind.json", text: include_str!("../../../exemplaria/winged/wyvern.kind.json") },
    Entry { path: "winged/bat.kind.json", text: include_str!("../../../exemplaria/winged/bat.kind.json") },
    Entry { path: "winged/griffin.kind.json", text: include_str!("../../../exemplaria/winged/griffin.kind.json") },
];

impl Entry {
    /// The kind's name (its file's name without `.kind.json`).
    pub fn name(&self) -> &'static str {
        let file = self.path.rsplit('/').next().unwrap_or(self.path);
        file.strip_suffix(".kind.json").unwrap_or(file)
    }

    /// A hash of its text: what a project's copy records it was taken from.
    pub fn hash(&self) -> u64 {
        let mut h = StableHasher::with_seed(0x6578_656d_706c_6172);
        h.write_str(self.text);
        h.finish()
    }

    /// `exemplaria/<plan>/<name>@<hash>`: where a copy came from.
    pub fn from(&self) -> String {
        format!("exemplaria/{}@{:016x}", self.path.strip_suffix(".kind.json").unwrap_or(self.path), self.hash())
    }

    pub fn kind(&self) -> Result<Kind, Error> {
        Kind::parse(self.text).map_err(|e| Error { message: format!("exemplaria/{}: {}", self.path, e.message), ..e })
    }

    /// The kind with its base (from the library), checked against its plan.
    pub fn resolved(&self) -> Result<Resolved, Error> {
        let kind = self.kind()?;
        let base = match &kind.base {
            Some(b) => Some(entry(b).ok_or_else(|| Error::new("base_not_found", "base", format!("the library has no kind '{b}'")))?.kind()?),
            None => None,
        };
        resolve(&kind, base.as_ref())
    }
}

/// A hash of every entry: the library's version, which a project's copy may be compared with.
pub fn version() -> u64 {
    let mut h = StableHasher::with_seed(0x6578_656d_706c_6172);
    for e in ENTRIES {
        h.write_str(e.path);
        h.write_u64(e.hash());
    }
    h.finish()
}

/// The entry of this exact name.
pub fn entry(name: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.name() == name)
}

/// The entry a word names: its name, or one of its aliases (an alias is read from the file).
pub fn find(word: &str) -> Option<&'static Entry> {
    entry(word).or_else(|| ENTRIES.iter().find(|e| e.kind().is_ok_and(|k| k.aliases.iter().any(|a| a == word))))
}

/// Every name and alias of the library, with the entry each names.
pub fn names() -> Vec<(String, &'static Entry)> {
    let mut out = Vec::new();
    for e in ENTRIES {
        out.push((e.name().to_string(), e));
        if let Ok(k) = e.kind() {
            out.extend(k.aliases.into_iter().map(|a| (a, e)));
        }
    }
    out
}

/// Up to `n` names and aliases of the library nearest to `word`.
pub fn nearest(word: &str, n: usize) -> Vec<String> {
    let all = names();
    words::nearest(word, all.iter().map(|(name, _)| name.as_str()), n)
}
