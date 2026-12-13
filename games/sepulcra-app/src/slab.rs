//! The slab: built once from the map under `/slab`, plus the geometry the rest of the game
//! needs from it (where a cell's surface is, which cell a ray hits).
//!
//! Faces are merged into rectangles of equal cells (greedy meshing), so the whole slab is about
//! two hundred instanced cubes that agents can still inspect by name: every piece carries the
//! cells it covers in its props.

use crate::ents;
use crate::looks::{self, hex, palette::*, Part};
use sepulcra::map::{CellKind, Face, Map};
use sepulcra::theme::BiomeTheme;
use sepulcra::CellId;
use specula::game::GameWorld;
use specula_core::math::Vec3;
use specula_core::rng::Rng;
use specula_core::Json;

/// Fragments rise this far (plus up to [`FRAGMENT_JITTER`]) above the lane floor at y = 0.
pub const FRAGMENT_HEIGHT: f32 = 0.45;
pub const FRAGMENT_JITTER: f32 = 0.2;
pub const GRAVEYARD_HEIGHT: f32 = 0.12;
/// Rock panels on a cliff stand out from the cliff plane by this much; lanes are recessed.
const PANEL: f32 = 0.3;
const LANE_PANEL: f32 = 0.1;
/// A ledge's shelf sticks out this far from the cliff.
const SHELF_OUT: f32 = 1.8;

/// The slab's shape in metres.
#[derive(Clone, Debug)]
pub struct SlabGeo {
    pub half_x: f32,
    pub half_z: f32,
    pub cell: f32,
    pub row: f32,
    pub depth: f32,
    /// Surface protrusion height per top- or bottom-face cell id (other cells: 0).
    /// On `Face::Top` it rises along `+Y`; on `Face::Bottom` it protrudes outward along `-Y`.
    pub surface: Vec<f32>,
}

impl SlabGeo {
    pub fn new(map: &Map) -> SlabGeo {
        let rows = map.faces().iter().filter(|g| g.face.is_cliff()).map(|g| g.rows).max().unwrap_or(6);
        let row = map.cliff_row_mm as f32 / 1000.0;
        let mut surface = vec![0.0; map.cells().len()];
        // Fragments: each connected piece of rock gets its own height and shade.
        let mut rng = Rng::named(0x5e9_c1a, "slab");
        for cells in fragment_pieces(map, Face::Top) {
            let h = FRAGMENT_HEIGHT + FRAGMENT_JITTER * rng.f32();
            for c in cells {
                surface[c.index()] = h;
            }
        }
        if map.has_bottom() {
            let mut brng = Rng::named(0x5e9_c1a, "slab_bottom");
            for cells in fragment_pieces(map, Face::Bottom) {
                let h = FRAGMENT_HEIGHT + FRAGMENT_JITTER * brng.f32();
                for c in cells {
                    surface[c.index()] = h;
                }
            }
        }
        for c in map.cells() {
            if c.kind == CellKind::Graveyard {
                surface[c.id.index()] = GRAVEYARD_HEIGHT;
            }
        }
        SlabGeo {
            half_x: map.half_x as f32 / 1000.0,
            half_z: map.half_z as f32 / 1000.0,
            cell: map.cell_mm as f32 / 1000.0,
            row,
            depth: f32::from(rows) * row,
            surface,
        }
    }

    /// Unit vector out of a face.
    pub fn outward(face: Face) -> Vec3 {
        match face {
            Face::Top => Vec3::Y,
            Face::North => Vec3::new(0.0, 0.0, -1.0),
            Face::South => Vec3::Z,
            Face::East => Vec3::X,
            Face::West => Vec3::new(-1.0, 0.0, 0.0),
            Face::Bottom => -Vec3::Y,
        }
    }

    /// Where things stand on a cell, and which way is "up" there: the top of a fragment, the lane
    /// floor, a ledge's shelf, or the face of a cliff.
    pub fn anchor(&self, map: &Map, id: CellId) -> (Vec3, Vec3) {
        let c = map.cell(id);
        let [x, y, z] = c.world_pos_f32();
        if c.face == Face::Top {
            return (Vec3::new(x, self.surface[id.index()], z), Vec3::Y);
        }
        if c.face == Face::Bottom {
            return (Vec3::new(x, -self.depth - self.surface[id.index()], z), -Vec3::Y);
        }
        let out = SlabGeo::outward(c.face);
        let p = Vec3::new(x, y, z);
        if c.kind == CellKind::Ledge {
            (p + out * (SHELF_OUT * 0.55) + Vec3::new(0.0, -0.3, 0.0), Vec3::Y)
        } else {
            (p + out * PANEL, out)
        }
    }

    /// The cell a ray (from the eye, unit direction) hits first: the top face, or one of the
    /// cliffs facing the ray.
    pub fn pick(&self, map: &Map, origin: Vec3, dir: Vec3) -> Option<CellId> {
        let mut best: Option<(f32, CellId)> = None;
        let mut consider = |t: f32, id: Option<CellId>| {
            if let Some(id) = id {
                if t > 0.0 && best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, id));
                }
            }
        };
        // Top face: only from above. Try the fragment height first (a raised fragment hides the
        // lane behind it), then the lane floor.
        let plane_cell = |face: Face, h: f32| -> Option<(f32, CellId)> {
            if dir.y.abs() < 1e-6 {
                return None;
            }
            let t = (h - origin.y) / dir.y;
            if t <= 0.0 {
                return None;
            }
            let p = origin + dir * t;
            let col = ((p.x + self.half_x) / self.cell).floor();
            let row = ((p.z + self.half_z) / self.cell).floor();
            if col < 0.0 || row < 0.0 {
                return None;
            }
            let id = map.at(face, col as u8, row as u8).filter(|_| col < 256.0 && row < 256.0)?;
            Some((t, id))
        };
        let high = FRAGMENT_HEIGHT + FRAGMENT_JITTER * 0.5;
        if origin.y > -0.01 && dir.y < -1e-6 {
            match plane_cell(Face::Top, high) {
                Some((t, id)) if map.cell(id).kind == CellKind::Fragment => consider(t, Some(id)),
                _ => {
                    if let Some((t, id)) = plane_cell(Face::Top, 0.0) {
                        if map.cell(id).kind != CellKind::Void {
                            consider(t, Some(id));
                        }
                    }
                }
            }
        }
        // Bottom face (6-face cubes): only when looking from underneath; raised bottom fragments
        // protrude outward along -Y before the recessed bottom lane floor at y = -depth.
        if map.has_bottom() && origin.y < -self.depth + 0.01 && dir.y > 1e-6 {
            match plane_cell(Face::Bottom, -self.depth - high) {
                Some((t, id)) if map.cell(id).kind == CellKind::Fragment => consider(t, Some(id)),
                _ => {
                    if let Some((t, id)) = plane_cell(Face::Bottom, -self.depth) {
                        if map.cell(id).kind != CellKind::Void {
                            consider(t, Some(id));
                        }
                    }
                }
            }
        }
        // Ledge shelves stick out of their cliff: hit their top from above.
        if dir.y < -1e-6 {
            for c in map.cells().iter().filter(|c| c.kind == CellKind::Ledge) {
                let (a, _) = self.anchor(map, c.id);
                let t = (a.y - origin.y) / dir.y;
                let p = origin + dir * t;
                let out = SlabGeo::outward(c.face);
                let [cx, _, cz] = c.world_pos_f32();
                let rel = p - Vec3::new(cx, a.y, cz);
                let o = rel.dot(out);
                let along = (rel - out * o).length();
                if (0.0..=SHELF_OUT).contains(&o) && along <= self.cell / 2.0 {
                    consider(t, Some(c.id));
                }
            }
        }
        // Cliffs: only from outside.
        for g in map.faces().iter().filter(|g| g.face.is_cliff()) {
            let out = SlabGeo::outward(g.face);
            let plane = match g.face {
                Face::North | Face::South => self.half_z,
                _ => self.half_x,
            } + PANEL;
            let o = origin.dot(out);
            let d = dir.dot(out);
            if o <= plane || d >= -1e-6 {
                continue;
            }
            let t = (plane - o) / d;
            let p = origin + dir * t;
            let along = match g.face {
                Face::North | Face::South => p.x + self.half_x,
                _ => p.z + self.half_z,
            };
            let (col, row) = ((along / self.cell).floor(), (-p.y / self.row).floor());
            if col < 0.0 || row < 0.0 || col >= f32::from(g.cols) || row >= f32::from(g.rows) {
                continue;
            }
            consider(t, map.at(g.face, col as u8, row as u8).filter(|&id| map.cell(id).kind != CellKind::Void));
        }
        best.map(|(_, id)| id)
    }
}

/// Connected pieces of fragment cells on `face` (`Top` or `Bottom`), in cell-id order.
fn fragment_pieces(map: &Map, face: Face) -> Vec<Vec<CellId>> {
    let Some(grid) = map.face(face) else { return Vec::new() };
    let (cols, rows) = (grid.cols, grid.rows);
    let mut seen = vec![false; map.cells().len()];
    let mut pieces = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let Some(start) = map.at(face, c, r) else { continue };
            if seen[start.index()] || map.cell(start).kind != CellKind::Fragment {
                continue;
            }
            let mut piece = Vec::new();
            let mut stack = vec![start];
            seen[start.index()] = true;
            while let Some(at) = stack.pop() {
                piece.push(at);
                let cell = map.cell(at);
                let (cc, rr) = (i32::from(cell.col), i32::from(cell.row));
                for (dc, dr) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nc, nr) = (cc + dc, rr + dr);
                    if nc < 0 || nr < 0 {
                        continue;
                    }
                    if let Some(n) = map.at(face, nc as u8, nr as u8) {
                        if !seen[n.index()] && map.cell(n).kind == CellKind::Fragment {
                            seen[n.index()] = true;
                            stack.push(n);
                        }
                    }
                }
            }
            piece.sort();
            pieces.push(piece);
        }
    }
    pieces
}

/// Rectangles `(col, row, width, height, key)` covering every cell with a key: greedy meshing,
/// widest run first, then grown downwards while the rows below match.
fn rectangles(cols: usize, rows: usize, key: impl Fn(usize, usize) -> Option<u32>) -> Vec<(usize, usize, usize, usize, u32)> {
    let mut used = vec![false; cols * rows];
    let mut out = Vec::new();
    for r in 0..rows {
        let mut c = 0;
        while c < cols {
            let Some(k) = key(c, r).filter(|_| !used[r * cols + c]) else {
                c += 1;
                continue;
            };
            let mut w = 1;
            while c + w < cols && !used[r * cols + c + w] && key(c + w, r) == Some(k) {
                w += 1;
            }
            let mut h = 1;
            'grow: while r + h < rows {
                for cc in c..c + w {
                    if used[(r + h) * cols + cc] || key(cc, r + h) != Some(k) {
                        break 'grow;
                    }
                }
                h += 1;
            }
            for rr in r..r + h {
                for cc in c..c + w {
                    used[rr * cols + cc] = true;
                }
            }
            out.push((c, r, w, h, k));
            c += w;
        }
    }
    out
}

fn shade(c: [f32; 3], k: f32) -> [f32; 3] {
    [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0)]
}

/// Marks a slab piece as ground: creatures' feet stand on its top (the anim graphs' feet IK) and
/// the dead fall onto it (a static box collider: ragdolls land on it).
fn ground(world: &mut GameWorld<'_>, agent: &str, id: u64) {
    if id != 0 {
        let change = specula::world::UpdateSpec {
            add_tags: vec![specula::anim::GROUND_TAG.into()],
            collider: Some(Some(specula::world::Collider::default())),
            ..Default::default()
        };
        ents::update(world, agent, id, change);
    }
}

/// Builds the slab under `/slab` (replacing an old one), styled by `theme`. Returns the group's id.
pub fn build(world: &mut GameWorld<'_>, agent: &str, map: &Map, fuel: &[CellId], theme: &BiomeTheme, geo: &SlabGeo) -> u64 {
    if let Some(old) = ents::top_level(world, "slab") {
        ents::delete(world, old);
    }
    let props = Json::obj([("map", Json::from(map.name.as_str())), ("cell_m", Json::from(geo.cell)), ("cliff_row_m", Json::from(geo.row))]);
    let slab = ents::group(world, agent, None, "slab", Vec3::ZERO, Vec3::ZERO, &["slab"], props);
    let Some(top) = map.face(Face::Top).copied() else { return slab };
    let (cols, rows) = (usize::from(top.cols), usize::from(top.rows));
    let kind_at = |c: usize, r: usize| map.at(Face::Top, c as u8, r as u8).map(|id| map.cell(id).kind);
    let x_of = |c: f32| -geo.half_x + c * geo.cell;
    let z_of = |r: f32| -geo.half_z + r * geo.cell;
    let mut rng = Rng::named(0x5e9_c1a, "slab_looks");
    let st = &theme.slab;

    // The body: rock under every cell that isn't broken away. Its top is the lane floor.
    let body = ents::group(world, agent, Some(slab), "body", Vec3::ZERO, Vec3::ZERO, &[], Json::Null);
    for (i, (c, r, w, h, _)) in rectangles(cols, rows, |c, r| (kind_at(c, r) != Some(CellKind::Void)).then_some(0)).into_iter().enumerate() {
        let pos = Vec3::new(x_of(c as f32 + w as f32 / 2.0), -geo.depth / 2.0, z_of(r as f32 + h as f32 / 2.0));
        let scale = Vec3::new(w as f32 * geo.cell, geo.depth, h as f32 * geo.cell);
        let p = Part::cube("", pos, scale, st.fissure).rough(0.95);
        let id = ents::part_named(world, agent, body, &format!("rock_{i:02}"), &p);
        ground(world, agent, id);
    }
    // Broken corners: chipped down one cliff row, at slightly different depths.
    for r in 0..rows {
        for c in 0..cols {
            if kind_at(c, r) == Some(CellKind::Void) {
                let top_y = -geo.row - 0.6 * rng.f32();
                let pos = Vec3::new(x_of(c as f32 + 0.5), (top_y - geo.depth) / 2.0, z_of(r as f32 + 0.5));
                let p = Part::cube("", pos, Vec3::new(geo.cell, top_y + geo.depth, geo.cell), st.cliff_a).rough(0.95);
                ents::part_named(world, agent, body, &format!("broken_{c}_{r}"), &p);
            }
        }
    }
    if !map.has_bottom() {
        // Map 1: a jagged underside fading into the mist: chunks of broken slab (the `slab_cliff`
        // recipe), each a different seed and depth, hanging below the body.
        let under = ents::group(world, agent, Some(slab), "underside", Vec3::ZERO, Vec3::ZERO, &[], Json::Null);
        let chunks = [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (0.0, 0.0)];
        for (i, (cx, cz)) in chunks.into_iter().enumerate() {
            let height = 9.0 + 6.0 * f64::from(rng.f32());
            let spread = if i == 4 { 0.0 } else { geo.half_x * 0.45 };
            let size = if i == 4 { 2.2 } else { 1.5 + 0.3 * rng.f32() };
            // The chunk's flat top is at `height` (times its scale): sink it so the top hides a
            // metre inside the body.
            let pos = Vec3::new(cx * spread, -geo.depth + 1.0 - height as f32 * size, cz * spread);
            let spec = ents::model_spec(under, &format!("chunk_{i}"), looks::underside_spec(1212 + i as u64 * 31, height), pos, Vec3::new(0.0, 90.0 * i as f32 + 20.0 * rng.f32(), 0.0), size, &[], Json::Null);
            ents::spawn(world, agent, spec);
        }
    } else {
        // 6-face cube: render `Face::Bottom` fragments, recessed lanes and bottom spawns facing
        // outward along -Y at y = -geo.depth.
        build_bottom_face(world, agent, map, theme, geo, slab);
    }

    // Fragments: raised rock, one shade per piece.
    let frags = ents::group(world, agent, Some(slab), "fragments", Vec3::ZERO, Vec3::ZERO, &["buildable"], Json::Null);
    let pieces = fragment_pieces(map, Face::Top);
    let mut piece_of = vec![u32::MAX; map.cells().len()];
    for (i, cells) in pieces.iter().enumerate() {
        for c in cells {
            piece_of[c.index()] = i as u32;
        }
    }
    let piece_shade: Vec<f32> = (0..pieces.len()).map(|_| 0.9 + 0.18 * rng.f32()).collect();
    let rects = rectangles(cols, rows, |c, r| {
        let id = map.at(Face::Top, c as u8, r as u8)?;
        (map.cell(id).kind == CellKind::Fragment).then_some(piece_of[id.index()])
    });
    let piece_at = |c: i32, r: i32| -> Option<u32> {
        if c < 0 || r < 0 {
            return None;
        }
        let id = map.at(Face::Top, c as u8, r as u8)?;
        (map.cell(id).kind == CellKind::Fragment).then_some(piece_of[id.index()])
    };
    for (c, r, w, h, piece) in rects {
        let id = map.at(Face::Top, c as u8, r as u8).expect("in the grid");
        let top_y = geo.surface[id.index()];
        let (ci, ri, wi, hi) = (c as i32, r as i32, w as i32, h as i32);
        // Inset a side (a seam) only where it meets something other than its own piece, so one
        // piece reads as one stone however it was split into rectangles.
        let other = |cells: Vec<(i32, i32)>| cells.into_iter().any(|(cc, rr)| piece_at(cc, rr) != Some(piece));
        let seam = 0.04;
        let west = if other((ri..ri + hi).map(|rr| (ci - 1, rr)).collect()) { seam } else { 0.0 };
        let east = if other((ri..ri + hi).map(|rr| (ci + wi, rr)).collect()) { seam } else { 0.0 };
        let north = if other((ci..ci + wi).map(|cc| (cc, ri - 1)).collect()) { seam } else { 0.0 };
        let south = if other((ci..ci + wi).map(|cc| (cc, ri + hi)).collect()) { seam } else { 0.0 };
        let (x0, x1) = (x_of(c as f32) + west, x_of((c + w) as f32) - east);
        let (z0, z1) = (z_of(r as f32) + north, z_of((r + h) as f32) - south);
        let pos = Vec3::new((x0 + x1) / 2.0, (top_y - 0.1) / 2.0, (z0 + z1) / 2.0);
        let scale = Vec3::new(x1 - x0, top_y + 0.1, z1 - z0);
        let p = Part::cube("", pos, scale, shade(st.top, piece_shade[piece as usize])).rough(0.9);
        let id = ents::part_named(world, agent, frags, &format!("piece{piece:02}_{c}_{r}"), &p);
        ground(world, agent, id);
    }

    // Lane-jump points: a pale chalk scar across the fragment between each pair (top & bottom).
    let marks = ents::group(world, agent, Some(slab), "jump_ledges", Vec3::ZERO, Vec3::ZERO, &["lane_jump"], Json::Null);
    for (a, b) in map.jump_pairs() {
        let face = map.cell(a).face;
        let (pa, pb) = (map.cell(a).world_pos_f32(), map.cell(b).world_pos_f32());
        let mid = map.cell(map.at(face, (map.cell(a).col + map.cell(b).col) / 2, (map.cell(a).row + map.cell(b).row) / 2).unwrap_or(a));
        let h = geo.surface[mid.id.index()].max(0.05) + 0.015;
        let along_x = (pa[0] - pb[0]).abs() > (pa[2] - pb[2]).abs();
        let len = ((pa[0] - pb[0]).abs() + (pa[2] - pb[2]).abs()).max(geo.cell);
        let scale = if along_x { Vec3::new(len, 0.03, 0.32) } else { Vec3::new(0.32, 0.03, len) };
        let (scar_y, end_y) = if face == Face::Bottom { (-geo.depth - h, -geo.depth - 0.02) } else { (h, 0.02) };
        let pos = Vec3::new((pa[0] + pb[0]) / 2.0, scar_y, (pa[2] + pb[2]) / 2.0);
        let name = format!("{}-{}", map.cell_name(a), map.cell_name(b));
        let g = ents::group(world, agent, Some(marks), &name, Vec3::ZERO, Vec3::ZERO, &[], Json::Null);
        ents::part(world, agent, g, &Part::cube("scar", pos, scale, st.chalk).rough(1.0));
        for (end, p) in [("end_a", pa), ("end_b", pb)] {
            let cross = if along_x { Vec3::new(0.25, 0.04, 1.4) } else { Vec3::new(1.4, 0.04, 0.25) };
            ents::part(world, agent, g, &Part::cube(end, Vec3::new(p[0], end_y, p[2]), cross, st.chalk).rough(1.0));
        }
    }

    // The graveyard: pale ground, tombstones (managed by the scene) and a low fence of posts.
    let gy = ents::group(world, agent, Some(slab), "graveyard", Vec3::ZERO, Vec3::ZERO, &["graveyard"], Json::Null);
    let (mut lo, mut hi) = (Vec3::new(f32::MAX, 0.0, f32::MAX), Vec3::new(f32::MIN, 0.0, f32::MIN));
    for &g in &map.graveyard {
        let [x, _, z] = map.cell(g).world_pos_f32();
        lo = lo.min(Vec3::new(x, 0.0, z));
        hi = hi.max(Vec3::new(x, 0.0, z));
    }
    if !map.graveyard.is_empty() {
        let half = geo.cell / 2.0;
        let (lo, hi) = (lo - Vec3::new(half, 0.0, half), hi + Vec3::new(half, 0.0, half));
        let centre = (lo + hi) * 0.5;
        let ground = Part::cube("ground", Vec3::new(centre.x, GRAVEYARD_HEIGHT / 2.0, centre.z), Vec3::new(hi.x - lo.x - 0.1, GRAVEYARD_HEIGHT, hi.z - lo.z - 0.1), shade(st.graveyard, 0.62)).rough(1.0);
        let id = ents::part(world, agent, gy, &ground);
        self::ground(world, agent, id);
        // A low wrought-iron fence (2 m a segment) round the graveyard, open where a lane comes
        // in: the dead walk through the gaps.
        let fence = ents::group(world, agent, Some(gy), "fence", Vec3::ZERO, Vec3::ZERO, &[], Json::Null);
        let mut n = 0;
        for &g in &map.graveyard {
            let c = map.cell(g);
            let [x, _, z] = c.world_pos_f32();
            let sides = [(0i32, -1i32, 0.0f32), (0, 1, 180.0), (-1, 0, 90.0), (1, 0, 270.0)];
            for (dc, dr, yaw) in sides {
                let (nc, nr) = (i32::from(c.col) + dc, i32::from(c.row) + dr);
                let Some(next) = (nc >= 0 && nr >= 0).then(|| map.at(Face::Top, nc as u8, nr as u8)).flatten() else { continue };
                let kind = map.cell(next).kind;
                if kind == CellKind::Graveyard || kind.walkable(false) {
                    continue;
                }
                let half = geo.cell / 2.0;
                let pos = Vec3::new(x + dc as f32 * half, GRAVEYARD_HEIGHT, z + dr as f32 * half);
                let spec = ents::model_spec(fence, &format!("segment_{n:02}"), looks::fence_spec_for(theme, n), pos, Vec3::new(0.0, yaw, 0.0), 1.0, &[], Json::Null);
                ents::spawn(world, agent, spec);
                n += 1;
            }
        }
    }

    // Real grass on biomes with grass; on grassless volcanic maps with flammable ash-bramble fuel
    // cells, lay visible dark-charred bramble patches so players can read what can catch fire.
    if st.has_grass {
        crate::grass::build(world, agent, map, fuel, geo, slab);
    } else if !fuel.is_empty() {
        let fg = ents::group(world, agent, Some(slab), "fuel", Vec3::ZERO, Vec3::ZERO, &["fuel"], Json::Null);
        for &cell in fuel {
            let (anchor, normal) = geo.anchor(map, cell);
            let p = Part::cube("", anchor + normal * 0.025, Vec3::new(geo.cell * 0.82, 0.05, geo.cell * 0.82), shade(st.root_normal, 0.72)).rough(1.0);
            ents::part_named(world, agent, fg, &map.cell_name(cell), &p);
        }
    }

    // Cliffs: strata bands of rock, recessed climbing lanes, ledges with shelves, dark mouths
    // at the base where climbers come from. The south face has no cells: plain strata.
    let cliffs = ents::group(world, agent, Some(slab), "cliffs", Vec3::ZERO, Vec3::ZERO, &[], Json::Null);
    let cliff_rows = (geo.depth / geo.row).round() as usize;
    for face in [Face::North, Face::East, Face::South, Face::West] {
        let grid = map.face(face).copied();
        let len = match face {
            Face::North | Face::South => cols,
            _ => rows,
        };
        let rim_void = |c: usize| {
            let (tc, tr) = match face {
                Face::North => (c, 0),
                Face::South => (c, rows - 1),
                Face::East => (cols - 1, c),
                _ => (0, c),
            };
            kind_at(tc, tr) == Some(CellKind::Void)
        };
        let gorge = |c: usize| face == Face::South && kind_at(c, rows - 1) == Some(CellKind::Gorge);
        let kind = |c: usize, r: usize| -> CellKind {
            match grid {
                Some(_) => map.at(face, c as u8, r as u8).map_or(CellKind::Rock, |id| map.cell(id).kind),
                None => CellKind::Rock,
            }
        };
        let fg = ents::group(world, agent, Some(cliffs), face.name(), Vec3::ZERO, Vec3::ZERO, &[], Json::Null);
        // key: 2 lane, 3 base, 4 gorge mouth, 10.. rock strata: row parity plus one of three
        // block variants (depth and shade), in runs of about four cells with joints offset row
        // to row, so the cliffs read as layered, fractured stone rather than painted stripes.
        let key = |c: usize, r: usize| -> Option<u32> {
            if r == 0 && rim_void(c) {
                return None;
            }
            if r == 0 && gorge(c) {
                return Some(4);
            }
            Some(match kind(c, r) {
                CellKind::Climb => 2,
                CellKind::Base => 3,
                CellKind::Void => return None,
                _ => {
                    let block = (c + (r * 5) % 4) / 4;
                    let v = ((block as u32).wrapping_mul(2_654_435_761) ^ (r as u32).wrapping_mul(40_503)) >> 13;
                    10 + (v % 3) * 2 + (r % 2) as u32
                }
            })
        };
        let out = SlabGeo::outward(face);
        let plane = match face {
            Face::North | Face::South => geo.half_z,
            _ => geo.half_x,
        };
        let place = |c0: f32, w: f32, r0: f32, h: f32, depth: f32| -> (Vec3, Vec3) {
            let along = -match face {
                Face::North | Face::South => geo.half_x,
                _ => geo.half_z,
            } + (c0 + w / 2.0) * geo.cell;
            let y = -(r0 + h / 2.0) * geo.row;
            let n = out * (plane + depth / 2.0);
            match face {
                Face::North | Face::South => (Vec3::new(along, y, n.z), Vec3::new(w * geo.cell, h * geo.row, depth)),
                _ => (Vec3::new(n.x, y, along), Vec3::new(depth, h * geo.row, w * geo.cell)),
            }
        };
        for (c, r, w, h, k) in rectangles(len, cliff_rows, key) {
            let (depth, color, glow) = match k {
                2 => (LANE_PANEL, shade(st.fissure, 1.15), 0.0),
                3 => (LANE_PANEL, hex(0x15181d), 0.0),
                4 => (PANEL + 0.02, hex(0x15181d), 0.0),
                _ => {
                    let (v, odd) = (((k - 10) / 2) as usize, (k - 10) % 2 == 1);
                    let base = if odd { st.cliff_b } else { st.cliff_a };
                    (PANEL + [0.0, 0.14, -0.1][v], shade(base, [1.0, 1.08, 0.92][v]), 0.0)
                }
            };
            let (pos, scale) = place(c as f32, w as f32, r as f32, h as f32, depth);
            let name = match k {
                2 => format!("lane_{c}_{r}"),
                3 => format!("base_{c}_{r}"),
                4 => format!("gorge_{c}"),
                _ => format!("strata_{c}_{r}"),
            };
            ents::part_named(world, agent, fg, &name, &Part::cube("", pos, scale, color).rough(0.95).glow(glow));
            if k == 3 || k == 4 {
                // Where the dead come from: a faint necromantic glow at the mouth.
                let (gr, gh) = if k == 3 { (r as f32 + 0.85, 0.12) } else { (0.0, 0.1) };
                let (gpos, gscale) = place(c as f32 + 0.15, w as f32 - 0.3, gr, gh, depth + 0.03);
                ents::part_named(world, agent, fg, &format!("{name}_glow"), &Part::cube("", gpos, gscale, GRAVE_DEEP).glow(1.2));
            }
        }
        // Ledges: a shelf to build on.
        if grid.is_some() {
            for c in 0..len {
                for r in 0..cliff_rows {
                    if kind(c, r) == CellKind::Ledge {
                        let (mut pos, _) = place(c as f32, 1.0, r as f32, 1.0, SHELF_OUT);
                        pos.y -= 0.45;
                        let scale = match face {
                            Face::North | Face::South => Vec3::new(geo.cell, 0.3, SHELF_OUT),
                            _ => Vec3::new(SHELF_OUT, 0.3, geo.cell),
                        };
                        let name = format!("ledge_{c}_{r}");
                        ents::part_named(world, agent, fg, &name, &Part::cube("", pos, scale, st.top).rough(0.9));
                    }
                }
            }
        }
    }

    if map.has_bottom() {
        build_edge_guides(world, agent, map, theme, geo, slab);
    }

    slab
}

/// Renders `Face::Bottom` of a 6-face cube: raised buildable fragments protruding outward along
/// `-Y`, recessed lanes, and bottom spawn mouths with necromantic glow strips.
fn build_bottom_face(world: &mut GameWorld<'_>, agent: &str, map: &Map, theme: &BiomeTheme, geo: &SlabGeo, slab: u64) {
    let Some(bottom) = map.face(Face::Bottom).copied() else { return };
    let (cols, rows) = (usize::from(bottom.cols), usize::from(bottom.rows));
    let x_of = |c: f32| -geo.half_x + c * geo.cell;
    let z_of = |r: f32| -geo.half_z + r * geo.cell;
    let mut rng = Rng::named(0x5e9_c1a, "slab_bottom_looks");
    let st = &theme.slab;
    let bg = ents::group(world, agent, Some(slab), "bottom", Vec3::ZERO, Vec3::ZERO, &["bottom"], Json::Null);

    // Raised bottom fragments extruded outward along -Y from y = -geo.depth.
    let frags = ents::group(world, agent, Some(bg), "fragments", Vec3::ZERO, Vec3::ZERO, &["buildable", "bottom"], Json::Null);
    let pieces = fragment_pieces(map, Face::Bottom);
    let mut piece_of = vec![u32::MAX; map.cells().len()];
    for (i, cells) in pieces.iter().enumerate() {
        for c in cells {
            piece_of[c.index()] = i as u32;
        }
    }
    let piece_shade: Vec<f32> = (0..pieces.len()).map(|_| 0.9 + 0.18 * rng.f32()).collect();
    let rects = rectangles(cols, rows, |c, r| {
        let id = map.at(Face::Bottom, c as u8, r as u8)?;
        (map.cell(id).kind == CellKind::Fragment).then_some(piece_of[id.index()])
    });
    let piece_at = |c: i32, r: i32| -> Option<u32> {
        if c < 0 || r < 0 {
            return None;
        }
        let id = map.at(Face::Bottom, c as u8, r as u8)?;
        (map.cell(id).kind == CellKind::Fragment).then_some(piece_of[id.index()])
    };
    for (c, r, w, h, piece) in rects {
        let id = map.at(Face::Bottom, c as u8, r as u8).expect("in the grid");
        let bot_h = geo.surface[id.index()];
        let (ci, ri, wi, hi) = (c as i32, r as i32, w as i32, h as i32);
        let other = |cells: Vec<(i32, i32)>| cells.into_iter().any(|(cc, rr)| piece_at(cc, rr) != Some(piece));
        let seam = 0.04;
        let west = if other((ri..ri + hi).map(|rr| (ci - 1, rr)).collect()) { seam } else { 0.0 };
        let east = if other((ri..ri + hi).map(|rr| (ci + wi, rr)).collect()) { seam } else { 0.0 };
        let north = if other((ci..ci + wi).map(|cc| (cc, ri - 1)).collect()) { seam } else { 0.0 };
        let south = if other((ci..ci + wi).map(|cc| (cc, ri + hi)).collect()) { seam } else { 0.0 };
        let (x0, x1) = (x_of(c as f32) + west, x_of((c + w) as f32) - east);
        let (z0, z1) = (z_of(r as f32) + north, z_of((r + h) as f32) - south);
        let pos = Vec3::new((x0 + x1) / 2.0, -geo.depth - (bot_h - 0.1) / 2.0, (z0 + z1) / 2.0);
        let scale = Vec3::new(x1 - x0, bot_h + 0.1, z1 - z0);
        let p = Part::cube("", pos, scale, shade(st.bottom, piece_shade[piece as usize])).rough(0.9);
        let ent = ents::part_named(world, agent, frags, &format!("piece{piece:02}_{c}_{r}"), &p);
        ground(world, agent, ent);
    }

    // Recessed bottom lanes and bottom spawns (with necromantic glow).
    let lanes = ents::group(world, agent, Some(bg), "lanes", Vec3::ZERO, Vec3::ZERO, &["bottom"], Json::Null);
    for (c, r, w, h, k) in rectangles(cols, rows, |c, r| {
        let id = map.at(Face::Bottom, c as u8, r as u8)?;
        match map.cell(id).kind {
            CellKind::Fissure | CellKind::Jump => Some(1),
            CellKind::Base | CellKind::Gorge => Some(2),
            _ => None,
        }
    }) {
        let pos = Vec3::new(x_of(c as f32 + w as f32 / 2.0), -geo.depth - 0.02, z_of(r as f32 + h as f32 / 2.0));
        let scale = Vec3::new(w as f32 * geo.cell - 0.06, 0.04, h as f32 * geo.cell - 0.06);
        let color = if k == 2 { hex(0x15181d) } else { shade(st.fissure, 1.18) };
        let name = if k == 2 { format!("spawn_{c}_{r}") } else { format!("lane_{c}_{r}") };
        ents::part_named(world, agent, lanes, &name, &Part::cube("", pos, scale, color).rough(0.95));
        if k == 2 {
            // Framed necromantic rift mouth (inset dark socket + glowing grave-green fissure slit)
            // matching the slim cliff mouth aesthetic rather than a flat full-cell green quad.
            let cw = (w as f32 * geo.cell - 0.35).max(0.5);
            let ch = (h as f32 * geo.cell - 0.35).max(0.5);
            let frame_col = shade(st.bottom, 0.72);
            let fpos = Vec3::new(pos.x, -geo.depth - 0.05, pos.z);
            ents::part_named(world, agent, lanes, &format!("{name}_rim"), &Part::cube("", fpos, Vec3::new(cw, 0.06, ch), frame_col).rough(0.95));
            let core_pos = Vec3::new(pos.x, -geo.depth - 0.065, pos.z);
            ents::part_named(world, agent, lanes, &format!("{name}_pit"), &Part::cube("", core_pos, Vec3::new(cw * 0.76, 0.06, ch * 0.76), hex(0x0c0f14)).rough(0.98));
            let slit_pos = Vec3::new(pos.x, -geo.depth - 0.085, pos.z);
            ents::part_named(world, agent, lanes, &format!("{name}_glow_a"), &Part::cube("", slit_pos, Vec3::new(cw * 0.68, 0.05, 0.24), GRAVE_DEEP).glow(1.35));
            ents::part_named(world, agent, lanes, &format!("{name}_glow_b"), &Part::cube("", slit_pos, Vec3::new(0.24, 0.05, ch * 0.56), GRAVE_DEEP).glow(1.15));
        }
    }

    // Subtle underside biome spires (hanging icicles on frozen slabs, basalt stalactites on volcanic slabs)
    // placed on outer perimeter fragments so the cube's underside carries natural silhouette dressing.
    let spires = ents::group(world, agent, Some(bg), "spires", Vec3::ZERO, Vec3::ZERO, &["bottom"], Json::Null);
    let frozen = theme.props_style == "frozen";
    let spire_col = if frozen { hex(0x9ad6e8) } else { shade(st.bottom, 0.85) };
    let tip_col = if frozen { hex(0xdceaff) } else { hex(0x9c4824) };
    let mut spire_rng = Rng::named(0x5e9_c1a, "bottom_spires");
    let mut spire_i = 0usize;
    for r in 0..rows {
        for c in 0..cols {
            let on_rim = c == 1 || c + 2 == cols || r == 1 || r + 2 == rows;
            if !on_rim || ((c + r * 3) % 5) != 0 {
                continue;
            }
            let Some(id) = map.at(Face::Bottom, c as u8, r as u8) else { continue };
            if map.cell(id).kind != CellKind::Fragment {
                continue;
            }
            let bot_h = geo.surface[id.index()];
            let cx = x_of(c as f32 + 0.5) + (spire_rng.f32() - 0.5) * 0.5;
            let cz = z_of(r as f32 + 0.5) + (spire_rng.f32() - 0.5) * 0.5;
            let len = 1.0 + spire_rng.f32() * 1.1;
            let base_y = -geo.depth - bot_h;
            let base_w = 0.48 + spire_rng.f32() * 0.24;
            ents::part_named(
                world,
                agent,
                spires,
                &format!("spire_{spire_i:02}_a"),
                &Part::cube("", Vec3::new(cx, base_y - len * 0.3, cz), Vec3::new(base_w, len * 0.6, base_w), spire_col).rot(0.0, spire_rng.f32() * 45.0, 0.0).rough(if frozen { 0.35 } else { 0.9 }),
            );
            let mut tip = Part::cube("", Vec3::new(cx, base_y - len * 0.78, cz), Vec3::new(base_w * 0.45, len * 0.5, base_w * 0.45), tip_col).rot(0.0, 45.0, 0.0).rough(if frozen { 0.25 } else { 0.8 });
            if !frozen && spire_i.is_multiple_of(3) {
                tip = tip.glow(0.65);
            }
            ents::part_named(world, agent, spires, &format!("spire_{spire_i:02}_b"), &tip);
            spire_i += 1;
            if spire_i >= 14 {
                break;
            }
        }
        if spire_i >= 14 {
            break;
        }
    }

    // Underside fill light so Face::Bottom fragments, inverted stones and climbers catch crisp
    // directional bounce lighting when the camera orbits beneath the 6-face cube (the top
    // directional sun/moon never reaches outward normal -Y).
    let fill_max = theme.fill.color[0].max(theme.fill.color[1]).max(theme.fill.color[2]).max(1e-3);
    let fill_norm = [theme.fill.color[0] / fill_max, theme.fill.color[1] / fill_max, theme.fill.color[2] / fill_max];
    let fill_col = [
        (theme.sky.light_color[0] * 0.45 + fill_norm[0] * 0.55).clamp(0.0, 1.0),
        (theme.sky.light_color[1] * 0.45 + fill_norm[1] * 0.55).clamp(0.0, 1.0),
        (theme.sky.light_color[2] * 0.45 + fill_norm[2] * 0.55).clamp(0.0, 1.0),
    ];
    let mut light_spec = specula::world::SpawnSpec::new(specula::world::Shape::Group);
    light_spec.name = Some("fill_light".to_owned());
    light_spec.parent = (bg != 0).then_some(specula::world::EntityKey::Id(bg));
    light_spec.position = Vec3::new(10.0, -geo.depth - 22.0, 12.0);
    light_spec.light = Some(specula::world::LightSpec {
        intensity: (theme.fill.intensity.max(0.25) * 1450.0).clamp(250.0, 1400.0),
        range: 85.0,
        color: Some(fill_col),
        offset: Vec3::ZERO,
    });
    light_spec.tags = ents::tags(&["bottom"]);
    ents::spawn(world, agent, light_spec);
}

/// Emits glowing cross-edge path markers and directional chevrons along cube rims where walkable
/// lanes cross `Top↔Cliff` and `Cliff↔Bottom` so players trace enemy routes across faces easily.
fn build_edge_guides(world: &mut GameWorld<'_>, agent: &str, map: &Map, theme: &BiomeTheme, geo: &SlabGeo, slab: u64) {
    let guides = ents::group(world, agent, Some(slab), "edge_guides", Vec3::ZERO, Vec3::ZERO, &["edge_guide"], Json::Null);
    let Some(top) = map.face(Face::Top).copied() else { return };
    let bottom = map.face(Face::Bottom).copied();
    let guide_color = [
        (theme.slab.chalk[0] * 0.35 + RUNE_GLOW[0] * 0.65).min(1.0),
        (theme.slab.chalk[1] * 0.35 + RUNE_GLOW[1] * 0.65).min(1.0),
        (theme.slab.chalk[2] * 0.35 + RUNE_GLOW[2] * 0.65).min(1.0),
    ];
    let mut idx = 0usize;
    for face in [Face::North, Face::East, Face::South, Face::West] {
        let Some(grid) = map.face(face).copied() else { continue };
        let out = SlabGeo::outward(face);
        let along_x = matches!(face, Face::North | Face::South);
        let plane = if along_x { geo.half_z } else { geo.half_x };
        // Helper: emits a rim glow bar + two angled chevron arms at a crossing.
        let mut emit_crossing = |tag: &str, rim: Vec3, y_sign: f32| {
            let bar_scale = if along_x { Vec3::new(geo.cell * 0.72, 0.08, 0.22) } else { Vec3::new(0.22, 0.08, geo.cell * 0.72) };
            let bar_pos = rim + out * (PANEL * 0.5) + Vec3::new(0.0, y_sign * 0.05, 0.0);
            ents::part_named(world, agent, guides, &format!("{tag}_bar_{idx:02}"), &Part::cube("", bar_pos, bar_scale, guide_color).glow(1.35));
            // Two chevron wings pointing inward on the horizontal face (top or bottom) and a
            // matching tick on the cliff rim so the crossing reads from either side.
            let inward = -out;
            let perp = Vec3::Y.cross(inward);
            let yaw_base = match face {
                Face::North => 0.0,
                Face::South => 180.0,
                Face::East => 270.0,
                Face::West => 90.0,
                _ => 0.0,
            };
            for (side, sgn) in [("l", -1.0f32), ("r", 1.0f32)] {
                let cpos = rim + inward * 0.55 + perp * (sgn * 0.26) + Vec3::new(0.0, y_sign * 0.05, 0.0);
                let wing = Part::cube("", cpos, Vec3::new(0.12, 0.06, 0.56), guide_color).rot(0.0, yaw_base + sgn * 35.0, 0.0).glow(1.5);
                ents::part_named(world, agent, guides, &format!("{tag}_chev_{side}_{idx:02}"), &wing);
            }
            // Vertical cliff chevron tick just beside the rim on the cliff lane.
            let vpos = rim + out * (LANE_PANEL + 0.05) + Vec3::new(0.0, -y_sign * 0.45, 0.0);
            let vscale = if along_x { Vec3::new(0.62, 0.1, 0.08) } else { Vec3::new(0.08, 0.1, 0.62) };
            ents::part_named(world, agent, guides, &format!("{tag}_cliff_{idx:02}"), &Part::cube("", vpos, vscale, guide_color).glow(1.35));
            idx += 1;
        };

        // Top <-> Cliff crossings (row 0).
        for c in 0..grid.cols {
            let Some(cid) = map.at(face, c, 0) else { continue };
            if !map.cell(cid).kind.walkable(true) {
                continue;
            }
            let (tc, tr) = match face {
                Face::North => (c, 0),
                Face::South => (c, top.rows - 1),
                Face::East => (top.cols - 1, c),
                Face::West => (0, c),
                _ => continue,
            };
            if map.at(Face::Top, tc, tr).is_some_and(|tid| map.cell(tid).kind.walkable(false)) {
                let [cx, _, cz] = map.cell(cid).world_pos_f32();
                let rim = if along_x { Vec3::new(cx, 0.0, out.z * plane) } else { Vec3::new(out.x * plane, 0.0, cz) };
                emit_crossing(&format!("top_{}", face.name()), rim, 1.0);
            }
        }
        // Cliff <-> Bottom crossings (bottom row).
        if let Some(bot) = bottom {
            let br = grid.rows - 1;
            for c in 0..grid.cols {
                let Some(cid) = map.at(face, c, br) else { continue };
                if !map.cell(cid).kind.walkable(true) {
                    continue;
                }
                let (bc, brow) = match face {
                    Face::North => (c, 0),
                    Face::South => (c, bot.rows - 1),
                    Face::East => (bot.cols - 1, c),
                    Face::West => (0, c),
                    _ => continue,
                };
                if map.at(Face::Bottom, bc, brow).is_some_and(|bid| map.cell(bid).kind.walkable(true)) {
                    let [cx, _, cz] = map.cell(cid).world_pos_f32();
                    let rim = if along_x { Vec3::new(cx, -geo.depth, out.z * plane) } else { Vec3::new(out.x * plane, -geo.depth, cz) };
                    emit_crossing(&format!("bot_{}", face.name()), rim, -1.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sepulcra::Content;

    #[test]
    #[allow(clippy::needless_range_loop)]
    fn rectangles_cover_each_cell_once() {
        let grid = ["aab", "aab", "cca"];
        let key = |c: usize, r: usize| Some(grid[r].as_bytes()[c] as u32);
        let rects = rectangles(3, 3, key);
        let mut covered = [[0; 3]; 3];
        for (c, r, w, h, k) in &rects {
            for rr in *r..r + h {
                for cc in *c..c + w {
                    covered[rr][cc] += 1;
                    assert_eq!(grid[rr].as_bytes()[cc] as u32, *k);
                }
            }
        }
        assert_eq!(covered, [[1; 3]; 3]);
        assert_eq!(rects.len(), 4, "{rects:?}");
    }

    #[test]
    fn rays_pick_the_cell_they_point_at() {
        let content = Content::builtin();
        let map = &content.map;
        let geo = SlabGeo::new(map);
        for name in ["top:12,9", "top:6,6", "top:9,19", "north:4,2", "east:6,2", "west:16,2", "east:12,0"] {
            let id = map.cell_ref(name).unwrap();
            let (anchor, normal) = geo.anchor(map, id);
            let eye = anchor + normal * 20.0 + Vec3::new(0.3, 9.0, 0.2);
            let dir = (anchor - eye).normalize();
            assert_eq!(geo.pick(map, eye, dir).map(|c| map.cell_name(c)), Some(name.to_owned()));
        }
        // From inside the slab, looking out, no cliff is hit.
        let id = geo.pick(map, Vec3::new(0.0, -5.0, 0.0), Vec3::X);
        assert_eq!(id, None);
    }
}
