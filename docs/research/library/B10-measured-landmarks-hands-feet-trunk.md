# B10 — Measured landmarks: face, fingers/toes, ankle, trunk profile (answer to the 2026-12-07 request)

> **Decision (Aron, 7 Dec 2026):** use the unclear-licence sources (Robbins 1983, Seal 2025, Vasanthakumar 2013) anyway, labelled with their licence status.

Prepared 2026-12-07 (Sydney) by Grok Bot for Claude / Specula. Request: `requests/2026-12-07-measured-data-request.md`.
Downloaded sources are in `sources/B10/`. Nothing was committed, pushed or sent.

**How to read this file.** "Read" means I opened the source and copied the number from its table or text.
"Image-verified" means I also looked at the page image. "Derived" means I did arithmetic on read values
(the sum or difference is mine). "Computed" means I computed it from the public ANSUR II CSVs. Units are as stated per row.
Licence rule used: public domain (US government/military report) or CC BY = clean. CC BY-NC-SA / CC BY-NC-ND are labelled
"NC". "Unclear" means I could not find a licence statement; those values are usable as facts with attribution but you
should decide. Never used: CAESAR, SMPL(-X), SCAPE, FLAME, BFM, AMASS. All data are adults unless marked.

## Summary table

| # | Item | Found? | Source | Licence |
|---|---|---|---|---|
| 1.1 | Gonion position vs tragion (depth, height, breadth) | **Yes, three seated dummy specs** (mid male 12 mm in front, 70 mm below, 13 mm medial; small female 13, 61, 12; large male 17, 70, 13) | Robbins 1983 Vol. 2 Table 4; Vol. 3 Tables 1–2 | Unclear (NHTSA/DOT, information exchange; used per Aron's 7 Dec 2026 decision) |
| 1.1 | Gonion height vs menton/stomion | **Partly** (gnathion is tabulated; stomion is not). Gonion sits 33 mm (mid male) / 19 mm (small female) / 21 mm (large male) above gnathion | Robbins 1983, same tables | Unclear, used per Aron's decision |
| 1.2 | Pogonion depth vs subnasale; lip protrusions | **Partly** (Celebi: soft Pg′ about 7 mm (M) / 9 mm (F) behind Sn, derived). Robbins has **gnathion**, not pogonion; clay-form midlines add labelled lip and nose-base/tip points (small female and large male) | Celebi 2013; Robbins 1983 Vol. 3 Tables 11–12 | CC BY 3.0; Robbins unclear, used per Aron's decision |
| 1.2 | Chin breadth; chin end radius | No | – | – |
| 1.3 | Zygion depth/height vs tragion | No (only bizygomatic breadth, already in ANSUR) | – | – |
| 1.4 | Tragion depth (back/front of head) | **Yes** (104 mm in front of the back-of-head plane, mid male) | Young 1988 (AAMRL-TR-88-010), #130 | Public domain, but design values, not measured means |
| 1.5 | Glabella depth vs sellion and tragion | **Yes** (full 3D vs tragion for three seated sizes; no tabulated sellion — clay "nasion" coincides with glabella) | Young 1988 #59, #112; Robbins 1983 Vol. 2 Table 4, Vol. 3 Tables 1–2 | PD; Robbins unclear, used per Aron's decision |
| 1.6 | Eye corners: ectocanthus depth/height | **Partly**: Young has ectocanthus (male design values). Robbins has **infraorbitale** (orbital rim, not the canthus), not endocanthion or ectocanthus | Young 1988 #46, #47; Robbins 1983 Tables 4 / 1 / 2 | PD; Robbins unclear, used per Aron's decision |
| 1.7 | Palpebral fissure height and inclination | **Yes** (3D, Caucasian and Chinese, by sex) | Gao et al. 2025 (QIMS), Table 2; Vasanthakumar 2013 | CC BY-NC-ND 4.0 (NC); Oman Med J: unclear |
| 1.8 | Globe position (exophthalmometry) | **Yes, Chinese only** (adult 15.7 ± 1.8 mm) | Wu et al. 2015, Sci Rep, Tables 1–2 | CC BY 4.0 |
| 1.9 | Pronasale vs subnasale (nose protrusion) | **Yes** (Young 24 mm mid male, regression). Robbins clay midlines: tip-to-"root/back of nose" 16 mm (small female) / 17 mm (large male) forward — those labels sit between the upper lip and the tip, so they are the nose base, not sellion | Young 1988 #101 (plus B1 3DFN); Robbins 1983 Vol. 3 Tables 11–12 | PD; Robbins unclear, used per Aron's decision |
| 1.10 | Alare, alar base depth | No (nasal breadth 36 mm only) | Young 1988 #97 | PD |
| 1.11 | Cheilion vs stomion | No | – | – |
| 1.12 | Labrale sup/inf depth | **Partly** (Young lip-to-wall; Celebi Ls/Li vs Sn–Pg′). Robbins clay midlines give a mid upper and lower lip (small female, large male) | Young 1988 #88; Celebi 2013; Robbins 1983 Vol. 3 Tables 11–12 | PD; CC BY 3.0; Robbins unclear, used per Aron's decision |
| 1.13 | Brow height, length, inner/outer ends | **Yes** (3D, lower brow margin; by sex and ethnicity) | Gao et al. 2025, Table 2 | CC BY-NC-ND 4.0 (NC) |
| 1.14 | Malar (cheek) prominence | No | – | – |
| 1.15 | Ear position vs tragion; inclination | **Partly** (ear length above tragion 29 mm; inclination 15.1°, n=40, weak) | Young 1988 #43–45; Acharya et al. 2025 | PD; CC BY 4.0 |
| 2.1 | Finger/thumb segment lengths | **Yes, full** (all five digits, by sex, n=1304 W / 1003 M) | Greiner 1991 (NATICK/TR-92/011) | Public domain |
| 2.2 | Finger joint breadths | **Yes** (thumb IP, PIP, DIP of digits 2–5) | Greiner 1991 | Public domain |
| 2.3 | Finger joint depths | No | – | – |
| 2.4 | Knuckle positions across the hand | **Partly** (palm-crease distance from the wrist baseline, crotch heights, digit heights); lateral positions not published | Greiner 1991 | Public domain |
| 2.5 | Toe lengths | **Yes, from two small non-US samples** | Seal et al. 2025 (heel to toe tip, India); Alabi et al. 2016 (tip to MTP crease, Nigeria) | Unclear; CC BY-NC-SA 3.0 (NC) |
| 2.6 | Toe breadths and base positions across the foot | No | – | – |
| 2.7 | Malleolus heights | **Yes** | White 1982 (NATICK/TR-83/010) Tables 10a, 11a; ANSUR II | Public domain |
| 2.8 | Malleolus protrusion | **Partly** (bimalleolar breadth; computed) | ANSUR II, TR-15/007 p.77 and CSV | Public domain |
| 3.1 | Trunk landmark depths vs plumb line | **Partly, seated only** (H-point frame, not a standing plumb line): cervicale/C7, T4–L5, suprasternale, acromion, nipples, max. abdominal protrusion, etc., for mid male, small female and large male | Robbins 1983 Vol. 2 Table 4; Vol. 3 Tables 1–2 (and clay midlines) | Unclear, used per Aron's decision |
| 3.2 | Standing kyphosis and lordosis by sex | **Yes** (two surface-scan studies) | Krejčí & Gallo 2016; Ohlendorf et al. 2023 | CC BY 4.0 both |
| 3.3 | Open 3D scan survey with landmark coordinates | No | – | – |

---

## 1. Face

Frame used by the head sources: Frankfurt-plane head; "wall" = the plane touching the back of the head
(Young 1988, standing, mid-size male aviator). Robbins 1983 uses an H-point frame, seated: +X anterior, +Y left, +Z up (three dummy sizes; see §1.1).

### 1.1 Gonion, pogonion, chin

**Robbins 1983 head landmarks (seated dummy specifications; now read from Aron's PDF).**
Robbins, D.H. (1983). *Anthropometric Specifications for Mid-Sized Male Dummy, Volume 2* (UMTRI-83-53-2) and *Anthropometric Specifications for Small Female and Large Male Dummies, Volume 3* (UMTRI-83-53-3). University of Michigan Transportation Research Institute, for NHTSA (contract DTNH22-80-C-07502), December 1983. Combined GPO printing, 1985. Local copy: `sources/B10/robbins-1983-vol2-mid-male.pdf` (214 pages; both volumes). Licence: NHTSA-funded DOT report, disseminated "in the interest of information exchange"; no explicit licence text. **Used per Aron's decision of 7 Dec 2026, labelled as licence unclear.**

What the report says these numbers are: they are **anthropometric specifications for three seated dummies**, "derived from the original data given in Volume 1 of this report" and from the literature (McConville et al. 1980; Reynolds et al. 1981; Young et al. 1983), and "incorporated in the surface form" (Vol. 2, §4.0). They are **single design-specification coordinates, not population means ± SD**. The "current study" sizes given in Vol. 3 §2.1 for comparison with Reynolds are: small female 151.1 cm, 46.4 kg; large male 186.4 cm, 102.6 kg. The mid-size male UMTRI 1983 sample compared with Reynolds in Vol. 2 §3.0 is 175.1 cm, 168.8 lb (76.6 kg). Posture is **seated** (automotive H-point), not standing.

**Coordinate system (H-point, subscript H, millimetres).** Origin: the midpoint of the line joining the left and right H-points (Vol. 2 §3.0 and §4.0). Sign convention, as the tables and the note on Table 6 show: **+X is anterior** (the feet have large positive X; the head has negative X), **+Y is the left side of the body** ("The positive sign on YH refers to the left side of the body"), **+Z is superior**.

**Table A — Head surface landmarks relative to the H-point (mm), image-verified.** Mid-size male: Vol. 2 Table 4, printed pp. 16–18 (the table also has a skeletal column; surface is used here unless noted). Small female: Vol. 3 Table 1, printed pp. 19–21. Large male: Vol. 3 Table 2, printed pp. 22–24. Nuchale is marked * = "landmark location determined by construction."

| Landmark | Mid-size male (X, Y, Z) | Small female (X, Y, Z) | Large male (X, Y, Z) |
|---|---|---|---|
| Glabella | −80, 0, 651 | −90, 0, 578 | −111, 0, 684 |
| Infraorbitale L / R | −96, ±34, 620 | −103, ±32, 550 | −128, ±37, 650 |
| Tragion L / R | −185, ±83, 614 | −180, ±67, 545 | −212, ±83, 646 |
| Gonion L / R | −173, ±70, 544 | −167, ±55, 484 | −195, ±70, 576 |
| Gnathion | −101, 0, 511 | −91, 0, 465 | −108, 0, 555 |
| Nuchale* (Table 4 / 1 / 2) | −262, 0, 579 | −247, 0, 517 | −293, 0, 612 |

Mid-size male **skeletal** column (Table 4), for the same points: glabella −87, 0, 651; infraorbitale −99, ±34, 620; tragion −185, ±76, 614; gonion −173, ±67, 549; gnathion −107, 0, 517. (No skeletal nuchale.)

**Flag — nuchale X is inconsistent inside Vol. 2.** Table 4 surface nuchale is **−262**, 0, 579. Section 6.1 (Head Plane), which estimates nuchale from McConville et al. to define the head segmentation plane, prints **−279**, 0, 579, with gonion −173, ±70, 544 (those gonion values match Table 4). The 17 mm difference is the report's, not a reading error. I use the Table 4 surface value as the one "incorporated in the surface form," and I keep the §6.1 figure only as a flag.

**Derived, surface landmark minus left tragion (mm; mine).** +X = in front of tragion, +Z = above it, Y shown as "medial" = towards the midline (tragion Y minus gonion/infraorbitale Y).

| Relative to tragion | Mid-size male | Small female | Large male |
|---|---|---|---|
| Gonion | 12 in front, 70 below, 13 medial | 13 in front, 61 below, 12 medial | 17 in front, 70 below, 13 medial |
| Glabella | 105 in front, 37 above | 90 in front, 33 above | 101 in front, 38 above |
| Gnathion | 84 in front, 103 below | 89 in front, 80 below | 104 in front, 91 below |
| Infraorbitale (same side) | 89 in front, 6 above, 49 medial | 77 in front, 5 above, 35 medial | 84 in front, 4 above, 46 medial |
| Nuchale (Table value) | 77 behind, 35 below | 67 behind, 28 below | 81 behind, 34 below |
| Gonion above gnathion | 33 | 19 | 21 |

**Finding that matters for the engine.** The "10 mm in front of tragion" estimate for gonion is supported for all three seated specs (12 / 13 / 17 mm). The "picture check" that put gonion under or behind the earlobe is not supported. Infraorbitale is the lower orbital rim, about 4–6 mm above tragion and 77–89 mm in front — it is **not** an eye corner (ectocanthus / endocanthion are not in these tables). The report mentions sellion as a defining plane of the head axis system (Vol. 2 §7.1) but does **not** tabulate a sellion coordinate.

**Clay-form midline, labelled face points (Vol. 3 only; image-verified).** These are points on the built clay surface form, not independently measured landmarks; a few differ from Table 1/2 by up to about 10 mm (small-female clay suprasternale is −152, 0, 400 vs Table 1 −144, 0, 391). Small female: Vol. 3 Table 11, printed pp. 36–37. Large male: Vol. 3 Table 12, printed pp. 43–44. Mid-size male Table 9 (Vol. 2, printed p. 63) is an unlabelled stream along the same path, so I do not assign names to those points.

| Clay point (as labelled) | Small female (X, Y, Z) | Large male (X, Y, Z) |
|---|---|---|
| Front of chin, low (SF) / Front of chin (LM) | −91, 0, 467 | −108, 0, 554 |
| Lower / bottom lip (mid) | −87, 0, 496 | −108, 0, 586 |
| Top lip (mid) | −85, 0, 506 | −106, 0, 597 |
| "Root of nose" (SF) / "Back of nose" (LM) | −89, 0, 518 | −110, 0, 614 |
| Tip of nose | −73, 0, 531 | −93, 0, 624 |
| "Nasion" (SF) / "Nasion/Glabella" (LM) | −89, 0, 578 | −111, 0, 670 |
| Top of head (first labelled / highest listed) | −185, 0, 667 | (−206, 0, 778 is the highest Z on the LM midline) |

The "root/back of nose" sits between the upper lip and the tip on the way up the face, so it is the **nose base** (subnasale region), not sellion. Derived tip-ahead-of-base: 16 mm (small female), 17 mm (large male). The clay "nasion" for the small female is at the same place as Table 1 glabella (−90, 0, 578); the large male combines the two names, and that point (−111, 0, 670) is 14 mm below Table 2 glabella (−111, 0, 684), so I would not treat clay "nasion" as a distinct sellion. Mid-size male gnathion (−101, 0, 511) and glabella (−80, 0, 651) remain the Table 4 landmarks.

An SAE paper on the WorldSID dummy has a clean 3D landmark table, but it is © SAE and says it may not be copied, so I did not use or quote it and deleted my copy.

**Pogonion / lips vs subnasale (soft-tissue cephalometry).** Celebi, A.A., Tan, E., Gelgor, I.E., Colak, T., Ayyildiz, E. (2013). *Comparison of Soft Tissue Cephalometric Norms between Turkish and European-American Adults.* The Scientific World Journal 2013:806203. https://pmc.ncbi.nlm.nih.gov/articles/PMC3606791/ . CC BY 3.0 (Crossref and the PMC page both say so). Table 2 (by sex).
Sample: 96 Turkish adults, 48 men (mean age 22.6) and 48 women (21.4), aged 20–27, Class I occlusion, from an orthodontic clinic (not a random population). Lateral cephalograms, natural head position, lips at rest. Legan–Burstone landmarks (G′ = soft glabella, Sn, Ls, Li, Pg′ = soft pogonion; "G vertical" = line through G′ perpendicular to the horizontal plane (7° above sella–nasion)).

| Variable (mm unless noted) | Men mean ± SD | Women mean ± SD |
|---|---|---|
| Maxillary prognathism (G vertical to Sn) | 5.2 ± 3.7 | 5.8 ± 4.0 |
| Mandibular prognathism (G vertical to Pg′) | −1.9 ± 7.6 | −3.5 ± 6.9 |
| Upper lip protrusion (Ls to the Sn–Pg′ line) | 3.9 ± 1.7 | 2.8 ± 2.1 |
| Lower lip protrusion (Li to the Sn–Pg′ line) | 2.4 ± 1.9 | 2.1 ± 1.6 |
| Mentolabial sulcus (depth from the Li–Pg′ line) | −5.4 ± 1.6 | −5.9 ± 1.6 |
| Facial convexity angle (G–Sn–Pg′, °) | 13.6 ± 4.2 | 14.7 ± 5.1 |
| Interlabial gap | 1.1 ± 1.4 | 1.1 ± 1.7 |

Derived by me (difference of means, sign as defined above): **Pg′ lies about 7.1 mm (men) and 9.3 mm (women) behind Sn** (5.2 − (−1.9); 5.8 − (−3.5)).
The paper's Table 1 also prints "European-American" comparison values (pooled sexes: G vertical–Sn 6 ± 3, G vertical–Pg′ 0 ± 4, Ls 3 ± 1, Li 2 ± 1) credited to Legan & Burstone 1980; I did not open that original, so treat these as second-hand.
Compared with the engine: pogonion "about 10.0 mm (9.2) behind the lips' line" is the right size order; the measured Pg′-behind-Sn is 7.1 (M) / 9.3 (F) (Turkish orthodontic sample, soft tissue, in the cephalogram midline). The engine's "2 mm behind the profile line" for the lips is measured here as the lips being 2–4 mm **in front of** the Sn–Pg′ line, which is a different reference line, so do not compare them directly.
**Not found:** chin breadth, chin end radius, gonion height vs menton or stomion.

### 1.2 Depth of head landmarks relative to tragion (Young 1988 design values)

Source: *Anthropometry and Mass Distribution for Human Analogues, Volume I: Military Male Aviators.* AAMRL-TR-88-010 / NBDL-87R003 / NAMRL-1334 / NADC-88036-60 / USAFSAM-TR-88-6 / USAARL 88-5, March 1988 (Anthropology Research Project, Yellow Springs, OH; author line not legible in my OCR). Distribution: "Approved for public release; distribution unlimited" (US government/military = public domain). Copy used: https://archive.org/details/DTIC_ADA304353 (DTIC ADA304353; apps.dtic.mil refused curl). Table 1, "Design values (cm)". Printed pages 14, 18, 22, 24, 26, 28. All values below image-verified.
**What these are:** "Small / Mid / Large" = 3rd / 50th / 95th percentile stature and weight (168.1 / 178.4 / 188.6 cm stature), with each dimension estimated by the report from a 1960s–80s survey regression. They are design values, not measured means, and they are for male aviators only. No female table.

| # | Dimension (as defined in the report) | Small | Mid | Large |
|---|---|---|---|---|
| 130 | Tragion to wall (horizontal, tragion to back-of-head plane) | 10.2 | **10.4** | 10.5 |
| 47 | Ectocanthus to wall | 17.5 | **17.8** | 18.1 |
| 59 | Glabella to wall | 20.0 | **20.4** | 20.8 |
| 112 | Sellion to wall | 19.8 | **20.2** | 20.6 |
| 121 | Subnasale to wall | 20.6 | **21.1** | 21.5 |
| 88 | Lip protrusion to wall (most protruding point of the lips) | 20.7 | **21.2** | 21.7 |
| 107 | Pronasale to wall | deleted by the authors (inconsistent with #121) | | |
| 101 | Nose protrusion (pronasale to subnasale) | 2.0 | **2.4** | 2.8 |
| 100 | Nose length (subnasale to sellion) | 5.0 | 5.1 | 5.3 |
| 97 | Nasal breadth | 3.5 | 3.6 | 3.6 |
| 129 | Tragion to top of head | 13.2 | **13.5** | 13.7 |
| 46 | Ectocanthus to top of head | 11.7 | 12.0 | 12.2 |
| 111 | Sellion to top of head | 10.5 | 10.8 | 11.0 |
| 106 | Pronasale to top of head | 14.5 | 14.8 | 15.0 |
| 120 | Subnasale to top of head | 15.8 | 16.1 | 16.5 |
| 119 | Stomion to top of head | 18.0 | 18.4 | 18.8 |
| 94 | Menton to top of head | 22.3 | 22.8 | 23.3 |
| 43 / 44 / 45 / 42 | Ear length / ear length above tragion / ear protrusion / ear breadth | 6.4 / 2.9 / 2.1 / 3.7 | 6.6 / 2.9 / 2.2 / 3.8 | 6.9 / 3.0 / 2.3 / 3.9 |

Derived (mid male, mm; mine): relative to tragion, forward: ectocanthus 74, sellion 98, glabella 100, subnasale 107, lips 108, pronasale 131 (subnasale + nose protrusion). Relative to tragion, height: ectocanthus +15 (above), sellion +27, pronasale −13 (below), subnasale −26, stomion −49, menton −93.
Ear centre: ear length 66 with 29 above tragion means 37 below, so the ear's long-axis midpoint is about 4 mm **below** tragion's height (engine: same height).
Check against ANSUR II (computed): head length 199.5 ± 7.0 mm (M), 189.8 ± 7.4 (F), so half head length is about 100 mm (M). The tragion's 104 mm from the back plane is therefore about 4 mm in front of mid-head, and glabella is about 100 mm in front of tragion. The engine's "tragion at the head joint's depth" and "glabella 4 mm in front of half the head length" are both inside about 4 mm of these. The eyes' ectocanthus at 74 mm in front of tragion is the number to use for outer eye corner depth.
**Not found:** inner eye corner (endocanthion) depth; any of these for women.

### 1.3 Eyes: fissure height, tilt, globe position

**Palpebral fissure (3D).** Gao, T., Guo, Y., Rokohl, A.C., et al. (2025). *Racial and sexual differences of eyebrow and eyelid morphology: three-dimensional analysis in young Caucasian and Chinese populations.* Quantitative Imaging in Medicine and Surgery. doi:10.21037/qims-24-1113 (qims.amegroups.org). Licence: CC BY-NC-ND 4.0 (NC, no derivatives; the journal page states it). Table 2. n = 147 volunteers (294 eyes): Chinese men 19, Chinese women 27, Caucasian men 42, Caucasian women 59; ages 18–30, 3D photographic surface models, 32 landmarks. Mean ± SD, mm unless noted.

| Measure | Caucasian M | Caucasian F | Chinese M | Chinese F |
|---|---|---|---|---|
| PFH (palpebrale superius to inferius) | 11.61 ± 1.02 | 11.63 ± 1.04 | 10.73 ± 1.17 | 11.52 ± 1.08 |
| PFW (endocanthion to exocanthion) | 31.15 ± 1.96 | 29.69 ± 1.63 | 30.24 ± 1.96 | 28.63 ± 1.87 |
| PFH/PFW | 0.37 ± 0.03 | 0.39 ± 0.03 | 0.36 ± 0.03 | 0.40 ± 0.03 |
| Canthal tilt in 2D, CT_2D (angle Ex–En–En′, °) | 179.22 ± 2.75 | 177.60 ± 2.57 | 175.11 ± 3.03 | 173.99 ± 2.93 |
| Intercanthal (EnD) | 32.12 ± 2.54 | 30.35 ± 2.39 | 37.28 ± 2.69 | 36.06 ± 3.02 |
| Outer intercanthal (ExD) | 92.55 ± 4.18 | 87.90 ± 3.55 | 95.67 ± 4.52 | 91.13 ± 4.14 |
| Pupil distance (PD) | 63.93 ± 3.25 | 60.36 ± 2.86 | 65.34 ± 3.42 | 62.03 ± 3.27 |

Compared with the engine: opening height 10.0 mm (9.7) is 1.6 mm lower than the Caucasian 11.6 mm; the ratio 0.35 is a bit below the measured 0.37 (M) / 0.39 (F). Tilt: if tilt = 180° − CT_2D (my reading; the paper does not state a sign convention), Caucasian men are about 0.8°, women about 2.4°, Chinese men 4.9°, women 6.0°, below the engine's 4° for Caucasian faces. The 3D canthal-tilt row (CT) has heavy outliers (medians differ from means by up to 9°), so I did not use it.
Second source for inclination: Vasanthakumar, P., Kumar, P., Rao, M. (2013), *Anthropometric Analysis of Palpebral Fissure Dimensions and its Position in South Indian Ethnic Adults*, Oman Med J 28(1):26–32, doi:10.5001/omj.2013.06, PMC3562989. Licence: no statement found on the PMC page or Crossref, so unclear. n = 200 (100 M, 100 F), aged 18–26, frontal photographs. PFI (angle between the horizontal line through the medial canthi and the line to the lateral canthus) 5.05 ± 2.47° (M), 6.10 ± 2.85° (F); PFH measured "over the pupil" 11.30 ± 1.66 (M), 11.58 ± 1.65 (F); PFW 31.08 ± 1.79 (M), 29.90 ± 2.18 (F).

**Globe position (Hertel).** Wu, D., Liu, X., Wu, D., Di, X., Guan, H., Shan, Z., et al. (2015). *Normal Values of Hertel Exophthalmometry in a Chinese Han Population from Shenyang, Northeast China.* Scientific Reports 5:8526. https://www.nature.com/articles/srep08526 . CC BY 4.0 (verified on the page and Crossref). Hertel/Luedde measure "the distance of the corneal apex from the level of the lateral orbital rim" (paper's wording). Tables 1 and 2, adults aged 20–69, n = 582 (women 295, men 287). Exophthalmometric value, mm, mean ± SD:

| Adults | Left eye | Right eye |
|---|---|---|
| All (n = 582) | 15.7 ± 1.8 | 15.7 ± 1.8 |
| Women (n = 295) | 15.7 ± 1.8 | 15.8 ± 1.8 |
| Men (n = 287) | 15.8 ± 1.8 | 15.7 ± 1.8 |

Percentiles of EV for adults (95th / 97.5th / 99th): 19.0 / 19.0 / 20.2 (left), 19.0 / 19.0 / 21.0 (right). Inter-orbital distance (between lateral rims) 111.0 ± 4.0 mm, range 90–122.
This is **Chinese only**; I found no open adult Caucasian Hertel table I could read. It gives the cornea's front 15.7 mm ahead of the lateral rim plane, which is a different reference from the engine's "eye set back 12 mm" (to what is not stated in the request), so only a landmark-defined comparison is possible.
**Not found:** corneal-apex-to-sellion, inner and outer corner depth relative to the corneal apex.

### 1.4 Nose, nostril wings, mouth corners
- Pronasale vs subnasale: Young #101, 2.0 / **2.4** / 2.8 cm (S/M/L), a design value (see §1.2). The 3DFN number already filed in B1 table 3 (21.05 / 19.88 mm) is the measured one. Robbins clay midlines (see the table in §1.1) give a tip 16 mm (small female) / 17 mm (large male) in front of the labelled nose-base point, and 13 / 10 mm above it; those are clay-form points, not measured means, and they are smaller than Young's 24 mm mid-male design value.
- Alare, alar-base depth, cheilion: **not found in an open source.** (Young gives nasal breadth 3.5 / 3.6 / 3.6 cm only. The 3DFN controlled-access coordinates would hold these but are not open.)

### 1.5 Brows

Same Gao et al. 2025 source, Table 2 (3D, 18–30 y, mean ± SD mm). "Lower eyebrow margin" landmarks (E…) are measured to the matching palpebral-margin point (Ps = upper lid margin above the pupil).

| Measure | Caucasian M | Caucasian F | Chinese M | Chinese F |
|---|---|---|---|---|
| EPD: lower brow margin to Ps (over the pupil) | 9.48 ± 2.22 | 10.93 ± 2.32 | 10.45 ± 2.72 | 10.86 ± 2.29 |
| EEnD: lower brow margin (medial end) to endocanthion | 17.36 ± 1.99 | 17.52 ± 2.32 | 18.55 ± 2.68 | 19.42 ± 2.43 |
| EExD: lower brow margin (lateral end) to exocanthion | 15.92 ± 2.89 | 18.53 ± 2.86 | 13.55 ± 2.31 | 15.21 ± 3.54 |
| EPDl: brow to lateral lid margin | 11.91 ± 2.59 | 14.23 ± 2.49 | 10.55 ± 2.72 | 11.48 ± 3.12 |
| EL: lower eyebrow length (curve, medial end to lateral end) | 69.54 ± 5.79 | 61.37 ± 6.10 | 68.54 ± 7.02 | 61.99 ± 5.84 |

Compared with the engine: brow length 45.7 mm (44.3) is far below the measured 61–70 mm (the measured value is a curve length along the lower margin, longer than a chord; the paper does not state the chord). Brow height: the lower margin sits 9.5 (CaM) to 10.9 (CaF) mm above the upper lid margin at the pupil; adding about half the fissure height (about 5.8 mm) gives roughly 15–17 mm above the pupil-level centre line (derived, rough). Brow thickness is not given, so "25 mm above the eye line" to the brow centre cannot be confirmed or refuted here, but the measured lower margin is lower than 25 mm.
**Not found:** brow peak position, ridge depth.

### 1.6 Cheekbone, malar prominence
Zygion depth/height relative to tragion and malar prominence: **not found in an open source.** (ANSUR II has bizygomatic breadth M 142.6 ± 6.2, F 133.8 ± 5.6 mm, computed, already in use.)

### 1.7 Ear
- Position and size: Young 1988 #42–45 (table in 1.2): ear protrusion (ear to mastoid) 2.1 / 2.2 / 2.3 cm; ear length above tragion 2.9 / 2.9 / 3.0 cm.
- Inclination: Acharya, S., Gupta, C., Palimar, V., Kalthur, S.G. (2025). *Morphological and Morphometric analysis of Human External Ear with its Implications in Sex and Stature Estimation.* F1000Research 14:119, doi:10.12688/f1000research.160629.3, PMC12032520. CC BY 4.0 (Crossref and the PMC page). Table 2 (sides pooled across sexes): ear inclination angle (angle between the ear's length and the vertical, goniometer) right 15.1 ± 0.77°, left 14.6 ± 0.81°. Sample: 40 young South Indian adults. **Weak**: the SD of 0.77° looks like a standard error, n = 40, one ethnic group, no sex split read. It agrees with the engine's 15° only loosely.
- Otobasion superius/inferius distance ("morphological ear length") and tragion-relative position in 3D: **not found.** The 2025 UMTRI ear model (Reed et al., Int J Ind Ergonomics 107:103738) is © Elsevier with no open licence, and I found no inclination or tragion-offset number in its text; I excluded it and deleted my copy.

---

## 2. Fingers, toes, ankle

### 2.1 Hand: Greiner 1991 (public domain)
Greiner, T.M. (1991). *Hand Anthropometry of U.S. Army Personnel.* Technical Report NATICK/TR-92/011, U.S. Army Natick RD&E Center, Dec 1991, DTIC ADA244533. Copy: https://archive.org/details/DTIC_ADA244533 . Public release, US government report. Population: the 1987–88 ANSUR survey (US Army personnel), **1003 men and 1304 women**, hands digitised from photographs on a "photobox". One table page per dimension (dimension N is on PDF page 55 + 2N; the report numbers dimensions 1–86, "Summary Statistics and Percentiles", Chapter II).
Landmark definitions as the report gives them (pp. 19–29, read): the **wrist-crease baseline** joins the ulnar edge (landmark 2) and the radial edge (landmark 38) of the distal wrist crease and "approximates the axis of rotation for the wrist"; **digit height** = perpendicular distance from the digit tip to that baseline; **crotch heights** are measured from the baseline likewise; **tip to wrist crease length** = distance from the tip to the baseline measured along the axis of the digit. For digits 2–5 (measured along the digit axis): *distal phalanx link* = tip to the centre of the DIP joint; *medial* = DIP centre to PIP centre; *proximal* = PIP centre to the proximal transverse palm crease; *link length* = tip to the proximal transverse palm crease; *metacarpal link* = proximal transverse palm crease to the wrist baseline; *digit length* = distance between the digit's base landmark (e.g. landmark 7 for digit 2) and the tip. For the thumb the report defines straight-line distances between landmarks: link = tip (33) to the base of the first metacarpal on the thenar crease (41); metacarpal link = 40 to 41; proximal phalanx link = 40 to 15 (IP joint); distal phalanx link = 33 to 15.
Units: cm. Mean ± SD (SD printed on the table; both read from the OCR text and one table (dimension 17, the index link) checked against the page image). Women | Men.

**Segments (link lengths as defined above):**

| Digit | Metacarpal link (palm crease to wrist baseline) | Proximal | Middle | Distal | Link (tip to palm crease; thumb: tip to 41) | Tip to wrist crease |
|---|---|---|---|---|---|---|
| 1 thumb | 7.57 ± 0.70 \| 8.23 ± 0.71 | 1.92 ± 0.29 \| 2.11 ± 0.30 | (none) | 3.08 ± 0.24 \| 3.45 ± 0.26 | 11.05 ± 0.69 \| 12.34 ± 0.72 | 12.57 ± 0.87 \| 13.79 ± 0.87 |
| 2 index | 6.96* \| 7.68 ± 0.48 | 5.65 ± 0.53 \| 6.08 ± 0.59 | 2.11 ± 0.22 \| 2.26 ± 0.24 | 2.55 ± 0.21 \| 2.84 ± 0.23 | 10.02 ± 0.64 \| 10.83 ± 0.69 | 16.99 ± 0.93 \| 18.52 ± 0.99 |
| 3 middle | 7.81 ± 0.56 \| 8.46 ± 0.60 | 4.97 ± 0.44 \| 5.48 ± 0.50 | 2.51 ± 0.27 \| 2.64 ± 0.28 | 2.55 ± 0.21 \| 2.84 ± 0.23 | 10.03 ± 0.64 \| 10.99 ± 0.70 | 17.84 ± 0.98 \| 19.45 ± 1.03 |
| 4 ring | 7.16 ± 0.53 \| 7.81 ± 0.56 | 4.84 ± 0.34 \| 5.29 ± 0.40 | 2.28 ± 0.26 \| 2.43 ± 0.26 | 2.61 ± 0.22 \| 2.96 ± 0.24 | 9.73 ± 0.59 \| 10.69 ± 0.65 | 16.89 ± 0.98 \| 18.50 ± 1.02 |
| 5 little | 6.79 ± 0.59 \| 7.39 ± 0.60 | 3.78 ± 0.30 \| 4.15 ± 0.36 | 1.63 ± 0.22 \| 1.75 ± 0.22 | 2.37 ± 0.20 \| 2.73 ± 0.23 | 7.76 ± 0.54 \| 8.60 ± 0.59 | 14.55 ± 0.94 \| 15.99 ± 0.98 |

*Index metacarpal, women: the cm cell was unreadable in the OCR; 6.96 is the printed inches value (2.74 in) times 2.54, so it is derived. Its SD (0.49) is read.
Internal checks (mine): metacarpal link + link = tip-to-wrist-crease for digits 3, 4, 5 exactly (e.g. 7.81 + 10.03 = 17.84) and for the index (6.96 + 10.02 = 16.98 ≈ 16.99), as the definitions say they should. Digits 3–5: proximal + middle + distal = link (4.97 + 2.51 + 2.55 = 10.03; 4.84 + 2.28 + 2.61 = 9.73). Thumb: metacarpal + proximal + distal = tip to wrist crease (7.57 + 1.92 + 3.08 = 12.57 W; 8.23 + 2.11 + 3.45 = 13.79 M) although the report defines them as straight landmark-to-landmark distances. **Flags:** (a) for the index, proximal + middle + distal = 10.31, which is 0.29 more than the printed link 10.02 (the percentile columns agree with the printed means, so this is the report's own inconsistency, not OCR); (b) the thumb's "metacarpal link" (7.57) is far longer than a thumb metacarpal and its proximal link (1.92) is short; I could not resolve what landmarks 40 and 41 are, so use the thumb's link and tip-to-crease lengths with confidence and the thumb split with caution; (c) the **metacarpal link ends at the palm crease, not at the MCP joint centre**, so it is not a bone length.

**Joint breadths (cm; interphalangeal joint breadth, Women | Men):** thumb IP 2.06 ± 0.13 | 2.40 ± 0.13. Proximal IP (PIP) / distal IP (DIP): index 1.99 ± 0.13 / 1.73 ± 0.12 | 2.30 ± 0.16 / 2.01 ± 0.15; middle 1.93 ± 0.13 / 1.71 ± 0.11 | 2.25 ± 0.16 / 1.98 ± 0.14; ring 1.84 ± 0.12 / 1.58 ± 0.11 | 2.14 ± 0.15 / 1.85 ± 0.14; little 1.65 ± 0.11 / 1.47 ± 0.11 | 1.92 ± 0.13 / 1.74 ± 0.13. (Circumferences at the same joints are also printed: dimensions 5, 14, 16, 26, 28, 38, 40, 50, 52.) There are no MCP breadths and no joint **depths** (thickness) in this report: **not found.**

**Digit heights above the wrist-crease baseline and free lengths (cm, Women | Men):**

| Digit | Free digit length | Digit height (tip above baseline) |
|---|---|---|
| 1 | 6.35 \| 6.97 | 9.26 ± 0.73 \| 10.03 ± 0.74 |
| 2 | 6.96 \| 7.53 (SD 0.46 \| 0.49) | 16.51 ± 0.90 \| 18.00 ± 0.95 |
| 3 | 7.72 \| 8.38 (SD 0.51 \| 0.54) | 17.79 ± 0.98 \| 19.41 ± 1.03 |
| 4 | 7.22 \| 7.92 (SD 0.50 \| 0.52) | 16.46 ± 0.96 \| 18.02 ± 1.01 |
| 5 | 5.83 \| 6.47 (SD 0.46 \| 0.49) | 13.21 ± 0.88 \| 14.54 ± 0.94 |

(Digit 1 free-length SDs were not captured.)

**Crotch heights (web between digits, above the baseline, cm, Women | Men):** crotch 1 (thumb–index) 6.28 ± 0.46 | 6.91 ± 0.47; crotch 2 (index–middle) 10.05 ± 0.57 | 11.04 ± 0.61; crotch 3 (middle–ring) 10.03 ± 0.60 | 10.99 ± 0.64; crotch 4 (ring–little) 8.79 ± 0.58 | 9.66 ± 0.62.
Hand context (cm, Women | Men): measured hand breadth 7.95 ± 0.38 | 9.04 ± 0.42; palm length 10.09 ± 0.57 | 11.05 ± 0.60; wrist breadth 5.70 ± 0.34 | 6.58 ± 0.45; hand length measured 19.41 (men; women cell unread) ± 0.99.
**Knuckles across the hand:** the report gives, for each digit, the distance **along** the hand from the wrist baseline to the proximal transverse palm crease (the metacarpal link, table above; the crease lies just beyond the MCP joint), and the web (crotch) heights, but publishes **no lateral (across-hand) coordinate** for any knuckle, only the total hand breadth. Not found.

### 2.2 Toes
- **Seal, S., Sahani, R., Das, D., Pal, S., Guleria, A., Chitara, N., Meena, R., Krishan, K. (2025).** *Anthropometric measures to evaluate sex and stature from foot dimensions in a population of North-west India.* Eur J Anat 29(2):181–191, doi:10.52083/UJQE5909, https://eurjanat.com/ . **Licence: no statement found (Crossref empty), so unclear.** 205 young adults (128 M, 77 F), aged 17–26, Rajasthan, India. Measures are **heel-to-toe-tip lengths** (pternion to the anterior-most point of each toe, anthropometric rod compass, cm), so they place the toe tips along the foot axis. Table 2 (men), Table 3 (women), mean ± SD, cm, left | right:

| Toe | Men L | Men R | Women L | Women R |
|---|---|---|---|---|
| T1 (hallux) | 23.40 ± 1.11 | 23.13 ± 1.03 | 21.44 ± 1.27 | 21.30 ± 1.35 |
| T2 | 22.87 ± 1.14 | 22.74 ± 1.10 | 20.92 ± 1.41 | 20.85 ± 1.45 |
| T3 | 22.00 ± 1.18 | 21.93 ± 1.13 | 20.14 ± 1.47 | 20.18 ± 1.48 |
| T4 | 20.61 ± 1.24 | 20.60 ± 1.15 | 18.86 ± 1.52 | 19.02 ± 1.47 |
| T5 | 19.04 ± 1.31 | 18.99 ± 1.00 | 17.37 ± 1.49 | 17.53 ± 1.40 |
| Ball breadth | 9.95 ± 0.62 | 10.03 ± 0.62 | 8.75 ± 0.52 | 8.69 ± 0.53 |
| Heel breadth | 6.11 ± 0.41 | 6.07 ± 0.40 | 5.43 ± 0.44 | 5.44 ± 0.41 |

Derived: toe-tip stations behind the longest toe, men (right, cm): T1 0, T2 −0.39, T3 −1.20, T4 −2.53, T5 −4.14; women: 0, −0.45, −1.12, −2.28, −3.77. The sample's feet are shorter than ANSUR II's (US foot length M 271 mm, F 246 mm computed), so use these as **proportions** behind the longest toe, not absolute lengths. Note that in this sample T1 is the longest toe on average; the engine can use T2 if it models a Greek/Morton foot.
- **Alabi, S.A., Didia, B.C., Oladipo, G.S., et al. (2016).** *Evaluation of sexual dimorphism by discriminant function analysis of toe length (1T–5T) of adult Igbo populace in Nigeria.* Nigerian Medical Journal 57(4):226–232, doi:10.4103/0300-1652.188351, PMC4995814. **Licence CC BY-NC-SA 3.0 (NC, share-alike; stated on the PMC page).** 420 Igbo adults (210 M, 210 F), 18–65 (mean 25.3 M, 24.6 F), digital caliper. **Toe length = tip of the toe to the proximal metatarsophalangeal crease of that toe, fully extended.** Mean ± SD, mm, right foot: men 1T 49.63 ± 4.43, 2T 36.92 ± 5.14, 3T 30.35 ± 4.95, 4T 25.55 ± 3.97, 5T 22.21 ± 2.94; women 1T 45.73 ± 4.07, 2T 33.31 ± 4.66, 3T 26.63 ± 4.02, 4T 22.89 ± 3.43, 5T 19.77 ± 2.70. Left foot: men 49.16 ± 4.32, 36.82 ± 5.16, 30.88 ± 4.91, 26.13 ± 3.99, 22.46 ± 3.24; women 45.33 ± 4.05, 33.05 ± 4.70, 27.27 ± 4.29, 23.10 ± 3.36, 19.81 ± 2.59. This is one Nigerian sample, and gives free toe length (the visible toe), not foot position.
**Not found:** per-toe breadth, per-toe base position across the foot, toe heights. Neither a US military nor an open footwear survey table for these turned up. The 2022 PLOS One foot-3D paper I checked (diabetes and weight-bearing, pone.0264233) does not publish toe lengths. The estimates stay the engine's own.

### 2.3 Ankle: malleolus height and protrusion
- **White, R.M. (1982).** *Comparative Anthropometry of the Foot.* NATICK/TR-83/010, U.S. Army Natick R&D Laboratories, Dec 1982, DTIC ADA126189 (public release, distribution unlimited). Copy: https://archive.org/details/DTIC_ADA126189 . Table 10a (lateral malleolus height, "vertical distance from the floor to the midpoint of the outer 'ankle bone'") and Table 11a (medial malleolus height, "to the midpoint of the inner ankle bone"). Image-verified (pages are rotated scans). cm, mean, SD, n:

| Series | Lateral | Medial |
|---|---|---|
| USAF Basic Trainees 1965 (men) | 7.16, SD 0.63, n 2527 | 8.32, SD 0.61, n 2527 |
| USAF Flying Personnel 1967 (men) | 7.04, SD 0.54, n 2420 | 8.57, SD 0.57, n 2420 |
| USAF Flying Personnel 1950 (men) | 6.94, SD 0.56, n 4000 | 8.78, SD 0.53, n 4000 |
| USAF Women 1968 | 6.77, SD 0.59, n 1905 | (not in this table) |
| USAF WAF Trainees 1952 (women) | (not in this table) | 6.03, SD 0.39, n 845 |

**Flag:** the two women's series are different surveys, 16 years apart, so their medial (6.03) and lateral (6.77) values are not mutually consistent (the medial malleolus is normally higher than the lateral). Do not combine them. Men: medial ≈ 8.3–8.8 cm, lateral ≈ 6.9–7.2 cm, so the medial malleolus sits about 1.3–1.7 cm above the lateral one.
- **ANSUR II (2012), public domain**, Gordon et al. 2014, NATICK/TR-15/007 (men n 4082, women n 1986, ages 17–58): lateral malleolus height computed from the public CSV **72.9 ± 5.7 mm (men), 62.7 ± 5.1 mm (women)**; bimalleolar breadth **74.8 ± 4.1 mm (men), 67.0 ± 3.5 mm (women)** (the report's printed percentiles, p. 77, agree: 5th percentile 68 mm men, 61 mm women). The report defines bimalleolar breadth as "the horizontal distance between the maximum protrusions of the ankle bones (lateral and medial malleoli) of the right foot". ANSUR II's lateral-malleolus height for women (62.7) is lower than White's 1968 women (67.7); different populations and decades.
Derived protrusion: with an ankle shaft half-breadth unavailable, the best open figure for "how far each malleolus stands out" is half of the bimalleolar breadth about the ankle's axis: 37 mm (M) and 34 mm (F) from the mid-line to each malleolus tip. No separate medial vs lateral lateral-offset values found.

---

## 3. Trunk profile from the side

### 3.1 Landmark depths relative to a plumb line

**No standing plumb-line table was found.** What Robbins 1983 does give is a full set of **seated** trunk landmarks in the H-point frame (same source, licence and "what these are" as in §1.1; used per Aron's decision). A vertical line through the H-point origin (X = 0) is not a standing ankle plumb line: the subject is seated, X is anterior, and the most backward points are the upper/mid back against the seat, not the buttocks on the cushion. ANSUR II measured acromion-to-wall depth and deliberately left it unpublished (TR-15/007, around p. 24 of that report: only 93 of 94 dimensions were printed). Young 1988 Figures 4–9 give standing heights, not plumb-line depths.

**Table B — Trunk and shoulder surface landmarks relative to the H-point (mm), image-verified.** Mid-size male Vol. 2 Table 4 (printed pp. 16–17); small female Vol. 3 Table 1 (pp. 19–20); large male Vol. 3 Table 2 (pp. 22–23). Cervicale is not named in the tables; Vol. 2 §6.2 uses "Cervicale −266, 0, 489," which is exactly Table 4's C7 surface, so C7 is cervicale here.

| Landmark | Mid-size male (X, Y, Z) | Small female (X, Y, Z) | Large male (X, Y, Z) |
|---|---|---|---|
| C7 (cervicale) | −266, 0, 489 | −238, 0, 445 | −300, 0, 531 |
| T4 | −293, 0, 380 | −259, 0, 364 | −333, 0, 421 |
| T8 | −284, 0, 253 | −247, 0, 242 | −327, 0, 284 |
| T12 | −246, 0, 146 | −200, 0, 122 | −283, 0, 155 |
| L2 | −217, 0, 87 | −180, 0, 79 | −246, 0, 95 |
| L5 | −174, 0, 13 | −154, 0, 23 | −202, 0, 19 |
| Mid-spine at 10th rib | −242, 0, 138 | −201, 0, 126 | −277, 0, 144 |
| Back, perpendicular from 10th-rib line to T12–L5* | −209, 0, 71 | −183, 0, 85 | −237, 0, 77 |
| Back, perpendicular from iliocristale line to T12–L5* | −188, 0, 35 | −165, 0, 48 | −217, 0, 44 |
| Superior margin of scapula L / R | −296, ±79, 403 | −262, ±66, 379 | −331, ±83, 446 |
| Inferior margin of scapula L / R | −276, ±126, 267 | −250, ±109, 292 | −301, ±147, 271 |
| Suprasternale | −139, 0, 435 | −144, 0, 391 | −162, 0, 459 |
| Mesosternale | −98, 0, 385 | −110, 0, 353 | −119, 0, 415 |
| Substernale | −72, 0, 336 | −89, 0, 316 | −89, 0, 364 |
| Bimammary, midline (mid male only) | −52, 0, 281 | — | — |
| Nipple L / R | −52, ±113, 290 | −39, ±85, 250 | −59, ±132, 320 |
| 10th rib, anterior, midline | 15, 0, 191 | −10, 0, 150 | 33, 0, 218 |
| Umbilicus | 35, 0, 153 | 1, 0, 141 | 60, 0, 172 |
| Maximum abdominal protrusion | 56, 0, 129 | 22, 0, 129 | 75, 0, 153 |
| 10th rib L / R | −93, ±156, 133 | −96, ±129, 125 | −126, ±194, 143 |
| Acromion L / R | −224, ±203, 419 | −206, ±171, 376 | −256, ±217, 454 |
| Clavicale L / R | −145, ±23, 443 | −146, ±17, 397 | −171, ±25, 473 |
| Anterior scye L / R | −97, ±154, 380 | −106, ±130, 337 | −115, ±167, 421 |
| Posterior scye L / R | −214, ±197, 306 | −191, ±164, 286 | −245, ±221, 328 |
| Iliocristale L / R | −80, ±161, 93 | −83, ±138, 86 | −114, ±197, 105 |
| Anterior-superior iliac spine L / R | −25, ±116, 83 | −15, ±103, 75 | −27, ±121, 86 |
| Pubic symphysis | 51, 0, 41 | 44, 0, 32 | 50, 0, 50 |
| Trochanterion, UMTRI photo, L / R | −33, ±188, 28 | −3, ±187, −19 | −34, ±217, 33 |

\*Constructed points. Large-male Table 2 prints "Anterior-Posterior Iliac Spine" for the ASIS row; the position pattern matches the mid-male and small-female "Anterior-Superior Iliac Spine," so I treat it as ASIS and flag the wording. Mid-male Table 4 also has a skeletal pelvis block (H-point 0, ±82, 0; posterior point of the 1st sacral vertebral body −98, 0, 33, and others); I have not copied every skeletal pelvic point here.

**Side-profile hook (seated, relative to the vertical through the H-points).** Most-forward trunk surface = maximum abdominal protrusion (X = +56 / +22 / +75 mm). Most-posterior tabulated spine point = T4 (X = −293 / −259 / −333), with the superior scapular margin about the same or a few millimetres more posterior. In the seated clay midlines the back line ends at the seatback, not at the buttocks: small female "Edge of Seatback" −272, 0, 363 (Table 11, p. 37); large male "Top of Seat" −341, 0, 374 (Table 12, p. 44). There is **no named buttock-apex or gluteal-furrow surface landmark**. The lumbar spine in this seated posture is already coming forward (mid-male L2 X = −217, L5 X = −174, vs T4 X = −293), so these X values are not standing lordosis depths.

**Still not found for a standing plumb line:** cervicale, lumbar trough, buttock, chest, abdomen, suprasternal notch and acromion relative to a standing ankle (or back-of-heels) plumb line.

### 3.2 Spinal curvature in standing, by sex

**(a) Krejčí, J. and Gallo, J. (2016).** *Spinal shape analysis in 1,020 healthy young adults aged from 19 to 30 years.* Acta Gymnica 46(1):3–11, doi:10.5507/ag.2016.001, https://www.gymnica.upol.cz/ . **CC BY 4.0** (Crossref and the PDF's copyright line). Method: DTP-3, an electromechanical position sensor that records the 3D skin coordinates of the spinous processes C3 to L5 (non-radiographic); sagittal curve fitted with a polynomial whose two inflexion points split the spine into cervical lordosis (CL), thoracic kyphosis (TK), lumbar lordosis (LL). 440 men (21.8 ± 1.9 y) and 580 women (21.9 ± 1.8 y); excluded 19 (heavy, Scheuermann's, scoliosis over 10°). Table 1, degrees, mean ± SD (min–max):

| Curve | Men | Women |
|---|---|---|
| Cervical lordosis curvature | 12.9 ± 6.8 (0.2–39.6) | 12.1 ± 7.6 (0.1–39.4) |
| Thoracic kyphosis curvature | 43.0 ± 7.5 (19.2–69.6) | 44.5 ± 7.3 (21.5–65.8) |
| Lumbar lordosis curvature | 27.1 ± 7.4 (7.3–48.9) | 34.1 ± 8.8 (5.3–62.9) |
| Lateral deviation | 6.1 ± 2.6 | 6.1 ± 2.7 |

Mean sagittal shape as the abstract prints it: C3 –12.9°– C7 –43.0°– T10 –27.1°– L5 (men), and C3 –12.1°– C6 –44.5°– T11 –34.1°– L5 (women); i.e. the mean thoracolumbar junction sits near T10 (men) and T11 (women). Men's lumbar lordosis is 7° smaller than women's; the kyphosis difference is only 1.5° (p = 0.001).

**(b) Ohlendorf, D., Avaniadi, I., Adjami, F., et al. (2023).** *Standard values of the upper body posture in healthy adults with special regard to age, sex and BMI.* Scientific Reports 13:873 (doi:10.1038/s41598-023-27976-8). **CC BY 4.0** (verified on the page and Crossref). 800 symptom-free adults aged 21–60 (men 397, women 407), video rasterstereography of the back surface (ABW-BodyMapper) in habitual standing. Table 2 gives median, 95% CI, percentiles, kurtosis and skewness. Medians, degrees (these are surface angles from a manufacturer's definition, not Cobb angles):

| Parameter (manufacturer definition as printed) | Women, all 21–60 (21–30) | Men, all 21–60 (21–30) |
|---|---|---|
| Kyphosis angle (upper turning point at C7 to thoracolumbar inflexion point) | 56.28 (52.33) | 51.29 (45.17) |
| Lordosis angle (lower inflexion point at PSIS centre to thoracolumbar turning point) | 49.02 (46.08) | 31.96 (30.67) |
| Thoracic bending angle (C7 to kyphosis apex from the perpendicular) | 13.90 | 16.23 |
| Lumbar bending angle (kyphosis apex to lordosis apex from the perpendicular) | 14.25 | 10.56 |
| Sagittal trunk decline (trunk length D line from the perpendicular, °; negative = leaning forward) | −3.29 | −3.24 |
| Trunk length D (C7 to midpoint of the PSIS markers), mm | 453.5 | 488.8 |
| Trunk length S (C7 to rima ani), mm | 496.0 | 533.8 |

Percentile range for the all-age kyphosis angle: women 2.5th–97.5th 31.9–92.5°, men 31.6–70.1°; for lordosis: women 23.8–85.6°, men 14.9–48.7°. (The two studies measure different angles by different methods; (a) is the angle of the curve segments, (b) is a surface "turning-point to turning-point" angle. Both agree that women's lumbar curve is larger than men's. Use (a) for the curve geometry and (b) for the spread by age.)
Usable geometric hook: the bending angles in (b) plus the trunk lengths locate the kyphosis apex and lordosis apex relative to the C7–PSIS line (C7 to kyphosis apex bends 13.9° (W) / 16.2° (M) from the vertical), but the source does not print the apex's depth in mm; that would be arithmetic on assumed segment lengths, so I have not done it.

### 3.3 Open 3D scan survey with landmark coordinates
**Not found.** CAESAR, SizeUSA, SizeKorea and similar are closed. ANSUR II took 3D scans but the public release is the measurement CSV only (as far as I read). The 3D Facial Norms (FaceBase) publish summary statistics openly (B1) but the coordinates are controlled access. Robbins 1983 is a three-dummy seated specification, not a scan survey of a population.

---

## Not found in an open source (the estimate stays the engine's own)
Pogonion (Robbins has gnathion, not pogonion); chin breadth and chin end radius; zygion; cheilion; alare and alar-base depth as measured landmarks; malar prominence; endocanthion and ectocanthus in Robbins (Young has ectocanthus for male aviators only); a tabulated sellion; brow peak and ridge; otobasion and the ear's 3D position vs tragion; finger joint depths and knuckle lateral positions; toe breadths, base positions, heights; separate medial and lateral malleolus protrusion; **standing** plumb-line depths for any trunk landmark; a named buttock-apex surface landmark; female face-depth means from a population survey (Young is male-only design values; Robbins is three seated dummy specs, not means).

## Licence and reliability flags
1. **Young 1988** and **White 1982**, **Greiner 1991**, **ANSUR II**: US government/military, public domain (distribution statements read). Young's values are regression-based design values for male aviators, not measured means.
2. **Robbins 1983 (UMTRI-83-53-2 and -53-3)**: NHTSA-funded contractor report, disseminated by DOT "in the interest of information exchange"; no explicit licence text. Contains three seated dummy design specifications derived from measured data, not population statistics. **Used per Aron's decision of 7 Dec 2026**, labelled as licence unclear. Vol. 2 Table 4 and §6.1 disagree on mid-male nuchale X (−262 vs −279).
3. **Seal 2025 (Eur J Anat)** and **Vasanthakumar 2013 (Oman Med J)**: no licence statement found. **Used per the same decision**, labelled as licence unclear.
4. **NC labels:** Gao 2025 is CC BY-NC-ND 4.0; Alabi 2016 is CC BY-NC-SA 3.0. Acceptable only if labelled as such, per the request.
5. **Excluded as not open:** SAE WorldSID landmark table (© SAE, no copying), Reed et al. 2025 ear model (© Elsevier), AGARDograph 205 tragion-to-wall tables (© NATO/AGARD and illegible scans), an MDPI 2025 MediaPipe facial normotypes paper (pseudo-3D from photographs, not a measurement).
6. Small, young, non-US samples are noted in each row (Turkish orthodontic patients, South Indian students, Han Chinese, Igbo, Rajasthan). Robbins adds seated dummy specs, not population means.

## Corrections to the previous B10 draft (mid-male Robbins, from the OCR fetch vs this PDF)
All mid-male numbers below were re-read from the page images of Table 4 (printed pp. 16–18).
- **Nuchale X.** The previous draft quoted −279, 0, 579 from §6.1, which is what that section prints. Table 4 surface nuchale is **−262**, 0, 579. Both figures are in the report; I now use Table 4 for the surface form and flag the 17 mm disagreement.
- **Glabella, gnathion, infraorbitale** were previously only X from a scrambled OCR of Table 4 (and I had used the skeletal X for glabella and gnathion). Surface values are now complete: glabella −80, 0, 651 (skeletal X is −87); gnathion −101, 0, 511 (skeletal X is −107); infraorbitale −96, ±34, 620.
- Derived glabella-in-front-of-tragion is **105 mm** on the surface (was 98 mm from skeletal X only). Derived gnathion-in-front-of-tragion is **84 mm** surface (was 78 mm). Gonion vs tragion (12 mm in front, 70 mm below, 13 mm medial) is unchanged and is confirmed on the page image.
- Tragion, gonion and infraorbitale in the head-axis paragraph of §7.1 match Table 4 surface.

## Source list (all under `sources/B10/` unless stated)
- Robbins 1983, both volumes: `robbins-1983-vol2-mid-male.pdf` (Aron's download; 214 pages). Image-verified table pages: `robbins/img/v2-t4-024.png` to `v2-t4-026.png`, `v3-t-157.png` to `v3-t-162.png`, clay midlines `v2-t9-071.png`, `v3-t11-174.png`, `v3-t11-175.png`, `v3-t12-181.png`, `v3-t12-182.png`. Text extract: `robbins/full.txt`. The earlier OCR-only fetch `Robbins1983_vol2_webfetch.txt` is superseded for numbers.
- Greiner 1991: `Greiner1991_ADA244533.pdf`, `greiner.txt`.
- White 1982: `White1982_ADA126189.pdf`, `img/w55r.png`, `img/w57r.png`.
- Young 1988: `Young1988_AAMRL-TR-88-010_ADA304353.pdf`, `Young1988_ADA304353_djvu.txt`, `yimg/y-17,21,25,27,29,31.png`.
- Celebi 2013: `PMC3606791.txt`. Gao 2025: `Gao2025_qims_webfetch.txt`. Wu 2015: `srep08526.html`, `WuHertel2015_srep08526_webfetch.txt`. Vasanthakumar 2013: `PMC3562989.txt`. Acharya 2025: `PMC12032520.txt`.
- Seal 2025: `EurJAnat2025_Seal_webfetch.txt`. Alabi 2016: `PMC4995814.txt`.
- Krejčí & Gallo 2016: `Krejci2016_ActaGymnica.pdf`, `krejci.txt`. Ohlendorf 2023: `Ohlendorf2023_srep_webfetch.txt`, `ohlT2.html`.
- ANSUR II: `raw/round10/ansur14.rd.txt` and the public CSVs in `round5/_work/` (computed values).
