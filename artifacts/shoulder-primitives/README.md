# Robot shoulder modeling acceptance

This editable fixture combines variable-width bevels, a shared three-port branch,
surface-matched bridges and fills, and quad-preserving shells. It produces a hollow
shoulder body and a separate raised access cover. Optimization remains paused.

- [Program](program.json), [regenerated values](regenerated-values.json), and
  [workflow guide](../../docs/shoulder-housing.md).
- [Verification driver](verify.py) and [schema/documentation audit](verify-schema.py).
- [Verification record](verification.md), [CPU/Metal report](verified/report.json),
  [GPU viewer](verified/gpu/viewer.html), [GLB](verified/gpu/shoulder.glb), and
  [editable native checkpoint](verified/gpu/document.json).
- [Workspace checks](checks-final/summary.json) and [schema audit](schema-audit/report.json).

Run from the repository root with a fresh output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/shoulder-primitives/verify.py --out artifacts/local/shoulder-new-run
```

`--reference-only` selects explicit CPU diagnostic execution. The default requires
an actual GPU and compares complete attributed mesh snapshots and GLB bytes with
reference execution. `--binary PATH` can use a frozen executable while other builds
run. The driver refuses an existing output directory and checks input/binary hashes.

Independent workflow checks cover bevel plane offsets, actual boundary join angles,
three-port connectivity, oriented incidence, all-quad construction, paired shell
thickness, positive component volumes, preview isolation, replay, failed regeneration,
undo/redo and native continuation. Focused Rust tests additionally cover source and
generated UV1/colors, normals, stored quad diagonals, and precision rejections.
The fixture itself uses UV0/materials and no optional UV1/color channels.

These are sampled polygon operations with explicit limits. The fixture is not a
performance benchmark or a new Blender parity claim. Preserve retained evidence;
write any rerun under ignored `artifacts/local/`.
