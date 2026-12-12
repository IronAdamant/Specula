//! The `tree` generator's recipe glue ([`crate::tree`]): its fields, read and ranged, the tree
//! built and charged to the build's tally as the other generators are.
//!
//! Its two pieces: the wood in `materials.bark` and the leaf cards in `materials.leaf`, each the
//! part's own material where not given. A part's `texture` dresses the pieces drawn in the
//! part's material: give the part the leaves' material and `materials.bark` the wood's, and
//! the texture (a cut-out leaf mask) dresses the cards only.

use super::*;
use crate::tree::{self, Crown, Leaves, Order, TreeSpec, AIM, ANGLE, CROWN, DBH, DIVERGENCE, FLARE, FLARE_HEIGHT, HEIGHT, LEAF, LEAN, LENGTH, PIPE, PULL, SPREAD, WHORL};

const ORDER: &[Field] = &[r("count", Int), o("angle", Num), o("angle_top", Num), o("length", Num), o("aim", Num), o("aim_top", Num), o("pull", Num), o("divergence", Num), o("whorl", Int)];
const LEAVES: &[Field] = &[r("cards", Int), r("size", Num)];
const MATERIALS: &[Field] = &[o("bark", Material), o("leaf", Material)];
/// A tree from numbers: its height, its trunk's diameter at breast height, its crown's depth,
/// radius and outline, up to three orders of branches, the pipe model's exponent, a lean, the
/// jitter of its angles, its root flare, its leaf cards and their materials.
pub(in crate::recipe) const TREE: &[Field] = &[
    r("height", Num),
    r("dbh", Num),
    r("crown_depth", Num),
    r("crown_radius", Num),
    o("crown", Choice(&Crown::NAMES)),
    o("orders", Objs(ORDER)),
    o("pipe", Num),
    o("lean", Num),
    o("spread", Num),
    o("flare", Num),
    o("flare_height", Num),
    o("leaves", Obj(LEAVES)),
    o("materials", Obj(MATERIALS)),
    o("colors", ColorMap),
];

impl Gen<'_, '_> {
    pub(super) fn tree(&mut self, n: &Node) -> Result<Vec<BuiltPart>, RecipeError> {
        let c = self.ctx;
        let num = |n: &Node, k: &str, d: f64, [lo, hi]: [f64; 2]| -> Result<f64, RecipeError> { Ok(f64::from(c.ranged(n, k, d, lo, hi)?)) };
        let height = num(n, "height", 10.0, HEIGHT)?;
        let mut orders = Vec::new();
        for (k, on) in c.subs(n, "orders").into_iter().enumerate() {
            if k == tree::MAX_ORDERS {
                return Err(e(&n.at("orders"), ErrorCode::Limit, format!("at most {} orders of branches", tree::MAX_ORDERS)).with_numbers((k + 1) as f64, tree::MAX_ORDERS as f64));
            }
            let angle = num(on, "angle", 45.0, ANGLE)?;
            let aim = num(on, "aim", 90.0, AIM)?;
            orders.push(Order {
                count: c.int(on, "count", 0, 0, i64::from(tree::MAX_COUNT[k]))?,
                angle,
                angle_top: num(on, "angle_top", angle, ANGLE)?,
                length: num(on, "length", if k == 0 { 1.0 } else { 0.5 }, LENGTH)?,
                aim,
                aim_top: num(on, "aim_top", aim, AIM)?,
                pull: num(on, "pull", 0.0, PULL)?,
                divergence: num(on, "divergence", 137.5, DIVERGENCE)?,
                whorl: c.int(on, "whorl", 1, i64::from(WHORL[0]), i64::from(WHORL[1]))?,
            });
        }
        let leaves = match c.sub(n, "leaves") {
            Some(l) => Some(Leaves { cards: c.int(l, "cards", 0, 0, i64::from(tree::MAX_CARDS))?, size: num(l, "size", 0.5, LEAF)? }),
            None => None,
        };
        let spec = TreeSpec {
            height,
            dbh: num(n, "dbh", 0.3, DBH)?,
            crown_depth: num(n, "crown_depth", 0.5 * height, CROWN)?,
            crown_radius: num(n, "crown_radius", 0.25 * height, CROWN)?,
            crown: Crown::parse(c.str(n, "crown", "ellipsoid")).unwrap_or(Crown::Ellipsoid),
            orders,
            pipe: num(n, "pipe", 2.0, PIPE)?,
            lean: num(n, "lean", 0.0, LEAN)?,
            spread: num(n, "spread", 0.0, SPREAD)?,
            flare: num(n, "flare", 0.0, FLARE)?,
            flare_height: num(n, "flare_height", 0.0, FLARE_HEIGHT)?,
            leaves,
            seed: self.seed,
        };
        let refused = |er: tree::TreeError| {
            let mut out = e(&n.at(er.field), if er.limit { ErrorCode::Limit } else { ErrorCode::Geometry }, er.message);
            out.measured = er.measured;
            out.limit = er.max;
            out
        };
        let count = spec.check(c.work_left(&n.path, MAX_BUILD_WORK)?).map_err(refused)?;
        self.tally.grow(&n.path, 0, count.triangles())?;
        let built = spec.build(c.work_left(&n.path, MAX_BUILD_WORK)?).map_err(refused)?;
        c.spend(built.stats.work);
        let roles = c.sub(n, "materials");
        let mat_of = |role: &str| -> Result<String, RecipeError> {
            if let Some(Val::Str(m)) = roles.and_then(|r| r.get(role)) {
                return Ok(m.clone());
            }
            self.part.material.clone().ok_or_else(|| e(&n.at("materials"), ErrorCode::MissingField, format!("no material for the tree's {role} (give the part a material or materials.{role})")))
        };
        let tree::Built { wood, leaves: cards, stats: st } = built;
        let wood_triangles = wood.triangle_count();
        let mut out = Vec::new();
        // Every tube and every card is whole by its own construction and shares no point with
        // another: meshed with the exact weld only (the 10 µm grid joined two tubes 16 µm apart).
        let exact = |p: BuiltPart| BuiltPart { weld: crate::shape::Weld::Exact, ..p };
        let color_override = |role: &str| -> Option<Rgba> {
            c.sub(n, "colors").and_then(|cm| cm.get(role)).and_then(|v| match v {
                Val::Str(s) => resolve_style_color(self.params.style, s),
                _ => None,
            })
        };
        let bark = mat_of("bark")?;
        let colour = Some(color_override("bark").unwrap_or_else(|| self.material_color(&bark)));
        out.push(exact(self.piece(wood, &bark, colour)));
        if cards.triangle_count() > 0 {
            let leaf = mat_of("leaf")?;
            let colour = Some(color_override("leaf").unwrap_or_else(|| self.material_color(&leaf)));
            out.push(exact(self.piece(cards, &leaf, colour)));
        }
        let round = |x: f64| Json::Num(dmath::round_f64(x * 1e5) / 1e5);
        c.stat(
            &n.path,
            Json::obj([
                ("op", Json::from("tree")),
                ("branches", Json::arr(st.branches.map(Json::from))),
                ("pruned", Json::obj([("short", Json::from(st.pruned[0])), ("crowded", Json::from(st.pruned[1])), ("thin", Json::from(st.pruned[2])), ("bent", Json::from(st.pruned[3])), ("orphaned", Json::from(st.pruned[4]))])),
                ("trimmed", Json::from(st.trimmed)),
                ("clamped", Json::from(st.clamped)),
                ("floored", Json::from(st.floored)),
                ("base_radius", round(st.base_radius)),
                ("foot_radius", round(st.foot_radius)),
                ("ground_radius", round(st.ground_radius)),
                ("breast_radius", round(st.breast_radius)),
                ("stump_radius", round(st.stump_radius)),
                ("trunk_sides", Json::from(st.trunk_sides)),
                ("lobes", Json::from(st.lobes)),
                ("lowest_branch", round(st.lowest_branch)),
                ("leader", round(st.leader)),
                ("least_radius", round(st.least_radius)),
                ("cards", Json::from(st.cards)),
                ("wood_triangles", Json::from(wood_triangles)),
                ("card_triangles", Json::from(count.card_triangles)),
                ("work", Json::from(st.work)),
            ]),
        );
        Ok(out)
    }
}
