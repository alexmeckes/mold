# Authored surface corridors and cuts

`surface_trace` follows an authored corridor across a triangle surface. Every
span unfolds its ordered edge-adjacent triangles into a common intrinsic plane,
connects its two barycentric anchors by a straight line, and checks the actual
crossing interval in every triangle. Consecutive spans can turn freely. This
supports open paths and closed nonconvex panels on folded surfaces without one
global projection direction. It is a bounded authored route, not an automatic
route finder or a shortest-geodesic solver.

The direct operation takes `faces` and `params`. A span has `route`, `start` and
`end`: `route` is an ordered list of selected triangle FaceIds, and the endpoints
are three nonnegative barycentric weights in the stored corner order of the
first and last triangle. Weights must sum to one within `1e-6` and are normalized
in f64. No triangle may repeat within a span. A triangle may appear in multiple
spans. Consecutive anchors must meet on the same surface point, using local incident
edge/altitude tolerance. Different owning faces must share a topological edge or
vertex containing both anchors; nearby disconnected layers cannot join. `closed:true`
also joins the last endpoint to the first.

Use `describe_operation` / `schema` to discover the exact direct, selection and
program shapes. Selection edits resolve every corridor entry through a separate
exactly-one-face selection. Program entries use count-checked face targets and
resolve each entry again during regeneration. Barycentric endpoints are scalar
controls in programs. References are revision scoped; clients must handle u64
IDs losslessly. An ID from one mesh snapshot must never become a stored replay
dependency.

The read-only report returns each span's ordered face intervals, normalized
`start_t` / `end_t`, world-space f64 endpoints, and total traced length. It does
not mutate the document or execute a GPU recipe. Inspection can trace an open
path with interior endpoints. The mutation has stronger topology constraints:
open endpoints must lie on selected patch boundaries, and the complete path must
be simple, without self-contacts, overlaps, vertex hits or dangling cuts. An
interior closed path is supported. Every noncoplanar bend is generated at its
actual shared edge; callers do not have to author those crossing points.

The cut reuses the polygon knife's topology partitioning after the new corridor
solver supplies exact f64, face-owned intervals. This private adapter clips each
interval against its verified owning triangle before rounding positions; it does
not relax ordinary `knife_path` tolerances. `mark_seam:true` marks the resulting
cut edges as seams. It does not detach the surface or create side walls. Consume
the named `edges.cut` output for later seam, extraction or panel work.

Named outputs are `faces` (changed/conformed faces), `cut_faces` (replacement
cells), `edges.cut`, and `vertices.inserted`. Face provenance points to the
original face. Original vertex positions remain unchanged. UV0, optional UV1 and
corner colors are interpolated in each triangle's own chart; authored retained
corners keep their values, materials and shading are retained, and original edge
seams/creases survive subdivision. Incident unselected faces are conformed. They
must satisfy the existing knife affine-field and ordinary-planar-face contracts;
explicit warped quads and incompatible incident fields reject.

Bounds are 1–128 distinct selected triangle faces, 1–32 spans, at most 128 route
entries total, and source limits of 2,048 faces, 8,192 vertices/edges and 4,096
derived triangles. Cutting allows at most 64 crossed face intervals. The knife
candidate limits additionally bound inserted vertices, cells and triangles.
Grazing shared edges, existing vertex contacts, tiny intervals, missing route
coverage and ill-conditioned triangles reject. Exact-to-f32 error is checked
against the smallest incident final edge length or triangle altitude (`2e-6`
relative), with the existing dimension/coordinate conditioning bounds. A remote
large face cannot loosen that final local-feature audit. Final geometry and all
attributes undergo full validation; failures publish nothing.

See [knife paths](knife-path.md), [curve sculpting](curve-sculpt.md), and the
[agent guide](agent-guide.md) for transaction and continuation rules.
