# Local insets around curved ports

Use `describe_operation` for `inset_perforated_surface_region`. This ordinary
opt-in operation creates local width/depth bands around an explicitly selected
perforated surface patch, retaining its distinct openings. The existing
`inset_surface_region` keeps its disk-only contract. This is not a precise-session
operation, a global projected inset, or an automatic hole detector.

The [editable two-port armor example](examples/inset-perforated-surface-region/program.json)
uses the [original authored source](examples/inset-perforated-surface-region/frozen-source.program.json).
It selects 26 roof triangles and separately targets two four-edge rims by
intersecting roof edges with named inner-wall edges. The unchanged source has
48 vertices, 113 edges, 63 faces and 100 physical triangles, with volume
2509/96. A one-ring candidate has 72 vertices, 161 edges, 87 faces and 148 physical
triangles: 26 cap faces, 24 band quads and 37 untouched faces. Its closed Euler
characteristic remains -2. Curved surface resampling can change the enclosed
volume even at zero depth; the example does not promise volume preservation.

## Targets and parameters

A program edit has a count-checked Face Target in 2..32 and
`holes: [{name, target}]`. Each secondary target is an Edge Target with equal
`min_count` and `max_count` in 3..64. A selection edit instead uses
`holes: [{name, selection, expected_count}]`; the exact count is required.
The direct operation uses `holes: [{name, edges}]`. Provide 1..16 unique names
of 1..64 ASCII alphanumeric, underscore, dot or hyphen bytes. Each target must
equal an entire distinct inner boundary cycle. One outer cycle remains unnamed.
Input edge order does not determine the cycle or correspondence.

`params` contains an explicit `direction: [x,y,z]` and 1..4
`rings: [{width, depth}]`. These use the established represented-f32 controls;
Scalar leaves evaluate once through checked finite/non-underflow f32 lowering.
Widths must be positive and strictly increasing. Depth is signed displacement
along frozen area-weighted source normals. The direction certifies a physical
graph in the deterministic dominant world-axis chart; it does not replace the
source normal or flatten the source.

Width uses the existing local tangent supporting-line miter and actual source
triangle/hinge tracing. Each boundary is traversed separately. Miters are bounded
to eight widths; traces allow 128 triangle crossings and reject distinct ambiguous
solutions or exits. Adjacent physical triangle normal dot must be at least 0.25.
Absolute width and depth are at most 20% of the shortest source edge.

Source and final graphs must be connected oriented manifolds with valid selected
vertex fans and Euler characteristic 1 minus the number of holes. Stored quad
diagonals define the physical triangles. Every source/output triangle must face
the authored direction, with cosine greater than 1e-7, and form a strict projected
graph. Outer/inner rims must be simple, opposite, strictly contained, disjoint
and nonnested. Exact orientation of intended-f64 physical triangles is checked
in that same chart before publication; rounding cannot hide a projected fold.

## Fields, roles and limits

The selected source must have uniform material/shading and coherent shared-vertex
UV0, optional UV1 and RGBA samples. Optional channels must be present on all or
none of the selected faces. Retiring an internal seam or nonzero crease rejects.
New cap/band fields sample source barycentrics before normal depth. Root vertices
keep their original IDs and coordinate bits. Unselected faces and fields and
surviving edge records stay intact. Unattached selected interior vertices may
retire. Cap faces receive new IDs while retaining source connectivity and actual
diagonals. Generated faces have all selected faces as ancestry; use the new roles
for individual bands rather than treating ancestry as a per-parent spatial map.

Face roles are `faces`, `cap`, `band`, `band_N` (one-based), `outer_bands`,
`hole_bands.NAME` and `untouched`. Edge and vertex roles include `loop_i`
(zero-based, root is 0), `loop_i.outer` and `loop_i.holes.NAME`. The qualified
`holes` namespace allows a hole named `outer`. Legacy `outer` and `inner`
aggregates mean all original roots and all final loops respectively; `edges.loops`
contains all levels across all rims.

Total boundary count is 4..64. Generated guides
`boundary_count * ring_count + cap_interior_count` and generated faces
`boundary_count * ring_count + selected_faces` are each limited to 64.
Source plus guides is at most 16,384 vertices; source plus generated faces is at
most 4,096; source edges are at most 32,768 and actual physical triangles at most
16,384. These combined budgets can reject an otherwise valid number of rings.

Existing feature-relative coordinate/rounding, normal, physical triangulation and
full intended-f64 and published-f32 contact checks remain. Generated altitudes,
source edges, width differences and depth changes can impose a stricter precision
limit than the authored parameter bounds. Some small nonzero curved-depth edits
therefore reject. No snapping, weaker tolerance or contact exception is applied.

## Recovery and verification

The native capability `inset_perforated_surface_region_v1` follows
`extrude_perforated_region_v1` with an independent usage guard. Direct, selected,
program, nested bodies/Booleans, histories and abandoned requests are covered.
Asset requirements include every retained embedded use and unreferenced document.
Ordinary and asset native versions remain unchanged; earlier readers reject use
of the new capability. Prepare/discard/commit, replay, undo/redo and native
reopening retain the definition.

When a guide exceeds the binary32 placement bound, the error names a source vertex
or a candidate vertex from the final audit, together with its world axis. Compare `error` to `max_error` for rounding loss and the magnitude
of `target` to `coordinate_limit` for an out-of-range position. `local_feature`
records the scale that set both bounds.

Run `python3 scripts/review_inset_perforated_surface_region.py --mode both
--old-reader OLD_CLI --out NEW_DIRECTORY` after integration. It reuses the model's
frozen two-port source fixture, checks source regeneration, band roles and rays,
Scalar width/warp edits, sampled fields, rollback and ordinary/asset native
reopening. A separate sloped control uses independently computed dyadic guide
positions and a physical Simpson-volume oracle at zero and nonzero depth.
It requires an actual adapter for GPU execution and writes a fresh directory.
Acceptance claims require its retained execution report; old rejection controls
and source-trace calculations alone do not establish publication success.
