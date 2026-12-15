# Measure wall thickness and openings in an exported mesh

An axis-line query returns every interval of solid material along a line through
a closed triangular OBJ. Coordinates and interval endpoints are absolute world
coordinates in metres. Subtract an interval's lower endpoint from its upper
endpoint for the wall thickness at that location.

The Python APIs delegate exact predicates, orientation and interval gates to the
Rust CPU verifier. Standalone calls require a matching `mesh-cli`; use
`MESH_GEOMETRY_BINARY` for an executable outside the SDK or repository layout.

For the [wedge with a vent](plane-capped-profiles.md), save the following as
`probes.json`. The first line should pass entirely through the opening. The
horizontal line should cross two walls separated by a gap.

```json
{
  "tolerance": 0.000001,
  "probes": {
    "vent": {"axis": "Z", "at": [0.4, 0.4], "expected": []},
    "cap": {"axis": "Z", "at": [1.5, 0.6], "expected": [[0, 0.48]]},
    "side_walls": {"axis": "X", "at": [0.4, 0.1], "expected": [[0, 0.2], [0.7, 2]]}
  }
}
```

```sh
PYTHONPATH=sdk/python python3 -m mesh check-intervals --obj ORIGINAL/model.obj --spec probes.json
```

The remaining axes follow XYZ order, so a Y query takes X and Z at `at`.
Omit `expected` for a measurement. Supply `[]` when the entire line must
be clear. The JSON report includes `probes.NAME.actual` and `ok`. An
expectation mismatch exits with status 1. Python callers can use
`mesh.check_material_intervals(path, probes, tolerance=...)`.

To check on every delivery, add the contents of `probes.json` to the drawing
under `material_probes`. Supply explicit expectations for every retained
line. Each build or guarded drawing edit checks the actual exported OBJ before
publishing the native and OBJ files. All probe locations, intervals and the
endpoint tolerance stay fixed in world metres across a guarded edit. For
dimensions intended to change, use a separate measurement or explicit expected
intervals for the revised export.

Intersections use exact rational arithmetic on the represented coordinates.
Reports round depths to the nearest f64. A nonempty interval or gap must remain distinguishable at that precision. Tolerance applies only when comparing exact interval endpoints. Tangencies, boundaries
lying along the line, and coincident sheets where a crossing is ambiguous
reject the query. A shared triangle edge or vertex can count as a single
transverse crossing. Choose interior points of the features you want to measure.
The query checks topology and the requested lines. Whole-surface geometric
coverage and global self-intersections require separate evidence.

Up to 32 named lines and 100,000 triangles are supported, subject to a limit
of two million triangle-line pairs and additional exact arithmetic and interval
budgets.
