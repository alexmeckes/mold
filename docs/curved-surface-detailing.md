# Curved surface detailing

This milestone adds connected curved-region edits, explicit conforming normal policies,
projected surface paths/cuts and arbitrary-profile multi-span sweeps. Rust owns topology,
clipping and attribute transfer; the configured GPU executor materializes position and
UV0 recipes before readback and validation. The reference executor uses the same plans
and policies. Optimization remains paused; this milestone makes no scaling claim.

## Public interface

`mesh-cli run` exposes `capabilities` and `schema`. The schema bundle includes low-level
operations, named-selection edits, parameterized programs, JSONL requests and both
projection report types. Native documents advertise `surface_detailing_v1`; legacy
checkpoints migrate only when current content, history and recorded requests contain
no unadvertised new operation payloads. Existing `conform`, planar region operations
and single-span variable sweep retain their previous behavior.

| Feature | Rust operation | Selection/program form | Outputs |
| --- | --- | --- | --- |
| Curved region | `SurfaceRegion { faces, spec }` | `surface_region { inset, depth }` | `faces`, `cap`, `border` |
| Surface cut | `SurfaceCut { faces, path, direction, max_distance }` | `surface_cut` with the same fields except faces | `faces`, `inside`, `outside`, `edges.cut` |
| Explicit conform | `ConformSurface { vertices, target, ... }` | `conform_surface { target_selection, ... }` on vertex selections | Existing identities and attributes |
| Multi-span section sweep | `MultiSweep { params }` | `multi_sweep` constructor action | `faces`, `side_faces`, `start_cap`, `end_cap` |
| Projection inspection | `conform::inspect_projection` | `inspect_projection` read request | `projection.samples` |
| Surface polyline trace | `surface_path::project_path` | `project_surface_path` read request | `path.pieces` |

Continuous program inputs support bounded scalar parameter references. Discrete counts,
policies and topology remain explicit. Generated IDs change on replay: use named outputs
or count-checked semantic queries. Failed planning or materialization does not publish
partial document changes.

## Curved region inset and depth

The selection must be a connected, orientable disk of 1–256 triangles/quads with at
most 512 selected vertices and one boundary of 3–128 vertices. Source limits are 2,048
faces and 4,096 derived triangles. Selected triangle normals must lie within 75 degrees
of their area-weighted mean. Holes, closed components and pinched fans are unsupported.

`inset >= 0` moves boundary cap vertices toward incident face centroids in their local
tangent planes. Signed `depth` moves cap vertices along selected area-weighted normals.
At least one value must be nonzero, and each magnitude is at most 20% of the shortest
selected edge. This defines vertex travel, not a constant-width geodesic offset. A
short fragment left by a cut can therefore restrict subsequent inset/depth substantially.

The cap retains face identities, UV0, UV1, colors, materials and shading. An ordinary
quad receives an explicit diagonal matching its source triangulation. Its UV charts
stretch with the geometry. New connected border quads inherit their owner face's material
and shading, use per-edge length-by-slant UV charts, and duplicate endpoint colors.
UV1 is generated for a strip only when its owner has UV1. Chart discontinuities become
seams; protected cap edges retain their metadata. Position rounding, orientation,
represented geometry and intersections are audited before publication.

## Conforming with explicit normals

`normal_policy` is `hit_triangle` or `interpolated_smooth`. Smooth normals interpolate
split corner normals barycentrically, respecting flat shading and positive creases.
A UV seam alone does not split a smooth normal. Projection is nearest or forward
ray direction; misses explicitly reject or keep source vertices. Distance bounds the
pre-offset hit, and signed offset follows the selected normal policy.

For hits within a barycentric weight of `1e-5` of a real shared edge/vertex, the operation
examines incident triangles sharing those vertex IDs. Normals are evaluated on the
feature; a maximum pairwise vector difference greater than `1e-3` is ambiguous.
`ambiguity: reject` aborts for either normal policy. `canonical` chooses the normal of
the lowest `(face, triangle)` incident candidate and retains the actual hit point.
Canonicalization can intentionally alter the normal near a feature; it does not promise
continuity across hard creases. Legacy `conform` retains its triangle-normal behavior.

`inspect_projection` reports points, barycentrics, chosen normals, feature vertex IDs,
candidate counts, canonical normal owner, disagreement and ambiguity without changing the document. Use
`canonical` to inspect ambiguous samples; `reject` returns an error instead.

Source edits select complete vertex components, at most 1,024 vertices in a source
with at most 8,192 faces; target meshes
contain 1–2,048 triangles. Named source and target selections must be disjoint. Inspector
input is at most 1,024 finite points. Distance is in `(0, 1e6]` and offset magnitude is
at most `1e6`. Validation covers the represented edited mesh, not an unsampled continuous
offset surface or a global surface-clearance guarantee.

## Projected paths and cuts

Both tools project onto a selected single-valued disk in an explicit direction. The
selection contains 1–128 faces and at most 128 derived triangles; the source contains
at most 2,048 faces/4,096 triangles. Path points lie in a plane perpendicular to the
direction, and forward ray distances must lie in `[0, max_distance]` within the declared
numeric tolerance; `max_distance` is in `(0, 1e6]`.

`project_surface_path` accepts 2–64 open or 3–64 closed points and returns up to 4,096
actual triangle intervals. Each piece identifies its source segment, face, global
triangle index, parameter interval and f64 endpoints. It traces complete segments,
not just their endpoints. Missing coverage, multiple layers and grazing projection
reject. Shared-edge intervals have a deterministic canonical owner.

`surface_cut` accepts a simple strictly convex loop of 3–16 points strictly inside the
patch. It splits source triangles into real topology, conforming split edges in adjacent
unselected faces where necessary. It preserves parent materials, shading and ancestry,
barycentrically interpolates each parent chart's UV0/UV1/colors, preserves subdivided
edge protections and marks the contour as a seam. The contour must be one closed
manifold loop. The output is limited to 4,096 faces and 4,096 vertices.

Coordinates and clipping use f64 calculations with explicit relative tolerances; final
positions are represented as f32 and audited. Near-degenerate arrangements reject.
These are directional footprint tools, not general geodesic drawing, nonconvex cutting
or remeshing of arbitrary layered surfaces. `delete_faces` can remove the cut's inside
region while preserving all surviving corner channels and deleting only removed
faces' UV1/color entries.

## Multi-span arbitrary-profile sweep

The outer section is a simple counterclockwise polygon of 3–64 corners without a
repeated closing point. The [shell-finishing extension](shell-finishing.md) adds up to
16 named holes, at most 64 corners per hole and 256 section corners overall. Concave profiles are supported. The open path requires distinct first and last centers and contains 1–16
cubic Bézier spans with 2–128 intervals per span, at most 512 total intervals and 8,192
vertices. Each span has cubic controls for positive anisotropic section scale and
radian twist. Twist controls are bounded to ±32π.

Adjacent spans must share exactly the same endpoint position, scale and twist and
have aligned tangent directions (unit dot at least `1 - 1e-6`). This is direction
continuity; derivative magnitudes need not match. Joins share one ring rather than
overlapping caps. Frames use parallel transport from a valid initial up vector. Projected `up` defines
the initial profile X axis; profile Y is tangent cross X. Positive radian twist rotates
profile X toward profile Y.
Sampled turns must be under 90 degrees and twist changes at most π/2 per interval.

Sides are explicit-diagonal quads. UV0 follows normalized section perimeter and sampled
centerline arclength, with a longitudinal seam; optional caps use profile coordinates.
The constructor creates no UV1/colors, preserves existing source attributes when
appended, and validates the complete resulting mesh. Sampling is explicit: there is
no adaptive refinement, closed-path twist correction or guarantee about
unsampled cubic geometry.

## Acceptance workflow

The fixture under `artifacts/curved-surface-detailing/` constructs sci-fi shoulder armor
with an open curved shell, inset panel, vent apertures, raised trim and a multi-span
cable. The shell is intentionally an open surface using a double-sided material;
at the time of this recorded run, legacy solidify rejected secondary UV/color channels.
Current solidify supports those channels through [explicit transfer](shell-finishing.md).
This historical fixture is not a watertight
thickened shell. Attributes are authored before the new cutting/detailing operations
so the workflow exercises transfer rather than merely applying attributes afterward.

Verification covers the actual GPU and reference outputs under the same policy,
parameter replay, invalid-edit atomicity, undo/redo, native save/reopen and continued
editing, GLB validation and actual Godot import. The standalone viewer displays actual
exported geometry and color-coded material groups; it is not a PBR renderer. Recorded verification
reports are the source of exact counts and tolerances.

The recorded shoulder run (`artifacts/curved-surface-detailing/verified/shoulder/report.json`, archived)
contains 293 source vertices and 339 faces, exporting four parts and 521 triangles. GPU
and reference positions, UV0 and UV1 match exactly across the recorded default, resized
and restored states; remaining mesh fields also match exactly. Twelve material/channel
UV audits pass. Khronos validation (`artifacts/curved-surface-detailing/verified/shoulder/shoulder.glb.validation.json`, archived)
reports zero errors and warnings, and Godot import (`artifacts/curved-surface-detailing/verified/godot-shoulder-final/report.json`, archived)
checks all four meshes, bounds, both UV channels, colors and shading frames without failures.

Public nearest-surface queries verify the cable's 12 cap vertices at each of the two
recorded widths: maximum distances are approximately `4.88e-8` and `8.14e-8`, below
`2e-6`. This is sampled endpoint contact, not a global clearance or continuous-range
guarantee. See the artifact guide (`artifacts/curved-surface-detailing/README.md`, archived) for
reproduction, failed attempts and the actual exported view (`artifacts/curved-surface-detailing/verified/shoulder/isometric.png`, archived).

The final-code replay (`artifacts/curved-surface-detailing/verified/shoulder-final/report.json`, archived)
repeats the complete acceptance after fixing shared-edge trace cancellation. Its
output identity report (`artifacts/curved-surface-detailing/verified/shoulder-final/output-identity.json`, archived)
confirms that the GLB, default/resized meshes, resolved assembly and engine expectations
are byte-identical to the retained run. The recorded Godot, validator and visual evidence
therefore applies to the final export.
