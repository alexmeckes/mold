# Exported triangle contact checks

```sh
PYTHONPATH=sdk/python python3 -m mesh check-intersections --obj MODEL.obj
```

`mesh.check_self_intersections(path)` delegates the triangular OBJ audit to the
Rust CPU verifier. Standalone use requires a matching `mesh-cli` executable;
set `MESH_GEOMETRY_BINARY` when it is outside the SDK or repository layout.
It returns `ok`, `scope: "exported_obj_triangles"`, `triangle_count`,
`tested_pairs`, `issue_count` and bounded diagnostic `issues`. Invalid input or exceeded resource bounds raises
`ValueError`; geometric contact issues return `ok: false`. The CLI prints the
report and exits nonzero for a failed check or invalid input.

The checker treats parsed binary64 coordinates exactly. Shared indexed vertices
and edges may meet only on their common simplex; any contact outside it and
duplicated faces fail. The limits are 1,000 triangles and 100,000 exact candidate
pairs. Diagnostic samples are bounded separately from the total issue count.

To gate publication of a staged OBJ, pass
`export_checks={"self_intersections": {}}` to ordinary `build`, `revise` or
`patch_source`. This field combines with the other export checks; it accepts
only an empty object. A dimension policy or drawing can retain the same optional
`"self_intersections": {}` field, so subsequent guarded dimension edits reuse it.
A failed export check prevents publication of this attempt's staged outputs.

Verified rectangular-section deliveries (`verify=True, receipt=True`, including
standard `draw` and guarded dimension edits) additionally check the actual
exported triangles automatically. Guarded section and named-dimension edits
also check the original exported section solid before editing. This additional
verification evidence is separate from the retained target: authored values,
quality policies, native parameter bounds and target revision stamps roundtrip
unchanged, including older checkpoints with no explicit contact policy. Other
drawing kinds opt in explicitly.

Successful delivery evidence appears under `export_checks.self_intersections`.
`check-receipt` reports its scope under `recorded_checks.exports`; checking a
receipt only matches recorded hashes and does not rerun triangle checks. The
ordinary OBJ topology report remains a separate topological audit and does not
establish the absence of self-intersections. This check covers the delivered
triangles, not analytic surfaces or every native operation.
