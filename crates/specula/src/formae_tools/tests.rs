//! The shape library's tools and items, tested in-process.

use super::*;
use crate::formae_items::{MAX_ITEM_LAYERS, MAX_ITEM_SOLID_POINTS};

fn j(text: &str) -> Json {
    Json::parse(text).unwrap()
}

fn ok(name: &str, args: &str) -> Json {
    let r = match name {
        "formae_list" => list_tool(&j(args)),
        "model_schema" => schema_tool(&j(args)),
        _ => get_tool(&j(args)),
    };
    r.unwrap_or_else(|e| panic!("{name} {args}: {e}"))
}

/// The catalogue lists every form, page by page, under its ceiling, and the figure with the
/// modeller's own fields for it.
#[test]
fn the_catalogue_lists_every_form_and_the_figure() {
    let all: Vec<String> = formae::forms().iter().map(|f| f.name.to_string()).collect();
    // The first answer: every name, by kind and family, under its small ceiling, the figure
    // named and how to ask; no rows and no figure's fields.
    let first = ok("formae_list", "{}");
    let text = first.to_string();
    assert!(text.len() <= MAX_INDEX_BYTES, "the first answer is {} bytes", text.len());
    assert!(first.get("forms").is_none() && first.get("figures").is_none(), "{text}");
    // (Every form is named, or counted on its family's line: see `index_holds_any_table`.)
    let rows = commonest_first(formae::forms());
    check_index(&first, &rows);
    assert!(text.contains("figure") && text.contains("formae_get"), "{text}");
    // Rows, every one, page by page under their ceiling, each with what pastes.
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..100 {
        let args = match &cursor {
            None => r#"{"rows": true, "limit": 200}"#.to_string(),
            Some(c) => format!(r#"{{"limit": 200, "cursor": "{c}"}}"#),
        };
        let a = ok("formae_list", &args);
        assert!(a.to_string().len() <= MAX_ROWS_BYTES + 1024, "a page of {} bytes", a.to_string().len());
        for r in a.get("forms").and_then(Json::as_array).unwrap() {
            assert!(r.get("recipe_shape").is_some() || r.get("shape2d_item").is_some(), "{r}");
            seen.push(r.get("name").and_then(Json::as_str).unwrap().to_string());
        }
        assert!(a.get("figures").is_none());
        cursor = a.get("next_cursor").and_then(Json::as_str).map(str::to_string);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, all);
    // The figure's fields, when asked for: the modeller's own.
    for args in [r#"{"figures": true}"#, r#"{"word": "heart", "figures": true}"#] {
        let a = ok("formae_list", args);
        let fig = a.get("figures").and_then(Json::as_array).unwrap();
        let fields = fig[0].get("fields").and_then(Json::as_array).unwrap();
        let names: Vec<&str> = fields.iter().filter_map(|f| f.get("name").and_then(Json::as_str)).collect();
        let want: Vec<&str> = specula_model::shape_fields("figure").unwrap().iter().map(|f| f.0).collect();
        assert!(!want.is_empty() && names == want, "{names:?} against {want:?}");
    }
    let solids = ok("formae_list", r#"{"kind": "solid", "family": "platonic"}"#);
    let rows = solids.get("forms").and_then(Json::as_array).unwrap();
    assert!(!rows.is_empty() && rows.iter().all(|r| r.get("kind").and_then(Json::as_str) == Some("solid")));
    let hearts = ok("formae_list", r#"{"word": "heart"}"#);
    assert!(hearts.get("forms").and_then(Json::as_array).unwrap().iter().any(|r| r.get("name").and_then(Json::as_str) == Some("heart")));
    assert!(list_tool(&j(r#"{"family": "nope"}"#)).is_err());
    assert!(list_tool(&j(r#"{"limit": 1000}"#)).is_err());
    assert!(list_tool(&j(r#"{"colour": "red"}"#)).is_err());
}

/// `formae_get` of every form and alias answers under its ceiling with its parameters, counts
/// and snippets; an unknown word answers with the nearest; a count past what it builds is
/// answered without the measures as built.
#[test]
fn every_form_is_answered_under_its_ceiling() {
    let mut words: Vec<(String, &str)> = formae::forms().iter().map(|f| (f.name.to_string(), f.kind.name())).collect();
    words.extend(formae::aliases().iter().map(|a| (a.name.to_string(), a.kind.name())));
    for (w, k) in &words {
        for detail in [8, 64] {
            let a = ok("formae_get", &format!(r#"{{"name": "{w}", "kind": "{k}", "detail": {detail}, "full": true}}"#));
            assert!(a.to_string().len() <= MAX_ANSWER_BYTES, "{w}");
            assert!(a.get("params").is_some() && a.get("count").is_some() && a.get("snippets").is_some() && a.get("kin").is_some(), "{w}: {a}");
        }
        // Short, by default: the snippets first, and nothing that needs a build.
        let a = ok("formae_get", &format!(r#"{{"name": "{w}", "kind": "{k}"}}"#));
        let text = a.to_string();
        assert!(text.len() <= MAX_SHORT_BYTES, "{w}: {} bytes", text.len());
        assert!(a.get("snippets").is_some() && a.get("args").is_some() && a.get("kin").is_none() && a.get("built").is_none(), "{w}: {a}");
        assert!(text.find("\"snippets\"") < text.find("\"args\""), "{w}: the snippets come first");
    }
    let e = get_tool(&j(r#"{"name": "icosahedrn"}"#)).unwrap_err();
    assert!(e.contains("icosahedron"), "{e}");
    let e = get_tool(&j(r#"{"name": "torus", "args": {"tub": 1}}"#)).unwrap_err();
    assert!(e.contains("tube"), "{e}");
    // A call written for the older `bowl` (the open shell) is refused with the library's own
    // words: the new parameters, and the shell's new name.
    for old in ["radius", "thickness"] {
        let e = get_tool(&j(&format!(r#"{{"name": "bowl", "kind": "solid", "args": {{"{old}": 0.1}}}}"#))).unwrap_err();
        assert!(e.contains("bowl_shell") && e.contains("height_ratio") && e.contains("unknown_param"), "{old}: {e}");
    }
    let big = ok("formae_get", r#"{"name": "sphere", "detail": 4096, "full": true}"#);
    assert!(big.get("built").and_then(|b| b.get("not_built")).is_some(), "{big}");
}

/// A vessel's proportion class (the guide's words an agent asks by) is in both answers, as the
/// library reads it from the numbers; a form with none has none.
#[test]
fn a_vessels_proportion_class_is_shown() {
    let cases = [("jug", "", "medium"), ("jug", r#", "args": {"height_ratio": 2.5}"#, "slender"), ("pitcher", "", "medium"), ("jar", r#", "args": {"height_ratio": 0.7}"#, "wide"), ("ginger_jar", "", "medium"), ("bowl", "", "shallow"), ("bowl", r#", "args": {"height_ratio": 1.1}"#, "deep")];
    for (w, args, want) in cases {
        for full in [false, true] {
            let a = ok("formae_get", &format!(r#"{{"name": "{w}", "kind": "solid"{args}, "full": {full}}}"#));
            assert_eq!(a.get("proportion").and_then(Json::as_str), Some(want), "{w}{args} full {full}: {a}");
        }
    }
    for w in ["dish", "mug", "sphere"] {
        assert!(ok("formae_get", &format!(r#"{{"name": "{w}", "kind": "solid"}}"#)).get("proportion").is_none(), "{w}");
    }
}

/// Measures as built and in closed form are the library's: a ball's volume.
#[test]
fn a_balls_measures_are_the_librarys() {
    let a = ok("formae_get", r#"{"name": "sphere", "args": {"radius": 2}, "detail": 64, "full": true}"#);
    let closed = a.get("closed").and_then(|c| c.get("size")).and_then(Json::as_f64).unwrap();
    assert!((closed - 4.0 / 3.0 * std::f64::consts::PI * 8.0).abs() < 1e-9, "{closed}");
    let built = a.get("built").and_then(|b| b.get("measures")).and_then(|m| m.get("size")).and_then(Json::as_f64).unwrap();
    assert!(built < closed && built > 0.98 * closed, "{built} against {closed}");
}

/// The 2D items by a form's name: a heart filled; an annulus with its hole; a curve stroked and
/// refused a fill; a solid drawn, its faces shaded; a solid in layers; refusals as data; the
/// canonical description is the name and the numbers, and parses back to itself.
#[test]
fn shape2d_items_by_name() {
    use crate::two_d::Shape2dSpec;
    let parse = |t: &str| Shape2dSpec::parse(&j(t));
    let heart = parse(r##"{"items": [{"form": "heart", "detail": 32, "at": [1, 2], "scale": 0.5, "fill": "#ff0000"}]}"##).unwrap();
    assert!(heart.mesh().is_some_and(|m| !m.indices.is_empty()));
    assert_eq!(heart.json.to_string(), parse(&heart.json.to_string()).unwrap().json.to_string());
    let canon = heart.json.to_string();
    assert!(canon.contains("\"form\":\"heart\"") && canon.contains("\"detail\":32") && !canon.contains("points"), "{canon}");
    let ring = parse(r##"{"items": [{"form": "annulus", "fill": "#00ff00"}]}"##).unwrap();
    assert!(ring.mesh().is_some_and(|m| !m.indices.is_empty()));
    assert!(parse(r##"{"items": [{"form": "sine_wave", "stroke": {"width": 0.02}}]}"##).is_ok());
    let e = parse(r##"{"items": [{"form": "sine_wave", "fill": "#ffffff"}]}"##).map(|_| ()).unwrap_err();
    assert!(e.contains("open"), "{e}");
    let drawn = parse(r##"{"items": [{"solid": "icosahedron", "view": "isometric", "fill": "#8c96a3"}]}"##).unwrap();
    assert!(drawn.mesh().is_some_and(|m| !m.indices.is_empty()));
    let layered = parse(r##"{"items": [{"solid": "torus", "detail": 16, "layers": {"count": 6, "axis": "y", "step": [0, 0.05]}, "fill": "#8c96a3"}]}"##).unwrap();
    assert!(layered.mesh().is_some_and(|m| !m.indices.is_empty()));
    assert_eq!(layered.json.to_string(), parse(&layered.json.to_string()).unwrap().json.to_string());
    let circle = r##"{"form": "circle", "detail": 4096, "fill": "#fff"}"##;
    let many = format!(r#"{{"items": [{}]}}"#, [circle; 5].join(", "));
    for (bad, says) in [
        (r##"{"items": [{"form": "hart", "fill": "#fff"}]}"##, "heart"),
        (r##"{"items": [{"form": "heart", "args": {"wide": 1}, "fill": "#fff"}]}"##, "takes"),
        (r##"{"items": [{"form": "heart", "detail": 5000, "fill": "#fff"}]}"##, "detail"),
        (r##"{"items": [{"solid": "sphere", "fill": "#fff"}]}"##, "view"),
        (r##"{"items": [{"solid": "sphere", "detail": 4096, "view": "top", "fill": "#fff"}]}"##, "lower detail"),
        (r##"{"items": [{"rect": [0, 0, 1, 1], "detail": 9, "fill": "#fff"}]}"##, "form's name"),
        (many.as_str(), "left"),
        (r##"{"items": [{"solid": "cube", "view": "isometric", "rotate": 30, "fill": "#fff"}]}"##, "view"),
    ] {
        let e = parse(bad).map(|_| ()).unwrap_err();
        assert!(e.contains(says), "{bad}: {e}");
    }
}

/// The dearest item the limits allow is answered: each solid at the finest detail a 2D item
/// takes, drawn from the front (where most are not convex there is a pair search) and cut into
/// the most layers. What it did is said in the assertion's count, never a time.
#[test]
fn the_dearest_items_are_built_within_their_limits() {
    use crate::two_d::Shape2dSpec;
    let mut built = 0;
    for f in formae::forms().iter().filter(|f| f.kind == Kind::Solid) {
        let spec = Spec::of(Found { form: f, alias: None }, &[]).unwrap();
        let best = [8u32, 16, 32, 64, 128, 256].into_iter().rfind(|d| spec.count(*d).is_ok_and(|c| c.points <= MAX_ITEM_SOLID_POINTS && c.parts <= MAX_DRAW_FACES));
        let Some(d) = best else { continue };
        for how in [r#""view": "front""#.to_string(), format!(r#""layers": {{"count": {MAX_ITEM_LAYERS}}}"#)] {
            let text = format!(r##"{{"items": [{{"solid": "{}", "detail": {d}, {how}, "fill": "#8c96a3"}}]}}"##, f.name);
            match Shape2dSpec::parse(&j(&text)) {
                Ok(_) => built += 1,
                Err(e) => assert!(e.contains("left") || e.contains("code"), "{text}: {e}"),
            }
        }
    }
    assert!(built > 100, "{built} of the dearest items built");
}

/// The library is pointed at where a cold agent already looks (stage 3b): `model_build`'s
/// description, the modelling family's line in the catalog, and the library's own catalog lines
/// say how to ask for it. (The project's guide and the first call's brief are held in
/// `scaffold.rs`'s tests, and the modelling document by the library's `doc_table` test.)
#[test]
fn the_library_is_pointed_at_where_an_agent_looks() {
    let defs = crate::tools::definitions();
    let build = defs.iter().find(|d| d.name == "model_build").expect("model_build");
    assert!(build.description.contains("formae_list"), "{}", build.description);
    let model = crate::toolscope::FAMILIES.iter().find(|f| f.name == "model").expect("the model family");
    assert!(model.about.contains("formae_list"), "{}", model.about);
}

/// `model_schema`: a recipe's format is asked for once, answered on the caller's thread, short,
/// and it is pointed at where an agent that is about to write a recipe looks.
#[test]
fn a_recipes_format_is_one_short_answer_and_pointed_at() {
    assert_eq!(crate::tools::CallerThread::of("model_schema"), Some(crate::tools::CallerThread::Formae), "it is answered on the caller's thread");
    let whole = schema_tool(&Json::obj::<&str>([])).unwrap();
    let text = whole.to_string();
    assert!(text.len() <= specula_model::SCHEMA_FIRST_BYTES, "{} bytes", text.len());
    // What a cold agent has to guess without it: a part's name, where a shape goes, how a part
    // is turned, how to build/picture it, and the shape library (model_build's description below
    // tells the agent about closure; schema.rs trimmed "closure" from the first answer in Wave B
    // to preserve SCHEMA_FIRST_HEADROOM).
    for needs in ["the part's name (required)", "\"shape\"", "rotate: deg", "model_build", "\"example\"", "formae_list"] {
        assert!(text.contains(needs), "the first answer does not say {needs:?}: {text}");
    }
    // One thing, field by field; and a wrong name answers with the right ones.
    let extrude = schema_tool(&Json::obj([("of", Json::from("extrude"))])).unwrap().to_string();
    assert!(extrude.contains("outline (required)") && extrude.contains("bevel"), "{extrude}");
    // A generator is named in the first answer, and its fields are said under `of`.
    assert!(text.contains("tree: a tree from its numbers"), "{text}");
    let tree = schema_tool(&Json::obj([("of", Json::from("tree"))])).unwrap().to_string();
    assert!(tree.contains("crown_radius (required): number") && tree.contains("may take crown, orders"), "{tree}");
    assert!(tree.len() <= specula_model::SCHEMA_OF_BYTES, "{} bytes", tree.len());
    let wrong = schema_tool(&Json::obj([("of", Json::from("extrud"))])).unwrap_err();
    assert!(wrong.contains("extrude"), "{wrong}");
    assert!(schema_tool(&Json::obj([("of", Json::from("x".repeat(MAX_WORD + 1)))])).is_err(), "an argument over its limit is refused");
    // Pointed at: the tool an agent builds with, the asset kit's first step, the catalogue.
    let defs = crate::tools::definitions();
    let build = defs.iter().find(|d| d.name == "model_build").expect("model_build");
    assert!(build.description.contains("model_schema") && build.description.contains("closed"), "{}", build.description);
    assert!(crate::toolscope::BRIEFS.iter().any(|(n, _)| *n == "model_schema"), "no catalog line");
}

/// Every tool argument has a limit in its schema.
#[test]
fn the_tools_are_defined_with_bounds() {
    let defs = definitions();
    assert_eq!(defs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["formae_list", "formae_get", "model_schema"]);
    for d in &defs {
        let props = d.input_schema.get("properties").and_then(Json::as_object).unwrap();
        for (name, prop) in props {
            let bounded = match prop.get("type").and_then(Json::as_str).unwrap() {
                "string" => prop.get("maxLength").is_some(),
                "integer" => prop.get("maximum").is_some(),
                "object" => prop.get("maxProperties").is_some(),
                _ => true,
            };
            assert!(bounded, "{}.{name} has no limit", d.name);
        }
    }
}

/// The area a 2D item by name fills is its figure's as built (an annulus's hole is a hole), and
/// a drawn solid's faces are shaded: more than one colour, each the item's darkened.
#[test]
fn an_items_fill_is_its_figure_and_its_faces_are_shaded() {
    use crate::two_d::Shape2dSpec;
    let area = |s: &Shape2dSpec| {
        let m = s.mesh().unwrap();
        m.indices.as_chunks::<3>().0.iter().map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.vertices[i as usize].position);
            0.5 * f64::from((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()
        }).sum::<f64>()
    };
    for word in ["annulus", "heart", "gear", "frame"] {
        let s = Shape2dSpec::parse(&j(&format!(r##"{{"items": [{{"form": "{word}", "detail": 64, "fill": "#808080"}}], "aa": false}}"##))).unwrap();
        let want = Spec::new(word, Some(Kind::Plane), &[]).unwrap().build(64).unwrap().measures().size.unwrap();
        let got = area(&s);
        assert!((got - want).abs() <= 1e-4 * want, "{word}: filled {got}, built {want}");
    }
    let drawn = Shape2dSpec::parse(&j(r##"{"items": [{"solid": "icosahedron", "view": "isometric", "fill": "#ffffff"}], "aa": false}"##)).unwrap();
    let mut colours: Vec<[u8; 4]> = drawn.mesh().unwrap().vertices.iter().map(|v| v.color).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 2 && colours.iter().all(|c| c[0] < 255 && c[0] >= 63), "{colours:?}");
}

/// Reads a first answer back and holds it to `rows`: under its ceiling; every kind's families
/// once each, in the table's order, each line either every name of its family or its count,
/// its first names and how many more (`"family (N): a b +M more"`), or, when not a line a
/// family fits, one line a kind with its counts of forms and families.
fn check_index(answer: &Json, rows: &[(Kind, &str, &str)]) {
    let text = answer.to_string();
    assert!(text.len() <= MAX_INDEX_BYTES, "the first answer is {} bytes of {MAX_INDEX_BYTES}", text.len());
    assert!(text.contains("figure") && text.contains("formae_get") && text.contains("formae_list"), "{text}");
    for kind in [Kind::Plane, Kind::Curve, Kind::Solid] {
        let mut families: Vec<(&str, Vec<&str>)> = Vec::new();
        for &(_, family, name) in rows.iter().filter(|r| r.0 == kind) {
            match families.iter_mut().find(|f| f.0 == family) {
                Some(f) => f.1.push(name),
                None => families.push((family, vec![name])),
            }
        }
        let lines: Vec<&str> = answer.get(kind.name()).and_then(Json::as_array).unwrap().iter().map(|l| l.as_str().unwrap()).collect();
        let forms: usize = families.iter().map(|f| f.1.len()).sum();
        if lines.len() == 1 && lines[0].starts_with(&format!("{forms} forms in {} families: ", families.len())) && !families.is_empty() {
            continue;
        }
        assert_eq!(lines.len(), families.len(), "{}: a line a family: {lines:?}", kind.name());
        for (line, (family, names)) in lines.iter().zip(&families) {
            if let Some(all) = line.strip_prefix(&format!("{family}: ")) {
                assert_eq!(all.split(' ').collect::<Vec<_>>(), *names, "{line}");
            } else {
                let cut = line.strip_prefix(&format!("{family} ({}):", names.len())).and_then(|c| c.strip_suffix(" more")).unwrap_or_else(|| panic!("{line}"));
                let words: Vec<&str> = cut.split(' ').filter(|w| !w.is_empty()).collect();
                let (more, shown) = words.split_last().unwrap();
                let more: usize = more.strip_prefix('+').unwrap_or_else(|| panic!("{line}")).parse().unwrap();
                assert!(shown.len() + more == names.len() && *shown == names[..shown.len()] && more > 0, "{line}");
            }
        }
    }
}

/// **The first answer holds whatever is added to the library**: a made-up table twice the size
/// of the library's (each family twice as long), one with twice as many families, and one of
/// two hundred families of fifty forms each, all answer under the ceiling, every family named or
/// counted (`check_index`); and the library's own table names every family with at least four
/// of its forms (it fitted whole until stage 4 added 24 forms).
#[test]
fn index_holds_any_table() {
    let real = commonest_first(formae::forms());
    let names: Vec<String> = real.iter().map(|r| format!("{}_twin", r.2)).collect();
    let families: Vec<String> = real.iter().map(|r| format!("{}_twin", r.1)).collect();
    let mut longer = real.clone();
    longer.extend(real.iter().zip(&names).map(|(r, n)| (r.0, r.1, n.as_str())));
    let mut wider = real.clone();
    wider.extend(real.iter().zip(&names).zip(&families).map(|((r, n), f)| (r.0, f.as_str(), n.as_str())));
    let many_names: Vec<String> = (0..200 * 50).map(|i| format!("made_up_form_{i}")).collect();
    let many_families: Vec<String> = (0..200).map(|i| format!("family_{i}")).collect();
    let huge: Vec<(Kind, &str, &str)> = many_names.iter().enumerate().map(|(i, n)| ([Kind::Plane, Kind::Curve, Kind::Solid][i % 3], many_families[i / 50].as_str(), n.as_str())).collect();
    for (what, rows) in [("the library", &real), ("each family twice as long", &longer), ("twice the families", &wider), ("200 families of 50", &huge)] {
        let a = index_of(rows, 79);
        check_index(&a, rows);
        if what == "the library" {
            // (Since stage 4 the library no longer fits whole: each family's line keeps its first
            // names, and at least four of them, so a cold agent reads the common words of every
            // family in the first answer.)
            let text = a.to_string();
            assert!(!text.contains("forms in"), "the library's table is cut to a line a kind: {text}");
            for line in text.split('"').filter(|l| l.ends_with(" more")) {
                let total: usize = line.split(" (").nth(1).and_then(|r| r.split(')').next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{line}"));
                let more: usize = line.rsplit('+').next().and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{line}"));
                assert!(total - more >= 4, "a family's line keeps under four names: {line}");
            }
        }
    }
    // (The three larger tables are cut, the last to a line a kind.)
    assert!(index_of(&longer, 79).to_string().contains(" more"));
    assert!(index_of(&huge, 79).to_string().contains("forms in"));
}

/// The names a cold agent sees first are the commonest of each family, set by hand: every name
/// in the hand-set order is a form of the library, and the first answer names every one of them
/// that is among its family's first six (review 1 of stage 4, finding 4: the cut kept `lune` and
/// `bicone` and hid `stadium`, `rounded_rectangle`, `capsule` and the new `rounded_cylinder`).
#[test]
fn the_first_answer_names_each_familys_commonest() {
    for n in COMMONEST {
        assert!(formae::forms().iter().any(|f| f.name == *n), "{n} is not a form");
    }
    let text = ok("formae_list", "{}").to_string();
    for word in ["stadium", "rounded_rectangle", "capsule", "rounded_cylinder", "cone", "tube", "hemisphere", "icosphere", "truncated_icosahedron", "heart", "arrow", "shield", "sine_band"] {
        assert!(text.contains(&format!(" {word}")), "the first answer does not name {word}: {text}");
    }
    let rows = commonest_first(formae::forms());
    let mut family = ("", 0usize);
    for (_, fam, name) in &rows {
        if *fam != family.0 {
            family = (fam, 0);
        }
        family.1 += 1;
        if family.1 <= 6 && COMMONEST.contains(name) {
            assert!(text.contains(&format!(" {name}")), "{name}, among {fam}'s first six, is not named: {text}");
        }
    }
}

/// A row's parameters say their units: metres, degrees and ratios (review 1 of stage 4, finding
/// 3: none did, as `param_short` compared `m` with `metres`).
#[test]
fn rows_say_their_units() {
    let bell = ok("formae_get", r#"{"name": "bell"}"#).to_string();
    let row = ok("formae_list", r#"{"word": "bell"}"#).to_string();
    for text in [&bell, &row] {
        assert!(text.contains("diameter=1 m"), "{text}");
        assert!(text.contains("shoulder_diameter_ratio=0.5 ratio"), "{text}");
    }
    let sector = ok("formae_list", r#"{"word": "sector"}"#).to_string();
    assert!(sector.contains("angle=") && sector.contains(" deg"), "{sector}");
}

/// Review 1 of stage 5, finding 1: `formae_get` gives, with a refusal by a rule between the
/// numbers, the value of each number read that builds at the asked detail, and it does build
/// (a plate whose floor fills it; a tumbler whose wall fills it, built in full).
#[test]
fn a_refusal_names_the_nearest_value_that_builds() {
    for full in [false, true] {
        let e = get_tool(&j(&format!(r#"{{"name": "tumbler", "args": {{"wall": 0.05}}, "detail": 64, "full": {full}}}"#))).expect_err("a wall that fills the tumbler");
        let (_, list) = e.split_once("each moved alone: ").unwrap_or_else(|| panic!("no suggestion: {e}"));
        let (_, after) = list.split_once("wall ").unwrap_or_else(|| panic!("no wall suggested: {e}"));
        let v: f64 = after.split([',', ' ']).next().unwrap().parse().unwrap();
        let a = ok("formae_get", &format!(r#"{{"name": "tumbler", "args": {{"wall": {v}}}, "detail": 64, "full": true}}"#));
        assert!(a.get("built").and_then(|b| b.get("measures")).is_some(), "wall {v}: {a}");
    }
    let e = get_tool(&j(r#"{"name": "plate", "args": {"floor": 0.05}, "detail": 64}"#)).expect_err("a floor over the plate");
    // (The words suggested: the floor among them, never the height_ratio the alias fixes. The
    // refusal's own values name it, so only the list is read.)
    let (_, list) = e.split_once("each moved alone: ").unwrap_or_else(|| panic!("no suggestion: {e}"));
    assert!(list.contains("floor ") && !list.contains("height_ratio"), "{e}");
    // (A rounded mug at its defaults: its rim and its base both 1, so no one number moved alone
    // builds; the two are named, and build together.)
    let e = get_tool(&j(r#"{"name": "mug", "args": {"profile": 4}, "detail": 64}"#)).expect_err("a rounded mug at its defaults");
    let (_, pair) = e.split_once("moved together, these build at detail 64: ").unwrap_or_else(|| panic!("no pair named: {e}"));
    let kv: Vec<(&str, f64)> = pair.split(", ").map(|s| s.split_once(' ').unwrap()).map(|(k, v)| (k, v.parse().unwrap())).collect();
    assert_eq!(kv.iter().map(|x| x.0).collect::<Vec<_>>(), ["rim_ratio", "base_ratio"], "{e}");
    let a = ok("formae_get", &format!(r#"{{"name": "mug", "args": {{"profile": 4, "rim_ratio": {}, "base_ratio": {}}}, "detail": 64, "full": true}}"#, kv[0].1, kv[1].1));
    assert!(a.get("built").and_then(|b| b.get("measures")).is_some(), "{kv:?}: {a}");
}

/// The shape library's review 1 of stage 5, finding 5: a number given that the build does not
/// read at its profile or part is said in both of `formae_get`'s answers, with the choice that
/// makes it so; one that is read is not; and every word's short answer with each of its numbers
/// given (at its default, so the unread ones are said) stays under its ceiling.
#[test]
fn a_number_given_and_not_used_is_said_by_formae_get() {
    let short = ok("formae_get", r#"{"name": "mug", "args": {"profile": 1, "rim_ratio": 0.8}}"#);
    let n = short.get("not_used").and_then(Json::as_array).unwrap_or_else(|| panic!("{short}"));
    assert!(n.len() == 1 && n[0].as_str().is_some_and(|s| s.starts_with("rim_ratio: profile 1 (cylindrical)")), "{short}");
    let full = ok("formae_get", r#"{"name": "mug", "args": {"profile": 1, "rim_ratio": 0.8}, "full": true}"#);
    let n = full.get("not_used").and_then(Json::as_array).unwrap_or_else(|| panic!("{full}"));
    assert!(n.len() == 1 && n[0].get("name").and_then(Json::as_str) == Some("rim_ratio") && n[0].get("why").and_then(Json::as_str).is_some(), "{full}");
    for full in [false, true] {
        let read = ok("formae_get", &format!(r#"{{"name": "mug", "args": {{"profile": 4, "rim_ratio": 0.8, "base_ratio": 0.9}}, "full": {full}}}"#));
        assert!(read.get("not_used").is_none(), "{read}");
    }
    let mut words: Vec<formae::Found> = formae::forms().iter().map(|f| formae::Found { form: f, alias: None }).collect();
    words.extend(formae::aliases().iter().map(|a| formae::find(a.name, Some(a.kind)).unwrap()));
    for w in words {
        let args: Vec<String> = formae::params_of(&w).iter().take(MAX_ARGS).map(|p| format!("\"{}\": {}", p.name, p.default)).collect();
        let a = ok("formae_get", &format!(r#"{{"name": "{}", "kind": "{}", "args": {{{}}}}}"#, w.name(), w.form.kind.name(), args.join(", ")));
        let n = a.to_string().len();
        assert!(n <= MAX_SHORT_BYTES, "{}: {n} bytes", w.name());
    }
}

/// The longest answer met so far: its bytes, the answer, the numbers given.
type Kept = (usize, Json, Vec<(&'static str, f64)>);

/// Every word and alias, its numbers given or not.
fn every_found() -> Vec<formae::Found> {
    let mut words: Vec<formae::Found> = formae::forms().iter().map(|f| formae::Found { form: f, alias: None }).collect();
    words.extend(formae::aliases().iter().map(|a| formae::find(a.name, Some(a.kind)).unwrap()));
    words
}

/// A number's values that print longest in its range: its least, its greatest and one with many
/// digits (a third of the way up; whole for a whole number).
fn long_values(p: &formae::Param) -> [f64; 3] {
    let third = p.min + (p.max - p.min) / 3.0;
    [p.min, p.max, if p.integer { third.round() } else { third }]
}

/// `formae_get`'s answer for `w` with the numbers `given`: `Ok` its answer, `Err` its refusal.
fn get_with(w: &formae::Found, given: &[(&'static str, f64)], detail: u32, full: bool) -> Result<Json, String> {
    let args: Vec<String> = given.iter().map(|(n, v)| format!("\"{n}\": {v}")).collect();
    get_tool(&j(&format!(r#"{{"name": "{}", "kind": "{}", "args": {{{}}}, "detail": {detail}, "full": {full}}}"#, w.name(), w.form.kind.name(), args.join(", "))))
}

/// The shortening's stage an answer is at (0 with no `args_shortened`), and the key's sentence
/// is that stage's.
fn stage_of(a: &Json) -> usize {
    match a.get("args_shortened").and_then(Json::as_str) {
        None => 0,
        Some(s) => 1 + ARGS_SHORTENED.iter().position(|x| *x == s).unwrap_or_else(|| panic!("an unknown args_shortened: {s}")),
    }
}

/// The short answer fits for normal printed widths: every word and alias with every number given
/// (each at its default, its least, its greatest, a third of the way up, and at whichever of the
/// last three prints longest), at the default detail and the greatest, answers at most
/// `MAX_SHORT_BYTES` at the first stage of shortening that fits, and the longest of those answers
/// holds the snippets and `not_used` whole, as the full answer has them.
fn check_every_word_short_part(part: usize, parts: usize) -> usize {
    let view = draw::view("isometric").unwrap();
    let mut top = 0;
    for (idx, w) in every_found().into_iter().enumerate() {
        if idx % parts != part {
            continue;
        }
        let ps: Vec<formae::Param> = formae::params_of(&w).into_iter().take(MAX_ARGS).collect();
        for detail in [formae::DETAIL_DEFAULT, formae::DETAIL_MAX] {
            let longest = |p: &formae::Param| long_values(p).into_iter().max_by_key(|v| format!("{v}").len()).unwrap();
            let sets: Vec<Vec<(&'static str, f64)>> = (0..5)
                .map(|k| ps.iter().map(|p| (p.name, match k { 0 => p.default, 1..=3 => long_values(p)[k - 1], _ => longest(p) })).collect())
                .collect();
            let mut kept: Option<Kept> = None;
            for given in sets {
                let a = match get_with(&w, &given, detail, false) {
                    Ok(a) => a,
                    Err(e) => {
                        assert!(!e.contains("would pass"), "{} at {detail}: refused for its size: {e}", w.name());
                        continue;
                    }
                };
                let n = a.to_string().len();
                assert!(n <= MAX_SHORT_BYTES, "{} at {detail}: {n} bytes", w.name());
                if a.get("snippets").is_none() {
                    continue;
                }
                // The stage used is the first that fits.
                let s = stage_of(&a);
                top = top.max(s);
                for earlier in 0..s {
                    let m = at_stage(&a, &ps, &given, earlier).to_string().len();
                    assert!(m > MAX_SHORT_BYTES, "{} at {detail}: stage {s} used where stage {earlier} fits ({m} bytes)", w.name());
                }
                if kept.as_ref().is_none_or(|k| n > k.0) {
                    kept = Some((n, a, given));
                }
            }
            if detail == formae::DETAIL_DEFAULT {
                assert!(kept.is_some(), "{}: no set of numbers answers at the default detail", w.name());
            }
            let Some((_, a, given)) = kept else { continue };
            // The snippets and `not_used` whole: the full answer's own (its snippets add a drawing
            // of what it built), or where the full answer is refused, the library's own.
            let snip = a.get("snippets").and_then(Json::as_object).unwrap();
            let unused: Vec<String> = a.get("not_used").and_then(Json::as_array).map_or(Vec::new(), |u| u.iter().map(|x| x.as_str().unwrap().to_string()).collect());
            let (want_snip, want_unused) = match get_with(&w, &given, detail, true) {
                Ok(full) => (
                    full.get("snippets").unwrap().clone(),
                    full.get("not_used").and_then(Json::as_array).map_or(Vec::new(), |u| u.iter().map(|x| format!("{}: {}", x.get("name").and_then(Json::as_str).unwrap(), x.get("why").and_then(Json::as_str).unwrap())).collect()),
                ),
                Err(_) => {
                    let spec = Spec::of(w, &given).unwrap();
                    let names: Vec<&str> = given.iter().map(|g| g.0).collect();
                    (snippets(&spec, &w, &given, detail, &view, None), spec.not_used(&names).iter().map(|u| format!("{}: {}", u.name, u.why)).collect())
                }
            };
            for (k, v) in snip {
                assert_eq!(want_snip.get(k), Some(v), "{} at {detail}: the snippet {k}", w.name());
            }
            assert_eq!(unused, want_unused, "{} at {detail}: not_used", w.name());
        }
    }
    top
}

#[test]
fn every_word_with_every_number_given_is_answered_short_0() { assert!(check_every_word_short_part(0, 8) >= 1); }
#[test]
fn every_word_with_every_number_given_is_answered_short_1() { check_every_word_short_part(1, 8); }
#[test]
fn every_word_with_every_number_given_is_answered_short_2() { check_every_word_short_part(2, 8); }
#[test]
fn every_word_with_every_number_given_is_answered_short_3() { check_every_word_short_part(3, 8); }
#[test]
fn every_word_with_every_number_given_is_answered_short_4() { check_every_word_short_part(4, 8); }
#[test]
fn every_word_with_every_number_given_is_answered_short_5() { check_every_word_short_part(5, 8); }
#[test]
fn every_word_with_every_number_given_is_answered_short_6() { check_every_word_short_part(6, 8); }
#[test]
fn every_word_with_every_number_given_is_answered_short_7() { check_every_word_short_part(7, 8); }

/// With no number given every word's short answer is the answer as it was before the shortening:
/// nothing left out, no `args_shortened`, each line whole. The three longest are pinned at their
/// sizes as measured before it (`C:/lv/lanes/f17/probe.log`, at eee04eee).
#[test]
fn with_no_number_given_the_short_answer_is_whole() {
    for w in every_found() {
        let a = get_with(&w, &[], formae::DETAIL_DEFAULT, false).unwrap_or_else(|e| panic!("{}: {e}", w.name()));
        assert!(a.get("args_shortened").is_none(), "{}: {a}", w.name());
        let lines: Vec<String> = formae::params_of(&w).iter().map(|p| arg_line(p, &[], 0)).collect();
        let args: Vec<&str> = a.get("args").and_then(Json::as_array).unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(args, lines, "{}", w.name());
        assert!(args.iter().zip(formae::params_of(&w)).all(|(l, p)| l.ends_with(&format!(": {}", p.about))), "{}", w.name());
    }
    for (w, n) in [("mug", 3067), ("cup", 3066), ("double_cup", 3042)] {
        assert_eq!(ok("formae_get", &format!(r#"{{"name": "{w}", "kind": "solid"}}"#)).to_string().len(), n, "{w}");
    }
}

/// The stage used is the first that fits, with its sentence: the mug with one number given (its
/// other lines lose their about text: stage 1), with two (one of them not used: stage 1), and
/// with every number given (stage 2: stage 1 leaves out nothing there; 2,951 bytes, measured).
#[test]
fn the_mug_is_shortened_by_the_first_stage_that_fits() {
    let mug = formae::find("mug", Some(Kind::Solid)).unwrap();
    let ps = formae::params_of(&mug);
    let all: Vec<(&'static str, f64)> = ps.iter().take(MAX_ARGS).map(|p| (p.name, p.default)).collect();
    for (given, want) in [(vec![("profile", 1.0)], Some(1)), (vec![("profile", 1.0), ("rim_ratio", 0.8)], Some(1)), (all, Some(2))] {
        let a = get_with(&mug, &given, formae::DETAIL_DEFAULT, false).unwrap();
        let s = stage_of(&a);
        assert!(a.to_string().len() <= MAX_SHORT_BYTES, "{given:?}");
        if let Some(want) = want {
            assert_eq!(s, want, "{given:?}: {a}");
        } else {
            assert!(s >= 2, "every number given: stage {s}: {a}");
        }
        assert_eq!(a.get("args_shortened").and_then(Json::as_str), Some(ARGS_SHORTENED[s - 1]), "{given:?}");
        for earlier in 0..s {
            assert!(at_stage(&a, &ps, &given, earlier).to_string().len() > MAX_SHORT_BYTES, "{given:?}: stage {earlier} fits");
        }
        // Each line at its stage: a given number keeps ", given X"; a line keeps its about text
        // only where the stage keeps it.
        let lines: Vec<&str> = a.get("args").and_then(Json::as_array).unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        for (l, p) in lines.iter().zip(&ps) {
            let g = given.iter().find(|g| g.0 == p.name);
            assert_eq!(l.contains(&format!(", given {}", g.map_or(f64::NAN, |g| g.1))), g.is_some(), "{l}");
            assert_eq!(l.ends_with(&format!(": {}", p.about)), s == 1 && g.is_some(), "stage {s}: {l}");
            assert_eq!(l.starts_with(&format!("{}=", p.name)), s < 3, "stage {s}: {l}");
        }
    }
}

/// The fit counts the sentence that says what was left out, and no stage leaves out the
/// snippets, `not_used`, `count`, `proportion`, `detail` or `alias_of`: at a ceiling exactly a
/// stage's size that stage is used; one byte under it, a later one (or none past stage 3).
#[test]
fn the_fit_counts_its_sentence_and_keeps_the_rest() {
    for s in ARGS_SHORTENED {
        assert!(Json::from(s).to_string().len() < 120, "{s}");
    }
    let tankard = formae::find("tankard", Some(Kind::Solid)).unwrap();
    for (w, given) in [(formae::find("mug", Some(Kind::Solid)).unwrap(), vec![("profile", 1.0), ("rim_ratio", 0.8)]), (tankard, vec![("diameter", 0.1)])] {
        let ps = formae::params_of(&w);
        let whole = at_stage(&get_with(&w, &given, formae::DETAIL_DEFAULT, false).unwrap(), &ps, &given, 0);
        let size = |s: usize| at_stage(&whole, &ps, &given, s).to_string().len();
        for s in 1..=ARGS_SHORTENED.len() {
            assert!(size(s) < size(s - 1), "{}: stage {s} is not shorter", w.name());
            let (used, a) = first_fit(&whole, &ps, &given, size(s)).unwrap();
            assert_eq!(used, s, "{}: at a ceiling of stage {s}'s size", w.name());
            let Json::Obj(pairs) = &a else { panic!() };
            let keys: Vec<&str> = pairs.iter().map(|p| p.0.as_str()).collect();
            let Json::Obj(was) = &whole else { panic!() };
            let mut want: Vec<&str> = was.iter().map(|p| p.0.as_str()).collect();
            want.insert(want.iter().position(|k| *k == "args").unwrap() + 1, "args_shortened");
            assert_eq!(keys, want, "{}: stage {s}", w.name());
            for (k, v) in was.iter().filter(|p| p.0 != "args") {
                assert_eq!(a.get(k), Some(v), "{}: stage {s} changed {k}", w.name());
            }
            let under = first_fit(&whole, &ps, &given, size(s) - 1);
            assert!(under.as_ref().is_none_or(|u| u.0 > s), "{}: one byte under stage {s}'s size, stage {:?}", w.name(), under.map(|u| u.0));
        }
        assert!(first_fit(&whole, &ps, &given, size(0)).is_some_and(|f| f.0 == 0 && f.1 == whole));
    }
}

/// Exact maximum printed character width per non-integer given argument for which every form and
/// alias fits at or under `MAX_SHORT_BYTES` (3,072 bytes) at stage 3 across every profile, part,
/// detail up to `DETAIL_MAX` and view (tightest on `mug` at `profile = 1`, `part = 0`: 3,053
/// bytes at 11 chars, 3,084 bytes at 12 even at default detail and view).
const MAX_SHORT_ARG_WIDTH: usize = 11;

/// A valid value in `[p.min, p.max]` near `p.default` (nudged slightly up when `!down`, or
/// slightly down when `down`) whose printed representation (in both `format!("{v}")` and
/// `Json::from(v).to_string()`) is exactly `width` characters.
fn value_of_width(p: &formae::Param, width: usize, down: bool) -> f64 {
    let fits = |v: f64| (p.min..=p.max).contains(&v) && format!("{v}").len() == width && Json::from(v).to_string().len() == width;
    let make = |base: f64, digit: char| -> Option<f64> {
        let mut s = format!("{base}");
        if s.len() > width {
            return None;
        }
        if s.len() < width {
            if !s.contains('.') {
                s.push('.');
            }
            if s.len() >= width {
                return None;
            }
            while s.len() + 1 < width {
                s.push('0');
            }
            s.push(digit);
        }
        let v: f64 = s.parse().ok()?;
        fits(v).then_some(v)
    };
    let try_down = || -> Option<f64> {
        if p.default <= p.min {
            return None;
        }
        let scale = p.default.abs().max(1e-3);
        for factor in [1e-4, 1e-5, 1e-6, 1e-7, 1e-8] {
            let target = p.default - factor * scale;
            if target < p.min {
                continue;
            }
            for prec in (1..=width).rev() {
                if let Ok(b) = format!("{target:.prec$}").parse::<f64>() {
                    if let Some(v) = make(b, '1').filter(|v| *v < p.default) {
                        return Some(v);
                    }
                    if let Some(v) = make(b, '9').filter(|v| *v < p.default) {
                        return Some(v);
                    }
                }
            }
        }
        None
    };
    if down {
        if let Some(v) = try_down() {
            return v;
        }
    }
    if let Some(v) = make(p.default, '1') {
        return v;
    }
    // When `p.default` prints longer than `width` (e.g. `cavetto.height` = sqrt(1.4) * 0.1),
    // round `p.default` itself to fit in `width` characters so geometry rules stay satisfied.
    for prec in (1..=width).rev() {
        if let Ok(b) = format!("{:.prec$}", p.default).parse::<f64>() {
            if let Some(v) = make(b, '1') {
                return v;
            }
            if let Some(v) = make(b, '9') {
                return v;
            }
        }
    }
    if let Some(v) = try_down() {
        return v;
    }
    for frac in [0.99, 0.9, 0.5, 0.25, 0.75] {
        let target = p.min + frac * (p.max - p.min);
        for prec in 1..=6 {
            let short = format!("{target:.prec$}");
            if let Ok(b) = short.parse::<f64>() {
                if let Some(v) = make(b, '1') {
                    return v;
                }
            }
        }
    }
    panic!("could not construct a {width}-char value for {} ({}..{}, default {})", p.name, p.min, p.max, p.default);
}

/// Exact print-width guarantee for `formae_get`'s short answer: every word and alias with every
/// parameter given (up to `MAX_ARGS`) fits at or under `MAX_SHORT_BYTES` (3,072 bytes) whenever
/// each non-integer argument prints in at most `MAX_SHORT_ARG_WIDTH` (11) characters, across
/// every `(profile, handles, part)` choice, both `DETAIL_DEFAULT` (64) and `DETAIL_MAX` (4096),
/// and both `"isometric"` and the longest view name `"game_isometric"`. Tightest stage-3 case
/// pinned: `mug` at `profile = 1`, `part = 0` (3,053 bytes at `detail = 4096`,
/// `view = "game_isometric"`; 3,036 bytes at default detail and view).
#[test]
fn every_word_fits_short_answer_up_to_max_arg_width() {
    let words = every_found();
    let n_threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
    let chunk = words.len().div_ceil(n_threads);
    let partials: Vec<(usize, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = words
            .chunks(chunk)
            .map(|slice| {
                scope.spawn(move || {
                    let mut worst_s3 = (0usize, String::new());
                    for view_name in ["isometric", "game_isometric"] {
                        for detail in [formae::DETAIL_DEFAULT, formae::DETAIL_MAX] {
                            for &w in slice {
                                let ps: Vec<formae::Param> = formae::params_of(&w).into_iter().take(MAX_ARGS).collect();
                                let mut combos: Vec<Vec<(&'static str, f64)>> = vec![Vec::new()];
                                for cn in ["profile", "handles", "part"] {
                                    if let Some(p) = ps.iter().find(|p| p.name == cn) {
                                        combos = combos
                                            .into_iter()
                                            .flat_map(|c| {
                                                (p.min as i64..=p.max as i64).map(move |v| {
                                                    let mut c2 = c.clone();
                                                    c2.push((p.name, v as f64));
                                                    c2
                                                })
                                            })
                                            .collect();
                                    }
                                }
                                let mut any_ok = false;
                                for combo in combos {
                                    for down in [false, true] {
                                        let given: Vec<(&'static str, f64)> = ps
                                            .iter()
                                            .map(|p| {
                                                let v = if let Some(c) = combo.iter().find(|c| c.0 == p.name) {
                                                    c.1
                                                } else if p.integer {
                                                    p.default
                                                } else {
                                                    value_of_width(p, MAX_SHORT_ARG_WIDTH, down)
                                                };
                                                (p.name, v)
                                            })
                                            .collect();
                                        let args: Vec<String> = given.iter().map(|(n, v)| format!("\"{n}\": {v}")).collect();
                                        let call = format!(r#"{{"name": "{}", "kind": "{}", "args": {{{}}}, "detail": {detail}, "view": "{view_name}"}}"#, w.name(), w.form.kind.name(), args.join(", "));
                                        match get_tool(&j(&call)) {
                                            Ok(a) => {
                                                let n = a.to_string().len();
                                                assert!(n <= MAX_SHORT_BYTES, "{} ({view_name}, detail {detail}, {combo:?}): {n} bytes > {MAX_SHORT_BYTES}", w.name());
                                                if stage_of(&a) == 3 && n > worst_s3.0 {
                                                    worst_s3 = (n, format!("{} ({view_name}, detail {detail}, {combo:?})", w.name()));
                                                }
                                                any_ok = true;
                                            }
                                            Err(e) => {
                                                assert!(!e.contains("would pass"), "{} ({view_name}, detail {detail}, {combo:?}): refused for size at {MAX_SHORT_ARG_WIDTH} chars: {e}", w.name());
                                            }
                                        }
                                    }
                                }
                                if detail == formae::DETAIL_DEFAULT {
                                    assert!(any_ok, "{} ({view_name}): no valid combo answered", w.name());
                                }
                            }
                        }
                    }
                    worst_s3
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let worst_s3 = partials.into_iter().max_by_key(|p| p.0).unwrap_or((0, String::new()));
    assert_eq!(worst_s3.0, 3053, "tightest stage-3 11-char short answer changed: {worst_s3:?}");
}

/// Past `MAX_SHORT_ARG_WIDTH` (11 chars per non-integer argument on `mug`), or when a caller
/// supplies every parameter as a hostile long-printing float (17+ chars, e.g. nudged by
/// `1e-9 / 3.0`), `mug`, `cup` and `double_cup` cleanly hit the bounded refusal instead of
/// silently overflowing `MAX_SHORT_BYTES`, and the same calls succeed with `"full": true`.
#[test]
fn hostile_long_printing_args_hit_bounded_short_refusal() {
    // 1) Sharp boundary: `mug` at `profile = 1`, `part = 0` with every non-integer arg at
    //    `MAX_SHORT_ARG_WIDTH + 1` (12) chars exceeds `MAX_SHORT_BYTES` (3,084 > 3,072 even at
    //    default detail 64 and default view `isometric`) and hits the bounded refusal.
    let mug = formae::find("mug", Some(Kind::Solid)).unwrap();
    let ps = formae::params_of(&mug);
    let at_12: Vec<(&'static str, f64)> = ps.iter().take(MAX_ARGS).map(|p| (p.name, if p.integer { p.default } else { value_of_width(p, MAX_SHORT_ARG_WIDTH + 1, false) })).collect();
    let err = get_with(&mug, &at_12, formae::DETAIL_DEFAULT, false).expect_err("mug at 12-char floats must refuse short");
    assert!(err.contains(&format!("would pass {MAX_SHORT_BYTES} bytes")) && err.contains("\"full\": true"), "unexpected refusal: {err}");
    let full = get_with(&mug, &at_12, formae::DETAIL_DEFAULT, true).expect("mug at 12-char floats succeeds with full: true");
    assert!(full.to_string().len() <= MAX_ANSWER_BYTES);

    // 2) Hostile long-printing floats (17+ chars each) on `mug`, `cup` and `double_cup`.
    for word in ["mug", "cup", "double_cup"] {
        let w = formae::find(word, Some(Kind::Solid)).unwrap();
        let ps = formae::params_of(&w);
        let hostile: Vec<(&'static str, f64)> = ps
            .iter()
            .take(MAX_ARGS)
            .map(|p| {
                if p.integer {
                    (p.name, p.default)
                } else {
                    let delta = 1e-9 / 3.0;
                    let v = if p.default + delta <= p.max { p.default + delta } else { p.default - delta };
                    assert!(format!("{v}").len() >= 17, "{word}.{}: {v} printed in < 17 chars", p.name);
                    (p.name, v)
                }
            })
            .collect();
        let Err(err) = get_with(&w, &hostile, formae::DETAIL_DEFAULT, false) else {
            panic!("{word} with hostile 17+ char floats must refuse short");
        };
        assert!(err.contains(&format!("would pass {MAX_SHORT_BYTES} bytes")) && err.contains("\"full\": true"), "{word}: unexpected refusal: {err}");
        let full = get_with(&w, &hostile, formae::DETAIL_DEFAULT, true).unwrap_or_else(|e| panic!("{word} with hostile floats failed with full: true: {e}"));
        assert!(full.to_string().len() <= MAX_ANSWER_BYTES, "{word}: full answer over ceiling");
    }
}

/// PART4_EXIT Row 13 (engine tool reachability): starting ONLY from `model_schema`,
/// `formae_list` and `formae_get`, a cold agent discovers `homo_body` / `homo_head` / `rig.homo`
/// with a ready-to-paste recipe under every byte ceiling, builds the parametric human, resizes
/// it by stature & weight, morphs it to `"style": "anime"`, verifies watertightness, 0 turned
/// faces, 19-bone jaw skinning and QEM LODs, and runs `anim_check` cleanly on walk & idle!
#[test]
fn part4_row13_cold_agent_reaches_parametric_human_end_to_end() {
    // 1. Cold discovery via `model_schema`, `formae_list`, and `formae_get` — all within ceilings.
    let schema0 = ok("model_schema", "{}").to_string();
    assert!(schema0.len() <= specula_model::SCHEMA_FIRST_BYTES - specula_model::SCHEMA_FIRST_HEADROOM);
    assert!(schema0.contains("homo_body:") && schema0.contains("homo_head:"), "{schema0}");

    let index0 = ok("formae_list", "{}").to_string();
    assert!(index0.len() <= MAX_INDEX_BYTES);
    assert!(index0.contains("homo_body") && index0.contains("homo_head") && index0.contains("jaw"), "{index0}");

    let figs = ok("formae_list", r#"{"figures": true}"#);
    let fig_names: Vec<&str> = figs
        .get("figures")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .filter_map(|f| f.get("name").and_then(Json::as_str))
        .collect();
    assert_eq!(fig_names, ["figure", "homo_body", "homo_head"]);

    for alias in ["homo_body", "human", "person", "character", "homo_head", "head"] {
        let got = ok("formae_get", &format!(r#"{{"name": "{alias}"}}"#));
        let len = got.to_string().len();
        assert!(len <= MAX_SHORT_BYTES, "{alias}: {len} bytes > {MAX_SHORT_BYTES}");
        assert!(got.get("snippets").and_then(|s| s.get("recipe")).is_some(), "{alias}: missing recipe snippet");
    }

    // 2. Build the EXACT recipe snippet returned by `formae_get {"name": "homo_body"}` (and
    //    verify `model_schema {"of": "homo_body"}` hands out the exact same working example).
    let got_body = ok("formae_get", r#"{"name": "homo_body"}"#);
    let snippet_recipe = got_body.get("snippets").and_then(|s| s.get("recipe")).expect("snippets.recipe");
    let schema_body = ok("model_schema", r#"{"of": "homo_body"}"#);
    assert_eq!(schema_body.get("example"), Some(snippet_recipe), "formae_get and model_schema examples match");

    let style = specula_model::Style::parse(
        r##"{ "style": "t", "palette": { "ink": "#202020" }, "materials": { "painted": { "color": "#d4a688", "roughness": 0.6 } } }"##,
    )
    .unwrap();
    let params = specula_model::BuildParams::new(&style);
    let base = specula_model::build(&snippet_recipe.to_string(), &params).expect("discovered snippet builds");
    assert_eq!(base.open_edges, 0, "base human must be closed");
    assert_eq!(base.lods.len(), 3, "LOD0 + 0.5 + 0.25");
    let base_rig = base.rig.as_ref().expect("base rig");
    assert_eq!(base_rig.bones.len(), 19, "18 body bones + jaw");
    assert!(base_rig.find("jaw").is_some());
    for (li, lod) in base.lods.iter().enumerate() {
        assert_eq!(lod.open_edge_count(), 0, "base LOD {li} open edges");
        let inv = specula_model::inversa::by_winding(&lod.positions, &lod.indices, specula_model::inversa::Nested::Unknown);
        assert_eq!(inv.count, 0, "base LOD {li}: {} turned faces", inv.count);
        assert_eq!(lod.weights.len(), lod.positions.len());
        assert!(lod.weights.iter().all(|w| w.iter().map(|&u| u16::from(u)).sum::<u16>() == 255), "base LOD {li} weights != 255");
    }

    // 3. Resize by stature & weight using the discovered fields.
    let tall_recipe = r#"{
      "name": "person_tall",
      "lods": [0.5],
      "rig": { "homo": { "sex": "male", "stature": 1.90, "weight": 95, "jaw": true } },
      "parts": [
        { "name": "body", "material": "painted", "shape": { "op": "homo_body", "sex": "male", "stature": 1.90, "weight": 95 } }
      ]
    }"#;
    let tall = specula_model::build(tall_recipe, &params).expect("tall human builds");
    assert_eq!(tall.open_edges, 0);
    let base_h = base.bounds.max[1] - base.bounds.min[1];
    let tall_h = tall.bounds.max[1] - tall.bounds.min[1];
    assert!(tall_h > base_h + 0.10, "expected stature resize +14cm: base {base_h:.3} m vs tall {tall_h:.3} m");
    let inv_tall = specula_model::inversa::by_winding(&tall.lods[0].positions, &tall.lods[0].indices, specula_model::inversa::Nested::Unknown);
    assert_eq!(inv_tall.count, 0, "tall human turned faces: {}", inv_tall.count);

    // 4. Morph to `"style": "anime"` on identical topology & matching morphed 19-bone rig.
    let anime_recipe = r#"{
      "name": "person_anime",
      "lods": [0.5],
      "rig": { "homo": { "sex": "male", "stature": 1.76, "weight": 78, "style": "anime", "jaw": true } },
      "parts": [
        { "name": "body", "material": "painted", "shape": { "op": "homo_body", "sex": "male", "stature": 1.76, "weight": 78, "style": "anime" } }
      ]
    }"#;
    let anime = specula_model::build(anime_recipe, &params).expect("anime human builds");
    assert_eq!(anime.open_edges, 0);
    assert_eq!(anime.lods[0].triangle_count(), base.lods[0].triangle_count(), "anime shares base topology");
    let inv_anime = specula_model::inversa::by_winding(&anime.lods[0].positions, &anime.lods[0].indices, specula_model::inversa::Nested::Unknown);
    assert_eq!(inv_anime.count, 0, "anime turned faces: {}", inv_anime.count);

    // 5. Run `anim_check` (`specula_anim::checks::check_clip` + `anim_tools::parse`) cleanly on
    //    the built 19-bone rigged parametric human with walk & idle clips.
    let anim_check_call = crate::anim_tools::parse("anim_check", &j(r#"{"recipe": "models/person.json", "clips": ["walk", "idle"]}"#))
        .expect("anim_check tool")
        .expect("valid anim_check args");
    assert!(matches!(anim_check_call, crate::anim_tools::AnimCall::Check { .. }));

    let anims_json = r#"{
      "anims": 1,
      "clips": [
        {
          "name": "walk",
          "kind": "gait",
          "body": "auto",
          "duration": 1.0,
          "stride": 1.25,
          "duty": 0.62,
          "lift": 0.08,
          "bounce": 0.022,
          "sway": 0.018,
          "roll": 3.0,
          "twist": 6.0,
          "arms": [
            { "upper": "upperarm_l", "fore": "forearm_l", "phase": 0.5, "swing": 18.0, "bend": 14.0, "adduct": 28.0 },
            { "upper": "upperarm_r", "fore": "forearm_r", "phase": 0.0, "swing": 18.0, "bend": 14.0, "adduct": 28.0 }
          ]
        },
        {
          "name": "idle",
          "kind": "idle",
          "body": "auto",
          "duration": 2.4,
          "bounce": 0.004,
          "sway": 0.008,
          "roll": 1.0,
          "breathe": 2.0,
          "breathe_scale": 0.012,
          "look": 10.0,
          "arms": [
            { "upper": "upperarm_l", "fore": "forearm_l", "phase": 0.5, "swing": 2.0, "bend": 10.0, "adduct": 30.0 },
            { "upper": "upperarm_r", "fore": "forearm_r", "phase": 0.0, "swing": 2.0, "bend": 10.0, "adduct": 30.0 }
          ]
        }
      ]
    }"#;
    let skel = specula_anim::Skeleton::from_rig(base_rig).expect("skeleton from 19-bone rig");
    let set = specula_anim::AnimSet::load(anims_json, skel).expect("walk+idle load on 19-bone human");
    let rules = specula_anim::checks::MotionRules::default();
    for clip_name in ["walk", "idle"] {
        let cid = set.id(clip_name).unwrap_or_else(|| panic!("missing clip {clip_name}"));
        let report = specula_anim::checks::check_clip(&set, "person", cid, &rules, Some(&base.lods[0]));
        assert!(report.passed(), "anim_check failed on {clip_name}: {}", report.to_json(16));
    }
}
