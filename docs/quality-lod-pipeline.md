# Repair and derive a quality-gated LOD

`derive_quality_lod` composes bounded [quality repair](quality-repair.md) and
[LOD reduction](lod-fidelity.md), then checks the final candidate against the
original ordinary-document mesh. It is a read-only CPU asset derivation: no mesh,
history, revision or request-ledger entry is published. Precise sessions reject it.

Discover the current typed request and result before use:

```jsonl
{"command":"describe_command","command_name":"derive_quality_lod"}
{"command":"schema"}
```

For an ordinary revision containing a mesh, provide all pipeline controls:

```json
{"command":"derive_quality_lod","expected_revision":1,"options":{"target_triangles":12,"max_error":1.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}}}
```

Only `qem` and `quad_aware` methods are supported. Supply quality policy in the
top-level `limits`; nested `lod.quality_limits` rejects.

Opt in to count-preserving flips before collapse repair with
`"triangle_repair": {}` in pipeline options. Its `max_flips` defaults to 32
(range 0..=256), and `max_attempts` defaults to 256 (range 0..=4096).
This stage inherits the exact top-level `limits`, including its independent
quality-evaluation budget; it accepts no separate quality policy. Its best-effort
output feeds collapse repair even when flips alone do not attain quality.
Omitting the option preserves the existing collapse-first behavior. The optional
result `triangle_repair` is null when disabled and otherwise retains the complete
triangle repair result, including unsuccessful bounded passes. Final
quality and protected attributes still compare against the original source.

```json
{"command":"derive_quality_lod","expected_revision":1,"options":{"target_triangles":2,"max_error":0,"lod":{"method":"qem"},"triangle_repair":{},"limits":{"minimum_triangle_shape":0.3}}}
```

The triangle target is also the repair floor. Repair stops at its first quality
pass; reduction then seeks the target under the same explicit quality limits.
Stage-local immutable references and collapse clusters reset at the boundary.
Consequently, local error bounds do not establish a composite displacement bound
against the original. The final quality check freezes the original source as its
reference, and the protected-attribute check also compares against that source.
`limits.max_evaluations` supplies an independent quality-evaluation budget to
each stage (default 128, range 1..4096). Preflights and the independent final
original-source inspection do not consume those budgets. Original-reference
measurements are computed even for shape-only limits, so their sampling resource
bounds still apply. These are finite sampled checks, not certified whole-surface
bounds or guarantees of visual acceptance.

The response contains `backend: "cpu-asset-derivation"`, `document_id`, `revision`,
`read_only: true`, `published: false`, and a typed `result`. That result retains
`repair`, optional `reduction`, `original_quality`, `protected_attributes`,
`accepted`, `status`, the original `options`, and optional `target_reached`,
`quality_passed`, and `attributes_passed` gate outcomes (null when repair fails).
Each stage retains its own candidate mesh once; there is no extra top-level
candidate mesh. Read the typed schema for nested fields.

Acceptance requires repair success, exact equality with the requested triangle
count (not merely a count below it), original-source quality,
and protected-attribute preservation. Status is `accepted`, `repair_failed`,
`target_not_reached`, `original_quality_failed`, or `protected_attributes_failed`.
A valid derivation that misses one of these gates returns `ok: true` with
`accepted: false`; malformed options, invalid input, resource failures, and
unsupported reduction preflight failures remain command errors.
Inspect stage termination and reports separately from pipeline acceptance.

`expected_revision` is required and must exactly match the ordinary revision.
Preserve u64 values losslessly; floating-point revision syntax rejects even when
its represented value is integral. Copy or export an accepted candidate through
an explicitly chosen downstream workflow; this command does not commit it.

## Reproduce the frozen-source workflow

With the release CLI and `attribute_review_import` example built, run
`python3 scripts/review_quality_lod_pipeline.py` from the workspace root. It writes
fresh ignored local output and calls the pipeline once per archived asset.
Python retains Rust acceptance and compares the returned reports with separate
Rust inspections after native save/load. A successful script exit means reports
were produced; read `accepted` for the acceptance outcome.

The recorded workflow (`artifacts/quality-lod-pipeline/README.md`, archived) includes
exact policies, source and binary hashes, results, and verification scope.

For the focused flip-first comparison, run
`PYTHONPATH=sdk/python python3 scripts/review_flip_quality_pipeline.py` after
building the release CLI and `attribute_review_import`. The frozen skewed panel
uses the existing triangle repair policy unchanged: the disabled pipeline fails
at its two-triangle floor, while opt-in flips permit acceptance and GLB export.
The driver requires exact independent Rust quality/attribute reports, native
candidate roundtrip, unchanged source identity/revision/mesh, and an independent
saved-GLB check. It writes only to a fresh `artifacts/local/` directory.
See the recorded comparison (`artifacts/flip-quality-pipeline/README.md`, archived) for
the unchanged policy, exact reports and validation scope.
