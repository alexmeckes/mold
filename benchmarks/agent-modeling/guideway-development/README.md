# Editable game guideway

The named clothoid path reproduced an independently integrated guide curve
within 4.83 × 10⁻¹³ m at all 49 stations tested in each of three poses. The
14 cm × 10 cm rail retained its centerline and section dimensions within 2 μm.
The CPU reference and wgpu executor produced identical meshes in each pose,
and the revised native documents reopened successfully.
[Editable path and profile](../../../docs/examples/clothoid-guideway/program.json)

Using chord-based sweep frames placed the worst corner 0.504 mm from its
analytic target. Supplying the analytic start and end directions corrected
the two socket planes but still left interior cross-section errors as large
as 0.000092 radians. The track fixture requires every section to follow the
ideal heading within 0.000005 radians. The report includes the separate
sampled-surface construction, its original measurements and the signed
curvature limits. [Measured paths, sweeps and controls](curve-and-default-sweep.json)

Searching the ordinary API for “rail easement” and “Euler spiral” now returns
the same canonical action as a search for “clothoid”. The returned command was
executed for every result. The exact operation-name lookup continues to reject
the domain phrases. [Before and after API responses](operation-discovery.json)

The [analytic-frame program](../../../docs/examples/clothoid-guideway/analytic-program.json) follows the
curvature edit at every ring. Over the same three native poses, the largest
corner error was 0.067 μm. Maximum section heading error was 0.50 μrad, and
the largest measured local curvature error was 0.0000178 per metre. All three
limits held after editing. Reference and wgpu meshes matched exactly.
[Section measurements and legacy parity](analytic-section-frames.json)

## Independent Rust and Blender authors

Both Sol 6.1 authors built the rail and edited the original native model to a
withheld specification. The grader reopened all four files, checked the
triangular exports against the native geometry and measured all 132 corners.
The tools produced the same represented vertex positions in both stages.

| Observed author time | Rust | Blender |
| --- | ---: | ---: |
| Initial model | 110.7 s | 129.5 s |
| Withheld edit | 103.9 s | 106.1 s |
| Total | 214.6 s | 235.5 s |

The Rust author built an indexed mesh, named the ring groups and edited the
existing vertices. The Blender author edited the vertices of the original
mesh datablock. Both preserved topology and all native geometry identities
checked. The Rust author used 14 requests for the build and 24 for the edit,
with zero rejections. Neither author used a procedural curve to drive the edit.

This was one development pair on a shared machine. It measures those authors’
complete modeling tasks. Separate controls confirmed the native clothoid
sweep can also meet both specifications with a scalar parameter edit.
[Results and timing boundaries](paired-authors.json) · [Submitted assets, scripts, traces and grading evidence](paired-author-evidence.tar.gz)

The author's indexed edit sent 9,712 request bytes for the 132 new positions.
Replaying the same physical revision from an editable clothoid required 189
bytes for three scalar values. Both requests used the same compact receipt
policy and passed the original grader after native reopen. Median CLI edit
latency was 113 ms for the indexed edit and 120 ms for the parametric edit in
seven alternating pairs. These measurements exclude author time and the external
computation of the vertex array. [Matched edit replay](native-edit-replay.json)

In the trial the Rust author searched for “mesh” and received zero results.
After the trial that query returned `indexed_surface`. “Signed curvature” and
“linear curvature” from the task brief now lead to `define_clothoid`. Each
returned lookup executed successfully. The elapsed times above are from the
original catalog. [Replayed discovery requests](physical-term-discovery.json)

Blender 5.1.1 also retained a native three-control rail. Changing only length
and the two curvatures regenerated all 132 corners after reopening with script
auto-execution disabled. The fixture uses 906 simple-expression drivers on
a shape key and two helper objects. All three tested poses passed. This
separate control was built outside the timed trial.
[Blender source, editable seed and control measurements](native-blender-control.tar.gz)


## Editing rails with native controls

Two fresh Sol 6.1 authors received an existing rail with three controls and
the same revised dimensions. Both updated the original controls, retained
the source and delivered matching native, JSON mesh and triangular OBJ
geometry. After handoff, the grader reopened each result and changed its
controls again. Both rails passed in that third pose.

| Seeded edit | Rust | Blender |
| --- | ---: | ---: |
| All five deliverables on disk | 103.3 s | 104.9 s |
| Supervisor observed handoff | 114.7 s | 124.4 s |
| Maximum corner error | 0.102 μm | 0.208 μm |

The two authors had their deliverables ready within 1.6 seconds of each
other. The larger difference at handoff includes an unmeasured notification
delay. Seed construction and the grader’s second edit were outside the clock.
One pair on shared hardware gives limited evidence about authoring speed.
[Adjudicated results](seeded-edits.json) · [Seeds, scripts, submissions and independent regrade evidence](seeded-edit-evidence.tar.gz)


## A guide bed with shared mounting brackets

At 1.5 m spacing, the authored 12 m guide has nine stations including the
endpoints. A change to 13.5 m and a reversed exit curvature produces ten.
The ideal-arclength pattern placed every bracket with at most 0.443 μm of
origin error across the two poses. The bed passed independent checks at all
196 corners. Both executors produced identical part meshes and instance frames.
The revised native assembly reopened with the same geometry and measurements.

The existing sampled-path pattern measured a shorter polyline, so the same
spacing yielded eight and nine brackets. Its results matched the preceding
release in both poses. The two parameterizations are explicit choices on a
named path resource. [Assembly measurement and release comparison](mounting-track-assembly.json) · [Pattern API and example](../../../docs/curve-asset-patterns.md)

The Rust seeded author’s first parameter edit returned 90,475 bytes. Replaying
that same native input and request identity through the SDK’s explicit compact
mapping API returned 795 bytes. Both receipts led to byte-identical saved
native data, mesh and OBJ, and both reopened and passed the original grader.
[Matched SDK replay](sdk-parameter-receipt.json) · [Python usage](../../../sdk/python/transport.md)

## Measuring and validating guide geometry

An agent can query an authored clothoid at arbitrary physical distances in
the ordinary program API. On the 2.125 m rail, a sampled-path query measured
2.1249791802 m of chord length and rejected the ideal endpoint. Explicit
ideal-arclength inspection returned that endpoint, retained the supplied order
and duplicates, and agreed with an independent series calculation to within
one picometre in two poses. [Source measurement](ideal-source-inspection.json)

At a world offset of 2⁶⁰ m, a metre-scale local displacement can disappear in
the floating-point translation before the final frame is published. Five
such cases now reject atomically. Zero displacement and exact cancellation
still publish. The requested tolerance is applied to the represented final
origin relative to the original station, anchor and base terms.
[Seven public transaction checks](translated-frame-recovery.json)

The contact validator now recognizes two triangles lying on opposite sides
of a plane through their shared edge. They can meet only on that edge.
When the projected signs are uncertain, the validator checks the original
integer witnesses. Over ten alternating CPU pairs, median edit latency for
the same rail fell from 111.0 to 48.8 ms for indexed vertices and from 117.1
to 54.5 ms for three parameters. Full edit receipts, native files, meshes
and OBJ exports matched exactly. These are kernel measurements on a shared
host, separate from author time. [Raw timings and comparison cases](rail-validation-runtime.json) · [Source snapshots, probes and validation evidence](rail-validation-controls.tar.gz)


## Building the mounting pattern through the public API

Two fresh Sol 6.1 agents received identical native two-part tracks. One used
the preceding Rust release and one used the release with ideal-arclength
placement. Both added nine brackets and revised the same asset to ten. The
grader verified every bracket against the physical target, including all three
orientation axes, retained names and shared geometry. Both agents computed
explicit instance frames. Neither selected the new native pattern.

| Five required minutes per stage | Previous release | Release with ideal placement |
| --- | ---: | ---: |
| Initial deliverables ready | 78.1 s | 76.5 s |
| Revised deliverables ready | 62.7 s | 98.6 s |
| Stages passing the observed deadline | 2 of 2 | 1 of 2 |
| Public requests / rejections | 31 / 0 | 57 / 0 |

The supervisor observed the latter revision at 396.0 s. The required files
were on disk at 98.6 s. The stage exceeded the predeclared observed-handoff
deadline and was charged the 300 s cap. All four native geometry results
passed independently. Both agents read the full asset transaction description,
which returned roughly 595 KB. This trial identifies a discovery cost and
gives no measured authoring advantage for the new pattern.
[Full results and timing boundaries](mount-author-trial.json) · [Native files, scripts and positive and negative controls](mount-author-evidence.tar.gz)

## Repeated station queries

The sampled-path reader and two-rail surface constructor now validate each
immutable path once per batch. Query order, duplicate distances, incoming
tangents at knots and rejection checks use the original arithmetic.

| CPU reference request | Previous median | Current median |
| --- | ---: | ---: |
| Sample the existing guide in a batch | 3.16 ms | 0.58 ms |
| Batch on a 129-point path | 54.47 ms | 3.18 ms |
| Batch on a 257-point path | 420.68 ms | 12.61 ms |
| Prepare an actual two-rail surface | 58.23 ms | 9.66 ms |

An empty inspection of the 257-point path took 12.69 ms before and 12.43 ms
after. It still validates the geometry. The benchmark includes public JSONL
transport, with the same inputs and quality policy on both releases. Replies,
late-distance errors and the resulting two-rail geometry matched under the
recorded identity normalization. [Timings and hashes](sampled-path-runtime.json) · [Driver, inputs and validation logs](sampled-path-evidence.tar.gz)

## Reading an assembly during an edit

The original track's full load or inspection returned 37,130 bytes. Its
compact response returns 614 bytes including both part identities, their
revisions and mesh counts. On the revised native-pattern assembly the same
choice reduced the response from 46,894 to 615 bytes. Its median warm
inspection fell from 0.561 to 0.012 ms across six paired rounds. Loading
that native file still took about 138–140 ms because the kernel validates
the file before replacing the current asset. Full responses matched the
previous release byte for byte. [Matched asset reads](compact-asset-status.json)

The explicit `asset_transaction` scope describes each of the eleven commands
accepted inside an asset edit. The full focused `set_patterns` lookup returned
16,774 bytes and its compact form 1,659 bytes. The previous
release already offered a 1,326-byte compact description of the outer
`asset_apply` request. It lacked the focused nested lookup. The returned
links resolved, all references in the focused schemas resolved, and the
discovered command placed nine brackets in the original native asset.
[Focused and carrier wire results](asset-command-discovery.json) · [Public replay drivers and test logs](asset-api-controls.tar.gz)


### Prospective native mount editability

A fresh one-stage pair required the saved asset to regenerate shared brackets when an independent editor changed only the original guide controls. Both Rust releases already supported native ideal patterns. Both authors retained the exact original part documents and used a native clothoid path pattern; both submissions passed initial placement and two withheld edits, producing nine, ten and eight brackets with stable retained names. The independent maximum origin error was 0.000443 mm, axis error 1.86e-8 rad, and guide-bed corner error 0.000864 mm across the checked states. [Native source and physical results](native-mount-pair.json)

Primary completion upper bounds were **119.157 s before** and **150.850 s after**, both safely inside 300 s. Bundled macOS Python 3.9 used process-relative perf counters, so the original cross-process elapsed fields are invalid. A supervisor observer added before outcomes used system-wide monotonic raw time anchored to the wall start; observed clock drift stayed below 2 ms. Secondary notification delays, computed only from wall timestamps, were 130.663 s and 166.410 s. Original receipts and the clock repair are retained. [Timing evidence](native-mount-evidence.tar.gz)

The before author checked four states through resolved inspection reports; the after author checked six using actual assembled frames, so verification work was unequal. Before made 32 requests returning 4,864,303 bytes, including one rejected asset_set_parameters lookup; after made 38 returning 6,402,302 bytes with no rejections. Neither requested compact asset status or the new scoped nested lookup. Both releases met the editability requirement. The additional checks and single author per release limit the timing comparison. The archive includes frozen native files, control sources, scripts, independent results and a hash-checked portable regrader, without executable binaries or large discovery payloads. [Request and verification audit](native-mount-pair.json) · [Regrade evidence](native-mount-evidence.tar.gz)

## Reading one part's authored source

A compact part-program read on each of the three game-track poses returned
462 bytes for the guide's controls and named resources. Its complete authored
program took 911 bytes. Using the previous release to read the same program
from a full assembly inspection returned 37,130–46,729 bytes.

The focused part-path request used 230 bytes for five ideal-distance queries,
including a duplicate and the exact endpoint. Repeating the program in a
stateless request took 860 bytes. The focused response carries 200 additional
bytes of asset, part and coordinate metadata. Both paths returned identical
reports for sampled and ideal distances. The worst ideal-position error was
1.33 picometres against the independent series calculation. Both source reads
preserved the current asset revision.
[Three native source reads](published-part-reads.json) · [Driver and focused test logs](published-part-read-controls.tar.gz)

Opening the real mounted track through Python's `Assembly.open` used two
requests in both versions. The two responses together fell from 45,131 bytes
to 927 bytes. The updated SDK then read the published guide, sampled its
endpoint and changed the original part controls with one native edit. Its
compact checkpoint decoded to the same full-history envelope and checksum
as the earlier SDK's pretty save. This measures transport bytes on the same
kernel. [Matched SDK replay](sdk-assembly-open.json) · [Driver and request traces](sdk-assembly-wire.tar.gz)


### Complete asset checkpoints

Compact encoding preserved the complete native envelope, checksum, history and receipts. Previous/current default full bytes matched exactly on three real assets; all 18 cross-version restore paths preserved actual meshes/assembly, undo/redo and retained request replay, with stale/corrupt loads rejected without mutation. Saves use a same-directory temporary file, file sync, atomic rename and parent-directory sync. [Checkpoint correctness](compact-asset-checkpoints.json)

| Asset | Full → compact bytes | Median save ms, old/full/compact | Median load ms, old/full/compact |
|---|---:|---:|---:|
| Mount seed | 4,079,153 → 870,524 | 45.02 / 44.47 / 38.78 | 59.34 / 58.78 / 57.37 |
| Native revised mounts | 10,804,619 → 2,321,353 | 114.47 / 113.34 / 102.38 | 138.11 / 138.29 / 133.81 |
| Building assembly | 3,090,088 → 651,431 | 37.25 / 37.15 / 32.15 | 71.35 / 70.54 / 70.32 |

These are CPU-reference warm RPC observations: four alternating measured rounds after one warmup, with startup/setup/Python decoding excluded and full response IO included. Files shrank 78.5–78.9%; compact saves were locally 5–11 ms faster, while loads still performed native validation. The legacy building input migrated from 3,078,216 to 3,090,088 full bytes identically on both releases. The small replay archive contains driver, hash-checked relocatable input manifest and selected compressed exact correctness traces, without native checkpoints or executables. [Measurements and setup](compact-asset-checkpoints.json) · [Replay driver and traces](compact-asset-checkpoints.tar.gz)


## Game asset transfer

The curved balcony uses the same source inspection, native patterns and compact
checkpoint path on a different asset. Increasing one shared control extends two
swept parts and places one additional instance of the original upright mesh.
The example includes timber and 80 mm caps, independent circular measurements,
and the exported game assets. [Editable balcony and downstream checks](../../../docs/examples/curved-guardrail/README.md)
