# Graded hillside courtyard

This workflow composes the [site modeling primitives](terrain-site-modeling.md) with
the existing [cottage authoring recipe](environment-building.md). It exercises a
graded building pad, an irregular foundation outline, a curved approach with
changing width, and a raised Y-shaped drainage channel with shared topology.
Optimization remains paused.

The [frozen controls](examples/environment-courtyard/controls.json) contain two
explicit 20 × 20 heightfields, each with 16 × 16 cells and a fixed diagonal. The
changed case alters the terrain samples, pad elevation, foundation outline and
floor elevation. Both use the same operation sequence and checkpoint policy.
The [authoring script](../scripts/environment_courtyard.py) emits a native program
and assembly specification; source staging keeps independently editable bodies
separate, and the assembly places them back at the site.

The inner pad is 9 × 7, with an explicit 12 × 10 outer transition. Its level is
0.30 in the baseline and 0.55 after the edit. The foundation is entirely inside
that pad, with its top 0.50 above the graded surface. Its irregular outline is not
aligned to the terrain grid. Separate native tests cover concave foundation
outlines, nonflat ridge-following bottoms and sloped top planes.

The approach has a sampled 1.25 centerline-radius turn and changing widths.
The drainage channel is one connected, vertically thickened Y network; the
profile continues through a shared triangulated core. It sits above the terrain
and does not excavate it. House parts, footing, path, channel and terrain remain
separate assembly bodies. This fixture does not certify pedestrian access,
structural construction, general road-network generation or continuous hydraulic
behavior.

## Reproduce

Build using the pinned toolchain from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_environment_courtyard.py --mode both --out artifacts/local/courtyard-new-run
```

The output directory must not exist. `both` runs the explicit CPU reference and
actual GPU independently; GPU failure is a failure, with no fallback. `reference`
is available for CPU-only diagnostics. The driver freezes binary/source hashes,
input recipes and tolerances before the first native request. Do not overwrite a
retained run or revise its target domain to accommodate a rejection.

The driver verifies:

- Closed, oriented individual parts with one component, Euler characteristic 2
  and positive volume.
- Exact preservation of original exterior grid coordinates, pad plane and coverage,
  and the authored displacement bound.
- Foundation boundary agreement with the authored outline and an independent
  area × height volume expectation.
- Network footprint-area × vertical-thickness volume expectations, paired skin
  columns, and finite drainage profile witnesses.
- Every approach/terrain triangle-overlay corner, detecting an interior ridge
  that vertex-only height checks could miss.
- Private preparation, commit, matching replay and live undo/redo after saving a
  current-state copy; reopening preserves exact mesh IDs, revision and assembly,
  starts without old history, and rejects retired requests.
- Exact CPU/GPU mesh, ID, resolved assembly and GLB byte agreement.

Checker calibration tests deliberately introduce missing terrain coverage,
wrong offsets, an interior ridge error and an equal-area shifted footprint:

```sh
python3 -m unittest discover -s scripts -p test_environment_courtyard.py -v
```

[Current-state checkpoints](current-state-checkpoints.md) avoid the previous
workflow's fresh-document reconstruction workaround. Both cases save the exact
current document, including identity and allocator state, while explicitly omitting
historical snapshots and receipts from the saved copy. This is a persistence policy
change, not a raised size bound or a performance claim.

## Accepted run

The retained CPU/Metal run (`artifacts/terrain-site-modeling/README.md`, archived) passes both
cases with exact meshes, IDs, assemblies and GLB bytes. Its verification record (`artifacts/terrain-site-modeling/verification.md`, archived)
separates native operation tests, full workflow checks and bounded visual review.
