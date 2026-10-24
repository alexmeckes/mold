# Flexible profile networks for editable armor panels

`quad_profile_network_extended` adds variable curved sections on bounded oblique
junctions, closed convex circuits, true boundary outlets and explicit shoulder
support rows. Rust, semantic selections, JSONL and Scalar programs share the
operation; persisted usage requires `flexible_profile_networks_v1`.
Optimization remains paused. GPU execution still uses CPU topology planning and
publication validation; this milestone makes no acceleration claim.

## Construction and bounds

The [feature guide](../../docs/extended-profiles.md) specifies the full contract.
Trees select a planar quad disk; circuits select a quad annulus with two even rims
and preserve the central island. The operation does not accept arbitrary cyclic
networks, concave circuits or overlapping disconnected patch graphs. A tree may
have one transverse true boundary outlet. Variable stations preserve depth sign
and scale normalized wall knots with local width, floor width and depth.

Aligned branches retain the structured cap when represented convexity permits it.
Oblique caps use six strictly convex core quads with two valence-three controls;
public pole placement is bounded away from degenerate corners. This enables the
wider tested Y configurations, not every angle or spacing. Small/tightly packed
oblique layouts still reject existing fold and represented-precision checks.
Neither support rows nor finite caps establish analytic tangent continuity.

## Independent quality measurements

The [CPU quality evidence](end-quality/README.md) compares the same authored
physical target after one actual finite subdivision pass, both signed depths,
both ends and straight shoulders. The aligned retained-floor RMS normal error
stays at **5.44258 degrees**. Adding a shoulder row lowers straight-shoulder RMS
height error **0.00681114 → 0.00392416** and RMS normal error
**27.36619 → 22.71472 degrees**, while maximum normal error worsens
**56.31007 → 67.38019 degrees** and RMS normal variation worsens
**47.53349 → 58.43534 radians/unit**. These are control tradeoffs, not a universal
smoothing or pinching fix. The report's legacy “triangulated cap” label predates
the final aligned policy; its meshes and measured values are retained unchanged.

## Complete Blender endpoints

The [native Blender evidence](blender-final/README.md) adds complete, untrimmed bevel
endpoint measurements to the existing six-case composition comparison. Blender
5.1.1 and the kernel still use different endpoint topologies. At unit scale,
native/kernel counts are **30/26 vertices, 49/43 edges and 20/18 quads**.
Finite bidirectional point-to-represented-triangle samples have maximum distances
**0.03661166** native→kernel and **0.05177671** kernel→native.

The suite separately retains the 36 matched shared-interior comparisons and
42 exact CPU/Metal raw mesh pairs. Endpoint measurements are finite samples,
not continuous Hausdorff bounds or endpoint parity. There is no native Blender
equivalence claim for the custom oblique profile or circuit generator.

## Review corrections and the rejected fixture

Implementation review found stale mouth-row references after the original mouth
vertices were retired. Extended shoulder roles now filter live vertices before
publication. Circuit discovery also listed an omitted empty `vertices.turns` role,
and final side-specific shoulder-row aliases differed from the aggregate alias;
both are explicit now. Focused tests cover these public outputs.

The workflow's original regeneration assertion compared vertex dictionaries, which
could pass solely from reallocated IDs. The revised driver compares coordinate
multisets, varies the pole separately, checks the requested Y depth independently,
and compares the complete saved native payload around rejected edits except for
the documented monotonic allocator watermark. Python regressions distinguish an
ID-only renumbering from a genuine coordinate change.

The [rejected narrow-border attempt](review/subdivision-rejection/README.md) remains
available. Its shell passed on both executors, but subdivision rejected f32 stencil
rounding relative to the narrowest source edge. Independent diagnostics reproduced
146 failing smooth-vertex stencils. The revised fixture narrows the authored floor
and widens the wall and shoulder bands. No precision tolerance, source budget or contact audit was
weakened to admit the example.

## Native checkpoint size boundary

The [retained staged geometry](workflow/README.md) matches across CPU and Metal,
including the final 7,720-quad surface. Its original attempt to save the finished
surface together with complete history rejected the existing **64 MiB** native
file bound. This negative result is retained; high-detail native persistence is
not claimed. The supported workflow persists the editable authoring cage and the
full recipe, then derives the final subdivided export after reopening. This uses
existing program replacement and preserves editable dimensions without changing
checkpoint storage or bounds. The separate recovery audit records that flow.

## Final API and geometry audit

The [final API audit](checks/final-api/README.md) executes the complete checked-in
JSONL example on explicit reference and actual Metal executors. Both final raw
meshes and GLBs match the independently staged construction exactly. Discovery
includes `mouths` and `support_N` vertex/edge roles. A CPU spatial query on the
actual Metal output reports **zero self-intersections**. The six-stage construction
checks oriented quad incidence, connectedness, Euler characteristic, unchanged
central-island faces and attributes, station-section witnesses, the true boundary
mouth and shell signed volume of **9 cubic units**. The final surface has
**7,722 vertices and 7,720 quads**.

The baseline's 14 exports and the final API audit's two exports pass Khronos GLB
validation with **zero errors and zero warnings**. Root visually reviewed the
actual Metal wireframe, shaded and top views; retained captures are under
[review](review/README.md). This is a planar chest-panel construction fixture,
not a finished character asset; local shading concentration remains visible.

The staged geometry and final Blender suite used CLI hash
`2c80aca9af837e7da590d026d8ec53f91aef446d51b00a47817e1ba1dd51bfe7`.
The final API and cage recovery audits use
`4ddb36baf7bb4b347d614c62166680eee2882719ad8d41774caea3edbde5b887`;
that rebuild adds the missing discovery role listings, without geometry changes.
Each evidence directory records its actual inputs and hashes. Earlier failed or
superseded runs are not counted as successful final gates.

## Workspace regression gate

Root ran the [full workspace gate](checks/final-gate/README.md): **1,707 Rust tests
passed, zero failed, one existing manual profiling diagnostic ignored**, plus
54 Python tests, formatting, strict workspace Clippy, release build and reference
and actual Metal integration smoke. The final Python driver was tested again
after its last change; all 54 tests passed. The latest discovery metadata and
complete example were independently executed by the final API audit above.
The Sol 6.1 agents implemented geometry, API and workflow portions; root reviewed,
corrected public-role and verification issues, inspected the Metal result and
ran the final gates. No optimization or speedup is claimed.

## Accepted editable persistence workflow

The [completed recovery audit](recovery/README.md) reopens both baseline and
changed 930-face native authoring cages and derives their full 7,720-quad finishes
using the saved parameters and separately retained full recipe. The baseline
matches the independently staged finish canonically and its GLB byte-for-byte;
the changed depth/pole case produces a genuine coordinate change. Both executors
produce identical complete raw mesh records and GLBs. Across rechecked baseline
and fresh recovery evidence, **14 mesh pairs and 10 GLB pairs match exactly**.
All six fresh recovery exports pass Khronos validation without errors or warnings.

The baseline cage checkpoints occupy about 12.7 MB and changed checkpoints about
26.5 MB, within the unchanged 64 MiB native limit. This supports the tested
editable cage-plus-recipe workflow, not unlimited history or saving the full
high-detail history. Native preview, replay, rejected-edit payload rollback,
undo/redo and post-load parameter regeneration are all exercised on actual
reference and Metal clients.
