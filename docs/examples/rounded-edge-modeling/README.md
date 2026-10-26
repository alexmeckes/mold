# Frozen attributed rounded enclosures

These two bounded programs were frozen before the new engine verification. Both
start with a 4 × 4 × 2 box, material 3, RGBA (.25, .5, .75, 1) and authored box UV1
charts. `partial-enclosure` rounds its four bottom perimeter edges with cylindrical
miters; `complete-enclosure` rounds all twelve edges with spherical corners. Each
then insets the planar top .5 and extrudes the panel .5. Radius is .125, bounded to
[.0625, .25], and regenerates at .25; each arc has four segments. Targets are
count-checked geometric queries and named outputs. Optimization remains paused.

The [manifest](manifest.json) hashes both programs and freezes analytical counts
and the radius-relative 2e-6 position gate. Partial rounding has four retained top
vertices plus four five-sample corner miters: V=24, F=6+4×4=22, E=V+F−2=44.
Complete rounding has eight 15-point barycentric octants: V=120,
F=6+12×4+8×16=182, E=300. Each quad inset or extrusion adds (V,E,F)=(4,8,4),
giving final counts (32,60,30) and (128,316,190). The independent coordinate oracle
uses circular miter equations or normalized integer barycentric octant samples,
with no search for alternate subdivisions or fitted targets.

Run from the workspace root with an immutable built CLI and a fresh directory:

```sh
python3 scripts/verify_rounded_edge_modeling.py --mode both --out artifacts/local/rounded-enclosures-new
python3 -m unittest discover -s scripts -p test_rounded_edge_modeling.py
```

`--baseline` records failed workflows without claiming acceptance. The verifier
retains each exact program-prefix mesh, configured backend and adapter; checks
closed oriented connected topology, complete optional channels, exact material and
RGBA, UV1 seams and retained affine UV0/UV1 charts; and exercises preview/discard,
parameter regeneration, replay, invalid-parameter atomic rejection, undo/redo,
native reopening, HTML and GLB export. A separate changed-radius rounded stage
checks analytic positions again before panel edits. Both-executor acceptance
requires exact stage, regenerated mesh and GLB equality. CPU planning and
validation remain part of configured Metal execution. These fixtures do not claim
general nonorthogonal, branched, concave or variable-radius filleting support.
