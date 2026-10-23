# Finite subdivision patch fairing

`subdivision_patch_fair` changes only interior positions of a bounded quad disk.
It measures and reduces bending on explicitly defined **one-pass Catmull–Clark
samples**, rather than averaging cage neighbors. The cage topology, every face
and edge record, corner UV/color data, material/shading, boundary positions and
optional pinned landmark positions remain exact. It does not certify a smooth
limit surface, fit anatomy, remove topology or optimize execution performance.

Select 4..64 distinct explicit-diagonal quads forming one oriented manifold disk,
with at most 81 unique vertices. Every interior vertex must have its complete fan
inside the patch, with valence 3..16; three/five-valence poles are supported.
There must be an unpinned interior vertex. Sampled edges incident to interior
vertices require zero crease weights. Seams and other attributes remain unchanged.
Outside faces may attach at the fixed boundary. The whole source retains existing
limits of 4096 faces, 16384 vertices and 16384 represented triangles; a small patch
can therefore be edited inside an ordinary thousand-face cage.

## Finite sample objective

Let `h` be the minimum source patch edge length. Compute ordinary smooth
Catmull–Clark face points `F`, internal edge points `E`, and updated interior
source vertices `V` using full source vertex fans. The selected disk boundary is
**not** treated as an artificial Catmull–Clark component boundary. Only samples
whose required fans are wholly inside the disk are measured:

- At each updated interior source vertex, take the residual `V - mean(E)` over
  every incident source-edge point.
- At each internal edge point whose two source endpoints are both interior, take
  `E - (V_a + V_b + F_left + F_right)/4`.

These are graph Laplacians of the actual finite refined mesh. No face-point rows
or outside-patch samples are included. If `N` is the total number of these rows,
`B = sum(norm(residual)^2)/(N*h^2)`. For the unpinned interior vertices,
`D = sum(norm(position-source_position)^2)/(free_count*h^2)`. The minimized
quadratic is `J = strength*B + (1-strength)*D`, with the source boundary and pins
fixed and each free vertex restricted to a world-space ball of radius
`max_displacement` around its original position. Both **represented** final `B`
and `J` must be strictly smaller than their source values.

The CPU planner constructs explicit sparse subdivision masks, assembles the
bounded quadratic and performs deterministic projected block coordinate
minimization. Each vertex update minimizes that block exactly, including its
Euclidean displacement constraint. `strength` is in `(0,1]`; larger values favor
sample fairness over fidelity. `iterations` is 1..256. `tolerance` is in `(0,1]`
and bounds the maximum projected coordinate-update displacement divided by `h`,
measured again after f32 representation. Failure to converge, an ineffective
result or an unrepresentable result rejects atomically. `max_displacement` must
be finite in `(0,1e6]` and no larger than `10*h`.

An active displacement ball can round outward in f32. The planner may move at
most twelve individual f32 ULPs toward the exact source point to obtain a strict
represented bound, then checks the same feature precision, projected residual and
objective again. It never adds slack to the displacement radius. Bounds too tight
to represent or to meet the requested residual reject.

All source and candidate precision, polygon and geometric-contact checks remain
active. Source-triangle orientation must stay positive; triangle edge lengths and
altitudes control the existing feature-relative f32 placement audit. This operation
rejects unsafe candidates instead of relaxing contact, winding or precision rules.

## Interfaces and measured reports

Direct Rust uses `Operation::SubdivisionPatchFair { faces, pins, params }`;
`subdivision_patch_fair::build_with_report` also returns the measured report.
Document selections use `kind:"subdivision_patch_fair"`, optional `pins` naming a
vertex selection, and `params`. Programs use a 4..64 count-checked face `Target`
and optional independently resolved vertex `pins` target. Their `strength`,
`tolerance` and `max_displacement` support scalar parameter expressions;
`iterations` remains an integer. Pins identify current positions to retain exactly,
including interior landmarks; they do not author new target coordinates.

Read-only JSONL `character_surface` kind `inspect_subdivision_patch_fair` accepts
`selection`, optional `pins` and `params`, guarded by `expected_revision`. It solves
and validates a prospective candidate without publishing it. Its CPU-derived
`report` contains `subdivision_levels:1`, vertex/edge sample counts, the actual
normalization edge length, initial/final bending, fidelity, initial/final objective,
maximum represented displacement, iterations, represented projected residual and
`converged`. Failed candidates produce errors rather than fabricated improvement
reports. This is planning evidence, not an executor or GPU receipt.

Outputs are face roles `faces`/`patch` and vertex roles `boundary`, `interior`,
`pinned`, `moved`. Source IDs stay live because connectivity is unchanged; use
count-checked outputs for continuation. Native replay requires
`subdivision_patch_fair_v1`. Discover syntax through `describe_operation` before
constructing requests. The [runnable program](examples/subdivision-patch-fair.jsonl)
builds a 4-by-4 cage, raises its center, fixes an off-center landmark, fairs it and
regenerates with a different strength:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/subdivision-patch-fair.jsonl
```

This explicitly chooses the CPU reference executor. Removing `--reference`
requests the configured GPU recipe executor; topology/mask planning, the solve and
publication validation still run on the CPU.
