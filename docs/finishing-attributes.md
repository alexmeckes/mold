# Finished mesh bevel attributes

`prismatic_bevel` and `bevel_profile` accept the optional
`"attribute_policy":"generated_charts"` parameter in direct operations,
selection operations and program edits. Width remains scalar-programmable.
Omitting the field preserves the legacy contract and serialized representation.
Existing operations and legacy rejection behavior remain unchanged.

Direct operations include explicit edge IDs under `parameters`:

```json
{"kind":"prismatic_bevel","parameters":{"edges":[1],"width":0.1,"segments":4,"attribute_policy":"generated_charts"}}
```

Selection operations and program edits obtain edges from their selected target
and use a flat operation payload:

```json
{"kind":"prismatic_bevel","width":0.1,"segments":4,"attribute_policy":"generated_charts"}
```

The explicit policy allows edits after UV1 and vertex-color authoring:

* Each retained polygon keeps its own face-varying UV0, UV1 and RGBA chart.
  Surviving corners are exact copies. Newly inserted corners use the builder's
  convex affine construction stencil inside that source face. Discontinuous
  adjacent charts are never merged or averaged. Remote faces and edge policies
  remain unchanged.
* Generated strip UV0 is the existing deterministic chart: U runs from 0 to 1
  across the circular/chamfer profile, V runs from 0 to 1 along the original
  selected edge. All profile segments share that chart. UV1 uses an independent
  fresh chart with those same coordinates when both incident side faces carry
  UV1; UV1 is absent when both omit it. This is a local new chart, not a packed
  lightmap atlas and not a continuation of either retained chart.
* Generated colors come from one explicit ancestor: the lower-ID incident side
  face (the existing material/shading ancestor). At each endpoint ring, every
  profile sample repeats that side chart's original selected-edge endpoint RGBA.
  Colors interpolate linearly along strip triangles in the existing linear RGBA
  convention, including alpha. There is no interpolation between the two side
  charts. This deliberately preserves a reproducible side choice across a
  color discontinuity; it does not promise a smooth transition to both sides.
* A UV1 or color channel must be present on both incident side faces or absent
  on both. Mixed presence rejects the edit before publication. Each retained
  cap and remote face keeps its own optional-channel presence independently.
* Generated strip boundaries against retained side/cap charts are explicit
  seams, even if their numeric UV values happen to match. Internal segment
  boundaries remain continuous in the fresh chart. Authored source seams are
  allowed and their surviving boundary descendants keep seam policy. Incident
  creases still reject the edit. Remote seams and creases preserve their IDs.

`bevel_profile` keeps its one-edge convex-neighborhood geometric constraints;
`prismatic_bevel` retains its bounded convex/reentrant prismatic scope and
endpoint-disjoint selections. Both explicit-policy paths are bounded to 8192 source vertices/faces. Neither adds
connected corner blends. All normal,
material, topology and intersection checks still apply.

Native documents advertise `finishing_attributes_v1`. Loading an older capability
set rejects generated-policy use in current program content, history and request
receipts (including abandoned redo branches); legacy documents without this
policy upgrade normally. Default-policy fields are omitted from serialization,
so legacy checksums retain their prior operation encoding.

The finished-asset fixture can author varying UV1 and linear RGBA on a small
cosmetic rail, then apply `prismatic_bevel` with `generated_charts`. Check retained
faces against their own source chart interpolation, generated UV1 against strip
UV0, generated RGBA against the lower-ID side's original endpoint colors, and
verify the untouched target and remote attributes separately. The policy does
not require removing finished attributes before modeling.

Validation: model tests cover varying within-face UV0/UV1/RGBA, discontinuities,
all-or-none failures, exact unchanged corners, remote flags, seams and 1/4/16
segments for both operations. Document tests cover selection/program routing,
width replay, failed replay atomicity, undo/redo, native reopen and capability
guards. GPU tests compare the full resulting mesh, including attributes and
seams, with reference execution.
