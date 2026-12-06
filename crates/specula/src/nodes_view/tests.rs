use super::*;
use specula_model::Style;
use std::sync::OnceLock;

/// The median man as a recipe makes him, and his placed nodes (placed once for every test).
fn median_man() -> &'static (Vec<PersonPart>, Nodes) {
    static MAN: OnceLock<(Vec<PersonPart>, Nodes)> = OnceLock::new();
    MAN.get_or_init(|| {
        let text = r#"{"name": "man", "parts": [{"name": "body", "material": "stone", "shape": {"op": "homo", "sex": "male"}}]}"#;
        let style = Style::parse(r##"{"materials":{"stone":{"color":"#808080"}}}"##).expect("the style parses");
        let recipe = specula_model::Recipe::parse(text, &style).expect("the recipe parses");
        let (people, skinned) = specula_model::recipe::persons(&recipe, &[], &style).expect("the person resolves");
        assert!(!skinned);
        let nodes = vinculum::of_homo(&people[0].homo, &vinculum::BANDS).expect("the nodes are placed");
        (people, nodes)
    })
}

fn ask(args: &str) -> Ask {
    let mut a = Json::parse(args).expect("json");
    a.set("recipe", Json::from("recipes/man.json"));
    Ask::parse(&a).expect("the arguments are good")
}

fn list<'a>(j: &'a Json, key: &str) -> &'a [Json] {
    j.get(key).and_then(Json::as_array).unwrap_or_else(|| panic!("no list '{key}' in {j}"))
}

fn n(j: &Json, path: &[&str]) -> u64 {
    let mut v = j;
    for k in path {
        v = v.get(k).unwrap_or_else(|| panic!("no '{k}' in {j}"));
    }
    v.as_u64().unwrap_or_else(|| panic!("{path:?} is not a count"))
}

/// What a link must be (module doc): both ends placed, a ring's ends rays of one station, a
/// bone's the head and tail of one bone, a parent's a tail and a head of different bones.
fn check_links(nodes: &Nodes, links: &[Link]) -> Result<(), String> {
    for l in links {
        let (a, b) = (&nodes.nodes[l.a], &nodes.nodes[l.b]);
        if point_of(a).is_none() || point_of(b).is_none() {
            return Err(format!("a {} link to an unplaced node: {} - {}", l.kind, a.node.name, b.node.name));
        }
        let ok = match l.kind {
            "ring" => match (a.node.station, b.node.station) {
                (Some(x), Some(y)) => a.bone == b.bone && x.index == y.index && (x.ray + 1) % x.rays == y.ray,
                _ => false,
            },
            "bone" => a.node.kind == Kind::Joint && b.node.kind == Kind::Joint && a.bone == b.bone && a.node.t == 0.0 && b.node.t == 1.0,
            "parent" => a.node.kind == Kind::Joint && b.node.kind == Kind::Joint && a.node.t == 1.0 && b.node.t == 0.0 && b.bone.is_some_and(|c| nodes.bones[c].parent == a.bone),
            _ => false,
        };
        if !ok {
            return Err(format!("a {} link not from the data: {} - {}", l.kind, a.node.name, b.node.name));
        }
        if !(l.length.is_finite() && l.bound.is_none_or(|e| e >= 0.0)) {
            return Err(format!("a link's length {} or bound {:?}", l.length, l.bound));
        }
    }
    Ok(())
}

#[test]
fn the_tool_is_declared_routed_and_bounded() {
    let defs = definitions();
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].name, "sight_nodes");
    assert!(crate::authority::access("sight_nodes").is_some(), "declared in authority::access");
    assert_eq!(crate::tools::CallerThread::of("sight_nodes"), Some(crate::tools::CallerThread::Procgen), "never the engine thread");
    let props = defs[0].input_schema.get("properties").expect("properties").to_string();
    assert!(props.contains("\"maximum\":256") && props.contains("\"maximum\":512"), "{props}");
    // Refused before anything is read.
    assert!(Ask::parse(&Json::parse("{}").unwrap()).is_err());
    assert!(Ask::parse(&Json::parse(r#"{"recipe": "r.json", "max_nodes": 257}"#).unwrap()).is_err());
    assert!(Ask::parse(&Json::parse(r#"{"recipe": "r.json", "kinds": ["bone"]}"#).unwrap()).is_err());
    assert!(Ask::parse(&Json::parse(r#"{"recipe": "r.json", "eye": [0, 0, 1]}"#).unwrap()).is_err(), "eye without target");
    assert!(Ask::parse(&Json::parse(r#"{"recipe": "r.json", "unknown": 1}"#).unwrap()).is_err());
}

#[test]
fn the_median_man_is_answered_as_vinculum_places_him() {
    let (_, nodes) = median_man();
    let j = answer(nodes, &ask(r#"{"response_format": "detailed"}"#), Fault::None);
    // The counts are vinculum's (its own test: 329 listed, 24 buried, 177 flagged).
    assert_eq!((n(&j, &["counts", "listed"]), n(&j, &["counts", "buried"]), n(&j, &["counts", "flagged"])), (329, 24, 177), "{}", j.get("counts").unwrap());
    assert_eq!(n(&j, &["counts", "listed"]) as usize, nodes.nodes.len());
    assert_eq!(list(&j, "buried").len(), nodes.buried.len());
    // The ceiling: 256 shown, the rest counted, and by bone.
    assert_eq!(list(&j, "nodes").len(), MAX_NODES);
    assert_eq!(n(&j, &["cut", "nodes"]) as usize, 329 - MAX_NODES);
    let by: u64 = match j.get("cut").unwrap().get("nodes_by_bone").unwrap() {
        Json::Obj(pairs) => pairs.iter().map(|(_, v)| v.as_u64().unwrap()).sum(),
        other => panic!("{other}"),
    };
    assert_eq!(by as usize, 329 - MAX_NODES);
    // Every link from the data, both ends placed; one of each kind exists.
    let all = links(nodes, Fault::None);
    check_links(nodes, &all).unwrap();
    for kind in ["bone", "parent", "ring"] {
        assert!(all.iter().any(|l| l.kind == kind), "no {kind} link");
    }
    assert!(all.iter().all(|l| l.bound.is_some_and(|e| e < 0.01)), "every end is a reading with a bound");
    // A shown link's ends are shown nodes.
    let shown: Vec<u64> = list(&j, "nodes").iter().map(|v| v.get("i").unwrap().as_u64().unwrap()).collect();
    for l in list(&j, "links") {
        assert!(shown.contains(&l.get("a").unwrap().as_u64().unwrap()) && shown.contains(&l.get("b").unwrap().as_u64().unwrap()), "{l}");
    }
    // A node not placed says why as a code; a placed one has a point and three bounds.
    for v in list(&j, "nodes") {
        if v.get("placed").unwrap().as_bool().unwrap() {
            assert_eq!(v.get("point").unwrap().as_array().unwrap().len(), 3);
            assert_eq!(v.get("bound").unwrap().as_array().unwrap().len(), 3);
        } else {
            assert!(v.get("why").and_then(|w| w.get("code")).and_then(Json::as_str).is_some(), "{v}");
        }
    }
}

#[test]
fn a_filter_and_the_ceilings_cut_as_stated() {
    let (_, nodes) = median_man();
    let joints = nodes.nodes.iter().filter(|p| p.node.kind == Kind::Joint).count();
    let j = answer(nodes, &ask(r#"{"kinds": ["joint"], "max_nodes": 256, "max_links": 512}"#), Fault::None);
    assert_eq!(list(&j, "nodes").len(), joints);
    assert!(list(&j, "nodes").iter().all(|v| v.get("kind").unwrap().as_str() == Some("joint")));
    assert_eq!(n(&j, &["filtered_out", "nodes"]) as usize, nodes.nodes.len() - joints);
    assert!(list(&j, "links").iter().all(|l| l.get("kind").unwrap().as_str() != Some("ring")), "no ring between joints");
    let j = answer(nodes, &ask(r#"{"bone": "thigh_l", "max_nodes": 256}"#), Fault::None);
    assert!(!list(&j, "nodes").is_empty() && list(&j, "nodes").iter().all(|v| nodes.nodes[v.get("i").unwrap().as_u64().unwrap() as usize].node.bone == "thigh_l"));
    let j = answer(nodes, &ask(r#"{"prefix": "head.", "max_nodes": 256}"#), Fault::None);
    assert!(!list(&j, "nodes").is_empty() && list(&j, "nodes").iter().all(|v| v.get("name").unwrap().as_str().unwrap().starts_with("head.")));
    // The ceilings: ten nodes, five links, the rest counted.
    let j = answer(nodes, &ask(r#"{"max_nodes": 10, "max_links": 5}"#), Fault::None);
    assert_eq!((list(&j, "nodes").len(), n(&j, &["cut", "nodes"]) as usize), (10, nodes.nodes.len() - 10));
    let total = links(nodes, Fault::None).len();
    assert!(list(&j, "links").len() <= 5);
    assert_eq!(list(&j, "links").len() + n(&j, &["cut", "links"]) as usize, total, "every link shown or counted");
    // The concise answer at its defaults is under section 3's 16 KB.
    let j = answer(nodes, &ask("{}"), Fault::None);
    assert!(j.to_string().len() < CONCISE_BYTES, "{} bytes", j.to_string().len());
}

#[test]
fn a_link_drawn_to_an_unplaced_node_is_seen() {
    let (_, nodes) = median_man();
    let unplaced_rays = nodes.nodes.iter().filter(|p| p.node.station.is_some() && point_of(p).is_none()).count();
    assert!(unplaced_rays > 0, "the man has station rays listed and not placed");
    let faulty = links(nodes, Fault::LinkUnplaced);
    assert!(faulty.len() > links(nodes, Fault::None).len());
    let e = check_links(nodes, &faulty).expect_err("the seeded fault is seen");
    assert!(e.contains("unplaced"), "{e}");
}

#[test]
fn a_node_projects_to_the_pixel_worked_by_hand() {
    // Orthographic, from +Z at (0, 1, 5) to (0, 1, 0), 2 m tall, 200 x 100 pixels: 4 m wide, so
    // x maps to (x / 2 + 1) / 2 * 200 and y (down the image) to (1 - (y - 1)) / 2 * 100.
    let a = ask(r#"{"eye": [0, 1, 5], "target": [0, 1, 0], "ortho": {"height_m": 2}, "width": 200, "height": 100}"#);
    let view = a.view.expect("a view");
    let (px, depth) = project(&view, [0.5, 1.25, 0.3]);
    let [x, y] = px.expect("in front");
    assert!((x - 125.0).abs() < 1.0e-3 && (y - 37.5).abs() < 1.0e-3, "{x} {y}");
    assert!((depth - 4.7).abs() < 1.0e-5, "{depth}");
    // The answer gives each shown node the pixel its own point projects to.
    let (_, nodes) = median_man();
    let j = answer(nodes, &ask(r#"{"eye": [0, 1, 5], "target": [0, 1, 0], "ortho": {"height_m": 2}, "width": 200, "height": 100, "kinds": ["joint"], "max_nodes": 3}"#), Fault::None);
    for v in list(&j, "nodes") {
        let i = v.get("i").unwrap().as_u64().unwrap() as usize;
        let (p, _) = point_of(&nodes.nodes[i]).unwrap();
        let want = project(&view, p).0.unwrap();
        let got: Vec<f64> = v.get("pixel").unwrap().as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert!((got[0] - f64::from(want[0])).abs() < 1.0e-3 && (got[1] - f64::from(want[1])).abs() < 1.0e-3, "{v}");
    }
}

#[test]
fn what_is_not_a_person_at_rest_is_refused_by_name() {
    let (people, _) = median_man();
    let a = ask("{}");
    let code = |r: Result<ToolOutput, Refusal>| r.err().map(|e| e.0);
    assert_eq!(code(answer_people(&a, &[], false)), Some("not_a_person"));
    assert_eq!(code(answer_people(&a, people, true)), Some("skinned"));
    let mut moved = people[0].clone();
    moved.moved_by = vec!["ops.move".into()];
    assert_eq!(code(answer_people(&a, &[moved], false)), Some("moved"));
    let two = [people[0].clone(), PersonPart { part: "other".into(), ..people[0].clone() }];
    assert_eq!(code(answer_people(&a, &two, false)), Some("several_people"));
    assert_eq!(code(answer_people(&ask(r#"{"part": "nobody"}"#), &two, false)), Some("part_not_found"));
}

/// What a drawing must be against its answer: every dot at its node's answer pixel, every line
/// between two drawn nodes of the answer and at their dots, at most [`MAX_LABELS`] labels, and
/// every shown node drawn or listed as not drawn.
fn check_drawing(j: &Json, d: &Drawing) -> Result<(), String> {
    let pixel: BTreeMap<usize, Option<(f64, f64)>> = list(j, "nodes")
        .iter()
        .map(|v| (v.get("i").unwrap().as_u64().unwrap() as usize, v.get("pixel").and_then(Json::as_array).map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))))
        .collect();
    for dot in &d.dots {
        match pixel.get(&dot.i) {
            // (The answer writes an f32 as its shortest decimal: compared as the f32 it reads back to.)
            Some(Some(p)) if [p.0 as f32, p.1 as f32] == dot.pixel => {}
            other => return Err(format!("dot {} drawn at {:?}, the answer says {other:?}", dot.i, dot.pixel)),
        }
    }
    let at = |i: usize| d.dots.iter().find(|x| x.i == i).map(|x| x.pixel);
    for l in &d.lines {
        if at(l.a) != Some(l.from) || at(l.b) != Some(l.to) {
            return Err(format!("link {}-{} is not drawn between two drawn nodes' dots", l.a, l.b));
        }
    }
    if d.labels.len() > MAX_LABELS {
        return Err(format!("{} labels", d.labels.len()));
    }
    if d.dots.len() + d.not_drawn.len() != pixel.len() {
        return Err(format!("{} dots and {} not drawn for {} shown", d.dots.len(), d.not_drawn.len(), pixel.len()));
    }
    Ok(())
}

const FRONT: &str = r#""eye": [0, 0.9, 5], "target": [0, 0.9, 0], "ortho": {"height_m": 2}, "width": 400, "height": 600"#;

#[test]
fn the_drawing_is_the_answers_own() {
    let (_, nodes) = median_man();
    let a = ask(&format!(r#"{{{FRONT}, "max_nodes": 256, "max_links": 512}}"#));
    let j = answer(nodes, &a, Fault::None);
    let d = drawing(nodes, &a, Fault::None);
    check_drawing(&j, &d).unwrap();
    assert_eq!(d.dots.len() + d.not_drawn.len(), n(&j, &["shown", "nodes"]) as usize);
    assert_eq!(d.lines.len() + d.links_not_drawn, n(&j, &["shown", "links"]) as usize);
    assert!(d.dots.len() > 64 && !d.lines.is_empty(), "the median man fills a front view: {} dots, {} lines", d.dots.len(), d.lines.len());
    // Labels: the first 64 dots in the answer's order, each anchored above its dot.
    assert_eq!(d.labels.len(), MAX_LABELS);
    for (dot, (i, text, anchor)) in d.dots.iter().zip(&d.labels) {
        assert_eq!((dot.i, *anchor), (*i, [dot.pixel[0], dot.pixel[1] - LABEL_LIFT]));
        assert!(text.starts_with(&format!("{i} ")), "{text}");
    }
    // What was cut is said: 329 listed past 256 shown.
    assert_eq!(d.cut_nodes, n(&j, &["cut", "nodes"]) as usize);
    assert!(d.cut_nodes > 0);
    let not_placed = list(&j, "nodes").iter().filter(|v| v.get("placed") == Some(&Json::Bool(false))).count();
    assert_eq!(d.not_drawn.iter().filter(|(_, w)| *w == "not_placed").count(), not_placed);
    // Painted: a rim and a dot per node, a label request per label.
    let view = a.view.unwrap();
    let mut p = Painter::new(view.camera.view_proj(view.width, view.height), view.width, view.height);
    paint(&d, &mut p);
    assert_eq!(p.labels.len(), d.labels.len());
    assert!(p.quads.len() >= 2 * d.dots.len() + d.lines.len());
    // The frame record's words for it give the answer back at the same pixels, every node marked.
    let mut drawn = NodesDrawn { entity: "/man".into(), view: Some(view), drawing: d.clone(), ..NodesDrawn::default() };
    drawn.placed(d.labels.iter().take(10).map(|(_, t, _)| t.as_str()), true);
    let rec = Json::parse(&drawn.to_json().to_string()).unwrap();
    assert!(rec.to_string().len() < 32 * 1024, "{} bytes", rec.to_string().len());
    let back = view_from(rec.get("view").unwrap()).expect("the view reads back");
    let mut j2 = answer(nodes, &Ask { view: Some(back), ..a.clone() }, Fault::None);
    let (dots, differ) = mark(&mut j2, &rec);
    assert_eq!((dots, differ), (d.dots.len(), vec![]));
    assert_eq!(n(&rec, &["labels", "placed"]), 10);
    for v in list(&j2, "nodes") {
        match v.get("drawn") {
            Some(Json::Bool(true)) => assert_eq!(v.get("hidden").and_then(Json::as_str), Some("unknown")),
            Some(Json::Bool(false)) => assert!(v.get("not_drawn").and_then(Json::as_str).is_some(), "{v}"),
            _ => panic!("not marked: {v}"),
        }
    }
}

#[test]
fn a_dot_one_pixel_off_its_answer_is_seen() {
    let (_, nodes) = median_man();
    let a = ask(&format!(r#"{{{FRONT}}}"#));
    let j = answer(nodes, &a, Fault::None);
    let d = drawing(nodes, &a, Fault::DotOff);
    let e = check_drawing(&j, &d).expect_err("the seeded fault is seen");
    assert!(e.contains("drawn at"), "{e}");
    let drawn = NodesDrawn { view: a.view, drawing: d, ..NodesDrawn::default() };
    let mut j2 = j.clone();
    let (dots, differ) = mark(&mut j2, &drawn.to_json());
    assert!(dots > 0 && differ.len() == dots, "{dots} dots, {} differ", differ.len());
}

#[test]
fn a_moved_entity_moves_its_dots_by_its_world_matrix() {
    let (_, nodes) = median_man();
    let a = ask(&format!(r#"{{{FRONT}, "kinds": ["joint"]}}"#));
    let base = drawing(nodes, &a, Fault::None);
    // 0.25 m along +x: the front ortho view is 2 m over 600 pixels, so 75 pixels right.
    let mut view = a.view.unwrap();
    view.model.cols[3][0] = 0.25;
    let moved_ask = Ask { view: Some(view), ..a.clone() };
    let moved = drawing(nodes, &moved_ask, Fault::None);
    check_drawing(&answer(nodes, &moved_ask, Fault::None), &moved).unwrap();
    // (A hand near the frame's edge leaves it when moved: it is listed off_frame, not drawn.)
    let mut both = 0;
    for m in &moved.dots {
        let Some(b) = base.dots.iter().find(|b| b.i == m.i) else { continue };
        assert!((m.pixel[0] - b.pixel[0] - 75.0).abs() < 1.0e-2 && (m.pixel[1] - b.pixel[1]).abs() < 1.0e-3, "{b:?} {m:?}");
        both += 1;
    }
    assert!(both >= 30, "{both} joints drawn in both");
    assert_eq!(moved.dots.len() + moved.not_drawn.len(), base.dots.len() + base.not_drawn.len());
}

#[test]
fn a_picture_is_asked_with_a_camera_and_a_form_view() {
    let ok = ask(&format!(r#"{{{FRONT}, "picture": {{"entity": "/man"}}}}"#));
    assert_eq!(ok.picture, Some(Picture { entity: "/man".into(), form: "clay".into() }));
    let bad = |args: &str| {
        let mut j = Json::parse(args).unwrap();
        j.set("recipe", Json::from("recipes/man.json"));
        Ask::parse(&j).expect_err(args)
    };
    assert!(bad(r#"{"picture": {"entity": "/man"}}"#).contains("camera"));
    assert!(bad(&format!(r#"{{{FRONT}, "picture": {{"entity": "/man", "form": "wire"}}}}"#)).contains("form"));
    assert!(bad(&format!(r#"{{{FRONT}, "picture": {{}}}}"#)).contains("entity"));
    assert!(bad(&format!(r#"{{{FRONT}, "picture": {{"entity": "/man", "size": 3}}}}"#)).contains("size"));
}
