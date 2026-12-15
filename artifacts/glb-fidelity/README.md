# Exact owned GLB fidelity gate — 2026-11-17

Quality-gated export now checks encoded corner attributes against the accepted
candidate before releasing bytes for publication. The frozen panel passes with
two checked triangles, six corners and zero mismatches for positions, split
normals, UV0, UV1, colors, material assignments and the owned scene layout.

The source, quality limits, two-triangle target and generated geometry are
unchanged. The 1,928-byte GLB is **byte-identical** to the
[previous accepted file](../flip-quality-pipeline/accepted.glb). Independent
Rust quality, protected-attribute and saved-GLB reports also match the previous
reports exactly. Source document identity, revision and mesh remain unchanged;
candidate native roundtrip passes in the declared representation.

[comparison.json](comparison.json) retains the complete fidelity report, request,
export envelope, hashes and validation commands. To avoid duplicating the large
unchanged pipeline and sample reports, it references their exact retained
[prior evidence](../flip-quality-pipeline/comparison.json), records that file's
SHA-256 and the canonical pipeline hash, and records equality checks against this
run. `export_response_without_pipeline` contains all other response fields.
Raw responses remain under `artifacts/local/flip-quality-pipeline-w3jju4c5`.

## What the gate proves

Rust independently reads the actual GLB BIN accessors and compares f32 bits,
including signed zero, with the candidate's represented triangle corners. It
checks optional UV1/color presence and padding, material group assignments and
the exporter's single-mesh scene transform. Normal expectations use the kernel's
corner-normal calculation; this verifies serialization fidelity, not the visual
correctness of that shading algorithm. It does not compare a re-encoded file
with the original encoder output.

The gate retains bounded witnesses with channel, reason and location. A mismatch
sets `export_fidelity.passed: false`, adds `attribute_fidelity` to export failures,
and withholds bytes. Malformed or unsupported layouts return errors. The existing
geometry/count checks and atomic no-clobber writer remain in force.

This is scoped to the owned exporter. Tangents, PBR properties and texture
contents are not checked; generic GLB import and visual quality are not certified.
The guarded route still rejects external texture references. Sampling policies
on the modeling pipeline remain unchanged.

## Verification

Sol 6.1 agents implemented the checker, integration and transport/docs. The parent
reviewed source bounds, pivot overflow, exact bits, witness reasons and publication
gating, then ran **25 focused tests**:

- **13 CPU Rust model tests:** three fidelity tests, four generic GLB parser/scene
  regressions, four quality-export tests and two byte-release gate tests.
- **Three CPU reference CLI tests:** existing pipeline/export behavior plus the
  optional flip-stage workflow with passing/null fidelity reports.
- **Nine Python transport tests:** malformed, missing and failed fidelity reports
  cannot be treated as a successful exported response.

Corruption coverage changes each checked attribute, material assignment, corner
ordering, channel presence and scene translation. UV/normal/color corruption
still passes the generic geometry check but fails fidelity. Signed-zero changes
are counted exactly and witnesses stop at 16. Invalid accessors and truncated
files reject. Mixed shading, material groups and partial optional channels pass
when correctly encoded. A separate gate test proves failed fidelity withholds
otherwise valid bytes.

The pinned, locked release CLI build, frozen-panel workflow, scoped Rust
formatting, Python syntax, documentation links/JSON example and diff checks pass.
Commands use `CARGO_PROFILE_RELEASE_LTO=off`; logs are under
`artifacts/local/glb-fidelity-validation-8nb_fsdb`. GPU, visual, full-workspace,
Clippy and performance checks were not run.

Reproduce with the release CLI and `attribute_review_import` available:

```sh
PYTHONPATH=sdk/python python3 scripts/review_flip_quality_pipeline.py
```

See the [export API guide](../../docs/quality-lod-export.md).
