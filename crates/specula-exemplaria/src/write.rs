//! A specimen written out: an ordinary recipe and anims file, which the modeller builds and the
//! anim library generates as any others (docs/design/EXEMPLARIA.md, A.1: "Why a specimen is a
//! recipe and not a mesh"). The recipe's `description` carries the kind, the seed and each
//! drawn number, so a specimen is reproducible from its own file.
//!
//! **Roles** ([`Roles`]): a part names what it is for (`coat`, `claw`); the build resolves a
//! role to the project style's preset (`specula_model::Style::role`). Without a style the text
//! names the roles themselves ([`AsNamed`]), as `exemplar_get` shows them.

use crate::draw::{round, Specimen};
use crate::error::Error;
use crate::gaits;
use crate::plan::{Resolved, Unit};
use specula_core::Json;
use std::collections::BTreeMap;

/// How a role becomes a material preset: the project's style (in the engine), or the role's own
/// name ([`AsNamed`]).
pub trait Roles {
    /// The preset for `role` (`hint`: the kind's hint colour, `#rrggbb`), or why there is none.
    fn preset(&self, role: &str, hint: &str) -> Result<String, String>;
}

/// Roles written as themselves (no style at hand).
pub struct AsNamed;

impl Roles for AsNamed {
    fn preset(&self, role: &str, _hint: &str) -> Result<String, String> {
        Ok(role.to_string())
    }
}

/// A specimen written out.
#[derive(Clone, Debug)]
pub struct Expansion {
    pub specimen: Specimen,
    /// The recipe's text ([`text`]).
    pub recipe: String,
    /// The anims file's text, when the plan writes clips.
    pub anims: Option<String>,
    /// Measures of what was written (`withers_built`), with units.
    pub facts: Vec<(String, f64, &'static str)>,
    /// Each role and the preset it was written as.
    pub roles: Vec<(String, String)>,
    /// Bones, parts and clips written.
    pub counts: Counts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub bones: usize,
    pub parts: usize,
    pub clips: usize,
}

/// The bones a generated clip moves: the pelvis, the head, and each leg as its foot's key in a
/// footfall pattern (`lh`, `lf`, `rh`, `rf`) with its thigh and shin.
#[derive(Clone, Copy, Debug)]
pub struct Body<'a> {
    pub pelvis: &'a str,
    pub head: Option<&'a str>,
    pub legs: &'a [(&'a str, &'a str, &'a str)],
}

/// What a plan writes into, while it writes a specimen.
pub struct Writing<'a> {
    resolved: &'a Resolved,
    roles: &'a dyn Roles,
    presets: BTreeMap<String, String>,
    bones: Vec<Json>,
    rig_body_plan: Option<Json>,
    body_plan_bones: usize,
    rig_homo: Option<Json>,
    homo_bones: usize,
    smooth_angle: Option<f64>,
    collider: Option<&'static str>,
    wind: Option<Json>,
    parts: Vec<Json>,
    clips: Vec<Json>,
    facts: Vec<(String, f64, &'static str)>,
    category: Option<&'static str>,
    textures: Vec<(String, Json)>,
}

/// A ratio/weight, written to 4 decimal places.
pub fn ratio(x: f64) -> Json {
    Json::from(round(x, Unit::Ratio))
}

fn weights_json(weights: &[(&str, f64)]) -> Json {
    Json::obj(weights.iter().map(|(b, w)| (*b, ratio(*w))))
}

/// Fluent builder for one grafted pure-quad branch inside a [`BodyPlanBuilder`].
#[derive(Clone, Debug)]
pub struct BranchBuilder {
    name: String,
    mirror: bool,
    attach: Json,
    is_end: bool,
    attach_row: Option<usize>,
    scale_group: String,
    role: String,
    stations: Vec<Json>,
    station_probes: Vec<([f64; 3], f64, f64)>,
    digits: Option<Json>,
    digits_probe: Option<(f64, f64, [f64; 3])>,
    cranial_frame: bool,
}

impl BranchBuilder {
    /// A branch grafted onto an interior `row_span x col_span` patch on the `+X` half-trunk.
    #[allow(clippy::too_many_arguments)]
    pub fn patch(
        name: &str,
        mirror: bool,
        row_start: usize,
        col_start: usize,
        row_span: usize,
        col_span: usize,
        scale_group: &str,
        role: &str,
    ) -> Self {
        let attach = Json::obj([
            ("kind", Json::from("patch")),
            ("row_start", Json::from(row_start)),
            ("col_start", Json::from(col_start)),
            ("row_span", Json::from(row_span)),
            ("col_span", Json::from(col_span)),
        ]);
        Self {
            name: name.to_owned(),
            mirror,
            attach,
            is_end: false,
            attach_row: Some(row_start + row_span / 2),
            scale_group: scale_group.to_owned(),
            role: role.to_owned(),
            stations: Vec::new(),
            station_probes: Vec::new(),
            digits: None,
            digits_probe: None,
            cranial_frame: false,
        }
    }

    /// A branch continuing seamlessly from the back (`front = false`) or front (`front = true`)
    /// end of the trunk (e.g. a tail or neck/beak extension).
    pub fn end(name: &str, front: bool, scale_group: &str, role: &str) -> Self {
        let attach = Json::obj([("kind", Json::from("end")), ("front", Json::from(front))]);
        Self {
            name: name.to_owned(),
            mirror: false,
            attach,
            is_end: true,
            attach_row: None,
            scale_group: scale_group.to_owned(),
            role: role.to_owned(),
            stations: Vec::new(),
            station_probes: Vec::new(),
            digits: None,
            digits_probe: None,
            cranial_frame: false,
        }
    }

    /// Appends one cross-section station ring along the branch.
    pub fn station(
        &mut self,
        center: [f64; 3],
        ru: f64,
        rv: f64,
        role: Option<&str>,
        weights: &[(&str, f64)],
    ) -> &mut Self {
        self.station_shaped(center, ru, rv, None, None, [0.0, 0.0], role, weights)
    }

    /// Appends one cross-section station ring with optional asymmetric cranial/caudal half-radii
    /// (`ru_front`, `ru_back`) and local `[du, dv]` muscle-belly offset.
    #[allow(clippy::too_many_arguments)]
    pub fn station_shaped(
        &mut self,
        center: [f64; 3],
        ru: f64,
        rv: f64,
        ru_front: Option<f64>,
        ru_back: Option<f64>,
        muscle_offset: [f64; 2],
        role: Option<&str>,
        weights: &[(&str, f64)],
    ) -> &mut Self {
        let c = center.map(|x| round(x, Unit::Metre));
        let r_u = round(ru, Unit::Metre);
        let r_v = round(rv, Unit::Metre);
        let mo_r = (muscle_offset[0] * muscle_offset[0] + muscle_offset[1] * muscle_offset[1]).sqrt();
        let eff_ru = r_u
            .max(ru_front.map_or(r_u, |x| round(x, Unit::Metre)))
            .max(ru_back.map_or(r_u, |x| round(x, Unit::Metre)))
            + round(mo_r, Unit::Metre);
        let eff_rv = r_v + round(mo_r, Unit::Metre);
        self.station_probes.push((c, eff_ru, eff_rv));
        let mut o = vec![
            ("center", v3(center)),
            ("ru", m(ru)),
            ("rv", m(rv)),
            ("weights", weights_json(weights)),
        ];
        if let Some(rf) = ru_front {
            o.push(("ru_front", m(rf)));
        }
        if let Some(rb) = ru_back {
            o.push(("ru_back", m(rb)));
        }
        if muscle_offset[0].abs() > 1e-6 || muscle_offset[1].abs() > 1e-6 {
            o.push(("muscle_offset", Json::arr([m(muscle_offset[0]), m(muscle_offset[1])])));
        }
        if let Some(r) = role {
            o.push(("role", Json::from(r)));
        }
        self.stations.push(Json::obj(o));
        self
    }

    /// Attaches traced Fourier polar harmonic coefficients to the most recently added branch
    /// station (`symmetric = true` -> `[a_0, a_1, ..., a_K]`; `false` -> `[a_0, a_1, b_1, ...]`).
    pub fn with_harmonics(&mut self, symmetric: bool, coeffs: &[f64]) -> &mut Self {
        if let Some(last) = self.stations.last_mut() {
            if !coeffs.is_empty() {
                last.set(
                    "harmonics",
                    Json::obj([
                        ("symmetric", Json::from(symmetric)),
                        ("coeffs", Json::arr(coeffs.iter().map(|&c| ratio(c)))),
                    ]),
                );
            }
        }
        self
    }

    /// Attaches distal digit extrusions (toes/claws) to the branch's terminal loop.
    pub fn digits(
        &mut self,
        length: f64,
        radius: f64,
        spread: f64,
        direction: [f64; 3],
        role: Option<&str>,
        weights: &[(&str, f64)],
    ) -> &mut Self {
        self.digits_probe = Some((
            round(length, Unit::Metre),
            round(radius, Unit::Metre),
            direction.map(|x| round(x, Unit::Ratio)),
        ));
        let mut o = vec![
            ("length", m(length)),
            ("radius", m(radius)),
            ("spread", ratio(spread)),
            ("direction", Json::arr(direction.map(ratio))),
            ("weights", weights_json(weights)),
        ];
        if let Some(r) = role {
            o.push(("role", Json::from(r)));
        }
        self.digits = Some(Json::obj(o));
        self
    }

    /// Orients every station's `u` axis on the body's forward (`+Z`), so `ru_front` and
    /// `ru_back` are the cranial and caudal half-radii and `rv` the lateral one
    /// (`"frame": "cranial"`; patch branches only).
    pub fn cranial_frame(&mut self) -> &mut Self {
        self.cranial_frame = true;
        self
    }

    /// Serializes the branch into the `BodyPlanData` JSON schema.
    pub fn to_json(&self) -> Json {
        let mut o = vec![
            ("name", Json::from(self.name.as_str())),
            ("mirror", Json::from(self.mirror)),
            ("attach", self.attach.clone()),
            ("scale_group", Json::from(self.scale_group.as_str())),
            ("role", Json::from(self.role.as_str())),
            ("stations", Json::Arr(self.stations.clone())),
        ];
        if let Some(d) = &self.digits {
            o.push(("digits", d.clone()));
        }
        if self.cranial_frame {
            o.push(("frame", Json::from("cranial")));
        }
        Json::obj(o)
    }
}

/// Optional C11 musculature contour offsets for one [`BodyPlanBuilder`] trunk cross-section.
#[derive(Clone, Copy, Debug, Default)]
pub struct SectionContour {
    pub dorsal_crest: f64,
    pub ventral_keel: f64,
    pub flank_tuck: f64,
    pub shoulder_flare: f64,
    pub haunch_swell: f64,
}

type BranchProbe = (bool, String, Option<usize>, Vec<([f64; 3], f64, f64)>, Option<(f64, f64, [f64; 3])>);

/// Ergonomic builder for a deterministic, role-coloured `BodyPlanData` JSON emitted by plans
/// (`quadruped`, `bird`, `winged`, `chain`, `arthropod`, `biped`) into `"op": "body_plan"` recipes.
#[derive(Clone, Debug)]
pub struct BodyPlanBuilder {
    name: String,
    subdiv: u32,
    mirror_sides: Option<(String, String)>,
    scales: BTreeMap<String, f64>,
    bones: Vec<Json>,
    bone_meta: Vec<(String, bool, [f64; 3])>,
    trunk: Vec<Json>,
    trunk_probes: Vec<([f64; 3], f64, String)>,
    tail_anchor: Option<[f64; 3]>,
    mouth: Option<Json>,
    branches: Vec<Json>,
    branch_probes: Vec<BranchProbe>,
    spheres: Vec<Json>,
    masses: Vec<Json>,
    explicit_ground_y: Option<f64>,
}

impl BodyPlanBuilder {
    /// Starts a mirrored (`_l` / `_r` across X = 0) body plan with Catmull-Clark `subdiv = 1`.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            subdiv: 1,
            mirror_sides: Some(("_l".to_owned(), "_r".to_owned())),
            scales: BTreeMap::new(),
            bones: Vec::new(),
            bone_meta: Vec::new(),
            trunk: Vec::new(),
            trunk_probes: Vec::new(),
            tail_anchor: None,
            mouth: None,
            branches: Vec::new(),
            branch_probes: Vec::new(),
            spheres: Vec::new(),
            masses: Vec::new(),
            explicit_ground_y: None,
        }
    }

    /// Sets Catmull-Clark subdivision level (`0..=2`).
    pub fn subdiv(mut self, subdiv: u32) -> Self {
        self.subdiv = subdiv.min(2);
        self
    }

    /// Uses `"symmetry": { "kind": "none" }` (for unmirrored chain/serpent plans).
    pub fn no_mirror(mut self) -> Self {
        self.mirror_sides = None;
        self
    }

    /// Sets an explicit ground plane Y (metres) shared by both [`Self::rig_json`] and
    /// [`Self::to_json`]; otherwise computed analytically from trunk and branch stations.
    pub fn ground_y(&mut self, y: f64) -> &mut Self {
        self.explicit_ground_y = Some(round(y, Unit::Metre));
        self
    }

    /// Adds a named scale-group multiplier (e.g. `"overall"`, `"head_scale"`, `"limb_slender"`).
    pub fn scale(&mut self, group: &str, value: f64) -> &mut Self {
        self.scales.insert(group.to_owned(), round(value, Unit::Ratio));
        self
    }

    /// Appends one bone (parents before children; `mirror = true` on `*_l` expands its `*_r` twin).
    pub fn bone(
        &mut self,
        name: &str,
        parent: Option<&str>,
        head: [f64; 3],
        tail: [f64; 3],
        mirror: bool,
        scale_group: &str,
    ) -> &mut Self {
        self.bone_meta.push((name.to_owned(), mirror, head.map(|x| round(x, Unit::Metre))));
        self.bones.push(Json::obj([
            ("name", Json::from(name)),
            ("parent", parent.map_or(Json::Null, Json::from)),
            ("head", v3(head)),
            ("tail", v3(tail)),
            ("mirror", Json::from(mirror)),
            ("scale_group", Json::from(scale_group)),
        ]));
        self
    }

    /// Appends one cross-section station along the trunk (back `-Z` to front `+Z`).
    #[allow(clippy::too_many_arguments)]
    pub fn trunk(
        &mut self,
        center: [f64; 3],
        rx: f64,
        ry_up: f64,
        ry_dn: f64,
        square: f64,
        role_top: &str,
        role_bottom: &str,
        weights: &[(&str, f64)],
        scale_group: &str,
    ) -> &mut Self {
        self.trunk_contoured(center, rx, ry_up, ry_dn, square, role_top, role_bottom, weights, scale_group, SectionContour::default())
    }

    /// Appends one cross-section station along the trunk with optional C11 musculature contours
    /// (`dorsal_crest`, `ventral_keel`, `flank_tuck`, `shoulder_flare`, `haunch_swell`).
    #[allow(clippy::too_many_arguments)]
    pub fn trunk_contoured(
        &mut self,
        center: [f64; 3],
        rx: f64,
        ry_up: f64,
        ry_dn: f64,
        square: f64,
        role_top: &str,
        role_bottom: &str,
        weights: &[(&str, f64)],
        scale_group: &str,
        contour: SectionContour,
    ) -> &mut Self {
        let c = center.map(|x| round(x, Unit::Metre));
        if self.tail_anchor.is_none() {
            self.tail_anchor = Some(c);
        }
        let vk = contour.ventral_keel.clamp(-0.5, 0.8);
        let ft = contour.flank_tuck.clamp(-0.5, 0.8);
        let eff_ry_dn = (round(ry_dn, Unit::Metre) * (1.0 + vk - 0.55 * ft)).max(0.15 * round(ry_dn, Unit::Metre));
        self.trunk_probes.push((c, eff_ry_dn, scale_group.to_owned()));
        let mut o = vec![
            ("center", v3(center)),
            ("rx", m(rx)),
            ("ry_up", m(ry_up)),
            ("ry_dn", m(ry_dn)),
            ("square", ratio(square)),
            ("role_top", Json::from(role_top)),
            ("role_bottom", Json::from(role_bottom)),
            ("weights", weights_json(weights)),
            ("scale_group", Json::from(scale_group)),
        ];
        if contour.dorsal_crest.abs() > 1e-6 {
            o.push(("dorsal_crest", ratio(contour.dorsal_crest)));
        }
        if contour.ventral_keel.abs() > 1e-6 {
            o.push(("ventral_keel", ratio(contour.ventral_keel)));
        }
        if contour.flank_tuck.abs() > 1e-6 {
            o.push(("flank_tuck", ratio(contour.flank_tuck)));
        }
        if contour.shoulder_flare.abs() > 1e-6 {
            o.push(("shoulder_flare", ratio(contour.shoulder_flare)));
        }
        if contour.haunch_swell.abs() > 1e-6 {
            o.push(("haunch_swell", ratio(contour.haunch_swell)));
        }
        self.trunk.push(Json::obj(o));
        self
    }

    /// Attaches traced bilaterally symmetric Fourier polar harmonics (`[a_0, a_1, ..., a_K]`) to
    /// the most recently added trunk cross-section station.
    pub fn with_trunk_harmonics(&mut self, coeffs: &[f64]) -> &mut Self {
        if let Some(last) = self.trunk.last_mut() {
            if !coeffs.is_empty() {
                last.set("harmonics", Json::arr(coeffs.iter().map(|&c| ratio(c))));
            }
        }
        self
    }

    /// Declares an openable mouth crease on the front of the trunk bound to `jaw_bone`.
    pub fn mouth(
        &mut self,
        jaw_bone: &str,
        row_start: usize,
        row_end: usize,
        split_col: usize,
        crease_depth: f64,
        role: &str,
    ) -> &mut Self {
        self.mouth = Some(Json::obj([
            ("jaw_bone", Json::from(jaw_bone)),
            ("row_start", Json::from(row_start)),
            ("row_end", Json::from(row_end)),
            ("split_col", Json::from(split_col)),
            ("crease_depth", ratio(crease_depth)),
            ("role", Json::from(role)),
        ]));
        self
    }

    /// Appends a grafted branch (limb, tail, ear, wing, horn, etc.).
    pub fn branch(&mut self, branch: BranchBuilder) -> &mut Self {
        let json = branch.to_json();
        self.branch_probes.push((
            branch.is_end,
            branch.scale_group,
            branch.attach_row,
            branch.station_probes,
            branch.digits_probe,
        ));
        self.branches.push(json);
        self
    }

    /// Appends a soft mass (a shoulder, an upper arm, a thigh) united with the trunk and/or the
    /// named patch branches: `radii` are `[along axis, across, lateral]`; `blend` the soft start
    /// as a fraction of the smallest radius; `follow` how far a fully pushed vertex takes
    /// `weights` (`specula_model::nervus::planum_data::MassDef`).
    #[allow(clippy::too_many_arguments)]
    pub fn mass(
        &mut self,
        name: &str,
        center: [f64; 3],
        axis: [f64; 3],
        radii: [f64; 3],
        blend: f64,
        follow: f64,
        on: &[&str],
        weights: &[(&str, f64)],
        scale_group: &str,
    ) -> &mut Self {
        self.masses.push(Json::obj([
            ("name", Json::from(name)),
            ("center", v3(center)),
            ("axis", Json::arr(axis.map(ratio))),
            ("radii", v3(radii)),
            ("blend", ratio(blend)),
            ("follow", ratio(follow)),
            ("on", Json::arr(on.iter().map(|s| Json::from(*s)))),
            ("weights", weights_json(weights)),
            ("scale_group", Json::from(scale_group)),
        ]));
        self
    }

    /// Appends a separate closed polar-lathed sphere (e.g. an eyeball) bound to `bone`.
    #[allow(clippy::too_many_arguments)]
    pub fn sphere(
        &mut self,
        name: &str,
        bone: &str,
        center: [f64; 3],
        radius: f64,
        forward: [f64; 3],
        mirror: bool,
        scale_group: &str,
        iris_role: &str,
    ) -> &mut Self {
        self.spheres.push(Json::obj([
            ("name", Json::from(name)),
            ("bone", Json::from(bone)),
            ("center", v3(center)),
            ("radius", m(radius)),
            ("forward", Json::arr(forward.map(ratio))),
            ("mirror", Json::from(mirror)),
            ("scale_group", Json::from(scale_group)),
            ("iris_role", Json::from(iris_role)),
        ]));
        self
    }

    /// Appends a uniform single-role closed sphere (e.g. a compound insect eye, spider ocellus,
    /// or crab eyestalk bulb with no white vertebrate sclera) bound to `bone`.
    #[allow(clippy::too_many_arguments)]
    pub fn solid_sphere(
        &mut self,
        name: &str,
        bone: &str,
        center: [f64; 3],
        radius: f64,
        forward: [f64; 3],
        mirror: bool,
        scale_group: &str,
        role: &str,
    ) -> &mut Self {
        self.spheres.push(Json::obj([
            ("name", Json::from(name)),
            ("bone", Json::from(bone)),
            ("center", v3(center)),
            ("radius", m(radius)),
            ("forward", Json::arr(forward.map(ratio))),
            ("mirror", Json::from(mirror)),
            ("scale_group", Json::from(scale_group)),
            ("base_role", Json::from(role)),
            ("iris_role", Json::from(role)),
            ("pupil_role", Json::from(role)),
        ]));
        self
    }

    /// Expanded bone count (including mirrored twins when symmetry is mirrored).
    pub fn bone_count(&self) -> usize {
        self.bone_meta
            .iter()
            .map(|(name, mirror, _)| {
                let mirrored = *mirror
                    && self
                        .mirror_sides
                        .as_ref()
                        .is_some_and(|(l, _)| name.ends_with(l.as_str()));
                if mirrored { 2 } else { 1 }
            })
            .sum()
    }

    fn map_point(&self, p: [f64; 3], group: &str) -> [f64; 3] {
        let sv = |k: &str| self.scales.get(k).copied().unwrap_or(1.0);
        let ov = sv("overall");
        let (sx, sy, sz) = (ov * sv("width"), ov * sv("height"), ov * sv("length"));
        let mut out = [p[0] * sx, p[1] * sy, p[2] * sz];
        match group {
            "head" | "snout" | "ear" => {
                let hs = sv("head_scale");
                let anchor = self.bone_meta.iter().find(|(n, _, _)| n == "head").map_or([0.0, 0.75, 0.40], |b| b.2);
                let a = [anchor[0] * sx, anchor[1] * sy, anchor[2] * sz];
                let d = [out[0] - a[0], out[1] - a[1], out[2] - a[2]];
                let sz_extra = if group == "snout" { sv("snout_length") } else { 1.0 };
                let ear_s = if group == "ear" { sv("ear_scale") } else { 1.0 };
                out = [a[0] + d[0] * hs * ear_s, a[1] + d[1] * hs * ear_s, a[2] + d[2] * hs * sz_extra];
            }
            "tail" => {
                let ts = sv("tail_length");
                let anchor = self.tail_anchor.unwrap_or([0.0; 3]);
                let a = [anchor[0] * sx, anchor[1] * sy, anchor[2] * sz];
                let d = [out[0] - a[0], out[1] - a[1], out[2] - a[2]];
                out = [a[0] + d[0], a[1] + d[1] * ts, a[2] + d[2] * ts];
            }
            _ => {}
        }
        out
    }

    /// Computes the subdiv-independent analytical ground shift written into both
    /// [`Self::rig_json`] and [`Self::to_json`] so rig and mesh align bit-for-bit.
    fn computed_ground_y(&self) -> f64 {
        if let Some(gy) = self.explicit_ground_y {
            return gy;
        }
        let unit3 = |v: [f64; 3]| -> [f64; 3] {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 0.0] }
        };
        let sv = |k: &str| self.scales.get(k).copied().unwrap_or(1.0);
        let ov = sv("overall");
        let sy_h = ov * sv("height");
        let mut min_y = f64::INFINITY;
        for (center, ry_dn, group) in &self.trunk_probes {
            let c = self.map_point(*center, group);
            let gs = if group == "head" || group == "snout" { sv("head_scale") } else { 1.0 };
            min_y = min_y.min(c[1] - ry_dn * sy_h * gs);
        }
        for (is_end, group, attach_row, stations, digits) in &self.branch_probes {
            if stations.is_empty() {
                continue;
            }
            let limb_s = if group == "leg" { sv("limb_slender") } else if group == "ear" { sv("ear_scale") } else { 1.0 };
            if *is_end {
                for (center, _, rv) in stations {
                    let c = self.map_point(*center, group);
                    min_y = min_y.min(c[1] - rv * sy_h * limb_s);
                }
            } else {
                let centers: Vec<[f64; 3]> = stations.iter().map(|(c, _, _)| self.map_point(*c, group)).collect();
                let mut prev_c = attach_row
                    .and_then(|r| self.trunk_probes.get(r))
                    .map(|(tc, _, tg)| self.map_point(*tc, tg))
                    .unwrap_or(centers[0]);
                let mut last_t = [0.0, -1.0, 0.0];
                let mut last_r_eff = 0.0;
                for (si, &c) in centers.iter().enumerate() {
                    let t = if si + 1 < centers.len() {
                        let a = unit3([c[0] - prev_c[0], c[1] - prev_c[1], c[2] - prev_c[2]]);
                        let b = unit3([centers[si + 1][0] - c[0], centers[si + 1][1] - c[1], centers[si + 1][2] - c[2]]);
                        unit3([a[0] + b[0], a[1] + b[1], a[2] + b[2]])
                    } else {
                        let d = [c[0] - prev_c[0], c[1] - prev_c[1], c[2] - prev_c[2]];
                        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                        if l > 1e-9 { [d[0] / l, d[1] / l, d[2] / l] } else { [0.0, -1.0, 0.0] }
                    };
                    let sin_tilt = (1.0 - t[1] * t[1]).max(0.0).sqrt();
                    let r_eff = (stations[si].1 * ov * limb_s).max(stations[si].2 * ov * limb_s) * sin_tilt;
                    min_y = min_y.min(c[1] - r_eff);
                    prev_c = c;
                    last_t = t;
                    last_r_eff = r_eff;
                }
                if let Some(&last_c) = centers.last() {
                    if let Some((dlen, drad, ddir)) = digits {
                        let du = unit3(*ddir);
                        let dl = dlen * ov * limb_s;
                        let dr = drad * ov * limb_s;
                        min_y = min_y.min(last_c[1] - 0.85 * last_r_eff + du[1].min(0.0) * (dl * 1.14 + 0.004 * ov) - dr);
                    } else {
                        min_y = min_y.min(last_c[1] - last_r_eff + 0.006 * ov * last_t[1].min(0.0));
                    }
                }
            }
        }
        if min_y.is_finite() {
            // Floor to 0.1 mm so the rounded ground_y stays <= the analytical lower bound.
            specula_core::dmath::floor_f64(min_y * 10_000.0) / 10_000.0
        } else {
            0.0
        }
    }

    fn symmetry_json(&self) -> Json {
        match &self.mirror_sides {
            Some((l, r)) => Json::obj([
                ("kind", Json::from("mirror")),
                ("normal", Json::arr([Json::from(1.0), Json::from(0.0), Json::from(0.0)])),
                ("sides", Json::arr([Json::from(l.as_str()), Json::from(r.as_str())])),
            ]),
            None => Json::obj([("kind", Json::from("none"))]),
        }
    }

    fn scales_json(&self) -> Json {
        Json::obj(self.scales.iter().map(|(k, v)| (k.as_str(), Json::from(*v))))
    }

    /// Compact rig-only JSON (`{name, symmetry, scales?, tail_anchor?, ground_y?, bones}`) for
    /// `"rig": { "body_plan": { "plan": ... } }` without duplicating trunk/branches/spheres.
    pub fn rig_json(&self) -> Json {
        let mut o = vec![
            ("name", Json::from(self.name.as_str())),
            ("symmetry", self.symmetry_json()),
        ];
        if !self.scales.is_empty() {
            o.push(("scales", self.scales_json()));
        }
        if let Some(ta) = self.tail_anchor {
            o.push(("tail_anchor", v3(ta)));
        }
        let gy = self.computed_ground_y();
        if gy.abs() > 1e-6 {
            o.push(("ground_y", Json::from(gy)));
        }
        o.push(("bones", Json::Arr(self.bones.clone())));
        Json::obj(o)
    }

    /// Full `BodyPlanData` JSON for `"shape": { "op": "body_plan", "plan": ... }`.
    pub fn to_json(&self) -> Json {
        let mut o = vec![
            ("name", Json::from(self.name.as_str())),
            ("subdiv", Json::from(self.subdiv)),
            ("symmetry", self.symmetry_json()),
        ];
        if !self.scales.is_empty() {
            o.push(("scales", self.scales_json()));
        }
        let gy = self.computed_ground_y();
        if gy.abs() > 1e-6 {
            o.push(("ground_y", Json::from(gy)));
        }
        o.push(("bones", Json::Arr(self.bones.clone())));
        o.push(("trunk", Json::Arr(self.trunk.clone())));
        if let Some(mouth) = &self.mouth {
            o.push(("mouth", mouth.clone()));
        }
        if !self.branches.is_empty() {
            o.push(("branches", Json::Arr(self.branches.clone())));
        }
        if !self.spheres.is_empty() {
            o.push(("spheres", Json::Arr(self.spheres.clone())));
        }
        if !self.masses.is_empty() {
            o.push(("masses", Json::Arr(self.masses.clone())));
        }
        Json::obj(o)
    }
}

/// A point in metres, written to 0.1 mm.
pub fn v3(p: [f64; 3]) -> Json {
    Json::arr(p.map(|x| Json::from(round(x, Unit::Metre))))
}

/// A length in metres, written to 0.1 mm.
pub fn m(x: f64) -> Json {
    Json::from(round(x, Unit::Metre))
}

/// Shades a `#rrggbb` colour lighter (`delta > 0`, blending toward white) or darker (`delta < 0`,
/// scaling toward black) while passing non-hex `style.json` preset names through unchanged.
pub(crate) fn shade_hex(color: &str, delta: f64) -> String {
    let Some(hex) = color.strip_prefix('#') else {
        return color.to_owned();
    };
    if hex.len() != 6 {
        return color.to_owned();
    }
    let parse_byte = |s: &str| u8::from_str_radix(s, 16).ok();
    let (Some(r), Some(g), Some(b)) = (parse_byte(&hex[0..2]), parse_byte(&hex[2..4]), parse_byte(&hex[4..6])) else {
        return color.to_owned();
    };
    let d = delta.clamp(-1.0, 1.0);
    let adj = |ch: u8| -> u8 {
        let v = f64::from(ch);
        let out = if d >= 0.0 { v + (255.0 - v) * d } else { v * (1.0 + d) };
        specula_core::dmath::round_f64(out.clamp(0.0, 255.0)) as u8
    };
    format!("#{:02x}{:02x}{:02x}", adj(r), adj(g), adj(b))
}

impl Writing<'_> {
    /// The preset a role is drawn with (the kind's hint, else the plan's, to name the nearest).
    pub fn material(&mut self, role: &str) -> Result<String, Error> {
        if let Some(p) = self.presets.get(role) {
            return Ok(p.clone());
        }
        let plan_hint = self.resolved.plan.roles().iter().find(|r| r.name == role).map_or("#808080", |r| r.hint);
        let hint = self.resolved.kind.roles.get(role).map_or(plan_hint, String::as_str);
        let preset = self.roles.preset(role, hint).map_err(|m| Error::new("role_unresolved", format!("roles.{role}"), m))?;
        self.presets.insert(role.to_string(), preset.clone());
        Ok(preset)
    }

    /// A bone of the rig (`head` and `tail` model-space, metres; parents before children).
    pub fn bone(&mut self, name: &str, parent: Option<&str>, head: [f64; 3], tail: Option<[f64; 3]>) {
        let mut o = vec![("name", Json::from(name))];
        if let Some(p) = parent {
            o.push(("parent", Json::from(p)));
        }
        o.push(("head", v3(head)));
        if let Some(t) = tail {
            o.push(("tail", v3(t)));
        }
        self.bones.push(Json::obj(o));
    }

    /// Explicit per-role colour override (`kind.colors`), else the kind's/plan's hex hint when
    /// `kind.use_kind_colors` is enabled; `None` keeps pure `style.json` material colours.
    pub(crate) fn color_override(&self, role: &str) -> Option<&str> {
        if let Some(c) = self.resolved.kind.colors.get(role) {
            return Some(c.as_str());
        }
        if self.resolved.kind.use_kind_colors {
            if let Some(h) = self.resolved.kind.roles.get(role) {
                return Some(h.as_str());
            }
            if let Some(def) = self.resolved.plan.roles().iter().find(|r| r.name == role) {
                return Some(def.hint);
            }
        }
        None
    }

    /// Optional `"palette"` map for `"op": "body_plan"` when `colors` or `use_kind_colors` sets
    /// any role override; `None` keeps default recipes byte-identical.
    fn resolve_palette_map(&self, role_names: &[&str]) -> Option<Json> {
        let mut pairs: Vec<(&str, Json)> = Vec::new();
        for &r in role_names {
            if let Some(c) = self.color_override(r) {
                pairs.push((r, Json::from(c)));
            }
        }
        for (r, c) in &self.resolved.kind.colors {
            if !role_names.contains(&r.as_str()) {
                pairs.push((r.as_str(), Json::from(c.as_str())));
            }
        }
        (!pairs.is_empty()).then(|| Json::obj(pairs))
    }

    /// A recipe part: a shape and its ops, drawn in a role, moved by `bone`.
    pub fn part(&mut self, name: &str, role: &str, bone: &str, shape: Json, ops: Vec<Json>) -> Result<(), Error> {
        let material = self.material(role)?;
        let mut o = vec![("name", Json::from(name)), ("material", Json::from(material))];
        if let Some(c) = self.color_override(role) {
            o.push(("color", Json::from(c)));
        }
        o.push(("bones", Json::from(bone)));
        o.push(("shape", shape));
        if !ops.is_empty() {
            o.push(("ops", Json::Arr(ops)));
        }
        self.parts.push(Json::obj(o));
        Ok(())
    }

    /// A static recipe part (no bone): a shape, its ops, and extra part fields (`texture`,
    /// `uv_scale`, `color`).
    pub fn static_part(
        &mut self,
        name: &str,
        role: &str,
        shape: Json,
        ops: Vec<Json>,
        more: Vec<(&'static str, Json)>,
    ) -> Result<(), Error> {
        let material = self.material(role)?;
        let color_ov = self.color_override(role).map(str::to_owned);
        let mut o = vec![("name", Json::from(name)), ("material", Json::from(material))];
        if let Some(c) = &color_ov {
            if !more.iter().any(|(k, _)| *k == "color") {
                o.push(("color", Json::from(c.as_str())));
            }
        }
        o.push(("shape", shape));
        let mut ops = ops;
        if let Some(c) = &color_ov {
            for op in &mut ops {
                match op.get("op").and_then(Json::as_str) {
                    Some("color") => {
                        op.set("color", Json::from(c.as_str()));
                    }
                    Some("gradient") => {
                        let already_set = op.get("to").and_then(Json::as_str) == Some(c.as_str())
                            || op.get("from").and_then(Json::as_str) == Some(c.as_str());
                        if !already_set {
                            op.set("from", Json::from(shade_hex(c, -0.20).as_str()));
                            op.set("to", Json::from(c.as_str()));
                        }
                    }
                    _ => {}
                }
            }
        }
        if !ops.is_empty() {
            o.push(("ops", Json::Arr(ops)));
        }
        o.extend(more);
        self.parts.push(Json::obj(o));
        Ok(())
    }

    /// A part a generator of the modeller makes (`{"op": "tree", ...}`), drawn in a role, with
    /// the part's further fields after it (`texture`, `uv_scale`). It names no bone: a plan
    /// whose parts are all generated writes no rig.
    pub fn generated(&mut self, name: &str, role: &str, generate: Json, more: Vec<(&'static str, Json)>) -> Result<(), Error> {
        let material = self.material(role)?;
        let mut generate = generate;
        if generate.get("op").and_then(Json::as_str) == Some("tree") {
            let mut colors = Vec::new();
            for r in ["bark", "leaf"] {
                if let Some(c) = self.color_override(r) {
                    colors.push((r, Json::from(c)));
                }
            }
            if !colors.is_empty() {
                generate.set("colors", Json::obj(colors));
            }
        }
        let mut o = vec![("name", Json::from(name)), ("material", Json::from(material))];
        if let Some(c) = self.color_override(role) {
            if !more.iter().any(|(k, _)| *k == "color") {
                o.push(("color", Json::from(c)));
            }
        }
        o.push(("generate", generate));
        o.extend(more);
        self.parts.push(Json::obj(o));
        Ok(())
    }

    /// The recipe's category (`creature` unless a plan sets another).
    pub fn category(&mut self, category: &'static str) {
        self.category = Some(category);
    }

    /// The recipe's top-level `smooth_angle` in degrees (omitted unless set).
    pub fn smooth_angle(&mut self, deg: f64) {
        self.smooth_angle = Some(deg);
    }

    /// The recipe's top-level `collider` (`"none"`, `"box"`, `"capsule"`, `"hull"`, `"mesh"`).
    pub fn collider(&mut self, kind: &'static str) {
        self.collider = Some(kind);
    }

    /// The recipe's top-level `wind` sway block (`FOLIAGE.md`: amount in `0.005..=1.0`, optional
    /// height in `0.03..=8.0`).
    pub fn wind(&mut self, amount: f64, height: Option<f64>) {
        let mut o = vec![("amount", m(amount.clamp(0.005, 1.0)))];
        if let Some(h) = height {
            o.push(("height", m(h.clamp(0.03, 8.0))));
        }
        self.wind = Some(Json::obj(o));
    }

    /// Declares `"rig": { "body_plan": spec }` (zero-mesh rig extraction) and records `bone_count`.
    pub fn body_plan_rig(&mut self, rig_spec: Json, bone_count: usize) {
        self.rig_body_plan = Some(rig_spec);
        self.body_plan_bones = bone_count;
    }

    /// Declares `"rig": { "homo": spec }` (zero-mesh corpus rig extraction) and records `bone_count`.
    pub fn homo_rig(&mut self, rig_spec: Json, bone_count: usize) {
        self.rig_homo = Some(rig_spec);
        self.homo_bones = bone_count;
    }

    /// Writes one `"op": "homo_body"` part drawn in `role` with its parametric corpus shape spec.
    pub fn homo_body_part(&mut self, name: &str, role: &str, shape: Json) -> Result<(), Error> {
        let material = self.material(role)?;
        let mut shape = shape;
        let skin_ov = self.color_override("skin").map(str::to_owned);
        let eye_ov = self.color_override("eye").map(str::to_owned);
        if skin_ov.is_some() || eye_ov.is_some() {
            let mut cmap = shape.get("colors").cloned().unwrap_or_else(|| Json::obj(std::iter::empty::<(&str, Json)>()));
            if let Some(c) = skin_ov {
                cmap.set("skin", Json::from(c));
            }
            if let Some(c) = eye_ov {
                cmap.set("iris", Json::from(c));
            }
            shape.set("colors", cmap);
        }
        self.parts.push(Json::obj([
            ("name", Json::from(name)),
            ("material", Json::from(material)),
            ("shape", shape),
        ]));
        Ok(())
    }

    /// Declares `"rig": { "body_plan": { "file": file, ... } }` for a file-based body plan.
    pub fn body_plan_file_rig(
        &mut self,
        file: &str,
        scale: Option<f64>,
        scales: &[(&str, f64)],
        bone_count: usize,
    ) {
        let mut o = vec![("file", Json::from(file))];
        if let Some(s) = scale {
            o.push(("scale", ratio(s)));
        }
        if !scales.is_empty() {
            o.push(("scales", Json::obj(scales.iter().map(|(k, v)| (*k, ratio(*v))))));
        }
        self.body_plan_rig(Json::obj(o), bone_count);
    }

    /// Resolves `role_names` through the project's style into a `{"role": "preset", ...}` map for
    /// `"op": "body_plan"`.
    fn resolve_roles_map(&mut self, role_names: &[&str]) -> Result<Json, Error> {
        let mut pairs = Vec::with_capacity(role_names.len());
        for &r in role_names {
            let preset = self.material(r)?;
            pairs.push((r, Json::from(preset)));
        }
        Ok(Json::obj(pairs))
    }

    /// Writes one `"op": "body_plan"` part from an inline `plan` JSON with role-to-style mapping.
    #[allow(clippy::too_many_arguments)]
    pub fn body_plan_part(
        &mut self,
        name: &str,
        base_role: &str,
        plan: Json,
        subdiv: Option<u32>,
        part: Option<&str>,
        role_names: &[&str],
        ops: Vec<Json>,
    ) -> Result<(), Error> {
        let material = self.material(base_role)?;
        let mut shape = vec![("op", Json::from("body_plan")), ("plan", plan)];
        if let Some(sd) = subdiv {
            shape.push(("subdiv", Json::from(sd)));
        }
        if let Some(pt) = part {
            shape.push(("part", Json::from(pt)));
        }
        if !role_names.is_empty() {
            shape.push(("roles", self.resolve_roles_map(role_names)?));
        }
        if let Some(palette) = self.resolve_palette_map(role_names) {
            shape.push(("palette", palette));
        }
        let mut o = vec![
            ("name", Json::from(name)),
            ("material", Json::from(material)),
            ("shape", Json::obj(shape)),
        ];
        if !ops.is_empty() {
            o.push(("ops", Json::Arr(ops)));
        }
        self.parts.push(Json::obj(o));
        Ok(())
    }

    /// Writes one `"op": "body_plan"` part referencing a built-in/library `file`
    /// (`"plans/<name>.plan.json"`) with optional scale/scales and role-to-style mapping.
    #[allow(clippy::too_many_arguments)]
    pub fn body_plan_file_part(
        &mut self,
        name: &str,
        base_role: &str,
        file: &str,
        subdiv: Option<u32>,
        part: Option<&str>,
        scale: Option<f64>,
        scales: &[(&str, f64)],
        role_names: &[&str],
        ops: Vec<Json>,
    ) -> Result<(), Error> {
        let material = self.material(base_role)?;
        let mut shape = vec![("op", Json::from("body_plan")), ("file", Json::from(file))];
        if let Some(sd) = subdiv {
            shape.push(("subdiv", Json::from(sd)));
        }
        if let Some(pt) = part {
            shape.push(("part", Json::from(pt)));
        }
        if let Some(s) = scale {
            shape.push(("scale", ratio(s)));
        }
        if !scales.is_empty() {
            shape.push(("scales", Json::obj(scales.iter().map(|(k, v)| (*k, ratio(*v))))));
        }
        if !role_names.is_empty() {
            shape.push(("roles", self.resolve_roles_map(role_names)?));
        }
        if let Some(palette) = self.resolve_palette_map(role_names) {
            shape.push(("palette", palette));
        }
        let mut o = vec![
            ("name", Json::from(name)),
            ("material", Json::from(material)),
            ("shape", Json::obj(shape)),
        ];
        if !ops.is_empty() {
            o.push(("ops", Json::Arr(ops)));
        }
        self.parts.push(Json::obj(o));
        Ok(())
    }

    /// One-call helper for Part 5 creature/character plans: emits a compact `"rig": {"body_plan": ...}`
    /// (zero mesh duplication) and a role-coloured, analytically-skinned `"op": "body_plan"` part,
    /// defaulting `smooth_angle` to 75° if unset.
    pub fn body_plan(&mut self, builder: &BodyPlanBuilder, base_role: &str, role_names: &[&str]) -> Result<(), Error> {
        if self.smooth_angle.is_none() {
            self.smooth_angle = Some(75.0);
        }
        self.body_plan_rig(Json::obj([("plan", builder.rig_json())]), builder.bone_count());
        self.body_plan_part("body", base_role, builder.to_json(), None, None, role_names, Vec::new())
    }

    /// Writes one landmark-anchored parametric hair/mane/fur part (`"op": "pilus"`) anchored to
    /// `builder` (a creature [`BodyPlanBuilder`]) with deterministic melanin/role dyeing.
    #[allow(clippy::too_many_arguments)]
    pub fn pilus_creature_part(
        &mut self,
        name: &str,
        role: &str,
        style: &str,
        builder: &BodyPlanBuilder,
        length_m: f64,
        density: f64,
        volume: f64,
        part_side: Option<&str>,
    ) -> Result<(), Error> {
        let material = self.material(role)?;
        let dye = self.color_override(role).unwrap_or(&material).to_owned();
        let mut shape = vec![
            ("op", Json::from("pilus")),
            ("style", Json::from(style)),
            ("length", m(length_m)),
            ("density", ratio(density)),
            ("volume", ratio(volume)),
            ("dye", Json::from(dye)),
            ("plan", builder.to_json()),
        ];
        if let Some(p) = part_side {
            shape.push(("part", Json::from(p)));
        }
        self.parts.push(Json::obj([
            ("name", Json::from(name)),
            ("material", Json::from(material)),
            ("shape", Json::obj(shape)),
        ]));
        Ok(())
    }

    /// One-call helper for plans driven by a built-in/library `.plan.json` file with scale and role
    /// overrides.
    pub fn body_plan_file(
        &mut self,
        file: &str,
        bone_count: usize,
        base_role: &str,
        role_names: &[&str],
        scale: Option<f64>,
        scales: &[(&str, f64)],
    ) -> Result<(), Error> {
        if self.smooth_angle.is_none() {
            self.smooth_angle = Some(75.0);
        }
        self.body_plan_file_rig(file, scale, scales, bone_count);
        self.body_plan_file_part("body", base_role, file, None, None, scale, scales, role_names, Vec::new())
    }

    /// A texture graph of the recipe's own (its `textures`), by name.
    pub fn texture(&mut self, name: &str, graph: Json) {
        self.textures.push((name.to_string(), graph));
    }

    /// A box of `size` whose bottom face is centred at `at` (a box stands on y = 0 at the origin).
    pub fn block(&mut self, name: &str, role: &str, bone: &str, size: [f64; 3], at: [f64; 3]) -> Result<(), Error> {
        let shape = Json::obj([("op", Json::from("box")), ("size", v3(size))]);
        self.part(name, role, bone, shape, vec![Json::obj([("op", Json::from("move")), ("by", v3(at))])])
    }

    /// A clip, as the anim library's generator spec.
    pub fn clip(&mut self, spec: Json) {
        self.clips.push(spec);
    }

    /// A gait clip from a footfall pattern at a Froude number, for hips `h` high, on `body`. The
    /// stride, period and duty come from [`gaits::cycle`]: the same spec fits every specimen.
    pub fn gait(&mut self, name: &str, pattern: &str, froude: f64, h: f64, body: &Body) -> Result<gaits::Cycle, Error> {
        let Body { pelvis, head, legs } = *body;
        let p = gaits::pattern(pattern).ok_or_else(|| Error::new("unknown_name", format!("motion.{name}.pattern"), format!("no pattern '{pattern}'")))?;
        let c = gaits::cycle(froude, h, p.walk);
        let legs_json = legs.iter().map(|(key, thigh, shin)| {
            let phase = p.phases.iter().find(|x| x.0 == *key).map_or(0.0, |x| x.1);
            Json::obj([("thigh", Json::from(*thigh)), ("shin", Json::from(*shin)), ("phase", Json::from(phase))])
        });
        let mut o = vec![
            ("name", Json::from(name)),
            ("kind", Json::from("gait")),
            ("duration", Json::from(round(c.period, Unit::Ratio))),
            ("stride", m(c.stride)),
            ("duty", Json::from(round(c.duty, Unit::Ratio))),
            ("note", Json::from(format!("{pattern} at Froude {froude}: {:.2} m/s for hips {:.3} m high. Phases: {}. Stride and duty: {}", c.speed, h, p.source, gaits::SIMILARITY))),
            ("pelvis", Json::from(pelvis)),
        ];
        if let Some(hd) = head {
            o.push(("head", Json::from(hd)));
        }
        o.push(("legs", Json::arr(legs_json)));
        o.push(("lift", m(0.12 * h)));
        o.push(("bounce", m(0.03 * h)));
        self.clip(Json::obj(o));
        Ok(c)
    }

    /// The kind's entry for a clip of the plan's (`None`: the kind does not list it, so it is not
    /// written).
    pub fn motion(&self, name: &str) -> Option<crate::kind::Motion> {
        self.resolved.kind.motion.get(name).cloned()
    }

    /// A measure of what was written, for the specimen's answer.
    pub fn fact(&mut self, name: &str, value: f64, unit: &'static str) {
        self.facts.push((name.to_string(), value, unit));
    }
}

/// A recipe or anims file as text: an object's fields on lines of their own to the second level,
/// and each bone, part or clip on one line, as the library's recipes are written by hand (a
/// pretty print puts every coordinate on a line: a specimen would be ten times as long).
pub fn text(v: &Json) -> String {
    let mut out = String::new();
    lines(v, 0, &mut out);
    out.push('\n');
    out
}

fn lines(v: &Json, depth: usize, out: &mut String) {
    let pad = |n: usize| "  ".repeat(n);
    match v {
        Json::Obj(pairs) if depth <= 1 && !pairs.is_empty() => {
            out.push_str("{\n");
            for (i, (k, x)) in pairs.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&Json::from(k.as_str()).to_string());
                out.push_str(": ");
                lines(x, depth + 1, out);
                out.push_str(if i + 1 < pairs.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(depth));
            out.push('}');
        }
        Json::Arr(items) if depth <= 2 && !items.is_empty() && items.iter().all(|x| matches!(x, Json::Obj(_))) => {
            out.push_str("[\n");
            for (i, x) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&x.to_string());
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(depth));
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// Writes the specimen of `seed` (`None`: the mean) of a resolved kind. `from`: where the kind
/// came from, written into the description (`exemplaria/box_creature/box_creature@<hash>`).
/// A seed above [`crate::draw::MAX_SEED`] is refused: the recipe's JSON could not hold it
/// exactly, and the text would name another seed than the one drawn.
pub fn expand(r: &Resolved, seed: Option<u64>, roles: &dyn Roles, from: &str) -> Result<Expansion, Error> {
    if let Some(x) = seed.filter(|x| *x > crate::draw::MAX_SEED) {
        return Err(Error::new("out_of_range", "seed", format!("seed {x} is above {} (2^53 - 1), the largest a recipe's JSON holds exactly", crate::draw::MAX_SEED)));
    }
    let s = r.draw(seed);
    let mut w = Writing {
        resolved: r,
        roles,
        presets: BTreeMap::new(),
        bones: Vec::new(),
        rig_body_plan: None,
        body_plan_bones: 0,
        rig_homo: None,
        homo_bones: 0,
        smooth_angle: None,
        collider: None,
        wind: None,
        parts: Vec::new(),
        clips: Vec::new(),
        facts: Vec::new(),
        category: None,
        textures: Vec::new(),
    };
    r.plan.write(&s, &mut w)?;
    let name = &r.kind.name;
    let seed_word = seed.map_or_else(|| "the mean (no seed)".to_string(), |x| format!("seed {x}"));
    let mut drawn = format!("{} {} {}", s.size.name, s.size.value, s.size.unit.name());
    for n in &s.numbers {
        drawn.push_str(&format!("; {} {} {}", n.name, n.value, n.unit.name()));
    }
    let traits: Vec<String> = s.traits.iter().map(|(t, v)| format!("{t} {v:+}")).collect();
    let description = format!(
        "A specimen of the kind {name} ({from}), {seed_word}, plan {}. Drawn: {drawn}. Traits: {}. Written by specula-exemplaria: change the kind, not this text (a recipe changed by hand no longer varies by seed).",
        r.plan.name(),
        if traits.is_empty() { "none".to_string() } else { traits.join(", ") }
    );
    let mut top = vec![
        ("recipe", Json::from(1)),
        ("name", Json::from(name.as_str())),
        ("category", Json::from(w.category.unwrap_or_else(|| r.plan.category()))),
        ("description", Json::from(description)),
    ];
    if let Some(x) = seed {
        top.push(("seed", Json::from(x)));
    }
    if let Some(t) = r.kind.levels.get("near") {
        top.push(("budget", Json::obj([("max_triangles", Json::from(*t))])));
    }
    if let Some(sa) = w.smooth_angle {
        top.push(("smooth_angle", Json::from(round(sa, Unit::Degree))));
    }
    if let Some(col) = w.collider {
        top.push(("collider", Json::from(col)));
    }
    if let Some(wind) = w.wind {
        top.push(("wind", wind));
    }
    let counts = Counts {
        bones: if w.rig_homo.is_some() {
            w.homo_bones
        } else if w.rig_body_plan.is_some() {
            w.body_plan_bones
        } else {
            w.bones.len()
        },
        parts: w.parts.len(),
        clips: w.clips.len(),
    };
    if let Some(h_rig) = w.rig_homo {
        top.push(("rig", Json::obj([("homo", h_rig)])));
    } else if let Some(bp_rig) = w.rig_body_plan {
        top.push(("rig", Json::obj([("body_plan", bp_rig)])));
    } else if !w.bones.is_empty() {
        top.push(("rig", Json::obj([("bones", Json::Arr(w.bones))])));
    }
    if !w.textures.is_empty() {
        top.push(("textures", Json::Obj(w.textures)));
    }
    top.push(("parts", Json::Arr(w.parts)));
    let recipe = text(&Json::obj(top));
    let anims = (!w.clips.is_empty()).then(|| {
        text(&Json::obj([
            ("anims", Json::from(1)),
            ("rig", Json::from(name.as_str())),
            ("description", Json::from(format!("The clips of {name}, {seed_word}, written by specula-exemplaria from the plan's motions."))),
            ("clips", Json::Arr(w.clips)),
        ]))
    });
    Ok(Expansion { specimen: s, recipe, anims, facts: w.facts, roles: w.presets.into_iter().collect(), counts })
}
