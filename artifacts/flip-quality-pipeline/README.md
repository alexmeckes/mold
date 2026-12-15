# Optional triangle repair in the LOD/export pipeline — 2026-11-17

The existing skewed panel now passes the complete quality LOD/export pipeline
without losing triangles. The only changed input between paths is opt-in
`triangle_repair: {}`; quality limits, source coordinates and target remain fixed.

| Measure | Collapse-first | Flips enabled |
| --- | ---: | ---: |
| Pipeline status | `repair_failed` | `accepted` |
| Triangles | 2 | 2 |
| Minimum triangle shape | 0.143590 | 0.815083 |
| Minimum angle | 7.125016° | 33.690068° |
| Maximum edge ratio | 1.984556 | 1.788854 |
| Accepted flips | Disabled | 1 |
| Collapsed edges | 0 | 0 |

The enabled path retains four vertices at their original positions. Its GLB is
1,928 bytes with exactly two drawn and decoded triangles. Source document
identity, revision and mesh are unchanged. Candidate native roundtrip passes in
the declared representation. Independent Rust quality and protected-attribute
reports exactly match the pipeline; the saved GLB check matches the pre-write
report. Separate derive and export calls produce identical pipeline results.

The frozen policy requires minimum shape 0.3, minimum angle 10°, maximum edge
ratio 4, maximum sampled distance 1e-6 and sampled normal deviation 0°.
`max_error` is zero. Sampling bounds and all exact source/attribute checks remain
unchanged from the [standalone panel repair](../triangle-quality-repair/README.md).

[comparison.json](comparison.json) retains requests, the rejected pipeline,
the full accepted export result, independent checks, hashes and test commands.
The original [source](../triangle-quality-repair/source.json) is reused without
another copy; [accepted.glb](accepted.glb) is the exact checked file. Raw local
outputs are in `artifacts/local/flip-quality-pipeline-k8bvx_mj`.

## Contract and scope

Set `options.triangle_repair` for `derive_quality_lod`, or
`options.pipeline.triangle_repair` for `export_quality_lod`. The optional stage
inherits the exact pipeline limits. Its best-effort mesh feeds collapse repair
even when its bounded search cannot reach quality. Every stage report remains
available; final quality and protected attributes use the original source.
Omission retains the existing pipeline behavior.

This integrates the existing exact planar/affine triangle-flip operation; it
does not expand support to curved or non-affine patches. Each stage has its own
evaluation cap, and there is no composite cluster-displacement guarantee.
Sampled quality is not a certified surface bound or visual acceptance. GLB checks
cover represented geometry/counts, not exact exported UV/normal correspondence.
The existing atomic no-clobber writer is unchanged.

## Verification

Sol 6.1 agents implemented model, API and workflow changes. The parent reviewed
the stage references, policy forwarding and resource boundaries, corrected one
test's stage-reference assumption, and ran:

- **28 CPU model tests:** seven pipeline, seven collapse-repair, eight triangle
  repair, four export, and two final original-source acceptance guards.
- **Three CPU reference CLI tests:** existing pipeline/export guards plus the
  optional stage, schema/discovery, same-count acceptance, bounded failures,
  malformed nested policy, revision/history preservation and file rejection.
- **Seven Python transport tests.** Python forwards options; Rust owns geometry.
- Pinned, locked release CLI build with `CARGO_PROFILE_RELEASE_LTO=off`.
- The representative workflow, scoped Rust formatting, Python syntax, local
  documentation links/JSON examples, and `git diff --check`.

Logs: `artifacts/local/flip-pipeline-validation-1lnucuv1`. GPU, visual,
full-workspace, Clippy and performance checks were not run.

To reproduce with the release CLI and existing `attribute_review_import` built:

```sh
PYTHONPATH=sdk/python python3 scripts/review_flip_quality_pipeline.py
```

The driver writes a fresh local directory and fails if the fixed policy or report
comparisons fail. See the [API guide](../../docs/quality-lod-pipeline.md).
