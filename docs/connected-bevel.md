# Connected bevel chains

`connected_bevel` constructs uniform straight chamfers on a connected selection
of 1–64 interior edges, including convex and reentrant edges on the same part.
Each selected endpoint must have exactly three incident faces and three incident
edges forming a closed neighborhood. Incident faces must be simple planar
polygons. Remote geometry can be nonconvex and can contain independent components.

Direct Rust/JSON operations carry explicit edge IDs:

```json
{"kind":"connected_bevel","parameters":{"edges":[1,2],"width":0.025}}
```

Selection and program edits use the selection's edges:

```json
{"kind":"connected_bevel","width":0.025}
```

Width is perpendicular travel into each incident face. Only the chamfer profile
is supported; `segments` is not a field. Face boundary offset intersections form
miters. At a two-edge junction each strip ends one width before its miter and a
separate planar junction panel continues to the shared miter edge. Mixed-sign
offsets that end at different positions on an unselected edge receive a
conforming retained-edge split and an additional triangular transition. Three-edge
junctions also receive a central triangular patch. At a one-edge termination the
third incident face is retained and its corner becomes the chamfer chord.
`termination_faces` identifies these retained cap faces.

Outputs are `modified_faces`, `bevel_faces` (central edge strips),
`junction_faces`, `termination_faces`, and `faces` (all modified/new faces).
Face IDs survive local reshaping. Remote face, vertex and edge IDs and attributes
remain unchanged. The operation does not require the component to be convex and
does not invoke the older convex `local_bevel` implementation.

Retained UV0, UV1 and linear RGBA charts use independent affine interpolation from
the original face corner and its two neighbors. Reflex corners can require signed
extrapolation. Invalid color ranges reject the edit; values are never clamped.
Each generated patch has a fresh planar UV0 chart; generated UV1 equals UV0 when
all its parent faces have UV1. Generated color is the arithmetic mean of all
original corner colors on the lowest-ID parent face, repeated on the patch.
This explicitly generated constant color does not blend charts from different
faces. Optional channels must be present on all or none of a patch's parents.
Generated patch edges are seams; surviving shortened source seams are retained.
Incident creases reject.

Every selected edge must exceed four widths. Each local corner displacement's
neighbor coefficients must have magnitude below 0.4. The source budget is 8192
vertices/faces. Construction uses local f64 offsets and audits f32 literals to
`width * 1e-5`; unrepresentable widths reject. Collapsed strips, higher-valence
junctions, invalid attributes and all exact represented-triangle intersections
reject before publication. Failure preserves published content, revision, history
and request receipts. Pure planning leaves its input unchanged; failed program
replay may reserve provisional allocator IDs under the existing document contract.

[The runnable JSONL example](examples/connected-bevel.jsonl) extrudes a concave U
outline and edits a 16-edge network with both convex/reentrant edges and two-/
three-edge nodes. Native documents require `connected_bevel_v1`; the guard covers
current programs, undo history and retained abandoned request receipts. Older
clean documents upgrade. Existing bevel operations keep their previous contracts.
