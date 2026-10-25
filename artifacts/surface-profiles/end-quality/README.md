# Finite curved termination measurements

Passed on the explicit CPU reference executor with the final frozen CLI
`a36c0256b0d526cdae1f5a179b9721f61673cf566e8fca207082ed136328c2f3`.
The [compressed report](report.json.gz) records the inputs, physical regions and every metric.
The [retention manifest](retention.json) maps compressed files to original hashes.

Build the pinned CLI, then run from the workspace root with a new output directory:

```sh
python3 scripts/verify_surface_profile_quality.py --mode reference \
  --out artifacts/local/my-surface-profile-quality
```

The two variants use the same curved source, dimensions, source-normal Hermite
fade target, authored upper-arm coordinate frame and physical sample grids. Only
the taper pole changes from 0.25 to 0.5; both have no extra end rows. Each measured
mesh comes from one actual finite Catmull–Clark pass on the open detailed cage.
The target is independent of the pole control. Both physical coordinates are
inverted under normal displacement, with a checked residual.

| Cap-floor metric | Pole 0.25 | Pole 0.5 |
| --- | ---: | ---: |
| Mean absolute height error | 0.00719496 | 0.00788818 |
| Worst height error | 0.02493647 | 0.02570828 |
| Mean normal error, degrees | 3.81199 | 3.82168 |
| Worst normal error, degrees | 14.31189 | 12.87285 |

The worst sampled cap-floor normal error improves, while its mean normal and
height errors worsen. Root-band mean normal error changes from 6.27168 to 6.25360
degrees; its height errors worsen. Both isolated straight-shoulder regions remain
unchanged. The report includes RMS errors, normal variation and explicit lists of
regressions for all five regions, rather than selecting only favorable metrics.

Each region uses an inclusive 25-by-25 physical grid and finite normal stencils.
This does not certify continuous extrema, analytic tangent continuity, general
retopology or a performance advantage. The first local tuning measurement used
shoulder regions too near the other Y branches; this final report isolates the
straight arm shoulders and does not mix those regions with the earlier result.
Both quality GLBs pass [Khronos validation](../checks/quality-gltf-validation.json)
with zero errors and zero warnings.
