# A derived service-cover skin

Use `describe_operation` for `copy_face_region`. It copies a selected connected
open patch into fresh translated topology while retaining the complete original
mesh. The copy keeps its existing apertures, logical rings, physical diagonals and
corner fields. No source coordinates, bridge faces, caps or nearest-point welds
are authored or inferred.

The [editable two-port service cover](examples/copy-face-region/program.json)
reuses the authored grid from the perforated-inset example. It selects the existing
26-triangle roof by a count-checked named output, lifts a copy by 1/2 in world Z,
then applies the existing `variable_shell` inward by 1/8 to `cover.copies`.
The stock remains intact and both sightlines remain open. Editing `lift` to 3/4
regenerates the cover from the live source, rather than moving a baked duplicate.
The fixture carries coherent XY UV0/UV1 and authored signed-zero blue color values.

The [frozen original unpainted control](examples/copy-face-region/legacy-control.json) rejects a partial `linear_array` because
it requires complete vertex-connected components. The [painted control](examples/copy-face-region/painted-manual-control.json) rejects
its missing attribute-transfer policy first. A manually authored indexed skin
reproduces the old geometry workaround, but does not automatically retain UV1 or
color fields; those must be reauthored separately. These are distinct controls.
The new operation leaves both existing array policies unchanged.

## Interface and bounds

The direct operation is `CopyFaceRegion { faces, offset: [f32;3] }`. Selection edits
use `CopyFaceRegion { offset }` and the existing primary face selection. Program
edits use the same field with three Scalars and require a count-checked Face
Target in 1..1024. Scalars use the existing finite, non-underflow represented-f32
lowering; this does not introduce authored-f64 placement controls or a precise
feature-stack action.

The selected patch must be edge-connected, oriented and manifold with connected
vertex fans. It must be open, with nonempty closed simple boundary cycles;
closed, disconnected and pinched selections reject. Ordinary logical polygon
holes and declared physical quad diagonals are supported. There is no planar or
single-valued projection requirement, and no inference of an exterior loop.

Selected faces have at most 64 total corners each and at most 2,048 physical
triangles in total. Whole-source ceilings are 4,096 faces, 16,384 vertices,
32,768 edges and 8,192 physical triangles. Result ceilings are 8,192 faces,
32,768 vertices, 65,536 edges and 16,384 physical triangles. Physical counts include
polygon holes. Whole-source validation and manifold guards still apply; this is
not a source-repair operation. Existing global allocator, output-name, document
and native resource bounds also remain.

The offset must be finite and have at least one moving axis. The engine checks the
sum of each binary32 source coordinate and offset before rounding the result.
The intended position must be exactly representable in binary64. For example,
adding 1 to 2⁻⁹⁰ rejects because binary64 loses the smaller term. A stationary
axis keeps its original coordinate bits, including signed zero.

Each moving axis must survive binary32 publication. Its maximum placement error
is 2 × 10⁻⁶ times the smallest of its displacement, the source vertex’s local
feature size and the published vertex’s local feature size. The feature size
uses the incident physical triangles’ edge lengths and altitudes. Source and
intended world coordinates must also fit within 10⁸ times the smaller of the
source feature size and the smallest moving-axis displacement. A full-unit lift
can therefore reject if the same command asks for an unresolved sideways shift.

The copy must retain its physical triangulation and pass orientation checks.
The engine checks both the intended and published meshes for contact under the
ordinary two-million candidate-pair bound. Independent fixtures place a protected triangle so that rounding hides one
crossing and introduces another. Both crossings roll back the edit. A successful
copy can then be thickened with `variable_shell`. Intended crossing (`benchmarks/overnight-modeling-2026-12-05/copy-face-region/intended-contact.json`, archived) · Published crossing (`benchmarks/overnight-modeling-2026-12-05/copy-face-region/published-contact.json`, archived)

## Fields and names

Every original vertex, face and edge ID and record stays unchanged, including
coordinate bits, stored endpoint order and optional fields. New faces directly
clone the selected rings, hole names, material, shading, physical diagonal,
UV0, independent UV1 and RGBA corner rows with fresh vertex references. Each
actually used selected-face edge is cloned with its seam/crease bits. Edges
merely joining selected vertices elsewhere are not copied. New channel samples
are not interpolated, averaged or reprojected.

Face roles are `copies`, `faces` (the same copies), `source` (selected originals)
and `untouched` (other original faces). Edge and vertex roles are `copies` (all
new copied entities) and `rim` (only the new selected-boundary entities across
all cycles). Existing source names remain on the original identities. Copied
faces record their source parent, and references remain revision-scoped.
Use `cover.copies` as the exact 26-face target for the example's following shell.
After shelling, use `skin.front`, `skin.back`, `skin.rim` and `skin.faces`; do not
expect retired copy-face IDs to remain usable.

The example starts with 48 vertices, 113 edges, 63 faces and 100 physical
triangles. Copy-only has 72 vertices, 164 edges, 89 faces and 126 physical
triangles, two components, 24 boundary edges and Euler characteristic -3.
After shelling it has 96 vertices, 263 edges, 163 faces and 200 physical triangles,
two closed components and Euler characteristic -4. The 63 original stock faces
and their fields remain intact. The generated shell has 26 front, 26 back and
48 rim triangles. The original stock volume is 2509/96; the curved shell does not
claim a planar area-times-thickness volume formula.

## Recovery and verification

The independent capability `copy_face_region_v1` follows
`attributed_boolean_solid_v1`. Typed guards cover direct operations, selected edits,
programs, nested bodies/Boolean operands, histories and abandoned requests. Asset
requirements scan retained embedded uses including unreferenced documents.
Native versions remain unchanged. Earlier readers reject retained use; ordinary
and asset prepare/commit, replay, undo/redo and reopening retain the explicit copy.

Run `python3 scripts/review_copy_face_region.py --mode both
--old-reader POST_ATTRIBUTED_CLI --out NEW_DIRECTORY` after integration. It verifies
exact original records and copied fields, including signed-zero bits, before
shelling. It compares the final surface fields and edge metadata with a separate
indexed construction using the same published skin coordinates and separately
authored fields. That comparator verifies the published surface; it does not
replace the intended-position/contact audit. Named roles, both bores, Scalar
offset edits, rollback and native reopening are checked. Both-executor mode
reopens each ordinary/asset checkpoint on the opposite executor, verifies its
immutable mesh, replays a retained request and executes a new parameter edit.
Single-executor mode reloads on the same executor. Actual GPU execution requires
an adapter, and the driver writes a fresh directory. Retain its execution report
before claiming acceptance of the new operation.
