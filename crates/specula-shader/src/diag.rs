//! Structured compiler diagnostics for `.spesh` shaders (`AGENTS.md` rule 5).
//!
//! Every diagnostic carries machine-readable fields (`code`, `file`, `line`, `col`, `offset`,
//! `len`, `message`, optional `hint`) so AI agents and tools debug from data rather than prose.

use specula_core::Json;
use std::fmt;

/// Source byte span with 1-based line and column coordinates.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub file: String,
    pub offset: usize,
    pub len: usize,
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub fn new(file: impl Into<String>, offset: usize, len: usize, line: u32, col: u32) -> Self {
        Self { file: file.into(), offset, len, line, col }
    }

    pub fn synthetic(file: impl Into<String>) -> Self {
        Self { file: file.into(), offset: 0, len: 0, line: 1, col: 1 }
    }
}

/// Stable machine-readable diagnostic code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    Lex,
    Parse,
    Import,
    Cycle,
    Duplicate,
    UnknownSymbol,
    UnknownType,
    TypeMismatch,
    Mutability,
    InvalidSwizzle,
    InvalidLayout,
    InvalidStage,
    Recursion,
    CustomShader,
    SpirvEmit,
    SpirvValidate,
    MslEmit,
    LimitExceeded,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lex => "E001_LEX",
            Self::Parse => "E002_PARSE",
            Self::Import => "E003_IMPORT",
            Self::Cycle => "E004_CYCLE",
            Self::Duplicate => "E005_DUPLICATE",
            Self::UnknownSymbol => "E006_UNKNOWN_SYMBOL",
            Self::UnknownType => "E007_UNKNOWN_TYPE",
            Self::TypeMismatch => "E008_TYPE_MISMATCH",
            Self::Mutability => "E009_MUTABILITY",
            Self::InvalidSwizzle => "E010_INVALID_SWIZZLE",
            Self::InvalidLayout => "E011_INVALID_LAYOUT",
            Self::InvalidStage => "E012_INVALID_STAGE",
            Self::Recursion => "E013_RECURSION",
            Self::CustomShader => "E014_CUSTOM_SHADER",
            Self::SpirvEmit => "E015_SPIRV_EMIT",
            Self::SpirvValidate => "E016_SPIRV_VALIDATE",
            Self::MslEmit => "E017_MSL_EMIT",
            Self::LimitExceeded => "E018_LIMIT_EXCEEDED",
        }
    }
}

/// One structured compiler error or warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: ErrorCode,
    pub span: Span,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn new(code: ErrorCode, span: Span, message: impl Into<String>) -> Self {
        Self { code, span, message: message.into(), hint: None }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn to_json(&self) -> Json {
        let mut fields = vec![
            ("code", Json::from(self.code.as_str())),
            ("file", Json::from(self.span.file.as_str())),
            ("line", Json::from(self.span.line)),
            ("col", Json::from(self.span.col)),
            ("offset", Json::from(self.span.offset)),
            ("len", Json::from(self.span.len)),
            ("message", Json::from(self.message.as_str())),
        ];
        if let Some(hint) = &self.hint {
            fields.push(("hint", Json::from(hint.as_str())));
        }
        Json::obj(fields)
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: [{}] {}",
            self.span.file,
            self.span.line,
            self.span.col,
            self.code.as_str(),
            self.message
        )?;
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

/// Compiler error carrying one or more structured diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderError {
    pub diagnostics: Vec<Diagnostic>,
}

impl ShaderError {
    pub fn single(diag: Diagnostic) -> Self {
        Self { diagnostics: vec![diag] }
    }

    pub fn many(diagnostics: Vec<Diagnostic>) -> Self {
        Self { diagnostics }
    }

    pub fn to_json(&self) -> Json {
        Json::obj([(
            "diagnostics",
            Json::arr(self.diagnostics.iter().map(Diagnostic::to_json)),
        )])
    }
}

impl fmt::Display for ShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.diagnostics.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{d}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ShaderError {}
