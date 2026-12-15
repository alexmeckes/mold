# Assembly clearance inspection

`inspect_assembly_clearance` is a read-only CPU diagnostic over a portable
[assembly manifest](game-assets.md). It resolves named document face selections
at the current revision and checks explicit pairs of named instances. It does not
change source coordinates, document history, the manifest or native capabilities.
In an active local-part asset, use `asset_inspect_clearance` with
`expected_revision` and the same `params` instead of supplying a separate manifest.
It includes generated pattern instances and returns asset/part revision scope for
witnesses; see the [local asset interface](asset-patterns.md#selected-clearance-inspection).
It uses the represented polygon triangulation and rigid instance placement;
results are not analytic CAD or swept-motion certification.

Discover the current typed request and report before constructing a request:

```jsonl
{"command":"describe_command","command_name":"inspect_assembly_clearance"}
```

The complete `schema` bundle includes `assembly_clearance_params` and
`assembly_clearance_report`; `capabilities` lists the command. The request contains
`assembly` (the same manifest accepted by `assemble`) and `params`:

```json
{
  "pairs": [
    {"first": "cover", "second": "housing", "minimum_clearance": 0.25}
  ]
}
```

Names identify instances, allowing two placements of one reusable part to be
checked independently. Preserve the authored f64 `minimum_clearance` without
rounding. Resolve all part selections again after edits. The response contains
`document_id`, `revision` and `report`; these observations are scoped to that
revision. Python clients can call
`client.inspect_assembly_clearance(assembly, params)`.

Requests with missing instance names, invalid thresholds or exceeded input,
triangle-pair or preparation budgets reject without publishing geometry. A successful request reports diagnostic
results, including conservative numeric ambiguity; success of the JSONL request
alone is not a clearance pass. Closed-solid containment is separate from surface
distance: a positive surface gap alone cannot establish disjoint interiors.
Only the currently represented placements are inspected. No collision mesh, physics
simulation, union or export is created. Execution remains CPU diagnostic even when
the session uses a GPU recipe executor.

The current limits are 128 requested pairs, 2,048 triangles per participating part,
2,000,000 triangle-pair work units and 2,000,000 containment work units. Total
input assembly entities are bounded at 131,072. Containment uses at most 16
deterministic ray directions. Exhausting the shared containment work budget or
all bounded ray directions leaves unresolved containment indeterminate; it does
not reject the request or report a clearance pass. Reported containment work never
exceeds the cap. Placed triangles
that collapse or acquire illegal self-contact after f64 placement reject rather
than producing an unsupported distance claim. The
report identifies its `cpu_diagnostic` executor and work counts. Pair classifications
are `separated`, `surface_contact`, `containment` or `indeterminate`.
`clearance_pass` is `true`, `false`, or null when ambiguity or unsupported geometry
prevents a decision. `all_clear` requires every pair to pass. Contact and containment
fail even with a zero requested clearance.

Point/triangle projection regions and point/segment and interior edge/edge squared
distances use exact predicates and rational arithmetic on the placed f64 coordinates.
Final scalar conversion and square roots remain approximate. Nonfinite conversion
or underflow makes the distance decision indeterminate. If no feature metric can
be converted, the distance field contains a finite vertex-pair upper estimate
and the witnesses identify that diagnostic candidate, rather than a closest pair.

`minimum_surface_distance` is approximate; `comparison_guard` is a scale-dependent
comparison guard, not a certified distance error bound. Witnesses name instances
and revision-scoped represented face/triangle references. The report distinguishes
surface contact from closed-solid containment, and reports containment diagnostics
and ambiguous cases explicitly. A finite measured surface distance does not
replace the classification or `clearance_pass` decision.

Provide one through 128 distinct unordered pairs. Self-pairs and duplicate pairs
reject. Minimum clearances must be finite and nonnegative. Solid containment
requires supported closed oriented geometry unless disjoint bounds rule out
containment. Open or unsupported solid interpretations with overlapping bounds
can leave containment indeterminate; known surface contact or containment still
fails. Disjoint bounds only rule out containment: surface clearance is measured
from the actual triangles, not from the bounds.
