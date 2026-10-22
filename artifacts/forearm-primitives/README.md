# Editable connected forearm surface housing

`program.json` builds one connected forearm housing surface from a 4 × 3 × 6 box.
It combines four new modeling primitives with existing topology edits. Optimization
is paused. This fixture checks geometry, topology, attributes and editable document
behavior; it makes no performance claim.

The full top rim receives a custom stepped bevel of width 0.2. Its six profile
samples produce five distinct bands around the housing. The retained top face is
deleted, its four boundary edges receive three samples each, and `guided_quad_fill`
closes that 16-edge opening with a 4 × 4 quad dome. Explicit nonzero cross-boundary
tangent controls affect the off-center samples independently of center bulge.
The fill reuses every boundary vertex and edge.

Deleting the bottom face opens the cuff. The front bottom edge is split into four
collinear edges; `offset_edge_chain` attaches a physical-distance cuff lip to that
actual four-edge chain. The lip extends downward by 0.3, with tangent endpoint
extensions of 0.08. This is a partial lip on the front cuff, rather than a complete
closed rim.

A closed rectangular knife path on the +X wall creates a 0.7 × 1 island. Deleting
the island leaves an actual named hole in that wall. `extrude_along_curve` extends
its four boundary edges into a two-span conduit using the original root topology.
The first span leaves the wall along +X; the second bends upward along +Z, with
explicit scale and twist controls. The conduit clears the housing and remains
open at its terminal four-edge frontier.

The result has 93 vertices, 168 edges and 76 polygon faces, including one polygon
with a hole. Accounting for that hole, its Euler characteristic is zero. It is one
connected oriented surface with two boundary loops: the nine-edge open cuff/lip
and the four-edge conduit outlet. The housing has no authored wall thickness and
is not an enclosed solid; enclosed-volume claims would be inappropriate.

UV1 and uniform graphite corner colors are authored before all four new
operations. The bevel, lip and conduit inherit or generate the documented charts
while retaining authored fields on source faces. The dome's documented policy
creates normalized UV0/UV1 and white corner colors, with material 9. Every final
face carries UV0, UV1 and colors. All dependencies use named roles or count-checked
semantic targets; generated numeric entity IDs are not program inputs.

| Control | Default | Regenerated |
| --- | ---: | ---: |
| `bevel_width` | 0.2 | 0.25 |
| `cuff_distance` | 0.3 | 0.4 |
| `dome_size` | 0.3 | 0.4 |
| `conduit_scale` | 0.8 | 0.95 |

The cubic spans use position controls `[2,0,0]`, `[2.5,0,0]`, `[3,0,0]`,
`[3.5,0,0]`, followed by `[3.5,0,0]`, `[4,0,0]`, `[4.5,0,0.25]`, `[5,0,0.5]`.
Each has four sampling intervals. The second span's final scale is editable and
its twist reaches 0.15 radians. `up:[0,0,1]` defines the initial section X axis.
The arithmetic mean of the existing wall-hole vertices is the exact path start.

Run the standard-library driver against the pinned-toolchain release binary:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/forearm-primitives/verify.py --out artifacts/local/my-forearm-check
```

`--out` must be fresh and existing evidence is never overwritten.
`--reference-only` is available for CPU debugging and makes no GPU coverage claim.
Normal execution requires explicit reference and actual GPU execution, records the
adapter, and compares every complete attributed source/result/final mesh exactly.
There is no fallback from GPU execution to reference.

For both parameter settings the driver saves source/result prefix snapshots for
each new primitive. Independent audits check all custom-profile coordinates and
metric UV charts, retained-face affine fields, every dome interior position and
its nonzero tangent contribution, exact reused dome pins, cuff physical offset,
endpoint extension and analytic strip area, and all eight conduit rings against
analytic planar parallel-transport, scale and twist expectations. Source IDs and
attributes are checked before and after attached operations. Final audits check
connectedness, oriented incidence, both boundary loops, the hole-adjusted Euler
characteristic, all optional fields and intersection absence.

Document checks cover private preview, exact request replay, stale revisions,
parameter regeneration, four atomic parameter failures (including an explicit
dome parameter-bound failure), an additional finite oversized guided-tangent
geometry rejection, a count-checked boundary target failure, undo/redo,
native save/load and attributed-graph continuation. Native state must remain below
64 MiB. The driver exports the editable native checkpoint, attributed GLB,
standalone viewer, snapshots, protocol log and report. Binary, program and driver
hashes must stay frozen throughout a run. A three-quarter viewport should show the
dome, front cuff lip and +X conduit together.

The retained [verification record](verification.md) links the reviewed results,
[CPU/Metal report](verified-final/report.json), [Metal viewer](verified-final/gpu/viewer.html)
and export validation. Protocol archives and hashes remain available in the
[archive manifest](verified-final/protocol-archives.json).
