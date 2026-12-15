# Fitted curved panels

`fitted_panel` atomically fits an independent complete open sheet to selected target faces and closes it with a second skin and straight boundary walls. It is useful for removable covers and grip pads on sampled curved receivers. Optimization work remains paused.

The model operation uses `{ "kind": "fitted_panel", "parameters": { "faces": [...], "target_faces": [...], "params": {...} } }`. Selection and program edits use a face selection and `target_selection`:

```json
{
  "kind": "fitted_panel",
  "target_selection": "receiver.front",
  "params": {
    "projection": {"kind": "directional", "direction": [0, 0, -1]},
    "max_distance": 3,
    "clearance": 0.04,
    "minimum_separation": 0.02,
    "thickness": 0.08,
    "normal_policy": "interpolated_smooth",
    "ambiguity": "reject",
    "material": 2
  }
}
```

Every source vertex must hit within `max_distance`. `nearest` and forward `directional` projections are explicit alternatives. Choose `hit_triangle` for the intersected facet, `interpolated_smooth` for the crease-aware shading normal, or `logical_face` for the area-weighted polygon normal. Feature ambiguity uses `reject` or deterministic `canonical`. No missed vertex is retained and no alternate projection is tried. A folded, grazing, or oppositely wound projected triangle rejects the entire edit.

At each sampled source vertex, the near skin is `hit + clearance * target_normal`, and the far skin is `hit + (clearance + thickness) * target_normal`, subject to audited f32 reconstruction. After construction, each near/hit, far/hit, and far/near vector must match its requested offset within `1e-5 * min(clearance, thickness)`. A conservative f64 arithmetic error budget consumes that tolerance; insufficient precision rejects. A large `max_distance` never relaxes local thickness or clearance accuracy. The far skin retains the source vertex and face IDs. Both skins use the same contact normal. This reuses the straight shell constructor with supplied target frames, avoiding an unrelated averaged source-face direction.

`clearance` and `thickness` specify sampled vertex offsets. Between vertices, the representation consists of declared triangles, with explicit quad diagonals. There is no constant thickness or exact offset guarantee for an unsampled mathematical curved surface.

`minimum_separation` independently requires a conservative lower bound on the distance between **every represented panel triangle, including all sidewalls, and every selected target triangle**. Use a value below `clearance` to allow the actual sampled geometry and numerical certification margin. All target faces can be selected, including receiver back and walls, when clearance to the full receiver matters. Selecting only `receiver.front` certifies distance only to that selection. Regardless of target selection, exact represented-f32 intersection validation checks the entire document, including panel self-intersection and all unselected components. Adjacent triangles are checked for illegal overlap as well.

Separation uses candidate directions from coordinate axes, face normals, edge cross products and approximate closest-feature witnesses. For each direction, outward-rounded f64 interval dot products enclose all triangle vertex projections. The positive interval gap divided by an outward-rounded upper bound on the axis length is a conservative lower bound on triangle distance. An approximate direction can make the bound weaker but cannot make it unsafe. Each triangle pair must have a certificate at least `minimum_separation`; uncertainty rejects instead of passing. The report's upper bound comes from vertex-pair distances and can be loose. The guarantee concerns triangle surfaces; it does not certify solid membership, unselected-target clearance, or removal motion.

Bounds are explicit: 1–512 source triangles/quads without polygon holes, at most 1024 source vertices, 1–2048 target triangles, and at most 2,000,000 panel-target triangle pairs. Each selected sheet component must be open, have unbranched closed boundary loops, and be selected completely. Source and target vertices must be disjoint. Distances, clearance, separation and thickness are positive finite values at most 1,000,000, with `minimum_separation <= clearance`.

The output face roles are `front` (retained far skin), `back` (new near skin), `rim`, and `faces`. Front UV0, optional UV1/colors, shading and materials survive per corner. Back charts and colors reverse their own source corner ordering, along with the quad diagonal. Every rim edge receives a fresh UV0 chart using its conformed edge length by thickness; UV1 gets that chart where its owning source face has UV1. Rim colors copy the owning boundary edge's corners, preserving discontinuities. All rim edges are seams. New rim material is `params.material`; retained skin materials survive.

`inspect_fitted_panel` accepts `selection`, `target_selection`, and the same numeric `params`. Call it on the open source sheet **before** constructing the panel. It builds and validates the identical candidate without publishing it or consuming document IDs. The result contains `fitted_panel.contacts` with source vertex/position, target face/triangle/barycentrics/normal, actual near/far coordinates and achieved offsets/thickness; `bounds`; conservative `minimum_separation_lower_bound` and `minimum_separation_upper_bound`; and triangle/pair counts. Failures identify projection vertices, normal ambiguity, intersection witnesses, or the failed panel/target face and triangle certificate. Inspection is read-only even on failure.

The replayable fixture is [`artifacts/fitted-panels/panel-program.json`](../artifacts/fitted-panels/panel-program.json). It creates a lattice-curved receiver, closes it with `shell_finish`, authors a smaller sheet with UV1, and fits a separate closed panel. Bounded parameters control receiver width, sampled clearance, and thickness. Programs compile those continuous values through ordinary Scalars; GPU execution materializes the published positions and UV0, then validates readback. Native documents append capability `fitted_panels_v1`; old documents migrate only if current state, history and saved request receipts contain no fitted-panel data.

Validation covers independent piecewise-linear target hit heights and normal-offset positions, varying UV0/UV1/colors, rim charts and seams, closed topology, planar/rotated/skew/far-translated interval bounds, a nonintersecting sidewall gap that is too small, concave folds, reversed winding, misses and invalid policies, read-only inspection, parameter replay, undo/redo, native reload and capability downgrades, and real GPU/reference parity.
