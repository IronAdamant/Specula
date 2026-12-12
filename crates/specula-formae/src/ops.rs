//! Operators: solids made from any plane figure of the table with one ring (no holes).
//!
//! - [`prism_of`]: the figure raised straight up by a height (its outline's `(u, v)` is
//!   `(x, −z)`, so seen from above it is as drawn; it stands on `y = 0`).
//! - [`pyramid_of`]: the figure raised to an apex over its origin. The apex must see every edge
//!   of the figure from inside it (each edge turning counter-clockwise about the origin), or the
//!   pyramid's faces would fold through each other: refused as `apex_not_over_the_figure`
//!   otherwise, at the detail asked for (a curved figure is checked on its samples).
//! - [`revolve_of`]: the figure turned about the Y axis, moved out from it by an offset: the
//!   figure's `u` is the distance from the axis less the offset and its `v` the height (lifted
//!   so that it stands on `y = 0`). It must stay clear of the axis (every point at a positive
//!   distance), so it is a ring torus of that section (genus 1), or, through an angle under a
//!   full turn, a bend of one, capped.
//!
//! What they make is a [`Solid`]: counted before building, built (well made or refused as data,
//! as a table form's solid), measured in closed form where the figure's closed forms allow (a
//! prism's volume is its area times its height, exactly; a pyramid's a third of that; a solid of
//! revolution's from its profile's integrals where the figure is lines and arcs), with its
//! error at a detail.
//!
//! A figure with holes is refused (`one_ring_only`): its caps would be faces with holes, which
//! this library's faces are not. [`crate::raise::slab`] raises one with holes (its caps cut into
//! triangles proved to tile them).

use crate::error::Error;
use crate::geom::{Geom, Seg};
use crate::maths::*;
use crate::mesh::Mesh;
use crate::solid::{Cone, Extrude, Make, Piece, Rev, Ring};
use crate::spec::{solid_build, solid_refusal, Spec};
use crate::table::{Kind, LEN_MAX, LEN_MIN};
use crate::{Count, Measures, DETAIL_MAX, DETAIL_MIN, MAX_POINTS};
use std::rc::Rc;

/// A solid an operator made from a plane figure.
#[derive(Clone)]
pub struct Solid {
    /// What made it: `prism_of`, `pyramid_of`, `revolve_of`, or a raised form ([`crate::raise`]).
    pub operator: &'static str,
    /// The plane figure's name.
    pub figure: &'static str,
    make: Rc<dyn Make>,
}

impl std::fmt::Debug for Solid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Solid").field("operator", &self.operator).field("figure", &self.figure).finish()
    }
}

impl Solid {
    /// A solid made by `operator` from the figure `figure`.
    pub(crate) fn new(operator: &'static str, figure: &'static str, make: Rc<dyn Make>) -> Solid {
        Solid { operator, figure, make }
    }
    /// Its construction (for its field: [`crate::field::of_solid`]).
    pub(crate) fn make(&self) -> &Rc<dyn Make> {
        &self.make
    }
    fn check_detail(detail: u32) -> Result<(), Error> {
        if (DETAIL_MIN..=DETAIL_MAX).contains(&detail) {
            Ok(())
        } else {
            Err(Error::DetailOutOfRange { detail, min: DETAIL_MIN, max: DETAIL_MAX })
        }
    }
    /// The points and faces a build at `detail` has, exactly, before any work.
    pub fn count(&self, detail: u32) -> Result<Count, Error> {
        Solid::check_detail(detail)?;
        let (points, parts) = self.make.count(detail);
        Ok(Count { points, parts })
    }
    /// A bound on [`Solid::count`] with no plan made, cheap at every detail: the count itself for
    /// every solid but a raise that may pass its events, whose count is its plan's; for that
    /// one a bound its plan is held to (FORMAE.md, "A raise past its first event"). What a
    /// caller that weighs many details uses (the modeller's faceting record), where a count at
    /// each would plan each.
    pub fn count_most(&self, detail: u32) -> Result<Count, Error> {
        Solid::check_detail(detail)?;
        let (points, parts) = self.make.count_most(detail);
        Ok(Count { points, parts })
    }
    /// The fewest points its build at `detail` can have, cheap at every detail and with no plan
    /// made: [`Solid::count`]'s points for every solid but a raise that may pass its events, and
    /// for that one the figure's samples at each of its profile's points at no inset (its bottom
    /// and its walls there, which every build of it has). What a caller with a limit of its own
    /// (a part's triangles) holds first, before a count that plans.
    pub fn count_least(&self, detail: u32) -> Result<u64, Error> {
        Solid::check_detail(detail)?;
        Ok(self.make.count_least(detail))
    }
    /// The same solid with a budget of `steps` for the work its count and its build plan (a raise
    /// past its events, and the plans its refusal makes to name an inset that holds: one budget),
    /// and the caller's `cancel`, asked every few thousand steps. Past the budget, or cancelled,
    /// the build is refused (`too_much_work`, `cancelled`) with what was spent. Without one, a
    /// raise past its events has [`crate::raise::PAST_WORK`]. A step is one pass of an inner loop
    /// of the plan, a few nanoseconds of a reference core. A form that plans nothing is the same.
    pub fn with_work(&self, steps: u64, cancel: Option<Rc<dyn Fn() -> bool>>) -> Solid {
        match self.make.budgeted(steps, cancel) {
            Some(make) => Solid { operator: self.operator, figure: self.figure, make },
            None => self.clone(),
        }
    }
    /// The steps its count and build have planned so far (0 for a solid that plans nothing):
    /// what a caller charges for them.
    pub fn work_spent(&self) -> u64 {
        self.make.spent()
    }
    /// Builds it at `detail`: a well-made mesh, or a refusal as data (the ceiling first, then
    /// the same rules as a table form's solid: [`Spec::build`]).
    pub fn build(&self, detail: u32) -> Result<Mesh, Error> {
        Solid::check_detail(detail)?;
        let (points, _) = self.make.count(detail);
        if points > MAX_POINTS {
            return Err(Error::TooManyPoints { form: self.figure, points, ceiling: MAX_POINTS });
        }
        let (mesh, f) = solid_build(self.make.as_ref(), detail);
        match f {
            None => Ok(mesh),
            Some(f) => Err(solid_refusal(self.figure, self.make.as_ref(), detail, &mesh, f)),
        }
    }
    /// The closed-form measures (volume, area, centroid, bounds) where they are known.
    pub fn closed(&self) -> Measures {
        self.make.exact()
    }
    /// A bound on the build's distance from the true solid at `detail`, where one is known.
    pub fn error(&self, detail: u32) -> Result<Option<f64>, Error> {
        Solid::check_detail(detail)?;
        Ok(self.make.error(detail))
    }
    /// Whether its build at `detail` goes past its first event: a bevel, a pillow or terraces on
    /// a figure whose inset closes an edge, pinches in two or ends a region before the profile's
    /// deepest inset (FORMAE.md, "A raise past its first event"). Such a build has no closed
    /// volume or area ([`Solid::closed`] gives its bounds alone). The answer is worked out once
    /// a detail and kept.
    pub fn past_its_events(&self, detail: u32) -> Result<bool, Error> {
        Solid::check_detail(detail)?;
        Ok(self.make.past(detail))
    }
    /// The same solid, its caller keeping no two points nearer than `floor` metres (a modeller
    /// that holds points in `f32` and welds those within a few microns): where a raise past its
    /// events chooses where its points go, it keeps them that far apart (its welds, its merges
    /// and its events' snap to a level of the profile are at least that). A form that chooses
    /// nothing of the kind is the same. `floor` is at most a hundredth of a metre.
    pub fn with_floor(&self, floor: f64) -> Solid {
        let floor = if floor.is_finite() { floor.clamp(0.0, 0.01) } else { 0.0 };
        match self.make.floored(floor) {
            Some(make) => Solid { operator: self.operator, figure: self.figure, make },
            None => self.clone(),
        }
    }
    /// The same solid stopping at its first event, as the plain raise did (tests only).
    #[cfg(test)]
    pub(crate) fn plain_only(&self) -> Solid {
        match self.make.plain_only() {
            Some(make) => Solid { operator: self.operator, figure: self.figure, make },
            None => self.clone(),
        }
    }
    /// The genus: 0 for a ball, 1 for a ring.
    pub fn genus(&self) -> u32 {
        self.make.genus()
    }
    /// The most builds of its own size that a refused build may make on top of its own, to name
    /// what would hold (a raised form's deepest inset: [`crate::raise::SEARCH_BUILDS`]); 0 where
    /// a refusal searches for nothing. A caller that charges for work before it is done charges
    /// for these too, or limits them with [`Solid::with_search`].
    pub fn search_builds(&self) -> u32 {
        if self.make.limited(0).is_some() {
            crate::raise::SEARCH_BUILDS
        } else {
            0
        }
    }
    /// The same solid with a refusal's search limited to `builds` builds (at most
    /// [`crate::raise::SEARCH_BUILDS`]): what a refusal names still held when it was built, and
    /// may be shallower than the deepest that holds; with none, a refusal names nothing and says
    /// that it did not search.
    pub fn with_search(&self, builds: u32) -> Solid {
        match self.make.limited(builds) {
            Some(make) => Solid { operator: self.operator, figure: self.figure, make },
            None => self.clone(),
        }
    }
}

/// The one ring of a plane figure's geometry, or why there is not one.
fn one_ring(figure: &Spec, operator: &'static str) -> Result<Vec<Seg>, Error> {
    if figure.form.kind != Kind::Plane {
        return Err(Error::Constraint { form: figure.form.name, rule: "plane_figure_only", message: format!("{operator} takes a plane figure, and {} is a {}", figure.name(), figure.form.kind.name()), values: Vec::new() });
    }
    match figure.geom_of()? {
        Geom::Rings(mut rings) if rings.len() == 1 => Ok(rings.remove(0)),
        Geom::Rings(rings) => Err(Error::Constraint {
            form: figure.form.name,
            rule: "one_ring_only",
            message: format!("{operator} takes a figure of one ring; this one has holes (its caps would be faces with holes)"),
            values: vec![("rings", rings.len() as f64)],
        }),
        _ => unreachable!("a plane figure's geometry is rings"),
    }
}

fn length(operator: &'static str, name: &'static str, v: f64) -> Result<f64, Error> {
    if v.is_finite() && (LEN_MIN..=LEN_MAX).contains(&v) {
        Ok(v)
    } else {
        Err(Error::OutOfRange { form: operator, param: name, value: v, min: LEN_MIN, max: LEN_MAX })
    }
}

/// The figure raised straight up by `height` metres: a prism of its outline.
pub fn prism_of(figure: &Spec, height: f64) -> Result<Solid, Error> {
    let segs = one_ring(figure, "prism_of")?;
    let height = length("prism_of", "height", height)?;
    let plane = figure.closed()?;
    Ok(Solid { operator: "prism_of", figure: figure.form.name, make: Rc::new(Extrude { segs, height, plane }) })
}

/// The figure raised to an apex `height` metres over its origin: a pyramid (a cone over a
/// curved figure). Its lateral area is not given in closed form.
pub fn pyramid_of(figure: &Spec, height: f64) -> Result<Solid, Error> {
    let segs = one_ring(figure, "pyramid_of")?;
    let height = length("pyramid_of", "height", height)?;
    let plane = figure.closed()?;
    Ok(Solid { operator: "pyramid_of", figure: figure.form.name, make: Rc::new(Cone { segs, height, plane, lateral: None }) })
}

/// The figure turned about the Y axis through `angle` degrees (360 for a full turn), its `u`
/// moved out by `offset` metres (it must stay clear of the axis), lifted to stand on `y = 0`.
pub fn revolve_of(figure: &Spec, offset: f64, angle: f64) -> Result<Solid, Error> {
    let segs = one_ring(figure, "revolve_of")?;
    if !(angle.is_finite() && (1.0..=360.0).contains(&angle)) {
        return Err(Error::OutOfRange { form: "revolve_of", param: "angle", value: angle, min: 1.0, max: 360.0 });
    }
    if !(offset.is_finite() && offset.abs() <= LEN_MAX) {
        return Err(Error::OutOfRange { form: "revolve_of", param: "offset", value: offset, min: -LEN_MAX, max: LEN_MAX });
    }
    let Some((lo, hi)) = figure.closed()?.bounds else {
        return Err(Error::Constraint { form: figure.form.name, rule: "bounds_unknown", message: "revolve_of needs the figure's exact bounds to keep it clear of the axis, and this figure has none in closed form".into(), values: Vec::new() });
    };
    // The nearest a point comes to the axis (its true outline's, not a sample's: a sample lies
    // on the outline, so no farther in).
    if lo[0] + offset <= 0.0 {
        return Err(Error::Constraint { form: figure.form.name, rule: "touches_the_axis", message: "the figure, moved out by the offset, must lie wholly off the axis".into(), values: vec![("least_u", lo[0]), ("offset", offset), ("greatest_u", hi[0])] });
    }
    // The figure stays in its own coordinates and is moved out as a whole (the turned solid's
    // measures are then the figure's own, by Pappus's theorem, at any distance from the axis).
    let shift = [offset, -lo[1]];
    let pieces = segs.into_iter().enumerate().map(|(i, seg)| Piece { seg, name: format!("side_{i}").into(), normal: None, support: None }).collect();
    let sweep = if angle >= 360.0 { TAU } else { rad(angle) };
    Ok(Solid { operator: "revolve_of", figure: figure.form.name, make: Rc::new(Rev { pieces, closed: true, sweep, ring: Ring::Circle, shift, cut: "cut" }) })
}
