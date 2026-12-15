//! Facets through the modeller (review 2 of stage 4, finding 1): only a form faceted by what it
//! is (`specula_formae::Form::faceted`) is shaded flat whatever the recipe's default smooth angle;
//! every other form is shaded by the smooth angle exactly as it was before the facet tag existed,
//! byte for byte; at the defaults and one drawn set, no two faces within a degree of each other
//! crease; facets a few degrees apart stay apart; a part's own `smooth_angle` wins over the tag.

use std::collections::BTreeMap;

use specula_formae::{forms, params_of, Built, Found, Kind, Spec};
use specula_model::{build, BuildParams, Model, Style};

fn style() -> Style {
    Style::parse(r##"{ "style": "t", "palette": { "dark": "#202020" }, "materials": { "stone": { "color": "#8c96a3", "roughness": 0.8 } } }"##).unwrap()
}

/// A model of one part whose shape is `shape`; `top` is put first in the recipe (its smooth angle,
/// say) and `part` in the part.
fn make(shape: &str, top: &str, part: &str) -> Option<Model> {
    let s = style();
    let lib = BTreeMap::new();
    let text = format!(r#"{{ "name": "t", {top}"parts": [ {{ "name": "p", "material": "stone", {part}"shape": {shape} }} ] }}"#);
    build(&text, &BuildParams { library: Some(&lib), ..BuildParams::new(&s) }).ok()
}

/// The shape of a form by name: a solid as itself, a plane figure raised as a slab 5 cm thick.
fn shape_of(name: &str, kind: Kind, args: &str) -> Option<String> {
    match kind {
        Kind::Solid => Some(format!(r#"{{"op": "form", "form": "{name}", "args": {args}}}"#)),
        Kind::Plane => Some(format!(r#"{{"op": "form", "form": "{name}", "args": {args}, "raise": {{"as": "slab", "thickness": 0.05}}}}"#)),
        _ => None,
    }
}

/// Every level's positions, normals and indices, hashed (the digest the pins were made with at
/// 939185c7).
fn digest(m: &Model) -> u64 {
    let mut v = Vec::new();
    for l in &m.lods {
        for p in &l.positions {
            for x in p {
                v.extend(x.to_bits().to_le_bytes());
            }
        }
        for n in &l.normals {
            for x in n {
                v.extend(x.to_bits().to_le_bytes());
            }
        }
        for i in &l.indices {
            v.extend(i.to_le_bytes());
        }
        v.extend(u32::MAX.to_le_bytes());
    }
    specula_core::hash::hash_bytes(&v)
}

/// Pairs of normals at one position of the finest level under one degree apart (a seam: two
/// faces shaded as two surfaces where they are one), and the least angle of any pair.
fn seams(m: &Model) -> (usize, f64) {
    let l = &m.lods[0];
    let mut by: BTreeMap<[u32; 3], Vec<[f32; 3]>> = BTreeMap::new();
    for (p, n) in l.positions.iter().zip(&l.normals) {
        by.entry(p.map(f32::to_bits)).or_default().push(*n);
    }
    let (mut under, mut least) = (0, 180.0f64);
    for ns in by.values() {
        for i in 0..ns.len() {
            for j in i + 1..ns.len() {
                let d = f64::from(ns[i][0] * ns[j][0] + ns[i][1] * ns[j][1] + ns[i][2] * ns[j][2]).clamp(-1.0, 1.0);
                let ang = specula_core::dmath::acos_f64(d).to_degrees();
                least = least.min(ang);
                if ang < 1.0 {
                    under += 1;
                }
            }
        }
    }
    (under, least)
}

/// Whether every corner of every triangle carries that triangle's own normal.
fn flat_shaded(m: &Model) -> bool {
    let l = &m.lods[0];
    l.indices.chunks(3).all(|t| {
        let [a, b, c] = [0, 1, 2].map(|k| l.positions[t[k] as usize]);
        let n = [(b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]), (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]), (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        t.iter().all(|&i| {
            let v = l.normals[i as usize];
            (v[0] * n[0] + v[1] * n[1] + v[2] * n[2]) / len > 0.9999
        })
    })
}

fn lcg(s: &mut u64) -> f64 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*s >> 11) as f64 / (1u64 << 53) as f64
}

/// A form's arguments as JSON: none (`set` 0), or the `set`th set drawn over its ranges from a
/// seed of its name (the lane's probe draws the same).
fn drawn(found: Found, set: usize) -> String {
    let params = params_of(&found);
    let mut seed = found.form.name.bytes().fold(0xcbf29ce484222325u64, |a, b| (a ^ u64::from(b)).wrapping_mul(0x100000001b3));
    let mut given = Vec::new();
    for _ in 0..set {
        given = params
            .iter()
            .map(|p| {
                let u = lcg(&mut seed);
                let v = if p.integer {
                    (p.min + specula_core::dmath::floor_f64(u * ((p.max - p.min).min(12.0) + 1.0))).min(p.max)
                } else if p.min > 0.0 && p.max / p.min > 100.0 {
                    specula_core::dmath::exp_f64(specula_core::dmath::ln_f64(p.default) + (u - 0.5) * 3.0).clamp(p.min, p.max)
                } else {
                    p.min + (p.max - p.min) * u
                };
                format!("\"{}\": {v:?}", p.name)
            })
            .collect();
    }
    format!("{{{}}}", given.join(", "))
}

/// Every form that is not faceted makes the same model, byte for byte, as at 939185c7 (the
/// working line before the facet tag), at its defaults, at the recipe's default smooth angle and
/// at 60 (`PINS`, made there by the lane's probe: every level's positions, normals and indices).
/// A form whose model changes on purpose has its pin made again, and says why in its commit.
#[test]
fn every_form_not_faceted_is_shaded_as_before_the_tag() {
    for &(name, at30, at60) in PINS {
        let f = specula_formae::form(name).unwrap_or_else(|| panic!("{name}: no longer a form"));
        assert!(!f.faceted(), "{name} is faceted now: its pin goes");
        let shape = shape_of(name, f.kind, "{}").unwrap();
        for (top, want) in [("", at30), (r#""smooth_angle": 60, "#, at60)] {
            let got = make(&shape, top, "").map_or(0, |m| digest(&m));
            assert_eq!(got, want, "{name} ({top}): its model changed from pinned QEM digest");
        }
    }
    assert_eq!(PINS.len(), 110);
}

/// No form's model, at its defaults and at one drawn set of arguments (set 0 and set 1, no more),
/// solid or raised as a slab, at the recipe's default smooth angle or at 60, has two normals under
/// a degree apart at one position: the tangent joins a facet tag once cut (a raised stadium's
/// walls into its ends, a rounded box's faces into its rounds, an arch's legs into its arch) are
/// one surface. The spindle at 60 is held apart: its tips' fans were split so at 939185c7.
///
/// This does not hold over more draws or other raises, and is not claimed to: the modeller's
/// smoothing (each corner takes the faces within the angle of its own, so a fan of faces turning
/// past it gives each corner its own normal) makes such pairs, 0.007 to 0.997 degrees apart, in
/// 173 models of older forms over five drawn sets (bevelled, bevelled-and-rounded and pillow
/// raises of 33 plane figures; the ellipsoid, the bicone and the spindle at some arguments), the
/// same 173 at 939185c7; and in 52 of stage 4's own raises (FORMAE.md, "Facets"). The facet tag
/// adds none; mending the smoothing would change older bytes, and is not done.
fn check_no_two_faces_within_a_degree_crease_part(part: usize, parts: usize) {
    let mut models = 0;
    for (idx, f) in forms().iter().enumerate() {
        if idx % parts != part {
            continue;
        }
        for set in 0..2 {
            let found = Found { form: f, alias: None };
            let args = drawn(found, set);
            let Some(shape) = shape_of(f.name, f.kind, &args) else { continue };
            for top in ["", r#""smooth_angle": 60, "#] {
                let Some(m) = make(&shape, top, "") else { continue };
                models += 1;
                if f.name == "spindle" && !top.is_empty() {
                    continue;
                }
                let (under, least) = seams(&m);
                assert_eq!(under, 0, "{} {args} ({top}): {under} pairs of normals under a degree apart at one position (least {least:.3} degrees)", f.name);
            }
        }
    }
    assert!(models > 500 / parts, "{models} models in shard {part}/{parts}");
}

#[test]
fn no_two_faces_within_a_degree_crease_0() { check_no_two_faces_within_a_degree_crease_part(0, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_1() { check_no_two_faces_within_a_degree_crease_part(1, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_2() { check_no_two_faces_within_a_degree_crease_part(2, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_3() { check_no_two_faces_within_a_degree_crease_part(3, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_4() { check_no_two_faces_within_a_degree_crease_part(4, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_5() { check_no_two_faces_within_a_degree_crease_part(5, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_6() { check_no_two_faces_within_a_degree_crease_part(6, 8); }
#[test]
fn no_two_faces_within_a_degree_crease_7() { check_no_two_faces_within_a_degree_crease_part(7, 8); }

/// A faceted mesh's vertices in the modeller: each point once for each plane its faces lie in
/// (faces in one plane, as the stella octangula's pairs of triangles, share their corners; planes
/// told apart by their unit normals to 1e-4).
fn corners(mesh: &specula_formae::Mesh) -> usize {
    let mut keys = std::collections::BTreeSet::new();
    for face in &mesh.faces {
        let p = |k: usize| mesh.points[face.verts[k] as usize];
        let (a, b, c) = (p(0), p(1), p(2));
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let plane = n.map(|x| specula_core::dmath::round_f64(x / l * 1e4) as i64);
        for &i in &face.verts {
            keys.insert((i, plane));
        }
    }
    keys.len()
}

/// The faceted forms (`Form::faceted`) are the polyhedra of four families and three others. Each
/// is shaded flat at the recipe's default smooth angle, at 60 and at 120: every corner carries its
/// face's normal, so its vertices are its faces' corners, each point once a plane (the count
/// FORMAE.md gives). A part's own smooth angle takes the facets off; the recipe's does not.
#[test]
fn a_faceted_form_is_flat_unless_its_part_says() {
    use specula_formae::Family;
    let faceted: Vec<&str> = forms().iter().filter(|f| f.faceted()).map(|f| f.name).collect();
    assert_eq!(faceted.len(), 40, "{faceted:?}");
    for f in forms().iter().filter(|f| f.faceted()) {
        assert!(matches!(f.family, Family::Platonic | Family::Archimedean | Family::Catalan | Family::Stellated) || specula_formae::FACETED_NAMES.contains(&f.name), "{}", f.name);
        let found = Found { form: f, alias: None };
        for set in 0..3 {
            let args = drawn(found, set);
            let shape = shape_of(f.name, f.kind, &args).unwrap();
            for top in ["", r#""smooth_angle": 60, "#, r#""smooth_angle": 120, "#] {
                let Some(m) = make(&shape, top, "") else { continue };
                assert!(flat_shaded(&m), "{} {args} ({top}): a corner's normal is not its face's", f.name);
                assert_eq!(seams(&m).0, 0, "{} {args} ({top})", f.name);
                if set == 0 {
                    let Ok(Built::Mesh(mesh)) = Spec::of(found, &[]).unwrap().build(specula_formae::DETAIL_DEFAULT) else { panic!("{}", f.name) };
                    assert_eq!(m.lods[0].positions.len(), corners(&mesh), "{}: the modeller's vertices are not its faces' corners", f.name);
                }
            }
        }
    }
    // The cut stone, the crystal and the chamfered box at their defaults: FORMAE.md's numbers.
    for (name, want) in COUNTS {
        let m = make(&format!(r#"{{"op": "form", "form": "{name}"}}"#), "", "").unwrap();
        let Ok(Built::Mesh(lib)) = Spec::of(Found { form: specula_formae::form(name).unwrap(), alias: None }, &[]).unwrap().build(specula_formae::DETAIL_DEFAULT) else { panic!("{name}") };
        assert_eq!((lib.points.len(), lib.faces.len(), m.lods[0].positions.len(), m.lods[0].indices.len() / 3), *want, "{name}: library points, faces; modeller's vertices, triangles");
    }
    // Facets a few degrees apart stay apart (review 3 of stage 4, finding 2: the draws above never
    // reach a gem's 64 sides, whose girdle facets are 5.6 degrees apart, so a tag that kept facets
    // only 10 degrees apart passed them): each corner once a plane, exactly.
    for (name, args, want) in FINE {
        let m = make(&format!(r#"{{"op": "form", "form": "{name}", "args": {args}}}"#), "", "").unwrap();
        let Ok(Built::Mesh(lib)) = Spec::new(name, Some(Kind::Solid), &json_args(args)).unwrap().build(specula_formae::DETAIL_DEFAULT) else { panic!("{name}") };
        assert!(flat_shaded(&m), "{name} {args}: a corner's normal is not its face's");
        assert_eq!((m.lods[0].positions.len(), corners(&lib)), (*want, *want), "{name} {args}: the modeller's vertices, its faces' corners");
    }
    let gem = make(r#"{"op": "form", "form": "gem"}"#, "", "").unwrap();
    let smoothed = make(r#"{"op": "form", "form": "gem"}"#, "", r#""smooth_angle": 60, "#).unwrap();
    assert!(!flat_shaded(&smoothed), "a part's own smooth angle left the gem faceted");
    assert!(smoothed.lods[0].positions.len() < gem.lods[0].positions.len());
    assert!(flat_shaded(&make(r#"{"op": "form", "form": "gem"}"#, r#""smooth_angle": 60, "#, "").unwrap()), "the recipe's smooth angle smoothed the gem");
    // A round form is still smooth, and a part's smooth angle on a form that is not faceted is
    // the smooth angle as it always was.
    let rc = make(r#"{"op": "form", "form": "rounded_cylinder"}"#, "", "").unwrap();
    assert!(!flat_shaded(&rc), "the rounded cylinder's round is shaded flat");
    assert_eq!(digest(&rc), digest(&make(r#"{"op": "form", "form": "rounded_cylinder"}"#, "", r#""smooth_angle": 30, "#).unwrap()));
}

/// The tangent joins of review 2 and a polygon of many sides, each as at 939185c7 (their counts
/// there; their bytes are in `PINS` where they are a form's defaults): at 60, no seam, and a
/// prism of 64 sides or a 48-gon raised is smooth round its side.
#[test]
fn tangent_joins_and_many_sides_follow_the_smooth_angle() {
    for (shape, verts) in [
        (r#"{"op": "form", "form": "stadium", "raise": {"as": "slab", "thickness": 0.05}}"#, 264),
        (r#"{"op": "form", "form": "rounded_rectangle", "raise": {"as": "slab", "thickness": 0.05}}"#, 272),
        (r#"{"op": "form", "form": "round_arch", "raise": {"as": "slab", "thickness": 0.05}}"#, 144),
        (r#"{"op": "form", "form": "rounded_box"}"#, 6536),
        (r#"{"op": "form", "form": "prism", "args": {"sides": 64}}"#, 256),
        (r#"{"op": "form", "form": "regular_polygon", "args": {"sides": 48}, "raise": {"as": "slab", "thickness": 0.05}}"#, 192),
    ] {
        let m = make(shape, r#""smooth_angle": 60, "#, "").unwrap();
        assert_eq!((m.lods[0].positions.len(), seams(&m).0), (verts, 0), "{shape}");
    }
}

/// The faceted forms outside the polyhedra at their defaults: (name, (library points, library
/// faces, the modeller's vertices, its triangles)).
type Counts = (usize, usize, usize, usize);
const COUNTS: &[(&str, Counts)] = &[("gem", (25, 33, 112, 46)), ("crystal", (14, 18, 60, 24)), ("chamfered_box", (24, 26, 96, 44))];

/// Faceted forms whose facets meet at a few degrees: (name, arguments, the modeller's vertices).
const FINE: &[(&str, &str, usize)] = &[("gem", r#"{"sides": 64, "table_ratio": 0.5}"#, 896), ("crystal", r#"{"sides": 24}"#, 240)];

/// `FINE`'s arguments as pairs (numbers only, as they are written there).
fn json_args(args: &str) -> Vec<(&str, f64)> {
    args.trim_matches(|c| c == '{' || c == '}')
        .split(',')
        .map(|kv| {
            let (k, v) = kv.split_once(':').unwrap();
            (k.trim().trim_matches('"'), v.trim().parse().unwrap())
        })
        .collect()
}

/// Each form that is not faceted: (name, digest at the recipe's default smooth angle, digest at 60).
/// Re-pinned on 2026-12-12 after Wave 3A upgraded `lod.rs` from grid clustering to Garland-Heckbert
/// QEM edge-collapse simplification + thin-axis bounds guard (LOD0 shading unchanged; multi-LOD
/// curved/high-vertex forms now carry QEM LOD1/LOD2).
const PINS: &[(&str, u64, u64)] = &[
    ("triangle_sss", 0xe5530f3e4d9c0210, 0xe5530f3e4d9c0210),
    ("triangle_sas", 0x8634040e8f691135, 0x8634040e8f691135),
    ("triangle", 0xbbeca9c1faf83e33, 0xbbeca9c1faf83e33),
    ("rectangle", 0xef8d57cff3ca996a, 0xef8d57cff3ca996a),
    ("parallelogram", 0x32f77c9100425fbf, 0x526b122ef534b257),
    ("rhombus", 0xa42d6a1c2eb50907, 0xa42d6a1c2eb50907),
    ("kite", 0xd7878f74f11f81f1, 0xd7878f74f11f81f1),
    ("dart", 0xeefaa200d8940a81, 0xeefaa200d8940a81),
    ("trapezium", 0x779fa07fe374aeca, 0x779fa07fe374aeca),
    ("regular_polygon", 0x509a988b1a70f38f, 0xed5168f4ecb0474e),
    ("star", 0x7eaaa550e647dc15, 0x7c7a387c5b8c759c),
    ("star_polygon", 0x877b29da38ac29c7, 0x877b29da38ac29c7),
    ("cross", 0x5067d523c1b560a2, 0x5067d523c1b560a2),
    ("saltire", 0xc75a623b6862db8a, 0xc75a623b6862db8a),
    ("arrow", 0xd8676d748764ff24, 0xd8676d748764ff24),
    ("double_arrow", 0x44783b89330625d9, 0x49b580cc82b2ca20),
    ("chevron", 0x494ae7bad724ea5c, 0x1aff555e72331121),
    ("shield", 0x1984648f5624aeff, 0x0b5767902976823c),
    ("l_section", 0xf20d38fad52e5972, 0xf20d38fad52e5972),
    ("t_section", 0x73de266386407ecb, 0x73de266386407ecb),
    ("u_section", 0x49e3670080693051, 0x49e3670080693051),
    ("h_section", 0xe7197fcfa87ea4e4, 0xe7197fcfa87ea4e4),
    ("z_section", 0x7d8a2e12ab3aa12c, 0x7d8a2e12ab3aa12c),
    ("frame", 0xec39e85d21119c2f, 0xec39e85d21119c2f),
    ("polygon_ring", 0x871409f0b5049e7b, 0xaa405b0fc4e5c3d3),
    ("gear", 0xce4ae9647243aa5e, 0xa452b203282730de),
    ("sawtooth_band", 0xf05a750025175f3f, 0xe9d741fd31b03ae8),
    ("battlement_band", 0xc3091bc3dab41b5b, 0x7075317e51aaafeb),
    ("circle", 0xafb13688564e3221, 0x2d5dfaa4f057b358),
    ("semicircle", 0xb1be328886b1b491, 0x76f3e617af6df4ce),
    ("sector", 0x21ac5af485e89a9b, 0x2b51a28a3aa5e6fe),
    ("circular_segment", 0x842e946fd1e0c356, 0x573316d298760996),
    ("annulus", 0xd97b4767393867ef, 0x449c94785b0280b2),
    ("annular_sector", 0x243dc07b2157432d, 0x9b6d778f12c2b8fe),
    ("lune", 0x5e750a24bc84e728, 0xfd1cadd55d364c88),
    ("lens", 0x7e15aa52532ada62, 0x55a88eb7cc9ae55f),
    ("stadium", 0x95ec0c8d47db5427, 0x95ec0c8d47db5427),
    ("rounded_rectangle", 0xd214e5ef51d2d06a, 0x7dafab9b4be76972),
    ("ellipse", 0xbc08dd8e6c67b540, 0x9e880eedba8eb8be),
    ("superellipse", 0xda37c383f5125a1a, 0x57307918b5943d3f),
    ("moss_egg", 0xd066b3e723b24ac2, 0x66f3c0dc34c5cf21),
    ("oval", 0x4fbcb9a2d0e4d8a5, 0x8d91205f4a9fd46e),
    ("ovoid", 0xdb7d6c2569c4427b, 0x1c021db0f2721f7b),
    ("teardrop", 0xe8093aeadff661c1, 0xcdf92df4ec47179c),
    ("heart", 0xaa0133ef284a9e21, 0xfb526d01c66ba313),
    ("round_arch", 0x448f13bcee6688d0, 0x16c61846b7e15818),
    ("pointed_arch", 0x9574fbee82237836, 0x80532ddecc0e92eb),
    ("horseshoe_arch", 0x5c9904d54ed66b34, 0x9a206cfef9d4f88d),
    ("ogee_arch", 0xdc6c29876686e52a, 0x4d6fa8941adfa5f6),
    ("keyhole", 0xfdc3aa05c19569ad, 0xc7f86052a690612f),
    ("reuleaux_polygon", 0x9a93393f97e30cf7, 0x4adc2157c8e5ae1c),
    ("foil", 0xaaded61544fc8dab, 0x21dd0563c80743a0),
    ("flower", 0x52c6376e001a964a, 0x9e3628fd4dbd25f0),
    ("limacon", 0x9df57bfcf27e8608, 0x9df57bfcf27e8608),
    ("epicycloid", 0x4f79a33903d07171, 0x71145e25a6b5e889),
    ("hypocycloid", 0x903f2b4f75a99e0e, 0x903f2b4f75a99e0e),
    ("superformula", 0xba96cc1b80341266, 0x74a7bfb06706b662),
    ("zigzag_band", 0x1cb01c2c34824bc3, 0x3b10290d5aa07d42),
    ("elliptical_arc_band", 0x1f05ce6b1b54c450, 0xe31db5ef5396f671),
    ("parabola_band", 0xbe2c3676c4841f9b, 0xd479a5de79d1b773),
    ("catenary_band", 0x2a4aa23b4f3e2770, 0x4f120a41af14c3d7),
    ("sine_band", 0x556174d0a84fe265, 0xbb1ff99a842eccb2),
    ("archimedean_spiral_band", 0x479fec6c09a282d1, 0x0a1f24f1cbbaa52b),
    ("logarithmic_spiral_band", 0xd8665d7cdf9f8c53, 0x9ce2cbd8ecd29a9c),
    ("involute_band", 0x9de31238a2854014, 0x51e17f469d7ee66b),
    ("box", 0xfbb46f658a94fee2, 0xfbb46f658a94fee2),
    ("wedge", 0xd844c3d3e0297a8a, 0xd844c3d3e0297a8a),
    ("prism", 0xdba2521f86da3748, 0x014977d598cbf2d4),
    ("antiprism", 0x2b5aff751f2690bd, 0x7777a7a97255fb6c),
    ("pyramid", 0x44e8bdc8f667f784, 0xeafb4f33cff99699),
    ("pyramid_frustum", 0x2ca8e83137cf402d, 0x2ca8e83137cf402d),
    ("bipyramid", 0x5258ca8060009196, 0x9b26afdaeed71054),
    ("trapezohedron", 0xb8785edb292a170d, 0xaf94093a64c021e5),
    ("star_prism", 0x4fc916d7661ebd1e, 0xda2a00a14f820bbf),
    ("sphere", 0x3d5d70e364bb5815, 0x3d5d70e364bb5815),
    ("icosphere", 0xe7138cf7626bde4b, 0xe7138cf7626bde4b),
    ("cube_sphere", 0xde68fa2189a6bbcd, 0xde68fa2189a6bbcd),
    ("ellipsoid", 0xfe0f13ad89eda2af, 0xfe0f13ad89eda2af),
    ("hemisphere", 0x04731d0f8ec3f397, 0x04731d0f8ec3f397),
    ("spherical_cap", 0x42a0c68c8dd5bc78, 0x42a0c68c8dd5bc78),
    ("spherical_segment", 0x98177db0816f2c43, 0x5872fff8422d6d66),
    ("spherical_wedge", 0x5cfc95347d2f5d90, 0x5cfc95347d2f5d90),
    ("cylinder", 0xdacba186267118f8, 0x78770b0bae403fb4),
    ("elliptic_cylinder", 0x1e94c0159b8175dc, 0xcbff83bbfe4a457e),
    ("cylinder_sector", 0x673b79d4792fc883, 0x21eea46554585496),
    ("tube", 0x170c42d1a8a54271, 0x170c42d1a8a54271),
    ("cone", 0x768de1bcad2993a1, 0xa018fe554d0d0b54),
    ("frustum", 0x2a4ca7274d861421, 0x4fc80da86ac79e69),
    ("bicone", 0x5622dcf25267bae6, 0x9a60d94bb888580c),
    ("capsule", 0x00663b48b51fbd9c, 0x00663b48b51fbd9c),
    ("torus", 0xa178d9c01834af32, 0xa178d9c01834af32),
    ("torus_sector", 0x2edac3cbfe7a6c00, 0x2edac3cbfe7a6c00),
    ("elliptic_torus", 0xde932db789eeb217, 0x88972abe500bc5ef),
    ("biconvex_lens", 0x4c57c130655ec454, 0x4c57c130655ec454),
    ("spindle", 0xeaf1c228426b8006, 0x95447bedd59fd216),
    ("barrel", 0x8e35891a9cf2140b, 0x8e35891a9cf2140b),
    ("hourglass", 0x56898dbc94365f26, 0xb113e446c6346c04),
    ("egg_of_revolution", 0x1086abc9f1a32f13, 0x1086abc9f1a32f13),
    ("teardrop_of_revolution", 0x3c5400c2095ebf64, 0x1a70b988f1760ebf),
    ("paraboloid", 0xa927e2541f2a1f0b, 0xa927e2541f2a1f0b),
    ("hyperboloid", 0xdfa7b20ca3555c96, 0x32473dd79f1f2936),
    ("superellipsoid", 0x9767f6a3c959d64b, 0x9767f6a3c959d64b),
    ("rounded_box", 0x4a58092d18db1cdd, 0x4a58092d18db1cdd),
    ("dome", 0x8f19dc8ee952f33f, 0x8f19dc8ee952f33f),
    ("bowl_shell", 0x7efbb3a89c67d541, 0x7efbb3a89c67d541),
    ("helix", 0x8f2e762866f3735a, 0xd0e6a3a679e6dda6),
    ("torus_knot", 0xa856309693c6b2ac, 0x06157f722f8f0483),
    ("mobius_band", 0x20a63f5a1d32e94b, 0x20a63f5a1d32e94b),
    ("steinmetz_solid", 0x3583bfaa61019721, 0x2561ca61b62adb73),
    ("round_arrow", 0xdd44344c60d73643, 0xb409fd67ee6da5f8),
];
