# Integrated access-hatch acceptance

This fixture models a finished hollow enclosure, a blind status-slot recess, and
an access hatch cut into the enclosure's existing top wall. The hatch includes a
support lip, smaller through aperture, removable cover and optional closed gasket.
The [program](enclosure-program.json) exposes hatch width and clearance as parameters;
[assembly](assembly.json) brings the separately authored parts into contact.
Optimization is paused.

See [verification](verification.md) for final results and bounded claims. Contracts:
[attributed regions](../../docs/attributed-planar-regions.md),
[profile pockets](../../docs/profile-pockets.md), and
[integrated seats](../../docs/integrated-panel-seats.md).

## Reproduce with fresh outputs

Run from the repository root. Existing recorded directories are immutable.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/integrated-pockets-panels/verify.py --out artifacts/local/my-panel-check
python3 artifacts/integrated-pockets-panels/audit-geometry.py artifacts/local/my-panel-check
python3 artifacts/integrated-pockets-panels/audit-export.py artifacts/local/my-panel-check
python3 artifacts/integrated-pockets-panels/export-exploded.py artifacts/local/my-panel-check
```

`verify.py` requires an actual GPU and compares complete meshes against explicit
reference execution. It exercises parameter changes, closed component partitions,
semantic roles, geometric failure atomicity, undo/redo and native continuation.
`audit-geometry.py` independently checks sampled slot geometry, miter fit dimensions,
actual assembly placement, contact planes, analytic volumes and affine attributes.
`audit-export.py` checks actual GLB source-corner association, material, channels,
triangle ownership/winding/area and split normals. Tangents receive frame validity
checks; this is not an independent MikkTSpace conformance test.

`verify-schema.py` requires Python `jsonschema`. It checks full/focused schemas,
contracts, captured requests, fixture syntax, local links and the documented runnable
program. `build-fixtures.py` rewrites only authoring fixtures, never retained evidence.
Godot import uses the shared verifier in `artifacts/articulated-game-assets`; its
fresh project must be under this milestone's `verified` directory. Generated Godot
editor caches are ignored; source GLBs, import settings and verification reports
remain versioned.

The viewer reads actual exported buffers and instance transforms. Its colors identify
material groups; it does not render the exported PBR material appearance.

Recorded large JSON files are losslessly gzip-compressed. Restore an individual
checkpoint with `gzip -dk PATH.json.gz` before loading it. The archive manifest
retains both raw and compressed hashes; local originals are never deleted.
