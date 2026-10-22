# Openings and fitted panels acceptance

The cosmetic sci-fi receiver exercises complete rectangular opening rims, two
curved fitted panels with minimum separation, reprojected fasteners and a rounded
rail with explicit generated UV1 charts. Model units are arbitrary. There are no
working weapon mechanisms.

From the repository root:

```sh
python3 artifacts/openings-fitted-panels/build-fixtures.py
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/openings-fitted-panels/verify.py --out artifacts/openings-fitted-panels/verified/<fresh-attempt>
python3 artifacts/openings-fitted-panels/audit-distance.py artifacts/openings-fitted-panels/verified/<fresh-attempt>
python3 artifacts/openings-fitted-panels/verify-current-build.py artifacts/openings-fitted-panels/verified/<fresh-attempt>
python3 artifacts/openings-fitted-panels/audit-rim.py artifacts/openings-fitted-panels/verified/<fresh-attempt>
python3 artifacts/openings-fitted-panels/audit-export.py artifacts/openings-fitted-panels/verified/<fresh-attempt>
python3 artifacts/articulated-game-assets/view-glb.py artifacts/openings-fitted-panels/verified/<fresh-attempt>/receiver.glb --title 'Sci-fi receiver · exported GLB'
python3 artifacts/articulated-game-assets/verify-godot.py \
  artifacts/openings-fitted-panels/verified/<fresh-attempt>/receiver.glb \
  artifacts/openings-fitted-panels/verified/<fresh-attempt>/receiver-expectations.json \
  --project artifacts/openings-fitted-panels/verified/<fresh-godot>
```

Schema auditing uses Python `jsonschema` and the generated CLI catalogue. Run
`verify-schema.py --out <fresh-schema-directory> --requests <attempt>/requests-gpu.json
--requests <attempt>/requests-reference.json` with an environment containing that
package. Raw geometry and request evidence remain in fresh per-attempt directories.

The workflow checks both backends, resizes through parameter replay, inspects
panel contacts without mutation, compares exact retained channel associations,
and validates native save/reopen/continued edits. Separate audits compute minimum
triangle distances by closest features and read exported GLB buffers. Minimum gap
is checked across all panel skins and walls against the selected closed base.
It does not certify a mathematical smooth surface or an overlap-free UV atlas.

Assembly parts may overlap intentionally; they are not Boolean-unioned.
See [results](verification.md) and the [API overview](../../docs/openings-fitted-panels.md).
