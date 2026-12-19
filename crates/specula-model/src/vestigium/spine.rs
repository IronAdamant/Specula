//! Dimensionless, scale-invariant traced cross-section spines (`specula.trace.v1`) with
//! Fritsch-Butland shape-preserving monotone cubic interpolation along arc-length `s in [0, 1]`.

use specula_core::Json;

use super::{HarmonicProfile, MAX_HARMONICS, MAX_SPINE_STATIONS, TRACE_FORMAT};

/// One traced cross-section station along a normalized spine `s in [0, 1]`.
///
/// All linear dimensions (`off_u`, `off_v`, `half_u`, `half_v`) are dimensionless shares of the
/// spine's total arc length `L` so a traced spine scales cleanly to any creature or prop size.
#[derive(Clone, Debug, PartialEq)]
pub struct SpineStation {
    /// Normalized arc-length fraction `s in [0, 1]`.
    pub s: f64,
    /// Cross-section box center offset along frame `u`, as a share of spine length `L`.
    pub off_u: f64,
    /// Cross-section box center offset along frame `v`, as a share of spine length `L`.
    pub off_v: f64,
    /// Half-extent along frame `u`, as a share of spine length `L`.
    pub half_u: f64,
    /// Half-extent along frame `v`, as a share of spine length `L`.
    pub half_v: f64,
    /// Polar harmonic profile `rho(theta)` (`theta = 0` along `+u`, turning toward `+v`).
    pub profile: HarmonicProfile,
}

/// A dimensionless, scale-invariant traced cross-section spine (`specula.trace.v1`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileSpine {
    pub name: String,
    pub symmetric: bool,
    pub order: usize,
    /// Named landmark positions along `s in [0, 1]` (e.g. `("withers", 0.72)`).
    pub landmarks: Vec<(String, f64)>,
    /// Monotonically rising stations along `s in [0, 1]`.
    pub stations: Vec<SpineStation>,
}

impl ProfileSpine {
    /// Validates station ordering, finiteness, and size limits.
    pub fn validate(&self) -> Result<(), String> {
        if self.stations.is_empty() || self.stations.len() > MAX_SPINE_STATIONS {
            return Err(format!(
                "profile spine '{}' must have 1..={MAX_SPINE_STATIONS} stations, got {}",
                self.name,
                self.stations.len()
            ));
        }
        if self.order > MAX_HARMONICS {
            return Err(format!("profile spine order {} exceeds max {MAX_HARMONICS}", self.order));
        }
        for (i, st) in self.stations.iter().enumerate() {
            if ![st.s, st.off_u, st.off_v, st.half_u, st.half_v].iter().all(|x| x.is_finite()) {
                return Err(format!("station {i} contains non-finite numbers"));
            }
            if st.half_u < 0.0 || st.half_v < 0.0 {
                return Err(format!("station {i} has negative half-extent"));
            }
            if i > 0 && st.s <= self.stations[i - 1].s {
                return Err(format!(
                    "station {i} s={} is not strictly greater than previous s={}",
                    st.s,
                    self.stations[i - 1].s
                ));
            }
        }
        Ok(())
    }

    /// Evaluates the spine at arc-length fraction `s` using shape-preserving Fritsch-Butland
    /// monotone cubic interpolation across stations (clamped flat outside the end stations).
    pub fn sample(&self, s: f64) -> SpineStation {
        let n = self.stations.len();
        if n == 0 {
            return SpineStation {
                s,
                off_u: 0.0,
                off_v: 0.0,
                half_u: 0.0,
                half_v: 0.0,
                profile: HarmonicProfile::unit(),
            };
        }
        if n == 1 || s <= self.stations[0].s {
            let mut st = self.stations[0].clone();
            st.s = s;
            return st;
        }
        if s >= self.stations[n - 1].s {
            let mut st = self.stations[n - 1].clone();
            st.s = s;
            return st;
        }
        let seg = self.stations.partition_point(|st| st.s <= s).saturating_sub(1).min(n - 2);
        let xs = |i: usize| self.stations[i].s;

        let off_u = monotone_cubic(&xs, &|i| self.stations[i].off_u, n, seg, s);
        let off_v = monotone_cubic(&xs, &|i| self.stations[i].off_v, n, seg, s);
        let half_u = monotone_cubic(&xs, &|i| self.stations[i].half_u, n, seg, s).max(0.0);
        let half_v = monotone_cubic(&xs, &|i| self.stations[i].half_v, n, seg, s).max(0.0);
        let a0 = monotone_cubic(&xs, &|i| self.stations[i].profile.a0, n, seg, s);

        let order = self.order;
        let mut a = Vec::with_capacity(order);
        let mut b = if self.symmetric { Vec::new() } else { Vec::with_capacity(order) };
        for k in 0..order {
            a.push(monotone_cubic(
                &xs,
                &|i| self.stations[i].profile.a.get(k).copied().unwrap_or(0.0),
                n,
                seg,
                s,
            ));
            if !self.symmetric {
                b.push(monotone_cubic(
                    &xs,
                    &|i| {
                        if self.stations[i].profile.symmetric {
                            0.0
                        } else {
                            self.stations[i].profile.b.get(k).copied().unwrap_or(0.0)
                        }
                    },
                    n,
                    seg,
                    s,
                ));
            }
        }
        SpineStation {
            s,
            off_u,
            off_v,
            half_u,
            half_v,
            profile: HarmonicProfile { a0, a, b, symmetric: self.symmetric },
        }
    }

    /// Smoothly blends two traced spines (`t = 0` -> `self`, `t = 1` -> `other`) by resampling
    /// both on a shared grid of `max(self.stations.len(), other.stations.len())` stations.
    pub fn blend(&self, other: &Self, t: f64) -> Self {
        let count = self.stations.len().max(other.stations.len()).max(2);
        let order = self.order.max(other.order);
        let symmetric = self.symmetric && other.symmetric;
        let inv = 1.0 / ((count - 1) as f64);
        let s_w = 1.0 - t;
        let mut stations = Vec::with_capacity(count);
        for i in 0..count {
            let f = (i as f64) * inv;
            let a = self.sample(f);
            let b = other.sample(f);
            stations.push(SpineStation {
                s: f,
                off_u: s_w * a.off_u + t * b.off_u,
                off_v: s_w * a.off_v + t * b.off_v,
                half_u: s_w * a.half_u + t * b.half_u,
                half_v: s_w * a.half_v + t * b.half_v,
                profile: a.profile.blend(&b.profile, t),
            });
        }
        Self {
            name: format!("{}_{}", self.name, other.name),
            symmetric,
            order,
            landmarks: self.landmarks.clone(),
            stations,
        }
    }

    /// Serializes to `specula.trace.v1` JSON.
    pub fn to_json(&self) -> Json {
        let landmarks = Json::arr(self.landmarks.iter().map(|(k, v)| {
            Json::obj([("name", Json::from(k.as_str())), ("s", Json::from(*v))])
        }));
        let stations = Json::arr(self.stations.iter().map(|st| {
            Json::obj([
                ("s", Json::from(st.s)),
                ("off_u", Json::from(st.off_u)),
                ("off_v", Json::from(st.off_v)),
                ("half_u", Json::from(st.half_u)),
                ("half_v", Json::from(st.half_v)),
                ("harmonics", Json::arr(st.profile.to_compact_vec().into_iter().map(Json::from))),
            ])
        }));
        Json::obj([
            ("format", Json::from(TRACE_FORMAT)),
            ("name", Json::from(self.name.as_str())),
            ("symmetric", Json::from(self.symmetric)),
            ("order", Json::from(self.order)),
            ("landmarks", landmarks),
            ("stations", stations),
        ])
    }

    /// Deserializes from `specula.trace.v1` JSON.
    pub fn from_json(j: &Json) -> Result<Self, String> {
        let fmt = j.get("format").and_then(Json::as_str).unwrap_or("");
        if fmt != TRACE_FORMAT {
            return Err(format!("expected format '{TRACE_FORMAT}', got '{fmt}'"));
        }
        let name = j.get("name").and_then(Json::as_str).unwrap_or("unnamed").to_owned();
        let symmetric = j.get("symmetric").and_then(Json::as_bool).unwrap_or(true);
        let order = j.get("order").and_then(Json::as_u64).unwrap_or(0) as usize;
        if order > MAX_HARMONICS {
            return Err(format!("order {order} exceeds max {MAX_HARMONICS}"));
        }
        let mut landmarks = Vec::new();
        if let Some(arr) = j.get("landmarks").and_then(Json::as_array) {
            for item in arr {
                let Some(lname) = item.get("name").and_then(Json::as_str) else {
                    return Err("landmark missing string 'name'".to_owned());
                };
                let Some(ls) = item.get("s").and_then(Json::as_f64) else {
                    return Err(format!("landmark '{lname}' missing numeric 's'"));
                };
                landmarks.push((lname.to_owned(), ls));
            }
        }
        let st_arr = j
            .get("stations")
            .and_then(Json::as_array)
            .ok_or_else(|| "profile spine missing 'stations' array".to_owned())?;
        let mut stations = Vec::with_capacity(st_arr.len());
        for (idx, sv) in st_arr.iter().enumerate() {
            let req = |k: &str| -> Result<f64, String> {
                sv.get(k)
                    .and_then(Json::as_f64)
                    .ok_or_else(|| format!("stations[{idx}] missing numeric '{k}'"))
            };
            let profile = match sv.get("harmonics") {
                None | Some(Json::Null) => HarmonicProfile::unit(),
                Some(hv) => HarmonicProfile::from_json(hv, symmetric)?,
            };
            stations.push(SpineStation {
                s: req("s")?,
                off_u: req("off_u")?,
                off_v: req("off_v")?,
                half_u: req("half_u")?,
                half_v: req("half_v")?,
                profile,
            });
        }
        let spine = Self { name, symmetric, order, landmarks, stations };
        spine.validate()?;
        Ok(spine)
    }
}

/// Fritsch-Butland weighted harmonic-mean slope at knot `i`, with shape-preserving 3-point end
/// slopes (identical mathematical family to `homo::vestigium::knot_slope`).
fn fritsch_butland_slope(x: &dyn Fn(usize) -> f64, y: &dyn Fn(usize) -> f64, n: usize, i: usize) -> f64 {
    if n < 2 {
        return 0.0;
    }
    let h = |j: usize| x(j + 1) - x(j);
    let s = |j: usize| (y(j + 1) - y(j)) / h(j);
    if n == 2 {
        return s(0);
    }
    let end = |h0: f64, h1: f64, s0: f64, s1: f64| {
        let m = ((2.0 * h0 + h1) * s0 - h0 * s1) / (h0 + h1);
        if m * s0 <= 0.0 {
            0.0
        } else if s0 * s1 < 0.0 && m.abs() > 3.0 * s0.abs() {
            3.0 * s0
        } else {
            m
        }
    };
    if i == 0 {
        return end(h(0), h(1), s(0), s(1));
    }
    if i == n - 1 {
        return end(h(n - 2), h(n - 3), s(n - 2), s(n - 3));
    }
    let (h0, h1) = (h(i - 1), h(i));
    let (s0, s1) = (s(i - 1), s(i));
    if s0 * s1 <= 0.0 {
        return 0.0;
    }
    let w1 = 2.0 * h1 + h0;
    let w2 = h1 + 2.0 * h0;
    (w1 + w2) / (w1 / s0 + w2 / s1)
}

/// Evaluates the Fritsch-Butland monotone Hermite cubic on segment `[seg, seg + 1]`.
fn monotone_cubic(
    x: &dyn Fn(usize) -> f64,
    y: &dyn Fn(usize) -> f64,
    n: usize,
    seg: usize,
    q: f64,
) -> f64 {
    let (x0, x1) = (x(seg), x(seg + 1));
    let dx = x1 - x0;
    if dx <= 1e-18 {
        return y(seg);
    }
    let t = ((q - x0) / dx).clamp(0.0, 1.0);
    let t2 = t * t;
    let t3 = t2 * t;
    let m0 = fritsch_butland_slope(x, y, n, seg);
    let m1 = fritsch_butland_slope(x, y, n, seg + 1);
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    h00 * y(seg) + h10 * dx * m0 + h01 * y(seg + 1) + h11 * dx * m1
}
