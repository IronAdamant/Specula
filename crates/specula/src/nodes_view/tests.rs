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
        let found = specula_model::recipe::persons(&recipe, &[], None, &style).expect("the person resolves");
        let (people, skinned) = (found.people, found.skinned);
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
    assert_eq!(code(answer_people(&a, &ps(&[], false))), Some("not_a_person"));
    assert_eq!(code(answer_people(&a, &ps(people, true))), Some("skinned"));
    let mut moved = people[0].clone();
    moved.moved_by = vec!["ops.move".into()];
    assert_eq!(code(answer_people(&a, &ps(&[moved], false))), Some("moved"));
    let two = [people[0].clone(), PersonPart { part: "other".into(), ..people[0].clone() }];
    assert_eq!(code(answer_people(&a, &ps(&two, false))), Some("several_people"));
    assert_eq!(code(answer_people(&ask(r#"{"part": "nobody"}"#), &ps(&two, false))), Some("part_not_found"));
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
    let painted = paint_read(&d, &mut p);
    assert_eq!(p.labels.len(), d.labels.len());
    assert!(p.quads.len() >= 2 * d.dots.len() + d.lines.len());
    assert_eq!(painted.len(), d.dots.len(), "every dot's quad read back");
    // The frame record's words for it give the answer back at the same pixels, every node marked.
    let mut drawn = NodesDrawn { entity: "/man".into(), view: Some(view), drawing: d.clone(), painted, ..NodesDrawn::default() };
    drawn.placed(d.labels.iter().take(10).map(|(_, t, _)| t.as_str()), true);
    let rec = Json::parse(&drawn.to_json().to_string()).unwrap();
    assert!(rec.to_string().len() < 32 * 1024, "{} bytes", rec.to_string().len());
    let back = view_from(rec.get("view").unwrap()).expect("the view reads back");
    let mut j2 = answer(nodes, &Ask { view: Some(back), ..a.clone() }, Fault::None);
    let m = mark(&mut j2, &rec, nodes);
    assert_eq!(m, Marked { dots: d.dots.len(), hollow: 0, differ: vec![], lines: d.lines.len(), lines_differ: vec![] });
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
    let view = a.view.unwrap();
    let mut p = Painter::new(view.camera.view_proj(view.width, view.height), view.width, view.height);
    let painted = paint_read(&d, &mut p);
    let drawn = NodesDrawn { view: a.view, drawing: d, painted, ..NodesDrawn::default() };
    let mut j2 = j.clone();
    let m = mark(&mut j2, &drawn.to_json(), nodes);
    assert!(m.dots > 0 && m.differ.len() == m.dots, "{} dots, {} differ", m.dots, m.differ.len());
}

#[test]
fn a_line_drawn_to_the_wrong_end_is_seen() {
    // Review 5's seed B: every drawn line's far end another drawn node's, its pixel that node's.
    let (_, nodes) = median_man();
    let a = ask(&format!(r#"{{{FRONT}, "max_nodes": 256, "max_links": 512}}"#));
    let view = a.view.unwrap();
    let marked = |fault: Fault| {
        let d = drawing(nodes, &a, fault);
        let mut p = Painter::new(view.camera.view_proj(view.width, view.height), view.width, view.height);
        let painted = paint_read(&d, &mut p);
        let rec = Json::parse(&NodesDrawn { view: Some(view), drawing: d, painted, ..NodesDrawn::default() }.to_json().to_string()).unwrap();
        let mut j = answer(nodes, &a, Fault::None);
        mark(&mut j, &rec, nodes)
    };
    let good = marked(Fault::None);
    assert!(good.lines > 0 && good.lines_differ.is_empty(), "{good:?}");
    let bad = marked(Fault::LineEnd);
    assert!(bad.differ.is_empty(), "the dots are where they were: {:?}", bad.differ);
    // Every line is off its link, and every link left undrawn is said.
    assert!(bad.lines > 0 && bad.lines_differ.len() >= bad.lines, "{} lines, {} differ", bad.lines, bad.lines_differ.len());
}

// ---------------------------------------------------------------------------------------------
// The engine side: `paint_on` on a world of its own (no GPU), each expected pixel worked out here.

const RECIPE: &str = "recipes/man.json";

/// Three named nodes the front view shows wherever the tests below put the entity.
const NAMED: [&str; 3] = ["thigh_l.head", "shin_r.tail", "neck.head"];

/// The front view's pixel of a world point, written out: orthographic down -Z from (0, 0.9, 5),
/// 2 m tall over 600 pixels (300 a metre), 400 wide; x to the right, y down the image.
fn front_pixel(w: [f64; 3]) -> [f64; 2] {
    [200.0 + 300.0 * w[0], 300.0 - 300.0 * (w[1] - 0.9)]
}

fn overlay(entity: &str, fault: Fault) -> NodesOverlay {
    let (_, nodes) = median_man();
    let ask = ask(&format!(r#"{{{FRONT}, "kinds": ["joint"], "max_nodes": 256, "max_links": 512}}"#));
    NodesOverlay { entity: entity.into(), recipe: RECIPE.into(), params: vec![], seed: None, nodes: nodes.clone(), ask, fault }
}

fn paint_front(w: &crate::world::World, o: &NodesOverlay) -> (NodesDrawn, Painter) {
    let v = o.ask.view.unwrap();
    let mut p = Painter::new(v.camera.view_proj(v.width, v.height), v.width, v.height);
    let d = paint_on(w, o, v.camera, v.width, v.height, &mut p);
    (d, p)
}

fn spawn(w: &mut crate::world::World, spec: crate::world::ModelSpec, name: &str, parent: Option<u64>, at: [f32; 3], turn_y_deg: f32, scale: f32) -> u64 {
    let mut s = crate::world::SpawnSpec::model(spec);
    s.name = Some(name.into());
    s.parent = parent.map(crate::world::EntityKey::Id);
    s.position = Vec3::new(at[0], at[1], at[2]);
    s.rotation_deg = Vec3::new(0.0, turn_y_deg, 0.0);
    s.scale = Vec3::new(scale, scale, scale);
    w.spawn(s, "t").unwrap().id
}

/// Each named node painted (a joint's dot quad, as the painter was given it) and recorded at the
/// pixel that `world_of` its model point and the written-out camera give; then the record, read
/// back, holds against the answer at the view it says, every dot and line.
fn painted_where_worked_out(w: &crate::world::World, entity: &str, fault: Fault, world_of: impl Fn([f64; 3]) -> [f64; 3]) -> Result<(), String> {
    let (_, nodes) = median_man();
    let o = overlay(entity, fault);
    let (d, p) = paint_front(w, &o);
    if let Some(r) = &d.refused {
        return Err(format!("refused: {} {}", r.0, r.1));
    }
    for name in NAMED {
        let i = nodes.nodes.iter().position(|q| q.node.name == name).unwrap_or_else(|| panic!("no node {name}"));
        let (pt, _) = point_of(&nodes.nodes[i]).unwrap_or_else(|| panic!("{name} not placed"));
        let want = front_pixel(world_of(pt));
        assert!(want[0] > 10.0 && want[0] < 390.0 && want[1] > 10.0 && want[1] < 590.0, "{name} at {want:?}: the test's place leaves the frame");
        let at = |c: [f32; 2]| (f64::from(c[0]) - want[0]).abs() < 1.0e-2 && (f64::from(c[1]) - want[1]).abs() < 1.0e-2;
        let quad = p.quads.iter().any(|q| q.triangle.is_none() && q.radius == DOT_RADIUS && q.color == JOINT && at([q.rect[0] + q.rect[2] * 0.5, q.rect[1] + q.rect[3] * 0.5]));
        if !quad {
            return Err(format!("no joint's dot painted at {name}'s worked-out pixel {want:?}"));
        }
        match d.painted.iter().find(|(k, _)| *k == i) {
            Some((_, c)) if at(*c) => {}
            other => return Err(format!("{name} recorded at {other:?}, worked out at {want:?}")),
        }
    }
    let rec = Json::parse(&d.to_json().to_string()).unwrap();
    let view = view_from(rec.get("view").unwrap()).unwrap();
    let mut j = answer(nodes, &Ask { view: Some(view), ..o.ask.clone() }, Fault::None);
    let m = mark(&mut j, &rec, nodes);
    if m.dots == 0 || m.lines == 0 || !m.differ.is_empty() || !m.lines_differ.is_empty() {
        return Err(format!("the record against its answer: {m:?}"));
    }
    Ok(())
}

#[test]
fn a_moved_turned_scaled_or_parented_model_is_painted_where_worked_out() {
    let mut w = crate::world::World::default();
    let man = || crate::world::ModelSpec::new(RECIPE);
    spawn(&mut w, man(), "moved", None, [0.3, 0.1, -0.4], 0.0, 1.0);
    // Turned 90 degrees about +Y (x goes to -z, z to x) and scaled by 0.8.
    spawn(&mut w, man(), "turned", None, [-0.1, 0.05, 0.2], 90.0, 0.8);
    let mut s = crate::world::SpawnSpec::new(crate::world::Shape::Cube);
    s.name = Some("stand".into());
    s.position = Vec3::new(0.2, 0.05, 0.0);
    let stand = w.spawn(s, "t").unwrap().id;
    spawn(&mut w, man(), "child", Some(stand), [-0.1, 0.05, 0.3], 0.0, 1.0);
    painted_where_worked_out(&w, "/moved", Fault::None, |p| [p[0] + 0.3, p[1] + 0.1, p[2] - 0.4]).unwrap();
    painted_where_worked_out(&w, "/turned", Fault::None, |p| [0.8 * p[2] - 0.1, 0.8 * p[1] + 0.05, -0.8 * p[0] + 0.2]).unwrap();
    painted_where_worked_out(&w, "/stand/child", Fault::None, |p| [p[0] + 0.2 - 0.1, p[1] + 0.05 + 0.05, p[2] + 0.3]).unwrap();
}

#[test]
fn a_model_drawn_without_its_world_matrix_is_seen() {
    // Review 5's seed A: the nodes projected as if the model sat at the origin. The record still
    // agrees with its own answer (that check alone cannot see it); the worked-out pixels do.
    let mut w = crate::world::World::default();
    spawn(&mut w, crate::world::ModelSpec::new(RECIPE), "moved", None, [0.3, 0.1, -0.4], 0.0, 1.0);
    let e = painted_where_worked_out(&w, "/moved", Fault::ModelIdentity, |p| [p[0] + 0.3, p[1] + 0.1, p[2] - 0.4]).expect_err("the seeded fault is seen");
    assert!(e.contains("worked-out pixel"), "{e}");
}

#[test]
fn the_engine_sides_refusals_are_each_by_name() {
    use crate::world::{AnimSpec, ModelSpec, Shape, SpawnSpec, World};
    let mut w = World::default();
    let mut s = SpawnSpec::new(Shape::Cube);
    s.name = Some("box".into());
    w.spawn(s, "t").unwrap();
    spawn(&mut w, ModelSpec::new(RECIPE), "man", None, [0.0; 3], 0.0, 1.0);
    spawn(&mut w, ModelSpec::new("recipes/woman.json"), "woman", None, [0.0; 3], 0.0, 1.0);
    spawn(&mut w, ModelSpec::new(RECIPE).with_seed(3), "seeded", None, [0.0; 3], 0.0, 1.0);
    spawn(&mut w, ModelSpec::new(RECIPE).with_param("height", 1.9), "tall", None, [0.0; 3], 0.0, 1.0);
    let mut s = SpawnSpec::model(ModelSpec::new(RECIPE));
    s.name = Some("walking".into());
    s.anim = Some(AnimSpec::new("walk"));
    w.spawn(s, "t").unwrap();
    let refused = |o: &NodesOverlay| {
        let (d, p) = paint_front(&w, o);
        if d.refused.is_some() {
            assert!(p.quads.is_empty() && d.painted.is_empty(), "nothing is painted when refused");
        }
        d.refused
    };
    let code = |entity: &str| refused(&overlay(entity, Fault::None)).map(|r| r.0);
    assert_eq!(code("/nobody"), Some("entity_not_found"));
    assert_eq!(code("/box"), Some("not_a_model"));
    assert_eq!(code("/woman"), Some("other_recipe"));
    assert_eq!(code("/seeded"), Some("other_seed"));
    assert_eq!(code("/tall"), Some("other_params"));
    assert_eq!(code("/walking"), Some("posed"));
    assert_eq!(code("/man"), None);
    // Fields, not only words: the two recipes, the two seeds; and the record says them.
    let (_, _, f) = refused(&overlay("/woman", Fault::None)).unwrap();
    assert_eq!(f, vec![("entity_recipe", Json::from("recipes/woman.json")), ("asked_recipe", Json::from(RECIPE))]);
    let (_, _, f) = refused(&overlay("/seeded", Fault::None)).unwrap();
    assert_eq!(f, vec![("entity_seed", Json::from(3u64)), ("asked_seed", Json::Null)]);
    let (d, _) = paint_front(&w, &overlay("/woman", Fault::None));
    let r = d.to_json();
    let r = r.get("refused").unwrap();
    assert_eq!((r.get("code"), r.get("entity_recipe")), (Some(&Json::from("other_recipe")), Some(&Json::from("recipes/woman.json"))));
    // The call's recipe as the assets root takes it on Windows (`\`) names the entity's.
    let o = NodesOverlay { recipe: r"recipes\man.json".into(), ..overlay("/man", Fault::None) };
    assert_eq!(refused(&o).map(|r| r.0), None);
    // A call's `seed` (as model_build's) is the seed the entity must be built at: the seeded one
    // is then taken, the unseeded one refused.
    let seeded = ask(&format!(r#"{{{FRONT}, "kinds": ["joint"], "seed": 3}}"#));
    assert_eq!(seeded.seed, Some(3));
    assert_eq!(refused(&NodesOverlay { seed: seeded.seed, ..overlay("/seeded", Fault::None) }).map(|r| r.0), None);
    assert_eq!(refused(&NodesOverlay { seed: seeded.seed, ..overlay("/man", Fault::None) }).map(|r| r.0), Some("other_seed"));
    let mut bad = Json::parse(r#"{"recipe": "recipes/man.json", "seed": 1000001}"#).unwrap();
    assert!(Ask::parse(&bad).is_err(), "a seed past model_build's is refused");
    bad.set("seed", Json::Null);
    bad.set("params", Json::parse(r#"{"bad name": 1}"#).unwrap());
    assert!(Ask::parse(&bad).is_err(), "params are checked as model_build's");
    bad.set("params", Json::parse(r#"{"height": 2e9}"#).unwrap());
    assert!(Ask::parse(&bad).is_err(), "a param past model_build's range is refused");
    // Every engine-side code is one the answer gives back by name.
    for c in ["entity_not_found", "not_a_model", "other_recipe", "other_seed", "other_params", "posed"] {
        assert!(DRAW_REFUSALS.contains(&c), "{c}");
    }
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

fn ps(people: &[PersonPart], skinned: bool) -> Persons {
    Persons { people: people.to_vec(), not_built: vec![], skinned }
}

#[test]
fn a_person_the_build_does_not_make_is_refused_as_not_built() {
    let (people, _) = median_man();
    let woman = NotBuilt { part: "woman".into(), when: "parts[1].when".into() };
    let both = Persons { people: vec![PersonPart { part: "man".into(), ..people[0].clone() }], not_built: vec![woman.clone()], skinned: false };
    // One person built, one switched off: the built one is answered, not `several_people`.
    let j = Json::parse(&answer_people(&ask("{}"), &both).unwrap().content.iter().find_map(|c| if let specula_protocol::Content::Text(t) = c { Some(t.clone()) } else { None }).unwrap()).unwrap();
    assert_eq!(j.get("part"), Some(&Json::from("man")));
    let (code, _, fields) = answer_people(&ask(r#"{"part": "woman"}"#), &both).unwrap_err();
    assert_eq!(code, "not_built");
    assert_eq!(fields, vec![("part", Json::from("woman")), ("when", Json::from("parts[1].when"))]);
    let none = Persons { people: vec![], not_built: vec![woman], skinned: false };
    assert_eq!(answer_people(&ask("{}"), &none).unwrap_err().0, "not_built");
}

/// The heaviest call the tests have: the median man, detailed, both ceilings at their most, a
/// camera, and a picture.
fn heaviest() -> Ask {
    ask(&format!(r#"{{{FRONT}, "response_format": "detailed", "max_nodes": 256, "max_links": 512, "picture": {{"entity": "/man"}}}}"#))
}

fn held_bytes(nodes: &Nodes, a: &Ask) -> usize {
    answer(nodes, a, Fault::None).to_string().len() + PICTURE_FIXED + a.max_nodes * PICTURE_PER_NODE + a.max_links * PICTURE_PER_LINK
}

#[test]
fn the_answer_holds_its_ceiling_cut_from_the_end_before_drawing() {
    let (_, nodes) = median_man();
    let a = heaviest();
    let fitted = fit(nodes, &a, ANSWER_BYTES);
    assert!(held_bytes(nodes, &fitted) <= ANSWER_BYTES, "{} > {ANSWER_BYTES}", held_bytes(nodes, &fitted));
    // A lower ceiling cuts from the end, before anything is drawn, and the cut says so.
    let low = 48 * 1024;
    let small = fit(nodes, &a, low);
    assert!(small.max_nodes < a.max_nodes && held_bytes(nodes, &small) <= low);
    let j = answer(nodes, &small, Fault::None);
    let cut = j.get("cut").expect("a cut");
    assert_eq!(cut.get("ceiling_bytes"), Some(&Json::from(low)));
    assert_eq!(cut.get("asked").and_then(|x| x.get("max_nodes")), Some(&Json::from(256usize)));
    let whole = answer(nodes, &Ask { picture: None, ..a.clone() }, Fault::None);
    let first: Vec<&Json> = list(&whole, "nodes").iter().take(list(&j, "nodes").len()).map(|x| x.get("name").unwrap()).collect();
    let kept: Vec<&Json> = list(&j, "nodes").iter().map(|x| x.get("name").unwrap()).collect();
    assert_eq!(first, kept, "the first nodes are kept");
    // What is drawn is what is answered: the drawing at the fitted ask shows no more.
    let d = drawing(nodes, &small, Fault::None);
    assert!(d.dots.len() <= small.max_nodes);
}

fn every_number(j: &Json, out: &mut Vec<String>) {
    match j {
        Json::Arr(a) => a.iter().for_each(|x| every_number(x, out)),
        Json::Obj(o) => o.iter().for_each(|(_, x)| every_number(x, out)),
        Json::Str(_) | Json::Null | Json::Bool(_) => {}
        n => out.push(n.to_string()),
    }
}

#[test]
fn every_number_is_short_and_every_bound_rounded_up() {
    let (_, nodes) = median_man();
    let a = ask(&format!(r#"{{{FRONT}, "response_format": "detailed", "max_nodes": 256, "max_links": 512}}"#));
    let j = answer(nodes, &a, Fault::None);
    let mut nums = Vec::new();
    every_number(&j, &mut nums);
    let longest = nums.iter().max_by_key(|s| s.len()).unwrap();
    assert!(longest.len() <= 24, "{longest}");
    for n in list(&j, "nodes") {
        let i = n.get("i").and_then(Json::as_u64).unwrap() as usize;
        let (Some(b), Some((_, e))) = (n.get("bound").and_then(Json::as_array), point_of(&nodes.nodes[i])) else { continue };
        for k in 0..3 {
            if let (Some(w), Some(x)) = (b[k].as_f64(), e[k]) {
                assert!(w >= x, "node {i} bound {k}: {w} < {x}");
            }
        }
    }
    for (x, w) in [(0.0, 0.0), (1.0e-300, LEAST_BOUND), (0.012341, 0.0124), (1234.0, 1240.0), (123.0, 123.0)] {
        assert_eq!(bound_num(x).as_f64(), Some(w), "{x}");
    }
    assert_eq!(bound_num(2.0e9), Json::Null);
}

#[test]
fn the_cameras_frame_is_said() {
    let (_, nodes) = median_man();
    let numbers = ask(&format!("{{{FRONT}}}"));
    let frame = |a: &Ask| answer(nodes, a, Fault::None).get("view").and_then(|v| v.get("frame")).cloned();
    assert_eq!(frame(&numbers), Some(Json::from("model")));
    assert_eq!(frame(&heaviest()), Some(Json::from("world")));
}

/// Every kind's word is read back as its kind ("extreme" among them), the schema's enum lists
/// every word, and a filter asks for extremes.
#[test]
fn every_kind_word_round_trips_and_the_schema_lists_it() {
    for k in KINDS {
        assert_eq!(kind_of(kind_word(k)), Some(k));
    }
    let props = definitions()[0].input_schema.get("properties").expect("properties").to_string();
    assert!(props.contains("\"extreme\"") && props.contains("\"maxItems\":5"), "{props}");
    let a = Ask::parse(&Json::parse(r#"{"recipe": "r.json", "kinds": ["extreme", "joint"]}"#).unwrap()).expect("extreme is a kind");
    assert_eq!(a.kinds, Some(vec![Kind::Extreme, Kind::Joint]));
}

/// A parent's miss reaches the answer as fields: its code, and the bone or the parent's code
/// where the miss has one (hard rule 5), never its words.
#[test]
fn a_parent_s_miss_is_answered_as_fields() {
    let why = |miss| why_json(&Why::ParentNotPlaced { parent: "head.eye".into(), miss }, &[]);
    let other = why(ParentMiss::OtherBone { bone: "jaw".into() });
    assert_eq!((other.get("code"), other.get("parent"), other.get("miss"), other.get("bone")), (Some(&Json::from("parent_not_placed")), Some(&Json::from("head.eye")), Some(&Json::from("other_bone")), Some(&Json::from("jaw"))));
    let no_point = why(ParentMiss::NoPoint { code: "bad" });
    assert_eq!((no_point.get("miss"), no_point.get("parent_code")), (Some(&Json::from("no_point")), Some(&Json::from("bad"))));
    for (miss, code) in [(ParentMiss::NotBefore, "not_before"), (ParentMiss::AsksADistance, "asks_a_distance"), (ParentMiss::Alone, "alone")] {
        assert_eq!(why(miss).get("miss"), Some(&Json::from(code)));
    }
}

// ---------------------------------------------------------------------------------------------
// Build item 4 (FABRICA, "Features at the nodes"): nodes asked and not placed, listed and drawn
// hollow; a plan's nodes in the view.

fn number(name: &str, value: f64, source: Source) -> Number {
    Number::new(name, value, specula_core::numerus::Unit::M, source)
}

fn point(name: &str, t: f64, offset: [f64; 2]) -> planum::Point {
    planum::Point { name: name.into(), kind: Kind::Place, t, offset, direction: [0.0, 0.0, 1.0], numbers: vec![number("depth_test", 0.01, Source::Filed("R8-test".into()))] }
}

/// A source range on a sum, read outside (0.074 against at most 0.07): reported in the answer.
fn test_range() -> vinculum::SourceRange {
    let sum = vinculum::Sum { name: "pair_test".into(), terms: vec!["spacing_test".into(), "depth_test".into()], value: 0.074, unit: specula_core::numerus::Unit::M };
    vinculum::SourceRange::Range(vinculum::Ranged { kind: vinculum::RangeKind::Spread { points: 3 }, least: 0.05, most: 0.07, source: "R8-test".into(), sum: Some(sum) })
}

/// A test plan on the median man (the human plan's mirror): two eyes twinned by it on the head,
/// and one digit chain of three joints on the left hand, all in numbers only.
fn test_plan() -> Plan {
    let eye = planum::Feature { name: "eye_l".into(), parent: "head.head".into(), target: vinculum::Target::Own, points: vec![point("inner", 0.5, [0.015, 0.08]), point("outer", 0.5, [0.045, 0.07])], numbers: vec![number("spacing_test", 0.064, Source::Corpus("interpupillary_breadth".into())).with_range(test_range())], numbers_only: true, twinned: true };
    let digit = planum::Digit { name: "d0".into(), joints: vec![point("k0", 0.2, [0.0, 0.0]), point("k1", 0.2, [0.0, 0.0]), point("k2", 0.2, [0.0, 0.0])] };
    let hand = planum::Chain { name: "hand".into(), parent: "hand_l.tail".into(), target: vinculum::Target::Own, digits: vec![digit], numbers: vec![number("chain_test", 0.02, Source::Engine)], numbers_only: true, twinned: false };
    Plan { features: vec![eye], chains: vec![hand], ..specula_model::homo::plan() }
}

const EYES: [&str; 4] = ["head.eye_l.inner", "head.eye_r.inner", "head.eye_l.outer", "head.eye_r.outer"];
const DIGIT: [&str; 3] = ["hand_l.d0.k0", "hand_l.d0.k1", "hand_l.d0.k2"];

/// The median man's nodes with the test plan's, through the view's own seam.
fn planned() -> &'static Nodes {
    static PLANNED: OnceLock<Nodes> = OnceLock::new();
    PLANNED.get_or_init(|| {
        let (people, _) = median_man();
        person_nodes_planned(&ask("{}"), &ps(people, false), &test_plan()).unwrap_or_else(|e| panic!("{} {}", e.0, e.1)).1
    })
}

fn index(nodes: &Nodes, name: &str) -> usize {
    nodes.nodes.iter().position(|p| p.node.name == name).unwrap_or_else(|| panic!("no node {name}"))
}

fn asked(nodes: &Nodes, name: &str) -> [f64; 3] {
    match &nodes.nodes[index(nodes, name)].got {
        Got::NotPlaced(Why::InNumbersOnly { at }) => *at,
        other => panic!("{name}: {other:?}"),
    }
}

fn pixel(v: &Json) -> [f64; 2] {
    let p = v.get("pixel").and_then(Json::as_array).unwrap_or_else(|| panic!("no pixel: {v}"));
    [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]
}

#[test]
fn a_plans_nodes_are_listed_asked_with_numbers_and_parents_and_the_body_unchanged() {
    let (_, man) = median_man();
    let nodes = planned();
    assert_eq!(nodes.nodes.len(), man.nodes.len() + EYES.len() + DIGIT.len());
    // The body's nodes and links are as without the plan.
    let a = ask(&format!(r#"{{{FRONT}, "response_format": "detailed", "max_nodes": 256, "max_links": 512}}"#));
    let (with, without) = (answer(nodes, &a, Fault::None), answer(man, &a, Fault::None));
    assert_eq!(list(&with, "nodes"), list(&without, "nodes"));
    let body_links: Vec<&Json> = list(&with, "links").iter().filter(|l| l.get("kind") != Some(&Json::from("feature"))).collect();
    assert_eq!(body_links, list(&without, "links").iter().collect::<Vec<_>>());
    assert_eq!((n(&without, &["counts", "numbers_only"]), n(&without, &["counts", "not_read"]), n(&without, &["counts", "links", "feature"])), (0, 0, 0));
    assert_eq!((n(&with, &["counts", "numbers_only"]), n(&with, &["counts", "not_read"]), n(&with, &["counts", "links", "feature"])), (7, 0, 7));
    assert_eq!(n(&with, &["counts", "placed"]), n(&without, &["counts", "placed"]));
    // The eyes, by a deep prefix, detailed: asked, never placed, numbers and parent as fields, the
    // pixel the asked point's by the front view's hand-written mapping.
    let j = answer(nodes, &ask(&format!(r#"{{{FRONT}, "response_format": "detailed", "prefix": "head.eye"}}"#)), Fault::None);
    let shown = list(&j, "nodes");
    assert_eq!(shown.iter().map(|v| v.get("name").unwrap().as_str().unwrap()).collect::<Vec<_>>(), EYES);
    for v in shown {
        let name = v.get("name").unwrap().as_str().unwrap();
        let at = asked(nodes, name);
        assert_eq!((v.get("placed"), v.get("drawn_as"), v.get("parent")), (Some(&Json::Bool(false)), Some(&Json::from("hollow")), Some(&Json::from("head.head"))), "{v}");
        assert_eq!(v.get("why").and_then(|w| w.get("code")), Some(&Json::from("in_numbers_only")));
        assert_eq!(v.get("asked_at"), Some(&nums(&at)));
        assert!(v.get("point").is_none() && v.get("e").is_none() && v.get("bound").is_none(), "an asked node shows no reading: {v}");
        let (got, want) = (pixel(v), front_pixel(at));
        assert!((got[0] - want[0]).abs() < 1.0e-3 && (got[1] - want[1]).abs() < 1.0e-3, "{name}: {got:?} against {want:?}");
    }
    // The twin is the left eye's mirror image across X = 0.
    let (l, r) = (asked(nodes, EYES[0]), asked(nodes, EYES[1]));
    assert!((l[0] + r[0]).abs() < 1.0e-9 && (l[1] - r[1]).abs() < 1.0e-9 && (l[2] - r[2]).abs() < 1.0e-9 && l[0] != 0.0, "{l:?} {r:?}");
    let numbers = list(&shown[0], "numbers");
    assert_eq!(numbers.len(), 2);
    // Its source range beside its value (FABRICA section 11, build item (a)): the kind, the ends,
    // the source, the points, the sum it sits on, and that the sum lies outside (reported).
    let sum = Json::obj([("name", Json::from("pair_test")), ("terms", Json::arr([Json::from("spacing_test"), Json::from("depth_test")])), ("value", Json::from(0.074)), ("unit", Json::from("m"))]);
    let range = Json::obj([("kind", Json::from("spread")), ("least", Json::from(0.05)), ("most", Json::from(0.07)), ("source", Json::from("R8-test")), ("points", Json::from(3usize)), ("sum", sum), ("outside", Json::Bool(true))]);
    assert_eq!(numbers[0], Json::obj([("name", Json::from("spacing_test")), ("value", Json::from(0.064)), ("unit", Json::from("m")), ("source", Json::obj([("kind", Json::from("corpus")), ("name", Json::from("interpupillary_breadth"))])), ("range", range)]));
    assert_eq!(numbers[1].get("source"), Some(&Json::obj([("kind", Json::from("filed")), ("id", Json::from("R8-test"))])));
    assert_eq!(numbers[1].get("range"), Some(&Json::obj([("kind", Json::from("not_sourced"))])));
    // A feature's points in plan order: the outer to the inner, the plan's length, no bound.
    let eye_links = list(&j, "links");
    assert_eq!(eye_links.len(), 2, "{j}");
    for l in eye_links {
        let (a, b) = (l.get("a").unwrap().as_u64().unwrap() as usize, l.get("b").unwrap().as_u64().unwrap() as usize);
        let (p, q) = (asked(nodes, &nodes.nodes[a].node.name), asked(nodes, &nodes.nodes[b].node.name));
        assert!(nodes.nodes[b].node.name.ends_with(".outer") && nodes.nodes[a].node.name.ends_with(".inner"));
        let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
        assert_eq!((l.get("kind"), l.get("asked"), l.get("bound")), (Some(&Json::from("feature")), Some(&Json::Bool(true)), Some(&Json::Null)));
        assert!((l.get("length").unwrap().as_f64().unwrap() - d).abs() < 1.0e-12);
    }
    // The digit hangs in order from the hand's tail: each joint linked to the one before it.
    let all = links(nodes, Fault::None);
    check_links(nodes, &all).unwrap();
    let from = |name: &str| all.iter().find(|l| l.kind == "feature" && l.b == index(nodes, name)).map(|l| nodes.nodes[l.a].node.name.as_str());
    assert_eq!(DIGIT.map(from), [Some("hand_l.tail"), Some("hand_l.d0.k0"), Some("hand_l.d0.k1")]);
    assert_eq!(EYES.map(from), [Some("head.head"), Some("head.head"), Some("head.eye_l.inner"), Some("head.eye_r.inner")]);
    // Filters on deep names: a bone, kinds, a prefix.
    let names = |args: &str| list(&answer(nodes, &ask(args), Fault::None), "nodes").iter().map(|v| v.get("name").unwrap().as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(r#"{"kinds": ["place"], "bone": "hand_l", "max_nodes": 256}"#).iter().filter(|x| x.contains(".d0.")).count(), 3);
    assert_eq!(names(r#"{"prefix": "hand_l.d0", "max_nodes": 256}"#), DIGIT);
    assert!(names(r#"{"kinds": ["joint"], "prefix": "head.eye", "max_nodes": 256}"#).is_empty());
    assert!(names(r#"{"bone": "head", "max_nodes": 256}"#).iter().filter(|x| x.starts_with("head.eye")).count() == 4);
}

/// The eyes and the head's own nodes drawn in the front view, painted and recorded.
fn eyes_drawn(fault: Fault) -> (Ask, Json, Drawing, Json) {
    let nodes = planned();
    let a = ask(&format!(r#"{{{FRONT}, "bone": "head", "max_nodes": 256, "max_links": 512}}"#));
    let j = answer(nodes, &a, Fault::None);
    let d = drawing(nodes, &a, fault);
    let view = a.view.unwrap();
    let mut p = Painter::new(view.camera.view_proj(view.width, view.height), view.width, view.height);
    let styled = paint_styled(&d, &mut p);
    let drawn = NodesDrawn { entity: "/man".into(), view: Some(view), drawing: d.clone(), hollow: styled.iter().filter(|s| s.2).map(|s| s.0).collect(), painted: styled.iter().map(|s| (s.0, s.1)).collect(), ..NodesDrawn::default() };
    (a, j, d, Json::parse(&drawn.to_json().to_string()).unwrap())
}

#[test]
fn a_node_asked_only_is_drawn_hollow_at_its_asked_point_and_recorded_so() {
    let nodes = planned();
    let (a, j, d, rec) = eyes_drawn(Fault::None);
    check_drawing(&j, &d).unwrap();
    for name in EYES {
        let i = index(nodes, name);
        let dot = d.dots.iter().find(|x| x.i == i).unwrap_or_else(|| panic!("{name} not drawn: {:?}", d.not_drawn));
        let want = front_pixel(asked(nodes, name));
        assert!(dot.hollow && (f64::from(dot.pixel[0]) - want[0]).abs() < 1.0e-2 && (f64::from(dot.pixel[1]) - want[1]).abs() < 1.0e-2, "{name}: {dot:?} against {want:?}");
        // Recorded hollow, at that pixel, read off the painted ring.
        let t = list(&rec, "pixels").iter().find(|t| t.as_array().unwrap()[0].as_u64() == Some(i as u64)).unwrap().as_array().unwrap();
        assert_eq!(t[3], Json::from("hollow"));
        assert!((t[1].as_f64().unwrap() - want[0]).abs() < 1.0e-2 && (t[2].as_f64().unwrap() - want[1]).abs() < 1.0e-2, "{t:?}");
        assert!(d.labels.iter().any(|(k, text, _)| *k == i && text.contains("(not got)")));
    }
    // Every placed node of the head solid, and the record holds against the answer.
    assert!(d.dots.iter().filter(|x| !x.hollow).all(|x| point_of(&nodes.nodes[x.i]).is_some()));
    let solid = list(&rec, "pixels").iter().filter(|t| t.as_array().unwrap()[3] == Json::from("solid")).count();
    assert_eq!(solid + 4, d.dots.len());
    let back = view_from(rec.get("view").unwrap()).unwrap();
    let mut j2 = answer(nodes, &Ask { view: Some(back), ..a.clone() }, Fault::None);
    let m = mark(&mut j2, &rec, nodes);
    assert!(m.differ.is_empty() && m.lines_differ.is_empty() && m.hollow == 4 && m.dots == d.dots.len(), "{m:?}");
    // Feature links drawn between the drawn dots (the eye's two points, each eye's first to the head).
    assert_eq!(d.lines.iter().filter(|l| l.kind == "feature").count(), 4);
    for v in list(&j2, "nodes").iter().filter(|v| v.get("drawn_as").is_some()) {
        assert_eq!((v.get("dot"), v.get("hidden")), (Some(&Json::from("hollow")), Some(&Json::from("drawn_through"))), "{v}");
    }
}

#[test]
fn a_hollow_dot_recorded_solid_or_drawn_at_its_parent_is_seen() {
    let nodes = planned();
    for fault in [Fault::HollowSolid, Fault::HollowAtParent] {
        let (a, j, d, rec) = eyes_drawn(fault);
        let back = view_from(rec.get("view").unwrap()).unwrap();
        let mut j2 = answer(nodes, &Ask { view: Some(back), ..a.clone() }, Fault::None);
        let m = mark(&mut j2, &rec, nodes);
        let eyes: Vec<usize> = EYES.map(|e| index(nodes, e)).to_vec();
        assert!(eyes.iter().all(|i| m.differ.contains(i)), "{fault:?}: {m:?}");
        if fault == Fault::HollowAtParent {
            assert!(check_drawing(&j, &d).expect_err("the seeded fault is seen").contains("drawn at"));
        } else {
            assert_eq!(m.hollow, 0);
        }
    }
}

#[test]
fn a_plans_nodes_hold_the_ceiling_and_a_plans_refusal_is_a_code() {
    let nodes = planned();
    let a = heaviest();
    let fitted = fit(nodes, &a, ANSWER_BYTES);
    assert!(held_bytes(nodes, &fitted) <= ANSWER_BYTES);
    // Cut from the end like any other: the plan's nodes come last, so a low ceiling drops them first.
    let small = fit(nodes, &a, 48 * 1024);
    let j = answer(nodes, &small, Fault::None);
    assert!(held_bytes(nodes, &small) <= 48 * 1024 && n(&j, &["cut", "nodes"]) > 0);
    let (people, _) = median_man();
    let bad = Plan { features: vec![planum::Feature { parent: "no.such".into(), ..test_plan().features[0].clone() }], ..test_plan() };
    let (code, _, fields) = person_nodes_planned(&ask("{}"), &ps(people, false), &bad).unwrap_err();
    let plan = Json::obj([("of", Json::from("eye_l")), ("parent", Json::from("no.such"))]);
    assert_eq!((code, fields), ("nodes_refused", vec![("reason", Json::from("plan")), ("plan_refused", Json::from("no_parent")), ("plan", plan)]));
}

/// Review 14: the person's face refused is a code with the refusal's fields, through the engine's
/// path (a person with no head bone) and for each of the face's refusals.
#[test]
fn a_refused_face_carries_its_fields() {
    use specula_model::homo::facies::Refused as F;
    let (people, _) = median_man();
    let mut headless = people[0].clone();
    headless.homo.bones.retain(|b| b.name != "head");
    let (code, words, fields) = person_nodes(&ask("{}"), &ps(&[headless], false)).unwrap_err();
    assert_eq!((code, fields), ("face_refused", vec![("reason", Json::from("no_head"))]), "{words}");
    let (s, n) = (|v: &str| Json::from(v), |v: f64| Json::from(v));
    let (_, words, fields) = face_refusal(&F::Menton { length: 0.12, lo: -0.1, hi: -0.09, h_lo: 1.01, h_hi: 1.0081, halvings: 0 });
    assert!(words.contains("menton") && words.contains("1.0081"), "{words}");
    assert_eq!(fields, vec![("reason", s("menton")), ("length", n(0.12)), ("lo", n(-0.1)), ("hi", n(-0.09)), ("h_lo", n(1.01)), ("h_hi", n(1.0081)), ("halvings", Json::from(0u32))]);
    assert_eq!(face_refusal(&F::Dimension { name: "ear_length" }).2, vec![("reason", s("dimension")), ("name", s("ear_length"))]);
    let range = F::Range { feature: "eye", number: "spacing", value: 0.2, least: 0.04, most: 0.11 };
    assert_eq!(face_refusal(&range).2, vec![("reason", s("range")), ("feature", s("eye")), ("number", s("spacing")), ("value", n(0.2)), ("least", n(0.04)), ("most", n(0.11))]);
    let relation = F::Relation { feature: "eye", relation: "height <= 2 radius", left: 0.03, right: 0.024 };
    assert_eq!(face_refusal(&relation).2, vec![("reason", s("relation")), ("feature", s("eye")), ("relation", s("height <= 2 radius")), ("left", n(0.03)), ("right", n(0.024))]);
    let sample = vinculum::RangeKind::Human { sample: "vasanthakumar-2013-south-indian-men-n100".into() };
    let source = F::Source { feature: "eye_l".into(), number: "tilt".into(), value: 13.0, least: -2.38, most: 12.48, kind: sample, source: "B10-x.section1_3".into() };
    assert!(face_refusal(&source).1.contains("outside its source range"), "{}", face_refusal(&source).1);
    assert_eq!(face_refusal(&source).2, vec![("reason", s("source_range")), ("feature", s("eye_l")), ("number", s("tilt")), ("value", n(13.0)), ("least", n(-2.38)), ("most", n(12.48)), ("kind", s("human")), ("source", s("B10-x.section1_3")), ("sample", s("vasanthakumar-2013-south-indian-men-n100"))]);
}

/// FABRICA build item 3, the view's side (review 12): a plan with no mirror and six digits, through
/// the same seam, is listed and drawn unchanged: every joint asked, hollow, in its place.
#[test]
fn a_plan_with_no_mirror_and_six_digits_is_listed_and_drawn() {
    let (people, man) = median_man();
    let digits = (0..6).map(|i| planum::Digit { name: format!("d{i}"), joints: vec![point("k0", 0.2, [0.005 * i as f64, 0.0]), point("k1", 0.2, [0.0, 0.0])] }).collect();
    let hand = planum::Chain { name: "hand".into(), parent: "hand_l.tail".into(), target: vinculum::Target::Own, digits, numbers: Vec::new(), numbers_only: true, twinned: false };
    let plan = Plan { symmetry: planum::Symmetry::None, features: Vec::new(), chains: vec![hand], orders: Vec::new() };
    let nodes = person_nodes_planned(&ask("{}"), &ps(people, false), &plan).unwrap_or_else(|e| panic!("{} {}", e.0, e.1)).1;
    assert_eq!(nodes.nodes.len(), man.nodes.len() + 12);
    let a = ask(&format!(r#"{{{FRONT}, "prefix": "hand_l.d", "max_nodes": 256, "max_links": 512}}"#));
    let j = answer(&nodes, &a, Fault::None);
    let shown = list(&j, "nodes");
    assert_eq!(shown.len(), 12, "{j}");
    assert!(shown.iter().all(|v| v.get("drawn_as") == Some(&Json::from("hollow"))), "{j}");
    let d = drawing(&nodes, &a, Fault::None);
    check_drawing(&j, &d).unwrap();
    assert_eq!(d.dots.iter().filter(|x| x.hollow).count(), 12);
}

/// A node asked only at exactly its parent's point (a feature's point at t = 0 with no offset on
/// the hand's tail) is drawn on its parent's dot: the answer says which node it covers.
#[test]
fn a_node_asked_only_on_its_parents_dot_says_it_coincides() {
    let (people, _) = median_man();
    let mut plan = test_plan();
    plan.features.push(planum::Feature { name: "knot".into(), parent: "hand_l.tail".into(), target: vinculum::Target::Own, points: vec![point("at", 0.0, [0.0, 0.0])], numbers: Vec::new(), numbers_only: true, twinned: false });
    let nodes = person_nodes_planned(&ask("{}"), &ps(people, false), &plan).unwrap_or_else(|e| panic!("{} {}", e.0, e.1)).1;
    let j = answer(&nodes, &ask(&format!(r#"{{{FRONT}, "bone": "hand_l", "max_nodes": 256}}"#)), Fault::None);
    let of = |name: &str| list(&j, "nodes").iter().find(|v| v.get("name") == Some(&Json::from(name))).cloned().unwrap_or_else(|| panic!("{name}: {j}"));
    assert_eq!(of("hand_l.knot.at").get("coincides_with"), Some(&Json::from(index(&nodes, "hand_l.tail"))));
    assert_eq!(of("hand_l.d0.k0").get("coincides_with"), None);
    assert_eq!(of("hand_l.tail").get("coincides_with"), None);
}

/// No tool description of this module has a run of three spaces (a line-end `\` lost).
#[test]
fn no_description_has_a_run_of_spaces() {
    for t in definitions() {
        assert!(!t.description.contains("   "), "{}: {}", t.name, t.description);
        let schema = t.input_schema.to_string();
        assert!(!schema.contains("   "), "{}: {schema}", t.name);
    }
}
