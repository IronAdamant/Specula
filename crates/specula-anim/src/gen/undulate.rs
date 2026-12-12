//! Travelling-wave undulation generator (`"kind": "undulate"`).
//!
//! Drives a bone chain (spine / body segments) with an anterior-to-posterior travelling wave
//! preserving exact rest segment lengths:
//!
//! - **Swimming modes** (`docs/research/library/C5-fish-snakes.md` §1, Di Santo et al. 2021,
//!   Tytell & Lauder 2004, Dewar & Graham 1994): `anguilliform`, `subcarangiform`,
//!   `carangiform`, `thunniform` — distinct wavelength ratios and tailward-growing amplitude
//!   envelopes, with optional head counter-stabilisation, body roll, and secondary fin sculling.
//! - **Terrestrial snake ground gaits** (`C5-fish-snakes.md` §3, Jayne 2020, Hu et al. 2009,
//!   Marvi & Hu 2012, Marvi et al. 2013, Marvi et al. 2014): `lateral_undulation`, `concertina`,
//!   `sidewinding` (two orthogonal waves with `1.51 rad` vertical phase offset and `33°` oblique
//!   carriage), and `rectilinear` (low-lateral ventral lift/peristaltic wave) — all aligned to
//!   the rest ground plane so no segment penetrates below `rest_y`.

use specula_core::dmath;

use super::{
    apply_wobbles, axis_vec, bone_of, child_of, cos_turns, err, math3, opt_bone, qaxis, qconj,
    qframe, qmul, qnorm, qrot, req_bone, sin_turns, AnimError, AnimErrorCode, Body, Frame,
    LoopMode, Obj, Out, Skeleton, V3,
};

/// Most bones an `undulate` chain may drive.
pub const MAX_UNDULATE_CHAIN: usize = 32;
/// Most secondary fin oscillators in one `undulate` spec.
pub const MAX_FINS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UndulateMode {
    Anguilliform,
    Subcarangiform,
    Carangiform,
    Thunniform,
    LateralUndulation,
    Concertina,
    Sidewinding,
    Rectilinear,
}

impl UndulateMode {
    fn parse(s: &str, path: &str) -> Result<Self, AnimError> {
        match s {
            "anguilliform" => Ok(Self::Anguilliform),
            "subcarangiform" => Ok(Self::Subcarangiform),
            "carangiform" => Ok(Self::Carangiform),
            "thunniform" => Ok(Self::Thunniform),
            "lateral_undulation" => Ok(Self::LateralUndulation),
            "concertina" => Ok(Self::Concertina),
            "sidewinding" => Ok(Self::Sidewinding),
            "rectilinear" => Ok(Self::Rectilinear),
            other => Err(err(
                path,
                AnimErrorCode::UnknownName,
                format!(
                    "unknown undulate mode '{other}' (anguilliform, subcarangiform, carangiform, thunniform, lateral_undulation, concertina, sidewinding, rectilinear)"
                ),
            )),
        }
    }

    fn is_ground(self) -> bool {
        matches!(
            self,
            Self::LateralUndulation | Self::Concertina | Self::Sidewinding | Self::Rectilinear
        )
    }

    /// Default body wavelength as a fraction of chain length `L` (C5 §1 & §3).
    fn default_wavelength(self) -> f32 {
        match self {
            Self::Anguilliform => 0.60,      // Tytell & Lauder 2004 eel 0.604 L
            Self::Subcarangiform => 0.95,    // Di Santo 2021 median 0.93 L, trout 1.00 L
            Self::Carangiform => 1.00,       // Di Santo 2021 mackerel 0.96 L / trout 1.00 L
            Self::Thunniform => 1.18,        // Di Santo 2021 median 1.14 L, tuna 1.17 L
            Self::LateralUndulation => 0.42, // Hu et al. 2009: 0.40 ± 0.1 L
            Self::Concertina => 0.36,        // Tight S-coils along anchored zone
            Self::Sidewinding => 0.55,       // Marvi et al. 2014: ~1.8 waves / 2 contacts
            Self::Rectilinear => 0.45,       // Marvi et al. 2013 ventral wave
        }
    }

    /// Default tail/peak lateral half-excursion as a fraction of chain length `L` (C5 §1 & §3).
    fn default_amplitude(self) -> f32 {
        match self {
            Self::Anguilliform => 0.08,      // Tytell & Lauder 2004: 0.0693 L; DS3 eel 0.079 L
            Self::Subcarangiform => 0.10,    // DS3 Salmo trutta half-p2p 0.12 L
            Self::Carangiform => 0.09,       // Di Santo 2021 median half-p2p 0.09 L
            Self::Thunniform => 0.09,        // DS3 Thunnus 0.089 L / Squalus 0.097 L
            Self::LateralUndulation => 0.10, // Hu et al. 2009: 0.10 ± 0.03 L
            Self::Concertina => 0.11,        // Coil half-width
            Self::Sidewinding => 0.12,       // Broad oblique arches
            Self::Rectilinear => 0.004,      // Marvi et al. 2013: <= 0.01 L lateral
        }
    }

    /// Default forward travel per wave cycle in body lengths `L` (C5 §1 slip & §3 speeds).
    fn default_advance_bl(self, wavelength: f32) -> f32 {
        match self {
            Self::Anguilliform => 0.72 * wavelength,   // slip 0.731
            Self::Subcarangiform => 0.70 * wavelength, // typical subcarangiform slip
            Self::Carangiform => 0.72 * wavelength,
            Self::Thunniform => 0.76 * wavelength,
            Self::LateralUndulation => 0.22, // Hu et al. 2009: 0.22 ± 0.08 L/period
            Self::Concertina => 0.12,        // Marvi & Hu 2012: 0.05-0.17 L/period
            Self::Sidewinding => 0.28,       // Oblique track advance
            Self::Rectilinear => 0.10,       // Marvi et al. 2013: 0.02-0.07 L/s
        }
    }

    /// Default head yaw counter-stabilisation fraction (`0..=1`).
    fn default_head_stabilize(self) -> f32 {
        match self {
            Self::Thunniform => 0.90,
            Self::Carangiform | Self::Subcarangiform => 0.80,
            Self::Anguilliform | Self::LateralUndulation => 0.65,
            Self::Concertina | Self::Sidewinding => 0.50,
            Self::Rectilinear => 0.85,
        }
    }

    /// Dimensionless lateral amplitude envelope `e(s) in [0, 1]` from anterior (`s = 0`) to
    /// posterior (`s = 1`), normalised to `1.0` at the peak (tail for swimmers, midbody for snakes).
    fn envelope(self, s: f32) -> f32 {
        let s = s.clamp(0.0, 1.0);
        match self {
            // Tytell & Lauder 2004 exponential tailward growth (DS3 eel: 0.19, 0.39, 1.0).
            Self::Anguilliform => dmath::exp(1.75 * (s - 1.0)),
            // Di Santo 2021 DS3 Salmo trutta (head 0.25, mid 0.39, tail 1.0) softened anteriorly.
            Self::Subcarangiform => 0.14 + 0.14 * s + 0.72 * s * s,
            // Carangiform: stiffer anterior third, wave concentrated in posterior half.
            Self::Carangiform => 0.08 + 0.12 * s + 0.80 * s * s * s.sqrt(),
            // Thunniform: anterior 60% rigid, sharp crescent caudal sweep in rear third.
            Self::Thunniform => {
                let s2 = s * s;
                0.05 + 0.05 * s + 0.90 * s2 * s2
            }
            // Snakes: nearly uniform amplitude along the full track, slight taper at snout/tail.
            Self::LateralUndulation | Self::Sidewinding => 0.78 + 0.22 * sin_turns(0.5 * s),
            Self::Concertina => 0.70 + 0.30 * sin_turns(0.5 * s),
            Self::Rectilinear => 0.50 + 0.50 * sin_turns(0.5 * s),
        }
    }
}

struct FinOsc {
    bone: usize,
    axis: usize,
    deg: f32,
    phase: f32,
    cycles: f32,
}

fn parse_chain(o: &mut Obj, skel: &Skeleton, body: &Body) -> Result<Vec<usize>, AnimError> {
    let mut chain = Vec::new();
    if let Some(items) = o.arr("chain")? {
        let base = o.at("chain");
        if items.len() < 2 {
            return Err(err(&base, AnimErrorCode::OutOfRange, "an undulate chain needs at least 2 bones"));
        }
        if items.len() > MAX_UNDULATE_CHAIN {
            return Err(err(
                &base,
                AnimErrorCode::Limit,
                format!("{} bones in chain; at most {MAX_UNDULATE_CHAIN}", items.len()),
            )
            .with_numbers(items.len() as f64, MAX_UNDULATE_CHAIN as f64));
        }
        for (i, v) in items.iter().enumerate() {
            let p = format!("{base}[{i}]");
            let name = v.as_str().ok_or_else(|| err(&p, AnimErrorCode::WrongType, "a bone name"))?;
            let b = bone_of(skel, name, &p)?;
            if chain.contains(&b) {
                return Err(err(&p, AnimErrorCode::Duplicate, "bone listed twice in chain"));
            }
            if let Some(&prev) = chain.last() {
                child_of(skel, b, prev, &p)?;
            }
            chain.push(b);
        }
    } else if body.spine.len() >= 2 {
        for &b in &body.spine {
            if let Some(&prev) = chain.last() {
                child_of(skel, b, prev, "spine")?;
            }
            chain.push(b);
        }
    } else {
        return Err(err(
            "chain",
            AnimErrorCode::MissingField,
            "undulate needs a \"chain\" of 2..=32 consecutive child bones (or \"spine\" with >= 2 bones)",
        ));
    }
    Ok(chain)
}

fn parse_fins(o: &mut Obj, skel: &Skeleton, default_cycles: f32, looping: bool) -> Result<Vec<FinOsc>, AnimError> {
    let mut fins = Vec::new();
    let Some(items) = o.arr("fins")? else {
        return Ok(fins);
    };
    let base = o.at("fins");
    if items.len() > MAX_FINS {
        return Err(err(&base, AnimErrorCode::Limit, format!("{} fins; at most {MAX_FINS}", items.len()))
            .with_numbers(items.len() as f64, MAX_FINS as f64));
    }
    for (i, v) in items.iter().enumerate() {
        let p = format!("{base}[{i}]");
        let mut fo = Obj::new(v, &p, "a fin oscillator")?;
        let bone = req_bone(&mut fo, "bone", skel)?;
        let axis = match fo.str("axis")? {
            None | Some("y") => 1,
            Some("x") => 0,
            Some("z") => 2,
            Some(other) => {
                return Err(err(&fo.at("axis"), AnimErrorCode::UnknownName, format!("axis '{other}' (x, y or z)")))
            }
        };
        let deg = fo.num("deg", 14.0, -90.0, 90.0)?;
        let phase = fo.num("phase", 0.0, -1.0, 1.0)?;
        let cycles = fo.num("cycles", default_cycles, 0.0, 32.0)?;
        if looping && cycles != dmath::round(cycles) {
            return Err(err(
                &fo.at("cycles"),
                AnimErrorCode::OutOfRange,
                "a looping clip's fin oscillation needs a whole number of cycles",
            ));
        }
        fo.finish("bone, axis, deg, phase, cycles")?;
        fins.push(FinOsc { bone, axis, deg, phase, cycles });
    }
    Ok(fins)
}

pub(super) fn undulate(
    o: &mut Obj,
    skel: &Skeleton,
    body: &Body,
    times: &[f32],
    duration: f32,
    looping: bool,
) -> Result<Out, AnimError> {
    let mode = match o.str("mode")? {
        None => UndulateMode::Anguilliform,
        Some(s) => UndulateMode::parse(s, &o.at("mode"))?,
    };
    let chain = parse_chain(o, skel, body)?;
    let k = chain.len();

    // Rest node positions along the chain: H[0], H[1], ..., H[k-1], T[k-1].
    let mut rest_nodes: Vec<V3> = Vec::with_capacity(k + 1);
    for &b in &chain {
        rest_nodes.push(skel.heads[b]);
    }
    rest_nodes.push(skel.tails[chain[k - 1]]);

    let mut seg_vecs: Vec<V3> = Vec::with_capacity(k);
    let mut seg_lens: Vec<f32> = Vec::with_capacity(k);
    let mut cum_len: Vec<f32> = Vec::with_capacity(k + 1);
    cum_len.push(0.0);
    let mut total_len = 0.0f32;
    for i in 0..k {
        let v = math3::sub(rest_nodes[i + 1], rest_nodes[i]);
        let l = math3::length(v);
        if l < 1e-4 {
            return Err(err(
                "chain",
                AnimErrorCode::InvalidRig,
                format!("undulate chain segment '{}' has near-zero length", skel.names[chain[i]]),
            ));
        }
        seg_vecs.push(v);
        seg_lens.push(l);
        total_len += l;
        cum_len.push(total_len);
    }

    // Determine anterior (+Z) to posterior (-Z) orientation so the wave always travels head -> tail.
    let head_to_tail = rest_nodes[0][2] >= rest_nodes[k][2];
    let s_wave: Vec<f32> = cum_len
        .iter()
        .map(|&cl| {
            let frac = cl / total_len;
            if head_to_tail { frac } else { 1.0 - frac }
        })
        .collect();

    // Spine longitudinal axis (from node 0 toward node k) and horizontal lateral axis.
    let raw_axis = math3::sub(rest_nodes[k], rest_nodes[0]);
    let horiz_axis = [raw_axis[0], 0.0, raw_axis[2]];
    let axis = if math3::length(horiz_axis) > 1e-4 {
        math3::normalize(horiz_axis)
    } else {
        [0.0, 0.0, -1.0]
    };
    let lat = [axis[2], 0.0, -axis[0]]; // unit horizontal perpendicular to `axis`
    let up = [0.0f32, 1.0, 0.0];

    let wavelength = o.num("wavelength", mode.default_wavelength(), 0.15, 4.0)?;
    let amplitude = o.num("amplitude", mode.default_amplitude(), 0.0, 0.45)?;
    let cycles = o.num("cycles", 1.0, 0.0, 32.0)?;
    if looping && cycles != dmath::round(cycles) {
        return Err(err(
            &o.at("cycles"),
            AnimErrorCode::OutOfRange,
            "a looping undulate clip needs a whole number of cycles",
        ));
    }
    let roll_deg = o.num("roll", if mode.is_ground() { 0.0 } else { 5.0 }, -60.0, 60.0)?;
    let default_lift = match mode {
        UndulateMode::Sidewinding => 0.045,
        UndulateMode::Rectilinear => 0.010,
        _ => 0.0,
    };
    let lift_frac = o.num("lift", default_lift, 0.0, 0.25)?;
    // Marvi et al. 2014 (Science 346:224, C5 §3.5): vertical wave lags horizontal by 1.51 ± 0.17 rad.
    let vphase_rad = o.num("vertical_phase", 1.51, -core::f32::consts::TAU, core::f32::consts::TAU)?;
    let vphase_turns = vphase_rad / core::f32::consts::TAU;
    let default_heading = if mode == UndulateMode::Sidewinding { 33.0 } else { 0.0 };
    let heading_deg = o.num("heading", default_heading, -60.0, 60.0)?;
    let ground_align = match o.get("ground_align") {
        Some(v) => v.as_bool().ok_or_else(|| err(&o.at("ground_align"), AnimErrorCode::WrongType, "true or false"))?,
        None => mode.is_ground(),
    };
    let head_stabilize = o.num("head_stabilize", mode.default_head_stabilize(), 0.0, 1.0)?;
    let explicit_head = opt_bone(o, "head_bone", skel)?;
    let head_bone = explicit_head.or(body.head).filter(|b| !chain.contains(b));
    let distance = match o.get("distance") {
        Some(v) => super::num(v, &o.at("distance"), 0.0, 200.0)?,
        None => mode.default_advance_bl(wavelength) * total_len * cycles,
    };
    let fins = parse_fins(o, skel, cycles, looping)?;

    // Center of body for oblique sidewinding heading rotation.
    let mid_rest = [
        0.5 * (rest_nodes[0][0] + rest_nodes[k][0]),
        0.5 * (rest_nodes[0][1] + rest_nodes[k][1]),
        0.5 * (rest_nodes[0][2] + rest_nodes[k][2]),
    ];
    let q_heading = if heading_deg.abs() > 1e-4 { qaxis(up, heading_deg) } else { super::QID };

    let mut frames = Vec::with_capacity(times.len());
    for &t in times {
        let u = t / duration;
        let mut f = Frame::new(skel.len(), body.legs.len());

        // 1. Sample continuous lateral & vertical wave targets at every chain node.
        let mut x_raw = vec![0.0f32; k + 1];
        let mut y_raw = vec![0.0f32; k + 1];
        let mut peristalsis = vec![0.0f32; k];

        for i in 0..=k {
            let s = s_wave[i];
            let env = mode.envelope(s);
            let phase = s / wavelength - cycles * u;
            match mode {
                UndulateMode::Anguilliform
                | UndulateMode::Subcarangiform
                | UndulateMode::Carangiform
                | UndulateMode::Thunniform
                | UndulateMode::LateralUndulation => {
                    x_raw[i] = amplitude * total_len * env * sin_turns(phase);
                }
                UndulateMode::Concertina => {
                    // Alternating anchor-and-extend wave (Marvi & Hu 2012, C5 §3.3):
                    // anchored zone coils into high-amplitude S-loops while extending zone straightens.
                    let anchor = 0.20 + 0.80 * (0.5 - 0.5 * cos_turns(cycles * u - 0.85 * s));
                    let coil_phase = s / wavelength + 0.12 * sin_turns(cycles * u);
                    x_raw[i] = amplitude * total_len * env * anchor * sin_turns(coil_phase);
                }
                UndulateMode::Sidewinding => {
                    // Marvi et al. 2014 (C5 §3.5): orthogonal horizontal & vertical travelling waves
                    // offset by ~1.51 rad so lifted arches clear the ground while troughs form static contacts.
                    x_raw[i] = amplitude * total_len * env * sin_turns(phase);
                    let lift_wave = sin_turns(phase + vphase_turns);
                    let arch = lift_wave.max(0.0);
                    y_raw[i] = lift_frac * total_len * arch * arch;
                }
                UndulateMode::Rectilinear => {
                    // Marvi, Bridges & Hu 2013 (C5 §3.4): near-zero lateral sway; ventral rib wave
                    // keeps >= 50% of segments statically on ground while active wave ripples head->tail.
                    x_raw[i] = amplitude * total_len * env * sin_turns(phase);
                    let wave = sin_turns(phase);
                    let lifted = ((wave - 0.20) / 0.80).clamp(0.0, 1.0);
                    y_raw[i] = lift_frac * total_len * lifted * lifted;
                    if i < k {
                        peristalsis[i] = 0.035 * wave;
                    }
                }
            }
        }

        // 2. Integrate exact rigid-segment-length 3D centerline P[0..=k].
        let mut pts = vec![[0.0f32; 3]; k + 1];
        pts[0] = math3::add(
            rest_nodes[0],
            math3::add(math3::scale(lat, x_raw[0]), math3::scale(up, y_raw[0])),
        );
        for i in 0..k {
            let l = seg_lens[i];
            let rest_d = seg_vecs[i];
            let raw_dy = rest_d[1] + (y_raw[i + 1] - y_raw[i]);
            let dy_lim = 0.55 * l;
            let dy = raw_dy.clamp(-dy_lim, dy_lim);
            // Enforce ground-plane non-penetration for terrestrial snake gaits.
            let y_next = if ground_align {
                (pts[i][1] + dy).max(rest_nodes[i + 1][1])
            } else {
                pts[i][1] + dy
            };
            let dy = (y_next - pts[i][1]).clamp(-dy_lim, dy_lim);

            let dx_lim = ((0.94 * l) * (0.94 * l) - dy * dy).max(0.0).sqrt();
            let rest_lat = math3::dot(rest_d, lat);
            let dx = (rest_lat + (x_raw[i + 1] - x_raw[i])).clamp(-dx_lim, dx_lim);
            let dz = (l * l - dx * dx - dy * dy).max(0.0).sqrt();

            let step = math3::add(
                math3::add(math3::scale(lat, dx), math3::scale(up, dy)),
                math3::scale(axis, dz),
            );
            pts[i + 1] = math3::add(pts[i], step);
        }

        // 3. Re-center lateral recoil (and concertina longitudinal balance) around rest center.
        let mut mean_lat = 0.0f32;
        let mut mean_ax = 0.0f32;
        for i in 0..=k {
            let d = math3::sub(pts[i], rest_nodes[i]);
            mean_lat += math3::dot(d, lat);
            mean_ax += math3::dot(d, axis);
        }
        mean_lat /= (k + 1) as f32;
        mean_ax /= (k + 1) as f32;
        let ax_balance = if mode == UndulateMode::Concertina { 0.5 } else { 1.0 };
        let shift = math3::add(math3::scale(lat, -mean_lat), math3::scale(axis, -mean_ax * ax_balance));
        for p in &mut pts {
            *p = math3::add(*p, shift);
        }

        // Apply optional oblique carriage heading (sidewinding ~33° track angle) around body midpoint.
        if heading_deg.abs() > 1e-4 {
            for p in &mut pts {
                let rel = math3::sub(*p, mid_rest);
                *p = math3::add(mid_rest, qrot(q_heading, rel));
            }
        }

        // Final ground safety guarantee: never let any chain node drop below its rest height.
        if ground_align {
            let mut min_excess = 0.0f32;
            for i in 0..=k {
                let excess = pts[i][1] - rest_nodes[i][1];
                if excess < min_excess {
                    min_excess = excess;
                }
            }
            if min_excess < 0.0 {
                for p in &mut pts {
                    p[1] -= min_excess;
                }
            }
        }

        // 4. Convert centerline P[0..=k] into local rest-relative bone deltas.
        // Only chain[0] translates; child bones carry pure rotations so segment lengths never stretch.
        f.d[chain[0]].t = math3::sub(pts[0], rest_nodes[0]);
        let mut prev_q = super::QID;
        let mut chain_q = vec![super::QID; k];
        for i in 0..k {
            let want_v = math3::sub(pts[i + 1], pts[i]);
            let s_mid = 0.5 * (s_wave[i] + s_wave[i + 1]);
            let roll = if roll_deg.abs() > 1e-4 {
                let env = mode.envelope(s_mid);
                roll_deg * env * cos_turns(s_mid / wavelength - cycles * u)
            } else {
                0.0
            };
            let up_want = if roll.abs() > 1e-4 {
                qrot(qaxis(math3::normalize(want_v), roll), up)
            } else {
                up
            };
            let q_model = qframe(seg_vecs[i], up, want_v, up_want);
            chain_q[i] = q_model;
            if i == 0 {
                f.d[chain[0]].r = q_model;
            } else {
                f.d[chain[i]].r = qnorm(qmul(qconj(prev_q), q_model));
            }
            if mode == UndulateMode::Rectilinear && peristalsis[i].abs() > 1e-5 {
                let sx = 1.0 + peristalsis[i];
                let sy = 1.0 + 0.5 * peristalsis[i].max(0.0);
                f.scale(chain[i], [sx, sy, 1.0]);
            }
            prev_q = q_model;
        }

        // 5. Optional head counter-stabilisation: keeps gaze steady and prevents head pitch from
        // dipping into the ground during vertical-lift gaits such as sidewinding.
        if let Some(hb) = head_bone {
            let parent_q = skel.parents[hb]
                .and_then(|p| chain.iter().position(|&c| c == p as usize))
                .map_or(chain_q[0], |idx| chain_q[idx]);
            let fwd_p = qrot(parent_q, [0.0, 0.0, 1.0]);
            let yaw_p = dmath::atan2(fwd_p[0], fwd_p[2]).to_degrees();
            let yaw_want = yaw_p * (1.0 - head_stabilize);
            let q_head_world = qaxis(up, yaw_want);
            f.d[hb].r = qnorm(qmul(qconj(parent_q), q_head_world));
        }

        // 6. Optional secondary fin sculling (pectoral/pelvic/dorsal fins).
        for fin in &fins {
            let angle = fin.deg * sin_turns(fin.cycles * u + fin.phase);
            f.rot(fin.bone, qaxis(axis_vec(fin.axis), angle));
        }

        apply_wobbles(&mut f, body, u);
        frames.push(f);
    }

    Ok(Out {
        looping: LoopMode::Loop,
        distance,
        events: Vec::new(),
        curves: Vec::new(),
        frames,
        gait: None,
        off_ground: !mode.is_ground(),
    })
}
