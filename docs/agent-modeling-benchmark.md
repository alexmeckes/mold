# Agent modeling benchmarks

## Follow-up with the verified batch build

In the paired trial (`benchmarks/agent-modeling/astra-verified-edits/results/README.md`, archived)
each tool passed 48 of 48 edits. The kernel took 23.5% longer overall than
Blender at the paired median. Blender finished first in all six initial
rounds. The kernel finished first in all six follow-up rounds. A separate
execution replay (`benchmarks/agent-modeling/edit-verification/README.md`, archived)
measured the effect of changing verification with the authoring time excluded.

## Unprompted batch edits

In the six-pack trial (`benchmarks/agent-modeling/astra-first-edit/results/README.md`, archived),
all six Astra 6.3 authors given the batch SDK found `edit_files` without an API
hint. All 144 revisions passed across the three tools. First edits took 42.2%
less time than with the previous SDK and 12.7% more than with Blender at the
paired median. Across both rounds the batch SDK took 3.1% longer than Blender.
Each won three packs. These are edits to prebuilt meshes.

## Repeated edits to prebuilt assets

The two-round trial (`benchmarks/agent-modeling/astra-repeat/results/README.md`, archived)
compared the same SDK with and without a discovery hint against Blender.
All 96 revisions passed. Blender won all four packs overall. In the second
round each SDK arm finished ahead of Blender in three of four packs. All
four hinted authors saved and reused a vertex group. None of the unprompted
authors did. This trial excluded initial construction.

## Blind comparison after indexed surface edits

The three-arm trial (`benchmarks/agent-modeling/astra-surface/results/README.md`, archived)
matched the current SDK, archived SDK and Blender on 20 fresh drawings and
20 hidden revisions. All 120 files passed. Across four matched packs the
current SDK took 21.0% less author time than the archived SDK and 34.7%
longer than Blender at the paired median. Two of four current SDK authors
used the new editing API. See the reopened models (`benchmarks/agent-modeling/astra-surface/results/gallery.png`, archived).

## Astra 6.3 trial with 20 game assets

Both tools passed all 20 initial drawings and 20 withheld edits in the
Astra 6.3 trial (`benchmarks/agent-modeling/astra-20/results/README.md`, archived).
Blender finished all four timed five-asset packs faster. The kernel took
39.4% longer at the paired median. Each pair shared one set of drawings and
used a fresh author for each tool. See the reopened meshes (`benchmarks/agent-modeling/astra-20/results/gallery.png`, archived)
and measurement protocol (`benchmarks/agent-modeling/astra-20/protocol.md`, archived).

## Six-case confirmation series

The six-case confirmation protocol (`benchmarks/agent-modeling/confirmation-v1/protocol.md`, archived)
measures time to build and revise a native asset across six modeling families.
The run plan (`benchmarks/agent-modeling/confirmation-results/v1/plan.json`, archived)
identifies the frozen Python SDK, release binary, Blender version, trial order
and stage budgets. Each contestant starts with one brief. Both initial files
are frozen before either contestant receives its revision.

The [SDK development trials](#python-authoring-sdk) cover a seven-piece assembly and a mechanical through-profile. The [index key trial](#recovering-from-a-failed-lookup-on-an-index-key) measures agent time to the first correct edit after a failed lookup. The [sensor plate trial](#optical-sensor-plate) compares the previous kernel, updated kernel and Blender on the same held-out part.

## Seventh held-out game-modeling result

The seventh held-out batch accepted all twelve stages per tool. The kernel won
one of six pairs and took 20.69% longer at the paired median. The largest loss
was the handwheel, whose profile-construction rejection forced the agent to
recover with an indexed mesh. Custom mesh authoring and checks also cost time
on the other new shapes. The bridge panel was the sole kernel win. The target
remains six wins and at least 25% lower median paired time.
Seventh comparison and independent reviews (`benchmarks/agent-modeling/confirmation-results/v7/README.md`, archived)

## Sixth held-out game-modeling result

The sixth held-out batch covered six game asset families. Both tools passed
every build and hidden edit, including independent native reviews. Kernel agents
finished four pairs faster with 17.2% lower median paired time. The largest win
was the angular boulder and the largest loss was the three-toed robot foot.
The target remains six wins and a median reduction of at least 25%.
Sixth comparison and signed reviews (`benchmarks/agent-modeling/confirmation-results/v6/README.md`, archived)

## Fifth held-out game-modeling result

The fifth held-out batch used the same frozen interface on six new game-modeling
workflows. Both tools passed all 12 timed stages and native reviews. The kernel
won three pairs and took 2.75% longer at the paired median. The largest loss
was a 28-triangle rune with one outline coordinate changed on revision.
Fifth comparison and signed review (`benchmarks/agent-modeling/confirmation-results/v5/README.md`, archived)

## Fourth held-out game-modeling result

In the fourth frozen comparison, kernel agents finished all six build-plus-edit workflows faster than Blender agents. Both tools passed all twelve timed stages and reproduced their submitted geometry after fresh native reopens. Median paired time was **18.0% lower** on the kernel, short of the 25% target. Savings ranged from 7.2% on a spacecraft stabilizer foot to 41.1% on a tavern chair. Three briefs used a similar extruded silhouette. Timings cover one matched pair per brief on a shared Mac. All six workflows, methods and prior results (`benchmarks/agent-modeling/confirmation-results/v4/README.md`, archived)

## Second held-out game-modeling result

Both tools passed six new builds and six hidden native edits on environmental,
industrial and handheld game parts. The kernel finished faster on the ventilation
elbow and roadside barrier; Blender finished faster on four other parts. Across
the six pairs the kernel took **9.2% longer** at the median. The same model,
deadlines and metric were used throughout. Two of six wins fell short of the
predeclared target of six wins and 25% lower median time. The earlier batch
used different briefs and an earlier interface.

All six times, independent native review and evidence (`benchmarks/agent-modeling/confirmation-results/v2/README.md`, archived)

## First six held-out game-modeling briefs

Both tools passed all six initial models. Blender passed all six withheld edits.
The kernel passed three and reached the six-minute edit deadline on the cloth,
terrain and creature hood. Blender finished faster on all six pairs.

| Brief | Kernel build + edit (s) | Blender build + edit (s) |
| --- | ---: | ---: |
| Mechanical cable spool | 71.9 + 64.1 | 47.6 + 44.5 |
| Hollow quarter-turn conduit | 108.3 + 222.4 | 43.5 + 29.8 |
| Stone archway module | 80.0 + 93.8 | 63.3 + 43.5 |
| Twin hill terrain with gully | 93.9 + 360.0 (timeout) | 72.7 + 44.8 |
| Rounded creature hood surface | 151.8 + 360.0 (timeout) | 58.0 + 37.7 |
| Scalloped hanging cloth flag | 83.4 + 360.0 (timeout) | 59.4 + 37.8 |

The median ratio of paired total times was 4.19× (kernel / Blender), charging
the frozen six-minute cap for each failed edit. Every delivered stage underwent
independent geometry grading and a fresh native reopen/export. The three accepted
kernel revisions retained the source document identity and mesh connectivity.
Each accepted Blender revision edited geometry in the reopened scene. Agents
used separate working directories by instruction on a shared, concurrently used
machine. These timings measure Sol 6.1 medium using the frozen CPU-reference SDK
and headless Blender 5.1.1. They cover six specified shapes and a single run per
tool and brief.

Paired scorecard and acceptance (`benchmarks/agent-modeling/confirmation-results/v1/scorecard.json`, archived) ·
Per-arm timing, native evidence and sources (`benchmarks/agent-modeling/confirmation-results/v1`, archived) ·
Preregistered target (`benchmarks/agent-modeling/effectiveness-target.md`, archived)

The bulk edit development retest (`benchmarks/agent-modeling/bulk-edit-development/README.md`, archived) records the subsequent fix, the original-file replays and fresh-agent timings on terrain and cloth. On the latest editable-formula cloth repeat (`benchmarks/agent-modeling/bulk-edit-development/formula-retest/scorecard.json`, archived), both tools passed and Blender finished in 103.5 s versus 130.7 s for the kernel.

The first sketch-solid repeat on the cable spool (`benchmarks/agent-modeling/solid-authoring-development/scorecard.json`, archived) took 137.4 s for the kernel and 98.5 s for Blender. Both passed the frozen native and geometry criteria. The kernel agent gave three heights separate design intervals; editing the source translated all three intervals and their values. A change within the original dimensional ranges was not demonstrated.

## Field recorder enclosure pilot

Both Sol 6.1 agents independently built an accepted enclosure and completed a
previously undisclosed width change after reopening their editable native sources.
The Blender agent finished the two stages in 1 min 42 s. The Rust-engine agent
took 5 min 30 s. This is one matched pair on a dimensioned hard-surface asset.

| Stage and measure | Rust engine, CPU reference JSONL | Blender 5.1.1, Python/BMesh |
| --- | ---: | ---: |
| Initial build, seconds | 238.9 | 63.1 |
| Reopened revision, seconds | 91.3 | 38.8 |
| Agent tool calls, build + revision | 34 + 11 | 5 + 4 |
| Generated tokens, build + revision | 7,357 + 3,199 | 2,281 + 1,540 |
| Tool-call wait, both stages | 28.8 s | 3.1 s |
| Submitted triangles, build → revised | 1,738 → 1,852 | 632 → 632 |
| Accepted stages | 2 / 2 | 2 / 2 |
| Human assists / false finishes | 0 / 0 | 0 / 0 |

A stage timer runs from delivery of its task to the agent's submission. Waiting for
the revision, audits and visual judging are excluded. A tool call is one
agent-issued tool invocation and may batch multiple modeling commands. Tool wait
is dispatch-to-return wall time and can include shell work. Model output includes
reasoning tokens. The scorecard also records repeated API input and cached input
separately. Token figures measure workload; no billing estimate was made.
Stage timings and recorded token use (`benchmarks/agent-modeling/enclosure/pilot-2026-11-05/scorecard.json`, archived)

## What the agents actually did

The initial brief required an open rectangular tray with four through-holes in
its floor, and a removable lid with three rectangular through-slots. The hidden
revision widened the body and lid from 100 to 120 mm about their center while
holding the mounting pattern, slot pattern and thicknesses fixed. Both initial
submissions were frozen before either contestant received the revision.
Initial brief (`benchmarks/agent-modeling/enclosure/brief.md`, archived) ·
Revision (`benchmarks/agent-modeling/enclosure/revision.md`, archived)

The kernel agent tried unsupported discovery names and used the full schema
to find a route through named construction bodies and Boolean differences.
Its fourth 24-sided hole exceeded the exact-clipping work budget. It recovered
by using the permitted 16 sides. To obtain triangle-only OBJs it serialized
the kernel viewer's physical triangles, converting the native millimetres to
metres. For the revision it loaded each saved document, inspected its retained
program and changed three size fields across the two parts.

The Blender agent applied exact Boolean cuts with 32-sided hole cutters,
saved editable polygon meshes and used BMesh to triangulate its exports.
For the revision it reopened the blend file and moved 16 body vertices and
eight lid vertices on the sides. It reported no failed modeling attempts.
These paths differ in both representation and work required of the agent.

## Independent checks

The referee froze the grader before examining contestant geometry. Eight
synthetic controls passed, including a valid tray, a plugged hole, a laterally
shifted hole, a thickness violation and seam-duplicated geometry. Actual OBJ checks
covered closed oriented connected pieces, positive volume, dimensions, wall
and floor sections, aperture centers and shapes, through-holes, occupied space,
and the 3,000-triangle cap. Occupancy is sampled; there is no exhaustive
self-intersection proof.

A separate native audit reopened all four tool/stage submissions in fresh
processes. All eight parts reproduced the submitted oriented triangles up to
indexing and OBJ decimal precision. Hashes confirmed that both original
submissions survived the edit byte-for-byte. A separate Sol reviewer judged
both anonymous neutral image pairs tied on visible form and surface artifacts.
The camera hides two floor holes; geometry tests cover them directly.
Anonymous revised comparison (`benchmarks/agent-modeling/enclosure/pilot-2026-11-05/revised.png`, archived)

## Interpretation and next trial

The kernel covered the requested geometry and preserved an editable construction
program. The clearest development targets are the agent's search for a suitable
construction sequence, the fourth-hole clipping rejection, and the extra work
it took to get triangulated exports. Investigate them against a **fresh** perforated
part before treating any change as an agent-efficiency gain.

Both contestants used Sol 6.1 at medium reasoning effort, separate fresh initial
contexts, the same wall-time budgets, a shared machine, and isolated working
directories by instruction. There was no filesystem security boundary and no
separate cumulative token cap. The mesh CLI used the CPU reference backend.
The Blender arm used headless native Python, leaving Blender MCP for a separate
comparison. The pilot supplies one paired observation. General modeling coverage
and variability across attempts require more briefs and independent repetitions.
The next two categories planned are a modular environment edit and an organic edit.

The protocol (`benchmarks/agent-modeling/enclosure/protocol.md`, archived) and
frozen evidence (`benchmarks/agent-modeling/enclosure/pilot-2026-11-05/evidence.tar.gz`, archived)
support replay without another agent run. From the workspace root, using Python
with NumPy:

```sh
b=benchmarks/agent-modeling/enclosure
mkdir -p artifacts/local
work=$(mktemp -d artifacts/local/enclosure-regrade-XXXXXX)
tar -xzf "$b/pilot-2026-11-05/evidence.tar.gz" -C "$work"
python3 -m unittest discover -s "$b" -p test_grader.py
for arm in kernel blender; do
  for stage in initial revised; do
    python3 "$b/grader.py" --stage "$stage" --input "$work/frozen/$arm/$stage" \
      --out "$work/$arm-$stage.json"
  done
done
```

## Optical sensor plate

Three fresh Sol 6.1 medium agents built the same asymmetrical plate with a clipped
corner, two Ø6 mm through-holes and a rectangular through-window. After freezing
all three originals, each agent received a surprise edit to move the window 6 mm
and increase its height by 4 mm. Every agent finished both stages without help.
All six editable native files reproduced their submitted oriented triangles on
independent reopen. Brief (`benchmarks/agent-modeling/sensor-plate/brief.md`, archived) ·
Revision (`benchmarks/agent-modeling/sensor-plate/revision.md`, archived) ·
Protocol (`benchmarks/agent-modeling/sensor-plate/protocol.md`, archived)

| Arm | Build | Reopened edit | Total | Tool calls | Generated tokens | Triangles, build → edit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Previous CPU reference CLI | 104.2 s | 50.3 s | 154.5 s | 11 + 5 | 5,057 | 300 → 300 |
| Updated CPU reference CLI | 102.3 s | 46.8 s | 149.1 s | 14 + 4 | 4,760 | 300 → 300 |
| Blender 5.1.1 headless Python | 53.1 s | 24.3 s | 77.4 s | 3 + 2 | 2,989 | 302 → 300 |

The old CLI agent authored in metres and added a third construction step to
triangulate the model before export. The updated agent authored in millimetres,
kept the two-step profile and extrusion editable, and requested physical
triangles and unit conversion only on export. Both preserved the original
document history. For the revision, the baseline agent updated two named
parameters. The updated agent had parameterized height but used a literal for
the window centre, so it loaded the original and replaced its program definition
to change both values. The Blender agent edited the existing Boolean cutter in
the reopened file. Original and revised meshes, same camera (`benchmarks/agent-modeling/sensor-plate/trial-2026-11-05/comparison.png`, archived)

Total agent time decreased by 5.4 seconds (3.5%) from the previous CLI on this
part, while tool calls rose from 16 to 18. The updated agent received a
task-discovery hint after guessing an operation name, then went straight to
operation and command schemas. It never called `describe_task`. This run
demonstrates an export improvement and leaves the effect of the discovery
route unmeasured. Blender took 52% of the updated CLI's time. These are single
observations with independent construction decisions, different model
latencies and staggered starts on a shared machine. Both kernel agents read
some generic guides from the workspace as well as their allotted directory.
The baseline's README and guide response preceded the discovery documentation
change. Blender used its native Python interface.

The geometry grader tested closed connected oriented topology, cap boundaries,
hole regularity and diameter, window size and position, bounds, selected
through-sections and triangle budget. It originally rejected Blender's initial
OBJ. Its six-decimal metre serialization put an extra edge-split point slightly
off a 32-sided hole facet. The revised grader can merge a forward split within
0.0015 mm of its chord before rechecking the same facet count, diameter,
regularity and location. Four regression controls cover this case, a split
15-sided hole, a wrong diameter and a shifted centre. Both raw and adjudicated
grades are retained for every submission. The graders sample the solid interior.
Stage metrics, grades, audit and hashes (`benchmarks/agent-modeling/sensor-plate/trial-2026-11-05/scorecard.json`, archived) ·
Native files, OBJ submissions and review scripts (`benchmarks/agent-modeling/sensor-plate/trial-2026-11-05/evidence.tar.gz`, archived)

To regrade the preserved exports using Python with NumPy, run from the workspace root:

```sh
b=benchmarks/agent-modeling/sensor-plate
work=$(mktemp -d artifacts/local/plate-regrade-XXXXXX)
tar -xzf "$b/trial-2026-11-05/evidence.tar.gz" -C "$work"
python3 -m unittest discover -s "$b" -p test_aperture.py
for arm in baseline updated blender; do
  for stage in initial revised; do
    python3 "$b/grader.py" "$work/$arm/$stage/plate.obj" "$stage"
  done
done
```

## Recovering from a failed lookup on an index key

An inline construction example shortened the time to the first correct edit
in both matched pairs on this brief. Each Sol 6.1 agent started with the same
failed `describe_operation("profile_solid")` lookup. It had to build an
asymmetric indexing key with triangular and hexagonal openings, keep thickness
editable, and submit native and triangulated OBJ files. All four succeeded on
their first geometry edit. All four still explicitly called
`describe_task("profile_with_holes")` after receiving the error.
Brief (`benchmarks/agent-modeling/index-key/brief.md`, archived) ·
Protocol (`benchmarks/agent-modeling/index-key/protocol.md`, archived)

| Pair and response | Start to first correct edit | Lookup error to edit | Agent tool calls through edit | JSONL requests through edit | Full submission |
| --- | ---: | ---: | ---: | ---: | ---: |
| A, hint only | 36.5 s | 29.8 s | 6 | 14 | 51.4 s |
| A, inline example | 31.7 s | 25.8 s | 5 | 12 | 53.8 s |
| B, hint only | 38.9 s | 30.8 s | 6 | 14 | 61.4 s |
| B, inline example | 33.3 s | 26.6 s | 5 | 13 | 48.4 s |

Both groups used the same release executable and read-only discovery API. A
relay hid just the two new fields in the control group's lookup errors. The
seeded control response matched the frozen previous CLI. Both groups could
request the full worked example from `describe_task`. The four fresh agents
ran at medium reasoning effort, with no coaching. Pair B reversed the launch
order. One tool call could issue several JSONL requests. The relay timestamped
each response, including an edit in the middle of a batch.

Across these runs the first accepted edit took 37.7 seconds on average with
the hint and 32.5 seconds with the inline example. Timing from the failed
lookup itself gives 30.3 and 26.2 seconds respectively. Time to final
submission varied in opposite directions across pairs. With two pairs on
one seeded failure, the measurements apply to this recovery path. All four
agents also tried `describe_command` with `name` for both save and export;
the trial binary required `command_name` and rejected all eight during parsing.

After adding `name` as an alias, replaying those exact eight JSONL requests on
the CPU reference CLI returned the `save` command schema four times. The four
`export` lookups reached command discovery and returned `unknown_command` with
a route to `describe_task("triangulated_obj_export")`, which lists `export_obj`.
All eight responses matched the corresponding canonical-field lookups. This
replay measures request outcomes only.
Per-request replay results (`benchmarks/agent-modeling/index-key/describe-command-alias-replay.json`, archived)

Independent CPU replay graded each first publication and each submission as
one closed, consistently wound, connected 64-triangle mesh of volume 5,388 mm³.
It checked the cap loops, stock and opening sections, and bounds. Each native
file reopened to the same oriented triangles. Changing the retained thickness
parameter from 6 to 7 mm regenerated a passing key. See the
stage metrics and hashes (`benchmarks/agent-modeling/index-key/trial-2026-11-05/scorecard.json`, archived)
and compact evidence archive (`benchmarks/agent-modeling/index-key/trial-2026-11-05/evidence.tar.gz`, archived).

To reproduce the scores using the release CLI and Python with NumPy, run from
the workspace root:

```sh
b=benchmarks/agent-modeling/index-key
mkdir -p artifacts/local
work=$(mktemp -d artifacts/local/key-regrade-XXXXXX)
tar -xzf "$b/trial-2026-11-05/evidence.tar.gz" -C "$work"
for run in control-a inline-a control-b inline-b; do
  python3 "$b/score.py" "$work/$run" "$work/$run/metrics.json" --binary target/release/mesh-cli
done
```

## Modular corridor wall

The development comparison used two fresh Sol 6.1 medium agents, a CPU reference
asset session and headless Blender Python. Both built a 6 m wall with a clear
doorway and six facing panels, then reopened the native source to widen the opening
from 1.6 to 2.0 m. Both preserved the exterior dimensions, panel reveals and gaps.

| Backend | Initial build | Reopened edit | Total | Agent tool calls |
| --- | ---: | ---: | ---: | ---: |
| Rust kernel | 80.7 s | 48.2 s | 128.9 s | 10 + 3 |
| Blender | 40.1 s | 24.5 s | 64.6 s | 3 + 2 |

All four exports passed independent geometry grading and fresh-process native
re-export. Each contained nine separately addressable, closed, outward-wound
pieces and 108 triangles. The kernel agent authored nine box programs and nine
placements, then edited eight part widths and replaced their placements. The
Blender agent edited objects in the existing file. This pair motivated a
higher-level authoring API for explicit dimensional relationships.
Brief (`benchmarks/agent-modeling/modular-wall/brief.md`, archived) ·
Grader (`benchmarks/agent-modeling/modular-wall/grade.py`, archived) ·
Timings and hashes (`benchmarks/agent-modeling/modular-wall/development-2026-11-05/scorecard.json`, archived) ·
Native files and submissions (`benchmarks/agent-modeling/modular-wall/development-2026-11-05/evidence.tar.gz`, archived)

## Python authoring SDK

Two fresh paired development trials used the same native CPU reference
kernel with the public Python helpers for named box layouts and editable profile
solids. Both tools had ten minutes for each initial build and six minutes for a
withheld edit, with separate fresh initial Sol 6.1 medium contexts. Both agents
in each pair received the same brief and reopened their original native sources.
These tasks served to develop the interface and count separately from the
confirmation target (`benchmarks/agent-modeling/effectiveness-target.md`, archived).

| Task and arm | Build | Edit | Total | Tool calls |
| --- | ---: | ---: | ---: | ---: |
| Service trolley, kernel | 95.8 s | 29.5 s | 125.3 s | 9 + 3 |
| Service trolley, Blender | 64.6 s | 24.3 s | 88.8 s | 4 + 2 |
| Latch keeper, kernel | 56.7 s | 37.5 s | 94.3 s | 6 + 4 |
| Latch keeper, Blender | 83.1 s | 37.7 s | 120.8 s | 5 + 2 |

All eight submissions passed geometry checks. Independent native reopen/export
reproduced each submitted set of oriented triangles. The two shared controls
updated deck widths, post positions and heights, and the rear lip on the trolley.
Both GLBs drew seven closed solids and 84 triangles. The kernel agent wrote its
own GLB decoder to check positions, winding and transforms. The latch profiles
preserved the two fastener holes while resizing thickness and the rectangular
opening. The kernel supplied 304 triangles and Blender 240. End-to-end elapsed
time favored the kernel by 22% on the latch and favored Blender on the trolley.
Both comparisons have one pair, with staggered starting times and independent
self-check decisions. These timings do not isolate the SDK's causal contribution.
Trolley timings and verification (`benchmarks/agent-modeling/utility-cart/development-2026-11-05/scorecard.json`, archived) ·
Trolley native evidence (`benchmarks/agent-modeling/utility-cart/development-2026-11-05/evidence.tar.gz`, archived) ·
Latch timings and verification (`benchmarks/agent-modeling/latch-keeper/development-2026-11-05/scorecard.json`, archived) ·
Latch native evidence (`benchmarks/agent-modeling/latch-keeper/development-2026-11-05/evidence.tar.gz`, archived)

### Faceted shield after indexed authoring

Two fresh Sol 6.1 agents repeated the largest time gap from confirmation v2.
The kernel agent built the editable shield in 67.4 seconds and revised it in
47.8 seconds. Blender took 66.2 and 53.4 seconds respectively. Both original
and edited shields passed the frozen grader after independent native re-export.
The kernel saved 4.4 seconds overall on this disclosed task. The earlier six
held-out pairs remain the basis for the broader comparison.
Shield retry and retained source review (`benchmarks/agent-modeling/indexed-authoring-development/scorecard.json`, archived) ·
Held-out v2 results (`benchmarks/agent-modeling/confirmation-results/v2/scorecard.json`, archived)

### Third held-out batch

Both tools passed all six builds, six hidden edits and independent native
reopens. Kernel agents won on the parapet and fork key. Median paired agent time
was 8.7% longer across all six briefs. The retained edit scripts show all six
kernel agents explicitly reopening the revised file and exporting it a second
time. The shelf and junction block agents also wrote their own rectangular-cell
boundary extraction. Six-pair results and methods (`benchmarks/agent-modeling/confirmation-results/v3/README.md`, archived)

Two fresh agents repeated the junction block after the SDK gained a rectangular
cell constructor and verified revision receipts. Kernel build/edit took
55.7/37.0 seconds; Blender took 88.5/42.0 seconds. Both agents widened the
original intersecting passages and delivered 136 triangles at both stages.
Independent native reopens and the original geometry grader passed. The kernel
used 28.9% less total agent time in this single development pair.
Junction block retry and source review (`benchmarks/agent-modeling/cell-authoring-development/scorecard.json`, archived)

The same SDK then ran a development repeat on the octagonal crystal. Kernel
build/edit took 73.2/46.7 seconds; Blender took 49.6/39.7 seconds. Both agents
passed both stages and preserved their original model. The kernel agent used
the verified revision API and wrote additional checks for all 26 polygon panels.
Crystal transfer test (`benchmarks/agent-modeling/revision-transfer-development/scorecard.json`, archived)

After adding parallel section authoring and panel correspondence checks, a fresh
crystal pair took 71.2/42.7 seconds for kernel build/edit and 62.9/46.3 seconds
for Blender. Both tools passed. The kernel agent used both new APIs and checked
an independently authored cage. Total kernel time was 4.3% longer.
Panel authoring repeat (`benchmarks/agent-modeling/panel-authoring-development/scorecard.json`, archived)

On the original modular wall, the kernel agent used the assembly delivery API
and expression-bound panel spacing to build in 55.6 seconds and edit in 37.2.
Blender took 40.4 and 38.3 seconds. Both independently reopened GLBs reproduced
the submitted oriented triangles across all nine pieces. The kernel agent wrote
a separate GLB decoder on each stage to verify the exported dimensions.
Modular wall repeat (`benchmarks/agent-modeling/modular-wall/assembly-authoring-development/scorecard.json`, archived)

A fresh wall pair then used an SDK with decoded GLB bounds and per-piece topology
checks. Kernel build/edit took 66.8/43.5 seconds and Blender took 56.5/50.8.
Both passed the original wall grader. Independent reopens reproduced the
submitted triangles for all nine pieces at both stages. The kernel agent used
the GLB checker and wrote additional per-stage scripts to verify the gaps,
reveals and panel widths. Total kernel time was 2.8% longer. Both agents took
longer overall than on the preceding wall repeat. These known-task runs measure
individual agent attempts on a shared machine.
GLB authoring repeat and native review (`benchmarks/agent-modeling/modular-wall/glb-authoring-development/scorecard.json`, archived)

On the seven-piece service trolley, fresh agents widened the decks and raised the
upper deck through retained controls. Kernel build/edit took 36.8/19.6 seconds
and Blender took 79.6/56.7. Both passed all physical and native checks, including
independent exports of each 84-triangle assembly. The kernel agent used explicit
per-piece bounds with the GLB checker. The Blender agent built linked transform
drivers and independently checked its GLB. This development pair used 58.6% less
total agent time on the kernel. On the original trolley pair the kernel took
125.3 seconds and Blender 88.8 seconds.
Trolley transfer and native review (`benchmarks/agent-modeling/utility-cart/distance-authoring-development/scorecard.json`, archived)

The same development comparison on a fused, open utility shelf went the other
way. The kernel took 99.3/54.7 seconds for build/edit and Blender took 73.7/49.2.
Both agents raised the original shelf by 0.12 m and passed the frozen v3 grader
at 116 triangles. The kernel agent rebuilt indexed coordinates to keep the two
shelf planes moving together, then wrote its own surface-distance checks. It
used the verified revision receipt and omitted the optional old-value guard.
Open shelf source review and times (`benchmarks/agent-modeling/guarded-authoring-development/scorecard.json`, archived)

With fused box construction and sampled box-union verification available, a
fresh shelf pair took 69.6/45.1 seconds for the kernel and 69.0/43.1 for
Blender. Both passed the independent build, edit and reopen checks with 116
triangles. The kernel agent directly authored the five boxes and checked the
old shelf height before revision. It also wrote scripts to prove triangle
coverage of every exposed rectangular panel. A subsequent optional grid-panel
check covers that requirement. Total kernel time was 2.3% longer in this repeat.
Fused shelf scorecard (`benchmarks/agent-modeling/box-authoring-development/scorecard.json`, archived)

### Development edits after the fourth batch

Two fresh agents received the original spacecraft foot native files and the same
edit. Both delivered 28 triangles and reproduced their submitted geometry on
independent native reopen. Blender took 37.0 seconds and the kernel took 44.5.
The kernel agent used the new guarded source receipt and prism check, and wrote
a script to call the CLI with three JSON files. An in-memory Python entry point
subsequently reproduced the accepted revision from the frozen original.
The earlier 18.0% held-out median includes build and edit. This repeat measured
only the edit. Edit scorecard (`benchmarks/agent-modeling/source-patch-development/scorecard.json`, archived) ·
[Source-patch API](../sdk/python/source-edit.md)

On the drainage grate, two fresh agents repeated the full build and hidden edit.
The kernel used the new rectangular-profile check at both stages. It took 57.3
seconds to build and 31.6 to edit. Blender took 57.5 and 35.0 seconds. Both
passed the frozen grader and reproduced their submitted triangles from the
native files. The kernel used 3.9% less total time in this development pair.
It also authored separate bounds, volume and ray checks. Reducing how much of
the physical specification agents must re-enter is a candidate for the next
development test. Grate scorecard (`benchmarks/agent-modeling/profile-check-development/scorecard.json`, archived) ·
[Profile verification contract](../sdk/python/box-check.md#rectangular-profiles-with-through-openings)

On the original nine-piece modular wall, the latest development pair took
65.5 seconds on the kernel and 66.6 in Blender. The kernel agent used ordered
group checks for panel widths, gaps and end reveals during build and edit.
Both tools passed the unchanged grader, and both reproduced all nine oriented
triangle sets after fresh native reopening. Reapplying the Blender vertex
transform moved the lintel by at most 0.00000024 m, within the 0.002 m tolerance.
Wall comparison and native edit review (`benchmarks/agent-modeling/modular-wall/dimension-authoring-development/scorecard.json`, archived)

Fresh agents also rebuilt and edited the spacecraft stabilizer foot with the
dimension-policy helpers. Kernel build/edit took 44.3/23.3 seconds, Blender
41.4/36.5. Both passed on 28 triangles. The kernel agent used the same prism
check at both stages and re-entered its expected outline after reopening. Its
original design range already accommodated the hidden revision. Total kernel
time was 13.1% lower in this disclosed development pair.
Foot comparison (`benchmarks/agent-modeling/dimension-policy-development/scorecard.json`, archived)

An independent curator froze six further briefs behind a development gate.
The gate uses three disclosed workflows with the same candidate, native edit
requirements and time caps. It requires both tools to pass all stages, at least
two paired wins, and at least 25% lower median paired time before exposing
another held-out brief. Development gate and fixed order (`benchmarks/agent-modeling/dimension-transfer/gate.json`, archived)

On those three disclosed workflows the kernel won 3/3. Median paired build and
edit time was 27.7% lower. Crystal totals were 60.9 versus 78.0 seconds,
grate 78.2 versus 141.8, and shelf 80.1 versus 110.9 (kernel first).
Both tools passed all six stages each. The grate agent reused a drawing stored
inside the native checkpoint during revision. The other two used existing
procedural interfaces. A release compiler briefly shared the host during both
initial crystal attempts. The gate retained those times without adjustment.
Development scorecard (`benchmarks/agent-modeling/dimension-transfer/scorecard.json`, archived)

After the fifth batch, a literal-corner edit for ordinary polygon prisms
removed the need to re-enter an outline for a local change. Fresh agents
repeated the disclosed lightning rune. The kernel agent used the drawing
constructor and corner edit, taking 37.9 seconds to build and 24.8 to revise.
Blender took 46.0 and 35.1 seconds. Both passed the unchanged geometry and
native gates, for a 22.7% kernel time saving on this pair. Blender's total
also varied between attempts (56.8 seconds in confirmation, 81.1 on the
repeat). The independent held-out score above still applies.
Rune development scorecard (`benchmarks/agent-modeling/prism-corner-development/scorecard.json`, archived)

On the next two disclosed pairs, agents used the counted indexed-region edit
to raise a five-vertex row and a four-vertex face. The mat took 99.1 seconds
on the kernel and 87.8 in Blender. The puzzle block took 98.0 and 127.0.
Both passed every physical and native gate. One kernel win and a median
5.0% reduction fell short of the preregistered development threshold. The mat
agent wrote an additional analytic grid checker and the block agent constructed
its own face loops and checked the supporting planes.
Paired results (`benchmarks/agent-modeling/indexed-region-development/scorecard.json`, archived) ·
CPU and Metal checks of the earlier native models (`benchmarks/agent-modeling/indexed-region-development/workflow-check.json`, archived)

With a frozen SDK supporting editable separable height grids and convex
solids from extreme points, fresh agents repeated the mat and block, then built
and revised an asymmetric loading ramp. Kernel/Blender build-plus-edit times
were 64.8/124.5 s on the mat, 88.0/98.5 s on the block and 69.9/95.1 s on
the ramp. Both tools passed all stages, including independent native reviews.
Three wins and a 26.6% median reduction met the disclosed development gate.
The mat agent changed one retained height contribution. The block agent chose
a parameterized indexed surface and authored its face loops, so its time saving
cannot be attributed to the new convex constructor. Pairs ran on the same
busy Mac with one fresh agent per tool and brief. Development scorecard (`benchmarks/agent-modeling/relief-hull-development/scorecard.json`, archived) ·
CPU and Metal workflow checks (`benchmarks/agent-modeling/relief-hull-development/workflow-check.json`, archived)

After the sixth batch, a shorter named-drawing example and a guarded
`edit-dimension` command were tested on the disclosed robot foot. A fresh
kernel agent defined the four boxes once, then revised the middle toe with
one named edit. The kernel took 45.8 s to build and 24.9 s to revise. Blender
took 65.2 s and 49.0 s. Both tools passed both stages and independently
reproduced the required surfaces. This pair used 38.1% less time on the kernel.
The corresponding held-out pair before the change took 118.4 s on the kernel
and 99.9 s in Blender. Variation in both arms limits attribution. The held-out
score stays separate. Disclosed pair and signed review (`benchmarks/agent-modeling/named-drawing-development/scorecard.json`, archived) ·
Reference and Metal checks using the original retained source (`benchmarks/agent-modeling/named-drawing-development/workflow-check.json`, archived)

Fresh agents tested the counted batch edit on the disclosed mooring link, then
built and revised a cross-bored block and a cargo hull. Both tools passed every
stage. The link agent used the batch command for three coordinates but also
authored its cap and wall faces and wrote separate verification scripts.
Kernel/Blender totals were 107.5/90.8 s on the link, 78.2/116.8 s on the block,
and 87.6/95.7 s on the hull. Two wins and an 8.5% median time saving missed
the gate for another held-out batch. The public step-inspection shortcut and
coordinate tallies were added after the candidate freeze.
Development scorecard (`benchmarks/agent-modeling/batch-moves-development/scorecard.json`, archived) ·
CPU and Metal source replay (`benchmarks/agent-modeling/batch-moves-development/workflow-check.json`, archived)

With plane-capped profiles available, fresh matched agents ran the same three
disclosed briefs. The link agent drew the outline and hole between two planes,
then changed one outline X coordinate in the retained model. Both tools passed
all six of their stages. Kernel/Blender build-plus-edit times were 75.4/86.0 s
on the link, 74.6/113.2 s on the block and 79.0/72.7 s on the hull. The hull
agent authored indexed panels and separate verification scripts. Two wins and
12.3% median time saved fell short of the three wins and 25% required to open
another held-out batch. Each timing is one pair on a shared machine. The block
kernel agent sent the supervisor a status update and received no assistance.
Development scorecard and per-stage times (`benchmarks/agent-modeling/plane-profile-development/scorecard.json`, archived) ·
Original and revised link on CPU and Metal (`benchmarks/agent-modeling/plane-profile-development/workflow-check.json`, archived)

The next candidate added editable rectangular sections and a receipt reader.
On the cargo hull, the agent supplied four station rows and revised the two
left corners with one guarded station-side edit. It delivered directly into
the requested folder and checked both receipts. The matched totals were
52.072 s for the kernel and 80.816 s for Blender, a 35.6% saving. On the
cross-bored block they were 87.844/116.977 s. The link took 62.530/62.086 s;
the kernel agent copied its delivery and wrote separate finalization scripts.
Both tools passed all six of their stages and the independent native reviews.
The two unsolicited block-agent status updates received no modeling assistance.
Two wins and 24.905% median time saved missed the preregistered three-win,
25% gate. These are single pairs on previously disclosed briefs. The guidance
for delivering directly into the current folder was clarified after this run.
Development scorecard (`benchmarks/agent-modeling/rectangular-sections-development/scorecard.json`, archived) ·
Named cargo edit on CPU and Metal (`benchmarks/agent-modeling/rectangular-sections-development/workflow-check.json`, archived) ·
Literal cargo edit with the frozen candidate (`benchmarks/agent-modeling/rectangular-sections-development/candidate-workflow.json`, archived)

The next disclosed comparison gave both tools the same optional script for
hashing their chosen evidence files and marking them read-only. The kernel SDK
also described its seven drawing kinds and supported guarded multi-dimension
edits. Fresh agents passed all 12 stages. Kernel/Blender totals were
115.820/79.481 s on the link, 96.964/123.046 s on the block, and 71.561/86.238 s
on the hull. The block agent used the new batch command for all four passage
boundaries. Two wins and 17.0% median time saved missed the gate.
Scorecard (`benchmarks/agent-modeling/direct-delivery-development/scorecard.json`, archived) ·
CPU and Metal batch-edit replay (`benchmarks/agent-modeling/direct-delivery-development/workflow-check.json`, archived)

On the link, the combined time from the later native/OBJ file modification
until the agent finished each stage was 67.2 s for the kernel and 15.9 s for
Blender. The kernel agent wrote scripts to test the hole and the cap heights by
intersecting vertical lines with the OBJ triangles. The file timestamps also
include other checks and handoff work; they do not measure time in a single
operation. Timing diagnostic (`benchmarks/agent-modeling/direct-delivery-development/after-output.json`, archived)

The material interval candidate let agents query every occupied interval along
a world-axis line through the exported OBJ. Kernel drawings could retain
these expectations. Both tools received the same standalone query. It found
the empty hole, the new lobe and the material between sloping caps on both
tools' exports in an untimed check before the comparison.
Original and revised OBJ checks (`benchmarks/agent-modeling/direct-delivery-development/interval-workflow.json`, archived)

Fresh agents passed all 12 stages. The link took 45.647 s on the kernel and
120.582 s in Blender. The kernel agent used the interval query for the
through-hole and sloping walls. On the cross-bored block the totals were
82.189/101.685 s. On the hull they were 104.399/75.865 s. The hull agent's
first Python build omitted the required empty parameter-bound map; it also
wrote a separate source-locality check for the revision. The block kernel
agent sent one unsolicited status update and received no assistance. Two
wins and 19.173% median time saved missed the three-win, 25% development gate.
These single matched pairs use disclosed briefs and cannot isolate a feature's
causal effect. After the freeze the literal-only build was updated to accept
omitted bounds and reproduced the exact submitted OBJ. Named dimensions still
require explicit bounds. Scorecard (`benchmarks/agent-modeling/material-probe-development/scorecard.json`, archived) ·
Post-output timing (`benchmarks/agent-modeling/material-probe-development/after-output.json`, archived)

The revision comparison candidate added independent native reopening and
exact drawing/program field differences. Guarded edits also recorded the
original-to-revised drawing changes in their receipts. The cargo agent actually
used the comparison and both receipt checks. It finished the build and hidden
edit in 46.965 s versus Blender's 99.422 s. The cross-bored block took
104.938/111.180 s, and the link took 101.505/81.968 s. Both tools passed every
stage. On the link the kernel agent read the binary help, then used indexed
faces and a three-field patch. It sent one unsolicited status message and
received no assistance. Two wins and 5.614% median savings missed the gate.
Signed development scorecard (`benchmarks/agent-modeling/revision-compare-development/scorecard.json`, archived) ·
Untimed CPU and Metal native comparison (`benchmarks/agent-modeling/revision-compare-development/workflow-check.json`, archived)

In the next frozen candidate, native CLI help pointed agents to the drawing
constructors. All 87 public bundle files matched the previous run and the
binary changed. Every kernel agent consulted the new help. Both tools passed
all six of their build and hidden-edit stages. Kernel/Blender end-to-end times
were 69.456/94.518 s for the link, 81.374/103.994 s for the cross-bored block,
and 105.107/94.018 s for the cargo hull. The kernel won two pairs with 21.751%
median time saved. This missed the development gate for a new held-out run.
The kernel block agent sent one unsolicited status update and received no
assistance. The cargo agent spent 58.040 s after its output files were present
across both stages, including independent checks, evidence and handoff.
These times describe single runs on previously disclosed briefs.
Scorecard (`benchmarks/agent-modeling/modeling-help-development/scorecard.json`, archived) ·
Interface check (`benchmarks/agent-modeling/modeling-help-development/interface-check.json`, archived) ·
Post-output timing (`benchmarks/agent-modeling/modeling-help-development/after-output.json`, archived)

After timing, a separate exact triangle contact audit checked all 12 submitted
OBJs. It found zero improper contacts. A CPU-reference and Metal replay of the
cargo build and native edit reproduced both graded exports byte for byte. Both
receipts included the same audit of 174 potentially contacting triangle pairs
for each 28-triangle export. The contact check ran on the CPU in both replays.
Post-run intersection evidence (`benchmarks/agent-modeling/modeling-help-development/post-run-intersection-check.json`, archived)

Both arms next received the same optional triangle-contact checker. The link
took 138.606 s in the kernel and 120.268 s in Blender. The cross-bored block
took 129.562 s and 147.029 s, respectively. Both agents used the checker in
both stages of both cases. The Blender cargo build was externally interrupted
before its completion response. Both original agents subsequently completed
the withheld edit, and independent inspection accepted all 12 physical/native
deliveries. The interrupted pair has no end-to-end timing or three-pair median.
Development results and interruption (`benchmarks/agent-modeling/triangle-contact-development/scorecard.json`, archived)

The link agent had manually patched one bound corner’s affine offset. A later
SDK command reproduced the same graded export on CPU and Metal by changing that
single field. Untimed local-offset replay (`benchmarks/agent-modeling/triangle-contact-development/local-offset-replay.json`, archived)

On a separate disclosed robot-foot build and hidden toe extension, the kernel
agent chose a box-union drawing and discovered `edit-box-face`. It finished
in 68.625 s versus 116.273 s for Blender. Both stages passed in both arms.
The kernel used 14 tool calls and Blender used 11. The signed comparison covers
one pair. An untimed CPU and Metal replay also passed the original and revised
physical grades, with only the middle toe’s four end coordinates changing.
Robot-foot agent comparison (`benchmarks/agent-modeling/local-edit-transfer/scorecard.json`, archived) ·
CPU and Metal replay (`benchmarks/agent-modeling/local-edit-transfer/foot-replay.json`, archived)

The cross-bored block also has a direct stock-and-cutter drawing. An untimed
build used one stock box and two through-cutters. One retained half-width
parameter widened both passages. CPU and Metal produced identical 136-triangle
exports at each stage. All exposed grid panels passed, the contact audit found
zero issues, and the original frozen grader accepted both stages on both
executors. Stock-and-cutter replay (`benchmarks/agent-modeling/stock-cut-development/block-replay.json`, archived)

With the stock/cutter drawing and bound-corner edit frozen, both tools passed
all three builds and all three hidden edits. The link took 105.768/112.096 s,
the block 136.821/106.312 s, and the cargo hull 57.631/94.555 s (kernel/Blender).
Two wins and 5.645% lower median time missed the development gate. The link
agent used the local offset. The block agent used the cutter drawing and
changed its two retained half-widths. Its first build specified ranges that
could meet or cross, including independently bound coincident cutter planes.
The rejection, diagnosis, retry and copying the outputs into its delivery
folder all count. Two unsolicited status updates from each of the kernel
link and block agents received no guidance. The existing held-out scores stand.
Signed development results (`benchmarks/agent-modeling/stock-cut-development/scorecard.json`, archived) ·
Post-output costs (`benchmarks/agent-modeling/stock-cut-development/after-output.json`, archived)

After scoring, the SDK started reporting the axes, neighboring expressions and
ranges for up to eight order conflicts in a single error. Discovery now shows
how to publish directly into a chosen delivery directory. The exact rejected
block declaration still fails and the contestant's correction compiles. The
effect on agent time is unmeasured.
Diagnostic replay (`benchmarks/agent-modeling/stock-cut-development/plane-diagnostic-replay.json`, archived)

## Literal stock and cutter plane editing

A count-checked `edit-box-faces` command now edits several literal bounds of
retained union or stock-and-cutter drawings atomically. Agents can author ordinary
coordinates and later select the original planes to change. The source, full
parameter domains, native attributes and physical target checks guard publication.
The junction-block replay on CPU and Metal matched the previously graded original
and widened surfaces byte for byte. A separate `polygon_loop` helper supplies
literal circular or elliptical polygon samples for sketches and drawings.
Interfaces and focused checks (`benchmarks/agent-modeling/literal-plane-development/README.md`, archived)

Fresh matched development agents passed all six stages per tool. Kernel/Blender
build-plus-edit totals were 121.045/146.245 seconds for the link,
106.504/157.798 for the block and 78.132/130.263 for the cargo hull. The kernel
won three pairs with 32.51% lower median paired time, meeting the predeclared
development threshold. The block agent discovered the new batch edit. The link
agent sampled its polygon directly. These results include all discovery, checks
and sealing. They come from disclosed tasks on the shared Mac, after prior
development looks. The seventh confirmation uses the same frozen candidate.
Signed scores (`benchmarks/agent-modeling/literal-plane-development/scorecard.json`, archived)

## Modeling fixes after the seventh confirmation

The original rejected handwheel profile now triangulates with positive authored
and represented orientations. Indexed cage drawings retain geometry checks from
one declaration and support guarded local and named edits. Nested program errors
now include their underlying cause in SDK messages. Replays of the handwheel
and impeller pass all eight build/edit stages across CPU reference and Metal,
including native reopening and the frozen external grader. The numerical review
records warnings from two thin handwheel cap triangles and unchanged acceptance
under a supplemental distance calculation.
Fixes and focused evidence (`benchmarks/agent-modeling/post-v7-modeling/README.md`, archived)

A fresh disclosed comparison of three v7 tasks missed the continuation threshold.
The indexed-cage impeller finished 13.90% faster, terrain took 7.23% longer, and
the handwheel remained slower. Frozen handwheel re-export checks rejected both
tools due to supervisor precision and unit-handoff defects. Supplemental repaired
reopens pass the original equivalence threshold. All primary failed scores are
retained. The next-run exporter and unit handoff address those defects, and SDK
measurement diagnostics now expose actual values and expected bounds.
Full development result (`benchmarks/agent-modeling/post-v7-modeling/development-results/README.md`, archived)
