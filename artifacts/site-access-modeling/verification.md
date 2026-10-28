# Site access modeling verification

**Passed:** baseline and changed entrance workflows on explicit CPU reference and
actual Apple M5 Pro / Metal. Exact source meshes, entity IDs, resolved assemblies
and all four paired GLB exports agree. Optimization is paused.

## Implemented scope

- Absolute-elevation profiled corridor chains; terrain supplies coverage and cuts.
- Explicit continuous triangulated cut/fill targets with pinned outer transitions.
- Terrain-bottom retaining walls with sloped or stepped tops.
- Independent straight stair solids with two landings and 1–29 risers.

All four have typed Rust/direct APIs and Scalar-program construction/edit shapes;
the first three also have named face-selection wrappers. Runtime discovery and
native `site_access_v1` guards include current content, history and retained
abandoned requests. Source controls remain f64; ordinary positions remain f32.

## Review and corrections

The Sol 6.1 agents implemented geometry and integration; the root agent reviewed
the changes and authored the independent assembled workflow and verifier.

1. The wall example initially overlapped its source terrain. The contract example
   now uses explicit construction staging, without changing intersection guards.
2. The initial stair count ceiling did not account for the existing 64-corner
   polygon boundary limit. The supported count is now 1–29, with max-count and
   rejection-above-bound tests. The workflow's three-riser controls never changed.
3. Independent checker review exposed duplicate half-coverage concealing a missing
   half. Upward-surface overlap rejection and a calibration regression now precede
   area/height comparison. Additional checks cover the full unchanged exterior,
   local thickness and both foundation skins.
4. Full workflow attempt 1 rejected at the live terrain component seed: excavation
   produced 2,144 top faces, exceeding a 2,048-face target bound. Nothing published.
   Attempt 2 constructs absolute-elevation corridors and the geographically separate
   wall against the same whole graded terrain domain before the final earthworks.
   The untouched 512-face bottom seeds the final whole-body component. No resource
   bound, authored terrain/height/footprint, acceptance tolerance or target domain
   was loosened. Tessellation can differ; frozen geometric expectations remain.
5. Formatting and Clippy style findings were corrected without geometry changes.

Frozen controls SHA256:
`fc805727c474c78a59d245716dbbc831c4c6acbb5c30e8ac60d11410a3fb807c`.
Attempt 1 is preserved here; complete local protocol evidence remains under
`artifacts/local/site-access-workflow-20261027-1`.

## Focused checks actually run

| Check | Result | Executor/build |
| --- | --- | --- |
| Workspace and test compilation | passed | CPU `cargo check --workspace --tests` |
| Terrain model tests | 25 passed | CPU test/debug |
| Retaining-wall tests | 4 passed | CPU test/debug |
| Stair tests | 3 passed | CPU test/debug |
| Document site tests | 11 passed | CPU reference test/debug |
| Native wire-order and historical-prefix migration | 2 passed | CPU test/debug |
| Four-operation GPU comparison | 1 test passed | actual Apple M5 Pro / Metal, test/debug |
| Workflow typed schema validation | 6 baseline + 6 changed new steps | reference discovery; before dependency reorder |
| Standard quick integration | passed | 227 Python checks, fmt, strict workspace Clippy, release CLI, explicit-reference protocol/recovery smoke |

Exact focused commands/logs are in [integration checks](checks/integration/summary.json).
The final standard runner record is [quick/summary.json](checks/quick/summary.json).
The broad full-workspace runtime test suite was not rerun. Earlier focused GPU
fixtures predate the honest stair-bound correction and final style changes; the
final assembled workflow is checked separately below. No fallback or scaling
claim is implied by these checks. Release verification sets
`CARGO_PROFILE_RELEASE_LTO=off`; Cargo profiles and the pinned toolchain are unchanged.

## Workflow outcome

The [accepted workflow summary](workflow/summary.json) records all four cases.
Each case constructs 42 native steps, 30 parts and 71 instances. The assembled
scene has 3,190 vertices, 5,469 logical faces and 6,096 triangles in both cases.

| Independent metric | Baseline | Changed |
| --- | ---: | ---: |
| Exact exterior grid vertices preserved | 183 | 183 |
| Maximum final displacement (bound 2) | 0.5910187989473343 | 0.6993189871311187 |
| Maximum represented approach slope (bound 0.16) | 0.07742316784869976 | 0.14193730533141471 |
| Riser count / nominal rise / tread | 3 / 0.125 / 0.375 | 3 / 0.125 / 0.375 |
| Current checkpoint bytes | 6,829,077 | 6,895,503 |
| Saved revision / retired requests | 1 / 1 | 4 / 2 |

The strict [represented-slope report](checks/represented-slopes.json) checks every
upward approach triangle against the unchanged authored bound, with no added
tolerance. Its separate checker records its own SHA and each input snapshot SHA;
calibration includes a thin triangle whose small absolute height error conceals
a large slope. This additional post-run gate does not modify the frozen run.

Every case passes independent volume/topology/coverage/height checks, preview/commit,
replay, live undo/redo after saving, exact current-state native reopening and
retired-request rejection. Assemblies are supplied by their retained external
manifests and resolve identically after reopening; the native checkpoint does not
embed the assembly manifest. Both closed and open door-pose exports agree exactly
across executors. Construction uses GPU recipes in Metal sessions; topology
planning/clipping and publication validation remain CPU work.

The final executable SHA256 is
`29c5db8cbfae03bcc2bf5aef26d86678b2648c2a228d110223c4c5b86ea8dc89`.
The [run manifest](workflow/run-metadata.json) freezes 878 source/configuration files
plus the executable before the first request and verifies those hashes at the end.
The tested parent revision is `69ad560b7bb65d708cd0c484731ec418aa3f5491` on branch
`codex/site-access-modeling` plus the changes represented by that manifest.

Actual final invocation:

```sh
python3 scripts/verify_environment_access.py --mode both --out artifacts/local/site-access-workflow-20261027-2
python3 artifacts/site-access-modeling/checks/actual_slopes.py artifacts/local/site-access-workflow-20261027-2 --out artifacts/site-access-modeling/checks/represented-slopes.json
```

Use fresh output paths for reproduction. Native JSON and JSONL protocols are
losslessly gzip-compressed; native byte hashes/sizes are recorded per case.
Decompress a native checkpoint before loading it. Redundant staged-source HTML
previews are omitted from this retained copy; the original local run is untouched.
Closed/open assembled viewers, GLBs, manifests and exact checkpoints are retained.

See the [workflow contract](../../docs/environment-access.md) for the
independent gates and the [API guide](../../docs/site-access-modeling.md) for limits.

## Visual review

The root agent inspected baseline reference isometric/top views, the baseline
Metal isometric view, and the changed Metal open-door isometric view. The approach,
steps, threshold, wall and channel are coherent at those views; numeric checks
above provide the geometry evidence. Screenshots are [baseline reference](baseline-reference.png),
[reference top](baseline-reference-top.png), [baseline Metal](baseline-metal.png)
and [changed Metal](changed-metal.png). The [interactive comparison](workflow/viewer.html)
contains both cases and both door poses.

## Limits

The scene comprises separately editable solids, not a fused site body. Stairs
have a horizontal bottom and explicit endpoints; terrain support is not inferred.
Wall/stair faces have zero UV0 and no generated optional channels. Corridors are
bounded chains; earthwork footprints/outer transitions are strictly convex matched
loops with continuous finite target triangles. This is ordinary f32 representation,
not the separate precise path. There is no navigation, accessibility, structural,
hydraulic or general road-network certification. Earlier surface-fidelity and
precision acceptance gaps remain open; optimization remains paused.
