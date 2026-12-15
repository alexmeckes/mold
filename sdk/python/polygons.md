# Indexed polygons and local native edits

`mesh_polygon` accepts procedural point arrays and zero-based polygon rings, then
uses the Rust OBJ importer to create an ordinary editable document. This is a
small geometry-only counterpart to `Mesh.from_pydata`: no external geometry
engine, implicit weld, winding repair or automatic triangulation is used.

Run from the workspace root with `PYTHONPATH=sdk/python`, using an existing
`target/release/mesh-cli`. Choose the executor explicitly; this example uses CPU
reference execution. Create a fresh directory under ignored `artifacts/local/`:

```python
from pathlib import Path
import tempfile
from mesh_kernel import Client, KernelError
from mesh_polygon import IndexedMesh, PolygonDocument, vertex_bounds

Path("artifacts/local").mkdir(parents=True, exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="polygon-", dir="artifacts/local"))
points = [(0, 0, 0), (1, 0, 0), (2, 0, 0),
          (0, 1, 0), (1, 1, 0), (2, 1, 0)]
faces = [(0, 1, 4, 3), (1, 2, 5, 4)]

with Client("target/release/mesh-cli", reference=True) as client:
    mesh = PolygonDocument(client)
    mesh.build(IndexedMesh(points, faces))
    mesh.save(out / "source.mesh")

# Reopen the native source, then lift its right edge. No replacement/import occurs.
with Client("target/release/mesh-cli", reference=True) as client:
    mesh = PolygonDocument(client)
    mesh.load(out / "source.mesh")
    before = mesh.inspect()
    mesh.transform_bounds((2, 0, 0), (2, 1, 0), count=2, offset=(0, 0, 0.25))
    after = mesh.inspect()
    assert before["document_id"] == after["document_id"]
    original = before["mesh"]["vertex_details"]
    edited = after["mesh"]["vertex_details"]
    for identity, position in original.items():
        expected = [2, position[1], 0.25] if position[0] == 2 else position
        assert edited[identity] == expected

    # A count mismatch rejects atomically instead of selecting a partial match.
    revision = after["revision"]
    try:
        mesh.transform_bounds((2, 0, 0.25), (2, 1, 0.25), count=1,
                              offset=(0, 0, 0.25))
    except KernelError:
        pass
    else:
        raise AssertionError("Expected a native count rejection")
    assert mesh.inspect()["revision"] == revision
    mesh.save(out / "edited.mesh")
    mesh.export_obj(out / "edited.obj")
    mesh.export_glb(out / "edited.glb")
```

`transform_bounds(minimum, maximum, count=..., offset=..., matrix=..., goals=...)`
uses inclusive bounds over the current represented vertex positions and requires
exactly `count` matches. Bounds are not rounded or expanded. The matrix acts about
the origin, followed by the offset. A shared vertex also changes all its incident
faces; choose a complete planar edge or region when necessary. An edit making an
ordinary quad nonplanar rejects. This does not isolate an entire connected part
automatically or duplicate shared vertices.

For more control, `vertex_bounds(...)` returns a native count-checked target.
Pass it to `client.resolve_target` or `client.inspect_region` to inspect the
current region, or to `mesh.transform(target, ...)`. The latter also accepts other
native vertex targets such as a projection of a named face output, and forwards
optional native transaction goals. To compose multiple local transforms in one
transaction, use `client.apply` with multiple `apply_to_target` commands; for
private preview and exact publication, use `client.prepare` and its commit method.
These are native selection-operation envelopes, distinct from direct operations
and program edit actions. Discover `transform` with `describe_operation` and
`apply`/`prepare` with `describe_command` before authoring additional operations.

`PolygonDocument` inherits `save`, `load`, `inspect`, `export_obj` and `export_glb`
from [`ProgramDocument`](programs.md). `build(IndexedMesh(...))` explicitly replaces
the current ordinary document, its history and program via `import_obj`; do it
only when authoring a new source. Subsequent `transform` calls edit the existing
document. A loaded live program must be edited through its program controls or
explicitly baked using native APIs before direct mesh edits. This facade is for
ordinary sessions, not `precise_*` sessions or local-parts asset sessions. Native
checkpoints contain the mesh and edits; no Python sidecar or OBJ input is needed
to reopen them. Persistent IDs are not input-array indices: use semantic targets
or inspected identities at the same revision, keeping Python integers lossless.

For an arbitrary coordinate function, `map_vertices` inspects one complete native
vertex snapshot, calls `fn(x, y, z)` once per represented vertex, and publishes its
authored XYZ returns in one atomic `set_vertex_positions` operation. The callback
must return three finite Python `int`/`float` coordinates, or `None` to skip that
vertex. A subset requires an explicit `count` equal to the number of non-`None`
returns, including selected vertices whose positions stay unchanged:

```python
with Client("target/release/mesh-cli", reference=True) as client:
    mesh = PolygonDocument(client)
    mesh.load(out / "edited.mesh")
    # Map every vertex without rebuilding it.
    mesh.map_vertices(lambda x, y, z: (x * x, y, z),
                      coordinate_bound=1e6, max_rounding_error=1e-5)
    # A subset uses the frozen source coordinates and checks its exact size.
    mesh.map_vertices(lambda x, y, z: (x, y, z + .125) if x == 4 else None,
                      count=2)
    mesh.save(out / "mapped.mesh")
```

With no `count`, every vertex must return XYZ. An unchanged map, or a map skipping
every vertex with `count=0`, returns `None` without publishing. Explicit `goals`
still run in a goal-only transaction for such a map; otherwise they accompany the
single geometry operation in the same transaction. Count mismatches, callback
exceptions and invalid coordinates fail before publication. A callback should
only compute coordinates: any intervening request through the same client,
including an inspection or a same-revision source replacement, invalidates the
snapshot and rejects publication. The apply also carries the exact inspected
revision. Callbacks are never rerun automatically.

Mapping retains vertex identities, connectivity and native attribute policies.
The complete candidate must pass native topology, planarity, intersection,
precision and resource guards before any position is published. No OBJ import,
per-vertex transaction or chunked publication occurs. `coordinate_bound` and
`max_rounding_error` are finite nonnegative limits; authored values are sent
without rounding, including changes smaller than an f32 ULP. The native checked
conversion decides whether they satisfy the selected precision policy. A request
exceeding the transport's 1 MiB JSONL limit rejects locally; the SDK never splits
or retries it. Use `describe_operation("set_vertex_positions")` for the current
native bounds and output roles.

The constructor accepts finite Python `int`/`float` XYZ coordinates and rings of
at least three distinct Python `int` indices. Booleans, floats as indices, negative
indices, out-of-range indices and repeated closing indices reject before import.
Input lists are snapshotted. There are no explicit loose-edge, hole-loop,
per-corner attribute or per-face material arguments. The importer supplies default
zero UVs, material 0 and flat shading; it remains responsible for all topology,
planarity, intersection and precision checks. Local transforms retain connectivity
and native attribute policies, while recomputing geometric surface directions.

Bounds remain native: at most 100,000 points and 100,000 faces, 200,000 OBJ records,
16 MiB input and 1 MiB per line, plus the kernel's geometry/resource limits.
`build` fixes units scale to 1, `repair="reject"` and `triangulate=False`.
It exposes `coordinate_bound` (default `1e6`) and `max_rounding_error` (default
`1e-5`) for the ordinary checked f64-to-f32 boundary. Python serializes authored
numbers with round-trip text and performs no rounding; represented f32 coordinates
can still differ within the explicitly chosen native bound. No tolerance is
automatically increased after rejection. OBJ export is triangulated in metres
with an explicit scale; GLB assumes model coordinates in metres.

Mutations are never retried. Follow the [client recovery contract](README.md) after
a timeout: call `client.recover()` before further requests. If `build` has uncertain
delivery, its temporary OBJ transport file is retained; its path is in
`client.pending_request`. Remove that file only after draining the outstanding
response. Successful/definitively rejected imports remove it automatically.
