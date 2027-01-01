//! Determinism, speedup, transitive-key, hostile-budget, byte-cap LRU, and crash-safe disk cache
//! proofs for the 6-stage recipe pipeline cache (`stage_cache.rs`) and FACS Stage-4a/4b split.
#![allow(clippy::disallowed_methods, reason = "test harness timings and isolated temp dir cleanup")]

use std::collections::BTreeMap;
use std::fs;
use std::time::Instant;

use specula_model::recipe::stage_cache::{hash_transitive_build_key, MAX_STAGE6_SINGLE_ENTRY_BYTES};
use specula_model::{
    build_recipe_uncached, build_recipe_with_cache, build_with_cache, BuildParams, DiskStageCache,
    ErrorCode, Model, Recipe, StageCache, StageId, Style, DEFAULT_STAGE6_CACHE_BYTES,
    DEFAULT_STAGE_CACHE_BYTES,
};

const HERO_STYLE: &str = r##"{
    "style": "stage_cache_test",
    "materials": {
        "skin_warrior": { "color": "#b3907c", "roughness": 0.92, "specular": 0.22 },
        "skin_alt":     { "color": "#a8836e", "roughness": 0.58, "specular": 0.34 },
        "hair_dark":    { "color": "#261c16", "roughness": 0.42, "specular": 0.25 },
        "beard_dark":   { "color": "#241a14", "roughness": 0.46, "specular": 0.22 },
        "cloth_tunic":  { "color": "#554438", "roughness": 0.86, "specular": 0.12 },
        "bronze_prop":  { "color": "#8f7144", "roughness": 0.38, "metallic": 0.85, "specular": 0.50 }
    }
}"##;

#[allow(clippy::too_many_arguments)]
fn hero_recipe(
    skin_mat: &str,
    stubble: f32,
    hair_len: f32,
    hair_seed: u32,
    beard_len: f32,
    beard_seed: u32,
    belt_ease: f32,
    with_prop: bool,
    body_first: bool,
    muscle: f32,
    hands: bool,
    subdiv: u32,
    head_detail: bool,
    atlas_size: u32,
) -> String {
    let body = format!(
        r#"{{
            "name": "body", "material": "{skin_mat}",
            "shape": {{
                "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.15, "age": 22,
                "subdiv": {subdiv}, "head_detail": {head_detail}, "muscle": {muscle}, "stubble": {stubble},
                "expressions_full": true, "hands": {hands},
                "surface_tier": "atlas", "atlas_size": {atlas_size}
            }}
        }}"#
    );
    let hair = format!(
        r#"{{
            "name": "hair", "material": "hair_dark",
            "shape": {{ "op": "pilus", "host": "body", "style": "short_crop", "cards": true,
                        "length": {hair_len}, "curl": "II", "density": 0.80, "volume": 1.02, "lod": 0, "seed": {hair_seed} }}
        }}"#
    );
    let brows = r#"{
        "name": "brows", "material": "hair_dark",
        "shape": { "op": "pilus", "host": "body", "style": "brows", "cards": true, "density": 0.85, "volume": 0.92, "lod": 0, "seed": 47 }
    }"#
    .to_string();
    let lashes = r#"{
        "name": "lashes", "material": "hair_dark",
        "shape": { "op": "pilus", "host": "body", "style": "lashes", "lod": 0, "seed": 53 }
    }"#
    .to_string();
    let beard = format!(
        r#"{{
            "name": "beard", "material": "beard_dark",
            "shape": {{ "op": "pilus", "host": "body", "style": "full_beard", "cards": true,
                        "length": {beard_len}, "curl": "III", "density": 0.80, "volume": 1.00, "lod": 0, "seed": {beard_seed} }}
        }}"#
    );
    let tunic = format!(
        r#"{{
            "name": "belt", "material": "cloth_tunic",
            "shape": {{ "op": "garment", "preset": "belt", "host": "body", "ease_m": {belt_ease}, "color": "cloth_tunic" }}
        }}"#
    );
    let mut parts = if body_first {
        vec![body, hair, brows, lashes, beard, tunic]
    } else {
        vec![hair, tunic, body, brows, lashes, beard]
    };
    if with_prop {
        parts.push(
            r#"{
                "name": "spear", "material": "bronze_prop", "bones": "hand_r",
                "shape": { "op": "cylinder", "radius": 0.015, "height": 1.80, "sides": 10 },
                "ops": [{ "op": "move", "by": [-0.45, 0.20, 0.15] }]
            }"#
            .to_string(),
        );
    }
    format!(
        r#"{{
            "recipe": 1, "name": "hero_stage_cache", "lods": [],
            "rig": {{ "homo": {{ "sex": "male", "stature": 1.80, "build": -0.15, "age": 22,
                                 "expressions_full": true, "hands": {hands} }} }},
            "parts": [{}]
        }}"#,
        parts.join(",")
    )
}

fn assert_models_bit_identical(a: &Model, b: &Model, label: &str) {
    assert_eq!(a.hash, b.hash, "{label}: Model::hash mismatch");
    assert_eq!(a.notes, b.notes, "{label}: Model::notes mismatch");
    assert_eq!(a.extras.work, b.extras.work, "{label}: extras.work mismatch");
    assert_eq!(a.extras.round, b.extras.round, "{label}: extras.round mismatch");
    assert_eq!(a.extras.round_total, b.extras.round_total, "{label}: round_total mismatch");
    assert_eq!(a.extras.made, b.extras.made, "{label}: extras.made mismatch");
    assert_eq!(a.extras.made_rest_m2.to_bits(), b.extras.made_rest_m2.to_bits(), "{label}: made_rest_m2 mismatch");
    assert_eq!(a.extras.stats, b.extras.stats, "{label}: extras.stats mismatch");
    assert_eq!(a.lods.len(), b.lods.len(), "{label}: lod count mismatch");
    assert_eq!(a.rig, b.rig, "{label}: rig mismatch");
    assert_eq!(a.materials, b.materials, "{label}: materials mismatch");
    assert_eq!(a.extras.textures.len(), b.extras.textures.len(), "{label}: textures len mismatch");
    for ((ka, ta), (kb, tb)) in a.extras.textures.iter().zip(&b.extras.textures) {
        assert_eq!((ka, ta.hash), (kb, tb.hash), "{label}: texture mismatch");
    }
    assert_eq!(a.extras.wrinkle_maps, b.extras.wrinkle_maps, "{label}: wrinkle_maps mismatch");
    assert_eq!(a.extras.wrinkle_maps_lr, b.extras.wrinkle_maps_lr, "{label}: wrinkle_maps_lr mismatch");
    assert_eq!(a.extras.morphs.len(), b.extras.morphs.len(), "{label}: morphs len mismatch");
    for (ma, mb) in a.extras.morphs.iter().zip(&b.extras.morphs) {
        assert_eq!((&ma.name, ma.deltas.len()), (&mb.name, mb.deltas.len()), "{label}: morph {} mismatch", ma.name);
        for (da, db) in ma.deltas.iter().zip(&mb.deltas) {
            assert_eq!(da.vert, db.vert, "{label}: morph {} vert mismatch", ma.name);
            assert_eq!(da.dpos.map(f32::to_bits), db.dpos.map(f32::to_bits), "{label}: morph {} dpos bits", ma.name);
            assert_eq!(da.dnrm.map(f32::to_bits), db.dnrm.map(f32::to_bits), "{label}: morph {} dnrm bits", ma.name);
        }
    }
    let (la, lb) = (a.extras.blendshapes.as_ref().expect("lib a"), b.extras.blendshapes.as_ref().expect("lib b"));
    assert_eq!((la.atomic.len(), la.correctives.len()), (lb.atomic.len(), lb.correctives.len()));
    for (sa, sb) in la.atomic.iter().zip(&lb.atomic) {
        assert_eq!((&sa.name, sa.deltas.len()), (&sb.name, sb.deltas.len()), "{label}: atomic {}", sa.name);
        for (da, db) in sa.deltas.iter().zip(&sb.deltas) {
            assert_eq!(da.vert, db.vert);
            assert_eq!(da.dpos.map(f32::to_bits), db.dpos.map(f32::to_bits));
            assert_eq!(da.dnrm.map(f32::to_bits), db.dnrm.map(f32::to_bits));
        }
    }
    for (ca, cb) in la.correctives.iter().zip(&lb.correctives) {
        assert_eq!((&ca.name, ca.deltas.len()), (&cb.name, cb.deltas.len()), "{label}: corr {}", ca.name);
        for (da, db) in ca.deltas.iter().zip(&cb.deltas) {
            assert_eq!(da.vert, db.vert);
            assert_eq!(da.dpos.map(f32::to_bits), db.dpos.map(f32::to_bits));
            assert_eq!(da.dnrm.map(f32::to_bits), db.dnrm.map(f32::to_bits));
        }
    }
}

#[test]
fn cold_vs_warm_bit_identical_and_stage4a_hits_on_hair_beard_garment_prop_material() {
    let style = Style::parse(HERO_STYLE).expect("style");
    let params = BuildParams::new(&style);
    let base_json = hero_recipe("skin_warrior", 0.72, 0.055, 41, 0.044, 43, 0.012, false, true, 0.85, true, 1, false, 256);
    let base_rec = Recipe::parse(&base_json, &style).expect("parse base");

    let t0 = Instant::now();
    let cold = build_recipe_uncached(&base_rec, &params).expect("cold build");
    let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let cache = StageCache::with_defaults();
    let warm1 = build_recipe_with_cache(&base_rec, &params, &cache).expect("warm1 build");
    assert_models_bit_identical(&cold, &warm1, "cold vs first-cached");

    let t1 = Instant::now();
    let warm2 = build_recipe_with_cache(&base_rec, &params, &cache).expect("warm2 build");
    let warm_same_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_models_bit_identical(&cold, &warm2, "cold vs warm-identical");

    let st_after_same = cache.stats();
    assert!(st_after_same.hits_for(StageId::RigSkinWeights) >= 1);
    assert!(st_after_same.hits_for(StageId::FacsBodyDeltas) >= 1);
    assert!(st_after_same.hits_for(StageId::AttachmentsAndWrap) >= 1);
    assert!(st_after_same.hits_for(StageId::ProceduralAtlases) >= 1);

    let s3_misses_before = st_after_same.misses_for(StageId::RigSkinWeights);
    let s3_hits_before = st_after_same.hits_for(StageId::RigSkinWeights);
    let s4a_misses_before = st_after_same.misses_for(StageId::FacsBodyDeltas);
    let s4a_hits_before = st_after_same.hits_for(StageId::FacsBodyDeltas);
    let s6_hits_before = st_after_same.hits_for(StageId::ProceduralAtlases);

    // 1. Hair tweak -> 100% Stage 3 & Stage 4a cache hit!
    let hair_json = hero_recipe("skin_warrior", 0.72, 0.085, 99, 0.044, 43, 0.012, false, true, 0.85, true, 1, false, 256);
    let t_hair = Instant::now();
    let m_hair = build_with_cache(&hair_json, &params, &cache).expect("hair tweak");
    let hair_ms = t_hair.elapsed().as_secs_f64() * 1000.0;
    let m_hair_cold = build_recipe_uncached(&Recipe::parse(&hair_json, &style).unwrap(), &params).unwrap();
    assert_models_bit_identical(&m_hair_cold, &m_hair, "hair tweak");

    // 2. Beard tweak -> 100% Stage 3 & Stage 4a cache hit (only beard + Stage 4b wrap rerun)!
    let beard_json = hero_recipe("skin_warrior", 0.72, 0.055, 41, 0.062, 77, 0.012, false, true, 0.85, true, 1, false, 256);
    let t_beard = Instant::now();
    let m_beard = build_with_cache(&beard_json, &params, &cache).expect("beard tweak");
    let beard_ms = t_beard.elapsed().as_secs_f64() * 1000.0;
    let m_beard_cold = build_recipe_uncached(&Recipe::parse(&beard_json, &style).unwrap(), &params).unwrap();
    assert_models_bit_identical(&m_beard_cold, &m_beard, "beard tweak");

    // 3. Garment tweak -> 100% Stage 3, 4a, and Stage 4b wrap hit!
    let garment_json = hero_recipe("skin_warrior", 0.72, 0.055, 41, 0.044, 43, 0.022, false, true, 0.85, true, 1, false, 256);
    let t_garment = Instant::now();
    let m_garment = build_with_cache(&garment_json, &params, &cache).expect("garment tweak");
    let garment_ms = t_garment.elapsed().as_secs_f64() * 1000.0;
    assert_ne!(m_garment.hash, cold.hash, "garment edit must change model hash");

    // 4. Prop added -> 100% Stage 3, 4a, and Stage 4b wrap hit!
    let prop_json = hero_recipe("skin_warrior", 0.72, 0.055, 41, 0.044, 43, 0.012, true, true, 0.85, true, 1, false, 256);
    let t_prop = Instant::now();
    let m_prop = build_with_cache(&prop_json, &params, &cache).expect("prop tweak");
    let prop_ms = t_prop.elapsed().as_secs_f64() * 1000.0;
    assert_ne!(m_prop.hash, cold.hash, "prop edit must change model hash");

    // 5. Material + stubble tweak -> 100% Stage 3, 4a, and Stage 5 hit!
    let mat_json = hero_recipe("skin_alt", 0.15, 0.055, 41, 0.044, 43, 0.012, false, true, 0.85, true, 1, false, 256);
    let t_mat = Instant::now();
    let m_mat = build_with_cache(&mat_json, &params, &cache).expect("material tweak");
    let mat_ms = t_mat.elapsed().as_secs_f64() * 1000.0;
    let m_mat_cold = build_recipe_uncached(&Recipe::parse(&mat_json, &style).unwrap(), &params).unwrap();
    assert_models_bit_identical(&m_mat_cold, &m_mat, "material+stubble tweak");

    // 6. Non-zero body vertex offset (hair & belt BEFORE body in recipe.parts) -> STILL Stage 4a & 4b HIT!
    let reordered_json = hero_recipe("skin_warrior", 0.72, 0.055, 41, 0.044, 43, 0.012, false, false, 0.85, true, 1, false, 256);
    let t_reord = Instant::now();
    let m_reord = build_with_cache(&reordered_json, &params, &cache).expect("reordered parts");
    let reord_ms = t_reord.elapsed().as_secs_f64() * 1000.0;
    let m_reord_cold = build_recipe_uncached(&Recipe::parse(&reordered_json, &style).unwrap(), &params).unwrap();
    assert_models_bit_identical(&m_reord_cold, &m_reord, "body_vertex_offset > 0");

    let st_end = cache.stats();
    eprintln!(
        "STAGE_CACHE_TIMINGS: cold={cold_ms:.1}ms warm_same={warm_same_ms:.1}ms hair={hair_ms:.1}ms beard={beard_ms:.1}ms garment={garment_ms:.1}ms prop={prop_ms:.1}ms mat={mat_ms:.1}ms reord={reord_ms:.1}ms bytes={}KB s6={}KB evictions={}",
        st_end.bytes_used / 1024,
        st_end.stage6_bytes_used / 1024,
        st_end.evictions,
    );
    assert!(st_end.misses_for(StageId::RigSkinWeights) <= s3_misses_before + 1, "Stage 3 may only miss on the material+stubble tweak");
    assert!(st_end.hits_for(StageId::RigSkinWeights) >= s3_hits_before + 5, "Stage 3 must hit on all 5 non-body tweaks");
    assert_eq!(st_end.misses_for(StageId::FacsBodyDeltas), s4a_misses_before, "Stage 4a must have ZERO extra misses across all 6 non-body tweaks");
    assert_eq!(st_end.hits_for(StageId::FacsBodyDeltas), s4a_hits_before + 6, "Stage 4a must hit on all 6 tweaks");
    assert!(st_end.hits_for(StageId::ProceduralAtlases) >= s6_hits_before + 5, "Stage 6 must hit on all non-material tweaks");
    assert!(st_end.bytes_used <= DEFAULT_STAGE_CACHE_BYTES, "exceeded 128 MB cap: {}", st_end.bytes_used);
    assert!(st_end.stage6_bytes_used <= DEFAULT_STAGE6_CACHE_BYTES, "exceeded 48 MB Stage 6 cap: {}", st_end.stage6_bytes_used);
    assert_eq!(st_end.evictions, 0, "compact Stage-4b cache should hold all 7 hero variants with zero evictions");
}

#[test]
fn stage1_and_stage2_partial_hits_and_muscle_invalidation() {
    let style = Style::parse(HERO_STYLE).expect("style");
    let params = BuildParams { geometry_only: true, ..BuildParams::new(&style) };
    let cache = StageCache::with_defaults();
    cache.set_keep_intermediate_stages(true);

    let base = hero_recipe("skin_warrior", 0.0, 0.055, 41, 0.044, 43, 0.012, false, true, 0.60, true, 0, false, 256);
    let m_base = build_with_cache(&base, &params, &cache).expect("warm base");

    // Changing muscle mutates the base control cage (Stage 1), so Stage 1 MUST miss (no stale hit!)
    // and match uncached bit-for-bit.
    let musc = hero_recipe("skin_warrior", 0.0, 0.055, 41, 0.044, 43, 0.012, false, true, 0.90, true, 0, false, 256);
    let m_warm = build_with_cache(&musc, &params, &cache).expect("muscle edit");
    let m_cold = build_recipe_uncached(&Recipe::parse(&musc, &style).unwrap(), &params).unwrap();
    assert_ne!(m_warm.hash, m_base.hash);
    assert_models_bit_identical(&m_cold, &m_warm, "muscle edit");

    // Toggling `hands` hits Stage 2 (`SculptMuscleFairness`) while rebuilding Stage 3!
    let s2_hits_0 = cache.stats().hits_for(StageId::SculptMuscleFairness);
    let no_hands = hero_recipe("skin_warrior", 0.0, 0.055, 41, 0.044, 43, 0.012, false, true, 0.90, false, 0, false, 256);
    let nh_warm = build_with_cache(&no_hands, &params, &cache).expect("hands toggle");
    let nh_cold = build_recipe_uncached(&Recipe::parse(&no_hands, &style).unwrap(), &params).unwrap();
    assert_models_bit_identical(&nh_cold, &nh_warm, "hands toggle");
    assert!(cache.stats().hits_for(StageId::SculptMuscleFairness) > s2_hits_0, "expected Stage 2 hit on hands toggle");
}

#[test]
fn geometry_only_skips_stage6_and_shares_stage4a_with_full_build() {
    let style = Style::parse(HERO_STYLE).expect("style");
    let cache = StageCache::with_defaults();
    let json = hero_recipe("skin_warrior", 0.50, 0.055, 41, 0.044, 43, 0.012, false, true, 0.80, true, 0, false, 256);
    let rec = Recipe::parse(&json, &style).expect("parse");

    let geo_params = BuildParams { geometry_only: true, ..BuildParams::new(&style) };
    let geo = build_recipe_with_cache(&rec, &geo_params, &cache).expect("geometry-only");
    assert!(geo.extras.textures.is_empty() && geo.extras.wrinkle_maps.is_empty() && geo.extras.wrinkle_maps_lr.is_empty());
    assert_eq!(cache.stage6_bytes_used(), 0);
    assert!(geo.extras.blendshapes.is_some());

    let s4a_hits_before = cache.stats().hits_for(StageId::FacsBodyDeltas);
    let full_params = BuildParams::new(&style);
    let full_warm = build_recipe_with_cache(&rec, &full_params, &cache).expect("full warm");
    let full_cold = build_recipe_uncached(&rec, &full_params).expect("full cold");
    assert_models_bit_identical(&full_cold, &full_warm, "geo->full warm");
    assert!(cache.stats().hits_for(StageId::FacsBodyDeltas) > s4a_hits_before, "full build must reuse geometry-only Stage 4a");
}

#[test]
fn transitive_keys_detect_all_dependency_changes() {
    let style_a = Style::parse(HERO_STYLE).unwrap();
    let style_b = Style::parse(&HERO_STYLE.replace("0.92", "0.45")).unwrap();
    let rec_a = Recipe::parse(
        r#"{ "recipe": 1, "name": "box_k", "dna": "alpha", "seed": 7,
             "parts": [{ "name": "b", "material": "skin_warrior", "shape": { "op": "box", "size": [1, 1, 1] } }] }"#,
        &style_a,
    ).unwrap();
    let rec_dna = Recipe::parse(
        r#"{ "recipe": 1, "name": "box_k", "dna": "beta", "seed": 7,
             "parts": [{ "name": "b", "material": "skin_warrior", "shape": { "op": "box", "size": [1, 1, 1] } }] }"#,
        &style_a,
    ).unwrap();
    let rec_edit = Recipe::parse(
        r##"{ "recipe": 1, "name": "box_k", "dna": "alpha", "seed": 7,
              "edits": [{ "op": "paint", "at": [0, 0.5, 0], "radius": 0.2, "color": "#ff0000", "amount": 0.5 }],
              "parts": [{ "name": "b", "material": "skin_warrior", "shape": { "op": "box", "size": [1, 1, 1] } }] }"##,
        &style_a,
    ).unwrap();

    let vars0 = BTreeMap::new();
    let vars1 = BTreeMap::from([("tier".to_owned(), 2.0)]);
    let caps0 = BTreeMap::new();
    let caps1 = BTreeMap::from([("parts[0].shape".to_owned(), (64u32, 1u32))]);
    let lib1 = BTreeMap::from([("inc".to_owned(), "{}".to_owned())]);

    let p0 = BuildParams::new(&style_a);
    let k_base = hash_transitive_build_key(&rec_a, &p0, &vars0, 7, false, &caps0);
    assert_ne!(k_base, hash_transitive_build_key(&rec_dna, &p0, &vars0, 7, false, &caps0), "dna");
    assert_ne!(k_base, hash_transitive_build_key(&rec_edit, &p0, &vars0, 7, false, &caps0), "edits");
    assert_ne!(k_base, hash_transitive_build_key(&rec_a, &BuildParams::new(&style_b), &vars0, 7, false, &caps0), "style subset");
    assert_ne!(k_base, hash_transitive_build_key(&rec_a, &BuildParams { library: Some(&lib1), ..p0 }, &vars0, 7, false, &caps0), "library");
    assert_ne!(k_base, hash_transitive_build_key(&rec_a, &p0, &vars1, 7, false, &caps0), "vars");
    assert_ne!(k_base, hash_transitive_build_key(&rec_a, &p0, &vars0, 8, false, &caps0), "seed");
    assert_ne!(k_base, hash_transitive_build_key(&rec_a, &p0, &vars0, 7, true, &caps0), "coarse");
    assert_ne!(k_base, hash_transitive_build_key(&rec_a, &p0, &vars0, 7, false, &caps1), "tally.caps");
}

#[test]
fn hostile_limits_enforced_identically_when_warm() {
    let style = Style::parse(HERO_STYLE).unwrap();
    let params = BuildParams { geometry_only: true, ..BuildParams::new(&style) };
    let cache = StageCache::with_defaults();

    // Warm the cache with a single valid subdiv=1 homo_body.
    let single = r#"{
        "recipe": 1, "name": "warm_body", "lods": [], "collider": "none",
        "parts": [{ "name": "body", "material": "skin_warrior",
                    "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } }]
    }"#;
    let m_ok = build_with_cache(single, &params, &cache).expect("single builds");
    assert!(m_ok.extras.work > 0);

    // Hostile recipe repeating the exact same cached homo_body 12 times (> MAX_MODEL_TRIANGLES)
    // must STILL fail identically on warm cache hits via TallyReplay!
    let copies: Vec<String> = (0..12)
        .map(|i| format!(r#"{{"name":"b{i}","material":"skin_warrior","shape":{{"op":"homo_body","sex":"male","subdiv":1}}}}"#))
        .collect();
    let hostile_tris = format!(r#"{{"recipe":1,"name":"hostile_warm","lods":[],"collider":"none","parts":[{}]}}"#, copies.join(","));
    let err_warm = build_with_cache(&hostile_tris, &params, &cache).unwrap_err();
    let err_cold = build_recipe_uncached(&Recipe::parse(&hostile_tris, &style).unwrap(), &params).unwrap_err();
    assert_eq!((err_warm.code, err_warm.path), (ErrorCode::Limit, err_cold.path));
    assert_eq!(err_warm.code, err_cold.code);

    // Hostile recipe stacking cached body work + heavy sphere displacement to verify exact TallyReplay
    // work accounting (and MAX_BUILD_WORK refusal on warm Stage 3/6 cache hits!).
    let heavy_one = r#"{
        "recipe": 1, "name": "heavy_one", "lods": [], "collider": "none",
        "parts": [{ "name": "b0", "material": "skin_warrior",
                    "shape": { "op": "homo_body", "sex": "male", "subdiv": 1 } },
                  { "name": "s0", "material": "bronze_prop",
                    "shape": { "op": "sphere", "radius": 1, "subdivisions": 5 },
                    "ops": [{ "op": "displace", "amount": 0.1, "octaves": 6 }] }]
    }"#;
    let w1 = build_with_cache(heavy_one, &params, &cache).expect("heavy_one");
    let c1 = build_recipe_uncached(&Recipe::parse(heavy_one, &style).unwrap(), &params).expect("heavy_one cold");
    assert_eq!(w1.extras.work, c1.extras.work, "TallyReplay must preserve exact work accounting");

    // Hostile MAX_BUILD_WORK recipe reusing cached subdiv=1 body + 64 heavy displace ops must
    // still fail with ErrorCode::Limit identically when warm!
    let ops: Vec<&str> = std::iter::repeat_n(r#"{"op":"displace","amount":0.01,"octaves":6}"#, 64).collect();
    let hostile_work = format!(
        r#"{{"recipe":1,"name":"hostile_work","lods":[],"collider":"none","parts":[
            {{"name":"b0","material":"skin_warrior","shape":{{"op":"homo_body","sex":"male","subdiv":1}}}},
            {{"name":"s0","material":"bronze_prop","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{}]}},
            {{"name":"s1","material":"bronze_prop","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{}]}},
            {{"name":"s2","material":"bronze_prop","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{}]}}
        ]}}"#,
        ops.join(","), ops.join(","), ops.join(",")
    );
    let ew = build_with_cache(&hostile_work, &params, &cache).unwrap_err();
    let ec = build_recipe_uncached(&Recipe::parse(&hostile_work, &style).unwrap(), &params).unwrap_err();
    assert_eq!((ew.code, ew.path), (ErrorCode::Limit, ec.path));
    assert_eq!(ew.measured, ec.measured);
}

#[test]
fn byte_budget_lru_eviction_and_stage6_1024px_cap() {
    assert_eq!(DEFAULT_STAGE_CACHE_BYTES, 128 * 1024 * 1024);
    assert_eq!(DEFAULT_STAGE6_CACHE_BYTES, 48 * 1024 * 1024);
    const { assert!(MAX_STAGE6_SINGLE_ENTRY_BYTES < 12 * 1024 * 1024); }

    let cache = StageCache::new(64 * 1024, 24 * 1024);
    assert!(cache.put_raw_bytes(StageId::FacsBodyDeltas, 1, vec![1u8; 20 * 1024]));
    assert!(cache.put_raw_bytes(StageId::FacsBodyDeltas, 2, vec![2u8; 20 * 1024]));
    assert!(cache.put_raw_bytes(StageId::FacsBodyDeltas, 3, vec![3u8; 20 * 1024]));
    assert!(cache.bytes_used() <= 64 * 1024);

    // Touch key 1 so key 2 becomes LRU; inserting key 4 must evict key 2 and keep 1, 3, 4.
    assert!(cache.get_raw_bytes(StageId::FacsBodyDeltas, 1).is_some());
    assert!(cache.put_raw_bytes(StageId::FacsBodyDeltas, 4, vec![4u8; 20 * 1024]));
    assert!(cache.bytes_used() <= 64 * 1024);
    assert!(cache.get_raw_bytes(StageId::FacsBodyDeltas, 2).is_none(), "LRU key 2 must be evicted");
    assert!(cache.get_raw_bytes(StageId::FacsBodyDeltas, 1).is_some(), "touched key 1 must remain");
    assert!(cache.stats().evictions >= 1);

    // Stage 6 enforces its own tighter sub-budget (`24 KB`) independently of total budget.
    for k in 10..20u64 {
        assert!(cache.put_raw_bytes(StageId::ProceduralAtlases, k, vec![k as u8; 8 * 1024]));
        assert!(cache.stage6_bytes_used() <= 24 * 1024, "Stage 6 exceeded cap: {}", cache.stage6_bytes_used());
        assert!(cache.bytes_used() <= 64 * 1024, "total exceeded cap: {}", cache.bytes_used());
    }
    // Oversized entry (> max_bytes) rejected cleanly without dropping existing entries.
    let before = cache.bytes_used();
    assert!(!cache.put_raw_bytes(StageId::FacsBodyDeltas, 99, vec![0u8; 128 * 1024]));
    assert_eq!(cache.bytes_used(), before);
}

#[test]
fn disk_stage_cache_atomic_roundtrip_and_corruption_fail_closed() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("specula_stage_cache_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let disk = DiskStageCache::new(&dir);
    let write_atomic = |dst: &std::path::Path, bytes: &[u8]| -> std::io::Result<()> {
        if let Some(parent) = dst.parent() { fs::create_dir_all(parent)?; }
        let tmp = dst.with_extension("scache.tmp");
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        if let Err(err) = fs::rename(&tmp, dst) {
            if dst.exists() {
                let _ = fs::remove_file(dst);
                fs::rename(&tmp, dst)?;
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(err);
            }
        }
        Ok(())
    };

    let read_bytes = |p: &std::path::Path| fs::read(p);
    let payload = b"deterministic_stage4a_blob_v1_payload".to_vec();
    let path = disk.save_with(StageId::FacsBodyDeltas, 0x1234_5678_9abc_def0, &payload, write_atomic).expect("save 1");
    assert_eq!(disk.load_with(StageId::FacsBodyDeltas, 0x1234_5678_9abc_def0, read_bytes).as_deref(), Some(payload.as_slice()));
    // Overwrite atomically on Windows + verify no leftover `.tmp` files.
    let payload2 = b"updated_stage4a_blob".to_vec();
    let _ = disk.save_with(StageId::FacsBodyDeltas, 0x1234_5678_9abc_def0, &payload2, write_atomic).expect("save 2");
    assert_eq!(disk.load_with(StageId::FacsBodyDeltas, 0x1234_5678_9abc_def0, read_bytes).as_deref(), Some(payload2.as_slice()));
    for entry in fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".tmp"), "stray temp file left behind: {name}");
    }
    // Wrong stage or wrong key fails closed.
    assert!(disk.load_with(StageId::RigSkinWeights, 0x1234_5678_9abc_def0, read_bytes).is_none());
    assert!(disk.load_with(StageId::FacsBodyDeltas, 0xdead_beef, read_bytes).is_none());
    // Bit flip in payload fails content-hash verification.
    let mut corrupt = fs::read(&path).unwrap();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0xff;
    fs::write(&path, &corrupt).unwrap();
    assert!(disk.load_with(StageId::FacsBodyDeltas, 0x1234_5678_9abc_def0, read_bytes).is_none());
    // Truncated file fails closed.
    fs::write(&path, &corrupt[..16]).unwrap();
    assert!(disk.load_with(StageId::FacsBodyDeltas, 0x1234_5678_9abc_def0, read_bytes).is_none());

    // Cross-cache disk TallyReplay fidelity (hero + hostile MAX_BUILD_WORK limit).
    struct TempStore(std::path::PathBuf);
    impl specula_model::recipe::StageDiskStore for TempStore {
        fn load_blob(&self, s: StageId, k: u64) -> Option<Vec<u8>> { fs::read(DiskStageCache::new(&self.0).entry_path(s, k)).ok() }
        fn save_blob(&self, s: StageId, k: u64, b: &[u8]) {
            let p = DiskStageCache::new(&self.0).entry_path(s, k);
            let _ = fs::create_dir_all(&self.0);
            let _ = fs::write(p, b);
        }
        fn invalidate_blob(&self, s: StageId, k: u64) { let _ = fs::remove_file(DiskStageCache::new(&self.0).entry_path(s, k)); }
    }
    let store_dir = dir.join("replay");
    let store = std::sync::Arc::new(TempStore(store_dir));
    let style = Style::parse(HERO_STYLE).unwrap();
    let params = BuildParams::new(&style);
    let hero_rec = Recipe::parse(&hero_recipe("skin_warrior", 0.5, 0.055, 41, 0.044, 43, 0.012, false, true, 0.85, true, 1, false, 256), &style).unwrap();
    let cache_a = StageCache::with_defaults();
    cache_a.set_disk_store(Some(store.clone()));
    let cold = build_recipe_with_cache(&hero_rec, &params, &cache_a).expect("cache_a hero");
    let ops: Vec<&str> = std::iter::repeat_n(r#"{"op":"displace","amount":0.01,"octaves":6}"#, 64).collect();
    let hostile_work = format!(
        r#"{{"recipe":1,"name":"hostile_disk","lods":[],"collider":"none","parts":[{{"name":"b0","material":"skin_warrior","shape":{{"op":"homo_body","sex":"male","subdiv":1}}}},{{"name":"s0","material":"bronze_prop","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{}]}},{{"name":"s1","material":"bronze_prop","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{}]}},{{"name":"s2","material":"bronze_prop","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{}]}} ]}}"#,
        ops.join(","), ops.join(","), ops.join(",")
    );
    let ec = build_recipe_uncached(&Recipe::parse(&hostile_work, &style).unwrap(), &params).unwrap_err();
    let cache_b = StageCache::with_defaults();
    cache_b.set_disk_store(Some(store));
    let warm_from_disk = build_recipe_with_cache(&hero_rec, &params, &cache_b).expect("cache_b hero");
    assert_models_bit_identical(&cold, &warm_from_disk, "disk tally replay");
    let ew = build_with_cache(&hostile_work, &params, &cache_b).unwrap_err();
    assert_eq!((ew.code, ew.path, ew.measured), (ErrorCode::Limit, ec.path, ec.measured));

    let _ = fs::remove_dir_all(&dir);
}
