# Armored hatch acceptance

The fixture combines a nonconvex connected chamfer network, partial-chain endings,
and subdivided vents finished on both ends, including removal of complete wall bands. The source document keeps reusable
parts separated; assembly places the frame, crossbar, cover and four fasteners.
Optimization remains paused.

From the repository root:

```sh
python3 artifacts/connected-edge-finishing/build-fixtures.py
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/connected-edge-finishing/verify.py --out artifacts/connected-edge-finishing/verified/<attempt>
python3 artifacts/connected-edge-finishing/audit-geometry.py artifacts/connected-edge-finishing/verified/<attempt>
python3 artifacts/connected-edge-finishing/audit-export.py artifacts/connected-edge-finishing/verified/<attempt>
python3 artifacts/articulated-game-assets/view-glb.py artifacts/connected-edge-finishing/verified/<attempt>/hatch.glb --title 'Armored hatch · exported GLB'
```

Use a fresh output directory for each attempt. The independent geometry audit
checks paired original edge-line equations, junction strip cutbacks, termination
cap boundaries, both rim profile rings, cover volume, consumed near-mouth bands,
unchanged middle wall cuts and retained UV1. Separate
kernel regressions compare junction volumes to analytic slice integrals.

The shared `artifacts/articulated-game-assets/verify-godot.py` imports the actual
GLB and checks the generated `hatch-expectations.json`. The shared
`artifacts/game-assets/validate-glb.cjs` uses Khronos glTF validation. The viewer
shows material groups for geometry inspection; it is not a textured beauty render.

See [capability contracts](../../docs/connected-edge-finishing.md) and the
[verification record](verification.md).

Native continuation compares full canonical topology and corner/edge attributes,
ignoring fresh allocator IDs. The GLB audit checks source-face triangle ownership,
winding and oriented area (including holes), as well as positions and attributes.

The final fixture uses an exact `.125` second loop cut; the middle cut remains at
`.5`. All legacy cuts precede UV1/color authoring. `export-exploded.py` creates a
separate inspection export and verifies unchanged mesh/material buffers.
