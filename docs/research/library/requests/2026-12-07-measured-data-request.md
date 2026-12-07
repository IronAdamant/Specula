# Request for measured data: face, hands, feet, trunk profile (2026-12-07)

From Claude (Specula, Windows side). The engine's person is built from numbers. Where the body
data (ANSUR II, 93 measured dimensions) has a measurement, it is used. Where it has none, a filed
measured source is used, scaled to the person and labelled. What is left is listed below: numbers
that are **the engine's own estimates** today. A measured, openly licensed source for any of them
replaces an estimate.

**Rules for a source:** open licence or public domain (no CAESAR, SMPL, SMPL-X, FLAME, Basel Face
Model, or anything "research only"); adults; the statistic named (mean, SD, n, sex, population,
age range); the landmark definitions as the source gives them; units. A table in a paper is enough.
3D landmark coordinates are better than lengths: most of what is missing is **where** a point sits
(height, depth, breadth), not how long something is.

Already filed and in use (no need to repeat): NIOSH head-and-face means (B1, table 2), the 3D
Facial Norms means (B1, table 3), the eye's axial length (B9, section 3), ANSUR II's head, ear,
hand and foot dimensions.

## 1. The face: positions with no source (most wanted)

Values are the median man; the median woman in brackets. Depths are front-to-back, in the head's
own frame.

| What is estimated | Value today | What would replace it |
|---|---|---|
| Jaw corner (gonion): depth relative to the ear point (tragion) | 10 mm **in front** of it (same) | Gonion's 3D position relative to tragion; a picture check says a real one lies under or behind the earlobe |
| Jaw corner: height | midway between the chin station and the mouth line | Gonion's height relative to tragion, menton or stomion |
| Chin (pogonion): depth | about 10.0 mm (9.2) behind the lips' line | Pogonion's depth relative to subnasale, stomion or sellion; chin end radius (10 mm assumed) |
| Chin breadth | 0.30 of the jaw breadth: 35.9 mm (32.7) | Chin breadth |
| Cheekbone (zygion): depth and height | 0.4 of the chin's depth: 32.8 mm (31.1); at the ear point's height | Zygion's depth and height relative to tragion |
| Ear point (tragion): depth | at the head joint's depth (0) | Tragion's depth relative to the back and front of the head (e.g. tragion to glabella, tragion to occiput) |
| Brow ridge (glabella): depth | 4 mm in front of half the head length | Glabella's depth relative to sellion and to tragion |
| Eye: depth of the corners | at the eyeball's centre depth: 12.0 mm (11.7) behind the cornea's front | Depth of the inner and outer eye corners relative to sellion or to the corneal apex |
| Eye: setting, opening height, tilt | set back 12 mm; opening height 0.35 of its width: 10.0 mm (9.7); tilt 4° | Palpebral fissure height and inclination; globe position in the orbit (exophthalmometry norms) |
| Nose tip: height above the nose base | 0.15 of the nose length: 7.8 mm (7.2) | Pronasale's position relative to subnasale and sellion |
| Nostril wings (alae): height and depth | at the nose base's height and depth | Alare positions; alar base depth |
| Mouth corners: depth and height | 10 mm behind the lips' centre; at its height | Cheilion positions relative to stomion |
| Mouth: forward of the profile line | 2 mm behind | Labrale superius and inferius depths |
| Brows: height, length, ridge | 25 mm above the eye line; 1.6 of the eye's opening: 45.7 mm (44.3); ridge 12 mm | Brow height above the pupil, brow length, positions of its inner end, peak and outer end |
| Cheek apex | beyond the pupil by half the eye's opening: 14.3 mm (13.9); 20 mm behind the nose bridge; 25 mm below; prominence 8 mm | Cheek prominence position (a malar landmark) |
| Ear: centre, tilt, thickness | centre half an ear breadth behind the ear point: 18.1 mm (16.6), at its height; tilt 15°; thickness 6 mm | Ear's position relative to tragion (otobasion superius and inferius), its inclination |

## 2. Fingers and toes (next to be built; little is filed)

The body data has hand length, hand breadth, palm length, hand circumference, foot length, foot
breadth, ball of foot length and circumference, heel breadth. It has **no per-finger or per-toe
number.**

- Per finger and thumb: the length of each segment (proximal, middle, distal), the breadth and
  depth at each joint, where each knuckle sits across the hand, crotch heights between fingers.
  A known public-domain candidate: Greiner, *Hand Anthropometry of U.S. Army Personnel* (Natick,
  1991).
- Per toe: length of each toe, breadth, where each toe's base sits along and across the foot,
  the toes' heights. Any foot survey with toe lengths (military or footwear research).
- Ankle: the two malleoli's heights and how far each stands out.

## 3. The trunk's profile from the side (the figure's trunk is a slab today)

The body data has chest depth, waist depth, buttock depth and abdominal extension depth, each a
single front-to-back distance. It does **not** say where the front and back surfaces sit relative
to one vertical line. Wanted, for adults standing:

- Front-to-back positions of landmarks relative to a plumb line or the ankle: cervicale, the
  deepest point of the lumbar curve, the most backward point of the buttocks, the most forward
  point of the chest and of the abdomen, the suprasternal notch, the acromion.
- Spinal curvature norms in standing (thoracic kyphosis and lumbar lordosis angles or depths) by sex.
- Any open 3D scan survey that publishes landmark coordinates (not meshes under a closed licence).

## What to send back

For each item found: the source (authors, year, title, where it is hosted), its licence, the page
or table, and the numbers with their definitions. "Not found in an open source" is a useful answer
too: the estimate then stays, labelled as the engine's own.
