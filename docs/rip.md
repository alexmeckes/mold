# Local edge and vertex rip

`rip_edges` and `rip_vertices` separate existing face fans by duplicating selected
corners on an explicitly chosen side and offsetting those duplicates. Existing face
IDs and face counts remain unchanged. They do not duplicate an entire region, add
side walls, cap the opening, or keep a ripped closed solid watertight.

Both operations have direct, named selection and editable program interfaces. Discover
their schemas with `describe_operation` and run the
[count-checked panel example](examples/rip.jsonl) from the workspace root:

```sh
cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/rip.jsonl
```

The primary selection contains edges or vertices. A direct operation also supplies
`side_faces: [FaceId, ...]` and `offset: [x,y,z]`. A selection operation uses
`side_faces: "$named_face_selection"`; a program edit uses a separate count-checked
face `Target` and scalar expressions for `offset`. Both program targets resolve again
on regeneration. Secondary target dependencies must refer to earlier steps, just like
the primary target; missing, forward and circular references reject before publication.

`side_faces` contains 1–256 unique faces forming one edge-connected patch. At every
vertex being duplicated, those faces must identify one nonempty proper connected
incident fan, and the faces retaining the old vertex must also form one connected fan.
The whole source and result must have consistently oriented manifold edges and
connected vertex fans. A surface-boundary vertex has exactly two boundary edges.
Splits that leave a pinched or disconnected fan at a terminating neighbor reject.

`rip_edges` accepts 1–256 unique interior edges forming one simple chain or closed
loop. Interior chain vertices split. A chain endpoint already on a mesh boundary also
splits; an endpoint inside the surface stays shared so the slit can terminate there.
Every requested edge must actually separate, and the supplied side fan must create
exactly those tears. A single fully interior edge has no displaced vertex and rejects.
Additional unrequested tear boundaries, branches and disconnected chains reject.
A closed loop can detach an existing patch while keeping its original faces.

`rip_vertices` accepts 1–256 unique live polygon vertices and duplicates exactly those
vertices. The boundary between their selected and retained fans defines the intended
incident tears. Their neighboring vertices stay shared, provided the result remains
manifold. For example, splitting one interior grid vertex toward a chosen incident
face can open a local corner slit when the terminating neighbors also have valid fans.

The offset must be finite and nonzero. Only duplicate vertices move; old vertices and
unaffected faces keep their IDs and positions. Ordinary polygons must remain planar.
For a partial offset that warps a quad, triangulate it first or author an explicit quad
diagonal beforehand. Existing explicit diagonals are preserved. Collapsed or inverted
source triangles and intersections anywhere in the candidate reject atomically.

Every face keeps its exact corner UV0, optional UV1 and color samples, material,
shading, hole names and ring ordering. No chart averaging or affine field restriction
is needed because corner associations do not change. Rewired edge descendants inherit
both seam and crease settings, including both sides of the opened boundary. Existing
edge IDs survive wherever their original endpoint pair survives.

Sources are bounded by 4,096 faces, 16,384 vertices, 32,768 edges and 16,384 derived
triangles. New positions are evaluated in f64 and audited after f32 representation.
The feature scale is the minimum of offset length and source/result incident edge
lengths: coordinate magnitudes must be at most `1e8` times that scale and conversion
residuals at most `2e-6` times that scale. Offsets that disappear in f32 reject. The
complete source and private candidate are validated before publication.

The `faces` role names edited existing faces, each with self provenance.
`vertices.duplicated` and `vertices.retained` pair fresh vertices with their original
vertices in ascending original-ID order. `edges.ripped` names moved tear boundaries;
`edges.retained` names the corresponding original-side boundaries; `edges.descendants`
names every surviving descendant of rewired source edges, including retained tear
boundaries. Removed edge IDs are not published as live outputs. Use roles or semantic
program targets instead of persisting generated IDs; see the
[agent guide](agent-guide.md) for revisions, previews and recovery.

CPU planning and CPU validation surround the configured reference or GPU recipe
executor. No GPU topology or performance claim is implied.
