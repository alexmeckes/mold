# Read-only mesh quality diagnostics

The Python SDK's [`assess_mesh_quality`](../sdk/python/mesh-quality.md) evaluates
explicit caller-selected limits against this report and retains the policy,
reference, sampling options and observations. A successful diagnostic by itself
does not establish acceptance.

`inspect_mesh_quality` inspects the current ordinary document's represented
polygon triangulation without changing coordinates, attributes, selections,
history, preview state or native capabilities. The diagnostic runs on the CPU,
including in a GPU session. It rejects while a precise document is active;
precise f64 positions are never silently narrowed for this report.

Discover the typed request and report:

```jsonl
{"command":"describe_command","command_name":"inspect_mesh_quality"}
```

The `schema` bundle includes `mesh_quality_options` and `mesh_quality_report`.
`capabilities.mesh_quality` publishes the hard limits. The ordinary request has
an explicit `expected_revision`, optional `options`, and optional `reference`:

```jsonl
{"command":"inspect_mesh_quality","expected_revision":0,"options":{"hotspot_limit":8}}
```

This example works on a fresh empty session: triangle/edge distributions are
null and hotspot lists are empty. After modeling, use the actual current
revision. A stale revision rejects without inspecting or changing the document.
Responses include `document_id`, `revision`, `executor: "cpu_diagnostic"`,
`read_only: true`, `published: false` and the typed `report`.

The Rust API is `mesh_model::quality::inspect(&mesh, reference, &options)`.
Both inputs are immutable `PolyMesh` borrows. No transaction or recipe executes.

## Complete represented shape statistics

The report covers every represented triangle and every logical polygon edge.
It uses the retained polygon triangulation, including explicit quad diagonals;
it does not retriangulate for a more favorable score. Each distribution contains
count, minimum, maximum, mean, root mean square and nearest-rank 5th, 50th and
95th percentiles. Quantiles use the sorted element at `ceil(p * count) - 1`,
with no interpolation. Triangle statistics are per triangle, not area weighted.

- `triangle_shape`: `4 * sqrt(3) * area / sum(edge_length_squared)`. An
  equilateral triangle scores 1; thinner triangles approach 0. Computed values
  are clamped to [0, 1] to handle floating-point roundoff.
- `triangle_minimum_angle_degrees`: the smallest triangle interior angle,
  computed with `atan2` of cross-product magnitude and edge dot product.
- `triangle_edge_ratio`: longest triangle edge divided by shortest triangle edge.
- `polygon_edge_length`: each logical edge once, excluding internal
  triangulation diagonals. Lengths use document model units.

`shape_hotspots` and `angle_hotspots` retain the worst triangles for each metric;
`shortest_edges` and `longest_edges` retain edge extremes. Ties use increasing
represented triangle index or persistent edge ID. Triangle witnesses contain
face ID, represented triangle index and vertex IDs; edge witnesses contain edge
and endpoint IDs. These references are scoped to the reported revision and the
particular input mesh. Preserve u64 IDs losslessly. Reference witnesses belong
to the supplied reference, which can have unrelated IDs.

## Explicit reference and sampled comparison

To compare surfaces, supply a complete immutable ordinary `PolyMesh` in
`reference`. For example, preserve `get_mesh.result.mesh` before editing, or
pass a returned derived LOD's mesh. The current document is the candidate;
the supplied value is the reference. There is no implicit previous mesh,
automatic registration, coordinate rounding or alignment. Keep the caller's
original reference if the comparison must remain reproducible after edits.
Both meshes must have nonempty represented triangulations for a comparison.

The reference report always labels its scope `sampled_not_certified`. Each
direction reports distance and oriented geometric triangle-normal deviation
statistics, samples, covered source triangles, point/triangle tests, and separate
distance and normal hotspots. `candidate_to_reference` samples the current mesh;
`reference_to_candidate` samples the supplied mesh. The overall maximum is the
maximum of both sampled directions. It is not a Hausdorff certificate or an upper
bound on unsampled error. The reverse direction can reveal reference regions
missing from a smaller candidate.

For a direction with `T` source triangles and limit `L`, sampling uses
`N = min(L, 4*T)` interior points. If `N < T`, sample `i` uses represented
triangle `floor(i*T/N)` at its centroid. Otherwise it cycles through triangle
indices in order: the first cycle uses barycentric `(1/3,1/3,1/3)`, followed by
`(0.6,0.2,0.2)`, `(0.2,0.6,0.2)` and `(0.2,0.2,0.6)`. A final cycle can be
partial. Sampling is deterministic by represented triangle order and is not
area weighted; it does not sample every boundary or every thin feature.

Every sample is compared against every target triangle using approximate f64
point/triangle projection. An exactly equal computed distance selects the lower
represented target triangle index and flags the sample as a tie. Ties and nearby
features can make normal correspondence ambiguous. Normal deviation uses the
oriented geometric normals of the source and selected nearest target triangles,
not interpolated shading normals: opposite orientation reports 180 degrees.
It does not compare UV, material, color, skinning, deformation or visual appearance.

Ill-conditioned nearest-triangle queries can use the spatial API's finite
boundary fallback. Each direction counts all fallback tests, nearest-hit fallback
samples and equal-distance tie samples. Hotspots retain fallback and tie flags.
These counts expose numerical limitations; an approximate finite result is not
an exact nearest-point or analytic continuity guarantee. No quality threshold or
pass/fail acceptance is inferred from successful request execution.

## Bounds and rejection

Each input is limited to 8,192 derived triangles, 16,384 vertices and 24,576
logical edges. The derived-triangle estimate includes polygon holes and is
checked before triangulation. Existing polygon, hole, precision, topology and
attribute guards remain in force. Malformed references, missing vertices,
nonfinite coordinates and degenerate represented triangles reject.

`options` supports partial fields; omitted fields use these defaults:

| Field | Default | Accepted range |
| --- | --- | --- |
| `max_samples_per_direction` | 256 | 1–4,096 |
| `max_triangle_tests` | 2,000,000 | 1–2,000,000 |
| `hotspot_limit` | 16 | 1–64 |

Comparison work is `N_candidate * T_reference + N_reference * T_candidate`.
If this exceeds the requested work limit, the whole inspection rejects before
running comparisons. It never silently reduces samples to fit. Explicitly choose
a smaller sampling limit or smaller input meshes and preserve that choice in
the comparison record. Shape and edge statistics still cover the complete input
when no reference is supplied. Empty meshes produce null distributions, not NaNs.

Input validation covers topology, attributes and triangulation. This report does
not perform a separate all-surface intersection audit and does not replace the
ordinary geometry guards used during publication. It does not certify solid
validity, analytic surface fidelity, deformation, appearance or game readiness.
