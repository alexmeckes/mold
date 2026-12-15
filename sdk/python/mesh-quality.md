# Explicit mesh quality assessment

`assess_mesh_quality(client, policy, *, expected_revision, reference=None,
options=None)` evaluates caller-authored inclusive limits through the ordinary
[`inspect_mesh_quality`](../../docs/mesh-quality.md) command. It performs one
revision-guarded read-only diagnostic, with no modeling, retries or publication.
Precise sessions reject through the existing kernel command.

```python
from mesh_quality import assess_mesh_quality

# Freeze a caller-owned baseline before editing when reference fidelity matters:
# baseline = client.call({"command": "get_mesh"})["mesh"]
# After the edit, explicitly choose the revision being assessed.
assessment = assess_mesh_quality(
    client,
    {"minimum_triangle_shape": 0.1,
     "minimum_triangle_angle_degrees": 5,
     "maximum_triangle_edge_ratio": 20},
    expected_revision=client.revision,
    options={"hotspot_limit": 8},
)
if assessment["status"] != "pass":
    raise ValueError(assessment["checks"])
```

The example limits illustrate usage; they are not production defaults. Choose
limits for the asset and retain the same policy when comparing edits. At least
one limit is required. Omitted limits are not evaluated.

| Policy key | Accepted values | Compared observation |
| --- | --- | --- |
| `minimum_triangle_shape` | 0–1 | Complete represented-triangle minimum shape |
| `minimum_triangle_angle_degrees` | 0–60 | Complete represented-triangle minimum angle |
| `maximum_triangle_edge_ratio` | Finite, at least 1 | Complete represented-triangle maximum edge ratio |
| `maximum_sampled_distance` | Finite, nonnegative | Maximum sampled distance across both directions, in model units |
| `maximum_sampled_normal_deviation_degrees` | 0–180 | Maximum sampled oriented geometric-normal deviation across both directions |

Numbers must be finite Python `int` or `float`, excluding `bool`. Revisions must
be Python integers in the u64 range. Options accept only the three native quality
fields and their [documented bounds](../../docs/mesh-quality.md#bounds-and-rejection).
Omitted options are expanded to native defaults and recorded explicitly.

For either sampled limit, pass an explicit ordinary `PolyMesh` dictionary in
`reference`, such as the `mesh` returned by `get_mesh` before editing. No previous
revision is inferred and no alignment or coordinate rounding occurs. Both meshes
must have nonempty represented triangulations. Native comparison budgets can
reject; the helper does not reduce sampling automatically. Reference inputs must
be finite JSON dictionaries/lists/scalars with string keys, at most 64 nested
levels, bounded traversal work, and fit the client's 1 MiB request budget.

The result contains:

- `status`: `pass` only when every supplied limit passes; otherwise `fail`.
- `checks`: observed value, limit and individual status for every supplied limit.
  An empty triangle domain fails a requested triangle limit even at a zero limit.
- `policy`, `reference`, `options` and `expected_revision`: independent snapshots
  of the assessment inputs, including resolved sampling settings.
- `inspection`: the copied native envelope and complete report, including
  revision-scoped hotspots, sample coverage, ties and fallback diagnostics.
- `scope`: `represented_mesh`, or
  `represented_mesh_with_sampled_not_certified_reference` when a reference exists.

Malformed/missing/nonfinite requested evidence, mismatched revisions or sampling
settings raise `ValueError`; they never produce acceptance. Kernel rejections and
transport timeouts propagate without retry. A returned `fail` reports measured
threshold failures rather than automatically changing geometry or tolerances.
The returned dictionaries are caller-editable, but share no mutable reference,
policy, options or diagnostic objects with the caller inputs or kernel response.

Triangle metrics cover the retained represented triangulation. Reference metrics
remain **sampled, not certified**: even a passing result supplies no Hausdorff
bound or analytic continuity guarantee. Normal comparisons use oriented geometric
triangle normals, not interpolated shading normals. Success does not establish
solid validity, crease/UV/material preservation, texture appearance, deformation,
game readiness or finished visual design. Keep those acceptance decisions separate.
