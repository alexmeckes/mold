# Trim one component and protect a holed polygon gland

A selected `plane_trim` or ordinary `inspect_section` can operate on a closed
triangle/quad housing while retaining unrelated ordinary ngons and faces with
holes. The selected source domain remains closed simple triangle/quad components;
selecting a holed gland itself still rejects. The request envelopes, Scalar
controls, output roles and existing `plane_trim_v1` capability are unchanged.
The section query remains read-only and requires no native capability.

This [editable program](examples/plane-trim-mixed/program.json) builds an
asymmetric octagonal through-port housing beside a separate pentagonal cable
gland. Each gland cap stores an outer five-corner ring and a named three-corner
`cable` hole in one ordinary face. The gland has 16 vertices, 24 edges and 10
faces, including two holed caps. It is not converted into triangles in the
output records.

The [frozen source program](examples/plane-trim-mixed/frozen-source.program.json)
is the exact earlier input from `mixed_component_trim.py`. Retained
[source and initial gate observations](examples/plane-trim-mixed/retained-control.json)
record successful construction on reference and actual GPU executors, followed
by the initial trim's whole-source triangle/quad rejection. These observations
establish the earlier boundary; they do not certify the new candidate.
The central [frozen source mesh](../crates/mesh-model/tests/fixtures/plane-trim-mixed-components.mesh.json)
has 48 vertices, 88 edges, 42 faces, 96 physical triangles and two closed components.
Counting every face as n-2 would incorrectly report 92 triangles because it
omits the two cap holes. The public driver compares the complete frozen mesh,
including source IDs, field presence and stored edge endpoint order.

## Controls and independent physical expectations

The editable `height` changes only housing top stations, from 2.5 to 3 in the
example edit. The gland stays at its original coordinates and height 2.5.
`plane_height`, `slope_x`, `slope_y` and `rounding_error` control the selected cut.
The plane is `z = plane_height + slope_x*x + slope_y*y`; defaults are 1.125,
0.25, -0.125 and 1e-6. Every original surface in `housing.faces` is targeted
with `min_count=max_count=32`. The gland target combines the extrusion’s
`top`, `bottom`, `outer_walls` and `hole_walls` roles with counts 1, 1, 5 and 3. No generated numeric IDs are needed.

Independent signed footprint moments of the housing minus its bore are
`A=2079/256`, `Mx=-297/1024`, `My=297/2048`. The protected gland has volume
1265/256. Initial whole-source volume is 12925/512. With the negative side capped,
whole-output volume is
`1265/256 + A*plane_height + Mx*slope_x + My*slope_y`:
229163/16384 at the defaults, and 279059/16384 after changing housing height to 3
and plane height to 1.5. Both planes stay below the housing top and above its
bottom everywhere. An ordinary section of the untrimmed housing has one outer
and one bore ring, eight corners each, physical area
`(2079/256)*sqrt(1 + slope_x^2 + slope_y^2)`, and ancestry only from housing walls.
The unselected gland contributes no section rings or source-face IDs.

In the initial mixed-component release, the same height-3 housing with the plane
at 1.25 kept the original mesh and returned a precision diagnostic. The largest
permitted local error at the reported vertex was 4.35641e-8, while binary32
publication required a 5.56310e-8 displacement. The full transaction left the
published geometry intact. Recorded edit controls (`benchmarks/overnight-modeling-2026-12-05/mixed-component-trim/pose-survey.json`, archived)

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/plane-trim-mixed/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="cut-housing")
    with client.prepare([{"command": "set_parameters", "values": {
        "height": 3, "plane_height": 1.5
    }}], request_id="raise", detail="compact") as pending:
        pending.commit()
```

To inspect the full source before clipping, define the frozen source program
instead and call `inspect_section` at its current revision with a 32-face
`housing.faces` target and the same authored plane. Its active program and the
gland remain unchanged; see [read-only sections](inspect-section.md).

## Preservation and rejection contract

Whole ordinary source validation, connected vertex fans and oriented manifold
checks apply before selection. Unselected components may be open or contain
ordinary ngons and named holes. The global source ceilings are 4,096 faces,
16,384 vertices, 32,768 edges and 8,192 actual physical triangles, including
polygon holes. Selected components still require at most 2,048 simple
triangle/quad faces and 2,048 physical triangles, complete closed components,
strict splitting by the plane and no selected source vertex exactly on it.
Partial selections, selected holes/ngons, coplanar facets and ambiguous sections
reject. The existing result limits remain in force.

The mixed path uses only selected geometry in its private exact solver and
retains the original global allocator. Unselected face/vertex/edge IDs and
records, stored winding and corner order, named hole storage, UV0, optional
UV1/RGBA, material, shading, seam/crease bits and edge endpoint order remain
exact. Ordinary validation rejects isolated vertices. Protected polygons are
not reconstructed; their actual physical triangles are used for checks.
`cut.untouched` names all original unselected faces, and existing protected face,
edge and vertex selections keep their identities. Full program regeneration may
rekey IDs; compare geometry and fields through a coordinate/station bijection
when checking that separate workflow.

A loose `max_rounding_error` cannot ignore a small protected feature. Exact
rational-to-f64 conversion and binary32 position publication still obey global
source/result feature and coordinate bounds, including protected physical
triangles. Intended rational cap contact checks include unselected polygons with
holes, and the merged published mesh independently passes ordinary contact,
orientation and manifold checks. Exact contact or crossing rejects; a real gap
may pass only after all other guards. A protected component entirely inside the
actual bore must not be treated as contact with the cap's filled area. The
four-million cap/section-pair ceiling counts pairs before bounding-box filtering,
including disjoint pairs. See [trim bounds](plane-trim.md#bounds-recovery-and-verification).

Previously supported sources containing only triangles/quads retain their
original solver route, outputs, diagnostics and quality policies. This admission
of unrelated polygon components does not extend selected clipping to them or
weaken position, contact, inset or attribute guards.

Run `python3 scripts/review_plane_trim_mixed.py --mode both --out NEW_DIRECTORY`
for the actual source identity, published/private section checks, selected/direct
routing, rich protected fields and original IDs, the two physical volume poses,
program regeneration, ordinary/embedded native reopening and unchanged replay.
It requires an actual adapter for GPU construction and writes a new directory.
The exact solver and publication validation run on the CPU; retain the report
before claiming candidate acceptance. No performance result is implied.
