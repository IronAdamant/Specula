//! Clay pictures of a figure (FORM_MEND 1, "Pictures"): orthographic, one colour, a key light
//! from the upper left front and a weak fill, smooth normals; drawn on the CPU (no GPU, no
//! engine), modelled on the rasteriser of `crates/specula-model/tests/homo_forma.rs`.

use std::collections::BTreeMap;

use super::littera;
use super::sectio::Figure;

type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V) -> V {
    let l = dot(a, a).sqrt();
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// A figure made ready to draw: smooth normals (every vertex at one place shares one normal,
/// so seams of a file's UVs leave no shading seam) and each triangle's own normal.
pub struct Clay {
    positions: Vec<V>,
    tris: Vec<[u32; 3]>,
    normals: Vec<V>,
    faces: Vec<V>,
}

impl Clay {
    /// The figure's vertices, metres.
    pub fn positions(&self) -> &[V] {
        &self.positions
    }
}

/// Smooth normals, area-weighted, over vertices welded by their exact place. A figure whose
/// triangles wind inward as a whole (negative volume) is turned outward first.
pub fn clay(fig: &Figure) -> Clay {
    let p = &fig.positions;
    let volume: f64 = fig.tris.iter().map(|t| dot(p[t[0] as usize], cross(p[t[1] as usize], p[t[2] as usize]))).sum();
    let tris: Vec<[u32; 3]> = if volume < 0.0 { fig.tris.iter().map(|t| [t[0], t[2], t[1]]).collect() } else { fig.tris.clone() };
    let mut weld: BTreeMap<[u64; 3], usize> = BTreeMap::new();
    let ids: Vec<usize> = p
        .iter()
        .map(|v| {
            let key = [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()];
            let n = weld.len();
            *weld.entry(key).or_insert(n)
        })
        .collect();
    let mut sums = vec![[0.0f64; 3]; weld.len()];
    let mut faces = Vec::with_capacity(tris.len());
    for t in &tris {
        let (a, b, c) = (p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]);
        let n = cross(sub(b, a), sub(c, a));
        for &i in t {
            let s = &mut sums[ids[i as usize]];
            *s = add(*s, n);
        }
        faces.push(unit(n));
    }
    let normals = ids.iter().map(|&i| unit(sums[i])).collect();
    Clay { positions: p.clone(), tris, normals, faces }
}

/// An orthographic view: the camera's axes, the point at the middle of the picture, pixels
/// per metre, the picture's size, and a slab to leave out.
#[derive(Clone, Debug)]
pub struct Camera {
    pub right: V,
    pub up: V,
    /// Where the camera looks (from the camera into the picture).
    pub forward: V,
    pub centre: V,
    pub px_per_m: f64,
    pub w: usize,
    pub h: usize,
    /// Triangles whose middle lies outside the body's own run at their height are left out
    /// (arms cut away for a close view of the trunk from the side).
    pub keep: Option<Band>,
    /// The floor (`y = 0`) drawn as a line behind the figure.
    pub floor: bool,
}

/// The body's own `x` extent at heights `y0 + i * step` (`None` where it has none), and a
/// margin: what a close view keeps.
#[derive(Clone, Debug)]
pub struct Band {
    pub y0: f64,
    pub step: f64,
    pub spans: Vec<Option<[f64; 2]>>,
    pub margin: f64,
}

impl Band {
    /// Whether a point `(x, y)` lies within the body's run at the nearest height (or where
    /// that height has no run).
    pub fn holds(&self, p: [f64; 2]) -> bool {
        let i = ((p[1] - self.y0) / self.step).round();
        if i < 0.0 || i >= self.spans.len() as f64 {
            return true;
        }
        self.spans[i as usize].is_none_or(|[a, b]| p[0] >= a - self.margin && p[0] <= b + self.margin)
    }
}

impl Camera {
    /// A camera that looks at `centre` from the direction `toward` (from the figure to the
    /// camera, level or not), with +Y up on the picture.
    pub fn looking(toward: V, centre: V, px_per_m: f64, w: usize, h: usize) -> Camera {
        let forward = unit(scale(toward, -1.0));
        let right = unit(cross(forward, [0.0, 1.0, 0.0]));
        let up = cross(right, forward);
        Camera { right, up, forward, centre, px_per_m, w, h, keep: None, floor: false }
    }

    fn screen(&self, p: V, ss: f64) -> [f64; 3] {
        let d = sub(p, self.centre);
        let k = self.px_per_m * ss;
        [self.w as f64 * ss * 0.5 + dot(d, self.right) * k, self.h as f64 * ss * 0.5 - dot(d, self.up) * k, dot(d, self.forward)]
    }
}

/// The clay's colour and the background's, 0 to 1.
const CLAY: V = [0.80, 0.72, 0.64];
const BACK: [u8; 3] = [54, 58, 66];
const FLOOR: [u8; 3] = [96, 100, 110];
/// Each pixel is the mean of `SS × SS` samples.
const SS: usize = 2;

/// The normal a fragment is shaded with: the smooth normals at its triangle's corners, mixed by
/// its weights and made unit; turned toward the eye where the triangle faces away (the inside,
/// seen through an opening).
fn shading_normal(c: &Clay, ti: usize, wts: [f64; 3], back: bool) -> V {
    let t = c.tris[ti];
    let n = unit(add(add(scale(c.normals[t[0] as usize], wts[0]), scale(c.normals[t[1] as usize], wts[1])), scale(c.normals[t[2] as usize], wts[2])));
    if back { scale(n, -1.0) } else { n }
}

/// Every triangle the camera sees, rasterised at `ss × ss` samples a pixel, nearest first: `hit`
/// is called with the sample's index, the triangle, its weights at the sample and whether the
/// triangle faces away, each time a sample is nearer than any before it. Returns the depth of
/// each sample (infinite where nothing is drawn).
fn raster(c: &Clay, cam: &Camera, ss: usize, mut hit: impl FnMut(usize, usize, [f64; 3], bool)) -> Vec<f64> {
    let (w, h) = (cam.w * ss, cam.h * ss);
    let mut depth = vec![f64::INFINITY; w * h];
    let screens: Vec<[f64; 3]> = c.positions.iter().map(|&p| cam.screen(p, ss as f64)).collect();
    for (ti, t) in c.tris.iter().enumerate() {
        let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if let Some(band) = &cam.keep {
            let (a, b, d) = (c.positions[i0], c.positions[i1], c.positions[i2]);
            if !band.holds([(a[0] + b[0] + d[0]) / 3.0, (a[1] + b[1] + d[1]) / 3.0]) {
                continue;
            }
        }
        let (s0, s1, s2) = (screens[i0], screens[i1], screens[i2]);
        let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
        if area.abs() < 1e-12 {
            continue;
        }
        let back = dot(c.faces[ti], cam.forward) > 0.0;
        let x0 = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
        let x1 = (s0[0].max(s1[0]).max(s2[0]).ceil().max(0.0) as usize).min(w.saturating_sub(1));
        let y0 = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
        let y1 = (s0[1].max(s1[1]).max(s2[1]).ceil().max(0.0) as usize).min(h.saturating_sub(1));
        if x0 > x1 || y0 > y1 {
            continue;
        }
        let inv = 1.0 / area;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
                let w0 = ((s1[0] - x) * (s2[1] - y) - (s1[1] - y) * (s2[0] - x)) * inv;
                let w1 = ((s2[0] - x) * (s0[1] - y) - (s2[1] - y) * (s0[0] - x)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                let idx = py * w + px;
                if z >= depth[idx] {
                    continue;
                }
                depth[idx] = z;
                hit(idx, ti, [w0, w1, w2], back);
            }
        }
    }
    depth
}

/// What the camera sees at the middle of each pixel, one sample a pixel: the nearest surface's
/// place (metres, the figure's own frame) and the normal the pictures shade it with ([`render`]);
/// `None` where nothing is drawn. Row-major, the picture's top row first.
pub struct Surface {
    pub at: Vec<Option<(V, V)>>,
}

/// The buffer of places and shading normals a camera sees (FORM_MEND 1, "The turning map").
pub fn surface(c: &Clay, cam: &Camera) -> Surface {
    let mut at: Vec<Option<(V, V)>> = vec![None; cam.w * cam.h];
    raster(c, cam, 1, |idx, ti, wts, back| {
        let t = c.tris[ti];
        let p = add(add(scale(c.positions[t[0] as usize], wts[0]), scale(c.positions[t[1] as usize], wts[1])), scale(c.positions[t[2] as usize], wts[2]));
        at[idx] = Some((p, shading_normal(c, ti, wts, back)));
    });
    Surface { at }
}

/// Draws the clay as the camera sees it: RGBA, `w × h`.
pub fn render(c: &Clay, cam: &Camera) -> Vec<u8> {
    let w = cam.w * SS;
    let mut col = vec![[0.0f64; 3]; w * cam.h * SS];
    // Lights, in the camera's frame: the key from the upper left and in front, a weak fill from
    // the right, and a little light from above everywhere.
    let toward_eye = scale(cam.forward, -1.0);
    let key = unit(add(add(scale(cam.right, -0.50), scale(cam.up, 0.62)), scale(toward_eye, 0.60)));
    let fill = unit(add(add(scale(cam.right, 0.75), scale(cam.up, -0.05)), scale(toward_eye, 0.65)));
    let depth = raster(c, cam, SS, |idx, ti, wts, back| {
        let n = shading_normal(c, ti, wts, back);
        // The inside of the figure, seen through an opening: darker, never coloured.
        let dim = if back { 0.45 } else { 1.0 };
        let lit = 0.17 + 0.72 * dot(n, key).max(0.0) + 0.17 * dot(n, fill).max(0.0) + 0.07 * (0.5 + 0.5 * n[1]);
        col[idx] = scale(CLAY, lit * dim);
    });
    let floor_row = cam.floor.then(|| cam.screen([cam.centre[0], 0.0, cam.centre[2]], SS as f64)[1]);
    let mut out = vec![0u8; cam.w * cam.h * 4];
    for y in 0..cam.h {
        for x in 0..cam.w {
            let mut acc = [0.0f64; 3];
            for sy in 0..SS {
                for sx in 0..SS {
                    let idx = (y * SS + sy) * w + x * SS + sx;
                    let rgb = if depth[idx].is_finite() {
                        col[idx]
                    } else if floor_row.is_some_and(|f| ((y * SS + sy) as f64 - f).abs() < SS as f64) {
                        FLOOR.map(|v| f64::from(v) / 255.0)
                    } else {
                        BACK.map(|v| f64::from(v) / 255.0)
                    };
                    acc = add(acc, rgb);
                }
            }
            let o = (y * cam.w + x) * 4;
            for k in 0..3 {
                out[o + k] = (acc[k] / (SS * SS) as f64).clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}

/// One picture of a sheet, with its caption.
pub struct Tile {
    pub rgba: Vec<u8>,
    pub w: usize,
    pub h: usize,
    pub caption: String,
}

/// A row of a sheet: a header across it, then its tiles side by side.
pub struct Row {
    pub header: String,
    pub tiles: Vec<Tile>,
}

const SHEET_BACK: [u8; 3] = [26, 28, 32];
const HEADER_INK: [u8; 3] = [236, 232, 220];
const CAPTION_INK: [u8; 3] = [196, 210, 226];
const GAP: usize = 8;
const TEXT_SCALE: usize = 2;

/// The rows laid out one under the other: RGBA, width, height.
pub fn sheet(rows: &[Row]) -> (Vec<u8>, usize, usize) {
    let width = rows
        .iter()
        .map(|r| r.tiles.iter().map(|t| t.w + GAP).sum::<usize>() + GAP)
        .max()
        .unwrap_or(GAP)
        .max(400);
    let lh = littera::line_height(TEXT_SCALE);
    let cols = |w: usize| (w.saturating_sub(GAP)) / (6 * TEXT_SCALE);
    let laid: Vec<(Vec<String>, Vec<Vec<String>>, usize)> = rows
        .iter()
        .map(|r| {
            let head = littera::wrap(&r.header, cols(width));
            let caps: Vec<Vec<String>> = r.tiles.iter().map(|t| littera::wrap(&t.caption, cols(t.w))).collect();
            let cap_lines = caps.iter().map(Vec::len).max().unwrap_or(0);
            let tile_h = r.tiles.iter().map(|t| t.h).max().unwrap_or(0);
            (head, caps, GAP + cap_lines * lh + tile_h)
        })
        .collect();
    let height: usize = laid.iter().map(|(head, _, body)| head.len() * lh + body + GAP).sum::<usize>() + GAP;
    let mut img = vec![0u8; width * height * 4];
    for px in img.as_chunks_mut::<4>().0 {
        *px = [SHEET_BACK[0], SHEET_BACK[1], SHEET_BACK[2], 255];
    }
    let mut y = GAP;
    for (r, (head, caps, _)) in rows.iter().zip(&laid) {
        for line in head {
            littera::draw(&mut img, width, height, GAP, y, line, TEXT_SCALE, HEADER_INK);
            y += lh;
        }
        y += GAP;
        let cap_lines = caps.iter().map(Vec::len).max().unwrap_or(0);
        let mut x = GAP;
        for (t, cap) in r.tiles.iter().zip(caps) {
            for (i, line) in cap.iter().enumerate() {
                littera::draw(&mut img, width, height, x, y + i * lh, line, TEXT_SCALE, CAPTION_INK);
            }
            let ty = y + cap_lines * lh;
            for row in 0..t.h {
                let dst = ((ty + row) * width + x) * 4;
                let src = row * t.w * 4;
                img[dst..dst + t.w * 4].copy_from_slice(&t.rgba[src..src + t.w * 4]);
            }
            x += t.w + GAP;
        }
        y += cap_lines * lh + r.tiles.iter().map(|t| t.h).max().unwrap_or(0) + GAP;
    }
    (img, width, height)
}


/// Writes RGBA as a PNG file.
pub fn write_png(path: &std::path::Path, rgba: &[u8], w: usize, h: usize) -> Result<(), String> {
    let bytes = specula_core::png::encode_rgba8(w as u32, h as u32, rgba, specula_core::deflate::Level::Fast);
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::super::sectio::tests::boxed;
    use super::*;

    #[test]
    fn a_box_from_the_front_fills_its_own_pixels_and_no_others() {
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.5, 0.0, -0.25], [0.5, 2.0, 0.25]);
        let c = clay(&fig);
        // 100 px a metre, 200 by 300 pixels, looking at the box's middle from the front.
        let cam = Camera::looking([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 100.0, 200, 300);
        let img = render(&c, &cam);
        let at = |x: usize, y: usize| [img[(y * 200 + x) * 4], img[(y * 200 + x) * 4 + 1], img[(y * 200 + x) * 4 + 2]];
        // The box spans x 50..150 and y 50..250; its front faces the camera and is lit.
        assert_ne!(at(100, 150), BACK);
        assert_eq!(at(20, 150), BACK);
        assert_eq!(at(100, 20), BACK);
        assert_eq!(at(100, 280), BACK);
        assert_ne!(at(51, 51), BACK);
        assert_ne!(at(148, 248), BACK);
        // From the front, the screen's right is the figure's left (+x).
        assert!((cam.right[0] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn the_key_light_comes_from_the_pictures_upper_left() {
        // A round column seen from the front: its side on the picture's left is lit by the key,
        // its side on the right only by the weak fill.
        let mut fig = Figure::default();
        super::super::sectio::tests::prism(&mut fig, 48, 0.5, 0.0, 0.0, 0.0, 2.0);
        let cam = Camera::looking([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 100.0, 200, 200);
        let img = render(&clay(&fig), &cam);
        let lum = |x: usize, y: usize| (0..3).map(|k| u32::from(img[(y * 200 + x) * 4 + k])).sum::<u32>();
        let (left, right) = (lum(100 - 35, 100), lum(100 + 35, 100));
        assert!(left > right + 60, "left {left}, right {right}");
        assert!((cam.right[0] - 1.0).abs() < 1e-12, "the picture's left is the figure's right (-x)");
    }

    #[test]
    fn a_band_keeps_what_lies_in_the_body_run_at_its_height() {
        let band = Band { y0: 0.0, step: 0.5, spans: vec![Some([-0.2, 0.2]), None, Some([-0.1, 0.3])], margin: 0.01 };
        assert!(band.holds([0.205, 0.1]) && band.holds([-0.205, 0.1]), "within the margin on both sides");
        assert!(!band.holds([0.25, 0.1]));
        assert!(!band.holds([-0.215, 0.2]));
        assert!(band.holds([5.0, 0.5]), "no run at that height: kept");
        assert!(band.holds([0.3, 1.1]) && !band.holds([-0.2, 1.1]));
        assert!(band.holds([9.0, -1.0]) && band.holds([9.0, 3.0]), "outside the band's heights: kept");
    }

    #[test]
    fn a_figure_wound_inward_is_turned_outward() {
        let mut fig = Figure::default();
        boxed(&mut fig, [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
        for t in &mut fig.tris {
            t.swap(1, 2);
        }
        let c = clay(&fig);
        // The top face's normal points up again (and the bottom's down), whatever the clay
        // was given.
        for (t, n) in c.tris.iter().zip(&c.faces) {
            let ys: Vec<f64> = t.iter().map(|&i| c.positions[i as usize][1]).collect();
            if ys.iter().all(|&y| y == 1.0) {
                assert!(n[1] > 0.99, "top {n:?}");
            }
            if ys.iter().all(|&y| y == 0.0) {
                assert!(n[1] < -0.99, "bottom {n:?}");
            }
        }
        // And a figure wound outward is left so.
        let mut out = Figure::default();
        boxed(&mut out, [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
        assert_eq!(clay(&out).tris, out.tris);
    }
}
