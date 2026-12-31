use super::*;
use specula_asset_ir::{GeometryIR, HandleKind, JointIR, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR};

const ID: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
#[inline] fn sq(x: f32) -> f32 { x * x }
fn sock(name: &str, p: [f32; 3]) -> SocketIR { SocketIR { name: name.into(), parent_joint: None, position: p, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0, sweep_envelope: None, tags: BTreeMap::new() } }
fn jt(name: &str, parent: Option<u16>, t: [f32; 3]) -> JointIR { JointIR { name: name.into(), parent, bind_translation: t, bind_rotation: [0.0, 0.0, 0.0, 1.0], bind_scale: [1.0; 3], inverse_bind_matrix: ID, tail_hint: None } }

fn add_grid_patch(g: &mut GeometryIR, nx: usize, ny: usize, f: &dyn Fn(usize, usize) -> [f32; 3]) -> (u32, u32) {
    let i0 = g.indices.len() as u32;
    let base = g.positions.len() as u32;
    for iy in 0..=ny { for ix in 0..=nx { g.positions.push(f(ix, iy)); } }
    let cols = (nx + 1) as u32;
    for iy in 0..ny as u32 { for ix in 0..nx as u32 { let v = base + iy * cols + ix; g.indices.extend_from_slice(&[v, v + 1, v + cols + 1, v, v + cols + 1, v + cols]); } }
    (i0, g.indices.len() as u32 - i0)
}

fn add_eye_globe(g: &mut GeometryIR, ctr: [f32; 3], r_sclera: f32, cornea_bulge: f32) -> (u32, u32) {
    let i0 = g.indices.len() as u32;
    let base = g.positions.len() as u32;
    let (st, sl) = (18usize, 28usize);
    for i in 0..=st {
        let th = (i as f32 / st as f32) * PI; // 0 = +Z anterior cornea apex
        let (sth, cth) = dmath::sin_cos(th);
        let bulge = if th < 0.50 { cornea_bulge * sq(dmath::cos((th / 0.50) * (PI * 0.5))) } else { 0.0 };
        let r = r_sclera + bulge;
        for j in 0..=sl {
            let ph = (j as f32 / sl as f32) * core::f32::consts::TAU;
            let (sph, cph) = dmath::sin_cos(ph);
            g.positions.push([ctr[0] + r * sth * cph, ctr[1] + r * sth * sph, ctr[2] + r * cth]);
        }
    }
    let cols = (sl + 1) as u32;
    for i in 0..st as u32 { for j in 0..sl as u32 { let a = base + i * cols + j; g.indices.extend_from_slice(&[a, a + cols, a + 1, a + 1, a + cols, a + cols + 1]); } }
    (i0, g.indices.len() as u32 - i0)
}

#[test]
fn g1_forehead_brow_fury_passes_anatomical_and_fails_alien_forehead_flat_brow() {
    let build = |good: bool| -> (AssetIR, Vec<[f32; 3]>) {
        let mut g = GeometryIR::default();
        // Smooth forehead + brow ridge patch (`x in [-0.06, 0.06], y in [1.655, 1.74]`).
        let overhang = if good { 0.0035 } else { -0.0012 };
        let (s0, sn) = add_grid_patch(&mut g, 16, 12, &|ix, iy| {
            let x = -0.06 + 0.12 * (ix as f32 / 16.0);
            let y = 1.655 + 0.085 * (iy as f32 / 12.0);
            let ridge = if !good && iy == 6 { 0.014 } else { 0.0 }; // Cage ridge failure on bad
            let brow_bump = overhang * dmath::exp(-0.5 * sq((y - 1.662) / 0.010));
            [x, y, 0.094 + brow_bump + ridge - 0.002 * sq(x / 0.06)]
        });
        g.submeshes.push(SubmeshIR { name: "skin:head".into(), material_index: 0, first_index: s0, index_count: sn, zone_bit: None });
        let (e0, en) = add_eye_globe(&mut g, [0.032, 1.645, 0.082], 0.0122, 0.0);
        g.submeshes.push(SubmeshIR { name: "__specula_eyes".into(), material_index: 1, first_index: e0, index_count: en, zone_bit: None });
        // Scalp hair boundary (`good: y = 1.716 -> third = 0.30`; `bad: y = 1.745 -> third = 0.39`).
        let hl_y = if good { 1.716 } else { 1.745 };
        let (h0, hn) = add_grid_patch(&mut g, 4, 2, &|ix, iy| [-0.04 + 0.08 * (ix as f32 / 4.0), hl_y + 0.02 * iy as f32, 0.090]);
        g.submeshes.push(SubmeshIR { name: "hair_cap".into(), material_index: 2, first_index: h0, index_count: hn, zone_bit: None });
        // Left & right 3D brow patches.
        let (gap_h, band_h) = if good { (0.0075f32, 0.0085f32) } else { (0.0125f32, 0.0040f32) };
        let brow_i0 = g.indices.len() as u32;
        let brow_v0 = g.positions.len();
        for sign in [1.0f32, -1.0] {
            add_grid_patch(&mut g, 8, 3, &|ix, iy| {
                let u = ix as f32 / 8.0;
                [sign * (gap_h + 0.042 * u), 1.664 + band_h * (iy as f32 / 3.0), 0.098]
            });
        }
        let brow_v1 = g.positions.len();
        g.submeshes.push(SubmeshIR { name: "brow_cards".into(), material_index: 3, first_index: brow_i0, index_count: g.indices.len() as u32 - brow_i0, zone_bit: None });

        let mut fury = g.positions.clone();
        for v in brow_v0..brow_v1 {
            let u = ((g.positions[v][0].abs() - gap_h) / 0.042).clamp(0.0, 1.0);
            let sgn = g.positions[v][0].signum();
            if good {
                // Pivoted Fury AU4: -10.5 mm medial drop, +3.5 mm lateral hold (~18 deg V-tilt), -4.5 mm knit, +3.2 mm forward dz.
                fury[v][1] += -0.0105 * (1.0 - u) + 0.0035 * u;
                fury[v][0] -= sgn * 0.0045 * (1.0 - u);
                fury[v][2] += 0.0032 * (1.0 - u);
            } else {
                // Horizontal 3.5 mm flat drop, 0 deg V-tilt, 1 mm knit, 0 dz!
                fury[v][1] -= 0.0035;
                fury[v][0] -= sgn * 0.0010;
            }
        }
        let mut a = AssetIR::new("g1_test");
        a.geometry = g;
        a.materials = vec![
            MaterialSlotIR { name: "skin".into(), ..Default::default() },
            MaterialSlotIR { name: "eye".into(), ..Default::default() },
            MaterialSlotIR { name: "hair+__pilus_mass_01".into(), ..Default::default() },
            MaterialSlotIR { name: "brow+__pilus_cards_01".into(), ..Default::default() },
        ];
        a.sockets = vec![sock("head.face.glabella", [0.0, 1.660, 0.095]), sock("head.face.menton", [0.0, 1.530, 0.080]), sock("head.eye_l.center", [0.032, 1.645, 0.082]), sock("head.face.tragion_l", [0.072, 1.620, 0.0])];
        (a, fury)
    };
    let (good, g_fury) = build(true);
    let rg = audit_forehead_brow_fury(&good, &good.geometry.positions, Some(&g_fury), &ForeheadBrowFuryConfig::default());
    assert!(rg.passed, "good G1 head+fury must pass: {:?}\n{}", rg.failures, rg.to_json());
    let (bad, b_fury) = build(false);
    let rb = audit_forehead_brow_fury(&bad, &bad.geometry.positions, Some(&b_fury), &ForeheadBrowFuryConfig::default());
    assert!(!rb.passed && rb.failures.len() >= 7, "bad alien forehead + horizontal brow must fail every G1 check: {:?}", rb.failures);
}

#[test]
fn g2_eyelid_cornea_passes_curved_fold_and_dome_and_fails_flat_lid_sphere_eye() {
    let build = |good: bool| -> AssetIR {
        let mut g = GeometryIR::default();
        let eye_c = [0.032f32, 1.645, 0.082];
        let r_s = 0.01235f32;
        let (e0, en) = add_eye_globe(&mut g, eye_c, r_s, if good { 0.00085 } else { 0.0 });
        g.submeshes.push(SubmeshIR { name: "__specula_eyes".into(), material_index: 1, first_index: e0, index_count: en, zone_bit: None });
        // Upper + lower curved periorbital skin shell around left eyeball.
        let y_up = eye_c[1] + 0.0045;
        let y_lo = eye_c[1] - 0.0045;
        let (u0, un) = add_grid_patch(&mut g, 12, 14, &|ix, iy| {
            let x = eye_c[0] - 0.009 + 0.018 * (ix as f32 / 12.0);
            let dy = 0.015 * (iy as f32 / 14.0);
            let y = y_up + dy;
            let r_off = if iy == 0 {
                if good { 0.00045 } else { 0.0022 } // inner wrap margin vs floating gap
            } else if good {
                // Pretarsal +2.4 mm, supratarsal crease trough +0.8 mm at dy=6.5 mm, preseptal fold +4.2 mm at dy=12 mm.
                let tars = 0.0024 * dmath::exp(-0.5 * sq((dy - 0.0025) / 0.0018));
                let sulc = -0.0017 * dmath::exp(-0.5 * sq((dy - 0.0065) / 0.0016));
                let fold = 0.0042 * dmath::exp(-0.5 * sq((dy - 0.0120) / 0.0026));
                (0.0022 + tars * 0.3 + sulc + fold * 0.55).max(0.0007)
            } else {
                0.0032 + 0.0008 * (dy / 0.015) // flat/inverted dome
            };
            let rr = r_s + r_off;
            let dx = x - eye_c[0];
            let dyy = y - eye_c[1];
            let dz = (rr * rr - dx * dx - dyy * dyy).max(1e-6).sqrt();
            [x, y, eye_c[2] + dz]
        });
        let (l0, ln) = add_grid_patch(&mut g, 10, 10, &|ix, iy| {
            let x = eye_c[0] - 0.008 + 0.016 * (ix as f32 / 10.0);
            let dy = 0.011 * (iy as f32 / 10.0);
            let y = y_lo - dy;
            let r_off = if good {
                0.0018 + 0.0014 * dmath::exp(-0.5 * sq((dy - 0.0035) / 0.0015))
            } else {
                0.0020 + 0.0001 * dmath::exp(-0.5 * sq((dy - 0.0035) / 0.0015))
            };
            let rr = r_s + r_off;
            let (dx, dyy) = (x - eye_c[0], y - eye_c[1]);
            [x, y, eye_c[2] + (rr * rr - dx * dx - dyy * dyy).max(1e-6).sqrt()]
        });
        g.submeshes.push(SubmeshIR { name: "skin:eyelid".into(), material_index: 0, first_index: u0, index_count: un + ln, zone_bit: None });
        let mut a = AssetIR::new("g2_test");
        a.geometry = g;
        a.materials = vec![MaterialSlotIR { name: "skin".into(), ..Default::default() }, MaterialSlotIR { name: "eye".into(), ..Default::default() }];
        a.sockets = vec![sock("head.eye_l.center", eye_c), sock("head.eye_l.upper", [eye_c[0], y_up, eye_c[2] + r_s]), sock("head.eye_l.lower", [eye_c[0], y_lo, eye_c[2] + r_s])];
        a.provenance = Some(ProvenanceTableIR { entries: vec![
            ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.eyelid_upper".into()), triangle_ranges: vec![(u0 / 3, (u0 + un) / 3)], vertex_ranges: vec![], triangle_count: (un / 3) as usize, vertex_count: 0 },
            ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.eyelid_lower".into()), triangle_ranges: vec![(l0 / 3, (l0 + ln) / 3)], vertex_ranges: vec![], triangle_count: (ln / 3) as usize, vertex_count: 0 },
        ] });
        a
    };
    let rg = audit_eyelid_cornea_geo(&build(true), &build(true).geometry.positions, &EyelidCorneaGeoConfig::default());
    assert!(rg.passed, "curved eyelid + corneal dome must pass G2-geo: {:?}\n{}", rg.failures, rg.to_json());
    let rb = audit_eyelid_cornea_geo(&build(false), &build(false).geometry.positions, &EyelidCorneaGeoConfig::default());
    assert!(!rb.passed && rb.failures.len() >= 4, "flat eyelid + spherical eye must fail G2-geo: {:?}", rb.failures);
}

#[test]
fn g4_ear_morphology_passes_sculpted_hanging_lobule_and_fails_glued_bean_ear() {
    let build = |good: bool| -> AssetIR {
        let mut g = GeometryIR::default();
        let (h, w) = if good { (0.063f32, 0.035f32) } else { (0.050f32, 0.039f32) };
        let (y0, z0, x_base) = (1.590f32, -0.025f32, 0.075f32);
        let (i0, n0) = add_grid_patch(&mut g, 20, 20, &|iy, iz| {
            let u = iz as f32 / 20.0; // 0 = posterior helix, 1 = anterior tragus
            let v = iy as f32 / 20.0; // 0 = lobule bottom, 1 = helix top
            let (y, z) = (y0 + v * h, z0 + u * w);
            let x = if good {
                if v < 0.22 {
                    // Hanging fleshy lobule clearing cheek by 7 mm (not glued at `x_base`!).
                    x_base + 0.0075 * dmath::sin(u * PI).max(0.45)
                } else {
                    let helix = 0.0155 * dmath::exp(-0.5 * sq((u - 0.08) / 0.09));
                    let scapha = -0.0042 * dmath::exp(-0.5 * sq((u - 0.26) / 0.07));
                    let anti = 0.0145 * dmath::exp(-0.5 * sq((u - 0.48) / 0.09));
                    let concha = -0.0075 * dmath::exp(-0.5 * sq((u - 0.72) / 0.11));
                    let tragus = if (0.34..=0.52).contains(&v) { 0.0095 * dmath::exp(-0.5 * sq((u - 0.90) / 0.08)) } else { 0.0 };
                    let notch = if (0.24..=0.31).contains(&v) && u > 0.70 { -0.0055 } else { 0.0 };
                    x_base + (0.0085 + helix + scapha + anti + concha + tragus + notch).max(0.0005)
                }
            } else {
                // Glued flat bean ear: bottom pinned at `x_base`, tiny relief!
                x_base + if v < 0.25 { 0.0004 } else { 0.003 + 0.0005 * dmath::sin(u * PI) }
            };
            [x, y, z]
        });
        // Add cheek attachment seam strip along `v >= 0.18` (good: otobasion raised +11.3 mm) vs `v >= 0.0` (bad: glued!).
        let seam_start = g.indices.len() as u32;
        let v_attach = if good { 0.18 } else { 0.0 };
        for iy in 0..20usize {
            let v = iy as f32 / 20.0;
            if v < v_attach { continue; }
            let ear_v0 = iy as u32;
            let ear_v1 = (iy + 1) as u32;
            let c0 = g.positions.len() as u32;
            g.positions.push([x_base - 0.004, g.positions[ear_v0 as usize][1], z0 - 0.006]);
            g.positions.push([x_base - 0.004, g.positions[ear_v1 as usize][1], z0 - 0.006]);
            g.indices.extend_from_slice(&[ear_v0, c0, ear_v1, ear_v1, c0, c0 + 1]);
        }
        g.submeshes.push(SubmeshIR { name: "skin:head".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
        let mut a = AssetIR::new("g4_ear");
        a.geometry = g;
        a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
        a.provenance = Some(ProvenanceTableIR { entries: vec![
            ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.ear".into()), triangle_ranges: vec![(i0 / 3, (i0 + n0) / 3)], vertex_ranges: vec![], triangle_count: (n0 / 3) as usize, vertex_count: 0 },
            ProvenanceEntry { handle: HandleKind::DrivenBy("loop::face.cheek_buccal".into()), triangle_ranges: vec![(seam_start / 3, (a.geometry.indices.len() as u32) / 3)], vertex_ranges: vec![], triangle_count: ((a.geometry.indices.len() as u32 - seam_start) / 3) as usize, vertex_count: 0 },
        ] });
        a
    };
    let good = build(true);
    let rg = audit_ear_morphology(&good, &good.geometry.positions, &EarMorphologyConfig::default());
    assert!(rg.passed, "sculpted ear with free hanging lobule must pass G4: {:?}\n{}", rg.failures, rg.to_json());
    let bad = build(false);
    let rb = audit_ear_morphology(&bad, &bad.geometry.positions, &EarMorphologyConfig::default());
    assert!(!rb.passed && rb.failures.len() >= 7, "round glued bean ear must fail G4: {:?}", rb.failures);
}

#[test]
fn g5_hand_ext_passes_anatomical_grip_and_fails_boxy_prism_flat_knuckles_inverted_wrist() {
    let build = |good: bool, gripped: bool| -> (AssetIR, Vec<[f32; 3]>) {
        let mut g = GeometryIR::default();
        let (mut jts, mut wts) = (Vec::<[u16; 4]>::new(), Vec::<[f32; 4]>::new());
        let ext_rad = (if good { 18.0f32 } else { -9.0f32 }).to_radians();
        let (se, ce) = dmath::sin_cos(ext_rad);
        // Forearm goes along `+Y` (`y=-0.26 -> 0.0`); hand extends dorsally toward `+Z` when `gripped`.
        let fa_dir = if gripped { [0.0, ce, -se] } else { [0.0, 1.0, 0.0] };
        let fa_p = [-0.26 * fa_dir[0], -0.26 * fa_dir[1], -0.26 * fa_dir[2]];
        let mut sk_jts = vec![
            jt("forearm_l", None, fa_p),                           // 0
            jt("hand_l", Some(0), [-fa_p[0], -fa_p[1], -fa_p[2]]), // 1 at [0,0,0]
        ];
        // Thumb bones (2, 3, 4) + 4 fingers (5..=16).
        let th_p = [[-0.020, 0.025, -0.012], [-0.045, 0.055, -0.010], [-0.032, 0.082, -0.005]];
        sk_jts.push(jt("thumb_1_l", Some(1), th_p[0]));
        sk_jts.push(jt("thumb_2_l", Some(2), math3::sub(th_p[1], th_p[0])));
        sk_jts.push(jt("thumb_3_l", Some(3), math3::sub(th_p[2], th_p[1])));
        sk_jts[4].tail_hint = Some(if gripped {
            if good { [0.018, 0.118, 0.0105] } else { [0.018, 0.118, 0.025] }
        } else { [-0.028, 0.105, -0.004] });
        let f_names = ["index", "middle", "ring", "pinky"];
        let f_xs = if gripped { if good { [0.030f32, 0.010, -0.010, -0.030] } else { [0.039, 0.013, -0.013, -0.039] } }
            else if good { [0.031, 0.0102, -0.0102, -0.031] } else { [0.042, 0.014, -0.014, -0.042] };
        let mut f_chains = Vec::new();
        for (fi, name) in f_names.iter().enumerate() {
            let b1 = sk_jts.len() as u16;
            let p1 = [f_xs[fi], 0.095, 0.0];
            let curl_tot = if gripped { if good { 1.0 + 0.15 * fi as f32 } else { 1.0 - 0.15 * fi as f32 } } else { 0.0 };
            let (s1, c1) = dmath::sin_cos(0.45 * curl_tot);
            let (s2, c2) = dmath::sin_cos(1.05 * curl_tot);
            let (s3, c3) = dmath::sin_cos(1.55 * curl_tot);
            let p2 = [p1[0], p1[1] + 0.040 * c1, p1[2] - 0.040 * s1];
            let p3 = [p2[0], p2[1] + 0.028 * c2, p2[2] - 0.028 * s2];
            let tip = [p3[0], p3[1] + 0.020 * c3, p3[2] - 0.020 * s3];
            sk_jts.push(jt(&format!("{name}_1_l"), Some(1), p1));
            sk_jts.push(jt(&format!("{name}_2_l"), Some(b1), math3::sub(p2, p1)));
            sk_jts.push(jt(&format!("{name}_3_l"), Some(b1 + 1), math3::sub(p3, p2)));
            sk_jts[b1 as usize + 2].tail_hint = Some(tip);
            f_chains.push(([b1, b1 + 1, b1 + 2], [p1, p2, p3, tip]));
        }

        // Dorsal MCP knuckle sheet (`z > 0` dorsal!).
        add_grid_patch(&mut g, 40, 4, &|ix, iy| {
            let x = -0.042 + 0.084 * (ix as f32 / 40.0);
            let y = 0.088 + 0.014 * (iy as f32 / 4.0);
            let crest = f_xs.iter().map(|&fx| dmath::exp(-0.5 * sq((x - fx) / 0.0040))).fold(0.0f32, f32::max);
            let amp = if good { 0.0032 } else { 0.0005 };
            [x, y, 0.012 + amp * crest]
        });
        while jts.len() < g.positions.len() { jts.push([1, 0, 0, 0]); wts.push([1.0, 0.0, 0.0, 0.0]); }

        // Helper to emit a 4-sided boxy prism or 12-sided oval tube along a bone segment.
        let mut emit_seg = |p0: [f32; 3], p1: [f32; 3], rx: f32, rz: f32, sides: usize, bone: u16| {
            let ax = math3::normalize(math3::sub(p1, p0));
            let u = math3::perpendicular(ax);
            let v = math3::normalize(math3::cross(ax, u));
            let base = g.positions.len() as u32;
            for r in 0..=4usize {
                let c = math3::lerp(p0, p1, r as f32 / 4.0);
                for k in 0..sides {
                    let th = (k as f32 / sides as f32) * core::f32::consts::TAU + core::f32::consts::FRAC_PI_4;
                    let (st, ct) = dmath::sin_cos(th);
                    g.positions.push(math3::add(c, math3::add(math3::scale(u, rx * ct), math3::scale(v, rz * st))));
                    jts.push([bone, 0, 0, 0]); wts.push([1.0, 0.0, 0.0, 0.0]);
                }
            }
            for r in 0..4u32 { for k in 0..sides as u32 {
                let kn = (k + 1) % sides as u32;
                let (a, b, c, d) = (base + r * sides as u32 + k, base + r * sides as u32 + kn, base + (r + 1) * sides as u32 + k, base + (r + 1) * sides as u32 + kn);
                g.indices.extend_from_slice(&[a, b, d, a, d, c]);
            } }
        };
        let sides = if good { 12 } else { 4 };
        let f_rad = if gripped { 0.0094 } else { 0.0092 };
        for (ids, pts) in &f_chains {
            emit_seg(pts[0], pts[1], f_rad, f_rad, sides, ids[0]);
            emit_seg(pts[1], pts[2], f_rad * 0.92, f_rad * 0.92, sides, ids[1]);
        }
        // Thumb base (`good`: round 0.85 ratio vs `bad`: 0.48 pancake!) + thumb distal pad.
        emit_seg(th_p[0], th_p[1], 0.011, if good { 0.0095 } else { 0.0052 }, 12, 2);
        let th_tip = sk_jts[4].tail_hint.unwrap();
        // Place thumb distal lock point directly over dorsal index/middle middle-phalanx surface when good.
        let (im_mid, th_lock_p) = (
            math3::scale(math3::add(f_chains[0].1[1], f_chains[0].1[2]), 0.5),
            if good {
                let d_im = math3::normalize(math3::sub(f_chains[0].1[2], f_chains[0].1[1]));
                let out_n = math3::normalize(math3::cross([1.0, 0.0, 0.0], d_im));
                let sign = if out_n[2] >= 0.0 { 1.0 } else { -1.0 };
                math3::add(math3::scale(math3::add(f_chains[0].1[1], f_chains[0].1[2]), 0.5), math3::scale(out_n, sign * (f_rad * 0.92 + 0.0055)))
            } else { th_tip },
        );
        let _ = im_mid;
        if gripped {
            emit_seg(math3::sub(th_lock_p, [0.012, 0.0, 0.0]), th_lock_p, 0.0048, 0.0048, 12, 4);
            sk_jts[4].bind_translation = math3::sub(math3::sub(th_lock_p, [0.012, 0.0, 0.0]), th_p[1]);
            sk_jts[4].tail_hint = Some(th_lock_p);
        }
        g.submeshes.push(SubmeshIR { name: "body:hand".into(), material_index: 0, first_index: 0, index_count: g.indices.len() as u32, zone_bit: None });
        g.skin = Some(SkinWeightsIR::Four { joints: jts, weights: wts });
        let pos = g.positions.clone();
        let mut a = AssetIR::new("g5_hand");
        a.geometry = g; a.skeleton = Some(SkeletonIR { joints: sk_jts });
        a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
        (a, pos)
    };
    let (rg_a, rg_p) = build(true, false);
    let r_rest = audit_hand_craft_ext(&rg_a, &rg_p, &rg_p, &HandCraftExtConfig { is_gripped: false, ..Default::default() });
    assert!(r_rest.passed, "anatomical rest hand must pass G5-ext: {:?}\n{}", r_rest.failures, r_rest.to_json());

    let (gg_a, gg_p) = build(true, true);
    let r_grip = audit_hand_craft_ext(&gg_a, &gg_p, &gg_p, &HandCraftExtConfig { is_gripped: true, ..Default::default() });
    assert!(r_grip.passed, "anatomical gripped hand must pass G5-ext: {:?}\n{}", r_grip.failures, r_grip.to_json());

    let (bg_a, bg_p) = build(false, true);
    let r_bad = audit_hand_craft_ext(&bg_a, &bg_p, &bg_p, &HandCraftExtConfig { is_gripped: true, ..Default::default() });
    assert!(!r_bad.passed && r_bad.failures.len() >= 7, "boxy prism + flat knuckles + pancake thumb + inverted wrist must fail G5-ext: {:?}", r_bad.failures);
    assert!(r_bad.max_finger_circularity > 1.18 && r_bad.max_finger_h4_ratio > 0.06);
    assert!(r_bad.gripped_wrist_ext_deg < 0.0 && r_bad.thumb_base_depth_ratio < 0.72);
}

#[test]
fn g7_combined_hair_silhouette_breakup_distinguishes_bathing_cap_from_layered_locks() {
    let mut cap = AssetIR::new("bathing_cap");
    let (m0, mn) = add_eye_globe(&mut cap.geometry, [0.0, 1.70, 0.0], 0.095, 0.0);
    cap.geometry.submeshes.push(SubmeshIR { name: "hair_dome".into(), material_index: 0, first_index: m0, index_count: mn, zone_bit: None });
    cap.materials.push(MaterialSlotIR { name: "hair+__pilus_mass_crop".into(), ..Default::default() });
    let s_cap = compute_hair_silhouette_breakup(&cap, &cap.geometry.positions);
    assert!(s_cap < 0.025, "smooth bathing-cap dome must score low breakup: {s_cap}");

    // Add 18 multi-tier lofted locks projecting 10-16 mm beyond the recessed undercap.
    let mut layered = cap.clone();
    let c0 = layered.geometry.indices.len() as u32;
    for k in 0..18usize {
        let ang = (k as f32 / 18.0) * core::f32::consts::TAU;
        let (sa, ca) = dmath::sin_cos(ang);
        let dir = math3::normalize([ca * 0.85, 0.45 + 0.35 * dmath::sin(ang * 3.0), sa * 0.85]);
        let perp = math3::perpendicular(dir);
        let root = math3::add([0.0, 1.70, 0.0], math3::scale(dir, 0.092));
        let tip = math3::add([0.0, 1.70, 0.0], math3::scale(dir, 0.112));
        let b = layered.geometry.positions.len() as u32;
        layered.geometry.positions.extend_from_slice(&[math3::sub(root, math3::scale(perp, 0.005)), math3::add(root, math3::scale(perp, 0.005)), tip]);
        layered.geometry.indices.extend_from_slice(&[b, b + 1, b + 2]);
    }
    layered.materials.push(MaterialSlotIR { name: "hair+__pilus_cards_crop".into(), ..Default::default() });
    layered.geometry.submeshes.push(SubmeshIR { name: "crown_locks".into(), material_index: 1, first_index: c0, index_count: layered.geometry.indices.len() as u32 - c0, zone_bit: None });
    let s_lay = compute_hair_silhouette_breakup(&layered, &layered.geometry.positions);
    assert!(s_lay > s_cap * 4.0 && s_lay >= 0.018, "layered locks must break silhouette cleanly: cap={s_cap:.4} layered={s_lay:.4}");
}
