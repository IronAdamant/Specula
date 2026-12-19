//! `tabula crinis`: strands on a scalp (FORM_MEND_PILUS_VESTIGIUM P.11, S1-S9).
//!
//! ```text
//! tabula crinis --head FILE.obj --points FILE.csv [--roots FILE.csv]
//!               [--frame ref|ours] [--credit TEXT] --out DIR
//! ```
//!
//! Reads a scalp cage (`.obj`, quads split from their first corner) and strand polylines
//! (`strands_points.csv`, optional `strands_roots.csv`), uses the head lane's nearest-point
//! surface index (`caput::propinquus::Near`), applies P.11.3's counted-and-left-out filters
//! (off-mesh roots > 1 mm, 1-point strands, stray roots whose 6th nearest distinct root in the
//! group exceeds 20 mm), and computes all 9 strand measures S1-S9 deterministically.
//!
//! Reference groom attribution: Blender Studio *Einar* (*Charge* open movie character, Blender
//! Foundation / Blender Studio), licensed under CC BY 4.0
//! (<https://creativecommons.org/licenses/by/4.0/>); reference files are external to the
//! repository and only derived summary statistics are used.

mod measure;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};

use specula_core::dmath;

use super::caput::propinquus::Near;
use super::caput::textura::{add, cross, dist, dot, scale, sub, V3};
use crate::cli;
use crate::fictio::obj::{self, Obj};

pub(super) fn vlen(v: V3) -> f64 {
    dot(v, v).sqrt()
}

pub(super) fn vnorm(v: V3) -> Option<V3> {
    let l = vlen(v);
    (l > 1e-15).then(|| scale(v, 1.0 / l))
}

pub use measure::{analyze, Report};

/// Maximum root distance from the scalp cage before a strand is counted and left out (P.11.3).
pub const MAX_ROOT_DIST_M: f64 = 0.001;
/// Distance threshold for a root's 6th nearest distinct root in its group to count as stray (P.11.3).
pub const STRAY_ROOT_DIST_M: f64 = 0.020;
/// Roots within 0.01 mm of each other count as one distinct root position (P.11.3, S1/S8).
pub const DISTINCT_ROOT_EPS_M: f64 = 1e-5;
/// Roots within 2 mm of the midplane are read by the left-side rule and reported apart (P.11.3, S3).
pub const MIDLINE_EPS_M: f64 = 0.002;
/// Minimum tangent projection of "down" (`sin 20 deg ≈ 0.342`); below this the root is marked
/// `"level"` and `g` comes from `forward` (P.11.3).
pub const LEVEL_SIN_MIN: f64 = 0.34;
/// Upper cap on the root chord arc length: `min(2 mm, L / 5)` (P.11.3, S2).
pub const ROOT_CHORD_MAX_M: f64 = 0.002;
/// Maximum input CSV size (128 MiB; Einar's 695k-point CSV is ~55 MB).
const MAX_CSV_BYTES: u64 = 128 << 20;

const HELP: &str = "\
tabula crinis: strands on a scalp (FORM_MEND_PILUS_VESTIGIUM P.11, S1-S9)

  tabula crinis --head FILE.obj --points FILE.csv [--roots FILE.csv] [--frame ref|ours] [--credit TEXT] --out DIR

  --head     head/scalp cage (.obj, metres; quads split from their first corner)
  --points   strands_points.csv (strand,group,point,x,y,z,radius; metres)
  --roots    optional strands_roots.csv (validates group names and non-empty groups)
  --frame    coordinate frame: ref (+Z up, -Y forward, +X left; default) or ours (+Y up, +Z forward, +X left)
  --credit   CC BY / licence attribution line(s) printed in the report header (P.11.8)
  --out      output directory for crinis-strands.tsv, crinis-cells.tsv, crinis-groups.tsv, crinis-summary.txt
";

/// Structured error from `tabula crinis` readers or validators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrinisError {
    pub code: &'static str,
    pub message: String,
}

impl CrinisError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl fmt::Display for CrinisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

/// Orthonormal head frame defining up, forward, and left (+X).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub up: V3,
    pub forward: V3,
    pub left: V3,
}

impl Frame {
    /// Reference strand delivery frame (P.11.1: +Z up, -Y forward, +X left).
    pub const REFERENCE: Frame = Frame {
        up: [0.0, 0.0, 1.0],
        forward: [0.0, -1.0, 0.0],
        left: [1.0, 0.0, 0.0],
    };
    /// Specula engine frame (P.11.4: +Y up, +Z forward, +X left).
    pub const OURS: Frame = Frame {
        up: [0.0, 1.0, 0.0],
        forward: [0.0, 0.0, 1.0],
        left: [1.0, 0.0, 0.0],
    };
}

/// One hair strand polyline read from `strands_points.csv`.
#[derive(Clone, Debug, PartialEq)]
pub struct Strand {
    pub id: usize,
    pub group: String,
    pub points: Vec<V3>,
    pub radii: Vec<f64>,
}

/// One cage face (triangle or quad) on the scalp mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CageFace {
    pub v: [u32; 4],
    pub corners: u8,
}

/// Scalp surface with `caput::propinquus::Near`, face areas (cm^2), and facet sag (mm).
pub struct ScalpMesh {
    pub tri_to_face: Vec<usize>,
    pub tri_normals: Vec<V3>,
    pub face_area_cm2: Vec<f64>,
    pub face_sag_mm: Vec<f64>,
    pub near: Near,
    pub reach: f64,
}

impl ScalpMesh {
    /// Builds a scalp mesh from an OBJ (quads split from their first corner, P.11.3).
    pub fn from_obj(obj: &Obj) -> Result<Self, CrinisError> {
        let faces: Vec<CageFace> = obj
            .faces
            .iter()
            .map(|f| CageFace { v: f.v, corners: f.corners })
            .collect();
        Self::new(obj.positions.clone(), faces)
    }

    /// Builds a scalp mesh from positions and triangle/quad faces.
    pub fn new(positions: Vec<V3>, faces: Vec<CageFace>) -> Result<Self, CrinisError> {
        if positions.is_empty() || faces.is_empty() {
            return Err(CrinisError::new("empty_mesh", "scalp mesh has no vertices or faces"));
        }
        let mut tris = Vec::with_capacity(faces.len() * 2);
        let mut tri_to_face = Vec::with_capacity(faces.len() * 2);
        let mut tri_normals = Vec::with_capacity(faces.len() * 2);
        let mut face_area_cm2 = Vec::with_capacity(faces.len());
        let mut face_normals = Vec::with_capacity(faces.len());
        let mut face_diag = Vec::with_capacity(faces.len());
        let mut edge_faces: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();

        let n_pos = positions.len();
        for (fi, f) in faces.iter().enumerate() {
            let k = usize::from(f.corners);
            if k != 3 && k != 4 {
                return Err(CrinisError::new("bad_face", format!("face {fi} has {k} corners (expected 3 or 4)")));
            }
            for &vi in &f.v[..k] {
                if vi as usize >= n_pos {
                    return Err(CrinisError::new("index_out_of_range", format!("face {fi} vertex {vi} >= {n_pos}")));
                }
            }
            let p = |idx: usize| positions[f.v[idx] as usize];
            let (a, b, c) = (p(0), p(1), p(2));
            let n0 = cross(sub(b, a), sub(c, a));
            let area0 = 0.5 * vlen(n0);
            let u0 = vnorm(n0).unwrap_or([0.0, 0.0, 1.0]);
            tris.push([f.v[0], f.v[1], f.v[2]]);
            tri_to_face.push(fi);
            tri_normals.push(u0);

            let (total_area, n_sum, diag) = if k == 4 {
                let d = p(3);
                let n1 = cross(sub(c, a), sub(d, a));
                let area1 = 0.5 * vlen(n1);
                let u1 = vnorm(n1).unwrap_or(u0);
                tris.push([f.v[0], f.v[2], f.v[3]]);
                tri_to_face.push(fi);
                tri_normals.push(u1);
                (area0 + area1, add(n0, n1), dist(a, c).max(dist(b, d)))
            } else {
                (area0, n0, dist(a, b).max(dist(b, c)).max(dist(c, a)))
            };
            face_area_cm2.push(total_area * 1e4);
            face_normals.push(vnorm(n_sum).unwrap_or(u0));
            face_diag.push(diag);

            for e in 0..k {
                let u = f.v[e];
                let v = f.v[(e + 1) % k];
                let key = if u < v { (u, v) } else { (v, u) };
                edge_faces.entry(key).or_default().push(fi);
            }
        }

        // P.11.3 S5 sag: longer diagonal * greatest angle between face normal and neighbour / 8.
        let mut face_sag_mm = vec![0.0; faces.len()];
        for (fi, f) in faces.iter().enumerate() {
            let k = usize::from(f.corners);
            let nf = face_normals[fi];
            let mut max_ang = 0.0f64;
            for e in 0..k {
                let u = f.v[e];
                let v = f.v[(e + 1) % k];
                let key = if u < v { (u, v) } else { (v, u) };
                if let Some(nbrs) = edge_faces.get(&key) {
                    for &gj in nbrs {
                        if gj != fi {
                            let c = dot(nf, face_normals[gj]).clamp(-1.0, 1.0);
                            max_ang = max_ang.max(dmath::acos_f64(c));
                        }
                    }
                }
            }
            face_sag_mm[fi] = (face_diag[fi] * max_ang / 8.0) * 1e3;
        }

        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in &positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let span = dist(lo, hi).max(0.01);
        let cell = (span / 24.0).clamp(0.004, 0.025);
        let near = Near::new(&positions, &tris, cell);
        let reach = (span * 2.0).max(1.0);

        Ok(Self { tri_to_face, tri_normals, face_area_cm2, face_sag_mm, near, reach })
    }
}

/// Parses `strands_points.csv` (header + rows `strand,group,point,x,y,z,radius`).
/// Refuses non-finite numbers, out-of-order point indices within a strand, or empty input.
pub fn parse_points_csv(text: &str) -> Result<Vec<Strand>, CrinisError> {
    let mut lines = text.lines().enumerate();
    let Some((_, header)) = lines.next() else {
        return Err(CrinisError::new("empty_csv", "strands_points.csv is empty"));
    };
    let cols: Vec<&str> = header.split(',').map(|s| s.trim().trim_start_matches('\u{feff}')).collect();
    if cols.len() < 7 {
        return Err(CrinisError::new("bad_header", format!("strands_points.csv header needs 7 columns, got {}", cols.len())));
    }
    let mut strands: BTreeMap<(String, usize), (Vec<V3>, Vec<f64>)> = BTreeMap::new();
    for (idx, raw) in lines {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(',').map(str::trim).collect();
        if parts.len() < 7 {
            return Err(CrinisError::new("bad_row", format!("line {line_no}: expected 7 columns, got {}", parts.len())));
        }
        let strand_id: usize = parts[0]
            .parse()
            .map_err(|_| CrinisError::new("bad_strand_id", format!("line {line_no}: invalid strand id {:?}", parts[0])))?;
        let group = parts[1].to_owned();
        if group.is_empty() {
            return Err(CrinisError::new("empty_group", format!("line {line_no}: empty group name")));
        }
        let pt_idx: usize = parts[2]
            .parse()
            .map_err(|_| CrinisError::new("bad_point_index", format!("line {line_no}: invalid point index {:?}", parts[2])))?;
        let parse_f = |s: &str, name: &str| -> Result<f64, CrinisError> {
            let v: f64 = s.parse().map_err(|_| CrinisError::new("bad_number", format!("line {line_no}: invalid {name} {s:?}")))?;
            if !v.is_finite() {
                return Err(CrinisError::new("non_finite", format!("line {line_no}: non-finite {name}")));
            }
            Ok(v)
        };
        let x = parse_f(parts[3], "x")?;
        let y = parse_f(parts[4], "y")?;
        let z = parse_f(parts[5], "z")?;
        let r = parse_f(parts[6], "radius")?;
        if r < 0.0 {
            return Err(CrinisError::new("negative_radius", format!("line {line_no}: negative radius {r}")));
        }

        let entry = strands.entry((group.clone(), strand_id)).or_default();
        if pt_idx != entry.0.len() {
            return Err(CrinisError::new(
                "point_out_of_order",
                format!("line {line_no}: strand {strand_id} ({group}) point index {pt_idx} out of order (expected {})", entry.0.len()),
            ));
        }
        entry.0.push([x, y, z]);
        entry.1.push(r);
    }
    if strands.is_empty() {
        return Err(CrinisError::new("empty_strands", "strands_points.csv contains no strands"));
    }
    Ok(strands
        .into_iter()
        .map(|((group, id), (points, radii))| Strand { id, group, points, radii })
        .collect())
}

/// Validates that every group listed in `expected_groups` has at least one strand (P.11.9).
pub fn validate_groups(strands: &[Strand], expected_groups: &[String]) -> Result<(), CrinisError> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for s in strands {
        if s.points.is_empty() {
            return Err(CrinisError::new("empty_strand", format!("strand {} ({}) has zero points", s.id, s.group)));
        }
        if s.points.len() != s.radii.len() {
            return Err(CrinisError::new("radii_mismatch", format!("strand {} ({}) points/radii length mismatch", s.id, s.group)));
        }
        *counts.entry(s.group.as_str()).or_default() += 1;
    }
    for g in expected_groups {
        if counts.get(g.as_str()).copied().unwrap_or(0) == 0 {
            return Err(CrinisError::new("empty_group", format!("group {g:?} has no strands")));
        }
    }
    Ok(())
}

/// Parses group names declared in `strands_roots.csv` (column 1 = `group` when header has `group`).
pub fn parse_roots_groups_csv(text: &str) -> Result<Vec<String>, CrinisError> {
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return Err(CrinisError::new("empty_roots_csv", "strands_roots.csv is empty"));
    };
    let cols: Vec<&str> = header.split(',').map(|s| s.trim().trim_start_matches('\u{feff}')).collect();
    let g_col = cols
        .iter()
        .position(|&c| c.eq_ignore_ascii_case("group"))
        .ok_or_else(|| CrinisError::new("bad_roots_header", "strands_roots.csv has no 'group' column"))?;
    let mut seen = BTreeMap::<String, ()>::new();
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(g) = line.split(',').nth(g_col).map(str::trim).filter(|s| !s.is_empty()) {
            seen.insert(g.to_owned(), ());
        }
    }
    Ok(seen.into_keys().collect())
}

fn read_text_capped(path: &Path, limit: u64) -> Result<String, CrinisError> {
    let meta = std::fs::metadata(path).map_err(|e| CrinisError::new("io", format!("{}: {e}", path.display())))?;
    if meta.len() > limit {
        return Err(CrinisError::new("file_too_large", format!("{}: {} bytes exceeds limit {limit}", path.display(), meta.len())));
    }
    std::fs::read_to_string(path).map_err(|e| CrinisError::new("io", format!("{}: {e}", path.display())))
}

/// Formats `crinis-strands.tsv`.
pub fn strands_tsv(report: &Report) -> String {
    let mut out = String::from(
        "group\tstrand_id\tface\troot_dist_mm\tlength_mm\tfirst_seg_mm\tlift_deg\tlie_deg\ton_midline\tlevel\th_q25_mm\th_q50_mm\th_tip_mm\th_max_mm\tsag_mm\tchord_over_len\ttotal_turn_deg\tcurl_turns\tcurl_diam_mm\tr_root_mm\tr_mid_mm\tr_tip_mm\tnbr_root_mm\tnbr_tip_mm\tnbr_ratio\tnbr_norm_ratio\tedge_strand\n",
    );
    for s in &report.strands {
        let opt = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |x| format!("{x:.4}"));
        let (ct, cd) = s.curl.map_or(("-".to_owned(), "-".to_owned()), |c| (format!("{:.4}", c.winding_turns), format!("{:.4}", c.diameter_mm)));
        let (nr, nt, rat, nrat, edge) = s.neighbours.map_or(
            ("-".to_owned(), "-".to_owned(), "-".to_owned(), "-".to_owned(), 0u8),
            |n| (format!("{:.4}", n.mean_root_mm), format!("{:.4}", n.mean_tip_mm), format!("{:.4}", n.tip_over_root), format!("{:.4}", n.normal_ratio), u8::from(n.is_edge)),
        );
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.6}\t{:.4}\t{ct}\t{cd}\t{:.5}\t{:.5}\t{:.5}\t{nr}\t{nt}\t{rat}\t{nrat}\t{edge}",
            s.group, s.strand_id, s.face, s.root_dist_mm, s.length_mm, s.first_seg_mm, s.lift_deg,
            opt(s.lie_deg), u8::from(s.on_midline), u8::from(s.is_level),
            s.h_quarter_mm, s.h_half_mm, s.h_tip_mm, s.h_max_mm, s.sag_mm,
            s.chord_over_length, s.total_turn_deg, s.r_root_mm, s.r_mid_mm, s.r_tip_mm
        );
    }
    out
}

/// Formats `crinis-cells.tsv`.
pub fn cells_tsv(report: &Report) -> String {
    let mut out = String::from("group\tface\tarea_cm2\tdistinct_roots\tdensity_per_cm2\trel_density\tin_outline_95\tstand_off_mm\tsag_mm\n");
    for (group, g) in &report.groups {
        for c in &g.cells {
            let _ = writeln!(
                out,
                "{group}\t{}\t{:.6}\t{}\t{:.4}\t{:.6}\t{}\t{:.4}\t{:.4}",
                c.face, c.area_cm2, c.distinct_roots, c.density_per_cm2, c.rel_density,
                u8::from(c.in_outline_95), c.stand_off_mm, c.sag_mm
            );
        }
    }
    out
}

/// Formats `crinis-groups.tsv`.
pub fn groups_tsv(report: &Report) -> String {
    let mut out = String::from(
        "group\ttotal\tvalid\tone_point\toff_mesh\tstray_roots\tdistinct_roots\tdup_roots\tmidline\tlevel\toutline_cells\tartist_const_taper\tlift_mean\tlift_sd\tlift_p05\tlift_p95\tlen_mean\tlen_sd\tlen_p05\tlen_p95\tmax_h_mean\tturn_mean\tcurl_count\tedge_strands\tstray_pairs\tunpaired_strays\n",
    );
    for (name, g) in &report.groups {
        let _ = writeln!(
            out,
            "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{}\t{}\t{}\t{}",
            g.total_strands, g.valid_strands, g.one_point_count, g.off_mesh_count, g.stray_root_count,
            g.distinct_roots, g.duplicate_root_count, g.midline_count, g.level_count, g.outline_95_cells,
            u8::from(g.taper_artist_constant),
            g.lift.mean, g.lift.sd, g.lift.p05, g.lift.p95,
            g.length.mean, g.length.sd, g.length.p05, g.length.p95,
            g.h_max.mean, g.total_turn.mean, g.curl_count, g.edge_strand_count,
            g.stray_pairs.len(), g.unpaired_strays
        );
    }
    out
}

/// Formats `crinis-summary.txt` (including any P.11.8 attribution credits).
pub fn summary_txt(report: &Report, credits: &[String]) -> String {
    let mut out = String::from("# tabula crinis summary (FORM_MEND_PILUS_VESTIGIUM P.11, S1-S9)\n");
    for c in credits {
        let _ = writeln!(out, "# credit: {c}");
    }
    for (name, g) in &report.groups {
        let _ = writeln!(
            out,
            "GROUP {name}: total={} valid={} one_point={} off_mesh={} stray_roots={} distinct_roots={} dup={} midline={} level={} outline95_cells={} lift={:.2}+/-{:.2}deg len={:.2}+/-{:.2}mm stand_off={:.2}mm turn={:.1}deg curls={} artist_taper={} edges={} stray_pairs={} unpaired={}",
            g.total_strands, g.valid_strands, g.one_point_count, g.off_mesh_count, g.stray_root_count,
            g.distinct_roots, g.duplicate_root_count, g.midline_count, g.level_count, g.outline_95_cells,
            g.lift.mean, g.lift.sd, g.length.mean, g.length.sd, g.h_max.mean, g.total_turn.mean,
            g.curl_count, g.taper_artist_constant, g.edge_strand_count, g.stray_pairs.len(), g.unpaired_strays
        );
    }
    out
}

fn run(mut args: cli::Args) -> Result<(), String> {
    if args.has("--help") || args.has("-h") {
        print!("{HELP}");
        return Ok(());
    }
    let head_path = args.value("--head")?.ok_or("missing --head FILE.obj")?;
    let points_path = args.value("--points")?.ok_or("missing --points FILE.csv")?;
    let roots_path = args.value("--roots")?;
    let frame_name = args.value("--frame")?.unwrap_or_else(|| "ref".to_owned());
    let credits = args.values("--credit")?;
    let out_dir = args.value("--out")?.ok_or("missing --out DIR")?;
    args.done()?;

    let frame = match frame_name.as_str() {
        "ref" => Frame::REFERENCE,
        "ours" => Frame::OURS,
        other => return Err(format!("--frame must be 'ref' or 'ours', not {other:?}")),
    };

    let obj = obj::open(Path::new(&head_path), &obj::Limits::default()).map_err(|e| e.to_string())?;
    let mesh = ScalpMesh::from_obj(&obj).map_err(|e| e.to_string())?;
    let points_text = read_text_capped(Path::new(&points_path), MAX_CSV_BYTES).map_err(|e| e.to_string())?;
    let strands = parse_points_csv(&points_text).map_err(|e| e.to_string())?;
    if let Some(rp) = roots_path {
        let roots_text = read_text_capped(Path::new(&rp), MAX_CSV_BYTES).map_err(|e| e.to_string())?;
        let groups = parse_roots_groups_csv(&roots_text).map_err(|e| e.to_string())?;
        validate_groups(&strands, &groups).map_err(|e| e.to_string())?;
    } else {
        validate_groups(&strands, &[]).map_err(|e| e.to_string())?;
    }

    let report = analyze(&mesh, &strands, frame);
    let out = PathBuf::from(&out_dir);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(out.join("crinis-strands.tsv"), strands_tsv(&report)).map_err(|e| e.to_string())?;
    std::fs::write(out.join("crinis-cells.tsv"), cells_tsv(&report)).map_err(|e| e.to_string())?;
    std::fs::write(out.join("crinis-groups.tsv"), groups_tsv(&report)).map_err(|e| e.to_string())?;
    std::fs::write(out.join("crinis-summary.txt"), summary_txt(&report, &credits)).map_err(|e| e.to_string())?;
    Ok(())
}

/// Entry point for `tabula crinis`.
pub fn main(args: cli::Args) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tabula crinis: {e}");
            1
        }
    }
}
