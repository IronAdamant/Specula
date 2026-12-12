# B13 — Female cross-sections: breast shape and volume, trunk fat areas by vertebral level, mid-thigh muscle area, open imaging datasets

Compiled 2026-12-12 for Specula Part 11b (anatomical polish and silhouettes). Named B13 because B11 and B12 already exist in the library.

**What the repo already has (not repeated here):** A13 (ANSUR II chest, waist and hip breadth, depth, circumference and superellipse fits by sex and BMI), A3 (girths and depths), A15 (NHANES skinfolds by site, sex, age and BMI), A14 and R10-B §B5 (muscle thickness), R9-A2 §4 (Lipometer subcutaneous fat at 15 sites by sex; the fat-pad list), R10-B §B3 (Saudi nulliparous breast landmarks: sternal notch to nipple, internipple, nipple to fold, areola) and R10-B §B6 (Sato & Demura fat map; Störchle 0.65 factor). R10-B lists "base width and projection" as a gap; §1 below fills it.

Method: every value was read in the source, then **re-opened in a second, separate fetch on 2026-12-12 and string-matched or re-extracted from the fresh copy** before writing. "Derived (mine)" marks my arithmetic. Unclothed anatomical imagery is listed **by link only** and flagged **ADULTS-ONLY**. No images were downloaded.

<!-- data -->
## 1. Breast shape and volume

### 1.1 Surface anthropometry, 605 Chinese women (Huang et al. 2017, Table 2)

605 Chinese women from a single surgical centre, with breast cancer (75.7%) or benign disease. Age 48.8 ± 11.7 y; height 159.6 ± 5.0 cm; BMI 22.9 ± 3.0 (Table 1). Standing measurements. "No." is the number of breasts or patients measured.

| Parameters | Description | No. | Mean±SD | Range |
| --- | --- | --- | --- | --- |
| CCA, cm | Chest circumference under the axilla | 605 | 86.9±6.2 | 70.0–110.0 |
| CCN, cm | Chest circumference across the nipple | 605 | 89.6±8.4 | 65.0–122.0 |
| B-B, cm | The distance between the medial rear of both breasts | 599 | 1.75±0.6 | 0.3–4.8 |
| SN-N, cm | Sternal notch to nipple distance | 1196 | 21.6±2.8 | 12.5–34.5 |
| C-N, cm | The mid-point of clavicle to nipple distance | 1202 | 22.6±3.1 | 12.3–35.5 |
| N-IMF, cm | Nipple to the mid-point of infra mammary fold | 1182 | 7.5±1.6 | 4.0–17.0 |
| SN-IMF, cm | N-IMF when breast skin is stretched | 1199 | 9.1±1.7 | 4.5–18.5 |
| BBW, cm | The horizontal distance from the lateral to the medial rear of the breast | 1207 | 14.3±1.4 | 8.5–23.5 |
| N-S, cm | The horizontal distance from the nipple to the midline | 1209 | 10.0±1.5 | 4.0–14.1 |
| BP, cm | The vertical distance from the chest on the anterior axillary line to the highest point of the breast mound | 1205 | 10.2±2.0 | 3.0–19.4 |
| ADH, cm | Areolar diameter on the horizontal level | 1210 | 3.8±1.0 | 1.1–8.6 |
| ADV, cm | Areolar diameter on the vertical level | 1210 | 3.7±1.1 | 1.1–8.3 |
| NP, cm | Nipple projection | 1210 | 0.9±0.3 | 0.0–2.1 |
| ND, cm | Nipple maximum diameter | 1210 | 1.3±0.3 | 0.0–2.9 |
| LN-IMF, cm | The vertical distance from the nipple to the infra mammary fold on the lateral view | 1208 | 2.6±2.9 | (-9.1)-8.1 |

- Breast volume (modified BREAST-V formula): **340.0 ± 109.1 mL (range 91.8–919.2)**, from 1,210 breasts (Abstract).
- Ptosis (Regnault scale) present in 22.8% (274/1204) (Abstract).
- Caveat: this is a clinical population (mostly breast cancer), not a general-population sample.
- Licence: **CC BY** (PLoS One 12:e0172122, doi 10.1371/journal.pone.0172122).

### 1.2 MRI breast and inframammary-fold (IMF) geometry, 120 Asian women (Wang et al. 2023, Table 1)

120 women (240 breasts), Tongji Hospital, Wuhan. Age 41.41 ± 9.94 y; BMI 23.83 ± 2.64. Prone 3-D T1 fat-saturated MRI. Mean ± SD.

| Measure | All (240 breasts) | Where |
|---|---|---|
| Breast width (medial to lateral on the central axial slice, cm) | 8.60 ± 1.57 | Table 1 |
| Breast projection (nipple to chest wall, cm) | 7.31 ± 2.21 | Table 1 |
| Nipple to IMF (cm) | 9.12 ± 1.71 | Table 1 |
| Breast volume (mL) | 371.90 ± 188.70 | Table 1 |
| IMF soft-tissue thickness, central / medial / lateral (cm) | 1.50 ± 0.59 / 1.46 ± 0.60 / 1.76 ± 1.04 | Results |
| IMF level: 4th intercostal / 5th rib / 5th intercostal / 6th rib / 6th intercostal | 14 (5.8%) / 70 (29.2%) / 104 (43.3%) / 49 (20.4%) / 3 (1.3%) | Results, Table 3 |
| IMF distance below the inferior edge of the 5th rib (cm) | 0.69 ± 1.40 | Results |

Licence: CC BY-NC-ND (Gland Surg 12:1067–1074, doi 10.21037/gs-23-65). Facts only.

### 1.3 Volume range in a broad Western sample (Coltman et al. 2017, abstract only)

356 women, age 18.1–83.7 y, BMI 18.4–54.5, three-dimensional scanning in a prone position. Breast volume ranged **48–3100 mL**. Volume was not significantly affected by age but was by BMI; overweight and obese women had two to three times the volume of normal-BMI women (abstract). Ergonomics 60(11), doi 10.1080/00140139.2017.1330968. **Paywalled; facts from the abstract only. Means and SDs not seen.**

## 2. Trunk transverse sections: subcutaneous fat area by vertebral level (Framingham CT, Marquardt et al. 2025)

Framingham Heart Study CT; 1,841 women and 1,889 men. Age range 38–81 y; mean age 57.4 ± 11.6 (women) and 54.0 ± 11.6 (men); BMI 29.6 ± 6.2 (women) and 31.1 ± 4.9 (men); 90% white (Results, Table 1). CSFA = cross-sectional subcutaneous fat area (cm²); SATI = CSFA ÷ height² (cm²/m²). Mean (SD). Re-extracted from the fresh copy of Tables 2–3.

| Level | Age (y) | Women n | Women CSFA cm² | Women SATI | Men n | Men CSFA cm² | Men SATI |
|---|---|---|---|---|---|---|---|
| T5 | <45 | 80 | 228.1 (121.6) | 92.6 (51.2) | 163 | 154.4 (62.0) | 54.5 (24.4) |
| T5 | 45–54 | 316 | 240.9 (110.5) | 98.1 (45.3) | 372 | 171.4 (67.6) | 59.4 (23.6) |
| T5 | 55–64 | 313 | 267.4 (102.0) | 111.4 (43.6) | 250 | 180.8 (64.7) | 63.4 (22.9) |
| T5 | 65–74 | 216 | 277.6 (90.5) | 118.3 (39.6) | 156 | 197.7 (62.8) | 71.7 (24.4) |
| T5 | ≥75 | 47 | 287.1 (92.2) | 123.0 (38.9) | 26 | 219.5 (87.4) | 78.3 (34.5) |
| T8 | <45 | 240 | 164.4 (111.7) | 69.9 (38.6) | 286 | 147.1 (76.3) | 45.4 (24.2) |
| T8 | 45–54 | 590 | 202.9 (115.1) | 83.4 (44.4) | 642 | 155.4 (72.6) | 48.8 (25.5) |
| T8 | 55–64 | 502 | 235.0 (103.7) | 100.7 (43.8) | 431 | 172.3 (81.3) | 56.9 (28.7) |
| T8 | 65–74 | 322 | 251.6 (95.0) | 108.9 (41.3) | 263 | 181.6 (74.8) | 61.5 (27.8) |
| T8 | ≥75 | 86 | 238.1 (105.4) | 105.9 (45.3) | 49 | 180.2 (76.1) | 61.7 (26.8) |
| T10 | <45 | 240 | 116.5 (73.1) | 51.4 (30.4) | 280 | 113.7 (64.5) | 36.5 (19.7) |
| T10 | 45–54 | 588 | 147.5 (94.5) | 62.1 (37.4) | 627 | 120.1 (61.7) | 39.0 (19.6) |
| T10 | 55–64 | 494 | 173.2 (90.5) | 73.7 (37.1) | 425 | 135.9 (69.9) | 45.1 (23.8) |
| T10 | 65–74 | 317 | 179.2 (75.4) | 77.7 (32.3) | 254 | 144.7 (62.1) | 49.5 (21.9) |
| T10 | ≥75 | 87 | 173.6 (83.8) | 77.9 (35.4) | 49 | 149.6 (60.7) | 51.2 (21.5) |
| L3 | <45 | 234 | 204.1 (116.0) | 83.0 (50.1) | 274 | 200.6 (97.1) | 69.6 (35.2) |
| L3 | 45–54 | 561 | 236.6 (129.8) | 96.0 (53.1) | 631 | 205.0 (90.3) | 70.7 (31.3) |
| L3 | 55–64 | 492 | 249.5 (117.0) | 103.5 (48.2) | 410 | 219.5 (91.9) | 76.4 (31.4) |
| L3 | 65–74 | 311 | 238.5 (102.9) | 101.8 (43.6) | 249 | 214.5 (80.2) | 77.3 (29.6) |
| L3 | ≥75 | 84 | 239.9 (110.3) | 104.1 (47.8) | 50 | 205.1 (66.8) | 73.9 (24.6) |

- Visceral fat area at L3 (CSVFA, cm², Table 4), age bands <45 / 45–54 / 55–64 / 65–74 / ≥75. Men: 190.8 (88.1) / 204.3 (100.6) / 242.6 (105.6) / 262.6 (110.3) / 283.5 (110.7). Women: 72.5 (64.5) / 95.3 (75.5) / 114.3 (77.8) / 136.5 (77.3) / 139.9 (74.3).
- Use for Specula: at T5 (mid-chest, above the breast), women carry more subcutaneous area than men at every age. At L3 (waist), the sexes are similar in subcutaneous area, but men carry about 2–3× the visceral area (my reading of the numbers above).
- Caveats: this is an older, heavier US cohort (mean BMI about 30). Table 1 prints a waist circumference of "31 (±18) in", which is implausible, so I did not use it.
- Licence: Invest Radiol 2025;60:95–104 (doi 10.1097/rli.0000000000001104). Europe PMC marks it not open access; the PMC copy is a free author manuscript. **Facts only.**

## 3. Mid-thigh muscle cross-section by sex (Hassler et al. 2021, Table 1)

128 Austrian adults (65 F, 63 M); MRI (Dixon fat and water images), slice at a marker mid-thigh; manual segmentation. Mean ± SD.

| Measure | Women (n = 65) | Men (n = 63) | Where |
|---|---|---|---|
| Age (y) | 46.12 ± 10.35 | 43.01 ± 11.59 | Table 1 |
| BMI | 23.09 ± 3.35 | 24.67 ± 2.59 | Table 1 |
| Waist / hip circumference (cm) | 77.38 ± 9.41 / 98.69 ± 8.12 | 87.46 ± 8.77 / 101.37 ± 6.51 | Table 1 |
| Muscle cross-sectional area (cm²) | 230.67 ± 29.13 | 336.18 ± 54.15 | Table 1 |

- **Do not use** the SAT and IMAT rows of this table. SAT is printed as "7542.11 ± 2740.52 cm²" for women, which is impossible for one thigh slice; the unit or scale is wrong in the source. Whether the muscle area covers one thigh or both is not stated in the text I read (**UNVERIFIED**).
- Licence: **CC BY** (Nutrients 14:112, doi 10.3390/nu14010112).
<!-- /data -->

## 4. Open imaging datasets (for later download; licence checked on the dataset page)

| Dataset | What | Size | Licence / terms | Flag |
|---|---|---|---|---|
| TotalSegmentator v2.0.1 (Wasserthal 2023), https://doi.org/10.5281/zenodo.10047292 | 1,228 clinical CTs with 117 segmented structures (both sexes) | 23.6 GB zip | **CC BY 4.0** | The structure list was not checked for a subcutaneous-fat label |
| Duke-Breast-Cancer-MRI (TCIA), https://www.cancerimagingarchive.net/collection/duke-breast-cancer-mri/ | 922 patients, DCE breast MRI plus 3-D breast/FGT segmentations | 368.41 GB | **CC BY-NC 4.0** (non-commercial) | **ADULTS-ONLY** link only; patient population |
| NLM Visible Human (male and female cryosections, CT, MRI), https://www.nlm.nih.gov/research/visible/getting_data.html | one female, one male whole body | not checked | NLM Terms and Conditions since July 2019 (no registration; not CC) | **ADULTS-ONLY** link only |
| Visible Korean (KISTI) female, http://vkh3.kisti.re.kr/ | sectioned female body | not checked | application via KISTI; terms not read | **ADULTS-ONLY** link only; UNVERIFIED |
| ANSUR II | already used in A13 and A3 | — | US Army public | already in repo |

## Sources (licence; accessed 2026-12-12)

| # | Source | Licence |
|---|---|---|
| F1 | Huang N-S, Quan C-L, Mo M, Chen J-J, Yang B-L, Huang X-Y, Wu J. A prospective study of breast anthropomorphic measurements, volume and ptosis in 605 Asian patients with breast cancer or benign breast disease. PLoS One 2017;12:e0172122. https://pmc.ncbi.nlm.nih.gov/articles/PMC5305059/ | CC BY |
| F2 | Wang D, Yi Y, Ren Y, Wu Y. Quantitative assessment of inframammary fold in Asians: an MRI study. Gland Surg 2023;12:1067–1074. https://pmc.ncbi.nlm.nih.gov/articles/PMC10493628/ | CC BY-NC-ND |
| F3 | Coltman CE, Steele JR, McGhee DE. Breast volume is affected by body mass index but not age. Ergonomics 2017;60(11). https://pubmed.ncbi.nlm.nih.gov/28532249/ | paywalled; abstract facts only (author list from the standard citation, not re-checked) |
| F4 | Marquardt JP, Tonnesen PE, Mercaldo ND, Graur A, Allaire B, Bouxsein ML, Samelson EJ, et al. Subcutaneous and visceral adipose tissue reference values from the Framingham Heart Study thoracic and abdominal CT. Invest Radiol 2025;60:95–104. https://pmc.ncbi.nlm.nih.gov/articles/PMC12233328/ | publisher ©; free author manuscript; facts only |
| F5 | Hassler E, Almer G, Reishofer G, et al. Investigation of the relationship between the mid-thigh adipose tissue distribution measured by MRI and serum osteocalcin: a sex-based approach. Nutrients 2021;14:112. https://pmc.ncbi.nlm.nih.gov/articles/PMC8747071/ | CC BY |
| D1–D4 | Dataset pages in §4 | as listed |

## Sources disagree

- **"Breast width":** 8.60 cm (MRI, internal medial-to-lateral on one axial slice, F2) vs 14.3 cm (surface base width, lateral to medial breast "rear", F1). These are different definitions, so do not mix them. For a surface mesh, use F1's BBW.
- **Projection:** 7.31 cm (MRI nipple to chest wall, prone, F2) vs 10.2 cm (standing, chest on the anterior axillary line to the mound apex, F1).
- **Volume:** 340 ± 109 mL (F1, formula, standing measurements) vs 372 ± 189 mL (F2, MRI) in two Chinese samples, vs a 48–3100 mL range in a broad sample of 356 women (F3).
- **Nipple to IMF:** 7.5 ± 1.6 cm (F1, standing) vs 9.12 ± 1.71 cm (F2, prone MRI) vs R10-B's 7.7 cm (Saudi, standing).

## Gaps

- **Measured transverse contours (outline coordinates) of the female trunk at breast, waist and hip levels.** Still not found as open numbers. TotalSegmentator (CC BY) could be processed to get them, but that is a download-and-compute job.
- **Breast volume and shape by band size or BMI band with SDs** from an open source (F3 is paywalled; the bra-size studies seen were paywalled or conference PDFs).
- **Subcutaneous fat thickness by site from imaging with SDs by sex** at limb sites (upper arm, thigh, calf). Only the area values above and the repo's Lipometer and skinfold data exist.
- **Upper-arm and calf transverse sections** (muscle and fat areas) by sex: not found this round.
- **Non-Asian, non-clinical breast anthropometry with SDs** (projection, base width): not found open. CAESAR was not checked this round; it is sold by SAE, so it is not open.
- Pregnancy and post-partum shape: not searched.
