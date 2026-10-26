# Frozen planar armor trim

The [armor program](armor-trim.json) and [manifest](manifest.json) freeze an
8 × 6 concave L silhouette with a 2 × 2 upper-right notch and a 2 × 1 rectangular
slot. The source region has area 42. Authored material 3, constant RGBA
(.25, .5, .75, 1), and planar UV1 precede the offset operation. Optimization is
paused. Coordinates and parameter bounds are authored inputs, not fitted outputs.

The signed band interval is [-width, 0], with miter limit 4. It creates both an
outer trim and a slot trim, each an annulus. Both named components are extruded
0.5 independently. Width starts at .25 and regenerates at .375 using a bounded
f64 Scalar parameter. No generated numeric entity IDs are authored in the program.

The independent oracle integrates oriented polygon loops, including holes;
checks incidence, winding, connected components, boundary loops and the holed-face
Euler weight 1-h; and compares every coordinate with the analytic miter positions.
The source outer area is 44 and slot area 2. At inward distance w the outer area
is 44-28w+4w² and expanded slot area is 2+6w+4w², so the total band area is 34w.
The frozen areas are 8.5 and 12.75; extruded volumes are 4.25 and 6.375. Planar
bands have two components, four boundary loops and Euler characteristic zero;
the extruded assembly has two closed components and Euler characteristic zero.
The fixed coordinate/area/volume tolerance is 2e-6 model units as applicable.

Separate controls freeze a 4 × 4 square expanded .5 using miter, bevel and
four-segment circular joins. Their areas are 25, 24.5, and
24+2×4×.5²×sin(π/8), respectively. The circular oracle checks all 20 sampled
vertices, not only an area approximation. A narrow-neck dumbbell inset .75 must
split into the two explicitly listed 1.5 × 1.5 rectangles; a 1 × 1 square inset
.75 must disappear. These controls do not claim arbitrary curved topology events.

Run from the workspace root with an immutable built CLI and a fresh output path:

```sh
python3 -m unittest discover -s scripts -p test_planar_offset_modeling.py
python3 scripts/verify_planar_offset_modeling.py --mode both --out artifacts/local/planar-offset-new
```

The driver records runtime discovery, exact meshes and backend/adapter identity;
checks complete color and UV1 channels, material and regenerated XY charts; and
exercises private preview/discard, idempotent replay, parameter regeneration,
invalid-parameter atomic rejection, undo/redo, native continuation, HTML and GLB
export. `both` requires exact CPU/Metal stage mesh and GLB equality. Configured
Metal execution still includes CPU topology planning and validation. `--baseline`
records failures without claiming acceptance. Consult the exact retained report
for execution results; this fixture description itself is not execution evidence.
