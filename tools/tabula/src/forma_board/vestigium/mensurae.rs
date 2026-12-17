//! Steps 7 and 8 of C.2: the reference's numbers by their own definitions, and the eyeball's
//! sphere; and the nostril rim's printed check (step 3).
//!
//! WIP (hand-back of 2026-12-17): written, not yet built or run.

use std::collections::BTreeSet;

use super::aptatio::{self, Sphere};
use super::puncta::{Found, Inspected, Surf};
use super::textura::{add, cross, dist, dot, scale, sub, unit, V3};
use super::{Log, Prepared};

/// Each dense vertex's normal: the mean of its faces' normals weighted by area, turned so that
/// the frontmost vertex's points forward (the skin's outside).
pub fn normals(s: &Surf) -> Vec<V3> {
    let mut n = vec![[0.0; 3]; s.dense.pos.len()];
    for t in &s.tris {
        let [a, b, c] = t.map(|v| s.dense.pos[v as usize]);
        let f = cross(sub(b, a), sub(c, a));
        for &v in t {
            n[v as usize] = add(n[v as usize], f);
        }
    }
    let n: Vec<V3> = n.into_iter().map(unit).collect();
    let front = (0..s.dense.pos.len()).max_by(|&a, &b| s.dense.pos[a][2].total_cmp(&s.dense.pos[b][2])).unwrap_or(0);
    if n[front][2] < 0.0 { n.into_iter().map(|v| scale(v, -1.0)).collect() } else { n }
}

/// The nostril rim's check (C.2 step 3): a closed chain of the reference's edges, every vertex's
/// normal within 60 degrees of straight down, and the tube inside it more than 5 mm deep.
pub struct Rim {
    pub worst_deg: f64,
    pub depth: f64,
    pub tube: usize,
}

pub fn rim_check(p: &Prepared, s: &Surf, rim: &[u32], log: &mut Log) -> Result<Rim, String> {
    let nb = &p.r.nb;
    for k in 0..rim.len() {
        let (a, b) = (rim[k], rim[(k + 1) % rim.len()]);
        if !nb[a as usize].contains(&b) {
            return Err(format!("the nostril's rim (by inspection): {a} and {b} are not joined by an edge; the rim is a closed chain of edges"));
        }
    }
    let n = normals(s);
    let worst_deg = rim.iter().map(|&v| dot(n[v as usize], [0.0, -1.0, 0.0]).clamp(-1.0, 1.0).acos().to_degrees()).fold(0.0, f64::max);
    // The tube: the smaller part of the skin's edges once the rim is taken away.
    let on: BTreeSet<u32> = rim.iter().copied().collect();
    let mut part = vec![u32::MAX; p.r.skin as usize];
    let mut sizes = Vec::new();
    for v in 0..p.r.skin {
        if on.contains(&v) || part[v as usize] != u32::MAX {
            continue;
        }
        let id = sizes.len() as u32;
        let mut stack = vec![v];
        part[v as usize] = id;
        let mut count = 0;
        while let Some(w) = stack.pop() {
            count += 1;
            for &u in &nb[w as usize] {
                if !on.contains(&u) && part[u as usize] == u32::MAX {
                    part[u as usize] = id;
                    stack.push(u);
                }
            }
        }
        sizes.push(count);
    }
    if sizes.len() < 2 {
        return Err("the nostril's rim (by inspection) does not part the skin in two: it is not round the opening".to_owned());
    }
    let tube = (0..sizes.len()).min_by_key(|&k| sizes[k]).unwrap_or(0) as u32;
    let rim_y = rim.iter().map(|&v| p.r.pos[v as usize][1]).sum::<f64>() / rim.len() as f64;
    let depth = (0..p.r.skin).filter(|&v| part[v as usize] == tube).map(|v| p.r.pos[v as usize][1] - rim_y).fold(0.0, f64::max);
    let r = Rim { worst_deg, depth, tube: sizes[tube as usize] };
    log.say(format!(
        "the nostril's rim (by inspection): {} vertices, a closed chain of edges; every normal within {:.1} deg of straight down (bar 60); the tube inside it {} vertices, {:.1} mm deep above the rim's mean height (bar more than 5)",
        rim.len(),
        r.worst_deg,
        r.tube,
        r.depth * 1e3
    ));
    if r.worst_deg > 60.0 || r.depth <= 0.005 {
        return Err("the nostril's rim (by inspection) fails its check".to_owned());
    }
    Ok(r)
}

/// The eyeball's fit (step 8).
pub struct Ball {
    pub sphere: Sphere,
    pub pole: V3,
    /// How far the front pole stands before the sphere, metres.
    pub pole_before: f64,
    /// The least distance from the sphere to the lid's margin and to the inner strip, metres
    /// (negative: inside the sphere), and the vertex where each is least.
    pub margin_clear: (f64, u32),
    pub strip_clear: (f64, u32),
}

pub fn eyeball(p: &Prepared, s: &Surf, f: &Found, log: &mut Log) -> Result<Ball, String> {
    let pole = f.p("pupil_l")?;
    let pts: Vec<V3> = p.r.ball_l.iter().map(|&v| s.base[v as usize]).filter(|&q| dist(q, pole) > 0.006).collect();
    let sphere = aptatio::sphere(&pts).ok_or("the eyeball's sphere: too few points")?;
    let gap = |q: V3| dist(q, sphere.centre) - sphere.radius;
    let least = |vs: &mut dyn Iterator<Item = u32>| vs.map(|v| (gap(s.dense.pos[v as usize]), v)).fold((f64::MAX, 0), |a, b| if b.0 < a.0 { b } else { a });
    let l = &p.lines;
    let margin_clear = least(&mut l.margin.iter().copied());
    // The inner strip: every dense vertex of the faces whose source quads lie between the eye's
    // loop and the margin (all four corners on rings 0 to the margin's).
    let mut strip = BTreeSet::new();
    for (k, &src) in s.dense.src.iter().enumerate() {
        let q = p.r.quads[src as usize];
        if q.iter().all(|&v| l.eye_rings[v as usize].is_some_and(|r| r <= l.margin_ring)) {
            strip.extend(s.dense.quads[k]);
        }
    }
    let strip_clear = least(&mut strip.iter().copied());
    let ball = Ball { sphere, pole, pole_before: gap(pole), margin_clear, strip_clear };
    log.say(format!(
        "the eyeball's sphere: {} vertices of the left eyeball further than 6 mm from its front pole; centre ({:.3}, {:.3}, {:.3}) mm, radius {:.3} mm, the greatest miss {:.3} mm ({:.3} rms); the pole stands {:.3} mm before the sphere",
        sphere.count,
        sphere.centre[0] * 1e3,
        sphere.centre[1] * 1e3,
        sphere.centre[2] * 1e3,
        sphere.radius * 1e3,
        sphere.worst * 1e3,
        sphere.rms * 1e3,
        ball.pole_before * 1e3
    ));
    log.say(format!(
        "the reference's clearance: the lid's margin at least {:.3} mm from the sphere (vertex {}); the inner strip at least {:.3} mm (dense vertex {}; negative is inside)",
        margin_clear.0 * 1e3,
        margin_clear.1,
        strip_clear.0 * 1e3,
        strip_clear.1
    ));
    Ok(ball)
}

/// One number of step 7.
#[derive(Clone, Debug)]
pub struct Number {
    pub name: &'static str,
    pub value: f64,
    pub unit: &'static str,
    pub from: String,
    pub to: String,
    pub how: &'static str,
    /// The two places a calliper is drawn between.
    pub ends: (V3, V3),
}

/// What `facies` has and step 7 does not measure (C.2 step 7).
pub const NOT_MEASURED: [&str; 7] = [
    "the brow's five numbers",
    "the cheek's two numbers",
    "the chin's breadth",
    "the ear's thickness",
    "the cranial base's width",
    "the depths of the survey's table to the nasion, subnasale and gnathion",
    "the gonion's ratio",
];

fn mirror(p: V3) -> V3 {
    [-p[0], p[1], p[2]]
}

/// The signed distance of `q` before the line from `a` to `b` in the side view: positive toward +z.
fn before_line(q: V3, a: V3, b: V3) -> f64 {
    let (d0, d1) = (b[2] - a[2], b[1] - a[1]);
    let len = d0.hypot(d1);
    let mut n = [d1 / len, -d0 / len];
    if n[0] < 0.0 {
        n = [-n[0], -n[1]];
    }
    (q[2] - a[2]) * n[0] + (q[1] - a[1]) * n[1]
}

/// The greatest height (front view) between the margin's two arcs over the `x` they share.
pub fn lid_height(pos: &[V3], upper: &[u32], lower: &[u32]) -> Option<(f64, V3, V3)> {
    let y_at = |arc: &[u32], x: f64| -> Option<(f64, f64)> {
        arc.windows(2).find_map(|w| {
            let (a, b) = (pos[w[0] as usize], pos[w[1] as usize]);
            ((a[0] - x) * (b[0] - x) <= 0.0 && a[0] != b[0]).then(|| {
                let t = (x - a[0]) / (b[0] - a[0]);
                (a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2]))
            })
        })
    };
    let xs: Vec<f64> = upper.iter().chain(lower).map(|&v| pos[v as usize][0]).collect();
    let (lo, hi) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
    let mut best: Option<(f64, V3, V3)> = None;
    let n = ((hi - lo) / 0.0001).ceil() as usize;
    for k in 0..=n {
        let x = lo + (hi - lo) * k as f64 / n.max(1) as f64;
        if let (Some(u), Some(l)) = (y_at(upper, x), y_at(lower, x)) {
            let h = u.0 - l.0;
            if best.is_none_or(|b| h > b.0) {
                best = Some((h, [x, u.0, u.1], [x, l.0, l.1]));
            }
        }
    }
    best
}

/// Step 7: the reference's sizes, each by its own definition, in metres (angles in degrees).
pub fn measures(p: &Prepared, s: &Surf, f: &Found, ins: &Inspected, ball: &Ball, log: &mut Log) -> Result<Vec<Number>, String> {
    let g = |k: &str| f.p(k);
    let mut out = Vec::new();
    let mut put = |name: &'static str, value: f64, unit: &'static str, from: &str, to: &str, how: &'static str, ends: (V3, V3)| {
        out.push(Number { name, value, unit, from: from.to_owned(), to: to.to_owned(), how, ends });
    };
    let (eu, gl, op, ve, tr) = (g("euryon_l")?, g("glabella")?, g("opisthocranion")?, g("vertex")?, g("tragion_l")?);
    put("head breadth", 2.0 * eu[0], "m", "euryon_l", "its mirror image", "euryon to euryon (the right one the left's mirror image across x = 0)", (eu, mirror(eu)));
    put("head length", dist(gl, op), "m", "glabella", "opisthocranion", "glabella to opisthocranion, straight", (gl, op));
    put("tragion to top of head", ve[1] - tr[1], "m", "tragion_l", "vertex", "the vertex's height over the tragion's", (tr, [tr[0], ve[1], tr[2]]));
    let (me, se) = (g("menton")?, g("sellion")?);
    put("menton to sellion length", dist(me, se), "m", "menton", "sellion", "straight", (me, se));
    let zy = g("zygion_l")?;
    put("bizygomatic breadth", 2.0 * zy[0], "m", "zygion_l", "its mirror image", "zygion to zygion (the right one the left's mirror image)", (zy, mirror(zy)));
    let (pl, pr) = (g("pupil_l")?, g("pupil_r")?);
    put("interpupillary breadth", dist(pl, pr), "m", "pupil_l", "pupil_r", "pupil to pupil (the eyeballs' front poles), straight", (pl, pr));
    let (sn, tip, al) = (g("subnasale")?, g("pronasale")?, g("alare_l")?);
    put("nose length", se[1] - sn[1], "m", "sellion", "subnasale", "the sellion's height over subnasale's", (sn, [sn[0], se[1], sn[2]]));
    put("nose projection", tip[2] - sn[2], "m", "subnasale", "pronasale", "the tip's depth before subnasale's", (sn, [sn[0], sn[1], tip[2]]));
    put("nose breadth", 2.0 * al[0], "m", "alare_l", "its mirror image", "alare to alare", (al, mirror(al)));
    let (cl, cr, sto, si, bu, bl) = (g("cheilion_l")?, g("cheilion_r")?, g("stomion")?, g("sublabiale")?, g("border_upper")?, g("border_lower")?);
    put("mouth breadth", dist(cl, cr), "m", "cheilion_l", "cheilion_r", "cheilion to cheilion, straight", (cl, cr));
    put("mouth upper height", sn[1] - sto[1], "m", "subnasale", "stomion", "subnasale's height over stomion's", (sto, [sto[0], sn[1], sto[2]]));
    put("mouth lower height", sto[1] - si[1], "m", "stomion", "sublabiale", "stomion's height over the groove's", (si, [si[0], sto[1], si[2]]));
    put("upper red height", bu[1] - sto[1], "m", "border_upper", "stomion", "the upper border's height over stomion's", (sto, [sto[0], bu[1], sto[2]]));
    put("lower red height", sto[1] - bl[1], "m", "stomion", "border_lower", "stomion's height over the lower border's", (bl, [bl[0], sto[1], bl[2]]));
    let (ls, li, pg) = (g("labrale_sup")?, g("labrale_inf")?, g("pogonion")?);
    put("upper lip protrusion", before_line(ls, sn, pg), "m", "labrale_sup", "the line subnasale-pogonion", "the upper lip's front before the line from subnasale to pogonion (side view)", (ls, sn));
    put("lower lip protrusion", before_line(li, sn, pg), "m", "labrale_inf", "the line subnasale-pogonion", "the lower lip's front before the line from subnasale to pogonion (side view)", (li, pg));
    put("groove depth", -before_line(si, li, pg), "m", "sublabiale", "the line labrale_inf-pogonion", "the groove behind the line from the lower lip's front to pogonion (side view)", (si, pg));
    put("cleft depth", ls[2].min(li[2]) - sto[2], "m", "stomion", "the rearmore lip front", "stomion behind the rearmore of the two lips' fronts", (sto, [sto[0], sto[1], ls[2].min(li[2])]));
    let (en, ex) = (g("endocanthion_l")?, g("exocanthion_l")?);
    put("eye opening", (ex[0] - en[0]).hypot(ex[1] - en[1]), "m", "endocanthion_l", "exocanthion_l", "corner to corner in the front view (the file's 42 to 45)", (en, ex));
    let (h, hu, hl) = lid_height(&s.dense.pos, &p.lines.margin_upper, &p.lines.margin_lower).ok_or("the margin's arcs share no x")?;
    put("eye height", h, "m", "the margin's upper arc", "its lower arc", "the greatest height between the margin's arcs (front view, at one x)", (hl, hu));
    put("eye tilt", (ex[1] - en[1]).atan2(ex[0] - en[0]).to_degrees(), "deg", "endocanthion_l", "exocanthion_l", "the angle of the line through the two corners in the front view, the outer corner above positive", (en, ex));
    put("eye drop", se[1] - pl[1], "m", "sellion", "pupil_l", "the sellion's height over the pupil's", (pl, [pl[0], se[1], pl[2]]));
    put("eye set", se[2] - pl[2], "m", "sellion", "pupil_l", "the sellion's depth before the pupil's", (pl, [pl[0], pl[1], se[2]]));
    put("eye radius", ball.sphere.radius, "m", "the eyeball's sphere", "", "step 8's sphere", (ball.sphere.centre, add(ball.sphere.centre, [0.0, ball.sphere.radius, 0.0])));
    let (et, eb, er, eo) = (g("ear_top_l")?, g("ear_bottom_l")?, g("ear_back_l")?, g("ear_out_l")?);
    put("ear length", dist(et, eb), "m", "ear_top_l", "ear_bottom_l", "top to bottom, straight", (eb, et));
    put("ear breadth", tr[2] - er[2], "m", "ear_back_l", "tragion_l", "the rearmost point to the tragion's depth", (er, [er[0], er[1], tr[2]]));
    put("ear tilt", (eb[2] - et[2]).atan2(et[1] - eb[1]).to_degrees(), "deg", "ear_bottom_l", "ear_top_l", "the long axis (bottom to top) from the vertical in the side view, the top leaning back positive", (eb, et));
    let b = &ins.ear_box;
    let root = (0..p.r.skin)
        .filter(|&v| {
            let q = p.r.pos[v as usize];
            q[2] < b[4] && q[2] >= b[4] - 0.003 && q[1] >= b[2] && q[1] <= b[3] && q[0] > 0.0
        })
        .max_by(|&a, &c| s.dense.pos[a as usize][0].total_cmp(&s.dense.pos[c as usize][0]))
        .ok_or("no skin just behind the ear's box")?;
    let rq = s.dense.pos[root as usize];
    put("ear protrusion", eo[0] - rq[0], "m", "ear_out_l", "the skull behind the ear's root", "the most lateral point's x beyond the skull's at the ear's rear root (the greatest x of the skin within 3 mm behind the ear's box: an ESTIMATE of where the root is)", (eo, [rq[0], eo[1], eo[2]]));
    let go = g("gonion_l")?;
    put("jaw breadth", 2.0 * go[0], "m", "gonion_l", "its mirror image", "gonion to gonion (by inspection; the right one the left's mirror image)", (go, mirror(go)));
    for n in &out {
        let v = if n.unit == "m" { format!("{:.2} mm", n.value * 1e3) } else { format!("{:.2} deg", n.value) };
        log.say(format!("  {:<26} {v:>12}   {} to {}: {}", n.name, n.from, n.to, n.how));
    }
    let (mi, mo) = (g("margin_inner_l")?, g("margin_outer_l")?);
    log.say(format!(
        "  (refused: the eye's opening between the margin's ends would read {:.2} mm and its tilt {:.2} deg; the text expects 23.9 and -0.7)",
        (mo[0] - mi[0]).hypot(mo[1] - mi[1]) * 1e3,
        (mo[1] - mi[1]).atan2(mo[0] - mi[0]).to_degrees()
    ));
    Ok(out)
}
