# Editable indexed polygons and ring solids

Use `mesh_indexed` for controlled irregular polyhedral meshes whose coordinates
must remain editable in the native ordinary program. Python authors local
connectivity and Scalar references; Rust evaluates parameters and validates the
geometry on build, revision and replay. No geometry repair or coordinate
recalculation occurs in this SDK.

For local changes in a live session or a saved file, start with
[named surface edits](surface-edit.md). Use the cage workflow below when
you need independent checks of the complete source and revised cage.

## Move a retained region

`mesh.move_indexed_region(source, *, step, count, axis, tolerance, binary,
out=".", reference=False, group=None, where=None, delta=None, to=None)` edits
a retained ordinary program containing exactly one `indexed_surface` step. `group` names an
authored vertex group; `where` maps distinct `x`, `y` or `z` axes to exact original
coordinate values. With both present, conditions filter the group. Supply a
group or at least one condition. Selection uses original resolved f64 coordinates
and is frozen before changes; exactly `count` vertices (1–16,384) must match. Recipe indices do
not become global mesh IDs. `axis` is `x`, `y` or `z`; supply exactly one of
`delta` (additive movement) and `to` (absolute coordinate).

Use the [one-command CLI route](README.md#move-a-retained-indexed-cage-region)
for the same operation. Numeric CLI literals reject nonfinite values, nonzero
underflow and integer-valued literals that cannot be represented exactly as
f64. Conditions are exact source comparisons, independent of the positive
physical-check `tolerance` in metres. No rounding or tolerance-based selection
occurs. Coordinates remain subject to the ordinary f64-to-f32 boundary.

Literal coordinates change directly. Affine Scalar coordinates retain their
parameter identity and slope and change only the selected coordinate's local
offset; the resulting resolved value must equal the authored target exactly.
Every selected coordinate must move in the represented f32 mesh. The helper
rejects no-op motion and attached dimension targets; use a target-aware edit
when the native file retains an independent dimension target.
The edit checks the source and candidate cage, protects existing output files,
reopens native history independently and verifies exported geometry before
publishing the normal source-edit delivery and receipt. The report also includes
`selected_vertex_count` and `target_domain` for the frozen selection.

For building with the same bounded policy, use
`mesh.cage_policy(vertices, faces, tolerance=tol, max_triangles=limit)` and pass
its returned `checks` and `export_checks` as build keywords. The policy requires
one closed outward shell and consistent connectivity, and checks coverage of
each authored indexed panel in the exported triangles. It does not certify
global inter-panel intersection freedom or analytic surface fidelity. Native
validation still applies. Keep an independently authored target when independent
physical dimensions are required.

From the workspace root with `PYTHONPATH=sdk/python` and a current
`target/release/mesh-cli`, this complete example builds, checks, independently
reopens, and revises a small solid in metres:

```python
from mesh_author import build, revise
from mesh_indexed import Parameter, Program, ring_solid
h = Parameter("height", 1, .5, 2)
rows = [[(0,0,0), (2,0,0), (2,1,0), (0,1,0)],
        [(0,0,h), (2,0,h), (2,1,h), (0,1,h)]]
program = Program().add("body", ring_solid(rows, side_triangles=True))
checks = {"components": 1, "boundary_loop_count": 0, "volume": {"outward": True}}
options = dict(binary="target/release/mesh-cli", reference=True, verify=True, checks=checks)
first = build(program, out="artifacts/local/indexed-first", **options)
second = revise(first["paths"]["native"], {"height": 1.5},
                out="artifacts/local/indexed-raised", **options)
```

Choose fresh output directories. `build` and `revise` preserve full native history,
export triangulated OBJ, and protect existing deliverables. `verify=True` checks
native document identity, revision and identical OBJ bytes after independent
reopening. Publication uses that second process's OBJ after byte equality and
independent topology checks pass. `revise(..., verify=True)` also returns `edit_receipt`: the input
native SHA-256, document identity and input/output revisions, exact requested
parameter values before and after, and before/after retained-program SHA-256.
It checks the entire retained program, including steps, parameter bounds and
unrequested values, allowing only the requested value fields to change.
`verification.retained_program_sha256` confirms the revised program on fresh
reopen. Receipts retain JSON numbers without rounding; signed zero remains
significant. Program digests describe the inspected program definition; they do not
independently hash its uninspected mesh base. For requested-change data larger
than 64 KiB, the receipt instead records its count and SHA-256 of canonical
JSON (sorted keys, compact separators); callers can retain their requested
values and source to reconstruct this proof. Ordinary smaller receipts contain
the exact values inline. `verify=False` retains its existing edit behavior. Failed checks
publish no outputs, and existing destinations are never overwritten.
Standalone `mesh_output.verify_reopen` remains read-only by default; the
`staged_export=True` option is only for private staged output files.
The [measurement checks](measure.md) run before publication. Explicit
`reference=True` selects CPU execution; omitting it selects GPU execution. Python
never builds Rust. Ordinary positions undergo checked f64-to-f32 conversion;
this interface does not enter a precise session.

## Native indexed action

```python
indexed_surface(positions, faces, *, face_groups=None, vertex_groups=None,
                coordinate_bound=1e6, max_rounding_error=1e-5, material=0)
```

The result is the action mapping
`{"kind": "indexed_surface", "params": {...}}`; add it with
`Program().add("surface", action)`. Each position contains exactly three native
Scalars. A Scalar is a finite literal, `Parameter`, `parameter.ref(scale=..., offset=...)`,
or an explicit `{"parameter": "name", "scale": ..., "offset": ...}` mapping.
Explicit mappings require declarations via `Program(parameters=[...])`. Parameters
appearing as objects declare themselves through the shared [Program](programs.md)
serializer. Parameter arithmetic is evaluated natively in f64. Arbitrary Python
expression strings are unsupported; an affine reference retains its authored scale
and offset exactly. Both precision guards also accept Scalars. Literal
`coordinate_bound` must be positive and `max_rounding_error` nonnegative.

`faces` contains ordered loops of local zero-based position indices, without a
repeated closing index. A face is one logical polygon. Native validation handles
planarity, simple polygon triangulation, topology, orientation, intersections,
degeneracy and rounding. Valid concave planar polygons are supported. A warped
polygon must be explicitly authored as triangles; this helper neither infers
triangulation nor projects coordinates onto a plane. Every authored position must
be used by a face. One unsigned 32-bit `material` applies to all faces; native
default corner UVs and flat shading apply.

`face_groups` and `vertex_groups` map names to nonempty lists of distinct local
indices. Groups can overlap. Names match `[A-Za-z][A-Za-z0-9_]{0,63}`. A step named
`surface` publishes all face and vertex outputs plus
`surface.vertices.points`; a group named `handle` publishes
`surface.vertices.group_handle` or `surface.group_handle`, according to its
index domain. Use these roles with [count-checked targets](programs.md), resolving
again after edits. Array indices belong to the recipe, and never become global
mesh IDs.

Inputs must be sized sequences (lists or tuples), and are snapshotted. Limits are
3–16,384 positions, 1–16,384 faces, 3–64 corners per face, 65,536 total corners,
64 groups per domain, and 65,536 combined group memberships. The helper rejects
malformed shapes, nonfinite literals, boolean indices and out-of-range or repeated
indices. Native validation remains authoritative, including evaluated parameter
bounds and geometry rejection. Failed edits preserve the published document. The shared Python client also
enforces its 1 MiB serialized request limit; item budgets do not override it.

## Matching 3D polygon rings

```python
ring_solid(rows, *, side_triangles, cap_start=True, cap_end=True,
           coordinate_bound=1e6, max_rounding_error=1e-5, material=0)
```

This returns the same native action, with one flattened position array and indexed
faces. Author 2–64 rings, each containing the same number of XYZ Scalar points,
with matching point order. The first and last ring may have optional outward
polygon caps. Each enabled cap is a single logical polygon, including a valid
concave cap. Capped rings have at most 64 points; uncapped rings are subject to
the total topology budgets. No duplicate closing point, pole inference,
correspondence matching, resampling, welding, center fan or coordinate arithmetic
occurs. Twisted correspondence or intersecting rings can still reject natively.

Fixed orientation: author each ring counterclockwise as seen from its advancing
end, looking back toward the earlier rows. For example, XY rings advancing along
+Z are counterclockwise when viewed from +Z. At row `r`, column `i`, let
`a=(r,i)`, `b=(r,i+1)`, `c=(r+1,i+1)`, `d=(r+1,i)`, wrapping the column index.
Explicit `side_triangles=True` emits `(a,b,c)` then `(a,c,d)`, using diagonal a–c.
Explicit `side_triangles=False` emits `(a,b,c,d)` and requires planar side cells.
There is no automatic switch after a rejection. The start cap reverses its row;
the end cap keeps its row. Outwardness depends on authored row orientation and
correspondence, so retain an appropriate volume check for closed solids.

For width `m` and row count `n`, there are `m*n` vertices and `m*(n-1)` side cells.
Triangular sides produce twice as many faces; each cap adds one face. Faces are
ordered by side row, column and triangle, followed by start cap and end cap when
enabled. Named roles for step `body` are:

| Role | Contents |
| --- | --- |
| `body.vertices.group_row_0` through `body.vertices.group_row_N` | The corresponding authored ring; N is n−1 |
| `body.group_side` | Every side face |
| `body.group_start_cap` | The single start cap, when enabled |
| `body.group_end_cap` | The single end cap, when enabled |

Use a parameter only on the coordinates you intend to edit: a shared height
parameter on one row moves that row during native regeneration without changing
its recipe indices or group names. For subsequent direct mesh edits, first follow
the [program baking and native edit workflow](polygons.md). A live ordinary program
retains its own construction source and regenerates from that source.

Run the structural checks without a Rust build:

```sh
python3 scripts/test_mesh_indexed.py
```

To additionally run real CPU build/revise/reopen, outward-volume and concave-cap
checks with an existing binary supporting `indexed_surface`:

```sh
MESH_TEST_BINARY="$PWD/target/release/mesh-cli" python3 scripts/test_mesh_indexed.py
```

These checks make no GPU or performance claims.

Focused retained-source receipt and read-only reopen checks:

```sh
MESH_TEST_BINARY="$PWD/target/release/mesh-cli" python3 scripts/test_mesh_author_receipt.py
```

## Transform a retained region

`mesh.transform_indexed_region(source, *, step, count, matrix, tolerance, binary,
out=".", reference=False, group=None, where=None, require_convex=False)` uses
the same original-coordinate selection and full saved-target verification as
`move_indexed_region`. Supply three rows of four finite, lossless f64 numbers:
`[[a,b,c,tx],[d,e,f,ty],[g,h,i,tz]]`. Each row computes a destination coordinate
from original `[x,y,z,1]`; all three results use the same frozen original point.
This supports translation, rotation about a pivot, scale and shear within native
geometry and precision guards. Integer-valued literals must be exactly
representable in f64. No selection tolerance or guard relaxation is introduced.

Literal coordinates become transformed values. Bound coordinates retain their
parameter identity and slope; only the selected local offsets change. This edits
the current shape while retaining its existing parameter response, rather than
transforming the parameter basis. The unchanged coordinates and fields, named
groups, face connectivity, attributes, coordinate bounds and quality policy are
preserved. The operation rejects unrepresentable local offsets or invalid cages.
The complete original and revised targets are checked, and publication is atomic.
Use `require_convex=True` to additionally certify original and revised convexity.
The CLI accepts mutually exclusive `--matrix JSON` or `--matrix-file FILE` with
`--group`/`--where`, `--count`, `--step`, `--tolerance` and `--require-convex`.
See the [quarter-turn pivot example](README.md#move-a-retained-indexed-cage-region).
