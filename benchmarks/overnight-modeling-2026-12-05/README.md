# Overnight modeling and performance measurements, December 5–6, 2026

## Final comparison

The overnight release resized the four-hole mounting plate **18.2× faster** and built the capped six-port flange **19.2× faster** on the CPU reference. On the Apple M5 Pro, all seven suites completed against the engine executable frozen at the start of the night. Both releases used the same fixtures and quality policies. [Full timing and memory table](final-cumulative/comparison.md) · [Reproduce the comparison](final-cumulative/reproduce/README.md)

| Workload | Original median | Final median |
| --- | ---: | ---: |
| Resize the four-hole mounting plate, CPU reference | 1,967.73 ms | 107.93 ms |
| Construct the six-port flange, CPU reference | 338.76 ms | 17.64 ms |
| Construct the six-port flange, Metal-backed | 384.89 ms | 22.87 ms |
| Edit the 62-module hatch, last four edits, Metal-backed | 97.34 ms | 15.04 ms |
| Load the canopy with its precise history, CPU reference | 2,731.18 ms | 81.87 ms |
| First nearest-point query on the 1,376-face head | 14.99 ms | 4.50 ms |
| 33 subsequent ray and nearest-point requests on that head | 486.90 ms | 0.90 ms |

The head's resident memory after the spatial workload rose from 69.34 to 71.48 MiB. On the edited hatch, it fell from 169.42 to 117.19 MiB in the Metal-backed session. Spatial reads and exact geometry planning ran on the CPU. Metal executed modeling recipes. The comparison measures successive releases of this engine.

Six modeled cases passed the independent physical checks on both executors. They cover an extruded section gasket, a two-piece kerf, an inset across a curved panel with two openings, a Boolean that transfers per-corner attributes, a detachable painted housing cover, and rejection of a translation that would lose an exact coordinate. [Modeling checks](final-cumulative/modeling-smoke.json) · [Transaction and replay checks](final-cumulative/transaction-smoke.json) · [Rust library test counts](final-cumulative/rust-library-tests.json)

## Saving an editable assembly

CPU reference, Apple Silicon, optimized Rust release with pinned Cargo.lock and release LTO disabled. Both binaries loaded the same fixture before timing. A persistent CLI session for each binary saved the complete assembly to the same local path, including its history and receipts. Each cell shows the median of eight measured saves after one warmup, alternating binary order. Wall time covers the JSONL request through the complete reply. This is a warm-filesystem measure. Other work on the host could affect timing.

| Fixture | Full save, before → after | Compact save, before → after |
| --- | ---: | ---: |
| Mount seed (2 part documents) | 43.94 → 40.50 ms | 38.96 → 35.44 ms |
| Edited guide (3 part documents) | 113.12 → 102.81 ms | 101.39 → 90.30 ms |
| Building (14 part documents) | 36.03 → 33.15 ms | 33.45 → 30.96 ms |

Full and compact outputs each matched their own baseline SHA-256. An independent cross-restore reran the guideway suite against both releases, with 18 restore combinations and 750 public requests. It checked part and assembled meshes, history traversal, retained request replay, and rejection of stale and corrupt loads.

The [paired samples](asset-checkpoint-saves.json) include release executable, input and checkpoint digests. The [cross-restore results](asset-checkpoint-restores.json) record the outcomes for each fixture and release. The original [guideway checkpoint controls](../agent-modeling/guideway-development/compact-asset-checkpoints.json) identify the underlying asset fixtures.

Reproduce the save timings from the workspace root with both executables and a fixture manifest. Each manifest entry supplies the fixture's name, path and SHA-256. The driver checks the input digest, checkpoint byte identity and unchanged public asset status. It removes temporary checkpoints when finished.

```sh
run_dir=$(mktemp -d artifacts/local/checkpoint-saves-XXXXXX)
python3 benchmarks/overnight-modeling-2026-12-05/measure_saves.py \
  --baseline "$OLD_CLI" --candidate "$NEW_CLI" --inputs "$FIXTURE_MANIFEST" \
  --out "$run_dir/paired.json"
```

## Querying a circular source by physical distance

A reference CLI test queried two tilted direct arcs with radius 1.77 and signed sweeps of +126.25° and −221.125°. Each request included both endpoints, a duplicate interior query and the closest representable distance below the end. The maximum Euclidean difference against independent circle and unit-tangent formulas was 2.72 × 10⁻¹⁶. In both cases the first float above the endpoint was rejected. The saved [physical measurements](arc-read-oracle.json) also show how the previous sampled chord lengths differ from the analytic lengths.

## Keeping hollow elbow sections perpendicular to the circular path

A 132.5° bend ends between the ordinary angular sampling stations. On this fixture the largest offset of an outer-wall vertex from its intended cross-section plane was 0.0065403 model units with the default frame. With `station_frames: "analytic_arc"` the offset was 0.0000000202. The bore changed from 0.0045782 to 0.0000000204. Both sweep directions produced these results.

The independent [elbow check](measure_elbow.py) followed connected wall faces from the named inlet cap to the outlet on both sides of the hollow section. It measured 19 rings and 608 vertices per state, checked the radii, closed topology, material and shading, and compared the reopened mesh. The CPU reference and Apple M5 Pro / Metal produced bit-identical meshes in all four cases. Metal ran recipe construction with CPU planning and validation. The previous executable rejected the new station-frame option on reopen. [Raw elbow measurements](hollow-elbow.json)

```sh
run_dir=$(mktemp -d artifacts/local/arc-elbow-XXXXXX)
python3 benchmarks/overnight-modeling-2026-12-05/measure_elbow.py \
  --baseline "$OLD_CLI" --candidate "$NEW_CLI" --out "$run_dir/results.json"
```

## Full command discovery

Five full discovery requests from two agent traces had byte-identical responses on both releases. They cover repeated assembly lookup, a pattern inspector, and rejection of an unknown command. On eight alternating fresh-process pairs, their median total CPU reference latency fell from **84.85 to 25.53 ms (3.32×)**. The median first lookup fell from 16.32 to 9.95 ms. One process RSS reading immediately after each trace gave median values of 62,104 and 53,360 KiB respectively.

Three further trace entries included the new circular frame and cyclic row schema. The speed comparison above excludes those entries. [Raw samples and response hashes](full-command-discovery.json) · [Schema differences on the two affected commands](discovery-schema-changes.json)

## Sampled-path validation

The validator now computes each long path segment's length and direction once, then uses them in the original pairwise distance test. On the retained 257-station empty-query workload the median public request fell from **12.08 to 9.61 ms**, a 20.4% reduction. The four-station control took about 0.01 ms in both releases. These are CPU reference JSONL measurements on this host. Eight alternating measured pairs for each of ten workloads covered valid queries and rejection paths. Every complete response matched the baseline bytes. [All path timings](sampled-path-validation.json)

## Physical spacing on a closed quad row

The closed-row mode moves a selected row along authored rails using a distance profile evaluated around the original circumference. The cuff check uses source edges of lengths 1 and 2 and rail lengths of 1, 1.25 and 1.5. One landmark stays pinned. The seam, one unit away across the closing edge, moves half the requested advance. Increasing the advance from 0.06 to 0.08 moved the seam from 0.03 to 0.04. All eight row heights matched an independent circular-distance calculation within 4.0 × 10⁻⁹ model units. The CPU reference and Apple M5 Pro / Metal generated bit-identical meshes, including after reopening. A missing direction was rejected and the complete inspected document state remained equal. [Measurements](cyclic-cuff.json) · [Independent cuff check](measure_cuff.py) · [Example program](../../docs/examples/cyclic-quad-row/program.json)

## Mesh reduction

The simplifier consumes the exact triangle count already certified by its successful candidate validation. This saves a second complete triangulation after each accepted collapse. In a five-pair CPU reference comparison with identical spatial code on both sides, ordinary QEM took 15.84 → 13.97 ms on the sphere and quad-aware reduction took 64.09 → 57.42 ms on the grid. Both methods produced identical LOD arrays, reports and counters at the original error budget. [Isolated reduction samples](reduction-count-isolated.json)

## Spatial optimization trial

We reverted an optimization that consulted an existing contact certificate before constructing the spatial tree. A 62-module hatch width edit produced equivalent geometry and passed the panel, seal and 496-clip physical checks. Across nine paired reference samples, median preview time was 102.28 → 102.32 ms and apply time was 92.43 → 92.07 ms. The timing variation exceeded either difference. [Samples and decision](rejected-spatial-bvh.json)

With the spatial experiment reverted, we compared the reduction change alone against the same-build-configuration baseline. An excluded warmup and five alternating CPU pairs produced these medians. Both single-level and chained reductions matched every corresponding baseline LOD and report. [Final four-case confirmation](reduction-count-confirmation.json)

| Reduction | Before | After |
| --- | ---: | ---: |
| Sphere, QEM | 15.37 ms | 13.59 ms |
| Grid, quad-aware | 63.51 ms | 58.08 ms |
| Sphere, chained QEM | 74.57 ms | 62.72 ms |
| Grid, chained quad-aware | 199.83 ms | 158.99 ms |

## Sampled-path contact checks

On bounded coordinates, a sufficiently large separation along even one axis rules out contact at the existing 10⁻¹² threshold. The validator uses that fact to omit a norm calculation after computing the same separation vector. It retains the original denominator checks, near-threshold computation and extreme-coordinate fallback. A differential suite compared the original and candidate length bits or first rejection on 319 paths.

In four alternating paired blocks, the 257-station inspection with a batch of queries fell from **12.17 to 5.84 ms**. Inspecting the edited guide document fell from **0.509 to 0.363 ms**. Preparing the two-rail surface moved from **9.54 to 9.27 ms**. These figures isolate this change from the earlier segment precomputation. The stateless replay checked exact wire bytes. The separate retained modeling workflow normalizes transient document identities, tokens and checksums before comparison. [Stateless samples](path-contact-pairs.json) · [Native guide and rail workflow](path-contact-workflow.json)

## Triangulation of faces without holes

Faces without holes now skip allocating a second array of exact coordinates used exclusively for checking bridges to holes. With the same release settings and five alternating CPU pairs, single-level sphere reduction measured 14.46 → 13.65 ms and grid reduction 59.99 → 57.89 ms. Chained grid reduction measured 159.04 → 159.67 ms. All four complete reduction results matched, and the hollow elbow produced the same physical measurements on reference and Metal. [Samples and equality checks](hole-free-allocation.json)

## Full operation discovery in an agent modeling trace

The building agent made six consecutive geometry lookups for profile creation, extrusion, transforms, inset and surface attributes. Replaying those requests through CPU reference JSONL took **75.74 → 23.33 ms** in fresh processes and **67.40 → 5.66 ms** after one warmup trace. The full results matched byte for byte. Peak resident memory in warm processes rose from **34.6 to 36.8 MiB**. The compact trace measured 5.85 → 5.89 ms warm with virtually unchanged peak memory. The engine shares up to six immutable typed schema trees across full lookups. [Raw time and memory samples](full-operation-discovery.json) · [Exact six requests](full-operation-requests.jsonl) · [Replay driver](measure_full_operations.py)

The fixture comes from lines 2–7 of the building agent’s accepted 2026-10-31 trial, archived as `artifacts/local/asset-trial-building-run-20261031-05/protocol.jsonl` in [the modeling trials](../../artifacts/asset-modeling-trials/evidence.tar.gz). Run the driver from the workspace root with `--baseline`, `--candidate`, a fresh ignored `--out` directory and `--build-settings-json` describing the matched builds. The archived measurement used the same driver with different default paths for the repository and request fixture.

## Sweeping trim along the actual source rim

The hatch program selects the 32 boundary edges of its panel and sweeps an octagonal bead along them. Widening the hatch from 2.4 to 2.7 relocated all 32 rings. Increasing the bead radius from 0.04 to 0.05 reduced its minimum clearance from 0.04 to 0.03 model units. Across all three states, the largest distance between any generated corner and the independent chord-bisector construction was **6.18 × 10⁻⁸ model units**. The bead has 256 vertices and 512 exterior triangles. It retains the separate source panel.

CPU reference and Apple M5 Pro / Metal produced identical mesh fields, including after native reopening. The workflow exercised discard, commit, request replay, undo, redo and rejection of a nonadjacent direction anchor. A separate signed-zero fixture checked exact source position bits on both executors. [Hatch measurements](edge-path-hatch.json) · [Independent radius and width check](measure_hatch_bead.py) · [Runnable modeling example](../../docs/edge-path-sweep.md)

## Oriented boundaries of triangles and quads

The polygon triangulator recognizes the exact directed edge pattern of a single triangle or either split of a quad. Other cases follow the general incidence audit. An exhaustive test compared all 4,123 candidate index sequences to independent directed-edge counts. In five alternating reference pairs the sphere reduction fell from 13.86 to 12.51 ms and the chained grid reduction from 157.30 to 149.74 ms. All four reduction results and the independent hatch-bead measurements matched. [Paired samples and verification](face-incidence.json)

## Exact orientation checks on polygon edits

The four-hole mounting plate’s original resize request took **1,924 → 554 ms** on the reference CLI. Six alternating pairs loaded the same native file and made the same untimed source inspection before resizing. The complete receipt, mesh, failure for overlapping holes, and saved checkpoint matched byte for byte. Four through-hole rays missed, the center ray hit the top face, and the nearest bore wall and volume matched the original physical checks. [Mounting plate samples and hashes](filtered-mounting-plate.json) · [Reproduction driver](measure_plate_resize.py) · [Original modeling workflow](../../artifacts/mounting-plate/verification.md)

The same release reduced the 62-module hatch’s median preview from **99.52 to 42.00 ms** and apply from **88.55 to 34.97 ms** over three measured pairs. Chained quad-aware grid reduction took **150.09 → 86.47 ms** over five pairs, with identical meshes and error reports. These are end-to-end CPU reference measurements. The engine now calls its certified orientation predicate during polygon planning and validation. It retains the independent integer predicate whenever the sign is uncertain, including a zero determinant. [Hatch, quality inspection and reduction measurements](filtered-polygon-workflows.json)

## Completing a housing from its modeled half

The new `mirror_weld` operation reflects one open half and reuses every vertex and edge on its selected seam. A chamfer-roof housing closed with 16 vertices, 26 edges and 12 faces. Moving the mirror plane from 0 to 0.125 and the housing reach from 1 to 1.25 produced the predicted volume change from **1.984375 to 2.234375**. A seam offset by one binary64 step was rejected and the published mesh stayed identical. Both poses survived native reopening and matched bit for bit on CPU reference and Metal.

A separate tapered pentagonal housing exercised all three axes and both retained sides. Each case kept the five seam edges, preserved the six source faces, reversed the copied winding and UV correspondence, and had volume **3.9143880208333335** model units cubed. [Physical measurements and executor records](mirror-weld-housings.json) · [Independent check](measure_mirror_housings.py) · [Operation and runnable example](../../docs/mirror-weld.md)

## Publishing GPU polygon results

The Metal executor now decodes vertex and corner records directly into the candidate topology it owns. It checks every returned identifier, corner reference, UV and material, preserves actual device position and UV bits, and validates the finished mesh before publication. Malformed face IDs return an error.

On an Apple M5 Pro, median time from GPU submission return through finished, validated readback fell from **3.51 to 3.35 ms** on the sci-fi doorway and **8.24 to 7.93 ms** on the hatch bead. Each mesh had four alternating process pairs and six warm measurements per process. The complete public material edit on 512 hatch faces measured **69.59 to 69.37 ms** on Metal and **67.48 to 67.44 ms** on the reference executor over eight pairs. The public differences are within the observed run-to-run variation. Both releases produced identical meshes, and receipts and native files matched within each backend. An unrelated local build was active during this measurement window. [Stage samples](gpu-publication/stages.json) · [Public transaction samples](gpu-publication/material-edit.json) · [Stage controller](gpu-publication/publish.rs) · [Public transaction driver](gpu-publication/material_pairs.py)

## Smaller exact integers for triangle contact

During repeated four-hole plate edits, 2,697 of 3,520 sampled main-thread stacks were inside represented triangle contact checks. The engine now divides both triangles’ integer coordinates by a shared power of two before evaluating the same exact predicates. The original full-range conversion remains the independent test oracle.

The plate resize fell from **573.96 to 323.36 ms** across six alternating reference pairs. Each pair produced identical receipts, final mesh, native checkpoint and rejection for overlapping holes. Three paired 62-module hatch edits measured **47.69 to 36.15 ms** for preview and **35.70 to 28.46 ms** for apply. The reference and Metal mirror-housing measurements also matched their previous results. [Measurements, hashes and checks](contact-integer-units.json) · [Plate replay driver](measure_plate_resize.py)

## Explicit diagonals on real quad meshes

The quad fold check now evaluates its existing cosine threshold with checked 128-bit integers when the coordinates and intermediate products fit. Uncertain cases use the original arbitrary-precision calculation. Tests compared both diagonals to the original predicate on the robot forearm, character head, sci-fi doorway and 1,376-quad smoothed head, as well as on near-threshold, subnormal and extreme inputs.

On the smoothed head, quality inspection fell from **7.32 to 4.91 ms** and full contact inspection from **11.58 to 9.20 ms**. Reopening its 21 MiB checkpoint with history took **1,653 to 1,632 ms**. The other three meshes also improved on both inspections. Five alternating CPU pairs checked complete response bytes and frozen mesh fields. [Per-mesh results](quad-fold/paired.json) · [Replay driver](quad-fold/quad_assay.py) · [Frozen input hashes](quad-fold/fixtures.json)

## Coplanar triangle contact on flat panels

For triangles on the same axis-aligned plane, the engine can certify separation across an edge when all corners of the other triangle lie strictly outside, apart from shared endpoints. Uncertain signs continue to the exact witness calculation. This preserves contact rejections for coincident positions carrying different vertex IDs.

With this change alone, the four-hole plate resize took **310.70 to 201.95 ms** across six alternating CPU reference pairs. All complete receipts, mesh fields, native files, bore tests and the overlap rejection matched. The 62-module hatch took **36.96 to 28.73 ms** for preview and **27.33 to 19.52 ms** for apply across three pairs. [Samples and physical checks](planar-contact.json)

## Cap a housing around two through-ports

The new `cap_boundary_region` operation closes one planar opening while preserving its named holes. The two-port housing kept all 37 source faces and gained one top face. Resizing the housing changed its enclosed volume from **6 to 8.75** and preserved both ports, all source corner fields and the existing rim IDs. The reference and Metal configurations produced identical mesh fields in both poses. The ordinary document and the embedded asset part reopened successfully, and a pre-feature reader rejected both at revision zero. [Workflow measurements](two-port-housing.json) · [Operation and runnable example](../../docs/cap-boundary-region.md)

A separate skewed housing put the two ports on a tilted plane and gave them different widths. Two rays passed through the ports, a third hit the bridge between them, and the enclosed volume matched the analytical value of **5.5400390625**. Moving one rim vertex a single binary32 step off that plane rejected the cap and preserved the original mesh. [Measurements](skewed-ports.json) · [Independent geometry check](measure_skewed_ports.py)

## Binary64 contact checks during authored edits

The contact validator now expresses all authored binary64 triangle coordinates in a common power-of-two unit before evaluating its exact integer predicates. This reduces the number of integer limbs used on meshes with ordinary coordinate ranges. Distance measurements still use their original units.

A retained hollow-enclosure edit fell from **159.63 to 92.73 ms** on the CPU reference executor across five alternating pairs. Its 160-triangle surface stayed closed, and the independently computed volume changed from 134.84375 to 171.6875. Editing the width and bead radius on a 512-face hatch fell from **88.57 to 63.62 ms** on reference and **93.02 to 67.32 ms** with Metal recipe execution. The second workflow checked every bead vertex against its authored station, its clearance, the complete result, replay and native recovery. The improved contact predicates execute on the CPU in both configurations. [Hollow enclosure samples](precise-authoring/hollow-pairs.json) · [Hatch bead samples](precise-authoring/bead-pairs.json) · [Enclosure driver](precise-authoring/hollow_edit.py) · [Hatch driver](precise-authoring/bead_edit.py)

## Loading older characters and props with retained history

A 21 MiB character checkpoint contained 27 history entries and 27 retained requests. Sampling its public load command put 3,231 of 3,494 main-thread samples in capability migration. The loader now looks for the relevant operation names in each ledger row once. It preserves the historical order of validation errors. Files already carrying the current capability list skip this scan.

| Archived asset | Before | After |
| --- | ---: | ---: |
| Forearm housing | 152.55 ms | 48.56 ms |
| Character head | 464.44 ms | 131.85 ms |
| Sci-fi doorway | 238.47 ms | 70.84 ms |
| Smoothed head, 1,376 quads | 1,514.14 ms | 359.80 ms |

Five alternating CPU reference pairs per asset checked complete load receipts, published mesh fields and mesh quality. The small current-format box took 0.18 ms before and 0.16 ms after. In a separate three-pair process measurement, median peak RSS on the archived smoothed head was 72.25 MiB before and 71.92 MiB after. A compact re-save with the current capability list measured 42.39 and 42.42 MiB. [Load samples](native-ledger/loads.json) · [Current-format control](native-ledger/current-control.json) · [Memory samples](native-ledger/memory.json) · [Load replay](native-ledger/measure_loads.py) · [Memory replay](native-ledger/measure_memory.py)

## Repeated edits to a precise shell on Metal

The first nonempty precise edit now creates the residual compute pipeline on its device. Subsequent edits reuse that pipeline. Across ten alternating process pairs, the median complete warm shell edit took **12.09 ms before and 11.84 ms after** on Metal. The CPU reference control took **9.48 and 9.46 ms**. Each process performed twelve alternating thickness edits on a placed shell. Both versions produced identical binary64 meshes, receipts, feature inspections, rejected edits and checkpoints within each executor. The earlier six-pair run measured 12.49 and 12.15 ms on Metal. The public improvement is small and individual process pairs varied. [Confirmation samples](precise-authoring/shell-confirmation.json) · [Initial samples](precise-authoring/shell-pairs.json) · [Replay driver](precise-authoring/shell_edits.py)

## Triangle contacts on inclined surfaces

The separating-edge check used on flat panels now also works on inclined triangles. It chooses a coordinate projection in which both triangles have certified nonzero area. If one projected edge strictly separates the two triangles, except for matching shared endpoint IDs, their 3D interiors cannot intersect. Uncertain signs continue through the exact contact predicates.

Across nine alternating CPU pairs, full contact inspection improved from **1.27 to 0.77 ms** on the forearm, **0.76 to 0.38 ms** on the character head, **1.35 to 0.81 ms** on the doorway and **9.11 to 6.35 ms** on the smoothed head. The complete hatch bead edit took **63.42 to 53.37 ms** on reference and **67.57 to 57.22 ms** on the Metal configuration over five pairs. The flat four-hole plate control measured **199.91 to 197.61 ms** over six pairs. Receipts, physical geometry, rejected edits and native files matched across each corresponding pair. [Contact samples and mesh hashes](projected-contact/meshes.json) · [Hatch edit](projected-contact/bead.json) · [Plate control](projected-contact/plate.json)

## Stitching an authored duct collar

The builder can join two open components by identifying their boundary loops, a start vertex on each loop and the maximum permitted movement. The primary rim stays fixed. On the five-sided duct, both executors joined a 35-vertex, 60-edge, 27-face source into a closed 30-vertex, 55-edge, 27-face shell with 56 physical triangles. The two collar poses enclosed 4.3865966796875 and 4.4872283935546875 cubic units, within numerical integration precision. The workflow exercised private preview and discard, parameter edits, undo/redo, native recovery, old-reader rejection and an embedded asset body. The Metal configuration used GPU recipe construction and CPU topology and validation. [Workflow report](anchored-stitch/workflow.json) · [Modeling guide](../../docs/stitch-boundary-loops.md)

An independent six-sided tapered collar moved 3/32 units sideways and 4/32 axially. Both component insertion orders and both executors accepted the exact 5/32 displacement bound, rejected the next smaller binary64 value and recovered the same published mesh on reload. The predicted enclosed volume was 5.81060791015625 cubic units. [Measured outcomes](anchored-stitch/collar-stitch-results.json) · [Replay driver](anchored-stitch/collar_oracle.py)

## Edits that share an exact source vertex

When two binary64 triangles share vertex IDs, the contact check can use the known shared coordinates to prove that the rest of the triangles are on opposite sides. It checks the represented coordinates for each shared ID before using that proof. Across five alternating pairs, editing the hollow solid took **91.40 to 69.78 ms** on the CPU reference. The complete hatch bead edit took **53.43 to 40.20 ms** on reference and **56.90 to 43.87 ms** with Metal recipe construction. Both paths used the same geometry and validation policy. The four-hole plate control took 196.62 and 198.03 ms over six pairs. [Hollow solid](precise-authoring/shared-hollow.json) · [Hatch bead](precise-authoring/shared-bead.json) · [Mounting plate](precise-authoring/shared-plate-control.json)

## Older documents with nested feature records

Older native files can carry feature evidence inside a command, a stored program or a history entry. Migration now reuses each serialized row for the contextual checks. Five alternating reference pairs measured **44.42 to 25.02 ms** on the forearm, **123.85 to 62.96 ms** on the head, **65.38 to 34.58 ms** on the doorway and **349.75 to 165.54 ms** on the smoothed head. The current-format small box took 0.206 and 0.198 ms. Across three fresh-process pairs on the archived head, median peak RSS rose from 71.83 to 72.20 MiB. The current-format head measured 42.09 and 42.80 MiB. All paired public load, mesh and quality results matched. [Load samples](contextual-native/loads.json) · [Current-format control](contextual-native/full-prefix.json) · [Memory](contextual-native/memory.json) · [Replay driver](contextual-native/measure_loads.py)

## Resolving named mesh entities

Selection validation now looks up each requested ID in the vertex, edge or face map that owns it. On the 1,376-quad character head, checking 16 live references through JSONL took **1.49 to 0.16 ms per batch** over 15 alternating pairs. The benchmark also compared complete responses for stale, missing and wrong-kind references. Five paired retained loads took **25.34 to 19.60 ms** on the forearm, **63.03 to 50.64 ms** on the head, **33.98 to 26.73 ms** on the doorway and **167.79 to 118.48 ms** on the smoothed head. The complete hatch bead edit improved from **40.42 to 28.45 ms** on reference and **44.78 to 32.79 ms** on the Metal configuration. [Reference batches](selection-lookup/check-refs.json) · [Batch driver](selection-lookup/check_refs.py) · [Native loads](selection-lookup/loads.json) · [Current-format control](selection-lookup/full-prefix.json) · [Hatch edits](selection-lookup/bead.json)

## Contact checks during document recovery

During a single ordinary native load, an unchanged triangle list can reuse its successful exact contact audit. The key includes ordered face and vertex IDs and represented coordinate bits. Structural and field validation still runs on each history state. Only complete audits enter the bounded, thread-local cache, which the loader releases at the end of the call.

Across seven alternating pairs, the retained forearm loaded in **19.53 to 16.51 ms**, the head in **52.52 to 46.24 ms**, the doorway in **27.17 to 24.85 ms** and the smoothed head in **124.07 to 112.81 ms**. The small current-format box was slower, **0.175 to 0.188 ms**. On the head, fresh-process median peak RSS measured 69.16 and 69.11 MiB for the archived file, and 42.45 and 42.55 MiB for the current-format file. A recomputed-checksum checkpoint with a corrupt historic corner field produced the same rejection as uncached validation. [Load samples](native-contact-reuse/loads.json) · [Small box](native-contact-reuse/full-prefix.json) · [Memory samples](native-contact-reuse/memory.json)

## Publishing an inspected edit

An ordinary prepared transaction owns the entire validated candidate mesh and offers a read-only preview. Commit consumes the token after checking document ownership, revision and request identity. A candidate with corrupt executor output still fails during preparation.

In nine paired prepare-and-commit runs on the 512-face hatch bead, CPU reference commit took **2.12 to 0.38 ms**, and the two calls together took **28.71 to 26.85 ms**. On the Metal configuration commit took **2.33 to 0.41 ms**, with **33.43 to 31.13 ms** for both calls. Preparation itself took 26.53 and 26.45 ms on reference and 31.03 and 30.75 ms with Metal. Each trial checked the published mesh, ring positions, replayed receipt and complete native bytes. [Stage samples and checks](ordinary-commit/prepare-commit.json) · [Replay](ordinary-commit/commit_timings.py)

On the 62-module editable assembly, reference preview measured 26.55 to 25.50 ms and apply measured 17.23 to 15.95 ms over three pairs. Both releases loaded the same archived source. The driver compared their complete migrated checkpoints before editing and confirmed byte-for-byte preview privacy against that current-format baseline. The four-hole plate measured 198.03 to 194.25 ms over six pairs. [Assembly workflow](ordinary-commit/hatch-assembly.json) · [Assembly replay](ordinary-commit/live_edit.py) · [Plate](ordinary-commit/plate.json)

## Direct comparison against the starting release

These measurements compare the release from the start of the overnight run directly with the release containing ordinary prepared-token publication. Across eight alternating reference pairs, resizing the four-hole mounting plate took **2,038.74 to 194.53 ms (10.5×)**. Both versions produced the same 140 vertices, 212 edges, 74 polygon faces and 292 physical triangles. The independent volume, aperture rays, overlap rejection, receipt and final mesh matched. The native comparison verified both checksums, the append-only capability list and equality of the remaining payload. [Plate measurements](cumulative-before-trim/plate.json) · [Plate replay](cumulative-before-trim/resize_plate.py)

| Retained CPU reference asset | Load with history, before → after | Full contact inspection, before → after |
| --- | ---: | ---: |
| Forearm housing | 184.95 → 16.03 ms | 4.10 → 0.84 ms |
| Character head | 535.92 → 46.19 ms | 1.94 → 0.39 ms |
| Sci-fi doorway | 273.36 → 24.33 ms | 4.17 → 0.81 ms |
| Smoothed head, 1,376 quads | 1,760.51 → 113.21 ms | 21.95 → 6.23 ms |

Each asset had seven alternating pairs. The contact and mesh-quality timings started with a resident mesh. The load timing included the retained history. All complete response bytes matched for each compared query and final mesh. [Raw asset measurements](cumulative-before-trim/four-assets.json) · [Asset replay](quad-fold/quad_assay.py)

## Cutting a painted housing on an inclined plane

Ordinary modeling programs can trim count-checked closed components and keep named descendants of cut faces and edges. Two edits to the chamfered through-port housing produced 51 vertices, 146 edges, 95 faces and 102 physical triangles, including 34 cap triangles. The measured volumes were 7.352864604 and 9.196614614 cubic units. Maximum coordinate errors were 5.61×10⁻⁸ and 5.82×10⁻⁸ within the authored 10⁻⁷ limit. Both executor configurations passed field interpolation, partial-edge ancestry, preview, replay, old-reader rejection and embedded asset recovery. [Workflow](plane-trim/workflow.json) · [Modeling guide](../../docs/plane-trim.md)

The intended cap is tested before its coordinates are rounded. On a protected sheet, its exact overlap was 1/16 square unit, yet the published cap would have cleared the sheet by 3.64×10⁻⁹ to 8.24×10⁻⁹ units. Both configurations rejected this case and a crossing sheet. They accepted a sheet inside the bore and sheets displaced one binary32 step from the ideal plane in either direction. [Exact overlap](plane-trim/ideal-cap-overlap.json) · [Five sheet cases](plane-trim/plane-sheet-first.json) · [Sheet replay](plane-trim/plane_sheet_workflow.py)

A second asymmetric sleeve with parallel pitched mounts accepted **zero** coordinate error on both sides and both configurations. Including the untouched box crossing the same plane, the halves enclosed 4.310546875 and 12.431640625 cubic units. All four outputs reopened on the other executor. On a flat-ended variant the negative half passed and the positive half reached the local rounding limit. At vertex 155 the first failing coordinate needed 3.54×10⁻⁸ units of rounding, above the 3.13×10⁻⁸ local limit. [Measured bound](plane-trim/flat-sleeve-diagnostic.json) · [Pitched sleeve](plane-trim/parallel-mount-trim.json) · [Flat-ended sleeve](plane-trim/flat-sleeve-initial.json) · [Negative-side geometry checks](plane-trim/asymmetric-negative.json)

### Ordinary preparation on editable meshes

One preparation now shares successful contact checks across matching geometry during that preparation. The head fixture changes all 1,376 quad face materials. The runner compares every vertex, edge, face, corner attribute, receipt, replay and checkpoint against the prior release. Each pair uses the same quality and contact policies.

| Workflow | Previous median | New median |
| --- | ---: | ---: |
| Head material edit, reference | 93.91 ms | 84.87 ms |
| Head material edit, Metal recipe executor | 95.20 ms | 87.39 ms |
| Hatch bead prepare and commit, reference | 26.84 ms | 23.24 ms |
| Hatch bead prepare and commit, Metal recipe executor | 30.77 ms | 27.52 ms |
| Four-hole plate resize, reference | 188.55 ms | 123.15 ms |

Peak process RSS for reference load, paint and mesh read was 29.75 to 30.50 MiB. The paint, bead, plate and memory measurements used seven, nine, six and five balanced pairs respectively. Geometry checks ran on CPU for both executors. [Paint](ordinary-prepare/paint.json) · [Bead stages](ordinary-prepare/stages.json) · [Plate](ordinary-prepare/plate.json) · [Memory](ordinary-prepare/memory.json)

### Precise commit and shell-edit controls

The 160-triangle hollow-solid edit went from 72.06 to 67.81 ms over nine paired reference trials when consuming an already validated precise token. The repeated shell thickness edit went from 6.25 to 6.63 ms on reference and 8.14 to 8.55 ms on the Metal recipe executor. Each executor ran nine pairs of 12 edits. Published binary64 mesh values, physical bounds, rejected edits and final native bytes matched. The shell control regressed in this comparison. [Hollow edit](precise-commit/hollow.json) · [Shell edits](precise-commit/shell.json)

For the flat-ended housing, an independent precise cut identified the smallest positive-side triangle on the cap. Its altitude is 0.01563574, giving a local conversion limit of 3.12715e-8. The largest exact-to-binary32 displacement among all 32 section vertices is 5.85589e-8. The opposite side connects the same ring vertices differently. Its smallest cap triangle has an altitude of 0.03887055. These measurements identify a possible connectivity improvement for the rejected positive cut. [Limiting triangles](plane-trim/flat-conditioning.json) · [Exact error and bounds](plane-trim/flat-conditioning-bound.json)

### Sections from published geometry and private edits

An ordinary session can now read a cross-section from a live program or preview token. The ported housing produced a five-corner rim, a four-corner bore, 17 contributing face IDs and a physical area of 7.44667321. Editing the derived gasket from 3/32 to 1/8 thickness preserved a closed annulus. A second eight-corner housing gave a 3/32-thick gasket with measured volume 0.790533639 against 0.790533646 expected. The gasket fixtures use the section’s local plane frame. [Port workflow](ordinary-section/ported-housing.json) · [Independent gasket](ordinary-section/gasket.json)

A two-component read moved only the box by 0.75 in a private candidate. Each result reported 20 contributing faces, scoped to its own revision, and the projected areas both equaled 2143/256 exactly. The checkpoint stayed byte-identical across reads. Committing produced the same section as the preview on both reference and Metal recipe executors. Section computation runs on CPU. [Private geometry checks](ordinary-section/private-regions.json)

### Polygon boundary validation

Polygon edge validation uses membership tables and checks three- and four-corner faces directly for repeated vertices. It still visits faces and stored edges in their original order. Nine balanced reference pairs produced the following median times for a complete contact inspection.

| Asset | Previous | New |
| --- | ---: | ---: |
| forearm | 0.793 ms | 0.757 ms |
| head | 0.392 ms | 0.360 ms |
| doorway | 0.783 ms | 0.737 ms |
| head1376 | 7.185 ms | 6.657 ms |

The 1,376-quad material edit took 88.79 to 85.76 ms on explicit-reference. The 1,376-quad material edit took 89.83 to 89.13 ms on wgpu recipe construction + CPU logical planning/validation. The plate control took 123.23 to 123.81 ms. Each trial compared the full published result under the same policy. [Contact inspections](boundary-validation/meshes.json) · [Head edits](boundary-validation/paint.json) · [Plate](boundary-validation/plate.json) · [Peak RSS](boundary-validation/memory.json)

### Cut one component beside a holed polygonal part

The ordinary trim and section operations now accept a selected tri/quad housing alongside an unselected gland with two holed polygon caps. Direct and selection edits preserved the gland’s IDs, edge endpoint order, UVs and colors. Regenerating the editable program preserved its physical fields on both reference and Metal. Total volume was 13.986999609 against 13.986999512 expected at the first pose, and 17.032409676 against 17.032409668 expected after raising the housing and cutting through its midplane. Both ordinary and embedded asset checkpoints reopened successfully. All 16 frozen earlier-domain comparisons matched. [Workflow](mixed-component-trim/workflow.json) · [Compatibility](mixed-component-trim/frozen-compatibility.json) · [Independent volume](mixed-component-trim/protected-volume.json)

Two of four surveyed edits reached the local precision limit on this release and rejected on both executors. The recorded cases include the cutter at 1.25 in a height-3 housing, where the reported displacement exceeded its local limit despite fitting the authored error allowance. [Pose survey](mixed-component-trim/pose-survey.json)

### Replaying a precise feature stack after many edits

Preparing a thickness edit now constructs the private replay state directly. On the 32-edit shell, median peak process memory fell from 23.78 to 20.28 MiB across five reference pairs. At four edits it fell from 17.89 to 17.25 MiB. Receipts, physical bounds and mesh responses matched at both depths. [Peak RSS samples](precise-edit-history/memory.json)

Across seven pairs of 24 shell edits, median subsequent-edit latency went from 5.96 to 5.66 ms on reference and 7.82 to 7.62 ms with Metal recipe construction. The independent hollow edit went from 63.23 to 63.78 ms. A fresh nine-pair comparison against the release preceding the precise commit change measured 6.13 to 5.70 ms on reference and 7.88 to 7.57 ms with Metal for the 12-edit shell. This recovers the earlier measured shell regression on that workload. [24 edits](precise-edit-history/shell24.json) · [Hollow edit](precise-edit-history/hollow.json) · [Cumulative 12-edit comparison](precise-edit-history/shell12-cumulative.json)

### Both sides of the flat-ended ported housing

The positive cut now succeeds by reconnecting the same section vertices using the opposite cap's triangulation. Its volume on both executors was 11.507141053 against 11.507141113 expected, with the bore clear and the original corner fields preserved. The negative cut still measured 9.295593359 against 9.295593262 expected. Exact sheet contact and a transverse obstruction both rejected. Separate controls confirmed clearance on either side and through the port. Fourteen earlier-domain comparisons matched their previous responses, including diagnostics. The other two captured the newly successful positive cut on each executor. [Geometry](conditioned-caps/physical.json) · [Contact cases](conditioned-caps/contacts.json) · [Compatibility](conditioned-caps/compatibility.json)

Seven balanced pairs measured the previously successful five-corner and protected-gland edits. The four medians ranged from 0.3% faster to 0.8% slower. Each pair checked the whole published mesh and native checkpoint. [Edits and timing samples](conditioned-caps/legacy-edit-times.json)

### Global identity checks on ordinary polygon meshes

The validator checks the extrema of the three ordered entity maps. When their ID ranges overlap, it checks the overlapping pairs by walking their sorted keys. This preserves the global uniqueness and high-water checks without constructing a set of every ID. A first implementation retained the old set for overlapping ranges and measured a 6% forearm contact regression. The version using sorted keys reduced the median of all eight quality and contact reads across four retained assets. Nine balanced public JSONL pairs ran per asset and operation. [First implementation](id-validation/initial-range-only.json) · [Per-asset paired results](id-validation/meshes.json)

On the 1,376-quad head, quality inspection went from 4.772 to 4.496 ms and contact inspection from 6.460 to 6.233 ms. Native-load changes ranged from 0.4% faster to 0.9% slower. The head paint control was 1.1% slower on reference and 0.6% slower with Metal recipe construction. Plate editing measured 130.47 to 130.41 ms. Median peak RSS for the reference paint process was 29.81 to 29.92 MiB. [Paint edits](id-validation/paint.json) · [Plate](id-validation/plate.json) · [Memory](id-validation/memory.json)

### Native precise checkpoint verification

A visible entry appears in both the undo history and the retained request registry. The reader and writer now reuse its verified command replay only after checking byte equality between those records. Abandoned entries still receive their own replay and parent-reachability checks. Recomputed-checksum corruption tests passed. Seven alternating reference pairs produced these medians, including full file validation and atomic writes.

| Precise asset | Load, before → after | Save, before → after |
| --- | ---: | ---: |
| Hollow housing | 154.80 → 82.38 ms | 165.84 → 99.55 ms |
| Shell with 13 edits | 166.89 → 86.02 ms | 183.59 → 101.74 ms |
| Shell with three abandoned edits | 160.89 → 91.66 ms | 175.78 → 107.03 ms |
| Historical 1,023-face solid, 12.82 MB | 754.14 → 484.84 ms | 801.98 → 535.94 ms |
| Historical canopy, 9.41 MB | 1,255.80 → 639.88 ms | 1,303.45 → 689.18 ms |

Each saved checkpoint matched the original bytes. The assay also compared full historical replay responses and all binary64 position and binary32 attribute values. The macOS canopy samples were collected in a separate run before the change. [Paired samples and hashes](precise-native-replay/measurements.json) · [Profiler observations](precise-native-replay/canopy-samples.json) · [Driver](precise-native-replay/paired_files.py)

### Vertex-fan validation on precise meshes

The validator now records each vertex's incident faces and edges in one mesh traversal. It still checks oriented edge incidence, boundary degree and connected face fans in the original diagnostic order. On the 1,023-face historical solid, seven paired checkpoint loads went from 509.56 to 370.45 ms and saves from 538.32 to 398.25 ms. The smaller canopy went from 666.83 to 653.46 ms for load and 698.72 to 683.66 ms for save. Both files round-tripped byte for byte. [Native samples](precise-vertex-fans/native.json)

Subsequent shell edits measured 5.898 to 5.904 ms on reference and 7.746 to 7.684 ms with Metal recipe construction. The 160-triangle hollow edit measured 66.12 to 68.03 ms. These smaller edits received little benefit from the indexing change. [Shell edits](precise-vertex-fans/shell.json) · [Hollow edit](precise-vertex-fans/hollow.json)

### Precise quad and shell predicates

Exact quad-fold, projected-turn and shell-nesting calculations now use a shared power-of-two unit chosen from their binary64 inputs. Nested shells share the same unit. The Rust tests compare with the previous full-width integer calculation on 1,000 turns, collinear and touching edges, and nested cavities at three coordinate scales.

Across seven paired runs, the 1,023-face solid loaded in 336.28 ms versus 357.51 ms and saved in 369.64 ms versus 397.98 ms. The historical canopy loaded in 582.73 ms versus 650.30 ms and saved in 610.22 ms versus 682.82 ms. Both round trips reproduced the original bytes. [Native samples](precise-dyadic-predicates/native.json)

Subsequent shell edits fell from 5.963 to 4.548 ms on reference and from 7.638 to 6.221 ms with Metal recipe execution. The CPU hollow-enclosure edit fell from 62.02 to 55.56 ms. Separate flat-trim controls checked positive and negative caps, through-bore and solid rays, protected geometry and reopening on the opposite executor. [Shell edits](precise-dyadic-predicates/shell.json) · [Hollow edit](precise-dyadic-predicates/hollow.json) · [Flat-trim geometry](precise-dyadic-predicates/flat-trim.json)

### Contact checks on authored binary64 geometry

The validator now certifies shared-simplex and separating-edge cases directly in the original binary64 geometry. It uses exact identity and coincident-position checks for shared vertices. The projected orientation filter accepts only signs that exceed its roundoff bound. Coordinates outside its certified exponent range and uncertain signs go through the exact integer witness checks. A 512-pair differential in both orders compared reported intersection classes against the independent full-width integer implementation. Ten public trim trials exercised contact, small clearances, transverse intersections and an open bore across both executors. [Public contact trials](binary64-contact/contacts.json)

Seven alternating reference pairs on the same files and validation policy reduced the 1,023-face solid’s median load from 332.42 to 84.72 ms and save from 369.62 to 128.59 ms. The canopy fell from 561.54 to 129.86 ms for load and from 617.18 to 169.17 ms for save. The files reopened and saved byte for byte. [Native samples](binary64-contact/native.json) · [Canopy sampling profile](binary64-contact/canopy-profile.json)

Subsequent shell edits went from 4.680 to 1.411 ms on reference and from 6.341 to 2.164 ms with Metal recipe construction. The hollow enclosure went from 55.95 to 15.95 ms on reference. The 512-face bead edit went from 23.11 to 13.23 ms on reference and 26.15 to 17.25 ms with Metal. The contact calculation runs on the CPU in both modes. [Shell edits](binary64-contact/shell.json) · [Hollow enclosure](binary64-contact/hollow.json) · [Hatch bead](binary64-contact/bead.json)

### Associative section extrusion

A live construction program can now extrude a separate spacer from a selected through-port. The section follows its source geometry in world space and retains the original faces and their attributes. Direct, selected and editable program routes passed on reference and Metal, including private preview, stale or partial selection rejection, undo, replay and native recovery. Old readers rejected documents and embedded assets that required the new operation. The annular spacer has 24 logical faces, 32 positively oriented UV triangles and 18 UV seams. [Workflow and backend comparisons](section-extrusion/workflow.json) · [Modeling guide](../../docs/extrude-section.md)

An independent edit widened only the upper bore half-width from 3/8 to 5/8. At a fixed section height of 3/2 the spacer volume changed from 11425/8192 to 5375/4096. A ray at the old inner rim changed from two material hits to a clear aperture. A second ray kept both hits. Undo, redo and reopening on the opposite executor reproduced both states. Separate control cases verified strict separation along an oblique normal, intersection rejection and a positive authored gap that closes when published. [Bore edit](section-extrusion/bore-edit.json) · [Independent driver](section-extrusion/bore_edit.py) · [Direct checks](section-extrusion/direct-limits.json) · [Program checks](section-extrusion/program-limits.json)

### Projected turns of precise quads

The exact normals calculated for a quad’s fold test also supply two of its four projected corner signs. The validator computes the other two once and reuses the cyclic signs for both crossing and endpoint-touch checks. Tests cover 6,561 arrangements of projected corners and compare both diagonal choices on all three projection axes to an independent integer oracle.

Across seven paired runs the canopy loaded in 107.10 ms versus 129.12 ms and saved in 137.45 ms versus 158.05 ms. The 1,023-face solid loaded in 76.65 ms versus 87.05 ms and saved in 113.12 ms versus 121.56 ms. Both archives round-tripped byte for byte. Subsequent shell edits measured 1.070 ms versus 1.449 ms on reference and 1.739 ms versus 2.152 ms with Metal. The hollow edit measured 13.90 ms versus 16.21 ms on reference. [Native samples](precise-quad-turns/native.json) · [Shell edits](precise-quad-turns/shell.json) · [Hollow edit](precise-quad-turns/hollow.json)

### Reusing validated triangles during precise publication

A precise publication retains the validated target triangles while checking decoded executor coordinates. When every coordinate matches its private target bit for bit, the validator reuses the target’s geometry checks. Every changed coordinate triggers validation of the actual published mesh. The publication audit and triangle orientation check run in both cases. A regression test placed two triangles less than one binary32 spacing apart. A decoded change that halved their gap passed, true contact failed and an excessive displacement failed.

Across seven paired runs the historical canopy’s reference load fell from 105.91 to 94.61 ms and its save from 134.35 to 126.15 ms. The 1,023-face file changed from 75.78 to 75.11 ms for load and 111.69 to 110.02 ms for save. Both saved files were byte-identical. Subsequent shell edits fell from 1.049 to 0.889 ms on reference and 1.752 to 1.586 ms with Metal. The hollow enclosure fell from 13.50 to 13.05 ms. Five paired runs at 32 shell edits measured median peak RSS of 21,512,192 and 21,463,040 bytes. [Native samples](precise-publication/native.json) · [Shell edits](precise-publication/shell.json) · [Hollow edit](precise-publication/hollow.json) · [Memory samples](precise-publication/memory.json)

### Precise request retries and retained history

A private prepared edit, visible history entry and request registry can share one immutable precise entry. On native load the two serialized copies are validated against each other and replayed before sharing. Across seven alternating pairs of 16 historical retries after undo, median receipt latency on the 1,023-face solid fell from 0.346 to 0.115 ms, and on the canopy from 1.013 to 0.910 ms. Historical previews, conflicting request IDs and current geometry were checked separately. [Retry samples and recovery checks](precise-history-sharing/retries.json)

At 32 successive shell edits median peak RSS fell from 21,463,040 to 19,578,880 bytes over five pairs. Subsequent edits changed from 0.849 to 0.833 ms on reference and 1.545 to 1.504 ms with Metal. Native overhead increased on these fixtures. The solid’s load went from 75.90 to 76.37 ms and save from 109.97 to 110.38 ms. Canopy load went from 96.92 to 101.86 ms and save from 124.51 to 125.79 ms. Both files round-tripped byte for byte. [Memory samples](precise-history-sharing/memory.json) · [Shell edits](precise-history-sharing/shell.json) · [Native samples](precise-history-sharing/native.json)

### Triangle separation on tilted surfaces

When two triangles overlap in every coordinate projection, their supporting planes can still separate them. The contact validator now tests whether every unshared vertex lies strictly on the same side of a supporting plane. A determinant sign must exceed its floating-point error bound. Uncertain signs fall through to the existing exact contact test. Checks include intersecting and separated tilted triangles, coplanar overlap, a near-cancellation case and differential comparisons with exact integer witnesses. The authored cap contact still failed and a ray through the open bore still passed on reference and Metal. [Contact controls](triangle-support-planes/contacts.json)

Across seven pairs, reference load and save on the historical canopy fell from 94.86 to 83.36 ms and from 122.54 to 111.24 ms. Both historical files round-tripped byte for byte. A hollow edit fell from 12.99 to 12.05 ms and the 512-face bead edit from 12.99 to 12.40 ms on reference and 17.19 to 16.34 ms with Metal. Subsequent small shell edits rose from 0.846 to 0.856 ms on reference and 1.560 to 1.583 ms with Metal. Full contact inspection improved on all four ordinary assets. Quality inspection on the 1,376-face head rose from 4.77 to 4.88 ms. The timings cover public commands on these fixtures. [Historical files](triangle-support-planes/native.json) · [Bead](triangle-support-planes/bead.json) · [Hollow edit](triangle-support-planes/hollow.json) · [Shell edits](triangle-support-planes/shell.json) · [Ordinary assets](triangle-support-planes/4assets.json)

### Shell a plate with two named ports

Straight, chamfered and sampled round rims preserved the switch and lead apertures as named polygon holes. The round plate has 86 logical faces, 196 physical triangles and no boundary edges. Increasing thickness from 1/4 to 3/8 added 37/8 to its volume. Both reference and Metal reproduced the expected wall depths, open bores and front/back corner fields. The workflow also covered direct and selected edits, program regeneration, retries and reopening ordinary and embedded asset files. A second fixture extended one outer edge of the plate into a neighboring face and checked intermediate rim depths on the connected sheet. [Modeling guide](../../docs/shell-holed-sheet.md) · [Public workflow](holed-sheet-shell/workflow.json) · [Connected sheet](holed-sheet-shell/connected-sheet.json)

A protected triangular shim exposed an intersection that binary32 rounding could hide. The intended back surface crosses the shim at x = 16019/4096, inside the plate’s outer edge at x = 4. Both executors rejected this edit and accepted the shim one binary32 step lower. [Before the fix](holed-sheet-shell/before-contact-fix.json) · [After the fix](holed-sheet-shell/intended-contact.json)

### Ordinary part history during repeated assembly edits

A local part edit now shares immutable history entries when it forks a document. On a 62-module hatch, seven pairs of 16 alternating width edits reduced median latency across the last four edits from 15.78 to 14.43 ms on reference and from 16.93 to 15.74 ms with Metal. Live process memory immediately after edit 16 fell from 149.0 to 91.9 MiB on reference and 170.4 to 111.1 MiB with Metal. These are process samples before mesh readback. A single warm reference preview measured 23.41 versus 23.37 ms, and a single warm apply measured 14.48 versus 14.13 ms in three paired runs. [Long edit samples](ordinary-history-sharing/long-hatch.json) · [Single-edit samples](ordinary-history-sharing/short-hatch.json)

Both binaries read the same historical asset. Checks compared panel and seal meshes, 496 clip placements and tangents, source hierarchy, retries after undo and an abandoned edit after reopening on the other executor. The branched asset files and ordinary JSON schema matched across binaries. For the private preview check, both readers first saved the migrated input with the current writer, then reproduced those exact bytes after preview. [Historical fixture comparison method](ordinary-commit/live_edit.py)

### Cut and fit a two-piece housing

The ordinary `parting_cut` operation keeps both halves of a tapered hollow housing and removes a centered kerf. At two widths, each half matched the physical triangles, volume and bore of its independently trimmed counterpart. Reversing and scaling the plane normal exchanged the named sides and cap materials. Crossing source edges retained one child on each half with its authored seam and crease. Both executors rejected a pair of individually acceptable trims whose joint rounding error exceeded the limit by a factor of 180.8. An unselected triangle in contact with either intended cap also rejected even where binary32 coordinates showed a gap. [Modeling guide](../../docs/parting-cut.md) · [Public API and recovery](parting-cut/workflow.json) · [Housing](parting-cut/housing.json) · [Reversed plane](parting-cut/reversed-housing.json) · [Source fields](parting-cut/source-fields.json) · [Joint precision](parting-cut/joint-conversion.json) · [Hidden contact](parting-cut/hidden-contact.json)

A three-piece assembly exercised the new cut together with section extrusion. A single width parameter controls both castings and a removable annular gasket. Narrowing the kerf from 5/8 to 5/16 halved the gasket volume from 925/512 to 925/1024 and reduced the measured clearance on each side from 5/32 to 5/64. Rays from each clearance hit the expected cap and gasket materials. The central bore stayed open. Private preview, undo, redo and reopening on the opposite executor reproduced the expected physical states. The earlier workflow constructed the upper casting independently with 16 authored vertex expressions. [Fitted assembly](parting-cut/fitted-gasket.json) · [Manually reconstructed casting](parting-cut/manually-rebuilt-housing.json)

### Reuse the evaluated component in owned sweeps

When an open or closed sweep appends an owned profile, the local planner can return the component it already evaluated. The composed mesh still receives its full validation and the configured executor still constructs and checks its output. A hollow sweep placed around a protected cube passed with a bore one binary32 step wider than the cube. Exact contact and a bore one step narrower rejected on reference and Metal, for both straight and cyclic paths. [Physical clearance controls](owned-sweep-evaluation/physical-clearances.json)

On the 62-module hatch, seven pairs of eight alternating width edits reduced median latency across the last four edits from 14.24 to 13.41 ms on reference and from 15.73 to 14.87 ms with Metal. In three separate pairs, a single warm reference preview fell from 22.90 to 22.23 ms and a single apply from 14.10 to 13.74 ms. The protected wall and clip, panel and seal meshes, and native history checks matched. [Repeated edits](owned-sweep-evaluation/hatch.json) · [Single-edit samples](owned-sweep-evaluation/first-edit.json)

### Repeated surface measurements

Ordinary documents now build one spatial index on the first ray or nearest-surface query and reuse it on their published geometry. A commit, undo or redo clears it. Preparing a private edit leaves published reads available. Opening another checkpoint creates its own index, including when two branches share the same saved document ID and revision.

On the 1,376-face head, the first nearest query measured 4.49 ms before and 4.45 ms after. A subsequent batch of 33 ray and nearest queries fell from 134.80 to 1.00 ms. A single native `measure_geometry` call with 32 ordered physical checks fell from 131.13 to 5.68 ms. On the 76-face forearm these same batches went from 10.69 to 0.92 ms and from 10.10 to 0.99 ms. These are medians of seven paired CPU sessions. All returned faces, triangles, distances, hit points, approximation flags and miss results matched. The native measurement policy used axis-extremal vertices with independently known distances and outward rays with known misses. [Per-pair timings and checks](published-spatial-queries/reads.json) · [Reproduction driver](published-spatial-queries/spatial_read_pairs.py)

Two same-revision OBJ replacements returned the correct heights on reference and Metal. Branch, private-prepare, retry, undo and redo tests exercised the same query path. A separate five-pair edit on the head measured 88.12 to 85.83 ms on reference and 89.40 to 87.26 ms with Metal. [Replacement controls](published-spatial-queries/replacements.json) · [Edit controls](published-spatial-queries/edits.json)

### Standard operation planning

The standard planner now validates its input once and passes that same geometry to its private evaluation step. The public evaluator still rejects caller-supplied invalid source meshes. The output and executor checks still run. Eight paired mounting-plate reference workflows fell from 122.85 to 107.08 ms with the same 140 vertices, 292 triangles, closed surface and analytical volume. Seven paired 1,376-face paint edits fell from 84.46 to 80.85 ms on reference and from 86.27 to 81.75 ms with Metal. Three paired hatch edits showed smaller differences. [Plate workflow](standard-plan-source/plate.json) · [Paint edits](standard-plan-source/paint.json) · [Hatch edits](standard-plan-source/hatch.json)

### Raising a perforated curved patch

An ordinary edit now raises a connected triangle or quad patch around explicitly named holes. On a warped two-port housing, a half-unit lift increased the exact volume by 13/2. A finish applied through the sensor-wall output painted its four faces. The coolant walls retained their original material. Both bores stayed open after reversing the roof warp and halving the lift, undoing and redoing the edit, and reopening on the opposite executor. All six axial orientations gave the same inverse-rotated mesh. [Editable workflow](perforated-region-extrusion/editable-two-port.json) · [Direct targets](perforated-region-extrusion/direct-rims.json) · [Orientation checks](perforated-region-extrusion/axial-poses.json)

A protected triangle crossed the intended cap while all three of its vertices lay below the rounded cap. Reference and Metal rejected the crossing, and accepted both one-step clearance controls. A separate warped-quad bezel exercised scale, twist, rim fields and recovery. [Represented clearance](perforated-region-extrusion/represented-clearance.json) · [Intended contact](perforated-region-extrusion/intended-contact.json) · [Bezel workflow](perforated-region-extrusion/workflow.json) · [Operation and limits](../../docs/extrude-perforated-region.md)

### Profile boundaries and cap triangulation

The precise profile code can discard strictly disjoint segment bounds before evaluating orientation. Segments with overlapping bounds still use exact binary64 orientation signs. On a flange with six named apertures and 44 profile corners, seven matched construction pairs fell from 100.21 to 62.43 ms on reference and from 103.79 to 68.82 ms with Metal. An edit from height 1.25 to 1.75 fell from 100.18 to 62.17 ms and from 104.28 to 65.27 ms respectively. Both caps had 54 triangles, material area 2393/16 and all six open bores. Both releases restored the same empty precise document before each trial and produced identical saved bytes after construction and replay. [Flange samples and physical checks](profile-segment-tests/flange.json) · [Reproduction driver](profile-segment-tests/perforated_flange_pairs.py)

The smaller enclosure draft also improved, from 3.19 to 2.77 ms for reference construction and 6.42 to 6.07 ms with Metal. Hollow enclosure construction fell from 9.13 to 8.67 ms on reference and 13.44 to 13.16 ms with Metal. The unchanged enclosure oracle checks physical vertices, signed volume, manifold fans, material and corner fields. [Enclosure trials](profile-segment-tests/enclosure.json) · [Enclosure driver](profile-segment-tests/profile_solid_pairs.py)

### Explicit intersection queries

An ordinary document now shares its current triangle index across ray, nearest and full intersection queries. Each public interference query still visits candidate pairs and returns the same ordered contact witnesses. The first audit of the 1,376-face head took 5.80 ms before and 5.79 ms after. Five subsequent full audits fell from 28.41 to 8.46 ms in seven matched pairs. The nearest read after building the index fell from 4.12 to 0.08 ms. On the forearm the first audit went from 0.91 to 0.89 ms, and five following audits from 3.85 to 2.25 ms. [Cold and warm timings](published-contact-audit/cold-warm.json)

On four retained assets, each warm full interference query improved, including the doorway from 0.67 to 0.27 ms. Full mesh quality reports and ordered audit results were identical. Exact triangle contacts, the 64-diagnostic limit, pair-budget exhaustion and the hidden cap-contact controls still passed. [Four-asset comparisons](published-contact-audit/assets.json) · [Physical cap controls](published-contact-audit/cap-controls.json)

### Live geometry measurements

The ordinary measurement request now prepares the mesh fields that its evaluator reads. On seven matched pairs of reference sessions, a 32-probe measurement on the 1,376-face head fell from 5.45 to 3.12 ms. The forearm went from 0.93 to 0.68 ms. Independent raw queries on the head took 0.97 and 1.01 ms. The control restored the same native document identity and compared full inspection, successful measurements and rejected measurements on empty, open two-port and closed genus-two geometry on reference and Metal. [Paired samples](measurement-snapshot/paired.json) · [Physical controls](measurement-snapshot/controls.json)

### Exact cap predicates for swept profiles

Cap triangulation now uses a smaller shared exact integer unit for its visibility tests and reuses the existing exact orientation predicate. Across seven paired six-port flange trials, reference construction fell from 66.42 to 39.55 ms and height editing from 68.14 to 39.17 ms. With Metal recipe construction those timings fell from 70.95 to 44.88 ms and from 67.93 to 42.38 ms. Hollow enclosure editing on Metal increased from 13.38 to 13.97 ms in this sample. The narrow hairpin tests preserved the original rejections and accepted the wider clearance controls. [Flange samples](profile-exact-units/flange.json) · [Enclosure samples](profile-exact-units/enclosure.json) · [Clearance controls](profile-exact-units/hairpin.json)

### Precise native history checks

The precise writer can recognize when the request registry and history refer to the same immutable entry. Comparing content also avoids copying the mesh when its identity counter already agrees. Across seven paired reference runs, saving the 1,023-face archived mesh fell from 105.56 to 101.49 ms, and saving the canopy fell from 110.14 to 104.75 ms. Loading the former took 73.10 and 73.17 ms. Native writer hashes, retained requests and physical checks matched across all five fixtures, and all 56 focused precise document tests passed. [Paired timings and fixture hashes](precise-registry-identity/paired.json)

### Exact rounding experiment

We reverted a change that used a floating estimate to locate the adjacent binary32 values before proving the bracket exactly. It passed the exact rounding oracle and the hidden cap-contact controls. Across seven pairs, five-corner edit medians moved from 172.31 to 174.99 ms on reference and 181.64 to 179.87 ms with Metal. Protected gland edits went from 208.02 to 210.73 ms on reference and 215.57 to 214.02 ms with Metal. Those results gave no consistent end-to-end benefit. [Matched edit timings](rational-publication-trial/paired.json) · [Cap controls](rational-publication-trial/cap-controls.json)

### Insetting a curved surface around two openings

The direct inset operation offset a roof with a 3:4 slope by an intrinsic width of 5/64. At depth −5/128, all 24 cap vertices matched the independently derived coordinates, both through-bores stayed open and the material volume decreased by exactly 232975/393216 on reference and Metal. On a painted saddle, a 1/8-width, 1/8-depth recess passed. A 1/16-width, 1/32-depth recess exceeded its binary32 placement limit and rolled back. [Sloped roof](perforated-surface-inset/sloped-intrinsic.json) · [Curved poses](perforated-surface-inset/painted-curved-poses.json) · [Placement witnesses](perforated-surface-inset/placement-witnesses.json)

A protected sliver crossed the intended surface while clearing its rounded mesh. Both executors rejected that edit and accepted clearances on either side. A separate upward offset folded ten wall triangles in projection and was rejected independently of the contact test. [Represented sliver](perforated-surface-inset/rounded-shim-control.json) · [Intended contact](perforated-surface-inset/intended-shim.json) · [Fold rejection](perforated-surface-inset/fold-control-initial.json)

The editable inset workflow passed on reference and Metal. Changing both width and the source warp produced a closed 148-triangle housing on each executor. Rays hit each named band and passed through both ports. Eight invalid edits rolled back. Ordinary and asset files reopened on the opposite executor, and ordinary undo and redo recovered the narrow and wide poses. Four full result meshes matched bit-for-bit across executors. [Workflow and native recovery](perforated-surface-inset/workflow.json) · [Final fold diagnostic](perforated-surface-inset/fold-control.json) · [Final clearance controls](perforated-surface-inset/final-shims.json)

### Exact clearance on corrugated sheet stock

A 61-point roof section sweeps into 60 corrugated panels. Clearance evaluation now uses one exact dyadic unit sized for that section. In seven matched pairs, reference construction went from 6.38 to 4.91 ms and depth editing from 6.27 to 4.86 ms. With Metal recipe execution, construction went from 9.84 to 8.31 ms and editing from 7.27 to 6.07 ms. Each sheet kept 122 vertices, 122 boundary edges, UV1 and the independently calculated sloping area. Six-port flange reference construction changed little, from 40.65 to 40.60 ms. [Roof timings and physical checks](profile-clearance-units/roof.json) · [Flange timings](profile-clearance-units/flange.json) · [Enclosures](profile-clearance-units/enclosure.json) · [Tight-gap controls](profile-clearance-units/hairpin.json)

### Precise checkpoint encoding

The writer reuses its checksum input for typed checkpoint decoding and retains the prior decoding path as a fallback. Across seven reference pairs, saving the 1,023-face archive fell from 110.52 to 98.96 ms and the canopy from 112.93 to 103.03 ms. The hollow solid took 25.01 and 25.06 ms. The five comparisons matched canonical writer bytes and physical results. All 57 focused precise native tests passed, including binary32 signed zero, a subnormal and an identity above 2⁵³. [Native save and load trials](precise-checksum-payload/paired.json)

### Boolean pockets with independently painted faces

An opt-in solid Boolean transfers per-face affine lightmap UVs and vertex colors through a cut. The service-panel pocket kept its exact material volume of 44, 17 stock faces and five cut faces. A separate cutter fixture verified 20 corners with discontinuous charts, including eight opposite-parity rounding ties and 12 authored signed zeros. Changing one color by a single binary32 step made its face non-affine and the edit rolled back. Thirteen reference and Metal meshes matched bit-for-bit across edits and native recovery. The seven-pair legacy pocket control measured 4.55 and 4.57 ms for reference construction, and 8.72 and 8.55 ms with Metal. [Editable pocket and recovery](attributed-boolean/workflow.json) · [Corner fields](attributed-boolean/corner-fields.json) · [Independent body charts](attributed-boolean/body-charts.json) · [Legacy controls](attributed-boolean/legacy-comparison.json)

### Skipping distant profile edges

The exact clearance test can exclude two segments once their bounding boxes put them too far apart to change the certified minimum. Across seven pairs on the corrugated roof, reference construction fell from 5.06 to 3.83 ms and depth editing from 4.90 to 3.83 ms. With Metal recipe construction the corresponding medians fell from 8.57 to 7.37 ms and 5.81 to 4.91 ms. Six-port flange construction on reference fell from 40.42 to 38.51 ms. Hollow enclosure edit medians stayed within 0.01 ms on each executor. The comparisons preserved the published meshes, physical areas and near-contact decisions. [Corrugated roof](profile-clearance-bounds/roof.json) · [Six-port flange](profile-clearance-bounds/flange.json) · [Enclosures](profile-clearance-bounds/enclosures.json) · [Near-contact controls](profile-clearance-bounds/hairpin.json)

### Deriving a removable cover from a curved housing

A single face-region copy lifted the selected 26 roof triangles from a painted housing. It transferred all 78 UV and color corners, including signed zeros, and all 51 selected edge records. Shelling that copy inward by 1/8 produced two closed components with 200 physical triangles and two clear bores. Editing the lift from 1/2 to 3/4 regenerated the cover. Five complete meshes matched between reference and Metal, including resumed native edits. A separate fixture copied a single 12-corner polygon and preserved its two named holes. [Editable workflow](copy-face-region/workflow.json) · [Independent physical checks](copy-face-region/skin.json) · [Logical apertures](copy-face-region/logical-apertures.json)

Two protected slivers distinguish contact in the intended translation from contact introduced by binary32 publication. Each executor rejected both crossings and accepted the separated controls. Translation also rejects a nonzero displacement lost in binary64 addition, and a failing displacement component when another axis moves by a full unit. [Intended crossing](copy-face-region/intended-contact.json) · [Published crossing](copy-face-region/published-contact.json) · [Binary64 residual](copy-face-region/binary64-residual.json) · [Binary32 component ties](copy-face-region/binary32-ties.json)

### Reopening precise history

A visible history entry can reuse its predecessor’s validation after the loader proves their contents and allocator positions agree. Detached requests still receive their own validation. Across seven reference pairs, opening the 1,023-face archive fell from 75.94 to 67.65 ms and saving it from 101.13 to 94.08 ms. Saving the canopy fell from 103.09 to 98.39 ms. Saving the smaller hollow fixture rose from 23.69 to 23.88 ms. Five deliberately inconsistent files had valid checksums and matching copies in both history tables. Each rejected on the changed coordinate, crease, color or UV field and kept the live document intact. [Five matched native fixtures](precise-verified-before/paired.json) · [Rechecksummed corruption controls](precise-verified-before/bit-guards.json)

### Operation discovery during modeling

Six lookups from a recorded agent session now share the parsed operation contracts. Across seven alternating reference pairs, the warm six-request trace fell from 6.55 to 0.83 ms in full detail and from 6.63 to 0.24 ms in compact detail. With fresh processes, the respective totals fell from 23.42 to 18.36 ms and from 10.35 to 4.48 ms. All six replies matched byte-for-byte, as did 51 other requests across ordinary, precise and asset sessions.

A first complete capabilities request took 11.35 and 11.81 ms. After that request the process used about 2.42 MiB more resident memory with the shared registries. These are JSONL discovery measurements on the reference executor. [Six lookup samples and peak memory](borrowed-operation-contracts/paired.json) · [Scope and error controls](borrowed-operation-contracts/routes.json) · [Full capabilities timing and memory](borrowed-operation-contracts/catalog.json)

### Comparing precise history fields

History comparisons now read finite geometry and attribute bits directly. Feature stacks retain their canonical serialized comparison. On the 1,023-face archive, loading fell from 67.37 to 64.38 ms across seven pairs, then from 67.34 to 64.50 ms across eleven fresh pairs. Saving that archive fell from 93.33 to 88.72 ms in the confirmation. The initial shell save rose from 27.73 to 29.51 ms and the repeat measured 27.71 and 27.79 ms. Canopy load in the repeat rose from 81.54 to 82.00 ms. All 26 reconstruction and 62 precise document tests passed, as did the rechecksummed signed-zero and coordinate corruption controls. [Initial seven pairs](precise-content-equality/paired.json) · [Eleven-pair confirmation](precise-content-equality/confirmation.json) · [Native corruption controls](precise-content-equality/bit-guards.json)

## Named selections on a precise roof mesh

Validating a few names now looks up their typed vertex, edge or face IDs directly. If the total membership exceeds the number of mesh entities, validation builds the shared index for all names. An unnamed document skips both. Duplicate IDs, wrong domains and dangling references still fail.

Seven alternating reference-process pairs measured three consecutive selection edits on an unchanged 960-quad roof. Sparse edits went from 42.37 to 41.58 ms, medium from 42.25 to 41.79 ms, dense from 44.55 to 43.86 ms and three repeated full selections from 48.47 to 48.45 ms. Both releases produced identical receipts, native bytes and mesh contents. Archive results varied by fixture. Opening the old solid took 64.25 and 63.43 ms, while saving the shell took 27.92 and 28.40 ms. [Roof samples](precise-content-membership/roof.json) · [Native samples](precise-content-membership/native.json) · [Roof driver](precise-content-membership/roof.py)

## Exact cap triangulation on notched and perforated profiles

The triangulator skips vertices outside an ear triangle's enclosing rectangle before testing exact orientation. Points on the rectangle still receive the original inclusion test. The order of valid ears and the input coordinates are preserved.

Across seven paired runs, six-port flange construction fell from 37.60 to 17.59 ms on reference and from 42.34 to 22.73 ms with Metal recipe execution. Reference editing fell from 36.90 to 17.33 ms. For a 52-corner castellated fin, reference construction fell from 44.61 to 33.18 ms and Metal-backed editing from 50.58 to 37.98 ms. Both cap faces preserved their area of 18 and material occupancy at all 25 test positions. Receipts, replay and saved geometry matched. The open corrugated roof saw little change, with Metal-backed depth editing at 4.76 and 4.90 ms. [Six-port flange](profile-ear-bounds/flange.json) · [Castellated fin](profile-ear-bounds/comb.json) · [Fin driver](profile-ear-bounds/comb_cap_pairs.py) · [Open roof](profile-ear-bounds/roof.json) · [Enclosures](profile-ear-bounds/enclosures.json) · [Tight-gap controls](profile-ear-bounds/hairpin.json)
