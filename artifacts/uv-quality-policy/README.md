# Explicit UV quality policy — 2026-11-27

Rust now assesses named ordinary-document faces against explicit UV limits:
anisotropy, density and density variation, overlap, degenerate/mirrored triangles,
and out-of-tile charts. `assess_uv_quality` is revision-guarded and read-only.
Missing limits are not checked; unavailable metrics fail requested checks.
Python only transports requests and validates evidence structure. Callers must
choose when to require acceptance; this is not an automatic LOD/export gate.

[comparison.json](comparison.json) retains the fixed policy, construction/repair
commands, before/after reports, source and binary hashes, and validation scope.
[before.json](before.json) and [after.json](after.json) retain the small mesh pair.

## Fixed-policy workflow

A named 2-by-2 planar panel starts with a deliberately stretched, equal-area UV
projection. The same caller-authored policy is used before and after reprojection.

| Measurement | Before | After |
| --- | ---: | ---: |
| Raw-UV anisotropy | 4 | 1 |
| Texels per world unit, min/max | 512 / 512 | 512 / 512 |
| Out-of-tile charts | 1 | 0 |
| Represented triangles | 2 | 2 |
| Policy accepted | No | Yes |

The initial failure identifies anisotropy and atlas bounds despite correct density.
Reprojection changes only UV0; positions, topology and all other mesh attributes
remain unchanged. Every assessment preserves mesh, document identity/revision and
history. Native save/reopen is bit-exact for declared f32 fields and exact for
other fields; the reopened assessment equals the accepted report.

## Verification

Sol 6.1 agents implemented the model, CLI and Python/docs layers; parent review
checked policy semantics, bounds, revision ordering and thin transport. Parent
review also fixed malformed witness-metric handling in Python and removed an
unused test import reported by the model build.

**22 focused tests pass:** 14 CPU model tests (six policy and eight existing UV
diagnostic tests), three CPU reference CLI tests and five Python transport tests.
Coverage includes analytic density/stretch, UV1, missing channels, unavailable
metrics, overlap versus boundary contact, bounded witnesses, invalid limits,
source-budget preflight, stale revisions, precise-session rejection, discovery,
immutability and lossless u64 transport. Rust formatting, Python syntax, local
documentation links/JSON examples and diff checks pass.

The workflow executes through `mesh-cli --reference` / `cpu-uv-quality`. Test
commands and hashes are retained in the comparison. Release commands use
`CARGO_PROFILE_RELEASE_LTO=off`; logs are in
`artifacts/local/uv-quality-validation-_ae3s643`, raw workflow outputs in
`artifacts/local/uv-quality-policy-q2mam8f_`. No GPU, visual, full-workspace,
Clippy or performance checks were run. Optimization remains on hold.

This is one analytic fixture, not general UV repair or visual acceptance.
Anisotropy uses raw UV coordinates, not nonsquare texture pixel scaling. Overlap
uses the existing bounded f64 diagnostic and relative area threshold, not exact
contact certification. See the [contract](../../docs/uv-quality.md) for bounds.

With the release CLI built, run from the workspace root:

```sh
PYTHONPATH=sdk/python python3 scripts/review_uv_quality.py
```

The driver always creates a fresh ignored directory under `artifacts/local/`.
