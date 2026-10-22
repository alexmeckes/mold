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
