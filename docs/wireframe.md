# Connected planar wireframe struts

`wireframe` replaces a complete planar surface component with a closed grille: one
mitered aperture per source face, connected bars along shared edges and a complete
outer perimeter. Each side of a shared edge contributes half the requested physical
`width`; an exterior boundary contributes the full `width` inward. The original
outer silhouette stays fixed. Junctions share vertices and edges across face strips.
They are part of one manifold solid, including four-way grid intersections.

`thickness` is centered about the source plane: front is `+thickness/2` along its
normal, back is `-thickness/2`. Both dimensions must be finite and positive. Width
must leave every aperture nonempty without a reversed or collapsed edge. On a 2×2
sheet subdivided into four unit cells, `width:0.2` produces four 0.7×0.7 apertures,
0.2-wide internal bars and a 0.2-wide perimeter. At `thickness:0.3`, the signed
volume is `(4 - 4*0.7*0.7)*0.3 = 0.612`.

## Inputs and supported topology

The direct model input is:

```json
{"kind":"wireframe","parameters":{"faces":[5],"width":0.2,"thickness":0.1}}
```

The illustrative face ID requires a compatible current mesh. Prefer a named face
selection or a count-checked [program target](parameterized-modeling.md). A document
selection operation uses `{"kind":"wireframe","width":0.2,"thickness":0.1}`;
a program edit uses that shape and accepts scalar parameter references for both
dimensions. See the [runnable program example](examples/wireframe.jsonl).

The first implementation requires one edge-connected, consistently oriented,
manifold, coplanar complete surface component. Every selected face must be an
ordinary strictly convex polygon with 3–64 corners, no stored quad diagonal and no
holes. Triangles, quads and convex n-gons may be mixed. Boundary loops may contain
collinear vertices where adjacent grid cells meet. Individual face corners must
remain strictly convex and numerically conditioned. A planar region with existing
boundary loops can retain those loops as its exterior walls.

An unselected face cannot share any selected vertex. Separate unselected components
are retained exactly, and the complete candidate is checked for contact with them.
Selecting a patch of a solid body, a bent cage, concave faces, nonmanifold fans or
disconnected selected components rejects atomically. This operation does not
Boolean-union separate beam boxes or round junctions.

## Bounds and precision

Selection is limited to 1–512 distinct faces and 2048 total selected corners. Source
limits are 4096 faces, 16384 vertices and 32768 edges. A conservative source-derived-triangle
count plus eight times the selected corner count must not exceed 16384. These
bounds precede geometric validation and generated allocation. At most four faces
per selected corner are generated, giving an 8192 generated-face bound.

Planning uses f64 and publication uses represented f32 coordinates. The feature
scale is the minimum source edge length, half-width, half-thickness and generated
aperture edge length. Each generated coordinate must have magnitude at most
`1e8 * feature` and rounding error at most `2e-6 * feature`. Common-plane and offset
residuals are checked relative to that feature; collapsed or reversed apertures,
self-intersections and collisions with retained components reject. Thin features
far from the origin can therefore reject even when the source itself is valid.
Miter displacement is bounded to 10000 times width. Corners with nearly singular
normal intersections and source triangles with area-to-edge-squared ratio at most
`1e-10` reject. Corner interpolation reconstructs the requested sample to within
`2e-6 * feature`.

## Attributes and named outputs

Each generated face has one deterministic originating source face. Source material
and shading are copied. Front/back UV0, optional UV1 and optional colors are sampled
at the original and aperture corners in the source face's deterministic piecewise
affine triangulation. Back corner order reverses with its winding. This preserves
the sampled corners; retriangulation does not promise an identical field everywhere
inside a face. Adjacent source charts remain separate and are never averaged.
Optional-channel presence follows each owner independently.

Walls receive independent unit-square UV0 charts and matching UV1 charts when the
owner has UV1. Wall colors repeat their boundary endpoint samples through thickness.
All wall edges are seams. Original edge seam/crease values are copied to their
front/back descendants; the perimeter also receives wall seams. Unrelated fields
and edge metadata remain unchanged.

Face roles are `front`, `back`, `outer_walls`, `aperture_walls`, `walls` and
`wireframe` (all generated faces). Each source also publishes `source_N.front`,
`source_N.back` and `source_N.aperture_walls`, ordered by current source FaceId.
These indices and all generated IDs are revision scoped. Edge roles
`outer_perimeter` and `apertures` include both front and back boundary edges.
Vertex roles `front` and `back` include the shared grid roots and aperture corners.
Document edge/vertex output names add `edges.`/`vertices.` as described in the
[agent guide](agent-guide.md). Front/back roles mean the source normal direction,
not an absolute world axis.

Topology planning and attribute transfer execute on the CPU. Geometry recipes use
the configured executor, and the candidate undergoes CPU publication validation.
`run --reference` explicitly chooses the CPU diagnostic executor; it is not GPU
validation. The source remains unchanged on every rejection.
