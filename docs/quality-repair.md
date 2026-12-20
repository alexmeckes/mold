# Bounded source mesh quality repair

`repair_mesh_quality` explicitly derives a candidate from the current ordinary
mesh on the CPU. It leaves the document, revision, history, request ledger and
prepared candidates unchanged. The result is not published. Precise and asset
sessions reject this ordinary command; repair is not a Scalar program action.

Discover the exact request and result types with
`{"command":"describe_command","command_name":"repair_mesh_quality"}`.
`schema` includes `quality_repair_options`, `quality_repair_result` and the typed
request variant; `capabilities` lists the command under game asset read commands.

For a current ordinary document at revision 1, an example request is:

```json
{"command":"repair_mesh_quality","expected_revision":1,"options":{"minimum_triangles":4,"max_error":0.1,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.01,"maximum_sampled_distance":0.05,"max_evaluations":128}}}
```

Use the actual current revision with lossless u64 handling. The required revision
must match before derivation. `minimum_triangles` is a positive hard floor bounded
by the source triangle count. `max_error` is the finite nonnegative maximum
original cluster vertex displacement for this repair stage, in source units.
`lod.method` must be `qem` or `quad_aware`; midpoint and nested
`lod.quality_limits` are rejected. `limits` uses the existing
[LOD quality limits](lod-fidelity.md), including bounded measurement options and
an evaluation budget of 1 through 4096 (default 128). The reducer bounds of
2,048 vertices and 4,096 polygon faces still apply. Repair always reports
original-reference measurements, so the sampling budget applies even when only
shape thresholds are supplied.

Unlike guarded LOD preservation, repair permits the source to fail explicit
triangle shape, minimum angle or edge ratio thresholds. Accepted repair steps cannot
increase any normalized worst deficit in these three measures. Neutral collapses
are allowed; this does not guarantee that every individual triangle improves.
The shape rejection counters identify worsening deficits during repair, rather
than rejecting every candidate that has not yet reached the final thresholds. Their reference
domain and source geometry remain frozen. Sampled distance and normal limits,
when supplied, remain hard guards against the immutable original mesh, including
removed triangles. Topology, attribute and reduction guards still apply.
Repair ranks edges touching two currently violating hotspot vertices before
edges touching one, then other edges; existing QEM ordering applies within each
tier. Hotspots refresh after accepted edits. This bounded heuristic depends on
`quality.hotspot_limit` and is not an exhaustive repair or impossibility proof.
In quad-aware mode, a shape-rejected collapse may be completed privately with
opposite edges across connected logical quads, up to four disjoint edges in one
atomic repair step. Every intermediate must pass topology, contact, displacement,
local normal/UV and hard sampled surface checks; only the combined shape result
may be accepted. Failed groups are discarded. Candidate attempts and quality
evaluations include this bounded search. QEM preparation triangulates the mesh,
so it does not have logical-quad groups.
Repair stops at its first full quality pass; the floor is not a requested final
triangle count. A source already passing returns an exact no-op, including authored polygons and
diagonals: `changed: false`, `quality_reached`, zero work, and no reduction cost.

The response carries `backend: "cpu-asset-derivation"`, `document_id`, unchanged
`revision`, `read_only: true`, `published: false`, a separate `mesh`, and `report`.
Inspect these independent outcomes:

- `report.success`: all supplied limits pass on the returned candidate.
- `report.reduction.floor_reached`: the minimum triangle count was reached.
- `report.reduction.termination`: why the bounded search stopped, such as
  `quality_reached`, `quality_repaired`, `minimum_triangles`, `quality_work_budget`, `work_budget`,
  `quality_constraints`, or an existing reducer stall.

`initial_quality` and `final_quality` contain measured reports;
`initial_violation` and `final_violation` name normalized worst deficits for
`triangle_shape`, `triangle_angle` and `triangle_edge_ratio`.
`report.reduction` retains candidate attempts, rejection diagnostics, collapse
count and cluster error. `diagnostics.repair_batches` and
`largest_repair_batch` identify committed multi-edge steps; zero values are
omitted. Failed private work remains in attempt and rejection counts. An unsuccessful result is a retained bounded candidate,
not an instruction to relax thresholds or round targets.

Measurements are **sampled_not_certified**. They do not certify Hausdorff distance,
self-intersection freedom, analytic continuity or visual acceptance. Preserve
original source coordinates, authored arithmetic, quality options and target
domains when comparing candidates.

A later LOD stage starts from its supplied repaired source with fresh clusters and
uses that source as its preservation reference. This creates a stage boundary:
repair and later LOD displacement bounds do not establish a composite original
vertex displacement guarantee. Independently assess the final derived geometry
against the archived **original** source with the original quality policy before
claiming end-to-end fidelity. Keep repair success, later target attainment and
that original-reference assessment separate. The ordinary document remains the
original source until a caller explicitly performs an authorized publication.

## Reproduce the source workflow

With the release CLI and `attribute_review_import` example built, run
`python3 scripts/review_quality_repair.py` from the workspace root. This uses
frozen archived sources and the existing five-part screen, a 128-evaluation
budget, and fresh ignored local output. The pod exercises an exact repair no-op;
the housing exercises source repair. A subsequent guarded LOD is assessed against
the original archived source. Read `accepted` and the individual repair/LOD
outcomes; a successful script exit only means reports were produced.

See the recorded workflow (`artifacts/quality-repair/README.md`, archived) for the exact
results, source identities, policies and verification scope.
