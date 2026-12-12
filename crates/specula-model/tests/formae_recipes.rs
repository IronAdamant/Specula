//! The shape library through the modeller (docs/design/PROCEDURAL_MODELLING.md, "Shapes by
//! name"): every solid word as a `form` shape, every one-ring plane figure as an outline by name,
//! every plane figure raised; a form's numbers as expressions; refusals as data, with the names;
//! the floor in `f32`, with arguments drawn at their corners together.

use std::collections::BTreeMap;

use specula_formae::{aliases, find, forms, params_of, Kind, Param};
use specula_model::{build, BuildParams, ErrorCode, Model, RecipeError, Style};

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "stone": { "color": "#8c96a3", "roughness": 0.8 } } }"##).unwrap()
}

fn try_make(text: &str) -> Result<Model, RecipeError> {
    let s = style();
    let lib = BTreeMap::new();
    build(text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) })
}

fn recipe(shape: &str) -> String {
    format!(r#"{{ "name": "t", "params": {{ "k": {{ "default": 1, "min": 0.1, "max": 10 }} }}, "parts": [ {{ "name": "p", "material": "stone", "shape": {shape} }} ] }}"#)
}

/// The model's finest level is a mesh the modeller accepts, closed.
fn sound(m: &Model, what: &str) {
    let l = &m.lods[0];
    l.validate().unwrap_or_else(|er| panic!("{what}: {er:?}"));
    assert!(l.is_watertight(), "{what}: not watertight");
}

/// A JSON object of arguments.
fn args(given: &[(&str, f64)]) -> String {
    let inner: Vec<String> = given.iter().map(|(k, v)| format!("\"{k}\": {v:e}")).collect();
    format!("{{{}}}", inner.join(", "))
}

fn solid_words() -> Vec<&'static str> {
    let mut w: Vec<&'static str> = forms().iter().filter(|f| f.kind == Kind::Solid).map(|f| f.name).collect();
    w.extend(aliases().iter().filter(|a| a.kind == Kind::Solid).map(|a| a.name));
    w
}

/// Every solid word, as given, builds through a recipe into a closed mesh the modeller accepts,
/// recorded as what it is made of; a curved one leaves a faceting record of its own.
#[test]
fn every_solid_builds_as_a_form_shape() {
    let mut built = 0;
    for w in solid_words() {
        let text = recipe(&format!(r#"{{"op": "form", "form": "{w}", "detail": 16}}"#));
        let m = match try_make(&text) {
            Ok(m) => m,
            // (A refusal as data, never a panic: the limits of a part, at its defaults.)
            Err(er) if matches!(er.code, ErrorCode::Limit | ErrorCode::Geometry) => continue,
            Err(er) => panic!("{w}: {er}"),
        };
        sound(&m, w);
        built += 1;
        assert!(m.extras.made.iter().any(|x| x.path == "parts[0].shape"), "{w}: not recorded");
        let found = find(w, Some(Kind::Solid)).unwrap();
        if found.form.curved {
            assert!(m.extras.round.iter().any(|r| r.path == "parts[0].shape" && r.turn_deg > 0.0 && r.radius_m > 0.0), "{w}: no faceting record");
        }
    }
    assert!(built > 140, "only {built} solid words built");
}

/// Every one-ring plane figure as an outline by name extrudes into a closed mesh; a curved one
/// leaves a faceting record at its outline; one with holes is refused with words that say what
/// to do instead, and is raised as a slab by the form shape, holes and all.
#[test]
fn every_plane_figure_extrudes_or_is_raised() {
    let (mut extruded, mut holes) = (0, 0);
    for f in forms().iter().filter(|f| f.kind == Kind::Plane) {
        let text = recipe(&format!(r#"{{"op": "extrude", "outline": {{"form": "{}", "detail": 24}}, "height": 0.2}}"#, f.name));
        match try_make(&text) {
            Ok(m) => {
                sound(&m, f.name);
                extruded += 1;
                if f.curved {
                    assert!(m.extras.round.iter().any(|r| r.path == "parts[0].shape" && r.what == f.name && r.count == "detail" && r.turn_deg > 0.0), "{}: no faceting record", f.name);
                }
            }
            Err(er) if er.message.contains("holes") => {
                holes += 1;
                let slab = recipe(&format!(r#"{{"op": "form", "form": "{}", "detail": 24, "raise": {{"as": "slab", "thickness": 0.2}}}}"#, f.name));
                sound(&try_make(&slab).unwrap_or_else(|er| panic!("{} as a slab: {er}", f.name)), f.name);
            }
            Err(er) => panic!("{}: {er}", f.name),
        }
    }
    assert!(extruded > 55 && holes >= 3, "{extruded} extruded, {holes} with holes");
    // Each raised form, on an ellipse.
    for raise in [r#"{"as": "slab", "thickness": 0.1}"#, r#"{"as": "bevelled", "thickness": 0.1, "width": 0.003, "round": true}"#, r#"{"as": "pillow", "thickness": 0.05, "rise": 0.05, "inset": 0.1}"#, r#"{"as": "stepped", "steps": 3, "rise": 0.03, "run": 0.02}"#, r#"{"as": "relief", "height": 0.05, "margin": 0.1, "plate": 0.02}"#] {
        let m = try_make(&recipe(&format!(r#"{{"op": "form", "form": "ellipse", "detail": 32, "raise": {raise}}}"#))).unwrap_or_else(|er| panic!("{raise}: {er}"));
        sound(&m, raise);
    }
}

/// A form's numbers are expressions of the recipe's parameters: a ball of radius `0.5 * k` built
/// with k = 2 is the same as one of radius 1.
#[test]
fn a_forms_numbers_are_expressions() {
    let s = style();
    let lib = BTreeMap::new();
    let by_k = recipe(r#"{"op": "form", "form": "sphere", "args": {"radius": "0.5 * k"}, "detail": "8 * k"}"#);
    let plain = recipe(r#"{"op": "form", "form": "sphere", "args": {"radius": 1}, "detail": 16}"#);
    let a = build(&by_k, &BuildParams { library: Some(&lib), values: &[("k", 2.0)], ..BuildParams::new(&s) }).unwrap();
    let b = try_make(&plain).unwrap();
    assert_eq!(a.lods[0].positions, b.lods[0].positions);
    let out = recipe(r#"{"op": "extrude", "outline": {"form": "regular_polygon", "args": {"sides": "3 + k", "radius": 0.5}, "rotate": 15, "scale": [1, 2]}, "height": 0.1}"#);
    sound(&try_make(&out).unwrap(), "a pentagon by an expression");
}

/// Review 1 of the shape library's stage 5, finding 5, through a recipe: a number given that the
/// form's build does not read at its profile or part is said in the model's notes, with the
/// choice that makes it so, and the mesh is the one without it; one that is read is not said;
/// and a word refuses by name a number it never reads (the tyg's turn_ratio).
#[test]
fn a_number_a_form_does_not_use_is_in_the_notes() {
    let plain = try_make(&recipe(r#"{"op": "form", "form": "mug", "args": {"profile": 1}}"#)).unwrap();
    let given = try_make(&recipe(r#"{"op": "form", "form": "mug", "args": {"profile": 1, "rim_ratio": 0.8, "turn_ratio": 0.3}}"#)).unwrap();
    let said: Vec<&String> = given.notes.iter().filter(|n| n.contains("does not use it here")).collect();
    assert_eq!(said.len(), 2, "{:?}", given.notes);
    assert!(said[0].contains("args.rim_ratio: 'mug'") && said[0].contains("profile 1 (cylindrical)"), "{said:?}");
    assert!(said[1].contains("args.turn_ratio") && said[1].contains("has no turn"), "{said:?}");
    assert!(!plain.notes.iter().any(|n| n.contains("does not use")), "{:?}", plain.notes);
    assert_eq!(given.lods[0].positions, plain.lods[0].positions);
    let read = try_make(&recipe(r#"{"op": "form", "form": "mug", "args": {"profile": 4, "rim_ratio": 0.8, "base_ratio": 0.9}}"#)).unwrap();
    assert!(!read.notes.iter().any(|n| n.contains("does not use")), "{:?}", read.notes);
    let er = refused(&recipe(r#"{"op": "form", "form": "tyg", "args": {"turn_ratio": 0.3}}"#));
    assert!(er.code == ErrorCode::UnknownField && er.path.ends_with("args.turn_ratio") && er.message.contains("'tyg'"), "{er}");
}

fn refused(text: &str) -> RecipeError {
    match try_make(text) {
        Ok(_) => panic!("built: {text}"),
        Err(er) => er,
    }
}

/// Refusals as data, each with what to do: an unknown word (with the nearest), an unknown
/// parameter (with the form's list), a plane figure as a shape with no raise, a raise's field
/// it does not take or lacks, a solid or a curve as an outline, a field beside a form that would
/// do nothing, a number out of the form's range, a count over the outline's limit.
#[test]
fn what_a_form_refuses() {
    let er = refused(&recipe(r#"{"op": "form", "form": "icosahedrn"}"#));
    assert!(er.code == ErrorCode::UnknownName && er.message.contains("icosahedron"), "{er}");
    let er = refused(&recipe(r#"{"op": "form", "form": "torus", "args": {"radius": 1, "tub": 0.2}}"#));
    assert!(er.code == ErrorCode::UnknownField && er.path.ends_with("args.tub") && er.message.contains("tube"), "{er}");
    let er = refused(&recipe(r#"{"op": "form", "form": "heart"}"#));
    assert!(er.code == ErrorCode::MissingField && er.message.contains("raise"), "{er}");
    let er = refused(&recipe(r#"{"op": "form", "form": "heart", "raise": {"as": "slab", "thickness": 0.1, "rise": 1}}"#));
    assert!(er.code == ErrorCode::UnknownField && er.path.ends_with("raise.rise"), "{er}");
    let er = refused(&recipe(r#"{"op": "form", "form": "heart", "raise": {"as": "pillow", "thickness": 0.1}}"#));
    assert!(er.code == ErrorCode::MissingField, "{er}");
    let er = refused(&recipe(r#"{"op": "extrude", "outline": {"form": "sphere"}, "height": 1}"#));
    assert!(er.message.contains("solid"), "{er}");
    let er = refused(&recipe(r#"{"op": "extrude", "outline": {"form": "sine_wave"}, "height": 1}"#));
    assert!(er.message.contains("open curve"), "{er}");
    let er = refused(&recipe(r#"{"op": "extrude", "outline": {"form": "circle", "radius": 2}, "height": 1}"#));
    assert!(er.code == ErrorCode::Geometry && er.path.ends_with("radius"), "{er}");
    let er = refused(&recipe(r#"{"op": "extrude", "outline": {"rect": [1, 1], "detail": 9}, "height": 1}"#));
    assert!(er.path.ends_with("detail"), "{er}");
    let er = refused(&recipe(r#"{"op": "form", "form": "sphere", "args": {"radius": 1e6}}"#));
    assert!(er.code == ErrorCode::OutOfRange && er.measured == Some(1e6), "{er}");
    let er = refused(&recipe(r#"{"op": "extrude", "outline": {"form": "circle", "detail": 4096}, "height": 1}"#));
    assert!(er.code == ErrorCode::Limit, "{er}");
    let er = refused(&recipe(r#"{"op": "form", "form": "sphere", "detail": 4096}"#));
    assert!(er.code == ErrorCode::Limit, "{er}");
}

/// The floor in `f32`: a torus whose tube is a ten-millionth of its reach builds in the library
/// and is refused here with its numbers; one at a thousandth builds.
#[test]
fn the_f32_floor_is_refused_as_data() {
    let er = refused(&recipe(r#"{"op": "form", "form": "torus", "args": {"radius": 1000, "tube": 0.0001}, "detail": 8}"#));
    assert!(er.code == ErrorCode::Geometry && er.measured.is_some() && er.limit.is_some_and(|l| l > er.measured.unwrap()), "{er}");
    sound(&try_make(&recipe(r#"{"op": "form", "form": "torus", "args": {"radius": 10, "tube": 0.01}, "detail": 8}"#)).unwrap(), "a thin torus");
}

/// xorshift64*.
struct Seq(u64);
impl Seq {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn corner(p: &Param, s: &mut Seq) -> f64 {
    let v = match (s.next() * 5.0) as u32 {
        0 => p.min,
        1 => p.max,
        2 => p.default,
        _ => p.min + (p.max - p.min) * s.next(),
    };
    if p.integer {
        specula_core::dmath::floor_f64(v)
    } else {
        v
    }
}

/// Every solid word with its arguments drawn at their corners together (least, greatest,
/// default or anywhere), at details 8, 9 and 30: each builds into a closed mesh the modeller
/// accepts, or is refused as data (a range, a limit, the library's or the floor's geometry);
/// never a panic, never another kind of error. Every refusal by the floor names its numbers.
fn corners(sets: usize) {
    let (mut built, mut floor) = (0usize, 0usize);
    for w in solid_words() {
        let found = find(w, Some(Kind::Solid)).unwrap();
        let params = params_of(&found);
        let mut s = Seq(w.bytes().fold(0x9E37_79B9_7F4A_7C15u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)) | 1);
        for _ in 0..sets {
            let given: Vec<(&str, f64)> = params.iter().map(|p| (p.name, corner(p, &mut s))).collect();
            for detail in [8u32, 9, 30] {
                let text = recipe(&format!(r#"{{"op": "form", "form": "{w}", "args": {}, "detail": {detail}}}"#, args(&given)));
                match try_make(&text) {
                    Ok(m) => {
                        sound(&m, &text);
                        built += 1;
                    }
                    Err(er) => {
                        assert!(matches!(er.code, ErrorCode::OutOfRange | ErrorCode::Limit | ErrorCode::Geometry), "{text}: {er}");
                        if er.message.contains("f32") {
                            assert!(er.measured.is_some(), "{text}: {er}");
                            floor += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(built > 100 && floor > 0, "{built} built, {floor} refused by the floor");
}

#[test]
fn solids_at_their_corners_build_or_are_refused_as_data() {
    corners(2);
}

#[test]
#[ignore = "eight corner draws of every solid word through the modeller: minutes in the gate's build"]
fn solids_at_their_corners_full() {
    corners(8);
}

/// Every plane word (names and aliases) as an outline by name, its arguments drawn at their
/// corners together, at details 8, 9, 24 and 64, extruded by a height drawn from a millimetre to
/// fifty metres: each builds into a mesh the modeller accepts and its own `is_watertight` holds,
/// or is refused as data. Never a model that opens when the modeller finishes it (the review of
/// stage 2: a semicircle of radius 0.1 mm at detail 24 extruded by a millimetre built open).
fn outlines_at_corners(sets: usize) {
    let mut words: Vec<&'static str> = forms().iter().filter(|f| f.kind == Kind::Plane).map(|f| f.name).collect();
    words.extend(aliases().iter().filter(|a| a.kind == Kind::Plane).map(|a| a.name));
    let (mut built, mut opened) = (0usize, 0usize);
    for w in words {
        let found = find(w, Some(Kind::Plane)).unwrap();
        let params = params_of(&found);
        let mut s = Seq(w.bytes().fold(0xC2B2_AE3D_27D4_EB4Fu64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)) | 1);
        for _ in 0..sets {
            let given: Vec<(&str, f64)> = params.iter().map(|p| (p.name, corner(p, &mut s))).collect();
            let height = [1e-3, 0.2, 50.0][(s.next() * 3.0) as usize % 3];
            for detail in [8u32, 9, 24, 64] {
                let text = recipe(&format!(r#"{{"op": "extrude", "outline": {{"form": "{w}", "args": {}, "detail": {detail}}}, "height": {height:e}}}"#, args(&given)));
                match try_make(&text) {
                    Ok(m) => {
                        sound(&m, &text);
                        built += 1;
                    }
                    Err(er) => {
                        assert!(matches!(er.code, ErrorCode::OutOfRange | ErrorCode::Limit | ErrorCode::Geometry), "{text}: {er}");
                        if er.message.contains("not closed") {
                            assert!(er.measured.is_some() && er.limit.is_some(), "{text}: {er}");
                            opened += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(built > 200, "{built} built, {opened} refused as opening");
}

#[test]
fn outlines_at_their_corners_build_closed_or_are_refused() {
    outlines_at_corners(2);
}

#[test]
#[ignore = "eight corner draws of every plane word as an extruded outline: minutes in the gate's build"]
fn outlines_at_their_corners_full() {
    outlines_at_corners(8);
}

/// The review's cases of an outline by name that built open: each is now refused as data with
/// its numbers (the least triangle against the modeller's), or builds closed.
#[test]
fn the_reviews_open_outlines_are_closed_or_refused() {
    let cases = [
        (r#"{"form": "semicircle", "args": {"radius": 1e-4}, "detail": 24}"#, 1e-3),
        (r#"{"form": "lens", "args": {"radius": 1e-4, "separation": 0.05}, "detail": 24}"#, 1e-3),
        (r#"{"form": "limacon", "args": {"radius": 0.0001001, "ratio": 4e-6}, "detail": 24}"#, 1e-3),
        (r#"{"form": "sine_band", "args": {"length": 1767.9, "amplitude": 1e-4, "cycles": 1.885, "phase": 360, "thickness": 9990.01}, "detail": 8}"#, 1e-3),
        (r#"{"form": "sine_band", "args": {"length": 1767.9, "amplitude": 1e-4, "cycles": 1.885, "phase": 360, "thickness": 9990.01}, "detail": 9}"#, 1e-3),
    ];
    let mut refused_open = 0;
    for (outline, height) in cases {
        let text = recipe(&format!(r#"{{"op": "extrude", "outline": {outline}, "height": {height:e}}}"#));
        match try_make(&text) {
            Ok(m) => sound(&m, &text),
            Err(er) => {
                assert!(er.code == ErrorCode::Geometry && er.measured.is_some(), "{text}: {er}");
                refused_open += usize::from(er.message.contains("not closed"));
            }
        }
    }
    assert!(refused_open >= 2, "{refused_open}");
    // The modeller's own outlines are older than this rule and keep their outcome: this one
    // still builds (open), as it did (docs/design/PROCEDURAL_MODELLING.md, "Shapes by name").
    let plain = try_make(&recipe(r#"{"op": "extrude", "outline": {"sides": 24, "radius": 1e-4}, "height": 1e-3}"#)).unwrap();
    assert!(!plain.lods[0].is_watertight());
}

/// A refusal names the field it is about, in its message as well as its path: a `detail` out of
/// range says `detail` (the review of stage 2: "100000 is outside 8..4096" named nothing).
#[test]
fn a_refusal_names_its_field() {
    for (text, value) in [(recipe(r#"{"op": "form", "form": "sphere", "detail": 100000}"#), "100000"), (recipe(r#"{"op": "extrude", "outline": {"form": "circle", "detail": 3}, "height": 1}"#), "3")] {
        let er = refused(&text);
        assert!(er.code == ErrorCode::OutOfRange && er.path.ends_with("detail") && er.message.contains("\"detail\"") && er.message.contains(value), "{er}");
        assert!(er.message.contains("detail"), "{er}");
    }
    let er = refused(&recipe(r#"{"op": "form", "form": "sphere", "args": {"radius": 1e6}}"#));
    assert!(er.message.contains("radius"), "{er}");
}

/// A wrong name costs one request (stage 3b): a shape the modeller does not know that is one of
/// the shape library's is answered with how to write it; one near a library word with the
/// nearest names; an outline written as a library word is told how to name it; an unknown
/// field that is no library word is not sent to the library.
#[test]
fn a_wrong_name_is_answered_with_the_librarys() {
    for (shape, says) in [
        (r#"{"op": "torus_knot"}"#, r#"{"op": "form", "form": "torus_knot""#),
        (r#"{"op": "icosahedron"}"#, r#"{"op": "form", "form": "icosahedron""#),
        (r#"{"op": "heart", "size": 1}"#, r#""raise": {"as": "slab""#),
        (r#"{"op": "gear"}"#, r#""outline": {"form": "gear"}"#),
        (r#"{"op": "icosahedrn"}"#, "nearest: icosahedron"),
        (r#"{"op": "sine_wave"}"#, "open curve"),
        (r#"{"op": "extrude", "outline": {"heart": {"width": 1}}, "height": 1}"#, r#"an outline by name is {"form": "heart""#),
    ] {
        let er = refused(&recipe(shape));
        assert!(er.message.contains(says), "{shape}: {er}");
    }
    let er = refused(&recipe(r#"{"op": "extrude", "outline": {"sides": 6, "radiuss": 1}, "height": 1}"#));
    assert!(er.code == ErrorCode::UnknownField && !er.message.contains("shape library"), "{er}");
    let er = refused(&recipe(r#"{"op": "qqqqqqqqqqqq"}"#));
    assert!(er.code == ErrorCode::UnknownOp && !er.message.contains("nearest"), "{er}");
}

/// A refusal for an unknown field says which field it was, beside what is taken there (review
/// 3, finding 2: "a raise as slab takes: thickness" left the reader to find their stranger), in
/// the message alone: a raise, a form's `args`, a shape, a part and the recipe.
#[test]
fn an_unknown_field_is_named_in_its_refusal() {
    let part = |extra: &str| format!(r#"{{ "name": "t", "parts": [ {{ "name": "p", "material": "stone", "shape": {{"op": "box", "size": [1, 1, 1]}}{extra} }} ] }}"#);
    for (text, stranger, takes) in [
        (recipe(r#"{"op": "form", "form": "circle", "raise": {"as": "slab", "thickness": 0.1, "rise": 1}}"#), "'rise'", "thickness"),
        (recipe(r#"{"op": "form", "form": "sphere", "args": {"radius": 1, "girth": 2}}"#), "'girth'", "radius"),
        (recipe(r#"{"op": "box", "size": [1, 1, 1], "colour": [1, 0, 0]}"#), "'colour'", "size"),
        (part(r#", "colour": [1, 0, 0]"#), "'colour'", "material"),
        (r#"{ "name": "t", "colour": 1, "parts": [] }"#.to_string(), "'colour'", "parts"),
    ] {
        let er = refused(&text);
        assert!(er.code == ErrorCode::UnknownField, "{er}");
        assert!(er.message.contains(&format!("{stranger} is not")) && er.message.contains(takes), "{er}");
    }
}

/// A model's finest level as the shape library's mesh (points told apart by their bits, each
/// triangle a face), so that the library's checks read it.
fn as_library_mesh(l: &specula_model::MeshData) -> specula_formae::Mesh {
    let mut id: BTreeMap<[u32; 3], u32> = BTreeMap::new();
    let mut points = Vec::new();
    let map: Vec<u32> = l
        .positions
        .iter()
        .map(|p| {
            let n = id.len() as u32;
            *id.entry(p.map(f32::to_bits)).or_insert_with(|| {
                points.push(p.map(f64::from));
                n
            })
        })
        .collect();
    let faces = l.indices.chunks(3).map(|t| specula_formae::Face { verts: t.iter().map(|&i| map[i as usize]).collect(), surface: 0, normals: None }).collect();
    specula_formae::Mesh { points, faces, surfaces: vec![specula_formae::Surface { name: "t".into(), smooth: false, radius: None }], chord_error: 0.0 }
}

/// Each body of a mesh (faces joined by shared points) as a mesh of its own.
fn bodies_of(m: &specula_formae::Mesh) -> Vec<specula_formae::Mesh> {
    let mut up: Vec<usize> = (0..m.points.len()).collect();
    fn root(up: &mut [usize], mut x: usize) -> usize {
        while up[x] != x {
            up[x] = up[up[x]];
            x = up[x];
        }
        x
    }
    for f in &m.faces {
        for v in &f.verts[1..] {
            let (a, b) = (root(&mut up, f.verts[0] as usize), root(&mut up, *v as usize));
            up[a] = b;
        }
    }
    let mut by: BTreeMap<usize, Vec<specula_formae::Face>> = BTreeMap::new();
    for f in &m.faces {
        by.entry(root(&mut up, f.verts[0] as usize)).or_default().push(f.clone());
    }
    by.into_values().map(|faces| specula_formae::Mesh { faces, ..m.clone() }).collect()
}

/// The cases the pictures of the shape library's vessels showed as a goblet whose stem missed
/// its foot and as red specks (lane f8's picture check): built through a recipe, the finest
/// level is one body per part, every body within the weld's 10 µm of another or in it, no face
/// turned in (the library's fold check, each part alone), and every corner's normal on its
/// triangle's outer side. (The stem met its foot in the frames too, where the camera put the
/// foot's centre; the red was the clay view reading a normal that leans past an outline as
/// one turned in: crates/specula-gpu/shaders/form.glsl.)
#[test]
fn the_pictured_vessels_build_whole_with_their_normals_outward() {
    let one = |form: &str, args: &str| format!(r#"{{"op": "form", "form": "{form}", "args": {args}}}"#);
    for (what, parts) in [
        ("the goblet", vec![one("goblet", "{}")]),
        ("the goblet with a long stem", vec![one("goblet", r#"{"stem_ratio": 0.5, "foot_ratio": 0.8}"#)]),
        ("the bell at crown 1.2", vec![one("bell", r#"{"crown_ratio": 1.2}"#)]),
        ("the cup at profile 4", vec![one("cup", r#"{"profile": 4, "rim_ratio": 0.8, "base_ratio": 0.6, "part": 0}"#), one("cup", r#"{"profile": 4, "rim_ratio": 0.8, "base_ratio": 0.6, "part": 1}"#)]),
        ("the bowl on a foot-ring", vec![one("bowl", r#"{"stand": 2}"#)]),
    ] {
        // Each part alone: one body, nothing turned in.
        for p in &parts {
            let m = try_make(&recipe(p)).unwrap_or_else(|er| panic!("{what}: {er}"));
            sound(&m, what);
            let lib = as_library_mesh(&m.lods[0]);
            assert_eq!(bodies_of(&lib).len(), 1, "{what}: a part in more than one body");
            let folds = lib.face_turned_in();
            assert!(folds.holds() && folds.diagnostic_clean(), "{what}: the fold check: {folds:?}");
        }
        // The parts together: every body meets another, and every normal is outward.
        let list: Vec<String> = parts.iter().enumerate().map(|(i, p)| format!(r#"{{ "name": "p{i}", "material": "stone", "shape": {p} }}"#)).collect();
        let m = try_make(&format!(r#"{{ "name": "t", "parts": [ {} ] }}"#, list.join(", "))).unwrap_or_else(|er| panic!("{what}: {er}"));
        let l = &m.lods[0];
        let bodies = bodies_of(&as_library_mesh(l));
        assert_eq!(bodies.len(), parts.len(), "{what}");
        for (i, a) in bodies.iter().enumerate() {
            let used: Vec<[f64; 3]> = a.faces.iter().flat_map(|f| f.verts.iter().map(|&v| a.points[v as usize])).collect();
            for (j, b) in bodies.iter().enumerate().filter(|(j, _)| *j != i) {
                let meets = used.iter().any(|p| b.contains(*p) || b.distance(*p) <= 1e-5);
                assert!(meets, "{what}: body {i} stands apart from body {j}");
            }
        }
        for t in l.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| l.positions[t[k] as usize]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let f = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            for &k in t {
                let n = l.normals[k as usize];
                assert!(n[0] * f[0] + n[1] * f[1] + n[2] * f[2] > 0.0, "{what}: a corner's normal {n:?} against its triangle");
            }
        }
    }
}

/// A form refused by a rule between its lengths says the nearest value of the number that passes.
#[test]
fn a_refusal_between_lengths_says_the_nearest_that_passes() {
    let er = refused(&recipe(r#"{"op": "form", "form": "tumbler", "args": {"wall": 0.05}}"#));
    assert!(er.message.contains("wall_fills_the_vessel") && er.message.contains("The nearest that builds at detail "), "{er}");
}

/// Review 1 of stage 5, finding 1: a plane figure raised, refused by its own rule between its
/// lengths (an astragal narrower than its bead), names the value of the number that builds, as a
/// solid's refusal does, and that value builds raised.
#[test]
fn a_raised_figures_refusal_says_the_nearest_that_builds() {
    let er = refused(&recipe(r#"{"op": "form", "form": "astragal", "args": {"width": 0.005, "height": 0.03}, "detail": 24, "raise": {"as": "slab", "thickness": 0.2}}"#));
    let (_, after) = er.message.split_once("each moved alone: ").unwrap_or_else(|| panic!("no suggestion: {er}"));
    let (k, v) = after.split_once(' ').unwrap();
    let v: f64 = v.split([',', ' ']).next().unwrap().parse().unwrap();
    let other = if k == "width" { r#""height": 0.03"# } else { r#""width": 0.005"# };
    let text = format!(r#"{{"op": "form", "form": "astragal", "args": {{"{k}": {v}, {other}}}, "detail": 24, "raise": {{"as": "slab", "thickness": 0.2}}}}"#);
    assert!(try_make(&recipe(&text)).is_ok(), "{k} = {v} refused again");
}

/// Review 1 of stage 5, finding 1: a profile a form takes and refuses at its defaults, where no
/// one number moved alone mends it (a rounded mug: its rim and its base both 1, and the girth
/// must be wider than both), names the two to move together, with values that build together
/// through the modeller.
/// A refusal a single parameter does not mend (for a mug of `profile = 4`, its belly's widest is
/// past its rim and its base alike) names a pair of parameters moved together, and the same form
/// with both set builds at that detail.
#[test]
fn a_refusal_two_numbers_mend_names_both() {
    let er = refused(&recipe(r#"{"op": "form", "form": "mug", "args": {"profile": 4}, "detail": 32}"#));
    let (_, after) = er.message.split_once("moved together, these build at detail 32: ").unwrap_or_else(|| panic!("no pair named: {er}"));
    let mut it = after.split(", ").map(|kv| {
        let (k, v) = kv.split_once(' ').unwrap();
        (k.to_string(), v.parse::<f64>().unwrap())
    });
    let ((a, x), (b, y)) = (it.next().unwrap(), it.next().unwrap());
    assert_eq!((a.as_str(), b.as_str()), ("rim_ratio", "base_ratio"), "{er}");
    let text = format!(r#"{{"op": "form", "form": "mug", "args": {{"profile": 4, "{a}": {x}, "{b}": {y}}}, "detail": 32}}"#);
    assert!(try_make(&recipe(&text)).is_ok(), "{a} = {x} with {b} = {y} refused again");
}

/// A raise past its events through the modeller (review of 2026-11-24, findings 1 to 3): its
/// work is bounded by the model's budget and charged to it, building or refusing; a refusal says
/// its cause; under the modeller's floor a heart takes every soft edge an agent asks for at
/// details 64 and 128, from a millimetre and a half up, as it does without the floor.
#[test]
fn a_raise_past_its_events_is_bounded_charged_and_kept_apart() {
    let shape = |form: &str, a: &str, raise: &str, detail: u32| recipe(&format!(r#"{{"op": "form", "form": "{form}", "args": {a}, "detail": {detail}, "raise": {raise}}}"#));
    let crescent = args(&[("radius", 0.15), ("cut", 0.135), ("offset", 0.075)]);
    let cases = [
        ("lune", crescent.clone(), r#"{"as": "pillow", "thickness": 0.015, "rise": 0.015, "inset": 0.03}"#.to_string(), 256),
        ("gear", args(&[("root", 0.04009)]), r#"{"as": "bevelled", "thickness": 0.11, "width": 0.05, "round": true, "both": true}"#.to_string(), 256),
        ("gear", args(&[("teeth", 200.0)]), r#"{"as": "pillow", "thickness": 0.05, "rise": 0.05, "inset": 0.01}"#.to_string(), 256),
        ("star", args(&[("points", 100.0), ("inner", 0.3)]), r#"{"as": "pillow", "thickness": 0.05, "rise": 0.02, "inset": 0.02}"#.to_string(), 256),
    ];
    for (form, a, raise, d) in &cases {
        match try_make(&shape(form, a, raise, *d)) {
            Ok(m) => {
                sound(&m, form);
                assert!(m.extras.work > 0 && m.extras.work <= specula_model::work::MAX_BUILD, "{form}: {}", m.extras.work);
            }
            Err(er) => assert!(matches!(er.code, ErrorCode::Limit | ErrorCode::Geometry) && !er.message.is_empty(), "{form} {raise}: {er}"),
        }
    }
    // The review's heart: 1.5 mm built, 1.87 refused, 2.24 built, 2.6 refused, 3.3 built; now
    // every inset builds at 64 and 128, and so does the 30 mm pillow refused at 128.
    for d in [64u32, 128] {
        for i in [0.0015, 0.0018675, 0.00224, 0.0026, 0.0033, 0.006, 0.012, 0.03] {
            let text = shape("heart", &args(&[("width", 0.3)]), &format!(r#"{{"as": "pillow", "thickness": 0.02, "rise": 0.02, "inset": {i}}}"#), d);
            let m = try_make(&text).unwrap_or_else(|er| panic!("heart pillow {i} at {d}: {er}"));
            sound(&m, "heart");
        }
    }
    // Past its middle: refused as a geometry fault, with the middle named.
    let er = refused(&shape("heart", &args(&[("width", 0.3)]), r#"{"as": "pillow", "thickness": 0.02, "rise": 0.02, "inset": 0.2}"#, 64));
    assert!(er.code == ErrorCode::Geometry && er.message.contains("inset_past_middle") && er.message.contains("middle"), "{er}");
}
