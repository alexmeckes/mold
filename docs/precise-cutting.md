# Precise plane, section and convex profile cuts

Optimization is paused. These opt-in operations cut represented f64 polygon
solids inside precise documents and feature stacks. They are separate from
ordinary Scalar programs and the ordinary Boolean interface. Discover
`precise_plane_trim`, `precise_plane_bisect` and `precise_profile_cut` with
`describe_operation`; discover `precise_apply`, `precise_prepare` and the read-only
`precise_inspect_section` with `describe_command`, or request `schema`.

The [hollow-tube example](examples/precise-cutting.jsonl) trims an oblique outlet,
extracts its annular section, and changes and restores the retained plane:

```sh
target/release/mesh-cli run --reference < docs/examples/precise-cutting.jsonl
```

## Targets and parameters

Select complete closed oriented face components with count-checked targets.
The source is bounded to 2,048 faces and 2,048 represented triangles. Retain
physical quad diagonals: cuts intersect those represented triangles, rather than
an inferred smooth surface. Incomplete components, open sheets, ambiguous or
branching section loops, coplanar source/cutter facet contact, collapsed output
and invalid contacts reject atomically. Isolated vertex/edge contact is accepted
only when the resulting section and published mesh remain valid.

A plane is `{ "origin": [x,y,z], "normal": [nx,ny,nz] }`. Its normal must be
finite and nonzero; positive and negative refer to the sign of the normal dot
product with the point minus origin. No source projection, nearest-point
snapping or tolerance expansion changes the authored cut domain.

| Operation | Complete parameters | Result |
| --- | --- | --- |
| `precise_plane_trim` | `plane`, `keep: "positive"` or `"negative"`, `cap`, `material` | Keep one side. `cap: true` closes transverse sections with planar material caps, including holes. `cap: false` leaves the exposed material boundary open. Removing the entire selected source rejects. |
| `precise_plane_bisect` | `plane`, `cap`, `material`, `separation` | Keep both named halves. Positive finite separation translates each half by half that distance along its corresponding normalized plane normal. The plane must divide the source. |
| `precise_profile_cut` | `profile`, `direction`, `depth`, `material` | Subtract a bounded convex prism across source facets. `profile` is an ordered array of planar world-space 3D corners; direction must agree with its normal and is normalized before positive-depth extrusion. New wall faces close the material boundary. |

A profile has 3–32 convex corners. It cannot contain holes, self intersections or
concave turns. The cutter must intersect source facets without removing the
entire selected solid. A prism entirely within material, with no source-facet
intersection, is outside this contract. Bounds and geometry validation still
apply to each sequential clipping stage.

Direct document commands use `apply_to_target`, a count-checked `target`, an
optional `output_prefix`, and `operation: { "kind": "precise_plane_trim", "params": ... }`
(or the corresponding bisect/profile kind) inside `precise_apply` or
`precise_prepare`. Feature definitions use `operation: "plane_trim"`,
`"plane_bisect"` or `"profile_cut"`, with `target` and `params`. Parameter edits
are `edit_plane_trim`, `edit_plane_bisect` and `edit_profile_cut`, each taking the
feature `name` and complete `params`. They compose in `edit_batch`.

Plane coordinates/normals, separation, profile coordinates, direction and depth
can change. Operation kind, targets, keep side, cap policy, material and profile
corner count remain immutable. A live stack accepts its parameter edits as
modeling commands; transaction recovery still uses the explicit precise API.

## Outputs, source fields and precision

Consume the named `faces`, `positive`, `negative`, `caps`, `walls` and `untouched`
face roles. `faces` covers the selected result; `untouched` names unrelated
surviving faces. Inspect role cardinalities before using a dependency and resolve
references again after each revision. Bisect supplies distinct positive and
negative components with explicit physical separation. Trim publishes the kept
side. Profile cuts publish their newly created `walls` under both `walls` and
`caps`; the other selected surviving faces remain in `faces`.

A selected source face retains its exact original coordinates, material, shading
and corner fields when neither cutting nor conforming shared edges changes it.
Cut or conformed descendants preserve the frozen source surface, inherit material
and shading, and interpolate UV0, UV1 and colors on the frozen original
represented triangle. Plane/cutter
caps use the requested material and flat shading. Their UV0 charts are initialized
as unit triangles, with matching unit UV1 charts when that channel is present;
later clipping or conformity interpolates these charts through subdivisions.
Boundary colors must be consistently present and unambiguous. Authored edge descendants inherit seam
and crease attributes. Generated cap-chart boundaries are seams; wholly new
edges have zero crease, while inherited authored edge creases remain intact.
Vertices belonging to the selected source and made unused by cutting are removed;
unrelated and preexisting isolated vertices are retained.

Clipping predicates, intersections and field interpolation use exact rational
arithmetic on the authored binary64 source and controls. Final coalesced prism
caps are triangulated in their original rational ring domain, with exact hole
bridges and ear containment; orientation, directed boundary/interior incidence,
area and station certificates check coverage. Other caps and source fragments
use represented f64 projections with exact binary64 triangulation predicates.
Every path retains the strict decoded publication checks.

Published positions and corner fields use binary64 and f32 respectively. Positions
must stay within the existing represented-feature coordinate range of `1e8`,
with rational conversion bounded by `1e-12` times the minimum source/final feature
scale. Construction plans retain immutable source/operation certificates;
publication reconstructs the source-bound result and rejects changed decoded
targets. This does not establish analytic smooth-surface cutting, arbitrary
manifold support or a performance advantage.

Resource bounds include 8,192 output faces/position recipes, 128 conformed corners
per polygon, 32,768 working corners, 64 section loops, four million bounded
exact-work steps and 4,096-bit intermediate rational fields. The global 100,000 vertex/face limits also apply. Logical
clipping, topology, exact predicates and publication validation run on the CPU;
generated position recipes use the configured executor. Paired CPU/GPU agreement
alone is separate from independent geometric acceptance and establishes no
performance advantage.

## Read-only sections and reuse

`precise_inspect_section` takes `expected_revision`, a count-checked complete
closed-component `target`, and `plane`. It returns `source_revision`, a `frame`
with world-space `origin`, `x`, `y` and `normal` axes, and ordered `regions`. Each
region contains world-space `outer` and `holes`, a constructor-usable local f64
`profile`, and contributing `source_faces`. This is CPU inspection with
`published: false`: it creates no transaction or mesh entities.

Exactly collinear construction-diagonal stations are removed in the rational
source domain. Each loop has at least three physical corners; each reusable
region has at most 64 corners total across its outer loop and holes. The returned
`profile` preserves section geometry and hole ordering; it uses flat shading,
material zero and no inherited color/UV1 channels. Treat source face references
as revision-scoped. The profile and frame are frozen values suitable for explicit
reuse after inspection.

Pass `region.profile` unchanged as a precise profile-sweep constructor `source`.
For a local sweep along +Z with +Y up, place the result using matrix rows
`[frame.x[k], frame.y[k], frame.normal[k]]` for `k=0,1,2` and offset
`frame.origin`. That maps local `[u,v,w]` to
`origin + x*u + y*v + normal*w`. Keep this reuse in a separate precise session
when the inspected document has a live stack. Extraction does not implicitly
append a new feature or alter that stack. Reuse the returned post-cut profile and
frame unchanged rather than substituting an earlier source section. This explicit
construction has no live dependency on the inspected document; inspect again when
a section from a later revision is needed.

## Recovery and independent checks

Prepare/discard/commit, request replay, undo/redo and native recovery retain cut
controls, immutable sources, commands, full history and request branches under
`precise_cutting_v1`. The native checkpoint limit remains 64 MiB. Cutting-capable
documents may use the existing compact full-state representation when pretty
JSON exceeds the limit; compact JSON must also fit. No history pruning or source
rounding establishes a size pass.

The [frozen fixture](../scripts/precise_cut_intake.py) SHA-binds the original
accepted joined intake (`artifacts/precise-connections/README.md`, archived), preserving
its dimensions, eight-corner elbow, `16 → 24 → 16` collar cycle and original
supports. The [independent oracle](../scripts/precise_cut_oracle.py) integrates
signed clipped triangle chains with algebraic cap fans, independently of engine
loop construction and cap triangulation. The
[workflow driver](../scripts/verify_precise_cutting.py) checks plane/cap areas,
individual prism-wall areas, represented-source coverage and interpolated fields,
volumes, closed material boundaries, hollow sections, positive collar separation,
section-profile reuse and full native recovery. These scripts define checks;
only a completed retained report establishes workflow acceptance.


## Recorded scope

The retained report (`artifacts/precise-cutting/README.md`, archived) and
summary (`artifacts/precise-cutting/summary.json`, archived) distinguish completed checks
from the interrupted original-intake run. Three small fixtures pass full CPU
reference/Metal recovery. The original intake baseline passes full recovery;
changed geometry, attributes, export, the initial two-transaction checkpoint and
eight invalid-command published-state checks pass. Full native validation after
those invalid commands, changed reopening, undo/redo and returned-intake recovery
did not complete. Full original-intake acceptance remains incomplete.

A separate actual Apple M5 Pro / Metal probe extracts the post-cut section and
constructs/places the exact returned profile and frame, without substituting an
earlier source section. That probe verifies read-only extraction and explicit
reuse; it does not complete the intake history/recovery matrix. See the exact
reports for checkpoint, executor and review scope.
