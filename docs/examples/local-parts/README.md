# Frozen local-part acceptance fixtures

These fixtures retain the dimensions and final placements of the building and
organic trials in the retained evidence (`artifacts/asset-modeling-trials/README.md`, archived).
Each `parts` entry supplies an independent ordinary Scalar program. No program
contains a temporary staging offset. Final placement belongs to `instances`,
which the asset checkpoint retains together with each editable part document.

The building contains 13 programs and 13 instances. Its wall retains the original
door/window profile and thickness. Its centered door retains the physical inset
and recessed panel; the remaining programs are centered boxes. The height change
edits only the wall program and moves the cornice instance from Z=2.94 to Z=3.24.
The other twelve source meshes must remain unchanged. The original positional and
wall-volume tolerance remains `1e-5`.

The organic fixture contains two programs and three instances. The head's source,
muzzle stroke, pin targets and relaxation settings are copied from the frozen
trial. The eye's original five loft sections are centered at local zero, with no
source translation. Both eye instances reuse this same part at the original
centers. The driver verifies the local eye against its authored f32 samples,
retains exact head/pin checks and the original symmetry/volume limits, and reports
world-coordinate differences from the old staged eye explicitly. Its comparison
bound is calculated from the old `f32(z - .5) + .5` versus the new `f32(z)`; this
does not require avoidable source-staging error to remain in the new geometry.

Run from the workspace root after building a CLI with the local-parts API:

```sh
python3 scripts/verify_local_parts.py --out artifacts/local/local-parts-reference
```

The driver never builds Rust and refuses an existing output directory. It uses
one explicit-reference run per asset, reads old physical snapshots directly from
the retained evidence archive, writes viewers/GLBs/native checkpoints, checks
independent wall openings and dimensions, and reopens each asset once before
repeating the same isolated part edit. Inspection records the actual backend.
All box world endpoints are also checked against the original authored f64
centers and sizes under the same `1e-5` tolerance. The default run rejects a
retained cross-version comparison outside that tolerance. For an explicit
diagnostic continuation, `--record-comparison-differences` records that comparison
as false while continuing the independent authored geometry, height-edit and
native checks. Such a run reports
`authored_geometry_pass_comparison_difference`, rather than a full pass; it does
not change the fixture or the comparison bound.
For a separately authorized representative GPU run, select one asset explicitly:

```sh
python3 scripts/verify_local_parts.py --asset organic --gpu --out artifacts/local/local-parts-organic-gpu
```

Assembly overlap is intentional; these checks establish neither a mesh union nor
all-parts clearance. No performance or analytic surface quality claim is made.
