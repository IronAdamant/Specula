//! Anisotropic hair and fur material parameters as plain data (Part 11b).
//!
//! Optical constants grounded in `docs/research/library/B6b-hair-fur-physics-supplement.md` §3:
//! - Refractive index `η = 1.55` (Marschner 2003 / Stamm 1977; `F0 ≈ 0.0465`).
//! - Primary cuticle shift `α_R = -6°` (Marschner Table 1 `-10°..-5°`), secondary `α_TRT = -1.5 α_R`.
//! - Chiang 2016 / pbrt-v4 melanin absorption:
//!   `σ_a = c_e * (0.419, 0.697, 1.37) + c_p * (0.187, 0.400, 1.05)`.
//! - Yan 2015 Table 2 medulla scattering (`medulla_scatter`) for animal fur softness.

use crate::MaterialTextures;

/// Optical parameters of [`crate::Material::Hair`] (carried in [`crate::MaterialExt::Hair`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HairStyle {
    /// Eumelanin concentration (`c_e`, Chiang 2016 / pbrt-v4): `0.0` = white/blonde/dyed,
    /// `0.3` = blonde, `1.3` = dark brown, `4.0+` = jet black.
    pub eumelanin: f32,
    /// Pheomelanin concentration (`c_p`, Chiang 2016 / pbrt-v4): warm copper / auburn / ginger.
    pub pheomelanin: f32,
    /// Primary R-lobe longitudinal cuticle tilt shift `α_R` in degrees (`-15..=15`, default `-6.0`).
    /// Shifts white cuticle highlight `R` toward the root and melanin-tinted `TRT` (`-1.5 α_R`)
    /// toward the tip along the strand tangent.
    pub cuticle_tilt_deg: f32,
    /// Signed offset applied to `Surface::roughness` before mapping longitudinal roughness `β_R`
    /// (`5°..15°`), clamped to `-0.5..=0.5`.
    pub roughness_shift: f32,
    /// Animal fur medulla scattering strength (`0.0..=1.0`; Yan 2015 Table 2). Human hair is low
    /// (`~0.10`, medullary index `κ ≤ 0.34`); animal fur coats sit around `0.45..0.85`.
    pub medulla_scatter: f32,
    /// Optional anime / stylised cel-shaded halo band tightness (`0.0` = physically smooth
    /// Marschner/Chiang lobes; `1.0` = crisp cel specular ribbon along strand tangent flow).
    pub stylised_band: f32,
    /// Alpha cutoff (`0.0..=1.0`) for textured strand cards (`base_color` alpha). `0.0` falls back
    /// to [`MaterialTextures::alpha_cutoff`].
    pub alpha_cutoff: f32,
}

impl Default for HairStyle {
    /// Natural dark-brown human hair with Marschner `-6°` cuticle tilt.
    fn default() -> Self {
        HairStyle {
            eumelanin: 1.3,
            pheomelanin: 0.2,
            cuticle_tilt_deg: -6.0,
            roughness_shift: 0.0,
            medulla_scatter: 0.1,
            stylised_band: 0.0,
            alpha_cutoff: 0.35,
        }
    }
}

/// Built-in hair & fur preset names.
pub const HAIR_PRESETS: [&str; 7] = ["black", "brown", "auburn", "blonde", "silver", "fur", "anime"];

impl HairStyle {
    /// Look up a built-in optical preset by name.
    pub fn preset(name: &str) -> Option<HairStyle> {
        Some(match name {
            "black" => HairStyle { eumelanin: 4.5, pheomelanin: 0.05, roughness_shift: -0.1, ..Default::default() },
            "brown" => HairStyle::default(),
            "auburn" => HairStyle { eumelanin: 0.45, pheomelanin: 1.6, ..Default::default() },
            "blonde" => HairStyle { eumelanin: 0.28, pheomelanin: 0.18, ..Default::default() },
            "silver" => HairStyle { eumelanin: 0.04, pheomelanin: 0.0, roughness_shift: -0.05, ..Default::default() },
            "fur" => HairStyle {
                eumelanin: 0.9,
                pheomelanin: 0.35,
                cuticle_tilt_deg: -3.5,
                roughness_shift: 0.15,
                medulla_scatter: 0.7,
                stylised_band: 0.0,
                alpha_cutoff: 0.35,
            },
            "anime" => HairStyle {
                eumelanin: 0.0,
                pheomelanin: 0.0,
                cuticle_tilt_deg: -6.0,
                roughness_shift: -0.15,
                medulla_scatter: 0.05,
                stylised_band: 0.85,
                alpha_cutoff: 0.35,
            },
            _ => return None,
        })
    }

    /// Return a copy with every field finite and clamped to shader-safe physical bounds.
    pub fn clamped(mut self) -> HairStyle {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.eumelanin = f(self.eumelanin, 0.0, 10.0, 1.3);
        self.pheomelanin = f(self.pheomelanin, 0.0, 10.0, 0.2);
        self.cuticle_tilt_deg = f(self.cuticle_tilt_deg, -15.0, 15.0, -6.0);
        self.roughness_shift = f(self.roughness_shift, -0.5, 0.5, 0.0);
        self.medulla_scatter = f(self.medulla_scatter, 0.0, 1.0, 0.1);
        self.stylised_band = f(self.stylised_band, 0.0, 1.0, 0.0);
        self.alpha_cutoff = f(self.alpha_cutoff, 0.0, 1.0, 0.0);
        self
    }
}

/// Effective alpha cutoff for a `Material::Hair` draw (prefers `HairStyle::alpha_cutoff` when
/// positive, otherwise `MaterialTextures::alpha_cutoff`).
pub(crate) fn effective_alpha_cutoff(style: &HairStyle, textures: &MaterialTextures) -> f32 {
    let hs = if style.alpha_cutoff.is_finite() && style.alpha_cutoff > 0.0 {
        style.alpha_cutoff.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if hs > 0.0 {
        hs
    } else if textures.alpha_cutoff.is_finite() && textures.alpha_cutoff > 0.0 {
        textures.alpha_cutoff.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Extract a draw's [`HairStyle`], defaulting to [`HairStyle::default`] when `Surface::ext` is not
/// `MaterialExt::Hair`.
pub(crate) fn style_of(ext: &crate::MaterialExt) -> HairStyle {
    match ext {
        crate::MaterialExt::Hair(h) => h.clamped(),
        _ => HairStyle::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_finite_and_clamped() {
        for name in HAIR_PRESETS {
            let p = HairStyle::preset(name).unwrap();
            assert_eq!(p, p.clamped(), "{name}");
        }
        assert!(HairStyle::preset("neon").is_none());
    }

    #[test]
    fn clamping_sanitizes_nan_and_outliers() {
        let h = HairStyle {
            eumelanin: f32::NAN,
            pheomelanin: -5.0,
            cuticle_tilt_deg: -99.0,
            roughness_shift: 4.0,
            medulla_scatter: 2.5,
            stylised_band: f32::INFINITY,
            alpha_cutoff: -0.2,
        }
        .clamped();
        assert_eq!(h.eumelanin, 1.3);
        assert_eq!(h.pheomelanin, 0.0);
        assert_eq!(h.cuticle_tilt_deg, -15.0);
        assert_eq!(h.roughness_shift, 0.5);
        assert_eq!(h.medulla_scatter, 1.0);
        assert_eq!(h.stylised_band, 0.0);
        assert_eq!(h.alpha_cutoff, 0.0);
    }

    #[test]
    fn effective_cutoff_prefers_style_then_textures() {
        let mut t = MaterialTextures::NONE;
        t.alpha_cutoff = 0.5;
        let h = HairStyle { alpha_cutoff: 0.25, ..Default::default() };
        assert_eq!(effective_alpha_cutoff(&h, &t), 0.25);
        let h0 = HairStyle { alpha_cutoff: 0.0, ..Default::default() };
        assert_eq!(effective_alpha_cutoff(&h0, &t), 0.5);
    }
}
