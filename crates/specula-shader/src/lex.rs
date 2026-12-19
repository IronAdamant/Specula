//! Lexer for `.spesh` (Specula Shader Language — Rust-native syntax).

use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};

/// Maximum source size accepted by the lexer (4 MiB — guards hostile input).
pub const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum token count in a single file.
pub const MAX_TOKENS: usize = 250_000;
/// Maximum identifier byte length (guards SPIR-V `OpName` u16 word-count limit).
pub const MAX_IDENT_BYTES: usize = 256;

/// Lexical token kind.
#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    // Keywords
    Fn,
    Let,
    Mut,
    Struct,
    Const,
    Use,
    Feature,
    Uniform,
    If,
    Else,
    For,
    In,
    While,
    Loop,
    Break,
    Continue,
    Return,
    Discard,
    As,
    True,
    False,

    // Identifiers and literals
    Ident(String),
    IntLit(i64),
    UintLit(u64),
    FloatLit(f32),

    // Delimiters
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Hash,

    // Punctuation & operators
    Comma,
    Semi,
    Colon,
    ColonColon,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Tilde,
    Amp,
    Pipe,
    Caret,
    Shl,
    Shr,
    AmpAmp,
    PipePipe,
    Eq,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,

    Eof,
}

/// One token with its source span.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Tokenizes `src` (named `file`) into a deterministic token stream terminated by `Eof`.
pub fn lex(file: &str, src: &str) -> Result<Vec<Token>, ShaderError> {
    if src.len() > MAX_SOURCE_BYTES {
        return Err(ShaderError::single(Diagnostic::new(
            ErrorCode::LimitExceeded,
            Span::synthetic(file),
            format!("shader source exceeds {} bytes ({} bytes)", MAX_SOURCE_BYTES, src.len()),
        )));
    }
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut out = Vec::new();
    let mut errors = Vec::new();

    let advance = |i: &mut usize, line: &mut u32, col: &mut u32| -> u8 {
        let b = bytes[*i];
        *i += 1;
        if b == b'\n' {
            *line += 1;
            *col = 1;
        } else {
            *col += 1;
        }
        b
    };

    while i < bytes.len() {
        if out.len() >= MAX_TOKENS {
            errors.push(Diagnostic::new(
                ErrorCode::LimitExceeded,
                Span::new(file, i, 1, line, col),
                format!("shader exceeds token limit ({MAX_TOKENS})"),
            ));
            break;
        }
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            advance(&mut i, &mut line, &mut col);
            continue;
        }
        // Line comment `// ...`
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                advance(&mut i, &mut line, &mut col);
            }
            continue;
        }
        // Block comment `/* ... */` (supports nesting, as in Rust)
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start_off = i;
            let start_line = line;
            let start_col = col;
            advance(&mut i, &mut line, &mut col);
            advance(&mut i, &mut line, &mut col);
            let mut depth = 1u32;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    advance(&mut i, &mut line, &mut col);
                    advance(&mut i, &mut line, &mut col);
                    depth += 1;
                } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    advance(&mut i, &mut line, &mut col);
                    advance(&mut i, &mut line, &mut col);
                    depth -= 1;
                } else {
                    advance(&mut i, &mut line, &mut col);
                }
            }
            if depth > 0 {
                errors.push(Diagnostic::new(
                    ErrorCode::Lex,
                    Span::new(file, start_off, i - start_off, start_line, start_col),
                    "unterminated block comment",
                ));
            }
            continue;
        }

        let start = i;
        let sline = line;
        let scol = col;

        // Identifier or keyword
        if b.is_ascii_alphabetic() || b == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                advance(&mut i, &mut line, &mut col);
            }
            let text = &src[start..i];
            if text.len() > MAX_IDENT_BYTES {
                errors.push(Diagnostic::new(
                    ErrorCode::LimitExceeded,
                    Span::new(file, start, i - start, sline, scol),
                    format!("identifier length {} exceeds limit ({MAX_IDENT_BYTES})", text.len()),
                ));
                continue;
            }
            let kind = match text {
                "fn" => TokenKind::Fn,
                "let" => TokenKind::Let,
                "mut" => TokenKind::Mut,
                "struct" => TokenKind::Struct,
                "const" => TokenKind::Const,
                "use" => TokenKind::Use,
                "feature" => TokenKind::Feature,
                "uniform" => TokenKind::Uniform,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "for" => TokenKind::For,
                "in" => TokenKind::In,
                "while" => TokenKind::While,
                "loop" => TokenKind::Loop,
                "break" => TokenKind::Break,
                "continue" => TokenKind::Continue,
                "return" => TokenKind::Return,
                "discard" => TokenKind::Discard,
                "as" => TokenKind::As,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                _ => TokenKind::Ident(text.to_owned()),
            };
            out.push(Token { kind, span: Span::new(file, start, i - start, sline, scol) });
            continue;
        }

        // Numeric literal (hex int, decimal int/uint, or float)
        if b.is_ascii_digit() {
            if b == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
                advance(&mut i, &mut line, &mut col);
                advance(&mut i, &mut line, &mut col);
                let hex_start = i;
                while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                    advance(&mut i, &mut line, &mut col);
                }
                let digits: String = src[hex_start..i].chars().filter(|&c| c != '_').collect();
                let mut is_uint = false;
                let mut is_int = false;
                if i < bytes.len() && (bytes[i] == b'u' || bytes[i] == b'U') {
                    advance(&mut i, &mut line, &mut col);
                    if src[i..].starts_with("32") {
                        advance(&mut i, &mut line, &mut col);
                        advance(&mut i, &mut line, &mut col);
                    }
                    is_uint = true;
                } else if i < bytes.len() && (bytes[i] == b'i' || bytes[i] == b'I') {
                    advance(&mut i, &mut line, &mut col);
                    if src[i..].starts_with("32") {
                        advance(&mut i, &mut line, &mut col);
                        advance(&mut i, &mut line, &mut col);
                    }
                    is_int = true;
                }
                let span = Span::new(file, start, i - start, sline, scol);
                match u64::from_str_radix(&digits, 16) {
                    Ok(v) if is_uint && v <= u32::MAX as u64 => {
                        out.push(Token { kind: TokenKind::UintLit(v), span });
                    }
                    Ok(v) if is_int && v <= (i32::MAX as u64) + 1 => {
                        out.push(Token { kind: TokenKind::IntLit(v as i64), span });
                    }
                    Ok(v) if !is_uint && !is_int && v <= i32::MAX as u64 => {
                        out.push(Token { kind: TokenKind::IntLit(v as i64), span });
                    }
                    Ok(v) if !is_uint && !is_int && v <= u32::MAX as u64 => {
                        out.push(Token { kind: TokenKind::UintLit(v), span });
                    }
                    _ => errors.push(Diagnostic::new(
                        ErrorCode::Lex,
                        span,
                        format!("invalid hex literal '{}'", &src[start..i]),
                    )),
                }
                continue;
            }

            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                advance(&mut i, &mut line, &mut col);
            }
            let mut is_float = false;
            // Only treat `.` as decimal point when not `..` and followed by digit (not method/swizzle).
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                is_float = true;
                advance(&mut i, &mut line, &mut col);
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    advance(&mut i, &mut line, &mut col);
                }
            }
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                is_float = true;
                advance(&mut i, &mut line, &mut col);
                if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                    advance(&mut i, &mut line, &mut col);
                }
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    advance(&mut i, &mut line, &mut col);
                }
            }
            let num_end = i;
            let mut suffix = "";
            if i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                let suf_start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    advance(&mut i, &mut line, &mut col);
                }
                suffix = &src[suf_start..i];
            }
            let clean: String = src[start..num_end].chars().filter(|&c| c != '_').collect();
            let span = Span::new(file, start, i - start, sline, scol);
            if is_float || matches!(suffix, "f" | "f32") {
                if !matches!(suffix, "" | "f" | "f32") {
                    errors.push(Diagnostic::new(
                        ErrorCode::Lex,
                        span,
                        format!("unknown float suffix '{suffix}'"),
                    ));
                } else {
                    match clean.parse::<f32>() {
                        Ok(v) if v.is_finite() => out.push(Token { kind: TokenKind::FloatLit(v), span }),
                        _ => errors.push(Diagnostic::new(
                            ErrorCode::Lex,
                            span,
                            format!("invalid float literal '{}'", &src[start..i]),
                        )),
                    }
                }
            } else if matches!(suffix, "u" | "u32") {
                match clean.parse::<u64>() {
                    Ok(v) if v <= u32::MAX as u64 => out.push(Token { kind: TokenKind::UintLit(v), span }),
                    _ => errors.push(Diagnostic::new(
                        ErrorCode::Lex,
                        span,
                        format!("uint literal out of u32 range: '{}'", &src[start..i]),
                    )),
                }
            } else if matches!(suffix, "" | "i" | "i32") {
                match clean.parse::<i64>() {
                    Ok(v) if v <= (i32::MAX as i64) + 1 => out.push(Token { kind: TokenKind::IntLit(v), span }),
                    _ => errors.push(Diagnostic::new(
                        ErrorCode::Lex,
                        span,
                        format!("int literal out of i32 range: '{}'", &src[start..i]),
                    )),
                }
            } else {
                errors.push(Diagnostic::new(
                    ErrorCode::Lex,
                    span,
                    format!("unknown numeric suffix '{suffix}'"),
                ));
            }
            continue;
        }

        // Multi-char and single-char operators
        let rest = &src[i..];
        let matched: Option<(&str, TokenKind)> = if rest.starts_with("..=") {
            Some(("..=", TokenKind::DotDotEq))
        } else if rest.starts_with("<<=") {
            Some(("<<=", TokenKind::ShlEq))
        } else if rest.starts_with(">>=") {
            Some((">>=", TokenKind::ShrEq))
        } else if rest.starts_with("::") {
            Some(("::", TokenKind::ColonColon))
        } else if rest.starts_with("..") {
            Some(("..", TokenKind::DotDot))
        } else if rest.starts_with("->") {
            Some(("->", TokenKind::Arrow))
        } else if rest.starts_with("&&") {
            Some(("&&", TokenKind::AmpAmp))
        } else if rest.starts_with("||") {
            Some(("||", TokenKind::PipePipe))
        } else if rest.starts_with("==") {
            Some(("==", TokenKind::EqEq))
        } else if rest.starts_with("!=") {
            Some(("!=", TokenKind::BangEq))
        } else if rest.starts_with("<=") {
            Some(("<=", TokenKind::LtEq))
        } else if rest.starts_with(">=") {
            Some((">=", TokenKind::GtEq))
        } else if rest.starts_with("<<") {
            Some(("<<", TokenKind::Shl))
        } else if rest.starts_with(">>") {
            Some((">>", TokenKind::Shr))
        } else if rest.starts_with("+=") {
            Some(("+=", TokenKind::PlusEq))
        } else if rest.starts_with("-=") {
            Some(("-=", TokenKind::MinusEq))
        } else if rest.starts_with("*=") {
            Some(("*=", TokenKind::StarEq))
        } else if rest.starts_with("/=") {
            Some(("/=", TokenKind::SlashEq))
        } else if rest.starts_with("%=") {
            Some(("%=", TokenKind::PercentEq))
        } else if rest.starts_with("&=") {
            Some(("&=", TokenKind::AmpEq))
        } else if rest.starts_with("|=") {
            Some(("|=", TokenKind::PipeEq))
        } else if rest.starts_with("^=") {
            Some(("^=", TokenKind::CaretEq))
        } else {
            let single = match b {
                b'(' => Some(TokenKind::LParen),
                b')' => Some(TokenKind::RParen),
                b'{' => Some(TokenKind::LBrace),
                b'}' => Some(TokenKind::RBrace),
                b'[' => Some(TokenKind::LBracket),
                b']' => Some(TokenKind::RBracket),
                b'#' => Some(TokenKind::Hash),
                b',' => Some(TokenKind::Comma),
                b';' => Some(TokenKind::Semi),
                b':' => Some(TokenKind::Colon),
                b'.' => Some(TokenKind::Dot),
                b'+' => Some(TokenKind::Plus),
                b'-' => Some(TokenKind::Minus),
                b'*' => Some(TokenKind::Star),
                b'/' => Some(TokenKind::Slash),
                b'%' => Some(TokenKind::Percent),
                b'!' => Some(TokenKind::Bang),
                b'~' => Some(TokenKind::Tilde),
                b'&' => Some(TokenKind::Amp),
                b'|' => Some(TokenKind::Pipe),
                b'^' => Some(TokenKind::Caret),
                b'=' => Some(TokenKind::Eq),
                b'<' => Some(TokenKind::Lt),
                b'>' => Some(TokenKind::Gt),
                _ => None,
            };
            single.map(|k| (&src[i..i + 1], k))
        };

        if let Some((tok_str, kind)) = matched {
            for _ in 0..tok_str.len() {
                advance(&mut i, &mut line, &mut col);
            }
            out.push(Token { kind, span: Span::new(file, start, tok_str.len(), sline, scol) });
        } else {
            let ch = src[i..].chars().next().unwrap_or('?');
            let len = ch.len_utf8();
            for _ in 0..len {
                advance(&mut i, &mut line, &mut col);
            }
            errors.push(Diagnostic::new(
                ErrorCode::Lex,
                Span::new(file, start, len, sline, scol),
                format!("unexpected character '{ch}'"),
            ));
        }
    }

    if !errors.is_empty() {
        return Err(ShaderError::many(errors));
    }
    out.push(Token { kind: TokenKind::Eof, span: Span::new(file, i, 0, line, col) });
    Ok(out)
}
