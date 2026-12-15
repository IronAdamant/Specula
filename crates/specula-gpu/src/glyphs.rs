//! The Slug glyph store checks ([`crate::TextFrame`]): the words of the glyphs in-world text
//! draws (`specula_text::slug`). Backend-specific GPU buffer management lives under `backend/`.

use crate::{GpuError, Limit, TextFrame};

/// Most words of one store (64 MiB): far above any font's needs, a guard against a runaway caller.
pub const MAX_GLYPH_WORDS: usize = 16 << 20;
/// Smallest buffer made (words).
pub(crate) const MIN_WORDS: usize = 16 << 10;

/// Checks `text` (sizes only; offsets are clamped by the shader).
pub fn check(text: &TextFrame) -> Result<(), GpuError> {
    if text.words.len() > MAX_GLYPH_WORDS {
        return Err(GpuError::limit(Limit::GlyphWords, text.words.len() as u64, MAX_GLYPH_WORDS as u64));
    }
    Ok(())
}
