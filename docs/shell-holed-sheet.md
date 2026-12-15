# Shell a logical sheet with named apertures

`shell_holed_sheet` adds inward thickness and straight, chamfered or sampled round
rims while keeping logical polygon holes on the front and back faces. This opt-in
operation reuses the existing shell parameters. `shell_finish` keeps its existing
JSON/Rust shape, source domain, outputs and rejection of logical polygon holes.

```json
{"command":"describe_operation","operation":"shell_holed_sheet","detail":"full"}
```

The [editable two-port plate](examples/shell-holed-sheet/program.json) is the
exact earlier service-panel source: an 8×5 outer rectangle, a 2×1 `switch` port
centered at `[-2,0]` and a 1×1 `lead` port centered at `[2,0]`. It starts as one
ordinary face with two named holes. `panel.faces` is the count-checked source
target (`min_count=max_count=1`). Default inward thickness is 1/4, round width
1/16 and three quarter-round intervals per end.

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/shell-holed-sheet/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="two-port-case")
    with client.prepare([{"command": "set_parameters", "values": {"thickness": 0.375}}],
                        request_id="thicker", detail="compact") as pending:
        pending.commit()
```

The generic SDK uses the same direct, named-selection and program envelopes.
Direct `Operation::ShellHoledSheet {faces, params}` and selected edits use the
existing unboxed `shell_finish::ShellParams`. Program edits reuse
`program_detail::ShellFinish`: `thickness` and optional rim `width` Scalar
expressions resolve with the existing finite, non-underflow f32 lowering.
Material is u32; round segments are an integer. This preserves the ordinary
represented f32 shell interface; it does not add authored-f64 placement controls.

## Supported sheet and named rims

Select 1–8,192 unique faces forming complete open oriented sheet components.
Thickness follows averaged physical source face normals, inward from the front.
Each selected component must be open. All ordinary validation, connected vertex
fans, consistent incidence, closed boundary loops and whole-result intersections
are checked. Partial components, closed selected components, branched boundaries,
collapses, reversed triangles or unresolved contacts reject atomically.

Every declared named hole must remain a complete exposed boundary: each edge of
its original ring has selected incidence one and belongs to that ring's closed
boundary traversal. A filled or shared portion of a named-hole boundary rejects.
This does not infer an exterior loop or require a single outer boundary.

Names remain unique within each source face under the existing ordinary rules.
The same name on different source faces is allowed: `hole_rims.NAME` groups
their separately verified complete rims. There is no new global uniqueness rule
or arbitrary name ceiling. Existing entity, work, native and document output
limits still bound the result.

Canonical face roles are `front`, `back`, `rim`, `faces`, `untouched`,
`hole_rims`, `hole_rims.NAME` and `other_rims`. `hole_rims` and `other_rims`
partition `rim`. The former includes only declared named holes; the latter
contains every remaining rim, including exterior boundaries and unnamed
triangulated apertures. Zero declared holes is valid, with empty `hole_rims`
and all rims in `other_rims`. No name is invented for an unnamed loop.

For the default source, `case.hole_rims.switch` and `case.hole_rims.lead`
address the two rounded port walls. `case.front` and `case.back` each remain one
face with two named holes; `case.faces` includes both skins and all rims.
`untouched` names unselected source faces.

## Geometry, storage and fields

Profiles retain the shell family's existing guards: positive finite thickness;
nonstraight width positive and no greater than half thickness; round segments
1–16. Acute miters reject at the existing dot-product limit 0.15. Intended and
published physical triangles must retain valid orientation and topology. Full
intended-mesh contact validation runs before publication as well as whole
published-mesh intersection validation: f32 rounding cannot turn an intended
back/front/rim contact, including contact with a protected component, into an
accepted gap. There is no general offset repair or guarantee
of constant normal wall thickness on arbitrary curved sheets. No inset guard is
weakened.

Front face and vertex IDs remain. Straight fronts stay at their original
locations; profiled rims move front boundaries in-plane by the rim width.
Source front corner fields, logical hole starts/names, material and shading stay
intact. Backs reverse each ring independently and apply the same permutation to
UV0, optional UV1 and RGBA. The outer ring and each named hole keep their own
storage; a globally reversed concatenated array would assign corners to the wrong
rings. Physical triangulation still checks every ring and its source facet count.

Rim faces use the requested material and Flat shading. UV0 measures source-edge
length by profile arclength; when the owning source face has UV1, the rim receives
that generated chart in UV1 too. Rim colors copy that source edge's two endpoint
samples without averaging across charts. Front/back retain their own source
material, shading and channels. Rim-adjacent edges become seams; back edges copy
the source seam/crease policy through the existing shell transfer. Unselected
components retain their records. Names of retained source faces remain on front
IDs; later selections should use explicit front/back or named rim outputs.

Existing limits apply: at most 100,000 output vertices and faces; ordinary faces
have at most 16 holes, 3–64 corners per ring and 1,024 total corners. Global
spatial work, file-size and document-name/output limits remain unchanged.

## Physical checks and earlier boundary

The [retained earlier comparison](examples/shell-holed-sheet/legacy-controls.json)
shows both reference and actual GPU construction: old `shell_finish` rejects
the one logical holed face, while triangulating it into 14 faces first succeeds.
That workaround loses logical front/back hole storage and named rim ownership.

The new source area is 37. For a profile inset `s`, material area is
`(8-2*s)*(5-2*s) - (2+2*s)*(1+2*s) - (1+2*s)^2 = 37-36*s-4*s^2`.
Integrating this quadratic along the exact sampled depth/inset profile gives
independent volumes. At thickness 1/4 and width 1/16:

| Profile | Logical faces | Physical triangles | Rim / named / other |
| --- | ---: | ---: | --- |
| Straight | 14 | 52 | 12 / 8 / 4 |
| Chamfer | 38 | 100 | 36 / 24 / 12 |
| Round, 3 intervals | 86 | 196 | 84 / 56 / 28 |

Each result has exactly two logical holed faces and one closed genus-two
component (Euler characteristic -2). Increasing thickness from 1/4 to 3/8 adds
`37/8` volume with fixed rim width and sampling. These counts assume a positive
central profile interval; at width equal to half thickness that interval
disappears normally.

Run `python3 scripts/review_shell_holed_sheet.py --mode both --old-reader OLD_CLI
--out NEW_DIRECTORY` for the original source, all three profiles, thickness edits,
physical volumes, front/back named-hole storage, corner-field permutations,
aperture and rim rays, role partitions, rollback, native/embedded reopening and
old-reader rejection. It writes a new directory and requires an actual adapter
for GPU mode. Planning/validation remain CPU work; retain the report for
candidate verification. The earlier comparison alone claims no new acceptance.

Retained uses require `shell_holed_sheet_v1`, appended after
`extrude_section_v1`. Ordinary files keep their full current prefix with
usage-guarded historical migration; the asset outer flag is conditional on all
retained embedded uses, including abandoned histories and unreferenced documents.
No native schema version changes.
