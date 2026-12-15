//! MCP tools for `.spesh` shaders (`shader_schema`, `shader_list`, `shader_check`,
//! `shader_reload`). All compilation runs off the engine thread via [`Engine::offload`] using an
//! in-memory [`MemoryLoader`] snapshot of `World::files`.

use crate::jobs::{JobOwner, Reply};
use crate::project::{kind_for, FileKind, MountKind};
use crate::schedule::Class;
use crate::tools::{bool_arg, check_keys, string_arg, Command, Request};
use crate::workers::{Failed, JobKind, Offload};
use crate::world::WorldError;
use specula_core::Json;
use specula_gpu::{CustomShaderKind as GpuCustomKind, Gpu, GpuError};
use specula_protocol::{ToolDef, ToolOutput};
use specula_shader::ast::CustomShaderKind as AstCustomKind;
use specula_shader::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use specula_shader::resolve::MemoryLoader;
use specula_shader::{check_custom_surface_guards, check_raptorlake_guards, compile_source, schema_doc, CompileOptions, CompiledShader};
use std::collections::BTreeSet;

/// Maximum inline `.spesh` source size accepted by `shader_check` (256 KiB).
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;
/// Maximum `features` flags accepted per compile.
pub const MAX_FEATURES: usize = 16;
/// Maximum MSL preview returned by `shader_check` (8 KiB).
pub const MAX_MSL_PREVIEW_BYTES: usize = 8 * 1024;
/// Maximum project shader files snapshotted from `World::files`.
pub const MAX_PROJECT_SHADERS: usize = 256;
/// Ceiling for shader tool answers (`bounds::DEFAULT_ANSWER`).
pub const MAX_ANSWER_BYTES: usize = crate::bounds::DEFAULT_ANSWER;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaderCall {
    Schema,
    List { kind: Option<String> },
    Check { source: Option<String>, path: Option<String>, features: Vec<String>, emit_msl: bool },
    Reload { target: String, reset: bool, features: Vec<String> },
}

impl ShaderCall {
    pub fn class(&self) -> Class {
        match self {
            ShaderCall::Schema | ShaderCall::List { .. } => Class::Read,
            ShaderCall::Check { .. } => Class::Big,
            ShaderCall::Reload { .. } => Class::Render,
        }
    }
}

pub fn is_project_shader_target(target: &str) -> bool {
    target.strip_prefix("assets/").is_some_and(|rel| kind_for(MountKind::Assets, rel) == Some(FileKind::Shader))
}

fn project_shader_name(path: &str) -> &str {
    path.strip_prefix("assets/shaders/").and_then(|s| s.strip_suffix(".spesh")).unwrap_or(path)
}

fn parse_features(args: &Json) -> Result<Vec<String>, String> {
    let Some(val) = args.get("features").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let arr = val.as_array().ok_or_else(|| "'features' must be an array of strings".to_owned())?;
    if arr.len() > MAX_FEATURES {
        return Err(format!("'features' takes at most {MAX_FEATURES} flags"));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let s = item.as_str().ok_or_else(|| format!("'features[{i}]' must be a string"))?;
        if s.is_empty() || s.len() > 64 {
            return Err(format!("'features[{i}]' must be 1..64 characters"));
        }
        if !seen.insert(s.to_owned()) {
            return Err(format!("duplicate feature '{s}'"));
        }
        out.push(s.to_owned());
    }
    Ok(out)
}

pub fn parse(name: &str, args: &Json) -> Option<Result<ShaderCall, String>> {
    let parsed = match name {
        "shader_schema" => (|| {
            check_keys(args, "shader_schema", &[&[]])?;
            Ok(ShaderCall::Schema)
        })(),
        "shader_list" => (|| {
            check_keys(args, "shader_list", &[&["kind"]])?;
            let kind = string_arg(args, "kind")?.map(str::to_owned);
            if let Some(ref k) = kind {
                if !matches!(k.as_str(), "all" | "builtin" | "project" | "custom") {
                    return Err("'kind' must be all, builtin, project, or custom".into());
                }
            }
            Ok(ShaderCall::List { kind })
        })(),
        "shader_check" => (|| {
            check_keys(args, "shader_check", &[&["source", "path", "features", "emit_msl"]])?;
            let source = string_arg(args, "source")?.map(str::to_owned);
            let path = string_arg(args, "path")?.map(str::to_owned);
            match (&source, &path) {
                (None, None) => return Err("shader_check requires either 'source' or 'path'".into()),
                (Some(_), Some(_)) => return Err("shader_check accepts either 'source' or 'path', not both".into()),
                (Some(s), None) if s.len() > MAX_SOURCE_BYTES => {
                    return Err(format!("'source' is {} bytes; max is {MAX_SOURCE_BYTES}", s.len()));
                }
                (None, Some(p)) if !is_project_shader_target(p) => {
                    return Err("'path' must be a project shader like \"assets/shaders/<name>.spesh\"".into());
                }
                _ => {}
            }
            let features = parse_features(args)?;
            let emit_msl = bool_arg(args, "emit_msl")?.unwrap_or(true);
            Ok(ShaderCall::Check { source, path, features, emit_msl })
        })(),
        "shader_reload" => (|| {
            check_keys(args, "shader_reload", &[&["target", "reset", "features"]])?;
            let target = string_arg(args, "target")?.filter(|s| !s.is_empty()).ok_or_else(|| "'target' is required".to_owned())?.to_owned();
            let reset = bool_arg(args, "reset")?.unwrap_or(false);
            let features = parse_features(args)?;
            Ok(ShaderCall::Reload { target, reset, features })
        })(),
        _ => return None,
    };
    Some(parsed)
}

pub fn definitions() -> Vec<ToolDef> {
    let s = |max: usize, d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    let b = |d: &str| Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]);
    let features_prop = || Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_FEATURES)), ("uniqueItems", Json::Bool(true)), ("items", Json::obj([("type", Json::from("string")), ("maxLength", Json::from(64))])), ("description", Json::from("Optional feature flags enabled for #[cfg(...)]"))]);
    let schema = |props: Vec<(&str, Json)>, req: &[&str]| Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr(req.iter().copied().map(Json::from)))]);
    vec![
        ToolDef { name: "shader_schema".into(), description: "Return the concise .spesh shader language reference, built-in functions, custom SurfaceInput/SurfaceOutput and PostInput ABI, limits, and copy-paste examples. Read-only.".into(), input_schema: schema(vec![], &[]) },
        ToolDef { name: "shader_list".into(), description: "Return GPU system_info (OS, arch, backend, shader target, adapter, vendor_name), all 58 built-in shader stages with override status, project assets/shaders/*.spesh files, and registered custom shaders. Read-only.".into(), input_schema: schema(vec![("kind", s(16, "Optional filter: all, builtin, project, or custom"))], &[]) },
        ToolDef { name: "shader_check".into(), description: "Compile and validate a .spesh shader off the engine thread against project shader imports, running structural SPIR-V validation, Intel RaptorLake guards, reflection, and optional MSL 3.x preview. Read-only.".into(), input_schema: schema(vec![("source", s(MAX_SOURCE_BYTES, "Inline .spesh source text (up to 256 KiB)")), ("path", s(256, "Project shader path under assets/shaders/<name>.spesh")), ("features", features_prop()), ("emit_msl", b("Emit MSL 3.x preview (default true, truncated to 8 KiB)"))], &[]) },
        ToolDef { name: "shader_reload".into(), description: "Compile off-thread and atomically hot-reload a built-in shader stage override (lead-only; reset: true restores built-in SPIR-V) or a project #[shader(surface)] / #[shader(post)] shader under assets/shaders/<name>.spesh.".into(), input_schema: schema(vec![("target", s(256, "Built-in stage name (e.g. \"mesh.frag\") or project path \"assets/shaders/<name>.spesh\"")), ("reset", b("Restore built-in stage to compiled-in SPIR-V or deactivate a custom shader")), ("features", features_prop())], &["target"]) },
    ]
}

fn world_error(e: &WorldError) -> ToolOutput {
    ToolOutput::error(e.to_json().to_string())
}

fn gpu_error_output(e: &GpuError) -> ToolOutput {
    let mut j = Json::obj([("error", Json::from("gpu_error")), ("message", Json::from(e.message.as_str()))]);
    if let Some(vk) = e.vk_result {
        j.set("vk_result", Json::from(vk));
    }
    ToolOutput::error(j.to_string())
}

fn finish_gpu_reload(target: &str, kind: &str, action: &str, spirv_bytes: usize, res: Result<(), GpuError>, ok_json: Json) -> ToolOutput {
    match res {
        Ok(()) => {
            specula_core::trace_event!(&crate::trace_sink::WRITES, Info, "shader_reload", target = target, kind = kind, action = action, ok = true, spirv_bytes = spirv_bytes);
            bounded(ok_json)
        }
        Err(err) => {
            specula_core::trace_event!(&crate::trace_sink::WRITES, Warn, "shader_reload", target = target, kind = kind, action = action, ok = false);
            gpu_error_output(&err)
        }
    }
}

fn bounded(j: Json) -> ToolOutput {
    let text = j.to_string();
    if text.len() > MAX_ANSWER_BYTES {
        return world_error(&WorldError::new("too_large", format!("answer is {} bytes; max is {MAX_ANSWER_BYTES}", text.len())));
    }
    ToolOutput::text(text)
}

fn bounded_error(j: Json) -> ToolOutput {
    let text = j.to_string();
    if text.len() > MAX_ANSWER_BYTES {
        return world_error(&WorldError::new("too_large", format!("error answer is {} bytes; max is {MAX_ANSWER_BYTES}", text.len())));
    }
    ToolOutput::error(text)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> (String, bool) {
    if s.len() <= max_bytes {
        return (s.to_owned(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (s[..end].to_owned(), true)
}

fn custom_kind_label(kind: GpuCustomKind) -> &'static str {
    match kind {
        GpuCustomKind::Surface => "surface",
        GpuCustomKind::Post => "post",
    }
}

pub fn shader_schema_json() -> Json {
    let limits = Json::obj([("max_source_bytes", Json::from(MAX_SOURCE_BYTES)), ("max_features", Json::from(MAX_FEATURES)), ("max_msl_preview_bytes", Json::from(MAX_MSL_PREVIEW_BYTES))]);
    Json::obj([("language", Json::from("spesh")), ("spirv_target", Json::from("spirv-1.6")), ("msl_target", Json::from("msl-3.0")), ("project_dir", Json::from("assets/shaders/<name>.spesh")), ("limits", limits), ("schema", Json::from(schema_doc()))])
}

fn build_loader(files: &[crate::project_tools::KindFile]) -> MemoryLoader {
    let mut loader = MemoryLoader::default();
    for (path, _, text, _, _) in files {
        if let Some(stem) = path.strip_prefix("assets/shaders/").and_then(|s| s.strip_suffix(".spesh")) {
            loader.insert(stem, text.as_ref());
        }
    }
    loader
}

fn compile_checked(file: &str, src: &str, opts: &CompileOptions, loader: &MemoryLoader) -> Result<CompiledShader, ShaderError> {
    let compiled = compile_source(file, src, opts, loader)?;
    check_raptorlake_guards(file, &compiled.spirv)?;
    Ok(compiled)
}

enum ReloadPayload {
    Builtin(CompiledShader),
    CustomSurface { untextured: CompiledShader, textured: Box<CompiledShader> },
    CustomPost(CompiledShader),
}

fn check_shader_work(file: &str, src: &str, opts: &CompileOptions, loader: &MemoryLoader) -> Result<CompiledShader, ShaderError> {
    let compiled = compile_checked(file, src, opts, loader)?;
    if compiled.ir.custom_kind == Some(AstCustomKind::Surface) {
        check_custom_surface_guards(&compiled.spirv)?;
        if !opts.features.contains("TEXTURED") {
            let mut tex_opts = opts.clone();
            tex_opts.features.insert("TEXTURED".to_owned());
            let tex = compile_checked(file, src, &tex_opts, loader)?;
            check_custom_surface_guards(&tex.spirv)?;
        }
    }
    Ok(compiled)
}

fn reload_shader_work(file: &str, src: &str, target: &str, is_project: bool, opts: &CompileOptions, loader: &MemoryLoader) -> Result<ReloadPayload, ShaderError> {
    let compiled = compile_checked(file, src, opts, loader)?;
    if !is_project {
        let expected = if target.ends_with(".vert") { Some(0u32) } else if target.ends_with(".frag") { Some(4u32) } else { None };
        if let Some(exp) = expected {
            if compiled.spirv_summary.execution_models.as_slice() != [exp] {
                return Err(ShaderError::single(Diagnostic::new(
                    ErrorCode::InvalidStage,
                    Span::synthetic(file),
                    format!("built-in stage '{target}' requires execution model {exp}, got {:?}", compiled.spirv_summary.execution_models),
                )));
            }
        }
        return Ok(ReloadPayload::Builtin(compiled));
    }
    match compiled.ir.custom_kind {
        None => Err(ShaderError::single(Diagnostic::new(ErrorCode::CustomShader, Span::synthetic(file), "project shader must declare #[shader(surface)] or #[shader(post)] for shader_reload"))),
        Some(AstCustomKind::Post) => Ok(ReloadPayload::CustomPost(compiled)),
        Some(AstCustomKind::Surface) => {
            let has_tex = opts.features.contains("TEXTURED");
            let untextured = if !has_tex { compiled.clone() } else {
                let mut o = opts.clone();
                o.features.remove("TEXTURED");
                compile_checked(file, src, &o, loader)?
            };
            check_custom_surface_guards(&untextured.spirv)?;
            let textured = if has_tex { compiled } else {
                let mut o = opts.clone();
                o.features.insert("TEXTURED".to_owned());
                compile_checked(file, src, &o, loader)?
            };
            check_custom_surface_guards(&textured.spirv)?;
            Ok(ReloadPayload::CustomSurface { untextured, textured: Box::new(textured) })
        }
    }
}

fn shader_error_json(file: &str, err: &ShaderError) -> Json {
    Json::obj([("ok", Json::Bool(false)), ("file", Json::from(file)), ("diagnostics", Json::arr(err.diagnostics.iter().map(Diagnostic::to_json))), ("reflection", Json::Null), ("spirv_bytes", Json::from(0)), ("spirv_summary", Json::Null), ("msl_preview", Json::Null)])
}

impl crate::Engine {
    pub(crate) fn shader_call(&mut self, call: ShaderCall) -> ToolOutput {
        match call {
            ShaderCall::Schema => bounded(shader_schema_json()),
            ShaderCall::List { kind } => self.shader_list(kind.as_deref()),
            ShaderCall::Check { .. } | ShaderCall::Reload { .. } => {
                unreachable!("handled via start_shader_check / start_shader_reload")
            }
        }
    }

    fn shader_list(&self, kind: Option<&str>) -> ToolOutput {
        let want_all = kind.is_none() || kind == Some("all");
        let mut fields = vec![("system_info", self.gpu.system_info().to_json())];
        if want_all || kind == Some("builtin") {
            let overrides = self.gpu.builtin_shader_overrides();
            let builtins = Gpu::builtin_shader_names().iter().map(|name| {
                let over = overrides.get(*name).copied();
                Json::obj([
                    ("name", Json::from(*name)),
                    ("overridden", Json::Bool(over.is_some())),
                    ("override_bytes", over.map_or(Json::Null, Json::from)),
                ])
            });
            fields.push(("builtins", Json::arr(builtins)));
        }
        if want_all || kind == Some("project") {
            let files = self.project_files_of_kind(FileKind::Shader, MAX_PROJECT_SHADERS);
            let project_shaders = files.iter().map(|(path, version, text, _, _)| {
                Json::obj([("path", Json::from(path.as_str())), ("version", Json::from(*version)), ("bytes", Json::from(text.len()))])
            });
            fields.push(("project_shaders", Json::arr(project_shaders)));
        }
        if want_all || kind == Some("custom") {
            let custom = self.gpu.custom_shaders();
            let items = custom.into_iter().map(|(name, k)| Json::obj([("name", Json::from(name)), ("kind", Json::from(custom_kind_label(k)))]));
            fields.push(("custom_shaders", Json::arr(items)));
        }
        bounded(Json::obj(fields))
    }

    pub(crate) fn start_shader_check(&mut self, request: Request) {
        let Command::Shader(ShaderCall::Check { source, path, features, emit_msl }) = request.command else { return };
        if let Some(ref p) = path {
            let jpath = crate::project::journal_path(p);
            if let Err(e) = crate::authority::require_world_scope(&request.session.auth.world_scopes, &jpath, "shader_check") {
                let _ = request.reply.send(world_error(&e));
                return;
            }
        }
        let files = self.project_files_of_kind(FileKind::Shader, MAX_PROJECT_SHADERS);
        let loader = build_loader(&files);
        let (file_label, src_text) = match (source, path) {
            (Some(s), None) => ("<inline>.spesh".to_owned(), s),
            (None, Some(p)) => match files.iter().find(|(fp, ..)| *fp == p) {
                Some((_, _, text, ..)) => (p.rsplit('/').next().unwrap_or(&p).to_owned(), text.to_string()),
                None => {
                    let _ = request.reply.send(world_error(&WorldError::new("not_found", format!("project shader '{p}' not found")).with("path", p)));
                    return;
                }
            },
            _ => unreachable!("validated by parse"),
        };
        let opts = CompileOptions { features: features.into_iter().collect(), emit_msl, validate_spirv: true };
        let owner = JobOwner { name: self.swarm.agent_name(&request.session), key: self.swarm.key(&request.session) };
        let reply: Reply = request.reply;
        let err_reply = reply.clone();
        let offload = Offload::agent(JobKind::ShaderCheck, owner, &request.session.id, request.call).class(Class::Big);
        let file_for_work = file_label.clone();
        let work = move |_cancel: &crate::workers::Cancel| check_shader_work(&file_for_work, &src_text, &opts, &loader);
        let then = move |_e: &mut crate::Engine, res: Result<Result<CompiledShader, ShaderError>, Failed>| {
            let out = match res {
                Ok(Ok(compiled)) => {
                    let (msl_preview, msl_truncated) = match compiled.msl.as_deref() {
                        Some(m) => {
                            let (p, trunc) = truncate_utf8(m, MAX_MSL_PREVIEW_BYTES);
                            (Json::from(p), trunc)
                        }
                        None => (Json::Null, false),
                    };
                    let mut j = Json::obj([
                        ("ok", Json::Bool(true)),
                        ("file", Json::from(file_label.as_str())),
                        ("diagnostics", Json::arr([])),
                        ("reflection", compiled.reflection.to_json()),
                        ("spirv_bytes", Json::from(compiled.spirv.len())),
                        ("spirv_summary", compiled.spirv_summary.to_json()),
                        ("msl_preview", msl_preview),
                    ]);
                    if msl_truncated {
                        j.set("msl_truncated", Json::Bool(true));
                    }
                    bounded(j)
                }
                Ok(Err(err)) => bounded(shader_error_json(&file_label, &err)),
                Err(failed) => failed.to_output(JobKind::ShaderCheck),
            };
            let _ = reply.send(out);
        };
        if let Err(err) = self.offload(offload, work, then) {
            let _ = err_reply.send(world_error(&err));
        }
    }

    pub(crate) fn start_shader_reload(&mut self, request: Request) {
        let Command::Shader(ShaderCall::Reload { target, reset, features }) = request.command else { return };
        let is_project = is_project_shader_target(&target);
        let is_builtin = !is_project && Gpu::builtin_shader_names().contains(&target.as_str());
        if !is_project && !is_builtin {
            let _ = request.reply.send(world_error(
                &WorldError::new("unknown_shader", format!("unknown shader target '{}': expected a built-in stage name or assets/shaders/<name>.spesh", crate::bounds::echo(&target)))
                    .with("target", target),
            ));
            return;
        }
        if is_project {
            let jpath = crate::project::journal_path(&target);
            if let Err(e) = crate::authority::require_world_scope(&request.session.auth.world_scopes, &jpath, "shader_reload") {
                let _ = request.reply.send(world_error(&e));
                return;
            }
        }
        if is_builtin {
            let have = crate::authority::authority(&self.swarm, &request.session.id);
            if let Err(e) = crate::authority::may_reload_builtin_shader(have) {
                let _ = request.reply.send(world_error(&e));
                return;
            }
            if reset {
                let out = match self.gpu.reset_builtin_shader(&target) {
                    Ok(()) => {
                        specula_core::trace_event!(&crate::trace_sink::WRITES, Info, "shader_reload", target = target.as_str(), kind = "builtin", action = "reset", ok = true);
                        bounded(Json::obj([("ok", Json::Bool(true)), ("target", Json::from(target.as_str())), ("kind", Json::from("builtin")), ("action", Json::from("reset"))]))
                    }
                    Err(err) => {
                        specula_core::trace_event!(&crate::trace_sink::WRITES, Warn, "shader_reload", target = target.as_str(), kind = "builtin", action = "reset", ok = false);
                        gpu_error_output(&err)
                    }
                };
                let _ = request.reply.send(out);
                return;
            }
        } else if reset {
            let shader_name = project_shader_name(&target).to_owned();
            self.gpu.unregister_custom_shader(&shader_name);
            specula_core::trace_event!(&crate::trace_sink::WRITES, Info, "shader_reload", target = target.as_str(), kind = "custom", action = "reset", ok = true);
            let _ = request.reply.send(bounded(Json::obj([("ok", Json::Bool(true)), ("target", Json::from(target.as_str())), ("name", Json::from(shader_name.as_str())), ("kind", Json::from("custom")), ("action", Json::from("reset"))])));
            return;
        }

        let files = self.project_files_of_kind(FileKind::Shader, MAX_PROJECT_SHADERS);
        let loader = build_loader(&files);
        let src_path = if is_builtin { format!("assets/shaders/{target}.spesh") } else { target.clone() };
        let Some((_, _, text, ..)) = files.iter().find(|(fp, ..)| *fp == src_path) else {
            let _ = request.reply.send(world_error(
                &WorldError::new("not_found", format!("no shader source found at '{src_path}'")).with("path", src_path),
            ));
            return;
        };
        let file_label = src_path.rsplit('/').next().unwrap_or(&src_path).to_owned();
        let src_text = text.to_string();
        let opts = CompileOptions { features: features.into_iter().collect(), emit_msl: false, validate_spirv: true };
        let owner = JobOwner { name: self.swarm.agent_name(&request.session), key: self.swarm.key(&request.session) };
        let reply = request.reply;
        let err_reply = reply.clone();
        let offload = Offload::agent(JobKind::ShaderReload, owner, &request.session.id, request.call).class(Class::Render);
        let target_for_work = target.clone();
        let work = move |_cancel: &crate::workers::Cancel| reload_shader_work(&file_label, &src_text, &target_for_work, is_project, &opts, &loader);
        let then = move |e: &mut crate::Engine, res: Result<Result<ReloadPayload, ShaderError>, Failed>| {
            let out = match res {
                Ok(Ok(ReloadPayload::Builtin(compiled))) => finish_gpu_reload(&target, "builtin", "reload", compiled.spirv.len(), e.gpu.reload_builtin_shader(&target, &compiled.spirv), Json::obj([("ok", Json::Bool(true)), ("target", Json::from(target.as_str())), ("kind", Json::from("builtin")), ("action", Json::from("reload")), ("spirv_bytes", Json::from(compiled.spirv.len()))])),
                Ok(Ok(ReloadPayload::CustomSurface { untextured, textured })) => {
                    let shader_name = project_shader_name(&target).to_owned();
                    let res = e.gpu.register_custom_surface(&shader_name, &untextured.spirv, &untextured.reflection, &textured.spirv, &textured.reflection).and_then(|()| e.gpu.set_active_custom_surface(Some(&shader_name)));
                    finish_gpu_reload(&target, "surface", "reload", untextured.spirv.len(), res, Json::obj([("ok", Json::Bool(true)), ("target", Json::from(target.as_str())), ("name", Json::from(shader_name.as_str())), ("kind", Json::from("surface")), ("action", Json::from("reload")), ("spirv_bytes", Json::from(untextured.spirv.len())), ("textured_spirv_bytes", Json::from(textured.spirv.len())), ("reflection", untextured.reflection.to_json())]))
                }
                Ok(Ok(ReloadPayload::CustomPost(compiled))) => {
                    let shader_name = project_shader_name(&target).to_owned();
                    let res = e.gpu.register_custom_shader(&shader_name, GpuCustomKind::Post, &compiled.spirv, &compiled.reflection).and_then(|()| e.gpu.set_active_custom_post(Some(&shader_name)));
                    finish_gpu_reload(&target, "post", "reload", compiled.spirv.len(), res, Json::obj([("ok", Json::Bool(true)), ("target", Json::from(target.as_str())), ("name", Json::from(shader_name.as_str())), ("kind", Json::from("post")), ("action", Json::from("reload")), ("spirv_bytes", Json::from(compiled.spirv.len())), ("reflection", compiled.reflection.to_json())]))
                }
                Ok(Err(err)) => {
                    let mut j = shader_error_json(&target, &err);
                    j.set("error", Json::from("shader_compile"));
                    bounded_error(j)
                }
                Err(failed) => failed.to_output(JobKind::ShaderReload),
            };
            let _ = reply.send(out);
        };
        if let Err(err) = self.offload(offload, work, then) {
            let _ = err_reply.send(world_error(&err));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_schema_is_compact_and_doc_free() {
        let j = shader_schema_json();
        let text = j.to_string();
        assert!(text.len() < 64 * 1024, "schema too large: {}", text.len());
        let needle = ["docs", "/"].concat();
        assert!(!text.contains(&needle));
        assert!(text.contains("SurfaceInput"));
        assert!(text.contains("PostInput"));
    }

    #[test]
    fn parse_validates_bounds_and_targets() {
        let too_big = Json::obj([("source", Json::from("x".repeat(MAX_SOURCE_BYTES + 1)))]);
        assert!(parse("shader_check", &too_big).unwrap().is_err());
        let bad_path = Json::obj([("path", Json::from("assets/recipes/a.json"))]);
        assert!(parse("shader_check", &bad_path).unwrap().is_err());
        let ok = Json::obj([("path", Json::from("assets/shaders/water.spesh"))]);
        assert!(parse("shader_check", &ok).unwrap().is_ok());
        assert!(is_project_shader_target("assets/shaders/water.spesh"));
        assert!(!is_project_shader_target("assets/shaders/../x.spesh"));
    }

    #[test]
    fn surface_check_and_reload_cover_textured_and_stage_guards() {
        let surf = "#[shader(surface)]\nfn surface(ctx: SurfaceInput) -> SurfaceOutput {\n    return SurfaceOutput { albedo: vec3(ctx.uv.x, ctx.uv.y, 0.5), emissive: vec3(0.0), roughness: 0.5, metallic: 0.0, specular: 0.5, opacity: 1.0, alpha_discard: false };\n}";
        let opts = CompileOptions { features: BTreeSet::new(), emit_msl: false, validate_spirv: true };
        let loader = MemoryLoader::default();
        assert!(check_shader_work("surf.spesh", surf, &opts, &loader).is_ok());
        assert!(matches!(reload_shader_work("surf.spesh", surf, "assets/shaders/surf.spesh", true, &opts, &loader), Ok(ReloadPayload::CustomSurface { .. })));
        let err = reload_shader_work("surf.spesh", surf, "mesh.vert", false, &opts, &loader);
        assert!(err.is_err());
        let big = bounded_error(Json::obj([("msg", Json::from("x".repeat(MAX_ANSWER_BYTES + 1)))]));
        assert!(big.is_error);
    }
}
