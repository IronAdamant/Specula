//! How a head of hair looks, without the engine (FORM_MEND 4: hair as a mass).
//!
//! A small CPU rasteriser draws the bald head in clay with a style of hair on it from the front,
//! three quarters, the side and the back: the opaque cap, and the strand cards cut out by their
//! texture's alpha at the cutoff the engine tests. Light is a wrapped diffuse term on the vertex
//! normal and a soft highlight along the strand (Kajiya-Kay), enough for a mass to read or not.
//! The sheets go to `SPECULA_HAIR_CAPTURES` (default `target/hair-captures`), with the numbers
//! beside them in `numbers.txt`.
//!
//! The properties the pictures are judged on are also measured on the mesh and asserted for the
//! default styles crop, bob and long: no card in front of an eye or below the brows over the face,
//! the scalp covered by the cap, the cards' roots lying along the scalp, the cards' normals leaning
//! to the head's outward direction.

#![allow(clippy::disallowed_methods, reason = "test harness: camera projection and picture helpers")]

use std::path::PathBuf;

use specula_core::deflate::Level;
use specula_core::png;
use specula_corpus::{Body, Sex};
use specula_model::homo::caput::{self, HeadLandmarks};
use specula_model::homo::{Homo, SHAPING};
use specula_model::math3::{self, V3};
use specula_model::pilus::{self, BuiltHair, HairAnchorSet, HairParams, HairPart, HairStyle, HumanAnchors, PART_CAP, PART_CARDS};
use specula_model::texgraph::TextureSet;
use specula_model::MeshData;

const VIEW: u32 = 360;

struct Case {
    name: &'static str,
    sex: Sex,
    params: HairParams,
}

fn cases() -> Vec<Case> {
    // The showcase's three styles (`part11c_wave_a_captures/shots.rs`): crop on a man, bob and long
    // on a woman, with its seeds and lengths.
    let mut crop = HairParams::for_style(HairStyle::ShortCrop);
    crop.seed = 77;
    crop.dye_tint = Some([0.36, 0.22, 0.12]);
    let mut bob = HairParams::for_style(HairStyle::Bob);
    bob.seed = 22;
    bob.part = HairPart::Center;
    bob.dye_tint = Some([0.62, 0.26, 0.12]);
    let mut long = HairParams::for_style(HairStyle::LongLayered);
    long.seed = 33;
    long.length_m = 0.36;
    long.dye_tint = Some([0.90, 0.76, 0.42]);
    vec![
        Case { name: "crop", sex: Sex::Male, params: crop },
        Case { name: "bob", sex: Sex::Female, params: bob },
        Case { name: "long", sex: Sex::Female, params: long },
    ]
}

struct Subject {
    lm: HeadLandmarks,
    head: MeshData,
    hair: BuiltHair,
    tex: Option<TextureSet>,
    /// The volume's own strand texture (the engine draws the volume alpha-tested with it).
    mass: Option<TextureSet>,
}

fn subject(case: &Case) -> Subject {
    let man = Homo::new(&Body::typical(case.sex), &SHAPING);
    let lm = HeadLandmarks::of_default(&man).expect("landmarks");
    let head = caput::build(&lm, 1).finalize(75.0);
    let anchors = HairAnchorSet::from_head_landmarks(&lm);
    let hair = pilus::build_hair(&case.params, &anchors).expect("hair builds");
    let tex = hair.card_texture.map(|s| s.bake());
    let mass = hair.mass_texture.map(|s| s.bake());
    Subject { lm, head, hair, tex, mass }
}

fn human(lm: &HeadLandmarks) -> HumanAnchors {
    match HairAnchorSet::from_head_landmarks(lm) {
        HairAnchorSet::Human(h) => *h,
        HairAnchorSet::Creature(_) => unreachable!(),
    }
}

// =================================================================================================
// Measures

fn part_tris(m: &MeshData, material: &str) -> Vec<[usize; 3]> {
    let mut out = Vec::new();
    for p in m.parts.iter().filter(|p| p.material == material) {
        let s = p.first_index as usize;
        for t in m.indices[s..s + p.index_count as usize].as_chunks::<3>().0 {
            out.push([t[0] as usize, t[1] as usize, t[2] as usize]);
        }
    }
    out
}

/// The cards of `m` as their rings of four vertices, root first: a card is one connected piece of
/// the card part (its vertices come in rings of four, root to tip, in the order they were made;
/// its `v` need not rise along it, since a card fades in and out by its texture).
fn card_rings(m: &MeshData) -> Vec<Vec<[usize; 4]>> {
    let tris = part_tris(m, PART_CARDS);
    let mut parent: Vec<usize> = (0..m.positions.len()).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for t in &tris {
        let a = find(&mut parent, t[0]);
        for &v in &t[1..] {
            let b = find(&mut parent, v);
            if a != b {
                parent[b] = a;
            }
        }
    }
    let mut used: Vec<usize> = tris.into_iter().flatten().collect();
    used.sort_unstable();
    used.dedup();
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in used {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let mut cards: Vec<Vec<[usize; 4]>> = groups.into_values().map(|vs| vs.as_chunks::<4>().0.to_vec()).collect();
    cards.sort_by_key(|c| c.first().map_or(0, |r| r[0]));
    cards
}

/// The cards of `m` as their rings' centres, root first.
fn cards_of(m: &MeshData) -> Vec<Vec<[f64; 3]>> {
    card_rings(m)
        .into_iter()
        .map(|card| {
            card.iter()
                .map(|ring| {
                    let mut c = [0.0f64; 3];
                    for &i in ring {
                        for k in 0..3 {
                            c[k] += f64::from(m.positions[i][k]) * 0.25;
                        }
                    }
                    c
                })
                .collect()
        })
        .collect()
}

fn outward(ha: &HumanAnchors, p: [f64; 3]) -> [f64; 3] {
    let c = ha.skull_center;
    let r = ha.skull_radii;
    let mut g = [(p[0] - c[0]) / (r[0] * r[0]), (p[1] - c[1]) / (r[1] * r[1]), (p[2] - c[2]) / (r[2] * r[2])];
    // Below the skull's centre the head's outward direction turns level, as round a column
    // (hair hanging there faces out sideways).
    if p[1] < c[1] {
        g[1] *= (1.0 - (c[1] - p[1]) / (0.8 * r[1])).clamp(0.0, 1.0);
    }
    let l = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt().max(1e-12);
    [g[0] / l, g[1] / l, g[2] / l]
}

#[derive(Debug, Default)]
struct Measures {
    /// Card points (vertices and triangle centres) inside the face window: in front of the face,
    /// between the outer eye corners (plus 6 mm) and from the brows' peak down to the mouth.
    in_face_window: usize,
    /// The lowest card point over the face's width, above (+) or below (-) the brows' peak, mm.
    fringe_above_brow_mm: f64,
    /// Head vertices under the cap's reach that stand outside the cap's outer shell.
    scalp_through_cap: usize,
    /// Worst protrusion of the scalp through the cap, mm.
    scalp_through_cap_mm: f64,
    /// Direction from the skull's centre of the worst one.
    worst_scalp_dir: [f64; 3],
    /// Angle between a card's first segment and the volume's tangent plane, over the cards rooted
    /// above the skull's equator: mean and largest, degrees.
    root_lift_mean_deg: f64,
    root_lift_max_deg: f64,
    /// Where the card with the largest lift is rooted, and how far it reaches.
    root_lift_worst: [f64; 4],
    /// Card vertices' normals against the head's outward direction there: mean and least cosine.
    normal_out_mean: f64,
    normal_out_min: f64,
    /// Where the card vertex with the least cosine is.
    normal_worst: [f64; 3],
    /// Half-width of the hair at the temples' height against the skull's, as a ratio.
    temple_width_ratio: f64,
    cards: usize,
    card_width_mean_mm: f64,
    /// Triangles by level of detail, all and of the volume alone.
    tris: [usize; 4],
    volume_tris: [usize; 4],
    /// Open or non-manifold edges of the volume alone (welded by position), by level of detail.
    volume_open_edges: [usize; 4],
    /// Pixels shut in by hair that show skin or background, from the front, three quarters, the
    /// side and the back: with the volume alone, the whole of it (the mass is opaque to its edges,
    /// FORM_MEND 4, third ruling), and as drawn with the cards (where cards fade out, a few small
    /// gaps between them are shut in: printed only).
    holes_volume: [usize; 4],
    holes_with_cards: [usize; 4],
    /// Where the first hole of the volume alone lies, by view (the surface point it shows; printed
    /// only, to find it).
    holes_volume_at: [[f32; 3]; 4],
    /// The mean shade of the cards' pixels over the volume's, as drawn, by view (printed only: a
    /// card is a streak of the hair's own colour, not a patch lighter or darker than the mass).
    card_over_volume_tone: [f64; 4],
    /// The card texture's mean colour where it is drawn (alpha past the cutoff) over the volume's:
    /// its strand texture's outer side where drawn, or its mean vertex colour when untextured; by
    /// channel, in sRGB.
    tex_over_volume: [f64; 3],
    /// The volume's lowest point in front of the skull above (+) or below (-) the trichion, mm, at
    /// the midline, at 0.4 and at 0.7 of the temple's half-width (the hairline's curve).
    hairline_mm: [f64; 3],
    /// How far the volume stands off the skin above the ears' tops: front, sides, back, each as
    /// `[outer surface, lining]`, mean distance from the skin along the ray from the skull's centre,
    /// mm (printed only).
    standoff_mm: [[f64; 2]; 3],
    /// How far the volume stands off the skin at most within 3 mm of its hairline in front, mm:
    /// the mass thins to nothing there (FORM_MEND 4, third ruling), so no rim casts a line.
    hairline_rim_mm: f64,
    /// The worst point of the rim (printed only, to find it): where it is, and which shell of the
    /// volume is outermost there (0 the dome, emitted first; 1 the curtain).
    hairline_rim_at: [f64; 3],
    hairline_rim_shell: usize,
    /// Its meridian's offset across the brow, its height over the hairline there, and that
    /// hairline's height over the trichion, mm (printed only).
    hairline_rim_low: [f64; 3],
    /// Every surface of the volume the ray from the skull's centre through that point crosses:
    /// its shell, whether it faces out, and how far off the skin it is, mm (printed only).
    hairline_rim_layers: Vec<(usize, bool, f64)>,
    /// Rays from the skull's centre over the head above the ears (every 1.5 degrees) along which
    /// the dome's outer side lies more than 0.1 mm farther out than the curtain's, the most it
    /// does, mm, and where.
    dome_through_curtain: usize,
    /// Of those, the rays in front of the skull's centre.
    dome_through_curtain_front: usize,
    dome_through_curtain_mm: f64,
    dome_through_curtain_at: [f64; 3],
}

/// Each vertex of `tris`'s shell (welded by exact position): 0 for the shell whose first vertex
/// was emitted first (the dome), 1 for the next (the curtain), and so on; `usize::MAX` for a
/// vertex no triangle uses.
fn shells(m: &MeshData, tris: &[[usize; 3]]) -> Vec<usize> {
    use std::collections::BTreeMap;
    let mut ids: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut weld = vec![0usize; m.positions.len()];
    for (i, p) in m.positions.iter().enumerate() {
        let k = [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits(), (p[2] + 0.0).to_bits()];
        let next = ids.len();
        weld[i] = *ids.entry(k).or_insert(next);
    }
    let mut parent: Vec<usize> = (0..ids.len()).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for t in tris {
        let a = find(&mut parent, weld[t[0]]);
        for &v in &t[1..] {
            let b = find(&mut parent, weld[v]);
            if a != b {
                parent[b.max(a)] = a.min(b);
            }
        }
    }
    let mut used = vec![false; m.positions.len()];
    for t in tris {
        for &v in t {
            used[v] = true;
        }
    }
    // Rank the roots by the first vertex emitted on each.
    let mut first: BTreeMap<usize, usize> = BTreeMap::new();
    for i in 0..m.positions.len() {
        if used[i] {
            let r = find(&mut parent, weld[i]);
            first.entry(r).or_insert(i);
        }
    }
    let mut order: Vec<(usize, usize)> = first.into_iter().map(|(r, i)| (i, r)).collect();
    order.sort_unstable();
    let rank: BTreeMap<usize, usize> = order.iter().enumerate().map(|(k, &(_, r))| (r, k)).collect();
    (0..m.positions.len()).map(|i| if used[i] { rank[&find(&mut parent, weld[i])] } else { usize::MAX }).collect()
}

/// Edges of `tris` (welded by exact position) not used once in each direction.
fn bad_edges(m: &MeshData, tris: &[[usize; 3]]) -> usize {
    use std::collections::BTreeMap;
    let mut ids: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut weld = vec![0usize; m.positions.len()];
    for (i, p) in m.positions.iter().enumerate() {
        let k = [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits(), (p[2] + 0.0).to_bits()];
        let next = ids.len();
        weld[i] = *ids.entry(k).or_insert(next);
    }
    let mut dir: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for t in tris {
        for k in 0..3 {
            *dir.entry((weld[t[k]], weld[t[(k + 1) % 3]])).or_insert(0) += 1;
        }
    }
    dir.iter().filter(|(&(a, b), &n)| n != 1 || dir.get(&(b, a)).copied().unwrap_or(0) != 1).count()
}

/// The four views of a sheet (front, three quarters, side, back): eye and target.
fn views(s: &Subject) -> Vec<(V3, V3)> {
    let hb = s.hair.lod(0).bounds();
    let hd = s.head.bounds();
    let lo = [hb.min[0].min(hd.min[0]), hb.min[1].min(hd.min[1]), hb.min[2].min(hd.min[2])];
    let hi = [hb.max[0].max(hd.max[0]), hb.max[1].max(hd.max[1]), hb.max[2].max(hd.max[2])];
    let target = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let reach = ((hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2])) * 0.5;
    let dist = reach / (15.0f32.to_radians()).tan() * 1.12;
    [(0.0f32, 0.0f32), (40.0, 8.0), (90.0, 0.0), (180.0, 6.0)]
        .iter()
        .map(|(az, el)| {
            let (sa, ca) = (az.to_radians().sin(), az.to_radians().cos());
            let (se, ce) = (el.to_radians().sin(), el.to_radians().cos());
            ([target[0] + dist * ce * sa, target[1] + dist * se, target[2] + dist * ce * ca], target)
        })
        .collect()
}

/// Boxes round both ears (as the hair builder reads them): the ears stand off the scalp, and the
/// cap is not meant to cover them.
fn in_ears(lm: &HeadLandmarks, p: [f64; 3]) -> bool {
    let names = ["head.ear_l.top", "head.ear_l.bottom", "head.ear_l.front", "head.ear_l.back", "head.ear_l.rim"];
    let pts: Vec<[f64; 3]> = names.iter().filter_map(|n| lm.pt(n)).collect();
    if pts.len() != names.len() {
        return false;
    }
    let m = 0.004 * lm.face_scale;
    let lo_y = pts.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min) - m;
    let hi_y = pts.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max) + m;
    let lo_z = pts.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min) - m;
    let hi_z = pts.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max) + m;
    let root_x = pts[2][0].abs().min(pts[3][0].abs()).max(0.85 * lm.head_half[0]);
    p[0].abs() >= root_x && (lo_y..=hi_y).contains(&p[1]) && (lo_z..=hi_z).contains(&p[2])
}

fn measure(s: &Subject) -> Measures {
    let ha = human(&s.lm);
    let m = s.hair.lod(0);
    let mut out = Measures {
        tris: [0, 1, 2, 3].map(|l| s.hair.lod(l).triangle_count()),
        volume_tris: [0, 1, 2, 3].map(|l| part_tris(s.hair.lod(l), PART_CAP).len()),
        volume_open_edges: [0, 1, 2, 3].map(|l| bad_edges(s.hair.lod(l), &part_tris(s.hair.lod(l), PART_CAP))),
        ..Default::default()
    };
    for (k, (eye, target)) in views(s).into_iter().enumerate() {
        let (_, mask, pos) = hole_mask(s, eye, target, false);
        out.holes_volume[k] = mask.iter().filter(|&&h| h).count();
        out.holes_volume_at[k] = mask.iter().position(|&h| h).map_or([0.0; 3], |i| pos[i]);
        out.holes_with_cards[k] = holes_from(s, eye, target, true);
        // Where a card is drawn over the volume, its shade against the volume's own at that pixel.
        let (px, ids, _) = render_with(s, eye, target, VIEW, true);
        let (vpx, vids, _) = render_with(s, eye, target, VIEW, false);
        let lum = |p: &[u8], i: usize| f64::from(p[i * 4]) + f64::from(p[i * 4 + 1]) + f64::from(p[i * 4 + 2]);
        let (mut a, mut b) = (0.0, 0.0);
        for i in 0..ids.len() {
            if ids[i] == Px::Card && vids[i] == Px::Volume {
                a += lum(&px, i);
                b += lum(&vpx, i);
            }
        }
        out.card_over_volume_tone[k] = a / b.max(1.0);
    }
    let p64 = |i: usize| m.positions[i].map(f64::from);

    // How far the volume stands off the skin over the scalp (above the ears' tops), by region:
    // its outer surface and its lining.
    {
        let c = ha.skull_center;
        let skin: Vec<[[f64; 3]; 3]> = part_tris(&s.head, "skin").iter().map(|t| t.map(|i| s.head.positions[i].map(f64::from))).collect();
        let mut seen = vec![false; m.positions.len()];
        let mut acc = [[0.0f64; 2]; 3];
        let mut cnt = [[0usize; 2]; 3];
        for t in part_tris(m, PART_CAP) {
            for i in t {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                let p = p64(i);
                if p[1] < ha.ear_top_l[1] {
                    continue;
                }
                let nv = m.normals[i].map(f64::from);
                let outer = nv[0] * (p[0] - c[0]) + nv[1] * (p[1] - c[1]) + nv[2] * (p[2] - c[2]) > 0.0;
                // Along the ray from the skull's centre: the skin's crossing nearest the point.
                let r = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt();
                let dir = [(p[0] - c[0]) / r, (p[1] - c[1]) / r, (p[2] - c[2]) / r];
                let hit = skin.iter().filter_map(|q| ray_tri(c, dir, q[0], q[1], q[2])).min_by(|a, b| (a - r).abs().total_cmp(&(b - r).abs()));
                let Some(h) = hit else { continue };
                let d = r - h;
                let rz = (p[2] - c[2]) / ha.skull_radii[2];
                let region = if rz > 0.5 { 0 } else if rz > -0.5 { 1 } else { 2 };
                acc[region][usize::from(!outer)] += d * 1000.0;
                cnt[region][usize::from(!outer)] += 1;
            }
        }
        for r in 0..3 {
            for k in 0..2 {
                out.standoff_mm[r][k] = acc[r][k] / cnt[r][k].max(1) as f64;
            }
        }
    }

    // Face window.
    let eye_out_x = ha.eye_out_l[0].abs() + 0.006;
    let brow_y = ha.brow_peak_l[1];
    let mouth_y = ha.stomion[1];
    let face_z = ha.eye_out_l[2] - 0.012;
    let mut lowest = f64::INFINITY;
    let mut check = |p: [f64; 3], out: &mut Measures| {
        if p[2] > face_z && p[0].abs() < eye_out_x {
            if p[1] < brow_y && p[1] > mouth_y {
                out.in_face_window += 1;
            }
            if p[1] < lowest {
                lowest = p[1];
            }
        }
    };
    for t in part_tris(m, PART_CARDS).into_iter().chain(part_tris(m, PART_CAP)) {
        let (a, b, c) = (p64(t[0]), p64(t[1]), p64(t[2]));
        for p in [a, b, c, [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]] {
            check(p, &mut out);
        }
    }
    out.fringe_above_brow_mm = if lowest.is_finite() { (lowest - brow_y) * 1000.0 } else { f64::INFINITY };

    // Scalp through the cap: a ray from the skull's centre through each head vertex; where it
    // meets the cap, the cap's outermost hit must lie beyond the vertex.
    let cap = part_tris(m, PART_CAP);
    let c = ha.skull_center;
    let mut skin: Vec<usize> = part_tris(&s.head, "skin").into_iter().flatten().collect();
    skin.sort_unstable();
    skin.dedup();
    for vi in skin {
        let v = s.head.positions[vi].map(f64::from);
        if in_ears(&s.lm, v) {
            continue;
        }
        let d = [v[0] - c[0], v[1] - c[1], v[2] - c[2]];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if dist < 1e-6 {
            continue;
        }
        let dir = [d[0] / dist, d[1] / dist, d[2] / dist];
        let mut far: Option<f64> = None;
        for t in &cap {
            if let Some(h) = ray_tri(c, dir, p64(t[0]), p64(t[1]), p64(t[2])) {
                far = Some(far.map_or(h, |f: f64| f.max(h)));
            }
        }
        if let Some(f) = far {
            if f < dist {
                out.scalp_through_cap += 1;
                if (dist - f) * 1000.0 > out.scalp_through_cap_mm {
                    out.scalp_through_cap_mm = (dist - f) * 1000.0;
                    out.worst_scalp_dir = dir;
                }
            }
        }
    }

    // Root lift and widths.
    let cards = cards_of(m);
    let volume = part_tris(m, PART_CAP);
    out.cards = cards.len();
    let (mut lift_sum, mut lift_n) = (0.0, 0usize);
    for card in &cards {
        if card.len() < 2 || card[0][1] < c[1] {
            continue;
        }
        // The tangent plane of the surface the card lies on: the volume's, at its nearest vertex
        // (cards are laid on the volume, which thins to the hairline by design; the scalp's own
        // plane is off it by the volume's taper there).
        let n = nearest_normal(m, &volume, card[0]);
        let d = [card[1][0] - card[0][0], card[1][1] - card[0][1], card[1][2] - card[0][2]];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-12);
        let sin_a = ((d[0] * n[0] + d[1] * n[1] + d[2] * n[2]) / l).abs().min(1.0);
        let deg = sin_a.asin().to_degrees();
        lift_sum += deg;
        lift_n += 1;
        if deg > out.root_lift_max_deg {
            let len: f64 = card.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2) + (w[1][2] - w[0][2]).powi(2)).sqrt()).sum();
            out.root_lift_worst = [card[0][0], card[0][1], card[0][2], len];
        }
        out.root_lift_max_deg = out.root_lift_max_deg.max(deg);
    }
    out.root_lift_mean_deg = if lift_n > 0 { lift_sum / lift_n as f64 } else { 0.0 };

    let (mut ns, mut nmin, mut nn) = (0.0, f64::INFINITY, 0usize);
    let (mut wsum, mut wn) = (0.0, 0usize);
    for card in card_rings(m) {
        for (k, ring) in card.iter().enumerate() {
            for &i in ring {
                let p = p64(i);
                let o = outward(&ha, p);
                let nv = m.normals[i].map(f64::from);
                let cosv = nv[0] * o[0] + nv[1] * o[1] + nv[2] * o[2];
                ns += cosv;
                nn += 1;
                if cosv < nmin {
                    out.normal_worst = p;
                }
                nmin = nmin.min(cosv);
            }
            if k == 0 {
                let (a, b) = (p64(ring[0]), p64(ring[1]));
                wsum += ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                wn += 1;
            }
        }
    }
    out.normal_out_mean = ns / nn.max(1) as f64;
    out.normal_out_min = nmin;
    out.card_width_mean_mm = wsum / wn.max(1) as f64 * 1000.0;

    let ty = ha.temple_l[1];
    let mut half = 0.0f64;
    for p in &m.positions {
        let p = p.map(f64::from);
        if (p[1] - ty).abs() < 0.01 {
            half = half.max((p[0] - c[0]).abs());
        }
    }
    out.temple_width_ratio = half / ha.skull_radii[0];

    let mut vsum = [0.0f64; 3];
    let mut vn = 0usize;
    for t in part_tris(m, PART_CAP) {
        for i in t {
            // The outer surface only (the inside, facing the head, is darker by design).
            let p = p64(i);
            let nv = m.normals[i].map(f64::from);
            if nv[0] * (p[0] - c[0]) + nv[1] * (p[1] - c[1]) + nv[2] * (p[2] - c[2]) <= 0.0 {
                continue;
            }
            for k in 0..3 {
                vsum[k] += f64::from(m.colors[i][k]);
            }
            vn += 1;
        }
    }
    if let Some(mass) = &s.mass {
        // A textured volume's colour is its texture's: the outer side's half, where drawn.
        vsum = [0.0; 3];
        vn = 0;
        let half = mass.base_color.len() / 8;
        for px in mass.base_color.as_chunks::<4>().0.iter().take(half) {
            if f32::from(px[3]) / 255.0 >= mass.alpha_cutoff {
                for k in 0..3 {
                    vsum[k] += f64::from(px[k]);
                }
                vn += 1;
            }
        }
    }
    if let Some(tex) = &s.tex {
        let mut tsum = [0.0f64; 3];
        let mut tn = 0usize;
        for px in tex.base_color.as_chunks::<4>().0 {
            if f32::from(px[3]) / 255.0 >= tex.alpha_cutoff {
                for k in 0..3 {
                    tsum[k] += f64::from(px[k]);
                }
                tn += 1;
            }
        }
        out.tex_over_volume = [0, 1, 2].map(|k| (tsum[k] / tn.max(1) as f64) / (vsum[k] / vn.max(1) as f64).max(1.0));
    }

    // The hairline's curve: the volume's lowest outer point in front, in bands across the brow.
    let tx = (ha.temple_l[0] - c[0]).abs();
    for (k, x) in [0.0, 0.4 * tx, 0.7 * tx].into_iter().enumerate() {
        let mut low = f64::INFINITY;
        for t in part_tris(m, PART_CAP) {
            for i in t {
                let p = p64(i);
                if p[2] > c[2] && ((p[0] - c[0]).abs() - x).abs() < 0.006 {
                    low = low.min(p[1]);
                }
            }
        }
        out.hairline_mm[k] = (low - ha.trichion[1]) * 1000.0;
    }
    // The hairline's edge in front, read on the surface (not at the vertices: the dome's columns
    // fan out from the whorl, so a narrow band across the brow can hold a column's full rows and
    // none of its edge, and its "lowest point" was then a full row 9 mm above the hairline). Along
    // meridians 3 mm apart across the brow (to 0.7 of the temple's half-width), rays from the
    // skull's centre every fifth of a millimetre or so down the forehead: where each meets the
    // volume's outermost surface, and how far that stands off the skin along it. The hairline is
    // the lowest such point (no lower than 2 cm under the trichion: not the curtain beside the
    // face), and the rim is the most any point within 3 mm above it stands off.
    {
        let cap_tris = part_tris(m, PART_CAP);
        let shell = shells(m, &cap_tris);
        let front = |t: &[[f64; 3]; 3]| t.iter().any(|p| p[2] > c[2] && p[1] > ha.trichion[1] - 0.04);
        let skin: Vec<[[f64; 3]; 3]> = part_tris(&s.head, "skin").iter().map(|t| t.map(|i| s.head.positions[i].map(f64::from))).filter(|t| front(t)).collect();
        let cap: Vec<([[f64; 3]; 3], usize, bool)> = cap_tris
            .iter()
            .map(|t| (t.map(p64), shell[t[0]]))
            .filter(|(q, _)| front(q))
            .map(|(q, sh)| {
                let e1 = [q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]];
                let e2 = [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]];
                let fnrm = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0 - c[0], (q[0][1] + q[1][1] + q[2][1]) / 3.0 - c[1], (q[0][2] + q[1][2] + q[2][2]) / 3.0 - c[2]];
                (q, sh, fnrm[0] * mid[0] + fnrm[1] * mid[1] + fnrm[2] * mid[2] > 0.0)
            })
            .collect();
        let mut x = -0.7 * tx;
        while x <= 0.7 * tx + 1e-9 {
            // (height of the hit, standoff, the hit, the outermost layer's shell)
            let mut hits: Vec<(f64, f64, [f64; 3], usize)> = Vec::new();
            let mut y = ha.trichion[1] + 0.03;
            while y > ha.trichion[1] - 0.025 {
                let aim = [c[0] + x, y, c[2] + 0.2];
                let d = [aim[0] - c[0], aim[1] - c[1], aim[2] - c[2]];
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let dir = [d[0] / l, d[1] / l, d[2] / l];
                let outer = cap.iter().filter_map(|(q, sh, _)| ray_tri(c, dir, q[0], q[1], q[2]).map(|h| (h, *sh))).max_by(|a, b| a.0.total_cmp(&b.0));
                let sk = skin.iter().filter_map(|q| ray_tri(c, dir, q[0], q[1], q[2])).max_by(f64::total_cmp);
                if let (Some((h, sh)), Some(k)) = (outer, sk) {
                    let p = [c[0] + dir[0] * h, c[1] + dir[1] * h, c[2] + dir[2] * h];
                    if p[1] > ha.trichion[1] - 0.02 {
                        hits.push((p[1], (h - k) * 1000.0, p, sh));
                    }
                }
                y -= 0.0002;
            }
            let low = hits.iter().map(|h| h.0).fold(f64::INFINITY, f64::min);
            for &(hy, d, p, sh) in hits.iter().filter(|h| h.0 < low + 0.003) {
                if d > out.hairline_rim_mm {
                    out.hairline_rim_mm = d;
                    out.hairline_rim_at = p;
                    out.hairline_rim_shell = sh;
                    out.hairline_rim_low = [x * 1000.0, (hy - low) * 1000.0, (low - ha.trichion[1]) * 1000.0];
                }
            }
            x += 0.003;
        }
        // What the ray through the worst point crosses: each shell's surfaces, off the skin.
        if out.hairline_rim_mm > 0.0 {
            let p = out.hairline_rim_at;
            let r = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt();
            let dir = [(p[0] - c[0]) / r, (p[1] - c[1]) / r, (p[2] - c[2]) / r];
            let skin_h = skin.iter().filter_map(|q| ray_tri(c, dir, q[0], q[1], q[2])).max_by(f64::total_cmp).unwrap_or(r);
            let mut layers: Vec<(usize, bool, f64)> = cap
                .iter()
                .filter_map(|(q, sh, out_)| {
                    let h = ray_tri(c, dir, q[0], q[1], q[2])?;
                    ((h - skin_h).abs() < 0.03).then_some((*sh, *out_, ((h - skin_h) * 1000.0 * 100.0).round() / 100.0))
                })
                .collect();
            layers.sort_by(|a, b| a.2.total_cmp(&b.2));
            out.hairline_rim_layers = layers;
        }
    }

    // Where the curtain covers the dome, the dome stays under it: along rays from the skull's
    // centre over the head above the ears' tops (every 1.5 degrees), the dome's outer side never
    // lies farther out than the curtain's (where it does it shows through it in patches, its
    // strands crossing the curtain's: FORM_MEND 4, the skeptic's first fault at step 44).
    {
        let cap_tris = part_tris(m, PART_CAP);
        let shell = shells(m, &cap_tris);
        let outer_tris: Vec<([[f64; 3]; 3], usize)> = cap_tris
            .iter()
            .filter_map(|t| {
                let q = t.map(p64);
                let e1 = [q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]];
                let e2 = [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]];
                let fnrm = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0 - c[0], (q[0][1] + q[1][1] + q[2][1]) / 3.0 - c[1], (q[0][2] + q[1][2] + q[2][2]) / 3.0 - c[2]];
                let faces_out = fnrm[0] * mid[0] + fnrm[1] * mid[1] + fnrm[2] * mid[2] > 0.0;
                (faces_out && shell[t[0]] <= 1 && q.iter().any(|p| p[1] > ha.ear_top_l[1])).then_some((q, shell[t[0]]))
            })
            .collect();
        let mut th = 0.0f64;
        while th < 100.0 {
            let mut ph = 0.0f64;
            while ph < 360.0 {
                let (st, ct) = (th.to_radians().sin(), th.to_radians().cos());
                let dir = [st * ph.to_radians().sin(), ct, st * ph.to_radians().cos()];
                let mut far = [f64::NEG_INFINITY; 2];
                for (q, sh) in &outer_tris {
                    if let Some(h) = ray_tri(c, dir, q[0], q[1], q[2]) {
                        far[*sh] = far[*sh].max(h);
                    }
                }
                if far[0].is_finite() && far[1].is_finite() {
                    let over = (far[0] - far[1]) * 1000.0;
                    if over > 0.1 {
                        out.dome_through_curtain += 1;
                        if dir[2] > 0.0 {
                            out.dome_through_curtain_front += 1;
                        }
                    }
                    if over > out.dome_through_curtain_mm {
                        out.dome_through_curtain_mm = over;
                        out.dome_through_curtain_at = [c[0] + dir[0] * far[0], c[1] + dir[1] * far[0], c[2] + dir[2] * far[0]];
                    }
                }
                ph += 1.5;
            }
            th += 1.5;
        }
    }
    out
}

/// The unit normal of the vertex of `tris` in `mesh` nearest `p`.
fn nearest_normal(mesh: &MeshData, tris: &[[usize; 3]], p: [f64; 3]) -> [f64; 3] {
    let mut best = (f64::INFINITY, [0.0, 1.0, 0.0]);
    for t in tris {
        for &i in t {
            let q = mesh.positions[i].map(f64::from);
            let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2);
            if d < best.0 {
                let n = mesh.normals[i].map(f64::from);
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
                best = (d, [n[0] / l, n[1] / l, n[2] / l]);
            }
        }
    }
    best.1
}

fn ray_tri(o: [f64; 3], d: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<f64> {
    ray_tri_uv(o, d, a, b, c).map(|r| r.0)
}

/// [`ray_tri`] with the hit's barycentric weights of `b` and `c`.
fn ray_tri_uv(o: [f64; 3], d: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<(f64, f64, f64)> {
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let p = [d[1] * e2[2] - d[2] * e2[1], d[2] * e2[0] - d[0] * e2[2], d[0] * e2[1] - d[1] * e2[0]];
    let det = e1[0] * p[0] + e1[1] * p[1] + e1[2] * p[2];
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let t = [o[0] - a[0], o[1] - a[1], o[2] - a[2]];
    let u = (t[0] * p[0] + t[1] * p[1] + t[2] * p[2]) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = [t[1] * e1[2] - t[2] * e1[1], t[2] * e1[0] - t[0] * e1[2], t[0] * e1[1] - t[1] * e1[0]];
    let v = (d[0] * q[0] + d[1] * q[1] + d[2] * q[2]) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let h = (e2[0] * q[0] + e2[1] * q[1] + e2[2] * q[2]) * inv;
    (h > 0.0).then_some((h, u, v))
}

fn v_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn v_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn v_unit(a: [f64; 3]) -> [f64; 3] {
    let l = v_dot(a, a).sqrt().max(1e-15);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn angle_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    v_dot(v_unit(a), v_unit(b)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The part line and the whorl (FORM_MEND 4, "the lead's rulings on the part line").
#[derive(Debug, Default)]
struct PartLook {
    /// Along the midline every 5 mm (of arc over the skull) from the trichion's direction to the
    /// whorl's: the angle between the shading normals of the volume's outermost surface 6 mm to
    /// either side of it (on rays from the skull's centre), degrees; the greatest and where (mm
    /// from the trichion's direction), and every sample `(mm, degrees)`.
    turn_max_deg: f64,
    turn_at_mm: f64,
    turn: Vec<(f64, f64)>,
    /// The same 0.25 mm either side (a step in the normals on the line itself, which the 6 mm
    /// reading steps over): the greatest, where, and there the normals' turn about the up-down
    /// axis at -6, -3, -1, -0.25, 0.25, 1, 3 and 6 mm across, degrees.
    seam_max_deg: f64,
    seam_at_mm: f64,
    seam_profile: Vec<f64>,
    /// 40 mm from the trichion's direction, at -3, -1, -0.25, 0.25, 1 and 3 mm across the
    /// midline: the strand's direction as the look test's shading takes it from the tangent, its
    /// highlight term (front view, key light), the mass texture's tone (0..255) and occlusion, and
    /// the texture's `u` (printed only).
    shade_probe: Vec<(f64, [f64; 3], f64, f64, f64, f64)>,
    /// Rays from the skull's centre within 30 mm of the whorl (every 1.5 mm out, every 10 degrees
    /// round) whose outermost crossing of the volume is the dome's while the volume has a second
    /// shell (a curtain), and how many rays met the volume.
    whorl_dome_rays: usize,
    whorl_rays: usize,
    /// Within 30 mm of the whorl, over the outermost surface's vertices (welded by position): the
    /// greatest angle between a vertex's outward normal and the mean of its neighbours', degrees,
    /// and where.
    whorl_normal_dev_deg: f64,
    whorl_normal_dev_at: [f64; 3],
}

/// Reads [`PartLook`] on the first level of detail.
fn part_look(s: &Subject) -> PartLook {
    use std::collections::BTreeMap;
    let ha = human(&s.lm);
    let m = s.hair.lod(0);
    let c = ha.skull_center;
    let p64 = |i: usize| m.positions[i].map(f64::from);
    let cap = part_tris(m, PART_CAP);
    let shell = shells(m, &cap);
    let two_shells = shell.contains(&1);
    // The volume's outward-facing triangles.
    let outer: Vec<[usize; 3]> = cap
        .iter()
        .copied()
        .filter(|t| {
            let q = t.map(p64);
            let fnrm = {
                let (e1, e2) = (v_sub(q[1], q[0]), v_sub(q[2], q[0]));
                [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]]
            };
            let mid = [(q[0][0] + q[1][0] + q[2][0]) / 3.0, (q[0][1] + q[1][1] + q[2][1]) / 3.0, (q[0][2] + q[1][2] + q[2][2]) / 3.0];
            v_dot(fnrm, v_sub(mid, c)) > 0.0
        })
        .collect();
    // The outermost crossing along `dir` from the skull's centre: distance, triangle, weights.
    let outermost = |dir: [f64; 3]| -> Option<(f64, [usize; 3], f64, f64)> {
        let mut best: Option<(f64, [usize; 3], f64, f64)> = None;
        for t in &outer {
            if let Some((h, u, v)) = ray_tri_uv(c, dir, p64(t[0]), p64(t[1]), p64(t[2])) {
                if best.is_none_or(|b| h > b.0) {
                    best = Some((h, *t, u, v));
                }
            }
        }
        best
    };
    let shade_normal = |t: [usize; 3], u: f64, v: f64, dir: [f64; 3]| {
        let n = |i: usize| m.normals[i].map(f64::from);
        let (a, b, cc) = (n(t[0]), n(t[1]), n(t[2]));
        let w = 1.0 - u - v;
        let x = v_unit([w * a[0] + u * b[0] + v * cc[0], w * a[1] + u * b[1] + v * cc[1], w * a[2] + u * b[2] + v * cc[2]]);
        if v_dot(x, dir) < 0.0 { [-x[0], -x[1], -x[2]] } else { x }
    };
    let mut out = PartLook::default();
    // (a) Along the midline, from the trichion's direction to the whorl's.
    let mid_dir = |p: [f64; 3]| v_unit([0.0, p[1] - c[1], p[2] - c[2]]);
    let f_dir = mid_dir(ha.trichion);
    let w_dir = mid_dir(ha.crown_whorl);
    let total = angle_deg(f_dir, w_dir).to_radians();
    let radius = 0.5 * (ha.skull_radii[0] + ha.skull_radii[2]);
    // The unit vector in the midline's plane from `f_dir` towards `w_dir`.
    let perp = v_unit(v_sub(w_dir, [f_dir[0] * v_dot(w_dir, f_dir), f_dir[1] * v_dot(w_dir, f_dir), f_dir[2] * v_dot(w_dir, f_dir)]));
    let mut arc = 0.0f64;
    while arc / radius <= total + 1e-9 {
        let (sn, cs) = (arc / radius).sin_cos();
        let d = [f_dir[0] * cs + perp[0] * sn, f_dir[1] * cs + perp[1] * sn, f_dir[2] * cs + perp[2] * sn];
        if let Some((h, ..)) = outermost(d) {
            let p = [c[0] + d[0] * h, c[1] + d[1] * h, c[2] + d[2] * h];
            let side = |dx: f64| {
                let dd = v_unit(v_sub([p[0] + dx, p[1], p[2]], c));
                outermost(dd).map(|(_, t, u, v)| shade_normal(t, u, v, dd))
            };
            if let (Some(a), Some(b)) = (side(-0.006), side(0.006)) {
                let deg = angle_deg(a, b);
                out.turn.push(((arc * 1000.0).round(), (deg * 10.0).round() / 10.0));
                if deg > out.turn_max_deg {
                    out.turn_max_deg = deg;
                    out.turn_at_mm = arc * 1000.0;
                }
            }
            // At 40 mm, what the look test's shading reads across the line: the strand's direction
            // (as `render_as` takes it from the tangent), its highlight term from the front view
            // with the key light, and the mass texture's tone and occlusion there.
            if (arc - 0.040).abs() < 1e-9 {
                let eye = views(s)[0].0.map(f64::from);
                let key = v_unit([0.45, 0.70, 0.55]);
                for mm in [-3.0, -1.0, -0.25, 0.25, 1.0, 3.0] {
                    let dd = v_unit(v_sub([p[0] + mm / 1000.0, p[1], p[2]], c));
                    let Some((hh, t, u, v)) = outermost(dd) else { continue };
                    let q = [c[0] + dd[0] * hh, c[1] + dd[1] * hh, c[2] + dd[2] * hh];
                    let view = v_unit(v_sub(eye, q));
                    let n = shade_normal(t, u, v, view);
                    let w0 = 1.0 - u - v;
                    let tg = |i: usize| m.tangents[i].map(f64::from);
                    let tan = [0, 1, 2].map(|k| w0 * tg(t[0])[k] + u * tg(t[1])[k] + v * tg(t[2])[k]);
                    let wsgn = tg(t[0])[3];
                    let cr = [n[1] * tan[2] - n[2] * tan[1], n[2] * tan[0] - n[0] * tan[2], n[0] * tan[1] - n[1] * tan[0]];
                    let strand = v_unit([-wsgn * cr[0], -wsgn * cr[1], -wsgn * cr[2]]);
                    let h = v_unit([key[0] + view[0], key[1] + view[1], key[2] + view[2]]);
                    let th = v_dot(strand, h);
                    let kk = (1.0 - th * th).max(0.0).sqrt().powf(90.0);
                    let uvs = [t[0], t[1], t[2]].map(|i| m.uvs[i]);
                    let (tu, tv) = (w0 * f64::from(uvs[0][0]) + u * f64::from(uvs[1][0]) + v * f64::from(uvs[2][0]), w0 * f64::from(uvs[0][1]) + u * f64::from(uvs[1][1]) + v * f64::from(uvs[2][1]));
                    let (tone, ao) = s.mass.as_ref().map_or((f64::NAN, f64::NAN), |tex| {
                        let ts = tex.size as usize;
                        let (x, y) = (((tu * ts as f64) as usize).min(ts - 1), ((tv * ts as f64) as usize).min(ts - 1));
                        let o = (y * ts + x) * 4;
                        ((f64::from(tex.base_color[o]) + f64::from(tex.base_color[o + 1]) + f64::from(tex.base_color[o + 2])) / 3.0, f64::from(tex.metallic_roughness[o]) / 255.0)
                    });
                    let r2 = |x: f64| (x * 100.0).round() / 100.0;
                    out.shade_probe.push((mm, strand.map(r2), r2(kk), r2(tone), r2(ao), r2(tu)));
                }
            }
            // The seam: the normals a quarter of a millimetre either side of the midline.
            if let (Some(a), Some(b)) = (side(-0.00025), side(0.00025)) {
                let deg = angle_deg(a, b);
                if deg > out.seam_max_deg {
                    out.seam_max_deg = deg;
                    out.seam_at_mm = arc * 1000.0;
                    // The normals across the line there, as degrees from the midline's own plane
                    // (+: turned to the figure's left).
                    out.seam_profile = [-6.0, -3.0, -1.0, -0.25, 0.25, 1.0, 3.0, 6.0]
                        .map(|mm: f64| side(mm / 1000.0).map_or(f64::NAN, |n| (n[0].clamp(-1.0, 1.0).asin().to_degrees() * 10.0).round() / 10.0))
                        .to_vec();
                }
            }
        }
        arc += 0.005;
    }
    // (b) Within 30 mm of the whorl.
    let wv = v_unit(v_sub(ha.crown_whorl, c));
    let wv = v_unit([0.0, wv[1], wv[2]]);
    let e1 = v_unit([1.0, 0.0, 0.0]);
    let e2 = [wv[1] * e1[2] - wv[2] * e1[1], wv[2] * e1[0] - wv[0] * e1[2], wv[0] * e1[1] - wv[1] * e1[0]];
    let mut r_mm = 0.0f64;
    while r_mm <= 30.0 + 1e-9 {
        let rings = if r_mm == 0.0 { 1 } else { 36 };
        for k in 0..rings {
            let az = (k as f64 * 10.0).to_radians();
            let (sa, ca) = (r_mm / 1000.0 / radius).sin_cos();
            let t = [e1[0] * az.cos() + e2[0] * az.sin(), e1[1] * az.cos() + e2[1] * az.sin(), e1[2] * az.cos() + e2[2] * az.sin()];
            let d = v_unit([wv[0] * ca + t[0] * sa, wv[1] * ca + t[1] * sa, wv[2] * ca + t[2] * sa]);
            if let Some((_, tri, ..)) = outermost(d) {
                out.whorl_rays += 1;
                if two_shells && shell[tri[0]] == 0 {
                    out.whorl_dome_rays += 1;
                }
            }
        }
        r_mm += 1.5;
    }
    // Welded vertices within 30 mm of the whorl on the outermost surface.
    let mut ids: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut weld = vec![0usize; m.positions.len()];
    for (i, p) in m.positions.iter().enumerate() {
        let k = [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits(), (p[2] + 0.0).to_bits()];
        let next = ids.len();
        weld[i] = *ids.entry(k).or_insert(next);
    }
    let nw = ids.len();
    let mut pos = vec![[0.0f64; 3]; nw];
    let mut nsum = vec![[0.0f64; 3]; nw];
    let mut used = vec![false; nw];
    for t in &cap {
        for &i in t {
            let w = weld[i];
            pos[w] = p64(i);
            let n = m.normals[i].map(f64::from);
            if v_dot(n, v_sub(pos[w], c)) > 0.0 && !used[w] {
                nsum[w] = n;
                used[w] = true;
            }
        }
    }
    let mut nbr: Vec<Vec<usize>> = vec![Vec::new(); nw];
    for t in &cap {
        for k in 0..3 {
            let (a, b) = (weld[t[k]], weld[t[(k + 1) % 3]]);
            if a != b {
                nbr[a].push(b);
                nbr[b].push(a);
            }
        }
    }
    let wp = ha.crown_whorl;
    for w in 0..nw {
        if !used[w] {
            continue;
        }
        let p = pos[w];
        let r = v_dot(v_sub(p, c), v_sub(p, c)).sqrt();
        if angle_deg(v_sub(p, c), v_sub([c[0], wp[1], wp[2]], c)).to_radians() * radius > 0.030 {
            continue;
        }
        let Some((h, ..)) = outermost(v_unit(v_sub(p, c))) else { continue };
        if (h - r).abs() > 0.0003 {
            continue;
        }
        let mut mean = [0.0f64; 3];
        let mut n_ = 0;
        let mut list = nbr[w].clone();
        list.sort_unstable();
        list.dedup();
        for &q in &list {
            if used[q] {
                mean = [mean[0] + nsum[q][0], mean[1] + nsum[q][1], mean[2] + nsum[q][2]];
                n_ += 1;
            }
        }
        if n_ == 0 {
            continue;
        }
        let dev = angle_deg(nsum[w], mean);
        if dev > out.whorl_normal_dev_deg {
            out.whorl_normal_dev_deg = dev;
            out.whorl_normal_dev_at = p;
        }
    }
    out
}

/// The frame of the face (FORM_MEND 4, "the frame of the face is an arch"): the hair's front edge
/// as seen from straight in front, with no perspective, on each side of the midline, from the top
/// of the face's opening (the lowest height at which hair covers the midline) down.
#[derive(Debug, Default)]
struct Frame {
    /// The opening's top over the trichion, mm.
    top_mm: f64,
    /// The opening's width at its top row, mm.
    top_width_mm: f64,
    /// How far under the opening's top its edge is 20 mm to the figure's right and left of the
    /// midline, mm.
    drop20_mm: [f64; 2],
    /// Every 2 mm down from the top to the hair's lowest point: height over the trichion, and the
    /// edge's distance from the midline on the figure's right (x below the midline) and left, mm
    /// (NaN: no hair on that side in the 12 cm window).
    rows: Vec<(f64, f64, f64)>,
    /// The longest level stretch above the chin: how far across the edge runs within 1 mm of
    /// height (at the top, both sides together), mm, and its height over the trichion.
    level_mm: f64,
    level_at_mm: f64,
    /// The tightest corner above the chin: the least radius of circles through three points of
    /// the edge 6 mm apart along it (both sides joined over the top), mm, and its height.
    corner_mm: f64,
    corner_at_mm: f64,
    /// Steps above the chin: reversals of the edge's way across (out or in) by more than 1 mm, both
    /// sides together.
    steps: usize,
}

/// Reads [`Frame`] from a drawing of the front at 0.5 mm, the head's skin and eyes and the volume
/// (outer side and lining alike) by depth.
fn frame(s: &Subject) -> Frame {
    let ha = human(&s.lm);
    let c = ha.skull_center;
    let res = 0.0005;
    let hair = s.hair.lod(0);
    let y_hi = f64::from(s.head.bounds().max[1].max(hair.bounds().max[1])) + 0.005;
    let y_lo = (f64::from(hair.bounds().min[1]) - 0.005).max(ha.trichion[1] - 0.45).min(ha.menton[1] - 0.01);
    let x0 = c[0] - 0.12;
    let (nx, ny) = ((0.24 / res) as usize, ((y_hi - y_lo) / res) as usize);
    let mut zb = vec![f64::NEG_INFINITY; nx * ny];
    let mut hairy = vec![false; nx * ny];
    let layers = [(&s.head, part_tris(&s.head, "skin"), false), (&s.head, part_tris(&s.head, "eyes"), false), (hair, part_tris(hair, PART_CAP), true)];
    for (m, tris, is_hair) in &layers {
        for t in tris {
            let p = t.map(|i| m.positions[i].map(f64::from));
            let g = p.map(|q| [(q[0] - x0) / res - 0.5, (y_hi - q[1]) / res - 0.5, q[2]]);
            let area = (g[1][0] - g[0][0]) * (g[2][1] - g[0][1]) - (g[1][1] - g[0][1]) * (g[2][0] - g[0][0]);
            if area.abs() < 1e-12 {
                continue;
            }
            let lo_x = g.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min).ceil().max(0.0);
            let hi_x = g.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max).floor().min((nx - 1) as f64);
            let lo_y = g.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min).ceil().max(0.0);
            let hi_y = g.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max).floor().min((ny - 1) as f64);
            if lo_x > hi_x || lo_y > hi_y {
                continue;
            }
            for iy in lo_y as usize..=hi_y as usize {
                for ix in lo_x as usize..=hi_x as usize {
                    let (x, y) = (ix as f64, iy as f64);
                    let w0 = ((g[1][0] - x) * (g[2][1] - y) - (g[1][1] - y) * (g[2][0] - x)) / area;
                    let w1 = ((g[2][0] - x) * (g[0][1] - y) - (g[2][1] - y) * (g[0][0] - x)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * g[0][2] + w1 * g[1][2] + w2 * g[2][2];
                    let k = iy * nx + ix;
                    if z > zb[k] {
                        zb[k] = z;
                        hairy[k] = *is_hair;
                    }
                }
            }
        }
    }
    let mid = ((c[0] - x0) / res) as usize;
    let y_of = |iy: usize| y_hi - (iy as f64 + 0.5) * res;
    let mut out = Frame { corner_mm: f64::INFINITY, ..Default::default() };
    // The opening's top: the first row below the hair at the midline that shows no hair there.
    let Some(first) = (0..ny).find(|&iy| hairy[iy * nx + mid]) else { return out };
    let Some(r0) = (first..ny).find(|&iy| !hairy[iy * nx + mid]) else { return out };
    out.top_mm = (y_of(r0) - ha.trichion[1]) * 1000.0;
    let edge = |iy: usize, dir: isize| -> f64 {
        let mut ix = mid as isize;
        while ix >= 0 && (ix as usize) < nx {
            if hairy[iy * nx + ix as usize] {
                return (ix - mid as isize).unsigned_abs() as f64 * res * 1000.0;
            }
            ix += dir;
        }
        f64::NAN
    };
    let sides: Vec<(f64, f64, f64)> = (r0..ny).map(|iy| ((y_of(iy) - ha.trichion[1]) * 1000.0, edge(iy, -1), edge(iy, 1))).collect();
    // The opening's width at its top row, and how far under its top the edge is 20 mm either side
    // of the midline (the first row whose edge on that side is 20 mm or more out; NaN: none).
    out.top_width_mm = sides[0].1 + sides[0].2;
    for (k, d) in out.drop20_mm.iter_mut().enumerate() {
        *d = sides.iter().find(|r| (if k == 0 { r.1 } else { r.2 }) >= 20.0).map_or(f64::NAN, |r| sides[0].0 - r.0);
    }
    out.rows = sides.iter().step_by(4).map(|&(y, r, l)| ((y * 10.0).round() / 10.0, (r * 10.0).round() / 10.0, (l * 10.0).round() / 10.0)).collect();
    // Above the chin only (below it the hair hangs in front of the shoulders, not beside the face).
    let chin = (ha.menton[1] - ha.trichion[1]) * 1000.0;
    let mut face: Vec<(f64, f64, f64)> = sides.iter().copied().take_while(|r| r.0 > chin).collect();
    // And down to the hem's front corner: below the jaw's angle, where the edge jumps out (or goes)
    // from one row to the next, the hair beside the face has ended.
    let jaw = (ha.gonion_l[1] - ha.trichion[1]) * 1000.0;
    if let Some(end) = (1..face.len()).find(|&i| {
        let (p, q) = (face[i - 1], face[i]);
        q.0 < jaw && !((q.1 - p.1).abs() <= 4.0 && (q.2 - p.2).abs() <= 4.0)
    }) {
        face.truncate(end);
    }
    // Level: the opening's width 1 mm under its top, and each side's run across within 1 mm.
    if face.len() > 2 {
        out.level_mm = face[2].1 + face[2].2;
        out.level_at_mm = face[0].0;
    }
    for side in [1usize, 2] {
        let x: Vec<f64> = face.iter().map(|r| if side == 1 { r.1 } else { r.2 }).collect();
        for i in 0..x.len().saturating_sub(2) {
            let run = x[i + 2] - x[i];
            if run.is_finite() && run > out.level_mm {
                out.level_mm = run;
                out.level_at_mm = face[i].0;
            }
        }
        // Steps: reversals of the way across by more than 1 mm.
        let (mut way, mut ext) = (0.0f64, f64::NAN);
        for &v in x.iter().filter(|v| v.is_finite()) {
            if ext.is_nan() {
                ext = v;
            } else if way == 0.0 {
                if (v - ext).abs() > 1.0 {
                    way = (v - ext).signum();
                    ext = v;
                }
            } else if (v - ext) * way > 0.0 {
                ext = v;
            } else if (ext - v) * way > 1.0 {
                out.steps += 1;
                way = -way;
                ext = v;
            }
        }
    }
    // The edge as one curve: down the right side reversed, over the top, down the left.
    let mut pts: Vec<[f64; 2]> = face.iter().rev().filter(|r| r.1.is_finite()).map(|r| [-r.1, r.0]).collect();
    pts.extend(face.iter().filter(|r| r.2.is_finite()).map(|r| [r.2, r.0]));
    let mut acc = vec![0.0];
    for w in pts.windows(2) {
        let d = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        acc.push(acc.last().unwrap() + d);
    }
    let total = *acc.last().unwrap();
    let at = |s_: f64| -> [f64; 2] {
        let k = acc.partition_point(|&a| a < s_).clamp(1, acc.len() - 1);
        let span = (acc[k] - acc[k - 1]).max(1e-9);
        let f = ((s_ - acc[k - 1]) / span).clamp(0.0, 1.0);
        [pts[k - 1][0] + (pts[k][0] - pts[k - 1][0]) * f, pts[k - 1][1] + (pts[k][1] - pts[k - 1][1]) * f]
    };
    let mut s_ = 6.0;
    while pts.len() > 2 && s_ + 6.0 <= total {
        let (a, b, q) = (at(s_ - 6.0), at(s_), at(s_ + 6.0));
        let (ab, bq, aq) = (((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt(), ((q[0] - b[0]).powi(2) + (q[1] - b[1]).powi(2)).sqrt(), ((q[0] - a[0]).powi(2) + (q[1] - a[1]).powi(2)).sqrt());
        let cr = ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])).abs();
        let r = if cr > 1e-9 { ab * bq * aq / (2.0 * cr) } else { f64::INFINITY };
        if r < out.corner_mm {
            out.corner_mm = r;
            out.corner_at_mm = b[1];
        }
        s_ += 0.5;
    }
    out
}

/// Pixels from `eye` above the jaw's angle where the volume's lining is the nearest surface (by
/// the parts' flat colours: the dome's lining magenta, the curtain's cyan).
fn lining_pixels(s: &Subject, eye: V3, target: V3) -> usize {
    let ha = human(&s.lm);
    let parts = volume_parts(s);
    let (px, ids, pos) = render_as(s, eye, target, VIEW, false, Paint::Parts(&parts));
    (0..ids.len())
        .filter(|&i| {
            let (r, g, b) = (px[i * 4], px[i * 4 + 1], px[i * 4 + 2]);
            let lining = (r < 40 && g > 200 && b > 200) || (r > 200 && g < 40 && b > 200);
            ids[i] == Px::Volume && lining && f64::from(pos[i][1]) > ha.gonion_l[1]
        })
        .count()
}

// =================================================================================================
// Tests

/// The look test's rules, each read and printed (`[rule STYLE] NAME: ok` or `FAIL: why`) before any
/// is asserted, so that one failure hides none of the others; [`Rules::finish`] fails once at the
/// end, naming every rule that did not hold.
#[derive(Default)]
struct Rules {
    failed: Vec<String>,
}

impl Rules {
    fn check(&mut self, style: &str, name: &str, ok: bool, why: impl FnOnce() -> String) {
        if ok {
            eprintln!("[rule {style}] {name}: ok");
        } else {
            let why = why();
            eprintln!("[rule {style}] {name}: FAIL: {why}");
            self.failed.push(format!("{style} {name}: {why}"));
        }
    }

    fn finish(self) {
        assert!(self.failed.is_empty(), "{} rule(s) did not hold:\n  {}", self.failed.len(), self.failed.join("\n  "));
    }
}

#[test]
fn default_hair_keeps_the_face_clear_covers_the_scalp_and_reads_as_a_mass() {
    let mut rules = Rules::default();
    for case in cases() {
        let s = subject(&case);
        let m = measure(&s);
        let st = case.name;
        eprintln!("[hair {st}] {m:?}");
        let f = frame(&s);
        let vw = views(&s);
        let lining = [lining_pixels(&s, vw[0].0, vw[0].1), lining_pixels(&s, vw[1].0, vw[1].1)];
        eprintln!(
            "[frame {st}] top {:.1} mm, level {:.1} mm at {:.1}, corner {:.1} mm at {:.1}, steps {}, lining px (front, 3/4) {lining:?}",
            f.top_mm, f.level_mm, f.level_at_mm, f.corner_mm, f.corner_at_mm, f.steps
        );
        eprintln!("[frame {st} rows] {:?}", f.rows);
        eprintln!("[frame {st} top] width at the top row {:.1} mm, edge 20 mm out (right, left) {:.1} / {:.1} mm under the top", f.top_width_mm, f.drop20_mm[0], f.drop20_mm[1]);
        let pl = part_look(&s);
        eprintln!(
            "[part {st}] normals 6 mm either side: most {:.1} deg at {:.0} mm from the trichion's direction; samples (mm, deg) {:?}",
            pl.turn_max_deg, pl.turn_at_mm, pl.turn
        );
        eprintln!(
            "[part {st} seam] normals 0.25 mm either side: most {:.1} deg at {:.0} mm; across there (x of the normal, deg, at -6 -3 -1 -0.25 0.25 1 3 6 mm) {:?}",
            pl.seam_max_deg, pl.seam_at_mm, pl.seam_profile
        );
        let drawn = part_as_drawn(&s);
        eprintln!("[part {st} drawn] shade change at the midline against beside it, rows (front shaded, front lit, above shaded, above lit): {drawn:?}");
        eprintln!("[part {st} shade] at 40 mm (mm across, strand, highlight, tone, occlusion, u): {:?}", pl.shade_probe);
        eprintln!(
            "[whorl {st}] dome outermost on {} of {} rays within 30 mm; normal against its neighbours' mean: most {:.1} deg at {:?}",
            pl.whorl_dome_rays, pl.whorl_rays, pl.whorl_normal_dev_deg, pl.whorl_normal_dev_at
        );
        for (l, (&tris, &ceiling)) in m.tris.iter().zip(pilus::HUMAN_LOD_TRIS.iter()).enumerate() {
            rules.check(st, &format!("LOD{l} triangles"), tris <= ceiling, || format!("{tris} over its ceiling {ceiling}"));
        }
        rules.check(st, "volume closed", m.volume_open_edges == [0; 4], || format!("open or non-manifold edges by level {:?}", m.volume_open_edges));
        rules.check(st, "volume present", m.volume_tris[0] > 0, || "no volume".into());
        // The mass is opaque to its edges (FORM_MEND 4, third ruling): its texture, when it has
        // one, has every texel's alpha at one.
        if let Some(mass) = &s.mass {
            let clear = mass.base_color.as_chunks::<4>().0.iter().filter(|px| px[3] != 255).count();
            rules.check(st, "mass texture opaque", clear == 0, || format!("{clear} texels have alpha below one"));
        }
        rules.check(st, "no holes in the volume", m.holes_volume == [0; 4], || format!("skin or background shows through the volume alone (front, 3/4, side, back) {:?}", m.holes_volume));
        rules.check(st, "face window clear", m.in_face_window == 0, || format!("{} hair points in front of the eyes or below the brows over the face", m.in_face_window));
        rules.check(st, "fringe above the brows", m.fringe_above_brow_mm >= 0.0, || format!("fringe ends {:.1} mm below the brows", -m.fringe_above_brow_mm));
        rules.check(st, "scalp under the cap", m.scalp_through_cap == 0, || format!("{} vertices, up to {:.1} mm", m.scalp_through_cap, m.scalp_through_cap_mm));
        // The three base styles ask for no cards (FORM_MEND 4, third ruling: the mass alone must
        // read first); the cards' rules hold for a style that has them.
        rules.check(st, "no cards", m.cards == 0, || format!("the base style emits {} cards", m.cards));
        if m.cards > 0 {
            rules.check(st, "cards lie on the scalp", m.root_lift_max_deg <= 20.0 && m.root_lift_mean_deg <= 12.0, || format!("lift max {:.1}, mean {:.1} deg", m.root_lift_max_deg, m.root_lift_mean_deg));
            rules.check(st, "card normals follow the head", m.normal_out_mean >= 0.9 && m.normal_out_min >= 0.5, || format!("mean {:.2}, min {:.2}", m.normal_out_mean, m.normal_out_min));
        }
        rules.check(st, "temples", m.temple_width_ratio <= 1.30, || format!("hair stands out from the head at the temples: ratio {:.3}", m.temple_width_ratio));
        // The mass's lining lies on the skin: its mean distance from it, front, sides (with the
        // top) and back, at most about twice what was measured at fc3617bb (1.0 to 1.2, 1.7 to 2.0
        // and 2.2 to 2.6 mm).
        for (r, (name, most)) in [("front", 2.5), ("sides", 4.0), ("back", 5.0)].into_iter().enumerate() {
            let d = m.standoff_mm[r][1];
            rules.check(st, &format!("lining on the skin ({name})"), d <= most, || format!("the lining stands {d:.2} mm off the skin, over {most} mm"));
        }
        // The hairline is geometry: within 3 mm of it in front the mass stands no more than 3.5 mm
        // off the skin (it thins to 1.2 mm on the line over 12 mm; full, it stands 7 to 15 mm off,
        // a rim).
        rules.check(st, "rim at the front hairline", m.hairline_rim_mm <= 3.5, || format!("the mass stands {:.2} mm off the skin within 3 mm of its front hairline, over 3.5 mm", m.hairline_rim_mm));
        // Where the curtain covers the dome the dome stays under it (where it came through, it
        // showed as bright patches with jagged edges along the fringe: its strands cross the
        // curtain's).
        rules.check(st, "dome under the curtain in front", m.dome_through_curtain_front == 0, || {
            format!("{} rays in front ({} all round, most {:.2} mm)", m.dome_through_curtain_front, m.dome_through_curtain, m.dome_through_curtain_mm)
        });
        // The part line (FORM_MEND 4, the lead's rulings on the part line and on its builder's
        // hand-back), for a parted style (the crop has no part: its midline is not one).
        if !matches!(case.params.style, HairStyle::ShortCrop) && !matches!(case.params.part, HairPart::None) {
            // No seam down the part: the normals a quarter of a millimetre either side of it turn by
            // at most 3 degrees (the two sides' own valley walls made it 22), and as drawn the shade
            // changes across the line by at most one and a half times what it changes beside it, in
            // the front and the top close-ups, shaded and with the light alone (the strands'
            // direction mirrored rather than reversed, or the two sides' different locks of the
            // texture, made it 4.2 to 4.7 against 0.2 to 0.4). (The ruling's reading 6 mm either side
            // stepped over the seam; it is printed above and not held.)
            rules.check(st, "no seam down the part (normals)", pl.seam_max_deg <= 3.0, || {
                format!("the normals 0.25 mm either side of the part turn by {:.1} deg at {:.0} mm, over 3", pl.seam_max_deg, pl.seam_at_mm)
            });
            for (k, view) in ["front, shaded", "front, light alone", "above, shaded", "above, light alone"].into_iter().enumerate() {
                let (at, beside, n) = drawn[k];
                rules.check(st, &format!("no seam down the part (drawn, {view})"), n > 0 && at <= 1.5 * beside, || {
                    format!("the shade changes by {at:.2} across the line against {beside:.2} beside it ({n} rows), over one and a half times")
                });
            }
            // The whorl is a point of the curtain's surface: within 30 mm of it no ray from outside
            // meets the dome first (the crater round it showed the dome along 330 of 721), and no
            // vertex's normal there turns more than 15 degrees from its neighbours' mean (ESTIMATE,
            // the ruling's).
            rules.check(st, "whorl closed over the dome", pl.whorl_rays > 0 && pl.whorl_dome_rays == 0, || {
                format!("the dome is nearest on {} of {} rays within 30 mm of the whorl", pl.whorl_dome_rays, pl.whorl_rays)
            });
            rules.check(st, "whorl smooth", pl.whorl_normal_dev_deg <= 15.0, || {
                format!("a normal within 30 mm of the whorl turns {:.1} deg from its neighbours' mean at {:?}, over 15", pl.whorl_normal_dev_deg, pl.whorl_normal_dev_at)
            });
            // The frame's top is the part's front end: the opening over the forehead is at most
            // 6 mm wide at its top, and its edge is at least 6 mm lower 20 mm to either side (the
            // ruling asked 8 mm, the lead holds 6; a level top read 50.5 mm wide and 0 lower).
            rules.check(st, "frame's top at the part", f.top_width_mm <= 6.0 && f.drop20_mm[0] >= 6.0 && f.drop20_mm[1] >= 6.0, || {
                format!("the opening is {:.1} mm wide at its top (at most 6) and its edge {:.1} / {:.1} mm lower 20 mm out (at least 6)", f.top_width_mm, f.drop20_mm[0], f.drop20_mm[1])
            });
        }
    }
    rules.finish();
}

#[test]
fn long_layered_on_tall_female_homo_body_has_zero_scalp_clip_and_no_back_fin() {
    use specula_model::homo::forma::{build_styled, BodyStyleOverrides};

    let body = Body::with_build(Sex::Female, 1.78, 0.0).expect("1.78 m female body");
    let man = Homo::new(&body, &SHAPING);
    let style = BodyStyleOverrides::default();

    for subdiv in [0u32, 1u32] {
        let built_body = build_styled(&man, subdiv, &style).expect("homo_body builds");
        let lm = &built_body.head_landmarks;
        let anchors = HairAnchorSet::from_head_landmarks(lm)
            .with_head_mesh(&built_body.body.positions, &built_body.body.tris);
        let params = HairParams::for_style(HairStyle::LongLayered);
        let hair = pilus::build_hair(&params, &anchors).expect("long_layered builds");
        let head = built_body.finalize(75.0);
        let ha = human(lm);

        // 1. Zero cranium vertices poking through the hair volume over the dome/crown/forehead/nape
        // across LOD 0, LOD 1, AND LOD 2 (Blind E2E #2 regression: lod=2 on subdiv=0 female 1.78 m).
        let c = ha.skull_center;
        for lod in [0usize, 1, 2] {
            let m_lod = hair.lod(lod);
            let cap_tris: Vec<[[f64; 3]; 3]> = part_tris(m_lod, PART_CAP)
                .iter()
                .map(|t| t.map(|i| m_lod.positions[i].map(f64::from)))
                .collect();
            let mut worst_clip_mm = 0.0f64;
            let mut clipped_verts = 0usize;
            for &p in &built_body.body.positions {
                let pd = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                if pd[1] < lm.neck_bottom_y || in_ears(lm, pd) || !on_scalp(lm, &ha, pd) {
                    continue;
                }
                let d = [pd[0] - c[0], pd[1] - c[1], pd[2] - c[2]];
                let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if r < 1e-6 {
                    continue;
                }
                let dir = [d[0] / r, d[1] / r, d[2] / r];
                let mut far = None::<f64>;
                for t in &cap_tris {
                    if let Some(h) = ray_tri(c, dir, t[0], t[1], t[2]) {
                        far = Some(far.map_or(h, |f| f.max(h)));
                    }
                }
                if let Some(h) = far {
                    if r > h + 0.0002 {
                        clipped_verts += 1;
                        worst_clip_mm = worst_clip_mm.max((r - h) * 1000.0);
                    }
                }
            }
        assert_eq!(
            clipped_verts, 0,
            "subdiv={subdiv} lod={lod}: {clipped_verts} cranium vertices poke through long_layered hair (worst {worst_clip_mm:.2} mm)"
        );
        }
        // Also verify standalone anchors (without explicit `with_head_mesh`) at lod=2 on subdiv=0
        // female 1.78 m with dark dye `#222026` (exact Blind E2E #2 recipe parameters).
        if subdiv == 0 {
            let mut dark_params = HairParams::for_style(HairStyle::LongLayered);
            dark_params.dye_tint = Some([0x22 as f32 / 255.0, 0x20 as f32 / 255.0, 0x26 as f32 / 255.0]);
            let standalone = HairAnchorSet::from_head_landmarks(lm);
            let dark_hair = pilus::build_hair(&dark_params, &standalone).expect("standalone dark long_layered builds");
            let m2 = dark_hair.lod(2);
            assert!(
                m2.triangle_count() <= pilus::HUMAN_LOD_TRIS[2],
                "lod=2 triangles {} exceed budget {}",
                m2.triangle_count(),
                pilus::HUMAN_LOD_TRIS[2]
            );
            let cap_tris: Vec<[[f64; 3]; 3]> = part_tris(m2, PART_CAP)
                .iter()
                .map(|t| t.map(|i| m2.positions[i].map(f64::from)))
                .collect();
            let mut clipped = 0usize;
            let mut worst_mm = 0.0f64;
            for &p in &built_body.body.positions {
                let pd = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                if pd[1] < lm.neck_bottom_y || in_ears(lm, pd) || !on_scalp(lm, &ha, pd) {
                    continue;
                }
                let d = [pd[0] - c[0], pd[1] - c[1], pd[2] - c[2]];
                let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if r < 1e-6 {
                    continue;
                }
                let dir = [d[0] / r, d[1] / r, d[2] / r];
                let mut far = None::<f64>;
                for t in &cap_tris {
                    if let Some(h) = ray_tri(c, dir, t[0], t[1], t[2]) {
                        far = Some(far.map_or(h, |f| f.max(h)));
                    }
                }
                if let Some(h) = far {
                    if r > h + 0.0002 {
                        clipped += 1;
                        worst_mm = worst_mm.max((r - h) * 1000.0);
                    }
                }
            }
            assert_eq!(
                clipped, 0,
                "standalone subdiv=0 lod=2 dark long_layered: {clipped} cranium vertices poke through (worst {worst_mm:.2} mm)"
            );
        }
        let m = hair.lod(0);

        // 2. Smooth bounded back silhouette (no protruding horizontal back-fin spike behind upper back).
        let occ_z = ha.skull_center[2] - ha.skull_radii[2];
        let mut min_back_z = f64::INFINITY;
        let mut min_back_y = 0.0f64;
        for &p in &m.positions {
            let py = f64::from(p[1]);
            let pz = f64::from(p[2]);
            if py < ha.ear_bottom_l[1] && pz < min_back_z {
                min_back_z = pz;
                min_back_y = py;
            }
        }
        let back_jut_m = occ_z - min_back_z;
        assert!(
            back_jut_m <= 0.055 * ha.face_scale,
            "subdiv={subdiv}: long_layered back hair juts {:.1} mm behind occiput at y={min_back_y:.3} (limit {:.1} mm)",
            back_jut_m * 1000.0,
            55.0 * ha.face_scale
        );

        // Also check rendered front/3/4/side/back views have zero scalp holes inside the hair volume
        // across LOD 0, LOD 1, AND LOD 2!
        let s = Subject {
            lm: lm.clone(),
            head,
            hair,
            tex: None,
            mass: None,
        };
        for lod in [0usize, 1, 2] {
            for (vi, (eye, target)) in views(&s).into_iter().enumerate() {
                let (_, mask, _) = hole_mask_lod(&s, eye, target, false, lod);
                let holes = mask.iter().filter(|&&h| h).count();
                assert_eq!(holes, 0, "subdiv={subdiv} lod={lod} view {vi}: {holes} scalp holes inside long_layered volume");
            }
        }
    }
}

/// Blind E2E #3 P2 #11 regression: `long_layered` at `lod: 2` worn over a `vestis` cloak must
/// keep a solid rear curtain across the upper back with zero hollow diamond gap or cloak
/// poke-through, and `eumelanin: 1.9, pheomelanin: 0.15` must render genuinely dark brown.
#[test]
fn long_layered_lod2_with_cloak_has_zero_rear_diamond_gap_and_dark_melanin() {
    use specula_model::homo::forma::{build_styled, BodyStyleOverrides};
    use specula_model::vestis::{build_human, GarmentParams, GarmentPreset};

    let body = Body::with_build(Sex::Female, 1.72, 0.0).expect("1.72 m female body");
    let man = Homo::new(&body, &SHAPING);
    let built_body = build_styled(&man, 0, &BodyStyleOverrides::default()).expect("homo_body builds");
    let lm = &built_body.head_landmarks;
    let anchors = HairAnchorSet::from_head_landmarks(lm)
        .with_head_mesh(&built_body.body.positions, &built_body.body.tris);
    let mut params = HairParams::for_style(HairStyle::LongLayered);
    params.eumelanin = 1.9;
    params.pheomelanin = 0.15;
    let hair = pilus::build_hair(&params, &anchors).expect("long_layered builds");
    let m2 = hair.lod(2);
    let cloak = build_human(&built_body, &GarmentParams::new(GarmentPreset::Cloak))
        .expect("cloak builds");

    // 1. Melanin check: eumelanin=1.9, pheomelanin=0.15 must be dark brown, not honey-blonde.
    let col = pilus::melanin_srgb(1.9, 0.15, None);
    let luma = 0.2126 * col[0] + 0.7152 * col[1] + 0.0722 * col[2];
    assert!(
        luma < 0.22 && col[0] > col[2],
        "eumelanin=1.9, pheomelanin=0.15 should be dark brown, got sRGB={col:?} (luma={luma:.3})"
    );

    // 2. Rear-to-front orthographic ray sweep across the center upper back:
    // the hair curtain must be continuous (no hollow diamond gap) and clear of cloak poke-through.
    let hair_tris: Vec<[[f64; 3]; 3]> = part_tris(m2, PART_CAP)
        .iter()
        .map(|t| t.map(|i| m2.positions[i].map(f64::from)))
        .collect();
    let cloak_tris: Vec<[[f64; 3]; 3]> = cloak
        .shape
        .tris
        .iter()
        .map(|t| t.map(|i| cloak.shape.positions[i as usize].map(f64::from)))
        .collect();

    let ha = human(lm);
    let y_hi = ha.ear_bottom_l[1] - 0.02;
    let y_lo = ha.shoulder_y - 0.14;
    let mut hair_hits = 0usize;
    let mut gaps = 0usize;
    let mut cloak_poke = 0usize;
    let mut worst_poke_mm = 0.0f64;
    for ix in -6..=6 {
        let x = ix as f64 * 0.01;
        for iy in 0..=16 {
            let y = y_lo + (y_hi - y_lo) * (iy as f64 / 16.0);
            let orig = [x, y, -1.0];
            let dir = [0.0, 0.0, 1.0];
            let mut h_z = f64::INFINITY;
            for t in &hair_tris {
                if let Some(d) = ray_tri(orig, dir, t[0], t[1], t[2]) {
                    h_z = h_z.min(-1.0 + d);
                }
            }
            if !h_z.is_finite() {
                if x.abs() <= 0.055 {
                    gaps += 1;
                }
                continue;
            }
            hair_hits += 1;
            let mut c_z = f64::INFINITY;
            for t in &cloak_tris {
                if let Some(d) = ray_tri(orig, dir, t[0], t[1], t[2]) {
                    c_z = c_z.min(-1.0 + d);
                }
            }
            if c_z.is_finite() && c_z < h_z - 0.001 {
                cloak_poke += 1;
                worst_poke_mm = worst_poke_mm.max((h_z - c_z) * 1000.0);
            }
        }
    }
    assert!(hair_hits >= 150, "expected dense rear hair coverage, got {hair_hits} hits");
    assert_eq!(gaps, 0, "long_layered lod=2 rear curtain has {gaps} center-back gap rays");
    assert_eq!(
        cloak_poke, 0,
        "cloak pokes through long_layered lod=2 rear curtain on {cloak_poke} upper-back rays (worst {worst_poke_mm:.1} mm)"
    );
}

#[test]
fn render_hair_sheets() {
    let dir = capture_dir();
    std::fs::create_dir_all(&dir).expect("capture dir");
    let mut numbers = String::new();
    let all = cases();
    let rows = all.len() as u32;
    let mut sheet = vec![0u8; (VIEW * 4 * VIEW * rows * 4) as usize];
    let mut volume_sheet = vec![0u8; (VIEW * 4 * VIEW * rows * 4) as usize];
    for (row, case) in all.iter().enumerate() {
        let s = subject(case);
        let m = measure(&s);
        numbers.push_str(&format!("{}: {m:?}\n", case.name));
        let mut row_px = Vec::new();
        for (col, (eye, target)) in views(&s).into_iter().enumerate() {
            let px = render(&s, eye, target, VIEW);
            blit(&mut sheet, VIEW * 4, &px, VIEW, col as u32 * VIEW, row as u32 * VIEW);
            // The volume alone, its holes painted red.
            let (mut vpx, mask, _) = hole_mask(&s, eye, target, false);
            for (k, _) in mask.iter().enumerate().filter(|(_, h)| **h) {
                vpx[k * 4..k * 4 + 3].copy_from_slice(&[255, 0, 0]);
            }
            // Round the first hole, 48 pixels drawn six times as large, to find it by eye.
            if let Some(first) = mask.iter().position(|&h| h) {
                let (hx, hy) = ((first % VIEW as usize) as i64, (first / VIEW as usize) as i64);
                let (side, zoom) = (48i64, 6i64);
                let n = (side * zoom) as u32;
                let mut z = vec![0u8; (n * n * 4) as usize];
                for y in 0..side * zoom {
                    for x in 0..side * zoom {
                        let sx = (hx - side / 2 + x / zoom).clamp(0, VIEW as i64 - 1) as usize;
                        let sy = (hy - side / 2 + y / zoom).clamp(0, VIEW as i64 - 1) as usize;
                        let s_i = (sy * VIEW as usize + sx) * 4;
                        let d_i = ((y * side * zoom + x) * 4) as usize;
                        z[d_i..d_i + 4].copy_from_slice(&vpx[s_i..s_i + 4]);
                    }
                }
                std::fs::write(dir.join(format!("hole_{}_{col}.png", case.name)), png::encode_rgba8(n, n, &z, Level::Fast)).expect("write");
            }
            blit(&mut volume_sheet, VIEW * 4, &vpx, VIEW, col as u32 * VIEW, row as u32 * VIEW);
            row_px.push(px);
        }
        let mut one = vec![0u8; (VIEW * 2 * VIEW * 2 * 4) as usize];
        for (k, px) in row_px.iter().enumerate() {
            blit(&mut one, VIEW * 2, px, VIEW, (k as u32 % 2) * VIEW, (k as u32 / 2) * VIEW);
        }
        let path = dir.join(format!("hair_{}.png", case.name));
        std::fs::write(&path, png::encode_rgba8(VIEW * 2, VIEW * 2, &one, Level::Fast)).expect("write");
        // The front of the hair close up, from the front and three quarters: as drawn, each part
        // of the volume in a flat colour of its own, and the shading normal as a colour.
        {
            let parts = volume_parts(&s);
            let z = 480u32;
            let mut sheet3 = vec![0u8; (z * 3 * z * 5 * 4) as usize];
            for (r, (eye, target)) in closeups(&s).into_iter().enumerate() {
                for (k, paint) in [Paint::Shaded, Paint::Parts(&parts), Paint::Normals].into_iter().enumerate() {
                    let (px, _, _) = render_as(&s, eye, target, z, true, paint);
                    blit(&mut sheet3, z * 3, &px, z, k as u32 * z, r as u32 * z);
                }
            }
            std::fs::write(dir.join(format!("front_{}.png", case.name)), png::encode_rgba8(z * 3, z * 5, &sheet3, Level::Fast)).expect("write");
        }
        eprintln!("Screenshot: {}", path.display());
    }
    let path = dir.join("hair_sheet.png");
    std::fs::write(&path, png::encode_rgba8(VIEW * 4, VIEW * rows, &sheet, Level::Fast)).expect("write");
    let vpath = dir.join("volume_sheet.png");
    std::fs::write(&vpath, png::encode_rgba8(VIEW * 4, VIEW * rows, &volume_sheet, Level::Fast)).expect("write");
    eprintln!("Screenshot: {}", vpath.display());
    std::fs::write(dir.join("numbers.txt"), numbers).expect("write numbers");
    eprintln!("Screenshot: {}", path.display());
}

/// The front of the hair close up (eye and target): from the front and three quarters; from above,
/// a little in front (the part); the crown from above and behind; the part's front from in front
/// and above.
fn closeups(s: &Subject) -> Vec<(V3, V3)> {
    let ha = human(&s.lm);
    let target = [ha.skull_center[0] as f32, (ha.trichion[1] + 0.015) as f32, (ha.trichion[2] - 0.03) as f32];
    let mut eyes: Vec<V3> = views(s).into_iter().take(2).map(|(eye, t0)| math3::add(target, math3::scale(math3::sub(eye, t0), 0.45))).collect();
    let d = math3::length(math3::sub(eyes[0], target));
    let mut aims = vec![target; 3];
    eyes.push(math3::add(target, [0.0, d * 0.94, d * 0.34]));
    let top = s.head.bounds().max[1];
    let crown = [ha.skull_center[0] as f32, top - 0.03, ha.skull_center[2] as f32 - 0.03];
    eyes.push(math3::add(crown, [0.0, d * 0.85, -d * 0.53]));
    aims.push(crown);
    let pf = [ha.skull_center[0] as f32, (ha.trichion[1] + 0.012) as f32, (ha.trichion[2] - 0.008) as f32];
    eyes.push(math3::add(pf, [0.0, d * 0.25, d * 0.28]));
    aims.push(pf);
    eyes.into_iter().zip(aims).collect()
}

/// The part as drawn, from the close-ups from the front and from above (FORM_MEND 4, the part
/// line): along each picture row where the volume's surface crosses the midline between two
/// neighbouring pixels, the change of shade between them against the change between the
/// neighbours either side of them (sRGB, the mean of the three channels). A seam is a crossing
/// that changes far more than its neighbours do; a soft part changes about as they do. Returns,
/// per view (front close-up shaded, then lit in one flat tone; from above, shaded, then lit), the
/// mean change at the crossing, the mean change beside it, and the rows read.
fn part_as_drawn(s: &Subject) -> Vec<(f64, f64, usize)> {
    let ha = human(&s.lm);
    let cx = ha.skull_center[0] as f32;
    let z = 480usize;
    let shots = closeups(s);
    [(0usize, false), (0, true), (2, false), (2, true)]
        .into_iter()
        .map(|(k, lit)| {
            let (eye, target) = shots[k];
            let paint = if lit { Paint::Lit } else { Paint::Shaded };
            let (px, ids, pos) = render_as(s, eye, target, z as u32, true, paint);
            let lum = |i: usize| (f64::from(px[i * 4]) + f64::from(px[i * 4 + 1]) + f64::from(px[i * 4 + 2])) / 3.0;
            let (mut at, mut beside, mut n) = (0.0, 0.0, 0usize);
            for y in 0..z {
                for x in 2..z - 3 {
                    let i = y * z + x;
                    if (i - 2..=i + 3).any(|j| ids[j] != Px::Volume) {
                        continue;
                    }
                    if (pos[i][0] - cx) * (pos[i + 1][0] - cx) < 0.0 {
                        at += (lum(i + 1) - lum(i)).abs();
                        beside += 0.5 * ((lum(i) - lum(i - 1)).abs() + (lum(i + 2) - lum(i + 1)).abs());
                        n += 1;
                    }
                }
            }
            let nn = n.max(1) as f64;
            ((at / nn * 100.0).round() / 100.0, (beside / nn * 100.0).round() / 100.0, n)
        })
        .collect()
}

fn capture_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SPECULA_HAIR_CAPTURES") {
        return PathBuf::from(dir);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/hair-captures")
}

fn blit(dst: &mut [u8], dst_w: u32, src: &[u8], src_w: u32, x0: u32, y0: u32) {
    for y in 0..src_w {
        let s = (y * src_w * 4) as usize;
        let d = (((y0 + y) * dst_w + x0) * 4) as usize;
        dst[d..d + (src_w * 4) as usize].copy_from_slice(&src[s..s + (src_w * 4) as usize]);
    }
}

// =================================================================================================
// The rasteriser

fn look_at(eye: V3, target: V3) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let f = math3::normalize(math3::sub(target, eye));
    let s = math3::normalize(math3::cross(f, [0.0, 1.0, 0.0]));
    let u = math3::cross(s, f);
    (s, u, f)
}

fn srgb_to_lin(c: u8) -> f32 {
    let x = f32::from(c) / 255.0;
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

fn lin_to_srgb(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

struct Layer<'a> {
    mesh: &'a MeshData,
    tris: Vec<[usize; 3]>,
    kind: u8, // 0 skin (clay), 1 cap, 2 cards
}

/// What each pixel of a render shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Px {
    Background,
    Skin,
    Volume,
    Card,
}

/// Pixels shut in by hair (not reachable from the picture's border through pixels that show no
/// hair) that show background, or skin where hair is meant to be (`scalp[i]`): a hole in the mass.
/// The face shut in between long hair's sides is skin where no hair is meant to be.
fn holes(ids: &[Px], scalp: &[bool], n: usize) -> Vec<bool> {
    let hair = |p: Px| matches!(p, Px::Volume | Px::Card);
    let mut seen = vec![false; n * n];
    let mut stack = Vec::new();
    for k in 0..n {
        for idx in [k, (n - 1) * n + k, k * n, k * n + n - 1] {
            if !hair(ids[idx]) && !seen[idx] {
                seen[idx] = true;
                stack.push(idx);
            }
        }
    }
    while let Some(idx) = stack.pop() {
        let (x, y) = (idx % n, idx / n);
        let mut next = Vec::with_capacity(4);
        if x > 0 {
            next.push(idx - 1);
        }
        if x + 1 < n {
            next.push(idx + 1);
        }
        if y > 0 {
            next.push(idx - n);
        }
        if y + 1 < n {
            next.push(idx + n);
        }
        for j in next {
            if !seen[j] && !hair(ids[j]) {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
    (0..n * n).map(|i| !seen[i] && (ids[i] == Px::Background || (ids[i] == Px::Skin && scalp[i]))).collect()
}

/// Whether a point of the head's skin is where hair grows on every style here: the top of the
/// head above the hairline's front, or behind the ears above the lobes (never the ears). The
/// hairline's front is the trichion's height (less 4 mm) at the midline, rising by up to 12 mm
/// from 0.15 to 0.5 of the temple's half-width, towards the corners (a hairline is round or
/// peaked in the middle and higher at the corners, never a straight line). The mass ends there in
/// its geometry, not in tips (FORM_MEND 4, third ruling): no allowance for a tips' stretch.
fn on_scalp(lm: &HeadLandmarks, ha: &HumanAnchors, p: [f64; 3]) -> bool {
    let back_z = lm.pt("head.ear_l.back").map_or(ha.ear_top_l[2], |q| q[2]);
    let tx = (ha.temple_l[0] - ha.skull_center[0]).abs().max(1e-3);
    let x = (((p[0] - ha.skull_center[0]).abs() / tx - 0.15) / 0.35).clamp(0.0, 1.0);
    let corner = x * x * (3.0 - 2.0 * x);
    !in_ears(lm, p) && (p[1] > ha.trichion[1] - 0.004 + 0.012 * corner || (p[2] < back_z && p[1] > ha.ear_bottom_l[1] + 0.005))
}

/// Holes in the hair from `eye`, with the cards or the volume alone (see [`holes`]).
fn holes_from(s: &Subject, eye: V3, target: V3, cards: bool) -> usize {
    hole_mask(s, eye, target, cards).1.iter().filter(|&&h| h).count()
}

/// The picture from `eye` (as drawn) and which of its pixels are holes in the hair, with the
/// cards or with the volume alone (the whole of it).
fn hole_mask(s: &Subject, eye: V3, target: V3, cards: bool) -> (Vec<u8>, Vec<bool>, Vec<V3>) {
    hole_mask_lod(s, eye, target, cards, 0)
}

fn hole_mask_lod(s: &Subject, eye: V3, target: V3, cards: bool, lod: usize) -> (Vec<u8>, Vec<bool>, Vec<V3>) {
    let ha = human(&s.lm);
    let (px, ids, pos) = render_as_lod(s, eye, target, VIEW, cards, Paint::Shaded, lod);
    let scalp: Vec<bool> = ids.iter().zip(&pos).map(|(&id, p)| id == Px::Skin && on_scalp(&s.lm, &ha, p.map(f64::from))).collect();
    let mask = holes(&ids, &scalp, VIEW as usize);
    (px, mask, pos)
}

fn render(s: &Subject, eye: V3, target: V3, size: u32) -> Vec<u8> {
    render_with(s, eye, target, size, true).0
}

/// Renders `s` from `eye`, with its cards or the volume alone, and says what each pixel shows and
/// the point of the surface it shows.
fn render_with(s: &Subject, eye: V3, target: V3, size: u32, cards: bool) -> (Vec<u8>, Vec<Px>, Vec<V3>) {
    render_as(s, eye, target, size, cards, Paint::Shaded)
}

/// How a render paints the hair: shaded as drawn, each part of the volume in a flat colour of its
/// own (by [`volume_parts`]), or the shading normal as a colour.
#[derive(Clone, Copy)]
enum Paint<'a> {
    Shaded,
    /// Shaded as drawn but in one flat tone with no occlusion: the light alone (the strand texture's
    /// tone left out).
    Lit,
    Parts(&'a [[f32; 3]]),
    Normals,
}

/// Each vertex of the volume's colour by which part of it it is: the dome's outer side at its
/// full thickness (red), in its hairline's taper (yellow: standing less than 4.5 mm off the skin,
/// about two thirds of the bob's 7 mm), the dome's lining (magenta), the curtain's outer side
/// (blue), its lining (cyan), anything else (white: a shell past the second).
fn volume_parts(s: &Subject) -> Vec<[f32; 3]> {
    let ha = human(&s.lm);
    let m = s.hair.lod(0);
    let c = ha.skull_center;
    let cap = part_tris(m, PART_CAP);
    let shell = shells(m, &cap);
    let skin: Vec<[[f64; 3]; 3]> = part_tris(&s.head, "skin").iter().map(|t| t.map(|i| s.head.positions[i].map(f64::from))).collect();
    (0..m.positions.len())
        .map(|i| {
            let p = m.positions[i].map(f64::from);
            let nv = m.normals[i].map(f64::from);
            let outer = nv[0] * (p[0] - c[0]) + nv[1] * (p[1] - c[1]) + nv[2] * (p[2] - c[2]) > 0.0;
            match (shell[i], outer) {
                (0, true) => {
                    let r = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt();
                    let dir = [(p[0] - c[0]) / r, (p[1] - c[1]) / r, (p[2] - c[2]) / r];
                    let h = skin.iter().filter_map(|q| ray_tri(c, dir, q[0], q[1], q[2])).min_by(|a, b| (a - r).abs().total_cmp(&(b - r).abs()));
                    if h.is_some_and(|h| r - h < 0.0045) { [1.0, 0.85, 0.0] } else { [0.9, 0.05, 0.05] }
                }
                (0, false) => [0.85, 0.0, 0.85],
                (1, true) => [0.05, 0.15, 0.95],
                (1, false) => [0.0, 0.85, 0.85],
                _ => [1.0, 1.0, 1.0],
            }
        })
        .collect()
}

fn render_as(s: &Subject, eye: V3, target: V3, size: u32, cards: bool, paint: Paint<'_>) -> (Vec<u8>, Vec<Px>, Vec<V3>) {
    render_as_lod(s, eye, target, size, cards, paint, 0)
}

fn render_as_lod(s: &Subject, eye: V3, target: V3, size: u32, cards: bool, paint: Paint<'_>, lod: usize) -> (Vec<u8>, Vec<Px>, Vec<V3>) {
    let (sx, ux, fx) = look_at(eye, target);
    let fov = 30.0f32.to_radians();
    let fl = 1.0 / (fov * 0.5).tan();
    let n = size as usize;
    let mut fb = vec![[0.0f32; 3]; n * n];
    for (i, p) in fb.iter_mut().enumerate() {
        let y = (i / n) as f32 / n as f32;
        let g = 0.030 + 0.020 * (1.0 - y);
        *p = [g, g * 1.1, g * 1.35];
    }
    let mut zb = vec![f32::INFINITY; n * n];
    let mut ids = vec![Px::Background; n * n];
    let mut at = vec![[0.0f32; 3]; n * n];
    let key = math3::normalize([0.45, 0.70, 0.55]);
    let fill = math3::normalize([-0.6, 0.15, 0.35]);
    let rim = math3::normalize([0.0, 0.4, -1.0]);
    let hair = s.hair.lod(lod);
    let layers = [
        Layer { mesh: &s.head, tris: part_tris(&s.head, "skin"), kind: 0 },
        Layer { mesh: &s.head, tris: part_tris(&s.head, "eyes"), kind: 0 },
        Layer { mesh: hair, tris: part_tris(hair, PART_CAP), kind: 1 },
        Layer { mesh: hair, tris: if cards { part_tris(hair, PART_CARDS) } else { Vec::new() }, kind: 2 },
    ];
    let project = |p: V3| -> [f32; 3] {
        let d = math3::sub(p, eye);
        let z = math3::dot(d, fx);
        let x = math3::dot(d, sx) / z * fl;
        let y = math3::dot(d, ux) / z * fl;
        [(x * 0.5 + 0.5) * n as f32, (0.5 - y * 0.5) * n as f32, z]
    };
    for layer in &layers {
        let m = layer.mesh;
        for t in &layer.tris {
            let sp = [project(m.positions[t[0]]), project(m.positions[t[1]]), project(m.positions[t[2]])];
            if sp.iter().any(|p| p[2] <= 0.05) {
                continue;
            }
            let area = (sp[1][0] - sp[0][0]) * (sp[2][1] - sp[0][1]) - (sp[1][1] - sp[0][1]) * (sp[2][0] - sp[0][0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = sp.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
            let x1 = sp.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max).ceil().min((n - 1) as f32) as usize;
            let y0 = sp.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
            let y1 = sp.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max).ceil().min((n - 1) as f32) as usize;
            if x0 > x1 || y0 > y1 {
                continue;
            }
            let inv = 1.0 / area;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = ((sp[1][0] - x) * (sp[2][1] - y) - (sp[1][1] - y) * (sp[2][0] - x)) * inv;
                    let w1 = ((sp[2][0] - x) * (sp[0][1] - y) - (sp[2][1] - y) * (sp[0][0] - x)) * inv;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    // Perspective-correct weights.
                    let (a, b, c) = (w0 / sp[0][2], w1 / sp[1][2], w2 / sp[2][2]);
                    let zsum = a + b + c;
                    let z = 1.0 / zsum;
                    let idx = py * n + px;
                    if z >= zb[idx] {
                        continue;
                    }
                    let (a, b, c) = (a * z, b * z, c * z);
                    let lerp3 = |v: [[f32; 3]; 3]| [a * v[0][0] + b * v[1][0] + c * v[2][0], a * v[0][1] + b * v[1][1] + c * v[2][1], a * v[0][2] + b * v[1][2] + c * v[2][2]];
                    let mut nrm = math3::normalize(lerp3([m.normals[t[0]], m.normals[t[1]], m.normals[t[2]]]));
                    let pos = lerp3([m.positions[t[0]], m.positions[t[1]], m.positions[t[2]]]);
                    let view = math3::normalize(math3::sub(eye, pos));
                    if math3::dot(nrm, view) < 0.0 {
                        nrm = math3::scale(nrm, -1.0);
                    }
                    // The strand's direction from the tangent (`+U` across the strand) and its sign,
                    // as the hair shader reads it.
                    let strand_of = |nrm: V3| {
                        let tan = lerp3([
                            [m.tangents[t[0]][0], m.tangents[t[0]][1], m.tangents[t[0]][2]],
                            [m.tangents[t[1]][0], m.tangents[t[1]][1], m.tangents[t[1]][2]],
                            [m.tangents[t[2]][0], m.tangents[t[2]][1], m.tangents[t[2]][2]],
                        ]);
                        let w = m.tangents[t[0]][3];
                        math3::normalize(math3::scale(math3::cross(nrm, math3::normalize(tan)), -w))
                    };
                    let (albedo, ao, strand) = match layer.kind {
                        0 => ([0.62f32, 0.42, 0.33], 1.0f32, None),
                        1 if s.mass.is_none() => {
                            // An untextured volume: its colour, lit as hair along its strands.
                            let col = |i: usize| m.colors[i].map(srgb_to_lin);
                            let c0 = col(t[0]);
                            let c1 = col(t[1]);
                            let c2 = col(t[2]);
                            ([a * c0[0] + b * c1[0] + c * c2[0], a * c0[1] + b * c1[1] + c * c2[1], a * c0[2] + b * c1[2] + c * c2[2]], 0.9, Some(strand_of(nrm)))
                        }
                        _ => {
                            // A textured part (the volume with its strand texture, a card with
                            // the card texture), alpha-tested at the texture's cutoff and drawn
                            // from both sides, as the engine's hair shader does; its colour is the
                            // texture's alone (the shader's textured path reads no vertex colour).
                            let uv0 = m.uvs[t[0]];
                            let uv1 = m.uvs[t[1]];
                            let uv2 = m.uvs[t[2]];
                            let u = a * uv0[0] + b * uv1[0] + c * uv2[0];
                            let v = a * uv0[1] + b * uv1[1] + c * uv2[1];
                            let Some(tex) = (if layer.kind == 1 { &s.mass } else { &s.tex }) else { continue };
                            let ts = tex.size as usize;
                            let tx = ((u * ts as f32) as usize).min(ts - 1);
                            let ty = ((v * ts as f32) as usize).min(ts - 1);
                            let o = (ty * ts + tx) * 4;
                            let alpha = f32::from(tex.base_color[o + 3]) / 255.0;
                            if alpha < tex.alpha_cutoff {
                                continue;
                            }
                            let strand = strand_of(nrm);
                            let ao = f32::from(tex.metallic_roughness[o]) / 255.0;
                            ([srgb_to_lin(tex.base_color[o]), srgb_to_lin(tex.base_color[o + 1]), srgb_to_lin(tex.base_color[o + 2])], ao, Some(strand))
                        }
                    };
                    let (albedo, ao) = if layer.kind == 1 && matches!(paint, Paint::Lit) { ([0.25f32; 3], 1.0f32) } else { (albedo, ao) };
                    zb[idx] = z;
                    ids[idx] = match layer.kind {
                        0 => Px::Skin,
                        1 => Px::Volume,
                        _ => Px::Card,
                    };
                    at[idx] = pos;
                    let wrap = |l: V3| ((math3::dot(nrm, l) + 0.3) / 1.3).max(0.0);
                    let diff = 0.18 + 0.80 * wrap(key) + 0.20 * wrap(fill) + 0.10 * wrap(rim);
                    let mut col = [albedo[0] * diff * ao.max(0.35), albedo[1] * diff * ao.max(0.35), albedo[2] * diff * ao.max(0.35)];
                    let h = math3::normalize(math3::add(key, view));
                    // Hair's highlight: a narrow band along the strands, a little lighter and warmer
                    // than the hair (tinted by it), not white.
                    let (spec, tint) = match strand {
                        Some(tn) => {
                            let th = math3::dot(tn, h);
                            ((1.0 - th * th).max(0.0).sqrt().powf(90.0) * ao * wrap(key), [0.05 + 0.9 * albedo[0], 0.04 + 0.8 * albedo[1], 0.03 + 0.6 * albedo[2]])
                        }
                        None => (math3::dot(nrm, h).max(0.0).powf(30.0) * 0.05, [1.0, 1.0, 1.0]),
                    };
                    for k in 0..3 {
                        col[k] += spec * tint[k];
                    }
                    if layer.kind == 1 {
                        match paint {
                            Paint::Shaded | Paint::Lit => {}
                            Paint::Parts(parts) => {
                                // The part of the vertex with the largest weight here.
                                let k = if a >= b && a >= c { 0 } else if b >= c { 1 } else { 2 };
                                col = parts[t[k]];
                            }
                            Paint::Normals => col = [0.5 + 0.5 * nrm[0], 0.5 + 0.5 * nrm[1], 0.5 + 0.5 * nrm[2]].map(|x| srgb_to_lin((x * 255.0) as u8)),
                        }
                    }
                    fb[idx] = col;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(n * n * 4);
    for c in fb {
        out.extend_from_slice(&[lin_to_srgb(c[0]), lin_to_srgb(c[1]), lin_to_srgb(c[2]), 255]);
    }
    (out, ids, at)
}
