# Editable surfaces from coordinate expressions

Use a field program when a surface is defined by three coordinates over a
rectangular parameter domain. The native document retains the expressions,
domain and bounded parameter values. Editing a parameter after reopening
resamples the surface. It uses the ordinary construction program and the
selected reference or GPU executor.

From the workspace root, create a curved sheet in metres:

```sh
PYTHONPATH=sdk/python python3 -m mesh_field build \
  --binary target/release/mesh-cli --reference --out artifacts/local/field-sheet \
  --u-range 0 2 --v-range 0 1 --segments 24 12 \
  --xyz 'u' 'v' 'rise*sin(pi*u/2)*sin(pi*v)' --param rise 0.20 0.05 0.45
```

Reopen the saved native sheet and change its rise:

```sh
PYTHONPATH=sdk/python python3 -m mesh_field revise \
  --binary target/release/mesh-cli --reference --out artifacts/local/raised-sheet \
  --source artifacts/local/field-sheet/native.mesh.json --set rise 0.32
```

Use a new directory or an existing task folder, including `--out .`. Existing deliverables are protected. Build writes
`native.mesh.json` and a triangulated Z-up metre `model.obj`. Revise writes
`revised-native.mesh.json` and `revised.obj`. Successful commands print bounds,
triangle and component counts, boundary loop count, Euler characteristic, area,
signed volume (when available), native revision and paths. A failed geometry
request exits with an error. Use an explicit reference flag for CPU execution.
Omit it for GPU execution. Add `--verify-reopen` to either command to compare the native document identity, revision and exported OBJ bytes in a fresh process. For a separate delivery audit, see
[verified delivery](delivery.md).

`--segments` counts intervals. An open 24 × 12 surface has 25 × 13 vertices and
576 triangles. The default front follows du × dv; `--flip` reverses it. With
`--wrap-u` or `--wrap-v`, the kernel checks the declared periodic seam and
shares its endpoint vertices. Open endpoints use the authored range endpoints
exactly. Expressions describe a sampled target. Set segment counts to suit
the geometric tolerance and curvature. Add `--sample-error 0.002` to either
command to reject if the measured error exceeds 2 mm at the triangle vertices,
edge midpoints or centroids. This also returns the range of oriented unit face
normals. The measured distances cover those probes. A continuous error bound
requires separate analysis. [Sampling method](field-check.md)

## Python API

```python
from mesh_field import surface_program
from mesh_kernel import Client
from mesh_program import Parameter, ProgramDocument

rise = Parameter("rise", .20, .05, .45)
program = surface_program("u", "v", "rise*sin(pi*u/2)*sin(pi*v)",
                          u_range=(0, 2), u_segments=24, v_segments=12,
                          parameters=[rise])
with Client("target/release/mesh-cli", reference=True) as client:
    sheet = ProgramDocument(client)
    sheet.build(program)
    sheet.set_parameters(rise=.32)
```

Expressions support finite numbers, `u`, `v`, `pi`, declared names, parentheses,
`+`, `-`, `*`, `/`, unary minus, `**2`, `sin`, `cos` and `exp`. Python translates
this limited syntax to typed JSON. Rust evaluates the stored tree in f64 with
explicit `coordinate_bound` and `max_rounding_error` when converting to the
ordinary mesh. The parser checks its node and depth budget as it expands
squares. Native work, geometry and precision limits apply at build and on
parameter edits. `program.program()` returns the readable native definition.
Use [callback surfaces](surfaces.md) for unrestricted Python authoring, and
[native mesh edits](polygons.md) for editing represented vertex coordinates.

Both write commands preserve full native history. They use compact JSON when the binary advertises it and formatted JSON on earlier binaries. The result reports `checkpoint_encoding`; the same 64 MiB file bound applies.

Pass `--checks measurements.json` to check bounds, topology, volume or physical probes before publishing. [Measurement specification](measure.md)
