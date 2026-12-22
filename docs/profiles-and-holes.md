# Planar profiles, holes and closed extrusion

Rounded rectangles, slots, regular polygons, superellipses, convex offsets and hollow extrusion are
documented in [the newer modeling-primitives guide](modeling-primitives.md).

The engine now supports a logical planar face with one outer boundary and named
inner boundaries. The mounting-plate workflow builds a four-hole plate, extrudes
closed thickness, bevels its exterior bottom ring, assigns materials, changes
parameters, rejects invalid holes, recovers, saves/reopens and exports.
Optimization remains paused; this milestone makes no speed or scaling claim.

## Geometry representation

`PolyFace.vertices` and `corner_uvs` contain flattened outer-then-inner corners.
`hole_starts` records the starting index of each inner boundary; `hole_names`
provides corresponding unique names. The outer boundary begins at index zero.
Empty metadata is omitted when serialized, preserving old single-boundary files.
Consumers use `ring_ranges`, `rings` or `boundary_corner_pairs`; adjacent flattened
indices across boundaries are never an edge.

Bounds are 3–64 corners per boundary, at most 16 holes and 1,024 total corners per
face. Hole names contain 1–64 ASCII letters, digits, underscores, periods or hyphens.
Offsets must be strictly increasing, within the flattened corner list, and paired
with unique names. Existing global entity and spatial-work budgets still apply.

A profile begins in the XY plane at z=0. Shapes are rectangles (`center`, `size`),
circles (`center`, `radius`, `segments`) or explicit polygons (`points`). Circle
segments are literal integers from 3 through 64: circles are **inscribed regular
polygon approximations**, not exact curved geometry. The profile normal is +Z;
outer winding becomes counterclockwise and hole winding clockwise. Transforms can
subsequently position the face in another plane.

Zero-length edges, self-crossing/touching loops, boundary contact, overlapping or
nested holes, outside holes and malformed metadata reject. Holes must be strictly
inside the outer loop and mutually disjoint. Islands within holes and multiple
outer components in a single profile are outside this contract.

## Triangulation and validation

Owned code validates represented f32 planar boundaries with exact orientation and
segment predicates. Deterministic visibility bridges connect holes for ear clipping.
Bridge midpoint classification uses exact dyadic integers with denominator two;
it does not round a midpoint back onto a narrow boundary. Projection/planarity
checks retain the existing f64/tolerance contract, and circle sampling uses f32
trigonometry; neither is an exact curved-surface construction.

Derived triangles retain flattened source corner indices, logical face ownership
and per-corner UVs. A separate certificate verifies every directed boundary edge,
opposite pairing of interior edges, and the `n + 2h - 2` triangle count. Full mesh
and exact represented-coordinate surface-contact validation still runs before
publication. Unsupported bridge/ear or geometric cases reject rather than filling
a hole or publishing a partial mesh.

Logical Euler characteristic counts a face with h holes as `1-h`:

```
chi = vertices - edges + sum(1 - holes_in_face)
```

Thus a closed connected plate with four through-holes has chi=-6 (genus 4).
Inspection, connectivity, boundary loops, sharp-edge queries and program face-edge
expansion now account for every boundary. The viewer renders derived triangles
and logical boundary edges, and reports a selected face's hole count.

## Operations and semantic outputs

Low-level creation uses `Operation::Primitive(Primitive::Profile { profile })`;
its standard `faces` role selects the profile face. `ExtrudeProfile { face, height }`
requires positive finite height and a validated isolated face: no other face may
share its vertices. It extrudes along the face normal, retaining the original face
as a reversed bottom cap and adding a translated top cap and walls. Each loop is
reversed independently, including its UVs. This produces closed thickness and
keeps every opening clear.

Extrusion roles include:

| Role | Meaning |
| --- | --- |
| `top`, `cap` | Translated cap, retaining named holes |
| `bottom` | Original face with reversed boundary winding |
| `outer_walls` | Outer boundary side faces |
| `hole_walls` | All inner boundary side faces |
| `hole_walls.<name>` | Walls of one named hole |
| `edges.top_outer`, `edges.bottom_outer` | Outer cap edges only, excluding hole edges |

Caps preserve source materials/UVs. Walls inherit the source material with unit
quad UVs. Bottom edge metadata survives, and source seam/crease flags transfer to
matching top edges on all boundaries. Downstream named material/attribute edits
can override these policies.

The existing orthogonal connected-bevel operation now traverses boundaries
separately and preserves untouched inner loops/UVs. The mounting example bevels
`solid.edges.bottom_outer`, not all edges of the holed cap. The usual convexity,
valence-three, width and protected-neighborhood limits remain. Circular hole-edge
fillets are not implemented.

Transforms, face deletion, material/UV/edge-attribute edits remain available with
holes. Inset, face split and the previous disk-region extrusion reject holed target
faces. The separate [region operations](mechanical-modeling.md) now support connected
coplanar concave and holed regions. Collapse rejects affected holed faces. A profile extrusion is not a Boolean
cut into an existing solid; changing plate thickness re-evaluates its construction
program from the planar profile.

## Procedural program example

`Action::Profile` accepts `outer` and `holes` directly. Its shape coordinates,
rectangle dimensions and circle radii accept the existing typed scalar expressions;
segment counts and hole names are literals. `Edit::ExtrudeProfile` has a scalar
`height`. See the complete plate program (`artifacts/mounting-plate/plate-program.json`, archived).

```json
{
  "name": "sketch",
  "action": {
    "kind": "profile",
    "outer": {"kind": "rectangle", "center": [0,0], "size": [{"parameter":"width"},6]},
    "holes": [{"name":"mount", "shape":{"kind":"circle","center":[0,0],"radius":{"parameter":"hole_radius"},"segments":16}}]
  }
}
```

A subsequent edit targets `sketch.faces` with exactly one face and performs
`{"kind":"extrude_profile","height":{"parameter":"thickness"}}`. Parameters
are edited through the existing `set_parameters` document command. Named outputs
survive in meaning across regeneration; generated IDs change. A rejected profile
reports `program_failed`, its construction step and a nested geometric condition,
while published content, parameter values, history and revision remain unchanged.

Native checkpoints retain all loops, names, UVs and the program. The added
`profiles_with_holes_v1` capability is required when profile data exists in active
content, history, bases or original request commands. Genuine earlier checkpoints
upgrade without replay; dropping the capability from a profile checkpoint rejects.

## Interchange and execution

OBJ has no native face-with-holes encoding. Export retains ordinary polygon faces
and triangulates holed caps, with logical-face comments, corner UVs and material IDs.
Reimport preserves the geometric openings and attributes but represents the cap as
separate triangles; original hole names and logical cap identity require the native
checkpoint. No silent hole filling or lossy single-ring conversion occurs.

CPU code constructs/validates profile boundaries, samples primitive coordinates,
triangulates and plans topology. GPU recipes construct positions and corners,
including translated top vertices. Actual output is read back and validated before
publication. Boundary offsets/names remain checked host topology metadata; resident
source reuse now compares that metadata as well as packed device contents. There
is no claim that profile triangulation or hole classification runs on the GPU.

## Reproduce and inspect

```sh
cargo build --release -p mesh-cli
python3 artifacts/mounting-plate/driver.py
cargo test --release --workspace
```

The driver defaults to `target/release/mesh-cli`; `MESH_CLI` can explicitly select
another build. It refuses to overwrite an existing report. Archive prior output
before recording another run. This is a deterministic controller of the agent-facing
JSON API, not a live-language-model evaluation.

See verification (`artifacts/mounting-plate/verification.md`, archived),
report (`artifacts/mounting-plate/report.json`, archived),
native checkpoint (`artifacts/mounting-plate/document.json`, archived),
OBJ (`artifacts/mounting-plate/document.obj`, archived) and
viewer (`artifacts/mounting-plate/document.html`, archived).
