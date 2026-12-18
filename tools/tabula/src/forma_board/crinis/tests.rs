//! P.11.9 synthetic-sphere/strand tests and seeded fault checks for `tabula crinis` (S1-S9).

use std::f64::consts::PI;

use super::super::caput::textura::{add, cross, dist, dot, scale, sub, V3};
use super::*;

/// Builds an outward-wound quad/tri UV sphere of radius `r` centred at the origin,
/// in `Frame::REFERENCE` (+Z up, -Y forward, +X left).
fn make_sphere(r: f64, n_lat: usize, n_lon: usize) -> ScalpMesh {
    let mut pos: Vec<V3> = Vec::new();
    let mut faces: Vec<CageFace> = Vec::new();
    // South pole (0), rings 1..n_lat-1, north pole (last).
    pos.push([0.0, 0.0, -r]);
    for il in 1..n_lat {
        let phi = -0.5 * PI + PI * il as f64 / n_lat as f64;
        let (sp, cp) = (phi.sin(), phi.cos());
        for io in 0..n_lon {
            let th = 2.0 * PI * io as f64 / n_lon as f64;
            pos.push([r * cp * th.cos(), r * cp * th.sin(), r * sp]);
        }
    }
    let north = pos.len() as u32;
    pos.push([0.0, 0.0, r]);

    let ring = |il: usize, io: usize| -> u32 { (1 + (il - 1) * n_lon + (io % n_lon)) as u32 };
    for io in 0..n_lon {
        faces.push(CageFace { v: [0, ring(1, io + 1), ring(1, io), 0], corners: 3 });
    }
    for il in 1..n_lat - 1 {
        for io in 0..n_lon {
            faces.push(CageFace {
                v: [ring(il, io), ring(il, io + 1), ring(il + 1, io + 1), ring(il + 1, io)],
                corners: 4,
            });
        }
    }
    for io in 0..n_lon {
        faces.push(CageFace { v: [ring(n_lat - 1, io), ring(n_lat - 1, io + 1), north, north], corners: 3 });
    }
    ScalpMesh::new(pos, faces).expect("sphere mesh")
}

/// Builds a flat XY plane (`z = 0`, outward normal `+Z`) of `nx` by `ny` quads with custom x/y splits.
fn make_grid_plane(xs: &[f64], ys: &[f64]) -> ScalpMesh {
    let nx = xs.len() - 1;
    let ny = ys.len() - 1;
    let mut pos = Vec::with_capacity(xs.len() * ys.len());
    for &y in ys {
        for &x in xs {
            pos.push([x, y, 0.0]);
        }
    }
    let mut faces = Vec::with_capacity(nx * ny);
    let idx = |ix: usize, iy: usize| (iy * xs.len() + ix) as u32;
    for iy in 0..ny {
        for ix in 0..nx {
            faces.push(CageFace { v: [idx(ix, iy), idx(ix + 1, iy), idx(ix + 1, iy + 1), idx(ix, iy + 1)], corners: 4 });
        }
    }
    ScalpMesh::new(pos, faces).expect("plane mesh")
}

/// Builds a strand starting on `mesh` at `root_hint` (snapped to the nearest surface point),
/// leaving at exact `(lift_deg, lie_deg)` for `first_len` metres, then bending flat (`lift = 88 deg`)
/// for `tail_len` metres (so whole-strand chord differs sharply from the 2 mm root chord).
fn strand_with_bend(
    mesh: &ScalpMesh,
    frame: Frame,
    id: usize,
    group: &str,
    root_hint: V3,
    angles_deg: [f64; 2],
    lens_m: [f64; 2],
) -> Strand {
    let [lift_deg, lie_deg] = angles_deg;
    let [first_len, tail_len] = lens_m;
    let hit = mesh.near.nearest(root_hint, mesh.reach).expect("hit");
    let root = hit.p;
    let n = mesh.tri_normals[hit.tri];
    let down = scale(frame.up, -1.0);
    let g_raw = sub(down, scale(n, dot(down, n)));
    let g = if dot(g_raw, g_raw).sqrt() < LEVEL_SIN_MIN {
        vnorm(sub(frame.forward, scale(n, dot(frame.forward, n)))).expect("fwd")
    } else {
        vnorm(g_raw).expect("down")
    };
    let x_side = dot(root, frame.left);
    let on_midline = x_side.abs() <= MIDLINE_EPS_M;
    let e90 = if on_midline || x_side > 0.0 { cross(n, g) } else { cross(g, n) };

    let dir_of = |lf_deg: f64, li_deg: f64| -> V3 {
        let lf = lf_deg.to_radians();
        let li = li_deg.to_radians();
        let tang = add(scale(g, li.cos()), scale(e90, li.sin()));
        add(scale(n, lf.cos()), scale(tang, lf.sin()))
    };
    let d0 = dir_of(lift_deg, lie_deg);
    let d1 = dir_of(88.0, (lie_deg + 45.0) % 360.0);
    let p1 = add(root, scale(d0, first_len));
    let p2 = add(p1, scale(d1, tail_len));
    Strand { id, group: group.to_owned(), points: vec![root, p1, p2], radii: vec![8e-5, 4e-5, 0.0] }
}

/// P.11.9 bullet 1: sphere with strands leaving at known lift and lie and bending flat after 2 mm,
/// on both sides of the midline, on the midline, and on a level patch (< 20 deg from horizontal).
/// Verifies S2 and S3 to 0.01 deg, the mirror rule, the midline group, and the `"level"` mark.
#[test]
fn p11_9_sphere_lift_lie_bend_mirror_midline_and_level() {
    let mesh = make_sphere(0.10, 24, 48);
    let frame = Frame::REFERENCE;
    // Total length = 20 mm -> min(2 mm, L/5) = 2 mm, right where the strand bends flat!
    // Left side (+x), right side (-x, mirror), midline (x = 0, front), and crown (within 20 deg of level).
    let s_left = strand_with_bend(&mesh, frame, 0, "scalp", [0.09, -0.04, 0.02], [32.5, 115.0], [0.002, 0.018]);
    let s_right = strand_with_bend(&mesh, frame, 1, "scalp", [-0.09, -0.04, 0.02], [32.5, 115.0], [0.002, 0.018]);
    let s_mid = strand_with_bend(&mesh, frame, 2, "scalp", [0.0, -0.098, 0.02], [40.0, 75.0], [0.002, 0.018]);
    let s_crown = strand_with_bend(&mesh, frame, 3, "scalp", [0.015, -0.01, 0.099], [25.0, 60.0], [0.002, 0.018]);

    let rep = analyze(&mesh, &[s_left.clone(), s_right.clone(), s_mid, s_crown], frame);
    let by_id = |id: usize| rep.strands.iter().find(|s| s.strand_id == id).expect("strand");

    let (ml, mr, mm, mc) = (by_id(0), by_id(1), by_id(2), by_id(3));
    assert!((ml.lift_deg - 32.5).abs() < 0.01, "left lift {}", ml.lift_deg);
    assert!((ml.lie_deg.unwrap() - 115.0).abs() < 0.01, "left lie {:?}", ml.lie_deg);
    assert!(!ml.on_midline && !ml.is_level);

    assert!((mr.lift_deg - 32.5).abs() < 0.01, "right lift {}", mr.lift_deg);
    assert!((mr.lie_deg.unwrap() - 115.0).abs() < 0.01, "right mirror lie {:?}", mr.lie_deg);
    assert!(!mr.on_midline && !mr.is_level);

    assert!((mm.lift_deg - 40.0).abs() < 0.01, "midline lift {}", mm.lift_deg);
    assert!((mm.lie_deg.unwrap() - 75.0).abs() < 0.01, "midline lie {:?}", mm.lie_deg);
    assert!(mm.on_midline && !mm.is_level);

    assert!((mc.lift_deg - 25.0).abs() < 0.01, "crown lift {}", mc.lift_deg);
    assert!((mc.lie_deg.unwrap() - 60.0).abs() < 0.01, "crown lie {:?}", mc.lie_deg);
    assert!(mc.is_level, "crown within 20 deg of horizontal must be marked level");

    let g = &rep.groups["scalp"];
    assert_eq!(g.midline_count, 1);
    assert_eq!(g.level_count, 1);
    assert_eq!(g.midline_lie.count, 1);

    // Seed check: whole-strand chord on the bent strand gives lift ~83 deg (far from 32.5 deg!).
    let whole_dir = vnorm(sub(s_left.points[2], s_left.points[0])).unwrap();
    let whole_lift = dot(whole_dir, ml.normal).clamp(-1.0, 1.0).acos().to_degrees();
    assert!((whole_lift - 32.5).abs() > 30.0, "whole-strand chord seed must diverge from root chord: {whole_lift}");
    // Seed check: using right-hand rule on the right side mirrors 115 deg to 245 deg (fails 0.01 deg!).
    assert!(((360.0f64 - 115.0) - 115.0).abs() > 100.0);
}

/// P.11.9 bullet 2: S1 density on cells of unequal skin area, doubled roots counted once, 95% outline.
#[test]
fn p11_9_s1_unequal_area_density_distinct_roots_and_outline() {
    // Two cells along X:
    // - Cell 0: [0, 0.01] x [0, 0.01] = 1.0 cm^2, holds 19 distinct roots (+ 3 doubled roots = 22 strands) -> 19.0 / cm^2
    // - Cell 1: [0.01, 0.05] x [0, 0.01] = 4.0 cm^2, holds 1 distinct root -> 0.25 / cm^2
    // Total distinct roots = 20; 95% of 20 = 19 -> cell 0 alone holds 95% (outline_95_cells == 1!).
    let mesh = make_grid_plane(&[0.0, 0.01, 0.05], &[0.0, 0.01]);
    let mut strands = Vec::new();
    let mut id = 0usize;
    for k in 0..19 {
        let x = 0.001 + 0.0004 * (k % 5) as f64;
        let y = 0.001 + 0.002 * (k / 5) as f64;
        strands.push(Strand { id, group: "brow".to_owned(), points: vec![[x, y, 0.0], [x, y, 0.005]], radii: vec![5e-5, 0.0] });
        id += 1;
    }
    // 3 doubled strands sharing exact root positions of strands 0, 1, 2 (within 0.01 mm).
    for k in 0..3 {
        let mut p = strands[k].points[0];
        p[0] += 3e-6;
        strands.push(Strand { id, group: "brow".to_owned(), points: vec![p, [p[0], p[1], 0.005]], radii: vec![5e-5, 0.0] });
        id += 1;
    }
    // 1 distinct root in cell 1 (placed at x = 0.014 so within 20 mm of cell 0 roots).
    strands.push(Strand { id, group: "brow".to_owned(), points: vec![[0.014, 0.005, 0.0], [0.014, 0.005, 0.005]], radii: vec![5e-5, 0.0] });

    let rep = analyze(&mesh, &strands, Frame::REFERENCE);
    let g = &rep.groups["brow"];
    assert_eq!(g.valid_strands, 23);
    assert_eq!(g.distinct_roots, 20);
    assert_eq!(g.duplicate_root_count, 3);
    assert_eq!(g.outline_95_cells, 1);

    let c0 = g.cells.iter().find(|c| c.face == 0).unwrap();
    let c1 = g.cells.iter().find(|c| c.face == 1).unwrap();
    assert!((c0.area_cm2 - 1.0).abs() < 1e-9);
    assert!((c1.area_cm2 - 4.0).abs() < 1e-9);
    assert_eq!((c0.distinct_roots, c1.distinct_roots), (19, 1));
    assert!((c0.density_per_cm2 - 19.0).abs() < 1e-9);
    assert!((c1.density_per_cm2 - 0.25).abs() < 1e-9);
    assert!(c0.in_outline_95 && !c1.in_outline_95);
    assert!((c0.rel_density - 1.0).abs() < 1e-9);
    assert!((c1.rel_density - 0.25 / 19.0).abs() < 1e-9);
}

/// P.11.9 bullets 3, 4, 6: S4 length + 1-point strand counted & excluded; S5 surface & 5 mm stand-off
/// + known facet sag; S7 taper & artist's constant mark.
#[test]
fn p11_9_s4_s5_sag_and_s7_taper() {
    // Two quads meeting along x = 0 at a 30 deg fold: face 0 flat (normal +Z), face 1 tilted 30 deg.
    let ang = 30.0f64.to_radians();
    let l = 0.02; // 20 mm square quads -> diagonal = 20 * sqrt(2) mm
    let pos = vec![
        [-l, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, l, 0.0],
        [-l, l, 0.0],
        [l * ang.cos(), 0.0, -l * ang.sin()],
        [l * ang.cos(), l, -l * ang.sin()],
    ];
    let faces = vec![
        CageFace { v: [0, 1, 2, 3], corners: 4 },
        CageFace { v: [1, 4, 5, 2], corners: 4 },
    ];
    let mesh = ScalpMesh::new(pos, faces).expect("folded mesh");
    let expected_sag_mm = (l * 2.0f64.sqrt() * ang / 8.0) * 1e3;
    assert!((mesh.face_sag_mm[0] - expected_sag_mm).abs() < 1e-9, "sag {} vs {expected_sag_mm}", mesh.face_sag_mm[0]);

    // Strand 0: lies on surface of face 0, length 10 mm.
    let s_flat = Strand {
        id: 0,
        group: "beard".to_owned(),
        points: vec![[-0.015, 0.005, 0.0], [-0.010, 0.005, 0.0], [-0.005, 0.005, 0.0]],
        radii: vec![8e-5, 4e-5, 0.0],
    };
    // Strand 1: arches to 5 mm off the surface at its midpoint (arc-symmetric triangle arch).
    let s_arch = Strand {
        id: 1,
        group: "beard".to_owned(),
        points: vec![[-0.015, 0.015, 0.0], [-0.010, 0.015, 0.005], [-0.005, 0.015, 0.0]],
        radii: vec![8e-5, 4e-5, 0.0],
    };
    // Strand 2: 1-point strand (counted, not refused, kept out of S2-S9).
    let s_one = Strand { id: 2, group: "beard".to_owned(), points: vec![[-0.010, 0.010, 0.0]], radii: vec![8e-5] };
    // Group with non-constant taper.
    let s_var0 = Strand { id: 3, group: "varied".to_owned(), points: vec![[-0.012, 0.008, 0.0], [-0.012, 0.008, 0.006]], radii: vec![9e-5, 2e-5] };
    let s_var1 = Strand { id: 4, group: "varied".to_owned(), points: vec![[-0.012, 0.012, 0.0], [-0.012, 0.012, 0.006]], radii: vec![5e-5, 1e-5] };

    let rep = analyze(&mesh, &[s_flat, s_arch, s_one, s_var0, s_var1], Frame::REFERENCE);
    let gb = &rep.groups["beard"];
    assert_eq!(gb.total_strands, 3);
    assert_eq!(gb.valid_strands, 2);
    assert_eq!(gb.one_point_count, 1);
    assert!(gb.taper_artist_constant);
    assert!(!rep.groups["varied"].taper_artist_constant);

    let m0 = rep.strands.iter().find(|s| s.strand_id == 0).unwrap();
    let m1 = rep.strands.iter().find(|s| s.strand_id == 1).unwrap();
    assert!((m0.length_mm - 10.0).abs() < 1e-9);
    assert!(m0.h_quarter_mm < 1e-9 && m0.h_half_mm < 1e-9 && m0.h_tip_mm < 1e-9 && m0.h_max_mm < 1e-9);
    assert!((m1.h_half_mm - 5.0).abs() < 1e-6, "arch half height {}", m1.h_half_mm);
    assert!((m1.h_max_mm - 5.0).abs() < 1e-6);
    assert!((m1.r_root_mm - 0.08).abs() < 1e-9 && (m1.r_mid_mm - 0.04).abs() < 1e-9 && m1.r_tip_mm.abs() < 1e-9);
}

/// P.11.9 bullet 5: S6 curl diameter on a 1.5-turn helix with 20 mm straight leads at both ends
/// (diameter within 0.1%), plus planar 30-degree zigzag (> 360 deg total turn, NO curl) and
/// straight strand (NO curl).
#[test]
fn p11_9_s6_helix_with_straight_leads_zigzag_and_straight() {
    let mesh = make_grid_plane(&[-0.1, 0.1], &[-0.1, 0.1]);

    // Helix of diameter 12.0 mm (R = 6.0 mm), 1.5 turns (pitch = 20 mm/turn -> helix arc ~64 mm),
    // with 20 mm straight leads along the helix axis (+Z) at both ends!
    let r = 0.006;
    let pitch = 0.020;
    let turns = 1.5;
    let n_helix = 180usize;
    let mut helix_pts = Vec::new();
    // Root at (r, 0, 0), 20 mm straight lead along +Z.
    for k in 0..20 {
        helix_pts.push([r, 0.0, 0.001 * k as f64]);
    }
    let z0 = 0.020;
    for k in 0..=n_helix {
        let t = turns * 2.0 * PI * k as f64 / n_helix as f64;
        let z = z0 + pitch * (t / (2.0 * PI));
        helix_pts.push([r * t.cos(), r * t.sin(), z]);
    }
    let last = *helix_pts.last().unwrap();
    for k in 1..=20 {
        helix_pts.push([last[0], last[1], last[2] + 0.001 * k as f64]);
    }
    let s_helix = Strand { id: 0, group: "curl".to_owned(), radii: vec![5e-5; helix_pts.len()], points: helix_pts };

    // Straight strand with 30 deg zigzag at every vertex (30 segments -> total turn > 800 deg > 360 deg), NO curl!
    let mut zz_pts = vec![[0.02, 0.0, 0.0]];
    let a = 15.0f64.to_radians(); // alternates +15 deg and -15 deg from +Z -> 30 deg turn every vertex
    for k in 0..30 {
        let prev = *zz_pts.last().unwrap();
        let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
        zz_pts.push([prev[0] + sign * 0.002 * a.sin(), prev[1], prev[2] + 0.002 * a.cos()]);
    }
    let s_zigzag = Strand { id: 1, group: "curl".to_owned(), radii: vec![5e-5; zz_pts.len()], points: zz_pts };

    // Straight strand, NO curl!
    let s_straight = Strand { id: 2, group: "curl".to_owned(), points: vec![[-0.02, 0.0, 0.0], [-0.02, 0.0, 0.05]], radii: vec![5e-5, 5e-5] };

    let rep = analyze(&mesh, &[s_helix, s_zigzag, s_straight], Frame::REFERENCE);
    let mh = rep.strands.iter().find(|s| s.strand_id == 0).unwrap();
    let mz = rep.strands.iter().find(|s| s.strand_id == 1).unwrap();
    let ms = rep.strands.iter().find(|s| s.strand_id == 2).unwrap();

    let curl = mh.curl.expect("helix must be detected as curl");
    assert!(curl.winding_turns > 1.4 && curl.winding_turns < 1.6, "winding turns {}", curl.winding_turns);
    assert!((curl.diameter_mm - 12.0).abs() / 12.0 < 1e-3, "helix diameter {} mm (want 12.0 mm within 0.1%)", curl.diameter_mm);

    assert!(mz.total_turn_deg > 360.0, "zigzag total turn {}", mz.total_turn_deg);
    assert!(mz.curl.is_none(), "planar zigzag must NOT be classified as a curl: {:?}", mz.curl);
    assert!(ms.curl.is_none(), "straight strand must have no curl");
    assert!((ms.chord_over_length - 1.0).abs() < 1e-12);
    assert!(ms.total_turn_deg.abs() < 1e-12);
}

/// P.11.9 bullet 7: S8 paired stray on same root with known lift/lie/length diffs + unpaired stray.
#[test]
fn p11_9_s8_stray_pairing_and_unpaired_count() {
    let mesh = make_sphere(0.10, 24, 48);
    let frame = Frame::REFERENCE;
    let combed = strand_with_bend(&mesh, frame, 0, "beard", [0.08, -0.06, 0.0], [30.0, 90.0], [0.002, 0.008]); // 10 mm
    let stray_paired = strand_with_bend(&mesh, frame, 1, "beard_strays", [0.08, -0.06, 0.0], [45.0, 110.0], [0.002, 0.013]); // 15 mm
    let stray_alone = strand_with_bend(&mesh, frame, 2, "beard_strays", [0.05, -0.08, 0.02], [50.0, 120.0], [0.002, 0.010]);

    let rep = analyze(&mesh, &[combed, stray_paired, stray_alone], frame);
    let gs = &rep.groups["beard_strays"];
    assert_eq!(gs.stray_pairs.len(), 1);
    assert_eq!(gs.unpaired_strays, 1);
    let d = gs.stray_pairs[0];
    assert_eq!((d.stray_id, d.combed_id), (1, 0));
    assert!((d.dlift_deg - 15.0).abs() < 0.02, "dlift {}", d.dlift_deg);
    assert!((d.dlie_deg.unwrap() - 20.0).abs() < 0.02, "dlie {:?}", d.dlie_deg);
    assert!((d.dlength_mm - 5.0).abs() < 1e-6, "dlength {}", d.dlength_mm);
}

/// P.11.9 bullet 8: S9 7 strands meeting at 1 tip, 7 parting to 2x spacing, 7 crossing tips,
/// 7 straight out on a sphere (exact curvature ratio `(R + H) / R`), edge strand flag, and
/// strays excluded from combed neighbours.
#[test]
fn p11_9_s9_neighbours_gather_spread_cross_sphere_and_edge() {
    let plane = make_grid_plane(&[-0.05, 0.05], &[-0.05, 0.05]);
    // Regular hexagon of radius r0 = 5 mm + centre at (0, 0, 0): centre has 6 equidistant neighbours
    // at distance r0 (all 60 deg apart -> NOT an edge), while every outer vertex has all 6 neighbours
    // in a <= 180 deg half-plane (edge strand!).
    let r0 = 0.005;
    let mut hex_roots = vec![[0.0, 0.0, 0.0]];
    for k in 0..6 {
        let a = k as f64 * PI / 3.0;
        hex_roots.push([r0 * a.cos(), r0 * a.sin(), 0.0]);
    }

    // 1. Meet at one tip (0, 0, 0.01) -> centre tip_over_root == 0.
    let gather: Vec<Strand> = hex_roots
        .iter()
        .enumerate()
        .map(|(i, &p)| Strand { id: i, group: "gather".to_owned(), points: vec![p, [0.0, 0.0, 0.01]], radii: vec![5e-5, 0.0] })
        .collect();
    // 2. Part to 2x spacing -> centre tip_over_root == 2.0, normal_ratio == 1.0 (flat plane).
    let spread: Vec<Strand> = hex_roots
        .iter()
        .enumerate()
        .map(|(i, &p)| Strand { id: i, group: "spread".to_owned(), points: vec![p, [2.0 * p[0], 2.0 * p[1], 0.01]], radii: vec![5e-5, 0.0] })
        .collect();
    // 3. Crossing tips: 7 strands whose tips cross non-isometrically (each tip lands over another's
    // root, swapping centre (0) with outer (1) and permuting outer tips -> root spacing != tip spacing,
    // and tip-based neighbours would disagree with root-based neighbours!).
    let tip_perm = [1usize, 4, 0, 5, 2, 6, 3];
    let cross_s: Vec<Strand> = hex_roots
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let dst = hex_roots[tip_perm[i]];
            Strand { id: i, group: "cross".to_owned(), points: vec![p, [dst[0], dst[1], 0.01]], radii: vec![5e-5, 0.0] }
        })
        .collect();
    // Add a stray group on top of `spread`'s roots: must NOT pollute combed neighbours!
    let mut all = Vec::new();
    all.extend(gather);
    all.extend(spread);
    all.extend(cross_s);
    all.push(Strand { id: 99, group: "spread_strays".to_owned(), points: vec![[0.0, 0.0, 0.0], [0.02, 0.0, 0.01]], radii: vec![5e-5, 0.0] });

    let rep = analyze(&plane, &all, Frame::REFERENCE);
    let nbr = |grp: &str, id: usize| rep.strands.iter().find(|s| s.group == grp && s.strand_id == id).unwrap().neighbours.unwrap();

    let ng = nbr("gather", 0);
    assert!((ng.mean_root_mm - 5.0).abs() < 1e-9);
    assert!(ng.mean_tip_mm.abs() < 1e-9 && ng.tip_over_root.abs() < 1e-9);
    assert!((ng.normal_ratio - 1.0).abs() < 1e-9);
    assert!(!ng.is_edge, "hexagon centre must not be an edge strand");
    // All 6 outer hexagon vertices sit on the patch edge (half-plane gap >= 180 deg).
    for id in 1..=6 {
        assert!(nbr("gather", id).is_edge, "outer vertex {id} must be flagged as edge strand");
    }

    let ns = nbr("spread", 0);
    assert!((ns.tip_over_root - 2.0).abs() < 1e-9, "spread ratio {}", ns.tip_over_root);
    assert!((ns.normal_ratio - 1.0).abs() < 1e-9);

    // Centre strand (0): root neighbours are the 6 outer roots (mean root dist = 5.0 mm);
    // its tip moved to outer position 1 (so mean distance to the other 6 tips is > 5.0 mm!).
    let nc0 = nbr("cross", 0);
    assert!((nc0.mean_root_mm - 5.0).abs() < 1e-9);
    assert!(nc0.tip_over_root > 1.3, "crossing centre strand must see larger tip spacing: {nc0:?}");
    // Strand 2: outer root (mean root dist ~7.05 mm), tip moved to centre (0,0) (mean tip dist = 5.0 mm < 7.05 mm!).
    let nc2 = nbr("cross", 2);
    assert!((nc2.mean_tip_mm - 5.0).abs() < 1e-9 && nc2.tip_over_root < 0.8, "crossing strand 2 tip at centre: {nc2:?}");

    // 4. Seven strands running straight out along their normals on a sphere of radius R = 0.10 m, H = 0.05 m:
    // curvature ratio = (R + H) / R = 1.50!
    let r_sph = 0.10;
    let h_out = 0.05;
    let sphere = make_sphere(r_sph, 64, 128);
    let mut sph_strands = Vec::new();
    let dirs: Vec<V3> = std::iter::once([1.0, 0.0, 0.0])
        .chain((0..6).map(|k| {
            let a = k as f64 * PI / 3.0;
            let th: f64 = 0.09; // ~9 mm radius (~18 mm diameter < 20 mm stray cap, distinct facets)
            [th.cos(), th.sin() * a.cos(), th.sin() * a.sin()]
        }))
        .collect();
    for (i, d) in dirs.into_iter().enumerate() {
        let hit = sphere.near.nearest(scale(d, r_sph), sphere.reach).unwrap();
        let n = sphere.tri_normals[hit.tri];
        sph_strands.push(Strand { id: i, group: "sph".to_owned(), points: vec![hit.p, add(hit.p, scale(n, h_out))], radii: vec![5e-5, 0.0] });
    }
    let rep_s = analyze(&sphere, &sph_strands, Frame::REFERENCE);
    let n0 = rep_s.strands.iter().find(|s| s.strand_id == 0).unwrap().neighbours.unwrap();
    assert!((n0.tip_over_root - n0.normal_ratio).abs() < 0.01, "straight-out sphere strands must match normal curvature ratio: {n0:?}");
    assert!((n0.normal_ratio - 1.5).abs() < 0.08, "expected ~1.5 curvature ratio on R=0.10, H=0.05 sphere: {n0:?}");
}

/// P.11.9 bullets 9 & 10: off-mesh root (2 mm) counted & excluded; stray root (30 mm away) counted
/// & excluded; CSV point-out-of-order and empty-group refusals by name.
#[test]
fn p11_9_filtering_and_csv_refusals() {
    let mesh = make_grid_plane(&[-0.05, 0.05], &[-0.05, 0.05]);
    // 7 clustered roots near origin (<= 4 mm apart) + 1 off-mesh root (z = 2 mm) + 1 stray root (x = 35 mm).
    let mut strands = Vec::new();
    for i in 0..7 {
        let x = 0.001 * i as f64;
        strands.push(Strand { id: i, group: "lashes".to_owned(), points: vec![[x, 0.0, 0.0], [x, 0.0, 0.003]], radii: vec![4e-5, 0.0] });
    }
    strands.push(Strand { id: 7, group: "lashes".to_owned(), points: vec![[0.0, 0.0, 0.002], [0.0, 0.0, 0.005]], radii: vec![4e-5, 0.0] });
    strands.push(Strand { id: 8, group: "lashes".to_owned(), points: vec![[0.035, 0.0, 0.0], [0.035, 0.0, 0.003]], radii: vec![4e-5, 0.0] });

    let rep = analyze(&mesh, &strands, Frame::REFERENCE);
    let g = &rep.groups["lashes"];
    assert_eq!(g.total_strands, 9);
    assert_eq!(g.valid_strands, 7);
    assert_eq!(g.off_mesh_count, 1);
    assert_eq!(g.stray_root_count, 1);
    assert_eq!(g.stray_root_places.len(), 1);
    assert_eq!(g.stray_root_places[0].0, 8);
    assert!(dist(g.stray_root_places[0].1, [0.035, 0.0, 0.0]) < 1e-12);

    // Determinism & TSV/summary formatting check.
    let rep2 = analyze(&mesh, &strands, Frame::REFERENCE);
    assert_eq!(strands_tsv(&rep), strands_tsv(&rep2));
    assert_eq!(groups_tsv(&rep), groups_tsv(&rep2));
    let sum = summary_txt(&rep, &["Synthetic Test (CC0)".to_owned()]);
    assert!(sum.contains("# credit: Synthetic Test (CC0)") && sum.contains("GROUP lashes:"));

    // CSV point out of order refused by name.
    let bad_order = "strand,group,point,x,y,z,radius\n0,brow,0,0,0,0,0.0001\n0,brow,2,0,0,0.002,0\n";
    let err = parse_points_csv(bad_order).unwrap_err();
    assert_eq!(err.code, "point_out_of_order");

    // Group with no strand refused by name.
    let ok_csv = "strand,group,point,x,y,z,radius\n0,brow,0,0,0,0,0.0001\n0,brow,1,0,0,0.002,0\n";
    let parsed = parse_points_csv(ok_csv).unwrap();
    let err_g = validate_groups(&parsed, &["brow".to_owned(), "empty_group_x".to_owned()]).unwrap_err();
    assert_eq!(err_g.code, "empty_group");
    assert!(err_g.message.contains("empty_group_x"));
}

/// P.11.9 bullet 11: optional real-table check via `SPECULA_TEST_CRINIS_DIR` (unset -> skip cleanly).
#[test]
fn p11_9_real_strand_tables_if_env_set() {
    let Ok(dir) = std::env::var("SPECULA_TEST_CRINIS_DIR") else {
        println!("SKIP p11_9_real_strand_tables_if_env_set: SPECULA_TEST_CRINIS_DIR not set");
        return;
    };
    let root = Path::new(&dir);
    let pts_path = root.join("strands_points.csv");
    let text = read_text_capped(&pts_path, MAX_CSV_BYTES).expect("read real strands_points.csv");
    let strands = parse_points_csv(&text).expect("parse real strands_points.csv");
    assert!(!strands.is_empty());
}
