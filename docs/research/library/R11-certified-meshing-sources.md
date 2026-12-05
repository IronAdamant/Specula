# Certified meshing: source dossier for Specula (5 Dec 2026, Sydney time)

**Ground rules followed**
- Only lawful open copies were used: author or group pages, university repositories, arXiv, and publisher open-access pages. No shadow libraries were used. One search result pointed to LibGen; it was ignored.
- Use this for the maths only. Specula copies no code.
- Every answer is tagged with the page or section it comes from.
- **NOT FOUND** means the sources read here didn't say it. Gaps were not filled from memory.
- **[Our note]** marks our own observation or transcription, not a statement in the source.
- **Licence/access** quotes what the hosting page or PDF says. "No licence stated" means we found no statement; don't read that as permission to redistribute.
- Local copies of everything are in `/workspace/specula-research/src/`.

---

## 1. Plantinga & Vegter (SGP 2004; Visual Computer 2007; Plantinga PhD thesis)

### Links
| Item | URL | Host | Licence / access as stated |
|---|---|---|---|
| PV, "Isotopic approximation of implicit curves and surfaces", SGP 2004, DOI 10.2312/SGP/SGP04/251-260 | https://diglib.eg.org/bitstreams/b2c62120-01d7-4cef-9d00-390095f5c957/download | Eurographics Digital Library | Free download, no login. PDF footer: "© The Eurographics Association 2004." No open licence stated. **Link only.** (Groningen also lists it at https://research.rug.nl/files/2952308/2004ProcGeomProcPlantinga.pdf; that URL is behind a Cloudflare check for scripts.) |
| PV, "Isotopic meshing of implicit surfaces", Visual Computer 23 (2007) 45–58, DOI 10.1007/s00371-006-0083-6 (publisher's version) | https://pure.rug.nl/ws/portalfiles/portal/2777927/2007VisCompPlantinga.pdf (record: https://research.rug.nl/en/publications/isotopic-meshing-of-implicit-surfaces/) | University of Groningen repository | Cover page: "Other than for strictly personal use, it is not permitted to download or to forward/distribute the text or part of it without the consent of the author(s) and/or copyright holder(s), unless the work is under an open content license… may also be distributed here under the terms of Article 25fa of the Dutch Copyright Act, indicated by the 'Taverne' license." PDF: "© Springer-Verlag 2006". **Link only, not attachable.** |
| S. Plantinga, *Certified Algorithms for Implicit Surfaces*, PhD thesis, Groningen, awarded 16 Feb 2007 | https://cs.nyu.edu/exact/pap/mesh/vegter/plantingaThesis.pdf | **Third-party copy** on the NYU Courant "Exact" group site, not hosted by the author or Groningen. The Groningen record (https://research.rug.nl/en/publications/certified-algorithms-for-implicit-surfaces) has no full text. | No licence stated. The PDF is "thesis.dvi", 115 pp, created 29 Sep 2006, so it is **probably a pre-final draft**; the published thesis is listed at 120 pp. **Restatement/variant of the journal paper.** Link only. |

### Answers

**Q1. Fig. 18 face table, and how two cells sharing a face read it the same way**
- **Source text** (VC 2007, Sect. 7, journal p. 54; same wording in the thesis, §5.2 pp. 77–78, Fig. 5.1):
  - "The sides of each face of the octree can consist of either one octree edge or of two octree edges in case of a subdivided side."
  - "We walk around an octree face in a fixed direction, for example counterclockwise as seen from the positive axis perpendicular to that face, and starting at the corner vertex with largest coordinates. By checking whether the four sides are subdivided, this results in a unique sign pattern. We then triangulate the face according to the table in Fig. 18."
  - Fig. 18 caption: "Triangulation of octree faces. The eight possible vertex positions are labeled 0 through 7 in counterclockwise direction around the positive axis."
- **Why two cells agree** (same section): the walk direction and start corner are fixed by the face itself (the positive axis normal to it, and the corner with the largest coordinates), not by the cell. "Since the triangulation of octree faces is determined uniquely, this results in a tetrahedrization of the entire octree."
- **[Our note] Transcription of Fig. 18.** We read this from the figure image (VC 2007 p. 54, rendered at 500 dpi) and checked every cell. Check it against the PDF before relying on it.
  - Labels: 0 is the top-right corner (the start corner), 1 the top midpoint, 2 top-left, 3 the left midpoint, 4 bottom-left, 5 the bottom midpoint, 6 bottom-right, 7 the right midpoint.
  - Corners 0, 2, 4 and 6 are always present. The midpoints 1, 3, 5 and 7 are present only when that side is subdivided.
  - In the figure, columns are midpoint sets {none, 1, 3, 1+3} and rows are {none, 5, 7, 5+7}.
  - A face with n boundary vertices always gets n−2 triangles.

  | Midpoints present | Triangles |
  |---|---|
  | none | (0,2,4) (0,4,6) |
  | 1 | (1,2,4) (1,4,6) (0,1,6) |
  | 3 | (0,2,3) (0,3,6) (3,4,6) |
  | 1,3 | (1,2,3) (1,3,6) (3,4,6) (0,1,6) |
  | 5 | (0,2,5) (2,4,5) (0,5,6) |
  | 1,5 | (1,2,4) (1,4,5) (0,1,5) (0,5,6) |
  | 3,5 | (0,2,3) (0,3,5) (3,4,5) (0,5,6) |
  | 1,3,5 | (1,2,3) (1,3,5) (3,4,5) (0,1,5) (0,5,6) |
  | 7 | (0,2,7) (2,4,7) (4,6,7) |
  | 1,7 | (1,2,4) (1,4,7) (0,1,7) (4,6,7) |
  | 3,7 | (0,2,3) (0,3,7) (3,4,7) (4,6,7) |
  | 1,3,7 | (1,2,3) (1,3,7) (0,1,7) (3,4,7) (4,6,7) |
  | 5,7 | (0,2,7) (2,5,7) (2,4,5) (5,6,7) |
  | 1,5,7 | (1,2,4) (1,4,5) (1,5,7) (0,1,7) (5,6,7) |
  | 3,5,7 | (0,2,3) (0,3,7) (3,5,7) (3,4,5) (5,6,7) |
  | 1,3,5,7 | (1,2,3) (3,4,5) (5,6,7) (0,1,7) (1,3,5) (1,5,7) |

- **NOT FOUND:** how to handle a big leaf's face that lies against four smaller leaves. In that case the face centre is a vertex of the small cells. The table has no face-centre vertex, and neither the paper nor the thesis discusses this case.
  - **[Our note]** This looks like a possible T-junction to settle before implementing.
  - Lin–Yap avoid the question by meshing a face only from the side whose neighbour is not smaller ("active faces"; see §2 Q3).
  - Fig. 19 (VC 2007 p. 54) says only: "One of the 22 tetrahedra is shown."

**Q2. Which points get a sign in the tetrahedral variant, and how tetrahedra are formed**
- **Thesis algorithm ApproximateSurface** (§5.2 p. 77):
  1. "Subdivide T until for all leaves C we have 0∉□F(C) ∨ ⟨□∇F(C),□∇F(C)⟩ > 0."
  2. "BalanceOctree(T)."
  3. "for each face of the octree T do triangulate the face according to the subdivision of its edges."
  4. "for each leaf of the octree do add a centre vertex and create tetrahedra by connecting it to the triangles on the boundary of the leaf."
  5. "for each tetrahedron do determine the function sign of its vertices and mesh the tetrahedron using linear interpolation."
- **Journal version** (VC 2007 Sect. 7 p. 54):
  - "…tetrahedrize the cell by constructing a tetrahedron for each triangle, by connecting it to the center of the cube."
  - "we construct at most two triangles for each tetrahedron… If one of the four vertices has an opposite sign we construct one triangle, if two vertices have the opposite sign of the other two, we construct two triangles forming a 4-gon (Fig. 20)."
  - Sect. 5: "In the more convenient tetrahedral algorithm (Sect. 7), we shall use linear interpolation."
- **So the points that get a sign are the tetrahedron vertices:**
  - leaf corners;
  - midpoints of subdivided face sides (corners of finer neighbours);
  - the leaf centre.
  - **[Our note]** No face centres appear in the table.
- **Isotopy of the tetrahedral version** (thesis §5.2 p. 78): "we use the fact that the octree leaves are parametrizable in the direction of one of the axes. By considering the projection in the parametrizable direction, it is easy to see that the tetrahedrization results in a mesh isotopic to the mesh we constructed in the previous chapter." Only this sketch is given.

**Q3. F exactly zero at a corner**
- VC 2007 Sect. 4 (curves): "We can take ε arbitrarily small using a symbolic perturbation, by considering F to be strictly positive at a vertex whenever F ≥ 0."
- VC 2007 Sect. 5 (surfaces): "handled as with implicit curves, i.e., by considering F to be strictly positive whenever F ≥ 0."
- Lin–Yap–Yu, cxyz2012 §3.2, restate it: "this trick of [20] amounts to an infinitesimal perturbation."
- **NOT FOUND:** explicit text on zeros in the tetrahedral variant, including at the centre vertex or at a linear-interpolation endpoint.

**Q4. Is balancing required for the proof?**
- VC 2007 Sect. 6: "…balanced if neighboring leaves differ at most one level… After the subdivision process, we balance the octree."
- VC 2007 Sect. 4: "Balancing does not increase the complexity of the tree."
- VC 2007 Sect. 9: "This balancing facilitates both the algorithm and the proof. **We believe it is not necessary** for an isotopic result. Without balancing, the approximation for the leaves becomes more complicated and with the tetrahedral subdivision the individual tetrahedra could become very elongated, resulting in numerical problems. However, removal of the balancing would produce a smaller approximation."
- SGP 2004 §8 states it more firmly: "This balancing **is not necessary** for an isotopic result. Although the approximation for the leaves becomes more complicated, removal of the balancing would produce a slightly smaller approximation."
- **No proof without balancing is given** in either version. The journal softens the claim to "we believe".

**Q5. Distance and normal bounds**
- VC 2007 Sect. 9: "Although the resulting approximation is isotopic to S, it does not have to be close in terms of Hausdorff distance. To get a closer approximation the algorithm could be extended by subdividing cells where 0 ∈ F(C) to a given minimal level…"
- Also Sect. 9: "Note that if the gradient variation bound holds for the cell, it also holds for its subdivisions… Due to the bound on gradient variation, a smaller cell size also results in a better approximation of normals (see Fig. 24)."
- Conclusion: "An open problem remains how to improve the mesh quality (for example lower bounds on the angles of mesh triangles) without loosing isotopy."
- SGP 2004 says it "does not try to create a good approximation in terms of Hausdorff distance".
- **NOT FOUND:** any numeric distance or normal-angle bound.

**Q6. Non-smooth surfaces (creases, two sheets touching)**
- VC 2007 Sect. 9: "For curves or surfaces containing singularities, the subdivision does not terminate. By using a maximum depth… Although the isotopy close to a singularity is not guaranteed, this results in an isotopic approximation outside arbitrarily small bounding boxes around the singular points…"
  - Those leaves "could be identified, for example by triangulating these areas in a different color", and "other methods can be used… e.g., algebraic methods."
- Also Sect. 9: "The method introduced in [6] meshes implicit k-Lipschitz surfaces, which are not necessarily C1. Our method does not apply to this larger class of surfaces. However, it seems feasible that our condition on bounded variation of surface normals can be relaxed… bounded variation of normal cones… this extension goes beyond the scope of the current paper."
- **NOT FOUND:** anything specific to creases or to two sheets touching.

**Other useful facts**
- VC 2007 Sect. 5:
  - Marching-cubes configurations 5, 8, 12, 13 and 14 can't occur under the interval condition, leaving 9.
  - The ambiguous cases 4 and 6 are resolved by connecting so segments are parallel to (1,1,0), (1,0,1) or (0,1,1), depending on which way the face points.
- VC 2007 Sect. 6: mesh vertices go at edge centres, with an annulus case for nested loops (Fig. 14). Sect. 7 says the tetrahedral version has no annulus case and no ambiguities.
- VC 2007 Sect. 8 results table (Surface / Octree / Balanced / Triangles / Time s). The text extraction was garbled; this is our best reading, so check it against the PDF:

  | Surface | Octree | Balanced | Triangles | Time (s) |
  |---|---|---|---|---|
  | Tangle | 24,648 | 24,816 | 8,704 | 0.8 |
  | Chair | 232,072 | 233,402 | 43,014 | 6.2 |
  | Bear | 497,596 | 688,794 | 366,746 | 113.0 |
  | Nonalg | 29,275 | 40,293 | 24,612 | 2.0 |

---

## 2. Lin–Yap–Yu Cxyz (CAD 2013 / SPM 2012) and Lin–Yap Cxy (SoCG 2009 / DCG 2011)

### Links
| Item | URL | Host | Licence / access |
|---|---|---|---|
| Lin, Yap, Yu, "Non-local isotopic approximation of nonsingular surfaces", CAD 45(2):451–462, 2013 (Proc. SPM 2012), preprint 12 pp | https://cs.nyu.edu/exact/doc/cxyz2012.pdf (older version: https://cs.nyu.edu/~exact/doc/old/cxyz-socg12.pdf) | NYU Exact group (authors' group), listed at https://cs.nyu.edu/exact/papers/ | No licence or copyright statement on the page or the first pages. Author preprint. Link only. |
| Lin & Yap, "Adaptive isotopic approximation of nonsingular curves: the parametrizability and nonlocal isotopy approach", DCG 45(4):760–795, 2011 (SoCG 2009 special issue). Preprint "submitted to Elsevier July 3, 2009", 28 pp | https://cs.nyu.edu/exact/doc/cxy.pdf | NYU Exact group | No licence stated. Link only. |
| Long Lin, NYU PhD thesis, Sep 2011, 147 pp (restates and extends Cxyz) | https://cs.nyu.edu/exact/doc/thesis-lin.pdf | NYU Exact group | No licence stated on the first pages. Link only. |

### Answers

**Q1. The 3D predicates** (cxyz2012 §3.2)
- C0(B): 0∉□f(B) (Exclusion).
- Cx(B): 0∉□fx(B) (x-monotonicity). Cy and Cz are defined the same way.
- Cxyz(B): Cx ∨ Cy ∨ Cz (Parametrizability).
- C1(B): 0∉(□fx(B))²+(□fy(B))²+(□fz(B))² (Small Normal Variation; this is PV's test).
  - cxy.pdf §7 gives the equivalent form "0∉⟨□∇f(B),□∇f(B)⟩ … if p,q∈B then ⟨∇f(p),∇f(q)⟩>0".
  - **[Our note]** The two factors must be evaluated as independent intervals, not as squares.
- Cout = C0 in every algorithm. Cin = Cxyz for Snyder's method and Cxyz; Cin = C1 for PV.
- Boxes are classed Discarded, Candidate or Inconclusive.
- A zero at a corner is treated as positive (see §1 Q3).

**Q2. Uneven 2/4/8 splits and the aspect-ratio bound**
- cxyz2012 §6 (Rectangular Cxyz): "fix some arbitrary upper bound ρ>1 on the aspect ratio of any inconclusive box… ratio of the lengths of the longest edge to shortest edge."
- Children are numbered by the gray-code orthants 1=000, 2=001, 3=011, 4=010, 5=110, 6=111, 7=101, 8=100.
- The lists below are tried in order. For each candidate split, test C0 and Cxyz on the sub-boxes:
  - **L0:** B itself.
  - **L1 (half-splits):** B1234, B5678, B1278, B3456, B1458, B2367.
  - **L2 (quarter-splits):** B12, B34, B56, B78, B14, B23, B67, B58, B18, B27, B36, B45.
  - If none succeeds, do a full split into 8.
- Lin thesis §4.5 (p. 115; lists in eq. 4.8): "a priori bound ρ ⩾ 1 on the aspect ratio… we are not allowed to do those partial splits that will produce a child with aspect ratio > ρ."
  - Balancing uses SplitX, SplitY and SplitZ with rx(B)=max(wy,wz)/wx, and the ratio "might exceed ρ in the balancing phase".
  - An extra Adjust sub-phase handles Fig. 4.26: a half-split when wy(A)=2wy(B) and wz(B)=2wz(A).
- The 2D analogue (cxy.pdf, Rect section):
  - α(B)=wy/wx and ρ=max(α,1/α)≤r.
  - L0 = {C0(B), Cxy(B)}. Lout = C0 on B12, B34, B14, B23. Lin = Cxy on the same halves.
  - Skip the first half of the tests if α(B)<2/r, and the second half if α(B)>r/2.

**Q3. Mesh rule inside a box and across boxes of different size**
- **Regularized Cxyz** (cxyz2012 §4):
  - Only 10 of the 14 sign types occur (*2c, *3c, *4e and *4f are excluded), giving 13 arc types (Lemma 1).
  - A candidate box is split if an edge-neighbouring candidate is smaller.
  - The monotone direction is inherited by children.
  - **Alternating Faces (AF) rule** (§4.3): arcs run parallel to (1,1,0), (1,0,1) or (0,1,1) on a z-face, y-face or x-face respectively.
- **Balanced Cxyz** (§5): a box is i-balanced when the i-widths of edge-neighbouring candidates are within a factor of 2.
  - Refinement steps: Balance, then put vertices at the middle of bichromatic edges, then Disambiguate.
  - There are three kinds of ambiguity:
    - **3D:** the top or bottom face interior has four vertices when the box satisfies Cy.
    - **2D:** a vertical face has exactly two vertices on the same edge.
    - **Alternating:** the box properly contains a neighbour's i-face, and that face is alternating.
  - Lemma 2: splitting an ambiguous box into 8 leaves no ambiguous children.
- **Across sizes** (§5.3): a box meshes its **active faces**, those where the neighbour's width is ≥ its own.
  - An active face can carry up to 8 sign positions, including midpoints, giving 13 sign types (Fig. 7; an image we did not transcribe).
- **Matching rule** (§5.4): uses the known-parametrizable face rule (Fig. 8, from their ref [16]), i-blocks and Lemma 3.
  - "introduce the arc (vi,vj) if there exists a path of arcs on the boundary of B from vi to vj", with m ≤ 4.
  - Choices propagate along blocks.
- **Rectangular version** (§6): balance x, y and z independently, and half-split so that a shared face is a face of a sub-box.

**Q4. Why local rules aren't enough in 3D**
- cxyz2012 §4.2 / Fig. 5: "For our Cxyz predicate, neighborly choices alone is insufficient… triangulated surface determined by the indicated arc connections violate the Cx condition… a choice in one box can force the choice of boxes arbitrarily far away. E.g., Figure 5(c)."
- §5.1 / Fig. 6: a hyperboloid example where the graph G becomes a closed surface, which is wrong.
- Correctness sketch (§7): S ≃ S̃ (mod T) with clean intersections, a partial order on loops and pairs, and alternating blocks.

**Q5. Measured comparison against PV** (cxyz2012 §8, Table 2)
- Setup: Java on a Core2 Duo T2500. The Cxyz column gives boxes / time in ms. The PV and Rect-k columns give boxes% / time% relative to Cxyz. "PV" is the authors' own implementation of PV.

  | Ex. | Cxyz | PV | Rect-2 | Rect-4 | Rect-8 | Rect-16 | Rect-32 |
  |---|---|---|---|---|---|---|---|
  | Eg1 | 2584/391 | 198/184 | 42/148 | 50/168 | 66/200 | 81/236 | 103/288 |
  | Eg2 | 26104/4516 | 406/349 | 51/163 | 76/236 | 98/302 | 118/372 | 141/451 |
  | Eg3 | 35792/3437 | 100/112 | 33/82 | 18/47 | 9/28 | 6/17 | 3/12 |
  | Eg4 | 80662/10282 | OME >90 s | 54/174 | 41/129 | 34/105 | 36/115 | 33/103 |
  | Eg5 | 134163/17187 | OME >90 s | 48/205 | 28/86 | 23/71 | 21/65 | 20/61 |
  | Eg6 | 31144/4046 | 319/296 | 44/134 | 52/171 | 62/208 | 70/255 | 77/283 |
  | Eg7 | 1688/328 | 172/128 | 47/109 | 50/119 | 61/129 | 74/138 | 98/176 |
  | Eg8a | 400/94 | 100/100 | 44/133 | 50/149 | 58/166 | 68/166 | 80/183 |
  | Eg8b(2) | 274/125 | 789/200 | 54/87 | 56/87 | 72/100 | 82/112 | 102/112 |
  | Eg8b(4) | 1247/203 | 1774/754 | 28/69 | 34/69 | 39/77 | 44/85 | 53/100 |
  | Eg8b(6) | 15226/1343 | OME >70 s | 5/13 | 5/14 | 6/15 | 6/15 | 7/16 |

- From the §8 text:
  - Cxyz is 7.5× faster than PV on Eg8b(4).
  - The speed gains come "at the expense of losing geometric accuracy".
  - For x³⁰⁰+y³⁰⁰+z³⁰⁰−1: Cxyz 188 ms, PV 219 ms, Rect-2 296 ms, Rect-4 375 ms; Rect-8 and above overflow.
  - C1 is more expensive to evaluate than Cxyz.

---

## 3. Tighter bounds than plain intervals

### Links
| Item | URL | Host | Licence / access |
|---|---|---|---|
| Zhang, Chen, Hormann, Yap, "Bivariate range functions with superior convergence order", arXiv:2604.14400 (Apr 2026; to appear GMP 2026 / CAGD) | https://arxiv.org/abs/2604.14400 · PDF https://arxiv.org/pdf/2604.14400 | arXiv | **CC BY 4.0, as stated on the arXiv page. Attachable.** |
| Hormann, Yap, Zhang, "Range functions of any convergence order and their amortized complexity analysis", CASC 2023 (univariate) | https://cs.nyu.edu/~exact/doc/hermiteLevel-4may23.pdf | NYU Exact group (the USI copy is behind a Cloudflare check) | No licence stated. Link only. |
| Comba & Stolfi, "Affine arithmetic and its applications to computer graphics", SIBGRAPI 1993 | https://www.ic.unicamp.br/~stolfi/EXPORT/papers/by-tag/com-sto-93-aa.ps.gz | J. Stolfi's author page (Unicamp) | No licence stated. Link only. Not read in detail. |
| Stolfi & de Figueiredo, *Self-Validated Numerical Methods and Applications*, IMPA, 1997 (122 pp monograph). **Open restatement standing in for the 2004 de Figueiredo–Stolfi survey**, which we did NOT find openly hosted (Springer; academia.edu only) | https://www.ic.unicamp.br/~stolfi/EXPORT/papers/by-tag/ (file fig-sto-97-iaaa) | J. Stolfi's author page | No licence stated. Link only. |
| de Figueiredo & Stolfi, "Adaptive enumeration of implicit surfaces with affine arithmetic", Computer Graphics Forum 1996 | Same Stolfi by-tag folder (file fig-sto-95-imp) | J. Stolfi's author page | No licence stated. Link only. |
| Makino & Berz, "Taylor models and other validated functional inclusion methods", IJPAM 4(4) 2003, 379–456 | https://www.bmtdynamics.org/TM/Miami/tmovfim.pdf | Authors' group site (bmtdynamics.org) | No licence stated in the PDF. Journal access status not checked. Link only. |
| Martin, Shou, Voiculescu, Bowyer, Wang, "Comparison of interval methods for plotting algebraic curves", CAGD 19 (2002) | https://cs.nyu.edu/~exact/pap/mesh/PlottingCurvesComparisonRalph.pdf | **Third-party copy** (NYU Exact group) | No licence stated. Link only. |
| Keeter, "Massively parallel rendering of complex closed-form implicit surfaces", SIGGRAPH 2020 (ACM TOG 39(4)) | https://www.mattkeeter.com/research/mpr/keeter_mpr20.pdf | Author page | ACM notice: "Permission to make digital or hard copies… for personal or classroom use is granted without fee…"; "© 2020 Copyright held by the owner/author(s). Publication rights licensed to ACM." Not openly licensed. Link only. |

### 3a. Mean value form / centred form
- **Definition:**
  - Martin 2002 (centred-form section) describes translating "the coordinate origin to the centre" of the box, following Moore.
  - Zhang et al. 2026, §2 eq. (6), define the general Taylor form on a square box B with centre m and radius r:
    - T_{m,n}f(B) := T_{m−1}(B) + r^m[−1,1]·S_{m,n}
    - S_{m,n} = Σ_{k=m}^{n} s_k r^{k−m}
    - s_k = (1/k!) Σ_j C(k,j)|f^{(k−j,j)}(m)| for k<n
    - s_n uses |f^{(n−j,j)}(B)|, the derivative range over the box.
  - The mean value form is T_{1,1} (same section).
- **Enclosure proof sketch:** NOT FOUND in the open sources read. Zhang et al. cite Ratschek & Rokne 1984, Ch. 3, a book that is not open.
- **Convergence order:**
  - Zhang et al. §1.1 define order m as dH(f(B), □f(B)) ≤ C·w(B)^m. "Quadratic convergence is instead achieved by centered forms, for example, the celebrated mean-value form (Ratschek and Rokne, 1984, Chapter 3)."
  - Theorem 3 (Zhang et al.): T_{m,n} has order m.
  - Theorems 1 and 2 restate Cornelius–Lohner and Hormann et al. Thm B.
  - Makino–Berz §5: "interval evaluation will commonly have EAO of 1, while centered forms and mean value forms will have order 2."
  - Hormann–Yap–Zhang 2023, Example 1 (univariate): the Taylor remainder form |f^{(n+1)}(I)|/(n+1)!·(w(I)/2)^{n+1} has order n+1.
- **Cost against plain intervals:**
  - Zhang et al. §5.3: higher-order Taylor forms T3 and T4 run in about the same time as the T2 baseline, with efficacy 1.19–1.30. There is **no comparison against the plain interval extension** there.
  - Martin 2002 (abstract, conclusions): the IA centred form, AA, Bernstein coefficients, Taubin and Rivlin give similar results and beat power-basis, Bernstein-basis and Horner IA, and Gopalsamy. "AARD" (affine arithmetic with recursive derivatives) is recommended overall; IACRD is the easiest to implement.
  - Zhang et al. §1 cite Martin et al. 2002: Bernstein performs comparably to the centred Taylor form, which is easier.

### 3b. Affine arithmetic (Comba–Stolfi 1993; IMPA 1997 monograph as restatement of the 2004 survey)
- **Definition** (IMPA 1997 §3.1): x̂ = x0 + Σ xi·εi, with noise symbols εi ∈ [−1,+1]. The fundamental invariant is in §3.1.1.
  - Converting to an interval (§3.4.1): [x̂] = [x0−rad, x0+rad], with rad = Σ|xi|.
  - Converting from an interval: x0 = (hi+lo)/2, and xk = (hi−lo)/2 on a new noise symbol.
- **Enclosure proof sketch:**
  - Affine operations are exact.
  - Non-affine operations (§3.7) take the best affine approximation and add zk·εk with a new εk and |zk| ≥ max|e*|, the approximation error over the joint range. This keeps the fundamental invariant.
  - "zk will depend quadratically on the widths of the ranges."
  - Multiplication (§3.13, eq. 3.18): ẑ = x0y0 + Σ(x0yi+y0xi)εi + rad(x̂)·rad(ŷ)·εk. Its error is at most 4× that of the best affine approximation; exact bounds would take O(m log m).
- **Convergence order:** §3.16.4 gives quadratic convergence, with roundoff setting a floor.
- **Cost against plain intervals:**
  - §3.17.3: O(m(n+m)) for m operations on n inputs.
  - §3.16.5: use IA first and switch to AA only when IA is inconclusive.
  - Measured on implicit surfaces (de Figueiredo & Stolfi 1996):
    - 2D quartic on a 32×32 grid: IA made 847 evaluations and left 246 cells; AA made 451 and left 70.
    - Electrostatic potential: both made 1,449 evaluations; IA left 346 cells and AA left 299.
    - 3D quartic octree: "AA evaluates h half as many times as IA, generates a model half the size… but is 4.3 times slower than IA" (SPARCstation 10). At level 8, IA took 879,081 evaluations, 329,746 leaves and 5.7 s; AA took 429,545, 158,282 and 24.8 s.

### 3c. Taylor models (Makino–Berz)
- **Definition** (Def. 1): a pair (P, I) with f(x) ∈ P(x−x0) + I for all x in D.
- **Enclosure proof sketch:**
  - Each arithmetic operation is given a remainder rule. For a product (Def. 2): I1·2 = B(Pe) + B(P1)·I2 + B(P2)·I1 + I1·I2, where Pe is the truncated part.
  - The Fundamental Theorem of Taylor Model Arithmetic (Theorem 2) proves enclosure by induction over the code list.
- **Convergence order:**
  - Theorem 1: the remainder scales with order n+1.
  - Remark 1 warns that this scaling "applies only in a limited sense to the question of range bounding".
  - §5: Taylor models "suppress dependency much better… frequently much sharper" than centred and mean value forms.
- **Cost:**
  - §3: at most (n+v)!/(n!v!) coefficients, and at most (n+2v)!/(n!(2v)!) multiplications per product.
  - §5 example: one centred-form computation took 45 min, against about 20 s for a 7th-order Taylor model.
  - NOT FOUND: a direct timing against plain IA.

### 3d. Published comparisons on SDFs or implicit modelling
- **de Figueiredo & Stolfi 1996:** IA versus AA on implicit surfaces; numbers in 3b.
- **Martin et al. 2002:** algebraic curves, many methods; qualitative ranking in 3a.
- **Keeter 2020:** uses plain interval arithmetic only.
  - Alg. 1 records min/max choices (e.g. CHOICE_LHS when lhs.upper < rhs.lower). Alg. 2 prunes the tape in reverse.
  - Fig. 6: a 6,056-clause tape shrinks to 356±125 clauses per tile and 28±13 per subtile ("17× reduction… tiles and 216× … subtiles").
  - Rounded intrinsics made no practical difference in their tests.
  - Future work: "exploring reduced affine arithmetic [Fryazinov et al. 2010] to more tightly bound intervals".
  - **NOT FOUND in Keeter:** any AA-versus-IA measurement.
- **NOT FOUND:** an open copy of Fryazinov et al. 2010 (reduced AA on implicit models). Not retrieved.
- **NOT FOUND:** any published comparison of centred forms or Taylor models on min/max SDF trees.

---

## 4. Thinning a mesh without breaking a guarantee

### Links
| Item | URL | Host | Licence / access |
|---|---|---|---|
| Cohen, Varshney, Manocha et al., "Simplification Envelopes", SIGGRAPH 1996 | http://www.cs.cmu.edu/afs/cs/project/anim/ph/paper/multi97/release/varshney/simpenv.pdf (project page http://gamma.cs.unc.edu/ENVELOPES/, whose PDF links are broken) | CMU-hosted SIGGRAPH 97 course-notes copy (third party) | No licence stated. Link only. curl got HTTP 500; the page was read through the web fetch tool. |
| Wang, Schneider, Hu, Attene, Panozzo, "Exact and Efficient Polyhedral Envelope Containment Check", ACM TOG 39(4) 2020 | https://cims.nyu.edu/gcl/papers/2020-Fast-Envelope.pdf | NYU Geometric Computing Lab (authors' group) | ACM notice: "Permission to make digital or hard copies… for personal or classroom use…; …requires prior specific permission". Link only. |
| Schaefer, Ju, Warren, "Manifold Dual Contouring", IEEE TVCG 2007 | https://people.engr.tamu.edu/schaefer/research/dualsimp_tvcg.pdf | Author page (TAMU) | No licence stated in the PDF. Link only. |

### Answers

**Q1. Simplification envelopes, and any later open method that is both tolerance-bounded and self-intersection-free**
- **Simplification Envelopes:**
  - **Guarantee** (§3): an ε-approximation, meaning a two-sided Hausdorff bound.
  - **Input must be well-behaved:** manifold-like, with no interpenetration and no T-junctions, and vertex normals within 90° of the adjacent faces.
  - **Envelopes:** offset vertices c(v±) = c(v) ± ε·n(v), with a "fundamental prism" per triangle.
  - **Keeping the envelopes from self-intersecting** (§4): ε is reduced per vertex.
    - §4.1 does this analytically, with a 2ε prism test.
    - §4.2 does it numerically, with an adaptive step.
  - **Validity test** (§5.1): "Valid candidate triangles must lie between the two envelopes… must not intersect any triangle of the current approximation surface."
  - Output vertices are a subset of the input vertices, and genus is preserved.
  - §6.2: the global bound isn't guaranteed for meshes with borders unless border tubes are added.
  - **This paper itself claims both the tolerance bound and no self-intersection,** under the input assumptions above.
- **Wang et al. 2020:**
  - Per-triangle prisms with δ = ε/√3, plus extra cutting planes at acute vertices, guarantee distance ≤ ε. Tests use exact predicates.
  - Their modified QSlim rejects any operation that leaves the envelope, collapses only to endpoints, and stops when no valid operation remains.
  - The bound is **one-sided** (the output stays within ε of the input). Preventing self-intersection is **not claimed** by the envelope check itself.
- **NOT FOUND:** a later open method that claims both a tolerance bound and self-intersection freedom.

**Q2. Exact Manifold Dual Contouring merge test**
- **Proposition 1** (MDC §V.A): "The adaptive contouring algorithm in Section IV generates a closed 2-manifold if, for every vertex v on the contour, 1) χ(Sv)=1; and 2) The number of intersections of Sv with the four edges of each face of Cv is either 0 or 2."
  - Sv is the set of all finest-level polygons incident on vertices clustered into v.
  - χ = V − E + F.
  - The conditions are sufficient, not necessary.
  - Condition 1 implies genus zero, so genus is preserved.
- The merged vertex must **also** have QEF error below the threshold.
- **Recursive computation** (§V.B): each vertex stores 13 numbers, χ and ei for the 12 cell edges.
  - Base case at a leaf: χ = 1, and ei = 1 for each of its edges that the contour crosses.
  - ei(Sv) is the sum over children of the intersections on the edges of Cv.
  - Eq. (2): χ(Sv) = Σk χ(Svk) − (Σk e(Svk))/4, where e counts intersections on the internal edges of Cv. Worked example in the paper: 10 − 36/4 = 1.
- **What MDC guarantees:** manifoldness and genus only.
  - NOT FOUND: any distance bound.
  - NOT FOUND: any self-intersection guarantee.
  - NOT FOUND: the appendix proofs. They aren't in this PDF.

---

## 5. Sharp creases with a guarantee

### Links
| Item | URL | Host | Licence / access |
|---|---|---|---|
| Burr, Choi, Galehouse, Yap, "Complete subdivision algorithms, II: Isotopic meshing of singular algebraic curves" (ISSAC 2008; JSC 2012) | https://arxiv.org/abs/1102.5463 (journal preprint of 29 Jan 2009 also at cs.nyu.edu/exact) | arXiv | arXiv non-exclusive distribution licence (arxiv.org/licenses/nonexclusive-distrib/1.0/). Not open-licensed; link only. |
| Dey & Levine, "Delaunay Meshing of Piecewise Smooth Complexes without Expensive Predicates", *Algorithms* 2(4):1327–1349, 2009, doi:10.3390/a2041327 | Author copy https://www.cs.purdue.edu/homes/tamaldey/paper/pscprac/pscprac.pdf · journal https://www.mdpi.com/1999-4893/2/4/1327 · earlier IMR 2007 version https://www.cs.purdue.edu/homes/tamaldey/paper/delpsc/imr07.pdf | Author page (Purdue); MDPI | MDPI is an open-access journal, but MDPI refused our fetches (HTTP 403), so the **licence is not verified**. Treat it as link only until checked. |
| Cheng, Gao, Li, "Ambient isotopic meshing of implicit algebraic surface with singularities", arXiv:0903.3524 (2009) | https://arxiv.org/abs/0903.3524 | arXiv | arXiv non-exclusive distribution licence. Link only. Abstract only read. |
| Lien, Sharma, Vegter, Yap, "Isotopic arrangement of simple curves" (2D), arXiv:2009.00811 | https://arxiv.org/abs/2009.00811 | arXiv | arXiv non-exclusive distribution licence. Link only. Abstract only read. |
| Bagley, Sastry, Whitaker, "A marching-tetrahedra algorithm for feature-preserving meshing of piecewise-smooth implicit surfaces", Procedia Engineering 163 (IMR 25, 2016) 162–174, doi:10.1016/j.proeng.2016.11.042 | Publisher https://www.sciencedirect.com/science/article/pii/S1877705816333471 · the copy we read is the IMR preprint, archived at https://web.archive.org/web/20161222091900/http://imr.sandia.gov/papers/imr25/1023_imr25_Bagley.pdf | Elsevier (OA); Internet Archive copy of Sandia's IMR site | Crossref metadata gives the version of record as **CC BY-NC-ND 4.0**. The paper says "c 2016 The Authors. Published by Elsevier Ltd." Attachable (unmodified, non-commercial). |
| "Certified simultaneous isotopic approximation of pairs of curves via subdivision", ISSAC 2023 (2D; authors not verified here — the related arXiv 2407.16911 is by Burr & Byrd) | https://dl.acm.org/doi/10.1145/3597066.3597074 (arXiv 2407.16911 has been **withdrawn**) | ACM | Not open as far as we found. Not read. |

### Answers

**Q1. Burr–Choi–Galehouse–Yap: is there a surface version?**
- **No.** BCGY covers curves only (isolated singularities of algebraic curves).
- Conclusion (b) of the journal preprint: "In 3-D, a square-free integer polynomial f(X,Y,Z) could have a 1-dimensional singularities. We pose the problem of designing a purely numerical subdivision algorithm to handle 1-dimensional singularities."
- They also quote Boissonnat et al. 2006, p. 187: "meshing in the vicinity of singularities is a difficult open problem".
- **NOT FOUND:** any surface version.

**Q2. Certified CSG or piecewise-smooth meshing (DelPSC)**
- **Input** (Dey–Levine):
  - A piecewise smooth complex whose elements are compact subsets of C² k-manifolds (k = 0, 1, 2).
  - It must form a proper complex and meet a generic-intersection assumption.
  - "an explicit representation of these features must be available so that we can sample them… for implicitly represented PSCs this may be more challenging".
  - The primitives needed are curve–sphere intersections and Voronoi-edge–surface intersections.
- **Guarantees:**
  - G1: each 2-face's mesh is a 2-manifold with boundary, homeomorphic to bd σ.
  - G2: "There exists a λc > 0 so that if λ ⩽ λc, the output mesh… is homeomorphic to |D|", respecting the stratification.
  - Termination is Theorem 1.
  - The proof uses Edelsbrunner–Shah's extended topological ball property.
- **Limits:**
  - The guarantee is **homeomorphism, not isotopy**.
  - λc is not computable in advance: "The output may not be homeomorphic to the input since a small feature such as a small handle may not be detected."
  - No interval or certified tests are used.
- **Bagley et al. 2016** (a feature-preserving marching-tetrahedra method for multiple implicit surfaces) is explicitly **not certified**.
  - They "cannot explicitly guarantee the quality of the output surface meshes" (§4).
  - They lose features near a cone apex, and say "incorporation of interval or affine arithmetic techniques is necessary so that we do not lose any potential edge-cut" (results section).

**Q3. Post-2015 certified isosurfacing of min/max/blend SDFs**
- **Cheng–Gao–Li 2009 (pre-2015)** abstract: "a certified, or ambient isotopic, meshing for an implicit algebraic surface with singularities", using "a symbolic-numeric method… inside a box containing singularities and… a modified Plantinga-Vegter marching cube method… inside a box without singularities."
  - This is **algebraic and symbolic**, so it doesn't apply to general min/max SDF trees.
- **The only certified numerical subdivision follow-ups found (Lien et al. 2014, arXiv 2020; ISSAC 2023) are 2D**, covering curve arrangements and pairs of curves:
  - Lien et al.: transversal intersections, no three curves meeting, each curve non-singular. "first purely numerical… subdivision algorithm for the isotopic approximation of a simple arrangement of curves".
  - The ISSAC 2023 paper: pairs of curves (title only; not read).
- **Plain statement:** in the open literature searched, **we found no published method that certifies the topology (isotopy or homeomorphism) of an implicit surface with sharp creases, such as CSG min/max or blend SDFs, using numerical (interval-type) tests.**
  - The nearest results are:
    - PV's escape hatch: isotopy outside small boxes left at maximum depth (§1 Q6);
    - DelPSC: homeomorphism for unknown λ ≤ λc, needing explicit feature curves;
    - Cheng–Gao–Li: symbolic, algebraic only;
    - the 2D arrangement algorithms.
  - BCGY explicitly calls the 3D one-dimensional-singularity case an open problem.
- **Not read**, so these don't affect the conclusion either way:
  - Varadhan et al., "Topology preserving surface extraction using adaptive subdivision" (SGP 2004). The UMD copy at gamma-web.iacs.umd.edu came back empty.
  - Mourrain & Técourt, INRIA RR-5508 (algebraic).
  - Boissonnat, Cohen-Steiner, Mourrain, Rote, Vegter, "Meshing of surfaces", book chapter. Author copy at https://page.mi.fu-berlin.de/rote/Papers/pdf/Meshing+of+surfaces.pdf.

---

## Attachable openly licensed PDFs
1. Zhang, Chen, Hormann, Yap, arXiv:2604.14400. https://arxiv.org/pdf/2604.14400 (CC BY 4.0).
2. Bagley, Sastry, Whitaker, Procedia Eng. 163 (2016). Publisher OA version, CC BY-NC-ND 4.0 per Crossref: https://www.sciencedirect.com/science/article/pii/S1877705816333471. Only the archived IMR preprint was downloaded here.
3. *Possibly* Dey & Levine, *Algorithms* 2009 (MDPI). Its licence wasn't verified because MDPI blocked our fetch.

Everything else is link only: all-rights-reserved, the Taverne licence, the ACM personal-use notice, the arXiv non-exclusive licence, or no licence stated.
