//! Pure-CPU deterministic Z-buffered software rasterizer (`Rgba8` canvas + PNG encoding).
//!
//! Uses `specula_core::dmath` and IEEE-754 basic arithmetic exclusively so rendered pixels and
//! encoded PNG bytes are bit-identical across every CPU and OS with zero GPU required.

use specula_core::deflate::Level;
use specula_core::dmath;
use specula_core::png;
use specula_model::math3;

use crate::font5x7::glyph_rows;

/// Standard RGBA8 colour tuple `[r, g, b, a]`.
pub type Rgba8 = [u8; 4];

/// Standard 2×2 turnaround camera definitions: `(label, azimuth_deg, elevation_deg)`.
pub const TURNAROUND_VIEWS: [(&str, f32, f32); 4] = [
    ("FRONT", 0.0, 0.0),
    ("SIDE", 90.0, 0.0),
    ("BACK", 180.0, 0.0),
    ("3/4", 35.0, 20.0),
];

/// Camera projection model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    Perspective { fov_y_deg: f32, near: f32, far: f32 },
    Ortho { half_height: f32, near: f32, far: f32 },
}

/// Deterministic right-handed camera (+Y up, looking from `eye` toward `target`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    pub projection: Projection,
}

/// Projected screen-space point with linear view depth (`z > 0` in front of camera).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenPoint {
    pub x: f32,
    pub y: f32,
    pub depth: f32,
}

impl Camera {
    /// Constructs a right-handed look-at camera using deterministic orthonormalization.
    pub fn look_at(eye: [f32; 3], target: [f32; 3], world_up: [f32; 3], projection: Projection) -> Self {
        let mut forward = math3::normalize(math3::sub(target, eye));
        if math3::dot(forward, forward) < 0.5 {
            forward = [0.0, 0.0, -1.0];
        }
        let mut right = math3::normalize(math3::cross(forward, world_up));
        if math3::dot(right, right) < 0.5 {
            right = math3::normalize(math3::cross(forward, [0.0, 0.0, -1.0]));
            if math3::dot(right, right) < 0.5 {
                right = [1.0, 0.0, 0.0];
            }
        }
        let up = math3::normalize(math3::cross(right, forward));
        Camera { eye, target, right, up, forward, projection }
    }

    /// Orbit perspective camera framing a bounding sphere of `radius` around `center`.
    /// `az_deg = 0` places the camera on `+Z` looking at the front (`-Z`), `90` on `+X`.
    pub fn from_orbit(
        center: [f32; 3],
        radius: f32,
        az_deg: f32,
        el_deg: f32,
        fov_y_deg: f32,
    ) -> Self {
        let r = radius.max(1e-3);
        let half_fov = (fov_y_deg * 0.5).to_radians();
        let sin_half = dmath::sin(half_fov).max(0.05);
        let dist = (r / sin_half) * 1.28;
        Self::from_orbit_distance(center, dist, az_deg, el_deg, fov_y_deg)
    }

    /// Orbit perspective camera at an explicit `distance` from `center`.
    pub fn from_orbit_distance(
        center: [f32; 3],
        distance: f32,
        az_deg: f32,
        el_deg: f32,
        fov_y_deg: f32,
    ) -> Self {
        let d = distance.max(0.05);
        let (s_az, c_az) = dmath::sin_cos(az_deg.to_radians());
        let (s_el, c_el) = dmath::sin_cos(el_deg.to_radians());
        let dir = [c_el * s_az, s_el, c_el * c_az];
        let eye = math3::add(center, math3::scale(dir, d));
        let world_up = if el_deg.abs() > 85.0 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
        let near = (d * 0.01).clamp(0.01, 0.25);
        let far = (d * 20.0).max(100.0);
        Self::look_at(eye, center, world_up, Projection::Perspective { fov_y_deg, near, far })
    }

    /// Orbit orthographic camera framing `half_height` metres vertically around `center`.
    pub fn from_orbit_ortho(
        center: [f32; 3],
        half_height: f32,
        distance: f32,
        az_deg: f32,
        el_deg: f32,
    ) -> Self {
        let d = distance.max(1.0);
        let (s_az, c_az) = dmath::sin_cos(az_deg.to_radians());
        let (s_el, c_el) = dmath::sin_cos(el_deg.to_radians());
        let dir = [c_el * s_az, s_el, c_el * c_az];
        let eye = math3::add(center, math3::scale(dir, d));
        let world_up = if el_deg.abs() > 85.0 { [0.0, 0.0, -1.0] } else { [0.0, 1.0, 0.0] };
        Self::look_at(
            eye,
            center,
            world_up,
            Projection::Ortho { half_height: half_height.max(1e-3), near: 0.01, far: d * 4.0 },
        )
    }

    /// Transforms world point `p` into camera space `(right, up, forward_depth)`.
    #[inline]
    pub fn to_view(&self, p: [f32; 3]) -> [f32; 3] {
        let d = math3::sub(p, self.eye);
        [math3::dot(d, self.right), math3::dot(d, self.up), math3::dot(d, self.forward)]
    }

    /// Projects a camera-space point `(vx, vy, vz)` (`vz > near`) to screen pixel coords.
    #[inline]
    pub fn project_view(&self, v: [f32; 3], width: u32, height: u32) -> Option<ScreenPoint> {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        let aspect = w / h;
        match self.projection {
            Projection::Perspective { fov_y_deg, near, far } => {
                if !v[2].is_finite() || v[2] < near || v[2] > far {
                    return None;
                }
                let f = 1.0 / dmath::tan((fov_y_deg * 0.5).to_radians()).max(1e-4);
                let ndc_x = (v[0] * f / aspect) / v[2];
                let ndc_y = (v[1] * f) / v[2];
                let sx = (ndc_x * 0.5 + 0.5) * w;
                let sy = (0.5 - ndc_y * 0.5) * h;
                Some(ScreenPoint { x: sx, y: sy, depth: v[2] })
            }
            Projection::Ortho { half_height, near, far } => {
                if !v[2].is_finite() || v[2] < near || v[2] > far {
                    return None;
                }
                let half_w = half_height * aspect;
                let ndc_x = v[0] / half_w.max(1e-6);
                let ndc_y = v[1] / half_height.max(1e-6);
                let sx = (ndc_x * 0.5 + 0.5) * w;
                let sy = (0.5 - ndc_y * 0.5) * h;
                Some(ScreenPoint { x: sx, y: sy, depth: v[2] })
            }
        }
    }

    /// Projects a world-space point directly to screen coordinates.
    #[inline]
    pub fn project(&self, p: [f32; 3], width: u32, height: u32) -> Option<ScreenPoint> {
        self.project_view(self.to_view(p), width, height)
    }

    /// Near clip distance in metres.
    #[inline]
    pub fn near(&self) -> f32 {
        match self.projection {
            Projection::Perspective { near, .. } | Projection::Ortho { near, .. } => near,
        }
    }
}

/// Hard upper bound per canvas dimension (prevents unchecked allocation / integer overflow).
pub const MAX_CANVAS_DIM: u32 = 4096;

/// Pure-CPU deterministic RGBA8 + f32 depth canvas.
#[derive(Clone, Debug)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub depth: Vec<f32>,
}

impl Canvas {
    pub fn new(width: u32, height: u32, bg: Rgba8) -> Self {
        let w = width.clamp(1, MAX_CANVAS_DIM);
        let h = height.clamp(1, MAX_CANVAS_DIM);
        let n = (w as usize)
            .checked_mul(h as usize)
            .expect("clamped canvas pixel count cannot overflow");
        let byte_len = n
            .checked_mul(4)
            .expect("clamped canvas RGBA byte count cannot overflow");
        let mut rgba = Vec::with_capacity(byte_len);
        for _ in 0..n {
            rgba.extend_from_slice(&bg);
        }
        Canvas { width: w, height: h, rgba, depth: vec![f32::INFINITY; n] }
    }

    #[inline]
    pub fn put_pixel(&mut self, x: i32, y: i32, c: Rgba8) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let off = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba[off..off + 4].copy_from_slice(&c);
    }

    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> Rgba8 {
        let off = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[off], self.rgba[off + 1], self.rgba[off + 2], self.rgba[off + 3]]
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, c: Rgba8) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let off = (y as usize * self.width as usize + x as usize) * 4;
        let a = u32::from(c[3]);
        if a == 255 {
            self.rgba[off..off + 4].copy_from_slice(&c);
            return;
        }
        if a == 0 {
            return;
        }
        let inv = 255 - a;
        for ch in 0..3 {
            let dst = u32::from(self.rgba[off + ch]);
            let src = u32::from(c[ch]);
            self.rgba[off + ch] = ((src * a + dst * inv + 127) / 255) as u8;
        }
        self.rgba[off + 3] = 255;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba8) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel(px, py, c);
            }
        }
    }

    pub fn draw_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba8) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x1 = x.saturating_add(w).saturating_sub(1);
        let y1 = y.saturating_add(h).saturating_sub(1);
        self.draw_line_2d(x, y, x1, y, c);
        self.draw_line_2d(x, y1, x1, y1, c);
        self.draw_line_2d(x, y, x, y1, c);
        self.draw_line_2d(x1, y, x1, y1, c);
    }

    /// Deterministic integer Bresenham 2D line.
    pub fn draw_line_2d(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: Rgba8) {
        let dx = (i64::from(x1) - i64::from(x0)).abs();
        let sx: i32 = if x0 < x1 { 1 } else { -1 };
        let dy = -(i64::from(y1) - i64::from(y0)).abs();
        let sy: i32 = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let max_steps = dx.saturating_sub(dy).saturating_add(2).min(8192) as usize;
        for _ in 0..max_steps {
            self.blend_pixel(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = err.saturating_mul(2);
            if e2 >= dy {
                err = err.saturating_add(dy);
                x0 = x0.saturating_add(sx);
            }
            if e2 <= dx {
                err = err.saturating_add(dx);
                y0 = y0.saturating_add(sy);
            }
        }
    }

    /// Draws a 3D line segment clipped to the camera near plane, optionally depth-tested.
    pub fn draw_line_3d(
        &mut self,
        cam: &Camera,
        a: [f32; 3],
        b: [f32; 3],
        c: Rgba8,
        depth_test: bool,
        depth_bias: f32,
    ) {
        let mut va = cam.to_view(a);
        let mut vb = cam.to_view(b);
        let near = cam.near() + 1e-4;
        if va[2] < near && vb[2] < near {
            return;
        }
        if va[2] < near {
            let t = ((near - va[2]) / (vb[2] - va[2])).clamp(0.0, 1.0);
            va = math3::lerp(va, vb, t);
            va[2] = near;
        } else if vb[2] < near {
            let t = ((near - vb[2]) / (va[2] - vb[2])).clamp(0.0, 1.0);
            vb = math3::lerp(vb, va, t);
            vb[2] = near;
        }
        let (Some(pa), Some(pb)) = (
            cam.project_view(va, self.width, self.height),
            cam.project_view(vb, self.width, self.height),
        ) else {
            return;
        };
        if !pa.x.is_finite() || !pa.y.is_finite() || !pb.x.is_finite() || !pb.y.is_finite() {
            return;
        }
        let dx = pb.x - pa.x;
        let dy = pb.y - pa.y;
        let steps = dmath::ceil(dx.abs().max(dy.abs())).min(4096.0) as i32;
        if steps <= 0 {
            let px = dmath::round(pa.x) as i32;
            let py = dmath::round(pa.y) as i32;
            self.plot_depth_pixel(px, py, pa.depth - depth_bias, c, depth_test);
            return;
        }
        let inv = 1.0 / steps as f32;
        for s in 0..=steps {
            let t = s as f32 * inv;
            let px = dmath::round(pa.x + dx * t) as i32;
            let py = dmath::round(pa.y + dy * t) as i32;
            let z = pa.depth + (pb.depth - pa.depth) * t - depth_bias;
            self.plot_depth_pixel(px, py, z, c, depth_test);
        }
    }

    #[inline]
    fn plot_depth_pixel(&mut self, x: i32, y: i32, z: f32, c: Rgba8, depth_test: bool) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = y as usize * self.width as usize + x as usize;
        if !depth_test || z <= self.depth[idx] {
            if depth_test && c[3] == 255 {
                self.depth[idx] = z;
            }
            self.blend_pixel(x, y, c);
        }
    }

    /// Rasterizes a flat-colored triangle with Z-buffering and optional ID buffer write.
    pub fn draw_triangle_flat(
        &mut self,
        cam: &Camera,
        tri: [[f32; 3]; 3],
        color: Rgba8,
        id_buf: Option<(&mut [u32], u32)>,
    ) {
        let mut clipped = [[0.0f32; 3]; 4];
        let count = clip_tri_near([cam.to_view(tri[0]), cam.to_view(tri[1]), cam.to_view(tri[2])], cam.near(), &mut clipped);
        if count < 3 {
            return;
        }
        let mut id_slot = id_buf;
        for k in 1..(count - 1) {
            let (Some(p0), Some(p1), Some(p2)) = (
                cam.project_view(clipped[0], self.width, self.height),
                cam.project_view(clipped[k], self.width, self.height),
                cam.project_view(clipped[k + 1], self.width, self.height),
            ) else {
                continue;
            };
            self.rasterize_screen_tri(p0, p1, p2, color, true, id_slot.as_deref_mut());
        }
    }

    /// Rasterizes an alpha-blended translucent triangle without writing to the Z-buffer (X-ray / sweep).
    pub fn draw_triangle_xray(&mut self, cam: &Camera, tri: [[f32; 3]; 3], color: Rgba8) {
        let mut clipped = [[0.0f32; 3]; 4];
        let count = clip_tri_near([cam.to_view(tri[0]), cam.to_view(tri[1]), cam.to_view(tri[2])], cam.near(), &mut clipped);
        if count < 3 {
            return;
        }
        for k in 1..(count - 1) {
            let (Some(p0), Some(p1), Some(p2)) = (
                cam.project_view(clipped[0], self.width, self.height),
                cam.project_view(clipped[k], self.width, self.height),
                cam.project_view(clipped[k + 1], self.width, self.height),
            ) else {
                continue;
            };
            self.rasterize_screen_tri(p0, p1, p2, color, false, None);
        }
    }

    /// Draws a clay/Lambert + hemisphere shaded triangle using its geometric normal.
    pub fn draw_triangle_lit(
        &mut self,
        cam: &Camera,
        tri: [[f32; 3]; 3],
        base: Rgba8,
        light_dir: [f32; 3],
    ) {
        let n = math3::normalize(math3::tri_normal(tri[0], tri[1], tri[2]));
        let l = math3::normalize(light_dir);
        let ndl = math3::dot(n, l).abs();
        let hemi = 0.28 + 0.14 * (n[1] * 0.5 + 0.5);
        let shade = (hemi + 0.62 * ndl).clamp(0.15, 1.0);
        let c = [
            dmath::round(f32::from(base[0]) * shade).clamp(0.0, 255.0) as u8,
            dmath::round(f32::from(base[1]) * shade).clamp(0.0, 255.0) as u8,
            dmath::round(f32::from(base[2]) * shade).clamp(0.0, 255.0) as u8,
            base[3],
        ];
        self.draw_triangle_flat(cam, tri, c, None);
    }

    /// Rasterizes a Z-buffered triangle with smooth barycentric per-vertex colours (FEM heatmap)
    /// modulated by Lambert + hemisphere shading so 3D form remains readable beneath the field.
    pub fn draw_triangle_heatmap_lit(
        &mut self,
        cam: &Camera,
        tri: [[f32; 3]; 3],
        v_colors: [Rgba8; 3],
        light_dir: [f32; 3],
    ) {
        let n = math3::normalize(math3::tri_normal(tri[0], tri[1], tri[2]));
        let l = math3::normalize(light_dir);
        let ndl = math3::dot(n, l).abs();
        let shade = (0.48 + 0.12 * (n[1] * 0.5 + 0.5) + 0.44 * ndl).clamp(0.35, 1.05);
        let v0 = cam.to_view(tri[0]);
        let v1 = cam.to_view(tri[1]);
        let v2 = cam.to_view(tri[2]);
        let near = cam.near();
        if v0[2] < near || v1[2] < near || v2[2] < near {
            // Near-plane clipped fallback: use centroid color safely.
            let avg = [
                ((u16::from(v_colors[0][0]) + u16::from(v_colors[1][0]) + u16::from(v_colors[2][0])) / 3) as u8,
                ((u16::from(v_colors[0][1]) + u16::from(v_colors[1][1]) + u16::from(v_colors[2][1])) / 3) as u8,
                ((u16::from(v_colors[0][2]) + u16::from(v_colors[1][2]) + u16::from(v_colors[2][2])) / 3) as u8,
                255,
            ];
            self.draw_triangle_lit(cam, tri, avg, light_dir);
            return;
        }
        let (Some(p0), Some(p1), Some(p2)) = (
            cam.project_view(v0, self.width, self.height),
            cam.project_view(v1, self.width, self.height),
            cam.project_view(v2, self.width, self.height),
        ) else {
            return;
        };
        let area = edge_fn(p0.x, p0.y, p1.x, p1.y, p2.x, p2.y);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        let (a, b, c, ca, cb, cc, inv_area) = if area > 0.0 {
            (p0, p1, p2, v_colors[0], v_colors[1], v_colors[2], 1.0 / area)
        } else {
            (p0, p2, p1, v_colors[0], v_colors[2], v_colors[1], -1.0 / area)
        };
        let min_x = dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32;
        let max_x = dmath::ceil(a.x.max(b.x).max(c.x)).min((self.width as i32 - 1) as f32) as i32;
        let min_y = dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32;
        let max_y = dmath::ceil(a.y.max(b.y).max(c.y)).min((self.height as i32 - 1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let row = py as usize * self.width as usize;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = edge_fn(b.x, b.y, c.x, c.y, fx, fy);
                let w1 = edge_fn(c.x, c.y, a.x, a.y, fx, fy);
                let w2 = edge_fn(a.x, a.y, b.x, b.y, fx, fy);
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let l0 = w0 * inv_area;
                    let l1 = w1 * inv_area;
                    let l2 = w2 * inv_area;
                    let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
                    let idx = row + px as usize;
                    if z < self.depth[idx] {
                        self.depth[idx] = z;
                        let r = (l0 * f32::from(ca[0]) + l1 * f32::from(cb[0]) + l2 * f32::from(cc[0])) * shade;
                        let g = (l0 * f32::from(ca[1]) + l1 * f32::from(cb[1]) + l2 * f32::from(cc[1])) * shade;
                        let bl = (l0 * f32::from(ca[2]) + l1 * f32::from(cb[2]) + l2 * f32::from(cc[2])) * shade;
                        self.put_pixel(
                            px,
                            py,
                            [
                                dmath::round(r).clamp(0.0, 255.0) as u8,
                                dmath::round(g).clamp(0.0, 255.0) as u8,
                                dmath::round(bl).clamp(0.0, 255.0) as u8,
                                255,
                            ],
                        );
                    }
                }
            }
        }
    }

    /// Draws a calibrated horizontal heatmap colorbar with min/max tick labels.
    pub fn draw_colorbar(&mut self, x: i32, y: i32, w: i32, h: i32, lo_label: &str, hi_label: &str) {
        if w <= 2 || h <= 1 {
            return;
        }
        self.fill_rect(x - 1, y - 1, w + 2, h + 2, [14, 17, 24, 230]);
        for dx in 0..w {
            let t = dx as f32 / (w - 1).max(1) as f32;
            let c = heatmap_bgr(t);
            for dy in 0..h {
                self.put_pixel(x + dx, y + dy, c);
            }
        }
        self.draw_text(x, y + h + 3, lo_label, [180, 192, 210, 255], 1);
        let hi_w = (hi_label.chars().count() as i32).saturating_mul(6);
        self.draw_text(x + w - hi_w, y + h + 3, hi_label, [245, 200, 95, 255], 1);
    }

    fn rasterize_screen_tri(
        &mut self,
        p0: ScreenPoint,
        p1: ScreenPoint,
        p2: ScreenPoint,
        color: Rgba8,
        write_depth: bool,
        mut id_buf: Option<(&mut [u32], u32)>,
    ) {
        let area = edge_fn(p0.x, p0.y, p1.x, p1.y, p2.x, p2.y);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        let (a, b, c, inv_area) = if area > 0.0 {
            (p0, p1, p2, 1.0 / area)
        } else {
            (p0, p2, p1, -1.0 / area)
        };
        let min_x = dmath::floor(a.x.min(b.x).min(c.x)).max(0.0) as i32;
        let max_x = dmath::ceil(a.x.max(b.x).max(c.x)).min((self.width as i32 - 1) as f32) as i32;
        let min_y = dmath::floor(a.y.min(b.y).min(c.y)).max(0.0) as i32;
        let max_y = dmath::ceil(a.y.max(b.y).max(c.y)).min((self.height as i32 - 1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let row = py as usize * self.width as usize;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = edge_fn(b.x, b.y, c.x, c.y, fx, fy);
                let w1 = edge_fn(c.x, c.y, a.x, a.y, fx, fy);
                let w2 = edge_fn(a.x, a.y, b.x, b.y, fx, fy);
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let l0 = w0 * inv_area;
                    let l1 = w1 * inv_area;
                    let l2 = w2 * inv_area;
                    let z = l0 * a.depth + l1 * b.depth + l2 * c.depth;
                    let idx = row + px as usize;
                    if write_depth {
                        if z < self.depth[idx] {
                            self.depth[idx] = z;
                            self.put_pixel(px, py, color);
                            if let Some((buf, id)) = id_buf.as_deref_mut() {
                                if idx < buf.len() {
                                    buf[idx] = id;
                                }
                            }
                        }
                    } else if z <= self.depth[idx] + 1e-3 {
                        self.blend_pixel(px, py, color);
                    }
                }
            }
        }
    }

    /// Draws an RGB 3D axis triad (X = red, Y = green, Z = blue) at `origin` with orthonormal `basis`.
    pub fn draw_axis_triad(
        &mut self,
        cam: &Camera,
        origin: [f32; 3],
        basis: [[f32; 3]; 3],
        len: f32,
    ) {
        let colors = [[235, 50, 50, 255], [50, 225, 70, 255], [60, 130, 250, 255]];
        for axis in 0..3 {
            let tip = math3::add(origin, math3::scale(basis[axis], len));
            self.draw_line_3d(cam, origin, tip, colors[axis], false, 0.0);
        }
    }

    /// Draws deterministic 5×7 bitmap text at top-left pixel `(x, y)`.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Rgba8, scale: u32) {
        let s = scale.clamp(1, 64) as i32;
        let glyph_h = 7i32.saturating_mul(s);
        if y >= self.height as i32 || y.saturating_add(glyph_h) <= 0 {
            return;
        }
        let step = 6i32.saturating_mul(s);
        let mut cx = x;
        for ch in text.chars() {
            if cx >= self.width as i32 {
                break;
            }
            if cx.saturating_add(step) > 0 {
                let rows = glyph_rows(ch);
                for (ry, &mask) in rows.iter().enumerate() {
                    let row_y = y.saturating_add((ry as i32).saturating_mul(s));
                    for rx in 0..5i32 {
                        if (mask & (1 << (4 - rx))) != 0 {
                            let col_x = cx.saturating_add(rx.saturating_mul(s));
                            for sy in 0..s {
                                for sx in 0..s {
                                    self.blend_pixel(
                                        col_x.saturating_add(sx),
                                        row_y.saturating_add(sy),
                                        color,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            cx = cx.saturating_add(step);
        }
    }

    /// Draws a compact high-contrast label badge with dark background and 5×7 text.
    pub fn draw_label_badge(&mut self, x: i32, y: i32, text: &str, fg: Rgba8, bg: Rgba8) {
        let chars = text.chars().count().min(1024) as i32;
        let w = chars.saturating_mul(6).max(1).saturating_add(4);
        let h = 11i32;
        if x >= self.width as i32
            || y >= self.height as i32
            || x.saturating_add(w) <= 0
            || y.saturating_add(h) <= 0
        {
            return;
        }
        self.fill_rect(x, y, w, h, bg);
        self.draw_text(x.saturating_add(2), y.saturating_add(2), text, fg, 1);
    }

    /// Copies `src` onto `self` at `(dst_x, dst_y)` (clamped to bounds).
    pub fn blit(&mut self, dst_x: u32, dst_y: u32, src: &Canvas) {
        for sy in 0..src.height {
            let Some(dy) = dst_y.checked_add(sy) else {
                break;
            };
            if dy >= self.height {
                break;
            }
            for sx in 0..src.width {
                let Some(dx) = dst_x.checked_add(sx) else {
                    break;
                };
                if dx >= self.width {
                    break;
                }
                let px = src.get_pixel(sx, sy);
                self.put_pixel(dx as i32, dy as i32, px);
            }
        }
    }

    /// Encodes the canvas into deterministic RGBA8 PNG bytes (single-threaded for zero jitter).
    pub fn to_png(&self) -> Vec<u8> {
        png::encode_rgba8_threads(self.width, self.height, &self.rgba, Level::Fastest, 1)
    }
}

/// Composes four same-sized tiles into a 2×2 sheet with a 1-pixel divider crosshair.
pub fn compose_2x2(tiles: [&Canvas; 4], divider: Rgba8) -> Canvas {
    let tw = tiles[0].width;
    let th = tiles[0].height;
    let mut out = Canvas::new(tw.saturating_mul(2), th.saturating_mul(2), [18, 20, 26, 255]);
    out.blit(0, 0, tiles[0]);
    out.blit(tw, 0, tiles[1]);
    out.blit(0, th, tiles[2]);
    out.blit(tw, th, tiles[3]);
    out.draw_line_2d(tw as i32, 0, tw as i32, (out.height as i32).saturating_sub(1), divider);
    out.draw_line_2d(0, th as i32, (out.width as i32).saturating_sub(1), th as i32, divider);
    out
}

/// Maps normalized `t` in `0.0..=1.0` to a perceptual blue -> cyan -> green -> yellow -> red ramp.
pub fn heatmap_bgr(t: f32) -> Rgba8 {
    let t = t.clamp(0.0, 1.0);
    let (r, g, b) = if t < 0.25 {
        let u = t * 4.0;
        (0.1, 0.25 + 0.75 * u, 0.95)
    } else if t < 0.5 {
        let u = (t - 0.25) * 4.0;
        (0.1, 0.95, 0.95 * (1.0 - u) + 0.15 * u)
    } else if t < 0.75 {
        let u = (t - 0.5) * 4.0;
        (0.1 + 0.9 * u, 0.95, 0.15)
    } else {
        let u = (t - 0.75) * 4.0;
        (1.0, 0.95 * (1.0 - u) + 0.12 * u, 0.12)
    };
    [
        dmath::round(r * 255.0) as u8,
        dmath::round(g * 255.0) as u8,
        dmath::round(b * 255.0) as u8,
        255,
    ]
}

/// High-contrast deterministic categorical palette for region-ID renders.
pub fn region_palette(index: usize) -> Rgba8 {
    const TABLE: [[u8; 3]; 16] = [
        [230, 85, 70],
        [65, 175, 235],
        [95, 210, 110],
        [240, 195, 65],
        [185, 110, 240],
        [245, 130, 60],
        [70, 215, 195],
        [240, 105, 185],
        [165, 215, 75],
        [115, 135, 245],
        [215, 160, 110],
        [110, 225, 165],
        [235, 95, 130],
        [95, 195, 215],
        [210, 210, 95],
        [190, 150, 235],
    ];
    let c = TABLE[index % TABLE.len()];
    [c[0], c[1], c[2], 255]
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}

/// Clips a view-space triangle against `z >= near`, writing 0, 3, or 4 vertices into `out`.
fn clip_tri_near(v: [[f32; 3]; 3], near: f32, out: &mut [[f32; 3]; 4]) -> usize {
    let mut n = 0usize;
    for i in 0..3 {
        let a = v[i];
        let b = v[(i + 1) % 3];
        let ia = a[2] >= near;
        let ib = b[2] >= near;
        if ia && n < 4 {
            out[n] = a;
            n += 1;
        }
        if ia != ib && n < 4 {
            let denom = b[2] - a[2];
            if denom.abs() > 1e-12 {
                let t = ((near - a[2]) / denom).clamp(0.0, 1.0);
                let mut v_clip = math3::lerp(a, b, t);
                v_clip[2] = near;
                out[n] = v_clip;
                n += 1;
            }
        }
    }
    n
}

trait DerefMutOption<'a> {
    fn as_deref_mut(&mut self) -> Option<(&mut [u32], u32)>;
}

impl<'a> DerefMutOption<'a> for Option<(&'a mut [u32], u32)> {
    fn as_deref_mut(&mut self) -> Option<(&mut [u32], u32)> {
        self.as_mut().map(|(buf, id)| (&mut **buf, *id))
    }
}
