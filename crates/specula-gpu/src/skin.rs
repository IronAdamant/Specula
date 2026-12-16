//! Skin subsurface scattering and dual-lobe skin specular as plain data (Part 11c, Wave A).
//!
//! Skin is not a new pipeline: it is [`crate::Material::Lit`] with [`crate::MaterialExt::Skin`],
//! packed into the existing `Draw` record with zero struct growth and zero extra samplers
//! (docs/design/REALISM_SIGHT_HANDLES.md §2.1):
//! - `ext.w` flag `EXT_SKIN_SSS` (32); `scatter_strength` as unorm8 in bits
//!   `16..24` and `dual_spec_lobe` in bits `24..32` (those bits hold the wind term only on
//!   `EXT_WIND` draws, and a skin draw never sways);
//! - `color2.rgb`: the linear hemoglobin scatter tint (when `EXT_EMISSIVE_COLOR` is clear; an
//!   emissive skin falls back to the shader's default tint);
//! - `ext.w` flag `EXT_ORM_AO` (64) when `orm_ao` is on and the draw has a
//!   metallic-roughness texture: its red channel is then baked cavity occlusion (glTF ORM).
//!
//! First principles: light entering skin scatters through the dermis (red, as hemoglobin
//! absorbs green and blue) and leaves a few millimetres away, so the lit side "wraps" past the
//! geometric terminator and shadow edges turn warm instead of grey (pre-integrated skin,
//! Penner & Borshukov 2011). Thin parts (ears, nostrils, fingers) let light through from behind.
//! The surface itself has two specular layers: an oily sebum film (tight, F0 ≈ 0.028) over the
//! rougher stratum corneum.

/// Skin scattering parameters of a `Material::Lit` draw (carried in [`crate::MaterialExt::Skin`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinStyle {
    /// sRGB tint of light that scattered under the skin (hemoglobin red by default).
    pub scatter_color: [f32; 3],
    /// How far light wraps past the terminator and how strongly thin parts glow (`0.0..=1.0`).
    pub scatter_strength: f32,
    /// Weight of the tight oily (sebum) specular lobe over the broad one (`0.0..=1.0`).
    pub dual_spec_lobe: f32,
    /// The metallic-roughness texture's red channel is baked cavity occlusion (atlas bakes).
    pub orm_ao: bool,
}

impl Default for SkinStyle {
    /// Realistic mid-tone skin (Fitzpatrick III).
    fn default() -> Self {
        SkinStyle { scatter_color: [0.92, 0.30, 0.16], scatter_strength: 0.45, dual_spec_lobe: 0.35, orm_ao: true }
    }
}

/// Built-in skin preset names: realistic, Fitzpatrick I–VI and anime.
pub const SKIN_PRESETS: [&str; 8] =
    ["realistic", "fitzpatrick_1", "fitzpatrick_2", "fitzpatrick_3", "fitzpatrick_4", "fitzpatrick_5", "fitzpatrick_6", "anime"];

impl SkinStyle {
    /// A built-in preset by name. Darker Fitzpatrick types carry more epidermal melanin, which
    /// absorbs part of the light before it reaches the dermis: the visible red scatter is
    /// deeper in hue and weaker, while the sebum sheen reads relatively stronger.
    pub fn preset(name: &str) -> Option<SkinStyle> {
        let f = |scatter_color: [f32; 3], scatter_strength: f32, dual_spec_lobe: f32| SkinStyle {
            scatter_color,
            scatter_strength,
            dual_spec_lobe,
            orm_ao: true,
        };
        Some(match name {
            "realistic" | "fitzpatrick_3" => SkinStyle::default(),
            "fitzpatrick_1" => f([0.95, 0.36, 0.22], 0.55, 0.30),
            "fitzpatrick_2" => f([0.94, 0.33, 0.19], 0.50, 0.32),
            "fitzpatrick_4" => f([0.86, 0.28, 0.14], 0.40, 0.38),
            "fitzpatrick_5" => f([0.74, 0.24, 0.12], 0.34, 0.42),
            "fitzpatrick_6" => f([0.60, 0.20, 0.10], 0.28, 0.46),
            // Cel-smooth: a soft warm wrap, almost no oily sheen.
            "anime" => SkinStyle { scatter_color: [0.98, 0.45, 0.35], scatter_strength: 0.30, dual_spec_lobe: 0.08, orm_ao: false },
            _ => return None,
        })
    }

    /// A copy with every field finite and within shader-safe bounds.
    pub fn clamped(mut self) -> SkinStyle {
        let d = SkinStyle::default();
        for (c, dc) in self.scatter_color.iter_mut().zip(d.scatter_color) {
            *c = if c.is_finite() { c.clamp(0.0, 1.0) } else { dc };
        }
        let f = |v: f32, dv: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { dv };
        self.scatter_strength = f(self.scatter_strength, d.scatter_strength);
        self.dual_spec_lobe = f(self.dual_spec_lobe, d.dual_spec_lobe);
        self
    }

    /// `ext.w` bits `16..32`: strength and lobe as unorm8 (flags not included).
    pub(crate) fn packed_bits(&self) -> u32 {
        let s = self.clamped();
        let u = |v: f32| (v * 255.0).round() as u32 & 255;
        u(s.scatter_strength) << 16 | u(s.dual_spec_lobe) << 24
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_clamped_and_darker_types_scatter_less() {
        for name in SKIN_PRESETS {
            let p = SkinStyle::preset(name).unwrap();
            assert_eq!(p, p.clamped(), "{name}");
        }
        assert!(SkinStyle::preset("plastic").is_none());
        let pale = SkinStyle::preset("fitzpatrick_1").unwrap();
        let deep = SkinStyle::preset("fitzpatrick_6").unwrap();
        assert!(deep.scatter_strength < pale.scatter_strength && deep.scatter_color[0] < pale.scatter_color[0]);
        assert!(!SkinStyle::preset("anime").unwrap().orm_ao);
    }

    #[test]
    fn clamping_and_packing() {
        let s = SkinStyle { scatter_color: [f32::NAN, 2.0, -1.0], scatter_strength: 7.0, dual_spec_lobe: f32::NAN, orm_ao: false }.clamped();
        assert_eq!(s.scatter_color, [0.92, 1.0, 0.0]);
        assert_eq!((s.scatter_strength, s.dual_spec_lobe), (1.0, 0.35));
        let bits = SkinStyle { scatter_strength: 1.0, dual_spec_lobe: 0.0, ..Default::default() }.packed_bits();
        assert_eq!(bits, 255 << 16);
        assert_eq!(SkinStyle::default().packed_bits(), 115 << 16 | 89 << 24);
        assert_eq!(bits & 0xffff, 0, "never touches flags or the alpha cutoff");
    }
}
