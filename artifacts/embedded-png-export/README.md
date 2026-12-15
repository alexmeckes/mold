# Self-contained PNG quality export — 2026-11-17

`export_quality_lod` accepts an explicit `texture_files` map from authored texture
URI identifiers to local PNG files. Rust reads bounded inputs, validates static
PNG content, embeds the original bytes in the GLB, and verifies exact image bytes
and material bindings before atomic no-clobber publication. Python remains thin
transport. No URI is automatically fetched.

The existing geometry pipeline, thresholds, tangent rules and publication gates
remain in force. Nonempty inputs must exactly match the texture URI set used by
the accepted candidate. Base color, metallic/roughness and normal texture roles
are supported; normal maps retain the UV0/MikkTSpace guards. Identical payloads
share embedded image storage. There are no texture sidecars.

Inputs are limited to 16 URI entries, 8 MiB per entry, 32 MiB total, 4096 pixels
per side and 33,554,432 pixels total. Byte/pixel budgets count every URI entry,
even duplicate content. PNG decoding and CRC/trailer checks reject invalid input.
The fidelity report counts exact compressed PNG comparisons, not visual quality.
The generic saved-file geometry checker does not independently certify PNG pixels.

[comparison.json](comparison.json) retains the request, export envelope, full
fidelity report, source/image/binary hashes, commands and equality checks. Large
unchanged geometry reports reference their earlier retained evidence by hash.
The retained [textured-panel.glb](textured-panel.glb) is self-contained. The
[previous untextured GLB](../flip-quality-pipeline/accepted.glb) stays intact.

## Verification

Sol 6.1 agents implemented the encoder/validation, fidelity checks, and CLI/SDK
integration. Parent review checked bounds before expensive validation, image-view
alignment, exact byte comparisons and publication ordering. **28 focused tests pass**:

- **14 CPU model tests:** PNG encoding/deduplication/invalid inputs, image fidelity,
  dimensional/pixel limits, and existing material/tangent/quality-export regressions.
- **Four CPU reference CLI tests:** textured export plus existing pipeline/export
  guards, no-clobber behavior, unchanged source/history, and invalid file rejection.
- **Ten Python transport tests:** explicit mapping transport and response validation.

The frozen skewed panel exports as a **2,120-byte self-contained GLB** with two
triangles, six checked corners, one checked PNG and zero fidelity mismatches.
The 79-byte retained texture is embedded unchanged. Original-reference quality,
protected attributes and the complete geometry pipeline match the earlier
untextured run exactly. Source and candidate native roundtrips pass, the source
stays unchanged, and the saved-file Rust geometry report matches the pre-write
report. A separate default export is byte-identical to the previous 1,928-byte GLB.

Corruption coverage includes PNG CRC/trailers, missing/unused keys, input limits,
wrong MIME/URI, modified image bytes, a different valid image, misaligned/out-of-range
views, and unchanged external-URI behavior. Image roles share storage correctly.
Visual rendering and texture appearance were not assessed.

The first workflow attempt exported successfully but its driver then accessed the
flattened candidate mesh through an incorrect `lod` key. The driver access was
corrected; the final workflow passed in a fresh directory. No engine guards,
geometry inputs or limits changed. The failed run/log remain local.

The locked release CLI build, scoped formatting, Python syntax, documentation
links/JSON syntax and diff checks pass. Commands use `CARGO_PROFILE_RELEASE_LTO=off`.
Logs: `artifacts/local/embedded-png-validation-pgh90eua`; final raw workflow:
`artifacts/local/textured-quality-export-wg90fo0z`. GPU, visual, full-workspace,
Clippy and performance checks were not run. Optimization remains on hold.

Reproduce with the release CLI and `attribute_review_import` example available:

```sh
PYTHONPATH=sdk/python python3 scripts/review_textured_quality_export.py
```

See the [API and input contract](../../docs/quality-lod-export.md#explicit-embedded-png-textures).
