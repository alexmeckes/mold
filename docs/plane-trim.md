# Trim attributed ordinary components with a plane

`plane_trim` clips selected closed components using an authored f64 plane while
retaining their physical triangle fields. It supports declared quad diagonals,
varying UV1 and corner colors inside ordinary editable programs. The output is
ordinary binary32 geometry with an explicit conversion-error bound.

Discover the direct, selection and program forms:

```json
{"command":"describe_operation","operation":"plane_trim","detail":"full"}
```

The [editable through-port housing](examples/plane-trim/program.json) is a
chamfered enclosure with one rectangular bore. Its source has 34 vertices, 37
triangle/quad faces and 68 physical triangles, including 31 declared quad
diagonals. Every source face has varying world-XY UV1 and constant RGBA. The
plane is `z = plane_height + slope_x*x + slope_y*y`; the example keeps the
negative side and caps the section.

At source height 2 and plane height 1, the expected capped result has 51 vertices,
146 edges, 95 faces and 102 physical triangles. Its 34 cap triangles form an
annular section around the bore, and seven wholly uncut source quads retain their
declarations. The footprint area is 59/8; its first moments are -11/48 and 5/48.
Independent volume is therefore
`(59/8)*plane_height + (-11/48)*slope_x + (5/48)*slope_y`:
5647/768 at baseline. Changing source height to 2.5 and plane height to 1.25 gives
7063/768, with the source still extending above the whole plane.

Run the [JSONL example](examples/plane-trim/example.jsonl), or use the existing SDK:

```python
import json
from pathlib import Path
from mesh_kernel import Client

program = json.loads(Path("docs/examples/plane-trim/program.json").read_text())
with Client("target/release/mesh-cli", reference=True) as client:
    client.apply([{"command": "define_program", "program": program}], request_id="housing")
    with client.prepare([{"command": "set_parameters", "values": {
        "height": 2.5, "plane_height": 1.25
    }}], request_id="raise", detail="compact") as pending:
        pending.commit()
```

## Controls and supported source

The direct operation takes `faces` and
`params: {plane: {origin, normal}, keep, cap, material, max_rounding_error}`.
A selection edit uses its primary face selection and the same f64 params. A
program edit uses a count-checked primary face `Target`; the seven Scalar leaves
(origin three, normal three and error one) each evaluate once in f64. Plane
controls are not normalized or narrowed to f32. The normal must be finite and
nonzero; `keep` is `positive` or `negative`, and `cap` is explicit.

Only selected components require simple triangle/quad faces without holes or
ngons. The whole source must pass ordinary validation and be an oriented manifold
with connected vertex fans. Unrelated unselected components may contain ordinary
ngons and named face holes, and may remain open. Their original vertices, edge
records (including endpoint order), faces, hole storage and optional fields are
retained exactly. The ordinary source validator rejects isolated vertices. Protected polygons
are not rebuilt or triangulated into output records. Their actual physical
triangles still constrain global feature/precision and intended-cap/published
contact checks. See the [mixed housing and holed gland](plane-trim-mixed.md).
Each selected face-connected component must be complete, closed, oriented and
genuinely crossed by the plane. Partial/open selections, a missed selected
component, exact selected-source vertex contact, coplanar facets and ambiguous
section topology reject. `cap: false` leaves the trimmed section open.

The operation freezes each ordinary quad's actual physical triangles in a private
working source. A surviving uncut face keeps its original logical record,
including an omitted diagonal. Clipped descendants become triangles and
interpolate that physical source triangle's own UV0, optional UV1/RGBA, material
and shading. Generated fields retain the shared kernel's f32 interpolation/conversion policy;
max_rounding_error applies to position coordinates. The preserved domain is the
represented polygon mesh.

## Conversion, fields and named targets

`max_rounding_error` is a required finite nonnegative absolute distance in model
units. Each immutable rational intersection rounds to the nearest finite
binary32 value, with ties to even. Every coordinate's exact rational error must
be at most this authored f64 bound. The error norm is L-infinity,
`max_axis |published - exact|`. A bound of zero permits only exactly
representable targets. Source/result feature-relative error (2e-6), coordinate
range (1e8), orientation, topology and full contact checks apply independently.
Intended exact rational cap geometry is checked against unselected physical
triangles before publication, including point, edge, transverse and coplanar
contacts while respecting cap holes. The published rounded mesh also passes
the ordinary contact checks. An error allowance cannot authorize contact in
either geometry.

The example declares 1e-7. Its nondyadic targets reject at zero error. The
near-tangent case `z+x=next_down(4)` with source height 2 has distinct exact
intersections that cannot survive binary32 publication. Conditioning, feature,
conversion or topology checks may reject it before the final collapse check. That plane remains
authored f64 even though converting its offset to f32 would produce 4. An error
allowance cannot authorize that collapse or turn it into an unchanged result.

Surviving source coordinates, wholly uncut face records and whole retained edge
records preserve IDs and bits, including signed zero. Unselected geometry stays
intact. Cut descendants retain their own parent corner fields. Cap faces use the
requested material, Flat shading and independent unit-triangle UV0; when boundary
UV1 is present, the cap receives that unit chart in UV1 too. Boundary channel
presence must be consistent, and incoming/outgoing RGBA must be unambiguous.
Generated cap charts own seams; shortened original-edge descendants inherit their
source seam/crease policy.

Existing face names follow only proven source-surface descendants. An uncut face
name stays on its original ID; a cut face may fan out to several non-cap
single-parent fragments. Generated caps never inherit an old surface name.
A removed face with no surviving surface loses that reference. For this fixture,
`housing.faces` names the 61 surviving source-surface faces after the trim;
`trim.faces` names all 95 selected-result faces including caps.

An unchanged annotated edge maps only to itself. A cut edge name follows a retained
portion only when the plan proves the original kept endpoint, exact edge/plane
intersection, audited rounded endpoint and incident source-owner lineage.
Removed unselected edges never remap by position. Names of old vertices retain
surviving IDs and prune retired ones. No nearest or tolerance-based name matching
is used, including on protected components. Count-check every downstream target
after a face name expands.

Face roles are `faces`, `positive`, `negative`, `caps`, `walls` and `untouched`.
The selected side contains the selected result, the opposite side is empty,
`caps` is a subset, and `walls` is empty for a plane trim. `untouched` names
unselected surviving faces. Generic `vertices.created`, `vertices.border` and
`edges.boundary` roles remain available. Use `trim.caps` to address the new lid.

## Bounds, recovery and verification

Whole-source limits are 4,096 faces, 16,384 vertices, 32,768 edges and 8,192
actual physical triangles, including unselected polygon holes. A valid n-corner
face with h holes contributes n+2h-2 physical triangles. The selected set remains
bounded to 2,048 simple triangle/quad faces and 2,048 physical triangles.
Shared clipping bounds remain four million exact-work steps, 4,096-bit rationals,
64 section loops, and 8,192 emitted selected faces/position recipes. Final output
is bounded to 16,384 faces, 32,768 vertices, 49,152 edges and 32,768 physical
triangles, with existing publication/contact checks. Named edge transfer has a
separate four-million candidate-pair proof budget. The intended-cap contact
audit has its own four-million exact cap/section-pair bound before exact bounding-box
filtering. Even disjoint pairs count toward the limit. Its arithmetic has the same
4,096-bit bound.

Prepare/discard/commit, replay, undo/redo and ordinary/asset reopening retain the
definition. `plane_trim_v1` gates retained uses, including nested bodies/booleans,
history, abandoned requests and embedded documents. Earlier readers reject the
retained feature. This is an ordinary operation; precise sessions and the legacy
f32 `plane_cut` keep their existing envelopes and policies.

The [legacy plane request](examples/plane-trim/legacy-plane-cut.jsonl) rejects this
attributed source; its declared-only counterpart rejects quad surfaces.
The [triangulate-plus-Boolean workaround](examples/plane-trim/legacy-boolean.jsonl)
rejects varying UV1. Plain Scalar plane trimming already exists; this operation
adds the bounded selected, physical-triangle attribute-preserving route.

Run `scripts/review_plane_trim.py --mode both --old-reader OLD_CLI
--out NEW_DIRECTORY` for independent rational intersection/error matching,
footprint moments, actual physical f32 volume, UV1/RGBA checks, retained records
and named descendants, private previews, rollback, replay, and ordinary/asset
reopening. Geometry target checks use the fixture's declared physical triangles.
The guide claims no new runtime result; retain the actual report.

Exact clipping, topology and validation run on the CPU. Published positions are
literal binary32 targets. GPU-configured acceptance includes ordinary source
construction and does not establish GPU clipping or a performance benefit.
GPU mode requires an actual adapter and has no reference fallback.

### Thin cap triangles at the conversion limit

A capped cut can produce a very thin triangle even when its section vertices are well separated. If that connectivity provably fails the local conversion limit, the ordinary constructor can reuse the other side's triangulation of the same section rings. This keeps the authored plane and exact intersections fixed. The alternative must pass the same local precision, topology, field and contact checks within the cut's existing work budget. An asymmetric housing with a through-port now publishes both halves on reference and Metal. Its positive half has volume 11.507141053 against 11.507141113 expected. [Physical and contact measurements](../benchmarks/overnight-modeling-2026-12-05/README.md#both-sides-of-the-flat-ended-ported-housing)
