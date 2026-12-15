# Quality-gated GLB export — 2026-11-13

`export_quality_lod` now derives and assesses a candidate, checks its encoded
GLB, and writes the accepted file directly from the unchanged source document.
No candidate import or document replacement is needed.

| Asset | Original → repaired → exported triangles | GLB bytes | Result |
| --- | --- | ---: | --- |
| Curved pod | 240 → 240 → 180 | 40,500 | Exported |
| Hard-surface housing | 432 → 376 → 324 | 74,148 | Exported |

Both assets pass the unchanged five-part original-reference quality screen and
protected-attribute checks. The encoded GLBs pass the existing Rust represented
geometry validator, with exact drawn and decoded triangle counts. Each saved
file's independent `verify_export` report equals the pre-write in-memory report.
The source meshes and revisions remain unchanged.

[comparison.json](comparison.json) retains requests, policies, original quality
and protected-attribute reports, encoded geometry checks, source/archive/binary
hashes, output hashes, and validation commands. Complete responses, native source
checkpoints and the two GLBs remain in ignored
`artifacts/local/quality-lod-export-sbgkbkgb`.

## Publication contract

Rust releases export bytes only after pipeline acceptance and the GLB gate pass.
The CLI writes a fresh temporary file, synchronizes it, and creates the requested
destination with an atomic hard link that refuses existing files or symlinks.
Cleanup is attempted for owned temporary files on failure and success. Temporary
name collisions are bounded to 128 attempts. Directory crash durability is not
promised; filesystems without hard-link support reject.

A rejected quality result reports `exported: false` and writes nothing. Invalid
input, stale revision or file errors produce command errors. There is no retry
ledger, and the Python helper does not retry or perform file publication.

Only zero export pivot is supported. External texture URIs are references; this
command does not package textures. Original-reference quality and protected
attributes are checked on the derived mesh. The encoded GLB check covers
represented geometry and counts, not exact UV/normal correspondence or appearance.
Surface fidelity remains sampled, not certified. Stage-local displacement
bounds still do not establish a combined original-cluster displacement bound.

## Verification

Sol 6.1 agents implemented the core, API and Python workflow; the parent reviewed
the changes and tightened writer cleanup and response consistency checks.

- **Nine model tests passed:** one export-gate unit test, four export tests, and
  four existing pipeline integration tests.
- **One CLI integration test passed:** accepted export, discovery/schema,
  revision syntax/staleness, rejected quality, existing file/symlink protection,
  missing parent, temporary cleanup, precise-session rejection, and unchanged
  source mesh/history/revision.
- **Seven Python transport tests passed:** four export tests and three existing
  derivation tests. They cover lossless revisions, untouched caller options,
  rejected publication envelopes, no Python file IO, and contradictory responses.
- Pinned, locked release CLI build passed with `CARGO_PROFILE_RELEASE_LTO=off`.
- Scoped Rust formatting, Python syntax, documentation links/JSON examples and
  `git diff --check` passed.

Raw build/test logs are in `artifacts/local/quality-export-validation-04f6v13v`.
GPU, visual, full-workspace and Clippy checks were not run. No performance claim
is made. The workflow retains the previous sources, targets, five limits,
4096-sample cap, 2,000,000 triangle-test bound, and 128 evaluations per stage.

## Reproduce

With the release CLI and `attribute_review_import` example available:

```sh
python3 scripts/review_quality_lod_export.py
```

Read the resulting `accepted` and `exported` values; process success only means
reports were produced. See the [API guide](../../docs/quality-lod-export.md).
