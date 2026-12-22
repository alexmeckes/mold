# LOD collapse fidelity

Ordinary-session `generate_lods` accepts optional fidelity controls for
`qem` and `quad_aware`. The command runs on the CPU and derives each level
independently from the same source mesh. Discover the request and report types
with `describe_command` and `schema`. Rust callers use
`game::derived::LodOptions` with `simplify_with_options` or
`lod_chain_with_options`.

```jsonl
{"command":"describe_command","command_name":"generate_lods"}
{"command":"schema"}
```

```jsonl
{"command":"generate_lods","targets":[60,40],"max_error":0.5,"options":{"method":"qem","normal_weight":1,"uv_weight":0.1,"max_normal_deviation_degrees":20,"max_uv_stretch":1.5}}
```

| Option | Accepted range | Effect |
| --- | --- | --- |
| `normal_weight` | Finite, 0 to 10¹² | Adds a geometric normal penalty to QEM placement ranking. |
| `uv_weight` | Finite, 0 to 10¹² | Adds a relative UV stretch penalty to QEM placement ranking. |
| `max_normal_deviation_degrees` | Finite, 0 to 180 | Rejects a placement if a checked surviving triangle turns more than this angle from its source normal. |
| `max_uv_stretch` | Finite, 1 to 10¹² | Rejects a placement if a checked chart exceeds this multiplicative stretch, flips or loses rank. |

Weights default to zero and limits default to absent. Omission preserves the
previous ranking, guards and report shape. Midpoint rejects active fidelity
controls. A weight expresses an asset-dependent preference. The normal ranking
term uses the worst value of `(angle_degrees / 180)²`. The UV term uses the worst
squared natural log of the symmetric stretch, capped at a stretch of 10¹² for
ranking. The reported `reduction_cost` still measures the plane and continuous
attribute objective, so it does not include either ranking term. Use the
associated limit to impose a bound.

Each check compares the affected surviving represented triangles to their
immutable source triangles. The comparison measures accumulated change over
multiple collapses. Normals are oriented physical triangle normals. The UV
metric measures the principal stretch of the physical surface at fixed UV
coordinates, independently for UV0 and available UV1. It takes the greater of
the largest principal stretch and the reciprocal of the smallest, so both
stretch and compression can exceed a limit. Source UV triangles with degenerate
charts have no usable metric and are excluded. A degenerate candidate chart or
a UV orientation reversal relative to a usable source chart is rejected when a
UV weight or UV limit is active.

Existing pins, topology, orientation, contact, triangle targets and work bounds
still apply. `max_error` separately bounds displacement of the original
vertices in each collapsed cluster. When present, the `normal_limit` and
`uv_limit` counters record first failures. A `quality_constraints` termination
means an unmet target and an exhausted final pass with observed fidelity
rejections. Other guards may also have rejected candidates in that pass.

Set `report_fidelity: true` to return a `fidelity` report without changing
ranking or guards. A fidelity weight or limit also enables the report. Use
report-only mode to compare policies on the same source, target and displacement
bound.

The report gives the surviving physical triangle count and maximum and RMS
normal deviations in degrees. Each available UV channel contributes a chart per
surviving triangle. The report counts finite charts, rank-deficient source charts
and unbounded candidate charts separately. The unbounded category also includes
candidate stretch calculations that cannot be resolved to a finite value.
`max_uv_stretch` and
`rms_log_uv_stretch` summarize only the finite subset. Read the unbounded and
rank-deficient counts alongside those summaries.

These correspondence controls cover triangles that survive. Deleted triangles
have no corresponding local check. For a whole-surface check during reduction,
opt into `options.quality_limits` as described below. `assessment` remains a
separate measurement after reduction. Read the
[LOD diagnostics guide](lod-diagnostics.md) for sampling scope, preflight and
stopping diagnostics. Read the [LOD method contracts](game-assets.md#export-and-derived-meshes)
for protected attributes and polygon behavior.

## Whole-surface and triangle-shape guards

`quality_limits` is an optional object supported by `qem` and `quad_aware`.
Midpoint rejects it. Its limits are independent of the correspondence controls
above and the cluster-displacement `max_error` bound:

| Field | Accepted range | Checked quantity |
| --- | --- | --- |
| `minimum_triangle_shape` | Finite, 0 to 1 | Minimum `4 sqrt(3) area / sum(edge length squared)` over all represented triangles. |
| `minimum_triangle_angle_degrees` | Finite, 0 to 60 | Minimum physical triangle angle. |
| `maximum_triangle_edge_ratio` | Finite, 1 to 10¹² | Maximum longest/shortest physical triangle edge ratio. |
| `maximum_sampled_distance` | Finite, nonnegative | Maximum sampled distance in either surface comparison direction. |
| `maximum_sampled_normal_deviation_degrees` | Finite, 0 to 180 | Maximum sampled oriented geometric normal deviation in either direction. |

At least one threshold is required. Omitted thresholds are inactive. `quality` holds the same bounded sampling
options as [mesh quality inspection](mesh-quality.md):
`max_samples_per_direction` defaults to 256, `max_triangle_tests` to 2,000,000,
and `hotspot_limit` to 16. Shape statistics cover every represented triangle;
surface comparisons use deterministic finite samples. They include original
triangles removed during reduction, using the complete immutable original mesh
as reference for every candidate and every independent LOD level. These sampled
checks do not certify Hausdorff distance or analytic continuity.

```jsonl
{"command":"generate_lods","targets":[76],"max_error":0.5,"options":{"method":"qem","quality_limits":{"minimum_triangle_shape":0.2,"maximum_sampled_distance":0.1,"max_evaluations":128}}}
```

The source and prepared baseline must pass the requested limits before reduction;
a failure returns an error even when no collapse is needed. A candidate is
inspected after the existing topology, contact, displacement and correspondence
guards. An explicit limit failure rejects that candidate. Invalid sampling
options or an inspection work-budget failure return an error; they never turn
into a quality pass or trigger reduced sampling.

`max_evaluations` defaults to 128 and accepts 1 through 4096. It bounds candidate
quality inspections separately from the existing reducer work limit; preflight
is excluded. A chain shares source preflight; its per-level reports repeat that
preflight count rather than indicating repeated preflight work. Exhaustion
returns the last passing mesh with termination
`quality_work_budget`. Diagnostics expose `quality_evaluations` and
`quality_budget_exhausted`. Limit rejections use the first-failure counters
`triangle_shape_limit`, `triangle_angle_limit`, `triangle_edge_ratio_limit`,
`sampled_distance_limit` and `sampled_normal_limit`. A final pass stalled by
these limits reports `quality_constraints`.

The optional `quality_guard` result contains `limits`, `passed` and the final
whole-mesh quality `report`, plus `preflight_evaluations` (one when the original
and prepared meshes are equal, two otherwise). Shape-only policies omit the
reference comparison (`report.reference` is null). A passing result may miss the triangle target;
inspect `target_reached` separately. The report can be reproduced with
`quality::inspect(result_mesh, Some(original_source), &limits.quality)` when
a sampled threshold is active; use `None` as the reference for shape-only policies.
Omitting `quality_limits` preserves the previous trajectory and serialized
options and results.

## Reproduce the bounded comparison

Build the release CLI and `mesh-document` example `attribute_review_import`,
then run `python3 scripts/review_lod_fidelity.py`. The driver uses frozen archived
sources at 180 pod and 324 housing triangles, the existing quality screen, exact
protected-field checks and native roundtrips. It writes to a fresh ignored
`artifacts/local/` directory. Its default 1/1 scoring weights are an experimental
recipe, not a recommended production preset. `--uv-weight 0.01` reproduces the
second recorded attempt; all limits remain unchanged. Add `--guard-surface`
to compare the guarded policy alongside those two candidates, or `--guard-only`
to exercise just the guarded policy. Guarded requests that reject the original
source are retained as rejections, without manufacturing a candidate mesh.

This is a measurement driver: a successful process exit means the reports were
produced, not that quality passed. Read `candidate_quality_screen` and each
asset's full quality report. See the recorded comparison (`artifacts/lod-fidelity/README.md`, archived)
for improvements, regressions and unexecuted visual review.

The whole-surface guard comparison (`artifacts/lod-surface-guards/README.md`, archived)
records the guarded pod result and the housing source-preflight rejection under
the same thresholds.
