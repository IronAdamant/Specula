//! `tree`: a broadleaf or a conifer from numbers, written as one part the modeller's `tree`
//! generator builds (`generate: tree`, `specula_model::tree`): a trunk and up to three orders
//! of branches, radii by the pipe model, phyllotaxis, tropism, a crown envelope, leaf cards.
//!
//! **The size is the trunk's diameter at breast height** (1.3 m), the number every allometry of
//! research E1 is given against: a kind's height and crown radius follow it by their measured
//! exponents (Pretzsch et al. 2015: `ln y = a + α ln d`, so the number's mean is the curve at the
//! kind's mean size and its exponent is `α`; the library's kinds are open-grown, so they take
//! the height's 5% quantile and the crown's 95% quantile themselves, which research E1 reads as
//! open-grown, said in each note), and its crown's depth is a share of its height (a crown ratio).
//! A tree's root flare (`flare`, `flare_height` over the trunk's diameter) and its first order's
//! aim at the crown's top (`aim_1_top`) are numbers too; its leaf cards are written in whole
//! sprays of three ([`sprays`]). The diameter is also a number, `trunk_diameter` (the plan's share 1, exponent
//! 1: the size itself), because the write places parts from numbers only.
//!
//! **Counts, angles and shares do not follow the size** (exponent 0): a number of exponent 0 a
//! kind leaves out takes the plan's own default in its own unit (the frame: "For the plans'
//! lanes"), never a share of the size. The library's kinds set each by its `mean` all the same,
//! each with its source or its anchor.
//!
//! **Whole at every number inside its range** (docs/design/EXEMPLARIA.md, "For the plans'
//! lanes"): the generator's wood is a union of closed tubes, each starting inside its parent
//! (its radius by the pipe rule, at most 0.85 of what its parent's polygon holds; a branch
//! thinner where it leaves than the generator's least ring, `specula_model::tree::MIN_RADIUS`,
//! 0.1 mm, is left off), so no number moves a face onto another; the ranges below are the
//! generator's own limits (`specula_model::tree`, a test holds them inside), clamped to
//! game-realistic tree sizes where `f32` positions stay well clear of weld collapse: a height
//! from 5 cm to 60 m, a trunk from 1 mm to 6 m, a crown from 1 mm to 60 m, an angle to 175° from
//! its parent, every count to the ceilings that keep a tree under 60,000 triangles (96, 512 and
//! 1,024 branches by order, 4,096 cards: 57,856 at their most). **Two relations**: the crown is
//! no deeper than the tree is tall, and the tree is no more than 250 times as tall as its trunk
//! is wide ([`RELATIONS`]). That a child is thinner than its parent is the
//! generator's pipe rule, not a number's: the plan has no radius but the trunk's.
//!
//! **What a seed varies**: the size (so the height and the crown with it), the crown's fullness
//! (the trait `crown`: its radius and depth together), the lean and the numbers a kind gives a
//! spread; and, through the recipe's seed, every branch's place, angle and the lean's direction.

use crate::draw::Specimen;
use crate::error::Error;
use crate::plan::{MotionDef, NumberDef, OptionDef, Plan, RelationDef, RoleDef, SizeDef, TraitDef, Unit};
use crate::write::{m, shade_hex, Writing};
use specula_core::{dmath, Json};

pub struct Tree;

/// The plan.
pub static PLAN: Tree = Tree;

static SIZE: SizeDef = SizeDef { name: "dbh", unit: Unit::Metre, mean: 0.3, sd: 0.05, range: [0.001, 6.0], about: "the trunk's diameter at breast height, 1.3 m" };

const fn n(name: &'static str, unit: Unit, share: f64, exponent: f64, traits: &'static [(&'static str, f64)], range: [f64; 2], about: &'static str) -> NumberDef {
    NumberDef { name, unit, share, exponent, traits, range, about }
}

use Unit::{Degree as D, Metre as M, Ratio as R};

/// The plan's numbers. The defaults are the engine's own (a spruce of 18 m at a 0.3 m trunk):
/// a share of the size for the four that follow it, and for every number of exponent 0 (a count,
/// an angle, a ratio, a card's side) its value in its own unit, which the frame takes as it is.
static NUMBERS: [NumberDef; 33] = [
    n("trunk_diameter", M, 1.0, 1.0, &[], [0.001, 6.0], "the trunk's diameter at breast height (the size)"),
    n("height", M, 62.0, 0.9, &[], [0.05, 60.0], "ground to the crown's top"),
    n("crown_depth", M, 37.0, 0.9, &[("crown", 1.0)], [0.001, 60.0], "the live crown, its lowest branch to its top"),
    n("crown_radius", M, 9.6, 0.5, &[("crown", 1.0)], [0.001, 60.0], "the crown's widest reach from the trunk"),
    n("branches_1", R, 60.0, 0.0, &[], [1.0, 96.0], "first-order branches, on the trunk"),
    n("branches_2", R, 300.0, 0.0, &[], [1.0, 512.0], "second-order branches, in all"),
    n("branches_3", R, 600.0, 0.0, &[], [1.0, 1024.0], "third-order branches, in all"),
    n("angle_1", D, 84.0, 0.0, &[], [0.5, 175.0], "a first-order branch from the trunk, at the crown's base"),
    n("angle_1_top", D, 60.0, 0.0, &[], [0.5, 175.0], "the same at the crown's top"),
    n("angle_2", D, 60.0, 0.0, &[], [0.5, 175.0], "a second-order branch from its parent"),
    n("angle_3", D, 45.0, 0.0, &[], [0.5, 175.0], "a third-order branch from its parent"),
    n("length_1", R, 1.0, 0.0, &[], [0.01, 1.5], "a first-order branch's share of the way to the crown's edge"),
    n("length_2", R, 0.45, 0.0, &[], [0.01, 1.5], "a second-order branch's share of what its parent has left past it"),
    n("length_3", R, 0.45, 0.0, &[], [0.01, 1.5], "a third-order branch's share of what its parent has left past it"),
    n("aim_1", D, 99.0, 0.0, &[], [0.01, 180.0], "where a first-order branch turns, degrees from straight up (90 level), at the crown's base"),
    n("aim_1_top", D, 99.0, 0.0, &[], [0.01, 180.0], "the same at the crown's top"),
    n("aim_2", D, 90.0, 0.0, &[], [0.01, 180.0], "the same for the second order"),
    n("aim_3", D, 90.0, 0.0, &[], [0.01, 180.0], "the same for the third"),
    n("pull_1", R, 0.15, 0.0, &[], [0.0001, 1.0], "how strongly a first-order branch turns, each segment"),
    n("pull_2", R, 0.1, 0.0, &[], [0.0001, 1.0], "the same for the second order"),
    n("pull_3", R, 0.1, 0.0, &[], [0.0001, 1.0], "the same for the third"),
    n("divergence_1", D, 30.0, 0.0, &[], [0.01, 360.0], "degrees around the trunk from one branch, or whorl, to the next"),
    n("divergence_2", D, 180.0, 0.0, &[], [0.01, 360.0], "the same around a first-order branch"),
    n("divergence_3", D, 137.5, 0.0, &[], [0.01, 360.0], "the same around a second-order branch"),
    n("whorl_1", R, 5.0, 0.0, &[], [1.0, 12.0], "first-order branches at one node (1: a spiral)"),
    n("pipe", R, 2.0, 0.0, &[], [1.5, 3.0], "the pipe model's exponent: a parent's radius^this is its children's sum"),
    n("lean", D, 1.0, 0.0, &[], [0.01, 45.0], "how far the tree leans from upright"),
    n("spread", D, 10.0, 0.0, &[], [0.01, 45.0], "the jitter on every branching angle"),
    n("flare", R, 0.4, 0.0, &[], [0.001, 1.5], "the root flare: how much wider the trunk is at the ground, a share of its radius there"),
    n("flare_height", R, 1.0, 0.0, &[], [0.01, 10.0], "the root flare's height over the trunk's diameter (at most three quarters of breast height)"),
    n("leaf_cards", R, 780.0, 0.0, &[], [1.0, 4096.0], "leaf cards, in all, on the last order, in sprays of three (written as the nearest multiple of three)"),
    n("leaf_card", M, 0.5, 0.0, &[], [0.005, 5.0], "a card's side"),
    n("leaf_size", M, 0.018, 0.0, &[], [0.002, 1.0], "one leaf's (or needle's) length: the cut-out mask's scale"),
];

/// Three of the recipe's steps.
const GAP: f64 = 0.0003;
/// The generator's slenderness ceiling (`specula_model::tree::MAX_SLENDERNESS`, held equal by a test).
const MAX_SLENDERNESS: f64 = 250.0;

static RELATIONS: [RelationDef; 2] = [
    RelationDef {
        name: "crown_within_height",
        terms: &[("height", 1.0), ("crown_depth", -1.0)],
        margin: GAP,
        yields: "crown_depth",
        about: "the crown is no deeper than the tree is tall (its base at or above the ground)",
    },
    RelationDef {
        name: "trunk_holds_height",
        terms: &[("trunk_diameter", MAX_SLENDERNESS), ("height", -1.0)],
        margin: GAP,
        yields: "trunk_diameter",
        about: "the tree is no more than 250 times as tall as its trunk is wide (refuses extreme thin poles whose top rings approach f32 weld precision)",
    },
];

static TRAITS: [TraitDef; 1] = [TraitDef { name: "crown", spread: 0.06, about: "the crown's radius and depth together: a fuller or a thinner crown" }];

static ROLES: [RoleDef; 2] = [RoleDef { name: "bark", hint: "#6a5a48", about: "the trunk and branches" }, RoleDef { name: "leaf", hint: "#4f7a3a", about: "the leaf cards" }];

static OPTIONS: [OptionDef; 4] = [
    OptionDef { name: "crown_shape", values: &["ellipsoid", "dome", "cone", "column", "umbrella"], default: "ellipsoid", about: "the crown envelope's outline" },
    OptionDef { name: "orders", values: &["one", "two", "three"], default: "three", about: "orders of branches below the trunk" },
    OptionDef { name: "foliage", values: &["broad", "needles", "fronds"], default: "broad", about: "the leaf mask: broad leaves, needle sprays or pinnate palm fronds" },
    OptionDef { name: "season", values: &["leaf", "bare"], default: "leaf", about: "in leaf, or bare branches" },
];

/// How many leaves (or needles) across one repeat of the mask: the mask's repeat is this many
/// leaf sizes.
pub const LEAVES_A_REPEAT: f64 = 5.0;

impl Plan for Tree {
    fn name(&self) -> &'static str {
        "tree"
    }
    fn about(&self) -> &'static str {
        "a tree from numbers: trunk, branches by order, crown envelope and leaf cards"
    }
    fn size(&self) -> &'static SizeDef {
        &SIZE
    }
    fn numbers(&self) -> &'static [NumberDef] {
        &NUMBERS
    }
    fn traits(&self) -> &'static [TraitDef] {
        &TRAITS
    }
    fn roles(&self) -> &'static [RoleDef] {
        &ROLES
    }
    fn options(&self) -> &'static [OptionDef] {
        &OPTIONS
    }
    fn motions(&self) -> &'static [MotionDef] {
        &[]
    }
    fn relations(&self) -> &'static [RelationDef] {
        &RELATIONS
    }

    fn write(&self, s: &Specimen, w: &mut Writing) -> Result<(), Error> {
        let v = |k: &str| s.get(k);
        let whole = |k: &str| Json::from(dmath::round_f64(s.get(k)).max(1.0));
        let orders = match s.option("orders") {
            "one" => 1,
            "two" => 2,
            _ => 3,
        };
        let leafy = s.option("season") != "bare";
        let order = |k: usize| {
            let mut o = vec![
                ("count", whole(&format!("branches_{k}"))),
                ("angle", Json::from(v(&format!("angle_{k}")))),
            ];
            if k == 1 {
                o.push(("angle_top", Json::from(v("angle_1_top"))));
            }
            o.push(("length", Json::from(v(&format!("length_{k}")))));
            o.push(("aim", Json::from(v(&format!("aim_{k}")))));
            if k == 1 {
                o.push(("aim_top", Json::from(v("aim_1_top"))));
            }
            o.push(("pull", Json::from(v(&format!("pull_{k}")))));
            o.push(("divergence", Json::from(v(&format!("divergence_{k}")))));
            if k == 1 {
                o.push(("whorl", whole("whorl_1")));
            }
            Json::obj(o)
        };
        let mut g = vec![
            ("op", Json::from("tree")),
            ("height", m(v("height"))),
            ("dbh", m(v("trunk_diameter"))),
            ("crown_depth", m(v("crown_depth"))),
            ("crown_radius", m(v("crown_radius"))),
            ("crown", Json::from(s.option("crown_shape"))),
            ("orders", Json::arr((1..=orders).map(order))),
            ("pipe", Json::from(v("pipe"))),
            ("lean", Json::from(v("lean"))),
            ("spread", Json::from(v("spread"))),
            ("flare", Json::from(v("flare"))),
            // (The generator's ceiling of 60 m is a trunk of 6 m at ten times: never past it.)
            ("flare_height", m((v("flare_height") * v("trunk_diameter")).min(60.0))),
        ];
        w.category("tree");
        if leafy {
            g.push(("leaves", Json::obj([("cards", Json::from(sprays(s.get("leaf_cards")))), ("size", m(v("leaf_card")))])));
            let bark = w.material("bark")?;
            g.push(("materials", Json::obj([("bark", Json::from(bark))])));
            w.texture("leafage", mask_with_color(s.option("foliage"), w.color_override("leaf")));
            w.generated("tree", "leaf", Json::obj(g), vec![("texture", Json::from("leafage")), ("uv_scale", m(LEAVES_A_REPEAT * v("leaf_size")))])?;
        } else {
            w.generated("tree", "bark", Json::obj(g), Vec::new())?;
        }
        w.fact("height", v("height"), "m");
        w.fact("crown_base", v("height") - v("crown_depth"), "m");
        w.fact("crown_width", 2.0 * v("crown_radius"), "m");
        w.fact("trunk_diameter", v("trunk_diameter"), "m");
        Ok(())
    }
}

/// The leaf cards' cut-out mask as a texture graph, made by code (FOLIAGE.md: a card is geometry
/// cut by an alpha mask; nothing drawn by hand): broad leaves as the cells of a tiling Worley
/// noise bent by a little fractal noise, each cut where it is a leaf's radius from its centre;
/// needles as fine bent stripes broken into lengths. The outline is the engine's own simple
/// one, not the shape library's leaf form: the modeller's texture graphs take no plane figure.
pub fn mask(foliage: &str) -> Json {
    mask_with_color(foliage, None)
}

fn mask_with_color(foliage: &str, leaf_override: Option<&str>) -> Json {
    let node = |pairs: Vec<(&str, Json)>| Json::obj(pairs);
    let s = |x: &str| Json::from(x);
    let num = |x: f64| Json::from(x);
    let pts = |p: &[[f64; 2]]| Json::arr(p.iter().map(|[a, b]| Json::arr([num(*a), num(*b)])));
    let stops = |default_lo: &str, default_hi: &str| -> Json {
        match leaf_override {
            None => Json::arr([Json::arr([num(0.0), s(default_lo)]), Json::arr([num(1.0), s(default_hi)])]),
            Some(c) => Json::arr([
                Json::arr([num(0.0), Json::from(shade_hex(c, -0.25))]),
                Json::arr([num(1.0), Json::from(shade_hex(c, 0.18))]),
            ]),
        }
    };
    let nodes = if foliage == "needles" {
        let mut stripes = Vec::new();
        for k in 0..=12 {
            stripes.push([f64::from(k) / 12.0, if k % 2 == 1 { 1.0 } else { 0.0 }]);
        }
        Json::obj([
            ("across", node(vec![("op", s("gradient")), ("axis", s("u"))])),
            ("bend", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(3.0)), ("octaves", num(3.0))])),
            ("bent", node(vec![("op", s("warp")), ("in", s("across")), ("by", s("bend")), ("amount", num(0.03))])),
            ("lines", node(vec![("op", s("curve")), ("in", s("bent")), ("points", pts(&stripes))])),
            ("breaks", node(vec![("op", s("noise")), ("kind", s("value")), ("scale", num(12.0)), ("octaves", num(1.0))])),
            ("lengths", node(vec![("op", s("curve")), ("in", s("breaks")), ("points", pts(&[[0.0, 0.0], [0.3, 0.0], [0.4, 1.0], [1.0, 1.0]]))])),
            ("needles", node(vec![("op", s("blend")), ("a", s("lines")), ("b", s("lengths")), ("mode", s("multiply"))])),
            ("tone", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(6.0)), ("octaves", num(2.0))])),
            ("colour", node(vec![("op", s("gradient_map")), ("in", s("tone")), ("stops", stops("#2f4a2a", "#56703c"))])),
        ])
    } else if foliage == "fronds" {
        let mut ribs = Vec::new();
        for k in 0..=14 {
            ribs.push([f64::from(k) / 14.0, if k % 2 == 1 { 1.0 } else { 0.0 }]);
        }
        Json::obj([
            ("across", node(vec![("op", s("gradient")), ("axis", s("u"))])),
            ("along", node(vec![("op", s("gradient")), ("axis", s("v"))])),
            ("wobble", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(5.0)), ("octaves", num(3.0))])),
            ("cells", node(vec![("op", s("noise")), ("kind", s("worley")), ("scale", num(4.0)), ("octaves", num(1.0))])),
            ("ribs_bent", node(vec![("op", s("warp")), ("in", s("along")), ("by", s("wobble")), ("amount", num(0.065))])),
            ("leaflets", node(vec![("op", s("curve")), ("in", s("ribs_bent")), ("points", pts(&ribs))])),
            ("tuft", node(vec![("op", s("curve")), ("in", s("cells")), ("points", pts(&[[0.0, 1.0], [0.46, 1.0], [0.58, 0.0], [1.0, 0.0]]))])),
            ("spine", node(vec![("op", s("curve")), ("in", s("across")), ("points", pts(&[[0.0, 0.0], [0.44, 0.0], [0.5, 1.0], [0.56, 0.0], [1.0, 0.0]]))])),
            ("feathers", node(vec![("op", s("blend")), ("a", s("leaflets")), ("b", s("tuft")), ("mode", s("multiply"))])),
            ("fronds", node(vec![("op", s("blend")), ("a", s("feathers")), ("b", s("spine")), ("mode", s("max"))])),
            ("tone", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(6.0)), ("octaves", num(2.0))])),
            ("colour", node(vec![("op", s("gradient_map")), ("in", s("tone")), ("stops", stops("#3c6424", "#7ea23c"))])),
        ])
    } else {
        Json::obj([
            ("wobble", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(4.0)), ("octaves", num(3.0))])),
            ("cells", node(vec![("op", s("noise")), ("kind", s("worley")), ("scale", num(LEAVES_A_REPEAT)), ("octaves", num(1.0))])),
            ("bent", node(vec![("op", s("warp")), ("in", s("cells")), ("by", s("wobble")), ("amount", num(0.04))])),
            ("leaves", node(vec![("op", s("curve")), ("in", s("bent")), ("points", pts(&[[0.0, 1.0], [0.4, 1.0], [0.48, 0.0], [1.0, 0.0]]))])),
            ("tone", node(vec![("op", s("noise")), ("kind", s("fbm")), ("scale", num(8.0)), ("octaves", num(2.0))])),
            ("colour", node(vec![("op", s("gradient_map")), ("in", s("tone")), ("stops", stops("#3f6a2e", "#7aa04a"))])),
        ])
    };
    let opacity = match foliage {
        "needles" => "needles",
        "fronds" => "fronds",
        _ => "leaves",
    };
    let tex_name = match foliage {
        "needles" => "needle_sprays",
        "fronds" => "palm_fronds",
        _ => "broad_leaves",
    };
    Json::obj([
        ("texgraph", Json::from(1)),
        ("name", Json::from(tex_name)),
        ("size", Json::from(128)),
        ("seed", Json::from(1)),
        ("nodes", nodes),
        ("outputs", Json::obj([("base_color", s("colour")), ("opacity", s(opacity)), ("alpha_cutoff", num(0.5)), ("roughness", Json::obj([("value", num(0.8))]))])),
    ])
}

/// The leaf cards a specimen's `leaf_cards` writes: the nearest multiple of three (whole sprays,
/// `specula_model::tree::CARDS_A_SPRAY`), at least three; at most 4,095 inside the plan's range.
pub fn sprays(cards: f64) -> f64 {
    3.0 * dmath::round_f64(cards / 3.0).max(1.0)
}
