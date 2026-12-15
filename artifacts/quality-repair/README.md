# Bounded source quality repair — 2026-11-13

The housing now passes source repair and the guarded 324-triangle LOD workflow,
without changing the archived source, protected attributes or quality limits.
The pod is an exact repair no-op and still passes its 180-triangle guarded LOD.
Both final meshes are independently assessed against their original sources.

[comparison.json](comparison.json) contains the exact requests, reports, limits,
source/archive and executable hashes, stage outcomes and independent checks.
See the [API contract](../../docs/quality-repair.md) for `repair_mesh_quality`.

## Housing result

| Measure | Original | Repaired | Guarded LOD | Required |
| --- | ---: | ---: | ---: | ---: |
| Triangles | 432 | 376 | 324 | LOD target 324 |
| Minimum shape | 0.134107 | 0.236666 | 0.236666 | ≥ 0.2 |
| Minimum angle | 4.458185° | 7.932031° | 7.932031° | ≥ 7° |
| Maximum edge ratio | 12.167809 | 7.228420 | 7.228420 | ≤ 8 |
| Maximum sampled distance to original | ~2.12e-15 m | ~3.93e-8 m | ~3.93e-8 m | ≤ 0.05 m |
| Maximum sampled normal deviation | 0° | ~3.80e-5° | ~3.80e-5° | ≤ 45° |

Repair stops at its first quality pass, above its 324-triangle floor. It performs
28 collapses in 22 accepted steps, including three atomic groups of three edges.
It uses 28 quality evaluations, within the unchanged 128-evaluation budget.
There are 116 attempted placements: 28 committed collapses and 88 displacement
rejections. The subsequent guarded LOD reaches exactly 324 triangles.

The long, thin quad regions need coordinated changes across three rows. Single
collapses can temporarily worsen shape before the other edges complete the
repair. The final implementation permits up to four disjoint opposite-quad edges
as one private, atomic proposal. Every private intermediate still passes
topology, contact, displacement, local normal/UV and hard sampled surface guards.
Only a combined result with non-increasing worst shape deficits is retained.
Failed private groups are discarded and counted against existing budgets.

The pod remains exactly at its authored 240 triangles during repair, with zero
attempts and `changed: false`. Guarded reduction then reaches 180 triangles with
maximum sampled distance 0.042296 m and sampled normal deviation 38.258579°;
all five original limits pass.

## Scope and verification

- Sol 6.1 agents implemented the Rust core, API, contracts and workflow; the
  parent reviewed and tested the changes.
- **49 focused model tests and one CLI test passed.** Model targets:
  `quality_repair`, `lod_surface_guards`, `lod_fidelity`, `lod_diagnostics`,
  `lod_quality`, `lod_assessment`. CLI test:
  `quality_repair_is_revision_guarded_read_only_and_discoverable`.
- Pinned, locked release build with `CARGO_PROFILE_RELEASE_LTO=off` passed.
- Both returned repair reports equal separate Rust inspections after native
  save/load. All produced meshes pass protected-field audits and native
  roundtrips exactly: f32 fields bit-exact, other fields type/value-exact.
- The source stays unchanged after repair, and the repaired source stays
  unchanged after read-only LOD generation. Attempt/rejection accounting passes.
- Request and report types are exposed through `describe_command` and `schema`.
  The command requires an exact ordinary revision and does not publish a mesh.
- Scoped formatting, Python syntax and documentation link/example checks passed.
  Full workspace, Clippy, GPU and visual checks were not run. No performance or
  visual acceptance claim is made.

The five-part screen, sample cap of 4096 per direction, 2,000,000 triangle-test
budget, hotspot limit 16, original sources and target counts remain unchanged.
Both stages use normal weight 1, UV weight 0.01, local normal limit 45° and UV
stretch limit 2. The later LOD restarts its cluster/correspondence domain at the
repaired source; this does **not** establish a combined original-cluster
displacement guarantee. Final acceptance therefore includes a separate original
source comparison. Sampling is not Hausdorff certification, and the repair
heuristic is not a guarantee for arbitrary input meshes.

## Reproduce

With the release CLI and `attribute_review_import` example built:

```sh
python3 scripts/review_quality_repair.py
```

The successful run is in ignored `artifacts/local/quality-repair-_w7bgs7a`, with
requests, full responses, native checkpoints, quality/attribute reports and a
source/repaired/LOD `index.html` viewer. Retained evidence here avoids duplicating
the frozen mesh archive.

Development evidence remains separate: `quality-repair-qmjev4zt` records the
single-collapse attempt exhausting 128 evaluations at 344 triangles;
`quality-repair-ujkb26g6` records that earlier implementation reaching the floor
without passing, even at 512 evaluations. Their executable hashes differ from
the final run. The earlier driver-only failure in `quality-repair-dxa8hxtd` is
marked in `run-status.json`; it incorrectly expected revision metadata inside
the unassessed LOD result and did not indicate a geometry failure.
