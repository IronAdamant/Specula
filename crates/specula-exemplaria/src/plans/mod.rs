//! The plans, one file each. A new plan is a file here and one line in [`PLANS`].

pub mod bird;
pub mod box_creature;
pub mod chain;
pub mod tree;
pub mod wheeled;
pub mod winged;

use crate::plan::Plan;

/// Every plan, by name.
pub static PLANS: &[&dyn Plan] = &[
    &box_creature::PLAN,
    &tree::PLAN,
    &wheeled::PLAN,
    &chain::PLAN,
    &bird::PLAN,
    &winged::PLAN,
];
