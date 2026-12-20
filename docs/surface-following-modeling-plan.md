# Surface-following region modeling

This milestone adds three bounded primitives while optimization remains paused:

- `extrude_normal_region`: segmented signed extrusion using a frozen field of
  source vertex normals, with scalar taper and retained cap connectivity.
- `inset_curved_region`: increasing width/depth rings measured in an explicit
  projection chart, lifted onto the represented source surface. Width is not
  geodesic distance. Interior cap coordinates redistribute with the boundary.
- `fit_patch_boundary`: closed-polyline boundary targets with landmarks and pins,
  with interior displacement distributed by the existing bounded ARAP solver.

Each operation exposes direct Rust, document selection, scalar-program and
JSONL discovery interfaces. Native capability guards cover current content,
programs, history and retained request receipts. Failed geometry, insufficient
precision or exhausted solver budgets must reject without partial publication.

## Acceptance

The head case uses multi-quad patches containing interior vertices. It combines
width-authored raised eyelid/lip bands, recessed eye sockets, a connected capped
mouth cavity and boundary-driven contour shaping. An existing masked deformation
opens the mouth; two Catmull–Clark levels check continuation. The same primitives
also construct and reshape a recessed/raised feature on a curved armor shell.

Independent checks cover signed normal displacement, chart supporting-line
offsets, source-surface lifting, pinned boundary targets, interior movement,
unchanged outside vertices, closed opposite edge incidence, connectedness and
subdivision stencils. Exact reference/GPU comparison supplements these checks.
Native reload, transaction rollback, scalar regeneration and rejected inputs are
covered by the workflow and focused operation tests.

The implementation retains CPU topology planning and publication validation.
Actual configured GPU recipe execution must be reported separately from explicit
reference execution. There is no new optimization or scaling claim.

The guides specify the public contracts for
[normal extrusion](extrude-normal-region.md),
[width-driven inset](inset-curved-region.md) and
[patch boundary fitting](fit-patch-boundary.md).
Run the combined workflow into a fresh local directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_surface_following.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/surface-following-new
```

The driver builds the cage incrementally for inspection, then independently
replays the same commands as one transaction and requires exact mesh equality.
This second document has distinct history; it is not lossless history compaction.
Native reload checks use that editable cage, keeping within the existing 64 MiB
checkpoint bound. Subdivided surfaces are exported as snapshots, HTML and GLB;
the final head's native checkpoint exceeds the bound even with one transaction.

See the recorded verification (`artifacts/surface-following-modeling/verification.md`, archived)
for head/armor outputs, independent checks, API execution and native size limits.
