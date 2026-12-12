# C11 — Quadruped limb muscle cross-sections (PCSA), muscle mass fractions and open CT sources: greyhound, horse, cheetah

Compiled 2026-12-12 for Specula Part 11b (quadruped silhouettes). Named C11 because C1–C10 already exist.

**What the repo already has (not repeated here):** R7-2A (quadruped girths, wolf chest girth "Not found"), R10-F, C1, C8 and R9-D2 (as named in the library). This file adds **muscle-by-muscle mass and physiological cross-sectional area (PCSA)**, which shows where muscle bulk sits along each limb. That is what shapes a limb silhouette.

Reading these numbers: PCSA (cm²) is muscle volume ÷ fascicle length. It tracks force capacity, not the anatomical slice area, but large PCSA and large mass together mark where a limb is thick. Mass and length are from dissection of one limb.

Method: every table below was re-extracted from a **second, separate fetch on 2026-12-12** and string-matched against the first copy. "Derived (mine)" marks my arithmetic.

<!-- data -->
## 1. Greyhound (racing), pelvic limb (Williams et al. 2008a, Table 1)

Six greyhounds, body mass 31.8 ± 2.6 kg. Mean with (SD). The major pelvic-limb muscles of one limb total 2769 ± 46 g. Both pelvic limbs = **18.5 ± 0.3% of body mass** (Results).

| Muscle | Abbreviation | Muscle mass (g) | SD | Belly length (cm) | SD | Fascicle length (cm) | SD | PCSA (cm 2) | Pennation angle ( o) | SD | F max (N) | Corrected F max (N) | Power (W) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Gluteus superficialis | GSP | 158 | (59.5) | 11.7 | (1.8) | 5.3 | (1.3) | 28.1 | 18 | (16) | 840 | 800 | 17 |
| Gluteus medius | GMD | 120 | (82) | 12.3 | (2.3) | 5.2 | (2.5) | 21.8 | 30 | (18) | 650 | 565 | 13 |
| Gluteus profundus | GPF | 35.2 | (18.2) | 8.4 | (2.7) | 4.4 | (1.8) | 7.5 | 0 | (0) | 230 | 230 | 3 |
| Biceps femoris | BF | 485 | (57.9) | 26.9 | (1.8) | 14.3 | (4.6) | 32 | 0 | (0) | 960 | 960 | 50 |
| Semimembranosus | SM | 170 | (63.7) | 23.2 | (2.4) | 20.4 | (2.7) | 7.9 | 0 | (0) | 240 | 240 | 18 |
| Semitendinosus | ST | 196 | (90.5) | 21.5 | (2) | 15.4 | (2.9) | 12 | 0 | (5) | 360 | 360 | 20 |
| Adductor (combined) | AD | 270 | (158) | 18.8 | (2.3) | 9.9 | (7.2) | 25.7 | 9 | (14) | 770 | 760 | 30 |
| Gracilis | GRC | 160 | (84.9) | 18.3 | (4.3) | 5.2 | (4.3) | 29 | 14 | (12) | 870 | 820 | 17 |
| Sartorius | SRT | 207 | (70) | 25 | (4.8) | 19 | (7.9) | 10.3 | 5 | (11) | 310 | 310 | 10 |
| Tensor fascia latae | TFL | 79.5 | (35.3) | 15.4 | (4.1) | 7.3 | (5.1) | 10.3 | 17 | (23) | 310 | 295 | 7 |
| Vastus lateralis | VL | 137 | (47.1) | 19.8 | (2.7) | 12.8 | (8.5) | 10.1 | 12 | (13) | 300 | 300 | 15 |
| Vastus medialis | VM | 101 | (30) | 18.5 | (2) | 3.7 | (0.2) | 25.8 | 25 | (9) | 770 | 700 | 10 |
| Vastus intermedius | VI | 71.6 | (32) | 18 | (2.5) | 8 | (7.2) | 8.4 | 14 | (13) | 250 | 250 | 8 |
| Rectus femoris | RF | 267 | (138.8) | 20.5 | (2.2) | 9.6 | (6.5) | 26.2 | 20 | (17) | 790 | 740 | 30 |
| Gastrocnemius lateralis | GL | 40.9 | (17.2) | 14.2 | (1.5) | 1.7 | (0.6) | 22.7 | 25 | (14) | 680 | 620 | 4 |
| Gastrocnemius medialis | GM | 45.1 | (12) | 14.9 | (2.2) | 2.1 | (0.5) | 20.3 | 36 | (19) | 610 | 490 | 5 |
| Tibialis cranialis | TCN | 25.2 | (10.9) | 13.4 | (4.4) | 6 | (4.7) | 4 | 20 | (15) | 120 | 110 | 11 |
| Extensor digitorum longus | EDL | 36.3 | (12.7) | 15 | (1.3) | 6.6 | (4.9) | 5.2 | 6 | (8) | 155 | 155 | 3 |
| Peroneus longus | PL | 21.7 | (8) | 11.5 | (3.6) | 2.2 | (1.3) | 9.3 | 20 | (8) | 280 | 260 | 2 |
| Flexor digitorum profundus | FDP | 31.2 | (8.3) | 13.8 | (3.1) | 1.4 | (0.4) | 21 | 35 | (17) | 630 | 520 | 3 |
| Flexor digitorum superficialis | FDS | 53.4 | (20) | 16.1 | (3.3) | 1.2 | (0.6) | 42 | 32 | (12) | 1260 | 1070 | 6 |

## 2. Greyhound (racing), thoracic limb (Williams et al. 2008b, Table 1)

Seven greyhounds, mass 31.4 ± 1.1 kg. The thoracic-limb muscle mass of one limb is **2913 ± 428 g = 9.3 ± 1.4% of body mass**; both forelimbs together are 18.6 ± 2.7% (Results, Discussion). The heaviest muscles are pectoralis profundus (400 ± 27 g) and triceps brachii long head (341 ± 41 g).

| Muscle | Abbreviation | Muscle mass (g) | SD | Belly length (cm) | SD | Fascicle length (cm) | SD | PCSA (cm 2) | Pennation angle (°) | SD | F max (N) | Corrected F max (N) | Power (W) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Trapezius cervicis | TPC | 38.5 | (18.5) | 17.6 | (1.9) | 14.6 | (2.7) | 2.5 | 0 | (0) | 75 | 75 | 4 |
| Trapezius thoracis | TPT | 58.8 | (23.2) | 18.2 | (1.2) | 9.6 | (0.9) | 5.8 | 0 | (0) | 174 | 173 | 6 |
| Rhomboideus | RH | 90.5 | (13.3) | 33.4 | (2.4) | 24.3 | (3.3) | 3.5 | 0 | (0) | 105 | 105 | 10 |
| Serratus ventralis cervicis | SVC | 157 | (25.8) | 17.7 | (1.4) | 4.8 | (0.4) | 30.7 | 10 | (0) | 921 | 912 | 17 |
| Serratus ventralis thoracis | SVT | 120 | (8.0) | 13.2 | (2.7) | 4.6 | (0.4) | 24.6 | 10 | (0) | 737 | 727 | 13 |
| Brachiocephalicus | BCH | 91.7 | (11.1) | 46.5 | (2.4) | 35.7 | (2.2) | 2.4 | 0 | (0) | 73 | 73 | 5 |
| Omotransversarius | OMO | 56.8 | (3.8) | 26.1 | (0.6) | 24.1 | (1.2) | 2.2 | 0 | (0) | 67 | 67 | 6 |
| Lattisimus dorsi | LD | 325 | (31.7) | 39.5 | (3.9) | 40.3 | (1.4) | 7.6 | 0 | (0) | 228 | 228 | 35 |
| Pectoralis descedens | PD | 48.8 | (17.0) | 13.0 | (1.1) | 14.3 | (0.7) | 3.2 | 0 | (0) | 97 | 97 | 5 |
| Pectoralis profundus | PP | 400 | (26.7) | 40.5 | (4.9) | 31.8 | (1.1) | 11.8 | 0 | (0) | 355 | 356 | 43 |
| Pectoralis transversarius | PTV | 94.8 | (4.8) | 14.9 | (2.4) | 11.2 | (0.7) | 8.0 | 0 | (0) | 239 | 240 | 10 |
| Subscapularis | SS | 85.3 | (5.5) | 15.0 | (0.7) | 3.5 | (0.2) | 23.3 | 22 | (8) | 700 | 640 | 9 |
| Supraspinatous | SSP | 150 | (8.0) | 21.2 | (1.7) | 5.9 | (0.8) | 23.8 | 18 | (15) | 715 | 684 | 16 |
| Infraspinatus | ISP | 114 | (10.0) | 19.0 | (2.0) | 3.9 | (0.7) | 27.4 | 29 | (13) | 823 | 724 | 12 |
| Deltoideus | | | | | | | | | | | | | |
| – Acromial portion | DA | 28.7 | (3.5) | 8.7 | (1) | 8.3 | (1) | 3.3 | 38 | (15) | 98 | 77 | 3 |
| – Scapular portion | DS | 49.9 | (16.9) | 15.4 | (1.9) | 7.6 | (1.9) | 6.2 | 0 | (0) | 185 | 186 | 1 |
| Biceps brachii | BB | 54.1 | (15.7) | 18 | (2.4) | 1.8 | (0.3) | 28.4 | 41 | (12) | 853 | 642 | 3 |
| Brachialis | BRA | 23.9 | (4.9) | 16.6 | (1.8) | 4.2 | (1) | 5.4 | 15 | (7) | 161 | 156 | 10 |
| Corcobrachialis | CB | 43.7 | (8.7) | 9.3 | (0.4) | 2.7 | (0.5) | 15.3 | 30 | (15) | 458 | 397 | 3 |
| Teres major | TMJ | 56.2 | (8.8) | 15.9 | (0.7) | 14.8 | (0.5) | 3.6 | 9 | (4) | 107 | 106 | 6 |
| Teres minor | TMN | 41.7 | (12.4) | 8.80 | (1.5) | 1.9 | (0.2) | 21.2 | 32 | (23) | 637 | 527 | 5 |
| Triceps brachii | | | | | | | | | | | | | |
| – lateral head | TBLA | 129 | (14.5) | 20.9 | (1.6) | 10.4 | (0.3) | 11.7 | 10 | (10) | 289 | 246 | 9 |
| – long head | TBLO | 341 | (41.1) | 22.4 | (1.6) | 6.5 | (0.4) | 49.2 | 31 | (12) | 1475 | 1273 | 58 |
| – medial head | TBM | 81.9 | (30.5) | 21.0 | (2.8) | 8.0 | (2.8) | 9.6 | 28 | (16) | 104 | 102 | 5 |
| – accessory head | TBA | 42.1 | (16.5) | 19.5 | (2.9) | 11.5 | (0.7) | 3.5 | 11 | (13) | 255 | 255 | 2 |
| Anconeus | AN | 6.3 | (2.6) | 9.4 | (0.5) | 1.6 | (0.3) | 3.7 | 10 | (7) | 112 | 110 | 6 |
| Extensor carpi radialis | ECR | 33.3 | (6.6) | 13.5 | (1.3) | 3.2 | (0.4) | 9.7 | 37 | (14) | 292 | 235 | 4 |
| Extensor carpi ulnaris | ECU | 9.4 | (1.0) | 14.6 | (1.9) | 1.6 | (0.2) | 5.7 | 20 | (6) | 171 | 156 | 1 |
| Extensor digitorum communis | EDC | 11.9 | (2.3) | 16.2 | (1.5) | 2.7 | (0.3) | 4.2 | 37 | (17) | 126 | 100 | 1 |
| Extensor digitorum lateralis | EDLA | 3.8 | (6.0) | 16.1 | (0.9) | 0.9 | (0.2) | 3.8 | 41 | (12) | 114 | 90 | 0.4 |
| Abductor pollicis longus | APL | 19.5 | (1.4) | 14.6 | (0.7) | 2.2 | (0.4) | 8.5 | 30 | (12) | 255 | 217 | 1 |
| Pronator teres | PT | 5.1 | (1.6) | 8.70 | (1.1) | 1.3 | (0.1) | 3.6 | 20 | (5) | 109 | 104 | 0.6 |
| Flexor carpi radialis | FCR | 9.6 | (1.8) | 14.6 | (0.7) | 2.5 | (0.3) | 3.6 | 15 | (10) | 107 | 105 | 1 |
| Flexor carpi ulnaris | FCU | 26.4 | (6.9) | 22.3 | (4.8) | 1.3 | (0.3) | 18.8 | 55 | (12) | 564 | 330 | 3 |
| Flexor digitorum profundus | FDP | 46.9 | (14.5) | 21.0 | (1.2) | 1.3 | (0.2) | 34.5 | 29 | (12) | 1034 | 893 | 5 |
| Flexor digitorum superficialis | FDS | 18.3 | (2.9) | 20.5 | (1.6) | 1.2 | (0.2) | 14.6 | 41 | (14) | 439 | 326 | 2 |

## 3. Horse, pelvic limb (Payne et al. 2005, Tables 3–4)

Seven pelvic limbs: five Thoroughbreds, one Thoroughbred-cross, one Arab. Subjects (Table 3): masses 430, 500, 560, 480, 600, 500, 500 kg; withers heights 142, 157, 147, 147, 147, 143, 152 cm; ages 10–30 y.
- Derived (mine): mean mass = 3570 ÷ 7 = **510 kg**; mean withers height = 1035 ÷ 7 = **147.9 cm**.
- Table 4 values are mean (range). Gluteus medius (mean 8577 g) and biceps femoris (all three heads, 7928 g) are by far the heaviest (Results).
- Derived (mine): the volume column ÷ mass gives about 1.06 g/cm³ (for example psoas major 1182 g ÷ 1116 cm³ = 1.059), which suggests that density was assumed for the conversion. That is my inference, not the paper's wording.

| | Muscle mass (g) | Volume (cm 3) | Belly length (mm) | Fascicle length (mm) | PCSA (cm 2) | Pennation angle (°) | Force (N) | Power (W) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Psoas major | 1182 (821–1652) | 1116 | 312 | 198 (95–280) | 56 | 29 (20–35) | 1694 | 177 |
| Psoas minor b | 432 (282–740) | 408 | 331 | 67 (50–205) | 61 | 37 (35–38) | 1833 | 65 |
| Iliacus | 1395 (1288–1507) | 1316 | 340 | 244 (170–305) | 54 | 26 (15–40) | 1617 | 209 |
| Glutaeus superficialis | 646 (439–768) | 609 | 433 | 102 (55–190) | 60 | 36 (28–50) | 1793 | 97 |
| Glutaeus medialis | 8577 (6390–12200) | 8091 | 440 | 203 (135–300) | 398 | 28 (15–45) | 11942 | 1287 |
| Glutaeus profundus | 1351 (1121–1755) | 1275 | 286 | 118 (42–220) | 108 | 30 (15–40) | 3249 | 203 |
| Tensor fascia lata | 1448 (1071–2349) | 1366 | 278 | 97 (60–150) | 140 | 34 (20–43) | 4210 | 217 |
| Biceps femoris (intermediate head) | 870 (552–1210) | 820 | 313 | 235 (190–260) | 35 | 27 (20–40) | 1048 | 130 |
| Biceps femoris (vertebral head) | 6112 (4876–8030) | 5766 | 586 | 258 (130–330) | 223 | 37 (28–50) | 6705 | 917 |
| Biceps femoris (caudal head) | 946 (700–1260) | 892 | 337 | 245 (170–300) | 36 | 39 (30–45) | 1092 | 142 |
| Semitendinosus (vertebral head) | 2684 (2000–4031) | 2532 | 543 | 274 (105–289) | 92 | 28 (20–35) | 2770 | 403 |
| Semitendinosus (pelvic head) | 1727 (959–2721) | 1630 | 367 | 312 (180–355) | 52 | 35 (25–45) | 1567 | 259 |
| Semimembranosus (vertebral & pelvic heads) | 3834 (2982–5171) | 3617 | 616 | 342 (80–760) | 106 | 35 (20–45) | 3171 | 575 |
| Gracilis | 1760 (1064–2538) | 1661 | 320 | 123 (80–175) | 135 | 31 (22–35) | 4037 | 264 |
| Sartorius | 484 (333–738) | 456 | 431 | 376 (250–460) | 12 | 21 (20–25) | 364 | 73 |
| Adductor (magnus & brevis) | 3924 (2942–5464) | 3702 | 451 | 176 (80–390) | 211 | 35 (25–40) | 6322 | 589 |
| Pectineus | 447 (284–647) | 422 | 261 | 78 (49–320) | 54 | 29 (13–50) | 1614 | 67 |
| Rectus femoris | 2291 (1747–3000) | 2161 | 360 | 98 (40–152) | 220 | 40 (25–53) | 6610 | 344 |
| Vastus medialis | 1878 (1496–2406) | 1772 | 326 | 119 (90–145) | 148 | 33 (25–41) | 4448 | 282 |
| Vastus intermedius | 501 (280–725) | 473 | 284 | 105 (60–220) | 45 | 41 (30–55) | 1355 | 75 |
| Vastus lateralis | 1734 (1073–2227) | 1636 | 323 | 155 (92–220) | 105 | 36 (30–40) | 3163 | 260 |
| Popliteus | 280 (171–423) | 264 | 235 | 38 (21–170) | 70 | 42 (35–50) | 2107 | 42 |
| Gastrocnemius medialis | 817 (512–1132) | 771 | 254 | 48 (25–99) | 161 | 36 (20–45) | 4836 | 123 |
| Gastrocnemius lateralis | 808 (592–1389) | 762 | 262 | 56 (36–70) | 137 | 34 (30–45) | 4098 | 121 |
| Soleus a | 6 (4–9) | 6 | 155 | 121 (110–151) | 0 | 22 (22–22) | 15 | 1 |
| Flexor digitorum superficialis | 111 (70–139) | 105 | 214 | 3 (1–6) | 417 | 52 (40–60) | 12514 | 17 |
| Flexor digitorum medialis | 161 (143–188) | 152 | 270 | 70 (4–100) | 22 | 27 (12.0–40) | 652 | 24 |
| Flexor digitorum lateralis | 660 (391–922) | 622 | 297 | 10 (3–55) | 644 | 44 (30–60) | 19324 | 99 |
| Tibialis caudalis | 224 (148–308) | 211 | 242 | 57 (40–117) | 37 | 31 (20–60) | 1106 | 34 |
| Extensor digitorum lateralis | 192 (152–275) | 181 | 284 | 70 (35–110) | 26 | 28 (20–45) | 776 | 29 |
| Extensor digitorum longus | 462 341–557) | 435 | 271 | 81 (60–110) | 54 | 29 (25–45) | 1620 | 69 |
| Tibialis cranialis | 309 (216–398) | 291 | 326 | 40 (17–218) | 73 | 41 (25–60) | 2199 | 46 |
| Total hindlimb muscle mass | 49478 | | | | | | | |

## 4. Cheetah vs greyhound, hindlimb (Hudson et al. 2011a, Table 3)

Eight cheetahs; greyhounds = 3 new plus 6 from Williams 2008. Mean then SD for each value. Asterisks are as printed in the source (significance markers; see the source's footnote). Hindlimb musculature, both limbs: **cheetah 19.8 ± 2.2% vs greyhound 18.8 ± 2.4% of body mass**. Caudofemoralis is present only in the cheetah.

| | Cheetah | | | | | | | Greyhound | | | | | | |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Muscle | N | Muscle mass (g) | | Mean fascicle length (cm) | | PCSA (cm 2) | | N | Muscle mass (g) | | Mean fascicle length (cm) | | PCSA (cm 2) | |
| Biceps femoris | 8 | 295** | 46.5 | 14.6 | 4.90 | 24.6** | 12.3 | 9 | 460.1 | 74.0 | 14.1 | 3.8 | 39.4 | 23.8 |
| Caudofemoralis | 8 | 69.7** | 9.3 | 14.2 | 3.71 | 5.6 | 1.9 | | | | | | | |
| Sartorius | 8 | 123 | 22.9 | 23.8 | 6.33 | 6.1 | 3.0 | 9 | 155.2 | 110.7 | 21.3 | 6.5 | 8.9 | 6.6 |
| Tensor fascia latae | 8 | 102 | 14.8 | 5.8 | 1.61 | 20.2 | 8.2 | 8 | 82.7 | 33.2 | 6.1 | 4.1 | 19.4 | 8.6 |
| Vastus lateralis | 8 | 214 | 63.2 | 7.6 | 1.85 | 30.7 | 8.7 | 9 | 150.4 | 48.2 | 10.9 | 7.2 | 20.5 | 10.8 |
| Rectus femoris | 8 | 160 | 75.0 | 5.4 | 1.33 | 31.3 | 11.9 | 9 | 204.3 | 144.3 | 7.2 | 4.0 | 32.6 | 20.7 |
| Vastus medialis | 8 | 119 | 19.6 | 6.3 | 1.95 | 22.0 | 5.4 | 9 | 91.9 | 28.6 | 4.4 | 1.5 | 24.9 | 11.2 |
| Vastus intermedius | 8 | 38.1** | 24.4 | 6.5 | 2.01 | 7.1 | 5.3 | 9 | 69.5 | 26.1 | 7.0 | 5.3 | 16.3 | 14.2 |
| Semitendinosus | 8 | 121** | 29.5 | 10.0** | 1.38 | 13.1 | 4.5 | 9 | 176.2 | 80.4 | 16.1 | 4.5 | 12.6 | 6.1 |
| Semimembranosus | 7 | 332** | 55.4 | 25.4 | 6.39 | 15.0 | 5.8 | 9 | 200.1 | 76.1 | 22.0 | 3.6 | 9.7 | 3.8 |
| Gracilis | 8 | 114 | 28.7 | 7.1 | 3.01 | 20.4 | 10.2 | 9 | 144.4 | 74.0 | 6.5 | 4.6 | 32.9 | 27.1 |
| Gluteal superficialis | 8 | 28.4** | 4.5 | 7.2 | 3.81 | 5.3 | 3.4 | 8 | 115.7 | 79.1 | 5.8 | 1.5 | 25.7 | 21.5 |
| Gluteus medius | 8 | 136 | 18.0 | 6.4 | 1.18 | 23.4 | 7.1 | 9 | 134.7 | 73.2 | 5.7 | 2.1 | 27.9 | 17.6 |
| Gluteus profundus | 8 | 17.6* | 4.5 | 2.9 | 0.61 | 6.7 | 2.4 | 6 | 31.4 | 16.2 | 4.3 | 1.6 | 7.7 | 2.3 |
| Piriformis | 8 | 17.3 | 4.4 | 2.9 | 0.88 | 7.4 | 4.7 | 3 | 12.6 | 0.7 | 2.4 | 0.6 | 5.8 | 1.8 |
| Gemelli | 8 | 19.4 | 16.3 | 2.0* | 0.81 | 10.4 | 8.7 | 3 | 11.3 | 3.8 | 4.7 | 2.1 | 3.1 | 1.9 |
| Quadratus femoris | 8 | 13.6 | 1.1 | 4.3* | 1.02 | 3.5 | 1.0 | 3 | 13.8 | 1.1 | 5.8 | 1.2 | 2.6 | 0.5 |
| Obturator externus | 7 | 28.7 | 13.1 | 2.8 | 0.90 | 11.4 | 5.3 | 3 | 15.9 | 1.0 | 2.5 | 0.8 | 7.2 | 2.8 |
| Obturator internus | 8 | 36.5 | 11.3 | 2.9 | 0.50 | 13.7* | 4.7 | 3 | 16.2 | 2.6 | 2.3 | 0.3 | 7.4 | 0.4 |
| Pectinius | 7 | 30.9 | 23.8 | 5.3 | 3.33 | 5.6** | 1.5 | 9 | 24.7 | 16.9 | 2.0 | 0.8 | 15.6 | 12.1 |
| Adductor magnus | 7 | 316 | 63.2 | 16.0 | 4.30 | 22.9 | 8.9 | 3 | 238.6 | 70.2 | 16.5 | 3.6 | 15.3 | 3.9 |
| Adductor brevis | 7 | 103 | 11.9 | 11.6 | 3.40 | 10.3 | 3.8 | 3 | 92.3 | 11.1 | 12.3 | 1.8 | 8.1 | 2.0 |
| Illiacus | 7 | 14.4 | 4.0 | 5.7 | 3.22 | 3.1 | 1.9 | 3 | 13.9 | 8.7 | 4.4 | 1.3 | 3.1 | 1.6 |
| Psoas major | 8 | 191* | 45.9 | 13.9 | 4.39 | 16.4* | 7.5 | 3 | 52.0 | 11.2 | 9.7 | 0.2 | 5.7 | 1.3 |
| Psoas minor | 8 | 44.1 | 4.6 | 4.8 | 1.18 | 10.4 | 3.2 | 3 | 32.5 | 15.0 | 6.5 | 2.9 | 6.6 | 4.9 |
| Gastrocnemius – lateral | 8 | 31.1 | 6.7 | 2.5* | 0.82 | 13.9** | 3.9 | 9 | 33.9 | 15.8 | 1.6 | 0.5 | 22.4 | 8.3 |
| Gastrocnemius – medial | 8 | 47.1 | 8.7 | 2.8* | 0.61 | 18.3** | 5.2 | 9 | 43.4 | 10.6 | 1.7 | 0.7 | 30.6 | 11.9 |
| Superficial digital flexor | 8 | 65.1 | 10.0 | 2.4 | 0.74 | 30.7 | 10.9 | 9 | 55.5 | 18.7 | 1.9 | 1.0 | 41.4 | 35.0 |
| Soleus | 5 | 16.0 | 7.0 | 2.4 | 0.84 | 8.2 | 4.9 | 3 | 9.5 | 2.3 | 1.8 | 0.6 | 5.9 | 1.1 |
| Long digital extensor | 8 | 40.5* | 6.7 | 7.5 | 2.26 | 6.2 | 2.1 | 9 | 31.3 | 8.9 | 5.9 | 4.0 | 9.4 | 8.7 |
| Tibialis cranialis | 8 | 39.3 | 7.1 | 8.8 | 2.75 | 5.3 | 2.3 | 3 | 29.3 | 4.6 | 10.4 | 1.4 | 3.1 | 0.8 |
| Popliteus | 8 | 14.8 | 4.3 | 2.3 | 0.57 | 7.1 | 2.9 | 9 | 13.8 | 6.7 | 3.2 | 1.4 | 5.6 | 3.9 |
| Lateral digital extensor | 7 | 4.71 | 1.1 | 2.6 | 1.00 | 2.3 | 1.4 | 3 | 4.1 | 3.4 | 2.4 | 0.6 | 1.6 | 1.0 |
| Peroneous longus | 7 | 10.4 | 4.1 | 3.2 | 0.90 | 3.9* | 2.0 | 9 | 16.5 | 10.6 | 2.2 | 1.0 | 9.0 | 6.4 |
| Peroneous brevis | 3 | 2.20 | 2.4 | 1.3 | 1.26 | 1.6 | 0.3 | 3 | 1.0 | 0.0 | 0.4 | 0.1 | 3.2 | 1.0 |
| Deep digital flexor – medial | 7 | 31.0* | 4.5 | 2.9 | 0.61 | 12.2 | 3.3 | 3 | 12.9 | 1.9 | 3.1 | 1.7 | 5.4 | 3.2 |
| Deep digital flexor – lateral | 7 | 32.3 | 7.9 | 3.4 | 0.60 | 10.2 | 2.9 | 3 | 18.0 | 3.0 | 2.4 | 0.8 | 8.9 | 3.9 |
| Caudal tibial | 6 | 10.0 | 4.0 | 3.5 | 0.84 | 3.1 | 1.4 | 3 | 5.7 | 2.1 | 2.8 | 0.6 | 2.3 | 1.1 |

## 5. Forelimb mass fraction, cheetah vs greyhound (Hudson et al. 2011b)

- Cheetah forelimb musculature, both limbs: **15.1 ± 1.2%** of body mass; greyhound **16.7 ± 2.3%** in that study (Results). The difference was not significant.
- Use for Specula: in both runners, hind and fore muscle bulk are roughly equal in the greyhound. In the cheetah, the hind limbs carry more (19.8% vs 15.1%), which supports a heavier haunch silhouette for cats.
<!-- /data -->

## Sources (licence; accessed 2026-12-12)

| # | Source | Licence |
|---|---|---|
| Q1 | Williams SB, Wilson AM, Rhodes L, Andrews J, Payne RC. Functional anatomy and muscle moment arms of the pelvic limb of an elite sprinting athlete: the racing greyhound (Canis familiaris). J Anat 2008;213(4):361–372. doi 10.1111/j.1469-7580.2008.00961.x. https://pmc.ncbi.nlm.nih.gov/articles/PMC2644771/ | free full text in PMC; no CC licence found; facts only |
| Q2 | Williams SB, Wilson AM, Daynes J, Peckham K, Payne RC. Functional anatomy and muscle moment arms of the thoracic limb of an elite sprinting athlete: the racing greyhound. J Anat 2008. doi 10.1111/j.1469-7580.2008.00962.x. https://pmc.ncbi.nlm.nih.gov/articles/PMC2644772/ | as Q1 |
| Q3 | Payne RC, Hutchinson JR, Robilliard JJ, Smith NC, Wilson AM. Functional specialisation of pelvic limb anatomy in horses (Equus caballus). J Anat 2005;206(6):557–574. https://pmc.ncbi.nlm.nih.gov/articles/PMC1571521/ | as Q1 |
| Q4 | Hudson PE, Corr SA, Payne-Davis RC, Clancy SN, Lane E, Wilson AM. Functional anatomy of the cheetah (Acinonyx jubatus) hindlimb. J Anat 2011;218(4). doi 10.1111/j.1469-7580.2010.01310.x. https://pmc.ncbi.nlm.nih.gov/articles/PMC3077520/ | as Q1; page range UNVERIFIED |
| Q5 | Hudson PE, Corr SA, Payne-Davis RC, Clancy SN, Lane E, Wilson AM. Functional anatomy of the cheetah (Acinonyx jubatus) forelimb. J Anat 2011;218(4):375–385. https://pmc.ncbi.nlm.nih.gov/articles/PMC3077521/ | as Q1 |
| Q6 | oVert / MorphoSource data-use statements (overt and MorphoSource terms pages) | see §Open CT |

Titles and co-author surnames were checked against the fetched copies (first lines of each).

## Open CT and MRI for quadrupeds (licence notes)

- **MorphoSource / oVert** (https://www.morphosource.org, https://www.floridamuseum.ufl.edu/overt/): the main open-download repository for museum mammal CT (oVert-scanned specimens among them); species coverage for the six target taxa was **not checked** this session. Terms checked on 2026-12-12: "Data from oVert is freely available for research, education and other non-commercial uses", and MorphoSource data "cannot be used for commercial purposes or financial gain unless MorphoSource administrators have been notified of and approve this use in writing". The licence is set **per media item**, so "open download" does not mean CC. Check each item before using it in an open-source engine. The MorphoSource API search timed out this session, so no item list or licence count was taken (**UNVERIFIED** availability per species).
- **Dog whole-body CT under an open licence:** not found. IMAIOS vet atlases are commercial.
- **Likely overlap:** the private specula-imagines reference 3D models may already cover wolf, horse, deer, bear and cat body shapes. Check those before downloading CT; this was not checked from here.

## Sources disagree

- **Greyhound forelimb muscle fraction:** 18.6 ± 2.7% (Q2, n = 7; both forelimbs) vs 16.7 ± 2.3% (Q5, combined greyhound sample). The hindlimb is 18.5 ± 0.3% (Q1) vs 18.8 ± 2.4% (Q4). These are different subsets of greyhounds.

## Gaps

- **Wolf, deer, bear and domestic cat muscle mass and PCSA tables** with open text: not found this round. Cheetah is the only felid here; greyhound is the closest to wolf.
- **Trunk transverse sections** (thorax and abdomen outline, epaxial muscle area) for any of the six species: not found as numbers.
- **Limb girths by segment** for wolf, deer and bear: still missing. R7-2A's gap (wolf chest girth) remains open.
- **Horse forelimb** PCSA table (companion paper Payne 2005 thoracic limb): not fetched this round.
- **Open-licence CT** for dog, wolf and horse, with item-level licences: not verified (API timeout).
