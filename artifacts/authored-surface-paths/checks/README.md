# Authored surface-path verification checks

- [Final workspace gate](final-gate/README.md): Rust, strict Clippy, formatting,
  release build and actual reference/Metal smoke; reports its own raw counts.
- [Final Python run](final-python/README.md): 67 CPU unittest tests after workflow
  inputs froze, including the independent geometry oracles.
- [API discovery review](discovery-review/README.md): focused schemas/examples,
  unchanged legacy descriptions and the three final contract prose clarifications.
- [Complete command schema](command-schema/README.md): direct numeric versus Scalar
  program controls remain distinct inside the complete `apply` request schema.
- [Workflow retention review](workflow-retention-review.json): root independently
  verified all 108 retained files, lossless original hashes, frozen inputs,
  eight complete mesh pairs and eight GLB byte pairs.
- [GLB validation](workflow-gltf-validation.json): root ran Khronos glTF Validator
  2.0.0-dev.3.10 against all 16 workflow GLBs; zero errors and zero warnings.

The GLB check used the retained [validator driver](validate-glbs.cjs):

```sh
NODE_PATH=/tmp/geometry-gltf-check/node_modules node \
  artifacts/authored-surface-paths/checks/validate-glbs.cjs \
  artifacts/authored-surface-paths/workflow \
  artifacts/authored-surface-paths/checks/workflow-gltf-validation.json
```

The `/tmp` path records the original installed package location. For a rerun,
install `gltf-validator@2.0.0-dev.3.10` in a disposable tools directory, set
`NODE_PATH` to its `node_modules`, and choose a new report path under ignored
`artifacts/local/`. The driver refuses to overwrite a report. No validator
package or executable binary is retained in this milestone.
