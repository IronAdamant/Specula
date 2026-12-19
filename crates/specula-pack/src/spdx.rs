//! Embedded standard SPDX licence identifier list and expression validator.
//!
//! Accepts standard SPDX identifiers, `LicenseRef-[A-Za-z0-9.-]+` custom references, optional
//! `+` ("or later") and `WITH <exception>` clauses, and parenthesised `OR` / `AND` expressions.

use std::fmt;

/// Strictly ASCII-sorted table of common standard SPDX licence identifiers.
pub const STANDARD_SPDX_IDS: &[&str] = &[
    "0BSD",
    "AGPL-3.0-only",
    "AGPL-3.0-or-later",
    "Apache-2.0",
    "Artistic-2.0",
    "BSD-2-Clause",
    "BSD-2-Clause-Patent",
    "BSD-3-Clause",
    "BSD-4-Clause",
    "BSL-1.0",
    "BlueOak-1.0.0",
    "CC-BY-3.0",
    "CC-BY-4.0",
    "CC-BY-NC-3.0",
    "CC-BY-NC-4.0",
    "CC-BY-NC-ND-3.0",
    "CC-BY-NC-ND-4.0",
    "CC-BY-NC-SA-3.0",
    "CC-BY-NC-SA-4.0",
    "CC-BY-ND-3.0",
    "CC-BY-ND-4.0",
    "CC-BY-SA-3.0",
    "CC-BY-SA-4.0",
    "CC0-1.0",
    "CDDL-1.0",
    "CDDL-1.1",
    "CECILL-2.1",
    "EPL-1.0",
    "EPL-2.0",
    "EUPL-1.2",
    "FTL",
    "GFDL-1.3-only",
    "GFDL-1.3-or-later",
    "GPL-2.0-only",
    "GPL-2.0-or-later",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "ISC",
    "LGPL-2.1-only",
    "LGPL-2.1-or-later",
    "LGPL-3.0-only",
    "LGPL-3.0-or-later",
    "Libpng",
    "MIT",
    "MIT-0",
    "MIT-CMU",
    "MPL-1.1",
    "MPL-2.0",
    "MS-PL",
    "MS-RL",
    "NCSA",
    "OFL-1.0",
    "OFL-1.1",
    "OFL-1.1-RFN",
    "OFL-1.1-no-RFN",
    "OSL-3.0",
    "PostgreSQL",
    "Python-2.0",
    "UPL-1.0",
    "Unlicense",
    "WTFPL",
    "X11",
    "ZPL-2.1",
    "Zlib",
];

/// Strictly ASCII-sorted table of common standard SPDX licence exceptions (for `WITH`).
pub const STANDARD_SPDX_EXCEPTIONS: &[&str] = &[
    "Classpath-exception-2.0",
    "Font-exception-2.0",
    "GCC-exception-3.1",
    "LLVM-exception",
    "OpenSSL-exception",
];

/// Maximum parenthesis nesting depth permitted in an SPDX expression.
pub const MAX_SPDX_DEPTH: usize = 32;

/// Structured error from parsing or validating an SPDX expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpdxError {
    pub expr: String,
    pub token: Option<String>,
    pub message: String,
}

impl fmt::Display for SpdxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.token {
            Some(tok) => write!(f, "invalid SPDX expression {:?} at {:?}: {}", self.expr, tok, self.message),
            None => write!(f, "invalid SPDX expression {:?}: {}", self.expr, self.message),
        }
    }
}

impl std::error::Error for SpdxError {}

/// True when `id` is in the embedded standard SPDX list.
pub fn is_standard_spdx_id(id: &str) -> bool {
    STANDARD_SPDX_IDS.binary_search(&id).is_ok()
}

/// True when `id` matches `LicenseRef-[A-Za-z0-9.-]+`.
pub fn is_valid_license_ref(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("LicenseRef-") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

/// Validate an SPDX licence expression (`ID`, `LicenseRef-...`, `A OR B`, `A AND B`, parens, `WITH`).
pub fn validate_spdx_expression(expr: &str) -> Result<(), SpdxError> {
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return Err(SpdxError {
            expr: expr.to_owned(),
            token: None,
            message: "SPDX expression must not be empty".into(),
        });
    }
    let mut parser = Parser {
        expr,
        tokens: &tokens,
        pos: 0,
        depth: 0,
    };
    parser.parse_expr()?;
    if let Some(extra) = parser.peek() {
        return Err(SpdxError {
            expr: expr.to_owned(),
            token: Some(extra.as_str().to_owned()),
            message: "unexpected trailing token (missing OR/AND operator?)".into(),
        });
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    LParen,
    RParen,
    Word(String),
}

impl Token {
    fn as_str(&self) -> &str {
        match self {
            Token::LParen => "(",
            Token::RParen => ")",
            Token::Word(s) => s,
        }
    }
}

fn tokenize(expr: &str) -> Result<Vec<Token>, SpdxError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in expr.chars() {
        if ch.is_ascii_whitespace() {
            if !current.is_empty() {
                tokens.push(Token::Word(std::mem::take(&mut current)));
            }
        } else if ch == '(' {
            if !current.is_empty() {
                tokens.push(Token::Word(std::mem::take(&mut current)));
            }
            tokens.push(Token::LParen);
        } else if ch == ')' {
            if !current.is_empty() {
                tokens.push(Token::Word(std::mem::take(&mut current)));
            }
            tokens.push(Token::RParen);
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '+') {
            current.push(ch);
        } else {
            return Err(SpdxError {
                expr: expr.to_owned(),
                token: Some(ch.to_string()),
                message: "unexpected character in SPDX expression".into(),
            });
        }
    }
    if !current.is_empty() {
        tokens.push(Token::Word(current));
    }
    Ok(tokens)
}

struct Parser<'a> {
    expr: &'a str,
    tokens: &'a [Token],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn err(&self, token: Option<&str>, message: impl Into<String>) -> SpdxError {
        SpdxError {
            expr: self.expr.to_owned(),
            token: token.map(str::to_owned),
            message: message.into(),
        }
    }

    fn parse_expr(&mut self) -> Result<(), SpdxError> {
        self.parse_term()?;
        while let Some(Token::Word(op)) = self.peek() {
            if op == "OR" || op == "AND" {
                self.pos += 1;
                self.parse_term()?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn parse_term(&mut self) -> Result<(), SpdxError> {
        match self.next() {
            None => Err(self.err(None, "expected licence identifier or '('")),
            Some(Token::LParen) => {
                if self.depth >= MAX_SPDX_DEPTH {
                    return Err(self.err(
                        Some("("),
                        format!("SPDX parenthesis nesting depth exceeds limit {MAX_SPDX_DEPTH}"),
                    ));
                }
                self.depth += 1;
                let res = self.parse_expr();
                self.depth -= 1;
                res?;
                match self.next() {
                    Some(Token::RParen) => Ok(()),
                    other => Err(self.err(other.map(Token::as_str), "expected closing ')'")),
                }
            }
            Some(Token::RParen) => Err(self.err(Some(")"), "unexpected ')'")),
            Some(Token::Word(word)) => {
                if matches!(word.as_str(), "OR" | "AND" | "WITH") {
                    return Err(self.err(Some(word), "expected licence identifier, found operator"));
                }
                self.validate_license_atom(word)?;
                if let Some(Token::Word(next)) = self.peek() {
                    if next == "WITH" {
                        self.pos += 1;
                        match self.next() {
                            Some(Token::Word(exc)) if STANDARD_SPDX_EXCEPTIONS.binary_search(&exc.as_str()).is_ok() => {}
                            other => {
                                return Err(self.err(
                                    other.map(Token::as_str),
                                    "expected standard SPDX exception identifier after WITH",
                                ));
                            }
                        }
                    }
                }
                Ok(())
            }
        }
    }

    fn validate_license_atom(&self, word: &str) -> Result<(), SpdxError> {
        if is_valid_license_ref(word) {
            return Ok(());
        }
        let base = word.strip_suffix('+').unwrap_or(word);
        if is_standard_spdx_id(base) {
            return Ok(());
        }
        Err(self.err(
            Some(word),
            "unknown SPDX licence identifier (use a standard SPDX ID or LicenseRef-[A-Za-z0-9.-]+)",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tables_are_strictly_sorted() {
        for pair in STANDARD_SPDX_IDS.windows(2) {
            assert!(pair[0] < pair[1], "STANDARD_SPDX_IDS unsorted or duplicate: {:?}", pair);
        }
        for pair in STANDARD_SPDX_EXCEPTIONS.windows(2) {
            assert!(pair[0] < pair[1], "STANDARD_SPDX_EXCEPTIONS unsorted or duplicate: {:?}", pair);
        }
    }

    #[test]
    fn accepts_valid_spdx_expressions() {
        for ok in [
            "MIT",
            "Apache-2.0",
            "MIT OR Apache-2.0",
            "CC-BY-4.0 AND MIT",
            "(MIT OR Apache-2.0) AND CC0-1.0",
            "LicenseRef-Specula-Proprietary-1.0",
            "MIT OR LicenseRef-Custom.Asset-2",
            "Apache-2.0 WITH LLVM-exception",
            "GPL-2.0-only+",
            "OFL-1.1",
        ] {
            assert!(validate_spdx_expression(ok).is_ok(), "should accept {ok:?}");
        }
    }

    #[test]
    fn rejects_invalid_spdx_expressions() {
        for bad in [
            "",
            "   ",
            "UNKNOWN-1.0",
            "Proprietary",
            "LicenseRef-",
            "LicenseRef-bad_underscore",
            "MIT or Apache-2.0",
            "MIT Apache-2.0",
            "MIT OR",
            "OR MIT",
            "(MIT OR Apache-2.0",
            "MIT OR Apache-2.0)",
            "()",
            "Apache-2.0 WITH NotAnException",
            "LicenseRef-Custom+",
        ] {
            assert!(validate_spdx_expression(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn rejects_excessive_parenthesis_nesting_without_stack_overflow() {
        let mut deep = String::new();
        for _ in 0..4_000 {
            deep.push('(');
        }
        deep.push_str("MIT");
        for _ in 0..4_000 {
            deep.push(')');
        }
        let err = validate_spdx_expression(&deep).unwrap_err();
        assert!(err.message.contains("nesting depth"), "{err}");

        // Exactly MAX_SPDX_DEPTH levels is still accepted.
        let mut ok = String::new();
        for _ in 0..MAX_SPDX_DEPTH {
            ok.push('(');
        }
        ok.push_str("MIT");
        for _ in 0..MAX_SPDX_DEPTH {
            ok.push(')');
        }
        assert!(validate_spdx_expression(&ok).is_ok());
    }
}
