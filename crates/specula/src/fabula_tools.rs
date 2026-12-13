//! Narrative, speech-honesty and music-set MCP tools (`story_check`, `voice_status`,
//! `music_set_check`, `music_set_play`; docs/design/GAME_SYSTEMS.md).
//!
//! **Threads (AGENTS.md Rule 15).** Every tool here runs on the caller's protocol thread. Project
//! files are snapshotted through [`ProjectCall::OfKind`] (`Arc<str>` clones only; zero disk work
//! on the engine thread), and binary voice/music blobs are read through `tools.content`
//! ([`crate::blobs::ContentStore`]) on the caller thread.
//!
//! **Speech honesty (owner, 2026-11-16).** `voice_status` computes coverage strictly from real
//! project stories, dialogue files, voice-pack manifests and verified audio files in the store; it
//! accepts no self-reported speech mode or voice coverage overrides.

use crate::audio_service::{resolve_music_set, AudioService, ProjectAudioSnapshot};
use crate::authority::{self, Authority, Site};
use crate::project::FileKind;
use crate::project_tools::{ProjectCall, DEFERRED_WAIT};
use crate::tools::{argument_error, bool_arg, check_keys, string_arg, Command, Tools};
use specula_audio::music_set::{audit_music_set, MusicSet, MAX_CROSSFADE_S, SILENCE_LUFS};
use specula_audio::providers::{AudioAssets, DefaultMusicSetProvider};
use specula_audio::starter_music::{starter_set, STARTER_SET_IDS};
use specula_core::Json;
use specula_fabula::{
    evaluate_project_speech, validate_project, ExternalRefs, Problem, ProjectInput, ProjectReport, ProjectVoiceInput, Severity, SpeechReport, Story, VoicePack, MAX_STORY_FILES, MAX_VOICE_PACKS,
};
use specula_protocol::{SessionInfo, ToolDef, ToolOutput};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

/// Maximum project audio files inspected per tool call.
const MAX_AUDIO_FILES: usize = 4_096;
/// Maximum project music sets audited in one `music_set_check` call.
const MAX_MUSIC_SETS: usize = 16;
/// Maximum seconds decoded/rendered per cue by `music_set_check`.
const MIN_CHECK_SECONDS: f64 = 1.0;
const DEFAULT_CHECK_SECONDS: f64 = 12.0;
const MAX_CHECK_SECONDS: f64 = 30.0;
/// Concurrent `music_set_check` audits allowed at once (bounds CPU/RAM under parallel calls).
const MAX_AUDITS: usize = 2;
/// Seconds of each voice-pack audio file inspected to verify decodability and non-silence.
const VOICE_VERIFY_SECONDS: f64 = 5.0;
/// Valid sample rate bounds for voice-pack audio files (matches `specula-audio` `MIN_RATE..=MAX_RATE`).
const MIN_VOICE_RATE: u32 = 8_000;
const MAX_VOICE_RATE: u32 = 192_000;
/// Hard cap on decoded frames per voice-pack file during `voice_status` honesty checks.
const MAX_VOICE_VERIFY_FRAMES: usize = 240_000;
/// Maximum channel count accepted in a voice-pack audio file.
const MAX_VOICE_CHANNELS: usize = 32;
/// Maximum bytes of an individual JSON catalog scanned for external refs / dialogue lines.
const MAX_EXTRA_JSON_FILES: usize = 256;

static AUDITS: AtomicUsize = AtomicUsize::new(0);

struct AuditSlot;

impl Drop for AuditSlot {
    fn drop(&mut self) {
        AUDITS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn tool_err(code: &str, message: impl Into<String>) -> ToolOutput {
    ToolOutput::error(Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))]).to_string())
}

fn files_of(tools: &Tools, session: &SessionInfo, kind: FileKind, max: usize) -> Result<Vec<(String, u64, Arc<str>)>, ToolOutput> {
    let (tx, rx) = mpsc::channel();
    let out = tools.send(session, Command::Project(ProjectCall::OfKind { kind, max, reply: tx }));
    if out.is_error {
        return Err(out);
    }
    rx.recv_timeout(DEFERRED_WAIT).map_err(|_| tool_err("no_answer", "the engine did not return the project file snapshot; nothing was changed"))
}

/// Dispatches `story_check`, `voice_status`, `music_set_check`, and `music_set_play` on the caller
/// thread.
pub fn call(tools: &Tools, session: &SessionInfo, name: &str, args: &Json) -> ToolOutput {
    let r = match name {
        "story_check" => story_check_tool(tools, session, args),
        "voice_status" => voice_status_tool(tools, session, args),
        "music_set_check" => music_set_check_tool(tools, session, args),
        "music_set_play" => music_set_play_tool(tools, session, args),
        other => Err(format!("unknown narrative/music tool '{other}'")),
    };
    r.unwrap_or_else(|m| ToolOutput::error(argument_error(&m).to_string()))
}

// ---- story_check ----

fn story_check_tool(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "story_check", &[&["story", "strict", crate::response::KEY]])?;
    let filter_story = string_arg(args, "story")?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some(f) = &filter_story {
        if f.chars().count() > 128 {
            return Err("'story' is at most 128 characters".into());
        }
    }
    let strict = bool_arg(args, "strict")?.unwrap_or(true);

    let stories = match files_of(tools, session, FileKind::Story, MAX_STORY_FILES + 1) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let reps = match files_of(tools, session, FileKind::Reputation, 4) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let rpgs = match files_of(tools, session, FileKind::Rpg, 4) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let voice_packs = match files_of(tools, session, FileKind::VoicePack, MAX_VOICE_PACKS + 1) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let oggs = match files_of(tools, session, FileKind::Ogg, MAX_AUDIO_FILES) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let wavs = match files_of(tools, session, FileKind::Wav, MAX_AUDIO_FILES) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let timelines = if strict {
        match files_of(tools, session, FileKind::Timeline, MAX_EXTRA_JSON_FILES) {
            Ok(v) => v,
            Err(out) => return Ok(out),
        }
    } else {
        Vec::new()
    };
    let extra_jsons = if strict {
        match files_of(tools, session, FileKind::Json, MAX_EXTRA_JSON_FILES) {
            Ok(v) => v,
            Err(out) => return Ok(out),
        }
    } else {
        Vec::new()
    };

    let selected_stories: Vec<(String, Arc<str>)> = stories
        .into_iter()
        .filter(|(path, _, _)| match &filter_story {
            None => true,
            Some(want) => story_matches(path, want),
        })
        .map(|(p, _, t)| (p, t))
        .collect();
    if let Some(want) = &filter_story {
        if selected_stories.is_empty() {
            return Ok(tool_err("not_found", format!("no project story file matches '{want}' (expected under assets/story/*.json)")));
        }
    }

    let rep_opt = reps.into_iter().find(|(p, _, _)| p == "assets/reputation.json").map(|(p, _, t)| (p, t));
    let rpg_opt = rpgs.into_iter().find(|(p, _, _)| p == "assets/rpg.json").map(|(p, _, t)| (p, t));
    let vp_list: Vec<(String, Arc<str>)> = voice_packs.into_iter().map(|(p, _, t)| (p, t)).collect();
    let audio_entries: Vec<(String, FileKind, Arc<str>)> = oggs
        .into_iter()
        .map(|(p, _, t)| (p, FileKind::Ogg, t))
        .chain(wavs.into_iter().map(|(p, _, t)| (p, FileKind::Wav, t)))
        .collect();
    let timeline_paths: Vec<String> = timelines.into_iter().map(|(p, _, _)| p).collect();
    let json_files: Vec<(String, Arc<str>)> = extra_jsons.into_iter().map(|(p, _, t)| (p, t)).collect();

    let report = check_story_snapshot(
        &selected_stories,
        rep_opt.as_ref().map(|(p, t)| (p.as_str(), t.as_ref())),
        rpg_opt.as_ref().map(|(p, t)| (p.as_str(), t.as_ref())),
        &vp_list,
        &audio_entries,
        tools.content.as_deref(),
        strict,
        &timeline_paths,
        &json_files,
    );
    Ok(ToolOutput::text(story_report_json(&report).to_string()))
}

fn story_matches(path: &str, want: &str) -> bool {
    if path == want {
        return true;
    }
    let stem = path.strip_prefix("assets/story/").and_then(|s| s.strip_suffix(".json")).unwrap_or(path);
    stem == want || format!("assets/story/{want}.json") == path || format!("story/{want}.json") == path.strip_prefix("assets/").unwrap_or(path)
}

#[allow(clippy::too_many_arguments)]
fn check_story_snapshot(
    stories: &[(String, Arc<str>)],
    reputation: Option<(&str, &str)>,
    rpg: Option<(&str, &str)>,
    voice_packs: &[(String, Arc<str>)],
    audio_entries: &[(String, FileKind, Arc<str>)],
    content: Option<&crate::blobs::ContentStore>,
    strict: bool,
    timeline_paths: &[String],
    extra_jsons: &[(String, Arc<str>)],
) -> ProjectReport {
    let story_refs: Vec<(&str, &str)> = stories.iter().map(|(p, t)| (p.as_str(), t.as_ref())).collect();
    let present_by_pack = collect_present_voice_files(audio_entries, content, false).0;
    let vp_inputs: Vec<ProjectVoiceInput<'_>> = voice_packs
        .iter()
        .map(|(file, text)| {
            let pack_dir = file.strip_prefix("assets/voices/").and_then(|r| r.strip_suffix("/pack.json"));
            let present_files = pack_dir.and_then(|d| present_by_pack.get(d));
            ProjectVoiceInput { file: file.as_str(), text: text.as_ref(), present_files }
        })
        .collect();
    let external_refs: ExternalRefs = if strict { collect_external_refs(timeline_paths, extra_jsons) } else { Default::default() };
    validate_project(&ProjectInput { stories: &story_refs, reputation, rpg, voice_packs: &vp_inputs, external_refs })
}

fn story_report_json(report: &ProjectReport) -> Json {
    let mut j = report.to_json();
    let count_code = |code: &str| report.problems.iter().filter(|p| p.code == code).count();
    j.set("logic_locked_endings", Json::from(count_code("guard_unreachable_ending")));
    j.set("logic_locked_beats", Json::from(count_code("guard_unreachable_beat")));
    j.set("logic_locked_choices", Json::from(count_code("guard_unreachable_choice")));
    j.set("error_count", Json::from(report.error_count()));
    j.set("warning_count", Json::from(report.warning_count()));
    j
}

fn collect_external_refs(timeline_paths: &[String], extra_jsons: &[(String, Arc<str>)]) -> ExternalRefs {
    let mut refs: ExternalRefs = Default::default();
    if !timeline_paths.is_empty() {
        let mut set = BTreeSet::new();
        for p in timeline_paths {
            if let Some(stem) = p.strip_prefix("assets/timelines/").and_then(|s| s.strip_suffix(".json")) {
                set.insert(stem.to_owned());
            }
        }
        if !set.is_empty() {
            refs.timelines = Some(set);
        }
    }
    let mut quests = BTreeSet::new();
    let mut dialogues = BTreeSet::new();
    let mut items = BTreeSet::new();
    let mut abilities = BTreeSet::new();
    for (path, text) in extra_jsons {
        let rel = path.strip_prefix("assets/").unwrap_or(path);
        let file_name = rel.rsplit('/').next().unwrap_or(rel);
        let folder = rel.split_once('/').map_or("", |(f, _)| f);
        let target = match (folder, file_name) {
            ("quests" | "quest", _) | (_, "quests.json") => &mut quests,
            ("dialogue" | "dialogues", _) | (_, "dialogue.json") => &mut dialogues,
            ("items" | "item", _) | (_, "items.json") => &mut items,
            ("abilities" | "ability", _) | (_, "abilities.json") => &mut abilities,
            _ => continue,
        };
        if let Some(stem) = file_name.strip_suffix(".json") {
            target.insert(stem.to_owned());
        }
        if let Ok(doc) = Json::parse(text) {
            if let Some(id) = doc.get("id").and_then(Json::as_str) {
                target.insert(id.to_owned());
            }
            for list_key in ["quests", "dialogues", "graphs", "items", "abilities", "entries"] {
                if let Some(arr) = doc.get(list_key).and_then(Json::as_array) {
                    for entry in arr.iter().take(256) {
                        if let Some(id) = entry.get("id").and_then(Json::as_str) {
                            target.insert(id.to_owned());
                        }
                    }
                } else if let Some(obj) = doc.get(list_key).and_then(Json::as_object) {
                    for (k, _) in obj.iter().take(256) {
                        target.insert(k.clone());
                    }
                }
            }
        }
    }
    if !quests.is_empty() {
        refs.quests = Some(quests);
    }
    if !dialogues.is_empty() {
        refs.dialogues = Some(dialogues);
    }
    if !items.is_empty() {
        refs.items = Some(items);
    }
    if !abilities.is_empty() {
        refs.abilities = Some(abilities);
    }
    refs
}

// ---- voice_status ----

fn voice_status_tool(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "voice_status", &[&["locale", "story", crate::response::KEY]])?;
    let locale = string_arg(args, "locale")?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "en".to_owned());
    if locale.len() > 35 || !locale.split('-').all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric())) {
        return Err("'locale' must be a valid BCP 47 tag such as \"en\" or \"pt-BR\"".into());
    }
    let filter_story = string_arg(args, "story")?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some(f) = &filter_story {
        if f.chars().count() > 128 {
            return Err("'story' is at most 128 characters".into());
        }
    }

    let stories = match files_of(tools, session, FileKind::Story, MAX_STORY_FILES + 1) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let voice_packs = match files_of(tools, session, FileKind::VoicePack, MAX_VOICE_PACKS + 1) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let oggs = match files_of(tools, session, FileKind::Ogg, MAX_AUDIO_FILES) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let wavs = match files_of(tools, session, FileKind::Wav, MAX_AUDIO_FILES) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };
    let extra_jsons = match files_of(tools, session, FileKind::Json, MAX_EXTRA_JSON_FILES) {
        Ok(v) => v,
        Err(out) => return Ok(out),
    };

    let selected_stories: Vec<(String, Arc<str>)> = stories
        .into_iter()
        .filter(|(path, _, _)| match &filter_story {
            None => true,
            Some(want) => story_matches(path, want),
        })
        .map(|(p, _, t)| (p, t))
        .collect();
    if let Some(want) = &filter_story {
        if selected_stories.is_empty() {
            return Ok(tool_err("not_found", format!("no project story file matches '{want}' (expected under assets/story/*.json)")));
        }
    }

    let vp_list: Vec<(String, Arc<str>)> = voice_packs.into_iter().map(|(p, _, t)| (p, t)).collect();
    let audio_entries: Vec<(String, FileKind, Arc<str>)> = oggs
        .into_iter()
        .map(|(p, _, t)| (p, FileKind::Ogg, t))
        .chain(wavs.into_iter().map(|(p, _, t)| (p, FileKind::Wav, t)))
        .collect();
    let json_files: Vec<(String, Arc<str>)> = extra_jsons.into_iter().map(|(p, _, t)| (p, t)).collect();

    let report = evaluate_voice_snapshot(&locale, &selected_stories, &vp_list, &audio_entries, tools.content.as_deref(), &json_files);
    Ok(ToolOutput::text(voice_report_json(&report).to_string()))
}

fn evaluate_voice_snapshot(
    locale: &str,
    stories: &[(String, Arc<str>)],
    voice_packs: &[(String, Arc<str>)],
    audio_entries: &[(String, FileKind, Arc<str>)],
    content: Option<&crate::blobs::ContentStore>,
    extra_jsons: &[(String, Arc<str>)],
) -> SpeechReport {
    let mut parsed_stories: Vec<Story> = Vec::new();
    let mut extra_problems: Vec<Problem> = Vec::new();
    for (file, text) in stories.iter().take(MAX_STORY_FILES) {
        match Story::parse(file, text) {
            Ok(s) => {
                for (sp_id, sp) in &s.speakers {
                    if let Some(voice) = &sp.voice {
                        if crate::audio_service::resolve_babble_profile(voice).is_none() {
                            extra_problems.push(
                                Problem::warning(
                                    file,
                                    "unknown_voice_preset",
                                    &format!("speakers.{sp_id}.voice"),
                                    format!(
                                        "speaker \"{sp_id}\" names unknown babble voice preset \"{voice}\"; runtime babble will stay silent unless a custom VoiceProvider handles it (built-in presets: {}; timbres: {})",
                                        specula_fabula::voice::BUILTIN_VOICE_PRESETS.join(", "),
                                        specula_fabula::voice::BUILTIN_VOICE_TIMBRES.join(", "),
                                    ),
                                )
                                .with_hint("Use a built-in babble preset or timbre shorthand, or omit \"voice\" for captions-only."),
                            );
                        }
                    }
                }
                parsed_stories.push(s);
            }
            Err(ps) => extra_problems.extend(ps),
        }
    }

    let (present_by_pack, audio_problems) = collect_present_voice_files(audio_entries, content, true);
    extra_problems.extend(audio_problems);

    let mut parsed_packs: Vec<(VoicePack, BTreeSet<String>)> = Vec::new();
    for (file, text) in voice_packs.iter().take(MAX_VOICE_PACKS) {
        match VoicePack::parse(file, text) {
            Err(ps) => extra_problems.extend(ps),
            Ok(pack) => {
                let dir = file.strip_prefix("assets/voices/").and_then(|r| r.strip_suffix("/pack.json"));
                let present = dir.and_then(|d| present_by_pack.get(d)).cloned().unwrap_or_default();
                extra_problems.extend(pack.validate(file, Some(&present)));
                // Never trust a pack whose id mismatches its folder.
                if dir.is_some_and(|d| !d.contains('/') && d != pack.id) {
                    continue;
                }
                parsed_packs.push((pack, present));
            }
        }
    }

    let dialogue_lines = collect_dialogue_lines(extra_jsons, &mut extra_problems);
    let story_refs: Vec<&Story> = parsed_stories.iter().collect();
    let pack_refs: Vec<(&VoicePack, &BTreeSet<String>)> = parsed_packs.iter().map(|(p, set)| (p, set)).collect();
    let mut report = evaluate_project_speech(locale, &story_refs, &dialogue_lines, None, &pack_refs);
    report.problems.extend(extra_problems);
    report.problems.sort_by_key(|p| p.severity);
    let mut seen_problems = BTreeSet::new();
    report.problems.retain(|p| seen_problems.insert((p.file.clone(), p.code.clone(), p.at.clone())));
    report.problems.truncate(specula_fabula::voice::MAX_REPORT_PROBLEMS);
    report
}

fn voice_report_json(report: &SpeechReport) -> Json {
    let mut j = report.to_json();
    j.set("captions_only_count", Json::from(report.captions_only_count()));
    j.set("missing_lines", Json::arr(report.unvoiced_lines.iter().map(|s| Json::from(s.as_str()))));
    j.set("error_count", Json::from(report.problems.iter().filter(|p| p.severity == Severity::Error).count()));
    j.set("warning_count", Json::from(report.problems.iter().filter(|p| p.severity == Severity::Warning).count()));
    j
}

/// Maps each `assets/voices/<pack>/...` binary entry to verified relative files inside `<pack>`.
/// When `verify_audio` is `true` and a `ContentStore` is available, decodes up to
/// [`VOICE_VERIFY_SECONDS`] of each file and rejects empty, corrupt, or silent (`<= -70 LUFS`)
/// recordings so missing or fake audio files can never report as voiced.
fn collect_present_voice_files(
    audio_entries: &[(String, FileKind, Arc<str>)],
    content: Option<&crate::blobs::ContentStore>,
    verify_audio: bool,
) -> (BTreeMap<String, BTreeSet<String>>, Vec<Problem>) {
    let mut by_pack: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut problems: Vec<Problem> = Vec::new();
    for (path, kind, text) in audio_entries {
        let Some(rest) = path.strip_prefix("assets/voices/") else { continue };
        let Some((pack_id, rel)) = rest.split_once('/') else { continue };
        let Some((blob_id, size)) = crate::blobs::parse_pointer(text) else {
            problems.push(Problem::warning(path, "invalid_voice_pointer", "", "voice audio entry does not name a valid binary content blob"));
            continue;
        };
        if size == 0 {
            problems.push(Problem::warning(path, "empty_voice_file", "", "voice audio file is 0 bytes and cannot count as voiced"));
            continue;
        }
        if let Some(store) = content {
            if !store.has(blob_id) {
                problems.push(Problem::warning(path, "missing_voice_blob", "", "voice audio blob is missing from the content store"));
                continue;
            }
            if verify_audio {
                match store.get(blob_id) {
                    Err(e) => {
                        problems.push(Problem::warning(path, "unreadable_voice_file", "", format!("voice audio file could not be read: {}", e.message)));
                        continue;
                    }
                    Ok(bytes) => {
                        if let Err((code, msg)) = verify_voice_bytes(*kind, &bytes) {
                            problems.push(Problem::warning(path, code, "", msg));
                            continue;
                        }
                    }
                }
            }
        }
        by_pack.entry(pack_id.to_owned()).or_default().insert(rel.to_owned());
    }
    (by_pack, problems)
}

fn verify_voice_bytes(kind: FileKind, bytes: &[u8]) -> Result<(), (&'static str, String)> {
    if bytes.is_empty() {
        return Err(("empty_voice_file", "voice audio file is empty".to_owned()));
    }
    let (rate, channels, samples) = match kind {
        FileKind::Wav => {
            let header = specula_audio::wav::decode_frames(bytes, 0).map_err(|e| ("corrupt_voice_file", format!("invalid WAV voice file: {e}")))?;
            if !(MIN_VOICE_RATE..=MAX_VOICE_RATE).contains(&header.rate) {
                return Err(("corrupt_voice_file", format!("WAV sample rate {} Hz is outside {MIN_VOICE_RATE}..={MAX_VOICE_RATE} Hz", header.rate)));
            }
            let hch = header.channels as usize;
            if hch == 0 || hch > MAX_VOICE_CHANNELS {
                return Err(("corrupt_voice_file", format!("WAV channel count {hch} is outside 1..={MAX_VOICE_CHANNELS}")));
            }
            let max_frames = ((VOICE_VERIFY_SECONDS * f64::from(header.rate)) as usize).clamp(1, MAX_VOICE_VERIFY_FRAMES);
            let decoded = specula_audio::wav::decode_frames(bytes, max_frames).map_err(|e| ("corrupt_voice_file", format!("invalid WAV voice file: {e}")))?;
            let ch = decoded.channels.max(1) as usize;
            let (out_ch, samples) = if ch > 2 {
                let mut folded = Vec::new();
                specula_audio::vorbis::downmix_stereo(&decoded.samples, ch, &mut folded);
                (2, folded)
            } else {
                (ch, decoded.samples)
            };
            (decoded.rate, out_ch, samples)
        }
        FileKind::Ogg => {
            let mut dec = specula_audio::vorbis::Decoder::new(bytes.to_vec()).map_err(|e| ("corrupt_voice_file", format!("invalid Ogg Vorbis voice file: {e}")))?;
            let info = dec.info().clone();
            if !(MIN_VOICE_RATE..=MAX_VOICE_RATE).contains(&info.rate) {
                return Err(("corrupt_voice_file", format!("Ogg Vorbis sample rate {} Hz is outside {MIN_VOICE_RATE}..={MAX_VOICE_RATE} Hz", info.rate)));
            }
            let ch = dec.channels();
            if ch == 0 || ch > MAX_VOICE_CHANNELS {
                return Err(("corrupt_voice_file", format!("Ogg Vorbis channel count {ch} is outside 1..={MAX_VOICE_CHANNELS}")));
            }
            let out_ch = ch.clamp(1, 2);
            let max_frames = ((VOICE_VERIFY_SECONDS * f64::from(info.rate)) as usize).clamp(1, MAX_VOICE_VERIFY_FRAMES);
            let mut out = Vec::new();
            let mut buf = vec![0.0f32; 2048 * ch];
            let mut folded = Vec::new();
            while out.len() / out_ch < max_frames {
                let n = dec.read(&mut buf).map_err(|e| ("corrupt_voice_file", format!("corrupt Ogg Vorbis packet: {e}")))?;
                if n == 0 {
                    break;
                }
                let take = n.min(max_frames - out.len() / out_ch);
                if ch > 2 {
                    specula_audio::vorbis::downmix_stereo(&buf[..take * ch], ch, &mut folded);
                    out.extend_from_slice(&folded);
                } else {
                    out.extend_from_slice(&buf[..take * out_ch]);
                }
            }
            (info.rate, out_ch, out)
        }
        _ => return Err(("unsupported_voice_file", "voice file must be .ogg or .wav".to_owned())),
    };
    if samples.is_empty() || channels == 0 || rate == 0 {
        return Err(("empty_voice_file", "voice audio file contains 0 decoded frames".to_owned()));
    }
    let peak = samples.iter().copied().filter(|s| s.is_finite()).map(f32::abs).fold(0.0f32, f32::max);
    if peak < 1e-4 {
        return Err(("silent_voice_file", "voice audio file is silent (peak < -80 dBFS) and cannot count as voiced".to_owned()));
    }
    let m = specula_audio::analysis::analyze(&samples, channels, rate);
    if !m.lufs.is_finite() || m.lufs <= SILENCE_LUFS {
        let detail = if m.lufs.is_finite() { format!("{:.1} LUFS", m.lufs) } else { "below -70 LUFS (silent)".to_owned() };
        return Err(("silent_voice_file", format!("voice audio file measures {detail} (<= {SILENCE_LUFS:.0} LUFS silence floor)")));
    }
    Ok(())
}

/// Extracts optional spoken dialogue lines (`(line_key, has_babble)`) from project dialogue JSON
/// files (`assets/dialogue/*.json`, `assets/dialogues/*.json`, `dialogue.json`, or
/// `specula.colloquium.v1` documents with `"graphs"`), if present.
fn collect_dialogue_lines(extra_jsons: &[(String, Arc<str>)], problems: &mut Vec<Problem>) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for (path, text) in extra_jsons {
        let rel = path.strip_prefix("assets/").unwrap_or(path);
        let file_name = rel.rsplit('/').next().unwrap_or(rel);
        let path_matches = rel.starts_with("dialogue/") || rel.starts_with("dialogues/") || file_name == "dialogue.json";
        let Ok(doc) = Json::parse(text) else { continue };
        let is_colloquium = doc.get("format").and_then(Json::as_str) == Some("specula.colloquium.v1");
        if !path_matches && !is_colloquium {
            continue;
        }
        let mut speaker_has_voice = BTreeSet::new();
        if let Some(speakers) = doc.get("speakers").and_then(Json::as_object) {
            for (id, entry) in speakers {
                if let Some(v) = entry.get("voice").and_then(Json::as_str).filter(|v| !v.is_empty()) {
                    if crate::audio_service::resolve_babble_profile(v).is_some() {
                        speaker_has_voice.insert(id.clone());
                    } else {
                        problems.push(Problem::warning(
                            path,
                            "unknown_voice_preset",
                            &format!("speakers.{id}.voice"),
                            format!(
                                "dialogue speaker \"{id}\" names unknown babble voice preset \"{v}\" (built-in presets: {}; timbres: {})",
                                specula_fabula::voice::BUILTIN_VOICE_PRESETS.join(", "),
                                specula_fabula::voice::BUILTIN_VOICE_TIMBRES.join(", "),
                            ),
                        ));
                    }
                }
            }
        }
        if let Some(graphs) = doc.get("graphs").and_then(Json::as_object) {
            for (_, graph) in graphs.iter().take(64) {
                collect_container_nodes(path, graph, &speaker_has_voice, &mut out, problems);
            }
        }
        collect_container_nodes(path, &doc, &speaker_has_voice, &mut out, problems);
    }
    out
}

fn collect_container_nodes(
    file: &str,
    container: &Json,
    speaker_has_voice: &BTreeSet<String>,
    out: &mut Vec<(String, bool)>,
    problems: &mut Vec<Problem>,
) {
    for key in ["nodes", "lines", "beats"] {
        if let Some(obj) = container.get(key).and_then(Json::as_object) {
            for (_, node) in obj.iter().take(256) {
                collect_node_lines(file, node, speaker_has_voice, out, problems);
            }
        } else if let Some(arr) = container.get(key).and_then(Json::as_array) {
            for node in arr.iter().take(256) {
                collect_node_lines(file, node, speaker_has_voice, out, problems);
            }
        }
    }
}

fn voice_resolves(file: &str, at: &str, voice: Option<&str>, problems: &mut Vec<Problem>) -> bool {
    let Some(v) = voice.filter(|s| !s.is_empty()) else {
        return false;
    };
    if crate::audio_service::resolve_babble_profile(v).is_some() {
        true
    } else {
        problems.push(Problem::warning(
            file,
            "unknown_voice_preset",
            at,
            format!(
                "unknown babble voice preset \"{v}\" (built-in presets: {}; timbres: {})",
                specula_fabula::voice::BUILTIN_VOICE_PRESETS.join(", "),
                specula_fabula::voice::BUILTIN_VOICE_TIMBRES.join(", "),
            ),
        ));
        false
    }
}

fn collect_node_lines(
    file: &str,
    node: &Json,
    speaker_has_voice: &BTreeSet<String>,
    out: &mut Vec<(String, bool)>,
    problems: &mut Vec<Problem>,
) {
    let sp = node.get("speaker").and_then(Json::as_str);
    // Prefer `line_id` (specula.colloquium.v1), then `line.key`, then top-level `key`.
    let primary_key = node
        .get("line_id")
        .and_then(Json::as_str)
        .filter(|k| specula_fabula::report::valid_key(k))
        .or_else(|| {
            node.get("line")
                .and_then(Json::as_object)
                .and_then(|o| o.iter().find(|(k, _)| k == "key"))
                .and_then(|(_, v)| v.as_str())
                .filter(|k| specula_fabula::report::valid_key(k))
        })
        .or_else(|| node.get("key").and_then(Json::as_str).filter(|k| specula_fabula::report::valid_key(k)));
    if let Some(k) = primary_key {
        let node_voice = voice_resolves(file, &format!("lines.{k}.voice"), node.get("voice").and_then(Json::as_str), problems)
            || sp.is_some_and(|id| speaker_has_voice.contains(id));
        out.push((k.to_owned(), node_voice));
    }
    if let Some(lines) = node.get("lines").and_then(Json::as_array) {
        for item in lines.iter().take(64) {
            let k = item
                .get("line_id")
                .and_then(Json::as_str)
                .filter(|k| specula_fabula::report::valid_key(k))
                .or_else(|| item.get("key").and_then(Json::as_str).filter(|k| specula_fabula::report::valid_key(k)));
            if let Some(k) = k {
                let line_sp = item.get("speaker").and_then(Json::as_str).or(sp);
                let has_b = voice_resolves(file, &format!("lines.{k}.voice"), item.get("voice").and_then(Json::as_str), problems)
                    || line_sp.is_some_and(|id| speaker_has_voice.contains(id));
                out.push((k.to_owned(), has_b));
            }
        }
    }
}

// ---- music_set_check ----

fn music_set_check_tool(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "music_set_check", &[&["set", "max_seconds", "include_starters", crate::response::KEY]])?;
    let set_name = string_arg(args, "set")?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some(name) = &set_name {
        if name.len() > 64 {
            return Err("'set' is at most 64 characters".into());
        }
    }
    let max_seconds = match args.get("max_seconds") {
        None | Some(Json::Null) => DEFAULT_CHECK_SECONDS,
        Some(v) => v
            .as_f64()
            .filter(|s| s.is_finite() && (MIN_CHECK_SECONDS..=MAX_CHECK_SECONDS).contains(s))
            .ok_or_else(|| format!("'max_seconds' must be {MIN_CHECK_SECONDS}..={MAX_CHECK_SECONDS}"))?,
    };
    let include_starters = bool_arg(args, "include_starters")?.unwrap_or(false);

    if AUDITS.fetch_add(1, Ordering::AcqRel) >= MAX_AUDITS {
        AUDITS.fetch_sub(1, Ordering::AcqRel);
        return Ok(ToolOutput::error(
            Json::obj([
                ("error", Json::from("busy")),
                ("message", Json::from(format!("{MAX_AUDITS} music set audits are already running; try again shortly"))),
                ("retry", Json::Bool(true)),
            ])
            .to_string(),
        ));
    }
    let _slot = AuditSlot;

    let snapshot = match load_audio_snapshot(tools, session) {
        Ok(s) => s,
        Err(out) => return Ok(out),
    };
    Ok(run_music_set_check(&snapshot, set_name.as_deref(), max_seconds, include_starters))
}

fn load_audio_snapshot(tools: &Tools, session: &SessionInfo) -> Result<Arc<ProjectAudioSnapshot>, ToolOutput> {
    let mut entries: Vec<(String, FileKind, Arc<str>)> = Vec::new();
    for (kind, max) in [(FileKind::MusicSet, MAX_MUSIC_SETS + 1), (FileKind::Music, 256), (FileKind::Ogg, MAX_AUDIO_FILES)] {
        for (p, _, t) in files_of(tools, session, kind, max)? {
            entries.push((p, kind, t));
        }
    }
    Ok(Arc::new(ProjectAudioSnapshot::from_entries(&entries, tools.content.clone())))
}

fn run_music_set_check(snapshot: &Arc<ProjectAudioSnapshot>, set_name: Option<&str>, max_seconds: f64, include_starters: bool) -> ToolOutput {
    if let Some(name) = set_name {
        let (set, assets, source) = match resolve_music_set(name, snapshot) {
            Ok(v) => v,
            Err(e) => return ToolOutput::error(e.to_json().to_string()),
        };
        let provider = DefaultMusicSetProvider::new(assets);
        match audit_music_set(&set, &provider, max_seconds) {
            Ok(report) => {
                let mut j = report.to_json();
                j.set("source", Json::from(source));
                j.set("max_seconds", Json::from(max_seconds));
                return ToolOutput::text(j.to_string());
            }
            Err(e) => return ToolOutput::error(e.to_json().to_string()),
        }
    }

    let mut reports: Vec<Json> = Vec::new();
    let mut all_ok = true;
    let project_sets: Vec<(&String, &Arc<str>)> = snapshot.texts.iter().filter(|(rel, _)| rel.starts_with("music_sets/") && rel.ends_with(".json")).take(MAX_MUSIC_SETS).collect();
    for (rel, text) in &project_sets {
        match MusicSet::parse(text) {
            Err(e) => {
                all_ok = false;
                reports.push(Json::obj([
                    ("set_id", Json::from(rel.strip_prefix("music_sets/").and_then(|s| s.strip_suffix(".json")).unwrap_or(rel))),
                    ("source", Json::from("project")),
                    ("ok", Json::Bool(false)),
                    ("findings", Json::arr([e.to_json()])),
                    ("summary", Json::from(format!("assets/{rel} failed to parse: {e}"))),
                ]));
            }
            Ok(set) => {
                let assets: Arc<dyn AudioAssets> = snapshot.clone();
                let provider = DefaultMusicSetProvider::new(assets);
                match audit_music_set(&set, &provider, max_seconds) {
                    Ok(report) => {
                        all_ok &= report.ok;
                        let mut j = report.to_json();
                        j.set("source", Json::from("project"));
                        reports.push(j);
                    }
                    Err(e) => {
                        all_ok = false;
                        reports.push(Json::obj([("set_id", Json::from(set.id.as_str())), ("source", Json::from("project")), ("ok", Json::Bool(false)), ("findings", Json::arr([e.to_json()]))]));
                    }
                }
            }
        }
    }
    if include_starters {
        for &id in STARTER_SET_IDS {
            if let Some(starter) = starter_set(id) {
                match starter.audit(max_seconds) {
                    Ok(report) => {
                        all_ok &= report.ok;
                        let mut j = report.to_json();
                        j.set("source", Json::from("starter"));
                        reports.push(j);
                    }
                    Err(e) => {
                        all_ok = false;
                        reports.push(Json::obj([("set_id", Json::from(id)), ("source", Json::from("starter")), ("ok", Json::Bool(false)), ("findings", Json::arr([e.to_json()]))]));
                    }
                }
            }
        }
    }
    let summary = if reports.is_empty() {
        format!(
            "No project music sets found under assets/music_sets/*.json. Built-in starters available: {} (pass `set` or `include_starters: true` to audit them).",
            STARTER_SET_IDS.join(", ")
        )
    } else if all_ok {
        format!("Audited {} music set(s) up to {max_seconds:.1} s/cue: all passed BS.1770 loudness and peak checks.", reports.len())
    } else {
        let failed = reports.iter().filter(|r| r.get("ok") != Some(&Json::Bool(true))).count();
        format!("Audited {} music set(s): {failed} failed BS.1770 loudness, peak, or source checks.", reports.len())
    };
    ToolOutput::text(
        Json::obj([
            ("ok", Json::Bool(all_ok)),
            ("sets_checked", Json::from(reports.len())),
            ("max_seconds", Json::from(max_seconds)),
            ("starter_sets_available", Json::arr(STARTER_SET_IDS.iter().map(|s| Json::from(*s)))),
            ("reports", Json::Arr(reports)),
            ("summary", Json::from(summary)),
        ])
        .to_string(),
    )
}

// ---- music_set_play ----

fn music_set_play_tool(tools: &Tools, session: &SessionInfo, args: &Json) -> Result<ToolOutput, String> {
    check_keys(args, "music_set_play", &[&["set", "mood", "crossfade_s", "stop", crate::response::KEY]])?;
    let Some(audio) = tools.audio.as_ref() else {
        return Ok(tool_err("no_audio", "this engine has no audio service"));
    };
    let set = string_arg(args, "set")?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some(s) = &set {
        if s.len() > 64 {
            return Err("'set' is at most 64 characters".into());
        }
    }
    let mood = string_arg(args, "mood")?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some(m) = &mood {
        if m.len() > 32 {
            return Err("'mood' is at most 32 characters".into());
        }
    }
    let crossfade_s = match args.get("crossfade_s") {
        None | Some(Json::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .filter(|x| x.is_finite() && (0.0..=f64::from(MAX_CROSSFADE_S)).contains(x))
                .ok_or_else(|| format!("'crossfade_s' must be 0..={MAX_CROSSFADE_S}"))? as f32,
        ),
    };
    let stop = bool_arg(args, "stop")?.unwrap_or(false);
    if stop && (set.is_some() || mood.is_some()) {
        return Err("pass either 'stop': true OR 'set'/'mood', not both".into());
    }

    let wants_change = stop || set.is_some() || mood.is_some();
    if !wants_change {
        return Ok(ToolOutput::text(audio.music_set_state_json().to_string()));
    }
    if let Err(e) = authority::require(
        authority::of_session(&session.id),
        Authority::Lead,
        Site::MusicSetPlay,
        "changing live music set playback (what everyone hears; anyone may call music_set_play {} to read status)",
    ) {
        return Ok(crate::world_error(&e));
    }
    if stop {
        return Ok(ToolOutput::text(audio.music_set_stop(crossfade_s.unwrap_or(0.5)).to_string()));
    }
    let snapshot = match load_audio_snapshot(tools, session) {
        Ok(s) => s,
        Err(out) => return Ok(out),
    };
    Ok(play_music_set_with(audio, session, set.as_deref(), mood.as_deref(), crossfade_s, Some(snapshot)))
}

fn play_music_set_with(
    audio: &AudioService,
    session: &SessionInfo,
    set: Option<&str>,
    mood: Option<&str>,
    crossfade_s: Option<f32>,
    snapshot: Option<Arc<ProjectAudioSnapshot>>,
) -> ToolOutput {
    let by = crate::trace_sink::name_of(&session.id).map_or_else(|| session.client_name.clone(), |(a, _)| a);
    match audio.music_set_play(&by, set, mood, crossfade_s, snapshot, false) {
        Ok(status) => {
            specula_core::trace_event!(&specula_audio::TRACE, Info, "music_set.play", by = by.as_str());
            ToolOutput::text(status.to_string())
        }
        Err(e) => ToolOutput::error(e.to_json().to_string()),
    }
}

// ---- Tool schemas ----

fn prop(ty: &str, desc: &str) -> Json {
    Json::obj([("type", Json::from(ty)), ("description", Json::from(desc))])
}

fn obj_schema(props: Vec<(&str, Json)>) -> Json {
    Json::obj([("type", Json::from("object")), ("properties", Json::obj(props))])
}

fn format_prop() -> Json {
    prop("string", "Response format: json (default) or terse (YAML-like, smaller).")
}

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "story_check".into(),
            description: "Validates project storyline trees (assets/story/*.json), reputation (assets/reputation.json), RPG progression (assets/rpg.json) and voice packs (assets/voices/*/pack.json) together on the caller thread, running static graph checks, strict cross-system reference checks, and the bounded 4,096-state Story+Reputation+RPG behavioral reachability solver. Reports logic-locked endings/beats/choices, unreachable content, exitless cycles, solver state counts and a plain-English summary.".into(),
            input_schema: obj_schema(vec![
                ("story", prop("string", "Optional story id or path (e.g. \"main\" or \"assets/story/main.json\"); omit to check all stories.")),
                ("strict", prop("boolean", "Cross-check external timelines/quests/dialogues/items/abilities found in project files (default true).")),
                (crate::response::KEY, format_prop()),
            ]),
        },
        ToolDef {
            name: "voice_status".into(),
            description: "Reports honest project speech coverage computed solely from real project stories, dialogue files, voice-pack manifests (assets/voices/*/pack.json), verified .ogg/.wav audio files in the store, and speaker babble profiles. Never accepts self-reported overrides: missing, empty, corrupt or silent audio files never count as voiced. Reports mode (captions_only, babble, voice_pack, or mixed), exact counts, capped missing_lines and a plain-English summary.".into(),
            input_schema: obj_schema(vec![
                ("locale", prop("string", "BCP 47 locale tag to inspect voice-pack coverage for (default \"en\").")),
                ("story", prop("string", "Optional story id or path to scope the report to one story.")),
                (crate::response::KEY, format_prop()),
            ]),
        },
        ToolDef {
            name: "music_set_check".into(),
            description: "Audits a project music set (assets/music_sets/<set>.json) or built-in starter set (fantasy_acoustic, synth_scifi) offline via BS.1770 integrated loudness and 4x true-peak metering. Flags missing or invalid cues, silence (<= -70 LUFS), clipping / true-peak ceiling breaches, target LUFS misses and >6 LU inter-mood loudness jumps.".into(),
            input_schema: obj_schema(vec![
                ("set", prop("string", "Music set id (project assets/music_sets/<set>.json, or starter \"fantasy_acoustic\" / \"synth_scifi\"); omit to audit all project sets.")),
                ("max_seconds", prop("number", "Seconds decoded/rendered per cue for metering, 1..=30 (default 12).")),
                ("include_starters", prop("boolean", "When 'set' is omitted, also audit built-in starter sets (default false).")),
                (crate::response::KEY, format_prop()),
            ]),
        },
        ToolDef {
            name: "music_set_play".into(),
            description: "Reads or controls the engine's live music set playback. Call with {} to read current set, mood, voice and ducking status (anyone may read). Changing the active set, mood, or stopping playback requires the lead grant, crossfades smoothly via Audio::crossfade, installs the set's duck rules (music under voice/sfx), and works under --audio null so agents can verify with audio_played and audio_levels.".into(),
            input_schema: obj_schema(vec![
                ("set", prop("string", "Music set id to activate (project assets/music_sets/<set>.json, or built-in \"fantasy_acoustic\" / \"synth_scifi\").")),
                ("mood", prop("string", "Mood to transition to (e.g. \"title\", \"explore\", \"combat\", \"victory\", \"defeat\", or a custom mood in the set).")),
                ("crossfade_s", prop("number", "Override crossfade or stop fade duration in seconds, 0..=10.")),
                ("stop", prop("boolean", "Stop active music playback cleanly (cannot be combined with 'set' or 'mood').")),
                (crate::response::KEY, format_prop()),
            ]),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use specula_audio::{Audio, AudioConfig, Backend, Bus};
    use specula_protocol::Content;

    fn text_json(out: &ToolOutput) -> Json {
        match &out.content[0] {
            Content::Text(t) => Json::parse(t).unwrap(),
            Content::Image { .. } => panic!("unexpected image"),
        }
    }

    fn session(id: &str) -> SessionInfo {
        SessionInfo { id: id.into(), client_name: "tester".into(), client_version: "1".into(), protocol_version: "2025-11-25".into() }
    }

    fn manual_audio() -> Arc<AudioService> {
        let a = Audio::start(AudioConfig { backend: Backend::Manual, ..AudioConfig::default() }).unwrap();
        Arc::new(AudioService::with(Some(a), crate::audio_service::Mode::Null, None))
    }

    fn temp_store(tag: &str) -> (std::path::PathBuf, Arc<crate::blobs::ContentStore>) {
        let dir = std::env::temp_dir().join(format!("specula-fabula-tools-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(crate::blobs::ContentStore::open(&dir).unwrap());
        (dir, store)
    }

    fn tone_wav(amp: f32) -> Vec<u8> {
        let samples: Vec<f32> = (0..12_000).map(|i| amp * (i as f32 * 0.08).sin()).collect();
        specula_audio::wav::encode(&samples, 1, 24_000, specula_audio::wav::WavFormat::Pcm16).unwrap()
    }

    #[test]
    fn story_check_catches_logic_locked_ending_via_behavioral_solver() {
        // Static graph connects start -> gate -> secret_end, but the guard requires flag
        // `has_sigil` which no effect anywhere in the story ever sets: only the behavioral solver
        // proves `secret_end` is logic-locked.
        let story = r#"{
          "format": "specula.story.v1",
          "id": "watch",
          "title": { "key": "story.watch.title", "text": "The Watch" },
          "start": "intro",
          "flags": ["has_sigil"],
          "speakers": {
            "warden": { "name": { "key": "sp.warden", "text": "Warden" }, "voice": "gruff_baritone" }
          },
          "beats": {
            "intro": {
              "speaker": "warden",
              "lines": [{ "key": "story.watch.intro", "text": "Stand ready." }],
              "choices": [
                { "id": "normal", "line": { "key": "story.watch.c1", "text": "Hold the line." }, "next": "good_end" },
                { "id": "unlock", "line": { "key": "story.watch.c2", "text": "Raise the sigil." }, "if": { "flag": "has_sigil" }, "next": "secret_end" }
              ]
            },
            "good_end": {
              "speaker": "warden",
              "lines": [{ "key": "story.watch.good", "text": "Dawn breaks." }],
              "ending": true,
              "ending_kind": "victory"
            },
            "secret_end": {
              "speaker": "warden",
              "lines": [{ "key": "story.watch.secret", "text": "The seal opens." }],
              "ending": true,
              "ending_kind": "secret"
            }
          }
        }"#;
        let report = check_story_snapshot(&[("assets/story/watch.json".into(), Arc::from(story))], None, None, &[], &[], None, true, &[], &[]);
        let j = story_report_json(&report);
        assert_eq!(j.get("ok"), Some(&Json::Bool(false)), "{j}");
        assert_eq!(j.get("logic_locked_endings").and_then(Json::as_u64), Some(1), "{j}");
        assert!(j.get("solver_states_explored").and_then(Json::as_u64).unwrap_or(0) >= 2, "{j}");
        assert!(report.problems.iter().any(|p| p.code == "guard_unreachable_ending" && p.at == "beats.secret_end"), "{:?}", report.problems);
    }

    #[test]
    fn colloquium_graphs_and_line_ids_feed_strict_story_check_and_voice_status() {
        let colloquium = r#"{
          "format": "specula.colloquium.v1",
          "speakers": {
            "warden": { "name": { "key": "sp.warden", "text": "Warden" }, "voice": "gruff_baritone" }
          },
          "graphs": {
            "warden_council": {
              "start": "open",
              "nodes": {
                "open": { "speaker": "warden", "line_id": "council.open.01", "line": { "key": "council.fallback", "text": "Speak." } },
                "close": { "speaker": "warden", "line": { "key": "council.close.01", "text": "Dismissed." } }
              }
            }
          }
        }"#;
        let extra = vec![("modules/colloquium/dialogue.json".to_owned(), Arc::from(colloquium))];
        let refs = collect_external_refs(&[], &extra);
        assert!(refs.dialogues.as_ref().is_some_and(|d| d.contains("warden_council")), "{refs:?}");
        let mut diag_problems = Vec::new();
        let lines = collect_dialogue_lines(&extra, &mut diag_problems);
        assert!(diag_problems.is_empty(), "{diag_problems:?}");
        assert!(lines.contains(&("council.open.01".to_owned(), true)), "{lines:?}");
        assert!(!lines.iter().any(|(k, _)| k == "council.fallback"), "line_id takes precedence over line.key: {lines:?}");
        assert!(lines.contains(&("council.close.01".to_owned(), true)), "{lines:?}");
        // Hostile WAV headers claiming out-of-range sample rates (1 MHz or u32::MAX) are rejected
        // cleanly before any large frame allocation.
        for bad_rate in [1_000_000u32, u32::MAX] {
            let mut hostile_wav = tone_wav(0.25);
            hostile_wav[24..28].copy_from_slice(&bad_rate.to_le_bytes());
            let err = verify_voice_bytes(FileKind::Wav, &hostile_wav).unwrap_err();
            assert_eq!(err.0, "corrupt_voice_file", "rate={bad_rate}: {err:?}");
        }
    }

    #[test]
    fn voice_status_honesty_rejects_missing_fake_and_silent_audio_files() {
        let story = r#"{
          "format": "specula.story.v1",
          "id": "main",
          "title": { "key": "story.title", "text": "Title" },
          "start": "s1",
          "speakers": {
            "n": { "name": { "key": "sp.n", "text": "Narrator" } },
            "b": { "name": { "key": "sp.b", "text": "Bard" }, "voice": "warm_alto" }
          },
          "beats": {
            "s1": {
              "speaker": "n",
              "lines": [
                { "key": "story.s1", "text": "First line." },
                { "key": "story.s2", "text": "Second line." },
                { "key": "story.s3", "text": "Third line.", "speaker": "b" }
              ],
              "ending": true
            }
          }
        }"#;
        let pack = r#"{
          "format": "specula.voice_pack.v1",
          "id": "en_studio",
          "locale": "en",
          "licence": "CC0",
          "lines": {
            "story.s1": "real.wav",
            "story.s2": "fake.wav",
            "story.s3": "silent.wav"
          }
        }"#;
        let (dir, store) = temp_store("voice-honesty");
        let real_id = store.put(&tone_wav(0.25)).unwrap();
        let fake_id = store.put(b"not a real wav file at all").unwrap();
        let silent_id = store.put(&tone_wav(0.0)).unwrap();

        // 1. Pack claims all 3 lines exist, but no files in store -> cannot pass as voice_pack!
        let missing = evaluate_voice_snapshot("en", &[("assets/story/main.json".into(), Arc::from(story))], &[("assets/voices/en_studio/pack.json".into(), Arc::from(pack))], &[], Some(&store), &[]);
        assert_eq!(missing.mode, specula_fabula::SpeechMode::Babble, "only speaker b has babble; 0 real voice files: {missing:?}");
        assert_eq!((missing.voiced_count, missing.babble_count, missing.unvoiced_count), (0, 1, 3));

        // 2. Real WAV for s1, corrupt garbage for s2, pure silence for s3 -> ONLY s1 counts as voiced!
        let entries = vec![
            ("assets/voices/en_studio/real.wav".into(), FileKind::Wav, Arc::from(crate::blobs::pointer(real_id, 24_044))),
            ("assets/voices/en_studio/fake.wav".into(), FileKind::Wav, Arc::from(crate::blobs::pointer(fake_id, 26))),
            ("assets/voices/en_studio/silent.wav".into(), FileKind::Wav, Arc::from(crate::blobs::pointer(silent_id, 24_044))),
        ];
        let verified = evaluate_voice_snapshot(
            "en",
            &[("assets/story/main.json".into(), Arc::from(story))],
            &[("assets/voices/en_studio/pack.json".into(), Arc::from(pack))],
            &entries,
            Some(&store),
            &[],
        );
        let j = voice_report_json(&verified);
        assert_eq!(verified.mode, specula_fabula::SpeechMode::Mixed, "{j}");
        assert_eq!((verified.voiced_count, verified.babble_count, verified.unvoiced_count), (1, 1, 2), "{j}");
        assert!(verified.problems.iter().any(|p| p.code == "corrupt_voice_file"), "{:?}", verified.problems);
        assert!(verified.problems.iter().any(|p| p.code == "silent_voice_file"), "{:?}", verified.problems);
        assert_eq!(j.get("missing_lines").and_then(Json::as_array).map(<[Json]>::len), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn voice_status_blocks_spike_spoof_bogus_voice_presets_and_dedups_missing_warnings() {
        // 1. Parity between specula-fabula's built-in voice preset list and specula-audio's resolver.
        for name in specula_fabula::voice::BUILTIN_VOICE_PRESETS.iter().chain(specula_fabula::voice::BUILTIN_VOICE_TIMBRES) {
            assert!(crate::audio_service::resolve_babble_profile(name).is_some(), "missing resolver for {name}");
            assert!(specula_fabula::voice::is_builtin_voice_preset(name));
        }
        assert!(!specula_fabula::voice::is_builtin_voice_preset("bogus_fake_voice_xyz"));
        assert!(crate::audio_service::resolve_babble_profile("bogus_fake_voice_xyz").is_none());

        // 2. 1-sample spike in zeros (peak >= 1e-4, integrated LUFS = -inf) cannot pass as voiced.
        let mut spike_samples = vec![0.0f32; 48_000];
        spike_samples[1000] = 0.0005;
        let spike_wav = specula_audio::wav::encode(&spike_samples, 1, 48_000, specula_audio::wav::WavFormat::Pcm16).unwrap();
        let spike_err = verify_voice_bytes(FileKind::Wav, &spike_wav).unwrap_err();
        assert_eq!(spike_err.0, "silent_voice_file", "{spike_err:?}");

        let story = r#"{
          "format": "specula.story.v1",
          "id": "honesty",
          "title": { "key": "story.h.title", "text": "Honesty" },
          "start": "s1",
          "speakers": {
            "fake_sp": { "name": { "key": "sp.fake", "text": "Fake" }, "voice": "bogus_fake_voice_xyz" }
          },
          "beats": {
            "s1": {
              "speaker": "fake_sp",
              "lines": [
                { "key": "story.h.spike", "text": "Spike line." },
                { "key": "story.h.missing", "text": "Missing line." }
              ],
              "ending": true
            }
          }
        }"#;
        let pack = r#"{
          "format": "specula.voice_pack.v1",
          "id": "en_studio",
          "locale": "en",
          "licence": "CC0",
          "lines": {
            "story.h.spike": "spike.wav",
            "story.h.missing": "missing_fake.wav",
            "story.h.unreferenced": "unreferenced_missing.wav"
          }
        }"#;
        let (dir, store) = temp_store("voice-spike-and-preset");
        let spike_id = store.put(&spike_wav).unwrap();
        let entries = vec![("assets/voices/en_studio/spike.wav".into(), FileKind::Wav, Arc::from(crate::blobs::pointer(spike_id, spike_wav.len() as u64)))];

        // story_check flags unknown_voice_preset warning on bogus speaker voice.
        let story_rep = check_story_snapshot(
            &[("assets/story/honesty.json".into(), Arc::from(story))],
            None,
            None,
            &[("assets/voices/en_studio/pack.json".into(), Arc::from(pack))],
            &entries,
            Some(&store),
            true,
            &[],
            &[],
        );
        assert!(
            story_rep.problems.iter().any(|p| p.code == "unknown_voice_preset" && p.at == "speakers.fake_sp.voice"),
            "{:?}",
            story_rep.problems
        );

        // voice_status rejects spike WAV, refuses to count bogus preset as babble (captions_only!),
        // and emits missing_voice_file exactly ONCE per missing key (keeping unreferenced warning too).
        let rep = evaluate_voice_snapshot(
            "en",
            &[("assets/story/honesty.json".into(), Arc::from(story))],
            &[("assets/voices/en_studio/pack.json".into(), Arc::from(pack))],
            &entries,
            Some(&store),
            &[],
        );
        assert_eq!(rep.mode, specula_fabula::SpeechMode::CaptionsOnly, "{rep:?}");
        assert_eq!((rep.voiced_count, rep.babble_count, rep.captions_only_count()), (0, 0, 2), "{rep:?}");
        assert!(rep.problems.iter().any(|p| p.code == "silent_voice_file"), "{:?}", rep.problems);
        assert!(
            rep.problems.iter().any(|p| p.code == "unknown_voice_preset" && p.at == "speakers.fake_sp.voice"),
            "{:?}",
            rep.problems
        );
        let missing_ref = rep.problems.iter().filter(|p| p.code == "missing_voice_file" && p.at == "lines.story.h.missing").count();
        let missing_unref = rep.problems.iter().filter(|p| p.code == "missing_voice_file" && p.at == "lines.story.h.unreferenced").count();
        assert_eq!(missing_ref, 1, "referenced missing WAV must emit exactly 1 warning: {:?}", rep.problems);
        assert_eq!(missing_unref, 1, "unreferenced missing WAV must still be reported once: {:?}", rep.problems);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn music_set_check_audits_both_starters_and_flags_missing_cues() {
        let empty = Arc::new(ProjectAudioSnapshot::default());
        for starter_id in STARTER_SET_IDS {
            let out = run_music_set_check(&empty, Some(starter_id), 4.0, false);
            assert!(!out.is_error, "{starter_id}: {:?}", out.content);
            let j = text_json(&out);
            assert_eq!(j.get("ok"), Some(&Json::Bool(true)), "{starter_id}: {j}");
            assert_eq!(j.get("source").and_then(Json::as_str), Some("starter"));
            assert_eq!(j.get("cues").and_then(Json::as_object).map(<[(String, Json)]>::len), Some(5));
        }
        // Hostile / missing cue project set fails cleanly with structured missing_source finding.
        let mut texts = BTreeMap::new();
        texts.insert(
            "music_sets/broken.json".into(),
            Arc::from(r#"{"format":"specula.music_set.v1","id":"broken","moods":{"explore":{"source":"music/does_not_exist.json"}}}"#),
        );
        let snap = Arc::new(ProjectAudioSnapshot::new(1, texts, BTreeMap::new(), None));
        let out = run_music_set_check(&snap, Some("broken"), 4.0, false);
        assert!(!out.is_error);
        let j = text_json(&out);
        assert_eq!(j.get("ok"), Some(&Json::Bool(false)), "{j}");
        assert!(j.get("findings").unwrap().to_string().contains("missing_source"), "{j}");
    }

    #[test]
    fn music_set_play_requires_lead_for_changes_and_logs_under_null_audio() {
        let audio = manual_audio();
        let (tx, _rx) = mpsc::channel();
        let tools = Tools::new(tx, Vec::new()).with_audio(Arc::clone(&audio));
        let agent = session("music-agent");

        // Anyone may read status with {}.
        let read = music_set_play_tool(&tools, &agent, &Json::obj::<&str>([])).unwrap();
        assert!(!read.is_error, "{:?}", read.content);
        assert_eq!(text_json(&read).get("playing"), Some(&Json::Bool(false)));

        // Non-lead is refused live changes.
        let play_args = Json::parse(r#"{"set": "fantasy_acoustic", "mood": "explore", "crossfade_s": 0.2}"#).unwrap();
        let refused = music_set_play_tool(&tools, &agent, &play_args).unwrap();
        assert!(refused.is_error);
        assert_eq!(text_json(&refused).get("error").and_then(Json::as_str), Some("lead_only"));

        // Lead succeeds, logs on Bus::Music, and installs duck rules.
        let lead_id = "music-lead";
        authority::publish(lead_id, Authority::Lead);
        let lead = session(lead_id);
        let out = play_music_set_with(&audio, &lead, Some("fantasy_acoustic"), Some("explore"), Some(0.2), Some(Arc::new(ProjectAudioSnapshot::default())));
        assert!(!out.is_error, "{:?}", out.content);
        let j = text_json(&out);
        assert_eq!(j.get("playing"), Some(&Json::Bool(true)), "{j}");
        assert_eq!(j.get("set").and_then(Json::as_str), Some("fantasy_acoustic"));
        assert_eq!(j.get("mood").and_then(Json::as_str), Some("explore"));
        let played = audio.played_json(10.0, Some(Bus::Music), None, Some("music_set:fantasy_acoustic:explore"), 10);
        assert_eq!(played.get("matched").and_then(Json::as_u64), Some(1));
        // Stop cleanly.
        let stop = music_set_play_tool(&tools, &lead, &Json::parse(r#"{"stop": true, "crossfade_s": 0.1}"#).unwrap()).unwrap();
        assert!(!stop.is_error);
        assert_eq!(text_json(&stop).get("playing"), Some(&Json::Bool(false)));
        authority::unpublish(lead_id);
    }
}
