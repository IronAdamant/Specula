//! The plans, one file each. A new plan is a file here and one line in [`PLANS`].

pub mod box_creature;
pub mod landform;
pub mod plant;
pub mod tree;
pub mod water;
pub mod wheeled;

use crate::plan::Plan;

/// Every plan, by name.
pub static PLANS: &[&dyn Plan] = &[
    &box_creature::PLAN,
    &tree::PLAN,
    &wheeled::PLAN,
    &plant::PLAN,
    &landform::PLAN,
    &water::PLAN,
];
