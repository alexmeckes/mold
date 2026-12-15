# Native measurement gates

`mesh_measure.measure(client, specification, *, snapshot=None,
metres_per_model_unit=1.0)` delegates the checks to the Rust `measure_geometry`
command. Rust reads the ordinary document and executes `ray_cast` and `nearest`
queries within that single identity-guarded request. It returns compact JSON evidence or raises `ValueError`
when an expectation fails. Native request errors propagate. Keep the client idle
throughout. An optional ordinary inspect snapshot pins document ID and revision;
measurement always reads the actual current mesh and checks every query identity.

Failed geometry expectations raise `MeasurementError`, a `ValueError` subclass.
Its message and `.diagnostic` expose the check, actual value, expected bounds and
error magnitude when applicable. Interval errors measure the excess beyond the
nearest bound. Bounds errors give the largest absolute coordinate difference.
The measurement CLI includes the same diagnostic in its JSON error response.

```python
from mesh_measure import measure

evidence = measure(client, {
    "components": 1,
    "euler_characteristic": 2,
    "boundary_loop_count": 0,
    "max_triangles": 2000,
    "volume": {"outward": True},
    "bounds": {"min": [-1, -1, -1], "max": [1, 1, 1], "tolerance": 0.001},
    "samples": {
        "top": {"kind": "ray", "origin": [0, 0, 3], "direction": [0, 0, -1],
                "hit": True, "distance": {"min": 1.999, "max": 2.001}},
        "clear": {"kind": "ray", "origin": [3, 3, 3], "direction": [0, 0, 1],
                  "hit": False},
        "near_top": {"kind": "nearest", "point": [0, 0, 3],
                     "distance": {"min": 1.999, "max": 2.001}}
    }
})
```

All keys are optional, but supply at least one expectation. Unknown keys, booleans
in numeric fields, nonfinite numbers and invalid intervals reject. Count gates
are exact integers (nonnegative except Euler); `max_triangles` is inclusive.
`volume` accepts either `{"outward": true}` (nonempty closed mesh, positive signed
volume) or an inclusive finite `{"min": ..., "max": ...}` signed volume interval.
Open meshes have no native signed volume and reject either volume gate. Positive
aggregate volume does not prove each disconnected shell is outward.

Bounds compare every native AABB coordinate with the authored min/max using an
absolute nonnegative tolerance. Points, bounds and distances use **metres**, volume
uses **m³**, and ray directions are unitless and nonzero. The explicit positive
scale converts physical sample points to native model units and native results
back to metres. No coordinate rounding, winding repair, target adjustment or mesh
reconstruction occurs. Evidence preserves native hit fields (including lossless
integer face IDs, model-unit `point`/`distance`, and approximation flags), adding
`point_m` and `distance_m`.

`samples` permits at most 32 distinct names (1–128 characters). Rays require an
explicit boolean `hit`; distance intervals are optional for hits and forbidden
for misses. Nearest requires a distance interval and a hit. Checks test only those
authored samples against physical represented triangles. Native approximate f64
queries do not establish global clearance, analytic fidelity or watertightness.
Ordinary geometry remains the kernel's represented f32 mesh. Precise documents,
assets and previews are outside this helper's scope.

For an existing native checkpoint and the same specification saved as JSON:

```sh
PYTHONPATH=sdk/python python3 -m mesh_measure \
  --binary target/release/mesh-cli --reference \
  --source artifacts/local/my-model/model.mesh --checks /absolute/path/checks.json
```

`--reference` explicitly selects the CPU executor; omitting it selects GPU.
Optional `--metres-per-model-unit` defaults to 1. Checks JSON is limited to 64 KiB;
duplicate keys reject. Success prints one evidence JSON object; failure writes a
JSON error to stderr and exits nonzero. The source document is never edited.
