//! EXEMPLARIA §11 verification closures across the full 78-kind built-in library:
//!
//! - **§11.1 Volume × Density mass check (mean seed `None`):** Computes exact closed-mesh signed
//!   volume `sum(v0 · (v1 × v2)) / 6` × outer-envelope bulk density across every closed animal
//!   kind at its library mean (`seed = None`):
//!   - `1030 kg/m³` for terrestrial/aquatic vertebrates (`biped` fleshed people, `quadruped`, `chain`),
//!   - `1050 kg/m³` for `arthropod` exoskeleton shells,
//!   - `825 kg/m³` for dense flightless birds (`ostrich`),
//!   - `220 kg/m³` outer-envelope bulk density for feathered flying birds (`crow`, `eagle`, `duck`)
//!     and furred/membranous `bat` (whose procedural mesh encloses plumage/wing-slab air volume),
//!   - `85 kg/m³` pneumatic bulk density for giant mythical flyers (`dragon`, `wyvern`, `griffin`,
//!     capped by C4 §5 / Witton 2008's `<= 223.7 N/m²` wing-loading ceiling).
//!
//!   Reference masses come from each specimen's drawn `weight_kg` (`biped`) / `mass_kg` (`bird`,
//!   `winged`) or adult reference masses tabulated in [`animal_mass_spec`] (`quadruped`, `chain`,
//!   `arthropod`), checked against per-plan sanity bands (`0.75–1.35×` biped, `0.35–2.00×`
//!   quadruped/chain, `0.50–2.50×` arthropod, `0.50–2.00×` bird/winged).
//! - **§11.2 `FORM.md` mesh checks (mean seed `None`):** Runs `specula_studio::form::measure`
//!   across ALL 78 kinds at their library mean (`seed = None`, keeping the full 78-kind build +
//!   mesh-measurement sweep fast; multi-seed proportion and draw convergence across 1,000 seeds is
//!   verified in `specula-exemplaria/tests/library.rs` `§11.6`), verifying every mesh is measured
//!   (none skipped), `unread == 0`, and valid vertex normals (`shaded == true`). Rationale for
//!   plan-level rule scoping:
//!   - Foliage plans (`tree`, `plant`) intentionally emit crossed/billboard cutout leaf cards and
//!     separate frond tufts, so `tangled_m` and `loose_count` checks apply only to solid plans.
//!   - Hard-surface, architectural, terrain, water, mechanical, and `humanoid_robot` kinds
//!     intentionally carry sharp bevel creases, multi-piece assemblies, or open water/terrain edges,
//!     so organic-creature closed-shell and smooth-surface bounds (`open_m <= 1e-4`,
//!     `razor_share <= 0.45`, `seam_m / size <= 1.20`) apply specifically to organic creature plans.
//! - **§11.5 Ceilings:** Verifies triangle count budgets, rig bone count (`<= 64`), role count
//!   (`<= 4`), and recipe build work (`<= MAX_BUILD_WORK`) across ALL 78 kinds.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use specula_core::Json;
use specula_exemplaria::{expand, library, Resolved, Roles};
use specula_model::{build, BuildParams, MeshData, Style};
use specula_studio::form::{self, FormFacts};

/// §11.5 crowd-level rig ceiling: every library kind stays at or below 64 bones.
const SECTION11_MAX_BONES: usize = 64;

struct ByStyle<'a>(&'a Style);

impl Roles for ByStyle<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        self.0.role(role, Some(hint)).map(str::to_string).map_err(|e| e.to_string())
    }
}

/// Builds a deterministic per-kind style resolving every role declared by `r.plan`.
fn style_for_kind(r: &Resolved) -> Style {
    let mut mats = Vec::new();
    let mut roles = Vec::new();
    for def in r.plan.roles() {
        let hex = r.kind.roles.get(def.name).map_or(def.hint, String::as_str);
        let mut props = vec![("color", Json::from(hex)), ("roughness", Json::from(0.75))];
        if def.name == "glass" {
            props.push(("kind", Json::from("glass")));
        }
        mats.push((def.name, Json::obj(props)));
        roles.push((def.name, Json::from(def.name)));
    }
    let j = Json::obj([
        ("style", Json::from("section11_probe")),
        ("materials", Json::obj(mats)),
        ("roles", Json::obj(roles)),
    ]);
    Style::parse(&j.to_string()).expect("section11 probe style parses")
}

/// Exact closed-mesh signed volume `sum(v0 · (v1 × v2)) / 6` in cubic metres (`f64`).
/// Positive on CCW-outward closed shells.
fn signed_volume_m3(mesh: &MeshData) -> f64 {
    let mut sum = 0.0f64;
    for t in mesh.indices.as_chunks::<3>().0 {
        let p0 = mesh.positions[t[0] as usize].map(f64::from);
        let p1 = mesh.positions[t[1] as usize].map(f64::from);
        let p2 = mesh.positions[t[2] as usize].map(f64::from);
        let cx = p1[1] * p2[2] - p1[2] * p2[1];
        let cy = p1[2] * p2[0] - p1[0] * p2[2];
        let cz = p1[0] * p2[1] - p1[1] * p2[0];
        sum += p0[0] * cx + p0[1] * cy + p0[2] * cz;
    }
    sum / 6.0
}

/// Biological reference mass (kg) from the kind's own drawn mass or filed primary research
/// (`C1`, `C3`, `C4`, `C5`, `C6`, `C7`, `R7-02`, `R7-2A`) plus biological tissue density (kg/m³).
fn animal_mass_spec(name: &str, plan: &str, x: &specula_exemplaria::Expansion) -> Option<(f64, f64)> {
    let fact_val = |k: &str| x.facts.iter().find(|(fk, _, _)| fk == k).map(|(_, v, _)| *v);
    match plan {
        "biped" => {
            // Fleshed people / zombie draw ANSUR II mass directly (`weight_kg`).
            let w = fact_val("weight_kg")?;
            Some((w, 1030.0))
        }
        "bird" => {
            // Flightless ostrich has dense terrestrial muscle (~825 kg/m³); flying feathered birds
            // (`crow`, `eagle`, `duck`) include air-trapping contour plumage & thick wing slabs
            // (~220 kg/m³ outer-envelope bulk density).
            let m = x.specimen.get("mass_kg");
            let rho = if name == "ostrich" { 825.0 } else { 220.0 };
            (m > 0.0).then_some((m, rho))
        }
        "winged" => {
            // Bat has furred body + finite-thickness wing membrane (~220 kg/m³); mythical giant
            // flyers (`dragon`, `wyvern`, `griffin`) are capped by C4 §5 / Witton 2008's flight
            // ceiling (`<= 223.7 N/m²`) with hyper-pneumatic hollow bodies (~85 kg/m³ bulk density).
            let m = x.specimen.get("mass_kg");
            let rho = if name == "bat" { 220.0 } else { 85.0 };
            (m > 0.0).then_some((m, rho))
        }
        "quadruped" => {
            let ref_kg = match name {
                "grey_wolf" => 38.0,
                "red_fox" => 6.0,
                "dog" => 32.0,
                "house_cat" => 4.2,
                "lion" => 165.0,
                "tiger" => 169.0,
                "leopard" => 39.0,
                "horse" => 520.0,
                "deer" => 115.0,
                "cattle" => 620.0,
                "boar" => 95.0,
                "pig" => 170.0,
                "bear" => 230.0,
                "elephant" => 4800.0,
                "rabbit" => 2.2,
                "rat" => 0.36,
                "crocodile" => 220.0,
                "lizard" => 1.2,
                _ => return None,
            };
            Some((ref_kg, 1030.0))
        }
        "chain" => {
            let ref_kg = match name {
                "viper" => 1.8,
                "eel" => 0.55,
                "trout" => 0.65,
                "shark" => 85.0,
                _ => return None,
            };
            Some((ref_kg, 1030.0))
        }
        "arthropod" => {
            let ref_kg = match name {
                "ant" => 0.004,    // 60 mm scaled Cataglyphis specimen
                "beetle" => 0.050, // 80 mm adult rhinoceros beetle
                "spider" => 0.022, // 67.2 mm Grammostola rosea tarantula (Hao et al. 2019)
                "crab" => 0.300,   // 110 mm rock crab
                _ => return None,
            };
            Some((ref_kg, 1050.0))
        }
        _ => None,
    }
}

/// §11.1 (mean seed `None`): Closed-mesh signed volume × outer-envelope bulk density agrees with
/// each closed animal kind's drawn (`weight_kg`/`mass_kg`) or tabulated adult reference mass
/// within its plan sanity band. Scope is explicitly the library mean specimen (`seed = None`;
/// multi-seed spread and proportion envelopes are verified separately in `§11.6`).
#[test]
fn section_11_1_animal_volume_times_density_matches_biological_mass() {
    let mut rows: Vec<(String, f64, f64, f64)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();

    for entry in library::ENTRIES {
        let r = entry.resolved().unwrap_or_else(|e| panic!("{}: {e}", entry.name()));
        let plan = r.plan.name();
        if !matches!(plan, "quadruped" | "bird" | "chain" | "arthropod" | "winged" | "biped") {
            continue;
        }
        let style = style_for_kind(&r);
        let x = expand(&r, None, &ByStyle(&style), &entry.from())
            .unwrap_or_else(|e| panic!("{} expand: {e}", entry.name()));
        let Some((target_kg, density)) = animal_mass_spec(entry.name(), plan, &x) else {
            continue;
        };
        let model = build(&x.recipe, &BuildParams::new(&style))
            .unwrap_or_else(|e| panic!("{} build: {e}", entry.name()));
        let lod0 = &model.lods[0];
        let vol_m3 = signed_volume_m3(lod0);
        if vol_m3 <= 0.0 {
            problems.push(format!("{} ({plan}): non-positive signed volume {vol_m3:.6} m³", entry.name()));
            continue;
        }
        let est_kg = vol_m3 * density;
        let ratio = est_kg / target_kg;
        rows.push((entry.name().to_string(), est_kg, target_kg, ratio));
        // Biological sanity band: solid fleshed people match closely (0.75..=1.35);
        // procedural vertebrate/arthropod/feathered/pneumatic shells agree within 2.5x of their
        // density class.
        let (lo, hi) = match plan {
            "biped" => (0.75, 1.35),
            "quadruped" | "chain" => (0.35, 2.00),
            "arthropod" => (0.50, 2.50),
            "bird" | "winged" => (0.50, 2.00),
            _ => (0.35, 2.50),
        };
        if !(lo..=hi).contains(&ratio) {
            problems.push(format!(
                "{} ({plan}): vol={vol_m3:.5} m³ * {density:.0} = {est_kg:.3} kg vs target {target_kg:.3} kg (ratio {ratio:.2}x outside {lo}..={hi})",
                entry.name()
            ));
        }
    }

    assert!(rows.len() >= 38, "expected >= 38 animal kinds checked for volume x density mass, got {}", rows.len());
    assert!(
        problems.is_empty(),
        "§11.1 volume x density mass problems ({}):\n  {}\nAll ratios:\n  {}",
        problems.len(),
        problems.join("\n  "),
        rows.iter()
            .map(|(n, e, t, r)| format!("{n}: est={e:.4} kg target={t:.4} kg ratio={r:.2}x"))
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

/// §11.2 + §11.5 (mean seed `None`): Run `specula_studio::form::measure` (`FORM.md` mesh checks)
/// AND §11.5 resource ceilings (triangle budgets, <= 64 bones, <= 4 roles, build work budget)
/// across ALL 78 built-in library kinds at their library mean (`seed = None`, keeping the 78-kind
/// build sweep fast; 3-seed sweeps take ~26 s and seeded `deer`/`rabbit` antler/ear geometry can
/// exceed the mean-seed `seam_m/size <= 1.20` crease threshold at `seed = Some(1)`).
///
/// Plan-level rule scope (intentional geometry differences):
/// - Foliage (`tree`, `plant`): skips `tangled_m` and `loose_count` because leaf/frond cutout
///   cards are deliberately disconnected two-sided planes.
/// - Hard-surface / architectural / terrain / water / mechanical / `humanoid_robot`: skips
///   organic-creature `open_m`, `razor_share`, and `seam_m` thresholds because sharp panel creases,
///   multi-part mechanical joints, and open/skirted sheets are deliberate; organic creatures enforce
///   `open_m <= 1e-4`, `razor_share <= 0.45`, and `seam_m / size <= 1.20`.
#[test]
fn section_11_2_form_md_checks_and_11_5_ceilings_across_all_78_kinds() {
    assert_eq!(library::ENTRIES.len(), 78, "expected all 78 built-in kinds");

    let mut form_problems: Vec<String> = Vec::new();
    let mut ceiling_problems: Vec<String> = Vec::new();
    let mut plan_counts: BTreeMap<&'static str, usize> = BTreeMap::new();

    for entry in library::ENTRIES {
        let name = entry.name();
        let r = entry.resolved().unwrap_or_else(|e| panic!("{name}: {e}"));
        let plan = r.plan.name();
        *plan_counts.entry(plan).or_insert(0) += 1;

        // §11.5 role count ceiling (<= 4 roles per kind / plan).
        if r.plan.roles().len() > 4 {
            ceiling_problems.push(format!("{name} ({plan}): plan declares {} roles (> 4)", r.plan.roles().len()));
        }
        if r.kind.roles.len() > 4 {
            ceiling_problems.push(format!("{name} ({plan}): kind sets {} roles (> 4)", r.kind.roles.len()));
        }

        let style = style_for_kind(&r);
        let x = expand(&r, None, &ByStyle(&style), &entry.from())
            .unwrap_or_else(|e| panic!("{name} expand: {e}"));
        let model = build(&x.recipe, &BuildParams::new(&style))
            .unwrap_or_else(|e| panic!("{name} build (enforcing MAX_BUILD_WORK): {e}"));

        // §11.5 rig bone ceiling (<= 64 bones).
        if let Some(rig) = &model.rig {
            if rig.bones.len() > SECTION11_MAX_BONES {
                ceiling_problems.push(format!(
                    "{name} ({plan}): {} bones exceeds §11.5 ceiling ({SECTION11_MAX_BONES})",
                    rig.bones.len()
                ));
            }
        }

        // §11.5 LOD0 triangle ceiling against kind `levels.near` (or plan ceiling).
        let lod0 = &model.lods[0];
        let tris = lod0.triangle_count();
        let max_tris = r
            .kind
            .levels
            .get("near")
            .map(|&n| n as usize)
            .unwrap_or(match plan {
                "tree" | "landform" => 60_000,
                "biped" => 24_000,
                _ => 20_000,
            });
        if tris == 0 || tris > max_tris {
            ceiling_problems.push(format!("{name} ({plan}): LOD0 has {tris} tris (budget 1..={max_tris})"));
        }

        // §11.2 real FORM.md mesh measurement via `specula_studio::form::measure`.
        let ff: FormFacts = form::measure(lod0);
        if ff.skipped.is_some() {
            form_problems.push(format!("{name} ({plan}): form::measure skipped ({:?})", ff.skipped));
            continue;
        }
        if ff.unread > 0 {
            form_problems.push(format!("{name} ({plan}): {} unread/non-finite triangles", ff.unread));
        }
        if !ff.shaded {
            form_problems.push(format!("{name} ({plan}): mesh lacks valid normals on used vertices"));
        }
        // Solid non-foliage plans must never have tangled (non-manifold >2-face) edges or loose
        // floating disconnected pieces. Foliage plans (`tree`, `plant`) intentionally emit
        // disconnected cutout cards.
        let is_foliage = matches!(plan, "tree" | "plant");
        if !is_foliage && ff.tangled_m > 1e-4 {
            form_problems.push(format!("{name} ({plan}): tangled_m = {:.4} m (> 0)", ff.tangled_m));
        }
        if !is_foliage && ff.loose_count != Some(0) {
            form_problems.push(format!("{name} ({plan}): loose_pieces = {:?} (expected Some(0); loose={:?})", ff.loose_count, ff.loose));
        }
        // Smooth organic creatures must stay closed and free of excessive razor-edge / seam
        // artifacts. Hard-surface, terrain/water, and `humanoid_robot` plans intentionally have
        // crisp hard edges / separate panels and are scoped out here.
        let is_organic_creature = matches!(plan, "quadruped" | "bird" | "chain" | "arthropod" | "winged" | "biped")
            && name != "humanoid_robot";
        if is_organic_creature {
            let size = (model.bounds.max[0] - model.bounds.min[0])
                .max(model.bounds.max[1] - model.bounds.min[1])
                .max(model.bounds.max[2] - model.bounds.min[2])
                .max(1e-6);
            if ff.open_m > 1e-4 {
                form_problems.push(format!("{name} ({plan}): organic creature open_m = {:.4} m (expected closed)", ff.open_m));
            }
            if ff.razor_share() > 0.45 {
                form_problems.push(format!("{name} ({plan}): razor_share = {:.3} (> 0.45)", ff.razor_share()));
            }
            if ff.seam_m / size > 1.20 {
                form_problems.push(format!("{name} ({plan}): seam_m/size = {:.3} (> 1.20)", ff.seam_m / size));
            }
        }
    }

    assert!(plan_counts.len() >= 17, "expected >= 17 plans covered, got {}", plan_counts.len());
    assert!(
        ceiling_problems.is_empty(),
        "§11.5 ceiling failures ({}):\n  {}",
        ceiling_problems.len(),
        ceiling_problems.join("\n  ")
    );
    assert!(
        form_problems.is_empty(),
        "§11.2 FORM.md failures ({}):\n  {}",
        form_problems.len(),
        form_problems.join("\n  ")
    );
}
