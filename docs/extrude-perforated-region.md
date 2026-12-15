# Raise a curved vent bezel while keeping its opening

`extrude_perforated_region` raises and transforms a connected triangle/quad
patch around explicitly named inner rims. A warped armor housing can gain a
raised annular bezel while retaining its through-vent, cap faces, corner fields
and ordinary editable source.

```json
{"command":"describe_operation","operation":"extrude_perforated_region","detail":"full"}
```

The [editable saddle housing](examples/extrude-perforated-region/program.json)
starts with the [exact frozen source](examples/extrude-perforated-region/frozen-source.program.json):
outer XY square ±2, inner square ±1, bottom z=-2 and roof z=warp*x*y/4.
Eight authored triangles merge in four explicitly targeted diagonal pairs into
four warped roof quads, preserving their actual physical triangulation. There
are no generated ID constants in the recipe. `warp` and `lift` are real Scalar
bindings, along with the frame's scale and twist controls. Source `warp` uses
`indexed_surface` authored-f64 construction; extrusion `lift` retains the
shared represented-f32 control policy.

At warp=1 the source has 16 vertices, 32 edges, 16 faces, 32 physical triangles
and volume 24. Lifting its annular roof by z=1/2 gives 24 vertices, 48 edges,
24 faces, 48 physical triangles and volume 30. The planar projected annulus
area is 16-4=12, so the independent added volume is `12*lift`. Lift 3/4 gives
volume 33. Changing warp changes the actual source roof and its raised copy.

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/extrude-perforated-region/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="armor")
    with client.prepare([{"command": "set_parameters", "values": {
        "lift": 0.75, "warp": 0.5
    }}], request_id="raise-bezel", detail="compact") as pending:
        pending.commit()
```

## Explicit named inner rims

Direct `Operation::ExtrudePerforatedRegion {faces, holes, params}` takes
`holes: [{name, edges}]` and boxed existing
`curved_region_extrude::Params`. A selection edit takes
`holes: [{name, selection, expected_count}]`: the secondary named edge selection
must have exactly the authored count. Program edits take
`holes: [{name, target}]`; each Edge Target must have identical min_count and
max_count between 3 and 64. The primary Face Target permits 1–1,024 faces.
Each secondary target resolves again when the source regenerates.

Declare 1–16 unique inner-rim names of 1–64 ASCII alphanumeric, underscore,
period or hyphen bytes. Each target must equal a whole selected boundary cycle
with 3–64 distinct edges. Cycles cannot overlap. Exactly one unlisted cycle
must remain as the outer boundary. It is not chosen by size or proximity.

The fixture obtains the four vent edges from an intersection of the edges of
`patch.faces` (four roof quads) and `source.group_inner_walls` (four existing
vent walls). Each edge set has a count check; the intersection requires exactly
four. It supplies no copied coordinates and preserves the existing opening.

Canonical face roles are `cap`/`top` (the same retained selected face IDs),
`sides`/`side_faces` (new walls), `faces` (cap plus new walls), `outer_walls`,
`hole_walls.NAME` and `untouched` (all unselected faces).
Use `bezel.hole_walls.vent` for the new vent bezel wall.
`bezel.edges.root` and `bezel.edges.top` cover both rims;
`bezel.edges.root.vent` and `bezel.edges.top.vent` address just the named vent.
`bezel.vertices.top` names all new cap vertices; `vertices.ring_N` names each
generated boundary layer. These are semantic roles, not a station ordering API.
Read an empty role through `inspect.outputs`; `resolve` rejects empty targets.

## Supported geometry and represented controls

Selected faces are simple triangles/quads without per-face holes. The selected
patch must be edge connected, consistently oriented and manifold, with connected
selected vertex fans and Euler characteristic `1 - number_of_inner_rims`.
Every physical source triangle must face the normalized authored direction with
the existing cosine threshold greater than 1e-7.

The patch must also form a stable graph in a represented world-axis projection.
Drop the largest-absolute component of the authored direction and use the cyclic
remaining axes. Every physical triangle must have strict matching exact projected
orientation. The projected outer loop must be simple; inner loops must be
oppositely oriented, disjoint and strictly contained. This conservative domain
rejects folded/collapsed projections and an inner target naming the outer rim.
No snapping or tolerance-based cycle matching changes that source domain.

Params reuse the existing represented f32 curved-region interface:

```json
{"direction":[0,0,1],"offset":[0,0,0.5],"scale":[1,1],"twist_degrees":0,"segments":1,"pivot":[0,0,0],"tangent":[1,0,0]}
```

The program reuses `program_mesh_edit::ExtrudeCurvedRegion` and its 15 numeric
Scalar leaves with existing checked finite, non-underflow f32 lowering.
It adds no authored-f64 placement or custom rounding-error controls.
Direction/tangent are finite and nonzero; tangent must be perpendicular within
the existing relative residual 1e-7. Scales are positive. Offset has a nonzero
normal component; segments are 1–64. Absolute twist is at most 360 degrees and
at most 45 degrees per segment.

Each generated boundary layer uses the frozen source positions, linearly
interpolated scale, twist and offset in the explicit frame; the final cap
transforms every selected vertex. There is no implicit resampling of boundaries.
Existing minimum source-edge, normal-offset-per-segment and final-scale feature
bounds remain: target rounding error at most feature*2e-6, coordinates and
pivot/offset bounded by feature*1e8, plus the prescribed normal displacement
check. The operation does not relax inset or source conditioning guards.

## Fields, protected geometry and contact checks

The cap keeps selected face IDs, corner order, material, shading, UV0, optional
UV1 and RGBA. Its actual source quad diagonals are frozen before placement.
Source names on those faces remain on the cap; they do not fan out to new walls.
Every retained original source coordinate stays bit-exact; source vertices no
longer used may retire. The fixture's original roof rim vertices remain on the closed housing.
Unselected faces and corner payload stay intact.

Each generated wall inherits its selected boundary owner's material/shading and
exact source-edge endpoint RGBA samples. Every wall owns a unit-square UV0 chart;
its UV1 matches that chart when its owner has UV1. Cap charts remain the source
charts. Generated wall perimeters are seams. Mapped cap edges inherit source
seam/crease policies and acquire required chart seams; other mapped boundary
rings inherit source crease. Root-edge crease and unrelated edge records remain.
Seams at existing roots may change to delimit the new wall charts.

The new operation audits both intended f64 targets and published f32 geometry.
Affected quads must remain valid with their stored physical diagonals. Physical
triangles must stay nondegenerate and retain intended-to-published normal cosine
greater than 0.25. Full intended-f64 and published-f32 contact validation both
include protected ordinary ngons and logical holed polygons. Rounding cannot
hide a contact. Both checks use the existing bounded spatial policies, including
the existing two-million candidate-pair limit. New literal position publication
preserves accepted represented coordinate bits.

Whole-source bounds remain 4,096 faces, 16,384 vertices and 16,384 actual
physical triangles, including protected polygon holes. Every rim has 3–64
vertices, with at most 16 inner rims (1,088 total boundary vertices).
Boundary_count*segments is at most 16,384 new walls;
selected_unique_vertices+boundary_count*(segments-1) is at most 65,536 new
vertices. Overall ordinary 100,000 vertex/face, spatial, native, name and
document-output limits also apply. Invalid or ill-conditioned inputs reject
atomically; no guard is weakened.

## Earlier boundary and recovery

The [retained baked-source refusals](examples/extrude-perforated-region/legacy-rejections.json)
show the actual geometry gap: existing curved and normal disk extrusion reject
`quad junction must retain exactly one oriented disk boundary` on this valid
annular roof. The earlier unbaked direct-edit policy refusal is a separate
routing constraint and is not used as geometry evidence.
[Control metadata](examples/extrude-perforated-region/legacy-control.json) pins
the frozen executor and source. Existing disk operations retain their JSON/Rust
callers, outputs and geometry path.

Retained new direct/selected/program uses require
`extrude_perforated_region_v1` after `parting_cut_v1`, including nested
bodies/booleans, history and abandoned requests. Ordinary files keep their full
ordered capability prefix with historical usage guards. Asset outer requirements
are conditional on all retained embedded use, including unreferenced documents.
No native version changes. Prepare/discard/commit, replay, undo/redo and
ordinary/asset reopening retain the definition; earlier readers reject it.

Run `python3 scripts/review_extrude_perforated_region.py --mode both
--old-reader OLD_CLI --out NEW_DIRECTORY` for deterministic source construction,
Scalar lift/source edits, independent frame positions and translation volumes,
rim/through-hole rays, exact protected records and cap fields, wrong/missing/
ambiguous rim targets with rollback, replay and ordinary/embedded native
reopening. It writes a fresh directory and requires an actual adapter for GPU.
Topology and geometric audits remain CPU work. Retain actual execution reports;
the earlier baseline does not establish new candidate acceptance.
