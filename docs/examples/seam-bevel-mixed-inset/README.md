# Seam-aware bevel and mixed surface inset fixtures

These driver fixtures are a new experiment. Earlier primitive-composition files,
reports and acceptance gates remain frozen. The manifest references the exact
original planar-box program by SHA-256 and retains its original counts, volume
bounds and attribute expectations. This driver requires that entire unchanged
program to pass; the earlier bevel rejection is not accepted as completion.

```sh
python3 scripts/verify_seam_bevel_mixed_inset.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/my-seam-bevel-mixed-inset
```

Run from the repository root with an already built CLI and a new output path.
`reference` explicitly uses CPU diagnostic execution; `gpu` requires an actual
adapter. `both` compares complete stage/regenerated meshes and final GLB bytes
exactly. The runner records discovery, precise requests/responses, checkpoints,
meshes, viewers, exports and hashes. `--baseline` records natural failures without
claiming acceptance.

| Case | Frozen authored workflow | Independent final invariants |
| --- | --- | --- |
| Original planar box | Original box, RGBA/UV1, top inset, extrusion, connected bottom bevel, further cap inset; original program unchanged | Closed connected shell; 24 vertices, 44 edges, 22 faces; volume between 36 and 36.5; complete UV1 and exact uniform RGBA |
| Mixed sheet | 4×4 grid with 2×2 cells, center row at z=0.25, triangulate exactly one quad, local surface inset width 0.125/depth 0, normal extrusion 0.125 | Source has two triangles and three quads; final connected disk has 25 vertices, 45 edges, 21 faces, Euler characteristic 1 |
| Shell continuation | Same ridge grid, inward variable shell thickness 0.0625, inset exactly two triangles from `shell.source.0.front`, normal extrusion 0.125 | Closed connected shell; 26 vertices, 64 edges, 40 faces, Euler characteristic 2 |

The optional-channel source values are coherent UV1 `(x,y)` and exact uniform
RGBA `(0.25,0.5,0.75,1)`. The inset checks this linear field on its generated
faces, exact outside face/field records and exact surviving vertex coordinates.
Cap arities must remain two triangles plus three quads for the mixed disk, and
two triangles for the selected shell patch. The shell checks independently derive
its area-weighted source-normal offsets. Final normal extrusion is a topology
continuation; it cannot be replaced with a transform or material assignment.

Both new programs regenerate width from 0.125 to 0.1875 inside the unchanged
0.0625–0.25 parameter bounds. Private preview/discard, replay, out-of-range
parameter rejection with unchanged mesh, undo/redo and native continuation are
checked. The mixed fixture also retains an all-quad control program to separate
mixed topology support from the same ridge geometry; its pre-implementation
reference probe passes.

These are bounded sampled polygon workflows. Local tangent tracing width is not
an exact global geodesic offset. No optimization or continuous-surface claim is
made. The unrelated frozen bridge-shell placement rejection is outside this
milestone and its evidence is unchanged.
