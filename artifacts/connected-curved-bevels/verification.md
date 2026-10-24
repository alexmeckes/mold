# Connected curved bevels — verification

Recorded October 24, 2026. Optimization remains paused. Sol 6.1 agents implemented
geometry, API integration and the acceptance driver; the root agent reviewed the
changes, added actual-GPU coverage, ran the final workflow and reviewed the exports.

## Result and execution

The connected shoulder-guard workflow passes on explicit CPU reference and
**Apple M5 Pro / Metal**. All **six mesh pairs** (final plus five stages) match
exactly; all **four GLB pairs** are byte-identical. The eight exports validate with
**zero errors and zero warnings**; each has two informational unused-attribute notices.
See [workflow results](workflow-summary.json), [equality hashes](equality-manifest.json)
and [glTF validation](gltf-validation.json).

| Stage | Vertices | Edges | Faces |
| --- | ---: | ---: | ---: |
| Station-cut blank | 143 | 262 | 120 quads |
| Curved cage | 194 | 369 | 176 mixed faces |
| Inward shell | 388 | 1,158 | 772 triangles |
| Subdivision | 2,318 | 4,632 | 2,316 quads |

The guard remains one connected component. Both closed stages have zero boundary
edges and Euler characteristic two. Final baseline signed volume is
`9.108590132146825`; regenerated volume is `9.109368539701988`.
Independent checks cover four inserted positions, two five-valent and two
three-valent poles, stored edge/face incidence, orientation and positive volume.
The root additionally recomputed all **194 normal-offset pairs** from the cage:
maximum position error `2.0577017600942327e-7` against the thickness-relative f32
bound `2.4e-7`. That check ran against both final stage files using the driver's
`shell_offset` function after the main run; future driver runs include it in the
shell stage. [Independent shell check](independent-shell-check.json).

Private preview leaves the published document unchanged. Commit, replay, width/depth
regeneration, late failure, undo/redo and native continuation pass. Canonical native
comparison covers positions, connectivity, face fields and edge policies without
assuming allocation IDs stay unchanged. The final shading assignment is smooth;
all final faces are actual quads.

Actual GPU execution constructs recipes; topology planning, subdivision stencils
and publication validation remain CPU work. No performance, Blender-comparison,
Godot-import or cross-backend portability claim is made.

## Review findings and limits

Review added early resource checks, audited field interpolation, exact shared
corner-field ownership, and a separation rule preventing opposed termination
poles from merging into one vertex. The old controlled/chain bevel behavior remains
covered by its regression tests.

A composability regression exposed f32 arclength drift after non-dyadic station
insertion. Termination poles now accept semantic vertex anchors through direct
Rust, named selections and count-checked Scalar programs. The
[non-dyadic example](../../docs/examples/progressive-bevel-stations.jsonl) consumes
`vertices.station_N`, regenerates its position and re-resolves both pole targets.
The strict numeric-distance matching rule remains unchanged.

A separate root [closed-loop check](closed-station-check.json) inserts three
stations on a square tube's interior ring. Reference and Metal meshes match
exactly, preserve area `16`, and have 21 vertices, 35 edges and 14 quads; the refined
loop has seven edges. Its [reproduction script](closed-station-check.py) accepts a
fresh output path as its first argument when run from the workspace root.

The guard uses a connected raised rim and a separately terminated recessed channel
in one sheet. Station insertion and collar edits precede its 110-degree bend;
separate model tests exercise connected bevels directly on already-curved input.
The mixed-face shell triangulates its skins before subdivision. Smooth shading
improves appearance, but cage faceting, silhouette rippling and concentrated corner
tips remain visible. This fixture establishes bounded modeling composition, not a
production-quality asset or proof that subdivision pinching has been eliminated.
The [cage](gpu/cage-preview.png) and [final surface](gpu/preview.png) captures show
the inspected result.

An earlier exploratory channel width `0.16` and thickness `0.06` failed the existing
shell precision bound. The retained fixture uses width `0.32`, a wider five-sample
profile and thickness `0.12`; precision/contact checks were not weakened.

Station propagation supports convex planar quad strips. Connected joins support
exactly one turn with at least two edges per arm. Progressive endings support open
regular collars and explicitly separated pole pairs; they do not yet attach to
the connected-junction operation as one network. See the
[feature guide](../../docs/connected-curved-bevels.md) for exact contracts.

## Reproduce and inspect

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_connected_bevels.py --out artifacts/local/my-connected-guard
python3 scripts/check.py gpu --out artifacts/local/my-connected-guard-gate
```

Use fresh output directories. Final workflow: `artifacts/local/connected-guard-final-1`.
Release binary SHA-256:
`967f465583d2c8f2700c77a8a71c749d6a70c9861e3d754a5c40b07147a04adc`.
Pinned Rust 1.98.1 and the committed Cargo.lock were used, with verification-only
`CARGO_PROFILE_RELEASE_LTO=off`; Cargo profiles and optimization work are unchanged.

The [editable JSONL program](../../docs/examples/connected-shoulder-guard.jsonl)
reconstructs the guard. Retained exports include the [GPU viewer](gpu/viewer.html),
[cage viewer](gpu/stages/cage.html), [final GLB](gpu/model.glb) and all paired GLBs.
Mesh snapshots are losslessly gzip-compressed. Large raw native ledgers and
protocol logs stay in the ignored local run; their hashes are retained in the
manifest. This is selective evidence retention, not history compaction.

Focused checks passed: 4 connected-model, 4 station-model and 7 termination-model
tests on CPU reference; 4 program tests, 3 schema/native tests and the CLI test
covering four runnable examples on explicit reference. Existing controlled and
chain regressions passed (7 and 8 tests). The root's actual-GPU test covers all
three primitives, both junction modes, fields, independent stations and pole
valences, including semantic pole anchoring.

The root ran the [full workspace gate](check/summary.json): **1,545 Rust tests
passed, zero failed, and one existing manual diagnostic remained ignored**.
Formatting, strict workspace Clippy, the release build, **31 Python checks**,
reference smoke and actual Metal smoke all passed. Smoke meshes match exactly.
The gate binary SHA-256 matches the final workflow binary above.
[Complete Rust test log](check/tests.log), [Python log](check/runner.log).

The root also checked changed Markdown local link targets (anchors excluded) and
compiled both Python verification drivers. [Documentation check](documentation-check.json).
