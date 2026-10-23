# Surface-following region modeling

This milestone adds three bounded primitives while optimization remains paused:

- `extrude_normal_region`: segmented signed extrusion using a frozen field of
  source vertex normals, with scalar taper and retained cap connectivity.
- `inset_curved_region`: increasing width/depth rings measured in an explicit
  projection chart, lifted onto the represented source surface. Width is not
  geodesic distance. Interior cap coordinates redistribute with the boundary.
- `fit_patch_boundary`: closed-polyline boundary targets with landmarks and pins,
  with interior displacement distributed by the existing bounded ARAP solver.

Each operation must expose direct Rust, document selection, scalar-program and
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
