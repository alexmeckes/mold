# Organic character tools acceptance

This milestone adds connected projected quad construction, protected triangle
remeshing, explicit detail transport/reprojection, weight brushes and corrective
morph conversion. Optimization is paused. The [implementation scope](../../docs/organic-character-plan.md)
and [API guide](../../docs/character-api.md) describe the supported contracts.

The drivers require a built release CLI and fresh output directories. They import
prior protocol helpers and independent arithmetic oracles read-only; no historical
evidence is overwritten. Routine reruns belong under ignored `artifacts/local/`.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 artifacts/organic-character-tools/verify-topology.py \
  --binary target/release/mesh-cli --out artifacts/local/organic-topology-new \
  --cage artifacts/character-foundations/verified/gpu/bust/regenerated-mesh.json
python3 artifacts/organic-character-tools/verify-remesh.py \
  --binary target/release/mesh-cli --out artifacts/local/organic-remesh-new
python3 artifacts/organic-character-tools/verify-remesh-multipass.py \
  --binary target/release/mesh-cli --out artifacts/local/organic-multipass-new
python3 artifacts/organic-character-tools/verify-deformation.py \
  --binary target/release/mesh-cli --out artifacts/local/organic-deformation-new \
  --checkpoint artifacts/character-foundations/verified/gpu/bust/stylized-bust.native.json \
  --validator /path/to/node_modules/gltf-validator/index.js
python3 scripts/check.py gpu --out artifacts/local/organic-checks-new
```

The topology/remesh drivers execute both explicit reference and actual GPU paths.
The deformation driver explicitly exercises CPU-derived skin/detail APIs and uses
the prior actual-Metal cage checkpoint. These boundaries do not imply GPU skinning
or a performance advantage. The schema audit requires Python `jsonschema`; GLB
validation requires an existing Khronos glTF Validator JavaScript package.

See [verification](verification.md) for final evidence, executor boundaries and
retained earlier attempts. [verify-records.py](verify-records.py) audits the final
recorded outputs without rerunning modeling; pass a fresh `--out` JSON path.
