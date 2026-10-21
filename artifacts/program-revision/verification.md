# Parameterized modeling verification

Verified 2026-10-20 on Apple M5 Pro / Metal. This is functional acceptance and
bounded correctness coverage, not a timing benchmark or statistical AI success rate.
Optimization remains paused.

## Final checks

- `cargo test --workspace`: **153 passed, 0 failed, 1 ignored**. The ignored test is
  the existing manual Metal timestamp diagnostic. See [workspace-tests.log](workspace-tests.log).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed; [clippy.log](clippy.log).
- `cargo fmt --all -- --check`: passed.
- Seven independent adversarial program tests cover rejected regeneration atomicity,
  ID reservation, execution-free retries, direct-edit gating, undoable baking, stale
  previews, immutable bases, missing/ambiguous/wrong-kind dependencies, legacy migration,
  malformed checkpoints and atomic public parameter updates. See [review-tests.log](review-tests.log).
- Actual GPU/reference comparisons cover cylinder resizing and imported-panel transforms,
  with analytic bounds and UV/material preservation. Connected bevel tests cover one,
  two and three selected edges meeting at a corner, the four-edge bottom ring, and all
  twelve box edges. GPU ring/corner tests verify recipes, attributes, bounds and volume.

Review corrected two production issues: the standalone parameter setter now applies
invalid patches atomically, and legacy capability migration rejects hidden program
data in active content, history or the request ledger. A boxed transform matrix
resolved enum-size lints without changing JSON serialization.

## Retained JSONL acceptance

The [driver](driver.py) controls the GPU-default CLI exclusively through JSONL. It
uses program output names and semantic queries; it does not call mesh APIs. The
[final report](report.json) records **51 requests, 2 intentional rejections, 0
unexpected failures and 11 completed steps**. The two expected failures are an old
revision-scoped entity reference and an impossible wall thickness. See the complete
[commands](commands.jsonl) and [responses](responses.jsonl).

The sequence defines an enclosure at width 4, wall 0.25, depth 1.25; changes those
parameters to 5, 0.35 and 1.4; rejects wall 3 without changing published content;
recovers to wall 0.3; saves/reopens; changes width to 4.5; then privately previews
and commits depth 1.3. Floor material 2 and the four connected bottom bevel strips
with material 1 persist through regeneration. Generated IDs change, and stale numeric
references reject. Ray/nearest queries verify the floor after every parameter change.

The saved final enclosure, revision 5, has **20 vertices, 36 edges, 18 logical faces,
36 triangles**, one closed component and no reported intersections. Bounds are
`[-2.25,-1.5,-1]` to `[2.25,1.5,1]`. Observed signed volume is
**14.75833299795788**, versus analytic **14.758333333333335**. For width W, wall t,
cavity depth d and bottom-ring bevel width b:

```
V = W*3*2 - (W-2*t)*(3-2*t)*d - b*b*(W+3) + 4*b*b*b/3
```

The run then replaces the definition against its original empty base with a plane
program, changes its span, verifies its material and exports it at revision 7.
The enclosure checkpoint intentionally remains revision 5; the plane checkpoint
captures the later independent shape.

The [earlier successful run](attempt-1/report.json) is retained before final setter
and representation review fixes. Both runs together total **102 requests and 4
intentional rejections**, with no unexpected failures. This is a deterministic
scripted controller exercising the agent-facing API, not a live-model benchmark.

## Outputs and visible inspection

- Enclosure: [program definition](enclosure-program.json), [native checkpoint](document.json),
  [OBJ](document.obj), [viewer](document.html).
- Additional plane: [native checkpoint](plane.json), [OBJ](plane.obj), [viewer](plane.html).
- The final enclosure viewer was inspected in isometric and front views. Picking the
  floor returned face 380, material 2, revision 5. Picking the front bevel returned
  face 437, material 1, revision 5, matching the saved report.
- Captures: [overview](viewer.jpg), [selected bevel](bevel-selection.jpg).

## Limits

The CPU resolves program dependencies, plans topology and validates candidates;
wgpu constructs positions/corners on the actual GPU. Each update replays all steps
from the immutable base. Device residency and incremental dependency evaluation
remain future work. No speed/scaling advantage is claimed.

Generated numeric IDs are fresh per regeneration; names preserve semantic intent.
Direct edits require an explicit undoable bake. Queries are count-checked, not
natural-language interpretations. Programs have at most 128 steps and 64 parameters;
numeric bindings are bounded affine scalar expressions, not a general constraint solver.

Connected bevels remain uniform chamfers of convex orthogonal valence-three networks,
with 1–256 connected edges and explicit width/attribute restrictions. There is no
general fillet or Boolean implementation. Checkpoint loading validates snapshots and
program structure without replay, so checksums are not a proof of semantic derivation.
See [the full API and execution contract](../../docs/parameterized-modeling.md).
