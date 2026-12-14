//! `shape2d` items resolved by form name (`specula-formae`).
//!
//! Kept separate from `formae_tools.rs` so stripped shipping runtimes without the `agent` feature
//! can still load and build 2D shapes that reference forms by name in [`crate::two_d`].

use crate::world_parse::check_keys;
use specula_core::Json;
use specula_formae::{self as formae, draw, slice, Built, Error, Found, Kind, Spec};

/// The most faces a solid may have to be drawn.
pub const MAX_DRAW_FACES: u64 = 4_096;
/// The most points a solid in a `shape2d` item may have.
pub const MAX_ITEM_SOLID_POINTS: u64 = 4_096;
/// The most layers a `shape2d` item cuts a solid into.
pub const MAX_ITEM_LAYERS: u32 = 64;
/// The most parameters given in `args`, and a word's length.
pub const MAX_ARGS: usize = 16;
pub const MAX_WORD: usize = 64;

/// What the 2D world draws of an item by name: rings (closed: filled and stroked; open: a curve,
/// stroked only), with a shade in 0..1 for the drawn faces and layers of a solid (`None`: the
/// item's own colour).
pub struct Piece {
    pub rings: Vec<Vec<[f32; 2]>>,
    pub closed: bool,
    pub shade: Option<f32>,
}

/// An item's canonical fields, in order.
pub(crate) type Canon = Vec<(&'static str, Json)>;

pub(crate) fn refusal(e: &Error) -> String {
    format!("{e} (code {})", e.code())
}

/// A word looked up as `kind` (or any kind), with the nearest names when it is none.
pub(crate) fn look_up(word: &str, kind: Option<Kind>) -> Result<Found, String> {
    formae::find(word, kind).map_err(|e| match e {
        Error::Ambiguous { .. } => format!("'{word}' names more than one kind of form: say which ({e})"),
        _ => {
            let near = formae::nearest(word, kind);
            #[cfg(feature = "agent")]
            let kinds = {
                let names: Vec<String> = crate::catalog_names::nearest(word, &[&crate::catalog_names::Kinds], 3).into_iter().map(|n| n.name).collect();
                if names.is_empty() {
                    String::new()
                } else {
                    format!("; kinds of the sample assets near it: {} (exemplar_get)", names.join(", "))
                }
            };
            #[cfg(not(feature = "agent"))]
            let kinds = String::new();
            format!(
                "no form is called '{word}'{}{kinds} (formae_list has them all)",
                if near.is_empty() { String::new() } else { format!(": nearest {}", near.join(", ")) }
            )
        }
    })
}

/// `args`: an object of the form's parameters, numbers; an unknown one is refused with the list.
pub(crate) fn given(found: &Found, v: Option<&Json>, what: &str) -> Result<Vec<(&'static str, f64)>, String> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let o = v.as_object().ok_or_else(|| format!("'{what}.args' must be an object of the form's parameters: {{name: number}}"))?;
    if o.len() > MAX_ARGS {
        return Err(format!("'{what}.args' has {} parameters; at most {MAX_ARGS}", o.len()));
    }
    let params = formae::params_of(found);
    let mut out = Vec::new();
    for (k, x) in o {
        let Some(p) = params.iter().find(|p| p.name == k) else {
            let e = Error::UnknownParam { form: found.name(), param: k.clone(), takes: params.iter().map(|p| p.name).collect() };
            return Err(format!("'{what}.args.{k}': {}", refusal(&e)));
        };
        let x = x.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("'{what}.args.{k}' must be a number"))?;
        out.push((p.name, x));
    }
    Ok(out)
}

/// The detail asked for (the library's range), or the default.
pub(crate) fn detail_of(v: Option<&Json>, what: &str) -> Result<u32, String> {
    match v.filter(|v| !v.is_null()) {
        None => Ok(formae::DETAIL_DEFAULT),
        Some(d) => d
            .as_u64()
            .filter(|d| (u64::from(formae::DETAIL_MIN)..=u64::from(formae::DETAIL_MAX)).contains(d))
            .map(|d| d as u32)
            .ok_or_else(|| format!("'{what}.detail' must be a whole number from {} to {}", formae::DETAIL_MIN, formae::DETAIL_MAX)),
    }
}

/// The canonical `args`: the given parameters in the form's own order.
pub(crate) fn args_json(found: &Found, given: &[(&'static str, f64)]) -> Json {
    Json::obj(formae::params_of(found).iter().filter_map(|p| given.iter().find(|g| g.0 == p.name).map(|g| (p.name, Json::from(g.1)))))
}

pub(crate) fn view_names() -> Vec<&'static str> {
    draw::views().iter().map(|v| v.name).collect()
}

/// A `shape2d` item by name (`two_d`): its pieces, and its canonical fields.
pub(crate) fn items(item: &Json, what: &str, budget: &mut usize) -> Result<(Vec<Piece>, Canon), String> {
    let solid = item.get("solid").is_some();
    let key = if solid { "solid" } else { "form" };
    let word = item.get(key).and_then(Json::as_str).filter(|w| w.len() <= MAX_WORD).ok_or_else(|| format!("'{what}.{key}' must be a form's name (at most {MAX_WORD} bytes)"))?;
    let found = if solid {
        look_up(word, Some(Kind::Solid))
    } else {
        formae::find(word, Some(Kind::Plane))
            .or_else(|_| formae::find(word, Some(Kind::Curve)))
            .map_err(|_| look_up(word, None).err().unwrap_or_else(|| format!("'{word}' is a solid: use 'solid', drawn in a view or in layers")))
    }
    .map_err(|e| format!("'{what}.{key}': {e}"))?;
    let given = given(&found, item.get("args"), what)?;
    let spec = Spec::of(found, &given).map_err(|e| format!("'{what}.args': {}", refusal(&e)))?;
    let detail = detail_of(item.get("detail"), what)?;
    let at = match item.get("at") {
        None => [0.0, 0.0],
        Some(a) => {
            let v: Vec<f64> = a.as_array().map(|a| a.iter().filter_map(Json::as_f64).collect()).unwrap_or_default();
            if v.len() != 2 || v.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
                return Err(format!("'{what}.at' must be [x, y], within ±1e6"));
            }
            [v[0], v[1]]
        }
    };
    let scale = match item.get("scale") {
        None => 1.0,
        Some(s) => s.as_f64().filter(|s| *s > 0.0 && *s <= 1e4).ok_or_else(|| format!("'{what}.scale' must be a number in (0, 10000]"))?,
    };
    let rotate = match item.get("rotate") {
        None => 0.0,
        Some(r) => r.as_f64().filter(|r| r.abs() <= 3600.0).ok_or_else(|| format!("'{what}.rotate' must be degrees within ±3600"))?,
    };
    if solid && item.get("rotate").is_some() {
        return Err(format!("'{what}.rotate' turns a plane figure; a solid is turned by its 'view'"));
    }
    let (sin, cos) = specula_core::dmath::sin_cos_f64(rotate.to_radians());
    let place = |p: [f64; 2]| -> Result<[f32; 2], String> {
        let (x, y) = (scale * (p[0] * cos - p[1] * sin) + at[0], scale * (p[0] * sin + p[1] * cos) + at[1]);
        if !(x.is_finite() && y.is_finite() && x.abs() <= 1e6 && y.abs() <= 1e6) {
            return Err(format!("'{what}': a point of '{word}' falls at ({x}, {y}), outside ±1e6"));
        }
        Ok([x as f32, y as f32])
    };
    let take = |budget: &mut usize, n: u64| -> Result<(), String> {
        if n > *budget as u64 {
            return Err(format!("'{what}': '{word}' at detail {detail} makes {n} points, and the shape has {} of its {} left: a lower detail", *budget, crate::two_d::MAX_SHAPE_INPUT));
        }
        *budget -= n as usize;
        Ok(())
    };
    let mut canon: Vec<(&'static str, Json)> = vec![(key, Json::from(spec.name()))];
    if !given.is_empty() {
        canon.push(("args", args_json(&found, &given)));
    }
    if detail != formae::DETAIL_DEFAULT {
        canon.push(("detail", Json::from(detail)));
    }
    let mut pieces = Vec::new();
    if !solid {
        let count = spec.count(detail).map_err(|e| format!("'{what}': {}", refusal(&e)))?;
        take(budget, count.points)?;
        match spec.build(detail).map_err(|e| format!("'{what}': {}", refusal(&e)))? {
            Built::Outline(o) => pieces.push(Piece { rings: o.rings.iter().map(|r| r.iter().map(|p| place(*p)).collect()).collect::<Result<_, _>>()?, closed: true, shade: None }),
            Built::Curve(c) => {
                let mut ring: Vec<[f32; 2]> = c.points.iter().map(|p| place(*p)).collect::<Result<_, _>>()?;
                if c.closed {
                    ring.push(ring[0]);
                }
                pieces.push(Piece { rings: vec![ring], closed: false, shade: None });
            }
            _ => return Err(format!("'{what}.form': '{word}' does not build to a plane figure or a curve")),
        }
        if rotate != 0.0 {
            canon.push(("rotate", Json::from(rotate)));
        }
    } else {
        if item.get("view").is_some() == item.get("layers").is_some() {
            return Err(format!("'{what}': a solid in the 2D world is drawn in a 'view' ({}) or cut into 'layers' ({{count, axis, step}}): one of them", view_names().join(", ")));
        }
        let count = spec.count(detail).map_err(|e| format!("'{what}': {}", refusal(&e)))?;
        if count.points > MAX_ITEM_SOLID_POINTS || count.parts > MAX_DRAW_FACES {
            return Err(format!(
                "'{what}': '{word}' at detail {detail} has {} points and {} faces; a solid in the 2D world has at most {MAX_ITEM_SOLID_POINTS} points and {MAX_DRAW_FACES} faces: a lower detail",
                count.points, count.parts
            ));
        }
        let Built::Mesh(mesh) = spec.build(detail).map_err(|e| format!("'{what}': {}", refusal(&e)))? else {
            return Err(format!("'{what}.solid': '{word}' does not build to a solid"));
        };
        match (item.get("view"), item.get("layers")) {
            (Some(v), None) => {
                let name = v.as_str().filter(|n| n.len() <= MAX_WORD).unwrap_or("");
                let view = draw::view(name).ok_or_else(|| format!("'{what}.view' must be one of {}", view_names().join(", ")))?;
                let drawing = draw::draw(&mesh, view.projection).map_err(|e| format!("'{what}': {}", refusal(&e)))?;
                take(budget, drawing.polygons.iter().map(|p| p.points.len() as u64).sum())?;
                for p in &drawing.polygons {
                    pieces.push(Piece { rings: vec![p.points.iter().map(|q| place(*q)).collect::<Result<_, _>>()?], closed: true, shade: Some(p.shade as f32) });
                }
                canon.push(("view", Json::from(view.name)));
            }
            (None, Some(l)) => {
                check_keys(l, &format!("{what}.layers"), &[&["count", "axis", "step"]])?;
                let count = l.get("count").and_then(Json::as_u64).filter(|c| (1..=u64::from(MAX_ITEM_LAYERS)).contains(c)).ok_or_else(|| format!("'{what}.layers.count' must be 1..{MAX_ITEM_LAYERS}"))? as u32;
                let axis_name = l.get("axis").map_or(Some("y"), Json::as_str).unwrap_or("");
                let axis = match axis_name {
                    "x" => slice::Axis::X,
                    "y" => slice::Axis::Y,
                    "z" => slice::Axis::Z,
                    _ => return Err(format!("'{what}.layers.axis' must be x, y or z")),
                };
                let step = match l.get("step") {
                    None => [0.0, 0.0],
                    Some(s) => {
                        let v: Vec<f64> = s.as_array().map(|a| a.iter().filter_map(Json::as_f64).collect()).unwrap_or_default();
                        if v.len() != 2 || v.iter().any(|x| !x.is_finite() || x.abs() > 1e4) {
                            return Err(format!("'{what}.layers.step' must be [dx, dy], each within ±10000: how far each layer is drawn from the one under it"));
                        }
                        [v[0], v[1]]
                    }
                };
                let cuts = slice::layers(&mesh, axis, count).map_err(|e| format!("'{what}': {}", refusal(&e)))?;
                take(budget, cuts.iter().flat_map(|c| &c.rings).map(|r| r.len() as u64).sum())?;
                for (k, cut) in cuts.iter().enumerate() {
                    let shift = [step[0] * k as f64 / scale, step[1] * k as f64 / scale];
                    let shade = 0.55 + 0.45 * (k as f32 + 1.0) / count as f32;
                    for region in &cut.regions {
                        let rings = region.rings.iter().map(|r| r.iter().map(|p| place([p[0] + shift[0], p[1] + shift[1]])).collect()).collect::<Result<_, _>>()?;
                        pieces.push(Piece { rings, closed: true, shade: Some(shade) });
                    }
                }
                let mut lj: Vec<(&'static str, Json)> = vec![("count", Json::from(count)), ("axis", Json::from(axis_name))];
                if step != [0.0, 0.0] {
                    lj.push(("step", Json::arr(step.map(Json::from))));
                }
                canon.push(("layers", Json::obj(lj)));
            }
            _ => return Err(format!("'{what}': a solid in the 2D world is drawn in a 'view' ({}) or cut into 'layers' ({{count, axis, step}}): one of them", view_names().join(", "))),
        }
    }
    if at != [0.0, 0.0] {
        canon.push(("at", Json::arr(at.map(Json::from))));
    }
    if scale != 1.0 {
        canon.push(("scale", Json::from(scale)));
    }
    Ok((pieces, canon))
}
