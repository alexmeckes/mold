# Rounded equipment housing acceptance

Editable sci-fi equipment housing with an angled upper shoulder, a recessed side
grip, a removable service insert on four reusable standoffs and three differently
finished openings.
The housing includes a recessed cavity beneath the cover, with measured lateral
clearance and .45 units above the cavity floor. It uses a count-checked
27-edge network, sampled circular strips and radial corner transitions. Width is tangent setback, not radius.
Optimization is paused.

`build-fixtures.py` generates `housing-program.json`, `rounded-probe-program.json`,
assembly manifests, material options and literal independent geometry inputs. It writes fixtures only, and does
not execute a geometry planner. All construction dependencies use output roles or
count-checked spatial/material targets. IDs in captured results are evidence only.

Run from the repository root, after building the CLI with the pinned toolchain:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 artifacts/rounded-connected-bevels/verify.py --out artifacts/local/rounded-attempt
python3 artifacts/rounded-connected-bevels/audit-geometry.py artifacts/local/rounded-attempt
python3 artifacts/rounded-connected-bevels/audit-export.py artifacts/local/rounded-attempt
```

`--out` must be fresh. The driver explicitly starts GPU and CPU reference sessions;
GPU initialization or execution failure fails acceptance. It records source hashes,
actual capabilities, meshes, requests, assemblies, checkpoints and a GLB. It checks
dimensional/bevel-width replay, complete UV1/colors, open cover bores, closed parts,
no authoring intersections, width failure atomicity, undo/redo and native reopen
with further replay. The final program rounds, insets the top cap .0625 units,
extrudes it inward .55 units, then authors affine UV1. The separate no-cavity probe authors UV1/colors
and distinct cap palettes before rounding to measure transfer. The existing region
tools require attribute-free input. Rounded strip faces explicitly use smooth shading while retained surfaces and junctions
are flat. The audits separately check source-plane circular stations at both axial ends,
the original supporting-plane envelope, retained affine UV0/UV1 and colors,
generated-channel policies, cavity offset/volume, actual assembled insert/standoff
contact and clearance, exported corner records and triangle winding,
per-face boundary area, PBR options, orthonormal normal/tangent frames and independently
reconstructed split normals from actual exported triangles and source shading.
Tangent checks cover unit length, orthogonality and an allowed handedness value
of ±1; they do not independently reconstruct MikkTSpace tangents.

Khronos validation uses the pinned JavaScript validator. Its wrapper refuses to
overwrite a prior validation report:

```sh
npm install --prefix artifacts/local/rounded-validator --no-save gltf-validator@2.0.0-dev.3.10
NODE_PATH="$PWD/artifacts/local/rounded-validator/node_modules" node \
  artifacts/rounded-connected-bevels/validate-glb.cjs artifacts/local/rounded-attempt/housing.glb
```

The shared Godot verifier supports a fresh child directory of this milestone's
`verified/` directory. Use a fresh name for each retained import attempt:

```sh
python3 artifacts/articulated-game-assets/verify-godot.py \
  artifacts/local/rounded-attempt/housing.glb \
  artifacts/local/rounded-attempt/housing-expectations.json \
  --project artifacts/rounded-connected-bevels/verified/godot-attempt
```

The import verifier checks the actual Godot scene's mesh channels, materials,
triangle counts, instance frames and world bounds against exported source data.
Read [the feature guide](../../docs/rounded-connected-bevels.md) for supported
neighborhoods and [verification.md](verification.md) for recorded results.

Large recorded JSON is stored losslessly as `.json.gz`.
`verified/archive-manifest.json` records raw/archive SHA-256 values and verified
roundtrips; exact `.gitignore` entries retain the original files locally. Run
`gzip -dk PATH.json.gz` to restore a missing native/protocol JSON without
overwriting an existing file. Fresh `verify.py` runs still emit plain JSON.
