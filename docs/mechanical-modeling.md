# Mechanical modeling and API schemas

This milestone adds connected coplanar region edits, axial mechanical features,
connected rounded orthogonal fillets, and exact Boolean fragment reconstruction.
All operations are available as typed Rust operations and JSONL document commands.
Selection edits and parameterized programs use the same planners. Optimization remains
paused: topology, exact clipping, scratch feature composition and validation are CPU
work; the configured GPU executor constructs the published mesh from final recipes.

## Region inset and extrusion

`InsetRegion { faces, distance }` takes an edge-connected coplanar selection and
replaces it with an inset cap and rim faces. The cap may be concave and may contain
holes. Outer boundaries shrink and hole boundaries expand by the positive miter
offset. `ExtrudeRegion { faces, distance }` moves a coplanar region along its normal
by a nonzero signed distance, preserving cap partitions and adding boundary walls.

The selection is limited to 1–1024 ordinary faces, one outer boundary, up to 16 holes,
and 3–64 corners per boundary. Faces must agree on material, shading and UVs at shared
vertices. Protected internal seams/creases reject. Branching/pinched boundaries,
collapsing/reversing offsets and invalid resulting intersections reject atomically.
There is no topology-changing offset or automatic remeshing.

Existing hole names are retained when a complete original hole is recognized;
otherwise stable `region_hole_i` names are assigned for that operation. Duplicate
names reject. Caps retain corresponding corner UVs; each rim/wall receives a unit
quad chart and discontinuities are marked as seams. Inset creates a new cap with
source ancestry; extrusion retains cap face IDs. Document inset names follow face
and exact edge descendants.

Face roles: `cap`, `inset`/`top`, `rim`/`side_faces`, `sides`, `outer_walls`, and
`hole_walls.<name>`. Radius/distance-relative coordinate and f32 error audits reject
unrepresentable small details at large coordinates.

## Counterbores, countersinks and hollow bosses

`MechanicalFeature` builds two private convex tools and composes them through the
owned `BooleanSolid` implementation. The feature publishes only its final mesh:

| Feature | Parameters and construction |
| --- | --- |
| `counterbore` | Bore cylinder through `depth`; larger head cylinder through `head_depth` |
| `countersink` | Bore cylinder through `depth`; head-to-bore frustum through `sink_depth` |
| `hollow_boss` | Union outer cylinder through `height`; subtract bore from `floor` to `height` |

All use an explicit `origin`, a signed coordinate `axis` (`positive_x` through
`negative_z`), material, and 4–32 polygon segments. Local +Z points along that axis.
For a cut, origin is the entry plane; for a boss it is the base plane. Depth is
literal: there is no inferred through-all, overshoot, attachment, or thread geometry.
Outer/head radius must exceed positive bore radius. Depth/height must exceed the
nonnegative secondary depth; recess depth must be positive. The later
[angled modeling extension](angled-modeling.md) adds face-local placement and general
concave operands. Boolean budgets, shell
checks and dimension-relative f32 conversion can reject otherwise plausible inputs.

Roles include `shaft.wall`, `head.wall`, `boss.wall`, `bore.wall`, and each stage's
`bottom`/`top`, plus `faces`. Removed tool surfaces produce empty roles. Cap UVs use
tool-local XY; walls use unit quad charts. Source face and exact edge-descendant
names survive later mechanical features. Program dimensions/origin support bounded
affine scalar parameters; segment counts, axis and material are explicit constants.

```json
{"name":"screw_hole","action":{"kind":"mechanical_feature","feature":{"kind":"counterbore","bore_radius":0.25,"head_radius":0.5,"depth":1,"head_depth":0.125,"segments":8},"origin":[0,0,0.5],"axis":"negative_z","material":4}}
```

## Connected rounded fillets

`FilletNetwork { edges, radius, segments }` rounds a complete connected convex
orthogonal trivalent edge network, including shared spherical corner patches. All
three edges at every affected vertex must be selected. The 1–256 selected edges
must be unique. Incident faces must be ordinary unholed polygons with orthogonal
supporting planes. [Rounded-edge modeling](rounded-edge-modeling.md) supports
authored seam/UV/color charts and consumes fully selected crease networks; other
face and geometric checks from the simultaneous bevel planner still apply. Radius must be positive and below half every affected edge.

The implementation reuses checked simultaneous trim topology, then replaces the
flat chamfer strips and corners with shared circular/spherical samples. `segments`
is 1–8 per quarter arc; samples use normalized barycentric weights, not equal angles.
This is a polygonal approximation: higher samples converge toward the rounded solid.
Edge strips are quads and corner patches are triangles, so the result is not all-quads.
Roles are `fillet_faces`, `corner_faces`, and `modified_faces`.

Partial junctions, concave joins, nonorthogonal rounded joins, arbitrary valence and
variable radius are not supported. Apply this operation to a complete box-like
edge network; adding cavities and holes may make the selection unsupported. The acceptance fixtures use that ordering.

## Boolean reconstruction

`BooleanSolid` first tries its existing fragment representation, including the
existing audited identical-coordinate quotient. If full geometry and shell validation
reject that representation, it tries one bounded exact reconstruction of the same
clipped CSG result. A valid original representation is retained unchanged.

Reconstruction rejoins adjacent fragments only when they share the exact plane,
authored source face, material, shading and matching shared UVs. A merge must have one
simple boundary of at most 64 corners; boundaries around holes remain partitioned.
Exact UV-affine subdivisions may be removed, but protected seam/crease endpoints are
retained and a final conformity pass restores points required by neighbors. Both
attempts share the existing Boolean work budget and both must pass the same full
geometry and shell checks. No snapping tolerance or budget increase was introduced.
This is a choice of polygon representation during CPU planning; the configured
executor still constructs the final published result without backend fallback.
The legacy convex-source `Boolean` contract is unchanged.

Both retained denser curved-enclosure programs that failed the previous milestone
are now regression fixtures. This improves admissible compositions; it does not
establish general-purpose robust CSG or a performance improvement.

## Discovering the API

Send `{"command":"schema"}` to `mesh-cli run`. The response contains draft 2020-12
JSON Schemas for requests, commands, operations, selection operations, programs,
queries, meshes and revision references, plus an operation contract catalogue with
selection requirements, limits, face roles and illustrative input examples. Every
operation variant is checked against catalogue coverage and example deserialization.
Request/parameter syntax is derived from the Rust/Serde types using pinned Schemars;
there is no separate hand-maintained copy of the request type schema.

Rust callers can use `mesh_document::schema::bundle()` and the public `JsonSchema`
implementations. `capabilities` lists the operations and points to `schema`.
Schema validity is necessary, not sufficient: geometry, reference existence,
parameter relationships, work budgets and native integrity still require planning
and validation. Examples with numeric IDs are templates for a compatible mesh,
not standalone modeling programs. Read actual roles and complete geometry through
`inspect`, `resolve`, `history` and the public operation plan. JSON IDs are u64;
clients must use lossless parsing above 2^53.

The `mechanical_modeling_v1` native capability guards the new operations in current
programs, history and retained request records, including abandoned branches. Older
checkpoints migrate only when they contain no new operation data. There is no HTTP
or MCP wrapper in this milestone; JSONL is the process transport.

## Enclosure and lid acceptance

The [enclosure program](../artifacts/mechanical-modeling/enclosure-program.json)
rounds a box, cuts its cavity, and adds two blind hollow screw bosses. The
[lid program](../artifacts/mechanical-modeling/lid-program.json) rounds a thinner
blank, insets/raises its inner panel, cuts the panel center into an alignment lip,
and cuts two counterbores. Both expose `width` and `bore_radius` parameters.

At width 10, the cavity is 9 × 5; the lip outside is 8.75 × 4.75, providing 0.125
clearance per side. Bosses and screw holes share centers at X = ±3, Y = 0. Place the
lid on the enclosure by rotating it 180° about X and translating Z by 3.25: its
seating plane is Z = 3 and the lip reaches Z = 2.75. This placement is documented;
the files remain separate editable parts, not an assembly constraint solver.

The driver checks independent faceted volumes, dimensions via rays, closure, Euler
characteristics, surface intersections, named outputs, width regeneration, invalid
radius atomicity, undo/redo, native reopening and continued editing. It exports native,
OBJ and standalone HTML files. Run against a fresh directory to retain prior evidence:

```sh
cargo build --release -p mesh-cli
python3 artifacts/mechanical-modeling/driver.py /tmp/mechanical-acceptance-new
```

`validate_schemas.py` additionally checks the recorded requests and negative syntax
examples using Python `jsonschema==4.25.1`. Core tests independently check concave and
holed region volumes, mechanical cut volumes, fillet convergence and shared topology;
GPU tests exercise all six tool axes and compare actual output with recipe oracles.

## Later angled-modeling extension

[Angled modeling](angled-modeling.md) adds `face_feature` for placement on arbitrary
planar face frames and `fillet_edges` for partial orthogonal chains and cycles. The
six-axis `mechanical_feature` and complete-network `fillet_network` contracts above
remain available unchanged. Concave operands are now accepted by `boolean_solid`.
