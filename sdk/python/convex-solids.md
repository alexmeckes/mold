# Literal convex solids

`build_convex_solid` constructs an ordinary editable solid from 4..64 authored
extreme XYZ points, with one `indexed_surface` step named `body`.

```python
from itertools import product
from mesh import build_convex_solid, move_indexed_region

solid = build_convex_solid(
    list(product((0, 1), repeat=3)),
    binary="target/release/mesh-cli", reference=True,
    tolerance=1e-6, max_triangles=12,
    out="artifacts/local/my-convex-original",
)
revised = move_indexed_region(
    solid["paths"]["native"], step="body", where={"z": 1}, count=4,
    axis="z", delta=.25, require_convex=True,
    binary="target/release/mesh-cli", reference=True, tolerance=1e-6,
    out="artifacts/local/my-convex-revised",
)
```

Choose fresh output directories. `reference=True` explicitly chooses CPU recipe
execution; omit it for GPU execution, which requires a compatible adapter.
Native hull connectivity discovery is CPU asset derivation in either mode.

The constructor accepts literal finite numbers, an explicit independent export
`tolerance`, and `max_triangles`. Optional guards are `coordinate_bound=1e6`,
`max_rounding_error=1e-5`, and `material=0`. The coordinate bound must be positive
and at most 1e6; rounding error must be finite and nonnegative. Conversion to f32
must preserve nonzero coordinates, keep distinct points distinct, and satisfy the
authored rounding budget. Duplicate, interior, coplanar redundant, insufficiently
separated, or numerically ambiguous inputs reject instead of being removed.
Native hull relative feature and volume guards remain active.

Only the existing native `build_collision` convex hull supplies facet connectivity.
Exact f32 bit lookup maps its polygon vertex IDs back to authored point indices;
the native rendered coordinates never replace the original binary64 source.
No Python hull construction, coordinate repair, tolerance expansion, or automatic
facet triangulation occurs.

Every returned polygon must be exactly planar on both authored binary64 and
represented binary32 coordinates. Rational orientation predicates require an
outward supporting plane, every other point in its inner halfspace, at least one
strictly interior-side point, and strictly convex corners. Every coplanar input
must occur in that panel, so facets are maximal and every input remains extreme.
The independent [cage policy](cage-policy.md) also checks closed manifold topology,
orientation, polygon validity and triangle budgets. Native publication validation
still applies. [Indexed delivery](indexed-build.md) independently checks the
fresh-process exported surface with the authored panels.

`construction_certificate` in the original receipt records these constructive
checks. It is staged with the native file and OBJ before atomic publication;
it is never added by rewriting an already published receipt.

## Strict convex region edits

`move_indexed_region(..., require_convex=True)` checks the original and target
cages using the same exact supporting-facet certificate on authored and represented
coordinates before publishing an edit. Both cages must stay within the convex
certificate's 4..64-vertex, 4..256-face, 3..64-corner-per-panel limits and their
retained coordinate and rounding guards. The original surface and fresh-process
target export also undergo the existing independent panel checks; native geometry
validation remains required. The revision and source hash guards remain active.

The staged revised receipt includes `edit_receipt.convex_certificates.original`
and `.target`. These certify supplied indexed cages; panel export checks establish
agreement with the delivered sampled surface within the requested physical budget.
They do not establish a continuous surface-distance bound or performance result.

This strict option rejects nonconvex cages, nonplanar target panels, and coplanar
triangles dividing a larger maximal facet. The default `require_convex=False`
keeps ordinary closed-cage edits available, including triangulated cages.

The command-line equivalent is:

```sh
python3 sdk/python/mesh.py move-indexed-region \
  --source artifacts/local/my-convex-original/native.mesh.json \
  --step body --where z=1 --count 4 --axis z --delta .25 \
  --require-convex --tolerance 1e-6 \
  --binary target/release/mesh-cli --reference \
  --out artifacts/local/my-convex-cli-revised
```
