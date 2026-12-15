# Derive a detached mating plate from a live section

`extrude_section` reads one transverse section of selected ordinary components
and adds a closed solid from that section's world-space rim and holes. It keeps
the source intact. An ordinary program retains the source target, plane, signed
offset and thickness, so parameter edits recompute the plate without a copied
profile, second authored program or manual world placement.

Discover its direct, selection and program forms:

```json
{"command":"describe_operation","operation":"extrude_section","detail":"full"}
```

The [editable tapered port](examples/extrude-section/program.json) has rectangular
outer and bore rings that vary along a slanted housing. Its section plane is
`z = plane_height + 3*x/4`; normal `[-3/4,0,1]` has unit direction
`[-3/5,0,4/5]`. The retained source is addressed by `port.faces`, with
`min_count=max_count=16`. The new `spacer` keeps that dependency and adds its
geometry along the normal, starting at offset 25/4 with thickness 5/16.

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/extrude-section/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="mating-plate")
    with client.prepare([{"command": "set_parameters", "values": {"plane_height": 1.5}}],
                        request_id="new-section", detail="compact") as pending:
        pending.commit()
    # Re-evaluate the same retained section after changing the source itself.
    client.apply([{"command": "set_parameters", "values": {"source_height": 4}}],
                 request_id="taller-source")
```

Use [inspect_section](inspect-section.md) when you want a read-only profile.
The [frozen source](examples/extrude-section/frozen-source.program.json) and
[two retained manual-workaround cases](examples/extrude-section/legacy-manual-spacers.json)
record the earlier boundary on reference and actual GPU executors: callers read
a section, copied its world rings into a second program and authored the normal
placement themselves. The records establish those source dimensions and physical
spacers, not acceptance of the new operation.

## Plane and placement controls

The direct operation is `ExtrudeSection {faces, params}` with
`params: {plane: {origin, normal}, start_offset, thickness, material,
coordinate_bound, max_rounding_error}`. Selection edits supply their face set;
program edits supply a count-checked primary face `Target`. All ten Scalar leaves
(the plane's six components and four distance/bound controls) evaluate once in
f64. The normal must be finite and nonzero; offsets are in world units along its
unit direction. `start_offset` is signed; `thickness` is strictly positive.

For a world section point `p` and unit plane normal `n`, final layer targets are
`p+n*start_offset` and `p+n*(start_offset+thickness)`. They come from the world f64
report, without narrowing the section to a local f32 sketch. `coordinate_bound`
is a required positive finite absolute limit for final world target components.
`max_rounding_error` is required finite and nonnegative; each published binary32
position coordinate must meet it against its final authored f64 world target.
The section solver retains its source-feature-relative 1e-12 world/report
conversion and frame guards. New position conversion uses this explicit absolute
caller bound; coordinate, orientation, layer-order, projected-bore and ordinary
publication checks apply separately. A loose allowance cannot authorize
collapse, reversed walls, contact or lost bore clearance.

The added solid must have a conservative detachment certificate against **all
used source vertices**, including unselected components. At least one of the
world X/Y/Z axes or the section-plane normal must give strictly disjoint
projection intervals. The certificate is required for both intended world f64
targets and actual published f32 positions, with no epsilon. Exact contact,
embedded solids and overlaps reject; a positive f64 gap that rounds to contact
also rejects. Some otherwise disjoint shapes reject because these four interval
directions do not certify them. This is a supported-domain restriction, not an
exact general disjoint-solid oracle.

The fixture's far offset passes the normal certificate. A nearer oblique offset
5/4 at plane height 1/2 has overlapping X/Y/Z intervals but a strict normal gap;
it must also pass. The separate X-only control uses source height 12, plane
height 15/4 and offset 25/4: only X separates, by 1/16, while normal intervals
overlap. These are distinct controls with their own authored dimensions.
Negative start offsets are supported when both certificates and all geometry
guards pass.

## Supported section, fields and output roles

The source uses the ordinary [section domain](inspect-section.md#supported-geometry-and-bounds):
whole-source ordinary validation and oriented manifold fans, at most 4,096 faces,
16,384 vertices, 32,768 edges and 8,192 actual physical triangles including
unselected holes. Selected components must be complete closed simple
triangle/quad surfaces, at most 2,048 faces and 2,048 physical triangles, each
strictly split away from source vertices. Exactly one output section region is
required. A partial target, missed component, selected ngon/holed face, coplanar
or ambiguous section, or multiple regions rejects. The region may contain up
to 16 holes; each rim has 3–64 corners and all rims together have at most 64.
Unrelated ordinary ngons and holes stay intact.

Source preflight rejects isolated vertices. All supported source vertices, faces,
edge records and optional corner fields retain their original IDs and bits, including signed zero, stored edge endpoint order and
declared or omitted quad diagonals. Existing names stay on source entities; generated surfaces do not fan out old
source names. Full program regeneration may rekey IDs while preserving geometry
and fields through the retained definition.

New faces are Flat, use the requested material and have no UV1 or RGBA.
UV0 caps use the section profile bounds: with `S=max(width,height)`, top is
`((x-xmin)/S,(y-ymin)/S)` and bottom is
`((xmax-x)/S,(y-ymin)/S)`. Both fit uniformly in the same occupied unit-tile
rectangle. Reflecting bottom U keeps its UV triangle orientation positive.
Each rim independently uses a wall strip: U is cumulative world-ring distance
divided by that rim's perimeter, and V runs from 0 on bottom to 1 on top.
The closing edge uses U=1 at the start station, while the first edge uses U=0.
These charts may intentionally overlap and do not share a common texel density;
they are not an atlas pack. Source fields are not transferred onto the plate.

All cap/wall rim edges and one vertical wrap edge per rim are seams. Internal
cap diagonals and other vertical joins are not seams; generated crease is zero.
For the eight-corner annulus, 18 of the 40 new edges are seams. Every generated
physical UV triangle must retain strictly positive area after f32 publication,
otherwise construction rejects. Position rounding allowance does not relax that
field guard. Caps are triangles. Each rim edge creates one logical wall quad
with an explicit `zero_two` physical diagonal; it does not rely on undeclared-quad
fallback.

Canonical face roles are `faces`, `bottom`, `top`, `walls`, `outer_walls`,
`hole_0`, `hole_1`, …, `section_sources` and `untouched`. Hole indices follow stable section report
order. `bottom` is the start-offset layer and `top` the
start-offset-plus-thickness layer, including for negative start offsets.
`hole_i` contains that hole's wall quads. `section_sources` contains exactly
the original faces listed by the section report's `region.source_faces` (eight
on this fixture). It remains selectable after baking and does not attach old
surface names to generated faces. `untouched` contains every previous source face. In the four-corner rim and four-corner bore example, role counts
are bottom 8, top 8, walls 8, outer_walls 4, hole_0 4 and faces 24. The new
body has 16 vertices and 32 physical triangles; source plus body has 32 vertices,
72 edges, 40 logical faces and 64 physical triangles in two closed components.

At most 128 new vertices, 410 edges, 252 logical faces and 316 physical triangles
are created. Final bounds remain 32,768 vertices, 49,152 edges, 16,384 faces and
32,768 physical triangles. Existing exact section arithmetic/work and ordinary
contact/precision limits apply; no inset or other modeling guard is weakened.

## Independent physical expectations and recovery

At source height 2, let `t=plane_height/2`. The outer half-extents are
`x=2-t`, `y=1-t/4`; bore half-extents are `u=5/8-t/4`, `v=3/8-t/8`.
The actual plane area is `4*(x*y-u*v)*5/4`, and added volume is that area times
thickness. Source volume is 451/48. At plane heights 1/2 and 3/2, the frozen
areas are 3705/512 and 2285/512, and added volumes are 18525/8192 and
11425/8192. Changing source height to 4 uses `t=plane_height/4` and doubles the
source volume; the section and plate recompute from the changed source.

The fixture declares zero rounding error: its Pythagorean plane direction,
dimensions and offsets yield exactly representable final targets. Separate
[retained shape controls](examples/extrude-section/retained-shape-controls.json)
record earlier independent expected geometry for normal-only separation,
negative offsets, embedded/touching cases and binary64/f32 gap boundaries.
Their `oracle_only` label explicitly excludes new candidate acceptance.

Prepare/commit/discard, replay, undo/redo and native reopening retain the
associative definition. Retained uses require `extrude_section_v1`, including
nested bodies/booleans, complete history, abandoned requests and embedded parts.
Ordinary saves use the standard full current capability prefix; historical
prefix migration consults the retained-use guard. Asset outer capability lists
require the new flag conditionally when an embedded retained use exists.
No native schema version changes. Earlier readers reject saved new behavior.

Run `python3 scripts/review_extrude_section.py --mode both --old-reader OLD_CLI
--out NEW_DIRECTORY` to retain source identities, actual world rim/layer points,
normal/axis certificates, independent volumes, material-band and bore rays,
positive UV triangles, uniform cap charts, rim strips and exact seam placement,
parameter regeneration, rollback, private previews, replay and ordinary/asset
native reopening. GPU mode requires a real adapter and has no fallback. Section
planning and validation are CPU work; the driver records the configured geometry
executor and makes no performance claim.
