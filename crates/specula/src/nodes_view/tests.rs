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
    // The recipe omits `build`, so since Form Mend's leaner default human build (owner ruling
    // 2026-12-17: DEFAULT_HUMAN_BUILD = -1.2 SD) four station rays that are buried on the heavier
    // ANSUR II mean (`Body::typical`: 329 listed, 24 buried, 177 flagged) sit unburied and listed:
    // 333 listed, 20 buried, 177 flagged (333 + 20 == 329 + 24 == 353 total).
    assert_eq!((n(&j, &["counts", "listed"]), n(&j, &["counts", "buried"]), n(&j, &["counts", "flagged"])), (333, 20, 177), "{}", j.get("counts").unwrap());
    assert_eq!(n(&j, &["counts", "listed"]) as usize, nodes.nodes.len());
    assert_eq!(list(&j, "buried").len(), nodes.buried.len());
    // The ceiling: 256 shown, the rest counted, and by bone.
    assert_eq!(list(&j, "nodes").len(), MAX_NODES);
    assert_eq!(n(&j, &["cut", "nodes"]) as usize, 333 - MAX_NODES);
    let by: u64 = match j.get("cut").unwrap().get("nodes_by_bone").unwrap() {
        Json::Obj(pairs) => pairs.iter().map(|(_, v)| v.as_u64().unwrap()).sum(),
        other => panic!("{other}"),
    };
    assert_eq!(by as usize, 333 - MAX_NODES);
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
    let labels = d.spots.iter().filter(|s| s.rect().is_some()).count();
    if labels > MAX_LABELS {
        return Err(format!("{labels} labels"));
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
    // Groups: every dot in exactly one, each labelled from its first member's index.
    let mut members: Vec<usize> = d.groups.iter().flat_map(|g| g.members.iter().copied()).collect();
    members.sort_unstable();
    let mut dots: Vec<usize> = d.dots.iter().map(|x| x.i).collect();
    dots.sort_unstable();
    assert_eq!(members, dots);
    for g in &d.groups {
        let first = g.members[0].to_string();
        assert!(g.text.starts_with(&first) || g.text.contains(&format!(": {first}+")), "{g:?}");
    }
    let mut d = d;
    let view = a.view.unwrap();
    lay_out(&mut d, [view.width as f32, view.height as f32], &mut measure);
    assert_eq!(d.spots.len(), d.groups.len());
    let laid = d.spots.iter().filter(|s| s.rect().is_some()).count();
    assert!((1..=MAX_LABELS).contains(&laid), "{laid}");
    // What was cut is said: 329 listed past 256 shown.
    assert_eq!(d.cut_nodes, n(&j, &["cut", "nodes"]) as usize);
    assert!(d.cut_nodes > 0);
    let not_placed = list(&j, "nodes").iter().filter(|v| v.get("placed") == Some(&Json::Bool(false))).count();
    assert_eq!(d.not_drawn.iter().filter(|(_, w)| *w == "not_placed").count(), not_placed);
    // Painted: a rim and a dot per node, a label request per laid-out label.
    let mut p = Painter::new(view.camera.view_proj(view.width, view.height), view.width, view.height);
    let (styled, leaders, _) = paint_all(&d, &mut p);
    let painted: Vec<(usize, [f32; 2])> = styled.iter().map(|s| (s.0, s.1)).collect();
    assert_eq!(p.labels.len(), laid);
    assert!(p.quads.len() >= 2 * d.dots.len() + d.lines.len());
    assert_eq!(painted.len(), d.dots.len(), "every dot's quad read back");
    // The frame record's words for it give the answer back at the same pixels, every node marked.
    let mut drawn = NodesDrawn { entity: "/man".into(), view: Some(view), drawing: d.clone(), painted, leaders, ..NodesDrawn::default() };
    let reqs: Vec<(String, [f32; 4])> = p.labels.iter().take(10).map(|l| (l.text.clone(), l.at.unwrap())).collect();
    drawn.placed(reqs.iter().map(|(t, b)| (t.as_str(), *b)), true);
    let rec = Json::parse(&drawn.to_json().to_string()).unwrap();
    assert!(rec.to_string().len() < 32 * 1024, "{} bytes", rec.to_string().len());
    let back = view_from(rec.get("view").unwrap()).expect("the view reads back");
    let mut j2 = answer(nodes, &Ask { view: Some(back), ..a.clone() }, Fault::None);
    let m = mark(&mut j2, &rec, nodes);
    assert_eq!(m, Marked { dots: d.dots.len(), hollow: 0, differ: vec![], lines: d.lines.len(), lines_differ: vec![] });
    assert_eq!(n(&rec, &["labels", "placed"]), 10);
    // Read off the record: no placed box covers a dot or another box, and each away from its dot
    // has its leader.
    let f = label_facts(&rec);
    assert_eq!((f.boxes, f.cover_dots, f.overlap, f.leaders_missing), (10, 0, 0, 0), "{f:?}");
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
    NodesOverlay { entity: entity.into(), recipe: RECIPE.into(), params: vec![], seed: None, nodes: Some(nodes.clone()), modern: None, ask, fault }
}

fn paint_front(w: &crate::world::World, o: &NodesOverlay) -> (NodesDrawn, Painter) {
    let v = o.ask.view.unwrap();
    let mut p = Painter::new(v.camera.view_proj(v.width, v.height), v.width, v.height);
    let d = paint_on(w, o, v.camera, v.width, v.height, &mut p, &mut measure);
    (d, p)
}

/// A model source whose every model is built (`ready`), or still `building`.
struct Built(crate::world::ModelState);

impl crate::world::ModelSource for Built {
    fn resolve(&self, _: &crate::world::ModelSpec) -> Result<crate::world::ResolvedModel, crate::world::WorldError> {
        Ok(crate::world::ResolvedModel { handle: 1, state: self.0, bounds: Some((Vec3::ZERO, Vec3::ONE)) })
    }
}

/// A world whose models are built.
fn built_world() -> crate::world::World {
    let mut w = crate::world::World::default();
    w.set_model_source(Some(Arc::new(Built(crate::world::ModelState::Ready))));
    w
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
    let mut w = built_world();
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
    let mut w = built_world();
    spawn(&mut w, crate::world::ModelSpec::new(RECIPE), "moved", None, [0.3, 0.1, -0.4], 0.0, 1.0);
    let e = painted_where_worked_out(&w, "/moved", Fault::ModelIdentity, |p| [p[0] + 0.3, p[1] + 0.1, p[2] - 0.4]).expect_err("the seeded fault is seen");
    assert!(e.contains("worked-out pixel"), "{e}");
}

#[test]
fn the_engine_sides_refusals_are_each_by_name() {
    use crate::world::{AnimSpec, ModelSpec, Shape, SpawnSpec};
    let mut w = built_world();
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
    for c in ["entity_not_found", "not_a_model", "other_recipe", "other_seed", "other_params", "posed", "entity_not_built"] {
        assert!(DRAW_REFUSALS.contains(&c), "{c}");
    }
    // A model not built yet (still building, or with no model source to build it) is refused by
    // name, with its state and what to try, and nothing is painted over its empty view.
    let mut building = crate::world::World::default();
    building.set_model_source(Some(Arc::new(Built(crate::world::ModelState::Building))));
    spawn(&mut building, ModelSpec::new(RECIPE), "man", None, [0.0; 3], 0.0, 1.0);
    let mut unresolved = crate::world::World::default();
    spawn(&mut unresolved, ModelSpec::new(RECIPE), "man", None, [0.0; 3], 0.0, 1.0);
    for (w, state) in [(&building, "building"), (&unresolved, "unresolved")] {
        let (d, p) = paint_front(w, &overlay("/man", Fault::None));
        assert!(p.quads.is_empty() && d.painted.is_empty(), "nothing is painted when not built");
        let (code, _, f) = d.refused.clone().unwrap_or_else(|| panic!("{state}: drawn"));
        assert_eq!(code, "entity_not_built");
        assert_eq!(f, vec![("model_state", Json::from(state)), ("try", Json::from(NOT_BUILT_TRY))]);
        // The answer gives it back by name, with the entity, its state and what to try.
        let a = ask(&format!(r#"{{{FRONT}, "kinds": ["joint"], "picture": {{"entity": "/man"}}}}"#));
        let packet = Json::obj([("overlays", Json::obj([("nodes", d.to_json())]))]);
        let (code, _, f) = picture_answer(&median_man().1, &a, &median_man().0[0], &packet).expect_err("refused");
        assert_eq!(code, "entity_not_built");
        assert_eq!(f, vec![("entity", Json::from("/man")), ("model_state", Json::from(state)), ("try", Json::from(NOT_BUILT_TRY))]);
    }
    assert!(definitions()[0].description.contains("entity_not_built"));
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
    assert_eq!(ok.picture, Some(Picture { entity: "/man".into(), form: "clay".into(), labels: LabelWords::Short, auto_closeups: 0 }));
    let words = |w: &str| ask(&format!(r#"{{{FRONT}, "picture": {{"entity": "/man", "labels": "{w}"}}}}"#)).picture.unwrap().labels;
    assert_eq!([words("short"), words("full"), words("index")], [LabelWords::Short, LabelWords::Full, LabelWords::Index]);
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

/// What the fit holds an ask's answer to: its text and the picture's share for what it shows.
fn held_bytes(nodes: &Nodes, a: &Ask) -> usize {
    answer(nodes, a, Fault::None).to_string().len() + picture_share(nodes, a, &links(nodes, Fault::None))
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
    vinculum::SourceRange::Range(vinculum::Ranged { kind: vinculum::RangeKind::Spread { points: 3 }, least: 0.05, most: 0.07, source: "R8-test".into(), sample: test_sample(), sum: Some(sum) })
}

/// A design value's sample (FABRICA section 11, build item (b)): men only, n not given.
fn test_sample() -> vinculum::Sample {
    vinculum::Sample {
        study: "test-1988".into(),
        population: "test aviators".into(),
        sex: vinculum::Sexes::Men,
        size: vinculum::Size::BySex { men: vinculum::Count::NotGiven, women: vinculum::Count::Absent },
        age: vinculum::Age::NotGiven,
        statistic: vinculum::Statistic::DesignValue,
        licence: vinculum::Licence::PublicDomain,
    }
}

/// The sample's answer: every field, n by sex with the count not given as null.
fn test_sample_json() -> Json {
    Json::obj([("study", Json::from("test-1988")), ("population", Json::from("test aviators")), ("rows", Json::from("men")), ("n", Json::obj([("men", Json::Null), ("women", Json::from(0usize))])), ("age", Json::Null), ("statistic", Json::from("design_value")), ("licence", Json::from("public_domain"))])
}

/// An eye's point: its filed number with its sample, and a record compared against (a
/// non-commercial study, as a comparison only).
fn sampled(p: planum::Point) -> planum::Point {
    let gao = vinculum::Sample { study: "gao-2025".into(), population: "Caucasian".into(), size: vinculum::Size::BySex { men: vinculum::Count::Of(42), women: vinculum::Count::Of(59) }, age: vinculum::Age::Years { least: 18, most: 30 }, statistic: vinculum::Statistic::MeasuredMean, licence: vinculum::Licence::NonCommercial, ..test_sample() };
    let compared = vinculum::Compared { source: "R8-test".into(), sample: gao, reads: 0.0105, unit: specula_core::numerus::Unit::M, note: String::new() };
    let numbers = p.numbers.into_iter().map(|n| n.with_sample(test_sample()).with_compared(compared.clone())).collect();
    planum::Point { numbers, ..p }
}

/// A test plan on the median man (the human plan's mirror): two eyes twinned by it on the head,
/// and one digit chain of three joints on the left hand, all in numbers only.
fn test_plan() -> Plan {
    let eye = planum::Feature { name: "eye_l".into(), parent: "head.head".into(), target: vinculum::Target::Own, points: vec![sampled(point("inner", 0.5, [0.015, 0.08])), sampled(point("outer", 0.5, [0.045, 0.07]))], numbers: vec![number("spacing_test", 0.064, Source::Corpus("interpupillary_breadth".into())).with_range(test_range())], numbers_only: true, twinned: true };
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
    let range = Json::obj([("kind", Json::from("spread")), ("least", Json::from(0.05)), ("most", Json::from(0.07)), ("source", Json::from("R8-test")), ("points", Json::from(3usize)), ("of", test_sample_json()), ("sum", sum), ("outside", Json::Bool(true))]);
    assert_eq!(numbers[0], Json::obj([("name", Json::from("spacing_test")), ("value", Json::from(0.064)), ("unit", Json::from("m")), ("source", Json::obj([("kind", Json::from("corpus")), ("name", Json::from("interpupillary_breadth"))])), ("range", range)]));
    assert_eq!(numbers[1].get("source"), Some(&Json::obj([("kind", Json::from("filed")), ("id", Json::from("R8-test"))])));
    assert_eq!(numbers[1].get("range"), Some(&Json::obj([("kind", Json::from("not_sourced"))])));
    // Its sample and its record compared against (build item (b)).
    assert_eq!(numbers[1].get("sample"), Some(&test_sample_json()));
    let gao = list(&numbers[1], "compared");
    assert_eq!(gao.len(), 1, "{}", numbers[1]);
    assert_eq!((gao[0].get("reads"), gao[0].get("sample").and_then(|s| s.get("licence")), gao[0].get("sample").and_then(|s| s.get("n"))), (Some(&Json::from(0.0105)), Some(&Json::from("non_commercial")), Some(&Json::obj([("men", Json::from(42usize)), ("women", Json::from(59usize))]))));
    assert!(numbers[0].get("sample").is_none() && numbers[0].get("compared").is_none(), "{}", numbers[0]);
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
        // Labelled as any node is (the ring says "not got"), by its group.
        let g = d.groups.iter().find(|g| g.members.contains(&i)).unwrap();
        assert!(g.text.starts_with(&i.to_string()) && !g.text.contains("(not got)"), "{g:?}");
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

/// FABRICA section 11, "Women": the test plan's men's samples given to a woman are refused by
/// name unless each says so; labelled, the plan builds, every number lists its extension (whose
/// rows, the rule), and the heaviest answer holds its ceiling as before; the node type's refusals
/// of the rows are codes.
#[test]
fn a_womans_plan_lists_an_extension_and_refuses_one_left_out() {
    let (people, _) = median_man();
    let hers = Plan { rows: Some(vinculum::Sexes::Women), ..test_plan() };
    let (code, words, fields) = person_nodes_planned(&ask("{}"), &ps(people, false), &hers).unwrap_err();
    assert_eq!((code, fields.first()), ("nodes_refused", Some(&("reason", Json::from("plan")))), "{words}");
    assert!(words.contains("men rows given to a person of the women rows"), "{words}");
    let rule = "the man's ratio, her dimension: the engine's own extension";
    let label = |n: Number| n.with_extension(vinculum::Extension { rows: vinculum::Sexes::Men, rule: rule.into() });
    let mut labelled = hers.clone();
    for f in &mut labelled.features {
        f.numbers = f.numbers.drain(..).map(label).collect();
        for p in &mut f.points {
            p.numbers = p.numbers.drain(..).map(label).collect();
        }
    }
    let nodes = person_nodes_planned(&ask("{}"), &ps(people, false), &labelled).unwrap_or_else(|e| panic!("{} {}", e.0, e.1)).1;
    let j = answer(&nodes, &ask(&format!(r#"{{{FRONT}, "response_format": "detailed", "prefix": "head.eye_l"}}"#)), Fault::None);
    let numbers = list(&list(&j, "nodes")[0], "numbers");
    let extension = Json::obj([("rows", Json::from("men")), ("rule", Json::from(rule))]);
    assert!(numbers.len() == 2 && numbers.iter().all(|x| x.get("extension") == Some(&extension)), "{numbers:?}");
    let fitted = fit(&nodes, &heaviest(), ANSWER_BYTES);
    assert!(held_bytes(&nodes, &fitted) <= ANSWER_BYTES);
    let s = |v: &str| Json::from(v);
    assert_eq!(bad_json(&vinculum::Bad::Extension { index: 2 }), Json::obj([("bad", s("extension")), ("index", Json::from(2usize))]));
    assert_eq!(bad_json(&vinculum::Bad::OtherRows { index: 1, rows: vinculum::Sexes::Men, person: vinculum::Sexes::Women }), Json::obj([("bad", s("other_rows")), ("index", Json::from(1usize)), ("rows", s("men")), ("person", s("women"))]));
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

/// Review 19: the person's fingers refused is a code with the refusal's fields, through the
/// engine's path (a person with no left hand bone) and for each of the fingers' refusals.
#[test]
fn a_refused_hand_carries_its_fields() {
    use specula_model::homo::manus::Refused as H;
    let (people, _) = median_man();
    let mut handless = people[0].clone();
    handless.homo.bones.retain(|b| b.name != "hand_l");
    let (code, words, fields) = person_nodes(&ask("{}"), &ps(&[handless], false)).unwrap_err();
    assert_eq!((code, fields), ("hand_refused", vec![("reason", Json::from("no_hand")), ("bone", Json::from("hand_l"))]), "{words}");
    assert!(words.contains("fingers") && words.contains("hand_l"), "{words}");
    let s = |v: &str| Json::from(v);
    assert_eq!(hand_refusal(&H::Dimension { name: "hand_breadth" }).2, vec![("reason", s("dimension")), ("name", s("hand_breadth"))]);
    let relation = H::Relation { digit: "little", relation: "tip beyond the knuckle, the knuckle beyond the wrist", left: -0.08, right: 0.14 };
    let (code, words, fields) = hand_refusal(&relation);
    assert_eq!(code, "hand_refused");
    assert!(words.contains("little") && words.contains("-0.08"), "{words}");
    assert_eq!(fields, vec![("reason", s("relation")), ("digit", s("little")), ("relation", s("tip beyond the knuckle, the knuckle beyond the wrist")), ("left", Json::from(-0.08)), ("right", Json::from(0.14))]);
}

/// Build item 24: the person's toes refused is a code of its own with the refusal's fields,
/// through the engine's path (a person with no left foot bone) and for each of the toes' refusals.
#[test]
fn a_refused_foot_carries_its_fields() {
    use specula_model::homo::pes::Refused as P;
    let (people, _) = median_man();
    let mut footless = people[0].clone();
    footless.homo.bones.retain(|b| b.name != "foot_l");
    let (code, words, fields) = person_nodes(&ask("{}"), &ps(&[footless], false)).unwrap_err();
    assert_eq!((code, fields), ("foot_refused", vec![("reason", Json::from("no_foot")), ("bone", Json::from("foot_l"))]), "{words}");
    assert!(words.contains("toes") && words.contains("foot_l"), "{words}");
    let s = |v: &str| Json::from(v);
    assert_eq!(foot_refusal(&P::Dimension { name: "foot_length" }).2, vec![("reason", s("dimension")), ("name", s("foot_length"))]);
    let relation = P::Relation { digit: "toe_5", relation: "each tip ahead of its base", left: -0.007, right: 0.0 };
    let (code, words, fields) = foot_refusal(&relation);
    assert_eq!(code, "foot_refused");
    assert!(words.contains("toe_5") && words.contains("-0.007"), "{words}");
    assert_eq!(fields, vec![("reason", s("relation")), ("digit", s("toe_5")), ("relation", s("each tip ahead of its base")), ("left", Json::from(-0.007)), ("right", Json::from(0.0))]);
}

/// Review 19, finding 2, after the thumb was placed and the thickness derived (FABRICA section 12,
/// "The fingers' thickness, derived"): a person's answer lists, on each hand, the chain's
/// `breadth_scale` (on the thumb's `cmc`) no longer owed, a joint's `depth` and `girth` unresolved
/// until request 6, the thumb's own mark gone from the index MCP's `across`, and the finger's turn
/// unresolved, within the default ceilings.
#[test]
fn a_persons_answer_lists_the_hands_owed_items() {
    let (people, _) = median_man();
    let nodes = person_nodes(&ask("{}"), &ps(people, false)).unwrap_or_else(|e| panic!("{} {}", e.0, e.1)).1;
    for hand in ["hand_l", "hand_r"] {
        let shown_at = |node: &str| {
            let j = answer(&nodes, &ask(&format!(r#"{{"response_format": "detailed", "prefix": "{hand}.{node}"}}"#)), Fault::None);
            let shown = list(&j, "nodes");
            assert_eq!(shown.len(), 1, "{j}");
            list(&shown[0], "numbers").to_vec()
        };
        let range = |numbers: &[Json], name: &str| numbers.iter().find(|v| v.get("name") == Some(&Json::from(name))).and_then(|v| v.get("range")).cloned().unwrap_or_else(|| panic!("{hand}: no number {name}"));
        let owed = |item: &str| Json::obj([("kind", Json::from("owed")), ("item", Json::from(item))]);
        let (index, thumb, pip) = (shown_at("index.mcp"), shown_at("thumb.cmc"), shown_at("middle.pip"));
        assert_ne!(range(&index, "across"), owed("fabrica.6.thumb"), "{hand}");
        assert_eq!(range(&thumb, "breadth_scale"), Json::obj([("kind", Json::from("not_sourced"))]), "{hand}");
        for name in ["depth", "girth"] {
            assert_eq!(range(&pip, name), Json::obj([("kind", Json::from("unresolved")), ("item", Json::from("fabrica.12.request6"))]), "{hand} {name}");
        }
        assert_eq!(range(&index, "turn"), Json::obj([("kind", Json::from("unresolved")), ("item", Json::from("fabrica.12.pose"))]), "{hand}");
    }
}

/// FABRICA build item 3, the view's side (review 12): a plan with no mirror and six digits, through
/// the same seam, is listed and drawn unchanged: every joint asked, hollow, in its place.
#[test]
fn a_plan_with_no_mirror_and_six_digits_is_listed_and_drawn() {
    let (people, man) = median_man();
    let digits = (0..6).map(|i| planum::Digit { name: format!("d{i}"), joints: vec![point("k0", 0.2, [0.005 * i as f64, 0.0]), point("k1", 0.2, [0.0, 0.0])] }).collect();
    let hand = planum::Chain { name: "hand".into(), parent: "hand_l.tail".into(), target: vinculum::Target::Own, digits, numbers: Vec::new(), numbers_only: true, twinned: false };
    let plan = Plan { symmetry: planum::Symmetry::None, features: Vec::new(), chains: vec![hand], orders: Vec::new(), rows: None };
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
    assert_eq!(of("hand_l.knot.at").get("coincides_with"), Some(&Json::arr([Json::from(index(&nodes, "hand_l.tail"))])));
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

/// A label text's size as a fixed estimate (7 px a character, 15 px high): the tests' text pass.
fn measure(t: &str) -> [f32; 2] {
    [t.chars().count() as f32 * 7.0, 15.0]
}

/// The head's 67 nodes in the front view of 2026-12-07 (`C:/lv/pics/3/resp/face_front.json`: the
/// 65 with a pixel, as `(i, x, y, name)`; nodes from 329 on are drawn hollow), a 900 by 900 picture.
const FACE_FRONT: [(usize, f32, f32, &str); 65] = [
    (54, 450.0, 452.8324, "head.head"), (55, 450.0, 124.965195, "head.tail"), (56, 605.055, 452.8324, "head.under_the_skull@0"),
    (57, 450.0, 452.8324, "head.under_the_skull@1"), (58, 294.945, 452.8324, "head.under_the_skull@2"), (59, 450.0, 452.8324, "head.under_the_skull@3"),
    (60, 642.9125, 370.8658, "head.head@0"), (62, 257.08752, 370.8658, "head.head@2"), (64, 641.9475, 317.87823, "head.crown@0"),
    (65, 450.0, 317.87823, "head.crown@1"), (66, 258.0525, 317.87823, "head.crown@2"), (67, 450.0, 317.87823, "head.crown@3"),
    (68, 450.0, 452.8324, "head.face"), (329, 450.0, 370.8658, "head.face.glabella"), (330, 450.0, 409.40552, "head.face.sellion"),
    (331, 450.0, 539.40594, "head.face.subnasale"), (332, 450.0, 712.32306, "head.face.menton"), (333, 628.2781, 452.8324, "head.face.zygion_l"),
    (334, 271.72195, 452.8324, "head.face.zygion_r"), (335, 636.7318, 452.8324, "head.face.tragion_l"), (336, 263.2682, 452.8324, "head.face.tragion_r"),
    (337, 530.0194, 409.40552, "head.eye_l.pupil"), (338, 369.9806, 409.40552, "head.eye_r.pupil"), (339, 494.40637, 411.8959, "head.eye_l.inner"),
    (340, 405.59363, 411.8959, "head.eye_r.inner"), (341, 565.63245, 406.91513, "head.eye_l.outer"), (342, 334.36755, 406.91513, "head.eye_r.outer"),
    (343, 530.0194, 396.9107, "head.eye_l.upper"), (344, 369.9806, 396.9107, "head.eye_r.upper"), (345, 530.0194, 421.90033, "head.eye_l.lower"),
    (346, 369.9806, 421.90033, "head.eye_r.lower"), (347, 450.0, 409.40552, "head.nose.root"), (348, 450.0, 519.90607, "head.nose.tip"),
    (349, 450.0, 539.40594, "head.nose.base"), (350, 495.4702, 539.40594, "head.nose.ala_l"), (351, 404.5298, 539.40594, "head.nose.ala_r"),
    (352, 450.0, 592.7686, "head.mouth.stomion"), (353, 513.4844, 592.7686, "head.mouth.corner_l"), (354, 386.51563, 592.7686, "head.mouth.corner_r"),
    (355, 450.0, 573.6687, "head.mouth.upper_mid"), (356, 450.0, 615.24384, "head.mouth.lower_mid"), (357, 450.0, 639.03436, "head.mouth.sublabiale"),
    (358, 636.7318, 375.29898, "head.ear_l.top"), (359, 263.2682, 375.29898, "head.ear_r.top"), (360, 636.7318, 530.36584, "head.ear_l.bottom"),
    (361, 263.2682, 530.36584, "head.ear_r.bottom"), (362, 636.7318, 452.8324, "head.ear_l.front"), (363, 263.2682, 452.8324, "head.ear_r.front"),
    (364, 636.7318, 452.8324, "head.ear_l.back"), (365, 263.2682, 452.8324, "head.ear_r.back"), (366, 694.6673, 452.8324, "head.ear_l.rim"),
    (367, 205.3327, 452.8324, "head.ear_r.rim"), (368, 599.5796, 640.0459, "head.jaw.gonion_l"), (369, 300.42038, 640.0459, "head.jaw.gonion_r"),
    (370, 472.8994, 346.90533, "head.brow_l.inner"), (371, 427.10056, 346.90533, "head.brow_r.inner"), (372, 530.0194, 346.90533, "head.brow_l.peak"),
    (373, 369.9806, 346.90533, "head.brow_r.peak"), (374, 587.1394, 346.90533, "head.brow_l.outer"), (375, 312.8606, 346.90533, "head.brow_r.outer"),
    (376, 565.7194, 471.9057, "head.cheek_l.apex"), (377, 334.28058, 471.9057, "head.cheek_r.apex"), (378, 450.0, 687.3231, "head.chin.pogonion"),
    (379, 494.8739, 687.3231, "head.chin.side_l"), (380, 405.1261, 687.3231, "head.chin.side_r"),
];

/// A crowded drawing laid out, painted and put through the text pass as a frame does, and its
/// frame record: `(drawing, record)`.
fn laid_out(dots: &[(usize, f32, f32, String, bool)], size: [f32; 2], words: LabelWords) -> (Drawing, Json) {
    let mut d = Drawing { dots: dots.iter().map(|&(i, x, y, _, hollow)| Dot { i, pixel: [x, y], kind: Kind::Landmark, hollow }).collect(), ..Drawing::default() };
    let name = |i: usize| dots.iter().find(|t| t.0 == i).map(|t| t.3.clone()).unwrap_or_default();
    d.groups = group(&d.dots, &name, words);
    lay_out(&mut d, size, &mut measure);
    let mut p = Painter::new(Mat4::IDENTITY, size[0] as u32, size[1] as u32);
    let (styled, leaders, marks) = paint_all(&d, &mut p);
    let (placed, _) = crate::sight_overlay::place_labels(std::mem::take(&mut p.labels), size, MAX_LABELS, &mut measure);
    let mut drawn = NodesDrawn {
        entity: "/man".into(),
        drawing: d.clone(),
        hollow: styled.iter().filter(|s| s.2).map(|s| s.0).collect(),
        painted: styled.iter().map(|s| (s.0, s.1)).collect(),
        leaders,
        marks,
        ..NodesDrawn::default()
    };
    drawn.placed(placed.iter().map(|l| (l.text.as_str(), l.rect)), true);
    (d, Json::parse(&drawn.to_json().to_string()).unwrap())
}

/// What a laid-out drawing must hold: no label box covers a dot's disc, no two boxes share area,
/// every box away from its dot has a leader, every group one label at most, the work in its
/// bound; and the record, read as painted, says the same.
fn check_layout(d: &Drawing, rec: &Json, size: [f32; 2]) {
    let discs: Vec<layout::Disc> = d.dots.iter().map(|x| layout::Disc { at: x.pixel, r: disc_radius(x.hollow) }).collect();
    let boxes: Vec<(usize, [f32; 4])> = d.spots.iter().enumerate().filter_map(|(k, s)| Some((k, s.rect()?))).collect();
    assert_eq!(d.spots.len(), d.groups.len(), "one spot per group: one label per group at most");
    for &(k, b) in &boxes {
        assert!(b[0] >= 0.0 && b[1] >= 0.0 && b[0] + b[2] <= size[0] && b[1] + b[3] <= size[1], "{b:?} outside");
        for disc in &discs {
            assert!(!layout::covers(b, *disc), "group {:?}'s label {b:?} covers the dot at {:?}", d.groups[k].members, disc.at);
        }
        for &(o, c) in &boxes {
            assert!(o == k || !layout::boxes_overlap(b, c), "labels {b:?} and {c:?} overlap");
        }
    }
    assert!(boxes.len() <= MAX_LABELS);
    assert!(d.tried <= d.groups.len() * 2 * layout::CANDIDATES, "{} tried", d.tried);
    // A dot is in one group; nodes at one pixel are in the same one.
    for a in &d.dots {
        assert_eq!(d.groups.iter().filter(|g| g.members.contains(&a.i)).count(), 1);
        for b in &d.dots {
            let (dx, dy) = (a.pixel[0] - b.pixel[0], a.pixel[1] - b.pixel[1]);
            if dx * dx + dy * dy <= 0.25 {
                assert!(d.groups.iter().any(|g| g.members.contains(&a.i) && g.members.contains(&b.i)), "{} and {} at one place, apart", a.i, b.i);
            }
        }
    }
    let f = label_facts(rec);
    assert_eq!((f.boxes, f.cover_dots, f.overlap, f.leaders_missing), (boxes.len(), 0, 0, 0), "{f:?}");
    let away = boxes.iter().filter(|&&(k, b)| !layout::touches(b, layout::Disc { at: d.groups[k].at, r: d.groups[k].r })).count();
    assert_eq!(f.leaders, away, "a leader for every label away from its dot, and none else");
    // The leaders: over no other dot, under no other box, across no other leader.
    let disc = |k: usize| layout::Disc { at: d.groups[k].at, r: d.groups[k].r };
    let segs: Vec<(usize, layout::Seg)> = boxes.iter().filter_map(|&(k, b)| Some((k, layout::leader_of(b, disc(k))?))).collect();
    for &(k, s) in &segs {
        for o in &discs {
            assert!(!layout::leader_over_disc(s, disc(k), *o), "group {:?}'s leader {s:?} over the dot at {:?}", d.groups[k].members, o.at);
        }
        for &(o, b) in &boxes {
            assert!(o == k || !layout::seg_in_box(s, b), "group {:?}'s leader {s:?} under the box {b:?}", d.groups[k].members);
        }
        for &(o, t) in &segs {
            assert!(o == k || !layout::segs_cross(s, t), "leaders {s:?} and {t:?} cross");
        }
    }
    // Every two boxes at least the gap apart; an index box within the first two rings.
    for (n, &(_, a)) in boxes.iter().enumerate() {
        for &(_, b) in &boxes[n + 1..] {
            assert!(layout::box_gap(a, b) >= layout::BOX_GAP - 1e-3, "boxes {a:?} and {b:?} {} px apart", layout::box_gap(a, b));
        }
    }
    for (k, s) in d.spots.iter().enumerate() {
        if let layout::Spot::Index(b) = s {
            let reach = d.groups[k].r + layout::GAP + layout::STEP * (layout::INDEX_RINGS - 1) as f32 + 1e-3;
            assert!(layout::dist2_to_box(d.groups[k].at, *b) <= reach * reach, "group {:?}'s index {b:?} far from its dot", d.groups[k].members);
        }
    }
    // Read off the record: the same, and every node with no room marked.
    let no_room: usize = d.spots.iter().zip(&d.groups).filter(|(s, _)| matches!(s, layout::Spot::None("no_room" | "max_labels"))).map(|(_, g)| g.members.len()).sum();
    // (A mark on a dot or under a label box is not seen: its nodes count as unmarked.)
    assert_eq!((f.leaders_through_dots, f.leaders_under_boxes, f.leaders_crossing, f.unmarked + f.marked), (0, 0, 0, no_room), "{f:?}");
    assert!(f.min_gap.is_none_or(|g| g >= layout::BOX_GAP - 1e-3), "{f:?}");
}

#[test]
fn the_heads_labels_cover_no_dot_and_no_label() {
    let dots: Vec<(usize, f32, f32, String, bool)> = FACE_FRONT.iter().map(|&(i, x, y, n)| (i, x, y, n.to_owned(), i >= 329)).collect();
    let size = [900.0, 900.0];
    // In every label mode: the layout holds, and the same call gives the same layout.
    for words in [LabelWords::Short, LabelWords::Full, LabelWords::Index] {
        let (d, rec) = laid_out(&dots, size, words);
        check_layout(&d, &rec, size);
        let (d2, rec2) = laid_out(&dots, size, words);
        assert_eq!((&d.spots, d.tried, rec.to_string()), (&d2.spots, d2.tried, rec2.to_string()), "{words:?}");
    }
    let (d, rec) = laid_out(&dots, size, LabelWords::Short);
    // Short words: the index and the name's last segment.
    let menton = d.groups.iter().find(|g| g.members == [332]).unwrap();
    assert_eq!(menton.text, "332 menton");
    // A sided feature's nodes keep their side; a name that carries its side keeps it as it is.
    let text = |i: usize| d.groups.iter().find(|g| g.members == [i]).map(|g| g.text.clone()).unwrap();
    assert_eq!([text(370), text(371), text(343), text(353), text(368), text(377)], ["370 L inner", "371 R inner", "343 L upper", "353 corner_l", "368 gonion_l", "377 R apex"]);
    assert_eq!([short_name("head.eye_l.upper"), short_name("head.ear_r.rim"), short_name("head.nose.tip"), short_name("head.chin.side_r"), short_name("tail")], ["L upper", "R rim", "tip", "side_r", "tail"]);
    // The nearest sided segment, past unsided ones and an `@N`; any `_l` segment reads as a side.
    let more = ["head.eye_l.lid.edge", "head.ear_l@1.rim", "head.under_the_skull@0", "tail_l", "body.tail_l.tip", "head.eye_r@12.lid.edge"];
    assert_eq!(more.map(short_name), ["L edge", "L rim", "under_the_skull@0", "tail_l", "L tip", "R edge"]);
    // The features first: the eyes' and brows' nodes labelled in full.
    let named: Vec<usize> = d.groups.iter().zip(&d.spots).filter(|(g, s)| g.members.len() == 1 && matches!(g.members[0], 337..=346 | 370..=375) && matches!(s, layout::Spot::Label(_))).map(|(g, _)| g.members[0]).collect();
    let discs: Vec<layout::Disc> = d.dots.iter().map(|x| layout::Disc { at: x.pixel, r: disc_radius(x.hollow) }).collect();
    let before = layout::place(&wants_of(&d), &discs, size, MAX_LABELS).spots;
    let named_before: Vec<usize> = d.groups.iter().zip(&before).filter(|(g, s)| g.members.len() == 1 && matches!(g.members[0], 337..=346 | 370..=375) && matches!(s, layout::Spot::Label(_))).map(|(g, _)| g.members[0]).collect();
    assert_eq!((named, named_before), (vec![337, 338, 340, 341, 345, 370, 371, 374, 375], vec![338, 341, 371, 372, 374]), "eye and brow nodes labelled, in the layout's order and in the answer's");
    // The nodes at one pixel: one label of their indices (the head's joint, its skull's ring and
    // the face's place; each ear's front, back and tragion).
    let together: Vec<&Group> = d.groups.iter().filter(|g| g.members.len() > 1).collect();
    assert!(together.iter().any(|g| g.text == "54+57+59+68"), "{together:?}");
    assert!(together.iter().any(|g| g.members == [335, 362, 364] && g.text == "335+362+364"), "{together:?}");
    let count = |what: &dyn Fn(&layout::Spot) -> bool| d.spots.iter().filter(|s| what(s)).count();
    let (label, index, none) = (count(&|s| matches!(s, layout::Spot::Label(_))), count(&|s| matches!(s, layout::Spot::Index(_))), count(&|s| matches!(s, layout::Spot::None(_))));
    // (Before leaders were kept clear of dots, boxes and each other: 54 labelled, 1 index only,
    // 0 unlabelled, 684 tried; in the answer's order, before the features went first: 45, 5, 5,
    // 7 marked, 932 tried. 13 nodes have a mark painted; 7 of those marks can be seen (5 before a
    // mark passed over a diagonal under a label box while another was free): the rest lie on a dot
    // or under a label box.)
    let marked = label_facts(&rec).marked;
    assert_eq!((d.groups.len(), together.len(), label, index, none, marked, d.tried), (55, 6, 41, 6, 8, 7, 1126), "groups, together, labelled, index only, none, marked nodes, tried");
}

#[test]
fn a_crowded_two_column_layout_holds_and_says_what_it_could_not_label() {
    // 120 nodes in two columns 10 px apart, 8 px down each: far more than fit beside them.
    let dots: Vec<(usize, f32, f32, String, bool)> = (0..120).map(|k| (k, if k % 2 == 0 { 200.0 } else { 210.0 }, 20.0 + (k / 2) as f32 * 8.0, format!("body.part_{k}"), k % 3 == 0)).collect();
    let size = [400.0, 600.0];
    for words in [LabelWords::Short, LabelWords::Full, LabelWords::Index] {
        let (d, rec) = laid_out(&dots, size, words);
        check_layout(&d, &rec, size);
        let (d2, rec2) = laid_out(&dots, size, words);
        assert_eq!((&d.spots, d.tried, rec.to_string()), (&d2.spots, d2.tried, rec2.to_string()), "{words:?}: the same layout again");
        let why = |w: &str| list(rec.get("labels").unwrap(), "unlabelled").iter().filter(|t| t.as_array().unwrap()[1] == Json::from(w)).count();
        let unlabelled = d.spots.iter().filter(|s| !matches!(s, layout::Spot::Label(_))).count();
        assert!(unlabelled > 0, "{words:?}: the columns cannot all be labelled");
        assert_eq!(why("no_room") + why("max_labels") + why("not_placed"), unlabelled, "{words:?}: every unlabelled node says why");
        assert_eq!(why("not_placed"), 0, "{words:?}: the text pass placed every laid-out box");
    }
}

// ---- Review 15's fixes: the layout's grid, every dot's disc, grouping, the record's facts ----

/// The layout with no grid: every box tried against every disc, every placed box (grown by the
/// gap) and every placed leader, and its leader against every disc, box and leader; the
/// reference the grid's layout is held to box for box; `(spots, tried, tests)`.
fn place_all_pairs(wants: &[layout::Want], obstacles: &[layout::Disc], picture: [f32; 2], max: usize) -> (Vec<layout::Spot>, usize, usize) {
    let mut placed: Vec<[f32; 4]> = Vec::new();
    let mut segs: Vec<layout::Seg> = Vec::new();
    let mut spots = Vec::new();
    let (mut tried, mut tests) = (0usize, 0usize);
    for w in wants {
        if placed.len() >= max {
            spots.push(layout::Spot::None("max_labels"));
            continue;
        }
        let mut free = |size: [f32; 2], rings: usize| -> Option<([f32; 4], Option<layout::Seg>)> {
            if !(size[0] > 0.0 && size[1] > 0.0) {
                return None;
            }
            (0..rings * layout::PER_RING).map(|k| layout::candidate(w.disc, size, k)).find_map(|b| {
                tried += 1;
                let g = layout::grown(b);
                let mut count = |t: bool| {
                    tests += 1;
                    t
                };
                let clear = b[0] >= 0.0
                    && b[1] >= 0.0
                    && b[0] + b[2] <= picture[0]
                    && b[1] + b[3] <= picture[1]
                    && !obstacles.iter().any(|d| count(layout::covers(b, *d)))
                    && !placed.iter().any(|p| count(layout::boxes_overlap(*p, g)))
                    && !segs.iter().any(|s| count(layout::seg_in_box(*s, b)));
                if !clear {
                    return None;
                }
                let lead = layout::leader_of(b, w.disc);
                if let Some(s) = lead {
                    if obstacles.iter().any(|d| count(layout::leader_over_disc(s, w.disc, *d))) || placed.iter().any(|p| count(layout::seg_in_box(s, *p))) || segs.iter().any(|t| count(layout::segs_cross(s, *t))) {
                        return None;
                    }
                }
                Some((b, lead))
            })
        };
        let (spot, lead) = match free(w.size, layout::RINGS) {
            Some((b, l)) => (layout::Spot::Label(b), l),
            None => match free(w.index_size, layout::INDEX_RINGS) {
                Some((b, l)) => (layout::Spot::Index(b), l),
                None => (layout::Spot::None("no_room"), None),
            },
        };
        if let Some(b) = spot.rect() {
            placed.push(b);
        }
        segs.extend(lead);
        spots.push(spot);
    }
    (spots, tried, tests)
}

/// The grouping as it was before (within [`DOT_RADIUS`] of a group's first member, in the dots'
/// order): the members of each group.
fn group_by_first(dots: &[Dot]) -> Vec<Vec<usize>> {
    let mut groups: Vec<([f32; 2], Vec<usize>)> = Vec::new();
    for d in dots {
        let near = |g: &[f32; 2]| {
            let (dx, dy) = (d.pixel[0] - g[0], d.pixel[1] - g[1]);
            dx * dx + dy * dy <= DOT_RADIUS * DOT_RADIUS
        };
        match groups.iter_mut().find(|g| near(&g.0)) {
            Some(g) => g.1.push(d.i),
            None => groups.push((d.pixel, vec![d.i])),
        }
    }
    groups.into_iter().map(|g| g.1).collect()
}

/// A drawing's wants, as [`lay_out`] makes them with the tests' text pass.
fn wants_of(d: &Drawing) -> Vec<layout::Want> {
    let pad = crate::sight_overlay::PAD;
    let boxed = |t: &str| {
        let m = measure(t);
        [m[0] + pad[0] * 2.0, m[1] + pad[1] * 2.0]
    };
    d.groups
        .iter()
        .map(|g| layout::Want { disc: layout::Disc { at: g.at, r: g.r }, size: boxed(&g.text), index_size: if g.index_text == g.text { [0.0, 0.0] } else { boxed(&g.index_text) } })
        .collect()
}

/// The two fixtures lay out box for box as the all-pairs routine does (every dot's disc the
/// obstacles), grouped as before.
#[test]
fn the_grid_lays_the_fixtures_out_bit_for_bit_as_before() {
    let head: Vec<(usize, f32, f32, String, bool)> = FACE_FRONT.iter().map(|&(i, x, y, n)| (i, x, y, n.to_owned(), i >= 329)).collect();
    let columns: Vec<(usize, f32, f32, String, bool)> = (0..120).map(|k| (k, if k % 2 == 0 { 200.0 } else { 210.0 }, 20.0 + (k / 2) as f32 * 8.0, format!("body.part_{k}"), k % 3 == 0)).collect();
    let cases = [(&head, [900.0, 900.0], LabelWords::Short), (&columns, [400.0, 600.0], LabelWords::Short), (&columns, [400.0, 600.0], LabelWords::Full), (&columns, [400.0, 600.0], LabelWords::Index)];
    for (dots, size, words) in cases {
        let (d, _) = laid_out(dots, size, words);
        assert_eq!(d.groups.iter().map(|g| g.members.clone()).collect::<Vec<_>>(), group_by_first(&d.dots), "{words:?}: grouped as before");
        let wants = wants_of(&d);
        let dot_discs: Vec<layout::Disc> = d.dots.iter().map(|x| layout::Disc { at: x.pixel, r: disc_radius(x.hollow) }).collect();
        // (In the layout's order, label_order; the spots given back in the groups' order.)
        let order = label_order(&d.groups);
        let ordered: Vec<layout::Want> = order.iter().map(|&k| wants[k]).collect();
        let (in_order, tried, _) = place_all_pairs(&ordered, &dot_discs, size, MAX_LABELS);
        let mut spots = in_order.clone();
        for (j, &k) in order.iter().enumerate() {
            spots[k] = in_order[j];
        }
        let bits = |s: &[layout::Spot]| s.iter().map(|s| s.rect().map(|r| r.map(f32::to_bits))).collect::<Vec<_>>();
        assert_eq!((bits(&d.spots), &d.spots, d.tried), (bits(&spots), &spots, tried), "{words:?}: the same boxes, bit for bit");
    }
}

/// The worst layout counted: 256 dots packed on a 3.5 px grid (no two grouped), the longest
/// labels, 64 placed; a crowded column; in a few places and orders. The grid's tests (boxes and
/// leaders against discs, boxes and leaders) stay under [`layout::WORST_TESTS`], at least five
/// times under the all-pairs routine's on the same input, and its boxes are the all-pairs
/// routine's.
#[test]
fn the_layouts_worst_case_is_counted_under_its_bound() {
    let pad = crate::sight_overlay::PAD;
    let r = disc_radius(true).max(disc_radius(false));
    let long = [crate::sight_overlay::MAX_LABEL_CHARS as f32 * 7.0 + pad[0] * 2.0, 15.0 + pad[1] * 2.0];
    let short = [7.0 * 7.0 + pad[0] * 2.0, 15.0 + pad[1] * 2.0];
    let want = |x: f32, y: f32| layout::Want { disc: layout::Disc { at: [x, y], r }, size: long, index_size: short };
    let size = [2048.0, 2048.0];
    let packed = |x0: f32, y0: f32| (0..256).map(|k| want(x0 + (k % 16) as f32 * 3.5, y0 + (k / 16) as f32 * 3.5)).collect::<Vec<_>>();
    let mut cases: Vec<(&str, Vec<layout::Want>)> = vec![
        ("packed, middle", packed(1000.0, 1000.0)),
        ("packed, corner", packed(8.0, 8.0)),
        ("packed, edge", packed(1000.0, 2000.0)),
        ("column 3.1 px", (0..256).map(|k| want(1024.0, 600.0 + k as f32 * 3.1)).collect()),
        ("column 5 px", (0..256).map(|k| want(1024.0, 300.0 + k as f32 * 5.0)).collect()),
    ];
    let reversed: Vec<layout::Want> = cases[0].1.iter().rev().copied().collect();
    cases.push(("packed, reversed", reversed));
    let mut worst = (0usize, 0usize);
    for (name, wants) in &cases {
        let discs: Vec<layout::Disc> = wants.iter().map(|w| w.disc).collect();
        let laid = layout::place(wants, &discs, size, MAX_LABELS);
        let (spots, tried, tests) = place_all_pairs(wants, &discs, size, MAX_LABELS);
        assert_eq!((&laid.spots, laid.tried), (&spots, tried), "{name}: the all-pairs routine's boxes");
        assert!(laid.spots.iter().filter(|s| s.rect().is_some()).count() <= MAX_LABELS);
        assert!(laid.tests <= layout::WORST_TESTS, "{name}: {} rectangle tests (all pairs: {tests})", laid.tests);
        worst = (worst.0.max(laid.tests), worst.1.max(tests));
    }
    assert!(worst.0 * 5 <= worst.1, "the grid's worst case ({}) is at least five times under all pairs ({})", worst.0, worst.1);
}

/// Review 15's probe: two dots 2.9 px apart are one group, and the label covers neither (the
/// second dot's disc is an obstacle too).
#[test]
fn every_dots_disc_is_kept_clear() {
    let dots: Vec<(usize, f32, f32, String, bool)> = vec![(0, 200.0, 200.0, "a.b".into(), false), (1, 202.9, 200.0, "a.c".into(), false)];
    let (d, rec) = laid_out(&dots, [400.0, 400.0], LabelWords::Short);
    assert_eq!(d.groups.len(), 1);
    check_layout(&d, &rec, [400.0, 400.0]);
    assert_eq!(label_facts(&rec).cover_dots, 0);
}

/// Review 15's probes: grouping is the connected sets, whatever the order (x = 100, 102.5, 105
/// is one group both ways), and dots 0.4 px apart are never in two groups.
#[test]
fn grouping_is_transitive_and_order_free() {
    let a = [(0usize, 100.0f32), (1, 102.5), (2, 105.0)];
    for order in [[0usize, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let dots: Vec<(usize, f32, f32, String, bool)> = order.iter().map(|&o| (a[o].0, a[o].1, 100.0, format!("n.{o}"), false)).collect();
        let (d, rec) = laid_out(&dots, [400.0, 400.0], LabelWords::Short);
        assert_eq!(d.groups.iter().map(|g| g.members.clone()).collect::<Vec<_>>(), vec![vec![0, 1, 2]], "{order:?}");
        assert_eq!(d.groups[0].at, [100.0, 100.0], "a group's place is its lowest node's");
        check_layout(&d, &rec, [400.0, 400.0]);
    }
    // A at 0, B at 2.9, C at 3.3: B is within reach of both, so one group (before: B joined A, C
    // started its own, 0.4 px from B).
    let dots: Vec<(usize, f32, f32, String, bool)> = [(0usize, 100.0f32), (1, 102.9), (2, 103.3)].iter().map(|&(i, x)| (i, x, 100.0, format!("n.{i}"), false)).collect();
    let (d, rec) = laid_out(&dots, [400.0, 400.0], LabelWords::Short);
    assert_eq!(d.groups.len(), 1);
    check_layout(&d, &rec, [400.0, 400.0]);
    // Far apart, three groups in node order.
    let dots: Vec<(usize, f32, f32, String, bool)> = [(5usize, 300.0f32), (2, 100.0), (9, 200.0)].iter().map(|&(i, x)| (i, x, 100.0, format!("n.{i}"), false)).collect();
    let (d, _) = laid_out(&dots, [400.0, 400.0], LabelWords::Short);
    assert_eq!(d.groups.iter().map(|g| g.members.clone()).collect::<Vec<_>>(), vec![vec![2], vec![5], vec![9]]);
}

/// The record's facts count what they say: a label over a dot, two boxes over each other, and a
/// label away from its dot with no leader, each once; a leader drawn to it takes the last away.
/// Review 15's seeds c and d (never counting a cover; never counting a missing leader) are seen.
#[test]
fn the_records_label_facts_count_covers_overlaps_and_missing_leaders() {
    let rec = |leaders: &str| {
        Json::parse(&format!(
            r#"{{"pixels": [[0, 100, 100, "solid"], [1, 300, 100, "hollow"]],
                 "labels": {{"boxes": [[0, 96, 90, 40, 19, "label"], [1, 120, 85, 40, 19, "label"]], "leaders": [{leaders}], "together": []}}}}"#
        ))
        .unwrap()
    };
    let facts = |f: LabelFacts| (f.boxes, f.cover_dots, f.overlap, f.leaders_missing);
    assert_eq!(facts(label_facts(&rec(""))), (2, 1, 1, 1));
    assert_eq!(facts(label_facts(&rec("[1, 160, 94, 300, 100]"))), (2, 1, 1, 0), "a leader to the far label");
    for seed in [Fault::NeverCover, Fault::NeverMissingLeader] {
        assert_ne!(facts(label_facts_with(&rec(""), seed)), (2, 1, 1, 1), "{seed:?} is seen");
    }
}

/// The record's facts count a leader through a dot, a leader under another's box, two leaders
/// that cross, two boxes 1 px apart and a node with no room left unmarked, each once; a node
/// with an index box or a mark is not counted.
#[test]
fn the_records_label_facts_count_leaders_gaps_and_unmarked_nodes() {
    let rec = Json::parse(
        r#"{"pixels": [[0, 100, 100, "solid"], [1, 300, 100, "solid"], [2, 150, 100, "solid"], [3, 400, 400, "solid"], [4, 400, 380, "solid"]],
            "labels": {"boxes": [[0, 200, 90, 40, 19, "label"], [1, 241, 90, 40, 19, "label"], [7, 600, 600, 20, 19, "index"], [8, 120, 140, 40, 19, "label"]],
                       "leaders": [[0, 200, 100, 100, 100], [3, 380, 380, 400, 400], [4, 380, 400, 400, 380], [9, 140, 120, 140, 170]],
                       "together": [], "unlabelled": [[5, "no_room"], [6, "no_room"], [7, "no_room"]], "marked": [6]}}"#,
    )
    .unwrap();
    let f = label_facts(&rec);
    assert_eq!((f.leaders_through_dots, f.leaders_under_boxes, f.leaders_crossing, f.min_gap, f.marked, f.unmarked), (1, 1, 1, Some(1.0), 1, 1), "{f:?}");
}

/// A ring and a solid dot at one pixel: the ring is painted after (on top), whatever the
/// drawing's order; the dots read back keep the drawing's order; the record says the order.
#[test]
fn a_ring_is_painted_over_a_solid_dot_and_the_record_says_so() {
    let d = Drawing { dots: vec![Dot { i: 0, pixel: [50.0, 50.0], kind: Kind::Joint, hollow: true }, Dot { i: 1, pixel: [50.0, 50.0], kind: Kind::Joint, hollow: false }], ..Drawing::default() };
    let mut p = Painter::new(Mat4::IDENTITY, 100, 100);
    let (dots, _, _) = paint_all(&d, &mut p);
    assert_eq!(dots.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(), vec![(0, true), (1, false)]);
    let at = |hollow: bool| p.quads.iter().position(|q| if hollow { q.radius == HOLLOW_RADIUS && q.border == HOLLOW_WIDTH } else { q.radius == DOT_RADIUS && q.border == 0.0 }).unwrap();
    assert!(at(false) < at(true), "the solid dot first, the ring over it");
    let rec = NodesDrawn { entity: "/man".into(), ..NodesDrawn::default() }.to_json();
    assert_eq!(rec.get("legend").and_then(|l| l.get("order")), Some(&Json::from(PAINT_ORDER)));
}

/// The real worst answer: the median man at 256 nodes and 512 links, detailed, full labels, so
/// far off that every drawn node is at one pixel (one group). Its text is under the ceiling with
/// the documented cuts, and under what the fit held for it; each node lists at most four others.
#[test]
fn the_worst_picture_answer_holds_its_ceiling() {
    let (_, nodes) = median_man();
    let a = ask(WORST);
    let a = fit(nodes, &a, ANSWER_BYTES);
    let j = pictured(nodes, &a);
    let bytes = j.to_string().len();
    let drawn: Vec<&Json> = list(&j, "nodes").iter().filter(|n| n.get("drawn") == Some(&Json::Bool(true))).collect();
    let together = list(j.get("picture").and_then(|p| p.get("labels")).unwrap(), "together");
    // (The fit cuts 256 to 175 shown at this ceiling: the documented cut.)
    assert!(drawn.len() >= 150 && together.len() == 1, "every drawn node at one place: one group");
    assert!(drawn.iter().all(|n| n.get("group") == Some(&Json::from(0usize)) && n.get("coincides_with").and_then(Json::as_array).is_some_and(|c| c.len() <= COINCIDES_LISTS)));
    assert!(drawn.iter().any(|n| n.get("coincides_more").is_some()));
    assert!(bytes <= ANSWER_BYTES, "{bytes} > {ANSWER_BYTES}");
    assert!(bytes <= held_bytes(nodes, &a), "{bytes}: past what the fit held for it ({})", held_bytes(nodes, &a));
    if a.trimmed.is_some() {
        assert_eq!(j.get("cut").and_then(|c| c.get("ceiling_bytes")), Some(&Json::from(ANSWER_BYTES)), "the cut says so");
    }
}

/// The worst ask: the whole man at 256 nodes and 512 links, detailed, full labels, so far off
/// that every drawn node is at one pixel.
const WORST: &str = r#"{"eye": [0, 0.9, 5], "target": [0, 0.9, 0], "ortho": {"height_m": 2000}, "width": 400, "height": 600, "response_format": "detailed", "max_nodes": 256, "max_links": 512, "picture": {"entity": "/man", "labels": "full"}}"#;

/// The real picture answer for an ask over the median man's model: painted on the CPU as the
/// engine paints, labels placed, the record read back as the packet carries it.
fn pictured(nodes: &Nodes, a: &Ask) -> Json {
    let (people, _) = median_man();
    let mut w = built_world();
    spawn(&mut w, crate::world::ModelSpec::new(RECIPE), "man", None, [0.0; 3], 0.0, 1.0);
    let v = a.view.unwrap();
    let o = NodesOverlay { entity: "/man".into(), recipe: RECIPE.into(), params: vec![], seed: None, nodes: Some(nodes.clone()), modern: None, ask: a.clone(), fault: Fault::None };
    let mut p = Painter::new(v.camera.view_proj(v.width, v.height), v.width, v.height);
    let mut d = paint_on(&w, &o, v.camera, v.width, v.height, &mut p, &mut measure);
    assert!(d.refused.is_none(), "{:?}", d.refused);
    let (placed, _) = crate::sight_overlay::place_labels(std::mem::take(&mut p.labels), [v.width as f32, v.height as f32], MAX_LABELS, &mut measure);
    d.placed(placed.iter().map(|l| (l.text.as_str(), l.rect)), true);
    let rec = Json::parse(&d.to_json().to_string()).unwrap();
    let packet = Json::obj([("overlays", Json::obj([("nodes", rec)])), ("image", Json::from("captures/frame_0001.png")), ("packet", Json::from("captures/frame_0001.json"))]);
    picture_answer(nodes, a, &people[0], &packet).unwrap_or_else(|e| panic!("{} {}", e.0, e.1))
}

/// What a real picture answer adds to the text alone: the whole, the nodes and links shown, and
/// the most one node's own fields grew (`drawn`, `dot`, `hidden`, `labelled`, `label_why`,
/// `group`, `coincides_with` and the rest).
fn picture_added(nodes: &Nodes, a: &Ask) -> (usize, usize, usize, usize) {
    let j = pictured(nodes, a);
    let plain = answer(nodes, a, Fault::None);
    let grew = list(&j, "nodes").iter().zip(list(&plain, "nodes")).map(|(x, y)| x.to_string().len().saturating_sub(y.to_string().len())).max().unwrap_or(0);
    (j.to_string().len() - plain.to_string().len(), n(&j, &["shown", "nodes"]) as usize, n(&j, &["shown", "links"]) as usize, grew)
}

/// The median man with the human plan's face: the nodes the tool itself answers for him.
fn median_man_planned() -> &'static Nodes {
    static NODES: OnceLock<Nodes> = OnceLock::new();
    NODES.get_or_init(|| {
        let (people, _) = median_man();
        person_nodes(&ask("{}"), &ps(people, false)).unwrap_or_else(|e| panic!("{} {}", e.0, e.1)).1
    })
}

/// The head as the lead asked for it live on 2026-12-08.
const HEAD: &str = r#""prefix": "head", "eye": [0, 1.62, 5], "target": [0, 1.62, 0], "ortho": {"height_m": 0.36}"#;

/// The picture's share is charged for what is shown, never for the limits alone: the median
/// man's head (69 nodes since the brow's `orbit` pair, FABRICA BR7; 67 before, the face's among
/// them) with a picture at the detailed limits (256 and 512) is cut at no ceiling its text and
/// its own share fit under. Charged for the limits (98,304 bytes) it was cut at 128 KiB, where
/// its text (82,296 bytes for 67 nodes, read 2026-12-08; 92,126 for 69, read 2026-12-11) and the
/// share for its 69 nodes and their links fit (16,384 + 69·256 + 63·32 = 36,064; the two read
/// 128,190 held). The live cut of 19 (2026-12-08; 21 since BR7) was the concise default (48
/// nodes, 72 links), not the ceiling: its `cut` has no `ceiling_bytes`, and `max_nodes` 80 shows
/// all 69.
#[test]
fn a_picture_is_charged_for_what_is_shown_not_for_the_limits() {
    let nodes = median_man_planned();
    let a = ask(&format!(r#"{{{HEAD}, "response_format": "detailed", "picture": {{"entity": "/man"}}}}"#));
    assert_eq!((a.max_nodes, a.max_links), (MAX_NODES, MAX_LINKS));
    let passing = nodes.nodes.iter().filter(|p| a.passes(p)).count();
    assert_eq!(passing, 69, "the head's nodes, the face's among them");
    for ceiling in [ANSWER_BYTES, 128 * 1024] {
        let f = fit(nodes, &a, ceiling);
        assert!(f.trimmed.is_none(), "{ceiling}: cut to {} nodes though the {passing} shown fit ({} bytes held)", f.max_nodes, held_bytes(nodes, &a));
        let j = answer(nodes, &f, Fault::None);
        assert_eq!(n(&j, &["shown", "nodes"]) as usize, passing);
        assert!(j.get("cut").is_none(), "{ceiling}: {:?}", j.get("cut"));
        assert!(held_bytes(nodes, &f) <= ceiling);
    }
    // The real picture's answer: every head node listed, under what the fit held for it.
    let j = pictured(nodes, &a);
    assert_eq!(list(&j, "nodes").len(), passing);
    assert!(j.to_string().len() <= held_bytes(nodes, &a), "{} > {}", j.to_string().len(), held_bytes(nodes, &a));
    // Concise: the default limits cut, not the ceiling, and the cut says which.
    let j = answer(nodes, &fit(nodes, &ask(&format!(r#"{{{HEAD}, "picture": {{"entity": "/man"}}}}"#)), ANSWER_BYTES), Fault::None);
    assert_eq!((n(&j, &["shown", "nodes"]), n(&j, &["cut", "nodes"])), (CONCISE_DEFAULT.0 as u64, 21));
    assert!(j.get("cut").and_then(|c| c.get("ceiling_bytes")).is_none());
    let j = answer(nodes, &fit(nodes, &ask(&format!(r#"{{{HEAD}, "max_nodes": 80, "max_links": 80, "picture": {{"entity": "/man"}}}}"#)), ANSWER_BYTES), Fault::None);
    assert!(n(&j, &["shown", "nodes"]) as usize == passing && j.get("cut").is_none());
}

/// The worst picture over the tool's own nodes (the face's numbers with their samples are the
/// heaviest per node): unfiltered at the limits, detailed, full labels, every node at one pixel.
/// The answer with its picture stays under the ceiling and under what the fit held for it, and
/// the cut says so; and what the picture adds stays within its share, node by node.
#[test]
fn the_worst_planned_picture_answer_holds_its_ceiling() {
    let nodes = median_man_planned();
    let f = fit(nodes, &ask(WORST), ANSWER_BYTES);
    let j = pictured(nodes, &f);
    let bytes = j.to_string().len();
    assert!(bytes <= ANSWER_BYTES, "{bytes} > {ANSWER_BYTES}");
    assert!(bytes <= held_bytes(nodes, &f), "{bytes}: past what the fit held for it ({})", held_bytes(nodes, &f));
    assert!(f.trimmed.is_some(), "the whole man, detailed, is over the ceiling");
    assert_eq!(j.get("cut").and_then(|c| c.get("ceiling_bytes")), Some(&Json::from(ANSWER_BYTES)), "the cut says so");
    // What the picture adds, whole and by node, within its share (16,384 + nodes·256 +
    // links·32): read 2026-12-08 as 26,339 bytes added for 185 nodes and 156 links (share 68,736;
    // first printed 68,724), 12,125 for the head's 67 and 61 (share 35,488); read 2026-12-11,
    // after the brow's `orbit` pair, as 26,339 for the planned man's 185 and 157 (share 68,768;
    // the body alone 26,338 for 185 and 156) and 12,272 for the head's 69 and 63 (share 36,064),
    // a node's own fields growing at most 125 bytes (of 256).
    let head = ask(&format!(r#"{{{HEAD}, "response_format": "detailed", "picture": {{"entity": "/man", "labels": "full"}}}}"#));
    for (who, nodes, a) in [("planned", nodes, f.clone()), ("body", &median_man().1, fit(&median_man().1, &ask(WORST), ANSWER_BYTES)), ("head", nodes, head)] {
        let (added, shown, linked, grew) = picture_added(nodes, &a);
        assert!(added <= PICTURE_FIXED + shown * PICTURE_PER_NODE + linked * PICTURE_PER_LINK, "{who}: {added} bytes added for {shown} nodes and {linked} links");
        assert!(grew <= PICTURE_PER_NODE, "{who}: a node's fields grew {grew} bytes");
    }
}

/// A node cut by `max_labels` is marked as one with no room is, and the mark is a diamond off its
/// disc that covers no dot (four dots close round it: the free diagonal is taken).
#[test]
fn a_node_past_the_most_labels_gets_the_diamond_clear_of_every_dot() {
    // 80 dots in a row 40 px apart: more than MAX_LABELS (64), each with room.
    let mut dots: Vec<(usize, f32, f32, String, bool)> = (0..80).map(|k| (k, 20.0 + (k % 20) as f32 * 40.0, 40.0 + (k / 20) as f32 * 120.0, format!("body.part_{k}"), false)).collect();
    // A crowded one: dots up-right, up-left and down-right of node 80, 7 px off.
    dots.extend([(80, 400.0, 700.0, "body.x".to_owned(), false), (81, 405.0, 695.0, "body.ur".to_owned(), false), (82, 395.0, 695.0, "body.ul".to_owned(), false), (83, 405.0, 705.0, "body.dr".to_owned(), false)]);
    let size = [900.0, 900.0];
    let (d, rec) = laid_out(&dots, size, LabelWords::Short);
    check_layout(&d, &rec, size);
    let cut: Vec<usize> = d.groups.iter().zip(&d.spots).filter(|(_, s)| **s == layout::Spot::None("max_labels")).flat_map(|(g, _)| g.members.clone()).collect();
    assert!(!cut.is_empty());
    let f = label_facts(&rec);
    let marked: Vec<usize> = rec.get("labels").and_then(|l| l.get("marked")).and_then(Json::as_array).unwrap().iter().filter_map(|v| v.as_u64().map(|i| i as usize)).collect();
    // Every node past the most labels is marked; one whose mark cannot be seen (on a dot, under a
    // label box) counts as unmarked instead.
    assert!(cut.iter().any(|i| marked.contains(i)), "{cut:?} {marked:?}");
    assert_eq!(cut.iter().filter(|i| !marked.contains(i)).count(), f.unmarked, "{f:?}");
    // The diamond's segment: about 6 px corner to corner, off its disc, clear of every dot.
    let g = d.groups.iter().find(|g| g.members == [80]).unwrap();
    let (a, b, free) = mark_diamond(g, &d.dots, &[]);
    assert!(free);
    let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    assert_eq!((c[0] < g.at[0], c[1] > g.at[1]), (true, true), "the lower left, the one diagonal free: {c:?}");
    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() + 1.0;
    assert!((len * std::f32::consts::SQRT_2 - 6.0).abs() < 0.2 && (MARK.1 * std::f32::consts::SQRT_2 - 6.0).abs() < 0.1, "{len}");
    for x in &d.dots {
        let reach = disc_radius(x.hollow) + 2.97;
        assert!((x.pixel[0] - c[0]).powi(2) + (x.pixel[1] - c[1]).powi(2) >= reach * reach, "the diamond at {c:?} covers the dot at {:?}", x.pixel);
    }
}

/// The picture's `surface` says what the draw list recorded, never more.
#[test]
fn the_surface_is_said_from_the_draw_lists_record() {
    let l = crate::models::LevelDrawn { level: 1, chosen: 0, levels: 3, resident_from: 1, triangles: 1234 };
    let j = surface_json(Some(Some(Ok(l))));
    let n = |k: &str| j.get(k).cloned().unwrap();
    assert_eq!((n("drawn"), n("lod"), n("lod_chosen"), n("lods"), n("triangles"), n("all_resident")), (Json::Bool(true), Json::from(1), Json::from(0), Json::from(3), Json::from(1234), Json::Bool(false)));
    assert_eq!(surface_json(Some(Some(Err("not_resident")))).get("why"), Some(&Json::from("not_resident")));
    assert_eq!(surface_json(Some(None)).get("why"), Some(&Json::from("not_in_draw_list")));
    assert_eq!(surface_json(None).get("drawn"), Some(&Json::Null));
    // The record's nodes part carries it into the picture.
    let drawn = NodesDrawn { entity: "/man".into(), surface: Some(Some(Ok(l))), ..NodesDrawn::default() };
    assert_eq!(drawn.to_json().get("surface").and_then(|s| s.get("triangles")), Some(&Json::from(1234)));
}

/// A mark that can only sit on a dot (no diagonal free), or that a placed label box covers, is
/// not seen: its node counts in `unlabelled_unmarked`, not `unlabelled_marked`.
#[test]
fn a_mark_on_a_dot_or_under_a_label_counts_as_unmarked() {
    let dot = |i: usize, x: f32, y: f32| Dot { i, pixel: [x, y], kind: Kind::Landmark, hollow: false };
    // `(marked, unmarked)` read off the record, with node 1's group marked.
    let facts = |dots: Vec<Dot>, boxes: Vec<[f32; 4]>| {
        let mut d = Drawing { dots, ..Drawing::default() };
        d.groups = group(&d.dots, &|i| format!("n{i}"), LabelWords::Short);
        d.spots = vec![layout::Spot::None("no_room"); d.groups.len()];
        let drawn = NodesDrawn { entity: "/man".into(), drawing: d, marks: vec![1], boxes: boxes.into_iter().map(|b| (0, b, false)).collect(), ..NodesDrawn::default() };
        let f = label_facts(&Json::parse(&drawn.to_json().to_string()).unwrap());
        (f.marked, f.unmarked)
    };
    let alone = vec![dot(1, 100.0, 100.0)];
    assert_eq!(facts(alone.clone(), vec![]), (1, 0), "clear of every dot and every box: seen");
    let g = &group(&alone, &|i| format!("n{i}"), LabelWords::Short)[0];
    let (a, b, free) = mark_diamond(g, &alone, &[]);
    assert!(free);
    let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    assert_eq!(facts(alone.clone(), vec![[c[0] - 2.0, c[1] - 2.0, 4.0, 4.0]]), (1, 0), "a label box over the first diagonal: the mark takes the next");
    assert_eq!(facts(alone.clone(), vec![[80.0, 80.0, 40.0, 40.0]]), (0, 1), "a label box over all four diagonals");
    assert_eq!(facts(alone, vec![[c[0] + 8.0, c[1] - 2.0, 4.0, 4.0]]), (1, 0), "a box beside it");
    // A dot on each of the four diagonals where the mark would go: the fallback is on a dot.
    let off = g.r + 4.0;
    let k = layout::DIAG;
    let mut crowded = vec![dot(1, 100.0, 100.0)];
    for (n, (sx, sy)) in [(1.0, -1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].into_iter().enumerate() {
        crowded.push(dot(2 + n, 100.0 + sx * k * off, 100.0 + sy * k * off));
    }
    assert!(!mark_diamond(g, &crowded, &[]).2);
    assert_eq!(facts(crowded, vec![]), (0, 5), "on a dot: unmarked (the four others are unmarked too)");
}
