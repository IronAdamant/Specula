//! The envelope (FORM_MEND 1, "The envelope"): at each hundredth of stature and for each column
//! of the cuts, the least and the greatest of several reference bodies, ours, and how far ours
//! lies outside; counted by region of the body.
//!
//! Every number is a fraction of the figure's own stature, as the cuts are. The range is a
//! plausibility band, not a template: a row outside is looked at and either mended or explained
//! by a measured size.

use super::sectio::{self, Figure, Span};

/// How many columns the envelope has.
pub const N: usize = 22;

/// The first of the shape columns (`*_full`, `*_widest_at`): they are not fractions of stature.
pub const SHAPES: usize = 16;

/// Whether column `k` is one of the shape columns.
pub fn is_shape(k: usize) -> bool {
    k >= SHAPES
}

/// The envelope's columns: the cuts' first twelve (after `h`), then where each leg's front and
/// back lie (the side outline needs them; the cuts' table has only each leg's depth), then how
/// full the trunk's and each leg's section is and where it is widest (as the cuts' table).
pub const COLUMNS: [&str; N] = [
    "whole_w",
    "trunk_w",
    "trunk_d",
    "trunk_front",
    "trunk_back",
    "leg_r_w",
    "leg_r_d",
    "leg_l_w",
    "leg_l_d",
    "leg_gap",
    "leg_r_mid_x",
    "leg_l_mid_x",
    "leg_r_front",
    "leg_r_back",
    "leg_l_front",
    "leg_l_back",
    "trunk_full",
    "trunk_widest_at",
    "leg_r_full",
    "leg_r_widest_at",
    "leg_l_full",
    "leg_l_widest_at",
];

/// What depends on where the arms hang, for each column: `""` for nothing.
pub const ARMS: [&str; N] = [
    "ARMS: where the arms and hands hang (the whole width takes them in)",
    "the arms, where one touches the trunk in x",
    "the arms, where one touches the trunk in x",
    "the arms, where one touches the trunk in x",
    "the arms, where one touches the trunk in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the hands, where one overlaps the leg in x",
    "the arms, where one's loop joins the trunk's",
    "the arms, where one's loop joins the trunk's",
    "the hands, where one's loop joins the leg's",
    "the hands, where one's loop joins the leg's",
    "the hands, where one's loop joins the leg's",
    "the hands, where one's loop joins the leg's",
];

/// One height's values, each a fraction of stature but for the shape columns (from
/// [`SHAPES`] on), `None` where the cut has no such run.
pub type Row = [Option<f64>; N];

/// The columns that say where something lies front to back: measured from the figure's own axis
/// (or, with `--from-ankles`, from the ankles' vertical).
pub const POSITIONS: [usize; 6] = [3, 4, 12, 13, 14, 15];

/// The envelope's rows of a figure in our convention: one at the middle of each hundredth of
/// the range `span` (fractions of stature), as the cuts' table. With `axis`, the front-to-back
/// positions ([`POSITIONS`]) are measured from the figure's own axis at each height, so that its
/// lean is left out of them; without, from the ankles' vertical, as the cuts' table has them.
pub fn rows(fig: &Figure, stature: f64, span: Span, axis: Option<&sectio::BodyAxis>) -> Vec<Row> {
    span.fractions()
        .map(|h| {
            let (l, shapes) = sectio::measure(fig, h * stature);
            let c = sectio::row(&l, &shapes, None, stature);
            let s = |v: f64| Some(v / stature);
            let mut r = [None; N];
            r[..12].copy_from_slice(&c[..12]);
            r[12] = l.leg_r.and_then(|r| s(r.z1));
            r[13] = l.leg_r.and_then(|r| s(r.z0));
            r[14] = l.leg_l.and_then(|r| s(r.z1));
            r[15] = l.leg_l.and_then(|r| s(r.z0));
            // The shape columns: after the cuts' twelve and their axis_z.
            r[SHAPES..].copy_from_slice(&c[13..]);
            if let Some(a) = axis {
                let z = a.z_at(h * stature) / stature;
                for k in POSITIONS {
                    r[k] = r[k].map(|v| v - z);
                }
            }
            r
        })
        .collect()
}

/// One cell of the envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// How many references have this run at this height.
    pub n: usize,
    /// The least and the greatest of those references.
    pub least: Option<f64>,
    pub greatest: Option<f64>,
    pub ours: Option<f64>,
    /// How far ours lies past the greatest (+) or the least (-); 0 inside; `None` where ours or
    /// every reference has no such run.
    pub outside: Option<f64>,
}

/// What lies within this of the band is inside it: rounding, not form (the same figure's area
/// over its ellipse's, cut from two copies scaled apart, differs in its last bits).
pub const ROUNDING: f64 = 1e-9;

/// How far `v` lies past `[lo, hi]`: + above, - below, 0 inside (to [`ROUNDING`]).
pub fn outside(v: f64, lo: f64, hi: f64) -> f64 {
    if v > hi + ROUNDING {
        v - hi
    } else if v < lo - ROUNDING {
        v - lo
    } else {
        0.0
    }
}

/// The least and the greatest of the values given, `None` when there are none.
pub fn band(values: impl Iterator<Item = Option<f64>>) -> (usize, Option<f64>, Option<f64>) {
    let mut n = 0;
    let (mut lo, mut hi) = (None::<f64>, None::<f64>);
    for v in values.flatten() {
        n += 1;
        lo = Some(lo.map_or(v, |l| l.min(v)));
        hi = Some(hi.map_or(v, |h| h.max(v)));
    }
    (n, lo, hi)
}

/// The envelope of `refs` round `ours`, row for row.
pub fn envelope(ours: &[Row], refs: &[Vec<Row>]) -> Vec<[Cell; N]> {
    ours.iter()
        .enumerate()
        .map(|(i, o)| {
            std::array::from_fn(|k| {
                let (n, least, greatest) = band(refs.iter().map(|r| r.get(i).and_then(|row| row[k])));
                let out = match (o[k], least, greatest) {
                    (Some(v), Some(lo), Some(hi)) => Some(outside(v, lo, hi)),
                    _ => None,
                };
                Cell { n, least, greatest, ours: o[k], outside: out }
            })
        })
        .collect()
}

/// Where our body's joints are, as fractions of its stature (from the floor): what the regions
/// are cut at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joints {
    pub knee: f64,
    /// Where the legs part (the measured crotch height).
    pub crotch: f64,
    /// The hip joints' middle.
    pub pelvis: f64,
    /// The navel's height on the spine.
    pub waist: f64,
    /// The bottom of the rib cage.
    pub ribs: f64,
    /// The nipples' height.
    pub chest: f64,
    /// The shoulder joints' centres.
    pub shoulder: f64,
    /// The cervicale.
    pub neck: f64,
    /// The tragion.
    pub head: f64,
    /// The face's landmarks, where the body gives them: the head's regions in a range.
    pub face: Option<Face>,
}

/// The heights of our head's landmarks, fractions of stature (from the head the body is built
/// with: `forma::BuiltBody::head_landmarks`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// `head.face.glabella`: the brow's middle.
    pub glabella: f64,
    /// `head.face.sellion`: the nose's root.
    pub sellion: f64,
    /// `head.face.subnasale`: where the nose meets the lip.
    pub subnasale: f64,
    /// `head.mouth.sublabiale`: the fold under the lower lip.
    pub sublabiale: f64,
    /// `head.face.menton`: the chin's lowest point.
    pub menton: f64,
    /// `HeadLandmarks::neck_mid_y`: the mid-neck, below the menton.
    pub neck_mid: f64,
}

/// Half the knee's band, fraction of stature: the knee's region is the joint's height and this
/// much each way.
pub const KNEE_HALF: f64 = 0.03;

/// A region of the body by height: `[from, to)`, fractions of stature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub name: &'static str,
    pub from: f64,
    pub to: f64,
    /// How its limits were taken.
    pub rule: &'static str,
}

/// The regions, from the floor to the crown, cut at our body's joints. A limit lower than the
/// one before it is raised to it (the region is then empty, and the summary says so).
///
/// For the whole figure, nine: the head is one. For a range (`span` not the whole), the head is
/// cut at our face's landmarks where the body gives them (crown to brow, brow, nose, mouth, chin,
/// under the jaw; the neck then ends at the mid-neck), and only the regions inside the range are
/// kept, cut to it.
pub fn regions(j: &Joints, span: Span) -> Vec<Region> {
    let mut cuts = vec![
        (0.0, "lower leg", "floor to the knee joint less 0.03"),
        (j.knee - KNEE_HALF, "knee", "the knee joint's height, 0.03 each way"),
        (j.knee + KNEE_HALF, "thigh", "to the crotch (where the legs part, measured)"),
        (j.crotch, "pelvis", "crotch to halfway between the hip joints and the navel"),
        ((j.pelvis + j.waist) * 0.5, "waist", "to the bottom of the rib cage"),
        (j.ribs, "chest", "to halfway between the nipples and the shoulder joints"),
        ((j.chest + j.shoulder) * 0.5, "shoulder", "to the cervicale"),
    ];
    match j.face.filter(|_| !span.is_whole()) {
        None => cuts.extend([(j.neck, "neck", "cervicale to halfway up to the tragion"), ((j.neck + j.head) * 0.5, "head", "to the crown")]),
        Some(f) => cuts.extend([
            (j.neck, "neck", "cervicale to the mid-neck (HeadLandmarks::neck_mid_y, below the menton)"),
            (f.neck_mid, "under jaw", "the mid-neck to the menton (head.face.menton)"),
            (f.menton, "chin", "the menton (head.face.menton) to the sublabiale (head.mouth.sublabiale)"),
            (f.sublabiale, "mouth", "the sublabiale (head.mouth.sublabiale) to the subnasale (head.face.subnasale)"),
            (f.subnasale, "nose", "the subnasale (head.face.subnasale) to the sellion, the nose's root (head.face.sellion)"),
            (f.sellion, "brow", "the sellion (head.face.sellion) to the glabella (head.face.glabella)"),
            (f.glabella, "crown", "the glabella (head.face.glabella) to the crown"),
        ]),
    }
    let mut out: Vec<Region> = Vec::with_capacity(cuts.len());
    for (i, &(from, name, rule)) in cuts.iter().enumerate() {
        let from = out.last().map_or(from, |r| from.max(r.from));
        if let Some(prev) = out.last_mut() {
            prev.to = from;
        }
        out.push(Region { name, from, to: if i + 1 == cuts.len() { 1.0 } else { from }, rule });
    }
    if span.is_whole() {
        return out;
    }
    out.into_iter()
        .filter(|r| (r.to > span.from && r.from < span.to) || (r.to <= r.from && (span.from..span.to).contains(&r.from)))
        .map(|r| Region { from: r.from.max(span.from), to: r.to.min(span.to), ..r })
        .collect()
}

/// The region a height lies in.
pub fn region_of(regions: &[Region], h: f64) -> &'static str {
    regions.iter().rev().find(|r| h >= r.from).map_or(regions.first().map_or("", |r| r.name), |r| r.name)
}

/// What one column says in one region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tally {
    pub column: usize,
    pub region: usize,
    /// Rows where both ours and at least one reference have the run.
    pub compared: usize,
    pub outside: usize,
    /// Of those outside, the rows outside by more than the tolerance ([`Within`]).
    pub beyond: usize,
    /// Rows where ours has the run and no reference does, or the reverse.
    pub unmatched: usize,
    /// The largest excursion (signed) and its height.
    pub largest: Option<(f64, f64)>,
}

/// The tolerance a row outside is counted past (`--within`, `--within-shape`): a row lies outside
/// by more than it when its excursion's size is greater.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Within {
    /// For the columns in fractions of stature.
    pub stature: f64,
    /// For the shape columns, in their own units (`full`'s ratio, `widest_at`'s fraction of depth).
    pub shape: f64,
}

impl Within {
    /// The shape columns' tolerance unless told: 0.03 of `full` is a section a little rounder or
    /// squarer (an ellipse 1, a box 1.273), 0.03 of `widest_at` its widest point moved by 3 per
    /// cent of its depth. An ESTIMATE of ours (the lead's suggestion), not measured.
    pub const SHAPE: f64 = 0.03;
    /// No tolerance for stature columns, the shape columns' own.
    pub const DEFAULT: Within = Within { stature: 0.0, shape: Within::SHAPE };

    /// The tolerance of column `k`.
    pub fn of(&self, k: usize) -> f64 {
        if is_shape(k) { self.shape } else { self.stature }
    }
}

/// Every column in every region.
pub fn tally(env: &[[Cell; N]], regions: &[Region], span: Span, within: Within) -> Vec<Tally> {
    let hs: Vec<f64> = span.fractions().collect();
    let mut out = Vec::with_capacity(N * regions.len());
    for k in 0..N {
        let tol = within.of(k);
        for (ri, reg) in regions.iter().enumerate() {
            let mut t = Tally { column: k, region: ri, compared: 0, outside: 0, beyond: 0, unmatched: 0, largest: None };
            for (row, &h) in env.iter().zip(&hs) {
                if region_of(regions, h) != reg.name {
                    continue;
                }
                let c = row[k];
                match c.outside {
                    Some(d) => {
                        t.compared += 1;
                        if d != 0.0 {
                            t.outside += 1;
                            if d.abs() > tol {
                                t.beyond += 1;
                            }
                            if t.largest.is_none_or(|(l, _)| d.abs() > l.abs()) {
                                t.largest = Some((d, h));
                            }
                        }
                    }
                    None => {
                        if c.ours.is_some() != (c.n > 0) {
                            t.unmatched += 1;
                        }
                    }
                }
            }
            out.push(t);
        }
    }
    out
}

/// What the front-to-back positions are measured from, as the heading says it: `leans` is each
/// figure's name and its axis (from [`sectio::BodyAxis`]), ours first; `from_axis` whether the
/// positions are measured from each one's axis (the default) or from the ankles' vertical.
pub fn positions_said(leans: &[(String, sectio::BodyAxis)], from_axis: bool) -> Vec<String> {
    let mut v = vec![if from_axis {
        "POSITIONS FROM THE AXIS: trunk_front, trunk_back and each leg's front and back are measured from each figure's own axis at that height (the line from the ankles' middle at 0.08 of stature to the head's at 0.93, extended: the line the lean check measures), so that a figure's lean is left out of them. Widths and depths do not depend on it.".to_owned()
    } else {
        "POSITIONS FROM THE ANKLES (--from-ankles): trunk_front, trunk_back and each leg's front and back are measured from the vertical through the ankles, so each figure's lean is in them (up to 0.03 of stature at the head for a lean of 2 deg).".to_owned()
    }];
    v.push("Each figure's axis from the vertical (all told, and forward alone; forward +):".to_owned());
    for (name, a) in leans {
        v.push(format!("  {name}: {:.2} deg ({:+.2} deg forward)", a.lean_deg, a.forward_deg()));
    }
    v
}

/// The heading lines both text files carry; `positions` from [`positions_said`].
pub fn about(ours: &str, refs: &[String], regions: &[Region], positions: &[String]) -> Vec<String> {
    let mut v = vec![format!("ENVELOPE of {} reference(s) round {ours}", refs.len())];
    for (i, r) in refs.iter().enumerate() {
        v.push(format!("reference {}: {r}", i + 1));
    }
    if refs.len() == 1 {
        v.push("ONE REFERENCE: the band is that one reference's line, so every difference from it counts as outside".to_owned());
    }
    v.push("Every number is a fraction of the figure's own stature, cut exactly from the triangles at h (also a fraction), but for the shape columns:".to_owned());
    v.push("  *_full: the area inside the largest loop of the trunk's or the leg's run over the area of the ellipse of that loop's own width and depth (1 an ellipse, 4/pi = 1.273 a rectangle, 2/pi = 0.637 a diamond); *_widest_at: where front to back that loop is widest, a fraction of its depth from its back (0) to its front (1), the middle of the stretch where it is equally widest over one (a box: 0.5).".to_owned());
    v.extend(positions.iter().cloned());
    v.push("outside: how far ours lies past the references' greatest (+) or least (-); 0 inside the band (to 1e-9, rounding); '-' where ours or every reference has no such run.".to_owned());
    v.push("The band is a plausibility range, not a template: a row outside is looked at, and mended or explained by a measured size.".to_owned());
    v.push("Regions by height, fractions of stature, taken from OUR body's joints (the references have none):".to_owned());
    for r in regions {
        v.push(format!("  {:<9} {:.3} to {:.3}{}  ({})", r.name, r.from, r.to, if r.to <= r.from { " EMPTY" } else { "" }, r.rule));
    }
    v.push("Columns (as cuts.tsv, but for the positions, measured as said above; leg_*_front and leg_*_back are each leg's run's front and back):".to_owned());
    for (k, c) in COLUMNS.iter().enumerate() {
        if !ARMS[k].is_empty() {
            v.push(format!("  {c}: depends on {}", ARMS[k].strip_prefix("ARMS: ").unwrap_or(ARMS[k])));
        }
    }
    v
}

fn cell(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:.4}"))
}

/// `cuts-envelope.tsv`: one line for each height and column.
pub fn tsv(env: &[[Cell; N]], regions: &[Region], about: &[String], span: Span) -> String {
    let mut s = String::new();
    for line in about {
        s.push_str("# ");
        s.push_str(line);
        s.push('\n');
    }
    s.push_str("h\tcolumn\tregion\tn\tleast\tgreatest\tours\toutside\n");
    for (row, h) in env.iter().zip(span.fractions()) {
        for (k, c) in row.iter().enumerate() {
            s.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                span.h(h),
                COLUMNS[k],
                region_of(regions, h),
                c.n,
                cell(c.least),
                cell(c.greatest),
                cell(c.ours),
                cell(c.outside)
            ));
        }
    }
    s
}

/// The largest excursions, one for each column and region, largest first, at most `n`; the whole
/// width is left out (it says where the arms hang, not the body's form). Of the shape columns
/// alone when `shapes`, else of the columns in fractions of stature alone (the two are not on
/// one scale).
pub fn largest(tallies: &[Tally], n: usize, shapes: bool) -> Vec<Tally> {
    let mut v: Vec<Tally> = tallies
        .iter()
        .copied()
        .filter(|t| t.largest.is_some() && !ARMS[t.column].starts_with("ARMS") && is_shape(t.column) == shapes)
        .collect();
    v.sort_by(|a, b| {
        let (x, y) = (a.largest.map_or(0.0, |l| l.0.abs()), b.largest.map_or(0.0, |l| l.0.abs()));
        y.total_cmp(&x).then(a.column.cmp(&b.column)).then(a.region.cmp(&b.region))
    });
    v.truncate(n);
    v
}

fn said(t: &Tally, regions: &[Region], span: Span) -> String {
    match t.largest {
        Some((d, h)) => format!(
            "{:<12} {:<9} at h {}: {d:+.4} ({} the references' {}){}",
            COLUMNS[t.column],
            regions[t.region].name,
            span.h(h),
            if d > 0.0 { "above" } else { "below" },
            if d > 0.0 { "greatest" } else { "least" },
            if ARMS[t.column].starts_with("ARMS") { " [arms]" } else { "" }
        ),
        None => String::new(),
    }
}

/// `envelope-summary.txt`.
pub fn summary(env: &[[Cell; N]], regions: &[Region], about: &[String], span: Span, within: Within) -> String {
    let tallies = tally(env, regions, span, within);
    let sum = |shapes: bool, f: fn(&Tally) -> usize| tallies.iter().filter(|t| is_shape(t.column) == shapes).map(f).sum::<usize>();
    // The first line: both totals, for a reader who reads one line.
    let mut s = format!(
        "ROWS OUTSIDE: {} of {} compared in fractions of stature, {} by more than {} (--within); shape columns {} of {}, {} by more than {} (--within-shape)\n",
        sum(false, |t| t.outside),
        sum(false, |t| t.compared),
        sum(false, |t| t.beyond),
        within.stature,
        sum(true, |t| t.outside),
        sum(true, |t| t.compared),
        sum(true, |t| t.beyond),
        within.shape
    );
    for line in about {
        s.push_str(line);
        s.push('\n');
    }
    s.push_str(&format!(
        "TOLERANCE: a row counted 'by more than' lies past the band by more than {} of stature (--within) in a column in fractions of stature, and by more than {} in a shape column's own units (--within-shape: full's ratio, widest_at's fraction of depth). The rows outside are counted whatever the tolerance.\n",
        within.stature, within.shape
    ));
    s.push_str(&format!(
        "\nRows outside, every column in fractions of stature and every region: {} of {} compared, {} by more than {}.\n",
        sum(false, |t| t.outside),
        sum(false, |t| t.compared),
        sum(false, |t| t.beyond),
        within.stature
    ));
    s.push_str(&format!(
        "Rows outside, the shape columns (full, widest_at; counted apart, not fractions of stature): {} of {} compared, {} by more than {}.\n",
        sum(true, |t| t.outside),
        sum(true, |t| t.compared),
        sum(true, |t| t.beyond),
        within.shape
    ));
    s.push_str("\nLARGEST EXCURSIONS (the largest of each column and region, largest first; whole_w left out, as it says where the arms hang):\n");
    for t in largest(&tallies, 12, false) {
        s.push_str(&format!("  {}\n", said(&t, regions, span)));
    }
    s.push_str("\nLARGEST IN SHAPE (full: area over its ellipse's, 1 an ellipse, 1.273 a box; widest_at: 0 the back, 1 the front):\n");
    for t in largest(&tallies, 8, true) {
        s.push_str(&format!("  {}\n", said(&t, regions, span)));
    }
    s.push_str("\nBY COLUMN AND REGION: rows outside of rows compared, and how many of them by more than the column's tolerance; unmatched (ours has the run and no reference does, or the reverse); the largest excursion and its height\n");
    for k in 0..N {
        s.push_str(&format!("{}{}\n", COLUMNS[k], if ARMS[k].starts_with("ARMS") { "  [depends on where the arms hang]" } else { "" }));
        for t in tallies.iter().filter(|t| t.column == k) {
            s.push_str(&format!(
                "  {:<9} {:>3} of {:>3} outside, {:>3} by more than {}{}{}\n",
                regions[t.region].name,
                t.outside,
                t.compared,
                t.beyond,
                within.of(k),
                if t.unmatched > 0 { format!(", {} unmatched", t.unmatched) } else { String::new() },
                t.largest.map_or_else(String::new, |(d, h)| format!("; largest {d:+.4} at h {}", span.h(h)))
            ));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::super::sectio::tests::boxed;
    use super::*;

    /// A box 1 m tall, `w` wide and `d` deep, standing on the floor, centred.
    fn block(w: f64, d: f64) -> Vec<Row> {
        let mut f = Figure::default();
        boxed(&mut f, [-w / 2.0, 0.0, -d / 2.0], [w / 2.0, 1.0, d / 2.0]);
        rows(&f, 1.0, Span::WHOLE, None)
    }

    #[test]
    fn the_envelope_of_three_boxes_is_their_least_and_greatest_and_how_far_ours_lies_past_them() {
        // Widths and depths in halves, quarters and eighths: every number is exact.
        let refs = vec![block(0.25, 0.25), block(0.5, 0.125), block(0.375, 0.5)];
        for (ours, want) in [(0.625, 0.125), (0.125, -0.125), (0.375, 0.0), (0.5, 0.0), (0.25, 0.0)] {
            let env = envelope(&block(ours, 0.25), &refs);
            assert_eq!(env.len(), sectio::LEVELS);
            for row in &env {
                let w = row[0];
                assert_eq!((w.n, w.least, w.greatest, w.ours, w.outside), (3, Some(0.25), Some(0.5), Some(ours), Some(want)), "ours {ours}");
                assert_eq!(row[1], w, "the box holds the midline: its trunk is the whole");
                let d = row[2];
                assert_eq!((d.least, d.greatest, d.outside), (Some(0.125), Some(0.5), Some(0.0)));
                assert_eq!((row[3].least, row[3].greatest), (Some(0.0625), Some(0.25)), "trunk_front");
                assert_eq!((row[4].least, row[4].greatest), (Some(-0.25), Some(-0.0625)), "trunk_back");
                // No legs in any of them: nothing compared.
                assert_eq!((row[5].n, row[5].outside), (0, None));
            }
        }
        // Where no reference has the run, nothing is said; where ours has none, likewise.
        let short = {
            let mut f = Figure::default();
            boxed(&mut f, [-0.1, 0.0, -0.1], [0.1, 0.5, 0.1]);
            rows(&f, 1.0, Span::WHOLE, None)
        };
        let env = envelope(&block(0.25, 0.25), std::slice::from_ref(&short));
        assert_eq!((env[10][0].n, env[10][0].outside), (1, Some(0.25 - 0.2)));
        assert_eq!((env[90][0].n, env[90][0].outside), (0, None));
        let env = envelope(&short, &refs);
        assert_eq!((env[90][0].n, env[90][0].ours, env[90][0].outside), (3, None, None));
    }

    fn joints() -> Joints {
        Joints { knee: 0.28, crotch: 0.47, pelvis: 0.52, waist: 0.60, ribs: 0.66, chest: 0.72, shoulder: 0.81, neck: 0.82, head: 0.93, face: None }
    }

    #[test]
    fn regions_are_cut_at_the_joints_and_told_apart() {
        let r = regions(&joints(), Span::WHOLE);
        let names: Vec<&str> = r.iter().map(|r| r.name).collect();
        assert_eq!(names, ["lower leg", "knee", "thigh", "pelvis", "waist", "chest", "shoulder", "neck", "head"]);
        assert_eq!((r[0].from, r[8].to), (0.0, 1.0));
        for w in r.windows(2) {
            assert_eq!(w[0].to, w[1].from, "{w:?}");
        }
        let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
        assert!(near(r[1].from, 0.25) && near(r[1].to, 0.31));
        assert!(near(r[4].from, 0.56) && near(r[6].from, 0.765) && near(r[8].from, 0.875));
        for (h, want) in [(0.005, "lower leg"), (0.255, "knee"), (0.305, "knee"), (0.315, "thigh"), (0.465, "thigh"), (0.475, "pelvis"), (0.555, "pelvis"), (0.565, "waist"), (0.665, "chest"), (0.775, "shoulder"), (0.825, "neck"), (0.885, "head"), (0.995, "head")] {
            assert_eq!(region_of(&r, h), want, "h {h}");
        }
        // A limit below the one before is raised to it: that region is empty, the rest in order.
        let odd = regions(&Joints { shoulder: 0.60, ..joints() }, Span::WHOLE);
        assert_eq!((odd[6].from, odd[6].to), (odd[5].from, odd[7].from));
        assert!(odd.iter().all(|r| r.to >= r.from));
        // An excursion is counted in the region its height lies in.
        let mut ours = block(0.25, 0.25);
        for (i, row) in ours.iter_mut().enumerate() {
            let h = (i as f64 + 0.5) / 100.0;
            if (0.60..0.65).contains(&h) {
                row[3] = Some(0.5); // the trunk's front, ahead of every reference
            }
        }
        let env = envelope(&ours, &[block(0.25, 0.25), block(0.5, 0.5)]);
        let t = tally(&env, &r, Span::WHOLE, Within::DEFAULT);
        let front: Vec<(&str, usize)> = t.iter().filter(|t| t.column == 3 && t.outside > 0).map(|t| (r[t.region].name, t.outside)).collect();
        assert_eq!(front, [("waist", 5)]);
        let w = t.iter().find(|t| t.column == 3 && r[t.region].name == "waist").unwrap();
        assert_eq!(w.largest, Some((0.25, 0.605)));
        assert_eq!(w.compared, 10);
    }

    #[test]
    fn a_range_keeps_the_regions_inside_it_and_cuts_the_head_at_the_face() {
        let face = Face { glabella: 0.94, sellion: 0.93, subnasale: 0.905, sublabiale: 0.89, menton: 0.87, neck_mid: 0.855 };
        let j = Joints { neck: 0.85, face: Some(face), ..joints() };
        let head = Span { from: 0.84, to: 1.0 };
        let r = regions(&j, head);
        let names: Vec<&str> = r.iter().map(|r| r.name).collect();
        assert_eq!(names, ["shoulder", "neck", "under jaw", "chin", "mouth", "nose", "brow", "crown"]);
        let ends: Vec<(f64, f64)> = r.iter().map(|r| (r.from, r.to)).collect();
        assert_eq!(ends, [(0.84, 0.85), (0.85, 0.855), (0.855, 0.87), (0.87, 0.89), (0.89, 0.905), (0.905, 0.93), (0.93, 0.94), (0.94, 1.0)]);
        assert!(r.iter().all(|r| !r.rule.is_empty()));
        assert!(r[3].rule.contains("head.face.menton") && r[3].rule.contains("head.mouth.sublabiale"), "{:?}", r[3]);
        for (h, want) in [(0.8408, "shoulder"), (0.862, "under jaw"), (0.9, "mouth"), (0.92, "nose"), (0.9992, "crown")] {
            assert_eq!(region_of(&r, h), want, "h {h}");
        }
        // The whole figure keeps its nine, face or none.
        assert_eq!(regions(&j, Span::WHOLE), regions(&Joints { face: None, ..j }, Span::WHOLE));
        assert_eq!(regions(&j, Span::WHOLE).len(), 9);
        // A range with no face: the body's regions, cut to the range.
        let legs = regions(&joints(), Span { from: 0.2, to: 0.5 });
        let want = [("lower leg", 0.2, 0.25), ("knee", 0.25, 0.31), ("thigh", 0.31, 0.47), ("pelvis", 0.47, 0.5)];
        assert_eq!(legs.len(), want.len(), "{legs:?}");
        for (r, w) in legs.iter().zip(want) {
            assert!(r.name == w.0 && (r.from - w.1).abs() < 1e-12 && (r.to - w.2).abs() < 1e-12, "{r:?} {w:?}");
        }
    }

    #[test]
    fn the_texts_say_one_reference_and_the_arms() {
        let r = regions(&joints(), Span::WHOLE);
        let one = about("ours male", &["ref a".to_owned()], &r, &[]);
        assert!(one.iter().any(|l| l.starts_with("ONE REFERENCE")));
        let two = about("ours male", &["ref a".to_owned(), "ref b".to_owned()], &r, &[]);
        assert!(!two.iter().any(|l| l.starts_with("ONE REFERENCE")));
        assert!(two.iter().any(|l| l.contains("knee") && l.contains("0.250 to 0.310")), "{two:?}");
        let env = envelope(&block(0.625, 0.25), &[block(0.25, 0.25), block(0.5, 0.25)]);
        let text = summary(&env, &r, &two, Span::WHOLE, Within::DEFAULT);
        assert!(text.contains("\n  trunk_w      lower leg at h 0.005: +0.1250 (above the references' greatest)\n"), "{text}");
        let top = text.split("BY COLUMN AND REGION").next().unwrap();
        assert!(!top.contains("whole_w      ") && text.contains("whole_w  [depends on where the arms hang]"), "the whole width is left out of the largest: {top}");
        assert!(two.iter().any(|l| l == "  whole_w: depends on where the arms and hands hang (the whole width takes them in)"), "{two:?}");
        let t = tsv(&env, &r, &two, Span::WHOLE);
        assert!(t.contains("\n0.605\ttrunk_w\twaist\t2\t0.2500\t0.5000\t0.6250\t0.1250\n"), "{t}");
        assert_eq!(t.lines().filter(|l| !l.starts_with('#')).count(), 1 + sectio::LEVELS * N);
    }

    #[test]
    fn rows_outside_by_more_than_the_tolerance_are_counted_above_and_below_the_band() {
        // References 0.25 and 0.5 wide; ours inside but for the trunk's width, set row by row:
        // 30 rows 0.125 above the band, 20 just (0.002) above it, 30 rows 0.125 below, 20 just below.
        let refs = [block(0.25, 0.25), block(0.5, 0.25)];
        let mut ours = block(0.375, 0.25);
        let full = |i: usize| refs[0][i][SHAPES].unwrap();
        for (i, row) in ours.iter_mut().enumerate() {
            row[1] = Some(match i {
                0..30 => 0.5 + 0.125,
                30..50 => 0.5 + 0.002,
                50..80 => 0.25 - 0.125,
                _ => 0.25 - 0.002,
            });
            // The trunk's fullness: 10 rows 0.02 above the band (within 0.03), 10 rows 0.05 below.
            row[SHAPES] = Some(match i {
                0..10 => full(i) + 0.02,
                10..20 => full(i) - 0.05,
                _ => full(i),
            });
        }
        assert_eq!(refs[1][0][SHAPES], refs[0][0][SHAPES], "two boxes, one fullness");
        let env = envelope(&ours, &refs);
        let r = regions(&joints(), Span::WHOLE);
        let count = |w: Within, shapes: bool| {
            let t = tally(&env, &r, Span::WHOLE, w);
            let pick = |f: fn(&Tally) -> usize| t.iter().filter(|t| is_shape(t.column) == shapes).map(f).sum::<usize>();
            (pick(|t| t.outside), pick(|t| t.beyond))
        };
        let w = |stature: f64| Within { stature, ..Within::DEFAULT };
        assert_eq!(count(w(0.0), false), (100, 100));
        assert_eq!(count(w(0.004), false), (100, 60), "0.125 past either side of the band counts; 0.002 does not");
        assert_eq!(count(w(0.2), false), (100, 0));
        assert_eq!(count(w(0.004), true), (20, 10), "0.05 below counts past 0.03; 0.02 above does not");
        assert_eq!(count(Within { stature: 0.0, shape: 0.0 }, true), (20, 20));
        // The summary's first line gives both totals, and each column's line its own count.
        let text = summary(&env, &r, &["ENVELOPE".to_owned()], Span::WHOLE, w(0.004));
        let first = text.lines().next().unwrap();
        assert_eq!(
            first,
            "ROWS OUTSIDE: 100 of 500 compared in fractions of stature, 60 by more than 0.004 (--within); shape columns 20 of 200, 10 by more than 0.03 (--within-shape)"
        );
        assert!(text.contains("\n  waist      10 of  10 outside,  10 by more than 0.004; largest -0.1250 at h 0.565\n"), "{text}");
        assert!(text.contains("\n  knee        6 of   6 outside,   5 by more than 0.004; largest +0.1250 at h 0.255\n"), "{text}");
    }
}
