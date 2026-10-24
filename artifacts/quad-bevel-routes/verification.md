# All-quad bevel routes — verification

Recorded October 24, 2026. Optimization remains paused. Three Sol 6.1 agents
implemented geometry, route controls/tests and API integration. The root reviewed
and corrected the changes, authored the forearm workflow, ran the final checks
and inspected the cage and subdivided surface.

## Result and execution

The curved forearm armor workflow passes on explicit CPU reference and **Apple
M5 Pro / Metal**. All **five mesh pairs** match exactly; all **five GLB pairs** are
byte-identical. The ten exports validate with **zero errors and zero warnings**
using glTF Validator 2.0.0-dev.3.10 (two informational unused-attribute notices per
export). See [workflow results](workflow-summary.json), [equality hashes](equality-manifest.json)
and [glTF validation](gltf-validation.json).

| Stage | Vertices | Edges | Quad faces |
| --- | ---: | ---: | ---: |
| Detailed cage, before and after bending | 413 | 792 | 380 |
| Inward quad shell | 826 | 1,648 | 824 |
| Subdivision | 3,298 | 6,592 | 3,296 |

The cage remains one component with 64 boundary edges and Euler characteristic
one. Both closed stages have zero boundary edges and Euler characteristic two.
Final baseline signed volume is `7.993274749970539`; regenerated volume is
`7.993289192147714`. All 64 original perimeter vertices remain fixed in the flat
cage. The closed rim rails each form one 44-edge/44-vertex cycle. Independent
ending-pole valences are 5, 5, 3 and 3. The driver recomputes all **413 normal-offset
pairs** from the cage: maximum position error `1.1783033215806427e-7` against the
thickness-relative f32 bound `2.5e-7` for thickness `0.125`.

Private preview, commit, replay, corner-bias regeneration, late shell failure,
rollback, undo/redo and native continuation pass. The failure preserves published
state, allowing only the existing next-ID reservation behavior. Canonical native
comparison covers positions, connectivity, face fields, attributes and edge
policies without assuming allocation IDs stay unchanged.

Actual GPU execution constructs recipes; topology planning and publication
validation remain CPU work. No performance, Blender-comparison, engine-import or
cross-backend portability claim is made.

## Review findings and limits

`bevel_quad_route` combines bounded multi-corner paths, closed loops, all-quad
corner patches and progressive open-route endings in one API. Rust, named
selections, Scalar programs, JSONL, schema discovery and native capability guards
are covered. Existing bevel operations retain their contracts.

Review corrected a corner connection setting that only rotated equivalent output:
`pole_offset` now chooses genuinely different alternating boundary connections.
Biased corner-center colors now use the same interpolation weights as positions.
Width-station outputs reference live generated vertices instead of retired source
anchors. Tests check live output IDs, affine colors, UV1 and edge policies. Early
profile/resource checks reject malformed inputs before topology work.

The fixture uses a three-sample closed border and a five-sample turning channel
with semantic width/pole anchors and progressive endings on that same route.
A 100-degree bend, inward quad shell and one subdivision follow. The border and
channel have no support rings. Richer support rings, both corner connection
patterns, varying widths and already-curved routes have separate model/Metal
coverage; those tests do not imply every route can be shelled.

Exploratory five-sample border patches and support rings produced reversed shell
triangles or failed existing feature-relative precision bounds. Narrower rim
widths also failed the downstream shell. The accepted workflow therefore
regenerates corner bias, and retains a roomier dyadic lattice and compact border
corners. No precision, winding, contact or resource bound was weakened. An early
stage harness also tried to resolve an intentionally empty three-sample center
role; it now verifies the four actual rim junction faces instead.

Local channel-transition pinching remains visible. This is bounded authored
surface construction, not an analytic fillet, certified subdivision limit,
automatic bevel network or production-quality asset claim. See the
[cage](gpu/cage-preview.png), [final surface](gpu/preview.png), and
[face-on view](gpu/face-preview.png). Exact resource, topology and control limits
are in the [feature guide](../../docs/quad-bevel-routes.md).

## Reproduce and inspect

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_quad_bevel_routes.py --out artifacts/local/my-quad-route-forearm
python3 scripts/check.py gpu --out artifacts/local/my-quad-route-gate
```

Use fresh output directories. Final workflow: `artifacts/local/quad-route-forearm-final-2`.
Release binary SHA-256:
`168eb46e9e7e99588067be1b365308ebdca353f824b08d6e2e1eed97c96b4e75`.
Pinned Rust 1.98.1 and the committed Cargo.lock were used, with verification-only
`CARGO_PROFILE_RELEASE_LTO=off`; Cargo profiles and optimization work are unchanged.

The [editable JSONL program](../../docs/examples/quad-route-forearm.jsonl)
reconstructs the armor. Retained exports include the [GPU viewer](gpu/viewer.html),
[cage viewer](gpu/stages/cage/cage.html), [final GLB](gpu/model.glb) and paired stage
GLBs. Mesh snapshots are losslessly gzip-compressed. Large raw native ledgers and
protocol logs stay in ignored local output; their hashes are retained in the
manifest. This is selective evidence retention, not history compaction.

Focused checks passed: nine model tests on CPU reference, seven route-focused
document tests, three schema/native compatibility checks and the CLI example
test. Two actual Metal tests check reference parity, fields, semantic anchors,
controls and live named outputs. The root ran the final combined workflow on both
executors, the independent shell-offset checks, glTF validation and visual review.

The root ran the [full workspace gate](check/summary.json): **1,565 Rust tests
passed, zero failed, and one existing manual diagnostic remained ignored**.
Formatting, strict workspace Clippy, the release build, **31 Python checks**,
reference smoke and actual Metal smoke all passed. Smoke meshes match exactly.
The gate binary SHA-256 matches the final workflow binary above.
[Complete Rust test log](check/tests.log), [Python log](check/runner.log).

The root also checked changed Markdown local link targets (anchors excluded),
both new JSONL examples' syntax, and the Python verification driver's compilation.
[Documentation check](documentation-check.json).
