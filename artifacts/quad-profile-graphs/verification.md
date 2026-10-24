# Local profiled quad junctions — verification

Recorded October 24, 2026, from baseline `52f24f6`. Three Sol 6.1 agents implemented
geometry, API/native integration and acceptance. The root reviewed the changes,
added independent attribute/deformation tests, reviewed the Metal snapshots and
validated exports. Runtime optimization remains paused.

## Implemented scope

`quad_profile_graph` replaces an explicitly selected local planar quad disk with
a shared T/X/120-degree-Y floor, linear profile walls and shoulders. Controls are
physical outer/floor half-widths, signed depth and optional wall support stations.
Interior arms receive square caps; one arm can open through the actual sheet
boundary. Outside faces, attached vertices, edge policies and corner fields retain
their exact records. See the [contract](../../docs/quad-profile-graphs.md) and
[editable program](../../docs/examples/profiled-forearm.jsonl).

Rust, named selections, lossless f64 Scalar programs, JSONL discovery and native
recovery are covered. Face and graph targets resolve independently with checked
cardinalities. Named floor/wall/shoulder/cap/mouth/profile outputs support later
edits. Capability `quad_profile_graphs_v1` guards content, history and abandoned
replay records. Tests independently check interpolated UV0/UV1/colors, retained
material/shading/seam/crease fields, invalid controls and atomic rejection.

The template supports one three- or four-arm junction per invocation. It is not
an arbitrary network solver or an analytic fillet. The bounded 256-candidate
correspondence search now prefers convex floor quads, including collinear contour
stations. If no preferred layout fits, the original valid fallback remains;
constrained mouths can contain concave floor quads. High-valence floor poles and
downstream precision/contact limits remain explicit constraints.

## Review findings and corrections

Review replaced spatial mouth-role inference with exact generated boundary
ancestry, checked retiring marked boundary edges, and verified generated-output
budgets before allocation. Review also corrected a legacy attribute gate that
blocked UV1/colors on topology-preserving bend/twist/taper operations; independent
tests confirm unchanged fields and topology, plus rejection without mutation.

The combined housing exposed a concave T-floor quad whose subdivision face point
crossed adjacent walls. Sharpening edges did not fix that geometry. Preferring a
convex floor layout in the existing bounded search fixes the tested case, with a
regression through full shell/subdivision publication and contact validation.
Existing precision, fold, intersection and native-size bounds were not relaxed.

The independent shell checker requires unambiguous source triangle splits. The
example explicitly declares diagonals on untouched source faces while leaving
the selected profile patches ordinary. Generated profile diagonals are preserved.
The actual offset error remains below the original checker tolerance.

## Forearm workflow

The program trims an exact unit grid to an 8-by-10 panel, raises a perimeter rim,
adds a recessed X and a raised T, and opens a separate T channel through the right
boundary. Width is `0.3125`, floor width `0.1875`, and depth magnitude `0.0625`.
The full housing omits intermediate support stations; separate model and actual
Metal tests cover support spacing and a genuine 120-degree Y.

The 90 floor/shoulder contour edges receive binary creases; floor spokes and the
surrounding body remain smooth. These propagate to 180 front/back shell edges.
The authored bend is 100 degrees over length 16, while the source-axis span is 8:
the actual wrap is **50 degrees**. Inward shell thickness is `0.125`, followed by
one finite Catmull–Clark pass and smooth shading.

| Stage | Vertices | Edges | Quad faces | Boundary edges |
| --- | ---: | ---: | ---: | ---: |
| Source | 99 | 178 | 80 | 36 |
| Profile cage / bent cage | 168 | 314 | 147 | 40 |
| Shell | 336 | 668 | 334 | 0 |
| Subdivision | 1,338 | 2,672 | 1,336 | 0 |

Independent checks cover all 36 untouched source faces and 101 associated edge
records, unchanged non-mouth perimeter geometry, connected shared floors, exact
floor areas (**1.640625** for X and **1.265625** for T), closed-floor convexity,
profile depths, true boundary mouth incidence, Euler characteristics and shell
offsets. All 168 shell vertex pairs satisfy the normal-offset expectation; maximum
position error is **2.167329054e-7**, below the unchanged **2.5e-7** tolerance.

The driver uses explicit CPU reference execution and **Apple M5 Pro / Metal**,
without fallback. All **seven mesh pairs** match exactly: five baseline stages
and two regenerated meshes. All **five GLB pairs** are byte-identical. All ten
exports pass glTF Validator 2.0.0-dev.3.10 with zero errors and warnings.
See the [summary](summary.json), [reference report](reference/report.json),
[Metal report](gpu/report.json) and [export validation](gltf-validation.json).

Flat-cage and finished-asset regeneration, geometric and parameter rejection,
undo/redo, native save/load and continued editing pass on both executors. Baseline
exports are captured before history changes. Finished checkpoints are 27,394,193
bytes (CPU) and 27,397,073 bytes (Metal), within the unchanged 64 MiB bound.
A compressed Metal checkpoint is retained
with its [compression manifest](compression-manifest.json); decompress to a fresh
local JSON file before using `load`. The program is the portable reconstruction.
An additional [saved-coordinate audit](regeneration-position-check.json) confirms
that all four regenerated shapes change represented positions, independently of
allocation IDs. The driver now enforces this stronger check on future runs.

Visual review confirms the local channels, rib, rim and genuine edge mouth, and a
continuous closed finished housing. Shoulder curvature/shading variation remains.
This is a finite mesh workflow, without a general fairness or production-quality
guarantee.

![Reviewed Metal topology](screenshots/profile-cage-metal.png)

![Reviewed Metal housing](screenshots/forearm-metal.png)

## Checks and provenance

The [final workspace gate](check/summary.json) passes **1,601 Rust tests,
zero failures and 1 existing ignored manual diagnostic**, formatting, strict
workspace Clippy, **31 Python tests**, release build and reference/actual-Metal
protocol smoke. Smoke meshes match exactly. Gate and workflow binary hashes agree.
[Test counts](check/test-counts.json) and logs are retained; smoke protocol/native
files are compressed with a [manifest](check/compressed-manifest.json).
Focused model/review tests and actual Metal T/X/Y/mouth checks pass. The complete
five-request example passes, including final-output resolution and full width
regeneration to `0.3203125`. All **447 local links in changed documentation** and changed
JSONL/Python syntax pass the [documentation check](documentation-check.json).

Rust 1.98.1 and Cargo.lock were used, with `CARGO_PROFILE_RELEASE_LTO=off` for
release verification. GPU results include CPU topology planning and publication
validation. No performance, scaling, cross-backend or new Blender comparison is
claimed. Large raw workflow protocol ledgers and failed exploratory attempts stay
in ignored local output; retained evidence contains successful final results.

## Reproduce

Run from the workspace root with fresh output paths:

```sh
python3 scripts/check.py gpu --out artifacts/local/my-profile-gate
python3 scripts/verify_quad_profile_graph.py --mode both --out artifacts/local/my-profile-workflow
```

Do not rerun drivers over retained evidence. See the
[retained-file manifest](retained-manifest.json) for hashes and the
[review manifest](review-manifest.json) for source fingerprints.
