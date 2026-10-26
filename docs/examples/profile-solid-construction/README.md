# Frozen equipment enclosure

The [program](enclosure.json) and [manifest](manifest.json) were authored and frozen
before executing the new solid operations. Optimization is paused. This is a
12 × 10 concave L outline with a 4 × 2 upper-right notch and a named 3 × 2
through-slot. During fixture design, the initially suggested 2 × 1 slot was
replaced by this wider slot because a .625 outward material offset would collapse
its width. This decision preceded engine execution; it is not a response to a
rejected workflow. Coordinates, station values and tolerances are frozen inputs.

Material 3, constant RGBA (.25, .5, .75, 1), and planar UV1 precede construction.
The enclosure uses one `profile_hollow` operation, with wall .5, floor .5 and
(height, physical material-boundary offset) stations (0, 0), (3, .375),
(3, .625), (3.5, .625). The first segment drafts the wall; the equal-height
pair creates a physical lid-seat ledge. The original named slot remains through
the floor and its surrounding wall. Regeneration changes wall to .625. Every
target is an exactly-one-face named output; no generated entity IDs are authored.

The independent oracle uses explicit intersections of the frozen axis-aligned
supporting lines. Outer area is 112 + 44d + 4d²; the clockwise slot has unsigned
area 6 − 10d + 4d². Thus material section area A(d) = 106 + 54d. For z above
the floor, the cavity uses A(d − wall), giving net section area 54 × wall.
Piecewise analytic integration gives enclosure volumes 134.84375 and 155.09375.
The cavity floor starts at z = .5, with interpolated offset .0625 − wall.
The coordinate oracle checks every outer and cavity ring, including both ledge
rings, rather than accepting volume alone. The fixed tolerance is 2e-6.

Separate attributed controls exercise `profile_extrude_draft` with height 3 and
top offset .375 (volume 348.375), and `profile_extrude_stepped` with the complete
station list (volume 418.25). Draft regeneration changes height to 4 and offset
to .25 (volume 451); stepped regeneration changes final height to 4 (488.125).
All three final meshes must be one oriented closed component of genus one
(Euler characteristic zero), with complete material, color and UV1 fields.

Run from the workspace root with an immutable built CLI and a fresh directory:

```sh
python3 -m unittest discover -s scripts -p test_profile_solid_construction.py
python3 scripts/verify_profile_solid_construction.py --mode both --out artifacts/local/profile-solid-new
```

The driver retains runtime discovery, meshes, backend/adapter identity, private
preview/discard, replay, parameter edits, invalid-parameter atomic rejection,
undo/redo, native continuation, HTML and GLB exports. `both` requires exact CPU
and GPU stage mesh and GLB equality. GPU construction includes CPU planning and
validation; this is not a performance claim. `--baseline` records discovery or
construction failures without claiming acceptance. This description is not
execution evidence; use the exact retained report for actual outcomes.

A fourth case uses the separately frozen [combined-controls program](enclosure-controls.json)
and [additional manifest](controls-manifest.json). These were added before the first
new-engine execution, after the original reference discovery failure was recorded;
the original program and manifest remain byte-for-byte unchanged. Its baseline
geometry is identical to the original enclosure. One regeneration changes wall to
.625, final height to 4, and lower draft offset to .25 while keeping the upper
ledge offset .625. The changed stations are (0, 0), (3, .25), (3, .625),
(4, .625). Analytic volume is 171.6875. Every changed outer/cavity point is
checked, including the cavity floor at offset .5/12 − .625. All cases also require
a nonzero signed chart area on every generated UV0 and UV1 face chart.
