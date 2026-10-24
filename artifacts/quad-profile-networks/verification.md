# Connected explicit profile networks — verification

Recorded October 24, 2026, from baseline `0fc9b24`. Three Sol 6.1 agents implemented
geometry, API/native integration and acceptance. The root reviewed implementation
and contracts and added independent geometry/attribute/rejection tests.
Runtime optimization remains paused.

## Implemented scope

`quad_profile_network` constructs explicit channels or ribs from a connected
acyclic source-edge graph in a planar quad patch. Local shared floor cells support
multiple branch nodes, degree-two turns, physical width/floor-width/depth stations,
and square, chamfered, finite rounded or taper-to-flat endings. One leaf can open
through the true sheet boundary. The existing `quad_profile_graph` retains its
separate operation and replay contract.

The operation is available through Rust, named selections, editable Scalar
programs, JSONL discovery and native recovery. Face, graph and station targets are
resolved independently with checked cardinalities. Native capability
`quad_profile_networks_v1` covers content, history and abandoned receipts. Named
floor/wall/shoulder/run/cap/taper/junction/turn/mouth/profile outputs support later
edits. See the [feature guide](../../docs/quad-profile-networks.md) and
[receiver program](../../docs/examples/profiled-receiver.jsonl).

## Review corrections and limits

Floor construction uses local polygon-to-quad splits around bounded dyadic
interior points. Every emitted floor quad passes projected convexity checks in
both authored and represented coordinates. Shoulders use a coarse annulus
triangulation followed by local quad subdivision. Up to 256 deterministic
interior edge flips improve the minimum triangle quality before that subdivision;
exterior and contour edges remain fixed. This corrected thin shoulder cells that
folded in the receiver bend.

The shell workflow then exposed thin cells in short taper and rounded two-segment
cap fans. Unsplit taper rectangles now use six quads across two shared
half-rectangles; unsplit rounded two-segment half-diamonds use three quads without
an interior fan point. Both retain the existing run/contour sampling and authored
shape. Caps with extra contour stations retain the general conforming fallback.
Independent fixtures check taper linear depth and a minimum triangle altitude of
0.08, and rounded-cap area/depth/extents with a minimum altitude of 0.05. These are
fixture measurements, not universal quality or shell-success guarantees.

Review found that f32 rounding on oblique sources could make collinear template
corners slightly concave. Each cap now chooses the template only if its quads are
weakly convex in both authored and represented coordinates; otherwise it retains
the original conforming fan. A public-plan regression at 15 degrees verifies the
fallback and independently checks the taper depth. Global convexity, precision
and contact checks remain unchanged.

The shoulder chart selects a checked noncollinear boundary frame, including for
a genuine 120-degree Y. Rounded caps use bounded 1/1024 angular coefficients,
with sample error at most `sqrt(2)/2048 * half_width` plus the separate represented
placement audit; straight chords are still polygonal approximations. Taper caps
reduce depth to zero over the authored length while retaining nonzero floor width.
Mouth roles use actual boundary incidence, and retiring marked boundary edges
reject. Source and conservative generated-resource bounds are checked before
publication. Precision, fold, contact and native-size bounds remain unchanged.

This is a bounded planar tree constructor, not arbitrary curved-source network
insertion, a cyclic graph solver, automatic production retopology or analytic
filleting. Source boundary correspondence and downstream feature-relative
precision remain material limits. GPU construction includes CPU planning and
publication validation; no speedup claim is made.

## Workspace validation

The root ran `python3 scripts/check.py gpu` from the workspace root with the pinned
Rust 1.98.1 toolchain, retained Cargo.lock and release LTO disabled. The
[gate](check/summary.json) passed formatting, strict workspace Clippy, 31 Python
tests, **1,621 Rust tests with zero failures and one existing ignored diagnostic**,
and explicit reference/actual Metal smoke. This full gate precedes the final cap
quality refinements; focused final checks are recorded separately below.
The adapter is **Apple M5 Pro / Metal**;
there was no silent fallback. See [Rust results](check/tests.log) and
[GPU smoke](check/gpu-smoke/report.json).

The root's three focused model tests independently verify exact outside records,
generated UV0/UV1/colors, source immutability, rejected discontinuities and 15
invalid selection/control cases. Agent tests cover connected branches and turns,
all cap families, a genuine 120-degree Y, variable sections, real mouths, API
resolution, scalar precision, native capability recovery and actual GPU recipes.

After the final cap templates and oblique fallback, the geometry agent ran
[10 model tests and 3 independent review tests](final-checks/model-tests.log) on
the reference CPU executor. The root reran formatting, strict workspace Clippy,
[9 focused document tests](final-checks/document.log) and
[2 actual Metal recipe tests](final-checks/gpu.log). All passed. Commands and
executors are recorded in [model checks](final-checks/checks.json) and
[root checks](final-checks/root-checks.json).

## Receiver workflow

The Sol 6.1 acceptance agent ran `python3 scripts/verify_quad_profile_network.py
--out artifacts/local/profile-network-final-20261024` using the frozen final
[CLI build](final-checks/build.json). The [summary](summary.json) passes all six
baseline stages and two regenerated snapshots: **eight mesh pairs match exactly**
between explicit reference CPU execution and actual **Apple M5 Pro / Metal**.
All **six GLB pairs are byte-identical**. See the [reference report](reference/report.json)
and [Metal report](gpu/report.json). The binary and program hashes remain unchanged
throughout the run.

The fixture constructs a connected eight-edge channel with two T junctions, a
right-angle turn, variable leaf sections and a true sheet-boundary outlet. A
separate raised rib uses depth 0.25 and taper length 0.25. The shell is centered,
with total thickness 0.0625 and skin offsets ±0.03125. An authored translation
of 1.0625 along Y and adequately sized sections keep the existing feature-relative
f32 placement checks satisfied; shallow, tightly conditioned alternatives rejected.
No precision, fold or contact tolerances were relaxed.

| Stage | Vertices | Quads | Boundary edges |
| --- | ---: | ---: | ---: |
| Source sheet | 220 | 189 | 60 |
| Flat profiles | 465 | 430 | 68 |
| Centered shell | 930 | 928 | 0 |
| Bent cage | 930 | 928 | 0 |
| One finite subdivision | 3,714 | 3,712 | 0 |

Independent checks verify connected, positively oriented convex floors, authored
cross-sections, two junction centers, one turn and taper endpoints returning to
zero depth. The rib floor area is 0.75. All 97 unaffected source faces and 232
associated edges remain exact, with UV1, colors and material transfer checked.
The actual outlet has 11 boundary vertices; all 58 non-mouth source boundary
edges remain exact. The 124 creased profile rails propagate to 248 shell rails.

The independent area-weighted normal oracle checks all 465 shell vertex pairs:
maximum position residual is `1.0427943e-7`, below the unchanged `1.25e-7` bound.
The bend uses 40 degrees over length 16, covering 21.875 degrees of the actual
8.75-wide source. Radius residual is `4.711205e-8`, angular residual is
`1.021144e-8` radians and Y is unchanged. Maximum displacement is 0.44156.
Shell, bent cage and subdivision are connected closed all-quad surfaces.

Recovery checks cover private preview/discard, commit/replay, width regeneration
with changed positions and stable fixture connectivity, failed-edit atomicity,
undo/redo and native continuation. The flat model round-trips its full undo/redo
history. The finished model saves a baseline editable checkpoint, then verifies
regeneration after reopening; its complete repeated-edit history is not saved.
The existing 64 MiB native limit remains unchanged.

Shaded visual inspection shows the connected channel, outlet and raised rib on
the curved panel. Pinching and uneven shoulder shading remain around the rib's
cap transitions after one subdivision. The fixture demonstrates composable
modeling operations; those transitions need better topology for polished assets.

## Exports, visual review and retained evidence

The root ran Khronos glTF Validator `2.0.0-dev.3.10` over all 12 GLBs:
**zero errors and zero warnings**. Each export has three informational notices
for unused UV/tangent attributes in this untextured fixture; the authored fields
remain available. See [validation results](gltf-validation.json).

The root inspected flat, shelled and subdivided models in the native browser
viewer, including actual Metal output in wireframe and shaded views. Retained
captures show the [flat profile layout](screenshots/profile-cage-metal.png),
[finished panel](screenshots/receiver-metal.png) and
[oblique view](screenshots/receiver-oblique-metal.png). The final
[Metal viewer](gpu/subdivision/viewer.html) and [GLB](gpu/subdivision/model.glb)
are retained alongside the intermediate stages.

Large mesh and editable native snapshots are gzip-compressed without altering
their decompressed bytes. See the [compression manifest](compression-manifest.json)
and [retention audit](retention-audit.json). Decompress native files into a fresh
local directory before loading. Source fingerprints and the final CLI hash are
in the [review manifest](review-manifest.json); retained evidence hashes are in
the [file manifest](retained-manifest.json). The earlier full workspace gate is
kept separately under `check/`, with final focused checks under `final-checks/`.

The acceptance agent also ran all three requests in the documented JSONL example
verbatim on the final reference CLI. All responses succeeded, leaving one closed
component with 3,714 vertices and 3,712 quads; see the
[example check](final-checks/example.json). The root checked local Markdown link
targets, JSONL parsing and driver Python syntax in the
[documentation check](documentation-check.json).
