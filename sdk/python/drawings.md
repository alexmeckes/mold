# Build editable native geometry from a drawing

Choose `draw` when the model follows one of these declarative drawings. It
constructs editable native source and retains the physical target from one spec.

Run `PYTHONPATH=sdk/python python3 -m mesh describe-drawing` to choose a shape
and supported edit command. Add a kind, such as `describe-drawing simple_prism`,
for required/optional fields, coordinate conventions, a small valid JSON example,
and fresh-process delivery checks. `from mesh import describe_drawing` exposes
the same JSON-ready information without an engine process. Save the returned
`example` object as the `draw --spec` file; declared dimensions instead require
the drawing/bounds envelope described below.

| Drawing kind | Geometry fields | Local edit |
| --- | --- | --- |
| `box_union` | Axis-aligned `boxes`, each with XYZ `min` / `max`; use `grid_panels: true` for full exposed-panel checks | `edit-dimension`, or [`edit-box-faces` for guarded literal planes](boxes.md#edit-several-literal-box-planes) |
| [`box_difference`](boxes.md#cut-boxes-from-stock) | Additive `boxes` and subtractive `cutters` with XYZ `min` / `max` | [`edit-box-faces` for literal stock/cutter planes](boxes.md#edit-several-literal-box-planes), or `edit-dimension` / `edit-dimensions` for bound coordinates |
| [`rectangular_sections`](#rectangular-sections) | Uppercase `axis`, ordered `sections` with `station` and 2D `min` / `max` | `edit-dimension`, or `edit-section-dimension` for literals |
| `faceted_sections` | `sides` and ordered `sections` with `station`, `radius`, optional 2D `center` | `edit-dimension` |
| `rectangular_profile` | `outer` / `holes` rectangles, uppercase `axis`, extrusion `interval` | `edit-dimension` |
| `simple_prism` | `outline`, `height`, optional principal `plane` and `origin` | `edit-dimension`, or `edit-prism-corner` for literal corners |
| [`plane_capped_profile`](plane-capped-profiles.md) | XY polygon `outer`, optional named `holes`, `lower` and `upper` plane coefficients | `edit-dimension`, or `edit-profile-corner` for literal coordinates |
| `separable_height_grid` | Explicit `x`, `y`, `f`, `g`, `base`, `bottom` | `edit-dimension`, or `edit-height-knot` for literal contributions |

For a sampled circular or elliptical polygon footprint, Python's
`mesh.polygon_loop((radius_x, radius_y), center=(0, 0), segments=32,
clockwise=False, rotation_degrees=0)` returns an unclosed tuple of literal XY
vertices. Use it directly as a `simple_prism` outline or a
`plane_capped_profile` outer loop or hole's `points`:

```python
from mesh import polygon_loop

outline = polygon_loop((0.2, 0.1), segments=24)
drawing = {"kind": "simple_prism", "outline": outline, "height": 0.05,
           "tolerance": 1e-5, "volume_tolerance": 1e-6, "max_triangles": 256}
```

Radii must be positive finite literals, and segments an integer in 3..64.
Rotation is counterclockwise in degrees. Clockwise winding keeps the first
vertex as its anchor. The helper samples straight polygon edges and does no
snapping, welding or coordinate rounding; native geometry and precision guards
remain in force. Wrap the tuple in `Polygon(...)` for a sketch profile.


Start with the [two-box JSON and one-command build/edit pair](README.md#draw-and-edit-named-dimensions).
A declared dimension needs an explicit bound and an actual geometry reference;
use the `{"drawing": {...}, "parameter_bounds": {...}}` envelope. Avoid declaring
the same geometry again in a separate construction program when this shared
drawing is the intended source of truth.

`compile_drawing(spec, *, parameter_bounds=None)` returns an existing editable native
`Program`, ready for `program.program()` review or ordinary `build`. The table above lists the supported drawings and their guarded edits.

`build_drawing(spec, *, parameter_bounds=None, binary, out=".", reference=False,
verify=True, receipt=True)` compiles that program and delegates delivery to
`build(..., dimension_policy=spec)`. Drawing coordinates are metres, with no unit
conversion. Verification reopens the delivery and compares native/OBJ outputs;
the receipt records checks and delivery hashes. Checkpoint target retention needs
a CLI supporting the dimension-target API.

Pass this file to `python3 -m mesh draw --spec drawing.json` for a prism with
an editable width. The [SDK guide](README.md) shows a literal-only example.

```json
{
  "drawing": {
    "kind": "simple_prism",
    "dimensions": {"width": 0.2},
    "outline": [[0,0], [{"parameter":"width"},0], [{"parameter":"width"},1], [0,1]],
    "height": 0.5, "plane": "xy", "origin": [0,0,0],
    "tolerance": 0.00001, "volume_tolerance": 0.0001, "max_triangles": 40
  },
  "parameter_bounds": {"width": {"min": 0.1, "max": 0.4}}
}
```

For a rectangular profile, specify `outer` and each member of `holes` with 2D
`min` and `max` coordinates, then set the extrusion `axis` and `interval`.
For a box union, use `boxes` with 3D `min` and `max` coordinates and
`grid_panels: true` to check complete exposed-grid panel correspondence. For regular
faceted sections, set `sides` and an ordered list of `sections`, each with
`station`, `radius` and an optional 2D `center`. Each uses the same top-level
quality fields and parameter notation as the extrusion above.
[Solid policy examples and supported limits](solid-policy.md)

```python
from mesh import compile_drawing, build_drawing
spec = {
    "kind": "simple_prism",
    "dimensions": {"width": 2},
    "outline": [[0,0], [{"parameter":"width"},0],
                [{"parameter":"width"},1], [0,1]],
    "height": .5, "plane": "xy", "origin": [0,0,0],
    "tolerance": 1e-5, "volume_tolerance": 1e-4, "max_triangles": 40,
}
bounds = {"width": {"min": 1.8, "max": 2.2}}
program = compile_drawing(spec, parameter_bounds=bounds)
# Review program.program(), or deliver:
# result = build_drawing(spec, parameter_bounds=bounds,
#                        binary="target/release/mesh-cli",
#                        out="artifacts/local/my-drawing", reference=True)
```

Every declared dimension requires exactly one explicit `{"min": ..., "max": ...}`
entry in `parameter_bounds`; extra or missing names reject. The original drawing
value must lie inside that range. Native parameters keep the same names and
original values. Geometry references compile to native `Parameter.ref(scale,
offset)` Scalars, retaining affine arithmetic. Bounds are never inferred or
expanded. Omit `parameter_bounds` on a literal-only drawing, or pass `{}`. There are no
bindings in axis names, facet counts, rotations, tolerances or quality settings.
Unsupported fields or bindings reject instead of baking parameter values.
Relief coordinates and heights support the same geometry bindings; their
`coordinate_bound` and `max_rounding_error` settings remain literal.

Construction uses existing kernel interfaces: polygon extrusion for prisms,
regular-polygon parallel lofts for faceted sections, indexed cell boundaries for
box unions, and a straight loft of congruent polygon sections for rectangular
profiles and holes. Prism origins bind directly to their principal frame.
Rectangular extrusion endpoints remain independently editable. The XZ plane's
normal is -Y, so a Y-axis rectangular profile places its sections in reversed
endpoint order; native affine sign composition retains both endpoint bindings.
Box coordinate planes must remain ordered throughout their complete parameter
ranges under the existing box builder's guards. Native coordinate, rounding,
profile, topology and transaction guards remain authoritative for every kind.
The constructor never adjusts them to admit a drawing.

A drawing supplies **one specification to two implementations**: the native
construction program and the independent Python target compiler. This catches
construction/output disagreements but does not provide a separately authored
expectation against a mistaken drawing. For that workflow, author the model and
[dimension target](dimension-policy.md) separately. No external grader is used or
modified by this constructor.

For explicit legacy delivery without target retention, call ordinary `build`
with the reviewed program and `**dimension_policy_from_spec(spec)`. After editing,
resolve independent target values explicitly and use those compiled checks with
`revise`; original retained parameter guards remain available. This is the same
physical target policy, without checkpoint target metadata.

## Edit several named dimensions together

To move several controls of a saved drawing in one revision, supply each
name, its current value, and its new value. For a drawing that declares
`width` and `depth` in metres:

```sh
python3 -m mesh edit-dimensions --source native.mesh.json --change width 0.4 0.45 --change depth 0.2 0.25 --out . --binary ./mesh-cli --reference
```

In Python use `edit_dimensions(source, changes=[("width", .4, .45), ("depth", .2, .25)], ...)`.
Every old value must match the native control and its saved target exactly.
The kernel applies the new values in one parameter transaction. Both deliveries
receive the same geometry checks. A rejected change publishes no revised files.

## Rectangular sections

Use `rectangular_sections` for a closed solid whose rectangular cross-section
changes along one world axis. Supply 2–32 sections in strictly increasing world
station order; negative stations are allowed. `axis` is uppercase `X`, `Y` or
`Z`. Each section has exactly `station`, `min: [u,v]` and `max: [u,v]`, with
both minima strictly below their corresponding maxima. UV uses the remaining
world axes in XYZ order: X → YZ, Y → XZ, Z → XY. Corresponding rectangle corners
are joined by straight planar panels between adjacent stations; both ends are
capped. There are no holes, resampling, smoothing or implicit stations.

Save this tapered pedestal drawing as `pedestal.json`:

```json
{
  "drawing": {
    "kind": "rectangular_sections", "axis": "Z",
    "dimensions": {"top_width": 0.4},
    "sections": [
      {"station": -0.1, "min": [-0.4,-0.3], "max": [0.4,0.3]},
      {"station": 0.2, "min": [-0.3,-0.25], "max": [0.3,0.25]},
      {"station": 0.8, "min": [{"parameter":"top_width","scale":-0.5},-0.2],
       "max": [{"parameter":"top_width","scale":0.5},0.2]}
    ],
    "tolerance": 0.00001, "volume_tolerance": 0.00001,
    "max_triangles": 40
  },
  "parameter_bounds": {"top_width": {"min": 0.3, "max": 0.5}}
}
```

Use fresh output directories under `artifacts/local/`:

```sh
export PYTHONPATH=sdk/python
python3 -m mesh draw --spec pedestal.json --out artifacts/local/pedestal-original --binary target/release/mesh-cli --reference
python3 -m mesh edit-dimension --source artifacts/local/pedestal-original/native.mesh.json --name top_width --expect 0.4 --to 0.45 --out artifacts/local/pedestal-edited --binary target/release/mesh-cli --reference
```

Station and bound coordinates accept the same named affine dimension references
as other drawings. All section profiles and frame origins remain in the native
`loft_resources` program. For Y, construction reverses the section/profile pairs
and negates station Scalars because XZ's normal is -Y. Saved target sections keep
the authored positive-world order. Native loft and parameter-domain guards still
apply. Independent checks cover the complete drawn panels and caps, bounds,
volume and closed topology on original and edited deliveries. Matching is exhaustive:
every corner must map bijectively and every panel must have complete oriented
triangle coverage, so duplicated or omitted panels reject. `coordinate_bound`
(default `1000000`) and `max_rounding_error` (default `0.00001`) are optional
literal precision guards; they never become editable dimensions.

Verified original and edited rectangular-section receipts also record an
independent [exported triangle contact check](intersections.md). Original audits
for guarded section edits run it before editing. This additional verification
does not change the retained drawing or its frozen quality policy; other
drawing kinds can opt in with `"self_intersections": {}`.

Use a current `mesh-cli` with `rectangular_sections` dimension-target support.
An older binary may support the underlying loft while rejecting retention of
this drawing kind; that delivery fails rather than silently dropping its target.
Native outputs remain `body.start_cap`, `body.end_cap` and `body.outer_walls`;
on Y the start cap is the last authored world station.

## Edit a literal section coordinate

`edit_section_dimension(source, *, station, field, expected, value, binary,
out=".", reference=False)` selects an original section by its exact world-axis
station. Choose `station`, `min-u`, `min-v`, `max-u` or `max-v` as the field.
Station edits move the existing section; extent edits move both matching corners
of that rectangle. Unaffected section coordinates, affine bindings, parameter
ranges and quality settings stay unchanged.

For the pedestal above, move its literal middle station without first declaring
a parameter, using a fresh output directory:

```sh
PYTHONPATH=sdk/python python3 -m mesh edit-section-dimension --source artifacts/local/pedestal-original/native.mesh.json --station 0.2 --field station --expect 0.2 --to 0.25 --out artifacts/local/pedestal-station-edit --binary target/release/mesh-cli --reference
```

The old value must match exactly and the requested coordinate must move after
f32 conversion. A bound field rejects with guidance to use `edit-dimension`.
Both complete drawings must pass their original quality policies. The helper
checks all retained native bindings against the original drawing, audits its
export, verifies the source hash, then publishes the edit with full history,
fresh-process reopen checks and a receipt. The original source is preserved.

The standard command includes `edit_receipt.drawing_changes`: exact changed
drawing paths and old/new values, before/after digests and total change count,
with at most eight displayed changes. Inspect `truncated` and any omitted-value
digests before asserting complete locality. This also covers named guarded
drawing edits when the original saved target is current; missing or stale
original targets provide no such record. `check-receipt` exposes supplied evidence
under `recorded_edit_locality.drawing_changes`; its receipt is unsigned. For a
new independent load of both native files, use
[`compare-revisions`](revision-compare.md). Exact field comparisons distinguish
missing fields, numeric types and signed zero.

## Edit a named dimension

```sh
PYTHONPATH=sdk/python python3 -m mesh edit-dimension --source ORIGINAL/native.mesh.json --name height --expect 0.3 --to 0.35 --out EDITED --binary target/release/mesh-cli --reference
```

Use a name actually declared by the drawing. The command guards the original
named value, updates the retained source parameter and independent target
value together, and checks the complete revised delivery. Bounds, volume error,
surface tolerance, triangle budgets and unaffected source fields are preserved.
Native parameter ranges and topology guards still apply. Both `draw` and this
edit reopen the saved native in a fresh process, compare its export bytes and
publish the verified OBJ with a receipt; the original native remains unchanged.
For box unions, `grid_panels: true` retains the full panel check on revision.
See [box check scope and limits](box-check.md), [solid policies](solid-policy.md)
and [delivery evidence](delivery.md).

## Edit a literal polygon corner

`edit_prism_corner(source, *, index, expected, value, binary, out=".", reference=False)`
edits one authored UV pair on an ordinary polygon extrusion with a current
`simple_prism` target. The index is zero-based in the saved drawing. Both
coordinates at that corner must be literals. The helper checks the original
outline, placement, depth and exported geometry, then changes the corner in
the retained program and drawing. The revised receipt records the original
source hash, guarded edit and fresh export checks. For a coordinate bound to
a named dimension, use `revise` with the original parameter range.

## Authored indexed cages

Use `indexed_cage` for a closed connected polygon cage whose authored XYZ coordinates
are the editable source. One declaration compiles to a native `indexed_surface`
program and retains a separate complete target: every polygon's exported coverage,
bounds, topology and an exact authored signed-volume interval are checked. Verified
receipts also run the bounded exported triangle self-intersection audit. Native
validation remains authoritative. There is no welding, winding repair or coordinate
rounding. This is an ordinary f32 geometry path with authored f64 Scalar evaluation.

```json
{"kind":"indexed_cage","positions":[[0,0,0],[2,0,0],[0,3,0],[0,0,{"parameter":"height","scale":1,"offset":0}]],"faces":[[0,2,1],[0,1,3],[0,3,2],[1,2,3]],"vertex_groups":{"tip":[3]},"face_groups":{"base":[0]},"dimensions":{"height":4},"coordinate_bound":20,"max_rounding_error":0.000001,"material":7,"tolerance":0.00001,"volume_tolerance":0.0001,"max_triangles":12}
```

Save a bound drawing in the usual envelope with `parameter_bounds` containing
`{"height":{"min":2,"max":6}}`. Run `python3 -m mesh describe-drawing indexed_cage`
for discovery and `draw --spec drawing.json --out FRESH_OUT --binary BINARY --reference`
for delivery. Named dimensions use `edit-dimension` or `edit-dimensions` after reopening.
Optional `samples`, `material_probes` and `self_intersections` retain their existing
quality-policy meanings. Named groups, material, coordinate and rounding guards are
preserved in the native source. Guards are literal values; XYZ coordinates can use
affine dimension references.

For a local tip edit, use the existing count-checked source-edit command:

```sh
PYTHONPATH=sdk/python python3 -m mesh move-indexed-region \
  --source SOURCE --step body --group tip --count 1 --axis z --delta .25 \
  --tolerance .00001 --binary BINARY --reference --out FRESH_OUT
```

`move-indexed-regions` accepts an atomic batch through `--moves`. Both commands
require the current saved target to match the complete native indexed construction,
audit the original export, freeze selectors against original authored coordinates,
then update only selected target coordinates alongside their guarded source fields.
A bound coordinate preserves its parameter and slope and changes its local offset.
All unselected fields and quality policies remain unchanged; `--tolerance` must
match the saved drawing. The revised native is reopened and independently checked
before publication. Other attached target kinds continue to require their own edit
commands. The original source is read only.

The independent cage checker permits 4..256 vertices, 4..256 faces, 3..64 corners
per face and at most 1024 total corners; triangulation must also satisfy its bounded
panel audit and the authored triangle budget. Retained targets have a separate
4096-node/64 KiB bound. Faces use distinct zero-based local indices, every vertex
must be used, vertex links must be single cycles, and all faces must form one closed
consistently oriented shell with positive volume. Each polygon must be simple and
planar within the supplied surface tolerance. These bounds are deliberately smaller
than the standalone native `indexed_surface` constructor.
