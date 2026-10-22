# Robot elbow modeling acceptance

This fixture combines attached multi-section lofts, nonplanar quad fills,
vertex-weighted shells and angled custom-profile bevels in one connected housing.
Optimization is paused. See the [workflow guide](../../docs/elbow-housing.md) for
construction order, editable controls and supported limits.

- [Verification and limits](verification.md), [source/input hashes](source-manifest.json) and [schema audit](schema-audit/report.json).
- [Program](program.json) and [verification driver](verify.py).
- [CPU/Metal report](verified/report.json), [GPU viewer](verified/gpu/viewer.html),
  [GLB](verified/gpu/elbow.glb) and [editable checkpoint](verified/gpu/document.json).
- [Workspace check summary](checks-final/summary.json). The earlier
  [check attempt](checks-first/summary.json) retains the Clippy failures found and fixed.
- [Schema and documentation driver](verify-schema.py).

Run from the repository root with a fresh ignored output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/elbow-primitives/verify.py --out artifacts/local/elbow-new-run
```

Use `--reference-only` for explicit CPU diagnostics. The default requires an actual
GPU and exact CPU/GPU equality. The driver checks its executable and inputs have
not changed; use `--binary PATH` with a frozen copy if another build is running.
It refuses existing output directories. Do not overwrite retained evidence.

Independent checks cover dual-plane profile coordinates, spatial Coons control,
parameter-dependent cubic guide samples, sampled normals/thickness, corner fields,
closed oriented incidence, connectivity and positive volume. Eighteen full mesh
snapshots per backend include every feature's source/result and both parameter
cases. Transactions cover private preview, replay, parameter changes, geometric
failure during replacement, rollback, undo/redo and native continuation.

The final mesh has 304 triangles, including both skins and the wrist rim. It retains
UV0, UV1 and colors. The shell has centered placement and deliberately reinforced
sample thickness at the cover and wrist. Shell skins are triangles; earlier loft
and patch stages retain their quads. These results do not establish general bevel
support, physical thickness between samples, native Blender parity or GPU speedup.
