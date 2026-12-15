# Tangent and PBR export fidelity — 2026-11-17

The Rust owned-GLB gate now compares exact per-material tangent vec4 bits and
compatibility markers, authored PBR factors, double-sidedness, alpha mode/cutoff,
and texture URI bindings/UV sets. This extends the
[previous attribute fidelity gate](../glb-fidelity/README.md); publication still
requires `export_fidelity.passed`. Geometry policies and thresholds are unchanged.

Tangent expectations share the encoder's per-material MikkTSpace/fallback
calculation. Actual BIN values are independently decoded. This establishes
serialization fidelity, not independent certification of MikkTSpace or visual
appearance. Degenerate UVs may use the existing explicit orthogonal fallback;
normal-mapped materials still require valid MikkTSpace frames.

Material JSON values compare exactly without rounding incoming numbers to f32.
Texture references resolve descriptor index → texture source → authored image URI;
added samplers, transforms and unsupported render properties reject. No pixels
are read. The guarded export route still rejects external images and does not
package textures. This is an owned-export contract, not a generic GLB importer.

[comparison.json](comparison.json) retains the full fidelity report, export
request/envelope, source/binary hashes and verification commands. Unchanged large
pipeline and independent inspection reports are referenced by hash and checked
for exact equality, instead of duplicated. Retained historical evidence is intact.

## Verification

Sol 6.1 agents implemented the checks, tests and API/docs updates. The parent
reviewed and integrated them, including texture-reference resolution and parser
error expectations, then ran **27 focused tests**:

- **15 CPU model tests:** five new tangent/material fidelity tests, three existing
  tangent-export regressions, three attribute-fidelity tests and four quality-export tests.
- **Three CPU reference CLI tests:** discovery/revision/read-only behavior,
  no-clobber publication, and the optional triangle-stage export workflow.
- **Nine Python transport tests:** export response validation and LOD transport.

Corruption cases cover tangent direction/handedness, missing channels, wrong
compatibility markers, PBR values (including a change lost by f32 rounding), alpha
mode/cutoff presence, texture URI/index/UV set and sampler/transform injection.
Valid material groups, mirrored UVs, degenerate-UV fallback and explicit/inferred
alpha modes pass. Normal-mapped degenerate UVs remain rejected.

The frozen panel passes with **two triangles, six checked corners and zero
mismatches**. Its 1,928-byte GLB is byte-identical to the
[previous accepted file](../flip-quality-pipeline/accepted.glb). Original-reference
quality, protected attributes and saved-GLB reports match the retained reports
exactly. Source and candidate native roundtrips pass; source identity, revision and
mesh remain unchanged. The panel exercises default material settings; richer
material and mirrored/fallback cases are covered by the focused Rust tests.

The pinned, locked release CLI build, scoped Rust formatting, Python syntax,
local documentation links/JSON examples and diff checks pass. Rust commands use
`CARGO_PROFILE_RELEASE_LTO=off`. Logs are under
`artifacts/local/tangent-pbr-validation-quq1s2ic`; raw workflow output is under
`artifacts/local/flip-quality-pipeline-44gmxufu`. GPU, visual, full-workspace,
Clippy and performance checks were not run.

Reproduce the workflow with the release CLI and `attribute_review_import` built:

```sh
PYTHONPATH=sdk/python python3 scripts/review_flip_quality_pipeline.py
```

See the [export API guide](../../docs/quality-lod-export.md).
