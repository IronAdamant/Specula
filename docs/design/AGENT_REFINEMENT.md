# Specula refinement: from observation to a playable change

2027-01-01 (Sydney) · Baseline `b6d31193` · Feature scope closed.

An agent should be able to locate a defect cheaply, measure it in the right coordinate
system, edit the right object, and hand off evidence another agent can reproduce.
The human chooses the style and intent. A second role should be able to continue from
the evidence without guessing what the first saw. Sepulcra is the integration fixture.

This follows the [rebuild](ROOT_CAUSE_REBUILD_PLAN.md) and [discovery ledger](discovery.md).
Do not rerun the design from scratch: the baseline already implements waves 0–6, but
its commit records 19 failing tests. The earlier green Sight milestone is not this baseline.

## Execution order and acceptance tests

1. **Make the measurements trustworthy (DISC-D/E).** Start with the two-sided
   roughness audit. For per-view medians `r_i`, require `min(r_i) >= floor` and
   `max(r_i) <= ceiling`. Only light-dependent vibrancy uses the best view. Reverse
   capture order, plant faults on opposite sides, check signed deltas, view and pixel
   attribution, and keep the healthy control. Compare cheap reports to full evidence.
   Compare hair coverage in actual opaque colour/depth and ID passes at subpixel scale;
   CPU triangle masks alone do not establish agreement.
2. **Keep measurements attached to their source (DISC-A6/A7/A8/C1).** Check eyelid,
   tongue and jaw ownership against the hybrid evaluator, including partial blinks.
   Test grip shape round trips and model/world units at multiple scales. Check that the
   evaluated pose, rendered surface and exported geometry agree before tuning a mesh.
   Trace rest intersections, grip, drape and remaining v4–6/showcase failures separately;
   use the original poses, seeds and budgets, not a better-looking substitute.
3. **Preserve intent across execution.** An allowed ladder must remain the chosen link
   through path reconstruction and crowd motion even beside an excluded jump. A parallel
   behaviour with only terminal children must not run forever. Test restore and the
   ordinary successful cases as well as the counterexamples. Keep replay deterministic.
4. **Prove the game can leave the editor.** Restore the SDK-only example build without
   permitting module build scripts. From a clean scaffold, build the default player,
   export, play past title, save and reload. Apply a strings-only delta and check that
   base assets, modules and save still work. Exercise mixed asset roots with a mod.
   Separately check portable data round trips; a runnable binary is not editable source.
5. **Prove a handoff.** On one real change, have a builder record the frame, revision,
   entity, units, expected range and measured delta. Have a second role find it via
   numbers/ASCII first, request a line map, heatmap or image only as needed, repair it
   through the write policy and replay. Record requests, bytes, timing and game state
   before/after; check a 2D, raised 2.5D and 3D case with existing tools. Verify the
   low-end performance budgets independently of artistic style.

## Verification and stopping rules

- Rust only, workspace dependencies only, pinned toolchain. Keep the existing command
  surface and limits. No new feature work, weakened thresholds, masked checks or
  unverified visual claims. Keep new modules under 500 code lines.
- Work in independently testable commits. Reproduce a failing control, fix its cause,
  then run the affected suites. Distinguish stale expectations from production defects.
  Do not iterate on coupled constants after three failed attempts; record the missing
  measurement and return to its source.
- Run `cargo run -p specula-examen -- gate` after committing. Record skipped GPU checks
  separately; require real Vulkan captures and independent visual review for rendering.
  Require the full gate, live checks and hardware evidence before declaring the phase done.
- Record what actually ran below, including blockers and unresolved baseline failures.
  A focused pass never closes an untested downstream item.

## Execution record — 2027-01-01 (Sydney)

**Status: open.** Code through `4b0171fb`, Rust 1.100.0, Windows GNU. No external
packages added. The full gate found no Vulkan adapter. CPU results below are not
evidence that the GPU drew the same pixels.

`examen gate --no-gpu --jobs 2` passed Windows and Linux-target Clippy with
warnings denied, the 50 speed checks and both debug and release builds. Its first
workspace run had eight failures, including two standalone builds unable to select
Cargo outside the checkout. After the socket and rein fixes, `examen gate --no-gpu
--jobs 2 --only tests,repeat,slow` ran all 320 test binaries with the directory
containing `rustup which cargo` first on the process PATH (no default changed).
**7,200 passed, five failed.** All five 12-thread engine repeats and the delayed
worker pass succeeded (1,815 passed, seven ignored per run). These are separate
runs, not a green gate. The 19 failures above were recorded by the baseline commit,
not measured on this machine.

### What changed and how to check it

- **Sight.** The roughness audit retains both extrema and locates the offending
  view and pixel, including when capture order is reversed. The 184 Sight library
  tests passed. Opaque hair shading, form and ID now use one coverage calculation.
  `examen shaders --check` passed all 60 shaders. The thin/wide strand tests need
  hardware. The showcase now uses the per-submesh eyelid and tongue transforms.
- **Geometry.** glTF and AssetIR carry active atomic and corrective morph geometry;
  this does not export the driver formulas. Hand surface measurements were being
  treated as glTF attachments (54 false socket errors on the Cavalier). The exporter
  keeps declared sockets and leaves measurement probes in the model. The Map 4
  audit, triangle-count round trips through GLB, OBJ, STL and USDA, and deterministic
  CPU turnaround test passed. This is not a lossless project conversion.
- **Hands.** On each of the six original `bend` percentile bodies, 24 rest
  intersections came from `hand.ring_pip` against `hand.little_pip`. Bounding the
  widest standard control ring by half the adjacent knuckle pitch reduced that to
  zero with zero flips. Functional motion, fist and pinch tests passed. Explicit
  grip shapes now survive parsing, replay and saves; scaling an actor no longer
  scales model-space radii twice. A pinch on the same rein as a mount used to curl
  the fingers twice (2.598 mm penetration at the index finger). One solve now supplies
  both reports; the Cavalier passes. The Sentinel still fails opposition below.
- **Sepulcra.** Fitting armour detail to the body removed 2,064 triangles per
  character, keeping rims and rigid weighting. Cavalier: 17,548 → 15,484 (cap 15,500);
  Sentinel: 16,548 → 14,484 (15,000); Archon: 14,676 → 12,612 (13,000). The Archon's
  collapse rest offset now follows the skinned support point: gap 39.61 mm → under
  0.01 mm. Original Map 4 budgets, motion and distinct-silhouette tests passed.
- **Simulation.** Route reconstruction, crowd movement, overlays and restored
  agents keep the selected off-mesh link. Parallel behaviours terminate when no
  child can change the result. Tests include the excluded jump beside a permitted
  ladder, and all-terminal outcomes below both thresholds.
- **Delivery.** Ambulo builds through the checked Cargo graph. Unrelated workspace
  build scripts no longer block it; reachable build code is refused. New projects
  locate the player in the engine checkout. The default export and strip tests
  passed, including a strings-only patch, unchanged modules and assets, and refusal
  of changed module bytes. A sealed patch base uses the verified bytes. Mixed-root
  reads now respect later mounts and deletions. Map 4 world save/load preserved
  its state hash. Playing past the title and reloading a save across the patch
  still need a live run.

### Remaining measurements

1. **Grip (`facs56_viseme_grip`, `map4_dogfood_e2e`).** The real hammer and
   Sentinel hilt both reached the fallback at an opposition dot near +0.139.
   The hilt gap was only 0.553 mm: proximity does not establish opposition.
   Forcing opposition in a diagnostic trial left an 18.31 mm gap (limit 4 mm);
   the trial was discarded. Actual posed skin penetrated the cup and spear by
   4.689 and 8.443 mm (limit 0.50 mm) despite good analytical contact. Compare
   signed distances at the **same skinned vertices** and joint angles before
   changing the solver again. Keep the curl ordering and all contact limits.
2. **Jaw and lip seal (`bend`, `sight_v4_cross_domain`).** At 35° open, 208
   male and 206 female triangles flip (ceiling 70); at closed rest the CPU audit
   still sees six tongue pixels (expected zero). Locate faces by loop, then
   compare rest geometry, bind weights and deformed positions before changing
   the lip or oral cavity. Do not hide the tongue or relax the sweep.
3. **Ear (`homo::caput` wave 3).** The male hero concha measured 2.92 mm on the
   mid-ear section against a 6 mm scale-adjusted minimum. Check the section
   against the generated bowl and rim, not just the outer bounding box.
4. **Live evidence.** The showcase, GPU Sight proofs, low-end frame budgets and
   the two-role 2D/2.5D/3D handoff in step 5 remain unverified. Repeat on Vulkan
   hardware; retain frame IDs, trace spans, byte counts, changed state hashes and
   independently reviewed captures. A clean skip is not a visual pass.
