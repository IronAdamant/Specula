//! GPU integration and contract tests for the zero-dependency GPU blendshape compute pipeline
//! (`upload_morph_source`, `alloc_morphed_mesh`, `dispatch_morph`, `retire_morph_source`).
//!
//! Skips cleanly when Vulkan is unavailable; verifies `< 1e-4` parity against `eval_morph_cpu`,
//! lit + shadow + ID rendering, and zero Vulkan validation / synchronization errors.

mod common;

use common::{
    gpu_or_skip, look_at_rh, mul, perspective_vk_reverse_z, pixel, translation, validation_errors, IDENTITY,
};
use specula_gpu::{
    eval_morph_cpu, morph_eval_spirv, pack_morph_csr, AdapterPreference, DrawItem, Environment, ErrorReason,
    FrameDesc, Gpu, GpuOptions, IdKind, Material, MeshStreams, MorphDeltaInput, MorphSourceId, ShadowSettings,
    SkinVertex, Surface, Vertex, MAX_MORPH_SHAPES,
};

fn build_test_mesh() -> (Vec<Vertex>, Vec<u32>, Vec<[f32; 2]>, Vec<SkinVertex>) {
    // 135 vertices (> 2 * 64 workgroups, non-multiple of 64 to exercise bounds check).
    let stacks = 8u32;
    let slices = 14u32;
    let mut verts = Vec::new();
    let mut uvs = Vec::new();
    let mut skin = Vec::new();
    let mut indices = Vec::new();
    for i in 0..=stacks {
        let v = i as f32 / stacks as f32;
        let (st, ct) = (v * std::f32::consts::PI).sin_cos();
        for j in 0..=slices {
            let u = j as f32 / slices as f32;
            let (sp, cp) = (u * std::f32::consts::TAU).sin_cos();
            let n = [st * cp, ct, st * sp];
            let p = [n[0] * 0.45, n[1] * 0.45, n[2] * 0.45];
            let c = [((u * 200.0) as u8).saturating_add(40), ((v * 200.0) as u8).saturating_add(40), 220, 255];
            verts.push(Vertex::with_color(p, n, c));
            uvs.push([u, v]);
            skin.push(SkinVertex { joints: [0, 0, 0, 0], weights: [255, 0, 0, 0] });
        }
    }
    let stride = slices + 1;
    for i in 0..stacks {
        for j in 0..slices {
            let (a, b, c, d) = (i * stride + j, i * stride + j + 1, (i + 1) * stride + j, (i + 1) * stride + j + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (verts, indices, uvs, skin)
}

fn build_deltas(verts: &[Vertex]) -> Vec<Vec<MorphDeltaInput>> {
    verts
        .iter()
        .enumerate()
        .map(|(idx, v)| {
            let mut list = Vec::new();
            // Leave some vertices with 0 deltas to test empty CSR ranges.
            if idx % 7 == 0 {
                return list;
            }
            // Shape 0: horizontal shift (+X) + tilted normal.
            list.push((0u32, [0.55, 0.0, 0.0], [0.25, 0.10, 0.0]));
            // Shape 1: vertical stretch (+Y) proportional to y.
            if v.position[1] > 0.0 {
                list.push((1u32, [0.0, 0.35 * v.position[1], 0.0], [0.0, 0.30, 0.05]));
            }
            // Shape 2: radial puff along normal.
            list.push((2u32, [v.normal[0] * 0.12, v.normal[1] * 0.12, v.normal[2] * 0.12], [0.0, 0.0, 0.0]));
            // Shape 127: high-index corrective combo slot (verifies >= 128 shapes supported).
            if idx % 3 == 0 {
                list.push((127u32, [0.0, -0.18, 0.22], [-0.15, 0.05, 0.20]));
            }
            list
        })
        .collect()
}

fn assert_vertices_match(label: &str, got: &[Vertex], expected: &[Vertex]) {
    assert_eq!(got.len(), expected.len(), "{label}: vertex count mismatch");
    let mut max_pos_err = 0.0f32;
    let mut max_nrm_err = 0.0f32;
    for (i, (g, e)) in got.iter().zip(expected).enumerate() {
        assert_eq!(g.color, e.color, "{label}: vertex {i} color mismatch");
        for k in 0..3 {
            let pe = (g.position[k] - e.position[k]).abs();
            let ne = (g.normal[k] - e.normal[k]).abs();
            max_pos_err = max_pos_err.max(pe);
            max_nrm_err = max_nrm_err.max(ne);
            assert!(
                pe < 1e-4,
                "{label}: vertex {i} pos[{k}] mismatch: gpu={} cpu={} (err={pe})",
                g.position[k],
                e.position[k]
            );
            assert!(
                ne < 1e-4,
                "{label}: vertex {i} nrm[{k}] mismatch: gpu={} cpu={} (err={ne})",
                g.normal[k],
                e.normal[k]
            );
        }
    }
    eprintln!("{label}: {} verts matched (max_pos_err={max_pos_err:.2e}, max_nrm_err={max_nrm_err:.2e})", got.len());
}

#[test]
fn morph_spirv_passes_validator() {
    let spv = morph_eval_spirv();
    let summary = specula_shader::spirv_validate(&spv).expect("internal spirv_validate");
    assert!(summary.execution_models.contains(&5), "expected GLCompute (5), got {:?}", summary.execution_models);
    // Run external Vulkan SDK spirv-val if installed on this machine.
    let spirv_val = std::path::Path::new(r"C:\VulkanSDK\1.4.363.0\Bin\spirv-val.exe");
    if spirv_val.is_file() {
        let tmp = std::env::temp_dir().join(format!("specula-morph-eval-{}.spv", std::process::id()));
        std::fs::write(&tmp, &spv).expect("write temp spv");
        let out = std::process::Command::new(spirv_val)
            .args(["--target-env", "vulkan1.3"])
            .arg(&tmp)
            .output()
            .expect("run spirv-val");
        let _ = std::fs::remove_file(&tmp);
        assert!(
            out.status.success(),
            "spirv-val failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn morph_null_backend_contract() {
    let mut gpu = Gpu::new_null(&GpuOptions::default()).expect("null gpu");
    let (verts, indices, uvs, skin) = build_test_mesh();
    let delta_vecs = build_deltas(&verts);
    let delta_slices: Vec<&[MorphDeltaInput]> = delta_vecs.iter().map(Vec::as_slice).collect();
    let streams = MeshStreams { skin: Some(&skin), uvs: Some(&uvs), tangents: None };

    let src = gpu.upload_morph_source(&verts, &indices, &streams, &delta_slices).expect("upload morph");
    let dst = gpu.alloc_morphed_mesh(src).expect("alloc morphed");

    // Rest pose before any dispatch.
    assert_eq!(gpu.read_morphed_vertices(dst).unwrap(), verts);

    // Dispatch with shape 0 + 2 + 127 active.
    let mut weights = vec![0.0f32; 128];
    weights[0] = 0.75;
    weights[1] = 1.0;
    weights[2] = -0.3;
    weights[127] = 0.6;
    gpu.dispatch_morph(src, dst, &weights).expect("dispatch");
    let got = gpu.read_morphed_vertices(dst).expect("read");
    let csr = pack_morph_csr(verts.len(), &delta_slices).unwrap();
    let expected = eval_morph_cpu(&verts, &csr.ranges, &csr.deltas, &weights);
    assert_vertices_match("null_backend", &got, &expected);

    // Structured error checks.
    assert_eq!(
        gpu.alloc_morphed_mesh(MorphSourceId(99999)).unwrap_err().reason,
        Some(ErrorReason::UnknownId { kind: IdKind::MorphSource, id: 99999 })
    );
    assert!(gpu.dispatch_morph(src, dst, &vec![0.0; MAX_MORPH_SHAPES + 1]).is_err());

    gpu.retire_morph_source(src);
    gpu.destroy_mesh(dst);
}

fn run_gpu_morph_on_adapter(adapter: AdapterPreference, label: &str) {
    let test = format!("gpu_morph[{label}]");
    let Some(mut gpu) = gpu_or_skip(&test, adapter) else { return };
    let (verts, indices, uvs, skin) = build_test_mesh();
    let delta_vecs = build_deltas(&verts);
    let delta_slices: Vec<&[MorphDeltaInput]> = delta_vecs.iter().map(Vec::as_slice).collect();
    let csr = pack_morph_csr(verts.len(), &delta_slices).unwrap();
    let streams = MeshStreams { skin: Some(&skin), uvs: Some(&uvs), tangents: None };

    let src = gpu.upload_morph_source(&verts, &indices, &streams, &delta_slices).expect("upload_morph_source");
    let mesh_a = gpu.alloc_morphed_mesh(src).expect("alloc_morphed_mesh A");
    let mesh_b = gpu.alloc_morphed_mesh(src).expect("alloc_morphed_mesh B");
    gpu.prepare_variants(true, true).expect("prepare_variants");

    // 1. Dispatch distinct multi-shape weights to A and B in one batch and verify < 1e-4 GPU-vs-CPU parity.
    let mut w_a = vec![0.0f32; 128];
    w_a[0] = 0.85;
    w_a[1] = 0.60;
    w_a[2] = 0.45;
    w_a[127] = 0.90;

    let mut w_b = vec![0.0f32; 128];
    w_b[0] = -0.95;
    w_b[1] = 1.0;
    w_b[127] = -0.5;

    gpu.dispatch_morph(src, mesh_a, &w_a).expect("dispatch A");
    gpu.dispatch_morph(src, mesh_b, &w_b).expect("dispatch B");

    let got_a = gpu.read_morphed_vertices(mesh_a).expect("read A");
    let got_b = gpu.read_morphed_vertices(mesh_b).expect("read B");
    assert_vertices_match(&format!("{test}_A"), &got_a, &eval_morph_cpu(&verts, &csr.ranges, &csr.deltas, &w_a));
    assert_vertices_match(&format!("{test}_B"), &got_b, &eval_morph_cpu(&verts, &csr.ranges, &csr.deltas, &w_b));

    // 2. Render both morphed meshes through lit + shadow + ID passes in one frame.
    let (w, h) = (128u32, 128u32);
    let target = gpu.create_target(w, h).expect("target");
    let view_proj = mul(
        &perspective_vk_reverse_z(50f32.to_radians(), 1.0, 0.05),
        &look_at_rh([0.0, 0.3, 3.6], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    );
    let mut env = Environment {
        sun_direction: [0.3, 0.8, 0.5],
        sun_intensity: 1.2,
        ambient_intensity: 0.25,
        tonemap: true,
        ..Default::default()
    };
    env.shadow = ShadowSettings { enabled: true, resolution: 512, cascades: 1, distance: 12.0, softness: 1.0, bias: 1.0 };

    // Floor receiver for cast shadows.
    let floor = gpu
        .upload_mesh(
            &[
                Vertex::new([-3.0, -0.7, -3.0], [0.0, 1.0, 0.0]),
                Vertex::new([3.0, -0.7, -3.0], [0.0, 1.0, 0.0]),
                Vertex::new([3.0, -0.7, 3.0], [0.0, 1.0, 0.0]),
                Vertex::new([-3.0, -0.7, 3.0], [0.0, 1.0, 0.0]),
            ],
            &[0, 1, 2, 0, 2, 3],
        )
        .expect("floor");

    let bones = [IDENTITY];
    let draws = [
        DrawItem::new(floor, IDENTITY, [0.45, 0.45, 0.48, 1.0]),
        DrawItem {
            mesh: mesh_a,
            model: translation([0.0, 0.0, 0.0]),
            color: [0.85, 0.40, 0.30, 1.0],
            material: Material::Lit,
            surface: Surface { roughness: 0.4, specular: 0.8, ..Default::default() },
            skin: Some(0),
            bounds: None,
        },
        DrawItem {
            mesh: mesh_b,
            model: translation([0.0, 0.0, 0.0]),
            color: [0.30, 0.55, 0.85, 1.0],
            material: Material::Lit,
            surface: Surface { roughness: 0.4, specular: 0.8, ..Default::default() },
            skin: None,
            bounds: None,
        },
    ];
    let frame = FrameDesc {
        view_proj,
        reverse_z: true,
        clear_color: [0.05, 0.06, 0.08, 1.0],
        draws: &draws,
        environment: env,
        bones: &bones,
        ..Default::default()
    };

    // Frame 1: A shifted right (+X via shape 0), B shifted left (-X via shape 0).
    gpu.render_with_ids(target, &frame, &[1, 2, 3]).expect("render_with_ids 1");
    let cov1 = gpu.id_coverage(target, 3).expect("id_coverage 1");
    let cov_a1 = cov1.per_id[1];
    let cov_b1 = cov1.per_id[2];
    assert!(cov_a1.opaque_pixels > 100 && cov_b1.opaque_pixels > 100, "{test}: both morphed meshes must render: a={cov_a1:?} b={cov_b1:?}");
    let mid_a1 = (cov_a1.min[0] + cov_a1.max[0]) / 2;
    let mid_b1 = (cov_b1.min[0] + cov_b1.max[0]) / 2;
    assert!(mid_a1 > mid_b1 + 10, "{test}: A (+X morph) must sit right of B (-X morph): mid_a={mid_a1} mid_b={mid_b1}");

    // Frame 2: swap weights via GPU dispatch (no mesh re-upload!), verify rendered silhouettes swap!
    gpu.dispatch_morph(src, mesh_a, &w_b).expect("dispatch A swapped");
    gpu.dispatch_morph(src, mesh_b, &w_a).expect("dispatch B swapped");
    gpu.render_with_ids(target, &frame, &[1, 2, 3]).expect("render_with_ids 2");
    let rgba2 = gpu.read_rgba8(target).expect("read_rgba8");
    let cov2 = gpu.id_coverage(target, 3).expect("id_coverage 2");
    let cov_a2 = cov2.per_id[1];
    let cov_b2 = cov2.per_id[2];
    let mid_a2 = (cov_a2.min[0] + cov_a2.max[0]) / 2;
    let mid_b2 = (cov_b2.min[0] + cov_b2.max[0]) / 2;
    assert!(mid_b2 > mid_a2 + 10, "{test}: after weight swap B must sit right of A: mid_a={mid_a2} mid_b={mid_b2}");
    // Confirm the image isn't blank.
    let bg = pixel(&rgba2, w, 2, 2);
    let hit = pixel(&rgba2, w, mid_b2, (cov_b2.min[1] + cov_b2.max[1]) / 2);
    assert_ne!(hit, bg, "{test}: rendered morphed mesh pixel must differ from background");

    // 3. Clean deferred retirement + teardown with zero validation errors.
    gpu.retire_morph_source(src);
    gpu.flush_uploads().expect("flush retire");
    gpu.destroy_target(target);
    gpu.destroy_mesh(floor);
    gpu.destroy_mesh(mesh_a);
    gpu.destroy_mesh(mesh_b);
    let errors = validation_errors(&test, gpu);
    assert!(errors.is_empty(), "{test}: validation errors: {errors:#?}");
}

#[test]
fn gpu_morph_matches_cpu_and_renders_cleanly_on_every_adapter() {
    if !specula_gpu::is_available() {
        eprintln!("gpu_morph_matches_cpu_and_renders_cleanly_on_every_adapter: SKIPPED — Vulkan is not available");
        return;
    }
    let adapters = specula_gpu::enumerate_adapters().expect("enumerate_adapters");
    if adapters.is_empty() {
        eprintln!("gpu_morph_matches_cpu_and_renders_cleanly_on_every_adapter: SKIPPED — no adapters");
    }
    for a in &adapters {
        run_gpu_morph_on_adapter(AdapterPreference::Index(a.index), &format!("{}", a.index));
    }
}
