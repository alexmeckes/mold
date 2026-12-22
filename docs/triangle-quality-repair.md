# Count-preserving triangle quality repair

`repair_triangle_quality` derives a candidate from the current ordinary document
on the CPU. It does not publish geometry, edit the document, advance its revision,
or change its request ledger. Precise sessions reject this command.
Use `describe_command` for the request/response envelope and `schema` for the typed
options and result. See [interface selection](agent-guide.md#choose-an-interface).

```json
{"command":"repair_triangle_quality","expected_revision":1,"options":{"limits":{"minimum_triangle_shape":0.3},"max_flips":32,"max_attempts":256}}
```

Replace revision 1 with the current ordinary revision. The response contains
`backend`, `document_id`, `revision`, `read_only: true`, `published: false`, and a
`result` with the candidate `mesh`, `success`, `changed`, initial and final quality
reports, protected-attribute report, work counters, termination and rejection
counters. A successful command response can contain `result.success: false`:
completion within the work bounds does not promise improvement or threshold success.
An initially passing source returns unchanged without attempting flips. Stops
are `quality_reached`, `flip_budget`, `attempt_budget`,
`quality_evaluation_budget`, or `stalled`. Supplied distance and normal limits
remain hard checks against the frozen original; shape thresholds may initially
fail. Invalid inputs and insufficient measurement resources are command errors.

The supported edit is an interior edge rotation within an exact planar pair of
triangles. Positions and triangle count stay fixed. Curved charts and quad faces
are not altered. The exact rational planarity and affine UV/color gates are
conservative: rounded authored charts can reject even when they look planar or
affine. Normal, seam, material, hard-surface and protected-attribute guards still
apply. Each accepted flip strictly improves its two-triangle minimum angle.
Across the whole mesh, minimum shape and minimum angle cannot decrease, and
maximum edge ratio cannot increase; equal global scores are allowed while other
patches remain poor. This does not promise every triangle metric improves.
This pass is disabled by default in the LOD pipeline; enable it with the option
described below. It does not perform general remeshing.

`max_flips` allows 0..=256 (default 32), and `max_attempts` allows 0..=4096
(default 256). Zero is an explicit no-work budget. Attempts count every examined
edge, including unsupported topology. Scanning restarts in deterministic edge-ID
order after each accepted flip. `limits.max_evaluations` independently bounds
candidate quality reports (default 128, range 1..=4096); initial and final
reports are outside that cap. The source is limited to 2,048 vertices and 4,096
faces. Original-reference measurements are computed even for shape-only limits,
so sampling resource limits still apply.
Retain the complete result to distinguish quality attainment, stalled search and
budget exhaustion. The quality reports use sampled measurements, not certified
surface-distance bounds. See [mesh quality](mesh-quality.md) and
[attribute preservation](attribute-preservation.md) for report semantics.

## Reproduce the panel workflow

With the release CLI and `attribute_review_import` example available, run
`python3 scripts/review_triangle_quality_repair.py` from the workspace root. It
authors the fixed two-triangle panel, runs repair once, checks native roundtrips
and compares all returned quality/attribute reports to separate Rust inspections.
Output goes to a fresh ignored directory. The driver fails if the fixed acceptance
policy is not met; no limits or coordinates are adjusted from observations.

See the recorded result (`artifacts/triangle-quality-repair/README.md`, archived) for
exact source/candidate meshes, reports, policy and verification scope.

## Use before quality LOD derivation or export

[Quality LOD pipelines](quality-lod-pipeline.md) support opt-in
`"triangle_repair": {"max_flips": 32, "max_attempts": 256}`.
The caps are 256 flips and 4,096 attempts. The stage inherits the exact pipeline
quality limits and forwards its best-effort mesh into collapse repair, then
reduction. Its full report is retained in the pipeline result. Final gates use
the original source. The same option is available under `pipeline` for
[quality LOD GLB export](quality-lod-export.md); omission preserves prior behavior.
