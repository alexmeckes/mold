# Seam-aware bevel and mixed surface inset

Existing modeling tools now support two further compositions: beveling after UV
and color authoring, and surface inset after triangulated shell construction.
Discover `bevel`, `bevel_edges`, `chamfer_network` and `inset_surface_region` through
`describe_operation`. Their request shapes and named output roles are unchanged.
Optimization remains paused.

## Beveling authored seams

For a bevel or chamfer with a source seam incident to a selected endpoint:

- Retained faces interpolate their own UV0, optional UV1 and color charts. They
  never average samples from opposite sides of a seam.
- Generated strip/corner patches retain the existing UV0, material and shading
  policies. UV1 equals the generated UV0 chart when present on every parent.
- Each generated color corner selects the lowest-ID incident parent that contains
  its complete convex affine construction stencil, then interpolates within that
  chart. Different corners may select different parents; cross-chart averaging
  is not used. Generated patch colors need not continue both source charts.
- UV1 and colors must independently exist on all or none of a generated patch's
  parents. Partial presence rejects.
- Shortened source seams retain their marks, and every generated patch perimeter
  becomes a seam. Unaffected geometry, fields and edge policies remain exact.

This policy applies only to the previously rejected seam-bearing neighborhood.
Successful seamless inputs retain their historical attribute-transfer behavior.
All existing geometric bounds remain in place: supported convex/trivalent
neighborhoods, angle and width bounds, precision and full intersection checks.
This milestone originally retained crease and fillet-seam rejection. The later
[rounded-edge modeling](rounded-edge-modeling.md) pass adds bounded crease handling
and a separate attribute/seam policy for `fillet_edges` and `fillet_network`.

## Insetting triangles and quads

`inset_surface_region` now accepts a connected disk of **2..32 triangles/quads**,
including all-triangle patches published by `variable_shell`. Its 4..64 boundary
vertices, 1..4 rings and 64-guide/64-output-face budgets are unchanged. Generated
bands are quads; each cap retains its source face arity. See the
[local surface inset contract](curved-modeling.md#surface-region-inset) for tangent
tracing, source fields, source fold bounds and precision rules.

Explicit quad caps now keep their authored diagonal and reject if it cannot pass
the existing audits. They do not retry the alternate diagonal. Previously, those
caps also searched `zero_two` then `one_three`; old native snapshots remain exact,
but regeneration of an older explicit-diagonal program may differ or reject.
Unmarked quad caps and new bands keep the historical search. Triangle caps have
no quad diagonal and retain all applicable orientation, altitude and contact checks.

This is still a bounded inset: discontinuous selected corner fields, retiring
interior seams/creases, holes, excessive folds, ambiguous traces and contacts reject.
It does not remesh an arbitrary surface or promise exact global geodesic width.

## Acceptance workflow

The [new frozen suite](examples/seam-bevel-mixed-inset/README.md) requires:

1. The **unchanged original attributed box** to complete inset → extrude →
   connected bottom bevel → further inset, meeting its original counts, volume
   bounds and fields. Reordering the fixture is not acceptance.
2. A curved mixed triangle/quad sheet to inset and then extrude its cap.
3. A variable shell's triangular skin patch to inset and then extrude, retaining
   the outside shell geometry and fields.

Each workflow checks parameter regeneration, named targets, preview/discard,
replay, atomic rejection, undo/redo, native continuation and CPU/actual-GPU equality.
Run with a new output path:

```sh
python3 scripts/verify_seam_bevel_mixed_inset.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/my-seam-bevel-mixed-inset
```

Retained verification (`artifacts/seam-bevel-mixed-inset/README.md`, archived) separates
baseline failures from the current results. The unrelated bridge-shell precision
failure remains outside this milestone. No precision guard, original target or
comparison tolerance was loosened.
