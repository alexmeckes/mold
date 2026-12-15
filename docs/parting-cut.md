# Part a housing with a physical kerf

`parting_cut` discards a finite strip from selected closed ordinary components
and retains both capped halves in their original source coordinates. The cut
stays associative with its source, plane and width in an ordinary Scalar program.
It supports physical triangle fields and declared quad diagonals.

```json
{"command":"describe_operation","operation":"parting_cut","detail":"full"}
```

The [editable tapered housing](examples/parting-cut/program.json) preserves the
[frozen source](examples/parting-cut/frozen-source.program.json): 16 quads around
one tapered through-port, outer half-extents (2,1) to (1,3/4), inner half-extents
(5/8,3/8) to (3/8,1/4), height 2 and world shear `z += 3*x/4`. Its volume is
451/48. Source UV1 varies with world XY and every face has RGBA. The program
adds a centered kerf and two downstream edits count-checking 44 faces per half.

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/parting-cut/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="housing")
    with client.prepare([{"command": "set_parameters", "values": {
        "center": 1.25, "kerf_width": 0.3125
    }}], request_id="second-pose", detail="compact") as pending:
        pending.commit()
```

## Plane, width and supported source

Direct `Operation::PartingCut {faces, params}` uses boxed
`parting_cut::Params`. Selected edits use the same params with their primary
Face Target; program params are `parting_cut::Params<Scalar>`. Its shape is:

```json
{"plane":{"origin":[0,0,1],"normal":[-0.75,0,1]},"kerf_width":0.625,"negative_material":81,"positive_material":82,"max_rounding_error":0}
```

Origin, normal, width and error are f64; the program evaluates their eight Scalar
leaves once in f64. Material fields are u32. Width must be positive and finite;
the normal finite and nonzero; error finite and nonnegative.

The original authored normal is retained. The constructor chooses its
deterministic largest-absolute component, scales the normal by that magnitude,
and shifts only that origin coordinate by opposite signed amounts
`width/2 * length(scaled_normal)`. This keeps the represented planes parallel
without independently rounding three offset coordinates. Exact squared checks
certify each physical offset from the authored center against half-width,
and the total separation against width, independently within relative 1e-12.
Unresolved construction rejects. Reversing the normal swaps the two physical
halves and their cap-material assignments; it does not move the source.

Select 1–2,048 unique faces forming complete closed oriented face-connected
components. Selected faces must be simple triangles or quads, with at most 2,048
actual physical triangles. Every selected component must be strictly split by
**both** planes. Partial or open components, a missed component, selected source
vertices exactly on either plane, coplanar facets and ambiguous sections reject.

The whole source must pass ordinary validation, manifold incidence and connected
vertex-fan checks. Unrelated unselected ngons and logical holed polygons may stay
open and keep their exact records. The source preflight rejects orphan vertices.
There is no source snapping, translation, tolerance-based retargeting or repair.

## Publication, fields and named descendants

Each immutable rational intersection publishes nearest finite binary32 with
ties to even. Its exact coordinate error must be within
`max_rounding_error`, using the absolute L-infinity norm. Zero admits only exactly
representable targets. Field interpolation retains the ordinary trim kernel's
f32 policy; the authored error bound applies to position coordinates.

Publication is checked jointly. Rational-to-f64 conversion, rational-to-f32
conversion, feature/coordinate limits and topology use the smaller feature
across the original source, both results, protected geometry and kerf. The
existing feature factors (1e-12 for exact-to-f64, 2e-6 for publication and 1e8
coordinate range) remain. Two independently accepted single-side trims do not
prove a valid joint result: the [retained counterexample](examples/parting-cut/legacy-joint-guard.json)
has a fine feature on one side that invalidates the other side's rounding.

Distinct exact targets must not collapse, intended targets stay on their proper
sides, and the actual projected gap must remain strictly positive. Its drift
from the constructed physical width is bounded by
`2 * L1(unit_normal) * actual_max_Linfinity_position_error`. Both intended exact
cap contact with protected physical triangles and full published-mesh contact
checks apply. An error allowance cannot authorize contact, collapse or an
unresolved kerf.

Surviving source coordinates/IDs, wholly uncut face records and whole retained
edge records preserve bits, including signed zero and edge endpoint order.
Private quad diagonals freeze the actual ordinary physical triangles; a surviving
uncut quad keeps its original declaration, including an omitted diagonal.
Clipped source fragments retain their own physical triangle's interpolated
UV0/UV1/RGBA, source material and shading. New caps use the corresponding
`negative_material` or `positive_material`, Flat shading and independent
unit-triangle UV0. Caps receive that unit chart in UV1 when the boundary has UV1;
incoming/outgoing RGBA must be unambiguous. New cap charts own seams, while
proven shortened original edges inherit their original seam/crease policy.

Canonical face roles are `faces`, `negative`, `positive`, `negative_caps`,
`positive_caps`, `caps` and `untouched`. The two half roles partition `faces`;
`caps` unions the two cap groups. `untouched` names all unselected source faces.

Old source face names follow retained identity or only their own non-cap,
single-parent fragments on both sides. One old face can expand to several faces
in both halves; a wholly removed face loses its reference. Caps do not inherit
old surface names. A named old edge spanning both planes can retain **two**
descendants, each proven from its original kept endpoint, exact source-edge
intersection, audited published endpoint and original owner incidence. Neither
cap nor cap-ring edge becomes that source edge's descendant. Removed protected
entities do not remap by a coordinate coincidence. Old vertex names retain only
surviving IDs. Count-check downstream targets after this fan-out.

The fixture's `port.faces` becomes 56 source-surface fragments, excluding 32 cap
triangles. `port.group_wall_a` becomes six fragments across both halves.
The public driver creates an annotated edge name only after baking the source,
using the count-checked intersection of two named source wall edge sets; its two
surviving pieces then feed a count-checked downstream edge edit. It uses no
generated numeric IDs in authored requests.

## Physical oracle, bounds and recovery

For `h = z - 3*x/4`, a plane-centered width `w` gives
`h_low = center - 5*w/8` and `h_high = center + 5*w/8`. At source height `H`,
the footprint area at `t=h/H` is
`A(t)=4*((2-t)*(1-t/4) - (5/8-t/4)*(3/8-t/8))`.
This quadratic integrates exactly with Simpson's rule. The retained negative
and positive volumes are its integrals over [0,h_low] and [h_high,H]; the missing
integral is the discarded kerf.

| Center / physical width | Low / high h | Negative volume | Positive volume |
| --- | --- | --- | --- |
| 1 / 5/8 | 39/64 / 89/64 | 32103435/8388608 | 16331211/8388608 |
| 5/4 / 5/16 | 135/128 / 185/128 | 406472715/67108864 | 350816609/201326592 |

Both poses have 48 vertices, 136 edges, 88 logical faces and 96 physical
triangles, split into two closed genus-one components. Each half has 44 faces,
48 physical triangles and 16 cap triangles. Some section stations lie on
physical wall diagonals; no implicit station simplification changes this output.
The [earlier separate-trim measurements](examples/parting-cut/legacy-two-trims.json)
and [reversed-normal controls](examples/parting-cut/legacy-reversed-normal.json)
retain independent geometry signatures, volumes, cap areas, ray and material
checks on both executors. They establish the former multi-request composition,
not new candidate acceptance.

Whole-source bounds are 4,096 faces, 16,384 vertices, 32,768 edges and 8,192
actual physical triangles including protected polygon holes. Each cut retains
the existing four-million exact-work, 4,096-bit rational, 64-section-loop and
8,192 emitted-face/position bounds. Final whole output is bounded to 16,384
faces, 32,768 vertices, 49,152 edges and 32,768 physical triangles. Both planes
share one four-million intended-cap candidate-pair budget **before** bounding-box
filtering, so disjoint pairs count. Named edge proof has one joint four-million
candidate-pair preflight across the two planes. Existing global spatial,
native, output-name and document limits remain.

Retained uses require `parting_cut_v1` after `shell_holed_sheet_v1`. Ordinary
files emit their complete current ordered prefix with usage-guarded historical
migration. Asset outer requirements are conditional on all retained embedded
uses, including unreferenced documents, nested bodies/booleans, history and
abandoned requests. No native version changes. Prepare/discard/commit, replay,
undo/redo and reopening retain the edit; earlier readers reject retained use.

Run `python3 scripts/review_parting_cut.py --mode both --old-reader OLD_CLI
--out NEW_DIRECTORY` for both poses, source-height edits, reversed normal,
independent volumes/physical triangles, cap materials, bore/rim rays, fields,
named two-piece ancestry, rollback, replay and ordinary/embedded reopening.
All output is fresh. Exact clipping, topology and validation are CPU work;
GPU mode requires an actual adapter and also exercises ordinary source
construction. No timing or GPU-clipping claim follows from that configuration.
