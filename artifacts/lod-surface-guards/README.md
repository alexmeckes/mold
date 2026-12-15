# Whole-surface LOD guards — 2026-11-13

The guarded pod reaches **180 triangles and passes the unchanged quality screen**.
The housing guard rejects its original source because that source already fails
the requested triangle-shape limits. These are explicit opt-in preservation
guards, not source repair. Legacy defaults remain unchanged.

[comparison.json](comparison.json) retains exact reports, policies, source/archive
and binary hashes, diagnostics, preflight failures and independent checks. The
[API contract](../../docs/lod-fidelity.md#whole-surface-and-triangle-shape-guards)
describes the optional `quality_limits` request and `quality_guard` result.

## Pod at the same triangle count

| Metric | Legacy | Local normal/UV controls | With whole-surface guard |
| --- | ---: | ---: | ---: |
| Triangles | 180 | 180 | 180 |
| Maximum sampled distance | 0.045626 | 0.054163 | **0.042296** |
| Maximum sampled normal deviation | 40.886° | 38.259° | 38.259° |
| Maximum surviving-triangle normal change | 19.891° | 9.888° | 8.528° |
| Maximum finite UV stretch | 4.397 | 1.897 | 1.897 |
| Unbounded UV charts | 2 | 0 | 0 |
| Existing five-part quality screen | pass | fail: distance | **pass** |

Both opt-in policies use normal weight 1, UV weight 0.01, local normal limit 45°
and local UV stretch limit 2. The guard adds the exact existing screen: shape at
least 0.2, minimum angle at least 7°, edge ratio at most 8, sampled distance at
most 0.05 source units and sampled normal deviation at most 45°. The source,
method, displacement policy, protected attributes and 4096-sample/2,000,000-test
inspection budgets are unchanged.

The guard performed 36 candidate inspections, accepted 30 collapses and rejected
6 candidates for sampled distance. The existing local UV policy rejected another
6 candidates before whole-surface inspection. This is below the explicit
128-inspection cap. The returned report equals a separate Rust inspection after
native save/load. Complete triangle-shape checks pass; sampled surface checks
remain finite observations, not Hausdorff or visual certification.

## Housing source boundary

The unchanged housing source has minimum shape **0.134107**, minimum angle
**4.458185°**, and maximum edge ratio **12.167809**. All three violate the
requested screen before any reduction. The guard returns:

```text
LOD quality_limits are not satisfied by the original source
```

No guarded housing mesh is manufactured or treated as accepted. The legacy and
local-control policies still reach 324 triangles and pass their final screens;
they do not require every intermediate mesh to pass those limits. Supporting a
source-repair phase is separate work. We did not alter the source or relax the
thresholds to make this request succeed.

## Verification and reproduction

Sol 6.1 agents implemented the core, tests/contracts and comparison driver. The
parent reviewed and ran:

- Pinned, locked release CLI build with `CARGO_PROFILE_RELEASE_LTO=off`: passed.
- `cargo test --locked --release -p mesh-model --test lod_surface_guards --test lod_fidelity --test lod_diagnostics --test lod_quality --test lod_assessment`: **42 passed**, including 10 new guard tests.
- Live `describe_command` and `schema`: guard request and report fields exposed.
- `python3 scripts/review_lod_fidelity.py --guard-surface --uv-weight 0.01`: frozen two-asset comparison, CPU reference / CPU asset derivation.
- All produced meshes: exact protected-field audits and native roundtrips
  (f32 fields bit-exact; other fields type/value-exact). Sources stay unchanged,
  including after the housing rejection. Candidate attempt accounting matches.
- Both prior policies on both assets match the previous run's meshes exactly.
- Scoped formatting, Python syntax, documentation links and diff whitespace passed.

The disposable raw requests, responses, meshes, checkpoints, reports and viewers
are in `artifacts/local/lod-fidelity-5nybbxw8`. The existing source archive is
reused; retained evidence here contains reports rather than duplicate meshes.

No full workspace suite, Clippy, GPU test or performance experiment was run.
Visual review was unavailable: CUA reported that local browser use is disabled
in Work settings. No visual acceptance or screenshots are claimed.
