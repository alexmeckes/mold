# Hillside entrance and excavation

This workflow composes the four [site access primitives](site-access-modeling.md)
with the existing cottage and terrain constructors. Optimization remains paused.
The [frozen controls](examples/environment-access/controls.json) define baseline
and changed terrain/elevation cases. The [authoring recipe](../scripts/environment_access.py)
emits 42 native program steps, 30 reusable parts and 71 assembly instances.

## Modeled connections

A widening approach runs from Y = -8.5 to -4.625. Its absolute centerline elevations
are authored independently of the terrain; the roadbed earthwork makes the ground
meet its 0.125-thick bottom. The approach ends at a 1.25-wide lower stair landing.
Three 0.375-deep treads rise to the foundation threshold at Y = -2.25. Each riser
is 0.125 high. The start and end landings are each 0.625 long; the final tread
also lies at the upper landing elevation.

The baseline pad/floor elevations are 0.30/0.80; the changed case uses 0.55/1.05
and different frozen terrain samples. The approach grades are approximately
0.07742 and 0.14194, both within the fixture's explicit 0.16 bound. These are
modeling acceptance dimensions, not an accessibility or building-code claim.

A separate rectangular earthwork cuts a channel into the east terrain. Its target
is an explicit triangulated surface with sloping banks, a lower bed and end
transitions. A profiled corridor forms the 0.0625-thick lining over the interior
of that cut. The end transitions close the depression; this example does not
claim a working hydraulic outlet. A two-segment retaining-wall solid on the west
side has terrain-conforming bottoms and stepped tops.

The recipe constructs the absolute-elevation corridors against the whole graded
terrain domain before the two earthworks. Their heights are independent of that
source terrain; the final overlays verify that the subsequent roadbed/channel
meet them. The wall is outside both later transition domains. This ordering keeps
each terrain-operation input within the unchanged 2,048-triangle bound. The
untouched 512-face bottom seeds the final whole-terrain component after excavation;
it is a connectivity seed, not a reduced terrain modeling domain.

The house, foundation, stairs, wall, corridor and lining remain separate solids.
Terrain is deliberately embedded around the stair solid's lower portions; there
is no scene-wide Boolean union. Static endpoint and surface checks do not establish
navigation, structural stability, continuous door-swing clearance or hydraulics.
The cottage door's open pose is an assembly view.

## Verification and reproduction

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_environment_access.py --mode both --out artifacts/local/access-new-run
python3 -m unittest discover -s scripts -p test_environment_access.py -v
python3 artifacts/site-access-modeling/checks/actual_slopes.py artifacts/local/access-new-run --out artifacts/local/access-new-run/represented-slopes.json
```

The output directory must be new. CPU reference and actual GPU sessions use the
same frozen recipe and acceptance policy; an unavailable GPU fails rather than
falling back. Run metadata freezes source, fixture and executable hashes before
the first native request. Open the generated `viewer.html` to compare both cases
and door poses.

The independent checker covers:

- Closed oriented component topology and positive signed volume for every part.
- Exact original grid coordinates and full original-surface overlays outside all
  three terrain transition domains.
- Every triangle-overlay corner over both explicit earthwork target disks,
  with full coverage checks; the final terrain's separate displacement bound.
- Nonoverlapping upward skins, local corridor thickness, and absolute approach
  elevations, authored outline, volume and all-corner contact
  with its roadbed; matching represented seam vertices at the lower landing.
- All stair top spans, riser faces/counts/heights, tread depths, independent solid
  volume and the upper connection to the foundation threshold.
- The lining/terrain overlay, lining volume and excavation below the original
  terrain at three centerline witnesses.
- The wall's full bottom/terrain overlay, stepped top surface and independently
  integrated top-minus-terrain volume.
- An additional post-run check of every represented upward approach triangle
  against the exact authored slope bound, without added tolerance.
- Private prepare/commit, request replay, regeneration, live undo/redo,
  `save_current` and exact native reopening with retired-request rejection.
- Exact CPU/GPU mesh, ID, resolved assembly and GLB byte comparisons.

Position/volume/coverage tolerances are frozen at 0.0002, 0.002 and 1e-7. They are
workflow measurement tolerances, not relaxed kernel guards. Checker calibration
includes wrong interior relief, missing/duplicate coverage (including duplicate
half-coverage that could otherwise hide a missing half) and disconnected
endpoint controls. Native tests separately cover sloped and reversed wall steps,
rotated stairs, invalid targets and strict displacement rejection.

Actual retained outcomes are recorded in the
verification report (`artifacts/site-access-modeling/verification.md`, archived).

## Accepted run

Baseline and changed cases pass on explicit reference and actual Apple M5 Pro /
Metal, with exact meshes, entity IDs, assemblies and all four paired GLBs. Both
represented approach slopes pass the strict 0.16 bound. See the retained report (`artifacts/site-access-modeling/verification.md`, archived)
for exact source/executable hashes, review fixes, recovery and verification scope.
