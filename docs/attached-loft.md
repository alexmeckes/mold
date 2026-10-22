# Attached multi-section loft

`attached_loft` connects two existing, disjoint, equal-count open boundary loops
through 2..8 explicitly authored guide cross-sections. Endpoints reuse source
vertices and edges exactly. Each guide is an ordered array of world-space points,
not a selection of existing mesh vertices or incident mesh rings. This creates an
attached skin suitable for an elbow armor transition with independently authored
intermediate profiles.

Discover the exact public shape with
`{"command":"describe_operation","operation":"attached_loft"}`. Direct operations
supply `first`, `second` edge IDs and `params`; selection operations consume the
first edge selection and name a separate second edge selection; program edits
consume a count-checked first target and a separate `second` target. Parameters
contain `first_anchor`, `second_anchor`, positive `anchor_tolerance`, `sections`
(each with `points`) and `segments_per_span`.

Both loops have 3..64 edges, one incident face per edge and consistent winding.
Each anchor uniquely identifies the nearest selected vertex within tolerance.
Starting from its anchor, the first loop follows its incident face winding; the
second follows the reverse incident winding. Guide point index `i` corresponds to
endpoint vertex `i` in those orders. Every guide has exactly that many points.
Endpoint loops are implicit and must not be repeated in `sections`.

For each corresponding vertex, the complete sequence is endpoint, authored
sections, endpoint. Uniform Catmull-Rom interpolation traverses every section.
The first and last controls are repeated for endpoint tangents. There are
1..16 equal subdivisions per span and at most 144 total intervals. A guide is a
geometric interpolation knot; a newly allocated sample ring at that knot is not
welded to unrelated existing geometry. Cubic interpolation can overshoot. The
operation rejects collapsed samples, invalid warped quads and intersections.

For local span parameter `t`, positions use
`p1 + 0.5*(t*(p2-p0) + t²*(2p0-5p1+4p2-p3) + t³*(-p0+3p1-3p2+p3))`.
All computation and final triangle altitude audits use original f64 operands;
f32 error must stay within `2e-6` of the smallest sampled edge/rail/triangle altitude,
and original guide/source operands within `1e8` times that feature. Bounds precede
source validation: 4096 source faces, 16384 vertices, 32768 edges and 16384 source
triangles; final totals at most 16384 faces and 65536 vertices.

Existing fields and IDs are exact. New faces inherit material and shading from
the first endpoint owner; each new quad gets a deterministic unit UV0 chart and
an explicit valid quad diagonal. Corresponding endpoint owners require matching
UV1/color presence. If present, generated UV1 matches UV0 and colors interpolate
endpoint edge colors by the complete loft's uniform span parameter. New edges are
seams; generated circumferential creases use the maximum corresponding endpoint
crease. Ancestry includes both corresponding endpoint owners. Full topology and
spatial validation precede publication.

Face roles `faces` and `loft` contain the generated quads. Vertex roles `first` and
`second` identify reused endpoints; `inserted` contains all generated vertices;
`ring_i` identifies each intermediate ring. Edge roles `first` and `second` identify
reused endpoint edges. References are revision scoped and require lossless u64.

The [editable example](examples/attached-loft.jsonl) changes intermediate width
through a parameter and regenerates the loft. Run it with the explicit reference
executor:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/attached-loft.jsonl
```

[Focused tests](../crates/mesh-model/tests/attached_loft.rs) cover an independent
cubic midpoint, guide interpolation, closed incidence, exact endpoint/source
retention, fields, ancestry and rejection. See [agent guide](agent-guide.md).
