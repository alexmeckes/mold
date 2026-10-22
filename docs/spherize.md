# Spherize and ellipsoid shaping

`spherize` radially projects explicitly selected vertices onto a sphere or an
axis-aligned ellipsoid and blends from their original positions. It preserves
mesh topology, IDs and attached fields. Optimization is paused.

Discover the current contract with
`{"command":"describe_operation","operation":"spherize"}`.
The direct input is 1..4096 distinct live `vertices`, finite `center`, three
positive finite `radii` for world X/Y/Z, and finite `strength` in `(0,1]`. Equal
radii produce a sphere. The center and radii are explicit; there is no implicit
fit, selection growth, or change to angular distribution.

## Projection and blending

For source `p`, center `c` and radii `r`, set `d=p-c` and
`L=sqrt((d.x/r.x)^2+(d.y/r.y)^2+(d.z/r.z)^2)`. The ellipsoid target is `c+d/L`.
The final position is evaluated simultaneously from the original source as
`p+strength*(target-p)`. The ray from the center is retained. Full strength lies
on the ellipsoid; partial strength generally lies between source and target.
Vertices within `1e-8` times their shortest incident source edge of the center
reject, because their radial direction is undefined or poorly conditioned.

The selected vertices may affect 1..1024 faces, each with 3..64 corners and no
holes. Ordinary polygons must remain planar within `2e-7` times local extent.
Triangulate affected polygons or author explicit quad diagonals before a shape
that would warp them. Existing explicit diagonals remain attached and the existing
fold validator must pass. Every affected old triangle must retain a strictly
positive old/new normal dot product, so the operation conservatively rejects
folds, inversions and some changes requiring different polygon triangulation.
Whole-source and full-candidate validation also checks topology, fields,
triangulation and spatial contacts, including remote components.

Sources are bounded to 4096 faces, 16384 vertices, 32768 edges and 16384 derived
triangles. Source, selection and affected-face budgets precede expensive source
validation. Targets and blending use f64; publication uses f32. Let the local
dimension be the smallest incident original/new edge length and meaningful
vertex motion. Final coordinate magnitude is at most `1e8` times that dimension
and rounding error is at most `2e-6` times it.

The largest absolute center coordinate, radius and source-minus-center coordinate
is also at most `1e8` times the same dimension. The amplified direction error scale
`max(radii)*max(abs(d))/min(radii)/L` obeys the same bound. These checks reject remote
frames and extreme anisotropy that could create an inaccurate local target through
cancellation. Motion at most `1e-12` times local edge length is arithmetic noise;
conditioning is checked using edge length before accepting such a no-op. Other
requested motion must survive f32 representation. A well-conditioned already-shaped
selection can succeed with no moved vertices. Failures leave the source unchanged.

## Fields, outputs and editable use

UV0, optional UV1, corner colors, material, shading, seam, crease and stored quad
diagonals remain exactly attached to their existing elements. Fields deform with
the mesh; they are not resampled in world space. Untouched positions remain
unchanged and no entities are created.

Face role `faces` contains affected source faces with self ancestry. Vertex role
`selected` contains all selected vertices; `moved` contains only changed represented
positions. With output prefix `shape`, document names include `shape.faces`,
`shape.vertices.selected` and `shape.vertices.moved`.

Named selection operations consume a vertex selection. Program edits use a
count-checked vertex `Target`; center components, radii and strength accept scalar
parameter expressions. Re-resolve targets during regeneration and prefer named
outputs or semantic queries to generated IDs. References are revision scoped;
clients must preserve u64 IDs losslessly. See the [agent guide](agent-guide.md) and
[program guide](parameterized-modeling.md).

Run [spherize.jsonl](examples/spherize.jsonl) in a fresh session:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/spherize.jsonl
```

The focused [geometry tests](../crates/mesh-model/tests/spherize.rs) independently
check sphere/ellipsoid equations, radial targets and interpolation, preservation
of attached fields, explicit diagonal behavior and atomic rejection.
