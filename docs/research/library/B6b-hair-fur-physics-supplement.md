# B6b — Hair and fur physics supplement: fibre geometry, mechanics, moisture, friction, optics, animal fur

Supplements **B6-hair.md** (hairlines, whorls, curl types I–VIII, Loussouarn 2016 density/diameter/growth by population, real-time hair costs) and **C8-coat-patterns.md** (coat colour patterns). Nothing here repeats a B6 value. Compiled 2026-12-12 for Specula Part 11b.

Rules used: every value below was read in the source text, then **re-opened in a second, separate fetch on 2026-12-12 and string-matched** before writing (all check strings matched). "Derived (mine)" marks my arithmetic, shown in full. "UNVERIFIED" marks anything I could not open directly. No figures or paragraphs are copied; numbers are cited as facts.

<!-- data -->
## 1. Human hair: geometry that a strand generator needs

### 1.1 Cross-section ellipticity and area by population (Lasisi et al. 2016, Table 2)

Population: university volunteers; 3 hairs per person; ellipticity = max/min diameter; area = πab from the two diameters. Mean (SD).

| Group | n (curvature) | Average curvature | n (cross-section) | Area (µm²) | Ellipticity (max/min) | Where |
|---|---|---|---|---|---|---|
| African | 18 | 0.395 (0.20) | 18 | 4690 (1119) | 1.569 (0.14) | Table 2 |
| European | 18 | 0.042 (0.02) | 17 | 4266 (980) | 1.402 (0.13) | Table 2 |
| (East) Asian | 13 | 0.032 (0.02) | 12 | 7352 (2034) | 1.354 (0.12) | Table 2 |
| African Diaspora | 18 | 0.484 (0.12) | 13 | 4746 (1113) | 1.614 (0.13) | Table 2 |

- Curvature unit: the paper defines curvature as 1/radius of the fitted circle, traced on 1200-dpi flatbed scans. The unit is not printed in the text I could extract; **unit UNVERIFIED** (likely mm⁻¹).
- The extracted column header reads "Area (in lm)"; "lm" is the PDF's µm glyph. I read it as µm².
- Derived (mine): equivalent circular diameter d = 2·√(A/π). African 2·√(4690/π) = 77.3 µm; European 73.7 µm; Asian 96.8 µm; Diaspora 77.7 µm.

### 1.2 Micro-CT of whole fibres by curl type (van den Berg, Khumalo, Ngoepe 2025, Tables 2–4)

Three South African donors (low, medium and high curl), with three strands each scanned at 2 µm voxels. Values are means along the fibre (SD of the mean).

| Curl type (Loussouarn class) | Strand | Major Ø µm | Minor Ø µm | Ellipticity | Curve diameter cm | Where |
|---|---|---|---|---|---|---|
| Low (II) | 1 / 2 / 3 | 78.9 / 86.7 / 73.6 | 62.5 / 61.5 / 53.8 | 1.3 / 1.4 / 1.4 | 8–9 / 8–9 / 6–7 | Tables 3–4 |
| Medium (IV) | 1 / 2 / 3 | 85.5 / 74.7 / 74.0 | 56.1 / 49.1 / 61.3 | 1.5 / 1.5 / 1.2 | 3 / 2–3 / 2 | Tables 3–4 |
| High (VI) | 1 / 2 / 3 | 118.7 / 126.5 / 81.2 | 68.9 / 74.7 / 44.0 | 1.7 / 1.7 / 1.9 | 0.2 / – / 0.2 | Tables 3–4 |

- **Curve-diameter cut-offs of the Loussouarn/De La Mettrie types (this fills a "Not found" item in B6):** type I > 10.8 cm, II 5.7–10.8, III 3.1–5.7, IV 1.2–3.1, V–VI < 1.2 cm (Table 2 header; the paper credits Loussouarn et al. 2007, so this is **secondary**).
- High-curl hair: 12.33 ± 0.59 twists and 6.81 ± 0.25 waves per 5 cm segment; twist spacing 0.3–0.5 cm (Results 3.1).
- Cuticle scale counts: 12 scales per 120 µm (type II), 15 per 120 µm (types IV and VI). Scale interval 9.85 ± 1.10 µm (II), 7.61 ± 0.45 µm (IV), 8.24 ± 1.16 µm (VI) (Results 3.1, SEM).
- Licence: CC BY-NC-ND (Europe PMC). Numbers as facts only.

### 1.3 Simulation parameter set by hair type (Bertails et al. 2006, Appendix B)

These are the parameters the authors used for Super-Helix rods. Radius and ellipticity were measured by video microscope on real fibres. Young's modulus and Poisson's ratio were taken from Robbins 2002 tables. The helix values were measured on real clumps near the tips.

| Parameter | Asian (smooth) | Caucasian 1 (wavy) | Caucasian 2 (curly) | African (fuzzy) | Where |
|---|---|---|---|---|---|
| Radius (µm) | 50 | 35 | 50 | 50 | App. B table |
| Ellipticity rmax/rmin | 1 | 1.1 | 1.1 | 1.2 | App. B |
| Helix radius (cm) | 0 | 1 | 0.6 | 0.1 | App. B |
| Helix step (cm) | 0 | 0.5 | 0.5 | 1 | App. B |
| Young's modulus (GPa) | 1 | 2 | 1.5 | 0.5 | App. B |
| Poisson's ratio | 0.48 | 0.48 | 0.48 | 0.48 | App. B |

- Density ρ = 1.3 g/cm³ (§4.2). The natural twist is near zero for all types except African hair (§4.2).
- Sim setup: 100 guide strands for wavy and curly hairstyles, 200 for smooth Asian hair. More than 5–10 helical elements per guide strand gave no visible gain (§4.4).
- Natural curvature κ₁ⁿ = 1/r_h and twist τⁿ = Δh/(2π r_h²) (§4.2, equation).
- Caveat: the Young's moduli here (0.5–2 GPa) are well below the measured dry moduli in 2.1 and 2.2 (≈3.6–4 GPa). They match wet values more closely. See Sources disagree.

## 2. Human hair mechanics and moisture

### 2.1 Tensile modulus, wet vs dry (Wortmann, Quadflieg, Wortmann 2022)

16 commercial mixed Caucasian tresses from one batch; 30 fibres per tress per condition; wet = in water at ≈20 °C, dry = 20 °C, 65% RH.

| Quantity | Wet | Dry | Where |
|---|---|---|---|
| Young's modulus, untreated control N0 (GPa, ± 95% CI) | 1.89 ± 0.05 | 3.95 ± 0.12 | Table 1 |
| Break extension, N0 (%) | 57.5 ± 1.0 | 46.9 ± 1.1 | Table 1 |
| Break stress, N0 (MPa) | 191 ± 3 | 229 ± 4 | Table 1 |
| Modulus, mean over all 16 samples (GPa) | 1.55 | 3.75 | Discussion |
| Wool reference (wet): intermediate-filament vs matrix contribution (GPa) | IF 1.7, matrix 0.3 | — | Discussion |

Licence: CC BY-NC-ND (Europe PMC). The matrix is a gel when wet and a glass below about 80% RH (Discussion), which explains the roughly 2× wet/dry ratio.

### 2.2 Bending vs stretching modulus (Scott & Robbins 1978, Table II)

12 fibres from a 15-year-old and a 12-year-old Caucasian female and purchased South Korean hair; 60% RH, 75 °F; cross-sections assumed round.

| Quantity | Value | Where |
|---|---|---|
| Mean linear density | 63.4 µg/cm | Table II |
| Mean bending modulus E_B | 3.79 × 10¹⁰ dyn/cm² | Table II |
| Mean stretching modulus E_S | 3.89 × 10¹⁰ dyn/cm² | Table II |
| Mean E_B/E_S | 0.97 (% SD of E_B 13.9, of E_S 6.7) | Table II |

Derived (mine): 1 dyn/cm² = 0.1 Pa, so E_B = 3.79 GPa and E_S = 3.89 GPa. Licence: J Soc Cosmet Chem, © SCC; the free library PDF was used for facts only.

### 2.3 Moisture: weight gain, volume swelling, density (Wu 1982, Tables III–V)

Six virgin-hair tresses, 21 °C, air-comparison pycnometer. Mean ± SD.

| RH (%) | Weight gain (%) | Volume increase vs 0% RH (%) | Density (g/cm³) | Derived: diameter change (%) |
|---|---|---|---|---|
| 0 | — | — | 1.32 ± 0.005 | — |
| 12 | 3.09 ± 0.28 | 2.80 ± 0.42 | 1.32 ± 0.005 | 1.39 |
| 44 | 7.29 ± 0.78 | 5.47 ± 0.89 | 1.34 ± 0.006 | 2.70 |
| 65 | 12.55 ± 0.56 | 9.00 ± 0.41 | 1.36 ± 0.015 | 4.40 |
| 75 | 15.82 ± 0.46 | 15.85 ± 0.84 | 1.32 ± 0.007 | 7.63 |
| 85 | 18.07 ± 0.49 | 17.96 ± 0.62 | 1.32 ± 0.01 | 8.61 |

- Length change on wetting is only 1.2–1.8% (cited in the text). Wool swells about 18% in diameter when saturated (text).
- Derived (mine), last column: the paper's Eq. 1 is garbled in the PDF text. I assumed all volume change is radial: Δd/d = √(1 + ΔV/V) − 1. For example, at 65% RH: √1.0900 − 1 = 4.40%. Treat this as an estimate.
- Licence: J Soc Cosmet Chem 33:85–92, © SCC; free library PDF; facts only.

### 2.4 Hair-on-hair friction (Chevalier 2017)

| Quantity | Value | Where |
|---|---|---|
| Static hair-on-hair friction coefficient, knot method | 0.12–0.25 (3 hairs; n = 5–10 knots each) | Results, Fig. 3b text |
| Wet vs dry | wet 35–60% higher than dry | Results |
| Conditioner vs pure water | 25–33% lower | Results |
| Literature cited by the paper (secondary) | Schwartz: μs 0.16–0.3 wet; Sadaie: μk 0.1–0.2 at 50% RH; Luengo: μk 0.05–0.3 at 75% RH | Discussion |

Licence: Colloids Surf B 159:924–928, © Elsevier; author-hosted PDF; facts only. **Direction-dependent (with-scale vs against-scale) coefficients:** Fair & Gupta 1982 (J Soc Cosmet Chem 33:229–242) measured them, but its tables were unreadable in the OCR text, so there are no values here (**UNVERIFIED lead**).

## 3. Optics for rendering

### 3.1 Marschner et al. 2003 parameter ranges (Table 1) and render settings

| Parameter | Value or range | Where |
|---|---|---|
| Refractive index η | ≈ 1.55 (citing Stamm et al. 1977); all renders used η = 1.55 | §2.1, §6 |
| Cuticle scale tilt toward root | ≈ 3° (citing Bustard & Smith 1991; Robbins 1994) | §2.1 |
| Cross-section eccentricity a | 0.85 to 1 | Table 1 |
| α_R longitudinal shift, R lobe | −10° to −5°; α_TT = −α_R/2; α_TRT = −3α_R/2 | Table 1 |
| β_R longitudinal width (stdev), R lobe | 5° to 10°; β_TT = β_R/2; β_TRT = 2β_R | Table 1 |
| Glint scale k_G | 0.5 to 5 | Table 1 |
| Caustic azimuthal width w_c | 10° to 25° | Table 1 |
| Example render (Fig. 13) | α_R = 3°, β_R = 14°, β_TT = 8°, β_TRT = 22°, σ_a = (0.432, 0.612, 0.98)–(0.36, 0.72, 0.94), k_G = 0.4, w_c = 1.5°, a = 0.9 | §6 text |
| Strand count in renders | 50,000–100,000 curves | §6 |

Citation: ACM TOG 22(3):281–290 (as cited in Bertails 2006 references). Author-hosted PDF; © ACM; facts only.

### 3.2 Melanin absorption (Chiang et al. 2016, as implemented in pbrt-v4)

| Quantity | Value | Where |
|---|---|---|
| Eumelanin σ_a (RGB, per unit concentration, per hair diameter) | (0.419, 0.697, 1.37) | pbrt-v4 src/pbrt/bxdfs.cpp, HairBxDF::SigmaAFromConcentration |
| Pheomelanin σ_a (RGB) | (0.187, 0.4, 1.05) | same |
| Combination | σ_a = c_e · eumelanin + c_p · pheomelanin | same |
| Typical η / scale angle α in pbrt | 1.55 / 2° | pbrt-book 4ed "Scattering from Hair" |

Licence: pbrt-v4 code is Apache-2.0 (LICENSE.txt checked). pbrt-book text is © the authors and was used for facts only. The original paper (Chiang, Bitterli, Tappan, Burley 2016, CGF 35(4), doi 10.1111/cgf.12830) was **not opened**, so attributing the constants to it is secondary, via pbrt.

### 3.3 Animal fur fibre optics: double-cylinder (medulla) fits (Yan et al. 2015, Table 2)

Single fibres from a taxidermy store; grey-scale far-field measurements; lengths are relative to a unit-radius fibre; angles in degrees. κ = medulla radius ÷ fibre radius.

| Parameter | Bobcat | Cat | Deer | Dog | Mouse | Rabbit | Raccoon | Red fox | Springbok | Human |
|---|---|---|---|---|---|---|---|---|---|---|
| κ (medullary index) | 0.78 | 0.85 | 0.87 | 0.69 | 0.60 | 0.66 | 0.59 | 0.69 | 0.85 | 0.34 |
| η cortex | 1.40 | 1.43 | 1.54 | 1.55 | 1.38 | 1.36 | 1.23 | 1.43 | 1.55 | 1.21 |
| η medulla | 1.27 | 1.35 | 1.42 | 1.37 | 1.38 | 1.34 | 1.23 | 1.38 | 1.32 | 1.21 |
| α scale tilt (°) | 4.44 | 3.97 | 2.93 | 2.47 | 1.05 | 4.41 | 1.20 | 2.25 | 0.03 | 0.87 |
| β cuticle roughness (°) | 4.86 | 4.94 | 5.35 | 4.21 | 4.70 | 6.97 | 5.27 | 4.86 | 8.43 | 2.03 |
| σ_c,a cortex absorption (per diameter) | 0.75 | 0.48 | 1.81 | 0.37 | 0.50 | 0.83 | 0.38 | 0.73 | 0.96 | 0.83 |
| σ_m,s medulla scattering (per diameter) | 3.18 | 2.58 | 2.75 | 3.17 | 2.93 | 2.53 | 3.45 | 2.99 | 3.06 | 4.30 |
| g medulla anisotropy | 0.54 | 0.62 | 0.39 | 0.18 | 0.65 | 0.31 | 0.35 | 0.63 | 0.03 | 0.38 |
| l cuticle layers | 0.50 | 0.59 | 0.69 | 0.53 | 0.89 | 0.65 | 1.51 | 0.53 | 0.54 | 1.49 |

- One fitted fibre per species. These are fits, not anatomy, and the human fit's η = 1.21 is a fitting artefact compared with the accepted 1.55. For colour renders, the authors replaced σ_c,a with (0.2, 0.4, 0.6). In human hair the medulla is usually under one third of the fibre diameter (§1).
- The extracted table text prints the σ rows' unit as "diameter -1", which I read as per-diameter units.
- Citation: Yan L-Q, Tseng C-W, Jensen HW, Ramamoorthi R. ACM TOG 34(6), 2015, doi 10.1145/2816795.2818080. Author-hosted PDF; © ACM; facts only.

## 4. Animal fur: fibre size, medulla, length, density

### 4.1 Dorsal guard-hair midshaft diameter and medulla share (Debelica & Thies 2009)

One museum specimen per species (catalogue ID shown); hairs from the mid-dorsal region; diameter at mid-shaft.

| Species | Common name | Specimen | Midshaft Ø (µm) | Medulla occupies |
|---|---|---|---|---|
| *Canis latrans* | Coyote | SHM 53 | 105 | entire shaft |
| *Canis lupus* | Gray Wolf | TCWC 20852 | 133 | more than 1/2 of shaft |
| *Canis rufus* | Red Wolf | TCWC 6541 | 133 | entire shaft |
| *Vulpes velox* | Swift or Kit Fox | SHM 174 | 130 | more than 1/2 of shaft |
| *Vulpes vulpes* | Red Fox | ASNHC 1018 | 82 | entire shaft |
| *Urocyon cinereoargenteus* | Common Gray Fox | SHM 268 | 140 | more than 1/2 of shaft |
| *Ursus americanus* | American Black Bear | uncataloged specimen, OSUCOV | 102 | 1/3 to 1/2 of shaft |
| *Ursus arctos* | Grizzly or Brown Bear | TTU 109057 | 100 | 1/3 of shaft |
| *Procyon lotor* | Northern Raccoon | SHM 522 | 113 | 1/2 of shaft |
| *Puma concolor* | Mountain Lion | SHM 287 | 100 | more than 1/2 of shaft |
| *Lynx rufus* | Bobcat | SHM 246 | 62 | entire shaft |
| *Panthera onca* | Jaguar | TTU 59091 | 95 | from 1/3 to entire shaft |
| *Equus caballus* | Horse | TTU 40986 | 116 | 1/3 of shaft |
| *Equus asinus* | Donkey | R. Smith | 93 | more than 1/2 of shaft |
| *Sus scrofa* | Feral Pig | SHM 972 | 270 | entire shaft |
| *Odocoileus hemionus* | Mule Deer | SHM 362 | 245 | 1/2 of shaft |
| *Odocoileus virginianus* | White-tailed Deer | ASNHC 7040 | 125 | more than 1/2 of shaft |
| *Antilocapra americana* | Pronghorn | ASNHC 7924 | 425 | not stated |
| *Bos bison* | American Bison | TTU 40503 | 97 | not stated |
| *Ovis aries* | Domestic Sheep | R. Smith | 30 | 1/3 of shaft |
| *Ovis canadensis* | Bighorn Sheep | TTU 40394 | 80 | entire shaft |

- Conflict: the identification key gives "Shaft d=160 µm" for *Ursus arctos*, but the species account gives 100 µm.
- Licence: free PDF from the Museum of Texas Tech University (also on BHL, doi 10.5962/bhl.title.142652). The licence was not checked, so use facts only.

### 4.2 Guard-hair and underfur lengths: wolf and bears (Alaska Fur ID Project compilation, secondary)

This is a museum-conservator wiki that compiles older primary sources (Brown 1942; Adorjan & Kolenosky 1969; Kennedy 1982; Furskin 2006) and its own Alaska State Museum (ASM) samples. **Secondary**: none of the cited primaries were opened.

| Species | Hair | Length | Diameter | Medullary index | Primary named on page |
|---|---|---|---|---|---|
| Wolf | Guard | 100–145 mm back, 72–100 mm sides, 24–96 mm underside; mane 120–150 mm | average 156–228 µm | 0.69 average | Kennedy 1982; Adorjan & Kolenosky 1969; Brown 1942 |
| Wolf | Underfur | 12–20 mm (European wolf); 25–40 mm (ASM #1) | 10–25 µm (European wolf) | — | Furskin 2006; ASM |
| Brown bear | Guard | 60–80 mm | 100–260 µm | — | Brown 1942 |
| Brown bear | Underfur | average 30 mm, curly; 5–15 mm (ASM #1); 10–15 mm (ASM #2) | — | — | Brown 1942; ASM |
| Polar bear | Guard | 80–100 mm; 90–170 mm (ASM #2) | 80–200 µm | 0.37 average | Adorjan & Kolenosky 1969; ASM; Brown 1942 |
| Polar bear | Underfur | 20–30 mm (ASM #2) | — | — | ASM |

Licence: none stated (WordPress site); facts only.

### 4.3 Horse coat by season (Osthaus et al. 2018, Table 1)

16 horses (6 F, 10 M), UK, neck samples; mean (SD).

| Season | Hair weight (mg/cm²) | Length (mm) | Width (µm) |
|---|---|---|---|
| Spring | 47.31 (24.14) | 39.96 (12.43) | 69.25 (12.84) |
| Summer | 13.31 (6.74) | 12.15 (4.12) | 76.44 (9.45) |
| Autumn | 33.80 (13.58) | 30.25 (7.21) | 78.53 (9.20) |
| Winter | 66.84 (25.50) | 47.00 (10.72) | 78.63 (6.81) |

Licence: **CC BY** (Equine Vet J 50(3):339–342, doi 10.1111/evj.12775, via Europe PMC).

### 4.4 Reindeer guard-hair density and length (Soppela, Nieminen, Timisjärvi 1986)

Adults: 2000 hairs/cm² and 12 mm long on the legs, 1000/cm² and 30 mm on the abdomen, 1700/cm² and 30 mm on the back. Calves: 3200/cm², 10 mm. Winter fur depth is 30 mm. Guard hairs are hollow. All from the abstract and Results, which credit Timisjärvi et al. 1984, so the counts are **secondary within the paper**. Rangifer Special Issue No. 1, 1986: 273–278. Open-access journal; the licence was not checked.

### 4.5 Follicle density, dog vs horse (Raghav, Uppal, Gupta 2020, Haryana Vet.)

Six skin samples per species, histology.

| Species | Follicle diameter (µm) | Follicles per mm² | Derived (mine): per cm² (× 100) |
|---|---|---|---|
| Dog | 32.34 ± 3.88 | 1.09 ± 0.06 | 109 |
| Horse | 92.50 ± 2.23 | 0.75 ± 0.15 | 75 |

Caveats: in dogs these are **follicles, not hairs**. Dogs have compound follicles with several hairs each, so hairs/cm² is higher by an unknown factor. The body site is not stated in the text I read. The journal is free online; the licence is not stated.
<!-- /data -->

## Sources (licence; all accessed 2026-12-12)

| # | Source | Licence / terms |
|---|---|---|
| H1 | Lasisi T, Ito S, Wakamatsu K, Shriver MD. Quantifying variation in human scalp hair fiber shape and pigmentation. Am J Phys Anthropol 2016;160:341–352. AMNH-hosted PDF: https://www.amnh.org/content/download/410511/5944743/file/Lasisi-2016-Quantifyingvariationinhumanscalphair.pdf | © Wiley; facts only |
| H2 | van den Berg C, Khumalo NP, Ngoepe MN. Quantifying whole human hair scalp fibres of varying curl: a micro-CT study. J Microsc 2025;297:227–251. doi 10.1111/jmi.13365; https://pmc.ncbi.nlm.nih.gov/articles/PMC11733847/ | CC BY-NC-ND |
| H3 | Bertails F, Audoly B, Cani M-P, Querleux B, Leroy F, Lévêque J-L. Super-Helices for predicting the dynamics of natural hair. ACM TOG 25(3), 2006 (SIGGRAPH). http://www.lmm.jussieu.fr/~audoly/research/hair06/BA_hair_siggraph06.pdf ; HAL https://inria.hal.science/inria-00384718/ | © ACM; author/HAL copy; facts only |
| H4 | Wortmann FJ, Quadflieg JM, Wortmann G. Comparing hair tensile testing in the wet and the dry state… Int J Cosmet Sci 2022;44:421–430. doi 10.1111/ics.12796; https://pmc.ncbi.nlm.nih.gov/articles/PMC9544838/ | CC BY-NC-ND |
| H5 | Scott GV, Robbins CR. Stiffness of human hair fibers. J Soc Cosmet Chem 1978;29:469–485. https://library.scconline.org/cdn-1708703132318/Stiffness-Human-Hair-Fibers.pdf | © SCC; facts only |
| H6 | Wu M-S. A simple method for measurement of hair volume. J Soc Cosmet Chem 1982;33:85–92. https://library.scconline.org/cdn-1708704118993/Simple-Method-Measurement-Hair-Volume.pdf | © SCC; facts only |
| H7 | Chevalier NR. Hair-on-hair static friction coefficient can be determined by tying a knot. Colloids Surf B 2017;159:924–928. doi 10.1016/j.colsurfb.2017.08.048; author PDF http://nicochevalier.net/wp-content/uploads/2017/09/2017-NChevalier-Hair-on-Hair-Friction.pdf | © Elsevier; facts only |
| H8 | Marschner SR, Jensen HW, Cammarano M, Worley S, Hanrahan P. Light scattering from human hair fibers. ACM TOG 22(3):281–290, 2003. https://www.cs.cornell.edu/~srm/publications/SG03-hair-lr.pdf | © ACM; facts only |
| H9 | Pharr M, Jakob W, Humphreys G. pbrt-v4 source, src/pbrt/bxdfs.cpp. https://github.com/mmp/pbrt-v4 ; pbrt-book 4ed https://pbr-book.org/4ed/Reflection_Models/Scattering_from_Hair | Code Apache-2.0; book © authors |
| H10 | Yan L-Q, Tseng C-W, Jensen HW, Ramamoorthi R. Physically-accurate fur reflectance: modeling, measurement and rendering. ACM TOG 34(6), 2015. doi 10.1145/2816795.2818080; https://cseweb.ucsd.edu/~ravir/paper_fur.pdf | © ACM; facts only |
| H11 | Debelica A, Thies ML. Atlas and key to the hair of terrestrial Texas mammals. Spec Publ Mus Texas Tech Univ 55, 2009. https://www.depts.ttu.edu/nsrl/publications/downloads/SP55.pdf | free PDF; licence not checked |
| H12 | Alaska Fur ID Project (Alaska State Museum conservators). Wolf / Bear, brown / Bear, polar pages. https://alaskafurid.wordpress.com/2009/11/02/wolf/ (and /bear-brown/, /bear-polar/) | no licence stated; secondary compilation |
| H13 | Osthaus B, Proops L, Long S, Bell N, Hayday K, Burden F. Hair coat properties of donkeys, mules and horses in a temperate climate. Equine Vet J 2018;50(3):339–342. https://pmc.ncbi.nlm.nih.gov/articles/PMC5900864/ | **CC BY** |
| H14 | Soppela P, Nieminen M, Timisjärvi J. Thermoregulation in reindeer. Rangifer Special Issue No. 1, 1986:273–278. https://septentrio.uit.no/index.php/rangifer/article/download/659/626/ | open access; licence not checked |
| H15 | Raghav S, Uppal V, Gupta A. Comparative distribution of hair follicles in skin of different domestic animals. Haryana Vet 2020. https://www.luvas.edu.in/haryana-veterinarian/download/harvet2020-dec/23.pdf | free; licence not stated |

## Sources disagree

- **Young's modulus:** Bertails 2006 used 0.5–2 GPa (from Robbins 2002 tables, by ethnicity). Measured values: dry ≈ 3.6–4.0 GPa (Wortmann 2022 at 65% RH; Scott & Robbins at 60% RH) and wet ≈ 1.5–1.9 GPa. For a "dry hair at room humidity" sim, use about 3.8 GPa. For wet hair, use about 1.6–1.9 GPa. Bertails' lower values may reflect tuning for stability. This is my reading; the paper does not say why.
- **Hair density:** 1.3 g/cm³ (Bertails, rounded) vs 1.32–1.36 g/cm³ (Wu 1982, measured, varying with RH).
- **Scale tilt:** ≈3° (Marschner, citing Bustard & Smith and Robbins) vs pbrt's "typically 2°" vs Yan's fitted human value of 0.87°.
- **Human refractive index:** 1.55 (Marschner/Stamm) vs Yan's fitted 1.21 (a fit artefact).
- **Asian ellipticity:** 1.0 (Bertails, used as a sim value) vs 1.354 ± 0.12 (Lasisi, measured).
- **Brown bear guard-hair diameter:** 100 µm (Debelica species account) vs 160 µm (the same atlas's key) vs 100–260 µm (Brown 1942 via Alaska Fur ID).

## Gaps (not found with an open, checkable number)

- Hair **damping** and internal-friction coefficients measured on real fibres or tresses. Bertails fits γ per clump but prints no values in Appendix B.
- **Directional (with-scale vs against-scale) friction coefficients** with n (Fair & Gupta 1982 tables unreadable; a Bhushan AFM paper is paywalled).
- **Fur density per cm² by body region** for wolf, dog, cat, deer, horse and bear from an opened primary. Leads seen only in search summaries (**UNVERIFIED**): wolf underfur "up to 10,000/cm²" (woelfe.info); dog "100–600 hairs/cm²" (DermaVet); cat "≈702 hairs/cm² at the scapula" and follicle units of "1 guard : 2 awn : 6–8 down (dorsal)" (freedomofform.org review). Liwanag et al. 2012 (Biol J Linn Soc 106:926) has fur density and guard/underfur lengths for many species but is paywalled and was not opened.
- **Guard:underfur count ratios** and **pelage maps** (hair length or direction by region) for the target species.
- **Curl and crimp geometry of animal fur** (wool crimp per cm exists for sheep but was not searched this round).
- **Real-time sim parameter sets from GDC or SIGGRAPH talks that cite a physical basis:** none found beyond Bertails. The Frostbite and TressFX costs are already in B6.
- Animal guard-hair **cross-section ellipticity:** not found.
