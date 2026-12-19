//! Safe, bounded streaming tokenizer and recursive-descent parser for OpenUSD ASCII (`.usda`).
//!
//! Enforces strict ceilings on nesting depth, array lengths, total parsed values, and
//! malformed/truncated tokens so hostile inputs always return structured [`CodecError`] values
//! without panicking or exhausting memory.

use std::collections::BTreeMap;

use specula_asset_ir::codec::{CodecError, ImportOptions};

/// Maximum nesting depth across `{ ... }`, `( ... )`, and `[ ... ]` constructs.
pub(crate) const MAX_NESTING_DEPTH: usize = 64;
/// Absolute upper bound on total AST value nodes emitted during a single parse.
const HARD_MAX_TOTAL_VALUES: usize = 32_000_000;

/// Parsed `.usda` value node.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum UsdVal {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Asset(String),
    Ref(String),
    Ident(String),
    Tuple(Vec<UsdVal>),
    Array(Vec<UsdVal>),
    Dict(BTreeMap<String, UsdVal>),
}

impl UsdVal {
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            UsdVal::Str(s) | UsdVal::Asset(s) | UsdVal::Ident(s) | UsdVal::Ref(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            UsdVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn as_i64(&self) -> Option<i64> {
        match self {
            UsdVal::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub(crate) fn as_f64(&self) -> Option<f64> {
        match self {
            UsdVal::Float(f) => Some(*f),
            UsdVal::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub(crate) fn as_f32(&self) -> Option<f32> {
        self.as_f64().map(|v| v as f32).filter(|v| v.is_finite())
    }

    pub(crate) fn as_dict(&self) -> Option<&BTreeMap<String, UsdVal>> {
        match self {
            UsdVal::Dict(m) => Some(m),
            _ => None,
        }
    }

    pub(crate) fn as_array(&self) -> Option<&[UsdVal]> {
        match self {
            UsdVal::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub(crate) fn as_tuple(&self) -> Option<&[UsdVal]> {
        match self {
            UsdVal::Tuple(t) => Some(t.as_slice()),
            _ => None,
        }
    }
}

/// Parsed prim (`def` / `over` / `class`) with metadata, properties, children, and variantSets.
#[derive(Clone, Debug, Default)]
pub(crate) struct UsdPrim {
    pub(crate) specifier: String,
    pub(crate) type_name: String,
    pub(crate) name: String,
    pub(crate) meta: BTreeMap<String, UsdVal>,
    pub(crate) props: BTreeMap<String, Option<UsdVal>>,
    pub(crate) children: Vec<UsdPrim>,
    pub(crate) variant_sets: BTreeMap<String, BTreeMap<String, UsdPrim>>,
}

/// Parsed root `.usda` stage.
#[derive(Clone, Debug, Default)]
pub(crate) struct UsdStage {
    pub(crate) meta: BTreeMap<String, UsdVal>,
    pub(crate) prims: Vec<UsdPrim>,
}

/// Parses `.usda` UTF-8 text into a [`UsdStage`] while enforcing `options.limits`.
pub(crate) fn parse_stage(text: &str, options: &ImportOptions) -> Result<UsdStage, CodecError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let max_array_elems = options
        .limits
        .max_vertices
        .max(options.limits.max_triangles)
        .saturating_mul(8)
        .max(64);
    let max_total_vals = max_array_elems.saturating_mul(16).clamp(1024, HARD_MAX_TOTAL_VALUES);

    let mut parser = Parser {
        lex: Lexer::new(text),
        peeked: None,
        depth: 0,
        max_depth: MAX_NESTING_DEPTH,
        max_array_elems,
        total_vals: 0,
        max_total_vals,
    };

    parser.parse_header()?;
    let mut stage = UsdStage::default();

    if parser.peek_is_punct('(')? {
        stage.meta = parser.parse_meta()?;
    }

    while let Some(tok) = parser.next_tok()? {
        match tok {
            Tok::Ident(kw) if matches!(kw.as_str(), "def" | "over" | "class") => {
                stage.prims.push(parser.parse_prim(kw)?);
            }
            Tok::Punct(';') => {}
            other => {
                return Err(parser.err(format!("unexpected top-level token {:?}", other)));
            }
        }
    }

    Ok(stage)
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Asset(String),
    Ref(String),
    Int(i64),
    Float(f64),
    Punct(char),
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Lexer { src, bytes: src.as_bytes(), pos: 0, line: 1 }
    }

    fn err(&self, msg: impl Into<String>) -> CodecError {
        CodecError::invalid_data(format!("usda:line:{}", self.line), msg)
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), CodecError> {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'\n' => {
                    self.pos += 1;
                    self.line += 1;
                }
                b'#' => {
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                b'/' if self.pos + 1 < self.bytes.len() && self.bytes[self.pos + 1] == b'*' => {
                    let start_line = self.line;
                    self.pos += 2;
                    let mut closed = false;
                    while self.pos + 1 < self.bytes.len() {
                        if self.bytes[self.pos] == b'\n' {
                            self.line += 1;
                        }
                        if self.bytes[self.pos] == b'*' && self.bytes[self.pos + 1] == b'/' {
                            self.pos += 2;
                            closed = true;
                            break;
                        }
                        self.pos += 1;
                    }
                    if !closed {
                        return Err(CodecError::invalid_data(
                            format!("usda:line:{start_line}"),
                            "unclosed block comment",
                        ));
                    }
                }
                _ => break,
            }
        }
        Ok(())
    }

    fn read_header_line(&mut self) -> Result<Option<String>, CodecError> {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'\n' => {
                    self.pos += 1;
                    self.line += 1;
                }
                _ => break,
            }
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'#' {
            let start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                self.pos += 1;
            }
            let s = self
                .src
                .get(start..self.pos)
                .ok_or_else(|| self.err("invalid UTF-8 in header"))?;
            return Ok(Some(s.trim_end().to_owned()));
        }
        Ok(None)
    }

    fn next_tok(&mut self) -> Result<Option<Tok>, CodecError> {
        self.skip_ws_and_comments()?;
        if self.pos >= self.bytes.len() {
            return Ok(None);
        }
        let b = self.bytes[self.pos];
        match b {
            b'"' | b'\'' => self.read_string(b).map(|s| Some(Tok::Str(s))),
            b'@' => self.read_delimited(b'@', "asset path").map(|s| Some(Tok::Asset(s))),
            b'<' => self.read_delimited(b'>', "path reference").map(|s| Some(Tok::Ref(s))),
            b'{' | b'}' | b'(' | b')' | b'[' | b']' | b'=' | b',' | b';' | b'.' => {
                self.pos += 1;
                Ok(Some(Tok::Punct(b as char)))
            }
            b'0'..=b'9' | b'-' | b'+' => self.read_number().map(Some),
            c if c.is_ascii_alphabetic() || c == b'_' => Ok(Some(self.read_ident())),
            _ => Err(self.err(format!("unexpected character 0x{b:02x}"))),
        }
    }

    fn read_delimited(&mut self, close: u8, kind: &str) -> Result<String, CodecError> {
        let start_line = self.line;
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c == close {
                let s = self
                    .src
                    .get(start..self.pos)
                    .ok_or_else(|| self.err(format!("invalid UTF-8 in {kind}")))?;
                self.pos += 1;
                return Ok(s.to_owned());
            }
            if c == b'\n' {
                return Err(CodecError::invalid_data(
                    format!("usda:line:{start_line}"),
                    format!("unterminated {kind}"),
                ));
            }
            self.pos += 1;
        }
        Err(CodecError::invalid_data(
            format!("usda:line:{start_line}"),
            format!("unterminated {kind}"),
        ))
    }

    fn read_string(&mut self, quote: u8) -> Result<String, CodecError> {
        let start_line = self.line;
        let triple = self.pos + 2 < self.bytes.len()
            && self.bytes[self.pos + 1] == quote
            && self.bytes[self.pos + 2] == quote;
        if triple {
            self.pos += 3;
        } else {
            self.pos += 1;
        }
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if triple {
                if c == quote
                    && self.pos + 2 < self.bytes.len()
                    && self.bytes[self.pos + 1] == quote
                    && self.bytes[self.pos + 2] == quote
                {
                    self.pos += 3;
                    return Ok(out);
                }
            } else if c == quote {
                self.pos += 1;
                return Ok(out);
            } else if c == b'\n' {
                return Err(CodecError::invalid_data(
                    format!("usda:line:{start_line}"),
                    "unterminated string literal",
                ));
            }

            if c == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err(CodecError::invalid_data(
                        format!("usda:line:{start_line}"),
                        "unterminated escape sequence",
                    ));
                }
                let esc = self.bytes[self.pos];
                if esc >= 0x80 {
                    let tail = self
                        .src
                        .get(self.pos..)
                        .ok_or_else(|| self.err("invalid UTF-8 inside escape sequence"))?;
                    let ch = tail.chars().next().ok_or_else(|| self.err("unexpected EOF in escape"))?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                } else {
                    self.pos += 1;
                    match esc {
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'\'' => out.push('\''),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'x' if self.pos + 2 <= self.bytes.len() => {
                            let hex = self
                                .src
                                .get(self.pos..self.pos + 2)
                                .ok_or_else(|| self.err("invalid hex escape"))?;
                            let byte = u8::from_str_radix(hex, 16)
                                .map_err(|_| self.err("invalid hex escape"))?;
                            out.push(byte as char);
                            self.pos += 2;
                        }
                        other => out.push(other as char),
                    }
                }
            } else if c < 0x80 {
                if c == b'\n' {
                    self.line += 1;
                }
                out.push(c as char);
                self.pos += 1;
            } else {
                // Multi-byte UTF-8 codepoint in O(1) directly from validated `src`.
                let tail = self
                    .src
                    .get(self.pos..)
                    .ok_or_else(|| self.err("invalid UTF-8 inside string"))?;
                let ch = tail.chars().next().ok_or_else(|| self.err("unexpected EOF in string"))?;
                if ch == '\n' {
                    self.line += 1;
                }
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(CodecError::invalid_data(
            format!("usda:line:{start_line}"),
            "unterminated string literal",
        ))
    }

    fn read_number(&mut self) -> Result<Tok, CodecError> {
        let start = self.pos;
        if matches!(self.bytes[self.pos], b'-' | b'+') {
            self.pos += 1;
        }
        let mut has_digits = false;
        let mut is_float = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            has_digits = true;
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            is_float = true;
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                has_digits = true;
                self.pos += 1;
            }
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            is_float = true;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'-' | b'+') {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(self.err("malformed numeric exponent"));
            }
        }
        if !has_digits {
            return Err(self.err("malformed number literal"));
        }
        let slice = self
            .src
            .get(start..self.pos)
            .ok_or_else(|| self.err("invalid UTF-8 in number"))?;
        if is_float {
            let v = slice.parse::<f64>().map_err(|_| self.err(format!("invalid float '{slice}'")))?;
            if !v.is_finite() {
                return Err(self.err(format!("non-finite float '{slice}'")));
            }
            Ok(Tok::Float(v))
        } else if let Ok(i) = slice.parse::<i64>() {
            Ok(Tok::Int(i))
        } else {
            let v = slice.parse::<f64>().map_err(|_| self.err(format!("invalid number '{slice}'")))?;
            if !v.is_finite() {
                return Err(self.err(format!("non-finite number '{slice}'")));
            }
            Ok(Tok::Float(v))
        }
    }

    fn read_ident(&mut self) -> Tok {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if c.is_ascii_alphanumeric() || c == b'_' || c == b':' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let s = self.src.get(start..self.pos).unwrap_or("");
        Tok::Ident(s.to_owned())
    }
}

struct Parser<'a> {
    lex: Lexer<'a>,
    peeked: Option<Tok>,
    depth: usize,
    max_depth: usize,
    max_array_elems: usize,
    total_vals: usize,
    max_total_vals: usize,
}

impl<'a> Parser<'a> {
    fn err(&self, msg: impl Into<String>) -> CodecError {
        self.lex.err(msg)
    }

    fn enter_depth(&mut self) -> Result<(), CodecError> {
        self.depth += 1;
        if self.depth > self.max_depth {
            return Err(CodecError::limit_exceeded(
                format!("usda:line:{}", self.lex.line),
                format!("nesting depth exceeds limit {}", self.max_depth),
            ));
        }
        Ok(())
    }

    fn exit_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn count_val(&mut self) -> Result<(), CodecError> {
        self.total_vals += 1;
        if self.total_vals > self.max_total_vals {
            return Err(CodecError::limit_exceeded(
                format!("usda:line:{}", self.lex.line),
                format!("parsed value count exceeds limit {}", self.max_total_vals),
            ));
        }
        Ok(())
    }

    fn next_tok(&mut self) -> Result<Option<Tok>, CodecError> {
        if let Some(t) = self.peeked.take() {
            Ok(Some(t))
        } else {
            self.lex.next_tok()
        }
    }

    fn peek_tok(&mut self) -> Result<Option<&Tok>, CodecError> {
        if self.peeked.is_none() {
            self.peeked = self.lex.next_tok()?;
        }
        Ok(self.peeked.as_ref())
    }

    fn peek_is_punct(&mut self, ch: char) -> Result<bool, CodecError> {
        Ok(matches!(self.peek_tok()?, Some(Tok::Punct(c)) if *c == ch))
    }

    fn expect_punct(&mut self, ch: char) -> Result<(), CodecError> {
        match self.next_tok()? {
            Some(Tok::Punct(c)) if c == ch => Ok(()),
            other => Err(self.err(format!("expected '{ch}', got {:?}", other))),
        }
    }

    fn parse_header(&mut self) -> Result<(), CodecError> {
        let Some(hdr) = self.lex.read_header_line()? else {
            return Err(self.err("missing '#usda 1.0' header"));
        };
        if !hdr.starts_with("#usda ") {
            return Err(self.err(format!("expected '#usda 1.0' header, got '{hdr}'")));
        }
        let ver = hdr["#usda ".len()..].trim();
        let Some((maj, min)) = ver.split_once('.') else {
            return Err(self.err(format!("invalid #usda version '{ver}'")));
        };
        if maj != "1" || min.is_empty() || !min.bytes().all(|b| b.is_ascii_digit()) {
            return Err(self.err(format!("unsupported #usda version '{ver}' (expected 1.x)")));
        }
        Ok(())
    }

    fn parse_meta(&mut self) -> Result<BTreeMap<String, UsdVal>, CodecError> {
        self.expect_punct('(')?;
        self.enter_depth()?;
        let mut map = BTreeMap::new();
        loop {
            match self.peek_tok()? {
                Some(Tok::Punct(')')) => {
                    self.next_tok()?;
                    break;
                }
                Some(Tok::Punct(';')) | Some(Tok::Punct(',')) => {
                    self.next_tok()?;
                }
                None => {
                    return Err(self.err("unclosed '(' metadata block"));
                }
                _ => {
                    let (key, val) = self.parse_kv_entry()?;
                    map.insert(key, val);
                }
            }
        }
        self.exit_depth();
        Ok(map)
    }

    fn parse_dict(&mut self) -> Result<BTreeMap<String, UsdVal>, CodecError> {
        self.expect_punct('{')?;
        self.enter_depth()?;
        let mut map = BTreeMap::new();
        loop {
            match self.peek_tok()? {
                Some(Tok::Punct('}')) => {
                    self.next_tok()?;
                    break;
                }
                Some(Tok::Punct(';')) | Some(Tok::Punct(',')) => {
                    self.next_tok()?;
                }
                None => {
                    return Err(self.err("unclosed '{' dictionary"));
                }
                _ => {
                    let (key, val) = self.parse_kv_entry()?;
                    map.insert(key, val);
                }
            }
        }
        self.exit_depth();
        Ok(map)
    }

    fn parse_kv_entry(&mut self) -> Result<(String, UsdVal), CodecError> {
        // Consume optional qualifier/type tokens before `key = value` (e.g. `prepend variantSets = ...`).
        let mut words: Vec<String> = Vec::new();
        loop {
            match self.next_tok()? {
                Some(Tok::Ident(s)) | Some(Tok::Str(s)) => {
                    words.push(s);
                    if self.peek_is_punct('[')? {
                        // Array type suffix like `string[]`.
                        self.next_tok()?;
                        self.expect_punct(']')?;
                    }
                    if self.peek_is_punct('=')? {
                        self.next_tok()?;
                        break;
                    }
                }
                Some(Tok::Punct('=')) => break,
                other => {
                    return Err(self.err(format!("expected key name or '=', got {:?}", other)));
                }
            }
        }
        let key = words.pop().ok_or_else(|| self.err("missing key name before '='"))?;
        let val = self.parse_value()?;
        Ok((key, val))
    }

    fn parse_value(&mut self) -> Result<UsdVal, CodecError> {
        self.count_val()?;
        let tok = self.next_tok()?.ok_or_else(|| self.err("unexpected EOF while parsing value"))?;
        match tok {
            Tok::Ident(ref s) if s == "true" => Ok(UsdVal::Bool(true)),
            Tok::Ident(ref s) if s == "false" => Ok(UsdVal::Bool(false)),
            Tok::Ident(s) => Ok(UsdVal::Ident(s)),
            Tok::Str(s) => Ok(UsdVal::Str(s)),
            Tok::Asset(s) => Ok(UsdVal::Asset(s)),
            Tok::Ref(s) => Ok(UsdVal::Ref(s)),
            Tok::Int(i) => Ok(UsdVal::Int(i)),
            Tok::Float(f) => Ok(UsdVal::Float(f)),
            Tok::Punct('{') => {
                self.peeked = Some(Tok::Punct('{'));
                Ok(UsdVal::Dict(self.parse_dict()?))
            }
            Tok::Punct('[') => self.parse_array(),
            Tok::Punct('(') => self.parse_tuple(),
            other => Err(self.err(format!("unexpected token in value: {:?}", other))),
        }
    }

    fn parse_array(&mut self) -> Result<UsdVal, CodecError> {
        self.enter_depth()?;
        let mut items = Vec::new();
        loop {
            match self.peek_tok()? {
                Some(Tok::Punct(']')) => {
                    self.next_tok()?;
                    break;
                }
                Some(Tok::Punct(',')) => {
                    self.next_tok()?;
                }
                None => {
                    return Err(self.err("unclosed '[' array literal"));
                }
                _ => {
                    if items.len() >= self.max_array_elems {
                        return Err(CodecError::limit_exceeded(
                            format!("usda:line:{}", self.lex.line),
                            format!("array length exceeds limit {}", self.max_array_elems),
                        ));
                    }
                    items.push(self.parse_value()?);
                }
            }
        }
        self.exit_depth();
        Ok(UsdVal::Array(items))
    }

    fn parse_tuple(&mut self) -> Result<UsdVal, CodecError> {
        self.enter_depth()?;
        let mut items = Vec::new();
        loop {
            match self.peek_tok()? {
                Some(Tok::Punct(')')) => {
                    self.next_tok()?;
                    break;
                }
                Some(Tok::Punct(',')) => {
                    self.next_tok()?;
                }
                None => {
                    return Err(self.err("unclosed '(' tuple literal"));
                }
                _ => {
                    if items.len() >= self.max_array_elems {
                        return Err(CodecError::limit_exceeded(
                            format!("usda:line:{}", self.lex.line),
                            format!("tuple length exceeds limit {}", self.max_array_elems),
                        ));
                    }
                    items.push(self.parse_value()?);
                }
            }
        }
        self.exit_depth();
        Ok(UsdVal::Tuple(items))
    }

    fn parse_prim(&mut self, specifier: String) -> Result<UsdPrim, CodecError> {
        self.enter_depth()?;
        let mut prim = UsdPrim { specifier, ..UsdPrim::default() };

        // Optional type name followed by prim name (e.g. `def Xform "Root"` or `over "Materials"`).
        let first = self
            .next_tok()?
            .ok_or_else(|| self.err("expected prim type or name after def/over/class"))?;
        match first {
            Tok::Str(n) => {
                prim.name = n;
            }
            Tok::Ident(t) => match self.peek_tok()? {
                Some(Tok::Str(_)) | Some(Tok::Ident(_)) => {
                    let next = self.next_tok()?.expect("peeked");
                    prim.type_name = t;
                    prim.name = match next {
                        Tok::Str(n) | Tok::Ident(n) => n,
                        _ => unreachable!(),
                    };
                }
                _ => {
                    prim.name = t;
                }
            },
            other => return Err(self.err(format!("expected prim name, got {:?}", other))),
        }

        if self.peek_is_punct('(')? {
            prim.meta = self.parse_meta()?;
        }

        self.expect_punct('{')?;
        loop {
            match self.peek_tok()? {
                Some(Tok::Punct('}')) => {
                    self.next_tok()?;
                    break;
                }
                Some(Tok::Punct(';')) => {
                    self.next_tok()?;
                }
                None => {
                    return Err(self.err(format!("unclosed prim '{}'", prim.name)));
                }
                Some(Tok::Ident(kw)) if matches!(kw.as_str(), "def" | "over" | "class") => {
                    let kw = match self.next_tok()? {
                        Some(Tok::Ident(k)) => k,
                        _ => unreachable!(),
                    };
                    prim.children.push(self.parse_prim(kw)?);
                }
                Some(Tok::Ident(kw)) if kw == "variantSet" => {
                    self.next_tok()?;
                    let (vs_name, variants) = self.parse_variant_set()?;
                    prim.variant_sets.insert(vs_name, variants);
                }
                _ => {
                    self.parse_property_into(&mut prim)?;
                }
            }
        }
        self.exit_depth();
        Ok(prim)
    }

    fn parse_variant_set(&mut self) -> Result<(String, BTreeMap<String, UsdPrim>), CodecError> {
        let name = match self.next_tok()? {
            Some(Tok::Str(s)) | Some(Tok::Ident(s)) => s,
            other => return Err(self.err(format!("expected variantSet name, got {:?}", other))),
        };
        self.expect_punct('=')?;
        self.expect_punct('{')?;
        self.enter_depth()?;
        let mut variants = BTreeMap::new();
        loop {
            match self.peek_tok()? {
                Some(Tok::Punct('}')) => {
                    self.next_tok()?;
                    break;
                }
                Some(Tok::Punct(';')) => {
                    self.next_tok()?;
                }
                None => return Err(self.err(format!("unclosed variantSet '{name}'"))),
                _ => {
                    let vname = match self.next_tok()? {
                        Some(Tok::Str(s)) | Some(Tok::Ident(s)) => s,
                        other => {
                            return Err(self.err(format!("expected variant name, got {:?}", other)));
                        }
                    };
                    let mut vprim = UsdPrim {
                        specifier: "variant".to_owned(),
                        name: vname.clone(),
                        ..UsdPrim::default()
                    };
                    if self.peek_is_punct('(')? {
                        vprim.meta = self.parse_meta()?;
                    }
                    self.expect_punct('{')?;
                    self.enter_depth()?;
                    loop {
                        match self.peek_tok()? {
                            Some(Tok::Punct('}')) => {
                                self.next_tok()?;
                                break;
                            }
                            Some(Tok::Punct(';')) => {
                                self.next_tok()?;
                            }
                            None => return Err(self.err(format!("unclosed variant '{vname}'"))),
                            Some(Tok::Ident(kw))
                                if matches!(kw.as_str(), "def" | "over" | "class") =>
                            {
                                let kw = match self.next_tok()? {
                                    Some(Tok::Ident(k)) => k,
                                    _ => unreachable!(),
                                };
                                vprim.children.push(self.parse_prim(kw)?);
                            }
                            _ => self.parse_property_into(&mut vprim)?,
                        }
                    }
                    self.exit_depth();
                    variants.insert(vname, vprim);
                }
            }
        }
        self.exit_depth();
        Ok((name, variants))
    }

    fn parse_property_into(&mut self, prim: &mut UsdPrim) -> Result<(), CodecError> {
        let mut words: Vec<String> = Vec::new();
        loop {
            match self.next_tok()? {
                Some(Tok::Ident(w)) => {
                    words.push(w);
                    if self.peek_is_punct('[')? {
                        self.next_tok()?;
                        self.expect_punct(']')?;
                    }
                    if self.peek_is_punct('.')? {
                        // Property suffix such as `.connect`.
                        self.next_tok()?;
                        if let Some(Tok::Ident(sfx)) = self.next_tok()? {
                            if let Some(last) = words.last_mut() {
                                last.push('.');
                                last.push_str(&sfx);
                            }
                        } else {
                            return Err(self.err("expected identifier after '.' in property name"));
                        }
                    }
                    if self.peek_is_punct('=')? || self.peek_is_punct('(')? {
                        break;
                    }
                    // Bare declaration without assignment (e.g. `token outputs:surface`).
                    if matches!(
                        self.peek_tok()?,
                        Some(Tok::Punct('}'))
                            | Some(Tok::Punct(';'))
                            | None
                    ) {
                        break;
                    }
                    // Next line starts a new statement if it's a prim keyword or qualifier.
                    if let Some(Tok::Ident(nxt)) = self.peek_tok()? {
                        if matches!(
                            nxt.as_str(),
                            "def"
                                | "over"
                                | "class"
                                | "variantSet"
                                | "custom"
                                | "uniform"
                                | "varying"
                                | "rel"
                                | "prepend"
                                | "append"
                                | "token"
                                | "float"
                                | "float2"
                                | "float3"
                                | "float4"
                                | "double"
                                | "double2"
                                | "double3"
                                | "int"
                                | "int64"
                                | "bool"
                                | "string"
                                | "asset"
                                | "color3f"
                                | "normal3f"
                                | "point3f"
                                | "texCoord2f"
                                | "quatf"
                                | "matrix4d"
                                | "dictionary"
                        ) && words.len() >= 2
                        {
                            break;
                        }
                    }
                }
                other => return Err(self.err(format!("unexpected token in property: {:?}", other))),
            }
        }

        let prop_name = words.pop().ok_or_else(|| self.err("missing property name"))?;
        let val = if self.peek_is_punct('=')? {
            self.next_tok()?;
            Some(self.parse_value()?)
        } else {
            None
        };
        if self.peek_is_punct('(')? {
            let _ = self.parse_meta()?;
        }
        prim.props.insert(prop_name, val);
        Ok(())
    }
}
