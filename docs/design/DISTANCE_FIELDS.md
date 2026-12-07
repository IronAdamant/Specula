# Distance fields: what the engine relies on, with proofs

The sculpt modeller builds shapes from distance fields
([PROCEDURAL_MODELLING.md](PROCEDURAL_MODELLING.md), tier 3), and the shape library's forms are
to become nodes of its tree (the library's own page, `FORMAE.md`, comes with its branch). This
page states each fact that work
leans on and proves it here, from first principles, in the engine's own words.

**Why it is written here.** The facts are standard, but several of the papers that hold them
are behind paywalls, the best-known free write-ups carry no licence for their text, and one
figure (the cubic blend's) is stated as a result in no peer-reviewed paper that seven passes
of search could find ([the citations](../research/library/I6-distance-fields-citations.md)). A
proof needs no one's permission. Everything below is original to this repository and carries
its licence (MIT or Apache 2.0); the sources are named at the end for credit and for further
reading, and nothing is copied from them.

**How it is held.** A proof on a page can be wrong. Every numbered statement of sections 2 to
5 is also checked in numbers by `crates/specula-model/tests/distance_field_facts.rs`, which uses
none of the modeller's code: it holds each bound against a nearest point found by search, and
each "reached exactly when" against the case that reaches it. Section 7's are held by the tests
of the code it is about, against a reference written apart from it and against nearest points
found by search.

## 1. Words

- A **solid** is a closed set `S` in the plane or in space, not empty and not everything, that
  is the closure of its own inside (no stray sheets, threads or points). Its **surface** `∂S`
  is its boundary.
- `d(x, A)` is the distance from a point `x` to a closed set `A`: the least `|x − a|` over
  `a` in `A`.
- The **signed distance** of `S` is `s(x) = d(x, ∂S)` outside `S` and `−d(x, ∂S)` inside:
  how far to the surface, counted negative within. Outside, `d(x, ∂S) = d(x, S)`.
- A function `f` is **1-Lipschitz** when `|f(x) − f(y)| ≤ |x − y|` for all `x`, `y`: it never
  changes faster than one unit for one unit moved.
- A field `f` is a **bound** for `S` when it has the sign of `s` (negative or zero on `S`,
  positive off it, zero on `∂S`) and `|f(x)| ≤ |s(x)|` everywhere: it may fall short of the
  distance and never exceeds it. It is **exact** where `f = s`.

The modeller's rule, which every node of a sculpt tree is held to: **outside a shape its
field is exact where the node can make it so, and everywhere it is a bound.** A field that
exceeds the distance makes the mesher skip space that holds surface. A field that falls
short costs time and is safe.

## 2. A distance never changes faster than one for one

**2.1.** For a closed set `A`, `x ↦ d(x, A)` is 1-Lipschitz.

*Proof.* Let `a` be a point of `A` nearest `y`. Then
`d(x, A) ≤ |x − a| ≤ |x − y| + |y − a| = |x − y| + d(y, A)`. Swap `x` and `y`. ∎

**2.2.** The signed distance `s` of a solid `S` is 1-Lipschitz.

*Proof.* If `x` and `y` are both outside or both inside, this is 2.1 for `A = ∂S`. Let `x`
be outside and `y` inside. On the segment from `y` to `x`, take the last point `p` that lies
in `S` (there is one, since `S` is closed); points just past it are outside, so `p` is on
`∂S`. Then `s(x) − s(y) = d(x, ∂S) + d(y, ∂S) ≤ |x − p| + |p − y| = |x − y|`, the last
because `p` is on the segment. ∎

**2.3. A 1-Lipschitz field never exceeds the distance to its own zero set.** If `f` is
1-Lipschitz and `Z`, the set where `f = 0`, is not empty, then `|f(x)| ≤ d(x, Z)`.

*Proof.* For any `z` in `Z`, `|f(x)| = |f(x) − f(z)| ≤ |x − z|`. Take the nearest `z`. ∎

So a 1-Lipschitz field with the sign of `s`, zero on `∂S`, is a bound for `S`. This is the
one property the mesher needs: where `|f(x)| > r`, no surface lies within `r` of `x`.

**2.4. Moving and turning keep everything; scaling evenly keeps everything.** If `f` is the
signed distance (or a bound) of `S` and `M` is a move or a turn, `f(M⁻¹x)` is that of
`M(S)`. For an even scale by `σ > 0`, `σ·f(x/σ)` is.

**2.5. Scaling unevenly keeps a bound, at a price.** Let `f` be a 1-Lipschitz bound for `S`,
let `S′` be `S` scaled by `σᵢ > 0` along each axis, and `g(x) = f(x₁/σ₁, x₂/σ₂, x₃/σ₃)`.
Write `σ_min` and `σ_max` for the least and the greatest of the `σᵢ`. Then `σ_min · g` is a
1-Lipschitz bound for `S′`. If `f` is exact outside `S`, then outside `S′` it reads short by
no more than the ratio of the scales: `(σ_min / σ_max) · d(x, S′) ≤ σ_min · g(x) ≤ d(x, S′)`.

*Proof.* `|g(x) − g(y)| ≤ |(x − y) / σ|` taken coordinate by coordinate, which is at most
`|x − y| / σ_min`; so `σ_min · g` is 1-Lipschitz, it has the sign of `f` at the unscaled
point and is zero on the scaled surface, and 2.3 makes it a bound. For the lower limit, let
`y` be `x` unscaled and `a` the point of `S` nearest `y`, so that `|y − a| = f(y) = g(x)`.
The scaled point `a′` is in `S′`, and `|x − a′| ≤ σ_max |y − a| = σ_max · g(x)`. So
`d(x, S′) ≤ σ_max · g(x)`. ∎

**2.6. The ellipsoid's field is no bound inside, and no factor holds it.** Let `E` be the
ellipsoid of half axes `e₁, e₂, e₃`, with least `e_min`, greatest `e_max` and ratio
`ρ = e_max / e_min`. The modeller's field for it is `f(x) = k₀ (k₀ − 1) / k₁`, with
`k₀ = |x / e|` and `k₁ = |x / e²|` taken coordinate by coordinate. Write `s` for the signed
distance of `E`. Then:

1. *Outside, `f` never exceeds the distance:* `0 < f(x) ≤ s(x)`.
2. *Inside, it may read up to `ρ` times too deep, and never less than `1 / ρ` of the depth:*
   `(1 − k₀) e_min ≤ −f(x) ≤ (1 − k₀) e_max` and `(1 − k₀) e_min ≤ −s(x) ≤ (1 − k₀) e_max`.
3. *At the surface its slope is one; near the middle it has no bound*: as `x` goes to the
   middle along a direction `u`, `f` goes to `−|u / e| / |u / e²|`, which is `−e_max` along
   the longest axis and `−e_min` along the shortest. So within any distance of the middle
   `f` changes by `e_max − e_min`, and no factor bounds how fast it changes.

*Proof.* (1) Let `x` be outside (`k₀ > 1`) and `y = x / k₀`, a point of the surface. The
gradient of `k₀²` at `y` is `2 y / e²`, so the plane touching `E` at `y` has the normal
`n = x / e²` (a multiple of it), and `x` lies `(x − y) · n / |n| = (1 − 1/k₀) (x · x/e²) / k₁
= (1 − 1/k₀) k₀² / k₁ = f(x)` beyond it. `E` is convex, so it lies wholly behind that plane,
and every point of `E` is at least `f(x)` from `x`. (2) `k₀` changes by at most `1 / e_min`
for each unit moved (each coordinate is divided by at least `e_min`), so the ball of radius
`(1 − k₀) e_min` about `x` stays where `k₀ < 1`, inside `E`; and `x / k₀` is on the surface,
`(1 − k₀) |x / k₀| ≤ (1 − k₀) e_max` away. That is the depth's pair. For the field's:
`−f = (1 − k₀) · k₀ / k₁`, and `k₀ / k₁ = |x / e| / |x / e²|` lies between `e_min` and
`e_max`, since each coordinate of `x / e` is that of `x / e²` times its `eᵢ`. (3) Both `k₀`
and `k₁` are of degree one in `x`, so `k₀ / k₁` depends only on the direction; at the middle
`k₀` goes to nothing. ∎

So `|f(x)| ≤ ρ · |s(x)|` everywhere, and near the middle of a flat one it comes close (the
most measured by sampling on 2026-11-24, so less than or equal to the true greatest: 0.90 of
`ρ` at `ρ` = 2, 0.83 at 3, 0.82 at 5, 0.76 at 10, 0.60 at 25 and 0.57 at 100), and the
slope is unbounded inside for every `ρ > 1` (measured: 5.5 at `ρ` = 1.5, 520 at 100); outside,
far from a flat one, it reaches hundreds (950 at `ρ` = 100). **The modeller once took a
factor of 2 for it**; 2.7 says what that cost.

**2.7. What skipping and pruning need, and what a factor gives.** The mesher fills a block of
samples by the sign at its middle `c` when no surface lies within the block's reach `R`; it
prunes a child out of a union over a ball when the child's least value in the ball is above
the others' greatest. Both rest on a **bound of the field over a ball**. A field `f` with
factor `L` (that is, `|f(x) − f(y)| ≤ L |x − y|`) and slack `σ` gives one at once: over the
ball of radius `R` about `c` it lies within `f(c) ± (L R + σ)`; and joins, meetings, cuts,
smooth joins, swellings, shells and noise keep a factor (3.1, 5.3, 5.6; a constant moves
nothing; noise of amount `a` adds `2a` to `σ`). **A field with no factor gives none**: by 2.6
an ellipsoid's middle may read `e_max` deep at a point `e_min` from its surface, so a block
there passes the mesher's test `|f(c)| > L R + σ + h` (with `L` = 2 and `h` a cell) with
surface in it (an ellipsoid of half axes 0.5,
0.02 and 0.5, meshed at 60 with a block's middle on its middle plane, came out 9,010
triangles where it is 8,290: four blocks filled solid, a bulge each side). Nor is a ratio
`|f| ≤ ρ |s|` enough for a tree: a swelling, a shell, a smooth join or noise moves the surface
to another level of the field, and the ratio says nothing of other levels (for every level,
it is the factor itself).

So the modeller takes the bound over a ball **from the node, not from one factor**, wherever
a node's factor is none (`field_range`, worked out through the tree: [PROCEDURAL_MODELLING.md](PROCEDURAL_MODELLING.md),
tier 3). For the ellipsoid it uses 2.6 itself. Its least over the ball of radius `r` about
`x`: as `field_range` has it from where its field is at most a level. Its greatest: let
`t = |x| (1 − 1/k₀)` outside (the distance to `x / k₀`, a point of the surface, so at least
`s(x)`) and `t = −(1 − k₀) e_min` inside (at least `s(x)`, by 2.6 (2)); then `s ≤ t + r`
over the ball (2.2). Where `t + r ≥ 0` the field is at most `t + r` (outside by 2.6 (1); and
inside it is below nothing). Where `t + r < 0` the whole ball is inside, at least
`−(t + r)` deep, and the field is at most `(t + r) / ρ` (by 2.6 (2): `−f ≥ (1 − k₀) e_min ≥
−s / ρ`).

**What is not proved here.** Two other parts have no factor either, and the modeller asks
their range too, but their ranges rest on reasoning in the code, not on a statement of this
page. A column whose breadth and depth change in different proportions changes, far to one
side, faster than its factor (`column_lip`) by an allowance for each of its own radii out
(`column_wander`); `field_range` bounds it by that allowance, and that bound is **held by a
test** (`a_fields_range_over_a_ball_holds_every_value_in_it`, and the mesher's
`every_primitives_factor_bounds_it_or_its_range_is_asked`), **not proved**. A repetition's
field jumps at its cells' edges, and `field_range` goes to every copy a ball can reach (at most
eight; past that it says nothing). And **pruning still takes such a column's span from
`column_wander`'s allowance, not from a range** (`sdf::pruned`): the review of 2026-11-24
found no tree where that is wrong, but it is not proved. What would close both: a proof that a
column's field is within `L` times its signed distance with `L = sqrt(1 + (κ g)²)` (`g` the
steepest growth of either radius along it, `κ = 2^(1/2 − 1/s)` for squareness `s`, how far a
point of a superellipse moves when its radii do), including its rounded ends, and a range
built on it for both the mesher and pruning.

**What the code adds to these ranges, and why it changes nothing above.** A column's range
reads its box of level 0 and its ratio from one walk of its curve, made before any range is
asked (`outline_columns`: the box's search and the mesher each make one), where it once walked
the curve at every ask: the walk is the same function either way, so the outline changes what
a range costs, never what it says. And a prune that goes down into a loose child it kept takes
that child's own children's ranges from the walk that gave the child's (`sdf::pruned`, its
noted ranges) instead of walking them again: that walk took them over a ball about the same
middle (by the same steps as `local`), only larger (each frame widens the radius by a
ten-thousandth), and a range over a ball holds over every smaller ball about its middle. So
each is a range of this page asked of a larger ball: never tighter, never unsound. That the
code does these two things as said is held by test (`the_mesher_walks_each_column_once`,
`a_prune_takes_each_loose_childs_range_once`, and the meshes and ranges compared bit for bit
with the two lanes before them), not by proof.

## 3. Joining, meeting and cutting

Write `a ∧ b` for the lesser and `a ∨ b` for the greater of two numbers.

**3.1.** `|a ∧ b − a′ ∧ b′| ≤ |a − a′| ∨ |b − b′|`, and the same for `∨`. So the lesser and
the greater of two 1-Lipschitz fields are 1-Lipschitz, and so is `−f`.

*Proof.* Let `δ = |a − a′| ∨ |b − b′|`. Then `a ∧ b ≤ a ≤ a′ + δ` and `a ∧ b ≤ b ≤ b′ + δ`,
so `a ∧ b ≤ a′ ∧ b′ + δ`. Swap the pairs. For `∨`, negate. ∎

Let `s_A` and `s_B` be the signed distances of solids `A` and `B`.

**3.2. A union.** `u = s_A ∧ s_B` is a bound for `A ∪ B` (which is taken not to be the whole
of space), and it is **exact outside**.

*Proof.* Outside both, `u(x) = d(x, A) ∧ d(x, B) = d(x, A ∪ B)`, since the nearest point of
a union is the nearer of the two nearest points. On `A ∪ B`, `u ≤ 0`. At a point `p` of
`∂(A ∪ B)`: `p` is in `A` or in `B`, so one of the two is `≤ 0`; `p` is inside neither, so
both are `≥ 0`; hence `u(p) = 0`. `u` is 1-Lipschitz by 3.1 and has the right sign and
zeros, so 2.3 makes it a bound. ∎

**Inside it can fall short.** On a line, let `A = [−2, 1]` and `B = [−1, 2]`. At `0` both
fields are `−1`, and the union `[−2, 2]` is `2` deep there.

**3.3. A meeting.** Let `A ∩ B` be a solid (the two overlap in more than a touch). Then
`m = s_A ∨ s_B` is a bound for it, and it is **exact inside**.

*Proof.* Inside both, `m(x) = −(d(x, ∂A) ∧ d(x, ∂B))`. Let `r` be that lesser distance,
reached at a point `p` of `∂A`, say. The open ball of radius `r` about `x` meets neither
surface, and it holds `x`, which is in both solids; so it lies wholly inside both, and so
inside their meeting: **no point of the meeting's surface is nearer than `r`.** And one is
exactly `r` away: `p`, on the ball's rim, lies in `B` (closed), and in `A` without being
inside `A`, so it is on `∂(A ∩ B)`. So `r` is the distance to the meeting's surface. The
sign and the zeros are checked as in 3.2, and 2.3 gives the bound. ∎

**Outside it can fall short by any ratio.** Two half-planes meeting in a wedge of half angle
`α`: a point on the wedge's axis, beyond its edge and at distance 1 from it, is only
`sin α` from each plane. So the field reads `sin α` where the distance is 1, and as the
wedge narrows the ratio goes to nothing.

**3.4. A cut.** `A` less the inside of `B` is the meeting of `A` with the outside of `B`,
whose signed distance is `−s_B`. Where anything of `A` is left that is a solid,
`s_A ∨ (−s_B)` is a bound for it, exact inside it.

**What this asks of the mesher.** A union, a meeting or a cut of exact fields is exact on one
side and only a bound on the other. Anything that then measures from the field on its weak
side (a swelling outward of a meeting, a shell of a union's inside) is measuring from a
bound and comes out thin. The mesher is told a slack where that matters.

## 4. Raising and turning a plane figure

Let `R` be a plane solid with exact signed distance `s₂`.

**4.1. Raised: a slab.** The solid `R × [−h, h]` (the figure given a thickness of `2h > 0`)
has the exact signed distance

`f(p, z) = (w₁ ∨ w₂) ∧ 0 + |(w₁ ∨ 0, w₂ ∨ 0)|`, with `w₁ = s₂(p)` and `w₂ = |z| − h`.

*Proof.* Outside, the squared distance from `(p, z)` to a point `(q, ζ)` of the slab is
`|p − q|² + (z − ζ)²`, and `q` and `ζ` are chosen apart: the least is
`d(p, R)² + d(z, [−h, h])²`, which is the second term (the first is zero outside). Inside,
the slab's surface is the wall `∂R × [−h, h]` and the two caps `R × {±h}`. The nearest
point of the wall is straight across at the same height, `d(p, ∂R) = −w₁` away; the nearest
cap is straight up or down, `h − |z| = −w₂` away. The depth is the lesser of the two, and
the first term is minus that (the second is zero inside). ∎

**4.2. Turned: a solid of revolution.** Let `R` lie in the half-plane `r ≥ 0` of points
`(r, y)`, and turn it about the `y` axis: the solid of points `(x, y, z)` with
`(√(x² + z²), y)` in `R`. Let `R*` be `R` together with its mirror image in the axis, and
`s*` the exact signed distance of `R*` in the whole plane. Then the solid's exact signed
distance is `f(x, y, z) = s*(√(x² + z²), y)`.

*Proof.* Let `P` have radius `r` and angle `θ`, and `Q` radius `r′` and angle `θ′`. Then
`|P − Q|² = r² + r′² − 2 r r′ cos(θ − θ′) + (y − y′)² ≥ (r − r′)² + (y − y′)²`, with
equality when `θ′ = θ`. So for any set that is the same at every angle, the distance from
`P` to it is the distance measured in the half-plane through `P` and the axis. Apply it to
the solid (for a point outside it) and to the solid's outside (for a point inside it, whose
depth is its distance to the outside): the distance in space is the distance, in the
half-plane, to `R` or to the part of the half-plane not in `R`. A point of `R*`, or of its
outside, that lies across the axis is no nearer to `(r, y)` than its mirror image on this
side, since `|r + r′| ≥ |r − r′|` for `r, r′ ≥ 0`. So the distances to `R*` and to its
outside in the whole plane are the same numbers. ∎

**Why the mirror.** If `R` touches the axis, the stretch of axis it touches is not a surface
of the solid. A signed distance of `R` alone would count it as one, and read too shallow
inside near the axis: a bound, not exact. Outside it makes no difference.

**4.3. Swelling.** Let `S_ρ` be `S` swollen by `ρ ≥ 0`: the points within `ρ` of `S`. For a
point `x` further than `ρ` from `S`, `d(x, S_ρ) = d(x, S) − ρ`. So if `f` is exact outside
`S`, then `f − ρ` is exact outside `S_ρ`.

*Proof.* Walk from `x` toward its nearest point `a` of `S` and stop `ρ` short: that point is
in `S_ρ`, so `d(x, S_ρ) ≤ d(x, S) − ρ`. And any point `q` of `S_ρ` is within `ρ` of some
`a′` in `S`, so `|x − q| ≥ |x − a′| − ρ ≥ d(x, S) − ρ`. ∎

Inside, and for a shrinking (`ρ < 0`), `f − ρ` is 1-Lipschitz and so a bound of the solid it
makes, not its distance in general.

**4.4. A figure sampled.** Let two solids have surfaces within `ε` of each other (every point
of each surface is within `ε` of the other surface), and differ only at points within `ε` of
both surfaces, as a curved figure and an outline sampled along it do. Then their signed
distances differ by at most `ε` wherever they have the same sign, and by at most `2ε`
everywhere.

*Proof.* Let `a` be the point of the first surface nearest `x`, and `a′` a point of the
second within `ε` of `a`. Then the second surface is at most `|x − a| + ε` from `x`; and
the same the other way round. So the two distances to the surfaces differ by at most `ε`.
Where the signs differ, `x` is in one solid and not the other, so within `ε` of both
surfaces, and the two signed distances, each at most `ε` in size, differ by at most
`2ε`. ∎

## 5. Smooth joins

A smooth join of two fields replaces the lesser, `m = a ∧ b`, by something that dips below
it where the two are close. Let `k > 0` be the join's width, `δ = |a − b|`, and
`h = ((k − δ) ∨ 0) / k`, which runs from 1 where the fields are equal to 0 where they are
`k` apart.

| | The join | Its smoothness |
|---|---|---|
| Quadratic | `q(a, b) = m − k h² / 4` | once differentiable |
| Cubic | `c(a, b) = m − k h³ / 6` | twice differentiable |
| Exponential | `e(a, b) = −k ln(exp(−a/k) + exp(−b/k)) = m − k ln(1 + exp(−δ/k))` | every order |

**5.1. How far below the lesser.**

- `0 ≤ m − q ≤ k/4`
- `0 ≤ m − c ≤ k/6`
- `0 < m − e ≤ k ln 2`

Each upper limit is reached exactly where `a = b`. The two polynomial joins equal `m`
wherever `δ ≥ k`; the exponential one is below `m` everywhere.

*Proof.* `h` lies in `[0, 1]`, is 1 only at `δ = 0`, and is 0 from `δ = k` on; `h²/4` and
`h³/6` take their greatest values, `1/4` and `1/6`, at `h = 1`. For the exponential join,
`ln(1 + exp(−t))` falls from `ln 2` at `t = 0` toward 0 and never reaches it. ∎

**5.2. Each join's slopes are two shares that add to one.** Each of `q`, `c`, `e` has
continuous partial derivatives `∂/∂a` and `∂/∂b`, both `≥ 0`, with `∂/∂a + ∂/∂b = 1`.

*Proof.* Take the polynomial joins in the general form `F = m − k φ(h)`, with
`φ(h) = hⁿ / (2n)` for a whole number `n ≥ 2` (the quadratic join is `n = 2`, the cubic
`n = 3`). Where `a < b` and `δ < k`: `m = a` and `h = 1 − (b − a)/k`, so
`∂F/∂a = 1 − φ′(h)` and `∂F/∂b = φ′(h)`. They add to one, and both are `≥ 0` because
`φ′(h) = hⁿ⁻¹/2` lies between 0 and `1/2`. Where `a > b`, the same holds with `a` and `b`
changing places. Where `δ > k`, `F = m` and the partials are `(1, 0)` or `(0, 1)`. That
leaves two lines, and one fact serves both: **a continuous function that has partial
derivatives on either side of a line, tending to the same limits from both sides, has those
limits as its partial derivatives on the line** (by the mean value theorem, applied along a
short step that crosses it).

- *On the line `a = b`.* From either side `h → 1` and `φ′(1) = 1/2`, so both partials tend
  to `1/2` from both sides. **This is where the 4 and the 6 come from**:
  `φ(h) = hⁿ / (2n)` has `φ′(1) = 1/2` for every `n`, which is what makes the two sides
  agree, and the join of degree `n` then dips by `k φ(1) = k / (2n)`.
- *Where `δ = k`.* `h = 0` and `φ′(0) = 0` (this is where `n ≥ 2` is needed: for `n = 1`
  it would be `1/2`, and the partials would step). The partials tend to `(1, 0)` or
  `(0, 1)` from both sides, which are the lesser's own.
- *Second derivatives.* Write `t = b − a`; then `F = (a + b)/2 − ψ(t)` with
  `ψ(t) = |t|/2 + k φ(h)` and `h = (1 − |t|/k) ∨ 0`. `ψ′` is continuous everywhere (it is
  `∂F/∂b − 1/2`, which the two points above made continuous), so the same fact about a line
  can be used once more, on `ψ′`. For `0 < |t| < k`, `ψ″(t) = φ″(1 − |t|/k) / k`, an even
  function, so it tends to one limit at `t = 0` and `ψ` is twice differentiable there. At
  `|t| = k` it tends to `φ″(0)/k`, and beyond it
  `ψ″ = 0`: for the quadratic join `φ″(0) = 1/2`, a step, so it is once differentiable and
  no more; for `n ≥ 3`, `φ″(0) = 0`, so the join is twice differentiable. It is no
  smoother than that: `ψ‴` is an odd function tending to `∓ φ‴(1)/k²` at `t = 0`, and
  `φ‴(1) = (n − 1)(n − 2)/2` is not zero for `n ≥ 3`. So the quadratic join is once
  differentiable, and every join of degree three or more exactly twice.

For the exponential join, `∂e/∂a = exp(−a/k) / (exp(−a/k) + exp(−b/k))` and the like for
`b`: two positive shares of one. ∎

**5.3. A smooth join of 1-Lipschitz fields is 1-Lipschitz.** If `F` is any function of two
numbers with continuous partials that are `≥ 0` and add to one, then
`|F(a, b) − F(a′, b′)| ≤ |a − a′| ∨ |b − b′|`; so for 1-Lipschitz fields `f` and `g`,
`x ↦ F(f(x), g(x))` is 1-Lipschitz.

*Proof.* Along the straight path from `(a′, b′)` to `(a, b)`, the change of `F` is the
integral of `F_a · (a − a′) + F_b · (b − b′)`. With `F_a, F_b ≥ 0` and `F_a + F_b = 1`, the
integrand lies between `−(|a − a′| ∨ |b − b′|)` and `+(|a − a′| ∨ |b − b′|)` at every
point. Then use that `f` and `g` each change by at most `|x − y|`. ∎

**5.4. What a smooth join of two solids is.** Let `f` and `g` be bounds for solids `A` and
`B` that are 1-Lipschitz, let `F` be one of the three joins, `D` its greatest dip (`k/4`,
`k/6` or `k ln 2`), and `u = F(f, g)`. Then:

1. `u` is 1-Lipschitz, so by 2.3 **it never exceeds the distance to the joined surface** (the
   set where `u = 0`).
2. `f ∧ g − D ≤ u ≤ f ∧ g`. So the joined solid, where `u ≤ 0`, holds `A ∪ B`, and lies
   within the set where `f ∧ g ≤ D`.
   - **If `f` and `g` are exact outside**, that set is `A ∪ B` swollen by `D`: a smooth
     join thickens the union by at most `D`, and a box that bounds the union bounds the
     join once it is widened by `D` on every side.
   - **If a field is only a bound outside, the join can reach further.** Where
     `f ≥ ρ · d(x, A)` outside `A` for a ratio `0 < ρ ≤ 1`, the set where `f ≤ D` lies
     within `D / ρ` of `A`. A part that was exact outside and is then scaled unevenly has
     `ρ = σ_min / σ_max` (2.5). A meeting or a cut has no ratio that holds for every one
     (3.3): it depends on the angle at which its surfaces meet. A lens of two unit discs
     whose centres are 1 apart has `ρ = 0.875`; the edge of a wedge of half angle `α` has
     `ρ = sin α`, so joined smoothly to another part it can grow by `D / sin α`, which is
     as large as one likes.
   - **A meeting or a cut reaches no further than what it is made of.** Its field is the
     greater of its fields (3.3), so it is at least each of them: where an operand's field
     is exact outside, the meeting's field outside that operand is at least the distance to
     it. So the set where the meeting's field is at most `D` lies within `D` of every such
     operand: the growth along a thin edge can run far from the meeting and never far from
     what was met. (A cut's first operand is such an operand.)
   - **For a pair joined polynomially, one exact part is enough, at the price of the whole
     width.** A point of the joined solid that lies outside both `A` and `B` has both fields
     at most `k (1 − h/2)²`, so at most `k`; if either field is exact outside, the point is
     within `k` of that part. (The exponential join has no such limit: it thickens a part a
     little however far away the other is.)
3. For the polynomial joins, `u = f ∧ g` wherever `|f − g| ≥ k`: **the join changes the
   field only where the two fields are within `k` of each other in value.** That is about
   values, not places: the fields of two discs with one centre differ by the same amount
   everywhere, and a join changes them everywhere or nowhere. The exponential join changes
   every value, by an amount that dies away as `exp(−|f − g|/k)`.

*Proof.* 1 is 5.3. 2 is 5.1 applied at each point; then 4.3 for exact fields, and for a
bound, `f(x) ≤ D` with `f(x) ≥ ρ · d(x, A)` gives `d(x, A) ≤ D / ρ`. For the wedge: on its
axis beyond its edge the meeting's field is `sin α` times the distance to the edge (3.3),
so it stays under `D` out to `D / sin α`. For the meeting: `f ∨ g ≥ f`, and `f` is the
distance to `A` outside `A`. For the pair: outside both, the lesser field `m` is above zero,
so `u ≤ 0` needs `k hⁿ/(2n) ≥ m`; then `h > 0` and the fields differ by `k (1 − h)`. The
greater field is `m + k (1 − h) ≤ k hⁿ/(2n) + k (1 − h) ≤ k (h²/4 + 1 − h) = k (1 − h/2)²`,
since `hⁿ/(2n) ≤ h²/4` for `0 ≤ h ≤ 1` and `n ≥ 2`. 3 is 5.1. ∎

**In general it is a bound and not the distance.** Where the join is at work the field's
slope is a mix of the two fields' slopes by the shares of 5.2. For two unit slopes at an
angle `θ` to each other and equal shares, the mixed slope has length `cos(θ/2)`: two walls
meeting square give `0.707`. A slope under one is a field that reads short. So wherever
the two slopes are not parallel, `u` is safe and slack through the join, and the mesher is
told so. (Where they are parallel it can stay exact: two discs with one centre join into
the exact field of a slightly larger disc.)

**5.5. Several at once.** The exponential join of `n` fields,
`−k ln(Σ exp(−aᵢ/k))`, lies between `(∧ aᵢ) − k ln n` and `∧ aᵢ`, reaching the lower limit
where all are equal; and joining two at a time gives the same value in any order (the sums
simply add). The polynomial joins applied two at a time are **not** the same in every
order (with `k = 1`, the quadratic join of `0` and `0` and then `0.5` is `−0.265625`, and of
`0.5` and `0` and then `0` is `−0.2822265625`), and `n` fields joined so, which takes
`n − 1` joins, dip by at most `(n − 1) D`: at most one `D` for each join made.

**A chain does better: joined one after another with one width `k`, any number of fields
dip by less than `k` in all** (which is `4D` for the quadratic join and `6D` for the
cubic). A chain is: join the first two, then the result with the third, and so on. **A tree
does not**: `2ʲ` equal fields joined in pairs, the pairs in pairs and so on, dip by `j · D`
(32 equal fields joined quadratically dip by `1.25 k`).

*Proof.* The greatest term of the sum lies between the sum over `n` and the sum itself. For
the nesting: each join is at least the lesser of its two inputs less `D`, and joins rise
with their inputs (5.2), so each further field costs at most one more `D`.

For the chain, let `r` be the running value and `m` the least field so far, and suppose
`r ≥ m − k` (true at the start, where `r = m`). Join the next field `y`, and let `m′` be
the lesser of `m` and `y`. If `r ≥ y`, the result is at least `y − D`, which is at least
`m′ − k`. If `r < y`, write `r = m′ − k + α`, with `α ≥ 0` by the supposition. Then
`y − r ≥ m′ − r = k − α`, so `h ≤ α/k`, and since `h ≤ 1` the dip `k hⁿ/(2n)` is at most
`k h/(2n) ≤ α/(2n)`. So the result is at least `m′ − k + α (1 − 1/(2n))`, which is at
least `m′ − k`. So the supposition holds for the next step, and for every step. For the
tree: equal fields `a` join to `a − D`; two such results, equal again, join to `a − 2D`;
and so on. ∎

**5.6. The smooth meeting and the smooth cut.** `G(a, b) = −F(−a, −b)` lies between `a ∨ b`
and `a ∨ b + D`; its two slopes are `F`'s, taken at `(−a, −b)`, so they too are shares of
one, and it is as smooth as `F`. So the smooth meeting of two 1-Lipschitz fields is
1-Lipschitz, the solid it makes lies inside the meeting of the two solids, and it is a
bound for that solid.

**How much it eats.** It keeps every point where `a ∨ b ≤ −D`. If both fields are exact
inside, `a ∨ b` is minus the meeting's depth (3.3), so the smooth meeting eats the meeting
back by at most `D`. Where it eats is along the meeting's surface, wherever the two
fields are close in value there (within `k` for the polynomial joins; the exponential one
eats a little everywhere), which need not be near where the surfaces cross: two discs with
one centre and radii within `k` are eaten all round. **If a field is only a bound inside, as a union's is (3.2), a point deeper than `D`
can be cut away.** A smooth cut is the smooth meeting with `−s_B`, and the same holds.

**5.7. One width that means what it says.** With `k` replaced by `4k` in the quadratic join,
by `6k` in the cubic and by `k / ln 2` in the exponential, the greatest dip is `k` itself: a
join "of `k` metres" then dips by at most `k`, whichever kind it is, and thickens by at most
`k` metres where the fields are exact outside (5.4). The polynomial joins then reach as far
as the two fields are `4k` or `6k` apart.

## 6. What follows for the modeller

- **A form raised is exact** when the plane figure's own distance is (4.1). **A form turned
  is exact** when the distance used is that of the figure together with its mirror image
  in the axis (4.2); with the figure's own distance it reads short inside, near the axis.
  The shape library holds each figure as exact lines and arcs, so those distances can be
  exact; where a figure is a sampled curve, the field is exact for the sampled outline and
  within twice the sampling's error of the true curve's (4.4).
- **A tree of unions, meetings, cuts and smooth joins of 1-Lipschitz fields is 1-Lipschitz**
  (3.1, 5.3, 5.6), so it never exceeds the distance to the surface it makes (2.3). That is
  all pruning needs.
- **It is exact for certain only on the sides named in 3.2 to 3.4, and in general slack
  through a smooth join** (5.4). A node that needs a true distance (a swelling, a shell) is
  given one where the tree has one, and otherwise says what it was given.
- **Bounds grow by each join's dip, where the parts' fields are exact outside** (5.4, 5.5):
  a box about the parts, widened by `D` for each polynomial join made (`(n − 1) D` for `n`
  parts joined two at a time in any arrangement), or by `k ln n` for `n` parts joined at
  once exponentially. **A chain of polynomial joins with one width `k` needs `k` and no
  more, however many parts it has** (5.5); a group nested inside a group is a tree, and
  the widenings of the two add.
- **A part that is only a bound outside needs more** (5.4). A part scaled unevenly reaches
  `D` over the ratio of its scales; and whatever moves its surface to another level of its
  field (a swelling, a shell) moves it by that level over the ratio, by the same
  inequality. A meeting or a cut can reach any distance from itself along a thin edge, and
  never more than `D` from an operand that is exact outside: boxed by its operands it
  needs `D` and no more, and boxed tightly about itself no widening is enough. A pair with
  one exact part needs the join's whole width `k`. And a smooth meeting of a part that is
  only a bound inside can eat deeper than `D` (5.6).
- **An uneven scale costs the ratio of its least to its greatest factor** (2.5).
- **A part with no factor is bounded by its own range, not by a number** (2.6, 2.7): a flat or
  long ellipsoid, a column whose proportions change, a repetition. The mesher's skip and its
  pruning ask such a part's range over the ball; a tree of parts that all have factors keeps
  the one quick test.

## 7. A bone's flesh, and a body of bones

The `body` shape ([FABRICA.md](FABRICA.md), step 3) is one field for a whole skeleton, meshed
once. A sample near one bone should ask that bone and its neighbours, not all of them, and the
mesher's quick skip needs a factor. So the field is built to have one: **every part of it is
1-Lipschitz by construction, whatever its sections do along the bone**, and the body's own
culling is exact. The code is `crates/specula-model/src/caro.rs`; its tests hold each statement
below by sampling (`caro::tests`, against a reference in `f64` written apart from the code and
against nearest points found by search), not `distance_field_facts.rs`.

**Words.** A **bone** runs from `a` to `b`; `e` is its direction, and `s` and `w` complete a
frame turned with it (`s` toward its side, where breadth is measured). A point `x` has the
bone's coordinates `t = (x − a)·e` along it and `y = (u, v) = ((x − a)·s, (x − a)·w)` across it:
a move and a turn, which keep every distance (2.4). The bone has **sections** at stations
`t₀ < t₁ < … < t_J` (metres along it), each a half breadth `A_j` and a half depth `B_j`, and one
**squareness** `p ≥ 2` (2 an ellipse; higher, toward a rounded box). Write `q_j = B_j / A_j`.

**7.1. The profile, and how fast it changes.** Between stations, `A` is the cubic through
`A_j` and `A_{j+1}` with given slopes at both (a Hermite piece), and so is `q`; `B = q A`. The
slope at the first and the last station is 0; at a station between, it is the harmonic mean
`2 r r′ / (r + r′)` of the rises `r`, `r′` of the two pieces beside it when they have one sign,
and 0 otherwise. Then **each piece of `A` and of `q` runs one way, and stays between its end
values**; `A`, `q` and `B` have continuous slopes.

*Proof.* On a piece of span `Δ` and secant `δ = (A_{j+1} − A_j) / Δ`, write the end slopes as
`α δ` and `β δ`. Each slope is 0 or a harmonic mean of `δ` and a rise of the same sign, and
`2 r r′ / (r + r′) ≤ 2 r′`, so `α` and `β` lie in `[0, 2]` (for `δ = 0` both slopes are 0 and
the piece is level). With `f = (t − t_j) / Δ`, the piece's slope is `δ` times
`6f(1 − f) + α (1 − 4f + 3f²) + β (3f² − 2f)`, which is affine in `(α, β)`; at the four corners
of `[0, 2]²` it is `6f(1 − f)`, `2 − 2f`, `2f` and `6(f − ½)² + ½`, none negative on `[0, 1]`. So
it never has the sign opposite to `δ`. The slopes agree at each station by construction. ∎

**A station at a joint that runs on is one station of both bones.** Where two bones meet end to
end (7.8) bent by under 40 degrees, their end stations are at the joint (`t = 0` at a head,
`t = 1` at a tail), their end sections differ by at most a quarter in each half size, and
neither end is in another such joint, the slope of `A` at that end of each is the harmonic mean
of the rises of the two pieces beside the joint, one in each bone, measured along the run (0
where they differ in sign); `q`'s slope there stays 0. Without it each bone's end was level, and
a run of bones whose sections fall or rise through its joints (a trunk, a tapering tail, a
serpent) was a staircase of level steps: an outline that waves at every joint. With it, `A` has
a continuous slope along the run through the joint, and a run that tapers at one rate is
straight (each slope is then the rate itself, which the cubic keeps). The end slope is still
`α δ` with `α ∈ [0, 2]` of its own piece's `δ`, so the proof above holds as it stands (the code
also holds every end slope to that, whatever it is given). What follows past such an end is
7.3's tilted cap.

So on a piece `A` lies between `A_j` and `A_{j+1}`, and the greatest of `|A′|` is the greatest
of a quadratic on `[0, 1]` (at an end or where it turns): the code takes it exactly, from the
numbers it stores. Write `g` for a number at least the steepest growth of the least half size
`m = min(A, B)` (where `q ≥ 1` on a piece, `m = A`; where `q ≤ 1`, `m = B`; else either), and
`k` for a number at least the greatest of `A |q′|`, which is 0 when the proportions do not
change.

**7.2. The section's gauge.** For `p ≥ 2` let `N_p(z) = (|z₁|^p + |z₂|^p)^{1/p}`, and let the
section's gauge be `n_t(y) = N_p(u / A(t), v / B(t))`. The section is `n_t ≤ 1`. Then
`|n_t(y) − n_t(y′)| ≤ |y − y′| / m(t)`; the section holds the disc of radius `m` about the axis
and lies within the disc of radius `M ≤ √(A² + B²)` (`M = max(A, B)` for `p = 2`).

*Proof.* `N_p` is a norm (Minkowski's inequality). For a unit vector `z`, `|z_i|^p ≤ z_i²`, so
`N_p(z) ≤ 1`: `N_p` never exceeds the length. So
`|n_t(y) − n_t(y′)| ≤ N_p((u − u′)/A, (v − v′)/B) ≤ |((u − u′)/A, (v − v′)/B)| ≤ |y − y′| / m`.
A point of the disc of radius `m` has `n_t ≤ |y| / m ≤ 1`; a point of the section lies in the
box `|u| ≤ A`, `|v| ≤ B`, and for `p = 2` in the ellipse, which lies within `max(A, B)`. ∎

For `p < 2` the corners turn in and `N_p` exceeds the length by up to `2^{1/p − 1/2}`; such
sections are refused.

**7.3. A bone's field is 1-Lipschitz, and a bound on both sides, whatever its proportions
do.** Let `τ` be `t` held to `[t₀, t_J]`, `m = m(τ)`, `e = (t − τ) / m`, and
`n = √(e² + n_τ(y)²)`. The bone's **flesh** `K` is where `n ≤ 1`: at each station of
`[t₀, t_J]` exactly the section there, and past each end a cap reaching `m` of that end beyond
it (a half ellipsoid for `p = 2`). Let `R` be at least the largest `M` along the bone, `c` the
distance from `x` to the axis's segment from `t₀` to `t_J`, less `R`, and

`ψ = m · (h(n) − 1)`, `L = √(1 + (3g/2 + 2k)²)`, `F = max(ψ / L, c)`,

with the gauge **held, eased**: `h(n) = n` up to 2, `n − (n − 2)²/2` from 2 to 3, and `5/2` beyond.

Then (1) `ψ` changes by at most `L` for each metre moved; (2) `F` is 1-Lipschitz; (3) `F` has
the sign of `K`'s signed distance and is zero exactly on `K`'s surface, so **`F` is a bound for
`K`, outside and inside**: `|F(x)| ≤ d(x, ∂K)`; (4) it reads short by at most a ratio near the
bone and a constant far from it: outside, where `n ≤ 2`, `F ≥ s / (L ρ)` with `ρ = M / m` of the
station (or end) nearest along the axis, and everywhere outside `F ≥ s − (R − m_min)`.

**Past an end whose slope is not level, the cap is tilted to meet it.** At an end where 7.1's
slope of `A` is not 0 (a joint that runs on), let `σ = m A′ / A` there, `A′` taken outward
(a number of the end, stored with it), `ℓ = |t − τ| / m ≥ 0` the outward distance in `m`, and
`w = n_τ(y)`. Past that end `n = √((1 + σ²) ℓ² + w²) − σ ℓ`, which is `√(ℓ² + w²)` for `σ = 0`.
Its flesh there is `(ℓ − σ)² + w² ≤ 1 + σ²`: at the end exactly the end's section; the section
scaled by `√(1 + 2σℓ − ℓ²)`, whose slope at `ℓ = 0` is `σ`, so the surface meets the bone's
with the bone's own slope `A′` (and `B′ = q A′`, as `q`'s end slope is 0); reaching
`m (σ + √(1 + σ²))` beyond the end. Then (1) to (4) hold with these changes: **`L` is also at
least `√(1 + σ²)` at each end with `σ ≥ 0`, and `√(1 + σ²) + |σ|` at each with `σ < 0`**; `R`
is at least `κ` times the end's `M`, `κ = σ⁺ + √(1 + σ⁺²)` (`σ⁺` the greater of `σ` and 0); and
(4)'s ratio past such an end is `L ρ κ`.

*Proof, past a tilted end.* `n` is continuous (at `ℓ = 0` it is `w`, the bone's own) and of
degree one in `(ℓ, w)`. With `S = √((1 + σ²) ℓ² + w²)`, `∂n/∂ℓ = (1 + σ²) ℓ / S − σ` and
`∂n/∂w = w / S`; with `a = ℓ / S` and `b = w / S`, `(1 + σ²) a² + b² = 1`, and the square of
their length is `((1 + σ²) a − σ)² + b² = (1 + σ²)(1 − σ a)²` (multiply out). Past the end
`0 ≤ a ≤ 1/√(1 + σ²)`, so `|1 − σ a|` is at most 1 for `σ ≥ 0` and at most
`1 + |σ| / √(1 + σ²)` for `σ < 0`. As `|∇_y w| ≤ 1/m` (7.2) and `ℓ` changes by `1/m` a metre
along, `|∇ψ| = m |∇n|` is at most the two numbers of the statement. For the flesh: where
`1 + σ ℓ ≥ 0`, `n ≤ 1` is `S ≤ 1 + σ ℓ`, squared `(ℓ − σ)² + w² ≤ 1 + σ²`; on that set
`1 + σℓ > 0` (for `σ < 0`, `ℓ ≤ σ + √(1 + σ²) < 1/|σ|`), and where `1 + σ ℓ < 0`, `n > 1`. A point
of it is within `M √(ℓ² + w²)` of the end, and `ℓ² + w² = (ℓ − σ)² + w² + 2σℓ − σ² ≤ 1 + 2σℓ`,
at most `κ²` for `σ ≥ 0` (as `ℓ ≤ σ + √(1 + σ²)`) and at most 1 for `σ < 0`. (4) as before,
with the end's point `(x − b)/n` now within `M κ` of the end. ∎

*A lemma first.* **A continuous function that is Lipschitz near every point, and whose gradient,
wherever it has one, is at most `L` long, changes by at most `L` for each metre.** Take `x`, `y`
and a small offset `z`. The points without a gradient fill no volume (Rademacher's theorem), so
for almost every `z` the segment from `x + z` to `y + z` meets them in a set of no length; along
that segment the function is Lipschitz in one variable, the integral of its derivative, and its
derivative is the gradient's component, at most `L |x − y|`. So it changes by at most
`L |x − y|` between `x + z` and `y + z`, and by continuity between `x` and `y`. ∎

*Proof of (1).* `ψ` is continuous (at the ends `e = 0` from both sides; `h` is continuous) and Lipschitz near every point. Where it has a gradient:

- *Along the bone, `n < 3`.* Across, `∇_y ψ = m h′(n) ∇n_τ`, at most 1 long (7.2; `0 ≤ h′ ≤ 1`). Along, write
  `α = A′/A`, `β = B′/B`. Since `N_p` is of degree one, `ũ ∂N/∂ũ + ṽ ∂N/∂ṽ = N` with both terms
  `|z_i|^p N^{1−p} ≥ 0` (Euler); so `∂n/∂t = −n (ω_u α + ω_v β)` with shares `ω_u, ω_v ≥ 0`
  adding to one, and `∂ψ/∂t = n (m′ − m Λ) − m′`, `Λ = ω_u α + ω_v β`. Where `m = A`,
  `m′ − m Λ = ω_v A (α − β) = −ω_v A q′/q`, and `q ≥ 1` there; where `m = B = qA`,
  `m′ − m Λ = ω_u B (β − α) = ω_u A q′`. Where `A = B` and `m` has a slope, `A′ = B′`, `q′ = 0`
  and the term is 0. So `|m′ − m Λ| ≤ A |q′| ≤ k`. With the hold,
  `∂ψ/∂t = m′ (h − 1) + m h′ ∂n/∂t = h′ n (m′ − m Λ) + m′ (h − 1 − h′ n)`; `h′ n` is `n ≤ 2` below 2
  and `n (3 − n) ≤ 2` from 2 to 3, and `h − 1 − h′ n` is −1 below 2 and `n²/2 − 3`, from −1 to
  3/2, from 2 to 3. So `|∂ψ/∂t| ≤ 2k + 3g/2`. Across and along are square to each other:
  `|∇ψ|² ≤ 1 + (3g/2 + 2k)² = L²`.
- *Along the bone, `n > 3`.* `ψ = 3m(τ)/2`, whose gradient is `3m′ e/2`: at most `3g/2 ≤ L`.
- *Past an end.* `A`, `B` and `m` are the end's. `n` is the gauge of the cap's body, and
  `|∇n|² = (e² / m² + n_τ² |∇n_τ|²) / n² ≤ (e² + n_τ²) / (m² n²) = 1 / m²` (7.2), so
  `|∇ψ| = m h′ |∇n| ≤ 1`.

The lemma gives (1). ∎ (2) `ψ / L` and `c` are 1-Lipschitz (2.1 for `c`), and so is their
greater (3.1). (3) `K` lies in the capsule `c ≤ 0`: a point of a section is within `M ≤ R` of
the axis, and a point `(τ′, y′)` of a cap, `τ′` past the end, has
`τ′² + |y′|² ≤ m² (1 − n_τ²) + M² n_τ² ≤ R²`. So on `K` `c ≤ 0` (and `c < 0` inside it), and
`F` is 0 where `n = 1`, below 0 where `n < 1` and at least `ψ / L > 0` where `n > 1`. `n` grows
along every ray from the axis (it is of degree one there), so `n = 1` is `K`'s surface. Then
2.3. (4) Where `n ≤ 2`, the point `y / n_τ(y)` at the same station is on the surface, so
`s ≤ |y| (1 − 1/n) ≤ M (n − 1)`, while `F ≥ ψ / L = m (n − 1) / L`; past an end the same holds
with the end's point `(x − b) / n`, which is within `M` of the end. Everywhere, let `P` be the
point of the axis's segment nearest `x`: `K` holds the disc (or half ball, at an end) of radius
`m(P) ≥ m_min` about `P` toward `x`, so `s ≤ |x − P| − m_min`, and `c = |x − P| − R`. ∎

**Where the proportions change.** This is where 2.7 found no factor for the sculpt's column:
far out to one side a field that follows one section's gauge changes along the bone by
`n k` for `n` sections out, without limit. **The hold at `n = 2` is what removes it**: it
costs `L` nothing beyond `2k` (and, eased, `g/2`), and beyond it the capsule `c` carries the field.
**Why it is eased** (2026-11-28): held hard at 2, `ψ`'s slope stepped from its whole to nothing
there, a break wherever a part so held takes part in a join. Where a joint takes the body's
width for a step in size (7.8), a part's held value can lie within the width: the biped's head,
held at its tip's `m / L` (2.45 cm), took part in the neck's join at the neck base, the chin and
the collar bones, and the joined surface broke there by 2.5, 1.8 and 2.1 degrees (measured with
the crease measure's slopes 20 µm apart; 0.17, 0.25 and 0.63, curvature, since). Eased, `h′` falls
from 1 to 0 without a step, so a held part's field has a continuous slope and 7.9 (5) carries
none into the join. It reads the same as before wherever `n ≤ 2`, so (4) and the surface are
unchanged; it costs `L` the `g/2` (a bone tapering by a fifth of a metre a metre: 1.044 for 1.020). Nothing is
asked of how the proportions change but that the profile is 7.1's: `k` is 0 when they do not,
and `L = √(1 + g²)`, the sculpt column's own factor. For one section all along a bone and
`p = 2`, `ψ` is the decisions' candidate itself: a capsule of radius `m` in the space stretched
by `A / m` and `B / m` across, scaled by the least stretch, 1 (2.5).

**7.4. Swells.** A swell along the bone (a calf, a forearm's belly) is a section and is in 7.3.
A swell off it (a belly, a buttock, a kneecap) is an ellipsoid of half axes `r₁, r₂, r₃` along
the bone's frame about a centre `o`: its field is
`F = max(r_min (|(x − o) / r| − 1), |x − o| − r_max)`, taken coordinate by coordinate in the
frame. **It is 1-Lipschitz and a bound for the ellipsoid, both sides.** *Proof.* The first term
is 2.5 applied to the unit ball's exact field `|x| − 1`, the second is 2.1, and the ellipsoid
lies in the ball of radius `r_max`; then 3.1 and the argument of 7.3 (3). ∎ It joins the body
as a bone does (7.5) and is culled by its ball as a bone is by its capsule (7.6).

**The shapes of a muscle's belly.** The muscle models in the research (round 9, R9-A2,
section 1, not yet in this repository) use three: a spindle (an ellipsoid), a strap (an
elliptic cylinder closed by two half ellipsoids) and a fan (a truncated elliptic cone, closed
the same way). The first is 7.4's swell. The other two are **a bone part of two sections**,
laid along the muscle's line: 7.3 holds for them as it stands, with caps of the end's least
half size. So every belly those models use has a proved bound here; a belly that keeps its
volume as its joint turns (they shorten and fatten) is a change of these numbers with the pose,
which this page does not treat.

**7.5. A body: the bones joined in order of their values.** Let `F₁ … F_n` be the bones' and
swells' fields at `x`, and `K > 0` the body's **smoothing width**. Sort the values from the
least; join the first two by the quadratic join of width `K` (section 5,
`q(a, b) = a ∧ b − K h² / 4`), the result with the third, and so on: that is `G`. Let `T > 0`
and `H = G ∧ T`. Then:

1. `G` changes by at most the greatest change of the `F_i`, so it and `H` are 1-Lipschitz.
2. `F_min − K ≤ G ≤ F_min`, where `F_min` is the least of the `F_i`.
3. `H` has the sign of `G` and the same zeros, so **`H` is a bound for the joined body, both
   sides.**
4. **The bulge.** The joined body holds every part and lies where `F_min ≤ K/4` for two parts,
   and where `F_min ≤ K` for any number. Where that level is under every part's `m / L`, **it
   lies within `(K/4) L ρ` of the plain union for two parts, and within `K L ρ` for any number**
   (`L` and `ρ` the greatest of the parts'). For round bones of one size (`L = ρ = 1`) the two
   parts' `K/4` is reached wherever their fields are equal on the surface, and that includes a
   **straight joint**: two bones end to end bulge by `K/4` in a ring at their joint.

*Proof.* (1) `G` is the chain of the values sorted, and both steps change by no more than
their inputs in the greatest of their changes: sorting, because the `k`-th least of two lists
differ by at most the greatest difference of their entries (`|sort(a)_k − sort(b)_k| ≤
maxᵢ |aᵢ − bᵢ|`: at most `k − 1` of the `bᵢ` lie below `sort(a)_k − maxᵢ |aᵢ − bᵢ|`, and as
many above the other side), and the chain, because each join changes by at most the greater
change of its two inputs (5.3). So `|G(x) − G(y)| ≤ max_i |F_i(x) − F_i(y)| ≤ |x − y|`, with no
need to count where the order changes (along a path it can change infinitely often, or values
agree on whole sets, the body's first review found; it measured over 83,716 pairs that straddle
a change of rank, at most 0.999995 of the distance). `H` by 3.1.
(2) 5.5's chain, with the first value the least. (3) as 3.1 and 2.3; `T > 0` keeps every zero.
(4) Where `G ≤ 0`, (2) and 5.1 give `F_min ≤ K/4` for one join and `F_min ≤ K` for a chain.
At such a point, if `F_i ≤ K < m_i / L_i` then `n < 2` for that part (beyond it `F_i ≥ m_i /
L_i`), and 7.3 (4) gives `s_i ≤ L_i ρ_i F_i`. For equal fields `q(f, f) = f − K/4`. ∎

The join is the sculpt's quadratic one, but the order is by value, not by the recipe: the
pairwise join depends on its order (5.5), and the cull below needs every order to give one
answer. (The body's field now joins by 7.9's join, which keeps (1) and (3), halves the bounds
of (2) and (4) for many parts, and does not depend on the order of the values at all.)

**Which join, and what it does at a joint.** The research on skinning at a joint (round 9,
R9-A3, sections 3 and 4, not yet in this repository) names three ways to compose two bones'
fields and a fault of each. A plain union leaves a **crease** in the bend of a joint. A smooth
join that sees only the two values (this one) fills that crease but **bulges even where the
bones run straight**. Joins that switch by the angle between the two fields' gradients (no
blend where the bones are aligned, a blend or a contact where they bend) avoid both, and no
source states a bound on how fast they change (R8-B1). **This field takes the value-only join,
for its proof**, and the measurement agrees with 7.5 (4): two round bones of one size, at 0 to
150 degrees, with widths from a twentieth of their radius to twice it, never lie more than
`K/4` outside their union, and at 0 degrees the ring is `K/4` within a tenth
(`a_joint_keeps_the_bound_and_bulges_by_a_quarter_of_the_width`). At a bend the same `K/4` is
reached along the outside, on the plane that halves the bend, where the two fields are equal;
inside the bend the join fills the crease. `K = 0` gives the plain union: no bulge, the crease
kept. What a proof can carry toward the third way is 7.7.

**7.6. The body's cull is exact.** Let `c_i` be each part's capsule term (7.3's `c`; a swell's
`|x − o| − r_max`), so `F_i ≥ c_i`, and let `ε = T + 2K`. **`H(x)` is the same number when only
the parts with `c_i(x) ≤ ε` are joined**, every `x`. So a sample asks only the parts whose
capsule, widened by `ε`, holds it; a block of radius `r` about `o` needs only the parts with
`c_i(o) ≤ ε + r`; and the culled value is `H` itself, a bound (7.5 (3)) and 1-Lipschitz, which
is all the mesher's skip needs. (With 7.9's join, `ε = T + 3K/2`, and with groups `T + 7K/2`.)

*Proof.* Let `S` be the kept parts and `m_S` the least of their values. Every other value is
above `ε`. If `m_S ≤ ε − K`: in the sorted chain the running value is at most `m_S` from its
first step on (a join is at most its lesser input, and the first value is the least of all,
which is in `S`), so when a dropped part's value `y` comes it is at least `K` above the running
value, `h = 0`, and the join returns the running value unchanged. The chain over all is then the
chain over `S`, step for step. If `m_S > ε − K`: every value is above `ε − K`, so both chains are
at least `ε − 2K = T` (7.5 (2)), and both `H` are `T`. ∎

**Over a ball.** As `H` is 1-Lipschitz, over the ball of radius `r` about `o` it lies in
`[H(o) − r, (H(o) + r) ∧ T]`; and since `G ≥ F_min − K ≥ min_i c_i − K`, it is also at least
`(min_i c_i(o) − r − K) ∧ T`, which prunes a large block far from every bone without asking any
bone's field.

**In `f32`.** The code computes each of these in single precision, with these allowances (each
counted in the code, held by test against the reference in `f64`; the count is not proved line
by line here):

- a value is within `σ(x) = 2⁻¹⁴ (|x|₁ + W)` of the exact one, `W` being the greatest `|a|₁ + R`
  of the parts plus `9K + T` (about 350 rounding units are counted, of the 1,024 allowed);
- the derived numbers `L`, `R` and `g`, `k` are worked out in `f64` from the numbers stored and
  rounded up, so each is at least the exact one for the profile the code evaluates;
- the cull holds **bit for bit**: the dropped parts' joins return their input unchanged in
  `f32` too (a difference above `K` rounds to at least `K`), and the second case needs `ε` a
  little above `T + 2K`, by `2⁻¹⁴ (ε + K)`, for the rounding of a chain of up to 64 joins;
- a range over a ball and the parts it needs are widened by `2 σ` at the ball's farthest point.

**7.7. A width that changes from place to place.** For the quadratic join `q(a, b; K)`,
`−1/4 ≤ ∂q/∂K ≤ 0`. So if the width is a function `K(x) > 0` that changes by at most `Λ` a
metre, and `f`, `g` are 1-Lipschitz, then `q(f, g; K(x))` changes by at most `1 + Λ/4` a
metre; a chain of `n` parts so joined, by at most `1 + (n − 1) Λ/4`.

*Proof.* Where `|a − b| ≥ K`, `q` is the lesser and does not depend on `K`. Elsewhere, with
`δ = |a − b|` and `h = 1 − δ/K`, `q = a ∧ b − K h²/4` and `∂h/∂K = δ/K² = (1 − h)/K`, so
`∂q/∂K = −h²/4 − (K h/2)(1 − h)/K = −h (2 − h)/4`, which lies in `[−1/4, 0]` for `h` in
`[0, 1]`; it is continuous across `δ = K`, where both sides are 0. Along a segment, the change
of `q(f, g; K)` is at most the greater change of `f` and `g` (5.3) plus a quarter of the change
of `K`. In a chain each join adds at most a quarter of the change of `K`, and each passes on the
change of its inputs with shares that add to one. ∎

So a width that falls toward nothing where two bones run on from one another, and rises where
they bend, can be had with a stated factor (`Λ` from how fast the width is made to change):
dividing by that factor keeps the field a bound. Held by test
(`a_join_of_changing_width_changes_by_a_quarter_of_it`). Which width, and how it is made from
the skeleton, is 7.8's, which also finds the chain's factor `1 + Λ` whatever its length.

**7.8. A width that falls where two bones run straight on.** A **joint** is two bones that
meet end to end (a child's head at its parent's tail, or two children's heads at one place),
each with its **outward direction** from the joint (`e` at a head, `−e` at a tail), and the
**bend** `θ` between one's direction into the joint and the other's out of it
(`cos θ = −o₁ · o₂`; 0 straight on). The joint's **width** is the body's `K` times
`s(u)`, `u = θ / 40°` held to `[0, 1]`, `s(u) = u² (3 − 2u)`, **or `s(v)`
where that is greater**, `v` the step in size between the two bones' sections at the joint (the
greater difference of their half breadths and half depths, over the greater) over a tenth, held
to `[0, 1]`; or its own where the body gives one (at most `K`): nothing straight on between
bones of one size, all of `K` from 40 degrees or from a step of a tenth. (Without the step's
share, a straight joint between bones of different sizes was the plain union round the step,
with its crease: 11 degrees at the forked body's trunk joint and at the biped's chin, 5 at the
quadruped's tail root, by the crease measure below. The tenth is the engine's own estimate.)
**Where a tapering run bends** (2026-11-28) the angle in `s(u)` is not the bend but the angle
`α` at which the two bones' own surfaces cross, `α = √(θ² + 2 (1 + σ²) |A′| θ (R/m)²)`, the
greater of the two ends' (`σ` an end's cap, 7.3; `|A′| = |σ| / min(q, 1)` its slope; `R` and
`m` the greater and the lesser half size of its section): `θ` where neither end tapers. A
tapering bone tilted by `θ` moves its surface at the joint by `|A′| R θ`, and each end's cap
rounds in at about `(1 + σ²) R / m²`, so two surfaces of one slope at the joint cross where the
caps have turned, at `α` (to first order in `θ`). The crease goes as `√θ`, the share as `θ²`:
the serpent's joints between seg15 and seg16 and between seg08 and seg07, bent by 0.043
degrees, were given 0.03 µm, and their surfaces, 1.0 µm apart round the ring (as `cos φ`),
crossed 0.2 mm from the joint at 0.47 degrees: a break of 0.3 at 37.5 µm that did not halve.
Now 4 µm, filleted over half a millimetre. Untapered bones (the ring tests) are as before. Its
**seam** `Z` is the solid disc about the joint square to `o₂ − o₁`, of radius `R + K` and half
thickness `Λ R` (`R` the greater reach of the two bones, `Λ = 1/2`). The width at a point is

`K(x) = min(K, min over joints of (K_j + Λ d(x, Z_j)))`,

the body's everywhere but near a joint that runs on. Join the sorted values as in 7.5 with the
width `K(x)` at each point: that is `G`, and the body's field is `H = (G ∧ T) / (1 + Λ)` (and
`G ∧ T` where no joint's width is under `K`). Then:

1. `K(x)` changes by at most `Λ` a metre, and `0 ≤ K(x) ≤ K`. **A group's width joins every seam
   of the group:** the code joins `K` and at most 63 seams' widths (`caro::MAX_GROUP_SEAMS`, the
   64 values of a join), so a body that would give one group more seams is refused when it is
   made (`group_seams`, naming the group by its first bone, the count and the limit), never
   built with some left out (before 2026-11-28 the rest were dropped, and a hub of twelve
   children with widths of their own, 78 seams, changed its width by 4.49 a metre).
2. For fixed values, `G` changes by at most the change of the width: `|∂G/∂K| ≤ 1`, **however
   many parts are joined** (7.7 alone gives `(n − 1)/4`).
3. So `G` changes by at most `1 + Λ` a metre, and `H` by at most one: **`H` is 1-Lipschitz**
   and, as it has `G`'s sign and zeros, a bound for the joined body, both sides.
4. 7.5 (2) and (4) and 7.6 hold as they stand with `K` the greatest width, and the cull is still
   exact. (This is the form with one width a point; the body's field joins groups first, "Where
   three or more bones meet" below, by 7.9's join, whose cull takes `ε = T + 3K/2` at one level
   and `T + 7K/2` with groups.)

**The width as the body takes it, softened** (since 7.9). The least of the seams' widths and
`K` has a corner where it takes over from one to another, and the distance to a disc a corner
on the disc's face; where a join acts, the width's corner is a break of the joined surface's
slope (2.6 degrees at the biped's chest joint, by the crease measure). So the body takes
`φ(d) = d² / (2K)` up to `d = K` and `d − K/2` beyond (level at the seam, slope 1 past `K`),
and of `K` and every `K_j + Λ φ(d(x, Z_j))` of the group not the least but 7.9's join at an eighth
of the body's width, held at least 0. It is still `Λ`-Lipschitz (`φ` changes by at most one for
one, and 7.9 (3)), still between 0 and `K` (7.9 (4)), and `K` itself wherever every seam's is
`K/8` above it (7.9 (6)), which a seam's ball holds with `K/2 + K/(8Λ)` more radius; and it
has a continuous slope (the distance to a convex solid has one outside it, `φ` is level where
it starts, 7.9 (5)) except where it is held at 0, where no join acts but between tied values.
So (1) to (4) hold as they stand for it. **Why an eighth** (2026-11-28): 7.9's join dips
under the least of what it joins by up to half its width (7.9 (4)), so where two seams of
nearly one width overlap, the join at half the body's width took their width far under either:
at the biped's spine joint on its chest, two seams of about 4 mm gave 0.09 mm, and the bend of
10.5 degrees there kept a break of 3.9 degrees (constant from steps of 0.3 to 0.15 mm). At an
eighth the width there is 0.9 mm and the turn 0.31 degrees at 75 µm, halving with the step.
The dip is now at most `K/16`; the corner of the width is rounded over `K/(8Λ)`.

*Proof.* (1) The distance to a solid disc is 1-Lipschitz (2.1; the disc is convex), so each
`K_j + Λ d(x, Z_j)` changes by at most `Λ`, and so do their least and its least with `K` (3.1).
(2) Fix the values, sorted, and let `r` be the running value and `y ≥ r` the next (a join is at
most its lesser input and the first value is the least, so the running value never passes the
next). With `h = 1 − (y − r)/K`, 7.7 gives `∂q/∂K = −h(2 − h)/4`, and from `q = r − K h²/4`,
`∂q/∂r = 1 − h/2`. Write `D` for `−∂G/∂K` after a join: `D₁ = h(2 − h)/4 ≤ 1/4`, and
`D ← (1 − h/2) D + h(2 − h)/4`; if `D ≤ 1` before, after it is at most
`1 − h/2 + h/2 − h²/4 = 1 − h²/4 ≤ 1`. Where `|y − r| ≥ K` the join is the lesser and both
derivatives are 0 and 1; `q` has continuous derivatives in `K` across `y − r = K` (7.7), and
`G → F_min` as `K → 0` (7.5 (2)), so `G` changes by at most `|K − K′|` between any two widths.
(3) Between `x` and `x′`: `|G(F(x), K(x)) − G(F(x′), K(x))| ≤ max_i |F_i(x) − F_i(x′)| ≤ |x − x′|`
(7.5 (1), at the fixed width `K(x)`), and `|G(F(x′), K(x)) − G(F(x′), K(x′))| ≤ |K(x) − K(x′)| ≤
Λ |x − x′|` by (2) and (1). Then 3.1 for `∧ T`, and the positive divisor keeps signs and zeros.
(4) 7.5 (2) needs only `K(x) ≤ K`. In 7.6's first case a dropped value is at least `K ≥ K(x)`
above the running value, so its join returns the running value; in the second both chains are
at least `ε − 2K = T`. The division comes after `∧ T`, so both are the same number divided. ∎

**Why the bend of the joint, and not the angle of the fields' gradients.** R9-A3 (section 3)
describes composing a joint by the angle between its two fields' gradients at the point: no
blend where they are aligned, a blend or a contact where they bend. That angle changes without
bound near a bone's axis and across the places where a field's slope breaks (the gauge's clamp,
the capsule's takeover: "What 7.3 to 7.6 do not say"), so no `Λ` bounds it, and dividing by
`1 + Λ` would need one. The bend is a number of the joint, constant in space; only the seam's
place depends on `x`, and through a distance, whose `Λ` is the one chosen.

**Why the seam is that size, and what it costs.** At a straight joint of two round bones of
radius `r ≤ R`, `z` from the joint plane along the surface, the two fields differ by
`√(z² + r²) − r`, so the join acts where that is under `K(x)`; with `K_j = 0` and the width
growing as `Λ (z − a)` past the seam's half thickness `a`, the join can act at the surface only
where `√(z² + r²) − r < Λ (z − a)`, and with `a = Λ R` that leaves next to nothing: to second
order in `z / r` the difference is `z²/(2r)` and `z² − 2rΛz + 2rΛ²R ≥ (z − rΛ)² ≥ 0`. That the
ring is nothing is not proved beyond that order; it is measured. Measured (`a_straight_joint_has_no_ring`): chains of round bones of radius 2
to 10 cm through two straight joints, widths 5 mm to 4 cm, 1,500 rays each: the joined surface
lies within `5 · 10⁻⁵` of `K/4` of the plain union (the halving's own precision), against the
whole `K/4` before; bent by 1 or 2 degrees, within `6 · 10⁻⁵` of it. At a bend of 45 degrees and
more the width is the body's and the bulge is `K/4` as before
(`a_bent_joint_keeps_its_bulge_under_the_bound`, 0 to 150 degrees: never past `K/4`). The
price: where any joint runs on, the field reads short by another `1 + Λ = 1.5` (the mesher
skips less), and within a seam a swell meets its bone with less smoothing, as the joint's two
bones do. Held by test: the factor over a million pairs (`a_jointed_body_changes_no_faster_than_the_distance`),
each value within its slack of a reference in `f64` that works out the width apart, and the
cull bit for bit on the four skeletons jointed and random chains.

**Where three or more bones meet** (a hip, a shoulder, a pelvis, a fork), **the width is
between each pair of bones, not one number a point.** A single width at `x` (the least of
every joint's) gives no width to everything inside a straight joint's seam, so a limb meeting
a spine run straight through its joint met it with a crease in the seam's thickness (the
first form of this section). So the parts are put in **groups**: the bones joined through
joints whose own width is under the body's (the seams) are one group, and every other part
(a bone in no such joint, a swell) is a group of its own. Then

`G = chain over the groups g, at the body's K, of V_g`, `V_g = chain over g's parts at K_g(x)`,

where `K_g(x) = min(K, min over g's seams of (K_j + Λ d(x, Z_j)))`: the run's own pairs join
at their seams' width, and every other pair (a limb with either bone of the run, two limbs)
at the whole of `K`. `H = (G ∧ T) / (1 + Λ)` as before. What changes against 1 to 4:

5. `V_g` is 7.8's `G` for the group's parts, so it changes by at most `1 + Λ` a metre (2, 3);
   the outer chain is 7.5's at a fixed width, which changes by at most the greatest change of
   its inputs (7.5 (1)). So `G` changes by at most `1 + Λ` and **`H` is 1-Lipschitz: the bound
   and its factor are 7.8's.**
6. `F_min − 2K ≤ G ≤ F_min` (each chain falls by at most `K`, 7.5 (2)): the bulge, the range's
   far bound and the box use `2K` where a body has groups, `K` where it has none.
7. **The cull stays exact with `ε = T + 5K`** where a body has groups (`T + 2K` where it has
   none: every group is then one part and `G` is 7.5's chain, bit for bit).

*Proof of 7.* Let `m` be the least kept value (every dropped one is above `ε`). If
`m ≤ ε − 3K`: a group whose least kept value is at most `ε − K` has the same `V_g` culled and
whole (7.6's first case within the group, at `K_g ≤ K`); every other group's values all
exceed `ε − K`, so its `V_g`, culled or whole, is at least `ε − 2K ≥ m + K`, which is at least
`K` above the outer chain's running value (never above `m`), and its join returns that value
unchanged wherever it comes in the order. So both outer chains are the chain of the same
groups' same values. If `m > ε − 3K`: every value exceeds `ε − 3K`, every `V_g` exceeds
`ε − 4K`, and both `G` exceed `ε − 5K = T`: both `H` are `T` divided. ∎ In `f32` the code takes
`ε` a little above `T + 5K`, by `2⁻¹³ (ε + K)`; held bit for bit by test on the four
skeletons jointed and on random chains.

The order of the outer chain was by value, so where three groups were within `K` of one
another (two legs and a pelvis's run) its slope broke by a little where two of them changed
places (a sorted chain is continuous, not smooth, where its second and third values are equal).
7.9's join, which does not depend on their order, removes it. **Held by test**
(`a_limb_meets_a_straight_run_with_no_crease_and_no_ring`): a T (a run of two bones of radius
5 cm straight through, a limb of 3 cm at right angles) and a pelvis (a spine and a tail in one
line, two legs down from the joint), `K` 15 mm. **The crease measure:** on twelve half planes
about a limb's axis, the surface along rays from the joint from 20 to 75 degrees off the axis
(over the join from the limb onto the trunk), halved between two rays until neighbouring
surface points are under 75 µm apart, and the angle between the field's slopes at each two
neighbours. A crease turns by the whole angle of its two surfaces in one step however close
the points; a smooth join by its curvature times the step (0.43 degrees at 75 µm on a radius
of 1 cm). The plain union of the same bones turns by 38.5 (the T) and 43.6 degrees (the
pelvis) at its crease. **Measured: the T turns by at most 0.32 degrees** at 75 µm as at
0.3 mm (its curvature: smooth); **the pelvis by 0.33 with 7.9's join, and by 2.62 with the
sorted chain**, the same at both steps then, so a break and not curvature: below the run, on
each side, where one leg's value and the run's group's changed places as the second and third
values of the chain. Tolerances: under 1 degree for both, and under a tenth of the plain union's
crease. Along the run, away from the limbs, the surface lies within a thousandth of the run's
radius of the plain union: no ring. A body that wants a joint's width otherwise gives that
joint its own.

**7.9. A join of any number of parts that does not depend on their order.** 7.5 to 7.8 join the
values one after another, sorted, and a chain so made is continuous and not smooth where its
second and third values change places (the pelvis of 7.8 kept a break of 2.6 degrees so). The
body's field joins by this instead, at each of 7.8's two levels. For values `a₁ … a_n`, the
least `m`, and a width `k > 0`, let

`J_k(a) = min over w of ( Σ w_i a_i − (k/2) (1 − Σ w_i²) )`, over the shares `w_i ≥ 0` with
`Σ w_i = 1`,

and `J₀(a) = m`. Then:

1. `J_k` is a function of the values and not of their order.
2. For two values it is the quadratic join of section 5: `J_k(a, b) = q(a, b)`.
3. **It changes no faster than its inputs**: by at most `max_i |a_i − a′_i|` when the values
   change, and by at most `(1 − 1/n) |k − k′| / 2`, under half, when the width does.
4. **It dips by less than half the width, however many are joined**:
   `m − (k/2)(1 − 1/n) ≤ J_k(a) ≤ m`, the lower bound reached where all `n` are equal (for two,
   `k/4`).
5. **It is smooth wherever its values are**: for `k > 0` it has continuous partial derivatives,
   shares `w*_i(a) ≥ 0` that add to one; so of fields with continuous slopes, the join has a
   continuous slope `Σ w*_i ∇a_i`, wherever the values are and in whatever order they stand.
6. **A value `k` or more above the least does not take part**: its share is 0, and leaving it out
   gives the same number.
7. **How it is worked out.** Let `d_i = a_i − m` for the values with `d_i < k`, sorted
   (`d₍₁₎ = 0`), `λ_s = (k + Σ_{i ≤ s} d₍ᵢ₎) / s`, and `s*` the largest `s` with `d₍ₛ₎ < λ_s`;
   with `λ = λ_{s*}`, `w_i = (λ − d_i) / k` for the first `s*` and 0 beyond, and
   `J_k = m + λ − k/2 − Σ_{i ≤ s*} (λ − d_i)² / (2k)`. Equivalently (the form the tests' reference
   uses, apart from the code) `J_k = λ − k/2 − Σ_i ((λ − a_i) ∨ 0)² / (2k)` with `λ` where the
   shares `Σ_i (λ − a_i) ∨ 0` add to `k`. A value costs a difference and a comparison; one
   within the width, its place among the sorted few, two sums, a division and a product.

*Proof.* (1) The set of shares and both sums are the same whatever the order. (2) With shares
`(w, 1 − w)`, `1 − w² − (1 − w)² = 2w(1 − w)`, so the function is `w a + (1 − w) b − k w (1 − w)`,
least at `w = (1 + (b − a)/k)/2` held to `[0, 1]`: where `|a − b| ≥ k` at an end, and the value
is `m`; else the value is `(a + b)/2 − k/4 − (a − b)²/(4k)`, which is `m − k h²/4` with
`h = 1 − |a − b|/k` (multiply out). (3) `J_k` is the least, over all shares `w`, of functions of
`(a, k)` that are each affine: in `a`, `Σ w_i a_i` changes by at most
`Σ w_i |a_i − a′_i| ≤ max_i |a_i − a′_i|`; in `k`, the slope is `−(1 − |w|²)/2`, and
`1/n ≤ |w|² ≤ 1` (Cauchy and Schwarz: `1 = (Σ w_i)² ≤ n |w|²`). The least of functions that each
change by at most `c` changes by at most `c`. At `k′ = 0` each function is `Σ w_i a_i ≥ m`,
equal to it at the least's share, so the bound holds there too. (4) The least's share alone
gives `m`; every share gives at least `m − (k/2)(1 − 1/n)` by the two bounds just used; equal
values with equal shares give it. (5) The sum is `(k/2) |w + a/k|² − |a|²/(2k) − k/2`, so the
least is at `w* = P(−a/k)`, the nearest point of the set of shares to `−a/k`: unique (the set is
closed and convex), and moving `−a/k` moves it no farther (the nearest point on a convex set), so
`w*` is continuous in `a`. As `J_k` is the least, over a closed bounded set, of functions affine
in `a`, and that least is taken at one `w*`, its partial derivatives are `w*`'s own slopes,
`w*_i` (Danskin's theorem). Then the chain rule. (6), (7) At the nearest point
`w_i = ((λ − a_i) ∨ 0)/k` for the `λ` at which they add to one (the conditions for a least under
`Σ w_i = 1`, `w_i ≥ 0`); the least value's share is at most 1, so `λ ≤ m + k`, and a value
`a_i ≥ m + k` has share 0. The least over a smaller set of shares that still holds the old least
is the same number. For `s*`: let `λ*` be where `φ(λ) = Σ (λ − d_i) ∨ 0` reaches `k` (`φ` rises
strictly past 0). If `d₍ₛ₎ < λ*`, the first `s` all count in `φ(λ*)`, so
`Σ_{i ≤ s} (λ* − d₍ᵢ₎) ≤ k` and `λ_s ≥ λ* > d₍ₛ₎`. If `d₍ₛ₎ ≥ λ*`, then
`λ_s = λ* + Σ_{i ≤ s, d₍ᵢ₎ ≥ λ*} (d₍ᵢ₎ − λ*) / s ≤ λ* + (d₍ₛ₎ − λ*) = d₍ₛ₎`. So the test holds for
exactly the first `#{d_i < λ*}`, and `λ_{s*} = λ*`. For the value,
`Σ w_i a_i = m + Σ w_i d_i = m + λ − k |w|²`; the dual form is the same condition read the other
way. ∎

**The body with this join.** 7.5's `G` is `J_K` of the parts' values; with groups (7.8, "Where
three or more bones meet"), `V_g = J_{K_g(x)}` of the group's values and `G = J_K` of the `V_g`.
What that changes against 7.5 to 7.8:

- 7.5 (1) and (3) hold as they stand, by (3) and (1). 7.5 (2) becomes
  `F_min − (K/2)(1 − 1/n) ≤ G ≤ F_min`, and **7.5 (4)'s bulge for any number of parts is under
  `(K/2) L ρ`** (the chain's was `K L ρ`); for two, `(K/4) L ρ` as before.
- **7.8 (2) becomes `|∂G/∂K| ≤ 1/2`** (the chain's was 1), so `G` changes by at most `1 + Λ/2`
  a metre and **the field is divided by `1 + Λ/2 = 1.25`** (was 1.5): the mesher skips more.
  With groups, each `V_g` changes by at most `1 + Λ/2` (3, at the width `K_g(x)`), and the outer
  join by at most the greatest change of the `V_g`.
- 7.8 (6) becomes `F_min − K < G ≤ F_min` with groups (each level under `K/2`), and
  `F_min − K/2 < G` without: the range's far bound and the box use `K` and `K/2`.
- **The cull is exact with `ε = T + 3K/2` at one level and `ε = T + 7K/2` with groups.** *Proof.*
  Let `m` be the least kept value; every dropped one exceeds `ε`. One level: if `m ≤ ε − K`, a
  dropped value is `K` or more above the least, so (6) leaves it out of both; else every value
  exceeds `ε − K` and both `G` exceed `ε − 3K/2 = T`. With groups: if `m ≤ ε − 5K/2`, a group
  whose least kept value is at most `ε − K` has the same `V_g` culled and whole (6, at
  `K_g ≤ K`); every other group's `V_g`, culled or whole, exceeds `ε − 3K/2`, which is `K` or more
  above `m` and so above the least `V_g`, and (6) leaves it out of both outer joins. Else every
  value exceeds `ε − 5K/2`, every `V_g` exceeds `ε − 3K`, and both `G` exceed `ε − 7K/2 = T`. ∎
  (The chain's were `T + 2K` and `T + 5K`: fewer parts are asked.)
- **Where the capsule takes over.** A part's field is `max(ψ/L, c)`, and where `c` takes over
  its slope breaks (7.3's "do not say"); outside the widest section of a bone with `L > 1`, or
  along a flat section's deep side, that is right at its surface, where a join acts on it and
  carries the break into the joined surface (3.6 degrees at the quadruped's thigh, measured).
  So the body widens each part's `R` by `δ = 2K (L R / m_min − 1)`, at most `4K` (`m_min` the bone's least
  half size; for a swell `2K (r_max / r_min − 1)`): **outside, within a value of `2K` of its
  surface, a part's field is then `ψ/L`**, where `2K < m_min / L` and `L R / m_min ≤ 3` (a flatter
  part, whose `δ` is held at `4K`, keeps its own field to a value of `4K / (L R / m_min − 1)`: the
  biped's head, 10 cm deep and 3 cm at its tip, has about 3.3, by hand from its sections). *Proof.* At such a point
  `x`, with `v = ψ/L ≤ 2K`, `n ≤ 2` and 7.3 (4) gives the distance to the surface
  `s ≤ L ρ v` with `ρ ≤ R / m_min`; the nearest surface point `q` is within `R` of its own
  nearest axis point, so `x` is within `s + R` of the axis and `c ≤ s − δ ≤ (L ρ − 1) v + v − δ`,
  which is at most `v` as `δ ≥ (L ρ − 1) 2K`. ∎ Every join acts only where its values are
  within `K` (one level) or `2K` (two) of the least, which is at most 0 near the surface. 7.3
  asks of `R` only that it hold every section and cap, so the bound, the factor and the cull's
  proofs are unchanged; the cull asks a little more (each capsule is wider by `δ`), and 7.3
  (4)'s far bound is weaker by `δ`.
- **The order-swap break is gone**: by (5) the joined field has a continuous slope wherever every
  part's field and every group's width has one.

**In `f32`.** The code (`caro::blend`) takes the least, then each value's difference to it, and
keeps those under the width: a difference of `k` or more rounds to `k` or more, so a value past
the width is never seen, culled or whole, and (6) holds bit for bit. The values within the width
are sorted, so the number is one in any order of the parts (ties add alike). Each level is
within `u (100 K + |value|)` of the exact join of the same inputs (`caro`'s count); the cull's
`ε` is taken a little above, by `2⁻¹⁴ (ε + K)` at one level and `2⁻¹³ (ε + K)` with groups.

**What 7.9 does not say.** Its second derivatives step where a value enters or leaves the
shares (as the quadratic join's do at `|a − b| = k`): the joined surface's curvature can step
there, its slope does not. It makes the join smooth, not the parts: 7.3's own breaks of slope
(`m` changing from `A` to `B`, the capsule's takeover, which the widened `R` above keeps beyond
where joins act; the gauge's hold at 2 did, and is eased since: 7.3) still pass into the joined surface where a join acts on them,
and so would a width with corners (7.8's, softened since for that reason). Held by test:
the join itself over a million lists of up to 64 values
(`a_join_of_any_number_is_one_number_in_any_order`); the field's factor, the reference and the
cull as before, and again where up to sixty parts meet within the width of one point, with
seams of differing widths and groups, over a million points and two million pairs
(`many_parts_at_one_point_keep_the_cull_and_the_bound`: the culled value is the whole bit for
bit, the field changes no faster than the distance and is at most the distance to the surface,
the same bits in debug and release); the capsule's takeover beyond where joins act, and the
widening held to `4K`, over a million points about random bones and swells
(`the_capsule_takes_over_beyond_where_joins_act`); the turn at every join the picture checks
named (`every_join_of_the_test_skeletons_turns_smoothly`); and along the whole valley where two
limbs part (`the_parting_of_two_limbs_turns_smoothly_along_its_valley`). Unheld, the widening
reached far: a drawn chain's flattest bone (`L R / m_min` far over 3) widened the box the
mesher takes to 57 m, where no block could be skipped.

**The measures, and what they missed** (2026-11-28). The crease measure (7.8) compares the
field's slopes at neighbouring surface points; it took each slope by differences 0.1 mm apart,
wider than its step of 75 µm, and so averaged a break over 0.2 mm: a break then read as
curvature that halves with the step. With differences 20 µm apart (the least at which the
`f32` field's rounding stays under a tenth of a degree: a straight run reads 0.11 to 0.14), two
breaks showed that it had read as curvature, both mended (7.3's hold, eased; 7.8's width,
softened at an eighth). The turns, at 75 µm, before (hard hold, width softened at half) and
after, with the turn at 37.5 µm after in brackets: biped spine 0.14, 0.14 (0.14); chest 0.70,
0.31 (0.21); neck base **2.47**, 0.17 (0.16); chin **1.81**, 0.25 (0.19); collar bone **2.11**,
0.63 (0.39); arm root 0.65, 0.64 (0.37); hip 0.16, 0.16 (0.11); quadruped tail root 0.14, 0.14;
thigh 0.35, 0.35 (0.20); foreleg 0.38, 0.36 (0.21); neck on chest 0.26, 0.26 (0.18); forked
trunk above the fork 0.11, 0.11; crotch 0.12, 0.12 (0.07); neck base 0.11, 0.11; neck top
0.18, 0.19 (0.11); serpent 0.36, 0.36 (0.34). The crease measure also looked at the forked
crotch from one prong's root only, crossing the valley between the prongs at two points; the
valley measure (`valley_turns`) follows it, along the plane between the limbs, from the front
through the crotch to the back.

**What the mesh shows.** The field along the forked body's crotch is smooth: across the valley
the slope turns by 0.10 degrees at 75 µm on its front and back slopes and 0.51 at the crotch
itself, halving with the step at all ten points measured; a fillet of about 16 mm radius at
the crotch, turning by 46 degrees across 15 mm. The mesher's cell there is 14.8 mm, and dual
contouring sets a vertex where a cell's crossings' planes meet: a fillet within one cell is
made a crease, and as the valley lies in the plane `x = 0`, which is a plane of the grid, a
straight one (the pictures' "straight vertical edge"). Its dihedral angles there are at most 73
degrees at that cell, 42 at half the cell and 23 at a quarter, and the face normals' error 22,
11.5 and 5.9 degrees: halving with the cell, the mesher's. The person's crotch
(`pelvis_legs`, thighs 1 cm apart below the pelvis) is tighter: a fillet of about 7 mm, 1.24
degrees at 75 µm and 0.66 at 37.5; normal errors 25, 19 and 13 degrees at its cell of 12.9 mm,
a half and a quarter. The prongs' "serrated" facets are the same: a prong 5.6 cm deep in cells
of 14.8 mm, normal errors 16 degrees, 7.7 at half the cell. And the biped's neck base, after
its break is mended, is curvature under its cell (16.7 mm): normal error 6.0, 3.2 and 1.8
degrees at one, a half and a quarter of the cell. The sculpt's grid is at most 160 cells a
side, so a body of 1.8 m gets cells of 11 mm at best; a fillet of a few millimetres is made a
crease by the mesher at any resolution it allows.

**7.10. A body's normals are its field's slope** (2026-11-28). Each vertex of a body's mesh, at
every level, takes for its normal the field's slope there made unit (central differences 0.1 mm
apart, `Flesh::normal_at`; the field is set beside the part and follows its moves, turns, scales
and mirrors, and a part with any other operation keeps its faces' normals). **Why it is right:**
the field is smooth where the joins act (7.9 (5)) and along each part but at the few breaks
listed below, so its slope is the surface's own normal, and a fillet narrower than a cell shades
as the round it is (at a break, the differences give the mean of its two sides' slopes). Against its
faces' normals before, the most angle from the field's slope was 129.5 degrees (biped), 126.4
(quadruped), 98.4 (serpent), 109.5 (forked) and 131.2 (`pelvis_legs`) at some level; after,
0.44 at one vertex of the biped and under 0.09 everywhere else. **What it costs:** six values a
vertex; the five builds in release with their levels took 0.83, 0.73, 0.21, 0.28 and 0.33 s
before and 0.84, 0.68, 0.21, 0.29 and 0.30 s after (one run each: no difference shows).
**What it does not mend:** the outline keeps the mesh's facets (a crease the mesher makes of a
fillet still shows in silhouette, and the vertices stay where dual contouring put them); and a
vertex whose faces point more than 90 degrees from the field's slope is shaded by the field
against its faces. On the biped's full level there are 4 of 11,002: the split corners of two
triangles at the armpits, near (−0.176, 1.320, −0.036) and its mirror, which the mesher hands
over turned (their faces turn 116 and 90 degrees from the field at their centroids); the
renderer culls no back faces, so they now shade as the surface round them. On a coarse level
(up to 22, the forked body's level 2) they are mostly vertices 2 to 4 mm inside the surface,
whose faces are 30 to 55 degrees from the field but whose slope there points across a crease;
these shade as facing away. Both are the mesher's, not the field's (the second review of the
body, 2026-11-28). Held by `a_bodys_normals_are_its_fields_slope` and
`shading_across_a_parting_turns_as_the_field_does`; the normals' work is charged before it is
done (finding the parts near each vertex, then its six samples over them,
`a_bodys_normals_are_charged_before_they_are_taken`).

**7.11. The mesher's turned faces** (2026-12-05). A face is *turned* when its normal and the
field's slope point into opposite half-spaces (`specula_model::inversa`, which lists each with
its place, area and angle; `sdf::turned_faces` asks it of a sculpt's mesh). The slope is taken
at the face's centroid, save at a crease: where the field a quarter of the face's longest edge
in front of and behind the centroid is not what the centroid's slope says, the face is judged
against the slope where the surface it lies against crosses its normal (the nearest sign change
along that line, within its longest edge), and a face at a crease with no crossing in reach is
not judged. Over every pinned sculpt and the five test bodies, every mesh of each build, the
mesher made 504 of 141,780 triangles turned (542 by the slope at the centroid alone, as the
measure first judged), from three causes:

1. **A vertex held to its cell coordinate by coordinate.** Where the planes of a cell's
   crossings meet outside the cell (at a crease), the QEF's minimiser is outside it; holding
   each coordinate to the cell apart put the vertex on the cell's side, off the line along which
   the QEF falls, and the quads round it folded into the solid. Mended: the vertex is the
   furthest point of the line from its crossings' mass point to the minimiser still in the cell
   (`a_vertex_held_in_its_cell_coordinate_by_coordinate_turned_a_face`: the lens two balls
   have in common, at 8; the first example, the two balls joined sharply, showed a face 12 mm
   out in the groove between them, past its middle, which the measure as it now judges a face
   at a crease finds facing as its own ball does: misplaced, not turned).
2. **The shorter diagonal.** A quad folded across its shorter diagonal, split along it, has one
   triangle facing into the solid where the other split faces out. Mended: where a triangle of
   the shorter split is more than 60 degrees from the slope at the quad's crossing, the field is
   asked (it must rise along each triangle's normal at its centroid; eight evaluations, charged)
   and the other split taken when only it faces out
   (`the_shorter_diagonal_turned_a_face_the_other_split_does_not`: a box less a ball, at 8).
   The two together clear the biped's two at its armpits and the forked body's two beside a
   prong. Each of the four is a quad whose other split faces out, and three of them have a
   corner whose QEF answer lay outside its cell; but **the other split alone clears all four**,
   and the vertex held along the line alone clears none (with it alone the biped has three).
   The forked body's two also lie where two sheets come close (cause 3). Measured by hand with
   `OLD_TURNS` 1, 2 and 3 on 2026-12-05 (the sorting test that printed it is gone: no print is
   allowed in it).
3. **Two sheets nearer than the grid tells apart** (left): a tube, a slab or a gap thinner than
   about a cell. One vertex a cell stands for both sheets there, the grid holds one sample
   between them or none, and no place for the vertex follows both. Every turned face left on a
   body is of this kind, on its coarse level (the two sheets within a cell of it along the
   slope, facing each other or away, more than 120 degrees apart), save one: `pelvis_legs`'
   in the notch where the legs part, on the middle line (115 degrees turned), where the legs'
   sheets meet at an angle; it is pinned by name. **Its cause, found by the lane's second
   review, is the mesher's:** it is one of the two triangles of a sliver quad (corners 964,
   1197, 1196, 963) with two vertices 0.9 mm apart in a 25.9 mm cell; all four QEF answers lie
   inside their cells, so the vertex held along the line does not touch it, and both splits
   leave a sliver about 90 degrees from the slope (this one 90.7, the other split 89), so the
   other split cannot clear it. With `OLD_TURNS` 2 it is as it is; with 1 or 3 it is 133.9
   degrees and triangle 2771 joins it. The crease rule judges it at a crossing 0.16 of a cell in
   front (115.4 degrees). A sliver: it has no visible effect. Most left on the
   props are of this kind too (the fidelity skeleton's ribs, fingers and spine at their
   recipes' resolutions, the tree's twigs).

**Each mend apart**, turned faces over the 52 meshes (by the slope at the centroid alone, as
measured by the lane's review; then as the measure judges now, measured by the lane's fix
round): neither 542 and 504; the split alone 488 and 456; the vertex alone 482 and 451; both 436
and 418. Both are kept. **Holding the vertex along the line costs something on sharp
differences** (measured by the review: |field| over the cell at the vertices whose QEF answer
lay outside their cell): a box less a ball at 48, mean 0.055 to 0.076 and most 0.085 to 0.112;
an offset box less a ball at 48, most 0.157 to 0.184. Unions gain (two balls at 48, 0.072 to
0.055), and over the 52 meshes the mean falls from 0.05853 to 0.05810.

**What the change of the measure moved, apart from the mesher's** (2026-12-05, the lane's
review): a box less a ball at 16 had three faces of the ball's cut on its sharp rim pinned as
turned (about 95 degrees, with or without either mend) as an open finding of the mesher. They
were the measure's: each centroid lies about 1.7 mm inside the box's face, where the field takes
the box's slope, while each face is 14 degrees from the cut's. Judged at the cut they are right
(`a_box_less_a_ball_at_16_has_no_turned_face_on_its_rim`; turned over, each is found:
`inversa`'s `a_face_at_a_crease_is_judged_against_the_surface_it_lies_against`). Over the 52
meshes the crease rule lowers the count by 38 before the mend and by 18 after it (436 to 418).
**The 18 is a net** (measured by the lane's last fix round, 2026-12-05, after the second review,
with the slope at the centroid alone taken at the whole mesh's step): 38 faces left the count
and 20 joined it. Of the 38, 33 are judged right and 5 went to not judged; those 5 are folded
against their neighbours (the fidelity skeleton's mesh 14, triangles 348, 351, 412 and 415, and
the runestone's mesh 3, triangle 1041: each faces away from its 1-ring's normal), so they are
still counted, as not judged, not passed. Of the 20 that joined, some are probably called turned
wrongly by the crease rule (the skeleton's mesh 20, triangles 46, 47, 54 and 55: each agrees with
its 1-ring, and the slope at each corner is on its front side); the second review found these.
The crease rule leaves 16 faces not judged after the mend (15 before), all on the props. These
are limits of the measure, not the mesher's: a fold the rule cannot place it does not judge, and
at some creases it may call a right face turned.
**By winding** a closed piece is judged by its depth (how many other closed pieces hold it), so
a hollow's inner sheet is wound into the hollow and is right; before, all of it was called
turned (an ellipsoid's shell at 32: 6,192 of 14,064). **That a piece held by another is a
hollow is an assumption, and the caller states it** (`inversa::Nested`): it holds for a mesh
of one field, where every sheet is a crossing of that field (`Nested::Hollow`, what the
sculpt's callers pass), and not for a mesh of separate parts, one inside another, each wound
outward (an eye in a head): read as a hollow, every face of the inner part is called turned (a
ball of radius 0.1 inside one of 0.5: all of the inner ball's). Where it is not known
(`Nested::Unknown`, for a mesh with no field behind it) a closed piece held by another is not
judged, and its faces are counted as not judged
(`a_part_inside_another_is_not_judged_unless_the_caller_says_it_is_a_hollow`).

After the mend: no turned face at the full detail of any of the five bodies, and 418 in all, 16
not judged (`every_body_at_full_detail_has_no_turned_face`, with a ceiling for each sculpt in
`TURNED_LEFT`). The third cause is mended only by sampling finer where the sheets are close,
which the mesher does not yet do.

**7.12. A section with a front, a back, a place and its own squareness** (2026-12-05). Each
station may also give its half depth **behind** `B⁻_j` (the half depth of 7.1 is then the front's,
`B⁺_j`, toward `w`), where its **middle** sits off the bone, `o_j = (o_u, o_v)` metres toward `s`
and toward `w`, and its own squareness `p_j ∈ [2, 12]` (`caro::Form`). Each of `q⁺ = B⁺/A`,
`q⁻ = B⁻/A`, `o_u`, `o_v` and `p` is a 7.1 profile of its own (Hermite pieces, harmonic-mean
slopes, level at the ends), so each runs one way on a piece and stays between its end values; `p`
is also held to `[2, 12]`, which changes nothing in exact arithmetic. A bone whose every station
has `B⁻ = B⁺`, no offset and the bone's squareness is **plain** and takes 7.3's path bit for bit.
Write `U = u − o_u(t)`, `V = v − o_v(t)`, `B = B⁺` where `V ≥ 0` and `B⁻` where `V < 0`, and

`w_t(y) = N_p(t)(U / A, V / B)`, `m = min(A, B⁺, B⁻)`,

and use `w` for 7.3's `n_τ`, this `m` for 7.3's, with everything else of 7.3 as it stands (the
held gauge, the tilted caps with `σ = m A′ / A`, `c`, `F = max(ψ / L, c)`). Let, on each piece
`j`, `g_j ≥ |m′|` (at most the greatest of `|A′|`, `|B⁺′|` and `|B⁻′|`), `k_j ≥ A max(|q⁺′|,
|q⁻′|)`, `o′_j ≥ |o′|`, `π_j ≥ |p′|`, `p_lo ≥ 2` the least of `p` on it, and

`D_j = 3g_j/2 + 4k_j + o′_j + 4 A_max π_j / (e p_lo²)`, `L = max_j √(1 + D_j²)` (and the caps' as in 7.3),

`R` at least, on each piece, the greatest `|o| + A √(1 + max(q⁺, q⁻)²)` (`|o| + A max(1, q⁺, q⁻)`
where `p = 2` all along), and at each end `κ` times the end's reach plus the end's `|o|`. **Then
7.3 (1), (2) and (3) hold as stated**, for every allowed form: front and back of any sizes, any
offset within `OFFSET` (5 m), any squareness at each station. (A middle that moves faster than
`OFFSET_SLOPE`, 20 m a metre, between two neighbouring stations is refused,
`section_offset_slope`: the move is a term of `L` itself, and an offset swinging metres over
millimetres gave `L` in the thousands and a field of about 1e-9 m near the bone, below what `f32`
holds. The proof needs no such limit; the field it would give means nothing. **A known limit:**
the other terms of `L` have no ceiling, as a plain bone's had none before 7.12. A size or a
squareness that steps between two stations a thousandth of a short bone apart still gives `L`
in the millions (6.7e6 among the hard bones of `a_formed_bones_sign_at_its_stations_is_its_recipes`).
There the field near the bone is about 1e-10 m, and its sign at a station may read wrong by
that much, which the test counts apart from real mismatches and does not fail on.)

*Proof.* (7.2 about the middle.) For `V ≥ 0`, `w` is the norm `N_p` of a linear map of `y − o`
whose least stretch is `min(A, B⁺)`, so it changes by at most `|y − y′| / min(A, B⁺)` there, and
likewise for `V < 0` with `B⁻`. At `V = 0` both halves read `|U| / A`: `w` is continuous, and a
segment that crosses `V = 0` splits at the crossing into a piece in each closed half, so
`|w(y) − w(y′)| ≤ |y − y′| / m` everywhere. `w` is of degree one in `y − o` (each half is, and a
ray from the middle stays in one half), so the section `w ≤ 1` holds the disc of radius `m`
about the middle and lies in the box `|U| ≤ A`, `−B⁻ ≤ V ≤ B⁺`, within `A √(1 + max(q⁺, q⁻)²)`
of the middle (within `A max(1, q⁺, q⁻)` for `p = 2`: each half is half an ellipse).

(Along the bone, `w < 3`.) Where `ψ` has a gradient and `n = w < 3`, with `ũ = U/A`, `ṽ = V/B`
and `N = N_p`:

`∂w/∂t = −w Λ − (N_ũ o_u′ / A + N_ṽ o_v′ / B) + (∂N/∂p) p′`, `Λ = ω_u α + ω_v β`,

where `α = A′/A`, `β = B′/B` of the side `V` is on, and `ω_u = ũ N_ũ / N`, `ω_v = ṽ N_ṽ / N` are
at least 0 and add to one (Euler, as in 7.3). So

`∂ψ/∂t = h′ w (m′ − m Λ) + m′ (h − 1 − h′ w) − m h′ (N_ũ o_u′ / A + N_ṽ o_v′ / B) + m h′ (∂N/∂p) p′`.

- `|m′ − m Λ| ≤ 2k`. Where `m = A` (so `A ≤ B` and `q ≥ 1` of `V`'s side): `ω_v A (α − β) =
  −ω_v A q′ / q`, at most `k`. Where `m = B` of `V`'s side: `ω_u B (β − α) = ω_u A q′`, at most
  `k`. Where `m` is the other side's half depth `B̄` (`B̄ ≤ B`, so `q̄ ≤ q`):
  `m′ − m Λ = ω_u B̄ (β̄ − α) + ω_v B̄ (β̄ − β) = ω_u A q̄′ + ω_v (A q̄′ − A q̄ q′ / q)`, at most
  `A |q̄′| + ω_v A |q′| ≤ 2k`. Where two of the three are equal over an interval their slopes
  are equal and either line applies; where they cross (finitely often on a piece: they are
  cubics) `ψ` may have no gradient, on planes `t = const` that fill no volume. With `h′ w ≤ 2`
  (7.3) the first term is at most `4k`: the old one-sided case gave `2k`, and this is the only
  place the bound doubles. **`4k` is safe and may be loose; whether `2k` suffices is not
  settled** (2026-12-06). No test holds the doubling: with `4k` charged as `2k` every test of
  the lane passes, the probes at the schema's limits among them, and so does a search aimed at
  the doubled case (3,000 bones of one breadth or a shrinking one, front and back depths
  crossing with opposite slopes, squareness 2 to 12, 400 pairs each, most of them along the bone
  near the plane where front meets back): its worst `|Δψ| / (L d)` read 0.99973 with `2k` and
  0.99964 with `4k`. Where the case bites (`m = B̄`, `q̄ ≈ q`, `q̄′ ≈ −q′`, `ω_v ≈ 1`), `g` is
  also about `k` or more (`|B⁺′| + |B⁻′| ≥ |B⁺′ − B⁻′| ≈ 2A|q′|`), so `3g/2` already pays
  for much of the second `2k`. That is an observation, not a proof, and the code keeps `4k`.
- The second term is at most `3g/2`, as in 7.3.
- The offset's term: `m ≤ A` and `m ≤ B`, `0 ≤ h′ ≤ 1`, so it is at most
  `|N_ũ| |o_u′| + |N_ṽ| |o_v′| ≤ |∇N|₂ |o′|`. The gradient of a norm has dual norm 1, and the
  dual of `N_p` is the `p/(p − 1)`-norm, which for `p ≥ 2` is at least the length; so
  `|∇N|₂ ≤ 1` and the term is at most `|o′|`.
- The squareness's term: with `x_i = |z_i| / N` (so `Σ x_i^p = 1`),
  `∂ ln N / ∂p = (1/p) Σ x_i^p ln x_i`, and `x^p |ln x| ≤ 1/(e p)` on `[0, 1]`; so
  `|∂N/∂p| ≤ 2 N / (e p²)` (the entropy bound gives `N ln 2 / p²`, a little less), and with
  `h′ w ≤ 2` and `m ≤ A` the term is at most `4 A |p′| / (e p²)`. A clamp of `p` at 2 or 12 only
  sets `p′` to 0.

Across the bone `|∇_y ψ| = m h′ |∇_y w| ≤ 1`, square to the along part: `|∇ψ| ≤ √(1 + D_j²)`.
(`w ≥ 3` along the bone: `ψ = 3m/2`, slope at most `3g/2`. Past an end: `A`, `B±`, `o` and `p`
are the end's; 7.3's proof of the tilted cap used only `|∇_y n_τ| ≤ 1/m`, which holds about the
middle.) `ψ` is continuous (at `V = 0`, at the stations, where `p` is held, at the ends) and
Lipschitz near every point, so the lemma gives (1), and (2) follows as in 7.3. (3): a point of a
section lies within the reach of its middle and so within `R` of the axis; a point of a cap
within `κ` times the end's reach of the end's middle (7.3's argument about the middle), so
within the end's `κ M + |o|` of the axis's end. `w` grows along every ray from the middle, so
`n = 1` is `K`'s surface, and the rest of (3) is 7.3's. ∎

**What changes in 7.3 (4).** Near the bone (`n ≤ 2`) as stated, with `M` measured from the
middle. Far from it the disc of radius `m(P)` that `K` holds is about `P + o(P)`, not `P`: so
`F ≥ s − (R + |o|_max − m_min)` outside. 7.5 (4) and 7.9's widening use only the near bound and
`F ≥ m / L` beyond `n = 2`, which stand.

**Front meets back.** At `V = 0`, `∂N/∂ṽ = |ṽ|^{p−1} N^{1−p} = 0` for `p > 1`, so `w` has a
continuous slope across the plane where the front's half depth meets the back's (save on the
middle's line, where `w` is 0): the two halves of a section meet with one tangent, and nothing
is folded there. Where `m` passes from one of the three half sizes to another its slope breaks
along the bone, as 7.3's did between two.

**In `f32`.** The new path subtracts the offset (two roundings) and takes the gauge by powers at
each point's own `p`, as a bone of uncommon squareness already did; `W` takes `R`, which now
holds `|o|`. Held by test against the reference in `f64`, like the rest of 7: not counted line by
line.

**7.13. A divisor local to a bone's pieces** (2026-12-05). 7.3 divides the whole bone's `ψ` by
one `L`, the greatest any piece or cap asks: one steep step (a short piece where the size jumps)
weakens the field all along the bone, and where that bone is joined (7.5, 7.9) a weak field moves
the joined surface: a thigh whose size steps by 5 mm over its top 5 mm, jointed to a shin bent
by 60 degrees, took the step's `L` of 2.44 for 1.01 and the knee's girth grew by 2.6%; with the
divisor below, by 0.015% (`a_step_at_a_bones_top_leaves_the_girth_at_its_far_joint`; at a
straight knee 7.8's width is nothing and the girth did not move either way). So where the greatest `√(1 + D_j²)` or cap's need is more than
`caro::LOCAL_FROM` (1.25) times the least of the pieces', the bone takes

`F = max(ψ · r(τ), c)`,

with `r` linear between **knots** along `[t₀, t_J]` (each piece cut into at most a few segments,
`caro::MAX_KNOTS` in all) and level past the ends at its end knot. Let `P_j = (3/2) A_max
min(1, q⁺_max, q⁻_max)`, at least `|ψ|` on piece `j` and past its end (`ψ ∈ [−m, 3m/2]`). **If
every segment, of top `ρ` (the greater of its two knots), length `h` and rise `Δ`, has `ρ > 0`
and `ρ² + (ρ D_j + P_j |Δ| / h)² ≤ 1`, and each end knot times its cap's need (7.3) is at most 1,
then `F` is 1-Lipschitz**, has the sign of `ψ` and so 7.3 (3)'s properties, and 7.3 (4) and
7.5 (4) hold with `L` read as one over the least knot.

*Proof.* Between the ends, where `ψ` has a gradient, `∇(ψ r) = r ∇ψ + ψ r′ e`. Across, it is
`r ∇_y ψ`, at most `r`; along, at most `r D_j + P_j |r′|` (7.3, 7.12: `|∂ψ/∂t| ≤ D_j`, also where
`n ≥ 3`). So `|∇(ψ r)|² ≤ r² + (r D_j + P_j |r′|)²`, which grows with `r`; on a segment `r ≤ ρ`
and `|r′| = |Δ| / h`, so it is at most 1. Past an end `r` is the end knot and `|∇ψ|` at most the
cap's need. `ψ r` is continuous (`r` is, knots being shared between neighbouring segments and
pieces) and Lipschitz near every point; the lemma of 7.3 gives 1-Lipschitz, and the greater
with `c` keeps it. `r > 0`, so `ψ r` has `ψ`'s sign and zeros. Outside, `ψ ≥ 0` and
`ψ r ≥ ψ · r_min`, which is what (4), 7.5 (4) and 7.9's widening read through `L = 1 / r_min`. ∎

The code finds the knots by two sweeps of the closed-form greatest top a segment allows given
its other end (`caro::rise_to`, toward `(1 − 10⁻⁶)²`), rounds them down to `f32`, and **checks
the inequality again in `f64` on the stored knots** with `10⁻⁹` to spare; where the check fails
the bone keeps one divisor. So the proof rests on the check, not on the sweeps. Not counted: the
`f32` rounding of `r`'s interpolation (a few units in the last place of `ψ`, inside the slack of
7.6's `σ`), held by the same tests as the rest.

**Held by test.** `every_part_changes_no_faster_than_its_bound` gives half its bones forms (in a
quarter of those only the middle, only the back or only the squareness changes along the bone,
so that each term of `D` is the one that counts somewhere): over a million pairs a formed bone's
`ψ` reached 0.99985 of its `L`, and with the offset's or the squareness's term left out of `D`
the test fails. `ranges_hold_every_value_of_formed_bodies` samples 7.6's range over 12,000 balls
of bodies whose bones mostly carry forms; with a section's `m` taken without its back it fails.
Measured there, a range (its top under the held level) is a median 3.3 times the spread of
forty-one values sampled in its ball, and 1.06 times the ball's width. Of the five test bodies,
the three whose bones have a piece asking over 1.25 times another mesh differently with 7.13;
with it off all five read the bytes they read before 7.12 (`the_same_bytes_every_time`).

**What 7.3 to 7.6 do not say.**

- The field is no distance: it reads short by `L ρ` near a flat bone and by `R − m` far out,
  and inside it may read as shallow as the capsule. That costs samples, not soundness.
- The surface is exactly the sections and the caps in exact arithmetic; in `f32` it lies within
  `L ρ σ` of them. How smooth it is between pieces is not stated: `A` and `q` have continuous
  slopes, so the surface along a bone does, and a cap meets its end with a continuous slope
  (a level end's cap starts level, a sloped end's is tilted to its slope: 7.3). How smooth the
  joined surface is, beyond what section 5 and 7.9 say of the join, is not stated either.
- The bulge is bounded, not removed, at a bend. With 7.5's one width a straight joint bulges as
  much as a bend (7.5 (4)); 7.8's width removes the ring at a straight joint (measured, not
  proved to be nothing) and keeps `K/4` at a bend.
- The field is continuous, not smooth. Its slope breaks where
  `m` changes from `A` to `B`, and where the capsule takes over from `ψ / L`; the last can lie
  within `K` of a surface (just outside the widest station of a bone whose `L > 1`), so a join
  that acts there can carry a small break of slope into the joined surface. Skinning by
  projection onto the fields' levels (R9-A3) needs smooth fields: this one is not yet.
- The cull asks every part's capsule at every sample; it is exact, not cheap. A block that asks
  `c_i(o) ≤ ε + r` once and passes its list to its samples is.

**7.14. The field proved over a box, as an instrument** (built 2026-12-05 on the proof lane,
brought to the main line 2026-12-06). Two modules: `specula-core`'s `intervallum` and
`specula-model`'s `certa`. **No mesher uses them**: meshing from the proof is parked by the owner,
and the code that made triangles from it is not on this line. Sources: research round eleven
(`docs/research/library/R11-certified-meshing-sources.md`).

- *Intervals* (`intervallum`). Each operation computes its two ends in plain `f64`, rounded to
  nearest, then steps the low end one float down (`next_down`) and the high end one float up
  (`next_up`). One step covers one rounding, so the result holds the exact real result over
  every real its operands hold. No rounding mode is changed, nothing is fused, nothing
  transcendental is offered; `sqrt` is IEEE's correctly rounded root. An undefined end or a
  division by an interval holding zero gives the whole line, never a wrong answer.
- *What is proved* (`certa`). For a round cone, a smooth join of two children (5.1) and a rigid
  placement, about **the exact field of the stored `f32` parameters**, and a closed box `X`:
  every value of the field in `X` lies in the value interval; every gradient, where the field
  is differentiable, lies in the gradient box; and the sculpt's own `f32` value at every `f32`
  point of `X` lies in a third interval. From the gradient box, by 2.4, 5.3 and Rademacher's
  theorem, `f(y) − f(x)` lies in `G · (y − x)` for any two points of `X`. A `Limb` is one to
  four cones joined in order.
- *A box's classes* (`certa::Class`). **Empty** and **Solid**: the exact and the sculpt's values
  both above, or both below, zero all over the box; no surface. **Skin**: the exact field has no
  surface there, the sculpt's `f32` field may. **OneSheet**: any two gradients in the box are
  within a stated angle; the surface there is one sheet. **Graph**: one fixed direction along
  which the field rises strictly; the surface is a graph along it, perhaps in several pieces,
  with no bound on how its normals spread. **Web**: every link is far from zero and the join's
  own surface between them is a graph, as Graph. **TwoParts**: the whole fails but each link
  alone is absent or one sheet; if a join may blend there, nothing is proved of the blend.
  **Unproved**: none of these.
- *What is not claimed*: that the intervals are tight (measured, `certa::tightness`); anything
  of the sculpt's field but its value; anything of `caro`'s bones. `certa::descend` walks an
  octree in a fixed order and counts its evaluations, each charged before it runs, under a cap.

**7.15. The body's field enclosed** (derived 2026-12-06; **build items 1 to 5 are built**, items 6 to 11 are not: the
derived numbers enclosed (`specula-model` `inclusio`, `Derived`), I5 to I7 on `Iv`
(`specula-core` `intervallum::potentia`), I4 (`inclusio::join`), a part's enclosure (R1 to R13,
`inclusio/pars.rs`, `Parts`) and the body's (R14 to R19, `inclusio/totum.rs`, `Body`); nothing
outside their tests calls them, and the instruments still read caro's `f32` field with its
counted slack). The outline
instruments (`crates/specula-model/src/nervus/ambitus.rs` and `nervus/cujus.rs`; NERVUS.md, "The
outline read from the field") rest on one input that is counted, not proved: caro's slack
`σ(x) = 2⁻¹⁴ (|x|₁ + W)` (7.6, "In `f32`"), which a reviewer measured at about 5,000 times the error
it covers, and which sets their floor (about 1 mm on a thigh). This section derives a proved
replacement. It is the engine's own; it relies on IEEE 754 (`+ − × ÷ √` rounded to nearest) and on
`intervallum`'s one-step-outward lemma (7.14), nothing else. A step marked **NOT PROVED** is not.
Corrected after its first review (corrections T1 to T14), which found the lemmas and rows right
as mathematics and the text's claims and tests in need of the changes below.

*What a reading certifies after this work.* A certified reading means, exactly: **the body whose
field is `E` (the real-number value of caro's formulas on its stored numbers, defined below) has
this breadth, depth or tape within these bounds at this station, given B and the proofs of 7.3 to
7.13 (reviewed, not machine-checked), on IEEE hardware.** It says nothing proved about `F`'s zero
set or the drawn mesh, which agree with it to the mesher's tolerance, uncertified. The drawn mesh,
and everything that reads `F`, are a different object: `F` has no Lipschitz bound and no
continuity, so between two points read it may cross zero any number of times, and a per-point
`|F − E|` (`σ*` below) does not carry a statement to `F`'s zero set; only a uniform bound (the old
slack, counted) could, and the mesh has the mesher's own error besides (`|F|` at vertices of order
`1e-4` m today). The old instruments were already about the exact field (`F` read as its proxy),
so the meaning does not change; this work removes the counted slack (G1 becomes proved at the
points read).

*B was always assumed and is now explicit.* B (the build's bounds, B1 to B5 below, each with its
place in `caro.rs`) is what makes `E` a 1-Lipschitz bound. The old instruments rested on it too,
unstated (`ambitus.rs:8-15` names only the slack). This work does not trade the slack for B: it
leaves B as it always was and makes it explicit; build item 7 checks it at build, before the
instruments switch, after which a reading carries the statement above without "given B". B is far
smaller and more checkable than the slack: a finite set of inequalities per body, checked once at
build, against a for-all-`x` rounding claim.

*Withdrawn.* An earlier draft said that where a span's `f32` difference is inexact, `F` steps at
that station. The review refuted it: `locate` (`caro.rs:385`) computes `fl(τ − t_i)` with the same
operation that made the span (`:757`), so at `τ = t_{i+1}` it gets `f = span/span = 1` exactly, and
`hermite(c, 1) = c[1] = hermite(c′, 0)`; rounding is monotone, so `f ≤ 1` on the piece. There is no
step: `F` departs from `E` *continuously* near a station's end, by at most about
`|dA/dt| · ulp(span)/2`, about `1.5e-8` m for `|A′| ≈ 1` and a span of 0.3 m, entering `ψ` at
order 1. Nothing that reads `F` relies on its continuity.

*An `ENTIRE` or unbounded enclosure* (a division by an interval holding 0, an infinite end) reads
as **"not proved"** at that point, never as a side. *Cost* (measured by review 2 on items 4 and 5,
the median man and woman, 2,000 points near the parts, test profile at opt-level 2): `Body::value`
(culled) **87 to 249 µs a reading**, `Body::whole` **330 to 457 µs**, against **1.3 µs** for
caro's `f32` value (70 to 350 times); **a station of 400,000 readings takes 35 to 100 s culled**
(130 to 180 s whole). This replaces review 1's estimate (5 to 20 µs a reading, 2 to 8 s a
station), which was wrong by an order. The causes: I7 at a non-dyadic squareness (every
one-square bone of homo's people has a solved `p`, such as 2.718551) costs **28 to 34 µs a gauge
call** (1.7 to 2.0 µs at `p = 4.5`), because `root` starts its bracket at the `dmath` guess and
steps 1, 2, 4 … ulps, each step a full chain of I5, about six steps an end; and the cull computes
every part's capsule term (46 to 86 µs a reading over 21 parts) before the four or so it keeps
are read again. **After the cost slice's first part (item 9, the root's search; 2026-12-06, this
machine, the test profile, 2,000 points near the parts by the test
`a_reading_of_the_median_bodies_is_within_its_budget`):** a gauge call 5.3 to 5.5 µs at
`p = 2.718551` (20.5 µs before, by the same test) and 0.8 µs at `p = 4.5` (1.15 µs before);
`value` **41 to 48 µs a reading** (71 to 78 before), `whole` **93 to 100 µs** (213 to 216
before); a station of 400,000 readings about **16 to 19 s culled** (29 to 31 s before, on the
same test's numbers; review 2's probe read higher) and 37 to 40 s whole. **The 20 µs target is not
met.** Where a culled reading's time goes now is an estimate, from a probe that is not in the
repository and that no test repeats: the cull's 21 capsule terms about 20 µs (about 1 µs each, R14's expression in the part's frame, unchanged), the 3.5 to
3.8 parts it keeps about 15 µs, the seams' widths and the join the rest. The cull is left as R14
states it: no bound cheaper than `c_i` itself is derived in this text (a bound from a part's
stored box needs its own row first), so cutting it is not this slice's to do.

*Two goals.* **(G1)** At a point `x` an instrument reads: a proved enclosure `[E(x)]` of the exact
field, hence a proved bound on `|F(x) − E(x)|`, `F` caro's `f32` value. Proved at the points read,
not for every `x`. **(G2)** Over a box: the value and the slope of `E` (what `certa` does for
cones), for cells. The instruments need G1 only; G2 is a later step and is not derived here.

**What is enclosed.** caro stores two kinds of number. *Parameters* are the given numbers and the
build's safe bounds, which 7.3 to 7.13 take as they are: a bone's head `a`, tail and the side
vector `frame_of` chose (`caro.rs:557-570`); its stations `t_j` (metres, `f32`); each Hermite
piece's four coefficients of `A`, `q`, `q⁻`, the offsets and `p` (`caro.rs:750-765`); a bone's one
squareness `p`; `L` (`lip`), `R` (`radius`), the caps' `σ`, 7.13's knots; a swell's origin, `inv`
(its half axes are `1/inv`, as `caro.rs:1014` says), `least`, `most`; a seam's centre, `half`,
`radius`, `width`, `soft`; `K` (`smooth`), `T` (`keep`). The chosen side and the point-bone
decision (`length ≥ LEAST_LENGTH`, tested on the `f64` length, `caro.rs:560`, `:569`) are stored
parameters too (build item 1 keeps both). *Derived numbers* are those the proofs
define as exact functions of parameters, which the code rounds:

- the frame: `e = (b − a)/|b − a|` (+Y for a point bone), `s` the chosen side less its part
  along `e`, over its length, `w = e × s`: exactly orthonormal (the code: `f64`, rounded to
  `f32`, `caro.rs:888`, `:1019`);
- a piece's span `t_{j+1} − t_j` (the code: its `f32` difference, `caro.rs:757`);
- the gauge's exponent `1/p` (the code: `1.0 / p` in `f32`, `caro.rs:336`, `:882`);
- a cap's `1 + σ²` (the code: `cap_one`, rounded, `caro.rs:840`);
- a seam's normal `ν/|ν|` of the stored `ν` (stored of length `1 ± a few u`, `caro.rs:1361`);
- the culls: `E` joins **every** part and **every** seam of a group (the code: parts with
  `c ≤ reach`, `caro.rs:1619`; seams whose ball holds `x`, `caro.rs:1273`).

**`E` is the real-number value of these formulas, every parameter exact, every derived number
exact.** For a bone part, `l = (t, u, v)` the point in the exact frame about `a`; `g(t) = t −
clamp(t, t₀, t_J)`; `c = √(g(t)² + u² + v²) − R`; `τ = clamp(t, t₀, t_J)`; the piece `i` the count
of stations `t₁ … t_{J−1}` strictly below `τ`; `f = clamp((τ − t_i)/(t_{i+1} − t_i), 0, 1)`, and
on a bone of one station (no `t_1`) `f = 0` with the piece's constant values (as the code,
`caro.rs:381-383`, `:392-393`, `:404-405`); `A`,
`B⁺`, `B⁻`, `o_u`, `o_v` the Hermite pieces at `f` (`B⁺ = B⁻ = qA`, `o = 0` on a plain bone) and
`p` the bone's or `clamp(H_p(f), 2, 12)`; `m` the least half size; `N = N_p(|u − o_u|/A,
|v − o_v|/B^±)`, `B⁺` where `v ≥ o_v`, with `N_p(α, β) = (α^p + β^p)^{1/p}`; `ε_e = g(t)/m`;
`n = √((1 + σ²) ε_e² + N²) − σ |ε_e|`, `σ` the tail's cap where `t > t_J`, else the head's;
`ψ = m (h(n) − 1)`, `h` 7.3's eased hold; the part's value `max(ψ/L, c)`, or `max(ψ r(τ), c)` with
7.13's `r` (segment `k = min(⌊f s⌋, s − 1)` of the piece's `s`, `w = f s − k`, `r_k + w (r_{k+1} −
r_k)`). A swell: `max(least (|l ⊙ inv| − 1), |l| − most)`. The body: with no seam,
`E = J_K(F₁ … F_n) ∧ T`; with seams, each group's width `W_g = K` where it has no seam, else
`J_{K/8}(K, (K_j + Λ φ(d_j))_{j ∈ g}) ∨ 0` (7.8: `d_j` the distance to seam `j`'s disc, `φ` the
softening, `Λ = 1/2`), `G = J_K((J_{W_g}(F_i : i ∈ g))_g)` and `E = (G ∧ T)/(1 + Λ/2)`; `J` is
7.9's join.

**E0. `E` is the field 7.3 to 7.13 describe for these parameters, so it is 1-Lipschitz, and
`|E(x)|` is at most the distance from `x` to `E`'s zero set, which is "the body", provided the
build's bounds hold (B below).**
*Proof.* Each derived number in `E` is the exact quantity the proofs assume (an orthonormal frame,
the span the pieces run over, the exponent `1/p` of 7.2's norm, the cap's `1 + σ²`, a unit
normal for 7.8's disc), and the culls are not taken (7.6 and 7.9 (6) say they change nothing). What
the proofs ask beyond that are inequalities of the stored bounds (`L` at least each piece's and
cap's need, 7.13's knots under theirs, `R` at least every reach, `least` and `most` round the
swell's axes, the profile positive): B. ∎ **PROVED given B; B is NOT PROVED** (below) until
build item 7 checks it.

`F` departs from `E` by every `f32` rounding, by the derived numbers' roundings (the frame moves a
point by a few `u` of `|x − a|`; near a station's end `F` departs from `E` continuously, by at most
about `|dA/dt| · ulp(span)/2`, since the same rounding in `τ − t_i` and in the span gives `f = 1`
exactly at the station; `fl(1/p)` moves `N` by
at most `u ln 2 / p` of itself), by `dmath::pow`'s error, and by the culls, were 7.6's `f32` claim
false. All of it lies in `|F − E|`; none of it needs counting when that is read a posteriori.

**A priori or a posteriori: a posteriori.** A bound proved in advance for every `x` would have to
(1) prove `dmath::pow`'s error (below: it is measured, not proved); (2) handle errors that are not
linear in `u`: the seam's `ρ = √(|x − c|² − z²)` loses about `√u |x − c|` in `f32` near the
seam's axis, and the cap's `√((1 + σ²) ε² + N²) − σ |ε|` cancels; (3) follow every place the `f32`
code may take a different branch than the exact formula (the piece, front or back, the end, 7.13's
segment, 7.9's support `s*`, the seam's ball, the part cull), each with a
modulus of continuity; (4) hold at the worst point, so be loose everywhere else (the slack is that
bound, counted, and 5,000 times the error); (5) be redone at every change of the code. Read a
posteriori, the proof is the inclusion property of each operation and the seven lemmas below; it
asks nothing of what the `f32` code did, adapts to each point, and costs one more evaluation a
point. **Decided: at each point read, `E` is evaluated in outward-rounded `f64` intervals, giving
`[E(x)] = [E_lo, E_hi] ∋ E(x)`.** G1 is then `σ*(x) = max(F − E_lo, E_hi − F)`, rounded up. **The
instruments should read `[E]` itself, not `F` with `σ*`**: certified inside where `E_hi < 0`,
outside where `E_lo > 0`, a free ball of radius the distance from 0 to `[E]` (E0); `F` is needed
only by what uses `F`'s value. The interval path takes an `f64` point as well as an `f32` one.
**What such a reading means** is the statement at the top of this section: about `E`'s body,
given B and the proofs of 7.3 to 7.13; not about `F` or the mesh, since a per-point `σ*` carries
nothing to `F`'s zero set. The old instruments rested on B too, unstated.

**The lemmas of the enclosure.**

- **I1 (the operations).** `intervallum`: each operation's interval holds its exact result over
  its operands, and the `f64` evaluation of the same expression at any point of them (7.14).
  **PROVED** there.
- **I2 (branches).** If `E(x) = B_j(x)` for `j = sel(x)`, `S` holds every `j` the selector's
  enclosed argument allows, and `[B_j] ∋ B_j(x)` for each `j` in `S`, then `E(x)` lies in the hull
  of the `[B_j]`. *Proof:* `sel(x) ∈ S`. ∎ No continuity is used, and nothing of which branch the
  `f32` code took; continuity only keeps the hull thin. **PROVED.**
- **I3 (monotone pieces).** A function non-decreasing (or non-increasing) in each argument takes
  its range over a box at two corners; enclosing its value at those two points by I1 encloses the
  range. Used for `g(t) = (t − t₀) ∧ 0 + (t − t_J) ∨ 0` (non-decreasing; it avoids the interval
  of `t` meeting itself), `clamp`, `h` (slopes 1, `3 − n` ∈ [0, 1], 0), `φ`, `N_p` (I7) and `J`
  (I4). **PROVED.**
- **I4 (the join, by its two programmes).** For shares `w` (`w_i ≥ 0`, `Σ w_i = 1`) let
  `P(w) = Σ w_i a_i − (k/2)(1 − Σ w_i²)`, so `J_k(a) = min_w P(w)` (7.9), and for a real `λ` let
  `D(λ) = λ − k/2 − Σ ((λ − a_i)⁺)² / (2k)`. Then **`D(λ) ≤ J_k(a) ≤ P(w)` for every `λ` and every
  `w`**, with equality at 7.9 (7)'s `λ*` and `w*`; and **`J_k` is non-decreasing in each `a_i` and
  non-increasing in `k ≥ 0`** (`J₀ = min a`). *Proof.* With `Σ w_i = 1`,
  `P(w) − D(λ) = Σ_i [w_i (a_i − λ) + (k/2) w_i² + ((λ − a_i)⁺)²/(2k)]`. For `λ ≤ a_i` each of
  the three terms is at least 0; for `λ > a_i` the term is `(k/2)(w_i − (λ − a_i)/k)² ≥ 0`. At
  `λ*`, `w*_i = (λ* − a_i)⁺/k` makes every term 0. Each `P(w)` is non-decreasing in `a_i`
  (`w_i ≥ 0`) and non-increasing in `k` (`Σ w_i² ≤ 1`); a least keeps both. ∎ *The enclosure*,
  for intervals `[a_i]` and `[k]` with `k_lo ≥ 0`, **always the better of both bounds at each
  end, with no case analysis**: high `= min(↑P(w̃), min a_hi)`, low
  `= max(↓D(λ̃), ↓(min a_lo − (k_hi/2)(1 − 1/n)))`, `n` the number joined after the cull (both
  bounds at each end are always valid: `min a_hi` is the least's share alone, and the second low
  end is 7.9 (4)). `D` is taken at `a_lo` and `k_hi`, `P` at `a_hi` and `k_lo`. `λ̃` is any finite
  `f64` (7.9 (7) computed in `f64` serves; its error costs only about `s*(λ̃ − λ*)²/(2k)`); if it is
  not finite (an `a_lo = −∞` from an `ENTIRE` part can make 7.9 (7) give NaN), the fallbacks alone
  are used. Two `λ̃` are recommended, one from `(a_lo, k_hi)` for `D` and one from `(a_hi, k_lo)`
  for the shares; one serves, at the cost of the second-order gap at the other end.
  `w̃_i = t_i / Σ t_j` with `t_i = (λ̃ − a_hi,i)⁺`: exact shares, whatever rounding `λ̃` had; the
  `t_i` may be plain non-negative `f64` numbers (any non-negative values give exact shares once
  divided by their exact sum), and `P(w̃)` is enclosed by I1. Where `k = [0, 0]` the low end is
  `min a_lo`; where `Σ t_j` may be 0 (`Iv::div` gives `ENTIRE`), the high end is `min a_hi`. So it
  never fails. Its width is at most the widest `[a_i]` plus `(1 − 1/n)` half the width
  of `[k]` (7.9 (3)), plus the two programmes' gaps at `λ̃` and `w̃` and the roundings.
  **PROVED**; the width, as stated.
- **I5 (powers).** For `x ≥ 0` (with `0^p = 0`; `ρ_lo = 0` is common: on the axis, and wherever
  `[u − o_u]` holds 0) and an `f64` `p ≥ 1` (its fraction has at most 52 bits): `p = ⌊p⌋ + Σ_{i ≤ 52} b_i 2⁻ⁱ` exactly, so
  `x^p = x^⌊p⌋ · Π_{b_i = 1} x^{2⁻ⁱ}`, each root by `i` square roots; every factor is at least 0
  (`intervallum`'s `sqrt(0) = 0`), so I1 encloses it, and an interval `x` by I3. **PROVED.**
- **I6 (roots by a bracket).** For `s ≥ 1` and `p ≥ 2`, `y = s^{1/p}`: an `f64` `y_lo` with
  `↑(y_lo^p) ≤ s_lo` and a `y_hi` with `↓(y_hi^p) ≥ s_hi` (by I5) hold it between them, as
  `y ↦ y^p` rises strictly on `y > 0`. The guess may come from anything (`dmath`'s `f64` exp and
  ln; their accuracy is never relied on), stepped outward until both tests pass; for `s ≤ 2`,
  `[1, ↑√2]` always holds. **PROVED.**
- **I7 (the gauge).** `N_p(α, β)` is non-decreasing in `α, β ≥ 0` and non-increasing in `p ≥ 1`.
  *Proof.* With `μ = α ∨ β > 0` and `ρ = (α ∧ β)/μ ≤ 1`, `N_p = μ (1 + ρ^p)^{1/p}` (and 0 where
  `μ = 0`); `ln(1 + ρ^p)` is at least 0 and non-increasing in `p`, so is its quotient by `p`; and
  each `z^p` rises with `z ≥ 0`. ∎ So over a box `N` lies in `[N_{p_hi}(α_lo, β_lo), N_{p_lo}(α_hi, β_hi)]`, each a point
  value `μ · I6(1 + I5(ρ))` with `ρ` by I1. For `p = 2, 4, 8` the code's root chains are the exact
  formula: I1 alone. **PROVED.** *Measured* (a throwaway probe, not committed: 20,000 draws of
  `r ∈ (0, 1]`, `p ∈ [2, 12]` in `f32`): the enclosure of `(1 + r^p)^{1/p}` at most `1.3e-14`
  wide relative (mean `5.1e-15`); `dmath`'s `f32` gauge within `8.1e-8` relative of it (about
  `1.4 u`); at most 8 bracket tests; 2.2 µs an enclosure against 0.13 µs for the `f32` gauge
  (release build, this machine).

**The operations, one by one** (`caro.rs` lines at `6041c56b`):

- **R1. The point in the part's frame.** `l = M (x − a)`, `M` exact. Code: `Part::local`,
  `:296-304`, the stored rounded frame. Enclosure: `M` once a part, from the stored head, tail and
  chosen side by I1; `x − a` and the dot products by I1. **PROVED.**
- **R2. The capsule.** `c = √(g(t)² + u² + v²) − R`. Code: `:308-313`. Enclosure: `g` by I3 at
  `t_lo` and `t_hi`; the rest by I1. **PROVED.**
- **R3. Where along: `τ`, the piece, `f`.** Code: `:323-324`, `Shaft::locate` `:376-386` (span
  stored, `:757`). Enclosure: `τ` by I3; every piece whose `[t_i, t_{i+1}]` meets `[τ]` by I2;
  `f` with the exact span by I1, then clamped; each candidate piece is carried through R4 to R12
  and the results hulled (I2 then applies once, at the part's value). **PROVED.**
- **R4. The profile.** Hermite pieces at `f`. Code: `hermite` `:427-434`, `sizes_at`
  `:390-397`, `forms_at` `:402-409`. Enclosure: the code's own expression by I1 (`f` is thin;
  its meeting itself costs about `|H′|` times its width). **PROVED.**
- **R5. The squareness at a point.** `clamp(H_p(f), 2, 12)`. Code: `:408`, `:336`. I1 and
  `clamp`. **PROVED.**
- **R6. The least half size.** `m = min(A, B)` or `min(A, B⁺, B⁻)`. Code: `:327`, `:333`. I1.
  **PROVED.**
- **R7. The offset, front or back.** `u − o_u`, `v − o_v`; `B⁺` or `B⁻` by the sign of
  `v − o_v`. Code: `:334-335`. Enclosure: I1; I2 over both depths where `[v − o_v]` holds 0. (The
  offset's slope enters only `L`: B.) **PROVED.**
- **R8. The gauge.** `N_p(|u′|/A, |v′|/B^±)`, exponent exactly `1/p`. Code: `gauge` `:438-460`:
  `p = 2` as `√(a² + b²)`; 4 and 8 as `w (1 + r⁴)^{1/4}` and `w (1 + r⁸)^{1/8}` by products and two
  or three `√` (`r` the lesser over the greater); any other `p` by `dmath::pow` twice (`:456`, with
  `fl(1/p)`). Enclosure: `p = 2` by I1 on `√(α² + β²)`; `p = 4` and `8` by their root chains **at
  I7's two corners** (point `α, β`), or with `r` narrowed to `[0, 1]`, never on intervals as
  written (there `r = min/max` divides by a `[w]` that holds 0 near the axis and gives `ENTIRE`);
  else I7. **PROVED.**
- **R9. Past an end, the cap.** `ε_e = g(t)/m`, `n = √((1 + σ²) ε_e² + N²) − σ |ε_e|`. Code:
  `:341-342` (`cap_one` stored, `:840`). Enclosure: `g` by I3; `1 + σ²` from the stored `σ` by
  I1; I2 over both ends where `[t]` holds `t_J` (there `ε_e` is about 0 and both give `N`).
  **PROVED.**
- **R10. The hold.** `h(n)`. Code: `eased` `:112-121`. I3 at `n_lo`, `n_hi` (each branch decided
  at a number), I1. **PROVED.**
- **R11. `ψ` and the divisor.** `m (h − 1)`, over `L` or times `r(τ)`. Code: `:343-348`,
  `Shaft::ratio` `:413-422`. Enclosure: I1; `r` by I2 over every segment `k` from `⌊↓(f_lo·s)⌋`
  to `min(⌊↑(f_hi·s)⌋, s − 1)`, each product rounded outward (rounded to nearest, an exact tie
  can miss a segment). **PROVED.**
- **R12. The part's value.** `max(ψ/L, c)`. Code: `:345-347`. I1. **PROVED.**
- **R13. A swell.** Code: `:350-353`. I1. **PROVED.**
- **R14. Which parts are joined.** `E` joins all. Code: `value` `:1612-1626` (`c ≤ reach`);
  `whole` `:1658-1666`. Enclosure: part `i` may be dropped where `↓c_i > ↑ε`, `ε = T + 3K/2` where
  the body has no group of two or more parts and `T + 7K/2` where it has (today a seam is the only
  thing that makes such a group, so the code keys on seams; 7.16's named groups are such groups
  with or without a seam, and keyed on seams this rule would give the unsound `T + 3K/2` for a
  seamless named group), by I1 from the stored `T` and `K`: 7.6's cull with 7.9's
  `ε`, exact in reals (not `reach`, whose margin is the slack's). **PROVED** by 7.6 and 7.9.
  (An option, not taken: review 1's own derivation gives `T + 3K` as enough with groups; it is
  not written here, so `7K/2` stays, to match 7.9.)
- **R15. A seam's distance.** `ν̂ = ν/|ν|`, `z = (x − c)·ν̂`, `ρ = √((|x − c|² − z²) ∨ 0)`,
  `d = √(((|z| − half)⁺)² + ((ρ − radius)⁺)²)`. Code: `Seam::at` `:1270-1279`. Enclosure: `ν̂`
  once a seam; I1, with `∨ 0` a clamp (exact `|x − c|² − z²` is at least 0 for a unit `ν̂`).
  Near the axis `ρ` is about `1e-8 |x − c|` wide, where `ρ < radius` and it is then cut.
  **PROVED.**
- **R16. The softening.** `K_j + Λ φ(d)`. Code: `:1282-1283`. I3. **PROVED.**
- **R17. A group's width.** `J_{K/8}(K, …) ∨ 0` over **every** seam of the group. Code:
  `widths` `:1522-1554` (only seams whose ball holds `x`, `:1273`). Enclosure: I4; no ball is
  asked, so its bound is not relied on (a group has at most 63 seams). **PROVED.**
- **R18. The joins.** `J_{W_g}` in each group, `J_K` across. Code: `blend` `:467-510`, `grouped`
  `:1559-1595`. Enclosure: I4, with `[W_g]` as `[k]`. **PROVED.**
- **R19. The hold and the divisor.** `(G ∧ T)/(1 + Λ/2)`, by 1 with no seam. Code: `joined`
  `:1600-1608`. I1 (1.25 is exact). **PROVED.**
- **B. The build's bounds** (lines at `6041c56b`). The inequalities 7.3 to 7.13 ask of the
  stored bounds, which the build computes in `f64` from the stored numbers and rounds the safe
  way. Not part of G1: B is what makes `E` a 1-Lipschitz bound (E0), on which the instruments'
  free balls rest, and B4 is needed for `E` to be defined at all. **B is checked against `E`'s
  numbers** (the exact span `[t_{j+1} − t_j]`, the exact `1 + σ²`), not `F`'s (`:841` uses the
  rounded `cap_one` today).
  - **B1.** `L` (`lip`) at least every piece's need (`need[j]`, `:816-824`) and every cap's need
    (`cap_need`, `:842-843`). The need is built from `g`, `k`, `|o′|` and the squareness term
    `4A p′ (1/e)/p²` (`:782-799`, `:819-823`, `INV_E` `:656`); `lip` at `:832`, with the
    `(1 + 1e-6)` margin and `up` at `:895`.
  - **B2.** 7.13's knots: each segment `hi² + (hi D + P rise)² ≤ 1`, and the end knots against
    `cap_need` (`local_table` `:921-984`, checked in `f64` with no rounding bound at `:963-975`).
  - **B3.** `R` (`radius`) at least every section's farthest point, every cap's `κM`, and the
    offsets (`:800-815`, `:847-855`, the `(1 + 1e-6)` margin, `up` at `:896`).
  - **B4.** The profile positive: `A`, `q`, `q⁻` > 0 on every piece (`:776`, through
    `value_span`'s `1e-12` margin, `:623`). `E` divides by `A`, `B±` and `m`.
  - **B5.** The swell's `least` at most its least half axis and `most` at least its greatest
    (`:1016-1018`); `1/inv` is taken in `f64` before `down` and `up`.
  - Nothing for seams: 7.8 needs `0 ≤ K(x) ≤ K` and a slope of at most `Λ`, which hold by
    construction (`J ≤ min`, `∨ 0`, `φ` 1-Lipschitz).

  **NOT PROVED**, what is unproved: every bound computed from a polynomial's extremes over
  `[0, 1]` takes the extremes from roots found in `f64` (`:585-589`, `:612-621`), and their
  roundings are not bounded; the `f64` divisions taken before `up` and `down` (B5's `1/inv`) are
  not bounded; B2's check has no rounding bound. What closes it: build item 7, at build, before
  the instruments switch.

**`dmath` on the path.** On the value path only `dmath::pow`, at `caro.rs:456`, for a squareness
other than 2, 4 and 8 and for every squareness read at a point. Its `f32` result is documented as
correctly rounded; for the two-argument `pow` that rests on 20,000 random samples against an
oracle and on a tolerance (`MIDPOINT_TOL + 4|t|` ulps, `crates/specula-core/src/dmath.rs:1229`)
whose `ln_f64` and `exp_f64` errors are measured, not proved (DETERMINISM.md, "Accuracy"). A bound
in advance would need it proved. **The interval path never calls `pow`** (I5 to I7 use `×` and
`√`; I6's guess may come from `dmath`, unrelied on), so `pow`'s error, and `fl(1/p)` as its
exponent, lie inside `|F − E|` as read. Nothing else of `dmath` is on the value path (`acos_f64`
gives a joint's width when the body is built: a parameter; the instruments' angles only choose
where to read).

**What it buys** (estimates, labelled; build item 11 measures them).
- *`[E]`'s width at a thigh point near 1 m*: of order `1e-14` m. The local coordinates carry a few
  last places of `|x − a|` (about `1e-15` m), the gauge `1.3e-14` of `N` (probe) times `m` (about
  `0.07` m), each join its widest input, each branch hull the field's change over its selector's
  width. Caro's slack there is `1.8e-4` m.
- *G1 at that point, for a reader of `F`*: `σ*` about `|F − E|`, `4e-8` m (review 1's `0.0002 σ`).
- *The floor* `2σ/slope` (NERVUS.md): about `1e-13` m read on `[E]`. (A floor read on `F` with
  `σ*` is not one any instrument can use: `σ*` is per point, and carries nothing between points.)
  It is under the band's least (`ambitus::BAND`, `1e-5` m). The floor is then the band's
  least and the ceiling of 400,000 readings: two readings a ray and NERVUS.md's count of rays with
  `σ = 0` give about `5 P L / (κ W)` readings, for the mid-thigh (`P ≈ 0.55` m, `L ≈ 1.25`,
  `κ ≈ 0.93`) about `3.7/W`: the ceiling near `W = 1e-5` m, near `2e-5` m with the parts' labels
  counted. **So the thigh's floor would fall from about 1 mm to about 0.01 to 0.02 mm.**
- *Cost*: one interval reading of `E` a point, in place of the `f32` one where the instrument reads
  `[E]`. **Measured (review 2, items 4 and 5 as built): 87 to 249 µs a culled reading and 330 to
  457 µs a whole one on the median man and woman, against 1.3 µs for caro's `f32` value; 35 to
  100 s a station of 400,000 readings culled, 130 to 180 s whole.** (Review 1's estimate, 5 to
  20 µs a reading and 2 to 8 s a station, with 2.2 µs for I7 at a point `p`, was wrong: I7 at a
  non-dyadic `p` costs 28 to 34 µs, from its root's bracket; the reasons are at the top of this
  section.) The cost slice (build item 9) aims under 20 µs a culled reading. **After its root
  search: 41 to 48 µs a culled reading and 93 to 100 µs a whole one (the same machine and test
  read 71 to 78 and 213 to 216 before), about 16 to 19 s a station culled; the target is not
  met, and the cull's 21 capsule terms (about 20 µs, an estimate from a probe not in the
  repository) are the largest part left** (the top of this
  section).

**How the instruments take it.** caro (or `certa` beside it) answers `[E(x)]` and every part's
`[E_i(x)]` from one pass. `ambitus`'s reader takes the enclosure: in where `E_hi < 0`, out where
`E_lo > 0`, `r = dist(0, [E]) − |z| − 3η`; `most_slack` becomes the widest enclosure read, beside
the greatest `σ*`. `cujus` puts each part's and the body's enclosure ends where it now puts
`v ∓ σ`, so its margin `2(δ + σ)` takes the enclosures' half widths. **An unbounded or `ENTIRE`
enclosure** (a division by an interval holding 0, an infinite end) **gives "not proved" at that
point, never a side.** A certified reading means what the top of this section says: about `E`'s
body, given B and the proofs of 7.3 to 7.13; not about `F` or the mesh. The old instruments
rested on B too, unstated. Their source (`RESTS_ON`) names `E` (the exact field of the stored
numbers), the proofs of 7.3 to 7.13, and B checked at build. If an instrument reports `σ*`, it
reads `F` at the same point (`ambitus` reads at the `f32` point `q`, `ambitus.rs:259`).
`caro::SLACK` and `Flesh::slack` stay for what reads `F` over balls (`range`, `meets`,
`reach_box`, `cull_reach`: the mesher's and the sculpt node's, G2's ground).

**The build list**, in order (review 1's). Each item is one small commit with its tests. A
"seeded fault" is a test-only switch that must make the named test fail.

*Why the tests are shaped so.* The enclosure is about `1e-14` m wide and `|F − E|` about
`4e-8` m, so **no enclosure can be tested to hold caro's `f32` value**, and even caro's `blend` in
`f64` is not guaranteed inside (`↓D(λ̃)` and `↑P(w̃)` at a good `λ̃` are about one ulp apart, an
`f64` blend errs by a few: a flaky test, which the gate forbids). Containment is tested only
against (i) **the same expression** evaluated in `f64` (I1's second half) or (ii) an exact or
exact-derived-number oracle; **agreement with caro is a tolerance test.** The seeded faults that
round a derived number (the `f32` span, the stored `cap_one`, `fl(1/p)`) move the interval path
*toward* caro, so they fail only against an oracle that uses the exact derived numbers. E is
continuous at every selector, so a branch left out of a hull is wrong only by `E`'s change over
the selector's width (about `1e-16` m): no point test catches that, only a box test (4 (b)).
**B is checked at build (item 7) before the instruments switch (item 10)**, so that their source
can say "B checked at build"; **and the cost slice (item 9) comes before the switch too.**

*The rows' line references* (`caro.rs:NNN` in R1 to R19 and in the stored and derived numbers
above) are as of `da2659a2`; they are refreshed at the merge with the main line, which moved
caro's field into `psi` and `divided`.

1. *Derived numbers enclosed, once a body* (a module beside `certa`).
   - caro keeps, per part: the chosen side (one `V3`) and the point-bone flag.
   - Enclosed: each part's exact frame from head, tail and side; each seam's `ν/|ν|`; `1/p`;
     `1 + σ²`; each piece's exact span `[t_{i+1} − t_i]`.
   - Tests: rows orthonormal within their widths, and within `4u` of caro's stored frame. The
     span's enclosure holds the `f64` difference of the stored stations.
2. *I5, I6, I7 on `Iv`*, `x ≥ 0`, interval `x` and corner `p`.
   - Tests: exact cases: `(1/4)^{5/2} = 1/32`; `16^{1/4} = 2`; `N_2` against `√`; `N_4` and `N_8`
     against their chains; `ρ = 0`; `ρ = 1`.
   - Tests: monotone in `p` and `r` on a grid. Width under `1e-13` relative over 20,000 draws,
     with interval `p` as well as point `p`.
   - Seeded faults: fraction bits cut at 20 (`p = 2 + 2⁻²²`); the exponent `fl(1/p)` (`r = 1`,
     `p = 3`); the bracket's test skipped with a guess one ulp off (`16^{1/4}`); the fallback
     tested instead of taken (I6's fallback `[1, ↑√2]` is a fact for `s ∈ [1, 2]`, `p ≥ 2`, and
     must not be tested: at `y = 1` with `s_lo = 1` the test can fail by outward rounding).
3. *I4 on `Iv`*, both bounds at both ends always.
   - Tests on dyadic random sets of up to 64 values and widths, with exact rational evaluation
     where feasible: `D(λ) ≤ J ≤ P(w)` for random `λ` and `w`; the enclosure holds the exact `J`.
   - Tests: caro's `blend` in `f64` lies within the enclosure widened by `8 u_64` of its scale (a
     tolerance, not containment); for two values, section 5's join.
   - Edge tests: `k = [0, 0]`; `k = [0, x]`; all equal; one value; an `ENTIRE` value
     (finite-or-not-proved, never NaN); `Σt` holding 0.
   - Seeded faults: `[k]`'s ends swapped (`[0.01, 0.02]`); `D` taken at `a_hi`; shares not divided
     by their sum; the fallbacks removed (an input that needs them).
4. *A part's enclosure (R1 to R13), written once, generic over the number (`f64` and `Iv`)*, so
   that the `f64` instance is the same expression. Includes the one-station and point bones, the
   segment rounding (R11), and `p = 4` or `8` at the corners (R8).
   - (a) The `f64` instance lies inside the `Iv` instance at 100,000 points of random bodies
     (plain; forms with back, offset and own squareness; local divisor; caps tilted both ways;
     point bones; one-station bones; swells), and at constructed points: on stations,
     `v = o_v`, `t = t_J`, knots, `f·s` an integer, on the axis.
   - (b) **Box tests**: the `Iv` enclosure over a 1 mm box straddling each selector holds the
     `f64` instance at 1,000 points of the box.
   - (c) **Same formula as caro**: `|F − mid[E]| ≤ 2⁻¹⁷ (|x|₁ + W)` at every point of (a)
     (measure first; the tolerance written as five times the worst measured, with the
     measurement beside it).
   - (d) An exact-derived-number oracle: an independent `f64` reference using the exact span,
     `1 + σ²`, frame and `1/p` (rounded only once, in `f64`) lies within the enclosure widened by
     `64 u_64` of its scale.
   - Seeded faults: the `f32` span (fails (d)); the stored `cap_one` (fails (d) at a cap whose
     `1 + σ²` is inexact in `f32`); `fl(1/p)` (fails (d)); front and back swapped on an
     asymmetric section (fails (c)); `s` and `w` swapped (fails (c)); `⌊f_lo s⌋` rounded to
     nearest (fails (a) at a constructed tie); the hull dropped to the midpoint's branch (fails
     (b)).
   - (b′) (review 2) **Long thin boxes**: long along each selector's argument (2 mm and 2 cm
     across a station, an end, a knot, or `v = o_v`) and thin across, where a dropped branch
     leaves the instance outside (1 mm cubes hide it). One seeded fault for each branch a
     selector can drop, each seen failing there: R3's first piece, its last piece; R7's front,
     its back; R9's tail cap. Not held: R9's head side (dropping it changes no enclosure: the
     tail's branch at a point of the shaft reads `n_s`, the same value) and R11's first and last
     segment (not seen failing at 17,712 knot boxes: the divisor's kink times the distance stays
     under the enclosure's spread).
5. *The body's enclosure (R14 to R19)*, generic where it can be (R15, R16, R19), I4 for the
   joins.
   - Tests as 4 (a) to (d) on `value` and `whole` at 100,000 points near the median man and
     woman and on seamed bodies with groups (200,000 when first built; halved for the gate's
     time), every instance proved and no join's ends crossed (`inclusio::crossed_joins`).
   - (b′) A box long along the capsule term (radially from half a part's reach to past the cull's
     edge) and thin across; seeded fault: the cull read at the term's high end (fails it).
   - Tests: the culled and unculled enclosures both hold the `f64` instance.
   - Seeded faults: the cull at `T`; a seam left out whose ball holds the point; the divisor
     dropped; two groups' widths exchanged.
6. *Calibration against `certa`*. A round bone along X (its frame exact in `f32` as well) and the
   same bone slanted, against `certa::Cone` of equal radii `A`: at every point read within `2A` of
   the axis's segment (where `h(n) = n`, so caro's `ψ` is the distance less `A`) `[E_caro]` meets
   `max([E_cone]/L, [E_cone] + A − R)` (`L`, `R` caro's stored ones: both exact fields of the
   same numbers), each under `1e-12` m wide. Seeded fault: caro's stored frame taken as exact
   (fails on the slanted bone, by about `1e-7` m).
7. *B checked at build* (before the instruments).
   - B1 to B5 held in intervals against `E`'s numbers: exact spans and exact `1 + σ²`.
   - Every polynomial extreme over `[0, 1]` bounded by Bernstein coefficients or interval
     subdivision, never `f64` roots. `INV_E ≥ 1/e` asserted by an exact comparison.
   - A body that fails is refused by name.
   - Tests: the forty corpus bodies, homo's limits and every recipe body in the repository still
     build (a newly refused one is a finding, recorded, not loosened).
   - Seeded faults: the checker's inequality reversed (good bodies refused); B4 skipped (a
     constructed body with a piece dipping to 0 accepted).
8. *G1 against the old constant*: at every point items 4 to 7 read, `σ*(x) ≤ caro's slack(x)`.
   A point where not is a finding (the slack was unsound there), recorded, never loosened.
9. *The cost slice* (review 2), before the instruments switch.
   - The root's bracket started at the I5 chain's known width (about 64 ulps of `p`), or by one
     Newton correction of the guess, in place of steps of 1, 2, 4 … ulps from the `dmath` guess.
     Soundness is unchanged: the bracket's two ends are still verified by I5's outward
     enclosures, so only where the search starts moves.
     **Built (2026-12-06), by the Newton correction:** the steps are kept as a fixed ladder from
     the guess and the answer is still its first rung whose I5 test passes; the test at the guess
     gives `↑(L₀^p)`, one Newton step from it names the rung to try next, and that rung and the
     one inward of it are tested in one interleaved pass (a chain is a run of dependent square
     roots, so two cost about one). Each test reads only the end of I5's chain it needs, bit for
     bit that end of the whole chain (tested), and each corner of I7 asks I6 for its one end.
     *Proved:* every end returned passed its own I5 test, or is one of I6's two facts.
     *Heuristic, speed only:* where on the ladder the search starts. Tested on 40,000 draws of
     `s` (points and 4-ulp intervals) and `p` (non-dyadic, dyadic, up to 1024): every end passes
     its test and lies at or inside the plain walk's; the seeded fault "the Newton estimate taken
     as the end, untested" fails it. The inputs that reach the outward walk (`s` at `f64::MAX`,
     `p = 2` and the next `p` above it) and the estimate past every rung (`s` within about
     `10⁻¹²` of 1) are tested apart: every end equals the walk's bit for bit, and the seeded
     faults "the outward walk returns a failing rung" and "the last rung returned untested" fail
     them. No input is known on which the inward walk moves (the reason is at the walk, in
     `potentia.rs`), so no test holds it. Measured: the figures at the top of this section.
   - The cull before the frame transform: a part dropped by a bound from its stored box, before
     its capsule term is computed in its frame. **Not built:** R14 gives no bound but `c_i`
     itself, so a cheaper one needs its own row (stated, with its proof that it is at most
     `c_i`) before it is coded. It is now the largest part of a culled reading (about 20 µs: an estimate from a probe
     not in the repository, the top of this section).
   - Target: under 20 µs a culled reading on homo's bodies, measured and written here and in
     NERVUS.md. **The switch of `ambitus` and `cujus` to `[E]` (item 10) waits for it.** Not met
     after the root's search (41 to 48 µs).
10. *`ambitus` and `cujus` on `[E]`*.
   - An `ENTIRE` or unbounded enclosure gives "not proved".
   - Their `RESTS_ON` names `E` (the exact field of the stored numbers), the proofs of 7.3 to
     7.13, and B checked at build. NERVUS.md likewise.
   - The calibration cases re-derived. If `σ*` is reported, `F` is read at the same point.
   - Seeded faults: `F` read as exact; the half width dropped; `ENTIRE` taken as a side.
11. *Measured and written*: `[E]`'s widths and `σ*` at the median man's and woman's limb stations
    and at homo's limits; readings, parts read per reading, and time per station at bands of 1,
    0.1 and 0.03 mm. Into NERVUS.md beside the old.

**What stays unproved after this:**
- B, until item 7.
- 7.3 to 7.13 themselves: proved on this page and reviewed, not checked by machine.
- The hardware: IEEE 754 rounding to nearest and a correctly rounded `√` (`intervallum`'s
  assumption).
- `F` anywhere it is not read beside `[E]`: no bound in advance exists; the mesher's and the
  sculpt node's uses keep the counted slack, and 7.6's "bit for bit" cull in `f32` stays counted.
- G2: the value and slope over a box (tight enclosures there need centred forms: research round
  eleven, section 3).
- Every estimate above (widths, floor, cost) until item 11.

**7.16. A group of parts with its own join width** (derived 2026-12-07 as text, corrected the
same day after its sixth review; nothing built).
FABRICA.md's gap G2 on the person's lane (not 7.15's goal G2, which is about boxes): the face,
the fingers and the toes need creases that the body's width fills. This section says what the
join does in metres, defines a group with a width of its own, and says what of 7.3 to 7.15 still
holds. The mathematics is the engine's own; the quadratic join's dip and its never reading long
are also in Quilez's article on the smooth minimum
([I6](../research/library/I6-distance-fields-citations.md), section 6a, which also says these
joins are not associative). Each statement is **PROVED** with its proof or **NOT PROVED** with
what would settle it.

*Words.* `F_i` is part `i`'s value (7.3, 7.4, 7.12, 7.13), `s_i` the signed distance to its flesh
(positive outside). `J_k` is 7.9's join. A part's **ratio** `μ_i` is the greatest ratio of
metric distance to value **at a point**, over the points Lemma 2 reads (outside the part, where
its gauge is under 2): for a bone `μ_i = L_i · max(sup_t M(t) / m(t), max_e κ_e M_e / m_e)`
(`L_i` 7.3's divisor, or one over the least knot under 7.13; `M(t) / m(t)` of the section at
`t`, the supremum over **every point** of `[t₀, t_J]`, not over the stored stations, `M`
measured from the middle, 7.12; past a tilted end `e` its `κ_e` times its section's
`M_e / m_e`, `κ_e = 1` for a level end), and `μ_i = r_max / r_min` for a swell (5.4 through
2.5). The supremum is not the stations' greatest: with 7.12's separate `q₊` and `q₋`, each a
7.1 profile with its own end slopes, one can rise early and the other late, and the ratio
between two stations can exceed both (review 13: `q₊` 0.98, 1, 4 and `q₋` 0.30, 0.25, 1, the
piece before the middle station 0.02 long; 4.0 at the stations, 4.577 inside the piece, at
`f = 0.21`: by hand with the code's harmonic slopes, 4.57654 at `f = 0.20`, 4.57741 at 0.21 and
4.57663 at 0.22, review 8; 4.586 was written here first). Any number at least `μ_i` may stand for it (Lemma 2 asks `μ ≥ μ_i`), and the
build uses an upper bound; both the build's bounds below (the safe ratio, and P6's per-piece
bound in (i) (B)) are pointwise and bound this supremum, so the build is unaffected by the
correction: it was a fault of this text, not of the build, provided `m_min` is the least half
size anywhere along the bone, as `caro.rs`'s field comment says it is (to be read on the code;
(i) (B) asks a check with a bone whose ratio peaks between stations):
- *What the ratio bounds, PROVED from 7.3 (4) as 7.12 restates it.* At a point `x` outside the
  bone with gauge `n ≤ 2`, 7.3 (4) gives `F ≥ s / (L ρ(x))` with `ρ(x)` the `M / m` of the
  section at the `τ` nearest along the axis (any point of the bone, not a stored station), so
  `ρ(x) ≤ sup_t M(t) / m(t)`. Past a tilted end `e`, 7.3's proof of (4) puts the point
  `b + (x − b) / n` on the cap, within `κ_e M_e` of the end's middle (7.3, the tilted cap;
  7.12 (3) about the middle), so `s ≤ κ_e M_e (n − 1)`, while `F ≥ m_e (n − 1) / L` (with 7.13,
  `F ≥ ψ r_end ≥ ψ / L`); hence `s / F ≤ L κ_e M_e / m_e` wherever `n ≤ 2`, which is the region
  Lemma 2 reads (`F < β` implies `n < 2`), and for `σ ≤ 0` the cap is within `M_e`, `κ_e = 1`.
  So `s / F ≤ μ_i` at every such point, and Lemma 2's step `F_i ≥ s_i / μ_i` holds with this
  `μ_i`. ∎
- *Two upper bounds, neither below the other in general.* The product `L ρ κ` (`ρ` the greatest
  `M / m` of all sections, `κ` the greatest end's, taken apart) is at least `μ_i`, since each
  term of the max is at most `ρ κ`: a looser bound. The **safe ratio** `L R₀ / m_min` ((i) (A))
  is at least `μ_i`, since `M(t) ≤ R₀ − |o(t)| ≤ R₀` and `m(t) ≥ m_min` at every point of the
  bone (R, 7.15 B3, bounds every section, and `m_min` is the pointwise least), and
  `κ_e M_e ≤ R₀` past every end ((i) (A), from 7.12 (3)): **PROVED**. It is not a bound on the
  product (review 7: a middle section of `M / m = 3`, an end of `κ = 2` and `M / m = 1`,
  `R₀ = 3 m_min`: the safe ratio `3L`, the product `6L`, the ratio at a point at most `3L`), and
  it need not be. Before review 7 this paragraph defined `μ_i` as the product; that was a bound,
  not the quantity Lemma 2 uses.

`β_i = m_min,i / L_i` (`m_min,i`
times the least knot under 7.13) for a bone, unbounded for a swell. For values `F` and a width
`k`, the **solid** is `S(F, k) = {x : J_k(F(x)) ≤ 0}`, and the **exact join** at a width `w` is
`X(w) = {x : J_w(s(x)) ≤ 0}`, the same join made of true distances. `μ` here is not 7.8's `Λ`,
the slope of a width (1/2).

**(a) The facts.**

- *The join as built.* `caro::blend` is 7.9's `J_k`. The body's width `K` is `Flesh::smooth`
  (`caro::SMOOTH`, 0 to 0.5 m; a person's is 0.02 m, `homo::SHAPING`). A **seam** is made by
  `make_seams` for each `Joint` (`joints_of`) whose own width (`Joint::smooth`, or the bend's and
  the step's share, `angle_share` and `step_of`) is under `K`: a disc `Z_j` and a ball, and
  `Seam::at` gives `K_j + Λ φ(d(x, Z_j))` inside the ball. A **group** is made by `make_groups`:
  the parts joined through seams (union and find), each part in no seam a group of its own,
  named by its least part (`u8`; the code's masks are `u64`). A group's width at `x` is
  `Flesh::widths`: `J_{K/8}(K, w_j …) ∨ 0` over its seams whose ball holds `x` (`WIDTH_SOFT`).
  The value is `Flesh::grouped` (`V_g = J_{K_g(x)}` in each group, `G = J_K` across) and
  `Flesh::joined` (`(G ∧ T) / div`, `div = 1 + Λ/2 = 1.25` when any seam exists, `WIDTH_SLOPE`);
  the cull's reach is `cull_reach` (`T + 7K/2` when there are seams, `T + 3K/2` else).
- *So today a group exists only through seams, and its width is `K` everywhere outside their
  balls.* No group has a width of its own; a narrow width exists only beside a joint that runs
  straight on. **What G2 adds: a group named by the body, with a constant width of its own
  under `K`, in place of `K` as its base.** Everything else (seams inside it, the outer join at
  `K`, the hold and the divisor) is today's.
- *The two problems* (FABRICA.md on the person's lane, section 4 and gap G2; not measured here).
  (P1) The body's 20 mm width fills every crease under about 5 mm deep: a lid, the lip line, the
  alar groove, the fold beside the nose, between fingers and toes. (P2) The chin's landmark, the
  menton, is buried by at least 3.99 mm (man) and 4.39 mm (woman) with today's join ((e) 1; the
  "about 2.8 mm" this paragraph used to give is overtaken), against a tolerance of 1% of each
  sex's own `menton_sellion_length`: 1.226 mm (man), **1.131 mm (woman)**; "1.2 mm" where it
  stands below is the man's, rounded. (e) below proves a bound for (P2) from that text's
  construction.

**(b) The fill, settled.** For two values, `min(a, b) − q(a, b)` is at most `k/4`, reached exactly
where `a = b` (5.1); for `n` values, `m − J_k ≤ (k/2)(1 − 1/n)`, reached where all `n` are equal
(7.9 (4)). Those are values. In metres:

*Lemma 1 (order and scale).* `J_k` does not fall when any value rises; adding a value never
raises it; and `J_{c k}(c a) = c J_k(a)` for `c > 0`. **PROVED.** Each function under 7.9's least,
`Σ w_i a_i − (k/2)(1 − Σ w_i²)`, rises with each `a_i` (`w_i ≥ 0`), and the least of rising
functions rises. A set of shares over fewer values is a set over more with zeros. Putting `c a`
and `c k` in every function multiplies it by `c`. ∎

*Lemma 2 (the fill lies between two exact joins).* Let parts be joined at a value width `k`,
`μ ≥` each joined part's `μ_i`, and `3k/2 ≤` each `β_i` (`5k/4` for two parts). Then

`X(k) ⊆ S(F, k) ⊆ X(μ k)`.

**PROVED.** A point inside any part is in all three (`J ≤ min ≤ 0`, and `s_i ≤ 0` there). Take
`x` outside every part. Left: each `F_i ≤ s_i` there (7.3 (3) and the like: `F` is a bound with the
sign of `s`, 2.3), so `J_k(F) ≤ J_k(s)` (Lemma 1). Right: let `x ∈ S(F, k)` and `P` the values with
a share. By 7.9 (6) `J_k(F) = J_k(F_P)`; by 7.9 (4) the least `F` is under `k/2` (under `k/4` for
two), and a value with a share is under the least plus `k`, so `F_i < 3k/2 ≤ β_i` for `i ∈ P`
(`5k/4` for two). Below `β_i` a bone's gauge is under 2 (beyond it `ψ ≥ m`), so 7.3 (4) gives
`F_i ≥ s_i / μ_i ≥ s_i / μ` (a swell: everywhere outside). Then by Lemma 1
`0 ≥ J_k(F_P) ≥ J_k(s_P / μ) = J_{μk}(s_P) / μ ≥ J_{μk}(s) / μ`. ∎

Read on the points outside the parts (each **PROVED** from Lemma 2 and 7.9 (4), (6)):

- **C1, at most:** a filled point lies within `μ k/4` of the union for two parts, within
  `μ (k/2)(1 − 1/n)` for `n`.
- **C2, the band:** at a filled point the two least distances differ by less than `μ k` (else
  `J_{μk}(s)` is the least distance, above 0).
- **C3, at least:** every point the exact join at width `k` fills is filled. Where the parts make
  a crease, the exact join reaches `k/4` from the union on the set where the two distances are
  equal (`J_k(f, f) = f − k/4`), so **the greatest metric fill at a crease of two parts lies
  between `k/4` and `μ k/4`.**

**The disagreement, settled.** The person's text read 7.3 (4) as a fill "between `k/4` and its
ratio times `k/4`"; review 10 wrote "between `k/24` and `k/4`". **The text's reading is right,
for the greatest distance from the union of a point the join fills.** The review's has the
direction reversed: its `k/24` is `k/4` divided by the divisor 6, which would hold only if a
part's value were six times its distance (values that read *long*), and 2.3 forbids any value
above the distance for a 1-Lipschitz field. Dividing a part's field by `L`
makes a value width act as a metric width of up to `L ρ κ` times itself, never less than itself.
The ratio is `μ = L ρ κ`, not `L` alone: a round bone of constant section has `μ = 1` and its
value is its distance near it.

*Lemma 3 (a crease of opening `θ`).* Let two parts be half-spaces whose boundary planes meet in a
line and leave an empty wedge of opening `θ ∈ (0, π]` (`π` flat, `π/2` a right angle, small sharp);
`α = θ/2`; the exact join at width `w`. In the plane across the line, the bisector along `y`, the
joined surface in the wedge is the parabola

`y = w / (4 sin α) + x² cos² α / (w sin α)`, for `|x| ≤ w / (2 cos α)`,

and the faces beyond. Its bottom lies `r* = w / (4 sin α)` from the crease line along the bisector,
`w/4` from the union; its radius of curvature at the bottom is `R_f = w sin α / (2 cos² α)` (the
fillet is a parabola, not a circular arc, and its radius grows to `2w / sin² θ` where it meets the
faces: 8, 2.67, 2.00 and 2.67 `w` at 30°, 60°, 90° and 120°, review 6's probe); it leaves each face
`w / sin θ` from the crease line. **PROVED.** The half-spaces' distances are exact and linear:
`s₁ = y sin α − x cos α`, `s₂ = y sin α + x cos α`. Where `|s₁ − s₂| < w`, with `u = y sin α` and
`v = x cos α`, the join is `u − w/4 − v²/w` (7.9 (2)); its zero is the parabola. It meets a face
where `|s₁ − s₂| = 2 |v| = w`, at `|x| = w / (2 cos α)`, which is `w / sin θ` along the face. ∎

| `θ` | `r* / w` | `R_f / w` | along each face `/ w` |
|---|---|---|---|
| 30° | 0.966 | 0.139 | 2.000 |
| 60° | 0.500 | 0.333 | 1.155 |
| 90° | 0.354 | 0.707 | 1.000 |
| 120° | 0.289 | 1.732 | 1.155 |
| 180° (a flat pair) | 0.250 | unbounded | unbounded |

With Lemma 2, for parts that coincide with those planes over the fill (`μ k / sin θ` along each
face) the bottom moves by between `k / (4 sin α)` and `μ k / (4 sin α)`; for parts that only lie
inside the half-spaces of their faces (convex near the crease), by at most `μ k / (4 sin α)`
(a part's distance is then at least its half-space's, and Lemma 1). **A flat pair** (two surfaces
in one plane, as two bones of one size end to end) swells all along by between `k/4` and `μ k/4`:
7.5 (4)'s ring. **A right angle** moves its bottom `0.354 k` to `0.354 μ k`, with a fillet whose
radius of curvature at the bottom is `0.707 k` at least. **A sharp crease** fills to `k / (4 sin(θ/2))`, about `k / (2θ)`: the whole
groove when that passes its depth. **A cusp** (two round parts of radius `r` touching): on the
plane between them both distances are `√(r² + y²) − r`, so the exact join webs them to
`y* = √(w r / 2 + w² / 16)` from the contact line; two round parts a gap `g` apart are bridged iff
`g ≤ w/2` (at `y = 0` both distances are `g/2`). **PROVED**, by the same substitution.

**(c) The definition.**

- A body may name **groups**: each a set of its parts (bones' flesh and swells), a part in at most
  one, with a **metric width** `w_g`, `0 ≤ w_g ≤ K`. Its **ratio** `μ_g` is at least each member's
  `μ_i`, worked out at build from the stored numbers and rounded up; its **value width** is
  `k_g = ↓(w_g / μ_g)`, so `k_g ≤ w_g ≤ K` (every `μ_i ≥ 1`).
- *Its seams.* A seam between two parts of one named group narrows that group's width as today,
  with `k_g` for `K` as the base and `WIDTH_SOFT · k_g` as the softening:
  `K_g(x) = J_{k_g/8}(k_g, K_j + Λ φ(d_j) …) ∨ 0` (so `0 ≤ K_g(x) ≤ k_g`; the softening at
  `K/8` could take a small group's width to 0 near two seams, 7.8 "Why an eighth"). A seam
  between a named group's part and a part outside the group is **refused** at build
  (`group_seam_across`, naming both bones); giving that joint `Joint::smooth = K` makes no seam
  there, where `K` is at most the larger of the two bones' reaches (`joint_smooth`,
  `caro.rs:1469-1473`, `most = K.min(reach)`). Otherwise the group cannot be built. (An
  alternative, not chosen here: a joint across a group's border makes no seam whatever its
  width.) *How the person meets it:* under (c′)'s rule the head's group holds the skull, the
  face column, the jaws and the chin, so the face–head joint is inside the group and makes a seam
  as today; the joints across the border are the head's to the neck and, where homo's rig hangs a
  jaw from the neck, that jaw's. **At its border the head's group meets the neck by the outer
  join at the body's width `K`, with no seam** (`G = J_K` across groups, as the code builds a
  border with no seam). This text does not ask for `Joint::smooth = K` at the head–neck joint as
  a mending (review 13): a joint given `K` across a border makes no seam, and the head–neck joint
  runs on nearly straight, where 7.8's seam exists to remove the ring a straight joint has at
  width `K` (7.5 (4); 7.13, "What 7.3 to 7.6 do not say"); with no seam that ring is back, up to
  `K/4` in values and `μ K/4` metric, at the ear's height. Today the code has no other way to
  have no seam across a border (it refuses the seam, `group_seam_across`), so the ring is the
  price of the head's group, and the head's item reads the neck's girth at and below `T` with
  and without the group, against `neck_circumference` (held). Whether that ring is accepted, or
  a border with neither seam nor ring is designed (not in this text), is decided on that
  reading.
  Parts in no named group make today's groups, with `K` as their base.
- *The field.* `V_g = J_{K_g(x)}(F_i : i ∈ g)` for every group (a named group with no seam has
  `K_g = k_g`), `G = J_K(V_g : every group)`, `H = (G ∧ T) / div`, with `div = 1 + Λ/2` where the
  body has any seam and 1 where it has none.
- *Order.* Both levels are 7.9's join of a **set**: neither depends on the order of its values
  (7.9 (1)). The tree has two levels and its shape is the body's partition into groups; no join
  is ever taken of a join pairwise, so no associativity is used, and none holds (5.5, I6). The
  order in which a body names its groups does not matter either (the node's key reads them by
  their least part). A named group of one part is allowed and **inert**: `V = F` at any width;
  it takes no `k_g` and no B7, the build reports it as inert (`GroupFacts::value_width` absent,
  its given width unused), and a second member makes the width act. (Today's code still refuses
  a one-part group's seam to a neighbour as `group_seam_across`: a fault of the code, to fix,
  "What stays open".) Part `i`'s **share** is its group's outer share times its own
  inner share: at least 0, adding to one over the body (7.9 (5) and the chain rule).
- **The metric meaning (M1, M2), PROVED** under B7 below, by Lemma 2 at the point's own
  `K_g(x) ≤ k_g` (a narrower width fills less: 7.9 (3)'s slope in `k` is `−(1 − |w|²)/2 ≤ 0`):
  the group's own solid `{V_g ≤ 0}` lies in `X(w_g)`, so **(M1)** it fills at most `w_g/4` from the
  union of two of its parts (`(w_g/2)(1 − 1/n)` for `n`), and **(M2)** a point whose two least
  metric distances differ by `w_g` or more is not filled; and **at least** `X(k_g)` is filled
  (with seams, where `K_g(x) = k_g`). The person's text asked for exactly M1 and M2 ("the second
  does not follow from it ... 7.16 must define the join so that it holds"): **it does follow**,
  from Lemma 2's right side, for the solid. What does not follow is where the *values* change: a
  share can reach a part whose distance is up to `μ` times the band, which is about labels
  ((d) P5), not about where the surface lies.
- **M1, M2 and (f) are statements about the group's own solid `{V_g ≤ 0}`, not the body's.** The
  body's solid `{J_K(V_g, V_h …) ≤ 0}` holds it. The two agree at a point where every other
  group's value is at least `V_g + K` (7.9 (6)). Elsewhere the outer join fills further, by up to
  `K/4` in value (two groups; `(K/2)(1 − 1/m)` for `m`). A part `h` outside the group is certain
  to add nothing only where `F_h ≥ V_g + K`, which on the group's surface (`V_g = 0`)
  `s_h ≥ μ_h K` guarantees (with `β_h ≥ K`, (c′)): 110 mm for a head of
  ratio 5.5. So (f)'s widths are kept on the body only where no part outside the group reads
  within `K`. Measured (review 6's probe, f64, the join against a brute minimisation): a 60°
  crease in a group at `w_g` = 3 mm, with a part outside the group whose value there is 10 mm,
  joined at `K` = 20 mm: the crease's bottom moves **4.93 mm** against 1.50 for the group alone;
  at 15 mm it moves 2.22; from 20 mm on, 1.50. (c′) says where this happens and what follows.

**(c′) The body's solid against the group's, and what a group must hold.**

*Lemma 5 (where the outer join leaves a group alone).* Let `g` be a group and `U` the set where
every other group's value exceeds `V_g + K`. (a) `U` is open, and on it `G = V_g`, so the body's
solid and surface are the group's inside `U`. (b) A point outside the group's solid where every
other group reads at least `3K/2` is outside the body's solid. **PROVED.** (a) The values are
continuous, so `U` is open; on `U`, `V_g` is the least and every other value is `K` or more above
it, so by 7.9 (6) `G = J_K(V_g) = V_g`. (b) Let `V_g(x) > 0`. If `V_g(x) ≥ K/2`, every value is at
least `K/2`, and 7.9 (4) gives `G > K/2 − K/2 = 0`. If `V_g(x) < K/2`, every other value is at
least `3K/2 > V_g + K`, so `G = V_g > 0` by (a)'s argument. ∎

*In metres.* For a group `g′` of one part `h`, `V_{g′} = F_h ≥ min(β_h, s_h / μ_h)` (below `β_h`
7.3 (4) and 7.12 with 7.13's `L` give `F_h ≥ s_h / μ_h`; at or above `β_h` the value is itself at
least `β_h`). For a part `h` in a group `g′` of several at width `k′ ≤ K`, `V_{g′} ≥ min F −
(k′/2)(1 − 1/n′)` over its members with a share (7.9 (4)); where `h` is the only member within `k′`
of the least, `V_{g′} = F_h` (7.9 (6)). **PROVED**, each a case split on the bounds named.

*The band.* On the group's surface `V_g = 0`. By Lemma 5 (a) and the bounds above, the body's
surface is the group's on a neighbourhood of every piece of the group's surface where, for each
part `h` outside the group,

`s_h > b_h = μ_h (K + (k′/2)(1 − 1/n′))` and `β_h > K + (k′/2)(1 − 1/n′)`,

which is `b_h = μ_h K` (and `β_h > K`) where `h` alone shares in its own group there, and at most
`3 μ_h K / 2`. **PROVED**: on such a piece `V_{g′} > K = V_g + K` for every other group, the
strict inequality holds on an open set holding the piece, and Lemma 5 (a) applies there. So
**the band next to the group's border inside which a crease is not kept is the set of the
group's surface within `b_h` of a part outside it**: not kept means not guaranteed (the probe's
4.93 against 1.50 shows it can be lost), not that it is always lost. Where `β_h ≤ K` no metric
band follows from these bounds: the value may stay at `β_h`, and the region is read on the built
body.

*The consequence the lead takes (2026-12-07): **a group is a whole region, not a layer on
another part.*** A group that sits on a part of large ratio inherits that part's band: a face
group on the skull (FABRICA: the face joined to the head at `K`) with the head's divisor 5.5 has
`b = 5.5 × 20 = 110 mm`, the whole face. So **the head's group holds every part of the head**:
the skull, the face column, the jaws, the chin, and later the nose, the lips and the ears, so that
the only part outside it near it is the neck. **A hand's group holds the palm and every finger; a
foot's, the foot and every toe.** The bands are then the border's alone: the neck at the head,
the forearm at the wrist, the shin at the ankle, each `b = μ K` wide with that part's ratio.

*For the head, with review 6's numbers.* The band is `20 μ_n` mm from the neck's flesh. At the
front of the jaw line the menton is 18.8; 25.0 mm from the neck's front ((e)), so the band stays
below the jaw line there only if `μ_n < 18.8/20 = 0.94` (man), which no part has (every `μ ≥ 1`),
and `μ_n < 25.0/20 = 1.25` (woman). So **for the man the band always reaches the jaw line at the
front**, and the menton's own tolerance is (e) 3's, worked along its normal by Lemma 4, not by
the band. A crease above the jaw line (the fold under the lower lip, the lip line) is kept if it
lies farther than `20 μ_n` mm from the neck: 28.4 mm at the man's largest allowed `μ_n` = 1.42,
37.8 mm at the woman's 1.89 ((e) 5's limits, the woman's at her own 1%, 1.131 mm: (e) 3 and
(e) 5); the 30.8 and 40.0 mm this sentence used to give, at (e) 3's 1.54 and 2.00, are larger and
so still sufficient, but cite a superseded case. Those distances are not in FABRICA's construction, and
where the jaw's angle and the ear meet the side of the neck they are likely inside the band at
any ratio (not measured). **NOT PROVED:** the neck's `μ_n` and `β_n`, and that the neck alone
shares in its group at the head; **the ratios are read on the built body**, by the head's item,
which refuses by name where a crease that must survive lies in the band. If the band is too wide
on the built body, the alternative is an outer width local to a group ("What stays open").
- *Why `w_g / μ_g` and not another quantity.* A raw value width has no metric meaning (Lemma 2: it
  acts between `k` and `μ k`). Joining the scaled values `μ_i F_i` and dividing by `μ_g` would fill
  round parts exactly at `w_g`; it is **not chosen**: the group's value would then read `μ_g` times
  short far from the group, which 7.6's and 7.9's culls do not allow for (their reach would grow
  by `μ_g`), its shares would add to under one, and NERVUS.md's rule for whose surface rests on
  7.9's shares. **The price of the choice:** the least fill is `X(w_g / μ_g)`, so one flat member
  (a large `μ_i`) makes the group fill the creases of its round members as little as
  `w_g / (4 μ_g)`. That is a matter of look, not of soundness; the build reports `μ_g` and the
  member that sets it.

**(d) What is preserved.**

- **P1. Sign and zero set: PROVED.** `J ≤ min` at both levels and both rise with their values, so
  `G ≤ min_i F_i`: the solid holds every part, and the surface never retreats inside one.
- **P2. The slope bound, for the whole body and not per region: PROVED.** A named group with no
  seam has a constant width: `V_g` changes by at most the greatest change of its values (7.9 (3)).
  With seams, by at most `1 + Λ/2` (7.9's form of 7.8 (2), unchanged with base `k_g`: `K_g` is
  still `Λ`-Lipschitz, 7.8 (1) with `φ` and 7.9 (3)). The outer join changes by at most the
  greatest change of the `V_g`. So `G` changes by at most `1 + Λ/2` where the body has a seam and
  by 1 where it has none, and `H` is 1-Lipschitz. Two different constant widths cost nothing; only
  a width that changes from place to place does (7.7).
- **P3. How far the join falls: PROVED.** `F_min − (k_g/2)(1 − 1/n) − (K/2)(1 − 1/m) ≤ G ≤ F_min`,
  so `F_min − K < G`, as 7.9 has it with groups (needs `k_g ≤ K`).
- **P4. The cull: PROVED, `ε = T + 7K/2` unchanged.** 7.9's proof with groups uses only
  `K_g ≤ K`. In `f32` as there: a dropped value at least `K ≥ k_g` above the least rounds to at
  least `k_g` above it. R14's `ε` stands, with its "no seam / with seams" read as "no group of
  two or more parts / with groups" (7.15's R14 is so worded now; read literally on seams it gave
  `T + 3K/2` for a seamless named group, which is unsound). **But the code's switch must change,
  at all seven places that key on seams or start a group's width at `K`:**
  1. `caro.rs:1650-1653` (the build's `grouped`: `reach` by `cull_reach`, `div`, `fall`);
  2. `caro.rs:1742` (`joined`: the grouped path chosen by `!self.seams.is_empty()`);
  3. `nervus/cujus.rs:99` (`grouped: flesh.seams() > 0`; `:142` and `:151`, `alone` and the
     width `k` or `2k`, follow from it);
  4. `caro.rs:1875` (`Flesh::with_keep`, `cull_reach(…, !self.seams.is_empty())`: the mesher's
     path);
  5. `caro.rs:2488` (`Flesh::shares`, `grouped = !self.seams.is_empty()`: the one interface the
     record and the skin weights read);
  6. `caro.rs:1701` (`grouped`'s `[self.smooth; MAX_PARTS]`: each group's base width);
  7. `caro.rs:2483` (`shares`' `[self.smooth; MAX_PARTS]`, the same).

  `widths` (`caro.rs:1663-1695`) writes only groups with a seam whose ball holds `x`, so a base
  set in `widths` alone leaves a seamless named group at `K`: the base is set at 6 and 7. A body
  with a named group of two or more parts and no seam takes the grouped reach (`T + 7K/2`, not
  `T + 3K/2`) and the grouped path at 1 to 5, and keeps `div = 1`. `inclusio/totum.rs:154` and
  `:195` also key on seams; P6's refusal covers them. The ranges (`caro.rs:1838`, `:1917`) and
  `reach_box` (`:1886`) read `self.fall` and follow from 1.
- **P5. Whose surface (NERVUS.md, derived from 7.8 and 7.9): PROVED sound unchanged.** Its lemma
  and (A1) to (A3) and (i) use only `K_g(x) ≤ K`, which holds. Inside a named group with no seam
  the sharper threshold `k_g` may replace `K` in (A1) and in (i)'s first bullet (7.9 (6) at
  `k_g`). **But `nervus/cujus.rs` reads "grouped" as `flesh.seams() > 0`**: with a named group and
  no seam it would take the one-level rule (A2) for a part in a group of several, which is
  **unsound** (a part of a group of two keeps a share when a part of another group reads up to
  just under `2K` below it, (A3)'s sharpness). It must read the grouping, not the seams. *Nested
  groups* are not introduced here. Were they (see (i)), the rule composes: if part `i` has a share
  at every level up to the node where its branch meets `j`'s, that branch's value exceeds
  `a_i − Σ` of the widths on its path below the node (the lemma at each level), and `j`'s branch is
  at most `a_j`, so **`i` has no share where `a_j ≤ a_i − (Σ_path k + k_node)`**. **PROVED**, by
  the lemma and 7.9 (6) at the node.
- **P6. 7.15's build bounds.** B1 to B5 are the parts' and do not change. **New: B6**, `0 ≤ w_g ≤ K`
  and `k_g = ↓(w_g / μ_g)` with `μ_g ≥` each member's `μ_i`; **B7**, `3k_g/2 ≤` each member's
  `β_i`. Only `0 ≤ k_g ≤ K` is needed for `E` to be a 1-Lipschitz bound and for the cull; `μ_g`
  and B7 are needed only for M1 and M2. *The ratio from the stored numbers: PROVED that the
  pieces' ends suffice.* On a piece, `M / m ≤ √(1 + Q²) / min(1, q_min)` (`A max(1, Q) / (A min(1,
  q_min))` where `p = 2` all along), `Q` the greatest and `q_min` the least of `q⁺`, `q⁻` on it; each
  `q` runs one way on a piece (7.1, 7.12), so both are end values. **NOT PROVED:** the `f64`
  roundings in working `μ_i` out (B's status, closed by 7.15's build item 7). **7.15's R17 and R18
  change** for a named group (`[k_g]`, or `J_{k_g/8}(k_g, …) ∨ 0`): until `inclusio` encloses
  them, it must refuse a body with a named group, or `E` is not the body's field.
- **P7. At a group's boundary: PROVED continuous, field and shares.** The field is a composition
  of continuous functions. For `k_g > 0` the inner shares are continuous in the values (7.9 (5)),
  and so is the outer, so a point that passes from being nearest the group to nearest the rest
  of the body meets no step of slope (where every part's slope is continuous). `k_g = 0` makes
  the group the plain union of its parts, whose shares step where two members tie: a crease, as
  asked. Second derivatives step where a value enters or leaves the shares, as 7.9 says.
- **P8. The group at the outer level: PROVED.** `V_g ≥ min F − (k_g/2)(1 − 1/n) ≥ (d(x, S_g) −
  (w_g/2)(1 − 1/n)) / μ_g` where its members are under their `β_i` (`d(x, S_g) ≤ min s`: the
  group's solid holds its parts). So 7.5 (4)'s bulge holds for the outer join with the group read
  as one part of ratio `μ_g`, at a cost of `(w_g/2)(1 − 1/n)` more.

**(e) The chin, worked.** From FABRICA.md on the person's lane (section 4, "The construction, in
the one field"; man; woman): the neck's front is 18.8; 25.0 mm from the menton; the face column's
nearest point in the middle plane 7.2; 7.1; the jaws' lowest points 7.9; 6.4 mm off the middle
plane at the menton's height and depth. The chin is round, radius 10 mm, constant: `L = ρ = 1`,
`μ = 1`, its value its distance near it. The body's `K` = 20 mm, `T` far above.

*Lemma 4 (along a part's own normal).* Let `p` be a point of a convex part `c` whose field along
its outward normal reads its distance `t` (`μ_c = 1`), and `j` another part at distance `D`
from `p`, so `s_j ≥ D − t` at `p + t n`. (a) The exact join at `w ≤ D` fills no point of the
normal between `p` and `j`. (b) At a value width `k` with `j`'s ratio `μ_j`, the first point of the
normal outside the solid is within
`t̄ = (√k − √(k − c e₀))² / c²`, `c = 1 + 1/μ_j`, `e₀ = k − D/μ_j`
(0 where `e₀ ≤ 0`), when `c e₀ ≤ k` and `t̄ ≤ D / (1 + μ_j)`, with `j`'s value read as
`min(β_j, (D − t) / μ_j)`: the bound `F_j ≥ s_j / μ_j` holds only below `β_j` (7.3 (4)). The `t̄`
above is the second term's; it stands as stated where `β_j ≥ k + t̄`, since a value at `β_j` is
then `k` or more above `t` and has no share (7.9 (6)). **PROVED.** (a) By Lemma 1 the worst
case is `s_j = D − t`. On the half nearer `p`, `g(t) = w h²/4 − t` with
`h = (1 − (D − 2t)/w) ∨ 0` is `−t` where `h = 0`, convex where `h > 0`, `−(D − w)/2 ≤ 0` where `h`
reaches 0 and `w/4 − D/2 < 0` at `t = D/2`; so `g < 0` on `(0, D/2]` and the join's value
`t − w h²/4 = −g` is positive there; the other half is the same with the parts' roles exchanged. (b) By Lemma 1 the
join is at least `J_k(t, (D − t)/μ_j)`, which with `a ≤ b` is above 0 just past the smaller root of
`4k t = (k − D/μ_j + c t)²`, which is `t̄`. ∎ Where `c`'s own group dips its value by `δ` there,
`t̄` becomes `δ + t̄(D − δ)` (put `t − δ` for `t`).

1. **Today (no group; every face part joined at the body's width): fails, PROVED.** By Lemma 2's
   left side (`F ≤ s`) and Lemma 1, at the menton `G ≤ J_20(0, 7.2, 7.9, 7.9) = −2.860` mm (man)
   and `J_20(0, 7.1, 6.4, 6.4) = −3.358` (woman), given that no seam's width acts there. As `H` is
   1-Lipschitz, the surface is at least `|H|` away: **at least 2.29; 2.69 mm** with the person's
   divisor 1.25 (2.86; 3.36 where `G` itself is 1-Lipschitz). The person's text said about 2.8.
   *A finding on that text's numbers (the engine's arithmetic from its construction, not checked on
   a built body):* each jaw ends in a level cap, a ball of radius 10 about its end at the chin's
   axis end, 10 mm above the menton and 7.9; 6.4 to the side, so the jaw's flesh is
   `√(7.9² + 10²) − 10` = **2.744; 1.873 mm** from the menton, not 7.9; 6.4 (the text's "farther
   than `w_f`" is not so; the end ball is the chin's own end cap, buried in the chin, but its value
   still joins). With those, `G ≤ −4.9943; −5.4891` and `H ≤ −3.9954; −4.3913`: **the menton is
   buried at least 3.99; 4.39 mm today** (rounded down, a depth stated as "at least"; review 13).
   This is (e) 1's stronger bound; the 2.29; 2.69 above leave the balls out. The cause is `F ≤ s`
   and the jaws' end balls, not values reading short.
2. **With the face group at `w_f` = 3 mm** (the exact join at 3 mm, M1's side; the jaws' balls as
   above, the column at `7.2 − t`; `7.1 − t`, the worst way), the menton moves by at most
   **0.0074 mm (man) and 0.1471 mm (woman)**: well inside the tolerances. **Tolerances here and
   below are 1% of each sex's own `menton_sellion_length`: 1.226 mm (man), used as 1.2 (rounded
   down, safe), and 1.131 mm (woman)** (review 13: this list used 1.2 for both before). The
   widest group width that keeps the menton within its tolerance is **7.80 mm (man, at 1.2) and
   6.35 mm (woman, at 1.131)** (by the same join along the normal, in steps of 0.05 mm; numbers,
   not a closed form; reviews 6 and 13 recomputed them: 7.807, and 6.3507; at 1.2 the woman's was
   6.559); `w_f` = 3 passes both. This is the group's own solid ((c)); the body's is (e) 3's.
3. **The outer join with the neck at `K` = 20 mm (values), by Lemma 4 (b), the table at `δ` = 0:**

   | neck's `μ_n` | 1 | 1.25 | 1.5 | 2 |
   |---|---|---|---|---|
   | menton moves (man), mm | 0.02 | 0.41 | 1.07 | 2.67 |
   | menton moves (woman), mm | 0 | 0 | 0.17 | 1.02 |

   (Upper bounds, rounded up: 0.0192, 0.4044, 1.0692, 2.6619; 0, 0, 0.1624, 1.0189, closed form
   and brute force agreeing, review 13; the table gave 0.40, 2.66 and 0.16 before, rounded down.)

   (The table's movements are against the tolerances of (e) 2: 1.2 mm for the man, 1.131 mm for
   the woman.) **With `δ` the face group's value dip along the menton's normal and `ε` the
   tolerance, the tolerance holds if `μ_n ≤ (D − ε) / (√K − √(ε − δ))²`.** Rounded down (an
   upper limit): at `δ` = 0, 1.54 (man, 1.5436 at 1.2) and **2.05** (woman, 2.0543 at 1.131;
   2.0873 at 1.2, which this text gave as 2.09, rounded the unsafe way); with `δ` set to (e) 2's
   metric movement (0.0074; 0.1471 mm), **1.54 (man, 1.5405) and 1.97 (woman, 1.9707 at 1.131;
   it was 2.00 at 1.2)**. "If", not "iff": it is exact only
   for the worst case Lemma 4 bounds (`s_j = D − t` and the neck's value at `s/μ_n`). **`δ` in
   values is NOT PROVED:** the column, 7.2 mm away, reads `7.2 / μ_col`, so (e) 2 and (e) 3 taken
   together are not proved. The value width that keeps it at a given `μ_n` (`δ` = 0) is
   `K′ = (√ε + √((D − ε)/μ_n))²`, an upper limit, rounded down: 27.99 mm (man, 27.991) and
   35.39 mm (woman at 1.131; 35.688 at 1.2) at `μ_n` = 1 (the body's 20 mm acting metrically
   already meets it), 16.49 (man, 16.499) and 20.41 mm (woman at 1.131; 20.658 at 1.2) at 2.
   (The woman's two at 1.131 are the corrector's arithmetic from this formula, not re-checked by
   a reviewer; the text before gave 35.69, 16.50 and 20.66, rounded up.) **NOT PROVED here:**
   the neck's `μ_n` and `β_n`, and every other part outside the face group within the band at the
   menton (with the skull outside the group, the head's divisor 5.5 needs
   `D ≥ (√K − √ε)² μ_head + ε`, that is `D ≥ 11.41 μ_head + 1.2` mm (man; 11.402 rounded up) and
   `D ≥ 11.62 μ_head + 1.131` mm (woman); with (c′)'s
   rule the skull is inside and this condition goes, (e) 5): read on the built body by the head's
   build item, which refuses the head by name where they fail. G2's build item does not change the
   outer width.
4. **The neck and jaw join beside it,** if the outer width there were narrowed from 20 mm to
   `K′`: by Lemma 3, for the jaw's underside meeting the neck's front at 90° and at 120° (the
   engine's assumption for that angle), with exact fields (the least, Lemma 2's left side; with
   values up to `μ` times more): at 20 mm the fill's bottom is 7.07; 5.77 mm out with a fillet
   whose bottom radius is 14.14; 34.64 mm; at `K′` = 16.5 mm, 5.83; 4.76 and 11.67; 28.58 mm: still
   a soft fillet, no crease seen. At the face's own 3 mm it would be 1.06; 0.87 mm with a bottom
   radius of 2.12; 5.20 mm: a crease under the jaw. **So the face group joins the neck at the
   body's width, not at its own.**
5. **With the skull inside the group** ((c′)'s rule; the engine's own working, unreviewed). *What
   stays:* (e) 1 is today's body and does not change. (e) 2 is M1's side, the exact join at the
   metric 3 mm, which holds whatever the members' ratios (Lemma 2's right side, through
   `k_g = w_g / μ_g`), so its 0.0074; 0.1471 mm stand **if the skull's flesh is at least
   3 + 2 × 0.1471 = 3.30 mm from the menton**: along the normal up to `t̄` the chin reads at most
   `t̄` and the skull at least `D_s − t̄`, so a skull with `D_s ≥ 3 + 2 t̄` is 3 mm or more above the
   least and has no share (7.9 (6) at the metric width). **PROVED as an implication**; the skull's
   distance is not in FABRICA's construction (the head's bone stops at the ear, HANDOFF, so it is
   likely far; not measured). (e) 4 is the neck's join and does not change. *What changes:* in
   (e) 3 the head leaves the list of parts outside the group, so the condition
   `D ≥ 11.41 μ_head + 1.2` goes and the neck is the only outside part to read (with the trunk, if
   it reads within `K` of the neck there). The group's ratio is now at least the skull's,
   `μ_g ≥ L_head = 5.5`, so `k_g ≤ ↓(3 / 5.5) = 0.545`. By 7.9 (4) the group's value is at most
   `k_g / 2 ≤ 0.273` below its least member: **PROVED**, but it does not settle `δ` unless the chin
   is the least member along the menton's normal. *When the chin is the least* (review 13, by
   `check13`; each member's value read as at least its metric distance over its ratio, Lemma 2's
   step, below its `β`): the chin reads `t`; at `μ_jaw = 1` a jaw's value is its distance
   `√(a² + (10 + t)²) − 10` (`a` = 7.9; 6.4), which exceeds `t` for every `t` (by at least 2.51;
   1.70 mm on `[0, 1.2]`), so a jaw never reads under the chin there (this text said before that
   the woman's jaw balls "may read under `t` past `t ≈ 0.94` at `μ_jaw` = 1": false; 0.94 was the
   Lipschitz worst case `1.873 − t`, not the exact case). Over `t` up to 1.2 mm (which covers the
   woman's 1.131), the chin is the least member **iff** the jaws' `μ_jaw ≤ jaw(1.2) / 1.2` =
   **3.09 (man), 2.42 (woman)**; the column's `μ_col ≤ (7.2 − 1.2) / 1.2 = 5.00`,
   `(7.1 − 1.2) / 1.2 = 4.92`; and the skull's `(D_s − 1.2) / μ_skull ≥ 1.2`, that is
   **`D_s ≥ 1.2 (1 + μ_skull)`, 7.8 mm or more at `μ_skull` = 5.5**. That skull condition is the
   one the head reads: it is stricter than, and implies, the 3.30 mm above, which is (e) 2's metric
   condition only. When all of them hold, **`δ ≤ 0.273` gives `μ_n ≤ 1.42` (man, 1.4291 at 1.2) and
   1.89 (woman, 1.8986 at her 1.131; 1.93 at 1.2)** by (e) 3's formula, rounded down: PROVED as
   an implication; none of its premises is read on a built body. *The price:* (c)'s least fill
   falls to `X(w_g / μ_g)`, at a value width `k_g` = 0.545 mm here (a width, not a fill: the fill
   it guarantees is 0.136 mm between a flat pair and 0.193 mm at 90°), so joins inside the face
   that must stay soft are no longer soft by construction; that is look, read on the built head.

*For the features text's author* (FABRICA.md on the person's lane, `m6-homo`; it is corrected
there, not here): **FABRICA's "nothing is added at the menton by the jaws" (the "menton is the
chin's" bullet) is false: its 7.9 and 6.4 mm are distances to the jaws' lowest points, not their
nearest; the nearest are 2.744 and 1.873 mm** (the jaws' end balls, (e) 1), under `w_f` = 3 mm,
so the jaws do act at the menton, by the 0.0074; 0.1471 mm of (e) 2.

**(f) Creases that must survive.** For a groove of depth `d` (along its bisector, from its crease
line to the surface it is cut into) and opening `θ`, whose faces are planes over the fill and
whose parts lie inside their faces' half-spaces, a group of metric width `w` keeps at least a
fraction `f` of the depth if (and only if for planar parts with `μ_g = 1`)

`w ≤ 4 (1 − f) d sin(θ/2)`,

and for a cusp (two round parts touching, `d = r`) if `w ≤ 4 d (√(1 + (1 − f)²) − 1)` (from
`y* ≤ (1 − f) r` solved). **PROVED**: Lemma 3's `r*` and `y*` at the metric width (Lemma 2's right
side holds them whatever the members' ratios). For `f ≥ 1/2` the fillet stays on the groove's
faces (`w / sin θ ≤ d / cos(θ/2)` is `w ≤ 2 d sin(θ/2)`). **For the group's own solid only
((c)):** on the body these widths are kept where (c′)'s band does not reach, that is where every
part outside the group is farther than `b_h` (`μ_h K` where it alone shares in its group). A part
outside reading within `K` can undo it: review 6's probe, a 60° crease at `w_g` = 3 mm with an
outside part reading 10 mm at `K` = 20 mm, moved the bottom 4.93 mm against the group's 1.50 (2.22
at 15 mm, 1.50 from 20 mm on). Whether the face's creases meet that is read on the built head, by
the head's item. Largest `w` in mm:

| `d` | keep `f` | 30° | 60° | 90° | 120° | cusp |
|---|---|---|---|---|---|---|
| 1 mm | 1/2 | 0.52 | 1.00 | 1.41 | 1.73 | 0.47 |
| 2 mm | 1/2 | 1.04 | 2.00 | 2.83 | 3.46 | 0.94 |
| 5 mm | 1/2 | 2.59 | 5.00 | 7.07 | 8.66 | 2.36 |
| 1 mm | 0.9 | 0.10 | 0.20 | 0.28 | 0.35 | 0.020 |
| 2 mm | 0.9 | 0.21 | 0.40 | 0.57 | 0.69 | 0.040 |
| 5 mm | 0.9 | 0.52 | 1.00 | 1.41 | 1.73 | 0.10 |

So the person's `w_f` = 3 mm keeps 79% of a 5 mm fold at 90°, may fill a 1 mm lid crease at 60°
(it surely does when `μ_g ≤ 1.5`: the least fill's `r*` at `w_g / μ_g` is `1.5 / μ_g` mm at 60°,
Lemma 3) and fills
at most three quarters of a 2 mm lip line at 60° (its bottom moves at most 1.5 mm; each "fills"
here is the upper bound of M1's side, the least being `X(w_g / μ_g)`); those need a narrower group of their own or
carving (FABRICA's G1). Fingers of radius 8 mm touching keep half their cleft for `w ≤ 3.8` mm,
and two fingers less than `w/2` apart are webbed across.

**(g) Cost and limits.**

- *A reading:* where a body with named groups has no seam it now takes the grouped path (already
  built: groups counted in a `u64`, values placed, one join per group present among the kept
  values, then the outer join) where it took one join; no new function beyond 7.9's differences,
  sums and one division a join. A named group with no seam asks no seam's width.
- *The part limit:* unchanged. A join takes at most `MAX_PARTS` (64) values; groups are named by
  their least part (`u8`, under 64) and counted in `u64` masks. Fingers in the field (FABRICA's
  C12, 128 parts) need wider masks and joins: not this section's.
- *The cull and the enclosure:* `ε = T + 7K/2` (P4); R14's `ε` stands, with its "no seam / with
  seams" read as "no group of two or more parts / with groups"; R17 and R18 take `k_g`.
- *What would make it not an extension of today's groups and seams:* nothing found. `widths`
  takes the group's softening from the group in place of `K`, and the base is set where each
  group's width starts (P4's 6 and 7); `make_groups` starts from
  the named groups before it joins through seams (a seam across a named group's border being
  refused first); `grouped` is unchanged. New at build: each part's `μ_i`, from the same stored
  numbers as `L` and `R`. The mesher reads the field only: no mesher work.

**(h) Checks a coder must write.** In closed form, each body also built without the named group
as its control:

1. *Two balls* (swells of radius `r`, `μ = 1`), centres `2r + g` apart, in a named group of width
   `w`: on the plane between them the surface is at `√((r + w/4)² − (r + g/2)²)` from the axis,
   and they are bridged iff `g ≤ w/2`; the control at `K` likewise with `K`.
2. *A ball on a flat part* (a wide flat bone, `μ > 1`): sampled points outside both, with each
   distance found apart from the code (the sphere's exactly, the flat part's by search as
   `caro::tests` does): every filled point has its least distance `≤ w/4` and its two distances
   within `w` (M1, M2), and every point of `X(k_g)` is filled.
3. *A wedge:* two balls of radius 1 m (swells, `μ = 1`) whose surfaces cross at 60°, 90° and
   120°: the surface on the bisector of the crease **no more than** Lemma 3's `r*` (at the metric
   `w` = 3 mm) from the crease line plus the field's counted slack: one-sided, which M1 proves for
   convex parts. (A two-sided `w² / R` was written here first; it is asserted, not derived, and is
   not checked.)
4. *Two round bones crossing* in a group at `w` and the same pair, one inside the group and one
   outside: the second joins at `K` (Lemma 3 with `K`).
5. *Nothing else moves:* every existing test body and homo's median man and woman, with no named
   group, give the same bytes as before (field values, reach, divisor, mesh hashes).
6. *Order:* a body's parts and its groups' members listed in any order give the same values bit
   for bit.
7. *Bound and cull:* random bodies with named groups, with and without seams: the field changes
   no faster than the distance over a million pairs, and the culled value equals the whole bit for
   bit.
8. *Whose surface:* a body with a named group of two and no seam, where a part of another group
   reads between `K` and `2K` below a member that keeps a share: `cujus` does not call it another's.
9. *Refusals by name:* a part in two groups, an unknown part, `w_g` outside `[0, K]`, a seam across
   a group's border, B7 failing.
10. *The body against the group's solid* (pins (c)'s last bullet and (c′)): a group crease (two
    planar-faced parts at 60°, `w_g` = 3 mm) with a part outside the group whose value there is within `K`:
    the body's crease bottom moves past the group's alone (the probe's 4.93 against 1.50 at a
    10 mm value, `K` = 20 mm), and with the outside part farther than its band (`b_h`) the two
    agree.
11. *Check 7 through `with_keep`* (the mesher's path, P4's 4), with a seeded fault that leaves
    `with_keep` keyed on seams.
12. *`Flesh::shares` on a seamless named group* (P4's 5 and 7): its value is `value`'s bits and its
    `grouped` flag is true, with a seeded fault that leaves `shares`' base at `K`. Check 1 does not
    reach `shares`.
13. *A group of width 0:* the union of its members, with the shares stepping where two members tie
    (P7).
14. *`joint_smooth` refused* where a joint across a group's border is given `Joint::smooth = K`
    and `K` is over both bones' reaches ((c), its seams).

*Seeded faults, each seen failing:* `k_g = w_g` (no division by `μ_g`): check 2. `μ_i` from `L`
alone (`ρ` dropped): check 2 with a flat part of `L = 1`. The grouped switch left on the seams:
checks 7 and 8. The outer join at the group's width: check 4. The softening of a named group's
width at `K/8`: a named group with two seams of nearly `k_g`, whose width must stay at least
`k_g (1 − 1/16)` where both act. `with_keep` left on the seams: check 11. `shares`' base left at
`K`: check 12.

**(i) The build items: two, one coder each** (review 6 split the one item: it overran what every
recent coder held).

- **(A) The plumbing.** In `caro.rs`: a `Group` (members as `PartOf`, a metric width) and
  `Flesh::with_groups` (`jointed` calls it with none); `k_g` from the **safe ratio**
  `μ_i := L · R₀ / m_min`, with `R₀` the `R` before 7.9's `δ` widening and `L` read as one over
  the least knot under 7.13 (safe from the stored numbers with no new proof, since `R₀ ≥ |o| + M`
  and `R₀ ≥ κ M_end`; looser than P6's: 1.2 for a jaw tapering 12 to 10 mm where `ρ = 1`), and
  `β_i` (the safe ratio bounds `μ_i` as defined under *Words*, the ratio at a point; it does not
  bound the product `L ρ κ`, and need not: review 7); refusals `group_empty`,
  `group_part_unknown`, `group_part_no_flesh`, `group_part_twice`, `group_part_in_two` (the other
  group in `CaroError::other`), `group_width`, `group_seam_across` (the second bone in
  `CaroError::other`; with `joint_smooth`'s condition, (c)'s seams), `group_regime`; `make_groups` seeded by the named groups; each group's base and
  softening, the switch from "any seam or any named group of two or more" and the divisor from
  seams alone, **at all seven places of P4**; accessors for a group's width and ratio. In
  `nervus/cujus.rs`: the grouped rule from that switch. In `inclusio/totum.rs`: a body with a
  named group refused by name until R17 and R18 take it. *Changes:* a body may name groups, and
  every reading of one (value, cull, mesher's path, shares, whose surface) takes the group's width;
  a body with none is unchanged. *Held by:* checks 1 and 4 to 14, check 5 (existing bodies bit for
  bit) above all, and the seeded faults of the switch on seams, the softening at `K/8`, the outer
  join at the group's width, `with_keep` and `shares`' base.
- **(B) The ratio.** P6's per-piece bound in `f64`, rounded the safe way, with `κ` and local
  knots, in place of (A)'s safe ratio; B7 checked at build, and the build's report of `μ_g` and
  the member that sets it. *Changes:* a smaller `μ_g` where sections are not round, so a larger
  `k_g` and more least fill (never more than M1's `w_g / 4`). *Held by:* checks 2 and 3 (3
  one-sided), and the seeded faults `k_g = w_g` and `ρ` dropped; and a check with a bone whose
  ratio peaks between stations (review 13's: `q₊` 0.98, 1, 4, `q₋` 0.30, 0.25, 1, the piece
  before the middle station 0.02 long; 4.0 at the stations, 4.577 inside: 4.57654, 4.57741 and
  4.57663 at `f` = 0.20, 0.21 and 0.22), where the bound must be at least the supremum, with the
  seeded fault "the ratio read at stations only" seen failing. The same check holds (A)'s
  `m_min` as the least half size anywhere along the bone. Check 3 (the wedge) stays owed to (h):
  (B) does not reach it, since swells keep `r_max / r_min` bit for bit, so the wedge of two
  swells reads the same under (A) and (B).

**Not in either item:** the recipe's word for a group and `model_schema`; homo's head, hand and
foot groups ((c′)) and their bands read on the built body; the enclosure of named groups; the
head's check of (e) 3 and (e) 5.

**What the head's coder must read on the built body first** (review 13; the preconditions of
every head build item, here and in FABRICA.md's "Features at the nodes"; none is read yet):

1. Each face-group member's `μ_i` from the pointwise bound (*Words*; (i) (B)), not from station
   values; `μ_g` and the member that sets it; B7 for every member, the skull included.
2. The neck's `μ_n` and `β_n`, and the neck's and the trunk's distances and group shares at the
   menton: `μ_n ≤ 1.42` (man), 1.89 (woman, at her 1.131 mm), `β_n ≥ 21.2` mm, the neck alone
   sharing in its outer group there, and no other outside part within its band.
3. The skull's metric distance from the menton (3.30 mm or more, (e) 2) and its value along the
   normal (`D_s ≥ 1.2 (1 + μ_skull)`, (e) 5); the jaws' `μ ≤ 3.09; 2.42`; the column's
   `μ ≤ 5.00; 4.92`.
4. The jaws' real nearest distance to the menton (2.744; 1.873 mm is the engine's arithmetic from
   FABRICA's construction, (e) 1).
5. The node intervals' widths against the tolerances: a number is met only when its interval lies
   within its tolerance. 1% of `menton_sellion_length` is 1.226; 1.131 mm, and the menton's
   movement may use nearly all of it, while today's widest node interval is ±2.0 mm. **Node
   intervals of up to ±2 mm cannot hold a 1.13 to 1.23 mm tolerance at the menton: the head's
   landmarks need a narrower band there, or the tolerance is judged by the field instrument
   (FABRICA's extremum instrument), not by a node.**
6. The neck's girth at and below `T` with the head–neck joint as built (no seam across the
   border, so 7.5 (4)'s ring, (c)), with and without the group, against `neck_circumference`.
7. The tragion's built half breadth against `w_t` (FABRICA, O1, settled there as a build
   requirement): the chin arc's half-ellipse check gives 331.4; 307.3 mm at `w_t`.
8. Whether the tragion nodes are vertices of the chin arc's hull (FABRICA's arc instrument, which
   refuses by name where they are not).
9. `m_min` in the code taken anywhere along the bone, not at stations (*Words*).

**What stays open.** NOT PROVED: the `f64` roundings in `μ_i` (P6); the neck's and the head's
ratios and distances at the menton ((e) 3); the group's value dip `δ` at the menton in values,
so (e) 2 and (e) 3 together ((e) 3, (e) 5); the skull's distance from the menton, 3.30 mm or more
metric for (e) 2 to stand with the skull inside, and `D_s ≥ 1.2 (1 + μ_skull)` (7.8 mm at 5.5) for
the chin to be the least member, with the jaws' `μ ≤ 3.09; 2.42` and the column's
`μ ≤ 5.00; 4.92` ((e) 5); the neck's `β_n` and ratio, so the head's band,
and the wrist's and ankle's bands ((c′)); the jaw's distance from the menton is the engine's
arithmetic from FABRICA's construction, not read on a built body ((e) 1). Not designed: **an outer
width local to a group** (the root's width narrowed near a group, as 7.8's first form narrowed it
near a joint), needed if (e) 3 fails, or if a part outside the group reads within `K` at a crease
that must survive ((c), the group's own solid), that is if (c′)'s band is too wide on the built
body: its field would change by at most
`1 + Λ/2` inside and `Λ/2` more at the root, so its divisor would be `1 + Λ` (7.7 and 7.9 (3)),
its cull 7.9's with widths at most `K`, and which region it covers is not decided. A flat member
lowers its group's least fill (c). 7.12's `4k`, if loose, makes `μ_i` larger than it need be, and
so `k_g` smaller: safe.

**A fault of the code, fixed (not of this text; review 13).** A named group of one part is
inert in value ((c): `V = F` at any width), but the build refused `group_seam_across` for any
named group, one part included: naming a lone part that has a seam to a neighbour refused a body
that built before. Fixed in `0c52abd6`: one-part groups are exempt from that refusal (they have
no inside to keep apart), held by `a_lone_named_part_with_a_seam_builds_as_without_the_name`
(`caro/tests/groups.rs`: such a body builds bit for bit as without the name, and a seam into a
group of two is still refused).

## 8. Where the same facts are published

For credit, and for a reader who wants more. Details of each (links, licences, what each
states and where) are in [the citations](../research/library/I6-distance-fields-citations.md).

- That a signed distance is 1-Lipschitz, and what a swelling keeps: Bálint, Valasek and
  Gergó, "Operations on Signed Distance Functions", *Acta Cybernetica* 24(1), 2019.
- That a 1-Lipschitz field is a safe step for tracing a ray, and the words "distance bound":
  Hart, "Sphere tracing", *The Visual Computer* 12(10), 1996.
- Unions, meetings and cuts as bounds, and how far they can fall short: Bálint, Valasek and
  Gergó, "Operations on Signed Distance Function Estimates", *Computer-Aided Design and
  Applications* 20(6), 2023.
- Raising and turning a plane field, and the polynomial and exponential joins with their
  widths: Quilez, "distance functions", "2D distance functions" and "smooth minimum"
  (iquilezles.org).
- Smooth joins that keep the Lipschitz condition: Dekkers, van Overveld and Golsteijn,
  "Combining CSG modeling with soft blending using Lipschitz-based implicit surfaces", *The
  Visual Computer* 20(6), 2004 (the journal's abstract only was read; its proof was read in
  the authors' free technical report of 1996).
- The exponential join's limits as a numbered result: Molnar and Ames, *IEEE Control Systems
  Letters* 7, 2023 (Theorem 4); Rabiee and Hoagg, *Automatica* 171, 2025 (Proposition 1);
  Igel, ICML 2024 (equations 5 and 6).
- The quadratic join's quarter of `k`: Li et al., "SDFStent", *Computer Methods and Programs
  in Biomedicine* 287, 2026.
- The join of any number of values of 7.9 is the least over the simplex with a quadratic
  penalty, which machine learning calls "sparsemax", and its working out is the projection onto
  the simplex: Held, Wolfe and Crowder, *Mathematical Programming* 6, 1974; Duchi, Shalev-Shwartz,
  Singer and Chandra, ICML 2008; Martins and Astudillo, ICML 2016. Named from memory by the
  body's builder, not read for this page; every step is proved in 7.9.
- The cubic join's sixth of `k`, and the general `k / (2n)` of 5.2: stated as a result in no
  peer-reviewed paper found. It is proved above.

## 9. How this page was checked

A proof is checked by someone who did not write it. A model that wrote none of this page
read every statement and proof, searched for counterexamples with code of its own, and
seeded faults into the test (2026-11-20). It found the numbered statements 2.1 to 5.5 and
5.7 true, and four things wrong, all corrected above:

- **5.6 was false as first written**: it said a smooth meeting is "eaten back by at most
  `D` where they cross". That needs both fields exact inside, and it eats wherever the
  fields are close in value, not where the surfaces cross.
- **Section 6 said a box widened by `D` bounds a smooth join**, without the condition 5.4
  carries (fields exact outside). A join onto a meeting can bridge a gap of any width along
  a thin edge. This one was on the unsafe side: a box too small.
- **Section 6 gave `(n − 1) D` for `n` joins** where 5.5 proves it for `n` fields: one dip
  too few.
- **Section 6 said a turned form is exact when the figure's own distance is**, where 4.2
  needs the figure with its mirror image.

It also found two proofs with a step missing (3.3: that no point of the meeting's surface
is nearer; 5.2: that the slopes exist on the two lines, not only their limits), now
written in, and that the mirror image, the smooth meeting, joins in space and the count of
nested joins were held by no real test: they are now. Smaller errors it found, all
corrected: the join's `ψ` written wrongly beyond `|t| = k`; degree 1 not excluded; a
sentence that implied higher degrees are smoother than twice differentiable; a gloss in
5.4 that read "values" as "places"; a slip of sign in 4.1; a sentence on the wedge that
contradicted itself; and a credit to a paper whose text had not been read (section 7 now
says which text was).

**A second model, which wrote neither the page nor the first review, then checked the
corrected page** (2026-11-20) and found it sound: no numbered statement false, every proof
proving its statement, and each of the first review's findings mended at its cause. It
held the page against probes of its own (among them 3,000 random trees of every operation
with bounds for leaves, whose field never changed faster than 0.999995 for one) and seeded
eleven faults into the test, one at a time. What it found, all minor and all taken up
above:

- **Three sentences said less than is true** (on the safe side): that a join "is a bound
  and not the distance" (two discs with one centre join into an exact disc), that a
  meeting or a cut "has no such ratio at all" (each has one; no one ratio serves all), and
  that a smooth meeting eats "wherever the two fields are within `k`" (it eats along the
  meeting's surface, where they are).
- **A fact the modeller leans on was missing**: a chain of polynomial joins with one width
  dips by less than that width however long it is, where a tree of them does not. It is
  5.5's second part now, with its proof and a test.
- **5.2's step to the second derivative** used the fact about a line on `ψ′` without saying
  that `ψ′` is continuous.
- **One test could not fail for the fault it was named for**: the slope through a join was
  measured across the line of equal fields, where any function that treats its two fields
  alike reads the same. It is measured from each side now, and the test shows that the
  plain lesser fails it.

**The page was then held against the modeller's own boxes by builds** (2026-11-20; a third
model, which meshed each case twice, inside the modeller's box and inside one wide enough
for the whole surface). It showed that section 6 still said one thing wrongly for the
modeller: that a join onto a meeting or a cut needs its reach "taken from the field, not
from a box". A meeting is at least each field it is made of, so boxed by its operands it
needs `D` and no more (5.4's fourth point, new); and it found that a pair needs only one
exact part, at the price of the whole width (5.4's fifth point, new, proved above). What
does lose surface in the modeller is the uneven scale of 2.5: two parts stretched ten to
one and joined, or one such part swollen, pass the box, because the box was widened by the
level and not by the level over the ratio. That is the modeller's fault and not the
page's; it is recorded with the modeller
([PROCEDURAL_MODELLING.md](PROCEDURAL_MODELLING.md), tier 3).

**Section 7 has not yet been read by a model that did not write it** (written 2026-11-28 by the
body's third builder). The convolution papers that shape a body round a skeleton state no bound
on their fields' slopes ([R8-B1](../research/library/R8-B1-convolution-fields-slope-bounds.md));
section 7 takes none from them and none from sphere tracing's, whose fifth theorem is misprinted
in the copy read (the form its proof gives is what R8-B1 records).

Nothing on the page follows a source's wording.
