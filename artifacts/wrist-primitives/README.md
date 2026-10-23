# Wrist topology primitives acceptance

An editable forearm-to-socket housing and separate protective rail exercise tapered
bevel tips, unequal all-quad bridges, pinned quad collar resampling and faceted
physical support offsets. Optimization remains paused.

- [Program](program.json), [regenerated values](regenerated-values.json), and
  [workflow guide](../../docs/wrist-housing.md).
- [Verification driver](verify.py), [schema audit driver](verify-schema.py), and
  [verification record](verification.md).
- [CPU/Metal acceptance](verified/report.json), [GPU viewer](verified/gpu/viewer.html),
  [GLB](verified/gpu/wrist.glb), and [editable native checkpoint](verified/gpu/document.json).
- [Quad-cage inspection](verified/gpu/quad-cage/viewer.html): the first seven program
  steps on Metal, compared exactly with the acceptance snapshot before support/shell.
- [Workspace checks](checks-final/summary.json) and [schema audit](schema-audit/report.json).

Run from the workspace root with a fresh ignored output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/wrist-primitives/verify.py --out artifacts/local/wrist-new-run
```

`--reference-only` explicitly selects diagnostic CPU execution. The default requires
an actual GPU, compares full attributed meshes and GLB bytes, and refuses an existing
output directory. `--binary PATH` can use a frozen release executable. Schema auditing
requires `jsonschema`; GLB validation uses the separately installed Khronos validator.
Preserve retained evidence and use fresh ignored directories for future runs.
