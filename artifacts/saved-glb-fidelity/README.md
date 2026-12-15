# Saved GLB fidelity verification — 2026-11-27

`verify_quality_lod_export` checks an existing GLB against the accepted LOD derived
from the current ordinary source, explicit quality options and supplied PNGs.
It checks actual bytes read from disk without encoding or rewriting the asset.
Rust owns geometry, attribute, material and image decisions; Python only transports
requests and builds negative fixtures in this workflow.

The API is read-only and revision-guarded before file I/O. It accepts a regular
GLB up to 64 MiB and uses the existing bounded explicit PNG inputs. Valid content
mismatches return `verified: false` and structured failure reports. A rejected
quality pipeline has null export checks. Malformed/unsupported files and invalid
options return errors. Source/history/ledger and input files stay unchanged.

This verifies the provided source, policy and texture inputs now. It does not
prove historical provenance, independently certify MikkTSpace, or establish
visual quality. The generic `verify_export` GLB check remains geometry-focused.

[comparison.json](comparison.json) retains reports and hashes. It references the
[existing textured panel](../embedded-png-export/textured-panel.glb) and unchanged
geometry pipeline evidence rather than duplicating them. Corrupted copies and
full raw responses remain in fresh ignored local output.

## Verification

Sol 6.1 agents implemented the model verifier, CLI and Python/docs layers. Parent
review kept the shared publication guard on the production path, reused authored
material-option validation, and checked read-only I/O and report semantics.
**34 focused tests pass**:

- **14 CPU model tests:** four saved-file tests, existing quality export and PNG
  encoding/fidelity tests, and two shared publication-gate tests.
- **Five CPU reference CLI tests:** saved verification/discovery, textured export,
  and existing pipeline/export regressions. Cases include stale revisions before
  I/O, malformed/missing/directory inputs and the 64 MiB cap using a sparse file.
- **15 Python transport tests:** five verification tests plus existing export/LOD
  transport checks, including envelope consistency and lossless u64 revisions.

The retained 2,120-byte textured panel verifies with two triangles, six corners,
one PNG and zero fidelity mismatches. Its saved-file geometry and fidelity reports
exactly equal the prior pre-write reports. The rederived geometry pipeline equals
the retained pipeline for the valid file and every corrupted copy.

Three deliberately altered copies still pass the generic Rust GLB geometry check:
UV0 bits, material roughness and embedded PNG bytes. The new verifier rejects all
three with `attribute_fidelity` and the relevant channel mismatch. Every checked
file remains unchanged. Source native roundtrip, source mesh/identity/revision,
history and retained input hashes are preserved. No asset is re-encoded by the
verification command.

The initial CLI test used the wrong field for the existing stale-revision
diagnostic. The guard returned the correct diagnostic; the assertion was corrected
and the focused CLI tests passed. That initial log is retained locally. No quality
threshold or engine behavior was changed to resolve the test failure.

The locked release build, scoped Rust formatting, four Python syntax checks,
documentation links/JSON examples and diff checks pass. Commands use
`CARGO_PROFILE_RELEASE_LTO=off`. Logs are under
`artifacts/local/saved-glb-validation-tuw25kid`; raw workflow outputs are under
`artifacts/local/saved-glb-fidelity-iczp7li8`. GPU, visual, full-workspace, Clippy
and performance checks were not run. Optimization remains on hold.

With the release CLI and `attribute_review_import` example built:

```sh
PYTHONPATH=sdk/python python3 scripts/review_saved_quality_export.py
```

See the [read-only API](../../docs/quality-lod-export.md#verify-an-existing-quality-glb).
