# Building shell verification

**Passed:** baseline and changed houses on explicit CPU reference and actual
Apple M5 Pro / Metal. Source meshes, entity IDs, resolved assemblies and all four
paired full/cutaway GLB exports agree exactly. Optimization remains paused.

## Scope

Three native constructors provide four capabilities: joined orthogonal walls,
segment-relative door/window openings, footprint-driven roofs and joined two-flight
stairs. Direct Rust/JSON operations, f64 Scalar program actions, runtime schemas,
named face/edge roles and `building_shell_v1` native recovery are integrated.

- Walls support connected open/closed/degree-three orthogonal graphs; openings are
  constructor controls regenerated with the wall, not arbitrary-face mutations.
- Roofs support rectangular shed/gable/hip and explicit perpendicular joined gable
  wings. Exact rational arrangements retain slivers and reject unrepresentable ones.
- Stairs support left/right quarter/half turns, 1–32 risers per flight, uniform
  riser heights and level intermediate landings.

CPU planning and validation remain separate from actual GPU recipe construction.
No fallback, portability, speedup or scaling claim is made. Optimization is paused.

## Review findings and corrections

The Sol 6.1 agents implemented geometry and focused integration tests; the root
agent registered the APIs, reviewed the implementation, authored the house recipe
and ran the combined acceptance workflow. A Sol agent also reviewed and strengthened
the independent analytic roof/foundation/gable checker.

1. Roof review replaced tolerance-based point merging and small-cell removal with
   exact rational splitting, identity and collinearity. Ridge/valley roles now use
   analytic slope labels, independently of a represented-normal threshold.
2. Returning stair stations use shared integer tread stations to avoid cancellation
   creating almost-duplicate cuts. No rounding/snap or represented guard relaxation.
3. House review closes the eave interface across wall thickness through explicit
   wall/gable overlap into roof thickness. Bodies remain separate. Controls and
   acceptance bounds were frozen before the first native workflow request.
4. Initial GPU test fixture mistakenly requested unsupported joined hip geometry;
   the fixture was corrected to joined gable. A document test initially addressed
   `ProgramState.steps` instead of `ProgramState.definition.steps`; its assertion
   was corrected. Both original failure logs and passing retries are retained.
5. Full attempt 1 passed baseline, then the changed case exposed a floating
   containment bug in the independent closure checker. At a shared gable diagonal,
   orientation errors excluded both triangles. Exact rational orientation identifies
   the covering triangle, and rejects genuinely outside points without tolerance.
   The corrected checker passes the **same original assemblies**, with 7,365 and
   9,750 closure witnesses and zero maximum gap. A concrete regression is retained.
   The pre-fix checker SHA matches attempt 1's frozen manifest exactly.

Frozen controls SHA256:
`d0c1f3ee60a6930ea5e0d55578e9464bddd5e1c68c394e25baa322d15421e758`.
Neither model dimensions, geometric targets, coverage domains nor tolerances were
changed after attempt 1.

## Focused checks actually run

| Check | Result | Executor |
| --- | --- | --- |
| Wall model | 4 passed | CPU debug/test |
| Roof model | 5 passed | CPU debug/test |
| Stair model | 5 passed | CPU debug/test |
| Document construction/recovery/regeneration | 1 test over 3 constructors passed | explicit CPU reference debug/test |
| Authored f64 compilation | 1 passed | CPU debug/test |
| New capability ledger guards | 2 passed | CPU debug/test |
| Native wire order and all released prefixes | 2 passed | CPU debug/test |
| GPU constructor comparison | 1 test, 9 cases passed | actual Apple M5 Pro / Metal debug/test |
| Final Python suite | 236 passed | CPU Python; includes 9 new workflow/calibration tests |
| Standard quick runner | passed | fmt, 235 Python tests before final predicate regression, strict workspace Clippy, release CLI, reference protocol smoke |

The extra final Python run covers the predicate fix. No Rust geometry or release
binary changed for that fix. The standard runner uses `CARGO_PROFILE_RELEASE_LTO=off`;
pinned toolchain and Cargo profiles are unchanged. Broad full-workspace runtime
tests were not rerun. Exact logs are under [checks](checks/summary.json).

## Workflow and limits

The fixture is a two-story L house on affine sampled terrain, with joined exterior
walls, ten door/window voids, an interior T partition, a holed floor, U stairs, a
joined gable roof and four gable infills. Baseline and changed cases alter footprint,
floor height and roof pitch. The floor stairwell is an existing holed-loft feature.
Full and cutaway exports preserve independent parts; there are no generated door
leaves, glazing or packed texture atlases.

Independent gates check closed oriented components; wall volume/opening skins;
complete roof domain and analytic interior slopes; vertical thickness; gable
vertices/volumes and roof closure; foundation domain/volume/contact; staircase
surface coverage, risers and its actual upper-floor connection. Position tolerance
is 0.0002 m, volume tolerance 0.002 m³ and projected area tolerance 1e-7 m². Riser
height must meet the unchanged 0.18 m bound without additional tolerance.

The house consists of separate editable solids with intentional contacts/overlaps,
not a fused watertight scene body. This is bounded ordinary f32 mesh construction,
not arbitrary roof generation, an architectural compliance system or navigation
certification. Earlier precise-surface acceptance gaps remain open.

## Accepted full workflow

[Matched run summary](workflow/summary.json) and [frozen manifest](workflow/run-metadata.json).
Both cases have 24 native construction/edit steps, 12 parts and 12 instances.

| Metric | Baseline | Changed |
| --- | ---: | ---: |
| Assembled vertices | 1,720 | 1,874 |
| Logical faces | 1,950 | 2,169 |
| Export/display triangles | 3,440 | 3,748 |
| Roof projected area (m²) | 113.0625 | 143.3125 |
| Maximum checked roof height error (m) | 0 | 0.00000667572021484375 |
| Roof closure witnesses | 7,365 | 9,750 |
| Maximum checked closure gap (m) | 0 | 0 |
| Riser height (m; bound 0.18) | 0.15 | 0.1625 |
| Stair volume (m³) | 18.75 | 20.1953125 |
| Current checkpoint uncompressed bytes | 2,539,210 | 2,819,673 |

Every case passes private preview isolation, commit, replay, replacement-program
regeneration, live undo/redo after saving, exact saved mesh/IDs/revision reopening,
retired request rejection and full/cutaway exports. Assemblies are retained external
manifests; native checkpoints do not embed them. Saved copies use `save_current` and
explicitly retire historical replay; the live session retains undo/redo.

The run freezes **896 source/configuration files** and the release binary before
its first request, then checks all hashes unchanged at completion. Tested parent
revision is `43e23f1c4b5ea705a3d200d64ab65c816921701e` plus the manifest's changes,
on `codex/building-shell-modeling`. Binary SHA256:
`f4771305604c3417aa7c67fb24d66fbd79ed7f5d5e76b9cbb7c67e2ef4309a34`.

```sh
python3 scripts/verify_building_shell.py --mode both --out artifacts/local/building-shell-workflow-2
```

Use a fresh output path to reproduce. [Interactive comparison](workflow/viewer.html).
Full accepted protocols/native data are retained with lossless gzip compression;
redundant staged-source HTML is omitted from this retained copy. Original local
attempts are untouched.

## Visual review

The root agent inspected the baseline reference full isometric and top cutaway,
then the changed Metal full and isometric cutaway. The roof, openings, gable infills,
T partition and U stair are coherent at those views. Screenshots are
[baseline reference](checks/integration/baseline-reference.png),
[reference cutaway](checks/integration/baseline-reference-cutaway.png),
[changed Metal](changed-metal.png) and [Metal cutaway](changed-metal-cutaway.png).
Numeric gates provide the dimension and recovery evidence; screenshots do not
establish arbitrary-view or general architectural correctness.
