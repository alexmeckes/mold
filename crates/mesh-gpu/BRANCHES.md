# Parallel branch experiment

`branches::BranchEngine` uploads one immutable packed base. `evaluate(ctx, mode,
requests)` submits a single command buffer for up to 128 independent branches,
each containing up to four sequential single-edge splits. Dispatch boundaries
order dependent searches and mutations. The default indexed search runs one
invocation per branch; atomic minima/maxima recover the at most two incident
face indices without a serial face prefix scan. Build runs one invocation per branch, doing bounded
patch copying and at most two face mutations. Appended faces follow ascending
source face index, matching reference ordering. Failure state is branch-local.

SharedPatches reserves eight private patch slots per branch, an ID map, eight
appended faces, four appended vertices, and a nine-word changed-face overlay. Only touched base patches are copied.
DenseCopy uses identical search/build scheduling but initializes every face patch
privately before the first operation. Both modes share immutable base positions;
this is a dense **face connectivity and attributes** baseline, not a full position
copy benchmark. Patch size is 1..256 faces. Unused reserved slots count in memory.

Status zero is provisional. `Batch::download` explicitly materializes logical
meshes on GPU, reads the output once, and validates every successful mesh using
`mesh_core::validate_mesh` exact predicates. Only `Some(mesh)` results are
publishable. Missing/nonmanifold edges and invalid endpoints/t reject branches on
device; numeric degeneracy is gated by exact CPU validation after materialization.
There is no claim of a complete device-only publication validator.

Stats distinguish shared base, allocated private/work bytes, dense logical bytes,
and materialized output. Peak is an allocation estimate including output staging,
not an OS/device-residency measurement; shader/driver allocations and host retained
mesh copies are excluded. A 512 MiB peak estimate and device binding/dispatch
limits reject oversized work before allocation. Engine construction completes base upload and caches pipelines. Evaluation host wall includes
configuration uploads, submission and compact status wait.
Materialize time includes GPU assembly, geometry download and exact CPU validation.
These are host wall observations, not GPU timestamp measurements or speedups.

`evaluate_winner(ctx, mode, requests, target)` instead leaves candidates resident,
scores the latest appended vertex by squared f32 distance to a finite target,
and performs a device reduction. Its bounded serial reduction examines at most
128 candidates, in index order; exact score ties select the lower original index.
Nonzero operation status, no appended vertex, or nonfinite score exclude a branch.
Scores use separate squared components followed by `(xx + yy) + zz`; this is a
provisional ranking, not a topology validity certificate. Floating arithmetic
can differ across adapters, so arbitrary cross-device winner identity is not
promised.

`WinnerBatch::download_winner` consumes the resident batch. It downloads only a
16-byte record (index, score bits, appended-vertex count, face count), explicitly
materializes that branch into one output buffer, and validates it once. Outcomes
are `NoWinner`, `Accepted`, or `Rejected`; rejection does not try the next score.
Only `Accepted` exposes a mesh. Candidate buffers remain alive through validation.
No-winner downloads no geometry and performs no final full validation. The source
and sibling state stay immutable. Selection metadata is private in `WinnerBatch`.

This path preflights one output allocation rather than every candidate output;
dense private storage can still exceed binding limits. `compact_readback_bytes`
counts selection transfer; `geometry_readback_bytes` counts the single capacity
buffer including its reserved four vertices/eight faces. That size is independent
of branch count. `validation_calls` counts final selected-mesh validations.
`score_selection_ms` includes resident candidate execution and compact selection
synchronization; `materialize_ms` includes selected assembly/readback/validation.
Peak includes resident base/private/status/config/selection buffers, the copied
winner config, output, and staging; it excludes driver allocations and host meshes.
Existing `evaluate`/`download` retain their validate-all behavior and capacity checks.

Newly interpolated position and UV components are checked with integer exponent
masks during branch construction; nonfinite components set branch-local status
bit 64 and make the candidate ineligible. The winner materializer copies position
words directly, preserving untouched signed zero and subnormal bit patterns.
The explicit scoring expression documents source operation order; shader compiler
floating-point contraction/relaxation and adapter behavior can still affect nearby
scores. Distinct dyadic benchmark inputs avoid claiming universal f32 identity.


## Indexed incidence and scan control

`BranchLookup::{IndexedIncidence, FaceScan}` selects the search policy through
`evaluate_with_lookup` or `evaluate_winner_with_lookup`. Existing `evaluate` and
`evaluate_winner` default to `IndexedIncidence`. Both policies use identical
build, numeric eligibility, score, reduction, materialization and validation code.
`FaceScan` remains a same-build control; shared initialization is bounded in both
policies, so it is not an unchanged historical executable.

At engine setup, the CPU builds a sorted immutable edge table and uploads it
alongside the packed base mesh. Each four-word record contains canonical endpoint
IDs and one or two original incident face IDs (the absent second face is a
sentinel). Setup validates the source before building this index. The table is
retained for both lookup policies and included in `base_bytes`, peak accounting,
the 512 MiB budget and the binding limit. `index_bytes` is a subset of
`base_bytes`, not additional storage to sum twice; engine getters expose both
before evaluation, including for conditions whose private allocation is rejected.

Each branch additionally records at most eight distinct modified **base** face
IDs; appended face IDs are implicit in its face count. This nine-word private
overlay is independent of copied patch contents and is updated for both DenseCopy
and SharedPatches. It records every distinct base face at mutation time, even when
its patch was already private. Four operations can modify at most eight base
faces and append at most eight faces.

An indexed query binary-searches the immutable edge table, gathers at most two
original incident faces, eight changed base faces, and eight appended faces, then
deduplicates IDs before checking current triangle edges. Filtering current
triangles removes retired incidences; the changed/appended overlay finds edges
that did not exist in the source. The search inspects at most 18 candidate face
IDs per operation, independent of source face count or patch size, in addition to
the logarithmic edge-key search. It never scans whole patches. Build still orders
incident faces by index, preserving reference triangle ordering and UV seams.
These are static bounds, not measured query counters.

SharedPatches initialization dispatches one bounded workgroup per branch; indexed
search dispatches one invocation per branch. DenseCopy initialization continues to
copy all source face patches. FaceScan search retains its full current-face scan.
All kernels and both search pipelines are cached at engine setup. No index or
loser geometry is downloaded for winner selection.

## Winner phase diagnostics

`WinnerBatch::download_winner_with_timing(ctx, WinnerTiming::Normal)` is the same
path as `download_winner(ctx)`: it adds no extra synchronization.
`WinnerTiming::Separated` inserts an explicit device completion wait after
submitting winner materialization and before starting geometry readback. This is
a diagnostic mode with an extra fence, not a faster production path.

`materialize_ms` remains the inclusive host wall duration. Its disjoint phase
fields are `materialize_submit_ms` (output/config allocation, encoding, enqueue,
and error-scope handling), `materialize_wait_ms` (the diagnostic fence only),
`geometry_readback_ms` (staging/copy, map, synchronization and host byte copy),
`mesh_decode_ms` (bytes/words into mesh vectors), and `validation_ms` (the selected
validation implementation). Minor bookkeeping between phases remains
only in the inclusive total. These are host wall timings, not shader timestamps.
Normal readback can include pending assembly work; separated readback begins
after assembly completion but still includes its own transfer synchronization.
Neither timing alone proves GPU kernel execution duration.

`materialize_fenced` is true only when that extra diagnostic fence ran. No-winner
outcomes leave all materialization phase times zero and this flag false in either
mode. Benchmark normal and separated totals together before attributing a slow
readback phase to transfer rather than pending assembly or synchronization.

## Selected-mesh validator choice

`download_winner_with_options(ctx, timing, validation_mode)`
selects the validator; `download_winner` and `download_winner_with_timing`
default to `Optimized`. `BranchStats::validation_mode` records the requested mode,
including no-winner outcomes. Each selected candidate still receives exactly one
validation decision, and rejection still never retries another candidate.

The optimized full validator uses a certified binary64 orientation filter with
fallback to the unchanged exact BigInt predicate, together with flat topology
storage. The reference
validator remains available for independent acceptance comparisons and benchmarks.
The filter's conservative error bound is credited to Shewchuk's published
[predicates.c](https://www.cs.cmu.edu/afs/cs/project/quake/public/code/predicates.c)
(`ccwerrboundA`); uncertain or zero determinants take the exact fallback. Floating
filter code uses ordinary separate operations, without fast-math or fused mul_add.

`ChangedRegion` is an explicit experimental option. Engine setup independently
validates and owns an immutable source/cache; batches share it through an `Arc`.
The validator compares actual decoded output bits against that source before
checking changed faces, affected edges and complete incident fans at affected
vertices. Discovery still scans the mesh. Changes outside the supported bounds
fall back to optimized full validation. `full_validation_calls` and
`region_validation_calls` classify the selected decision exclusively, while
`validation_calls` counts their total. Discovery, local and fallback timings are
disjoint components of inclusive `validation_ms`. No-winner calls leave them zero.

The complete output is still read back and exposed only after validation. The
host cache's logical payload estimate is separate from GPU buffer accounting;
hash buckets, vector spare capacity, object headers and allocator overhead are
not included in that estimate. See the [changed-region experiment](../../docs/changed-region-benchmark.md)
for setup accounting, limits and matched CPU controls.

## Whole-surface brush-field objective

`evaluate_winner_with_policy(ctx, mode, lookup, requests, target, policy)` accepts
`mesh_core::ScorePolicy`. Existing winner methods retain `LatestVertexDistance`.
`BrushField { inverse_radius_squared }` requires a finite positive inverse radius
squared. Its anchor is the latest appended vertex. At every current triangle
centroid `c`, it compares two radial fields, one centered at the anchor and one at
the target: `w(c, center) = 1 / (1 + inverse_radius_squared * distance_squared)`.
The score is the mean of `(w(c, anchor) - w(c, target))^2` over all current faces.
Changing the anchor affects every face term; unchanged source faces cannot be
omitted as a constant contribution.

Centroids use `((p0 + p1) + p2) * (1.0f32 / 3.0)` componentwise. Squared distance
uses `(dx*dx + dy*dy) + dz*dz`. Nonfinite centroids, squared distances,
denominators, residual terms, partial sums or final scores make the branch
ineligible. Overflow does not silently turn a radial weight into zero. Nonfinite
prepared centroids can exist for an otherwise valid extreme-coordinate mesh;
only brush scoring uses them, so legacy distance scoring remains available.

Engine setup caches three f32 centroid components per source face in the same
immutable GPU base buffer, after the edge index. These bytes are included in
`base_bytes`; `centroid_bytes` reports the subset. Per batch, a parallel target
pass computes source target-field weights once, inside the timed evaluation.
Every branch reuses those weights and centroids on unchanged source faces.
Changed base faces are recognized by the bounded changed-face overlay; their
current centroid and target weight are both recomputed. Appended faces receive
fresh centroids and weights as well.

The score kernel dispatches one 64-lane workgroup per face tile and branch, with
one current face term per lane and zero padding. A workgroup tree adds lower and
upper halves at strides 32,16,8,4,2,1. A separate reduction dispatch processes
branches in parallel, summing each branch's tile partials in ascending order and
dividing by its actual current face count. A final device invocation selects the
lowest finite score, breaking exact ties by original branch index. CPU scoring
uses the same reduction order. Adapter floating-point contraction and rounding
can still change close nonzero scores; zero-target tests and benchmark score
margins do not establish universal cross-device winner identity.

For N branches and T=`ceil((source_faces+8)/64)` tiles, resident scoring storage is
`4*(source_faces + N*T + N)` bytes: target weights, tile partials, and final branch
scores. It is included in `work_bytes`, peak estimates and preflight capacity
checks. Legacy scoring binds a four-byte placeholder, also accounted. No score
array is downloaded. Selection still reads only 16 bytes; only one winner output
is assembled and validated under the requested validation policy.

`scoring_work_bytes` reports that allocated storage. `scoring_dispatch_lanes`
counts dispatched score-kernel lanes including padding and ineligible branches;
`scoring_face_capacity` is the N*(source_faces+8) upper bound, not an observed
number of eligible face terms. These static allocation/dispatch counts are not
GPU performance counters. `score_policy` records the chosen objective, and engine
`centroid_bytes()` exposes prepared centroid storage for cold-setup reporting.

The score workgroup snapshots immutable branch status, step/face counts and anchor
once, and builds two 32-bit masks for changed base faces in that 64-face tile.
A uniform barrier publishes this metadata to all lanes, including failed branches
and empty programs. Face arithmetic and the reduction expression order are
unchanged. Sharing the anchor through workgroup storage can still alter shader
compiler contraction or rounding: on the reviewed Metal adapter a theoretically
zero centered brush score changed from zero to about `1.1e-17`. Centered tests
therefore allow an absolute score residual of `1e-12` while checking the exact
selected index and resulting geometry. Duplicate-program ties still select the
lowest original index. The primary benchmark uses an offset, nonzero target and
an independently checked score tolerance. No causal speedup is attributed to this
metadata change without a measured same-build control.

## Reusable winner workspace and optional device profiling

`create_winner_workspace(ctx, mode, branch_capacity, policy)` allocates reusable
configuration, private patches, status, scoring, selection, one geometry output,
and two readback staging buffers, plus two bind groups. Mode, engine identity,
context, branch capacity and scoring-policy variant define its compatibility.
Targets, requests, branch count up to capacity, lookup choice, validation mode,
and a valid brush inverse radius may change between calls. `setup_ms()` includes
allocation/bind preparation and queue draining. `allocated_bytes()` includes all
owned GPU buffers, staging and optional timestamp buffers, excluding the shared
engine base and host validation cache. When retaining several workspaces, sum
those allocations and count the shared engine base once.

`evaluate_winner_reusing(ctx, &mut workspace, requests, WinnerRunOptions)` completes
selection, readback and validation synchronously. No resident batch escapes the
exclusive borrow. Every call uploads a full zero-padded configuration and clears
private patches, status, scoring, selection and output before running the selected mutation dispatch schedule. Staging is overwritten by the next copy and unmapped
after each read. Request uploads, resets, encoding, submission, readback, decoding
and validation remain timed. Reuse retains resources, not command buffers: encoders
are newly recorded each call. Fresh winner APIs remain the same-build allocation
control; no pass fusion is included in reuse; shortened scheduling is an explicit independent control.

Host input errors (capacity, request shape, target/policy, engine or context)
reject before beginning a workspace operation and allow a subsequent valid call.
An operational error after work begins poisons the workspace, because partially
recorded timestamp queries or mutable buffers cannot safely be reused. Subsequent
calls explicitly require workspace recreation; `is_poisoned()` exposes that state.
No-winner and rejected-winner outcomes are successful completed operations and
permit reuse. They do not trigger retrying another candidate.

`buffer_allocations`, `bind_group_creations`, `encoder_creations`, `submissions`,
`compute_passes`, `dispatches` and `upload_bytes` count explicit application GPU
operations, excluding driver internals and host vectors. A completed unprofiled
winner currently uses four encoders/submissions in both paths, and 18 compute
passes/dispatches for brush or 15 for latest distance under FixedFour. Fresh allocation uses nine
buffers and two bind groups; reuse uses zero new buffers or bind groups per call.
No-winner returns earlier and performs no geometry transfer or validation.

Create the context with `GpuContext::new_with_profiling(true)` to request optional
GPU timestamp queries. Availability is explicit via `timestamp_status()`. Both
fresh and reusable winner paths attach beginning/end queries to the same named
compute passes. Workspaces retain the query set, resolve buffer and staging;
fresh batches allocate their own. Available timestamp buffers are included in peak
and workspace byte accounting; query-set internal backend storage is unknown and
excluded. Disabled contexts allocate no profiling resources. Unsupported contexts
produce explicit empty reports rather than fabricated durations.

`device_profile` reports named compute-pass durations, query counts/period and host
encoding/collection overhead. Those GPU durations exclude clears, uploads,
readback copies, dispatch gaps and CPU work, and their sum is not end-to-end GPU
wall time. Profiling introduces overhead and can alter scheduling; compare normal
unprofiled totals separately. No-winner profiling needs an extra resolve encoder
and submission, explicitly counted. The existing normal/separated host timing
choice remains independent of optional device profiling.

Phase durations are optional. Raw zero/missing or backward timestamp pairs are
invalid, and reusable profilers reject samples older than the largest valid
endpoint from their previous completed collection. This also catches stale
nonzero query results. Invalid phases retain raw ticks and an explanation but
have no duration; a partial valid sum cannot stand in for missing work. Metal
assembly sampling has exhibited both missing and stale values despite verified
shader output. The underlying backend issue remains unresolved.


`WinnerRunOptions::schedule` explicitly selects `BranchSchedule::FixedFour` or
`ActiveSteps` for reusable calls. FixedFour retains four search/build/advance
rounds regardless of request length; all fresh APIs retain that schedule.
ActiveSteps runs the maximum requested program length in the batch, including
programs that later fail, bounded by zero through four. It changes dispatch count,
not shader arithmetic, branch eligibility, score reduction or publication policy.
An all-empty batch still initializes and scores/selects, returning no winner.

`stats.schedule` and `mutation_rounds` record the selected schedule and actual
round count. For two-step candidates, ActiveSteps removes six idle compute
passes/dispatches: a selected brush winner uses 12 instead of 18, and latest
distance uses nine instead of 15. Device query counts follow the actual pass
count. Benchmark fixed allocation versus reused allocation separately from fixed
versus active scheduling; combining both changes alone cannot attribute a gain.
