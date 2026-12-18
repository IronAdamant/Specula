//! 2×2 Headless Turnaround Snapshotter (`render_turnaround_bundle`).
//!
//! Produces a deterministic 2×2 sheet (Front `az=0°, el=0°`, Side `az=90°, el=0°`,
//! Back `az=180°, el=0°`, 3/4 `az=35°, el=20°`) with optional RGB socket triads alongside
//! `audit_json`, `audit_md`, and `manifest_json` in a single pure-CPU call.

use std::collections::BTreeMap;

use specula_asset_ir::{
    AssetIR, AssetManifest, AuditEngine, AuditProfile, AuditReport,
};
use specula_core::Json;

use crate::geom::{asset_bounds, resolve_socket_world};
use crate::raster::{compose_2x2, Camera, Canvas, Rgba8, TURNAROUND_VIEWS};
use crate::SightPassOutput;

const BG: Rgba8 = [22, 24, 30, 255];
const CLAY: Rgba8 = [184, 190, 200, 255];
const GROUND_LINE: Rgba8 = [62, 68, 82, 255];
const DIVIDER: Rgba8 = [92, 100, 118, 255];
const LIGHT_DIR: [f32; 3] = [0.42, 0.78, 0.46];

/// Options controlling the 2×2 turnaround sheet render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnaroundOptions {
    /// Width and height of each quadrant tile in pixels (sheet is `2*tile_size × 2*tile_size`).
    pub tile_size: u32,
    /// Overlay RGB `X/Y/Z` orientation triads at every `SocketIR`.
    pub draw_sockets: bool,
}

impl Default for TurnaroundOptions {
    fn default() -> Self {
        TurnaroundOptions { tile_size: 256, draw_sockets: true }
    }
}

/// Complete headless snapshot bundle produced in one call.
#[derive(Clone, Debug)]
pub struct TurnaroundBundle {
    pub width: u32,
    pub height: u32,
    pub turnaround_rgba: Vec<u8>,
    pub turnaround_png: Vec<u8>,
    pub audit_report: AuditReport,
    pub audit_json: Json,
    pub audit_md: String,
    pub manifest: AssetManifest,
    pub manifest_json: Json,
}

/// Renders the 2×2 turnaround sheet, audit report (JSON + Markdown), and `specula.mod_manifest.v1`
/// JSON in one deterministic headless call using default options (`512×512`, socket triads on).
pub fn render_turnaround_bundle(asset: &AssetIR, profile: &AuditProfile) -> TurnaroundBundle {
    render_turnaround_bundle_with(asset, profile, &TurnaroundOptions::default())
}

/// Renders the 2×2 turnaround bundle with explicit [`TurnaroundOptions`].
pub fn render_turnaround_bundle_with(
    asset: &AssetIR,
    profile: &AuditProfile,
    opts: &TurnaroundOptions,
) -> TurnaroundBundle {
    let sheet = render_turnaround_canvas(asset, opts);
    let turnaround_png = sheet.to_png();
    let audit_report = AuditEngine::audit(asset, profile);
    let audit_json = audit_report.to_json();
    let audit_md = audit_report.to_markdown();
    let manifest =
        AssetManifest::from_ir_and_audit(asset, &audit_report, BTreeMap::new(), BTreeMap::new());
    let manifest_json = manifest.to_json();

    TurnaroundBundle {
        width: sheet.width,
        height: sheet.height,
        turnaround_rgba: sheet.rgba,
        turnaround_png,
        audit_report,
        audit_json,
        audit_md,
        manifest,
        manifest_json,
    }
}

/// Renders the 2×2 turnaround as a [`SightPassOutput`] (`size` is the total sheet dimension).
pub fn run_as_pass(asset: &AssetIR, size: u32, draw_sockets: bool) -> SightPassOutput {
    let tile_size = (size.clamp(128, 2048) / 2).max(64);
    let opts = TurnaroundOptions { tile_size, draw_sockets };
    let bundle = render_turnaround_bundle_with(asset, &AuditProfile::universal(), &opts);
    let metrics = Json::obj([
        ("pass", Json::from("turnaround")),
        ("asset_id", Json::from(asset.id.as_str())),
        ("views", Json::arr(["FRONT", "SIDE", "BACK", "3/4"].into_iter().map(Json::from))),
        ("socket_triads_drawn", Json::from(draw_sockets && !asset.sockets.is_empty())),
        ("audit", bundle.audit_json),
        ("manifest", bundle.manifest_json),
    ]);
    SightPassOutput {
        pass: "turnaround".to_owned(),
        width: bundle.width,
        height: bundle.height,
        rgba: bundle.turnaround_rgba,
        png_bytes: bundle.turnaround_png,
        metrics,
    }
}

/// Renders the 2×2 turnaround [`Canvas`] directly.
pub fn render_turnaround_canvas(asset: &AssetIR, opts: &TurnaroundOptions) -> Canvas {
    let tile_size = opts.tile_size.clamp(64, 1024);
    let (bmin, _, center, radius) = asset_bounds(asset);
    let pos = &asset.geometry.positions;
    let triad_len = (radius * 0.22).max(0.03);
    let grid_half = (radius * 1.15).max(0.25);

    let mut tiles = Vec::with_capacity(4);
    for &(label, az, el) in &TURNAROUND_VIEWS {
        let cam = Camera::from_orbit(center, radius, az, el, 42.0);
        let mut tile = Canvas::new(tile_size, tile_size, BG);

        // Subtle reference floor axes on y = bmin[1].
        tile.draw_line_3d(
            &cam,
            [center[0] - grid_half, bmin[1], center[2]],
            [center[0] + grid_half, bmin[1], center[2]],
            GROUND_LINE,
            true,
            0.0,
        );
        tile.draw_line_3d(
            &cam,
            [center[0], bmin[1], center[2] - grid_half],
            [center[0], bmin[1], center[2] + grid_half],
            GROUND_LINE,
            true,
            0.0,
        );

        for tri in asset.geometry.indices.as_chunks::<3>().0 {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a < pos.len() && b < pos.len() && c < pos.len() {
                tile.draw_triangle_lit(&cam, [pos[a], pos[b], pos[c]], CLAY, LIGHT_DIR);
            }
        }

        if opts.draw_sockets {
            for sock in &asset.sockets {
                let (origin, basis, _) = resolve_socket_world(asset, sock);
                tile.draw_axis_triad(&cam, origin, basis, triad_len);
            }
        }

        tile.draw_label_badge(6, 6, label, [240, 245, 255, 255], [10, 12, 18, 215]);
        tiles.push(tile);
    }

    compose_2x2([&tiles[0], &tiles[1], &tiles[2], &tiles[3]], DIVIDER)
}
