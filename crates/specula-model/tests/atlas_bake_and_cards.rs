//! Anatomical UV-atlas bakes (`specula_model::atlas_bake`, REALISM_SIGHT_HANDLES §2.2–2.3) on
//! real meshes from the public builders: a `homo_body`, a `homo_head` and the wolf `body_plan`.
//! - determinism: the same bits twice, and on 1 vs 4 threads
//! - 4-texel gutter dilation: exactly the texels within 4 px (Chebyshev) of an island are filled
//! - lip roughness at the mouth landmarks, anime skin has no freckles
//! - eye atlas pupil / sclera / limbus / roughness, creature fur roughness
//! - content-hash cache hits and key sensitivity

use std::sync::Arc;

use specula_corpus::{Body, Sex};
use specula_model::atlas_bake::{
    atlas_key, bake_creature_atlas, bake_eye_atlas, bake_human_skin_atlas, AtlasCache, AtlasConfig, AtlasLandmark, AtlasMesh,
    CoatKind, SkinLook, SurfaceTier,
};
use specula_model::homo::caput::{self, HeadLandmarks};
use specula_model::homo::{forma, Homo, SHAPING};
use specula_model::math3::{self, V3};
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::shape::{Shape, TAG_ORAL};
use specula_model::texgraph::TextureSet;

const SKIN: [f32; 4] = [0.80, 0.62, 0.52, 1.0];
const LIP: [f32; 4] = [0.70, 0.36, 0.36, 1.0];

fn landmarks(lm: &HeadLandmarks) -> Vec<AtlasLandmark> {
    lm.points.iter().map(|(name, p)| AtlasLandmark { name: name.clone(), pos: [p[0] as f32, p[1] as f32, p[2] as f32], radius_m: 0.0 }).collect()
}

fn cfg(threads: usize) -> AtlasConfig {
    AtlasConfig { tier: SurfaceTier::Atlas, size: 256, seed: 11, threads, ..AtlasConfig::default() }
}

fn look(lms: &[AtlasLandmark], anime: bool) -> SkinLook<'_> {
    SkinLook { landmarks: lms, skin_base: SKIN, lip_color: LIP, style_anime: anime }
}

fn texel(set: &TextureSet, uv: [f32; 2]) -> usize {
    let s = set.size as usize;
    let (x, y) = (((uv[0] * s as f32) as usize).min(s - 1), ((uv[1] * s as f32) as usize).min(s - 1));
    (y * s + x) * 4
}

/// Exact barycentric coordinates `(u, v, w)` of the closest point on triangle `(a, b, c)` to `p`.
fn closest_bary(a: V3, b: V3, c: V3, p: V3) -> [f32; 3] {
    let (ab, ac, ap) = (math3::sub(b, a), math3::sub(c, a), math3::sub(p, a));
    let (d1, d2) = (math3::dot(ab, ap), math3::dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = math3::sub(p, b);
    let (d3, d4) = (math3::dot(ab, bp), math3::dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-18);
        return [1.0 - v, v, 0.0];
    }
    let cp = math3::sub(p, c);
    let (d5, d6) = (math3::dot(ab, cp), math3::dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-18);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-18);
        return [0.0, 1.0 - w, w];
    }
    let denom = 1.0 / (va + vb + vc).max(1e-18);
    let (v, w) = (vb * denom, vc * denom);
    [1.0 - v - w, v, w]
}

/// UV of the surface point nearest `target` (closest point across all non-oral triangles,
/// handling convex ridges/edges cleanly without skipping Voronoi edge regions).
fn uv_at(shape: &Shape, uvs: &[[[f32; 2]; 3]], target: V3) -> [f32; 2] {
    let mut best = (f32::MAX, [0.0f32; 2]);
    for (t, tri) in shape.tris.iter().enumerate() {
        if shape.tags.get(t) == Some(&TAG_ORAL) {
            continue;
        }
        let [a, b, c] = tri.map(|i| shape.positions[i as usize]);
        let [u, v, w] = closest_bary(a, b, c, target);
        let closest = [0, 1, 2].map(|k| a[k] * u + b[k] * v + c[k] * w);
        let dist = math3::length(math3::sub(closest, target));
        if dist >= best.0 {
            continue;
        }
        let q = uvs[t];
        best = (dist, [q[0][0] * u + q[1][0] * v + q[2][0] * w, q[0][1] * u + q[1][1] * v + q[2][1] * w]);
    }
    assert!(best.0 < 0.004, "no surface within 4 mm of {target:?} ({} m)", best.0);
    best.1
}

fn mid(a: [f64; 3], b: [f64; 3]) -> V3 {
    [((a[0] + b[0]) * 0.5) as f32, ((a[1] + b[1]) * 0.5) as f32, ((a[2] + b[2]) * 0.5) as f32]
}

fn wolf() -> planum_data::BuiltPlanBody {
    let text = planum_data::builtin_plan("wolf").expect("built-in wolf plan");
    let data = BodyPlanData::from_json_str(text).expect("wolf plan parses");
    planum_data::build_body(&data, Some(1)).expect("wolf body builds")
}

#[test]
fn homo_body_skin_atlas_is_deterministic_on_any_thread_count() {
    let man = Homo::new(&Body::typical(Sex::Male), &SHAPING);
    let built = forma::build(&man, 1).expect("homo_body builds");
    let lms = landmarks(&built.head_landmarks);
    let mesh = AtlasMesh::of_shape(&built.body, &built.body_tri_uvs);
    let a = bake_human_skin_atlas(&mesh, &look(&lms, false), &cfg(1)).expect("bake");
    let b = bake_human_skin_atlas(&mesh, &look(&lms, false), &cfg(1)).expect("bake again");
    let c = bake_human_skin_atlas(&mesh, &look(&lms, false), &cfg(4)).expect("bake on 4 threads");
    assert_eq!(a, b, "same inputs give the same bits");
    assert_eq!(a, c, "1 and 4 threads give the same bits");
    let filled = a.base_color.chunks(4).filter(|p| p[3] == 255).count();
    assert!(filled > 256 * 256 / 5, "the body covers a fair part of its atlas ({filled} texels)");
    let mr = &a.metallic_roughness;
    assert!(mr.chunks(4).all(|p| p[2] == 0), "skin is never metallic");
    assert!(mr.chunks(4).any(|p| p[0] < 200), "creases carry cavity AO in R");
    assert!(mr.chunks(4).zip(a.base_color.chunks(4)).filter(|(_, b)| b[3] == 255).all(|(p, _)| (66..=153).contains(&p[1])), "roughness stays within skin's 0.26..0.60");
}

#[test]
fn homo_head_lips_are_moist_and_anime_skin_has_no_freckles() {
    let man = Homo::new(&Body::typical(Sex::Female), &SHAPING);
    let lm = HeadLandmarks::of_default(&man).expect("landmarks");
    let head = caput::build(&lm, 1);
    let lms = landmarks(&lm);
    let mesh = AtlasMesh::of_shape(&head.head, &head.head_tri_uvs);
    let set = bake_human_skin_atlas(&mesh, &look(&lms, false), &cfg(4)).expect("bake");
    let st = lm.points["head.mouth.stomion"];
    for other in ["head.mouth.upper_mid", "head.mouth.lower_mid"] {
        let uv = uv_at(&head.head, &head.head_tri_uvs, mid(st, lm.points[other]));
        let g = set.metallic_roughness[texel(&set, uv) + 1];
        assert!((66..=90).contains(&g), "{other}: lip roughness {} not in 0.26..0.35", g as f32 / 255.0);
    }
    let cheek = uv_at(&head.head, &head.head_tri_uvs, lm.points["head.cheek_l.apex"].map(|v| v as f32));
    let g = set.metallic_roughness[texel(&set, cheek) + 1];
    assert!((118..=153).contains(&g), "cheek roughness {} not in 0.46..0.60", g as f32 / 255.0);

    let anime = |freckles: f32| bake_human_skin_atlas(&mesh, &look(&lms, true), &AtlasConfig { freckles, ..cfg(2) }).expect("anime bake");
    let anime_set = anime(0.15);
    assert_eq!(anime_set, anime(0.0), "anime skin ignores freckles entirely");
    assert!(anime_set.normal.as_ref().expect("normal").chunks(4).all(|n| n == [128, 128, 255, 255]), "anime skin stays cel-smooth");
    let non_flat = set.normal.as_ref().expect("normal").chunks(4).filter(|n| (n[0] as i16 - 128).abs() > 2 || (n[1] as i16 - 128).abs() > 2).count();
    assert!(non_flat > 256, "realistic skin carries micro-pore/lip normal relief ({non_flat} texels)");
    let real = |freckles: f32| bake_human_skin_atlas(&mesh, &look(&lms, false), &AtlasConfig { freckles, ..cfg(2) }).expect("bake");
    assert_ne!(real(0.6).base_color, real(0.0).base_color, "realistic freckles change the albedo");
}

#[test]
fn gutter_dilation_fills_exactly_four_texels_around_an_island() {
    // One square island covering texel centres 64..=127 on both axes of a 256 atlas.
    let positions = [[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.1, 0.1, 0.0], [0.0, 0.1, 0.0]];
    let colors = [[0.6, 0.5, 0.4, 1.0]; 4];
    let tris = [[0, 1, 2], [0, 2, 3]];
    let (a, b, c, d) = ([0.25, 0.5], [0.5, 0.5], [0.5, 0.25], [0.25, 0.25]);
    let tri_uvs = [[a, b, c], [a, c, d]];
    let mesh = AtlasMesh { positions: &positions, normals: &[], colors: &colors, tris: &tris, tri_uvs: &tri_uvs, tags: &[] };
    for set in [bake_human_skin_atlas(&mesh, &look(&[], false), &cfg(3)).expect("skin"), bake_creature_atlas(&mesh, &cfg(3)).expect("creature")] {
        for y in 0..256usize {
            for x in 0..256usize {
                let far = (64usize.saturating_sub(x)).max(x.saturating_sub(127)).max(64usize.saturating_sub(y)).max(y.saturating_sub(127));
                let i = (y * 256 + x) * 4;
                if far <= 4 {
                    assert_eq!(set.base_color[i + 3], 255, "{}: texel ({x}, {y}) {far} px from the island is filled", set.name);
                } else {
                    assert_eq!(set.base_color[i + 3], 0, "{}: texel ({x}, {y}) {far} px away stays background", set.name);
                    assert_eq!(&set.normal.as_ref().expect("normal map")[i..i + 4], &[128, 128, 255, 255]);
                    assert_eq!(&set.metallic_roughness[i..i + 4], &[255, 128, 0, 255]);
                }
            }
        }
    }
}

#[test]
fn eye_atlas_has_dark_pupil_bright_sclera_and_wet_cornea() {
    let iris = [0.35, 0.22, 0.12, 1.0];
    let set = bake_eye_atlas(iris, [0.93, 0.91, 0.88, 1.0], 0.44, 256, 7).expect("eye bake");
    assert_eq!(set, bake_eye_atlas(iris, [0.93, 0.91, 0.88, 1.0], 0.44, 256, 7).expect("again"));
    let luma = |p: &[u8]| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0;
    let iris_v = 0.4557 / std::f32::consts::PI;
    for u in [0.1, 0.4, 0.8] {
        let px = |v: f32| texel(&set, [u, v]);
        assert!(luma(&set.base_color[px(0.002)..]) < 0.06, "pupil is black");
        assert!(luma(&set.base_color[px(0.4)..]) > 0.6, "sclera is bright");
        assert!(luma(&set.base_color[px(iris_v - 0.006)..]) < luma(&set.base_color[px(iris_v * 0.75)..]), "limbal ring is darker than the iris");
        assert!((8..=13).contains(&set.metallic_roughness[px(0.02) + 1]), "cornea roughness 0.035");
        assert!((48..=54).contains(&set.metallic_roughness[px(0.4) + 1]), "sclera roughness 0.20");
    }
    // Phase 9A upper-eyelid AO shadow in ORM.R: superior sclera/iris (`u ≈ 0.25`, `v ∈ 0.10..0.34`)
    // drops below 200, lower globe (`u ≈ 0.75`, `v ∈ 0.10..0.60`) stays full 255, dielectric B == 0 everywhere.
    let mut min_sup_r = u8::MAX;
    for u in [0.18, 0.22, 0.25, 0.28, 0.32] {
        for v in [0.12, 0.18, 0.24, 0.30] {
            min_sup_r = min_sup_r.min(set.metallic_roughness[texel(&set, [u, v])]);
        }
    }
    let mut max_low_r = 0u8;
    let mut min_low_r = u8::MAX;
    for u in [0.65, 0.70, 0.75, 0.80, 0.85] {
        for v in [0.12, 0.22, 0.35, 0.50] {
            let r = set.metallic_roughness[texel(&set, [u, v])];
            max_low_r = max_low_r.max(r);
            min_low_r = min_low_r.min(r);
        }
    }
    assert!(min_sup_r < 200, "superior upper-lid AO shadow must drop ORM.R < 200 (got {min_sup_r})");
    assert_eq!(max_low_r, 255, "lower globe ORM.R must reach 255");
    assert_eq!(min_low_r, 255, "lower globe ORM.R must stay unshadowed at 255 (got {min_low_r})");
    assert!(set.metallic_roughness.chunks(4).all(|p| p[2] == 0), "B = 0 (dielectric) everywhere");
    assert!(bake_eye_atlas(iris, [0.9; 4], 0.44, 100, 7).is_err(), "size is validated");
}

#[test]
fn wolf_coat_atlas_is_matte_fur_and_deterministic() {
    let wolf = wolf();
    let mesh = AtlasMesh::of_shape(&wolf.body, &wolf.body_tri_uvs);
    let fur = AtlasConfig { coat_kind: CoatKind::Fur, ..cfg(1) };
    let a = bake_creature_atlas(&mesh, &fur).expect("fur bake");
    assert_eq!(a, bake_creature_atlas(&mesh, &AtlasConfig { threads: 4, ..fur.clone() }).expect("4 threads"));
    let filled: Vec<&[u8]> = a.metallic_roughness.chunks(4).zip(a.base_color.chunks(4)).filter(|(_, b)| b[3] == 255).map(|(m, _)| m).collect();
    assert!(filled.len() > 256 * 256 / 10, "the wolf covers its atlas ({} texels)", filled.len());
    let matte = filled.iter().filter(|m| (173..=214).contains(&m[1])).count();
    assert!(matte * 10 >= filled.len() * 6, "most of the coat is matte fur 0.68..0.84 ({matte}/{})", filled.len());
    let scales = bake_creature_atlas(&mesh, &AtlasConfig { coat_kind: CoatKind::Scales, ..fur }).expect("scales bake");
    let glossy = scales.metallic_roughness.chunks(4).zip(scales.base_color.chunks(4)).filter(|(m, b)| b[3] == 255 && (51..=123).contains(&m[1])).count();
    assert_eq!(glossy, filled.len(), "scales stay within 0.20..0.48");
}

#[test]
fn cache_hits_return_the_same_arc_and_keys_follow_inputs() {
    let wolf = wolf();
    let mesh = AtlasMesh::of_shape(&wolf.body, &wolf.body_tri_uvs);
    let c = cfg(2);
    let key = atlas_key("creature", &mesh, None, &c);
    let mut cache = AtlasCache::new(4);
    let first = cache.get_or_bake(key, || bake_creature_atlas(&mesh, &c)).expect("bake");
    let again = cache.get_or_bake(key, || -> Result<TextureSet, specula_model::atlas_bake::AtlasError> { panic!("a hit never bakes") }).expect("hit");
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(cache.len(), 1);
    assert_ne!(key, atlas_key("creature", &mesh, None, &AtlasConfig { seed: 12, ..c.clone() }), "seed changes the key");
    assert_ne!(key, atlas_key("creature", &mesh, None, &AtlasConfig { size: 512, ..c.clone() }), "size changes the key");
    assert_eq!(key, atlas_key("creature", &mesh, None, &AtlasConfig { threads: 9, ..c.clone() }), "threads never change the key");
    let lms = [AtlasLandmark { name: "head.nose.tip".into(), pos: [0.0, 1.6, 0.1], radius_m: 0.0 }];
    assert_ne!(atlas_key("skin", &mesh, Some(&look(&lms, false)), &c), atlas_key("skin", &mesh, Some(&look(&lms, true)), &c), "the look is keyed");
}

#[test]
fn pilus_card_textures_bake_all_five_kinds_deterministically() {
    use specula_model::texgraph::{pilus_card_texture, CardKind, CARD_ALPHA_CUTOFF};
    let base = [0.22, 0.15, 0.10, 1.0];
    let tip = [0.38, 0.27, 0.19, 1.0];
    for kind in CardKind::ALL {
        let a = pilus_card_texture(kind, base, tip, 128, 17);
        let b = pilus_card_texture(kind, base, tip, 128, 17);
        assert_eq!(a, b, "{} not deterministic", kind.as_str());
        assert_eq!(a.alpha_cutoff, CARD_ALPHA_CUTOFF);
        assert!(a.normal.is_some(), "{} must emit cylindrical strand normals", kind.as_str());
        // Root band (top quarter) is denser than wispy tip band (bottom quarter).
        let row_cov = |y0: usize, y1: usize| -> usize {
            (y0..y1)
                .flat_map(|y| (0..128).map(move |x| (y * 128 + x) * 4 + 3))
                .filter(|&i| a.base_color[i] as f32 / 255.0 >= CARD_ALPHA_CUTOFF)
                .count()
        };
        assert!(row_cov(0, 32) > row_cov(96, 128), "{} root must be denser than feathered tips", kind.as_str());
        assert!(a.metallic_roughness.chunks(4).any(|p| p[0] < 240), "{} carries inter-strand root AO in mr.r", kind.as_str());
        assert!(a.metallic_roughness.chunks(4).all(|p| p[2] == 0), "{} hair is dielectric", kind.as_str());
    }
}
