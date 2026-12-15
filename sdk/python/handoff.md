# Check and seal an explicit handoff

`mesh.check_handoff(directory, specification)` checks a caller-selected triangular
OBJ and hashes an explicit list of sibling files. It reads files without changing
their bytes or permissions. It works with kernel and Blender exports; it does not
invoke either application. Coordinates and all physical expectations are in metres,
with no unit conversion.

This helper requires one connected, closed, consistently oriented manifold solid
with positive exact signed volume, valid topology and no improper triangle contacts.
The mandatory orientation gate uses bounded exact rational arithmetic on the
represented f64 OBJ coordinates, even without material probes. The floating
`topology.signed_volume` remains a diagnostic and does not decide orientation.
It always audits the actual OBJ with the existing bounded topology and triangle
contact checkers. Their resource limits apply; an exhausted budget fails the check.
This contract excludes open surfaces and multiple disconnected solids.

Save a separately authored expectation specification as `checks.json`. For example,
these checks describe a tetrahedron with corners `(0,0,0)`, `(1,0,0)`, `(0,1,0)` and
`(0,0,1)`. Replace the file list and expectations with your own design requirements;
expectations must not be derived from the delivered output.

```json
{
  "obj": "model.obj",
  "files": ["model.obj", "source.blend", "build.py"],
  "expected_topology": {
    "counts": {"components": 1, "boundary_edges": 0, "triangles": 4}
  },
  "export_checks": {
    "landmarks": {
      "points": [[0,0,0], [1,0,0], [0,1,0], [0,0,1]],
      "tolerance": 0.000001,
      "cover_all": true
    }
  },
  "material_probes": {
    "tolerance": 0.000001,
    "probes": {
      "interior": {"axis": "Z", "at": [0.1,0.1], "expected": [[0,0.8]]},
      "outside": {"axis": "Z", "at": [0.8,0.8], "expected": []}
    }
  }
}
```

The required `files` list explicitly includes `obj` and any editable source,
native checkpoint, scripts or producer verification receipts you want identified.
It accepts 1–1024 unique printable sibling basenames. Directories, symlinks and
hardlinks reject. The strict JSON specification is limited to 64 KiB and 32 nested
levels, with at most 65,536 JSON nodes and aggregate string/key characters before
serialization. Unknown top-level keys, duplicate JSON fields, nonfinite numbers, nonzero
underflow and lossy integer-valued literals reject. The Python API accepts the same
JSON-shaped dictionary and validates its representable numeric values.

Optional `expected_topology` uses the existing [`check_obj` expectation
shape](obj-check.md); it adds exact report comparisons to the mandatory solid
contract. Optional `export_checks` uses the existing explicit landmarks, panels,
box union/difference, extruded profile and plane-capped profile checks. Panel checks
require caller-authored `vertices`, `faces` and `tolerance`; they cannot infer
expectations from native faces. Each check runs independently, retaining its full
result or error even when another check fails.

Top-level `material_probes` uses
`mesh.check_material_intervals_batched(path, probes, tolerance=...)`: up to 1024
named probes, with logical batches of 32 and one shared work budget across all
batches. Every probe requires explicit `expected` intervals, including `[]` for
expected empty space. Later-batch mismatches fail the whole handoff and retain
actual and expected intervals for all completed probes. Ambiguous intersections
or work-budget exhaustion fail with an error. The original
`check_material_intervals` API retains its limit of 32 probes.

```python
import json
from mesh import check_handoff
from mesh_measure import read_check_spec

specification = read_check_spec("DELIVERY/checks.json", strict_numbers=True)
report = check_handoff("DELIVERY", specification)
print(json.dumps(report, indent=2, allow_nan=False))
assert report["ok"]
```

The report includes the exact supplied expectations, topology, contact audit,
requested geometric checks and SHA-256 hashes before and after checks. Input
identity, size, mode, link count and change timestamps must also remain stable.
Malformed specifications raise `ValueError`; file or geometry check failures
return `ok: false` with evidence. Hashes establish file identity only. Supplying a
native checkpoint or receipt does not itself prove native reopening, replay or
producer correctness; the producer remains responsible for that verification.

From the repository root, check the handoff, create a new full report and seal
only a passing delivery:

```sh
python3 scripts/check_handoff.py --directory DELIVERY --spec checks.json --report handoff-report.json
```

The CLI requires sibling specification/report names and refuses existing reports
or `SHA256SUMS` manifests before checks. `--manifest BASENAME` changes the manifest
name. It uses the existing [`seal_delivery.py`](../../scripts/seal_delivery.py)
preflight and sealer, passing the already checked input hashes and the hash of
the exact report bytes. The sealer rejects a mismatch before changing permissions
or creating a manifest. Only the explicit input files, specification and full report
are made read only and included in the manifest, then the seal is verified. A
failed geometric check retains the report and leaves inputs unsealed. A malformed
specification or unsafe-file/output preflight failure stops before checking or
writing a report. Existing outputs are preserved. Use exclusive access to the
delivery directory throughout checking and sealing; snapshots detect observed
changes but do not replace filesystem isolation against concurrent writers.

For a frozen handoff runner, copy `check_handoff.py` and
`seal_delivery.py` together and place the SDK on `PYTHONPATH`. The read-only Python
API also needs a matching `mesh-cli` executable (`MESH_GEOMETRY_BINARY`). Geometry
checks use its CPU-only `verify-export` command; they do not open a modeling
session or reopen native checkpoints. Hashing, file identity checks, and sealing
remain Python orchestration. There is no Python geometry fallback.
