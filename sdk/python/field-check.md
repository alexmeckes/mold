# Optional finite field inspection

`mesh_field_check.check_field(snapshot, *, max_error=None)` inspects an ordinary
`ProgramDocument.inspect()` snapshot with exactly one stored native
`sampled_surface` step. The CPU checker in `mesh-cli` evaluates the stored native
expression tree and current named Scalar parameter values using the supported
arithmetic and `sin`, `cos`, `exp` operations. The Python interface passes the
snapshot to the checker.

```python
from mesh_field_check import check_field

report = check_field(document.inspect(), max_error=0.002)
print(report["max_error"], report["oriented_unit_normals"])
```

The report compares actual represented XYZ positions with the authored field at
three vertices, three edge midpoints and the centroid of **every** represented
triangle: seven uniform barycentric probes. Corresponding domain coordinates come
from native normalized corner UVs, including periodic seam endpoint UVs, mapped
through the stored domain. Native f32 UVs are restored from JSON and validated against the declared lattice;
the recovered integer stations supply the original f64 `i/segments` fractions
(exact domain endpoints included). Probes interpolate those fractions in f64,
so UV storage quantization does not distort the authored station domain. Actual
represented f32 positions are also restored from JSON; their native rounding
contributes to error.
`max_error` and `rms_error` are Euclidean model-unit distances. The RMS counts all
seven probes per triangle, including shared vertex/edge repetitions. `worst`
identifies the actual face ID, probe index (vertices 0–2, edges 01/12/20 at 3–5,
centroid 6) and normalized UV. `oriented_unit_normals.min/max` contain componentwise
XYZ extrema of actual oriented geometric unit triangle normals, not shading
normals or analytic derivatives.

An optional nonnegative finite `max_error` raises `ValueError` if any probe exceeds
it. Missing or ambiguous data, mixed meshes, inconsistent named outputs, altered
UV topology, degenerate triangles, unsupported programs and nonfinite evaluation
also raise `ValueError`. Faces and sample vertices must exactly match the stored
step's named outputs. Entity IDs are joined explicitly and remain lossless u64s;
face or vertex array order is immaterial. Native triangulation, orientation and
periodic UV/vertex associations must cover the complete declared grid.

The checker accepts at most 64 parameters, 256 expression nodes, depth 32, 16,384
native grid samples and 2,000,000 native sample node evaluations. Its additional
inspection policy allows at most 32,768 faces, 229,376 probes and 16,000,000 probe
node evaluations. It rejects over-budget requests before probing, without a
coarser fallback. Domains, Scalar ranges, precision bounds and probe coordinate
bounds must be valid and finite. No subdivision or adaptive search is performed.

These finite correspondence probes can miss errors between probes. They establish
neither a global Hausdorff bound, an analytic curvature bound nor a proof of
surface fidelity. An omitted check leaves ordinary modeling behavior unchanged.
See [native field authoring](fields.md) for construction and parameter revision.

Build `mesh-cli` with `cargo build --locked --release -p mesh-cli` from the
workspace root. Run `python3 scripts/test_mesh_field_check.py` for the focused SDK
checks. Set `MESH_TEST_BINARY` to the executable path to include the CPU reference
integration.
