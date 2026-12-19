//! Asset licence metadata (`specula.licenses.v1`), hard export enforcement, and `LICENSES.txt`.
//!
//! Every shippable asset file in a project must have verified provenance (`spdx`, non-blank
//! `author`, non-blank `source`, `generated_by_engine`) before export. [`verify_licenses`] walks
//! `assets_root` (skipping hidden/cache junk) and hard-refuses any uncovered file, blank
//! author/source, duplicate matcher, or unknown SPDX identifier with a structured [`LicenseAudit`].

use crate::error::PackError;
use crate::path::{validate_asset_path, validate_prefix, walk_shippable_files};
use crate::spdx::validate_spdx_expression;
use specula_core::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

/// Required value of `"format"` in a `licenses.json` manifest.
pub const LICENSE_MANIFEST_FORMAT: &str = "specula.licenses.v1";

/// How a [`LicenseEntry`] matches asset paths.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LicenseMatcher {
    /// Matches one exact canonical relative path (higher precedence than [`Prefix`](Self::Prefix)).
    Path(String),
    /// Matches assets under a relative directory/path prefix (longest prefix wins).
    Prefix(String),
}

impl LicenseMatcher {
    /// Human-readable label for audit reports.
    pub fn as_str(&self) -> &str {
        match self {
            LicenseMatcher::Path(p) | LicenseMatcher::Prefix(p) => p,
        }
    }

    fn canonical_key(&self) -> (u8, &str) {
        match self {
            LicenseMatcher::Path(p) => (0, p.as_str()),
            LicenseMatcher::Prefix(p) => (1, p.trim_end_matches('/')),
        }
    }

    fn matches(&self, asset_path: &str) -> bool {
        match self {
            LicenseMatcher::Path(exact) => asset_path == exact,
            LicenseMatcher::Prefix(prefix) => {
                if prefix.ends_with('/') {
                    asset_path.starts_with(prefix)
                } else {
                    asset_path == prefix
                        || (asset_path.starts_with(prefix)
                            && asset_path.as_bytes().get(prefix.len()) == Some(&b'/'))
                }
            }
        }
    }
}

/// Licence and provenance record for an asset or manifest default.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LicenseInfo {
    pub spdx: String,
    pub author: String,
    pub source: String,
    pub generated_by_engine: bool,
    pub notice: Option<String>,
}

/// One rule inside `licenses.json`'s `"entries"` array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseEntry {
    pub matcher: LicenseMatcher,
    pub info: LicenseInfo,
}

/// Parsed `specula.licenses.v1` manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseManifest {
    pub format: String,
    pub notes: Option<String>,
    pub default: Option<LicenseInfo>,
    pub entries: Vec<LicenseEntry>,
}

impl LicenseManifest {
    /// Load and parse a `licenses.json` file from disk.
    pub fn load(path: &Path) -> Result<LicenseManifest, PackError> {
        let text = fs::read_to_string(path).map_err(|e| PackError::io(Some(path), e))?;
        LicenseManifest::parse(&text)
    }

    /// Parse a `specula.licenses.v1` JSON document.
    pub fn parse(text: &str) -> Result<LicenseManifest, PackError> {
        let root = Json::parse(text).map_err(|e| PackError::InvalidLicenseManifest {
            message: format!("JSON parse error: {e}"),
        })?;
        let Some(_) = root.as_object() else {
            return Err(manifest_err("manifest root must be a JSON object"));
        };
        let format = req_str(&root, "format", "manifest")?;
        if format != LICENSE_MANIFEST_FORMAT {
            return Err(manifest_err(format!(
                "unsupported format {format:?}, expected {LICENSE_MANIFEST_FORMAT:?}"
            )));
        }
        let notes = opt_str(&root, "notes", "manifest")?;
        let default = match root.get("default") {
            None | Some(Json::Null) => None,
            Some(obj) => Some(parse_info(obj, None, "default")?),
        };
        let entries_val = root
            .get("entries")
            .ok_or_else(|| manifest_err("missing required array \"entries\""))?;
        let entries_arr = entries_val
            .as_array()
            .ok_or_else(|| manifest_err("\"entries\" must be a JSON array"))?;

        let mut entries = Vec::with_capacity(entries_arr.len());
        for (idx, item) in entries_arr.iter().enumerate() {
            let ctx = format!("entries[{idx}]");
            let matcher = parse_matcher(item, &ctx)?;
            let info = parse_info(item, default.as_ref(), &ctx)?;
            entries.push(LicenseEntry { matcher, info });
        }

        Ok(LicenseManifest {
            format,
            notes,
            default,
            entries,
        })
    }

    /// Resolve the winning [`LicenseInfo`] for `asset_path`, if covered.
    ///
    /// Precedence: exact `path` match -> longest matching `prefix` -> `default`.
    pub fn resolve(&self, asset_path: &str) -> Option<&LicenseInfo> {
        if let Some(entry) = self
            .entries
            .iter()
            .find(|e| matches!(&e.matcher, LicenseMatcher::Path(p) if p == asset_path))
        {
            return Some(&entry.info);
        }
        let mut best_prefix: Option<(usize, &LicenseInfo)> = None;
        for entry in &self.entries {
            if let LicenseMatcher::Prefix(pref) = &entry.matcher {
                if entry.matcher.matches(asset_path) {
                    let len = pref.trim_end_matches('/').len();
                    if best_prefix.is_none_or(|(best_len, _)| len > best_len) {
                        best_prefix = Some((len, &entry.info));
                    }
                }
            }
        }
        if let Some((_, info)) = best_prefix {
            return Some(info);
        }
        self.default.as_ref()
    }
}

/// Machine-readable kind of metadata issue discovered during licence auditing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenseIssueKind {
    BlankAuthor,
    BlankSource,
    InvalidSpdx,
    DuplicateMatcher,
}

impl LicenseIssueKind {
    pub fn code(self) -> &'static str {
        match self {
            LicenseIssueKind::BlankAuthor => "blank_author",
            LicenseIssueKind::BlankSource => "blank_source",
            LicenseIssueKind::InvalidSpdx => "invalid_spdx",
            LicenseIssueKind::DuplicateMatcher => "duplicate_matcher",
        }
    }
}

/// One invalid field or duplicate rule reported in [`LicenseAudit::invalid`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseIssue {
    pub subject: String,
    pub kind: LicenseIssueKind,
    pub message: String,
}

/// One shippable asset file paired with its resolved licence metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoveredAsset {
    pub path: String,
    pub info: LicenseInfo,
}

/// Structured result of inspecting an asset directory against a [`LicenseManifest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseAudit {
    pub total_files: usize,
    pub covered: Vec<CoveredAsset>,
    pub missing: Vec<String>,
    pub invalid: Vec<LicenseIssue>,
}

impl LicenseAudit {
    /// True when every shippable asset is covered and zero metadata issues were found.
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty() && self.invalid.is_empty()
    }
}

/// Validate all manifest rules (SPDX, author/source, duplicate matchers) without walking a directory.
pub fn audit_manifest_rules(manifest: &LicenseManifest) -> LicenseAudit {
    let mut invalid = Vec::new();
    if let Some(def) = &manifest.default {
        validate_info("default", def, &mut invalid);
    }
    let mut seen_matchers = BTreeSet::new();
    for entry in &manifest.entries {
        if !seen_matchers.insert(entry.matcher.canonical_key()) {
            invalid.push(LicenseIssue {
                subject: entry.matcher.as_str().to_owned(),
                kind: LicenseIssueKind::DuplicateMatcher,
                message: format!("duplicate licence matcher {:?}", entry.matcher.as_str()),
            });
        }
        validate_info(entry.matcher.as_str(), &entry.info, &mut invalid);
    }
    LicenseAudit {
        total_files: 0,
        covered: Vec::new(),
        missing: Vec::new(),
        invalid,
    }
}

/// Audit every shippable file under `assets_root` against `manifest` without failing on issues.
pub fn audit_licenses(assets_root: &Path, manifest: &LicenseManifest) -> Result<LicenseAudit, PackError> {
    let base = audit_manifest_rules(manifest);
    let invalid = base.invalid;

    let files = walk_shippable_files(assets_root)?;
    let total_files = files.len();
    let mut covered = Vec::with_capacity(total_files);
    let mut missing = Vec::new();

    for rel_path in files.into_keys() {
        match manifest.resolve(&rel_path) {
            Some(info) => covered.push(CoveredAsset {
                path: rel_path,
                info: info.clone(),
            }),
            None => missing.push(rel_path),
        }
    }

    Ok(LicenseAudit {
        total_files,
        covered,
        missing,
        invalid,
    })
}

/// Walk every shippable file under `assets_root` and **hard-refuse** if any asset is uncovered or
/// any licence metadata is invalid (blank author/source, unknown SPDX ID, duplicate matcher).
pub fn verify_licenses(assets_root: &Path, manifest: &LicenseManifest) -> Result<LicenseAudit, PackError> {
    let audit = audit_licenses(assets_root, manifest)?;
    if audit.is_clean() {
        Ok(audit)
    } else {
        Err(PackError::LicenseAuditFailed(Box::new(audit)))
    }
}

/// Render a deterministic `LICENSES.txt` attribution roll-up from a verified manifest and audit.
pub fn render_notices(manifest: &LicenseManifest, audit: &LicenseAudit) -> String {
    let mut spdx_set: BTreeSet<&str> = BTreeSet::new();
    let mut groups: BTreeMap<&LicenseInfo, Vec<&str>> = BTreeMap::new();
    for item in &audit.covered {
        spdx_set.insert(item.info.spdx.as_str());
        groups.entry(&item.info).or_default().push(item.path.as_str());
    }

    let mut out = String::new();
    let _ = writeln!(out, "ASSET LICENCES AND ATTRIBUTION NOTICES");
    let _ = writeln!(out, "======================================");
    let _ = writeln!(out, "Manifest format: {}", manifest.format);
    if let Some(notes) = &manifest.notes {
        let _ = writeln!(out, "Notes: {notes}");
    }
    let _ = writeln!(out, "Covered assets: {} / {}", audit.covered.len(), audit.total_files);
    let _ = writeln!(
        out,
        "SPDX licences: {}",
        spdx_set.into_iter().collect::<Vec<_>>().join(", ")
    );
    let _ = writeln!(out);

    for (info, mut paths) in groups {
        paths.sort_unstable();
        let _ = writeln!(out, "----------------------------------------------------------------------");
        let _ = writeln!(out, "SPDX:   {}", info.spdx);
        let _ = writeln!(out, "Author: {}", info.author);
        let _ = writeln!(out, "Source: {}", info.source);
        let _ = writeln!(
            out,
            "Origin: {}",
            if info.generated_by_engine {
                "generated by engine"
            } else {
                "authored"
            }
        );
        if let Some(notice) = &info.notice {
            let _ = writeln!(out, "Notice: {notice}");
        }
        let _ = writeln!(out, "Assets ({}):", paths.len());
        for p in paths {
            let _ = writeln!(out, "  - {p}");
        }
        let _ = writeln!(out);
    }

    out
}

fn validate_info(subject: &str, info: &LicenseInfo, out: &mut Vec<LicenseIssue>) {
    if info.author.trim().is_empty() {
        out.push(LicenseIssue {
            subject: subject.to_owned(),
            kind: LicenseIssueKind::BlankAuthor,
            message: "author must not be blank".into(),
        });
    }
    if info.source.trim().is_empty() {
        out.push(LicenseIssue {
            subject: subject.to_owned(),
            kind: LicenseIssueKind::BlankSource,
            message: "source must not be blank".into(),
        });
    }
    if let Err(err) = validate_spdx_expression(&info.spdx) {
        out.push(LicenseIssue {
            subject: subject.to_owned(),
            kind: LicenseIssueKind::InvalidSpdx,
            message: err.to_string(),
        });
    }
}

fn parse_matcher(obj: &Json, ctx: &str) -> Result<LicenseMatcher, PackError> {
    if obj.as_object().is_none() {
        return Err(manifest_err(format!("{ctx} must be a JSON object")));
    }
    let path = opt_str(obj, "path", ctx)?;
    let prefix = opt_str(obj, "prefix", ctx)?;
    match (path, prefix) {
        (Some(p), None) => {
            validate_asset_path(&p)?;
            Ok(LicenseMatcher::Path(p))
        }
        (None, Some(pref)) => {
            if pref.is_empty() {
                return Err(manifest_err(format!("{ctx}.prefix must not be empty")));
            }
            validate_prefix(&pref)?;
            Ok(LicenseMatcher::Prefix(pref.trim_end_matches('/').to_owned()))
        }
        (Some(_), Some(_)) => Err(manifest_err(format!(
            "{ctx} must specify either \"path\" or \"prefix\", not both"
        ))),
        (None, None) => Err(manifest_err(format!(
            "{ctx} must specify either \"path\" or \"prefix\""
        ))),
    }
}

fn parse_info(obj: &Json, fallback: Option<&LicenseInfo>, ctx: &str) -> Result<LicenseInfo, PackError> {
    if obj.as_object().is_none() {
        return Err(manifest_err(format!("{ctx} must be a JSON object")));
    }
    let spdx = match opt_str(obj, "spdx", ctx)? {
        Some(v) => v,
        None => match fallback {
            Some(def) => def.spdx.clone(),
            None => return Err(manifest_err(format!("{ctx} missing required string \"spdx\""))),
        },
    };
    let author = match opt_str(obj, "author", ctx)? {
        Some(v) => v,
        None => match fallback {
            Some(def) => def.author.clone(),
            None => return Err(manifest_err(format!("{ctx} missing required string \"author\""))),
        },
    };
    let source = match opt_str(obj, "source", ctx)? {
        Some(v) => v,
        None => match fallback {
            Some(def) => def.source.clone(),
            None => return Err(manifest_err(format!("{ctx} missing required string \"source\""))),
        },
    };
    let generated_by_engine = match obj.get("generated_by_engine") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| manifest_err(format!("{ctx}.generated_by_engine must be a boolean")))?,
        None => match fallback {
            Some(def) => def.generated_by_engine,
            None => {
                return Err(manifest_err(format!(
                    "{ctx} missing required boolean \"generated_by_engine\""
                )));
            }
        },
    };
    let notice = match obj.get("notice") {
        Some(Json::Null) => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| manifest_err(format!("{ctx}.notice must be a string or null")))?
                .to_owned(),
        ),
        None => fallback.and_then(|def| def.notice.clone()),
    };

    Ok(LicenseInfo {
        spdx,
        author,
        source,
        generated_by_engine,
        notice,
    })
}

fn req_str(obj: &Json, key: &str, ctx: &str) -> Result<String, PackError> {
    obj.get(key)
        .and_then(Json::as_str)
        .map(str::to_owned)
        .ok_or_else(|| manifest_err(format!("{ctx} missing required string {key:?}")))
}

fn opt_str(obj: &Json, key: &str, ctx: &str) -> Result<Option<String>, PackError> {
    match obj.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(|s| Some(s.to_owned()))
            .ok_or_else(|| manifest_err(format!("{ctx}.{key} must be a string"))),
    }
}

fn manifest_err(message: impl Into<String>) -> PackError {
    PackError::InvalidLicenseManifest {
        message: message.into(),
    }
}
