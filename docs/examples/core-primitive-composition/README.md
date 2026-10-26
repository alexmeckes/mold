# Frozen core primitive composition fixtures

These JSON files are driver fixtures, not individual JSONL requests. Each `program`
is passed unchanged to `define_program`; named outputs and exactly count-checked
targets resolve again during regeneration. Run from the repository root:

```sh
python3 scripts/verify_core_primitive_composition.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/my-core-primitive-composition
```

The output path must be new. `reference` explicitly selects the CPU diagnostic
executor; `gpu` requires an actual adapter and never falls back. `both` compares
all retained stage/regenerated meshes and final GLB bytes exactly. The runner
records discovery, requests/responses, native checkpoints, meshes, viewers,
exports, binary/driver hashes and a summary. `--baseline` records failing cases
without claiming acceptance. The checked-in manifest freezes authored fixture
hashes and invariants; changing parameters, target domains or tolerances is a
new experiment.

| Fixture | Authored composition | Independent checks |
| --- | --- | --- |
| `planar-box` | box, uniform RGBA/UV1, top inset, extrusion, four connected bottom bevels, further cap inset | closed connected shell; 24/44/22 vertices/edges/faces; volume between 36 and 36.5; complete unchanged uniform RGBA and complete UV1 |
| `concave-profile` | L profile, extrusion, inset of one convex exterior wall | closed connected shell; 16/26/12; volume 12; ordinary concave-cap inset rejects atomically |
| `concave-region` | same L profile, extrusion, region inset of the actual concave cap, further concave-cap extrusion | closed connected shell; 24/42/20; volume 14.515625 = 12 + 0.25 × 10.0625 |
| `curved-sheet` | grid with authored center ridge, curved-region inset, curved-region extrusion, triangulate one band face, variable shell, ordinary extrusion of a skin triangle pair, normal extrusion of that cap pair | source before shell has 2 triangles and 19 quads; closed connected final shell; 58/160/104; complete unchanged uniform RGBA |
| `bridge-shell` | oppositely oriented square caps, curved bridge, remove caps, material continuation on the open tube | connected annulus; 20/36/16; 8 boundary edges; preserved shell attempt rejects atomically at f32 placement guard |

Counts describe bounded fixtures, not universal topology support. The ridge is a
piecewise planar sampled surface, not an analytic smooth patch. The mixed source
is explicitly constructed before shell; the shell publishes triangles and its
further extrusion adds quads. Source-index shell roles are documented outputs,
not retained generated entity IDs. The bridge uses `curved_bridge`, which has an
editable program wrapper; this evidence does not cover the separate direct
`bridge` operation.

Every positive chain also checks private preview/discard, exact request replay,
parameter regeneration, rejected out-of-range parameters with unchanged mesh,
undo/redo and native reopening followed by the same parameter change. Signed
polygon integration is independent of the planner. Mesh checks reconstruct edge
incidence and require shared edges to have opposite winding. Fixture acceptance
makes no optimization, continuous-surface, universal inset or shell-feasibility
claim. The unchanged bridge shell negative retains its original controls and
thickness; no rounding or guard relaxation is permitted to turn it into a pass.

The current driver requires the original attributed box to pass. To reproduce the
earlier partial report with its older binary, use `--expect-protected-seam-rejection`.
The historical report and frozen fixture expectations are unchanged.
