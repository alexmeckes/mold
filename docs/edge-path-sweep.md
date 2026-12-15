# Sweep a section along existing source edges

`edge_path_sweep` adds a separate bead, cable or trim component following an
explicitly selected boundary edge chain or cycle. Each represented source vertex supplies one guide
station. Editing the source outline in a program regenerates the trim.

Discover `edge_path_sweep` through `describe_operation`. Each interface accepts a different
form of ordering anchor.

| Interface | Primary guide | Ordering anchors |
| --- | --- | --- |
| Direct operation | `parameters.edges` with live revision-scoped edge IDs | `params.ordering` is `open` with vertex `start`, or `closed` with vertices `seam` and `next` |
| Selection edit | A named source edge selection | `params.ordering` names exactly-one-vertex selections |
| Program edit | A count-checked edge `target` | `params.ordering` contains separately count-checked singleton vertex Targets |

Open guides have 1..63 edges and 2..64 stations. Their `start` is an endpoint.
Closed guides have 3..64 edges and as many stations. The `seam` chooses the first station and
`next` is one of its two selected neighbors. Edge-array order does not choose the
traversal. Every selected edge must be a boundary with exactly one incident face. Selected chains must be connected and unbranched. Interior edges, wrong-kind or ambiguous
anchors, missing edges, repeats, reversals and contact reject atomically.

`section` is one implicitly closed simple XY polygon with 3..32 points, without
holes. `initial_up`, the section coordinates and `twist_degrees` are f64, including
Scalar evaluation in programs. The projected up direction is local profile Y. The local X is Y cross the source traversal tangent. At an interior station the sweep bisects the adjacent unit chord directions and transports the section frame. An up parallel to the first
traversal direction rejects. Twist is finite within ±3600 degrees, with at most
90 degrees per path interval. A closed guide requires full turns.

Profile XY offsets encode placement relative to the guide. A section centered on
a boundary can intersect its owning source face. Supply an explicit clearance
and retain the contact checks. The original f64 section/up/twist controls undergo
preflight before checked f32 lowering; authored placement and final represented
targets retain the existing profile-extent-relative `2e-6` error and `1e8`
coordinate-conditioning bounds. Chord collapse, reversal, invalid section,
triangulation, topology and complete source/candidate contact guards still apply.
The generated sweep has at most 2048 vertices, 4096 faces and 4096 physical
triangles. Final 100000 vertex/face, spatial triangle and ID-capacity limits remain.

Every original vertex position, face, UV0/UV1/color sample, material/shading and
edge seam/crease stays exact. The walls are triangles. Open sweeps also have two
polygon caps. Generated faces use explicit `material`, flat shading, existing
sweep UV0 charts and seam detection, no UV1/colors, and zero crease. Source guide
creases do not transfer to the bead. Wall/cap provenance names the incident guide
owner without copying that owner's material or corner fields.

`faces` and `sweep` name generated faces. `outer_walls`, `interval_I` and
`surfaces.edge_I` identify generated regions. Open guides also have `start_cap`
and `end_cap`. `vertices.guide` gives ordered original stations once,
`vertices.created` gives station-major section vertices, and `vertices.ring_I`
identifies one section. `edges.guide` retains ordered source edges;
`edges.ring_I` names section-perimeter edges. Section indices follow the normalized
CCW polygon: a clockwise input is reversed first. Resolve named outputs afresh
after every edit; do not retain generated numeric IDs across regeneration.

## Editable ellipse hatch bead

The [program](examples/edge-path-sweep/program.json) defines the hatch perimeter
once as a 32-corner indexed surface. Its bead targets
`boundary_edges(hatch.faces)` with a count of 32. Ordering uses the hatch's named
`vertices.group_seam` and `vertices.group_next` singleton outputs. Changing width
from 2.4 to 2.7 regenerates the guide and bead together without reauthoring a guide.
The eight-corner section has radius 0.04 and center at local Y=0.08. Its minimum
Z is approximately 0.04 above the source panel. Each station follows a vertex of the faceted outline.

Run the [JSONL example](examples/edge-path-sweep/example.jsonl) from the workspace
root with the explicit reference executor.

```sh
target/release/mesh-cli run --reference < docs/examples/edge-path-sweep/example.jsonl
```

For independent physical checks, actual reference/GPU comparison, guarded
preview/discard/commit, replay, invalid-anchor rollback, undo/redo and native
reopening, run the driver with a fresh ignored output folder.

```sh
python3 scripts/review_edge_path_sweep.py --mode both \
  --binary target/release/mesh-cli --out artifacts/local/new-hatch-bead
```

The driver measures every generated corner against independently derived frames
on the actual source stations, records the configured adapter, and requires exact
CPU/GPU mesh fields. `--old-reader /absolute/path/to/frozen/mesh-cli` additionally
checks rejection by a release built before this feature.

Use ordinary guarded transaction/history APIs. Native intent, retained history and
abandoned requests require `edge_path_sweep_v1`, including ordinary programs
embedded in asset parts. Precise documents and feature stacks are separate.
The existing generic Python SDK transports these commands without a new wrapper.
