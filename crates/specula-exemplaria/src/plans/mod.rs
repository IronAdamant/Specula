//! The plans, one file each. A new plan is a file here and one line in [`PLANS`].

pub mod arm;
pub mod box_creature;
pub mod hover;
pub mod quadruped;
pub mod rigid;
pub mod skeleton;
pub mod tracked;
pub mod tree;
pub mod walker;
pub mod wheeled;

use crate::plan::Plan;

/// Every plan, by name.
pub static PLANS: &[&dyn Plan] = &[
    &box_creature::PLAN,
    &tree::PLAN,
    &wheeled::PLAN,
    &tracked::PLAN,
    &arm::PLAN,
    &hover::PLAN,
    &walker::PLAN,
    &skeleton::PLAN,
    &quadruped::PLAN,
];
