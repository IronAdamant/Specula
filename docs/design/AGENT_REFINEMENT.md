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
