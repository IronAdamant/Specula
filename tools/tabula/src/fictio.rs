//! Fictio: MakeHuman's raw material read in our own Rust (the base mesh, its vertex groups, the
//! shape targets, the macro rule, the default rig and the tape measures), and an adult reference
//! body made from slider numbers, every vertex at its MakeHuman index.
//!
//! The material is CC0 and lives outside this repository: every reader takes its path at run
//! time, and nothing here names where it is. Every reader has limits on what it will read and
//! answers a refusal as an [`Error`] with a code and the numbers behind it (AGENTS rule 5).
//!
//! Adults only: a body whose age slider is under 0.5 (25 years on MakeHuman's scale) is refused
//! ([`mixtura::AGE_ADULT`]), and the helper geometry of the base mesh (joint cubes, the skirt,
//! tights, hair, teeth, tongue, eyes and the `helper-genital` group) is read for the joints and
//! left out of every figure.

pub mod articuli;
pub mod crudum;
pub mod gzip;
pub mod mixtura;
pub mod obj;
pub mod scopus;
pub mod taeniae;
#[cfg(test)]
pub(crate) mod verum;

use specula_core::json::Json;

/// Why something was not read or not made: a code, the words, and the numbers behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
    pub numbers: Vec<(&'static str, f64)>,
}

impl Error {
    pub fn new(code: &'static str, message: impl Into<String>, numbers: &[(&'static str, f64)]) -> Error {
        Error { code, message: message.into(), numbers: numbers.to_vec() }
    }
    /// The same refusal, its words led by `what` (a file's name, a line).
    pub fn within(mut self, what: &str) -> Error {
        self.message = format!("{what}: {}", self.message);
        self
    }
    /// The number named `name`.
    #[cfg(test)]
    pub fn number(&self, name: &str) -> Option<f64> {
        self.numbers.iter().find(|(n, _)| *n == name).map(|&(_, v)| v)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut pairs = vec![("code".to_owned(), Json::from(self.code)), ("message".to_owned(), Json::from(self.message.as_str()))];
        pairs.extend(self.numbers.iter().map(|&(n, v)| (n.to_owned(), Json::from(v))));
        write!(f, "{}", Json::obj(pairs))
    }
}

impl From<Error> for String {
    fn from(e: Error) -> String {
        e.to_string()
    }
}

/// Reads a file of at most `max_bytes`, refusing a larger one before reading it.
pub fn read_capped(path: &std::path::Path, max_bytes: u64) -> Result<Vec<u8>, Error> {
    let name = path.file_name().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let meta = std::fs::metadata(path).map_err(|e| Error::new("file_unreadable", format!("{name}: {e}"), &[]))?;
    if meta.len() > max_bytes {
        return Err(Error::new(
            "file_too_large",
            format!("{name}: {} bytes; the reader's limit is {max_bytes}", meta.len()),
            &[("bytes", meta.len() as f64), ("limit", max_bytes as f64)],
        ));
    }
    std::fs::read(path).map_err(|e| Error::new("file_unreadable", format!("{name}: {e}"), &[]))
}

/// The same, as UTF-8 text.
pub fn read_text_capped(path: &std::path::Path, max_bytes: u64) -> Result<String, Error> {
    let bytes = read_capped(path, max_bytes)?;
    String::from_utf8(bytes).map_err(|e| {
        let name = path.file_name().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        Error::new("not_utf8", format!("{name}: not UTF-8 text at byte {}", e.utf8_error().valid_up_to()), &[("offset", e.utf8_error().valid_up_to() as f64)])
    })
}

/// JSON text read through `specula_core`'s reader, its error kept as numbers.
pub fn parse_json(text: &str, what: &str) -> Result<Json, Error> {
    Json::parse(text).map_err(|e| Error::new("json_unreadable", format!("{what}: {}", e.message), &[("offset", e.offset as f64)]))
}
