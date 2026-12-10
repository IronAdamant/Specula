# B12: Celebi 2013's frame, landmarks and vertical rows; SN to Frankfurt; the convexity check (answer to request 19, 2026-12-09)

> **Decision (Aron, 7 Dec 2026, carried over from B10/B11):** sources with an unclear licence may be used, but each is labelled as unclear. Non-commercial (NC) sources are comparisons only and never the source of a number.

Prepared 2026-12-09 (Sydney) by Grok Bot for Claude / Specula. Request: `requests/2026-12-09-request-19-celebi-2013.md`.
New sources are in `sources/B12/` on the research box. They are not in the repo, because some licences are unclear or NC.

**How to read this file.**
- **Read:** I opened the source and copied the number from its table or text.
- **Image-verified:** I also checked the number against a page or figure image.
- **Derived:** I did arithmetic on read values. The source does not print the result. The working is shown, and the script is `sources/B12/convexity_check.py` (output `convexity_check.out`).
- **Computed:** per-person calculation from raw data. **Nothing in this file is Computed.**
- **Second check:** Celebi's three tables were taken from two independent downloads, the PMC article page (saved 8 Dec, `sources/B10/PMC3606791.html`) and the Europe PMC JATS XML (saved today, `sources/B12/celebi_europepmc.xml`). A script compared them cell by cell and they are identical. Figures 1 and 2 were read as images (`fig001.jpg`, `fig002.jpg`). **The article PDF was not obtained**: PMC serves a proof-of-work page, and Hindawi, Wiley and the Europe PMC PDF render each returned a 403 challenge page, and archive.org returned errors. I did not try to get past them. So "the article table and the PDF" is "the article tables in two HTML/XML copies" here.
- Decimal commas in the paper (for example "5,2") are written as decimal points here. The paper itself mixes both; its minus signs are printed as in the source.
- Units are as given in each row.

## Summary table

| # | Sub-item | Answered? | Key figure | Source | Licence |
|---|---|---|---|---|---|
| 1a | Is "7° from SN" the paper's own horizontal, and L&B's? | **Yes, as a quoted L&B definition** | Horizontal reference plane (HP) "constructed by drawing a line through nasion (N) 7 degrees up from the sella-nasion line" (Figure 1 caption). The paper presents it as part of "the soft-tissue analysis of Legan and Burstone". The G vertical is the line through G drawn at a right angle to HP in Figure 1. The paper's text never says the words "G vertical is perpendicular". | Celebi 2013, Methods and Figure 1; same HP wording in Al-Jasser 2003 | CC BY 3.0; Al-Jasser unclear |
| 1b | Direction of the 7° | **Yes (figure + measured geometry)** | HP is SN turned **nose-end down** by 7° about nasion. On the sella side HP lies 7° above SN. Nasion is higher above Frankfurt than sella (by 8.05 mm men, 8.81 mm women, Derived), so SN rises toward the face relative to Frankfurt. | Celebi Fig 1 (image); Jena 2022 Table 2; Tone 2023 Fig 2 (image) | CC BY 3.0; CC BY 4.0; CC BY |
| 1c | Measured mean SN–Frankfurt, by sex, commercially usable | **Yes, one clean CC BY sample; one CC BY selected sample (not a mean); others unclear/NC** | **Men 7.28 ± 3.10°, women 8.06 ± 3.46°** (n 60 + 60, age 12–25, Pune). Unclear licence: 6.99 ± 2.06° (n 44) / 7.97 ± 2.42° (n 81), US "ideal" adults. NC: 7.42 ± 3.62° / 8.70 ± 3.48° (n 90 + 90). | Tone 2023; McNamara & Ellis 1988; Reddy 2019 | CC BY; unclear; CC BY-NC-SA 4.0 |
| 2 | Landmark definitions | **Partly** | Celebi **does not define the landmarks in words**; it labels them in Figures 1 and 2. Words come from L&B as quoted in a 2003 Saudi paper (unclear licence). Ls, Li: "a point indicating the mucocutaneous border" of the lip (not "most forward"). Si: "point of greatest concavity in the midline between Li and chin"; Pg′: "most anterior point on soft tissue chin" (no construction stated). | Celebi Figs 1–2; Al-Jasser 2003 (secondary) | CC BY 3.0; unclear |
| 3 | Magnification | **Partly** | The paper states **"magnification, 1.09"** for the radiographs. It **does not say** the linear mm were corrected for it. Angles and ratios are unaffected either way. | Celebi, Methods | CC BY 3.0 |
| 4 | Vertical rows by sex | **Not found as mm. Ratio rows only** | **No row in Table 2 gives G–Sn, Sn–Me′, a lip length, the stomion's height or the height of Pg′ or a lip point in mm.** Table 2 has: vertical height ratio (G–Sn/Sn–Me′) **1.1 ± 0.1 M, 1.0 ± 0.1 F**; vertical lip-chin ratio (Sn–Stms/Stmi–Me′) **0.47 ± 0.1 M, 0.49 ± 0.05 F**; interlabial gap **1.1 mm** both; incisor exposure 2.7 / 3.2 mm. | Celebi Table 2 | CC BY 3.0 |
| L&B | Legan & Burstone 1980 itself | **Not obtained** | Full text not accessible (J Oral Surg, not Am J Orthod). Only the abstract is public, with no definitions. Definitions are from one secondary paper I opened (Al-Jasser 2003) and search extracts of two more. | PubMed 6932485 | Original: unclear (paywalled) |
| 5 | Convexity arithmetic (11.1° / 14.9°) | **Reproduced** | Men 11.08°, women 14.89°, working below. **The 2.5° men's gap is not explained by anything in the paper.** | Derived from the request's heights and Celebi's offsets | – |

## 1. The horizontal plane and the G vertical

### 1.1 What the paper says (Read, Image-verified)

Source: Celebi, A.A., Tan, E., Gelgor, I.E., Colak, T., Ayyildiz, E. (2013). *Comparison of Soft Tissue Cephalometric Norms between Turkish and European-American Adults.* The Scientific World Journal 2013:806203. doi:10.1155/2013/806203. PMC3606791.
**Licence: CC BY 3.0** (Crossref returns `http://creativecommons.org/licenses/by/3.0/`; the article text says "Creative Commons Attribution License").
**Sample (Read):** "96 (48 males, mean age: 22,6 and 48 female, mean age: 21,4) Turkish adults who were chosen from 2825 patients" at the Kirikkale orthodontics department, 2004–2011; age range 20–27 (abstract); Angle Class I, normal overbite and overjet, well-aligned arches, no previous treatment. A clinic sample, not a random population.
**Radiographs (Read):** natural head position, teeth in centric occlusion, lips at rest; "a standard source-to-cassette holder distance of 130 mm (magnification, 1.09) with a Planmeca Cephalometer (PM 2002 EC Proline)"; the subject looked into the reflection of their own eyes in a mirror. The values are **measured means** of hand tracings by one orthodontist (re-trace reliability 89–98%).

- **Methods, quoted:** "Landmarks and angular and linear measurements of the soft-tissue analysis of Legan and Burstone are shown in Figures 1 and 2."
- **Figure 1 caption, quoted:** "Legan-Burstone soft tissue analysis: facial forms. Horizontal reference plane (HP), constructed by drawing a line through nasion (N) 7 degrees up from the sella-nasion line. Facial convexity angle (G-Sn-Pg′); maxillary prognathism (G vertical-Sn); mandibular prognathism (G vertical-Pg′); vertical height ratio (G-Sn/Sn-Me′); lower face-throat angle (Sn-Gn′-C); lower vertical height-depth ratio (Sn-Gn′/C-Gn′)."
- **Figure 2 caption, quoted:** "Legan-Burstone soft tissue analysis: lip position. Nasolabial angle (Cm-Sn-Ls); upper lip protrusion (Ls to Sn-Pg′); lower lip protrusion (Li to Sn-Pg′); mentolabial sulcus (Si to Li-Pg′); vertical lip-chin ratio (Sn-Stms/Stmi-Me′); maxillary incisor exposure (Stms-UI); interlabial gap (Stms-Stmi)."
- **Correction to B10:** the paper writes the glabella as **G**, not G′. B10's "G′" was my slip. The other Celebi labels are Sn, Ls, Li, Si, Stms, Stmi, Pg′, Gn′, Me′, C, Cm.

**Image reading of Figure 1** (`fig001.jpg`): two lines cross at the nasal root. One is flat, the other rises toward the face by the 7° marked. The vertical line through G carries a right-angle mark against the **flat** line, so the G vertical is at a right angle to the flat line, which is HP. The G–Sn height and the Sn–Me′ height are drawn as the spans between horizontal lines, that is, as heights measured at a right angle to HP. The figure does not label the sloped line "SN"; I identify it as SN from the caption and from 1.3 below.

### 1.2 Is it the paper's own, and is it Legan and Burstone's?

- It is **presented as Legan and Burstone's** ("the soft-tissue analysis of Legan and Burstone are shown in Figures 1 and 2"; the paper's Table 1 compares with L&B's European-American norms). The paper does not claim it as its own.
- The identical wording is repeated in two other papers that use the analysis (Al-Jasser 2003, item 13 "constructed by drawing a line through nasion 7 degrees up from sella (S) nasion (N) line"; an Iraqi paper by Al-Khawaja, seen only in a search extract, same words). I could not read L&B 1980 itself (section 2.3).
- **L&B's own reasoning is quoted in the Iraqi paper's extract:** "A constructed horizontal reference plane was used in the analysis because of the arbitrary nature of reference planes". That extract is from a search result, not an opened file; treat it as unconfirmed.

### 1.3 Direction of the 7° (Derived from measured geometry, Image-verified)

"7 degrees up from the sella-nasion line" reads two ways. The figure settles it: **HP is SN turned 7° nose-end down, about nasion.** Going back toward sella, HP lies 7° above SN. Equivalent statement: SN rises toward the face relative to a Frankfurt-level line.

Two independent checks that SN does rise toward the face relative to Frankfurt:
- **Tone 2023, Figure 2** (Image-verified, `Maratha_ijsr.pdf` page 2): the drawing shows the SN plane running from S, low and behind, up to N, above the FH plane running from Po to Or.
- **Jena 2022, Table 2** (Read; CC BY 4.0; sample is selected, see 3.3, so this is geometry only): perpendicular height above the Frankfort plane, mm, mean ± SD.

| | Men | Women |
|---|---|---|
| S–FH (sella above FH) | 18.28 ± 2.26 | 16.70 ± 1.93 |
| N–FH (nasion above FH) | 26.33 ± 2.41 | 25.51 ± 2.16 |
| Derived: nasion higher than sella by | **8.05** | **8.81** |

### 1.4 How HP lies against Frankfurt, and what it does to the engine's offsets (Derived)

Let θ be a person's SN–FH angle (SN steeper than FH, section 3). HP = SN turned down 7°, so **HP is tilted nose-up against that person's Frankfurt plane by δ = θ − 7°**. The G vertical, at a right angle to HP, then leans with its top backward by δ. Celebi's offsets are measured along HP from that line. A point at depth h below G has a Frankfurt-frame forward offset equal to the HP-frame offset plus h·tan δ.

Working with the engine's built heights (G to Sn 68.1 / 63.6; G to Pg′ 68.1 + 60.3 = 128.4 / 63.6 + 54.5 = 118.1, men / women), using the sample means in section 3:

| θ source (licence) | Men δ | Sn shift | Pg′ shift | Women δ | Sn shift | Pg′ shift |
|---|---|---|---|---|---|---|
| Tone 2023 (CC BY) 7.28 / 8.06° | +0.28° | +0.33 mm | +0.63 mm | +1.06° | +1.18 mm | +2.19 mm |
| McNamara & Ellis 1988 (unclear) 6.99 / 7.97° | −0.01° | −0.01 mm | −0.02 mm | +0.97° | +1.08 mm | +2.00 mm |

- **Plain reading:** on average the constructed HP and Frankfurt agree to within about 0–1°. One person's θ differs from 7° by about 2–3° (1 SD, section 3), which moves Pg′ by about 6.7 mm per 3° at men's heights. So Celebi's G-vertical offsets are in a frame that is **not** the Frankfurt frame; the offset between frames is small in men and about 1° in women.
- **What it does not touch:** the convexity angle G–Sn–Pg′ and the lip protrusions (both measured against the Sn–Pg′ line) are unchanged by rotating the frame. Only the "G vertical to Sn" and "G vertical to Pg′" rows move.
- **Effect on the engine's pogonion gap, if the engine's G vertical is at a right angle to Frankfurt (I do not know that):** Celebi's women's Pg′ −3.5 mm becomes about −1.3 mm in the Frankfurt frame (Tone) against the engine's −0.73; men's −1.9 becomes about −1.3 against −1.03. The Sn row moves away from the engine for women (5.8 becomes about 7.0 against the engine's 5.06). So the frame is a real part of the women's pogonion gap, not all of it, and it is sample-dependent (it depends on θ).

## 2. The landmarks

### 2.1 What Celebi itself gives (Read, Image-verified)

The text defines **none** of the landmarks in words. It only lists them in the two captions above and labels them in Figures 1 and 2. What the figures show (Image-verified, `fig001.jpg`, `fig002.jpg`, zoomed crops read):
- **Ls and Li** are dots on the lip's skin contour: Ls between Sn and Stms, Li below Stmi. Short segments are drawn from Ls to the Sn–Pg′ line and from Li to the Sn–Pg′ line, and from **Si to the Li–Pg′ line**. These segments meet the line at about a right angle in the drawing; the text does not say "perpendicular".
- **Stms** and **Stmi** are two dots at the lip closure with a thin horizontal line through each; the interlabial gap is the space between those lines.
- **Me′** is on the chin contour at the bottom of the Sn–Me′ span. **Pg′** is on the chin contour where the Sn–Pg′ line ends, above Gn′ and Me′.
- **Sign of the sulcus:** the paper prints the mentolabial sulcus as **−5.4 / −5.9** (Table 2) and **−5.65** (Table 1), but L&B's own value as **4 ± 2** (positive), and its Table 3 (other ethnic groups) lists positive values 3.5–5.8. The text says the Turkish sulcus is "significantly greater" / "more deep". So **the minus sign is the paper's printing convention and the depth is the magnitude, 5.4 (men) and 5.9 (women)**. The paper does not explain the sign. This is my reading, not a statement in the paper.

### 2.2 The words, from L&B as quoted by secondary sources

Source (secondary): Al-Jasser, N.M. (2003). *Facial esthetics in a selected Saudi population.* Saudi Med J 24(9):1000–1005 (Read, text layer; Table 2 and its footnote Image-verified). **Licence: unclear** (the PDF carries no licence statement; copy in `sources/B12/`). Sample: 40 Saudis, 20 men and 20 women, 20–30 y, Class I, pleasing profile, natural head position, lips in repose. The author cites "Burstone" and lists the landmarks below; the wording is the same as the Iraqi paper's extract and a textbook extract (Scribd, not opened).

| Landmark | Definition as quoted (L&B via Al-Jasser) |
|---|---|
| Glabella (G) | "the most prominent point in the mid-sagittal plane of the forehead" |
| Subnasale (Sn) | "the point at which the nasal septum merges with the upper cutaneous lip in the mid-sagittal plane" |
| Labrale superius (Ls) | "a point indicating the mucocutaneous border of upper lip" |
| Stomion superius (Stms) | "the lowermost point on the vermilion of the upper lip" |
| Stomion inferius (Stmi) | "the uppermost point on the vermilion of the lower lip" |
| Labrale inferius (Li) | "a point indicating the mucocutaneous border of the lower lip" |
| Mentolabial sulcus (Si) | "the point of greatest concavity in the midline between the lower lip (Li) and chin" |
| Soft tissue pogonion (Pg′) | "the most anterior point on soft tissue chin" |
| Soft tissue gnathion (Gn′) | "the constructed mid-point between Pg′ and soft tissue menton; can be located at the intersection of the Sn to Pg′ line and the line from C to M" |
| Soft tissue menton (Me′) | "lowest point on the contour of soft tissue chin; found by dropping a perpendicular from horizontal plane through menton" |
| Cervical point (C) | "the innermost point between the sub-mental area and the neck" |
| Horizontal reference plane (HP) | "constructed by drawing a line through nasion 7 degrees up from sella (S) nasion (N) line" |

**What this answers for the lead's four guesses:**
- **Ls and Li:** the mucocutaneous (vermilion) border point in the midline. **Not** "the most forward point of the lip" in the wording. In practice the border point of a lip in profile is often near the lip's most forward part, but that is my remark, not the source's.
- **Mentolabial sulcus:** the point of greatest concavity in the midline; its depth is taken **from that point to the Li–Pg′ line** (Celebi's "Si to Li-Pg′"). A Malay thesis extract (seen in a search extract, not opened) adds "perpendicular distance between deepest point on the mentolabial sulcus to Li-Pog′ line"; unconfirmed.
- **Pg′:** the most anterior point of the soft chin. **No construction** (for example "at a right angle to the facial plane") is stated in any source I read.
- **G and Sn:** as in the table. Note G here is the soft-tissue glabella. Celebi does not draw a separate "G′".
- **How the heights and offsets are taken** (Al-Jasser Table 2 footnote, Image-verified): "\*(HP) refers to parallel to horizontal plane, †(HP) refers to perpendicular to horizontal plane". Maxillary and mandibular prognathism (G–Sn, G–Pg′) are marked **parallel to HP**; the vertical height ratio G–Sn/Sn–Me′ and the vertical lip-chin ratio are marked **perpendicular to HP**. So the offsets are horizontal distances in the HP frame and the heights are projections on the HP-perpendicular. Celebi's Figures 1–2 draw them the same way.

### 2.3 Legan & Burstone 1980 itself

Legan, H.L., Burstone, C.J. (1980). *Soft tissue cephalometric analysis for orthognathic surgery.* **J Oral Surg 38(10):744–751** (PubMed 6932485). It is **not in the Am J Orthod**; the request's citation is a slip. Read: the PubMed abstract only ("a soft tissue cephalometric analysis designed for the patient who requires surgical-orthodontic care was developed ... reduced to its most relevant and significant measurements"), with no landmark definitions. Full text: not accessible. Licence of the original: unclear (publisher copyright). Saved: `legan_pubmed.xml`.

## 3. SN to Frankfurt horizontal: measured means

Sources that report SN–FH (SN steeper than FH). **Read** each from its table or abstract; Tone, McNamara & Ellis and Al-Jasser tables are also Image-verified.

| Source | Licence | Sample | Men mean ± SD | Women mean ± SD | Measured mean? |
|---|---|---|---|---|---|
| **Tone et al. 2023**, Int J Sci Res 12(12), Dec 2023, pp.1100 ff., Table 3 (printed p.1101) | **CC BY** (footer of every page: "Licensed Under Creative Commons Attribution CC BY"; Crossref returns no licence) | 120 lateral cephalograms from the orthodontics records of D Y Patil Dental School, Pune; 60 men (age 18.9 ± 3.64, 13–26) and 60 women (18.5 ± 3.68, 12–25); overall age 12–25, mean 18.7; "no craniofacial abnormalities"; natural head position; hand tracing; angle to the nearest 0.5° | **7.28 ± 3.10** (range 1.0–16.0) | **8.06 ± 3.46** (range 2.0–15.0) | **Yes.** Overall 7.67 ± 3.29; men vs women p = 0.195 (not significant) |
| **Jena et al. 2022**, Int J Dent 2022:2705416, Table 1 | **CC BY 4.0** (Crossref) | 117 India orthodontic records, age 18–30 (mean 22.2); **selected** for SN–FH 7° ± 1° | 7.02 ± 0.84 | 7.33 ± 0.73 | **No: the sample was picked for SN–FH 7 ± 1, so these are not population means.** Not usable as a norm. Used only for the geometry in 1.3 |
| **McNamara & Ellis 1988**, Int J Adult Orthod Orthognath Surg 3(4):221–231, Table 1 (p.222) | **Unclear** (Quintessence journal; PDF hosted on a Univ. of Michigan lab page) | 125 white adults over 16 y with "ideal" facial esthetics and Class I occlusion (n 44 men, 81 women), United States | **6.99 ± 2.06** (n 44) | **7.97 ± 2.42** (n 81) | **Yes** (Image-verified). A companion paper in the same journal (issue 2/88, "Cephalometric reference planes: sella nasion vs. Frankfort horizontal"; author names not read) gives a mean of 7.97° (SD 2.42°) for "81 women", so that is **not** a second sample |
| **Adel et al. 2016**, Dentistry 6(6):1–6, the results table of angular measurements | **Licence not verified.** A search extract showed "Copyright: © 2016 Adel M, et al. ... Creative Commons Attribution License"; my saved copy (the journal page) has no licence text. Treat as unclear | 300 Egyptians seeking orthodontic care, 82 men + 218 women, 18–55 y (mean 21.0 / 21.1); **linear values were corrected for magnification** in the software; FH-SN is an angle | 4.9 ± 3.9 | 6.7 ± 3.4 | **Yes** (Read from the page HTML). A lower outlier among these |
| **Reddy et al. 2019**, J Int Soc Prev Community Dent 9(2):129–136 (abstract) | **CC BY-NC-SA 4.0 (NC, comparison only)**, per PMC metadata | 180 records, 90 + 90, age 18–25, South Indian, Class I/II/III; Narayana Dental College | 7.42 ± 3.62 | 8.70 ± 3.48 | **Yes**, abstract only (overall 8.06 ± 3.34). Comparison only |
| Yonsei thesis, Korean adults (abstract only) | Unclear | 600 subjects in three malocclusion groups, normal/Class I group 50 + 50 | 7.47 ± 2.40 | 8.93 ± 2.72 | Abstract only, read in a search extract; sex differences significant; not opened |
| Lee & Sohn, Korean adults, normal occlusion (KoreaMed abstract) | Unclear | 101 over 18 y, 46 men + 55 women | 8.2 (no SD in the abstract) | 10.3 (no SD in the abstract) | Abstract only, read in a search extract |

**Plain answer to 1c.**
- **Commercially usable and a real measured population mean:** Tone 2023 only (CC BY). It is a **patient** sample, mixed age 12–25, India.
- **Mean about 7–8°, with an SD of 2–3.5° from person to person.** Men are lower than women by about 0.8–1.8° in every sample that reports both (Tone 0.78; McNamara & Ellis 0.98; Reddy 1.28; Adel 1.8). The lead's recollection ("about 7° with a few degrees of spread") is supported; it is the **mean** that is near 7–8°, not each person.
- **For the engine:** the HP's 7° agrees with measured SN–FH to within about 0.3° (men) and 1.1° (women) in the CC BY sample, and 0.0° / 1.0° in the unclear-licence US sample. Section 1.4 turns that into millimetres.
- Not opened, mentioned only because they turned up: a South Indian 53-patient study (Bioinformation 2020; men 5.67 ± 3.34, women 7.98 ± 3.53, in a search extract only; licence not checked) and AJODO 2007 (a longitudinal US sample of 19 men / 20 women, older adults, 8.5 ± 2.4 / 9.4 ± 2.7, search extract; Elsevier, closed).

## 4. Enlargement (magnification)

**Read, in Celebi's Methods:** "the lateral cephalometric radiograph was taken at a standard source-to-cassette holder distance of 130 mm (magnification, 1.09)".
- The paper gives the **factor 1.09**. It does **not** say the linear measurements were divided by it, and it names no calibration scale. **Whether the mm values are corrected: not stated.** (Adel 2016, by contrast, says its software corrected all linear values.)
- "130 mm" cannot be a real source-to-film distance for a cephalostat; I do not know whether the paper means 130 cm. A 1.09 factor with a 130 cm distance would put the midsagittal plane about 10.7 cm from the film (Derived: 1300 × (1 − 1/1.09) = 107 mm), which is plausible, but I do not assert it is what the authors meant.
- Angles (13.6° / 14.7°, 105°, 106°) and the ratios (1.1, 0.47) are unaffected by magnification. The mm rows would be too big by 1.09 if uncorrected.

**Derived: the mm rows if they were NOT corrected, divided by 1.09** (this is a sensitivity, not a claim):

| Row | Men printed → ÷1.09 | Women printed → ÷1.09 |
|---|---|---|
| G vertical to Sn | 5.2 → 4.77 | 5.8 → 5.32 |
| G vertical to Pg′ | −1.9 → −1.74 | −3.5 → −3.21 |
| Upper lip (Ls to Sn–Pg′) | 3.9 → 3.58 | 2.8 → 2.57 |
| Lower lip (Li to Sn–Pg′) | 2.4 → 2.20 | 2.1 → 1.93 |
| Mentolabial sulcus depth | 5.4 → 4.95 | 5.9 → 5.41 |
| Incisor exposure | 2.7 → 2.48 | 3.2 → 2.94 |
| Interlabial gap | 1.1 → 1.01 | 1.1 → 1.01 |

## 5. Celebi 2013 Table 2, every row, by sex

Source: Celebi 2013, **Table 2**, "Comparison of soft tissue cephalometric values of Turkish males and females using Legan and Burstone analysis." Sample: 48 Turkish men, 48 women, 20–27 y, Class I, clinic patients, natural head position, lips at rest. **Measured means**, mean ± SD. Read; both copies identical. Licence CC BY 3.0. The last column is the paper's t-test P (\*P ≤ 0.05).

| Row (as printed) | What it measures (caption) | Men | Women | P |
|---|---|---|---|---|
| Facial convexity angle (°) | G–Sn–Pg′ | 13.6 ± 4.2 | 14.7 ± 5.1 | 0.104 |
| Maxillary prognathism (mm) | G vertical to Sn | 5.2 ± 3.7 | 5.8 ± 4 | 0.108 |
| Mandibular prognathism (mm) | G vertical to Pg′ | −1.9 ± 7.6 | −3.5 ± 6.9 | 0.018\* |
| Vertical height ratio | G–Sn / Sn–Me′ | 1.1 ± 0.1 | 1 ± 0.1 | 0.181 |
| Lower face-throat angle (°) | Sn–Gn′–C | 105.1 ± 8.1 | 106.2 ± 7.9 | 0.724 |
| Lower vertical height-depth ratio | Sn–Gn′ / C–Gn′ | 1.6 ± 1.4 | 1.4 ± 0.4 | 0.579 |
| Nasolabial angle (°) | Cm–Sn–Ls | 105.7 ± 9.5 | 108.4 ± 7.4 | 0.027\* |
| Upper lip protrusion (mm) | Ls to Sn–Pg′ | 3.9 ± 1.7 | 2.8 ± 2.1 | 0.041\* |
| Lower lip protrusion (mm) | Li to Sn–Pg′ | 2.4 ± 1.9 | 2.1 ± 1.6 | 0.764 |
| Mentolabial sulcus (mm) | Si to Li–Pg′ | −5.4 ± 1.6 | −5.9 ± 1.6 | 0.034 (not starred in the paper) |
| Vertical lip-chin ratio | Sn–Stms / Stmi–Me′ | 0.47 ± 0.1 | 0.49 ± 0.05 | 0.527 |
| Maxillary incisor exposure (mm) | Stms to upper incisor | 2.7 ± 1.8 | 3.2 ± 1.9 | 0.216 |
| Interlabial gap (mm) | Stms–Stmi | 1.1 ± 1.4 | 1.1 ± 1.7 | 0.869 |

**Second-check notes (Derived):** Table 1's pooled Turkish column is the mean of the two sexes in every row I tested (for example convexity (13.6 + 14.7)/2 = 14.15, printed 14.15; mandibular (−1.9 − 3.5)/2 = −2.7, printed −2.7; the pooled SD of convexity √((4.2² + 5.1²)/2) = 4.67, printed 4.65). So the men's 13.6 is consistent with Table 1; it is not an isolated typo in Table 2.
The paper's one-decimal ratios (1.1, 1.0, 0.47, 0.49) are as printed; the SD of 0.1 means the ratio is not known to better than about ±0.05.

**Rows the request asked for that are not in Table 2:** G–Sn in mm, Sn–Me′ in mm, upper lip length (Sn–Stms), lower lip length (Stmi–Me′ or Li–Me′), the stomion's height, the height of Pg′ above Me′, the height of Ls or Li. **Not found in the paper.** The tables of the paper that I read are Table 1 (pooled sexes versus L&B), Table 2 (above) and Table 3 (other ethnic groups); none has them.

## 6. What the ratio rows do give (Derived)

The two ratios with the interlabial gap pin down fractions of the lower face, **with no absolute heights**.

- **Engine-independent fractions.** With U = Sn–Stms, L = Stmi–Me′ and gap g: U/L = 0.47 (men), 0.49 (women). So U ÷ (U + L) = 0.47/1.47 = **0.32** (men) and 0.49/1.49 = **0.33** (women): the stomion superius lies about **a third of the way down from Sn to Me′**, the gap ignored. A 1.1 mm gap barely changes it (0.31 and 0.32 once an absolute Sn–Me′ of about 62–64 mm is assumed).
- **Absolute heights need an assumed one.** From the vertical height ratio G–Sn/Sn–Me′ = 1.1 (men) and 1.0 (women) and the engine's G–Sn (68.1; 63.6): **Sn–Me′ ≈ 61.9 mm (range 59.2–64.9) men and ≈ 63.6 mm (60.6–66.9) women**. With the lip-chin ratio: Sn–Stms ≈ 19.4 mm and Stmi–Me′ ≈ 41.4 mm (men); 20.6 and 41.9 mm (women). These are **not Celebi measurements**; they take the engine's G–Sn as given, and the ratio is printed to one decimal.
- **A mismatch inside the men's set.** The engine's men's Sn–Pg′ is 60.3 mm. With Sn–Me′ ≈ 61.9 mm that leaves **only about 1.6 mm (range −1.1 to +4.6) between the engine's Pg′ and Me′**. For women the same sum leaves about 9.1 mm (6.1–12.4), a normal-looking chin height. I have no measured Pg′-to-Me′ height to say what it should be, but 1.6 mm is far too small for a chin. So **the engine's men's two heights (68.1 and 60.3) are not the heights of Celebi's men**, or one of them is long. That is a Derived pointer, not a proof.
- **Cross-check from a CC BY source (different population and method).** Kathole et al. 2026, Cureus 18(8):e114314, PMC13560894, **CC BY 4.0**: 120 left lateral cephalograms (60 + 60), Central Indian, age 8–39, normal vertical pattern (SN–MP 32° ± 2°), 15 men and 15 women per age group; measures **mean ± SD in mm**, hand-traced. Adults 24–31 / 32–39 y, upper lip length (Sn–Sts) **men 17.86 ± 2.64 / 17.63 ± 1.96; women 17.65 ± 2.14 / 17.63 ± 2.42**; lower facial third (Sn–Me′) **men 62.93 ± 7.19 / 63.66 ± 3.65; women 63.16 ± 4.77 / 63.26 ± 4.66**. Derived ratio Sn–Sts/Sn–Me′ = 0.28 in those four cells. The Cureus paper does not say whether its mm are magnification-corrected, nor whether the heights are measured at a right angle to a horizontal. The Sn–Me′ of about 63 mm agrees with the ratio-implied 62–64 mm above, which is the only independent support for those numbers.

## 7. The convexity arithmetic (Derived, working shown)

Frame: G vertical through G at x = 0, forward positive. The request's heights: G above Sn **68.1** (men), **63.6** (women); Sn above Pg′ **60.3**, **54.5**. Celebi's offsets from Table 2: Sn **+5.2**, **+5.8**; Pg′ **−1.9**, **−3.5**.
The convexity angle is the supplement of the angle at Sn (L&B's norm is 12° ± 4°, so it is the "bend", not the interior angle). It is the sum of how far Sn→G leans from the vertical and how far Sn→Pg′ leans from the vertical:
- Sn→G leans forward by atan(5.2 / 68.1) = **4.37°** (men), atan(5.8 / 63.6) = **5.21°** (women).
- Sn→Pg′ runs back by 5.2 − (−1.9) = 7.1 mm over 60.3, atan(7.1 / 60.3) = **6.72°** (men); 5.8 − (−3.5) = 9.3 mm over 54.5, atan(9.3 / 54.5) = **9.68°** (women).
- **Convexity: men 4.37 + 6.72 = 11.08°; women 5.21 + 9.68 = 14.89°.** The request's 11.1° and 14.9° are reproduced. The paper prints **13.6° and 14.7°**: women −0.19° (agree), **men +2.52°**.

**Can the paper's own vertical rows explain the men's 2.5°?** No, because **the paper has no vertical rows in mm** (section 5). What can be said, each Derived:
1. **Averaging is not the cause.** A mean of per-person angles differs from the angle of the mean offsets only by the curvature of atan. With the paper's SD of 3.7 mm for Sn and 7.6 mm for Pg′, treated as independent normals with the engine's heights fixed (my assumption, not in the paper), the mean per-person angle is **10.96° (men)** and 14.67° (women): a shift of **−0.12° and −0.22°**. It does not close a +2.5° gap and it goes the wrong way.
2. **Heights needed to reach 13.6° (men), keeping the paper's offsets:** a Sn–Pg′ height of **43.7 mm** (not 60.3), or both heights scaled by 0.815 (G–Sn **55.5**, Sn–Pg′ **49.1**). Alternatively the Pg′ offset would have to be −4.6 mm, not −1.9 (a Sn→Pg′ run of 9.8 mm, not 7.1). The Cureus adults above have a Sn–Me′ of about 63 mm and an upper lip of about 18 mm, so heights that short are not plausible for adult men.
3. **The paper is internally uneven for men.** From its own offsets the men's angle should be about 3.8° smaller than the women's (11.1° against 14.9° on the engine's heights); the paper prints a difference of 1.1° (13.6 vs 14.7, P = 0.104) while the **mandibular prognathism** difference is significant (P = 0.018). With one set of heights I cannot tell whether that is the heights of the Turkish men or a quirk of tracing; the paper gives no way to separate them. The ratio rows point at the heights (section 6).
4. **Magnification makes it worse, not better.** If the paper's mm offsets are uncorrected and are divided by 1.09, the engine-height angle falls to **10.17° (men)** and 13.68° (women), so the men's gap becomes **3.4°**.
5. **Frame.** Rotating the frame (section 1.4) does not change this angle.

**So the 2.5° men's gap stays unexplained by anything in Celebi's table.** The two things that could close it are the sample's own G–Sn and Sn–Pg′ heights (not published) and a check that the engine's men's heights are right (section 6 suggests they are long against Celebi's men).

## What changes in the engine's statements

1. **Convexity gap (men 2.5°).** Do not write that the paper's heights "explain" it. Write that Celebi's Table 2 has no height in mm, that the men's printed angle is 2.5° above the engine-height arithmetic, and that the ratio rows suggest the engine's men's heights are long against Celebi's men. The women's agreement stands.
2. **Frame.** Celebi's offsets are in the HP frame (G vertical at a right angle to a line 7° off SN). They are not Frankfurt-frame offsets. Mean difference about 0–1° (men 0.3° / women 1.1° in the CC BY sample), person-to-person SD 2–3.5°. That is worth about 0.3–1.2 mm at Sn and 0.6–2.2 mm at Pg′ with the engine's heights, and none of it applies to the convexity angle or the lip protrusions.
3. **Lip placement.** Ls and Li are measured to the **Sn–Pg′ line** (not to a vertical), at the mucocutaneous border, in the HP-frame cephalogram: men 3.9 ± 1.7 / 2.4 ± 1.9 mm, women 2.8 ± 2.1 / 2.1 ± 1.6 mm in front of that line. The paper does not say these mm were corrected for 1.09; if not, divide by 1.09 (3.6 / 2.2 and 2.6 / 1.9 mm). A pooled European-American value (L&B, second-hand through Celebi's Table 1) is Ls 3 ± 1, Li 2 ± 1.
4. **Mentolabial sulcus.** Depth is the distance from the sulcus's deepest point to the Li–Pg′ line, magnitude **5.4 (men) / 5.9 mm (women)**; the minus sign in the paper is its printing convention.
5. **Stomion and lip heights.** No mm. Use the ratio fractions in section 6: the stomion superius about a third of the way from Sn to Me′ (0.32 / 0.33), with the interlabial gap of 1.1 mm.
6. **The "G′" in B10** should read "G"; the paper has no G′.

## Not found (and where I looked)

- **Celebi's absolute vertical rows** (G–Sn, Sn–Me′, lip lengths, stomion height, Pg′ or lip heights): Tables 1, 2 and 3, the Methods and Discussion text, and both captions. None.
- **A verbal definition of the landmarks in Celebi itself:** none; they are in the figures only.
- **Whether Celebi's mm are corrected for 1.09:** not stated.
- **Legan & Burstone 1980 full text:** not accessible. Definitions are from Al-Jasser 2003 (and extracts of two other papers that I did not open).
- **A source for the soft pogonion-to-menton height or the construction of Pg′:** none found; the soft-tissue sources list Pg′ as "the most anterior point" only.
- **A CC BY or public-domain measured SN–FH from a normal or random population:** the only clean CC BY mean is a patient sample (Tone); Jena (CC BY) is a selected sample. I searched Europe PMC for CC BY papers with "SN-FH" and norm-type words (98 hits; about 70 full texts downloaded and scanned for SN–FH rows; the hits were case reports and malocclusion cohorts, not norms) and ran web searches. The rest of the list was not fetched (the API slowed down).

## Licence and reliability flags

1. **CC BY (usable as a source):** Celebi 2013 (CC BY 3.0, Crossref); Tone 2023 (CC BY, page footer); Jena 2022 (CC BY 4.0, Crossref; sample selected, not a mean); Kathole 2026 (CC BY 4.0).
2. **Unclear (usable, labelled):** McNamara & Ellis 1988; Al-Jasser 2003; Adel 2016 (CC BY seen only in a search extract); the Korean abstracts; L&B 1980.
3. **NC (comparison only):** Reddy 2019 (CC BY-NC-SA 4.0).
4. **Caveats on Celebi:** a clinic sample of Turkish adults, 20–27 y, Class I, hand tracings by one examiner, magnification handling not stated.
5. **Not quoted as a number's source:** anything marked "abstract only" or "search extract" above is a pointer; I did not open the full text.

## Sources (local copies on the research box; not in the repo)

**`sources/B12/`:**
- `celebi_europepmc.xml` (Celebi 2013 full text with Tables 1–3), `fig001.jpg`, `fig002.jpg` (Figures 1–2). Also `sources/B10/PMC3606791.html` and `.txt`.
- `SMJ2003_Saudi_facial_esthetics.pdf` / `.txt` (Al-Jasser 2003).
- `Maratha_ijsr.pdf` / `Maratha.txt` (Tone 2023).
- `snfh/PMC9711987.xml` (Jena 2022) and the other scanned Europe PMC XMLs in `snfh/` (search and scan scripts included).
- `McNamaraEllis1988_ideal_adults_IJAOOS.pdf` and `Ellis1988_SN_vs_FH_IJAOOS.pdf` with page images and OCR in `mn/` and `ell/`.
- `Adel2016_Egyptian_adults_craniofacial.html`.
- `PMC13560894.xml` (Kathole 2026).
- `legan_pubmed.xml` (L&B 1980 abstract record).
- `convexity_check.py` / `convexity_check.out` (all Derived arithmetic in this file).

**Failed or not obtained:**
- Celebi 2013 PDF (PMC proof-of-work page; Hindawi, Wiley and the Europe PMC PDF render returned challenge pages; archive.org returned errors).
- The Iraqi L&B paper's PDF (HTTP 500), a Malay thesis PDF (no connection), the Bioinformation PDF (HTTP 500).
- No browser has tried any of these. The PMC PDF link is `https://pmc.ncbi.nlm.nih.gov/articles/PMC3606791/pdf/TSWJ2013-806203.pdf`.
