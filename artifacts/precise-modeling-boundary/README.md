# Precise modeling boundary

This milestone adds the explicit `precise_polygon_mesh_v1` representation,
source-anchored compensated GPU recipes, f64 validation, bounded dimensional
junctions, binary-crease Catmull–Clark, and separate document/API/native recovery.
Optimization remains paused. Legacy `PolyMesh` defaults are unchanged. See the
[verification scope](verification.md) for exact checks and binary distinctions.

Construction, storage and surface quality are separate acceptance criteria. The
original fixture keeps all 242 selected faces, 45 fixed mouth vertices, nine
physical bands per mouth, 208 canonical coarse targets and 2,890 quality samples.
A synthetic pass does not establish original-panel fidelity.

## Original surface quality

The CPU reference and actual Apple M5 Pro/Metal complete both precise subdivision
passes with exact cage, CC1 and CC2 mesh agreement: 1,023 cage faces →
4,092 → 16,368 quads. Both retain all 2,890 frozen samples. The original **one-pass
gate fails**; the extra second pass also fails and is not used as a substitute.

| One-pass junction metric | Baseline | Precise candidate |
| --- | ---: | ---: |
| Normal RMS, legacy target (degrees) | 12.894767 | 12.754741 |
| Normal RMS, independent target (degrees) | 5.221310 | 5.007641 |
| Normal variation RMS (radians/unit) | 1.319549 | 1.337179 |
| Maximum normal variation (radians/unit) | 4.434289 | 4.736218 |
| Maximum height error, legacy target | 0.293650075 | 0.293823185 |
| Maximum height error, independent target | 0.0510761014 | 0.0510761368 |

The original gate requires at least 1% normal-RMS improvement and no regression
in junction height or normal variation. There are six failed bounds across its
two target definitions. Full reports retain every domain and regression; these
rounded display values do not alter the gate. Construction precision is resolved
for this fixture; junction shape fidelity remains unfinished.

## Evidence layout

- `original-paired-3/`: unchanged original construction and native recovery on the
  reviewed compensated snapshot. That binary predates precise subdivision; its
  recorded unavailable-subdivision result is historical, not a current API claim.
- `synthetic-paired-3/`: nominal blend-2 control, full mesh/field comparisons,
  meaningful width regeneration, native recovery and atomic rejection checks.
- `original-quality-2/`: companion gate on a subdivision-capable snapshot. One
  subdivision pass matches the original gate; the second is reported separately.
- `integration-5/` and `checks/`: exact check logs and executor information.
- `drivers/`: driver snapshots for interpreting these runs. Current maintained
  drivers live in `scripts/`.
- `manifest.json`: original file sizes and SHA-256 hashes plus retained transport
  hashes. Large JSON/JSONL/log files are losslessly gzip-compressed.

Canonical topology and target planning occur on the CPU; the GPU performs local
compensated additions. Host f64 decoding and validation precede publication.
Actual GPU evidence uses Apple M5 Pro/Metal. Other adapters are unvalidated. No
resident execution, general performance gain, precise shelling, precise export or
continuous limit-surface guarantee is claimed. Original-panel native recovery
covers the editable cage. The quality driver reopens that cage and derives CC1/CC2;
it does not claim native persistence of the large subdivided histories. Small real
subdivision fixtures separately exercise native replay and allocator recovery.

The implementation retains the original bounds. The core-selection fix keeps the
complete central fan and only wholly interior collar faces, avoiding a frozen
boundary contact without fixture-specific IDs. Compensated residuals preserve
small placement corrections that a single f32 residual loses. Actual decoded
geometry is checked against the same placement and geometric guards.

## Reproduction

Run from the workspace root with the pinned toolchain. Each output directory must
be fresh. The construction driver records whether the binary supports precise
subdivision; the quality driver performs the actual fixed-domain comparison.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_precise_dimensional_panel.py --executor both \
  --out artifacts/local/precise-original-reproduction
python3 scripts/verify_precise_panel_quality.py \
  --candidate artifacts/local/precise-original-reproduction/reference/candidate.native.json \
  --out artifacts/local/precise-quality-reproduction
```

The construction-only report is not surface acceptance. The quality driver exits
nonzero for the recorded failed gate; inspect its report rather than treating the
exit as a crash. Do not run these commands over retained evidence directories.
