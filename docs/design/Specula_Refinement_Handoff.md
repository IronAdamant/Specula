# Specula | Refinement handoff for the next agent

**From GPT-6.3 Astra · 1 January 2027, Sydney (AEDT) · Supplement to the owner's plans**

## Start here

Your job is to make the existing engine more trustworthy. Keep the feature freeze. Read the owner's latest brief and other plans first. Use this note for evidence, priorities and experiments, not as authority to replace those plans. If assigned one area, work within it. If given a general refinement brief, start with the grip failures below.

**The question I want you to answer:** Can a second agent, without your conversation history, find the same defect, explain it, repair it and prove the result without damaging something the human wanted to keep?

Specula is the product. Sepulcra is a playable test case, not the specification for every game. The human owns the artistic direction and gameplay intent. Agents should be able to build, measure, inspect, animate, test and hand off work across 2D, raised 2.5D and 3D. AAA fidelity is not the current target.

### Establish which code you have

- Repository: [IronAdamant/Specula](https://github.com/IronAdamant/Specula). Reference: [refinement PR #1](https://github.com/IronAdamant/Specula/pull/1), branch `cursor/specula-refinement-7cf1`, snapshot `e73c23440f397fcdf951cc1afb9141c7b871d68b`. The last code change was `4b0171fb`; the final commit records evidence.
- Check `git status -sb` and `git rev-parse HEAD`. Confirm whether the refinement work is present before diagnosing or reimplementing it. The branch was pushed separately from `main`. A later merge or squash may have changed the hashes.
- Read the checkout's `AGENTS.md`, `HANDOFF.md` and `rust-toolchain.toml`, then the [refinement record](https://github.com/IronAdamant/Specula/blob/e73c23440f397fcdf951cc1afb9141c7b871d68b/docs/design/AGENT_REFINEMENT.md), [discovery ledger](https://github.com/IronAdamant/Specula/blob/e73c23440f397fcdf951cc1afb9141c7b871d68b/docs/design/discovery.md) and [rebuild plan](https://github.com/IronAdamant/Specula/blob/e73c23440f397fcdf951cc1afb9141c7b871d68b/docs/design/ROOT_CAUSE_REBUILD_PLAN.md). A green milestone on an older revision does not describe the current tree.

## What the previous pass established

The last workspace run on Windows GNU, Rust 1.100.0, reported **7,200 passed and five failed across 320 test binaries**. Five 12-thread engine repeats and a delayed-worker run each reported 1,815 passed, seven ignored. The earlier full gate passed the 50 speed checks, Windows and Linux-target Clippy, and debug and release builds. Shader checks passed 60/60. These were separate runs. **The full gate was not green.** The baseline commit recorded 19 failures; it was not rerun on this machine for a controlled comparison.

There was no Vulkan adapter. GPU-dependent tests can return successfully after skipping. Live Sight, the rendered showcase, low-end frame performance, the exported game's save/reload cycle and a real multi-role handoff remain unproven.

My strongest finding: **a correct intermediate number can describe the wrong outcome.** A solver reported contact while the deformed skin penetrated the prop. An auditor treated internal hand measurements as attachment sockets. A route search selected a ladder but movement could take a jump. A patch contained the right changed file but lost the manifest entries needed to run the game. At each boundary, compare what the producer reports with what the next system actually consumes.

## First assignments: five failing tests

Run each command from the repository root on the current revision. Keep the original fixture, limits and seed. If a failure no longer reproduces, identify what changed before proposing a fix.

### 1. Hand contact and thumb opposition — two failures

```text
cargo test -p specula-anim --test facs56_viseme_grip -- homo_body_multi_prop_grips --nocapture
cargo test -p sepulcra-app --test map4_dogfood_e2e -- map4_waveb_interactions --nocapture
```

The 28 mm hammer produced a thumb-to-finger direction dot of **+0.139** where the test requires **below −0.22**. The Sentinel's hilt had a gap of only **0.553 mm** but a dot of **+0.139**. The thumb was near the handle and on the wrong side. Forcing opposition in a diagnostic trial left an **18.31 mm** gap against a **4 mm** limit. That change was discarded.

Earlier in the same fixture, the 14 mm cup and 24 mm spear showed **4.689 mm** and **8.443 mm** of actual skin penetration against **0.50 mm** allowed. The hammer assertion stops the test before it reports every accumulated skin failure. Fixing the first assertion is not enough.

**Request:** Trace one failing pose through `specula-model/src/homo/hand_envelope.rs`, `specula-anim/src/grip_solver.rs` and `specula-anim/src/interact.rs` under `crates/`. Compare the same prop frame, actor scale, digit, joint angles, morph weights and posed vertices. Record the signed surface distance and why the solver accepted or rejected each promising candidate. Distinguish a bad hand envelope from a bad search or a disagreement in skinning. Do not start by changing coefficients.

**Proof:** Run the entire grip and Map 4 suites. Preserve contact, penetration, curl order, joint limits and opposition together. Retest both hands and more than one scale. Keep the Cavalier regression: an explicit pinch on a matching mount rein must be solved once, with one result shared by both reports.

### 2. Jaw deformation and the closed mouth — two failures

```text
cargo test -p specula-anim --test bend -- row5_full_rom --nocapture
cargo test -p specula --test sight_v4_cross_domain -- domain3_spearman --nocapture
```

At 35° jaw opening, **208 male and 206 female triangles flipped** against a ceiling of 70. The closed-rest CPU optical test saw **six tongue pixels** instead of zero. These defects may be related; do not assume they share a cause.

**Request:** Identify the first failing angle, triangle IDs and anatomical loops. Compare the rest mesh, bind weights, bone transforms, corrective morphs and final posed mesh. Trace the six pixels back to their visible triangles and occluders. Check the camera and semantic classification before modifying anatomy.

**Proof:** Preserve the full motion sweep, all nine views and partial expressions. The tongue must disappear at closed rest but remain visible with teeth during the shout. Do not hide a submesh, change the camera or crop away a failure. Repeat the whole tests after the first assertion passes.

### 3. Ear shape and measurement — one failure

```text
cargo test -p specula-model --lib -- wave3_pinna_hyoid_throat_oral_cavity_and_glabella_invariants --nocapture
```

The male detailed ear measured **2.92 mm** of concha depth against a **6 mm × head-scale** minimum. This is the bowl inside the ear, not its overall depth.

**Request:** Reconstruct the test's mid-ear section in `crates/specula-model/src/homo/caput.rs`. Compare the sampled rim, ridge and bowl with a direct geometric section at the same scale. Determine whether the surface or the measurement is wrong. Do not deepen the entire ear to satisfy one number.

**Proof:** Check both body types, preserve the neighbouring ridge and curvature checks, and show a known shallow bowl fails while a healthy one passes. Keep the other invariants in this multi-part test intact.

## The experiment I most want you to run

**Test whether one agent can see and repair another agent's work without being told the answer.** Use existing tools, a disposable project and a known-good starting revision. No new infrastructure is required.

1. **Builder:** Record a clean reference. Introduce a small set of reversible defects and keep the answer key separate. Include an untouched control and an unusual but intentional style choice. Example cases: a misaligned 2D pivot, a raised 2.5D surface at the wrong height and a 3D attachment that clips only in motion.
2. **Inspector:** Receive only the human brief, expected tolerances and normal project access. Start with numbers or ASCII. Request a line map for boundaries, a heatmap for spatial errors, then small or full captures when necessary. Record which observation changed the diagnosis. Do not read the answer key or builder's history.
3. **Repairer:** Identify the entity, revision, frame, coordinate space, units and suspected source. Apply the smallest permitted change through the live write policy. Replay the original inputs. The inspector may perform this role if only two agents are available.
4. **Independent reviewer:** Compare the findings with the hidden answer key, the intended style and the reference. Check both the corrected area and unchanged controls. A passing numerical metric alone does not constitute visual approval.
5. **Swap roles** on a fresh copy with different hidden defects. Repeat across 2D, 2.5D and 3D. Compare the low-cost inspection path with a full-capture reference on equivalent cases.

Record defects found and missed, false alarms, unwarranted edits, tool calls, response bytes, elapsed time, frame or trace identifiers, and before/after state hashes. Separate observation cost from rebuild and render cost. A cheaper view that misses the defect is not an optimisation.

## Further requests, in priority order

- **Sight and rendering:** On actual Vulkan hardware, compare colour, depth, ID and form coverage for thin and wide hair, including partial occlusion. Verify that a reported hotspot belongs to the same frame, view, entity and pixel as the capture. Run `cargo test -p specula-gpu --test hair -- --nocapture` and the relevant live checks. Keep independent visual review separate from implementation.
- **Performance:** Measure cold and warm builds, one local edit, an unchanged rebuild and concurrent inspection of the same scene. Record allocations, peak memory, CPU/GPU frame costs, tool latency and bytes returned. Use the same hardware, seed, scene and workload before and after. Preserve deterministic output and the low-end reference budgets.
- **Game depth:** Use existing Sepulcra mechanics. Compare distinct strategies over fixed seeds, find a counterexample to a suspected dominant strategy, and replay after a balance change. Check that save/reload, progression and unrelated strategies still work. Ask the human whether the trade-off is desirable; a win rate cannot settle that question.
- **Portability:** Distinguish a standalone executable from portable assets and editable project source. Export a licensed scaffold, play past the title, save, apply a strings-only patch, restart and load the same save. Verify the changed string and unchanged state. On asset round trips, compare units, axes, hierarchy, materials, sockets, skinning and animation where supported. Report unsupported data explicitly. Matching triangle counts do not prove equivalence.

## Protect the wins already made

- Standard hand geometry went from 24 rest intersections on each of six percentile bodies to zero, with zero flips. Keep `relief_percentile_bodies`, `row5_functional_rom` and `part11c_71` green.
- Map 4 triangle counts: Cavalier **15,484 / 15,500**, Sentinel **14,484 / 15,000**, Archon **12,612 / 13,000**. Preserve silhouette, rigging and ground contact, not just counts.
- An allowed ladder must remain selected over an excluded jump through search, movement, display and restore. Older crowd saves still load; recorded hashes involving off-mesh links may differ.
- Keep generated hand probes available for measurement without exporting them as attachment sockets. Explicit declarations take precedence. Exporting corrective geometry does not export its driving formulas.
- Keep `licenses.json` mandatory. A patch requires the base bundle's `release.json` beside `base.spak`; it preserves the original executable and modules. A source-code change needs a new full build.

## Working agreement and completion criteria

- Rust only, standard library and workspace path dependencies only. Use the repository's pinned toolchain and Rust tooling. No third-party crates, helper scripts, external engine substitutions or asset-specific exceptions. Keep new modules under 500 code lines as specified in the refinement plan.
- Keep one owner per change. If several agents work in parallel, isolate their worktrees and agree on shared interfaces first. One integrator owns the combined gate. A code checkout is not permission to bypass live-world authority, claims, journals or write policy.
- Reproduce before changing code. Keep a healthy control and a deliberately broken case. If three adjustments fail, stop tuning and obtain a new measurement. If a test is wrong, demonstrate that independently before proposing a change to its expectations.
- Do not combine a general rewrite with a defect repair. Preserve determinism, structured errors, replay, compatibility and performance. Record any unavoidable public API or save-format effect.
- Run the affected suites and then `cargo run -p specula-examen -- gate` on the committed revision. Use `--no-gpu` only when necessary and state what was not exercised. On machines without a Rustup default, expose the directory containing `rustup which cargo` on the process PATH for isolated builds; do not change the machine default.
- Do not declare the phase complete without a clean integrated gate, the relevant live checks, independent review of rendered evidence and a reproducible role handoff. Follow `CLAUDE.md` for the `sight-skeptic` review. If unavailable, record the outstanding review. Report blocked work separately from failures.

### Return this with every handoff

```text
Revision, files and scope:
Original brief and intended behaviour:
Reproduction command, fixture, seed, pose and camera:
Observed failure, units, coordinate space and expected range:
Root cause and evidence distinguishing it from alternatives:
Correction and why it generalises:
Before / after, healthy control and deliberately broken control:
Affected tests, integrated gate, skips and hardware:
Performance and compatibility effects:
Frame IDs, traces, captures and replay evidence:
Rejected experiments and remaining uncertainty:
Next question another agent can answer independently:
```

**Final request from Astra:** Leave the next agent enough evidence to disagree with you. If they can reproduce the result, challenge the measurement and still reach the same conclusion, that is progress toward an engine agents can trust.
