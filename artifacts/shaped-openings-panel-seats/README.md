# Shaped openings and panel-seat acceptance

The equipment enclosure exercises three polygonal slot rims on a cap with another
concave opening, a shared-outline seat/cover/gasket, and a concave offset profile
with a named hole. Four reusable fasteners complete the assembled game prop.

Run from the repository root, using fresh evidence directories:

```sh
python3 artifacts/shaped-openings-panel-seats/build-fixtures.py
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/shaped-openings-panel-seats/verify.py --out artifacts/shaped-openings-panel-seats/verified/<attempt>
python3 artifacts/shaped-openings-panel-seats/audit-geometry.py artifacts/shaped-openings-panel-seats/verified/<attempt>
python3 artifacts/shaped-openings-panel-seats/audit-export.py artifacts/shaped-openings-panel-seats/verified/<attempt>
python3 artifacts/articulated-game-assets/view-glb.py artifacts/shaped-openings-panel-seats/verified/<attempt>/enclosure.glb --title 'Equipment enclosure · exported GLB'
python3 artifacts/articulated-game-assets/verify-godot.py \
  artifacts/shaped-openings-panel-seats/verified/<attempt>/enclosure.glb \
  artifacts/shaped-openings-panel-seats/verified/<attempt>/enclosure-expectations.json \
  --project artifacts/shaped-openings-panel-seats/verified/<godot-attempt>
```

Use `verify-schema.py --out <fresh-schema-directory> --requests
<attempt>/requests-gpu.json --requests <attempt>/requests-reference.json` with a
Python environment containing `jsonschema`. The shared Khronos validator driver
is `artifacts/game-assets/validate-glb.cjs`; set `GEOMETRY_GLTF_VALIDATOR` to an
installed `gltf-validator` package.

The independent geometry audit reads final part meshes, checks offsets against
original edge-line equations, integrates signed boundary volumes, and verifies
cover/gasket/lip heights in assembly coordinates. Rim volume integration checks
every sampled profile band. The export audit reads actual GLB buffers and checks
corner-channel associations, materials and tangent frames.

The authoring document contains disjoint components. Assembly restores deliberate
support contacts and allows overlaps between decorative parts and the housing;
it does not Boolean-union them. The viewer displays material groups for geometry
inspection rather than a textured beauty render. Optimization remains paused.

See [results](verification.md) and the [capability guide](../../docs/shaped-openings-panel-seats.md).
