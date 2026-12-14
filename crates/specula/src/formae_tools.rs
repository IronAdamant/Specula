//! The shape library in the engine (docs/design/FORMAE.md): the two read-only tools
//! `formae_list` (the catalogue, with the measured human figure beside it) and `formae_get`
//! (one form, with its measures and snippets ready to paste), and the `shape2d` items by a
//! form's name ([`items`]: a plane figure or a curve; a solid drawn in a named view or cut into
//! layers, as polygons in the 2D world).
//!
//! **Where the work runs.** Both tools are answered on the calling agent's own protocol thread
//! (`CallerThread::Formae`), never on the engine thread: they read nothing of the world, and the
//! library is pure, so nothing waits on the engine and the engine waits on nothing here. Each
//! answer is bounded before any work: `formae_get` counts a build before it makes it and builds
//! at most [`MAX_GET_POINTS`] points, draws at most [`MAX_DRAW_FACES`] faces, and the answer has
//! a ceiling of [`MAX_ANSWER_BYTES`]. A `shape2d` item by name is parsed where every `shape2d` is
//! (on the caller's thread for a tool, and where a world loads), held to the shape's own point
//! budget before it is built and to [`MAX_ITEM_SOLID_POINTS`] and [`MAX_DRAW_FACES`] for a solid:
//! a test builds the dearest item the limits allow and states what it did.

use crate::formae_items::{args_json, detail_of, given, look_up, refusal, view_names};
pub(crate) use crate::formae_items::{MAX_ARGS, MAX_DRAW_FACES, MAX_WORD};
use crate::tools::{argument_error, check_keys, int_arg, string_arg};

/// A string argument of at most `max` bytes.
fn text(args: &Json, key: &str, max: usize) -> Result<Option<String>, String> {
    match string_arg(args, key)? {
        Some(s) if s.len() > max => Err(format!("'{key}' is {} bytes; at most {max}", s.len())),
        s => Ok(s.map(str::to_string)),
    }
}
use specula_core::Json;
use specula_formae::{self as formae, draw, Built, Error, Found, Kind, Spec};
use specula_protocol::{SessionInfo, ToolDef, ToolOutput};

/// Rows of the catalogue a page (and the default).
pub const MAX_LIST: usize = 200;
const DEFAULT_LIST: usize = 20;
/// The ceiling of a page of rows, bytes (about two thousand tokens): a page past it ends early,
/// with `next_cursor`.
pub const MAX_ROWS_BYTES: usize = 8 * 1024;
/// The ceiling of the first answer (`formae_list` with nothing asked), bytes: held by a test.
pub const MAX_INDEX_BYTES: usize = 3 * 1024;
/// What `formae_get` answers without `full` stays under, bytes: held by a test for every word
/// (with no argument given, every word fits whole; with every argument given, every word and
/// alias fits at or under this ceiling whenever each non-integer argument prints in at most 11
/// characters across every profile, part, detail up to `DETAIL_MAX` and view — tightest on `mug`
/// at `profile = 1`, `part = 0`: 3,053 bytes at 11 chars at `detail = 4096` and
/// `view = "game_isometric"`, and 3,084 bytes at 12 chars even at default detail and view; 136
/// chars total across its 12 non-integer arguments, or 8 chars per argument counted uniformly
/// across all 16).
pub const MAX_SHORT_BYTES: usize = 3 * 1024;
/// The ceiling of an answer of either tool, bytes.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// The most points `formae_get` builds to measure a form (a larger count is answered without
/// the measures as built, with the detail that would fit).
pub const MAX_GET_POINTS: u64 = 16_384;
/// The most anchors an answer lists.
pub const MAX_ANCHORS: usize = 64;

/// A form's refusal at `detail` with, for a refusal by a rule between its numbers, the value of
/// each number the rule read that builds at that detail, moved alone
/// ([`Spec::nearest_passing`]: at most one a parameter the word takes, so the words are bounded
/// by the form's table). Where no number moved alone builds and the rule bounds two at once
/// ([`Spec::nearest_together`]), it says so and names the two, with values that build together.
fn refusal_near(spec: &Spec, e: &Error, detail: u32) -> String {
    let near = spec.nearest_passing(e, detail);
    if near.is_empty() {
        return match spec.nearest_together(e, detail, &|_| true) {
            Some([(a, x), (b, y)]) => format!("{}. No one number moved alone builds; moved together, these build at detail {detail}: {a} {x}, {b} {y}", refusal(e)),
            None => refusal(e),
        };
    }
    let list: Vec<String> = near.iter().map(|(k, v)| format!("{k} {v}")).collect();
    format!("{}. The nearest that builds at detail {detail}, each moved alone: {}", refusal(e), list.join(", "))
}

/// The same suggestions as an object of numbers under its key: `nearest_passing`
/// (`{"wall": 0.0123}`, each moved alone) or, where only two moved together build,
/// `nearest_passing_together` (`{"rim_ratio": 0.99, "base_ratio": 0.99}`), for an answer.
fn nearest_json(spec: &Spec, e: &Error, detail: u32) -> Option<(&'static str, Json)> {
    let near = spec.nearest_passing(e, detail);
    if near.is_empty() {
        let pair = spec.nearest_together(e, detail, &|_| true)?;
        return Some(("nearest_passing_together", Json::obj(pair.into_iter().map(|(k, v)| (k, Json::from(v))))));
    }
    Some(("nearest_passing", Json::obj(near.into_iter().map(|(k, v)| (k, Json::from(v))))))
}

// ---------------------------------------------------------------------------------------------
// The tools
// ---------------------------------------------------------------------------------------------

/// Answers a `formae_*` tool call (on the calling agent's protocol thread).
pub fn call(_session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
    let out = match name {
        "formae_list" => list_tool(args),
        "formae_get" => get_tool(args),
        "model_schema" => schema_tool(args),
        other => Err(format!("unknown formae tool '{other}'")),
    };
    match out {
        Ok(j) => ToolOutput::text(j.to_string()),
        Err(m) => ToolOutput::error(argument_error(&m).to_pretty()),
    }
}

fn kind_arg(args: &Json) -> Result<Option<Kind>, String> {
    Ok(match text(args, "kind", 16)?.as_deref() {
        None => None,
        Some("plane") => Some(Kind::Plane),
        Some("curve") => Some(Kind::Curve),
        Some("solid") => Some(Kind::Solid),
        Some(other) => return Err(format!("'kind' must be plane, curve or solid (got '{other}')")),
    })
}

/// A parameter in a few words: `radius=1 m`, `sides=6`, `angle=60 deg`, `height_ratio=1.5
/// ratio`. (It compared `Unit::name()`, which says `m` and `deg`, with `metres` and `degrees`,
/// so no row showed a unit: review 1 of stage 4, finding 3.)
fn param_short(p: &formae::Param) -> String {
    let unit = match p.unit {
        formae::Unit::Metres => " m",
        formae::Unit::Degrees => " deg",
        formae::Unit::Ratio => " ratio",
        formae::Unit::Count => "",
    };
    format!("{}={}{unit}", p.name, p.default)
}

/// What a form is pasted as: a solid's recipe shape; a plane figure's outline in an extrusion,
/// and its `shape2d` item; a curve's `shape2d` item (stroked).
fn paste(f: &formae::Form) -> Vec<(&'static str, Json)> {
    let name = Json::from(f.name);
    match f.kind {
        Kind::Solid => vec![("recipe_shape", Json::obj([("op", Json::from("form")), ("form", name)]))],
        Kind::Plane => vec![
            ("recipe_shape", Json::obj([("op", Json::from("extrude")), ("outline", Json::obj([("form", name.clone())])), ("height", Json::from(0.1))])),
            ("shape2d_item", Json::obj([("form", name), ("fill", Json::from("#8c96a3"))])),
        ],
        _ => vec![("shape2d_item", Json::obj([("form", name), ("stroke", Json::obj([("width", Json::from(0.02))]))]))],
    }
}

/// One row of the catalogue: what pastes, with the parameters' defaults (a parameter goes in
/// `args`: `{"op": "form", "form": "gear", "args": {"teeth": 12}}`).
fn row(f: &formae::Form) -> Json {
    let mut o = vec![
        ("name", Json::from(f.name)),
        ("kind", Json::from(f.kind.name())),
        ("family", Json::from(f.family.name())),
        ("about", Json::from(f.about)),
        ("args", Json::from(f.params.iter().map(param_short).collect::<Vec<_>>().join(", "))),
    ];
    o.extend(paste(f));
    Json::obj(o)
}

/// The first answer, with nothing asked: every name by kind and family, one line a family, and
/// how to ask for more. A few hundred tokens: the rows are asked for.
fn index() -> Json {
    index_of(&commonest_first(formae::forms()), formae::aliases().len())
}

/// Within each family longer than the first answer's cut, the names an agent building a game
/// reaches for first, in that order, set by hand (stage 4's review found the cut kept
/// `lune` and `bicone` and hid `stadium`, `rounded_rectangle` and `capsule`). A family's other
/// names follow in the table's order. The first answer keeps a family's first names, so these are
/// the ones a cold agent sees.
pub(crate) const COMMONEST: &[&str] = &[
    // circle
    "circle", "semicircle", "rounded_rectangle", "stadium", "annulus", "sector", "lens",
    // oval
    "ellipse", "oval", "heart", "teardrop", "superellipse", "ovoid",
    // band
    "sine_band", "zigzag_band", "battlement_band", "sawtooth_band", "catenary_band", "archimedean_spiral_band",
    // symbol
    "arrow", "cross", "shield", "banner", "chevron", "double_arrow",
    // cylinder
    "cylinder", "cone", "tube", "capsule", "rounded_cylinder", "frustum",
    // sphere
    "sphere", "hemisphere", "icosphere", "ellipsoid", "spherical_cap", "cube_sphere",
    // revolution
    "barrel", "hourglass", "spindle", "egg_of_revolution", "teardrop_of_revolution", "paraboloid",
    // prismatoid
    "prism", "pyramid", "pyramid_frustum", "bipyramid", "antiprism", "trapezohedron",
    // platonic
    "tetrahedron", "octahedron", "icosahedron", "dodecahedron",
    // archimedean
    "truncated_icosahedron", "cuboctahedron", "truncated_cube", "truncated_octahedron", "rhombicuboctahedron", "icosidodecahedron",
    // catalan (the dice among them first)
    "rhombic_dodecahedron", "rhombic_triacontahedron", "deltoidal_icositetrahedron", "pentakis_dodecahedron", "tetrakis_hexahedron", "triakis_tetrahedron",
];

/// The table's rows, each family's names reordered commonest first ([`COMMONEST`]), the families
/// in the table's order.
fn commonest_first(forms: &[formae::Form]) -> Vec<(Kind, &'static str, &'static str)> {
    let mut rows: Vec<(usize, usize, (Kind, &'static str, &'static str))> = Vec::with_capacity(forms.len());
    let mut first: Vec<(Kind, &'static str)> = Vec::new();
    for (i, f) in forms.iter().enumerate() {
        let fam = (f.kind, f.family.name());
        let at = first.iter().position(|x| *x == fam).unwrap_or_else(|| {
            first.push(fam);
            first.len() - 1
        });
        let rank = COMMONEST.iter().position(|n| *n == f.name).unwrap_or(COMMONEST.len() + i);
        rows.push((at, rank, (f.kind, fam.1, f.name)));
    }
    rows.sort_by_key(|r| (r.0, r.1));
    rows.into_iter().map(|r| r.2).collect()
}

/// A kind's families in the table's order, each with its forms' names.
type Families<'a> = Vec<(&'a str, Vec<&'a str>)>;

/// The first answer for a table of `(kind, family, name)` rows (the library's, or a test's),
/// always under [`MAX_INDEX_BYTES`] however large the table grows. While it fits, every name,
/// one line a family (`"block: box wedge"`). When it does not, each family's line keeps its
/// first names, as many as fit for every family alike, and says how many it has and how many
/// more there are (`"archimedean (13): truncated_tetrahedron +12 more"`); a family's rows are
/// one call away. When not even a line a family fits, a line a kind says how many forms and
/// families it has (`"81 forms in 14 families: ..."`), which is a few dozen bytes a kind.
fn index_of(rows: &[(Kind, &str, &str)], aliases: usize) -> Json {
    // (Each kind's families in the table's order, wherever their forms stand in it.)
    let mut kinds: Vec<(Kind, Families)> = Vec::new();
    for kind in [Kind::Plane, Kind::Curve, Kind::Solid] {
        let mut families: Vec<(&str, Vec<&str>)> = Vec::new();
        for &(_, family, name) in rows.iter().filter(|r| r.0 == kind) {
            match families.iter_mut().find(|f| f.0 == family) {
                Some(f) => f.1.push(name),
                None => families.push((family, vec![name])),
            }
        }
        kinds.push((kind, families));
    }
    let rest = |out: &mut Vec<(&'static str, Json)>| {
        out.push(("aliases", Json::from(format!("{aliases} more words name these (cube, ball, donut, hexagon, pill...): formae_get takes them too"))));
        out.push(("figure", Json::from("measured human: {\"op\": \"homo_body\"|\"homo_head\"|\"figure\"}, \"rig\": {\"homo\": {\"jaw\": true}}; formae_list {\"figures\": true} or formae_get {\"name\": \"homo_body\"}")));
        out.push((
            "ask",
            Json::from("formae_get {\"name\": \"gear\"}: parameters & snippets. formae_list {\"family\": \"gear\"} or {\"word\": \"star\"}: rows. Solid: {\"op\": \"form\", \"form\": NAME, \"args\": {...}}; plane: outline {\"form\": NAME} (extrude, loft, lathe, sweep) or shape2d."),
        ));
    };
    // `shown`: the names a family's line keeps (`None`: all of them).
    let answer = |shown: Option<usize>| {
        let mut out: Vec<(&'static str, Json)> = Vec::new();
        for (kind, families) in &kinds {
            let lines = families.iter().map(|(family, names)| match shown {
                Some(k) if names.len() > k => {
                    let mut line = format!("{family} ({}):", names.len());
                    for n in &names[..k] {
                        line.push(' ');
                        line.push_str(n);
                    }
                    Json::from(format!("{line} +{} more", names.len() - k))
                }
                _ => Json::from(format!("{family}: {}", names.join(" "))),
            });
            out.push((kind.name(), Json::arr(lines)));
        }
        rest(&mut out);
        Json::obj(out)
    };
    let fits = |j: &Json| j.to_string().len() <= MAX_INDEX_BYTES;
    let all = answer(None);
    if fits(&all) {
        return all;
    }
    let widest = kinds.iter().flat_map(|k| k.1.iter().map(|f| f.1.len())).max().unwrap_or(0);
    for k in (0..widest).rev() {
        let cut = answer(Some(k));
        if fits(&cut) {
            return cut;
        }
    }
    let mut out: Vec<(&'static str, Json)> = Vec::new();
    for (kind, families) in &kinds {
        let forms: usize = families.iter().map(|f| f.1.len()).sum();
        out.push((kind.name(), Json::arr([Json::from(format!("{forms} forms in {} families: formae_list {{\"kind\": \"{}\", \"rows\": true}} gives their rows", families.len(), kind.name()))])));
    }
    rest(&mut out);
    Json::obj(out)
}

/// What starts from the measured human figure, read from the modeller's own field tables.
fn figures() -> Json {
    let fields = |shape: &str| Json::arr(specula_model::shape_fields(shape).unwrap_or_default().into_iter().map(|(n, req, takes)| Json::obj([("name", Json::from(n)), ("required", Json::from(req)), ("takes", Json::from(takes))])));
    Json::arr([
        Json::obj([
            ("name", Json::from("figure")),
            ("what", Json::from("a measured human body (specula-corpus): a sex, a stature, a weight and named traits give its surface and its skeleton (docs/design/FIGURE.md)")),
            ("as_shape", Json::from("{\"op\": \"figure\", ...}: a recipe part's shape")),
            ("as_rig", Json::from("\"rig\": {\"figure\": {...}}: the same fields give the recipe's skeleton, eighteen bones that the motion tools know by name")),
            ("fields", fields("figure")),
        ]),
        Json::obj([
            ("name", Json::from("homo_body")),
            ("what", Json::from("complete watertight parametric human body (bald head, 5-finger hands, 5-toe feet, eyeballs) with 19-bone jaw rig, analytic skinning, and realistic|anime styles; formae_get {\"name\": \"homo_body\"} gives a ready-to-paste recipe")),
            ("as_shape", Json::from("{\"op\": \"homo_body\", \"sex\": \"male\", \"stature\": 1.76, \"weight\": 78, \"style\": \"realistic\"}")),
            ("as_rig", Json::from("\"rig\": {\"homo\": {\"sex\": \"male\", \"stature\": 1.76, \"weight\": 78, \"jaw\": true}} (add \"style\": \"anime\" to match anime proportions)")),
            ("fields", fields("homo_body")),
        ]),
        Json::obj([
            ("name", Json::from("homo_head")),
            ("what", Json::from("watertight parametric human head (54 face landmarks, eyes, openable mouth) with neck/head/jaw analytic skinning; formae_get {\"name\": \"homo_head\"} gives a ready-to-paste recipe")),
            ("as_shape", Json::from("{\"op\": \"homo_head\", \"sex\": \"female\", \"style\": \"realistic\"}")),
            ("as_rig", Json::from("\"rig\": {\"homo\": {\"sex\": \"female\", \"jaw\": true}}")),
            ("fields", fields("homo_head")),
        ]),
    ])
}

/// Ready-to-paste answer from `formae_get` for `"homo_body"` (and aliases `"human"`, `"person"`,
/// `"character"`) or `"homo_head"` (and `"head"`), strictly under [`MAX_SHORT_BYTES`].
fn human_figure_answer(op: &'static str, asked: &str) -> Result<Json, String> {
    let fields: Vec<Json> = specula_model::shape_fields(op)
        .unwrap_or_default()
        .into_iter()
        .map(|(n, req, takes)| Json::from(format!("{n}{}: {takes}", if req { " (required)" } else { "" })))
        .collect();
    let (about, recipe_json, shape_json, rig_json) = if op == "homo_body" {
        let recipe = Json::parse(specula_model::SCHEMA_PERSON_EXAMPLE).map_err(|e| format!("person example: {e:?}"))?;
        (
            "watertight parametric human body (bald head, 5-finger hands, 5-toe feet, eyeballs) with 19-bone jaw rig and analytic skinning; resize by stature/weight/age/traits or morph style: realistic|anime",
            recipe,
            Json::obj([
                ("op", Json::from("homo_body")),
                ("sex", Json::from("male")),
                ("stature", Json::from(1.76)),
                ("weight", Json::from(78)),
                ("style", Json::from("realistic")),
            ]),
            Json::obj([(
                "homo",
                Json::obj([
                    ("sex", Json::from("male")),
                    ("stature", Json::from(1.76)),
                    ("weight", Json::from(78)),
                    ("jaw", Json::from(true)),
                ]),
            )]),
        )
    } else {
        let recipe = Json::obj([
            ("name", Json::from("person_head")),
            ("rig", Json::obj([("homo", Json::obj([("sex", Json::from("female")), ("jaw", Json::from(true))]))])),
            (
                "parts",
                Json::arr([Json::obj([
                    ("name", Json::from("head")),
                    ("material", Json::from("painted")),
                    ("shape", Json::obj([("op", Json::from("homo_head")), ("sex", Json::from("female")), ("style", Json::from("realistic"))])),
                ])]),
            ),
        ]);
        (
            "watertight parametric human head (54 face landmarks, eyes, openable mouth) with neck/head/jaw analytic skinning and realistic|anime styles",
            recipe,
            Json::obj([("op", Json::from("homo_head")), ("sex", Json::from("female")), ("style", Json::from("realistic"))]),
            Json::obj([("homo", Json::obj([("sex", Json::from("female")), ("jaw", Json::from(true))]))]),
        )
    };
    let mut out: Vec<(&'static str, Json)> = vec![
        ("name", Json::from(op)),
        ("about", Json::from(about)),
        (
            "snippets",
            Json::obj([
                ("recipe", recipe_json),
                ("recipe_shape", shape_json),
                ("recipe_rig", rig_json),
            ]),
        ),
        ("fields", Json::arr(fields)),
    ];
    if asked != op {
        out.push(("alias_of", Json::from(op)));
    }
    out.push((
        "next",
        Json::from(format!(
            "save snippets.recipe under assets/models/ and call model_build; add \"style\": \"anime\" on both shape and rig.homo for anime proportions; model_schema {{\"of\": \"{op}\"}} lists every field; anim_set + anim_check add and verify walk/idle motions"
        )),
    ));
    let answer = Json::obj(out);
    if answer.to_string().len() > MAX_SHORT_BYTES {
        return Err(format!("the answer for '{op}' would pass {MAX_SHORT_BYTES} bytes"));
    }
    Ok(answer)
}

fn list_tool(args: &Json) -> Result<Json, String> {
    check_keys(args, "formae_list", &[&["kind", "family", "word", "cursor", "limit", "rows", "figures"]])?;
    let flag = |key: &str| -> Result<bool, String> {
        match args.get(key) {
            None | Some(Json::Null) => Ok(false),
            Some(v) => v.as_bool().ok_or_else(|| format!("'{key}' is true or false")),
        }
    };
    let (rows_asked, figures_asked) = (flag("rows")?, flag("figures")?);
    let filtered = ["kind", "family", "word", "cursor", "limit"].iter().any(|k| args.get(k).is_some_and(|v| !v.is_null()));
    if !filtered && !rows_asked {
        let mut out = index();
        if figures_asked {
            out.set("figures", figures());
        }
        return Ok(out);
    }
    let kind = kind_arg(args)?;
    let family = text(args, "family", 32)?;
    let word = text(args, "word", MAX_WORD)?.map(|w| w.to_ascii_lowercase());
    let limit = int_arg(args, "limit", 1, MAX_LIST as u64)?.map_or(DEFAULT_LIST, |l| l as usize);    let cursor = match text(args, "cursor", 16)? {
        None => 0,
        Some(c) => c.parse::<usize>().map_err(|_| "'cursor' is the next_cursor of the page before".to_string())?,
    };
    if let Some(f) = &family {
        if !formae::forms().iter().any(|x| x.family.name() == f.as_str()) {
            let mut all: Vec<&str> = formae::forms().iter().map(|x| x.family.name()).collect();
            all.dedup();
            return Err(format!("no family is called '{f}': {}", all.join(", ")));
        }
    }
    let matches = |f: &formae::Form| {
        kind.is_none_or(|k| f.kind == k)
            && family.as_deref().is_none_or(|fam| f.family.name() == fam)
            && word.as_deref().is_none_or(|w| f.name.contains(w) || f.about.to_ascii_lowercase().contains(w) || formae::aliases().iter().any(|a| a.of == f.name && a.name.contains(w)))
    };
    let all: Vec<&formae::Form> = formae::forms().iter().filter(|f| matches(f)).collect();
    let mut rows = Vec::new();
    let mut bytes = 0usize;
    let mut next = None;
    for (i, f) in all.iter().enumerate().skip(cursor) {
        let r = row(f);
        let n = r.to_string().len();
        if rows.len() >= limit || bytes + n > MAX_ROWS_BYTES {
            next = Some(i);
            break;
        }
        bytes += n;
        rows.push(r);
    }
    let mut out = vec![("forms", Json::arr(rows)), ("matched", Json::from(all.len())), ("of", Json::from(formae::forms().len()))];
    if figures_asked {
        out.push(("figures", figures()));
    }
    out.push(("next", Json::from("a parameter goes in \"args\" ({\"op\": \"form\", \"form\": \"gear\", \"args\": {\"teeth\": 12}}); formae_get {\"name\": NAME} for one form's ranges, the raised and drawn forms, and with \"full\": true its measures and anchors")));
    if let Some(n) = next {
        out.push(("next_cursor", Json::from(n.to_string())));
    }
    Ok(Json::obj(out))
}

fn measures_json(m: &formae::Measures) -> Json {
    let mut f: Vec<(&'static str, Json)> = Vec::new();
    if let Some(s) = m.size {
        f.push(("size", Json::from(s)));
    }
    if let Some(b) = m.boundary {
        f.push(("boundary", Json::from(b)));
    }
    if let Some(c) = m.centroid {
        f.push(("centroid", Json::arr(c.map(Json::from))));
    }
    if let Some((lo, hi)) = m.bounds {
        f.push(("bounds", Json::arr([Json::arr(lo.map(Json::from)), Json::arr(hi.map(Json::from))])));
    }
    if let Some(s) = m.series {
        f.push(("series", Json::from(s)));
    }
    Json::obj(f)
}

fn get_tool(args: &Json) -> Result<Json, String> {
    check_keys(args, "formae_get", &[&["name", "kind", "args", "detail", "view", "full"]])?;
    let name = text(args, "name", MAX_WORD)?.ok_or("'name' (a form's name or alias) is required")?;
    let kind = kind_arg(args)?;
    if kind.is_none() || kind == Some(Kind::Solid) {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "homo_body" | "human" | "person" | "character" => return human_figure_answer("homo_body", &lower),
            "homo_head" | "head" => return human_figure_answer("homo_head", &lower),
            _ => {}
        }
    }
    let found = look_up(&name, kind)?;
    let given = given(&found, args.get("args"), "formae_get")?;
    let detail = detail_of(args.get("detail"), "formae_get")?;
    let view_name = text(args, "view", 32)?.unwrap_or_else(|| "isometric".to_string());
    let view = draw::view(&view_name).ok_or_else(|| format!("'view' must be one of {}", view_names().join(", ")))?;
    let f = found.form;
    let full = match args.get("full") {
        None | Some(Json::Null) => false,
        Some(v) => v.as_bool().ok_or("'full' is true or false")?,
    };
    if !full {
        return short_answer(found, &given, detail, &view);
    }
    let params: Vec<Json> = formae::params_of(&found)
        .iter()
        .map(|p| {
            let mut o = vec![("name", Json::from(p.name)), ("about", Json::from(p.about)), ("unit", Json::from(p.unit.name())), ("default", Json::from(p.default)), ("min", Json::from(p.min)), ("max", Json::from(p.max))];
            if p.integer {
                o.push(("integer", Json::from(true)));
            }
            if let Some(g) = given.iter().find(|g| g.0 == p.name) {
                o.push(("given", Json::from(g.1)));
            }
            Json::obj(o)
        })
        .collect();
    let mut out: Vec<(&'static str, Json)> = vec![
        ("name", Json::from(f.name)),
        ("kind", Json::from(f.kind.name())),
        ("family", Json::from(f.family.name())),
        ("about", Json::from(f.about)),
        ("origin", Json::from(f.origin)),
        ("curved", Json::from(f.curved)),
        ("params", Json::arr(params)),
        ("detail", Json::obj([("asked", Json::from(detail)), ("min", Json::from(formae::DETAIL_MIN)), ("max", Json::from(formae::DETAIL_MAX)), ("default", Json::from(formae::DETAIL_DEFAULT))])),
        ("kin", Json::arr(f.kin.iter().map(|k| Json::from(*k)))),
    ];
    if let Some(a) = found.alias {
        out.push(("alias", Json::obj([("word", Json::from(a.name)), ("of", Json::from(a.of)), ("about", Json::from(a.about))])));
    }
    if let Some(b) = f.band {
        out.push(("band", Json::from(b)));
    }
    let spec = match Spec::of(found, &given) {
        Ok(s) => s,
        Err(e) => {
            out.push(("refused", Json::from(refusal(&e))));
            return Ok(Json::obj(out));
        }
    };
    if let Some(g) = spec.genus() {
        out.push(("genus", Json::from(g)));
    }
    // The guide's proportion class its numbers make (a jug, a jar, a bowl), as an agent asks by it.
    if let Some(c) = formae::proportion(&spec) {
        out.push(("proportion", Json::from(c)));
    }
    let count = spec.count(detail).map_err(|e| refusal_near(&spec, &e, detail))?;
    out.push(("count", Json::obj([("points", Json::from(count.points)), ("parts", Json::from(count.parts))])));
    // The numbers given that the build does not read here, and the choice that makes it so (the
    // shape library's review 1 of stage 5, finding 5; bounded by the words given).
    let unused = spec.not_used(&given.iter().map(|g| g.0).collect::<Vec<_>>());
    if !unused.is_empty() {
        out.push(("not_used", Json::arr(unused.iter().map(|u| Json::obj([("name", Json::from(u.name)), ("why", Json::from(u.why.clone()))])))));
    }
    if let Ok(Some(e)) = spec.error(detail) {
        out.push(("error_at_detail_m", Json::from(e)));
    }
    if let Ok(m) = spec.closed() {
        out.push(("closed", measures_json(&m)));
    }
    let built = if count.points > MAX_GET_POINTS {
        out.push(("built", Json::obj([("not_built", Json::from(format!("{} points at detail {detail}; formae_get builds at most {MAX_GET_POINTS}: ask at a lower detail", count.points)))])));
        None
    } else {
        match spec.build(detail) {
            Ok(b) => {
                let mut m = vec![("measures", measures_json(&b.measures())), ("chord_error_m", Json::from(b.chord_error()))];
                if let Built::Mesh(mesh) = &b {
                    m.push(("faceting", Json::arr(mesh.rounds().iter().map(|r| Json::obj([("turn_deg", Json::from(r.turn_deg)), ("radius_m", Json::from(r.radius))])))));
                }
                out.push(("built", Json::obj(m)));
                Some(b)
            }
            Err(e) => {
                let mut r = vec![("refused", Json::from(refusal(&e)))];
                if let Some(n) = nearest_json(&spec, &e, detail) {
                    r.push(n);
                }
                out.push(("built", Json::obj(r)));
                None
            }
        }
    };
    if let Ok(anchors) = spec.anchors() {
        out.push((
            "anchors",
            Json::arr(anchors.iter().take(MAX_ANCHORS).map(|a| {
                let mut o = vec![("name", Json::from(a.name.as_str())), ("at", Json::arr(a.at.map(Json::from)))];
                if let Some(d) = a.dir {
                    o.push(("dir", Json::arr(d.map(Json::from))));
                }
                Json::obj(o)
            })),
        ));
    }
    out.push(("snippets", snippets(&spec, &found, &given, detail, &view, built.as_ref())));
    let answer = Json::obj(out);
    if answer.to_string().len() > MAX_ANSWER_BYTES {
        return Err(format!("the answer for '{}' would pass {MAX_ANSWER_BYTES} bytes: ask at a lower detail", f.name));
    }
    Ok(answer)
}

/// What `args_shortened` says in a short answer shortened to stage 1, 2 or 3 (each under 120
/// bytes as JSON: held by a test).
pub const ARGS_SHORTENED: [&str; 3] = [
    "the about text of each parameter not given is left out; \"full\": true has it",
    "the about text of every parameter is left out; \"full\": true has it",
    "only the parameters' names and the values given; \"full\": true has their defaults, units, ranges and about text",
];

/// A parameter's line in the short answer at a stage of shortening: 0 the whole line (name,
/// default and unit, range, "whole", ", given X", and its about text); 1 the about text left out
/// where the parameter was not given; 2 left out everywhere; 3 the name and ", given X" only.
fn arg_line(p: &formae::Param, given: &[(&'static str, f64)], stage: usize) -> String {
    let g = given.iter().find(|g| g.0 == p.name);
    let given = g.map_or(String::new(), |g| format!(", given {}", g.1));
    if stage >= 3 {
        return format!("{}{given}", p.name);
    }
    let head = format!("{} ({}..{}{}){given}", param_short(p), p.min, p.max, if p.integer { ", whole" } else { "" });
    if stage == 2 || (stage == 1 && g.is_none()) {
        head
    } else {
        format!("{head}: {}", p.about)
    }
}

/// `formae_get`'s answer unless `full` is asked: the snippets first, then the parameters in a
/// line each (name, default and unit, range), the count at the detail, and what `full` adds.
/// Nothing is built: the snippets are the name and the numbers.
///
/// When the whole answer passes `MAX_SHORT_BYTES`, the parameters' lines shorten by a fixed order
/// ([`arg_line`]'s stages 1 to 3), the first stage that fits is used, and `args_shortened` says
/// what was left out. The snippets, `not_used`, `count`, `proportion`, `detail` and `alias_of`
/// are never shortened. Because each given value is echoed in the snippets and in `args` (four
/// times for a solid), every word and alias fits at or under `MAX_SHORT_BYTES` whenever each
/// non-integer given argument prints in at most 11 characters (tightest on `mug` at
/// `profile = 1`, `part = 0`); past that width (for instance, every argument given as a
/// long-printing float), stage 3 still passes `MAX_SHORT_BYTES` and the call returns a bounded
/// refusal directing the caller to `"full": true`.
fn short_answer(found: Found, given: &[(&'static str, f64)], detail: u32, view: &draw::View) -> Result<Json, String> {
    let f = found.form;
    let spec = match Spec::of(found, given) {
        Ok(s) => s,
        Err(e) => return Ok(Json::obj([("name", Json::from(f.name)), ("refused", Json::from(refusal(&e)))])),
    };
    let count = spec.count(detail).map_err(|e| refusal_near(&spec, &e, detail))?;
    let params = formae::params_of(&found);
    let mut out: Vec<(&'static str, Json)> = vec![
        ("name", Json::from(spec.name())),
        ("about", Json::from(f.about)),
        ("snippets", snippets(&spec, &found, given, detail, view, None)),
        ("args", Json::arr(params.iter().map(|p| Json::from(arg_line(p, given, 0))))),
    ];
    if let Some(a) = found.alias {
        out.push(("alias_of", Json::from(a.of)));
    }
    let unused = spec.not_used(&given.iter().map(|g| g.0).collect::<Vec<_>>());
    if !unused.is_empty() {
        out.push(("not_used", Json::arr(unused.iter().map(|u| Json::from(format!("{}: {}", u.name, u.why))))));
    }
    if let Some(c) = formae::proportion(&spec) {
        out.push(("proportion", Json::from(c)));
    }
    if f.curved {
        out.push(("detail", Json::from(format!("{detail}: segments in a full turn, {}..{}", formae::DETAIL_MIN, formae::DETAIL_MAX))));
    }
    out.push(("count", Json::from(format!("{} points, {} parts", count.points, count.parts))));
    out.push(("full", Json::from("\"full\": true adds the measures in closed form and as built, the error at this detail, the anchors, the kin and a drawing")));
    // (Its ceiling: every word fits whole with no argument given, and fits at or under
    // `MAX_SHORT_BYTES` with every argument given up to 11 printed chars per non-integer
    // argument; hostile long-printing floats hit the bounded refusal below.)
    match first_fit(&Json::obj(out), &params, given, MAX_SHORT_BYTES) {
        Some((_, answer)) => Ok(answer),
        None => Err(format!("the short answer for '{}' would pass {MAX_SHORT_BYTES} bytes: ask with \"full\": true", f.name)),
    }
}

/// The short answer `whole` with its parameters' lines at `stage` ([`arg_line`]) and, past stage
/// 0, `args_shortened` after them saying what was left out; every other key as it is.
fn at_stage(whole: &Json, params: &[formae::Param], given: &[(&'static str, f64)], stage: usize) -> Json {
    let Json::Obj(pairs) = whole else { return whole.clone() };
    let mut out: Vec<(String, Json)> = Vec::with_capacity(pairs.len() + 1);
    for (k, v) in pairs {
        match k.as_str() {
            "args_shortened" => {}
            "args" => {
                out.push((k.clone(), Json::arr(params.iter().map(|p| Json::from(arg_line(p, given, stage))))));
                if stage > 0 {
                    out.push(("args_shortened".to_string(), Json::from(ARGS_SHORTENED[stage - 1])));
                }
            }
            _ => out.push((k.clone(), v.clone())),
        }
    }
    Json::Obj(out)
}

/// The first stage of the short answer `whole` (given at stage 0, returned as it is when it fits)
/// whose whole text, `args_shortened` counted, is at most `ceiling` bytes; `None` when even the
/// names alone pass it.
fn first_fit(whole: &Json, params: &[formae::Param], given: &[(&'static str, f64)], ceiling: usize) -> Option<(usize, Json)> {
    if whole.to_string().len() <= ceiling {
        return Some((0, whole.clone()));
    }
    (1..=ARGS_SHORTENED.len()).map(|s| (s, at_stage(whole, params, given, s))).find(|(_, a)| a.to_string().len() <= ceiling)
}

/// Snippets ready to paste: the recipe part, the recipe outline, the shape2d item, the raised
/// forms of a plane figure, a solid drawn in a view.
fn snippets(spec: &Spec, found: &Found, given: &[(&'static str, f64)], detail: u32, view: &draw::View, built: Option<&Built>) -> Json {
    let name = spec.name();
    let args = args_json(found, given);
    let base = |extra: Vec<(&'static str, Json)>| {
        let mut o = vec![("form", Json::from(name))];
        if !given.is_empty() {
            o.push(("args", args.clone()));
        }
        o.push(("detail", Json::from(detail)));
        o.extend(extra);
        Json::obj(o)
    };
    let mut s: Vec<(&'static str, Json)> = Vec::new();
    match found.form.kind {
        Kind::Solid => {
            let mut part = vec![("op", Json::from("form")), ("form", Json::from(name))];
            if !given.is_empty() {
                part.push(("args", args.clone()));
            }
            part.push(("detail", Json::from(detail)));
            s.push(("recipe_shape", Json::obj(part)));
            let item = |extra: (&'static str, Json)| {
                let mut o = vec![("solid", Json::from(name))];
                if !given.is_empty() {
                    o.push(("args", args.clone()));
                }
                o.push(("detail", Json::from(detail)));
                o.push(extra);
                o.push(("fill", Json::from("#8c96a3")));
                Json::obj(o)
            };
            s.push(("shape2d_drawn", Json::obj([("items", Json::arr([item(("view", Json::from(view.name)))]))])));
            s.push(("shape2d_layers", Json::obj([("items", Json::arr([item(("layers", Json::obj([("count", Json::from(8)), ("axis", Json::from("y")), ("step", Json::arr([Json::from(0.0), Json::from(0.02)]))])))]))])));
            if let Some(Built::Mesh(mesh)) = built {
                if (mesh.faces.len() as u64) <= MAX_DRAW_FACES {
                    match draw::draw(mesh, view.projection) {
                        Ok(d) => s.push(("drawing", Json::obj([("view", Json::from(view.name)), ("polygons", Json::from(d.polygons.len())), ("convex", Json::from(d.convex))]))),
                        Err(e) => s.push(("drawing", Json::obj([("refused", Json::from(refusal(&e)))]))),
                    }
                }
            }
        }
        Kind::Plane => {
            s.push(("recipe_outline", base(Vec::new())));
            s.push(("recipe_raised", Json::obj([("op", Json::from("form")), ("form", Json::from(name)), ("detail", Json::from(detail)), ("raise", Json::obj([("as", Json::from("slab")), ("thickness", Json::from(0.1))]))])));
            s.push(("raised_as", Json::arr(formae::raise::RAISED.iter().map(|r| Json::from(*r)))));
            s.push(("shape2d_item", Json::obj([("items", Json::arr([base(vec![("fill", Json::from("#8c96a3"))])]))])));
        }
        _ => {
            let mut o = vec![("form", Json::from(name))];
            if !given.is_empty() {
                o.push(("args", args.clone()));
            }
            o.push(("detail", Json::from(detail)));
            o.push(("stroke", Json::obj([("width", Json::from(0.02)), ("color", Json::from("#8c96a3"))])));
            s.push(("shape2d_item", Json::obj([("items", Json::arr([Json::obj(o)]))])));
            if let Some(b) = found.form.band {
                s.push(("band", Json::from(format!("'{b}' is this curve with a width: a plane figure, to fill, raise or extrude"))));
            }
        }
    }
    Json::obj(s)
}

pub fn definitions() -> Vec<ToolDef> {
    let s = |max: usize, d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    let int = |lo: u64, hi: u64, d: &str| Json::obj([("type", Json::from("integer")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    let schema = |props: Vec<(&str, Json)>, required: &[&str]| Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr(required.iter().map(|r| Json::from(*r))))]);
    let kind = || s(16, "plane, curve or solid.");
    vec![
        ToolDef {
            name: "formae_list".into(),
            description: format!(
                "The shape library: named plane figures, curves and solids to build from by name and change by numbers (a gear, a heart, \
                 an arch, a star, a torus, a gem, a capsule...), cheaper than writing their points. With nothing asked: every name by kind \
                 and family on a few lines (under {MAX_INDEX_BYTES} bytes) and how to ask for more. With kind, family or word (in a name, \
                 an alias or its line), or rows: true: rows that paste (the recipe shape, a plane figure's outline in an extrusion and its \
                 shape2d item), with each parameter's default; at most {MAX_LIST} rows and {MAX_ROWS_BYTES} bytes a page, next_cursor for \
                 the next. figures: true adds the measured human figure's fields (the modeller's own). Read-only."
            ),
            input_schema: schema(
                vec![
                    ("kind", kind()),
                    ("family", s(32, "Only this family (triangle, polygon, circle, arch, spiral, platonic, archimedean, catalan, sphere, torus, sweep...: formae_list with nothing asked names them).")),
                    ("word", s(MAX_WORD, "Only forms whose name, an alias or its line has this word.")),
                    ("cursor", s(16, "next_cursor of the page before.")),
                    ("limit", int(1, MAX_LIST as u64, "Rows a page (default 20).")),
                    ("rows", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Rows of every form, paged, with no filter."))])),
                    ("figures", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Add the measured human figure's fields."))])),
                ],
                &[],
            ),
        },
        ToolDef {
            name: "formae_get".into(),
            description: format!(
                "One form of the shape library by its name or an alias, short: snippets to paste first (the recipe shape or outline, a \
                 plane figure raised, the shape2d item, a solid drawn in a view or cut into layers), with the arguments given (defaults \
                 otherwise) and the detail (segments in a full turn, {}..{}); then each parameter's default, unit and range (shortened, and said, \
                 when a long list would pass the answer's size), and the point count. full: true adds its measures in closed form and as built, the error at that detail, its anchors, its kin \
                 in the other dimensions and a drawing (it builds at most {MAX_GET_POINTS} points). An unknown name answers with the \
                 nearest. Read-only.",
                formae::DETAIL_MIN,
                formae::DETAIL_MAX
            ),
            input_schema: schema(
                vec![
                    ("name", s(MAX_WORD, "The form's name or an alias (heart, cube, donut...).")),
                    ("kind", kind()),
                    ("args", Json::obj([("type", Json::from("object")), ("maxProperties", Json::from(MAX_ARGS)), ("description", Json::from("The form's parameters by name, numbers (formae_get with no args lists them)."))])),
                    ("detail", int(u64::from(formae::DETAIL_MIN), u64::from(formae::DETAIL_MAX), "Segments in a full turn (default 64).")),
                    ("view", s(32, "The view a solid's drawing snippet uses (default isometric): top, front, side, isometric, game_isometric, dimetric, cavalier, cabinet.")),
                    ("full", Json::obj([("type", Json::from("boolean")), ("description", Json::from("Add the measures, the error, the anchors, the kin and a drawing."))])),
                ],
                &["name"],
            ),
        },
        ToolDef {
            name: "model_schema".into(),
            description: format!(
                "How a model recipe is written, from the table the builder itself reads. With nothing asked: the whole format in one \
                 short answer (under {} bytes): what a recipe file is and where it goes, a recipe's fields, a part's fields, every \
                 shape and operation on a line each (what it needs, then what it may take), every generator by name with what it \
                 makes, and a whole recipe that builds, to start from. With of: a shape's, an operation's or a generator's name (or \
                 outline, part, recipe): every field of that one thing with what each takes (under {} bytes; a generator's fields are \
                 said only there). Ask this before writing a recipe: a wrong field costs a refused build. Read-only.",
                specula_model::SCHEMA_FIRST_BYTES,
                specula_model::SCHEMA_OF_BYTES
            ),
            input_schema: schema(vec![("of", s(MAX_WORD, "One shape, operation or generator by name (extrude, sdf, form, rotate, scatter...), or outline, part, recipe. Left out: the whole format, short."))], &[]),
        },
    ]
}

/// `model_schema`: a recipe's format ([`specula_model::recipe_schema`]).
fn schema_tool(args: &Json) -> Result<Json, String> {
    let of = text(args, "of", MAX_WORD)?;
    specula_model::recipe_schema(of.as_deref())
}

#[cfg(test)]
mod tests;
