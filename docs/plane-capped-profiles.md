# Plane-capped profiles

`describe_operation` with `plane_capped_profile` returns an ordinary retained
Program-only constructor. Its complete action is `{ "kind": "plane_capped_profile",
"params": ... }`; it has no direct operation, selection edit or precise feature form.

`params` contains `outer` (XY point pairs), `holes` (`{name, points}` objects),
`lower` and `upper` plane triples `[intercept, x_slope, y_slope]`,
`coordinate_bound`, `max_rounding_error`, and `material`. All continuous controls
accept native Scalars. Each plane height at an authored XY point is computed in
f64 strictly as `(intercept + x_slope * x) + y_slope * y`. Every authored upper
height must be finite and strictly greater than its lower height.

The outer loop must wind counterclockwise and holes clockwise. Each loop has
3..64 points; there may be 0..8 named holes with differing corner counts. Names
are unique 1..48 ASCII letters, digits or underscores, starting with a letter; `outer` is reserved.
The constructor supports concave simple outer loops. It retains source order,
indices and names; it does not normalize winding or weld, round or resample input.

Exact dyadic predicates validate authored f64 loops: self-crossing/touching loops,
exterior/touching/nested/overlapping holes and wrong winding reject. Collinear or
repeated adjacent authored corners conservatively reject. Checked represented XY
also passes the kernel's owned hole-aware profile triangulator; all resulting
triangles must remain positively oriented in exact authored XY. These checks do
not loosen ordinary f32 precision, nondegeneracy, polygon planarity, contact,
topology or resource guards. Precision bounds apply to final authored coordinates.
Both authored and represented upper/lower heights must remain strictly ordered at
every point. Nonzero XY or Z underflow to f32 zero rejects explicitly; represented
layer collapse rejects before ordinary geometry publication.

For example, this action has a concave outer loop, one four-corner hole and one
three-corner hole:

```json
{"kind":"plane_capped_profile","params":{"outer":[[0,0],[8,0],[8,6],[5,6],[5,4],[0,4]],"holes":[{"name":"square","points":[[1,1],[1,2],[2,2],[2,1]]},{"name":"triangle","points":[[4,1],[4,2],[5,1]]}],"lower":[0,0.125,0],"upper":[2,0.125,0.25],"coordinate_bound":100,"max_rounding_error":0.00001,"material":0}}
```

Flattened vertices follow outer-then-hole authored order, all lower vertices then
all upper vertices. Optional `cap_triangulation` defaults to `legacy_first_ear`,
which is omitted on serialization and preserves existing cap triangle and face
order. Explicit `quality_ears_v1` ranks valid ears deterministically to improve
local cap triangle quality. Its score is the minimum normalized shape
`4*sqrt(3)*area / sum(edge_length_squared)` over authored and represented lower
and upper cap triangles. Ties retain traversal order. It does not promise globally
optimal triangulation or a minimum quality threshold. Both policies use the owned
hole-aware triangulator;
perimeter walls remain quads. Both reference and GPU publication use the existing
`IndexedSurface` operation dispatch. At maximum size the action has 576 XY points,
1,152 vertices, 1,756 faces and 2,332 physical triangles. Existing aggregate program
and document resource bounds also apply.

Face outputs are `<step>.group_top`, `.group_bottom`, `.group_walls`, `.group_outer`
and `.group_hole_NAME`. Corresponding vertex groups are under `<step>.vertices`.
The existing indexed `faces`, `surface` and vertex `points` roles are retained.
Re-resolve and count-check these outputs after every parameter regeneration.
New faces use the supplied material and zero UV0; existing attributes are preserved.

Native recovery requires `plane_capped_profile_v1`, including uses in nested
body/Boolean actions, history and retained request receipts. Older binaries reject
new-capability files. Opting into `quality_ears_v1` additionally requires
`plane_capped_profile_quality_ears_v1` throughout current content, history and
retained requests, including nested body/Boolean actions. Omitted and explicit
legacy policy remain compatible with the earlier capability prefix.

An independent dimension-target attachment may also use
kind `plane_capped_profile`; it remains bounded, checksum-covered data with a
revision stamp and SDK policy validation, separate from program inputs.
