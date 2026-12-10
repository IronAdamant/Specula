//! A human figure's surface from a measured body: the shape `figure`.
//!
//! [`specula_corpus::Body`] says how long a body's bones are, where its joints stand and how
//! far round each part of it measures. This module puts a surface on that: lines of points
//! with radii ([`crate::sdf`]'s round cones, joined smoothly), meshed like any sculpt. One
//! part of a recipe is one part of a person, each meshed on a grid as fine as it needs (a
//! finger is a third of a trunk's cell):
//!
//! ```text
//! "let": { },
//! "parts": [
//!   { "name": "body",   "material": "skin", "shape": { "op": "figure", "part": "body",   "sex": "female", "stature": 1.70 } },
//!   { "name": "head",   "material": "skin", "shape": { "op": "figure", "part": "head",   "sex": "female", "stature": 1.70 } },
//!   { "name": "hand_l", "material": "skin", "shape": { "op": "figure", "part": "hand_l", "sex": "female", "stature": 1.70 } },
//!   ... hand_r, foot_l, foot_r ]
//! ```
//!
//! The parts overlap where they meet (a hand begins inside the forearm's end), each closed on
//! its own. `"part": "whole"` is everything on one grid: coarse, for a figure seen from afar.
//!
//! **Where each size comes from.** A girth the survey measured is a radius (the girth over
//! two pi) at the height it was measured at. The trunk's sections are as broad and as deep as
//! the survey's breadths and depths at the hips, the waist and the chest. A finger's bones
//! are in the proportions Buryanov and Kotiuk measured on radiographs of 66 adults (2010, Int
//! J Morphol 28(3):755-758; cited as facts, their article is not free for commercial reuse),
//! scaled to the body's own hand. Between the measured places the surface is this module's
//! own: where a limb is thickest along its length, how a knee narrows, how thick a palm is
//! for its girth, how long the small toes are. Those are judged by looking, in the engine,
//! and each look is recorded with what was changed for it (docs/design/FIGURE.md).
//!
//! The figure stands in the pose it is rigged in: arms held out from the sides and legs a
//! little apart ([`specula_corpus::Frame::spread`]), the thumbs forward.

use specula_corpus::{Body, Frame, Joint, Side};

use crate::math3::{self, V3};
use crate::sdf::{Combine, Kind, Modifiers, Prim, SdfNode};

/// The choices no measurement makes about the whole figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shaping {
    /// Degrees each arm is held out from hanging, and each leg from standing straight.
    pub arms: f64,
    pub legs: f64,
    /// How far the parts are melted into each other where they meet, metres.
    pub smooth: f32,
}

impl Default for Shaping {
    fn default() -> Self {
        Shaping { arms: 35.0, legs: 7.0, smooth: 0.025 }
    }
}

/// Which part of the figure a tree is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Everything, for one coarse grid.
    Whole,
    /// The trunk, the neck, the arms to the wrists and the legs to the ankles.
    Body,
    Head,
    Hand(Side),
    Foot(Side),
}

impl Part {
    pub const NAMES: [&'static str; 7] = ["whole", "body", "head", "hand_l", "hand_r", "foot_l", "foot_r"];

    pub fn parse(name: &str) -> Option<Part> {
        Some(match name {
            "whole" => Part::Whole,
            "body" => Part::Body,
            "head" => Part::Head,
            "hand_l" => Part::Hand(Side::Left),
            "hand_r" => Part::Hand(Side::Right),
            "foot_l" => Part::Foot(Side::Left),
            "foot_r" => Part::Foot(Side::Right),
            _ => return None,
        })
    }

    /// How finely a part is meshed unless a recipe says: a finger is a third of a trunk's cell.
    /// A test holds that every part is a closed surface at these, for bodies at the limits.
    pub fn resolution(self) -> u32 {
        match self {
            Part::Body => 112,
            Part::Head => 40,
            Part::Hand(_) => 56,
            Part::Foot(_) => 48,
            Part::Whole => 72,
        }
    }
}

/// The lengths of a finger's bones on Buryanov and Kotiuk's adults, millimetres: the soft tip
/// past the last bone, then the distal, middle and proximal phalanges, then the metacarpal.
/// Thumb (no middle phalanx), index, middle, ring, little.
const FINGERS: [[f32; 5]; 5] = [[5.67, 21.67, 0.0, 31.57, 46.22], [3.84, 15.82, 22.38, 39.78, 68.12], [3.95, 17.40, 26.33, 44.63, 64.60], [3.95, 17.30, 25.65, 41.37, 58.00], [3.73, 15.96, 18.11, 32.74, 53.69]];

/// +1 on the left (+X), -1 on the right.
fn sign(side: Side) -> f32 {
    side.sign() as f32
}

fn point(p: [f64; 3]) -> V3 {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

fn lerp(a: V3, b: V3, t: f32) -> V3 {
    math3::lerp(a, b, t)
}

fn node(kind: Kind) -> SdfNode {
    SdfNode { kind, m: Modifiers::default() }
}

fn cone(a: V3, b: V3, ra: f32, rb: f32) -> SdfNode {
    node(Kind::Prim(Prim::RoundCone { a, b, ra, rb }))
}

fn union(kids: Vec<SdfNode>, smooth: f32) -> SdfNode {
    node(Kind::Group { op: Combine::Near, kids, smooth })
}

/// A column from `a` to `b`: sections `(how far along, half breadth toward side, half depth)`,
/// on a curve from one to the next ([`Prim::Column`]).
fn column(a: V3, b: V3, side: V3, sections: &[(f32, f32, f32)]) -> SdfNode {
    squared(a, b, side, sections, 2.0)
}

/// A [`column`] whose sections are squarer than ellipses (`square`: [`Prim::Column`]).
fn squared(a: V3, b: V3, side: V3, sections: &[(f32, f32, f32)], square: f32) -> SdfNode {
    let mut rows = [[0.0f32; 3]; crate::sdf::MAX_SECTIONS];
    for (row, section) in rows.iter_mut().zip(sections) {
        *row = [section.0, section.1, section.2];
    }
    node(Kind::Prim(Prim::Column { a, b, side, sections: rows, count: sections.len().min(crate::sdf::MAX_SECTIONS) as u8, square }))
}

/// What of `shape` lies in the box from `lo` to `hi`: a fine part is cut where it runs up
/// into the body, and the cut's face is inside the body's own surface.
fn within(shape: SdfNode, lo: V3, hi: V3) -> SdfNode {
    let half = math3::scale(math3::sub(hi, lo), 0.5);
    let mut room = node(Kind::Prim(Prim::Box { half, round: 0.0 }));
    room.m.at = math3::add(lo, half);
    node(Kind::Group { op: Combine::Intersection, kids: vec![shape, room], smooth: 0.0 })
}

/// A ball stretched to three radii, at a place.
fn egg(at: V3, radii: V3) -> SdfNode {
    let mut ball = node(Kind::Prim(Prim::Sphere { radius: radii[0] }));
    ball.m.at = at;
    ball.m.stretch = [1.0, radii[1] / radii[0], radii[2] / radii[0]];
    ball
}

/// A chain: a round cone between every two neighbours of `points` (each a place and a radius).
fn chain(points: &[(V3, f32)], smooth: f32) -> SdfNode {
    union(points.windows(2).map(|w| cone(w[0].0, w[1].0, w[0].1, w[1].1)).collect(), smooth)
}

/// The half thickness of a section that is `breadth` across and `girth` round, taken as two
/// flat sides with a half circle at each end (which is what a row of round bones side by side
/// makes): the girth is twice the flat part and one circle of the thickness.
fn half_thickness(breadth: f32, girth: f32) -> f32 {
    ((girth - 2.0 * breadth) / (std::f32::consts::PI - 2.0) / 2.0).clamp(breadth * 0.08, breadth / 2.0)
}

/// The other half-axis of an ellipse that is `girth` round and `half` across one way
/// (Ramanujan's perimeter, solved by halving): what a limb is deep when it cannot be as wide
/// as a circle of its girth.
fn other_half(girth: f32, half: f32) -> f32 {
    let round = |a: f32, b: f32| std::f32::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
    let (mut low, mut high) = (half * 0.25, half * 4.0);
    for _ in 0..28 {
        let middle = (low + high) / 2.0;
        if round(half, middle) < girth {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) / 2.0
}

/// How square the trunk's sections are ([`Prim::Column`]'s `square`): a person's trunk is
/// flatter in front and behind than an ellipse as broad and as deep. With ellipses a tape round
/// the waist read 6% short of the survey's and round the hips 2% short; at 3 both are within
/// 2%, and at 4 the waist is 5% over. (The chest is still short, by what is not there: the
/// muscles that go to the arms.)
const TRUNK_SQUARE: f32 = 3.0;

/// A body's sizes and its posed frame, read once.
struct Sizes<'a> {
    body: &'a Body,
    frame: Frame,
    /// How far the posed figure stands lower than the body's straight one, metres.
    drop: f32,
    smooth: f32,
}

impl Sizes<'_> {
    fn at(&self, joint: Joint) -> V3 {
        point(self.frame.at(joint))
    }

    /// A dimension in metres.
    fn m(&self, name: &str) -> f32 {
        (self.body.dimension(name).unwrap_or(0.0) / 1000.0) as f32
    }

    /// A girth as the radius of a circle that far round.
    fn round(&self, name: &str) -> f32 {
        self.m(name) / (2.0 * std::f32::consts::PI)
    }

    /// A height the survey measured, on the posed figure.
    fn height(&self, name: &str) -> f32 {
        self.m(name) - self.drop
    }

    /// The trunk from the hips to the base of the neck as one column of the sections the
    /// survey measured (hips, waist, chest), eased from one to the next, sloping in from the
    /// shoulders to the neck; the swell of the buttocks and of the chest on it; the neck.
    fn trunk(&self) -> Vec<SdfNode> {
        let neck = self.at(Joint::Neck);
        let shoulder = self.at(Joint::Shoulder(Side::Left));
        let neck_base = self.round("neck_circumference_base");
        let (hip_half, seat_half) = (self.m("hip_breadth") / 2.0, self.m("buttock_depth") / 2.0);
        let (chest_half, chest_deep) = (self.m("chest_breadth") / 2.0, self.m("chest_depth") / 2.0);
        // Heights, from the hips up (the column's rounded end closes it below them, between
        // the tops of the thighs).
        let hips = self.height("buttock_height");
        let waist = self.at(Joint::Waist)[1].max(hips + 0.02);
        let chest = self.at(Joint::Chest)[1].max(waist + 0.02);
        let top = (shoulder[1] - 0.012).max(chest + 0.02);
        let t = |y: f32| (y - hips) / (top - hips);
        let (wide, deep) = (shoulder[0] * 0.86, chest_deep * 0.74);
        // The survey's chest depth is from the back to the chest's foremost point: on a woman
        // the ribs are shallower than that and the breasts make up the rest. A man's chest is
        // the column alone: three tries at a swell for the muscle (v6, v7, v11) each read as
        // breasts or as one mound, so it waits for a shape made from the plates of the muscle.
        let male = self.body.sex() == specula_corpus::Sex::Male;
        let ribs = if male { 1.0 } else { 0.90 };
        let column_of_sections = squared(
            [0.0, hips, 0.0],
            [0.0, top, 0.0],
            [1.0, 0.0, 0.0],
            &[
                (0.0, hip_half * 0.97, seat_half * 0.90),
                (t(waist), self.m("waist_breadth") / 2.0, self.m("waist_depth") / 2.0),
                (t(chest), chest_half, chest_deep * ribs),
                (1.0, wide, deep),
            ],
            TRUNK_SQUARE,
        );
        // The column's rounded end would hang some centimetres under the crotch: it is cut at
        // the height the survey measured the crotch at (the thighs' tops close it over).
        let mut parts = vec![within(column_of_sections, [-2.0, self.height("crotch_height"), -2.0], [2.0, top + 2.0, 2.0])];
        for side in Side::BOTH {
            let x = sign(side);
            // A buttock behind each hip, and the chest's swell in front of each side of it.
            // (Its reach behind is a share of the seat's half depth less 6 mm: with the share
            // alone every body measured 6 to 7 mm too deep here, whatever its size, which is
            // what the blend with the trunk adds, and on a slight body that was 3.8%.)
            parts.push(egg([x * hip_half * 0.46, hips - seat_half * 0.10, -seat_half * 0.52], [hip_half * 0.50, seat_half * 0.95, seat_half * 0.62 - 0.006]));
            if !male {
                parts.push(egg([x * chest_half * 0.46, chest, chest_deep * 0.50], [chest_half * 0.48, chest_deep * 0.62, chest_deep * 0.60]));
            }
        }
        // From the neck's base a muscle slopes down to each shoulder (the trunk's column ends
        // in a rounded top under it: a column's own top would be a shelf).
        let upper_r = self.round("biceps_circumference_flexed");
        for side in Side::BOTH {
            let joint = self.at(Joint::Shoulder(side));
            parts.push(cone([0.0, neck[1] - 0.035, neck[2] - 0.012], [joint[0] * 0.92, joint[1] + upper_r * 0.25, joint[2] - 0.005], neck_base * 0.92, upper_r * 0.82));
        }
        parts.push(self.neck_column());
        parts
    }

    /// The neck, from under the collar to the skull's base. The head's part has it too.
    fn neck_column(&self) -> SdfNode {
        let (neck, head) = (self.at(Joint::Neck), self.at(Joint::Head));
        let (neck_base, neck_r) = (self.round("neck_circumference_base"), self.round("neck_circumference"));
        let foot = neck[1] - 0.05;
        column([0.0, foot, neck[2] - 0.004], [0.0, head[1] + 0.02, head[2] + 0.008], [1.0, 0.0, 0.0], &[(0.0, neck_base * 1.04, neck_base * 0.96), (0.45, neck_r * 1.02, neck_r), (1.0, neck_r * 0.98, neck_r * 0.98)])
    }

    /// The forearm, elbow to wrist: broader than deep at the wrist (its breadth in the palm's
    /// plane, the thumb forward). The hand's part has it too.
    fn fore_column(&self, side: Side) -> SdfNode {
        let (elbow, wrist) = (self.at(Joint::Elbow(side)), self.at(Joint::Wrist(side)));
        let (fore_r, wrist_r) = (self.round("forearm_circumference_flexed"), self.round("wrist_circumference"));
        column(elbow, wrist, [0.0, 0.0, 1.0], &[(0.0, fore_r * 0.92, fore_r * 0.92), (0.24, fore_r * 1.02, fore_r * 0.98), (0.80, wrist_r * 1.22, wrist_r * 0.90), (1.0, wrist_r * 1.16, wrist_r * 0.84)])
    }

    /// The shank, knee to ankle, the calf set behind the shin. The foot's part has it too.
    fn shank_column(&self, side: Side) -> SdfNode {
        let (knee, ankle) = (self.at(Joint::Knee(side)), self.at(Joint::Ankle(side)));
        let (lower_r, calf_r, ankle_r) = (self.round("lower_thigh_circumference"), self.round("calf_circumference"), self.round("ankle_circumference"));
        let knee_r = lower_r * 0.93;
        let set_back = |p: V3, by: f32| [p[0], p[1], p[2] - by];
        column(
            set_back(knee, 0.004),
            set_back(ankle, 0.002),
            [1.0, 0.0, 0.0],
            &[(0.0, knee_r, knee_r * 1.02), (0.30, calf_r * 0.98, calf_r * 1.04), (0.66, (calf_r + ankle_r) / 2.0 * 0.90, (calf_r + ankle_r) / 2.0 * 0.94), (0.92, ankle_r * 0.98, ankle_r * 1.04), (1.0, ankle_r * 0.96, ankle_r * 1.0)],
        )
    }

    /// An arm from the shoulder to the wrist: two columns, the upper one swelling at the
    /// shoulder's muscle and at the arm's.
    fn arm(&self, side: Side) -> SdfNode {
        let (shoulder, elbow) = (self.at(Joint::Shoulder(side)), self.at(Joint::Elbow(side)));
        let (upper_r, fore_r) = (self.round("biceps_circumference_flexed") * 0.96, self.round("forearm_circumference_flexed"));
        let upper = column(shoulder, elbow, [0.0, 0.0, 1.0], &[(0.0, upper_r * 1.12, upper_r * 1.16), (0.20, upper_r * 1.06, upper_r * 1.08), (0.45, upper_r, upper_r), (0.85, fore_r * 0.90, fore_r * 0.90), (1.0, fore_r * 0.92, fore_r * 0.92)]);
        union(vec![upper, self.fore_column(side)], self.smooth * 0.5)
    }

    /// A leg from the hip to the ankle: two columns.
    fn leg(&self, side: Side) -> SdfNode {
        let (hip, knee) = (self.at(Joint::Hip(side)), self.at(Joint::Knee(side)));
        let (thigh_r, lower_r) = (self.round("thigh_circumference"), self.round("lower_thigh_circumference"));
        let knee_r = lower_r * 0.93;
        // A thigh's top is not round, and its flesh is not centred on its bone. Two of them
        // lie side by side within the hips' breadth: where its girth was measured (under the
        // buttock) each reaches from a finger's breadth short of the body's middle line, where
        // the legs part, out to the hips' side, and is as deep from back to front as its girth
        // leaves. So the column starts inward of the hip joint and comes to the knee.
        let furrow = ((hip[1] - (self.height("crotch_height") - 0.02)) / (hip[1] - knee[1]).max(0.05)).clamp(0.08, 0.4);
        let (inner, outer) = (0.015, self.m("hip_breadth") / 2.0 * 0.985);
        let across = ((outer - inner) / 2.0).clamp(thigh_r * 0.6, thigh_r);
        let deep = other_half(self.m("thigh_circumference"), across);
        let top = [sign(side) * ((inner + across) - knee[0].abs() * furrow) / (1.0 - furrow), hip[1], hip[2]];
        let thigh = column(top, knee, [1.0, 0.0, 0.0], &[(0.0, across * 0.92, deep * 0.80), (furrow, across, deep), (0.86, lower_r, lower_r), (1.0, knee_r, knee_r * 1.02)]);
        // The kneecap, in front of the joint.
        let cap = egg([knee[0], knee[1] + knee_r * 0.10, knee[2] + knee_r * 0.62], [knee_r * 0.50, knee_r * 0.58, knee_r * 0.46]);
        union(vec![thigh, self.shank_column(side), cap], self.smooth * 0.5)
    }

    /// The box a fine part is cut by (`lo`, `hi`): the part is what of it lies inside, and the
    /// body is what of it lies outside, less a few millimetres' overlap, so that no surface
    /// is made twice (two copies of one surface on two grids show as a ragged line).
    fn room(&self, part: Part) -> (V3, V3) {
        match part {
            Part::Hand(side) => {
                let (wrist, tip) = (self.at(Joint::Wrist(side)), self.at(Joint::Fingertip(side)));
                let (low, high) = (math3::vmin(wrist, tip), math3::vmax(wrist, tip));
                ([low[0] - 0.14, low[1] - 0.14, low[2] - 0.2], [high[0] + 0.14, wrist[1] + 0.05, high[2] + 0.2])
            }
            Part::Foot(side) => {
                let (ankle, heel, toe) = (self.at(Joint::Ankle(side)), self.at(Joint::Heel(side)), self.at(Joint::Toe(side)));
                ([ankle[0] - 0.2, -0.1, heel[2] - 0.1], [ankle[0] + 0.2, ankle[1] + 0.07, toe[2] + 0.1])
            }
            _ => {
                let (neck, head, vertex) = (self.at(Joint::Neck), self.at(Joint::Head), self.at(Joint::Vertex));
                ([-0.3, lerp(neck, head, 0.35)[1], -0.3], [0.3, vertex[1] + 0.1, 0.3])
            }
        }
    }

    /// A limb (or the trunk) with the room of the fine part that ends it taken out, a little
    /// short of the cut. Each room is taken out of its own limb only: a hand's room is a box
    /// some 14 cm wider than the hand, and taken out of the whole body it bit the hip and the
    /// thigh of a figure whose arms hang (a quarter of the body's volume at 0 degrees).
    fn without(&self, limb: SdfNode, part: Part) -> SdfNode {
        const OVERLAP: f32 = 0.004;
        let (mut lo, mut hi) = self.room(part);
        // A hand's and a foot's cut is their room's top; the head's is its bottom.
        if part == Part::Head {
            lo[1] += OVERLAP;
        } else {
            hi[1] -= OVERLAP;
        }
        let half = math3::scale(math3::sub(hi, lo), 0.5);
        let mut room = node(Kind::Prim(Prim::Box { half, round: 0.0 }));
        room.m.at = math3::add(lo, half);
        node(Kind::Group { op: Combine::Difference, kids: vec![limb, room], smooth: 0.0 })
    }

    /// A hand: four metacarpals side by side for the palm, three bones to each finger, a
    /// thumb from the heel of the hand. The thumb is forward (+Z); the palm faces the thigh.
    fn hand(&self, side: Side) -> SdfNode {
        let (wrist, knuckle, tip) = (self.at(Joint::Wrist(side)), self.at(Joint::Knuckle(side)), self.at(Joint::Fingertip(side)));
        let along = math3::normalize(math3::sub(tip, wrist));
        // Across the hand, toward the thumb: forward, squared to the hand's length.
        let forward = [0.0, 0.0, 1.0];
        let across = math3::normalize(math3::sub(forward, math3::scale(along, math3::dot(forward, along))));
        let breadth = self.m("hand_breadth");
        let half = half_thickness(breadth, self.m("hand_circumference"));
        // The paper's bones at this hand's size: its middle finger is what the frame's is.
        let size = math3::length(math3::sub(tip, knuckle)) / (FINGERS[2][0] + FINGERS[2][1] + FINGERS[2][2] + FINGERS[2][3]);
        let place = |from: V3, far: f32, side_by: f32| math3::add(math3::add(from, math3::scale(along, far)), math3::scale(across, side_by));
        // The forearm itself, as the body has it: where the two parts overlap they are one
        // surface, and the hand's is cut off inside the body's.
        let mut parts = vec![self.fore_column(side)];
        let finger_r = (breadth / 4.0) * 0.42;
        // Index (ray 1) to little (ray 4): the index on the thumb's side.
        for (ray, bones) in FINGERS.iter().copied().enumerate().skip(1) {
            let offset = (2.5 - ray as f32) * (breadth - 2.0 * finger_r) / 3.0;
            // Where this finger's knuckle is: across the palm, and as much nearer or further
            // than the middle one as its metacarpal is shorter or longer.
            let reach = math3::dot(math3::sub(knuckle, wrist), along) + (bones[4] - FINGERS[2][4]) * size;
            let root = place(wrist, reach, offset);
            let heel = place(wrist, reach * 0.12, offset * 0.62);
            parts.push(cone(heel, root, half * 0.92, half * 0.86));
            // The finger: a little toward the palm with each bone, as a hand at rest. (The palm
            // faces the thigh: along x across points there on the left hand, and away on the right.)
            let curl = [0.10, 0.24, 0.40f32];
            let palmward = math3::scale(math3::cross(along, across), sign(side));
            let mut joint = root;
            let mut points = vec![(root, finger_r * 1.04)];
            for (i, length) in [bones[3], bones[2], bones[1] + bones[0]].into_iter().enumerate() {
                let lean = curl[i];
                // The fingers fan a little apart, the index toward the thumb.
                let fan = (2.5 - ray as f32) * 0.07;
                let step = math3::normalize(math3::add(math3::add(math3::scale(along, (1.0 - lean * lean).max(0.0).sqrt()), math3::scale(palmward, lean)), math3::scale(across, fan)));
                // The last bone ends a tip's radius short, so that the finger is as long as measured.
                let radius = finger_r * [0.96, 0.88, 0.78][i];
                let reach = length * size - if i == 2 { radius } else { 0.0 };
                joint = math3::add(joint, math3::scale(step, reach));
                points.push((joint, radius));
            }
            parts.push(chain(&points, 0.002));
        }
        // The thumb: its metacarpal from the heel of the hand, out and forward.
        let bones = FINGERS[0];
        let base = place(wrist, 0.012, breadth * 0.30);
        let out = math3::normalize(math3::add(math3::scale(along, 0.72), math3::scale(across, 0.69)));
        let first = math3::add(base, math3::scale(out, bones[4] * size));
        let further = math3::normalize(math3::add(math3::scale(along, 0.86), math3::scale(across, 0.50)));
        let second = math3::add(first, math3::scale(further, bones[3] * size));
        let thumb_r = finger_r * 1.22;
        let end = math3::add(second, math3::scale(further, (bones[1] + bones[0]) * size - thumb_r * 0.86));
        parts.push(chain(&[(base, half * 0.95), (first, thumb_r * 1.05), (second, thumb_r * 0.95), (end, thumb_r * 0.86)], 0.004));
        let (lo, hi) = self.room(Part::Hand(side));
        within(union(parts, 0.006), lo, hi)
    }

    /// A foot: a heel, an instep from the ankle, the body of the foot lower toward the ball,
    /// and five toes.
    fn foot(&self, side: Side) -> SdfNode {
        let (ankle, heel, ball, toe) = (self.at(Joint::Ankle(side)), self.at(Joint::Heel(side)), self.at(Joint::Ball(side)), self.at(Joint::Toe(side)));
        let ankle_r = self.round("ankle_circumference");
        let (heel_r, ball_half) = (self.m("heel_breadth") / 2.0, self.m("foot_breadth_horizontal") / 2.0);
        let x = ankle[0];
        // The body of the foot: a column from the heel to the ball, as broad as measured at
        // each, as high as the heel there and a third as high at the ball; its line comes down
        // from the heel's middle to the ball's, so that both rest on the ground and the middle
        // of the foot is off it (an arch).
        let (heel_high, ball_high) = (heel_r * 0.95, ball_half * 0.36);
        let sole = column([x, heel_high, heel[2] + heel_r], [x, ball_high, ball[2]], [1.0, 0.0, 0.0], &[(0.0, heel_r, heel_high), (0.5, ball_half * 0.84, heel_high * 0.70), (1.0, ball_half * 0.96, ball_high)]);
        let mut parts = vec![sole];
        // The heel under the ankle, and the instep from the ankle forward and down.
        // The shank itself, as the body has it: where the two parts overlap they are one
        // surface, and the foot's is cut off inside the body's.
        parts.push(self.shank_column(side));
        // The heel and the instep begin inside the shank (narrower than it at the ankle): begun
        // as wide as it, they make a ledge there that the body's coarser grid cuts into a sawtooth.
        parts.push(chain(&[(ankle, ankle_r * 0.78), ([x, heel_r * 0.95, heel[2] + heel_r * 1.02], heel_r * 0.95)], 0.01));
        parts.push(chain(&[(ankle, ankle_r * 0.76), ([x, heel_high * 0.80, lerp(ankle, ball, 0.55)[2]], ball_half * 0.52)], 0.012));
        // Five toes from the ball's line, the great toe on the inside and as long as the foot
        // is measured; the others each shorter (no survey here measures them).
        let inward = -sign(side);
        let shares = [1.0, 0.94, 0.86, 0.76, 0.64f32];
        let radii = [0.0125, 0.0092, 0.0086, 0.0080, 0.0074f32];
        let toes = toe[2] - ball[2];
        let room = 2.0 * ball_half - 2.0 * radii[0];
        for i in 0..5 {
            let across = x + inward * (room / 2.0) - inward * room * (i as f32 / 4.0) * 0.96;
            // The ball's line slants back toward the little toe.
            let from = ball[2] - toes * 0.20 * i as f32 / 4.0 - 0.004;
            let r = radii[i] * (ball_half / 0.047);
            let reach = from + (toes + 0.004) * shares[i] - r;
            parts.push(chain(&[([across, r * 1.1, from], r * 1.08), ([across, r * 1.02, (from + reach) / 2.0], r), ([across, r, reach], r * 0.95)], 0.002));
        }
        let (lo, hi) = self.room(Part::Foot(side));
        within(union(parts, 0.008), lo, hi)
    }

    /// A head: the skull as broad and as long as measured, a face and a jaw under it, and
    /// the neck it sits on. (A face's features are their own work.)
    fn head(&self) -> SdfNode {
        let (head, vertex) = (self.at(Joint::Head), self.at(Joint::Vertex));
        let (breadth, length) = (self.m("head_breadth"), self.m("head_length"));
        // The skull's height: from the top of the head to the ear's opening, and as much again
        // less a fifth below it.
        let top = vertex[1] - head[1];
        let mut skull = node(Kind::Prim(Prim::Sphere { radius: breadth / 2.0 }));
        skull.m.at = [0.0, vertex[1] - top * 0.92, 0.012];
        skull.m.stretch = [1.0, top * 0.92 / (breadth / 2.0), length / breadth];
        // The face: from the brow down to the chin, narrower than the skull and forward of it.
        let face = self.m("menton_sellion_length");
        let cheeks = self.m("bizygomatic_breadth") / 2.0;
        let chin_y = head[1] + top * 0.10 - face * 0.92;
        let mut jaw = chain(&[([0.0, head[1] + top * 0.05, length * 0.20], cheeks * 0.86), ([0.0, chin_y + cheeks * 0.42, length * 0.27], cheeks * 0.50)], 0.0);
        jaw.m.stretch = [1.0, 1.0, 0.86];
        // The neck itself, as the body has it, cut at its middle.
        let (lo, hi) = self.room(Part::Head);
        within(union(vec![skull, jaw, self.neck_column()], 0.02), lo, hi)
    }
}

/// The names of a figure's bones and of each one's parent, parents first: the names the
/// engine's motion tools look for (`hips`, a spine up to `head`, `thigh_*`, `shin_*`, `foot_*`,
/// `upperarm_*`, `forearm_*`, `hand_*`; left is +X). Every body has these, so one motion
/// drives them all.
pub const BONES: [(&str, Option<&str>); 18] = [
    ("root", None),
    ("hips", Some("root")),
    ("spine", Some("hips")),
    ("chest", Some("spine")),
    ("neck", Some("chest")),
    ("head", Some("neck")),
    ("upperarm_l", Some("chest")),
    ("upperarm_r", Some("chest")),
    ("forearm_l", Some("upperarm_l")),
    ("forearm_r", Some("upperarm_r")),
    ("hand_l", Some("forearm_l")),
    ("hand_r", Some("forearm_r")),
    ("thigh_l", Some("hips")),
    ("thigh_r", Some("hips")),
    ("shin_l", Some("thigh_l")),
    ("shin_r", Some("thigh_r")),
    ("foot_l", Some("shin_l")),
    ("foot_r", Some("shin_r")),
];

/// A body's skeleton, in the pose its surface is made in: each of [`BONES`] from one of the
/// frame's joints to the next (the root on the ground under the hips; a hand to its knuckles
/// and a foot to its ball: fingers and toes have no bones of their own yet). The joints are where
/// the body's own measures put them, so the bones lie inside the surface [`tree`] makes of
/// the same body and shaping, by construction.
pub fn bones(body: &Body, shaping: &Shaping) -> Vec<crate::rig::Bone> {
    let frame = body.frame().spread(shaping.arms, shaping.legs);
    let at = |joint: Joint| point(frame.at(joint));
    let ends = |name: &str| -> (V3, V3) {
        let side = if name.ends_with("_r") { Side::Right } else { Side::Left };
        match name.trim_end_matches("_l").trim_end_matches("_r") {
            "hips" => (at(Joint::Pelvis), at(Joint::Waist)),
            "spine" => (at(Joint::Waist), at(Joint::Chest)),
            "chest" => (at(Joint::Chest), at(Joint::Neck)),
            "neck" => (at(Joint::Neck), at(Joint::Head)),
            "head" => (at(Joint::Head), at(Joint::Vertex)),
            "upperarm" => (at(Joint::Shoulder(side)), at(Joint::Elbow(side))),
            "forearm" => (at(Joint::Elbow(side)), at(Joint::Wrist(side))),
            "hand" => (at(Joint::Wrist(side)), at(Joint::Knuckle(side))),
            "thigh" => (at(Joint::Hip(side)), at(Joint::Knee(side))),
            "shin" => (at(Joint::Knee(side)), at(Joint::Ankle(side))),
            "foot" => (at(Joint::Ankle(side)), at(Joint::Ball(side))),
            _ => ([0.0; 3], [0.0; 3]),
        }
    };
    BONES
        .iter()
        .map(|(name, parent)| {
            let (head, tail) = ends(name);
            crate::rig::Bone { name: (*name).to_string(), parent: parent.and_then(|p| BONES.iter().position(|(n, _)| *n == p)), head, tail }
        })
        .collect()
}

/// How thick the flesh round each of [`BONES`] is, metres (half a breadth, or a girth as a
/// circle's radius), for [`crate::rig::Rig::bind_fleshed`]: a figure's vertices bind by how
/// many of a bone's own radii away they are, so the hips keep their sides.
pub fn flesh(body: &Body) -> Vec<f32> {
    let m = |name: &str| (body.dimension(name).unwrap_or(0.0) / 1000.0) as f32;
    let round = |name: &str| m(name) / (2.0 * std::f32::consts::PI);
    let frame = body.frame();
    BONES
        .iter()
        .map(|(name, _)| match name.trim_end_matches("_l").trim_end_matches("_r") {
            "hips" => m("hip_breadth") / 2.0,
            "spine" => m("waist_breadth") / 2.0,
            "chest" => m("chest_breadth") / 2.0,
            "neck" => round("neck_circumference"),
            "head" => m("head_breadth") / 2.0,
            "upperarm" => round("biceps_circumference_flexed"),
            "forearm" => round("forearm_circumference_flexed"),
            "hand" => m("hand_breadth") / 2.0,
            "thigh" => round("thigh_circumference"),
            "shin" => round("calf_circumference"),
            // A foot's flesh reaches from the ankle back and down to the heel: farther than
            // half its breadth, and a heel that far from the ankle is still the foot's.
            "foot" => math3::length(math3::sub(point(frame.at(Joint::Heel(Side::Left))), point(frame.at(Joint::Ankle(Side::Left))))),
            _ => 0.0,
        })
        .collect()
}

/// The distance tree of one part of a body's surface.
pub fn tree(body: &Body, shaping: &Shaping, part: Part) -> SdfNode {
    let straight = body.frame();
    let frame = straight.spread(shaping.arms, shaping.legs);
    let drop = (straight.at(Joint::Pelvis)[1] - frame.at(Joint::Pelvis)[1]) as f32;
    let sizes = Sizes { body, frame, drop, smooth: shaping.smooth };
    let limbs = || {
        let mut parts = sizes.trunk();
        for side in Side::BOTH {
            parts.push(sizes.arm(side));
            parts.push(sizes.leg(side));
        }
        parts
    };
    match part {
        Part::Body => {
            let mut parts = vec![sizes.without(union(sizes.trunk(), shaping.smooth), Part::Head)];
            for side in Side::BOTH {
                parts.push(sizes.without(sizes.arm(side), Part::Hand(side)));
                parts.push(sizes.without(sizes.leg(side), Part::Foot(side)));
            }
            union(parts, shaping.smooth)
        }
        Part::Head => sizes.head(),
        Part::Hand(side) => sizes.hand(side),
        Part::Foot(side) => sizes.foot(side),
        // One coarse grid cannot hold a finger or a toe: a mitten and a shoe.
        Part::Whole => {
            let mut parts = limbs();
            parts.push(sizes.head());
            for side in Side::BOTH {
                let (wrist, knuckle, tip) = (sizes.at(Joint::Wrist(side)), sizes.at(Joint::Knuckle(side)), sizes.at(Joint::Fingertip(side)));
                let palm = sizes.m("hand_breadth") * 0.34;
                parts.push(chain(&[(wrist, sizes.round("wrist_circumference")), (knuckle, palm), (lerp(knuckle, tip, 0.8), palm * 0.7)], 0.01));
                let (ankle, heel, ball, toe) = (sizes.at(Joint::Ankle(side)), sizes.at(Joint::Heel(side)), sizes.at(Joint::Ball(side)), sizes.at(Joint::Toe(side)));
                let (heel_r, ball_r) = (sizes.m("heel_breadth") / 2.0, sizes.m("foot_breadth_horizontal") / 2.0 * 0.62);
                parts.push(chain(&[(ankle, sizes.round("ankle_circumference")), ([heel[0], heel_r, heel[2] + heel_r], heel_r), ([ball[0], ball_r, ball[2]], ball_r), ([toe[0], ball_r * 0.7, toe[2] - ball_r * 0.7], ball_r * 0.7)], 0.01));
            }
            union(parts, shaping.smooth)
        }
    }
}

/// A figure's mesh measured as a tape and calipers measure a person: cut by a plane, each closed
/// curve of the cut has a breadth, a depth and the girth of a tape drawn tight about it (its
/// convex hull's perimeter). The figure's own test holds the figure with it, and the person
/// made by [`crate::homo`] is held with the same.
pub mod measure {
    use crate::math3;

    /// One closed curve of a surface cut by a plane: where it lies across (`[0]`: x, or the
    /// plane's first direction) and from back to front (`[1]`: z, or its second), and how far
    /// round a tape drawn tight about it would be.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Ring {
        pub lo: [f32; 2],
        pub hi: [f32; 2],
        pub girth: f32,
    }

    impl Ring {
        pub fn breadth(&self) -> f32 {
            self.hi[0] - self.lo[0]
        }
        pub fn depth(&self) -> f32 {
            self.hi[1] - self.lo[1]
        }
        /// Whether the point `[a, b]` of the plane lies within the curve's box.
        pub fn holds(&self, p: [f32; 2]) -> bool {
            p[0] > self.lo[0] && p[0] < self.hi[0] && p[1] > self.lo[1] && p[1] < self.hi[1]
        }
    }

    /// The curves a surface (`positions`, `tris`, its vertices shared where its triangles meet)
    /// is cut in by the level plane at `y`, from the figure's right to its left.
    pub fn cut(positions: &[[f32; 3]], tris: &[[u32; 3]], y: f32) -> Vec<Ring> {
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        let mut crossed = std::collections::BTreeMap::new();
        let (mut points, mut parent): (Vec<[f32; 2]>, Vec<usize>) = (Vec::new(), Vec::new());
        for t in tris {
            let mut met = Vec::with_capacity(2);
            for k in 0..3 {
                let (i, j) = (t[k], t[(k + 1) % 3]);
                let (a, b) = (positions[i as usize], positions[j as usize]);
                if (a[1] < y) != (b[1] < y) {
                    let id = *crossed.entry((i.min(j), i.max(j))).or_insert_with(|| {
                        let along = (y - a[1]) / (b[1] - a[1]);
                        points.push([a[0] + along * (b[0] - a[0]), a[2] + along * (b[2] - a[2])]);
                        parent.push(parent.len());
                        points.len() - 1
                    });
                    met.push(id);
                }
            }
            if let [a, b] = met[..] {
                let (a, b) = (root(&mut parent, a), root(&mut parent, b));
                parent[a] = b;
            }
        }
        let mut curves = std::collections::BTreeMap::<usize, Vec<[f32; 2]>>::new();
        for (i, point) in points.iter().enumerate() {
            curves.entry(root(&mut parent, i)).or_default().push(*point);
        }
        let mut rings: Vec<Ring> = curves
            .into_values()
            .map(|mut at| {
                // A tape drawn tight lies on the curve's hull (Andrew's chain).
                at.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
                let turn = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
                let mut hull: Vec<[f32; 2]> = Vec::new();
                for pass in 0..2 {
                    let start = hull.len();
                    let order: Vec<[f32; 2]> = if pass == 0 { at.clone() } else { at.iter().rev().copied().collect() };
                    for p in order {
                        while hull.len() >= start + 2 && turn(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                            hull.pop();
                        }
                        hull.push(p);
                    }
                    hull.pop();
                }
                let girth = (0..hull.len()).map(|i| math3::length(math3::sub([hull[i][0], 0.0, hull[i][1]], [hull[(i + 1) % hull.len()][0], 0.0, hull[(i + 1) % hull.len()][1]]))).sum();
                let lo = at.iter().fold([f32::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
                let hi = at.iter().fold([f32::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
                Ring { lo, hi, girth }
            })
            .collect();
        rings.sort_by(|a, b| a.lo[0].total_cmp(&b.lo[0]));
        rings
    }

    /// The curves of the cut square to `axis` through `origin` (a limb's girth is taken square
    /// to its bone), in the plane's own directions: `[0]` along `toward` (made square to the
    /// axis), `[1]` across both. The point `origin` is `[0, 0]` of the plane.
    pub fn cut_across(positions: &[[f32; 3]], tris: &[[u32; 3]], origin: [f32; 3], axis: [f32; 3], toward: [f32; 3]) -> Vec<Ring> {
        let e = math3::normalize(axis);
        let s = math3::normalize(math3::sub(toward, math3::scale(e, math3::dot(toward, e))));
        let w = math3::cross(e, s);
        let local: Vec<[f32; 3]> = positions
            .iter()
            .map(|p| {
                let d = math3::sub(*p, origin);
                [math3::dot(d, s), math3::dot(d, e), math3::dot(d, w)]
            })
            .collect();
        cut(&local, tris, 0.0)
    }

    /// The curve across the figure's middle line (left is +X).
    pub fn middle(rings: &[Ring]) -> Option<Ring> {
        rings.iter().copied().find(|r| r.lo[0] < 0.0 && r.hi[0] > 0.0)
    }

    /// A mesh's vertices shared by place (a mesh whose vertices were split, for normals or by
    /// part, is one surface again for [`cut`]): the positions once each and the triangles on them.
    pub fn welded(positions: &[[f32; 3]], indices: &[u32]) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        let mut at = std::collections::BTreeMap::<[u32; 3], u32>::new();
        let mut out = Vec::new();
        let ids: Vec<u32> = positions
            .iter()
            .map(|p| {
                *at.entry(p.map(f32::to_bits)).or_insert_with(|| {
                    out.push(*p);
                    (out.len() - 1) as u32
                })
            })
            .collect();
        let tris = indices.as_chunks::<3>().0.iter().map(|t| [ids[t[0] as usize], ids[t[1] as usize], ids[t[2] as usize]]).collect();
        (out, tris)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdf::{mesh, MeshOptions, MAX_WORK};
    use specula_corpus::Sex;

    /// Directed edges not matched by as many reverse edges: 0 for a closed surface. (Where
    /// two sheets of it come within a cell of each other, between two fingers or at the top
    /// of the thighs, the mesher joins them along an edge four faces share: closed still, and
    /// counted apart, below, as what a finer grid or a wider pose would part.)
    fn unbalanced(shape: &crate::shape::Shape) -> usize {
        let mut welded = shape.clone();
        welded.weld_exact();
        let mut edges = std::collections::BTreeMap::new();
        for t in &welded.tris {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        edges.iter().filter(|(&(a, b), &n)| edges.get(&(b, a)).copied().unwrap_or(0) != n).count()
    }

    fn built(body: &Body, part: Part, resolution: u32) -> crate::shape::Shape {
        let opts = MeshOptions { resolution, bounds: None, seed: 1, max_triangles: 200_000, max_work: MAX_WORK, color: [1.0; 4] };
        mesh(&tree(body, &Shaping::default(), part), &opts).unwrap_or_else(|e| panic!("{part:?}: {}", e.message)).0
    }

    /// Each part is a closed surface where the body's frame says it is; the body is as tall
    /// as its shoulders and stands to its ankles; together they hold about the volume the
    /// body's weight says (a body is about as dense as water).
    #[test]
    fn a_figures_parts_are_closed_and_where_the_body_is() {
        for sex in Sex::BOTH {
            let body = Body::typical(sex);
            let stature = body.stature() as f32;
            let mut litres = 0.0;
            for (part, resolution) in [(Part::Body, 80), (Part::Head, 40), (Part::Hand(Side::Left), 80), (Part::Hand(Side::Right), 80), (Part::Foot(Side::Left), 48), (Part::Foot(Side::Right), 48)] {
                let shape = built(&body, part, resolution);
                assert_eq!(unbalanced(&shape), 0, "{} {part:?} at {resolution} is not closed", sex.name());
                // The head and the feet are clean surfaces outright; the body and the hands
                // may join two sheets along a few edges (thighs, fingers).
                let joined = shape.open_edge_count();
                assert!(joined <= if matches!(part, Part::Head | Part::Foot(_)) { 0 } else { 12 }, "{} {part:?} at {resolution}: {joined} edges where two sheets join", sex.name());
                let bounds = shape.bounds();
                match part {
                    Part::Head => assert!((bounds.max[1] - stature).abs() < 0.02 && bounds.max[1] - bounds.min[1] < 0.42, "{bounds:?}"),
                    Part::Foot(side) => {
                        assert!(bounds.min[1] > -0.012 && bounds.min[1] < 0.006 && bounds.max[1] < 0.2, "{} {part:?} {bounds:?}", sex.name());
                        let length = bounds.max[2] - bounds.min[2];
                        let measured = (body.dimension("foot_length").unwrap() / 1000.0) as f32;
                        assert!((length - measured).abs() < 0.015, "{} foot: {length} long, measured {measured}", sex.name());
                        assert!((bounds.max[0] + bounds.min[0]) * sign(side) > 0.0);
                    }
                    Part::Hand(side) => assert!((bounds.max[0] + bounds.min[0]) * sign(side) > 0.6 && bounds.max[1] < 1.1, "{bounds:?}"),
                    _ => assert!(bounds.min[1] > 0.02 && bounds.max[1] > stature * 0.8 && bounds.max[1] < stature * 0.97, "{bounds:?}"),
                }
                litres += shape.signed_volume() * 1000.0;
            }
            let weight = body.weight() as f32;
            assert!(litres > weight * 0.8 && litres < weight * 1.25, "{}: {litres} litres for {weight} kg", sex.name());
        }
    }

    use measure::{middle, Ring};

    fn cut(shape: &crate::shape::Shape, y: f32) -> Vec<Ring> {
        measure::cut(&shape.positions, &shape.tris, y)
    }

    /// The left leg's curve (left is +X), in the old figure's pose.
    fn left_leg(rings: &[Ring]) -> Option<Ring> {
        rings.iter().copied().find(|r| r.lo[0] > -0.02 && r.lo[0] < 0.12 && r.hi[0] < 0.26)
    }

    /// What the figure's surface measures where the survey measured people, as rows of
    /// `(what, the figure's metres, the body's metres)`.
    fn measures(body: &Body) -> Vec<(&'static str, f32, f32)> {
        let shape = built(body, Part::Body, 112);
        let shaping = Shaping::default();
        let straight = body.frame();
        let drop = (straight.at(Joint::Pelvis)[1] - straight.spread(shaping.arms, shaping.legs).at(Joint::Pelvis)[1]) as f32;
        let m = |name: &str| (body.dimension(name).unwrap() / 1000.0) as f32;
        let height = |name: &str| m(name) - drop;
        let mut rows = Vec::new();
        let none = Ring { lo: [0.0; 2], hi: [0.0; 2], girth: 0.0 };
        let chest = middle(&cut(&shape, height("chest_height"))).unwrap_or(none);
        assert!((chest.lo[0] + chest.hi[0]).abs() < 0.004, "the chest is not the same on both sides: {chest:?}");
        rows.push(("chest breadth", chest.breadth(), m("chest_breadth")));
        rows.push(("chest depth", chest.depth(), m("chest_depth")));
        rows.push(("chest girth", chest.girth, m("chest_circumference")));
        let waist = middle(&cut(&shape, height("waist_height_omphalion"))).unwrap_or(none);
        rows.push(("waist breadth", waist.breadth(), m("waist_breadth")));
        rows.push(("waist depth", waist.depth(), m("waist_depth")));
        rows.push(("waist girth", waist.girth, m("waist_circumference")));
        let hips = middle(&cut(&shape, height("buttock_height"))).unwrap_or(none);
        rows.push(("hip breadth", hips.breadth(), m("hip_breadth")));
        rows.push(("buttock depth", hips.depth(), m("buttock_depth")));
        rows.push(("buttock girth", hips.girth, m("buttock_circumference")));
        // Where the legs part: the highest level at which nothing crosses the middle line.
        let mut parts_at = height("crotch_height") - 0.2;
        while parts_at < height("crotch_height") + 0.2 && middle(&cut(&shape, parts_at + 0.005)).is_none() {
            parts_at += 0.005;
        }
        rows.push(("where the legs part", parts_at, height("crotch_height")));
        let girth_at = |y: f32| left_leg(&cut(&shape, y)).map_or(0.0, |r| r.girth);
        rows.push(("thigh girth", girth_at(parts_at - 0.02), m("thigh_circumference")));
        rows.push(("lower thigh girth", girth_at(height("knee_height_midpatella") + 0.06), m("lower_thigh_circumference")));
        let (knee, ankle) = (height("knee_height_midpatella"), height("lateral_malleolus_height"));
        let calf = (0..40).map(|i| girth_at(ankle + 0.12 + (knee - 0.06 - ankle - 0.12) * i as f32 / 39.0)).fold(0.0, f32::max);
        rows.push(("calf girth", calf, m("calf_circumference")));
        // The armpit: going up from the chest, where the trunk's curve first takes an arm in.
        let mut armpit = height("chest_height");
        while armpit < height("acromial_height") && middle(&cut(&shape, armpit)).is_some_and(|r| r.breadth() < m("chest_breadth") * 1.3) {
            armpit += 0.005;
        }
        rows.push(("armpit height", armpit, height("axilla_height")));
        let top = shape.bounds().max[1];
        rows.push(("neck girth", middle(&cut(&shape, top - 0.012)).unwrap_or(none).girth, m("neck_circumference")));
        rows
    }

    /// Printed, for looking at: `cargo test -p specula-model --lib figure_measures -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints a table for a person to read; the test after it holds the same numbers"]
    fn figure_measures() {
        let mut table = String::new();
        for (name, body) in [
            ("typical woman", Body::typical(Sex::Female)),
            ("typical man", Body::typical(Sex::Male)),
            ("slight woman", Body::with_build(Sex::Female, 1.70, -1.2).unwrap()),
            ("heavy man", Body::with_build(Sex::Male, 1.72, 2.0).unwrap()),
            ("tall slight man", Body::with_build(Sex::Male, 1.98, -3.0).unwrap()),
            ("short slight woman", Body::with_build(Sex::Female, 1.42, -1.5).unwrap()),
            ("short slight man", Body::with_build(Sex::Male, 1.62, -2.5).unwrap()),
            ("tall slight woman", Body::with_build(Sex::Female, 1.82, -3.0).unwrap()),
        ] {
            table += &format!("{name}
");
            for (what, figure, measured) in measures(&body) {
                table += &format!("  {what:22} figure {:6.1} cm   body {:6.1} cm   {:+5.1}%
", figure * 100.0, measured * 100.0, (figure / measured - 1.0) * 100.0);
            }
        }
        println!("{table}");
    }

    /// The figure measures what its body does, where the survey measured people: cut at the
    /// chest, the waist and the hips it is as broad and as deep as the body's rows say, and
    /// round the waist, the hips, a thigh, a calf and the neck a tape reads what they say.
    /// Two things are held more loosely, each for a reason that is the figure's: the legs
    /// part a few centimetres under the measured crotch (the two thighs' surfaces melt into
    /// each other there); and round the chest a tape reads a twentieth (women) to a sixth
    /// (men) short, because no section as broad and as deep as the survey's chest can be as
    /// far round as its chest girth: on a person the tape also passes over the muscles that
    /// go to the arms, which the figure does not have.
    #[test]
    fn the_figure_measures_what_its_body_does() {
        // (The four slight bodies at the limits are the review of the squarer trunk's: on them
        // the buttocks came out 3.0 to 3.8% too deep, past this test's 3%, which then held two
        // bodies and did not see it.)
        for (name, body) in [
            ("typical woman", Body::typical(Sex::Female)),
            ("heavy man", Body::with_build(Sex::Male, 1.72, 2.0).unwrap()),
            ("tall slight man", Body::with_build(Sex::Male, 1.98, -3.0).unwrap()),
            ("short slight woman", Body::with_build(Sex::Female, 1.42, -1.5).unwrap()),
            ("short slight man", Body::with_build(Sex::Male, 1.62, -2.5).unwrap()),
            ("tall slight woman", Body::with_build(Sex::Female, 1.82, -3.0).unwrap()),
        ] {
            for (what, figure, measured) in measures(&body) {
                let off = figure / measured - 1.0;
                let (least, most) = match what {
                    "chest girth" => (-0.17, 0.0),
                    "where the legs part" => (-0.08, 0.01),
                    "armpit height" => (-0.02, 0.02),
                    what if what.ends_with("girth") => (-0.05, 0.05),
                    _ => (-0.03, 0.03),
                };
                assert!(off >= least && off <= most, "{name}: {what} is {:.1} cm on the figure and {:.1} cm on the body ({:+.1}%)", figure * 100.0, measured * 100.0, off * 100.0);
            }
        }
    }

    /// A body's bones are a valid rig, under the names motion looks for, and lie inside its
    /// surface: every bone's two ends and its middle are in one of the six parts (the root
    /// is on the ground and is not asked), and each side's bones mirror the other's.
    #[test]
    fn a_bodys_bones_lie_inside_its_surface() {
        for body in [Body::typical(Sex::Female), Body::with_build(Sex::Male, 1.85, -1.0).unwrap()] {
            let shaping = Shaping::default();
            let rig = crate::rig::Rig { bones: bones(&body, &shaping) };
            rig.validate().unwrap();
            assert_eq!(rig.len(), BONES.len());
            let parts: Vec<_> = [Part::Body, Part::Head, Part::Hand(Side::Left), Part::Hand(Side::Right), Part::Foot(Side::Left), Part::Foot(Side::Right)]
                .iter()
                .map(|part| tree(&body, &shaping, *part))
                .collect();
            // (The top of the head is on the surface itself: an end may be that, to 4 mm.)
            let inside = |p: V3| parts.iter().any(|part| crate::sdf::field_at(part, p) < 0.004);
            for bone in &rig.bones[1..] {
                for t in [0.0, 0.5, 1.0] {
                    let p = lerp(bone.head, bone.tail, t);
                    assert!(inside(p), "{} of {} m: {} at {t} ({p:?}) is outside the surface", body.sex().name(), body.stature(), bone.name);
                }
            }
            for name in ["upperarm", "forearm", "hand", "thigh", "shin", "foot"] {
                let (l, r) = (&rig.bones[rig.find(&format!("{name}_l")).unwrap()], &rig.bones[rig.find(&format!("{name}_r")).unwrap()]);
                assert!((l.head[0] + r.head[0]).abs() < 1e-5 && (l.head[1] - r.head[1]).abs() < 1e-5 && l.head[0] > 0.0, "{name}: {:?} {:?}", l.head, r.head);
            }
        }
    }

    /// Every part is a closed surface at the resolution a recipe gets by default, for bodies
    /// at the limits as for the typical ones, and the hands at two other resolutions at which
    /// they were not. (The first review of part 4's slice 2 found three or four edges without
    /// a partner on the hands of the heaviest short woman and of a long-legged one; the second
    /// found why: where three vertices land within micrometres of each other between two
    /// fingers, the triangle among them was under the least area a triangle may have and was
    /// dropped, and its neighbours stayed. The mesher now closes such a triangle by its
    /// shortest edge.)
    #[test]
    fn every_part_is_closed_at_its_default_resolution() {
        let short = specula_corpus::ansur::statures(Sex::Female)[0] / 1000.0 + 0.01;
        let bodies = [
            ("typical woman", Body::typical(Sex::Female)),
            ("typical man", Body::typical(Sex::Male)),
            ("short heavy woman", Body::with_build(Sex::Female, short, 2.5).unwrap()),
            ("long-legged woman", Body::typical(Sex::Female).with_trait("legs", 3.0).unwrap()),
            ("tall slight man", Body::with_build(Sex::Male, 1.95, -1.5).unwrap()),
            ("large-handed man", Body::typical(Sex::Male).with_trait("hands", 3.0).unwrap()),
        ];
        for (name, body) in &bodies {
            for part in [Part::Body, Part::Head, Part::Hand(Side::Left), Part::Hand(Side::Right), Part::Foot(Side::Left), Part::Foot(Side::Right)] {
                let also: &[u32] = if matches!(part, Part::Hand(_)) { &[64, 72] } else { &[] };
                for resolution in [part.resolution()].into_iter().chain(also.iter().copied()) {
                    let shape = built(body, part, resolution);
                    assert_eq!(unbalanced(&shape), 0, "{name}: {part:?} at {resolution} has edges without a partner");
                }
            }
        }
    }

    /// The body is whole however the arms are held, from hanging to the widest pose a recipe
    /// may ask for: about the same volume, closed, and its thigh bones inside it. (With the
    /// hands' rooms taken out of the whole body, arms hanging cut the thighs away.)
    #[test]
    fn the_body_is_whole_however_the_arms_hang() {
        let body = Body::typical(Sex::Female);
        let build = |arms: f64| {
            let shaping = Shaping { arms, ..Shaping::default() };
            let opts = MeshOptions { resolution: 80, bounds: None, seed: 1, max_triangles: 200_000, max_work: MAX_WORK, color: [1.0; 4] };
            let tree = tree(&body, &shaping, Part::Body);
            let shape = mesh(&tree, &opts).unwrap_or_else(|e| panic!("arms {arms}: {}", e.message)).0;
            (shape, tree, bones(&body, &shaping))
        };
        let usual = build(Shaping::default().arms).0.signed_volume();
        for arms in [0.0, 5.0, 12.0, 60.0] {
            let (shape, tree, rig) = build(arms);
            assert_eq!(unbalanced(&shape), 0, "arms {arms}: not closed");
            let volume = shape.signed_volume();
            assert!((volume / usual - 1.0).abs() < 0.04, "arms {arms}: {volume} against {usual} at the usual pose");
            for name in ["thigh_l", "thigh_r"] {
                let bone = rig.iter().find(|b| b.name == name).unwrap();
                for t in [0.1, 0.5, 0.9] {
                    assert!(crate::sdf::field_at(&tree, lerp(bone.head, bone.tail, t)) < 0.0, "arms {arms}: {name} at {t} is outside the body");
                }
            }
        }
    }

    /// A limb's other half-axis: a circle's girth gives the circle back, and a section
    /// narrower than that circle is deeper.
    #[test]
    fn a_limb_too_narrow_for_its_girth_is_deeper() {
        let round = other_half(2.0 * std::f32::consts::PI * 0.1, 0.1);
        assert!((round - 0.1).abs() < 1e-4, "{round}");
        let narrow = other_half(2.0 * std::f32::consts::PI * 0.1, 0.08);
        assert!(narrow > 0.115 && narrow < 0.125, "{narrow}");
    }

    /// A heavier body of the same stature is a bigger figure; the same body is the same figure.
    #[test]
    fn the_figure_follows_the_body() {
        let slight = built(&Body::with_build(Sex::Female, 1.65, -1.0).unwrap(), Part::Body, 64).signed_volume();
        let heavy = built(&Body::with_build(Sex::Female, 1.65, 2.0).unwrap(), Part::Body, 64).signed_volume();
        assert!(heavy > slight * 1.25, "{heavy} against {slight}");
        let (a, b) = (built(&Body::typical(Sex::Male), Part::Whole, 40), built(&Body::typical(Sex::Male), Part::Whole, 40));
        assert_eq!(a.positions, b.positions);
        assert_eq!(Part::NAMES.map(|n| Part::parse(n).is_some()), [true; 7]);
        assert_eq!(Part::parse("tail"), None);
    }

    /// A palm's thickness is found from its breadth and its girth: a section 80 mm across and
    /// 190 mm round is about 26 mm thick.
    #[test]
    fn a_sections_thickness_follows_its_breadth_and_girth() {
        let half = half_thickness(0.08, 0.19);
        assert!(half > 0.011 && half < 0.016, "{half}");
        // A circle's is its radius.
        let r = half_thickness(0.1, std::f32::consts::PI * 0.1);
        assert!((r - 0.05).abs() < 1e-4, "{r}");
    }
}
