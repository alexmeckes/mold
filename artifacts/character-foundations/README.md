# Character foundations acceptance

The [workflow](../../docs/character-workflow.md) exercises a coarse stylized bust,
explicit eye/mouth retopology sheets, a projected forehead strip and a separate
curved quad-flow patch. These are modeling fixtures, not a finished character.
The [API guide](../../docs/character-api.md) explains editable cage state and
separate, versioned skin and multiresolution definitions. Optimization is paused.

See [verification](verification.md) and the [combined workflow audit](workflow-report.json)
for retained results. The original `verified/` run retains its retopology rounding
comparison failure; `retopo-revised/` contains the corrected exact comparison.
The combined audit checks the successful scenarios explicitly and does not relabel
the initial failed report. The current driver includes the corrected placement.

Run from the workspace root with the pinned toolchain and lockfile. Use fresh
ignored directories; drivers refuse to overwrite evidence:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 artifacts/character-foundations/driver.py \
  --binary target/release/mesh-cli --out artifacts/local/character-new
python3 artifacts/character-foundations/verify-skin.py \
  --binary target/release/mesh-cli \
  --checkpoint artifacts/local/character-new/gpu/bust/stylized-bust.native.json \
  --out artifacts/local/character-skin-new \
  --validator /path/to/node_modules/gltf-validator/index.js
python3 artifacts/character-foundations/verify-schema.py \
  --binary target/release/mesh-cli --out artifacts/local/character-schema-new
python3 scripts/check.py gpu --out artifacts/local/character-checks-new
```

The main driver defaults to explicit reference and actual GPU construction;
`--reference-only` deliberately omits GPU coverage. Derived surface evaluation and
skin deformation/export run on the CPU. The schema driver requires `jsonschema`;
the skin driver requires an explicitly installed Khronos glTF Validator package.
All drivers record hashes of their inputs and executables. The source program and
JSONL examples use semantic, count-checked targets; captured derived-level vertex
IDs and exported binding indices belong only to their matching source state.

`driver-initial.py` preserves the exact driver used by the original
`verified/report.json`; that report records the initial one-ULP retopology
comparison failure. `verify-retopo.py` runs the revised recipe with the same frozen
CLI and the saved GPU bust mesh. `retopo-revised-gpu-source/report.json` records the
focused successful CPU/Metal comparison. Other successful original stage evidence
is preserved; the failed original report is not rewritten.
