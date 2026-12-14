#![forbid(unsafe_code)]

//! External-consumer compile-time extension contract test (M6 Part 9):
//! Proves that downstream developer crates can implement every formalized Specula extension trait
//! without modifying Specula or adding any third-party crate to Cargo.lock:
//! 1. `specula_audio::AudioAssets` + `VoiceProvider` + `MusicSetProvider`
//! 2. `specula_fabula::StoryLookup`
//! 3. `specula_pack::AssetSource`
//! 4. `specula_protocol::Authenticator` (`#[cfg(feature = "agent")]`)
//! 5. `specula_sdk::Module` executed via `specula_logic::sandbox::InProcessSandbox` (`SandboxHost`)
//! 6. Custom `specula_logic::sandbox::SandboxHost` mock backend behind `Box<dyn SandboxHost>`

use specula::pack_source::{exists_compat, list_dir_compat, read_text_compat};
use specula_audio::wav::{self, WavFormat};
use specula_audio::{
    Audio, AudioAssets, AudioConfig, AudioError, Backend, ChainedVoiceProvider, ErrorCode,
    LipFlapEnvelope, MusicCue, MusicSetProvider, SilentCaptionProvider, Sound, StreamSource,
    VoiceClip, VoicePackProvider, VoiceProvider, VoiceRequest, VoiceSourceKind,
};
use specula_fabula::{Story, StoryLookup, StoryState};
use specula_logic::sandbox::{
    InProcessSandbox, SandboxBackend, SandboxError, SandboxHost, SandboxLimits, WasmSandboxHost,
};
use specula_logic::{CallOutcome, Handler, ModuleCode};
use specula_pack::{validate_asset_path, validate_prefix, AssetSource, PackError, PackOrigin};
use specula_sdk::abi::{entry, status};
use specula_sdk::{Cx, HookDef, Module, ModuleInfo, SdkError, StopReason, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

// ── 1. Custom specula_audio::{AudioAssets, VoiceProvider, MusicSetProvider} ──

struct MaskedAudioAssets {
    xor_key: u8,
    blobs: BTreeMap<String, Vec<u8>>,
}

impl MaskedAudioAssets {
    fn new(xor_key: u8) -> Self {
        Self { xor_key, blobs: BTreeMap::new() }
    }

    fn insert_plain(&mut self, rel_path: &str, plain: &[u8]) {
        let masked: Vec<u8> = plain.iter().map(|&b| b ^ self.xor_key).collect();
        self.blobs.insert(rel_path.to_owned(), masked);
    }
}

impl AudioAssets for MaskedAudioAssets {
    fn load_bytes(&self, rel_path: &str) -> specula_audio::Result<Option<Vec<u8>>> {
        if rel_path.contains("..") || rel_path.starts_with('/') || rel_path.contains('\\') {
            return Err(AudioError::at(ErrorCode::OutOfRange, rel_path, "unsafe relative asset path"));
        }
        Ok(self.blobs.get(rel_path).map(|b| b.iter().map(|&x| x ^ self.xor_key).collect()))
    }
}

struct StudioTtsVoiceProvider;

impl VoiceProvider for StudioTtsVoiceProvider {
    fn name(&self) -> &str {
        "studio_tts_v1"
    }

    fn resolve(&self, req: &VoiceRequest) -> specula_audio::Result<Option<VoiceClip>> {
        if req.speaker_id != "oracle" {
            return Ok(None);
        }
        let rate = req.sample_rate;
        let frames = (rate as usize) / 20; // 50 ms tone
        let mut pcm = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = (i as f32) / (rate as f32);
            pcm.push((t * 440.0 * std::f32::consts::TAU).sin() * 0.25);
        }
        let sound = Sound::new(&req.line_id, rate, 1, pcm)?;
        let envelope = LipFlapEnvelope::from_pcm(sound.samples(), sound.rate(), sound.channels());
        Ok(Some(VoiceClip {
            sound,
            envelope,
            gain_db: -3.0,
            source: VoiceSourceKind::External,
            provider_id: self.name().to_owned(),
        }))
    }
}

struct ProceduralCueStream {
    name: String,
    rate: u32,
    total: u64,
    pos: u64,
}

impl StreamSource for ProceduralCueStream {
    fn name(&self) -> &str {
        &self.name
    }

    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> usize {
        2
    }

    fn read(&mut self, out: &mut [f32]) -> specula_audio::Result<usize> {
        let max_frames = (out.len() / 2).min((self.total - self.pos) as usize);
        for f in 0..max_frames {
            let phase = ((self.pos + f as u64) as f32) / (self.rate as f32);
            let sample = (phase * 220.0 * std::f32::consts::TAU).sin() * 0.2;
            out[f * 2] = sample;
            out[f * 2 + 1] = sample;
        }
        self.pos += max_frames as u64;
        Ok(max_frames)
    }

    fn seek(&mut self, frame: u64) -> specula_audio::Result<()> {
        if frame > self.total {
            return Err(AudioError::new(ErrorCode::SeekOutOfRange, "seek past cue end"));
        }
        self.pos = frame;
        Ok(())
    }

    fn total_frames(&self) -> Option<u64> {
        Some(self.total)
    }
}

struct StudioMusicSetProvider;

impl MusicSetProvider for StudioMusicSetProvider {
    fn name(&self) -> &str {
        "studio_adaptive_music"
    }

    fn open_cue(&self, cue: &MusicCue) -> specula_audio::Result<Box<dyn StreamSource>> {
        Ok(Box::new(ProceduralCueStream {
            name: cue.mood.clone(),
            rate: 48_000,
            total: 48_000,
            pos: 0,
        }))
    }
}

#[test]
fn custom_audio_assets_voice_and_music_set_providers_integrate_cleanly() {
    // Custom AudioAssets plugged into VoicePackProvider decodes a masked WAV cleanly.
    let mut assets = MaskedAudioAssets::new(0x5A);
    let wav_samples: Vec<f32> = (0..2400).map(|i| ((i as f32) * 0.05).sin() * 0.3).collect();
    let wav_bytes = wav::encode(&wav_samples, 1, 24_000, WavFormat::Pcm16).expect("encode wav");
    assets.insert_plain("voices/en/hello.wav", &wav_bytes);
    assert!(assets.load_bytes("../escape.wav").is_err(), "traversal must be refused");

    let mut pack_provider = VoicePackProvider::new(Arc::new(assets));
    pack_provider
        .add_pack_json(
            "voices/en",
            r#"{
                "format": "specula.voice_pack.v1",
                "id": "studio_en",
                "locale": "en",
                "licence": "CC0-1.0",
                "lines": { "intro.greet": "hello.wav" }
            }"#,
        )
        .expect("register voice pack");

    let chain = ChainedVoiceProvider::new(vec![
        Box::new(pack_provider),
        Box::new(StudioTtsVoiceProvider),
        Box::new(SilentCaptionProvider),
    ]);

    let from_pack = chain
        .resolve(&VoiceRequest::new("guard", "intro.greet", "Hail."))
        .expect("pack resolve")
        .expect("voice pack clip");
    assert_eq!(from_pack.source, VoiceSourceKind::VoicePack);
    assert_eq!(from_pack.provider_id, "studio_en");

    let from_ext = chain
        .resolve(&VoiceRequest::new("oracle", "oracle.omen", "Beware the tide."))
        .expect("ext resolve")
        .expect("external clip");
    assert_eq!(from_ext.source, VoiceSourceKind::External);
    assert_eq!(from_ext.provider_id, "studio_tts_v1");

    // Unhandled speaker falls through cleanly to captions-only (Ok(None)).
    let captions_only = chain
        .resolve(&VoiceRequest::new("bystander", "idle.01", "..."))
        .expect("fallback resolve");
    assert!(captions_only.is_none());

    // Custom MusicSetProvider streams into Audio::play_stream in manual backend mode.
    let music_provider = StudioMusicSetProvider;
    let cue = MusicCue {
        mood: "boss".into(),
        source: "music/boss.studio".into(),
        looping: true,
        crossfade_s: Some(0.0),
        gain_db: 0.0,
        loop_start_frame: None,
        loop_end_frame: None,
        next_mood: None,
    };
    let mut stream = music_provider.open_cue(&cue).expect("open cue");
    stream.seek(128).expect("seek");
    assert_eq!(stream.total_frames(), Some(48_000));

    let audio = Audio::start(AudioConfig { backend: Backend::Manual, ..Default::default() })
        .expect("manual audio");
    let (_vid, handle) = audio
        .play_stream(stream, cue.stream_params(0.0))
        .expect("play custom stream");
    let mut mix = vec![0.0f32; 512 * 2];
    audio.pull(&mut mix).expect("pull frames");
    assert!(mix.iter().any(|&s| s.abs() > 1e-4), "streamed PCM must reach the mixer");
    assert!(handle.status().produced_frames > 0);
}

// ── 2. Custom specula_fabula::StoryLookup ────────────────────────────────────

#[derive(Default)]
struct ExternalWorldLookup {
    flags: BTreeSet<String>,
    vars: BTreeMap<String, i32>,
    visited: BTreeSet<String>,
    quests: BTreeMap<String, String>,
    items: BTreeMap<String, u64>,
    reps: BTreeMap<String, i32>,
    tiers: BTreeMap<String, String>,
    level: Option<i32>,
    stats: BTreeMap<String, i32>,
    perks: BTreeSet<String>,
}

impl StoryLookup for ExternalWorldLookup {
    fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }
    fn var(&self, name: &str) -> Option<i32> {
        self.vars.get(name).copied()
    }
    fn beat_visited(&self, beat: &str) -> bool {
        self.visited.contains(beat)
    }
    fn quest_state(&self, quest: &str) -> Option<&str> {
        self.quests.get(quest).map(String::as_str)
    }
    fn item_count(&self, item: &str) -> u64 {
        self.items.get(item).copied().unwrap_or(0)
    }
    fn reputation(&self, target: &str) -> Option<i32> {
        self.reps.get(target).copied()
    }
    fn reputation_tier(&self, target: &str) -> Option<&str> {
        self.tiers.get(target).map(String::as_str)
    }
    fn rpg_level(&self) -> Option<i32> {
        self.level
    }
    fn rpg_stat(&self, stat: &str) -> Option<i32> {
        self.stats.get(stat).copied()
    }
    fn has_perk(&self, perk: &str) -> bool {
        self.perks.contains(perk)
    }
}

#[test]
fn custom_story_lookup_evaluates_fabula_guards_deterministically() {
    let story_json = r#"{
        "format": "specula.story.v1",
        "id": "vault_gate",
        "title": { "key": "vault.title", "text": "The Vault Gate" },
        "start": "entry",
        "flags": ["oath_sworn"],
        "vars": { "trust": { "default": 0, "min": 0, "max": 10 } },
        "speakers": {
            "warden": { "name": { "key": "sp.warden", "text": "Warden" } }
        },
        "beats": {
            "entry": {
                "speaker": "warden",
                "lines": [{ "key": "vault.entry", "text": "Who approaches?" }],
                "choices": [
                    {
                        "id": "unlock",
                        "line": { "key": "vault.unlock", "text": "Present seal." },
                        "if": {
                            "all": [
                                { "flag": "oath_sworn" },
                                { "var": ["trust", "gte", 5] },
                                { "has_item": ["iron_seal", 1] },
                                { "rep_tier": ["watch", "allied"] },
                                { "level": ["gte", 3] },
                                { "stat": ["resolve", "gte", 12] },
                                { "perk": "runesmith" },
                                { "quest": ["seal_hunt", "done"] }
                            ]
                        },
                        "next": "victory"
                    },
                    {
                        "id": "retreat",
                        "line": { "key": "vault.retreat", "text": "Step back." },
                        "next": "walked_away"
                    }
                ]
            },
            "victory": {
                "speaker": "warden",
                "lines": [{ "key": "vault.win", "text": "Enter." }],
                "ending": true,
                "ending_kind": "victory"
            },
            "walked_away": {
                "speaker": "warden",
                "lines": [{ "key": "vault.leave", "text": "Return when ready." }],
                "ending": true,
                "ending_kind": "neutral"
            }
        }
    }"#;

    let story = Story::parse("assets/story/vault_gate.json", story_json).expect("parse story");
    let (mut state, _) = StoryState::start(&story).expect("start story");

    let mut lookup = ExternalWorldLookup::default();
    let choices_before = state.available_choices(&story, &lookup).expect("choices");
    assert_eq!(choices_before.len(), 1);
    assert_eq!(choices_before[0].id, "retreat");
    assert_eq!(
        state.choose(&story, "unlock", &lookup).unwrap_err().code,
        "guard_failed"
    );

    lookup.flags.insert("oath_sworn".into());
    lookup.vars.insert("trust".into(), 7);
    lookup.items.insert("iron_seal".into(), 1);
    lookup.reps.insert("watch".into(), 50);
    lookup.tiers.insert("watch".into(), "allied".into());
    lookup.level = Some(4);
    lookup.stats.insert("resolve".into(), 14);
    lookup.perks.insert("runesmith".into());
    lookup.quests.insert("seal_hunt".into(), "done".into());

    let choices_after = state.available_choices(&story, &lookup).expect("choices");
    assert_eq!(choices_after.len(), 2);
    let outcome = state.choose(&story, "unlock", &lookup).expect("unlock succeeds");
    assert!(outcome.ended);
    assert_eq!(outcome.ending_kind.as_deref(), Some("victory"));
}

// ── 3. Custom specula_pack::AssetSource ──────────────────────────────────────

struct RemoteVaultSource {
    xor_key: u8,
    entries: BTreeMap<String, Vec<u8>>,
}

impl RemoteVaultSource {
    fn new(xor_key: u8) -> Self {
        Self { xor_key, entries: BTreeMap::new() }
    }

    fn put_plain(&mut self, path: &str, bytes: &[u8]) {
        validate_asset_path(path).expect("canonical asset path");
        self.entries
            .insert(path.to_owned(), bytes.iter().map(|&b| b ^ self.xor_key).collect());
    }
}

impl AssetSource for RemoteVaultSource {
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, PackError> {
        validate_asset_path(path)?;
        let Some(enc) = self.entries.get(path) else {
            return Err(PackError::NotFound { path: path.to_owned() });
        };
        Ok(enc.iter().map(|&b| b ^ self.xor_key).collect())
    }

    fn exists(&self, path: &str) -> bool {
        validate_asset_path(path).is_ok() && self.entries.contains_key(path)
    }

    fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, PackError> {
        validate_prefix(prefix)?;
        Ok(self.entries.keys().filter(|k| k.starts_with(prefix)).cloned().collect())
    }

    fn origin_of(&self, path: &str) -> Option<PackOrigin> {
        self.exists(path).then(|| PackOrigin::Mod("remote_vault".into()))
    }
}

#[test]
fn custom_asset_source_enforces_path_confinement_and_pack_source_interop() {
    let mut vault = RemoteVaultSource::new(0xA5);
    vault.put_plain("assets/strings/en.json", br#"{"title":"Vault Edition"}"#);
    vault.put_plain("assets/recipes/pillar.json", br#"{"name":"obsidian_pillar"}"#);

    assert!(vault.read_bytes("../secret.txt").is_err());
    assert!(vault.read_bytes("/abs/path.json").is_err());
    assert!(vault.list_prefix("../").is_err());
    assert!(!vault.exists("../secret.txt"));

    assert_eq!(
        vault.read_text("assets/strings/en.json").expect("read_text"),
        r#"{"title":"Vault Edition"}"#
    );
    assert_eq!(
        vault.origin_of("assets/strings/en.json"),
        Some(PackOrigin::Mod("remote_vault".into()))
    );
    assert_eq!(
        vault.list_prefix("assets/").expect("list"),
        vec!["assets/recipes/pillar.json", "assets/strings/en.json"]
    );

    // Seamless interop with engine `pack_source` compat helpers.
    assert!(exists_compat(&vault, "strings/en.json"));
    assert_eq!(
        read_text_compat(&vault, "recipes/pillar.json").as_deref(),
        Some(r#"{"name":"obsidian_pillar"}"#)
    );
    assert_eq!(list_dir_compat(&vault, "recipes/"), vec!["recipes/pillar.json"]);
}

// ── 4. Custom specula_protocol::Authenticator (agent feature) ────────────────

#[cfg(feature = "agent")]
#[test]
fn custom_authenticator_integrates_with_live_mcp_server() {
    use specula_core::Json;
    use specula_protocol::{
        AuthError, Authenticator, Capabilities, RateLimits, Server, ServerConfig, SessionAuth,
        SessionInfo, ToolDef, ToolHandler, ToolOutput,
    };
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    struct EnterpriseIdpAuth {
        expected_secret: Vec<u8>,
        active: AtomicBool,
    }

    impl Authenticator for EnterpriseIdpAuth {
        fn authenticate(&self, authorization: Option<&str>) -> Result<SessionAuth, AuthError> {
            let hdr = authorization.ok_or_else(|| AuthError::unauthorized("missing credentials"))?;
            let token = hdr
                .strip_prefix("StudioBearer ")
                .ok_or_else(|| AuthError::unauthorized("unsupported credential scheme"))?;
            let (id, secret) = token
                .split_once('.')
                .ok_or_else(|| AuthError::unauthorized("malformed credential"))?;
            if id != "ext_oidc_01"
                || !specula_sys::random::constant_time_eq(secret.as_bytes(), &self.expected_secret)
            {
                return Err(AuthError::unauthorized("invalid credential"));
            }
            if !self.active.load(Ordering::SeqCst) {
                return Err(AuthError::unauthorized("credential revoked"));
            }
            Ok(SessionAuth {
                token_id: Some(id.to_owned()),
                granted_role: Some("reviewer".into()),
                bound_name: Some("oidc_reviewer".into()),
                remote: true,
                capabilities: Capabilities::none(),
                allowed_tools: Some(vec!["whoami".into()]),
                world_scopes: Vec::new(),
                max_sessions: Some(2),
                rate: RateLimits::default(),
            })
        }

        fn is_token_active(&self, token_id: &str) -> bool {
            token_id == "ext_oidc_01" && self.active.load(Ordering::SeqCst)
        }
    }

    struct WhoAmIHandler;
    impl ToolHandler for WhoAmIHandler {
        fn tools(&self) -> Vec<ToolDef> {
            vec![ToolDef {
                name: "whoami".into(),
                description: "Reports verified session identity".into(),
                input_schema: Json::obj([("type", Json::from("object"))]),
            }]
        }
        fn call(&self, session: &SessionInfo, _name: &str, _args: &Json) -> ToolOutput {
            ToolOutput::text(
                Json::obj([
                    ("token_id", Json::from(session.auth.token_id.as_deref().unwrap_or(""))),
                    ("role", Json::from(session.auth.granted_role.as_deref().unwrap_or(""))),
                    ("bound_name", Json::from(session.auth.bound_name.as_deref().unwrap_or(""))),
                ])
                .to_string(),
            )
        }
    }

    let secret = "super-secret-oidc-key-do-not-leak";
    let auth = Arc::new(EnterpriseIdpAuth {
        expected_secret: secret.as_bytes().to_vec(),
        active: AtomicBool::new(true),
    });
    let server = Server::start(
        ServerConfig {
            bind: "127.0.0.1:0".into(),
            authenticator: Some(auth.clone()),
            require_auth_before_route: true,
            ..Default::default()
        },
        Arc::new(WhoAmIHandler),
    )
    .expect("start server");
    let addr = server.local_addr();

    let send = |headers: &[(&str, &str)], body: &str| -> (u16, Option<String>, String) {
        let mut s = TcpStream::connect(addr).expect("connect");
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut head = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(body.as_bytes()).unwrap();
        s.flush().unwrap();
        let mut reader = BufReader::new(s);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        let status: u16 = first.split(' ').nth(1).unwrap().parse().unwrap();
        let mut sid = None;
        let mut len = 0usize;
        loop {
            let mut l = String::new();
            reader.read_line(&mut l).unwrap();
            let t = l.trim_end();
            if t.is_empty() {
                break;
            }
            if let Some((k, v)) = t.split_once(':') {
                if k.eq_ignore_ascii_case("mcp-session-id") {
                    sid = Some(v.trim().to_owned());
                } else if k.eq_ignore_ascii_case("content-length") {
                    len = v.trim().parse().unwrap();
                }
            }
        }
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).unwrap();
        (status, sid, String::from_utf8_lossy(&buf).into_owned())
    };

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"ext","version":"1"}}}"#;
    let (st_unauth, _, body_unauth) = send(&[], init);
    assert_eq!(st_unauth, 401);
    assert!(body_unauth.is_empty());

    let bad_hdr = format!("StudioBearer ext_oidc_01.{secret}_wrong");
    let (st_bad, _, body_bad) = send(&[("Authorization", &bad_hdr)], init);
    assert_eq!(st_bad, 401);
    assert!(!body_bad.contains(secret), "secret must never leak");

    let ok_hdr = format!("StudioBearer ext_oidc_01.{secret}");
    let (st_ok, sid, _) = send(&[("Authorization", &ok_hdr)], init);
    assert_eq!(st_ok, 200);
    let sid = sid.expect("session id");

    let call = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"whoami","arguments":{}}}"#;
    let (st_call, _, body_call) = send(&[("Authorization", &ok_hdr), ("Mcp-Session-Id", &sid)], call);
    assert_eq!(st_call, 200);
    let rpc = Json::parse(&body_call).unwrap();
    let text = rpc
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(Json::as_array)
        .and_then(|c| c.first())
        .and_then(|item| item.get("text"))
        .and_then(Json::as_str)
        .unwrap();
    let payload = Json::parse(text).unwrap();
    assert_eq!(payload.get("token_id").and_then(Json::as_str), Some("ext_oidc_01"));
    assert_eq!(payload.get("role").and_then(Json::as_str), Some("reviewer"));
    assert_eq!(payload.get("bound_name").and_then(Json::as_str), Some("oidc_reviewer"));

    // Mid-run revocation evicts active session immediately.
    auth.active.store(false, Ordering::SeqCst);
    let (st_rev, _, _) = send(&[("Authorization", &ok_hdr), ("Mcp-Session-Id", &sid)], call);
    assert_eq!(st_rev, 401);

    server.shutdown();
}

// ── 5 & 6. Custom specula_sdk::Module + custom SandboxHost behind Box<dyn SandboxHost> ──

#[derive(Default)]
struct StudioRuleModule;

impl Module for StudioRuleModule {
    fn describe(&self) -> ModuleInfo {
        ModuleInfo {
            name: "studio_rules",
            version: "0.1.0",
            description: "External consumer gameplay module",
            hooks: vec![HookDef { name: "score", doc: "Adds points", args: "" }],
            ..ModuleInfo::default()
        }
    }

    fn start(&self, cx: &mut Cx) -> Result<(), SdkError> {
        cx.set_state("score", 10i64)
    }

    fn tick(&self, cx: &mut Cx) -> Result<(), SdkError> {
        let cur = cx.state("score")?.as_i64().unwrap_or(0);
        let roll = i64::from(cx.random_u32("bonus")? % 5);
        cx.set_state("score", cur + roll)?;
        cx.emit("tick_scored", Value::Int(cur + roll))
    }

    fn hook(&self, cx: &mut Cx, name: &str, args: &Value) -> Result<Value, SdkError> {
        match name {
            "score" => {
                let delta = args.get("delta").and_then(Value::as_i64).unwrap_or(1);
                let next = cx.state("score")?.as_i64().unwrap_or(0) + delta;
                cx.set_state("score", next)?;
                Ok(Value::map().with("score", next))
            }
            _ => Err(SdkError::new("unknown_hook", name)),
        }
    }

    fn stop(&self, cx: &mut Cx, reason: StopReason) -> Result<(), SdkError> {
        let tag = if reason == StopReason::Reload { "reload" } else { "unload" };
        cx.set_state("last_stop", tag)
    }
}

#[derive(Default)]
struct MockHostHandler {
    kv: BTreeMap<String, Value>,
    events: Vec<(String, Value)>,
    rng_step: u32,
}

impl Handler for MockHostHandler {
    fn request(&mut self, req: &Value) -> Result<Value, Value> {
        match req.get("op").and_then(Value::as_str) {
            Some("state_get") => {
                let k = req.get("key").and_then(Value::as_str).unwrap_or("");
                Ok(self.kv.get(k).cloned().unwrap_or(Value::Null))
            }
            Some("state_set") => {
                let k = req.get("key").and_then(Value::as_str).unwrap_or("").to_owned();
                let v = req.get("value").cloned().unwrap_or(Value::Null);
                self.kv.insert(k, v);
                Ok(Value::Null)
            }
            Some("rng") => {
                self.rng_step = self.rng_step.wrapping_add(3);
                Ok(Value::Int(i64::from(self.rng_step)))
            }
            Some("emit") => {
                let name = req.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                let data = req.get("data").cloned().unwrap_or(Value::Null);
                self.events.push((name, data));
                Ok(Value::Null)
            }
            _ => Err(Value::map().with("code", "unknown_op").with("message", "unsupported op")),
        }
    }
}

/// Custom third-party `SandboxHost` backend proving new VM/platform sandboxes plug in cleanly.
struct MockExternalVmHost {
    quarantined: bool,
}

impl SandboxHost for MockExternalVmHost {
    fn backend(&self) -> SandboxBackend {
        SandboxBackend::Wasm
    }

    fn isolation_label(&self) -> &'static str {
        "external_custom_vm"
    }

    fn call(&mut self, entry_id: u32, input: &Value, handler: &mut dyn Handler) -> Result<CallOutcome, SandboxError> {
        if self.quarantined {
            return Err(SandboxError::new("quarantined", "external VM host is quarantined"));
        }
        if entry_id == entry::DESCRIBE {
            return Ok(CallOutcome {
                status: status::OK,
                reply: Value::map().with("name", "external_vm_mod").with("version", "1.0"),
                requests: 0,
                fp_changed: None,
                fp_before: None,
            });
        }
        if input.get("fault").and_then(Value::as_bool) == Some(true) {
            self.quarantined = true;
            return Err(SandboxError::new("crashed", "simulated guest VM fault"));
        }
        let ans = handler
            .request(&Value::map().with("op", "state_get").with("key", "score"))
            .unwrap_or(Value::Null);
        Ok(CallOutcome {
            status: status::OK,
            reply: Value::map().with("observed_score", ans),
            requests: 1,
            fp_changed: None,
            fp_before: None,
        })
    }

    fn is_quarantined(&self) -> bool {
        self.quarantined
    }
}

fn minimal_ok_wasm() -> Vec<u8> {
    // Minimal Specula-ABI .wasm module returning status::OK (0) from specula_wasm_call.
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    let push_sec = |out: &mut Vec<u8>, id: u8, payload: &[u8]| {
        out.push(id);
        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
    };
    let types = [
        4u8, // 4 types
        0x60, 0, 1, 0x7F, // 0: () -> i32 (abi_version)
        0x60, 1, 0x7F, 1, 0x7F, // 1: (i32) -> i32 (alloc)
        0x60, 2, 0x7F, 0x7F, 0, // 2: (i32, i32) -> () (dealloc)
        0x60, 3, 0x7F, 0x7F, 0x7F, 1, 0x7F, // 3: (i32, i32, i32) -> i32 (call)
    ];
    push_sec(&mut wasm, 1, &types);
    push_sec(&mut wasm, 3, &[4, 0, 1, 2, 3]);
    push_sec(&mut wasm, 5, &[1, 0x01, 1, 2]);
    let mut exports = vec![5u8];
    for (name, kind, idx) in [
        ("memory", 0x02u8, 0u8),
        ("specula_wasm_abi_version", 0x00, 0),
        ("specula_wasm_alloc", 0x00, 1),
        ("specula_wasm_dealloc", 0x00, 2),
        ("specula_wasm_call", 0x00, 3),
    ] {
        exports.push(name.len() as u8);
        exports.extend_from_slice(name.as_bytes());
        exports.push(kind);
        exports.push(idx);
    }
    push_sec(&mut wasm, 7, &exports);
    let b0 = [0x00u8, 0x41, 0x01, 0x0B]; // abi_version -> 1
    let b1 = [0x00u8, 0x41, 0x80, 0x08, 0x0B]; // alloc -> 1024
    let b2 = [0x00u8, 0x0B]; // dealloc
    let b3 = [0x00u8, 0x41, 0x00, 0x0B]; // call -> 0
    let mut code = vec![4u8];
    for b in [&b0[..], &b1[..], &b2[..], &b3[..]] {
        code.push(b.len() as u8);
        code.extend_from_slice(b);
    }
    push_sec(&mut wasm, 10, &code);
    wasm
}

#[test]
fn custom_sdk_module_and_custom_sandbox_host_interoperate_behind_box_dyn_sandbox_host() {
    let mut handler = MockHostHandler::default();

    let mut in_proc: Box<dyn SandboxHost> =
        Box::new(InProcessSandbox::new(ModuleCode::of::<StudioRuleModule>()));
    assert_eq!(in_proc.backend(), SandboxBackend::InProcess);
    assert_eq!(in_proc.isolation_label(), "in_process");

    let desc = in_proc.call(entry::DESCRIBE, &Value::Null, &mut handler).expect("describe");
    assert!(desc.ok());
    assert_eq!(desc.reply.get("name").and_then(Value::as_str), Some("studio_rules"));

    let started = in_proc.call(entry::START, &Value::Null, &mut handler).expect("start");
    assert!(started.ok());
    let ticked = in_proc.call(entry::TICK, &Value::Null, &mut handler).expect("tick");
    assert!(ticked.ok());
    assert_eq!(handler.events.len(), 1);
    assert_eq!(handler.events[0].0, "tick_scored");

    let hook_in = Value::map()
        .with("hook", "score")
        .with("args", Value::map().with("delta", 25i64));
    let hooked = in_proc.call(entry::HOOK, &hook_in, &mut handler).expect("hook");
    assert!(hooked.ok());
    assert_eq!(hooked.reply.get("score"), Some(&Value::Int(38)));

    let stopped = in_proc
        .call(entry::STOP, &Value::map().with("reason", "reload"), &mut handler)
        .expect("stop");
    assert!(stopped.ok());
    assert_eq!(handler.kv.get("last_stop").and_then(Value::as_str), Some("reload"));

    // Plug custom SandboxHost backend alongside InProcessSandbox and WasmSandboxHost behind Box<dyn SandboxHost>.
    let wasm_host = WasmSandboxHost::from_bytes(&minimal_ok_wasm(), SandboxLimits::default())
        .expect("wasm host");
    let custom_vm = MockExternalVmHost { quarantined: false };
    let mut hosts: Vec<Box<dyn SandboxHost>> = vec![in_proc, Box::new(wasm_host), Box::new(custom_vm)];

    let labels: Vec<&str> = hosts.iter().map(|h| h.isolation_label()).collect();
    assert_eq!(labels, vec!["in_process", "wasm32", "external_custom_vm"]);

    let vm_out = hosts[2]
        .call(entry::HOOK, &Value::Null, &mut handler)
        .expect("custom vm hook");
    assert!(vm_out.ok());
    assert_eq!(vm_out.reply.get("observed_score"), Some(&Value::Int(38)));

    // Fault inside custom backend quarantines only that backend.
    let fault = hosts[2]
        .call(entry::TICK, &Value::map().with("fault", true), &mut handler)
        .unwrap_err();
    assert_eq!(fault.code, "crashed");
    assert!(hosts[2].is_quarantined());
    assert_eq!(
        hosts[2].call(entry::TICK, &Value::Null, &mut handler).unwrap_err().code,
        "quarantined"
    );
    assert!(!hosts[0].is_quarantined() && !hosts[1].is_quarantined());
}
