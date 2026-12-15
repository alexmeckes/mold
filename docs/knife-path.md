# Surface-space knife paths

`knife_path` splits ordinary polygons along a finite surface-space polyline. It is
available as a direct operation, a named face selection operation and a program edit
whose point coordinates may use scalar parameter expressions. It preserves face-local
material, shading, UV0, UV1 and RGBA charts. It does not project from a camera or infer
a path across a folded surface.

Fetch its current contract with `describe_operation` and run the
[semantic program example](examples/knife-path.jsonl) from the workspace root:

```sh
cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/knife-path.jsonl
```

Select 1–128 unique live faces and supply 2–65 finite world-space `[x,y,z]` points.
Every segment must lie continuously on exactly one selected surface at each interior
point. A segment can cross multiple coplanar faces, and the path can bend inside a
face or visit a face repeatedly. Concave source polygons, nonconvex paths, and
polygons with holes are supported. A noncoplanar crossing needs an explicit path
point on the shared edge so each adjacent segment lies on its respective face.

An open path begins and ends in the interiors of boundary edges of the selected
patch. Repeat the first point as the last point to define a closed path of at least
three segments. A closed path contained in one face produces an inner face and a
surrounding face with a named hole. Existing hole names survive when their complete
boundary survives; generated hole boundaries receive `knife_hole_N` names.

The path must be simple. Boundary overlaps, contacts with existing vertices,
self-crossings, tangencies, reversals, zero-length segments, dangling interior
endpoints and ambiguous surface coverage reject atomically. Explicit warped quads
are unsupported both in the selected patch and in neighbors requiring boundary
conformation. The planner does not snap near-miss inputs onto the surface. Plane
residuals are limited to `1e-8` times the local face scale, and numerical clearance
and dimension-relative f32 placement checks reject poorly resolved cells. The latter
conservatively compare coordinate magnitude times f32 epsilon with `2e-6` times each
incident edge length; large world offsets or very short edges may be rejected.

Each crossing of an original edge creates one shared vertex. All incident polygons,
including unselected neighbors, receive that boundary sample in their own corner
charts. Descendant boundary edges inherit their original seam and crease values.
New cut edges have the default edge policy; independent face charts remain separate
on either side of an existing seam. Retained corners keep their exact source sample
bit patterns. Newly inserted boundary samples interpolate the incident face's edge
corners, while cut-face interior samples evaluate that face's affine chart. Every
affected face, including a conformed unselected neighbor, must have affine UV0 and
any authored UV1/color channel: boundary insertion can change its interior triangulation.
Bounded affine transfer audits reject field bends or ill-conditioned interpolation.
Face charts and materials may differ between incident faces.

Sources are limited to 4,096 faces, 16,384 vertices and 16,384 derived triangles.
A path may create at most 1,024 face pieces and 1,024 inserted vertices. Private
candidates are limited to 8,192 faces, 32,768 vertices and 32,768 triangles, with
3–64 corners per ring and at most 16 holes per output face. Complete source and
candidate validation precede publication. Errors leave document state and revision
unchanged, including a failure late in a composite transaction.

Output roles are `faces` for all changed polygons, `cut_faces` for newly created
children, `vertices.inserted` for fresh path samples and `edges.cut` for path edges.
Every child records its originating face; conformed neighbors retain self provenance.
Use these outputs or count-checked program targets instead of retaining generated
numeric IDs. See the [agent guide](agent-guide.md) for revision and recovery rules.

CPU topology planning and CPU validation surround the selected reference or GPU recipe
executor. GPU execution does not move the knife tracing algorithm onto the GPU.

## Exact existing vertices and ordered connections

Choose `knife_vertex_path` explicitly to allow exact existing source vertices as
endpoints or transverse crossings. `knife_path` keeps its historical rejection of
vertex contacts so retained checkpoints replay with the same contract. Both operate
on ordinary planar polygons; neither is an ordinary command for a precise session.

`knife_vertex_path` has the same face/point envelope as `knife_path`. A coordinate
must exactly equal the represented source vertex to reuse it. Near misses are not
snapped, rounded or welded. A path may pass through an existing shared vertex even
when that vertex was not authored as a polyline control. An existing vertex may be
an open endpoint within the selected domain; a newly inserted open endpoint still
must lie on its perimeter. Disconnected coincident source vertices, ambiguous face
fans, tangent contacts, reversals, overlaps and unsupported surface coverage reject.
A path turning across a noncoplanar edge still needs an explicit control there.
The selected face domain bounds traversal; the operation does not search for a path
through arbitrary unselected faces.

Use `connect_vertex_path` when the intended route is an ordered list of existing
vertices. It traces straight surface-space segments between those exact vertices,
with the same topology, affine-field, resource and ambiguity checks as
`knife_vertex_path`; it does not find a shortest path. Repeat the first vertex at
the end to close the path. Other repeated vertex IDs reject. The three interfaces
carry different vertex addresses:

| Interface | Ordered `vertices` field |
| --- | --- |
| Direct `Operation::ConnectVertexPath` | Live `VertexId` values; `faces` supplies the domain |
| `SelectionOperation::ConnectVertexPath` | Names of selections, each containing exactly one vertex; the primary selection supplies faces |
| Program `Edit::ConnectVertexPath` | Semantic `Target` values, each `entity_kind:"vertex"` with `min_count:1,max_count:1`; the edit target supplies 1–128 faces |

Every ordered vertex target is independently resolved and count-checked on each
regeneration. A single selection containing several vertices does not define an
order. Use `describe_operation` for each envelope and run the
[semantic example](examples/connect-vertex-path.jsonl):

```sh
cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/connect-vertex-path.jsonl
```

Existing IDs and positions remain exact. Face-local affine UV0/UV1/RGBA fields,
material, shading, seam/crease policies and source-face ancestry follow the knife
contract above. `vertices.reused` lists exact retained vertices when nonempty;
`vertices.inserted` lists only newly allocated samples. Other face and edge roles
remain the same. Discover these roles again after regeneration. These two explicit
operations require ordinary native capability `vertex_path_modeling_v1`, including
retained program bodies, history and replay branches; they are separate from
precise feature stacks and precise native capabilities.
