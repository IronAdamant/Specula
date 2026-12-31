//! The plans, one file each. A new plan is a file here and one line in [`PLANS`].

pub mod arm;
pub mod arthropod;
pub mod biped;
pub mod bird;
pub mod box_creature;
pub mod chain;
pub mod hover;
pub mod landform;
pub mod plant;
pub mod quadruped;
pub mod quadruped_sockets;
pub mod rigid;
pub mod skeleton;
pub mod tracked;
pub mod tree;
pub mod walker;
pub mod water;
pub mod wheeled;
pub mod winged;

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
    &chain::PLAN,
    &bird::PLAN,
    &plant::PLAN,
    &landform::PLAN,
    &water::PLAN,
    &arthropod::PLAN,
    &biped::PLAN,
    &winged::PLAN,
];
