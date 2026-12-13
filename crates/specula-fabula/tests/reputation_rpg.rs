use specula_core::hash::StableHasher;
use specula_fabula::{Reputation, ReputationState, Rpg, RpgState};

const REP_DOC: &str = r#"{
  "format": "specula.reputation.v1",
  "default_bounds": { "min": -100, "max": 100 },
  "tiers": [
    { "id": "hostile", "label": { "key": "rep.hostile", "text": "Hostile" }, "min": -100, "max": -25 },
    { "id": "wary",    "label": { "key": "rep.wary",    "text": "Wary" },    "min": -24,  "max": -1 },
    { "id": "neutral", "label": { "key": "rep.neutral", "text": "Neutral" }, "min": 0,    "max": 49 },
    { "id": "trusted", "label": { "key": "rep.trusted", "text": "Trusted" }, "min": 50,   "max": 100 }
  ],
  "factions": {
    "watch": {
      "name": { "key": "f.watch", "text": "The Watch" },
      "initial": 0,
      "spillover": [{ "target": "guild", "num": -1, "den": 2 }]
    },
    "guild": {
      "name": { "key": "f.guild", "text": "The Guild" },
      "initial": 0,
      "spillover": [{ "target": "nomads", "num": 1, "den": 2 }]
    },
    "nomads": {
      "name": { "key": "f.nomads", "text": "Nomads" },
      "initial": 0
    }
  },
  "npcs": {
    "warden": {
      "name": { "key": "n.warden", "text": "Warden Mirek" },
      "faction": "watch",
      "initial": 10,
      "bounds": { "min": 0, "max": 20 },
      "tiers": [
        { "id": "cool", "label": { "key": "t.cool", "text": "Cool" }, "min": 0, "max": 9 },
        { "id": "warm", "label": { "key": "t.warm", "text": "Warm" }, "min": 10, "max": 20 }
      ],
      "spillover": [{ "target": "watch", "num": 1, "den": 3 }]
    }
  }
}"#;

const RPG_DOC: &str = r#"{
  "format": "specula.rpg.v1",
  "max_level": 5,
  "start_level": 2,
  "xp_curve": [0, 100, 250, 500, 900],
  "points_per_level": 2,
  "perk_points_per_level": 1,
  "attributes": {
    "grit":  { "name": { "key": "a.grit",  "text": "Grit" },  "base": 5, "min": 1, "max": 20, "per_level": 1 },
    "focus": { "name": { "key": "a.focus", "text": "Focus" }, "base": 4, "min": 1, "max": 20, "per_level": 0 }
  },
  "derived": {
    "max_hp": {
      "name": { "key": "d.hp", "text": "Max HP" },
      "min": 10,
      "max": 500,
      "expr": {
        "add": [
          { "const": 50 },
          { "add": [{ "mul": [{ "var": "grit" }, { "const": 10 }] }, { "mul": [{ "var": "level" }, { "const": 5 }] }] }
        ]
      }
    },
    "crit_milli": {
      "name": { "key": "d.crit", "text": "Crit (thousandths)" },
      "scale": 1000,
      "min": 0,
      "max": 750,
      "expr": { "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 2] }
    },
    "safe_ratio": {
      "name": { "key": "d.ratio", "text": "Safe Ratio" },
      "expr": { "div_or": [{ "var": "max_hp" }, { "sub": [{ "var": "focus" }, { "const": 4 }] }, { "const": 42 }] }
    }
  },
  "perks": {
    "iron_nerve": {
      "name": { "key": "p.iron", "text": "Iron Nerve" },
      "description": { "key": "p.iron.d", "text": "+2 Grit and Ward." },
      "min_level": 3,
      "cost": 1,
      "attr_req": { "grit": 7 },
      "bonuses": { "grit": 2, "max_hp": 15 },
      "unlocks_ability": "ward"
    },
    "bulwark": {
      "name": { "key": "p.bulwark", "text": "Bulwark" },
      "description": { "key": "p.bulwark.d", "text": "Requires Iron Nerve." },
      "min_level": 4,
      "cost": 1,
      "requires": ["iron_nerve"],
      "bonuses": { "max_hp": 30 }
    }
  },
  "equipment_slots": {
    "lantern": { "name": { "key": "slot.lantern", "text": "Lantern" } }
  },
  "equipment_bonuses": {
    "silver_lantern": {
      "slot": "lantern",
      "min_level": 2,
      "bonuses": { "focus": 4, "max_hp": 10 }
    },
    "elder_lantern": {
      "slot": "lantern",
      "min_level": 5,
      "bonuses": { "focus": 8 }
    }
  }
}"#;

#[test]
fn reputation_state_one_hop_spillover_clamping_and_tier_notices() {
    let rep = Reputation::parse("assets/reputation.json", REP_DOC).unwrap();
    assert!(rep.validate("assets/reputation.json").is_empty());

    let mut state = ReputationState::from_def(&rep);
    assert_eq!(state.score(&rep, "warden"), Some(10));
    assert_eq!(state.tier_id(&rep, "warden"), Some("warm"));

    // Odd delta tests exact integer truncation toward zero: 55 * (-1) / 2 == -27.
    let out = state.apply_delta(&rep, "watch", 55).unwrap();
    assert_eq!(state.score(&rep, "watch"), Some(55));
    assert_eq!(state.score(&rep, "guild"), Some(-27));
    // Strictly 1-hop: guild -> nomads must NOT fire.
    assert_eq!(state.score(&rep, "nomads"), Some(0));
    assert_eq!(out.changes.len(), 2);
    assert_eq!(out.tier_changes.len(), 2);
    assert_eq!((out.tier_changes[0].target.as_str(), out.tier_changes[0].old_tier.as_str(), out.tier_changes[0].new_tier.as_str()), ("watch", "neutral", "trusted"));
    assert_eq!((out.tier_changes[1].target.as_str(), out.tier_changes[1].old_tier.as_str(), out.tier_changes[1].new_tier.as_str()), ("guild", "neutral", "hostile"));
    assert!(out.tier_changes[1].from_spillover);

    // Clamping + custom bounds on NPC warden (0..=20), with 1/3 spillover to watch.
    let w_out = state.apply_delta(&rep, "warden", -15).unwrap();
    assert_eq!(state.score(&rep, "warden"), Some(0));
    assert_eq!(state.tier_id(&rep, "warden"), Some("cool"));
    assert_eq!(state.score(&rep, "watch"), Some(50)); // 55 + (-15 * 1 / 3) = 50
    assert_eq!(w_out.tier_changes.len(), 1);
    assert_eq!(w_out.tier_changes[0].target, "warden");

    // set_score applies directly without spillover and emits tier change when crossing boundaries.
    let set_out = state.set_score(&rep, "watch", -500).unwrap();
    assert_eq!(state.score(&rep, "watch"), Some(-100));
    assert_eq!(state.score(&rep, "guild"), Some(-27)); // unchanged (no spillover)
    assert_eq!(set_out.tier_changes[0].new_tier, "hostile");

    assert_eq!(state.apply_delta(&rep, "ghost", 5).unwrap_err().code, "unknown_subject");
    let json = state.to_json(&rep);
    assert_eq!(json.get("format").and_then(specula_core::Json::as_i64), Some(1));
    assert_eq!(json.get("scores").and_then(|s| s.get("watch")).and_then(specula_core::Json::as_i64), Some(-100));
    assert_eq!(json.get("scores").and_then(|s| s.get("warden")).and_then(specula_core::Json::as_i64), Some(0));
    assert_eq!(json.get("tiers").and_then(|t| t.get("watch")).and_then(specula_core::Json::as_str), Some("hostile"));
    assert_eq!(json.get("tiers").and_then(|t| t.get("warden")).and_then(specula_core::Json::as_str), Some("cool"));
}

#[test]
fn reputation_rejects_hostile_ratios_overlaps_and_collisions() {
    let over_one = REP_DOC.replace(r#""num": -1, "den": 2"#, r#""num": -3, "den": 2"#);
    assert!(Reputation::parse("r.json", &over_one).unwrap_err().iter().any(|p| p.code == "spillover_exceeds_one"));

    let zero_num = REP_DOC.replace(r#""num": -1, "den": 2"#, r#""num": 0, "den": 2"#);
    assert!(Reputation::parse("r.json", &zero_num).unwrap_err().iter().any(|p| p.code == "zero_spillover"));

    let overlap = REP_DOC.replace(r#""min": -24,  "max": -1"#, r#""min": -25,  "max": -1"#);
    assert!(Reputation::parse("r.json", &overlap).unwrap_err().iter().any(|p| p.code == "tier_overlap"));

    let collide = REP_DOC.replace(r#""warden": {"#, r#""watch": {"#);
    assert!(Reputation::parse("r.json", &collide).unwrap_err().iter().any(|p| p.code == "subject_collision"));

    let bad_init = REP_DOC.replace(r#""initial": 10,"#, r#""initial": 25,"#);
    assert!(Reputation::parse("r.json", &bad_init).unwrap_err().iter().any(|p| p.code == "out_of_range"));
}

#[test]
fn rpg_state_start_level_multi_level_up_perks_equipment_and_derived_stats() {
    let rpg = Rpg::parse("assets/rpg.json", RPG_DOC).unwrap();
    assert!(rpg.validate("assets/rpg.json").is_empty());

    let mut state = RpgState::from_def(&rpg);
    // start_level = 2 initializes XP from xp_curve[1] = 100.
    assert_eq!((state.level, state.xp), (2, 100));
    assert_eq!(state.effective_attr(&rpg, "grit"), Some(5));
    // safe_ratio divides by (focus - 4) == 0 -> DivOr fallback 42!
    assert_eq!(state.eval_derived(&rpg, "safe_ratio"), Ok(42));
    assert_eq!(state.eval_derived(&rpg, "max_hp"), Ok(50 + 5 * 10 + 2 * 5)); // 110

    // Multi-level-up from level 2 (100 XP) -> level 4 (550 XP): +2 levels => +4 attr pts, +2 perk pts.
    let xp_out = state.grant_xp(&rpg, 450).unwrap();
    assert_eq!((xp_out.old_level, xp_out.new_level, xp_out.levels_gained), (2, 4, 2));
    assert_eq!((xp_out.points_awarded, xp_out.perk_points_awarded), (4, 2));
    assert_eq!(state.effective_attr(&rpg, "grit"), Some(7)); // base 5 + 2*per_level(1)

    // Spend 2 points on grit -> 9; equip silver_lantern (+4 focus, +10 max_hp).
    assert_eq!(state.spend_points(&rpg, "grit", 2), Ok(9));
    assert_eq!(state.equip(&rpg, "elder_lantern").unwrap_err().code, "level_too_low");
    assert_eq!(state.equip(&rpg, "silver_lantern"), Ok(None));
    assert_eq!(state.effective_attr(&rpg, "focus"), Some(8));
    assert_eq!(state.eval_derived(&rpg, "crit_milli"), Ok(100)); // 8 * 25 / 2 = 100

    // Unlock prerequisite perk chain: bulwark fails before iron_nerve, succeeds after.
    assert_eq!(state.unlock_perk(&rpg, "bulwark").unwrap_err().code, "missing_prerequisite");
    let p1 = state.unlock_perk(&rpg, "iron_nerve").unwrap();
    assert_eq!(p1.unlocks_ability.as_deref(), Some("ward"));
    let p2 = state.unlock_perk(&rpg, "bulwark").unwrap();
    assert_eq!(p2.cost_paid, 1);
    assert_eq!(state.unspent_perk_points, 0);

    // Effective grit = 5 + 2(lvl) + 2(spent) + 2(iron_nerve) = 11.
    assert_eq!(state.effective_attr(&rpg, "grit"), Some(11));
    // max_hp = 50 + 11*10 + 4*5 = 180, plus bonuses 15(iron_nerve) + 30(bulwark) + 10(lantern) = 235.
    assert_eq!(state.eval_derived(&rpg, "max_hp"), Ok(235));
    // safe_ratio = 235 / (8 - 4) = 58.
    assert_eq!(state.eval_derived(&rpg, "safe_ratio"), Ok(58));

    // Unequip removes lantern bonuses cleanly.
    assert_eq!(state.unequip(&rpg, "lantern"), Ok(Some("silver_lantern".to_owned())));
    assert_eq!(state.eval_derived(&rpg, "max_hp"), Ok(225));
}

#[test]
fn rpg_rejects_xp_overflow_derived_overflow_cycles_and_unreachable_perks() {
    let rpg = Rpg::parse("assets/rpg.json", RPG_DOC).unwrap();
    let mut state = RpgState::from_def(&rpg);
    assert_eq!(state.grant_xp(&rpg, -10).unwrap_err().code, "negative_xp");
    assert_eq!(state.grant_xp(&rpg, i64::MAX).unwrap_err().code, "xp_overflow");

    // Parse-time XP > MAX_XP / > i64::MAX rejected.
    let huge_xp = RPG_DOC.replace("900", "9999999999999999999");
    assert!(Rpg::parse("g.json", &huge_xp).unwrap_err().iter().any(|p| p.code == "bad_xp"));

    // Interval overflow in derived AST (1_000_000_000 * 1_000_000_000 * 100 > i64::MAX).
    let overflow_expr = RPG_DOC.replace(
        r#"{ "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 2] }"#,
        r#"{ "mul": [{ "const": 1000000000 }, { "mul": [{ "const": 1000000000 }, { "const": 100 }] }] }"#,
    );
    let ov_rpg = Rpg::parse("g.json", &overflow_expr).unwrap();
    assert!(ov_rpg.validate("g.json").iter().any(|p| p.code == "derived_overflow"));

    // Cyclic perk prerequisites caught with exact cycle path.
    let perk_cycle = RPG_DOC.replace(r#""min_level": 3,"#, r#""min_level": 3, "requires": ["bulwark"],"#);
    let pc_rpg = Rpg::parse("g.json", &perk_cycle).unwrap();
    let pc_errs = pc_rpg.validate("g.json");
    assert!(pc_errs.iter().any(|p| p.code == "perk_cycle" && p.message.contains("->")), "{pc_errs:?}");

    // Unreachable perk attribute requirement (grit >= 99 while grit.max == 20).
    let bad_req = RPG_DOC.replace(r#""attr_req": { "grit": 7 }"#, r#""attr_req": { "grit": 99 }"#);
    let br_rpg = Rpg::parse("g.json", &bad_req).unwrap();
    assert!(br_rpg.validate("g.json").iter().any(|p| p.code == "unreachable_perk"));
}

#[test]
fn reputation_and_rpg_twin_run_hashes_are_deterministic() {
    let run = || -> u64 {
        let rep = Reputation::parse("r.json", REP_DOC).unwrap();
        let rpg = Rpg::parse("g.json", RPG_DOC).unwrap();
        let mut rs = ReputationState::from_def(&rep);
        let mut gs = RpgState::from_def(&rpg);
        rs.apply_delta(&rep, "watch", 37).unwrap();
        rs.apply_delta(&rep, "warden", -4).unwrap();
        gs.grant_xp(&rpg, 400).unwrap();
        gs.spend_points(&rpg, "grit", 2).unwrap();
        gs.equip(&rpg, "silver_lantern").unwrap();
        gs.unlock_perk(&rpg, "iron_nerve").unwrap();

        let mut h = StableHasher::new();
        rs.hash_state(&mut h);
        gs.hash_state(&rpg, &mut h);
        h.finish()
    };
    assert_eq!(run(), run());
}

#[test]
fn inverted_programmatic_bounds_never_panic_on_clamp() {
    let mut rep = Reputation::parse("r.json", REP_DOC).unwrap();
    if let Some(w) = rep.factions.get_mut("watch") {
        w.bounds.min = 50;
        w.bounds.max = -50;
    }
    let mut rs = ReputationState::from_def(&rep);
    assert!(rs.apply_delta(&rep, "watch", 10).is_ok());
    assert!(rs.set_score(&rep, "watch", 200).is_ok());

    let mut rpg = Rpg::parse("g.json", RPG_DOC).unwrap();
    if let Some(a) = rpg.attributes.get_mut("grit") {
        a.min = 30;
        a.max = 10;
    }
    if let Some(d) = rpg.derived.get_mut("max_hp") {
        d.min = Some(500);
        d.max = Some(100);
    }
    let gs = RpgState::from_def(&rpg);
    assert!(gs.effective_attr(&rpg, "grit").is_some());
    assert!(gs.eval_derived(&rpg, "max_hp").is_ok());
    let iv = specula_fabula::rpg::Interval::new(0, 1000).clamp_opt(Some(500), Some(100));
    assert_eq!((iv.lo, iv.hi), (100, 500));
}

#[test]
fn dynamic_crossing_clamp_bounds_are_rejected_at_validation() {
    // R2-M3: `clamp(x, grit, 10)` where `grit` spans [1, 50] can have lo > hi at runtime and
    // must be rejected by `Interval::clamp_bounds` & `Rpg::validate()`.
    let bad_clamp = RPG_DOC.replace(
        r#"{ "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 2] }"#,
        r#"{ "clamp": [{ "var": "focus" }, { "var": "grit" }, { "const": 10 }] }"#,
    );
    let rpg = Rpg::parse("g.json", &bad_clamp).unwrap();
    let probs = rpg.validate("g.json");
    assert!(
        probs.iter().any(|p| p.code == "bad_clamp_bounds" && p.at == "derived.crit_milli.expr"),
        "crossing dynamic clamp bounds must fail validation: {probs:?}"
    );
    // Sound non-crossing dynamic clamp (`grit` [1..50] vs `const 60`) still passes!
    let good_clamp = RPG_DOC.replace(
        r#"{ "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 2] }"#,
        r#"{ "clamp": [{ "var": "focus" }, { "var": "grit" }, { "const": 60 }] }"#,
    );
    let ok_rpg = Rpg::parse("g.json", &good_clamp).unwrap();
    assert!(ok_rpg.validate("g.json").is_empty(), "{:?}", ok_rpg.validate("g.json"));
}
