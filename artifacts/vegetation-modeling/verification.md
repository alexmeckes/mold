# Vegetation constructor verification

**Passed:** baseline and changed woodland cases on explicit CPU reference and
actual Apple M5 Pro / Metal. Source meshes, entity IDs, resolved assemblies and
all four paired full/vegetation GLB exports agree exactly. Optimization remains paused.

## Implemented scope

Four native constructors are available through direct Rust/JSON operations,
f64 Scalar program actions, runtime discovery, named outputs and `vegetation_v1`
native recovery:

- `branch_network`: one connected planar Y with shared junction seams, sampled
  tapered or widening arms and closed caps. This is not a recursive tree graph.
- `leaf_blade`: sampled width, camber, curl and twist with pointed or rounded tips.
- `frond`: one connected rachis/leaflet sheet, paired or alternating.
- `root_flare`: one connected lobed base with a circular trunk collar, capped or open.

Leaves/fronds are open sheets with UV0 and explicit double-sided export materials.
The branch and flare in the workflow meet at separate capped collars; scene
placement does not weld their topology. Root geometry is deliberately embedded
at a sampled terrain anchor, not terrain conforming. No botanical growth, wind,
texture-atlas, speedup or cross-backend portability claim is made.

[Review corrections and first failed attempt](review-notes.md) preserve the
initial precision-contract development, discovery corrections and assembly-frame
checker mismatch. Authored workflow controls and geometric tolerances remain
unchanged. CPU topology planning/publication validation remain separate from
actual GPU recipe execution; there is no execution fallback.

## Focused checks actually run

| Check | Result | Executor |
| --- | --- | --- |
| Branch network model | 4 passed | CPU debug/test |
| Leaf blade model | 7 passed | CPU debug/test |
| Frond model | 3 passed | CPU debug/test |
| Root flare model | 5 passed | CPU debug/test |
| Document regeneration/recovery/discovery | 2 passed | explicit reference debug/test |
| Scalar f64 and new native guards | 3 passed | CPU debug/test |
| Native wire order/all released prefixes | 2 passed | CPU debug/test |
| Constructor GPU comparison | 1 test covering 8 cases passed | actual Apple M5 Pro / Metal debug/test |
| Final Python suite | 265 passed | CPU Python, including independent geometry and frame calibrations |
| Four runtime discovery examples/schema references | passed | release explicit reference CLI |
| Standard quick runner | passed | formatting, Python, strict workspace Clippy, release build and reference smoke |

[Quick summary](checks/quick/summary.json), [focused logs](checks/integration/),
[final Python](checks/integration/python-acceptance-final.log) and
[actual GPU cases](checks/integration/gpu-vegetation-attempt2.log).
The final Python run includes signed-zero, reflection and house ID-remapping regressions
added after the quick runner's Python phase. The release binary uses
`CARGO_PROFILE_RELEASE_LTO=off`; toolchain, Cargo profiles and geometry algorithms
are unchanged by that setting. The full workspace runtime suite was not rerun.

## Combined workflow

The unchanged baseline L-house is combined with a branching tree, root flare,
eight attached leaves, three-frond fern and five three-blade grass clumps.
Seventeen reusable parts become 40 instances through 34 native steps. Baseline and
changed variants alter branch angles/radii, root buttresses and foliage geometry;
the entire house must remain exactly unchanged, under the verified uniform fresh-ID allocation offset. Geometry, connectivity,
attributes and placements compare exactly; IDs are revision-scoped.

Independent acceptance checks authored branch station rings and caps, shared
three-port junction topology, root rings/cap areas/volume/UV seam, complete leaf
and frond point sets/UV charts/open-disk topology, actual terminal attachments,
collar contact and all retained house roof/foundation/opening/stair gates.
Position/UV tolerances remain 0.0002; root area/volume tolerances remain 0.0002.
The exact helper scripts retain additional feature-specific checks; no tolerance
was fitted to the generated mesh.

The driver checks private preview isolation, commit/replay, replacement-program
regeneration, live undo/redo, current-state checkpoint reopening and retired
request rejection. Checkpoints retain editable document content; assembly
manifests remain external. Current-state copies explicitly retire old replay
history, while the live session retains undo/redo. Full-scene and vegetation-only
GLBs preserve reusable parts and instances.

```sh
python3 scripts/verify_woodland.py --mode both --out artifacts/local/my-woodland
```

Use a new output directory. Retained protocols/checkpoints use lossless gzip.

## Frozen inputs

The final driver freezes 913 source/configuration files and checks them and the
release executable again at completion. Tested parent revision is
`cb375ec9b026b7a399bd727b15833120a165525b` plus the manifest's changes on
`codex/vegetation-primitives`.

- Controls SHA256: `edadff42c9c331b3687d3bac657ae799cbfe8e26f07d5a5135bf0fa4d0973b19`.
- Executable SHA256: `8b643c3ba760eff1ae111d628a7b642d257b722c8355125da6f934a0927dd14c`.

The initial combined attempt used the earlier discovery-text build. The second
and final attempts use exactly the same executable. Model dimensions, authored
coordinates, generated diagonals and geometric bounds are unchanged across all
three combined attempts.


## Accepted combined result

[Matched summary](workflow/summary.json) · [Frozen manifest](workflow/run-metadata.json) ·
[Interactive comparison](workflow/viewer.html)

| Metric | Baseline | Changed |
| --- | ---: | ---: |
| Full assembled vertices | 2,325 | 2,373 |
| Full logical faces | 2,766 | 2,814 |
| Full export/display triangles | 4,256 | 4,304 |
| Vegetation display triangles | 816 | 864 |
| Maximum vegetation authored point error (m) | 0.000058665 | 0.000060860 |
| Root actual volume (m³) | 0.4196354183 | 0.6071698835 |
| Root expected sampled volume (m³) | 0.4196325436 | 0.6071667939 |
| Current checkpoint uncompressed bytes | 3,103,791 | 3,167,881 |

Both cases pass all independent gates and recovery checks on both executors.
All 913 frozen source/configuration files and the release binary remain unchanged
through the final run. Retained protocols and native files use lossless gzip;
redundant staged-source HTML is omitted only from retained copies. Original local
runs remain untouched.

## Visual review

The root agent inspected the reference full scene, isolated vegetation and front
wireframe, then the changed Metal full scene and isolated vegetation. The shared
Y fork, leaves, root flare, fern and grass clumps are coherent in these views.
This is a sparse primitive-composition example, not a dense finished canopy or
forest generator. Numeric tests provide the topology and dimensional evidence.

[Reference full scene](baseline-reference.png) ·
[Reference vegetation](baseline-reference-vegetation.png) ·
[Reference wireframe](baseline-reference-wire.png) ·
[Changed Metal scene](changed-metal.png) ·
[Changed Metal vegetation](changed-metal-vegetation.png).
Reference screenshots were captured from attempt 2; both variants' reference
GLB and viewer HTML bytes are identical to the final run, as checked in
[repeat identity](checks/integration/reference-repeat-identity.log).
