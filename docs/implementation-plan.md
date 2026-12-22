# Implementation plan for the Rust mesh kernel

Current work: [precise constructors](precise-constructors.md) add authored f64
revolutions, hollow profile sweeps, matched multi-section lofts and open-section
sweeps for subsequent shelling. Typed direct commands, precise feature-stack
parameter edits, discovery and native capability tracking are implemented.
Sources and station domains remain immutable; parameter regeneration is atomic.

The paired bent intake (`artifacts/precise-constructors/README.md`, archived) passes CPU
reference and Apple M5 Pro / Metal across baseline, changed and returned states.
Independent per-component and assembly checks pass unchanged 2e-6 gates, with
worst canonical volume/position errors 8.881784197001252e-15 and
5.329070518200751e-15. Export position error peaks at 1.5534106845294104e-7;
export volume remains diagnostic. Exact paired meshes/fields/roles/source/GLBs,
previews, replay, invalid-edit atomicity, native recovery and undo/redo pass.
The largest checkpoint is 47,000,748 bytes under the unchanged 64 MiB limit.
The five parts retain declared 0.125 interface gaps, without a joined-duct claim.

Review found and fixed a thin uncapped-loop precision inversion: recipe error and
anchor/target audit bounds now use the smaller of the generated mesh feature
and an exact conservative authored-section edge/clearance bound, including open
hairpins. Final focused verification passes 22 Rust tests, 387 Python tests,
strict workspace Clippy, two byte-exact legacy checkpoint reopenings and the
11-request reference example. The coverage report (`artifacts/precise-constructors/coverage-summary.json`, archived)
separates these checks from the supplemental workspace invocation begun before
that final correction. Static actual-GPU exports were reviewed; browser and
material/UV appearance acceptance remain unexecuted. Optimization remains paused.

Previous work: [precise rounded detailing](precise-rounded-detailing.md) adds bounded
rounded rectangular/capsule details, segmented rim/top fillets, concave boss-base
and pocket-floor fillets, and welded concentric corner patches. Sharp polygonal
rims retain miter joins; this is not a general rolling-ball or spherical-corner system.
The same original enclosure source, wall/height/draft controls, mounting domains
and 2e-6 position/volume gates remain fixed. Radius and sample-count edits use
the existing precise stack and atomic batch transaction/recovery interfaces.

The paired rounded workflow (`artifacts/precise-rounded-detailing/README.md`, archived)
passes all four cases on CPU reference and Apple M5 Pro / Metal, with exact
meshes, IDs, fields, roles, immutable sources, GLBs and normalized requests.
Worst canonical volume/position errors are 5.684341886080801e-13 and
7.993605777301127e-15. Decoded GLB position error peaks at 3.747381942531547e-7;
its volume remains diagnostic. The largest checkpoint is 54,324,815 bytes under
the unchanged 67,108,864-byte cap, including byte-identical returned reopening.
Independent geometry, successful prepare/commit, rejection atomicity, changed
native reopening, continued regeneration and undo/redo pass. Sixteen focused
Rust tests, 374 Python tests, strict Clippy and ten old checkpoint reopenings pass;
the complete workspace run passes 2,344 tests across 452 groups, with six existing
manual diagnostics ignored and successful doc-test groups for six crates.
Static full views and fixed-scale
closeups were reviewed; browser/material/UV appearance acceptance is unexecuted.
Source overlays bind the tested implementation; later acceptance edits are
audited separately as Markdown-only. Ordinary f32 and original-panel/Y surface
fidelity gaps remain open. Optimization remains paused.

Previous work: [precise solid detailing](precise-solid-detailing.md) adds bounded planar
pockets, parallel-exit openings, integrated pads and physical detail/rim chamfers.
Precise stacks retain editable f64 detail footprints and complete parameters, with
fixed source targets and sparse cap-triangle names tied to normalized corner triples.
Atomic `edit_batch` updates 1–32 distinct named controls before one full regeneration;
individual actions keep their existing behavior and native history is retained.

The accepted original enclosure cycle (`artifacts/precise-solid-detailing/README.md`, archived)
passes CPU reference and Apple M5 Pro / Metal with unchanged source coordinates,
wall/height/draft controls, fixed mounting domains and 2e-6 position/volume gates.
Worst canonical volume error across all five cases is 1.7053025658242404e-13;
the changed enclosure error is 5.684341886080802e-14. Decoded GLB position error
peaks at 3.725290298461914e-7. The largest checkpoint is 25,092,680 bytes under
the unchanged 67,108,864-byte bound, including returned-state byte-exact reopening.
Paired meshes, attributes, roles, source, exports and normalized requests match.
The earlier sequential return restored geometry but exceeded the native size limit;
the new batch API retains all authored edits without pruning history or raising it.

Focused verification passes 56 Rust and 363 Python tests, strict workspace Clippy,
eight retained profile checkpoint reopenings and CPU/Metal smoke. The full workspace
runtime suite was not rerun. Static export preview review is separate from unexecuted
browser visual acceptance. General curved-face Booleans, arbitrary rim topology,
ordinary f32 precision and original-panel/Y surface fidelity remain outside this pass.
Optimization remains paused.

Previous work: [precise profile solids](precise-profile-solids.md) construct drafted,
stepped and hollow solids directly from authored f64 profiles. Precise stacks retain
same-kind height/draft, station, wall and floor parameters, with immutable authored
boundaries and atomic dependent regeneration. Caps are triangulated with exact
represented-boundary predicates; configured GPU recipes construct positions from
authored anchors, followed by CPU validation. Ordinary f32 guards remain unchanged.

The original combined enclosure cycle (`artifacts/precise-profile-solids/README.md`, archived)
passes the unchanged 2e-6 volume gate on CPU reference and Metal, with error
5.684341886080802e-14 at the changed parameters. Source hashes, recovery, output
roles and baseline restoration are checked separately. GLB position quantization
and exported volume remain separate from canonical mesh fidelity. This does not
add arbitrary source-profile edits, feature insertion or precise Scalar programs.
Optimization remains paused; original-panel/Y surface-fidelity work is still open.

Previous work: [editable precise feature stacks](precise-feature-stack.md) retain
shell thickness/weight values and proper rigid placement as an ordered, bounded
feature definition. Definition captures an immutable precise source; each edit
regenerates all stages through the configured executor and publishes atomically.
Named targets, frozen source weight domains, `$base` retirement provenance and
persistent allocation high-water keep downstream selections and agent recovery
explicit. Direct geometry/selection mutation rejects while a stack is live.

The original canopy thickness cycle (`artifacts/precise-feature-stack/README.md`, archived)
passes `0.1 → 0.12 → 0.1` in one document on explicit CPU reference and actual
Apple M5 Pro / Metal, including save/reopen at the changed state. Source geometry
and unrelated parts remain exact; returning thickness restores exact geometry,
attributes and feature output membership with fresh generated IDs. Paired
executors agree on meshes, IDs, roles, source snapshots, normalized requests and
GLB bytes. Independent exported thickness residual peaks at
1.4218709798452522e-7 under the unchanged 8e-7 gate. The retained run verifies
979 source hashes and its executable hash. This is a thickness-only edit of the
original baseline source, not regeneration of the older multi-control changed
canopy recipe. General Scalar programs, source/topology feature edits and the
original-panel/Y surface-fidelity gaps remain outside this milestone.
Optimization remains paused. The full workspace check (`artifacts/precise-feature-stack/checks/coverage-summary.json`, archived)
passes 2,284 Rust tests (six existing manual diagnostics ignored), doc tests,
344 Python tests, strict Clippy and CPU/Metal integration smoke.

Previous work: [precise surface solids](precise-surface-solids.md) implement explicit
f64 quad shelling, rigid component placement and audited local-coordinate GLB
export. The original canopy (`artifacts/precise-surface-solids/README.md`, archived) passes
both original parameter sets on CPU reference and actual Apple M5 Pro / Metal,
with exact meshes, IDs and GLBs. Independent checks cover closed topology,
coordinates, area, volume, thickness, export connectivity/winding and recovery.
Exported paired-normal thickness error peaks at 1.4218709798452522e-7 under the
unchanged 8e-7 gate. The original ordinary-f32 shell continues to reject under
unchanged guards; the precise path is explicit and preserves authored controls.

Programs are baked before precise entry. Independent parts are constructed and
staged first to avoid temporary source contact; retained operands and final
coordinates stay unchanged. Precise Scalar programs remain unsupported. Export
tolerance covers f64 evaluation of serialized transforms; f32 consumer arithmetic
has a separate diagnostic. Old precise native recovery passes typed-bit and
envelope checks. Browser review is unavailable, and optimization remains paused.
Broader surface-fitting and production closed-solid limitations below remain open.
Final verification covers all 442 workspace test executables across the original
run and continuation: 2,274 Rust tests pass and six existing manual diagnostics
are ignored. Doc tests, 335 Python tests, strict Clippy, release build and
reference/Metal smoke pass. A stale chamfer test reproduced on the parent commit
was corrected to match its existing crease contract; geometry guards are unchanged.

Previous work: [connected surface modeling](connected-surface-modeling.md) is
**partially accepted**. Opt-in quad rail/open sheets, declared variable-section
rows and exact welded open-chain lofts are implemented with document, program and
native interfaces. The retained evidence (`artifacts/connected-surface-modeling/README.md`, archived)
separates a passing primitive workflow (`artifacts/connected-surface-modeling/primitive-workflow/summary.json`, archived)
from the original finished canopy. CPU reference and actual Apple M5 Pro / Metal
agree exactly on primitive meshes, IDs, assemblies and GLBs, with independent
vertex/area/topology checks and transactional/native recovery. Only the shell
step is excluded; source roof/fascia/lip geometry remains welded.

The finished baseline thickness-0.1 and changed thickness-0.12 canopies reject
`quad_shell` before staging on both executors under unchanged precision guards.
The CPU (`artifacts/connected-surface-modeling/connected-surfaces-reference-2/summary.json`, archived)
and Metal (`artifacts/connected-surface-modeling/connected-surfaces-gpu-2/summary.json`, archived)
reports retain those failures. Ordinary-f32 finished-shell acceptance remains open;
the separately specified [precise surface-solids path](precise-surface-solids.md)
above now passes the canopy. Changing frozen targets, thicknesses or guards would
not clear the ordinary-f32 milestone. Synthetic downstream
staging checks are separate from the actual constructor rejection.

Final focused validation passes 191 Rust tests: 17 model, 13 document, 136 native,
21 CLI, one schema-contract, one program preallocation-bound and two GPU-crate
checks (explicit CPU reference and actual Apple M5 Pro / Metal, 31 Metal
dispatches). Quick integration passes formatting, strict workspace Clippy, release
CLI build, reference smoke and 332 Python tests. The primitive
post-run audit (`artifacts/connected-surface-modeling/primitive-workflow/post-run-hash-audit.json`, archived)
verifies 967 frozen source hashes and the executable hash; its independent
coordinate/area/unrelated-volume bounds pass. The
legacy proof (`artifacts/connected-surface-modeling/checks/legacy/report.json`, archived)
verifies exact old baseline/changed checkpoint loading and fresh triangle
regeneration, including IDs and attributes. These results retain the partial
milestone status. Visual review
remains unavailable; the full workspace runtime suite was not rerun. Optimization
remains paused and no performance result is claimed.

Previous work: [rail-guided surfaces](rail-guided-surfaces.md): explicit immutable
profile correspondence, physical-distance path lofts, two-rail sheets and open
section sweeps. The widening canopy and changed controls pass CPU reference and
actual Apple M5 Pro / Metal with exact meshes, IDs, assemblies and GLB bytes.
Retained evidence (`artifacts/rail-guided-surfaces/README.md`, archived) records independent
vertex, open-sheet area/topology, closed support volume and centroid-anchor
checks, 956 frozen source hashes, diagnostics and transactional/native recovery.
Focused model/document/native/CLI/schema and reference/Metal GPU-crate tests pass;
325 Python tests and quick integration pass. Components remain separate; welded
contact, collision clearance and structural behavior are outside acceptance.
Visual review remains unavailable; the full workspace runtime suite was not
rerun. Optimization remains paused; no performance result is claimed.

Previous work: [sampled path shaping](path-shaping.md): physical-distance sample,
trim and split, planar offsets, exact endpoint joining, sampled circular corner
fillets and deformation of an existing ribbed panel along a named path. The
service corridor passes baseline/changed variants on CPU reference and actual
Apple M5 Pro / Metal with exact meshes, IDs, assemblies and GLBs.
Retained evidence (`artifacts/path-shaping/README.md`, archived) records independent vertex,
volume, physical opening and sampled vertical-gap checks, 948 frozen source
hashes and recovery. Focused CPU/document/native/CLI and Metal tests pass;
317 Python tests and quick integration pass. Visual review remains unavailable;
the full workspace runtime suite was not rerun. Optimization remains paused.

Previous work: [curve-driven modeling](curve-driven-modeling.md): f64
trim/split/reverse derivations, closed cubic sweeps, named-curve repetition and
named-profile lofts. The editable walkway passes baseline/changed variants on
CPU reference and actual Apple M5 Pro / Metal with exact meshes, IDs, assemblies
and GLBs. Retained evidence (`artifacts/curve-driven-modeling/README.md`, archived) includes
independent station/frame/volume/topology/opening checks, frozen source hashes,
recovery and earlier rejected oracle assumptions. The unrelated consumer remains
exact under fresh IDs. Final focused GPU tests, 311 Python tests and quick
integration pass. Visual review remains unavailable; the full workspace runtime
suite was not rerun. Optimization remains paused.

Previous work: [reusable curves and profiles](reusable-curves-profiles.md):
program-local f64 cubic paths and named planar sections shared by bounded sweep
consumers. Shared section/path parameter edits regenerate dependent consumers
while unrelated content remains exact under fresh allocation IDs. Both frozen
variants pass CPU reference and actual Apple M5 Pro / Metal with exact meshes,
IDs, assemblies and GLBs; retained evidence (`artifacts/reusable-curves-profiles/README.md`, archived)
includes analytic section/volume checks, CPU diagnostics and native recovery.
Visual review remains unavailable; the full workspace runtime suite was not rerun.
Optimization remains paused.

Previous work: [composable plants](composable-plants.md): multi-fork branch graphs,
asymmetric lobed/serrated leaves and connected grass tufts/rosettes. The
[connected plants workflow](environment-composable-plants.md) joins open root
flares to tree/shrub graphs with shared collar edges beside the unchanged house.
Baseline and changed variants pass CPU reference and actual Apple M5 Pro / Metal
with exact meshes, IDs, assemblies and GLBs. Retained verification (`artifacts/composable-plants/README.md`, archived)
records independent geometry/recovery checks and failed-attempt diagnostics.
Visual review remains unavailable; the full workspace runtime suite was not rerun.
Optimization remains paused.

Previous work: [vegetation modeling](vegetation-modeling.md): shared single-Y
branch networks, sampled leaf blades, joined paired/alternating fronds and lobed
root flares. Direct operations, f64 Scalar actions, named outputs and native
recovery are integrated. The [woodland workflow](environment-woodland.md) combines
these tools beside the unchanged house. Both cases pass CPU and Metal with exact
source meshes, IDs, assemblies and GLBs. Retained verification (`artifacts/vegetation-modeling/verification.md`, archived)
records independent geometry/recovery gates and corrected verifier assumptions.
Optimization remains paused.

Previous work: [building shell modeling](building-shell-modeling.md): joined
orthogonal walls with editable segment-relative openings, footprint-driven roofs
and joined L/U stairs. Both [two-story L-house variants](environment-building-shell.md)
pass CPU and Metal with exact meshes, IDs, assemblies and GLBs. Independent roof,
foundation, opening and stair/floor checks pass; retained evidence (`artifacts/building-shell-modeling/verification.md`, archived)
includes the closure-checker correction. Optimization remains paused; earlier
precision and surface-quality acceptance gaps remain open.

Previous work: [site access modeling](site-access-modeling.md): elevation-controlled
corridors, explicit target-surface cut/fill, retaining-wall solids and stair/landing
construction. The [hillside entrance workflow](environment-access.md) composes
these primitives with bounded terrain and building controls; both cases pass on
CPU and Metal with exact meshes, IDs, assemblies and GLBs. Optimization stays
paused; earlier surface-quality and precision acceptance gaps remain open.

Previous work: [terrain site modeling](terrain-site-modeling.md) and
[current-state checkpoints](current-state-checkpoints.md). Bounded pad grading,
irregular footing solids, variable-width sampled circular strips and a shared
T/Y junction compose in the [accepted courtyard workflow](environment-courtyard.md).
Both terrain/footprint cases pass on CPU and Metal with exact geometry and exports.
Current snapshots preserve identity and editable content while retiring saved
historical replay explicitly. Optimization remains paused; earlier surface-quality
and precision acceptance gaps remain open.

Previous work: [terrain modeling](terrain-modeling.md) and
[stylized tree controls](tree-controls.md): explicit sampled heightfields,
triangle-conforming strips and read-only rigid support inspection. The environment
workflow combines uneven ground, a conforming foundation with a level floor,
entry steps and three controlled trees. Optimization remains paused. These additions
do not resolve the earlier surface-quality or precision acceptance gaps below.

Previous work: [drafted, stepped and hollow profile solids](profile-solid-construction.md).
A shared correspondence-preserving miter construction supports concave outlines,
named through-holes, physical wall offsets and horizontal lid seats. Collapsed
sections and topology changes reject. Existing extrusion APIs remain unchanged.
Optimization is paused. Original enclosure and individual draft/step workflows pass.
The combined wall/height/draft edit has a retained f32 volume-fidelity failure;
ordinary-f32 precision failure remains retained (`artifacts/profile-solid-construction/verification.md`, archived).
The explicit precise continuation above closes this original canonical-volume gate
without changing those ordinary inputs or guards.

Previous work: [rounded-edge modeling](rounded-edge-modeling.md) completed attributed
partial/complete fillet enclosure chains and bounded crease transfer.

Previous work: [seam-aware bevel and mixed surface inset](seam-bevel-mixed-inset.md)
completed the unchanged attributed-box acceptance and mixed/shell continuations.

Previous work: [core primitive composition](core-primitive-composition.md).
Broaden existing everyday tools and verify their composition across planar, concave,
curved and mixed triangle/quad inputs. The current pass adds attributed basic inset,
planar explicit-diagonal cap editing and mixed-region extrusion, preserving existing
guards. Optimization remains paused. The precise-path dependencies below remain
open; this ordinary-modeling milestone does not complete them.

Previous work: [dimensional junctions and multiple blending rows](dimensional-junction-modeling.md):
width, signed depth, shoulder radius and blend length shape a bounded selected
profile disk before its core is regenerated. Physical joining rows span multiple
depths and compose with constrained fairing. The independent oblique Y workflow
and unchanged original curved-panel quality gate have separate acceptance results;
successful construction alone does not establish a surface-quality improvement.
The follow-ups add immutable background references, explicit physical bands,
geometric normals and an opt-in inverse normal-offset chart. The inverse now
recovers all 45 original mouth stations and passes their physical-band checks.
Quad-strip station correspondence transports dimensional deltas while preserving
source drift and relief residuals; ambiguous and central controls remain fixed.
The legacy original 242-face panel still rejects at world-f32 placement. The
opt-in [precise modeling boundary](precise-modeling.md) now constructs that same
panel on reference and actual Metal with exact complete-mesh agreement. All 208
canonical coarse targets and all 45 fixed mouth positions remain unchanged.
Source-anchored compensated GPU additions resolve the placement issue while
retaining the original geometric and precision guards. Ordinary `PolyMesh`
defaults remain unchanged.

The precise path includes attributes, topology/contact/distance validation,
versioned document/API/native recovery, and binary-crease Catmull–Clark on complete
components. Precise local finishing adds physical blending rows, position-constrained
fairing, f64 spatial selections and read-only fairing diagnostics. These bounded
operations do not by themselves establish original-panel or Y fidelity. The
finishing attempt (`artifacts/precise-junction-finishing/README.md`, archived) passes Y
operation/recovery checks but fails its frozen fidelity gate. Failing Y samples
depend on fixed vertices outside the retained local patch; a broader construction
domain is needed. The first original-panel finishing attempt rejects at the strict
fold guard; smaller-motion private candidates validate but still fail the frozen
quality gate. They are not accepted production finishes.
The nominal synthetic control passes meaningful parameter regeneration
and recovery on both executors. Original-panel construction is distinct from
surface fidelity: the unchanged one-pass 2,890-sample gate now executes but fails.
Junction normal RMS improves, while normal variation and worst height error regress.
The additional second pass also fails its reported quality check. Optimization
remains paused.

The reference-guided reconstruction pass (`artifacts/reference-guided-reconstruction/README.md`, archived)
adds exact finite-sample influence inspection and coupled f64 position/frame fitting
on connected 4–256-face disks. This is a distinct operation; local fairing retains
its 64-face limit. Boundary, explicit pins, exterior geometry and attributes remain
fixed, while interior block interfaces stay editable. Frame targets retain frozen
source spans. The broader original reference attempt rejects incompatible targets
at a shared refined corner; editable influence alone does not establish feasibility.
The expanded Y attempt exhausted its 1,800-second fitting response windows on both
configured executors. No candidate was returned, so its quality gate and recovery
remain unexecuted; the timeout does not establish infeasibility.
The original 208-target construction catalog remains immutable history, not a claim
that every interior cage position stays pinned during a subsequently authorized fit.

[Independent orientation fitting](precise-modeling.md#independent-orientation-constraints-and-private-jobs)
now separates finite-triangle normal/tangent constraints from rigid source spans.
Optional centers and position targets remain explicit f64 constraints; omitted
orientation centers add no position constraint. Named conflict inspection exposes
fixed support and necessary pairwise conflicts without claiming nonlinear
feasibility. Private CPU jobs expose checkpoints, retained rejected-step reasons,
cancellation and deterministic work budgets. They publish nothing; ordinary
prepare/commit still repeats planning and validates through the configured executor.
The bounded orientation attempts (`artifacts/orientation-surface-fitting/README.md`, archived)
pass conflict inspection and enter fitting on both unchanged fixtures. All four
CPU/Metal-configured jobs cancel after their ten-minute fitting window with exact
post-run mesh preservation. Rejected steps hit fold and frozen-source orientation
guards. No candidate returns, so publication, new recovery and frozen CC1 fidelity
gates remain unexecuted. This establishes observable bounded attempts, not surface
acceptance or an infeasibility proof.

The remaining original-panel/Y dependencies are concrete. The accepted canopy
shell/export and thickness feature-stack workflows do not clear these surface
fidelity and dimensional-junction requirements:

1. Establish original-panel surface fidelity with the unchanged original and Y
   gates. A second subdivision pass is an additional measurement and cannot replace
   the original one-pass comparison.
2. Complete production shelling and game export for those finished panel/Y surfaces,
   retaining attributes, fixed domains, native recovery and actual reference/Metal
   checks. Canopy shell/export acceptance is separate evidence.
3. Extend dimensional-junction parameter regeneration beyond undo-to-original-source
   edits without rounding an already precise surface into a legacy chart. The
   precise feature stack does not yet cover that operation family.

The precise evidence (`artifacts/precise-modeling-boundary/README.md`, archived),
inverse-chart evidence (`artifacts/inverse-profile-charts/README.md`, archived) and
earlier precision evidence (`artifacts/curved-junction-precision/README.md`, archived)
separate the opt-in production path from earlier private numerical prototypes
and historical legacy rejections.

Previous work: [profile junction cores and joining rows](full-profile-junctions.md):
bounded center-pole redistribution, full incoming-row direction/spacing controls,
and composition with existing constrained subdivision fairing. The combined
230-face fixture region covers all profile bands; the topology replacement itself
is a 30-face core. Finite quality improvements and regressions, plus the split
native-persistence scope, are explicit in the feature guide.

Earlier work: [all-quad bevel routes](quad-bevel-routes.md): bounded multiple-turn
paths and closed loops, local corner support patches and composed progressive endings.
Previous milestone: [connected curved bevels](connected-curved-bevels.md): longer
two-arm junctions, conforming interior station cuts and progressive quad terminations.
Optimization remains paused; supported contracts and verification are recorded in
the feature guides and [verification history](verification-history.md).

Earlier implementation: [subdivision-ready character topology](subdivision-topology-plan.md):
mixed-face patch replacement, curved quad inset bands and bounded strip removal.
The connected facial cage passes two smooth subdivision levels on CPU and Metal;
see the acceptance report (`artifacts/subdivision-topology-tools/verification.md`, archived).
Optimization remains paused.

Previous implementation: [facial modeling tools](facial-modeling-plan.md): physical
surface bands, authored irregular quad fills, variable-density triangle remeshing
and volume-constrained ARAP. All four retain explicit topology/precision bounds and
configured recipe execution. Optimization remains paused.

Previous character milestone: [connected projected retopology](character-retopology.md),
[protected local triangle remeshing](character-remesh.md), explicit local-frame detail
transport and replacement fitting in [multiresolution](character-topology.md), plus
weight brushes and conditioned corrective conversion in [skinning](character-skinning.md).
The [organic character plan](organic-character-plan.md) separates configured mesh
mutation from CPU-derived state and export. All tools remain bounded: reference
projection constrains samples; triangle remeshing can leave protected length violations;
transport preserves residual lengths; corrective inversion does not infer activation
or certify continuous motion. Global quad retopology, continuous limit surfaces,
automatic anatomical rigging and optimization remain outside this milestone.

Previous modeling milestone: [tapered bevel tips](tapered-profile-bevel.md),
[unequal quad bridges](quad-transition-bridge.md), [quad collar resampling](quad-resample-boundary.md),
and [faceted physical support loops](surface-support-loop.md). All expose model operations,
named selections, scalar programs and JSONL discovery, guarded by
`wrist_topology_primitives_v1`. The [robot wrist workflow](wrist-housing.md) composes
them with thickness, regeneration and native continuation. These are bounded operations:
open convex trivalent bevel chains, explicit 2:1 quad transition templates, regular
source collars, and compatible unfolded-facet offsets. Support cuts preserve source
triangles using mixed face partitions; they do not promise all-quad output or global
geodesic offsets. General remeshing, arbitrary bevel networks and analytic surface
continuity remain outside these contracts. Earlier [shoulder](shoulder-housing.md)
and [elbow](elbow-housing.md) primitives remain available.
The [Blender comparison suite](blender-comparison.md) checks bounded geometry and
attribute behavior against native BMesh; it does not measure MCP or agent success.
Optimization remains paused; historical performance targets below are unchanged.

Status reviewed October 25, 2026. This is a roadmap with partial implementations,
not a claim that every milestone below has passed. The [README](../README.md) is the
current runnable entry point; [feature guides](README.md) specify supported contracts.

## Mesh editing primitives

Implemented through model operations, document selections and parameterized programs:
conforming edge subdivision, connected target/position welds, convex planar vertex
truncation, boundary extrusion and segmented region scale/twist/translation. Their
[contracts](edge-split-merge.md), [corner limits](vertex-bevel.md) and
[extrusion limits](extrusion-primitives.md) define supported topology and fields.
The combined [editable fixture](../artifacts/mesh-edit-primitives/program.json) chains
all five operations. General rounded vertex fans beyond convex trihedral corners, arbitrary nonplanar
vertex truncation and topology-changing weld repair remain separate future work. Optimization is paused.

## Current priority: core modeling

Optimization is paused. Implemented work now includes persistent polygon identity,
attributes and exact spatial validation; atomic documents, previews, history and native
persistence; parameterized programs and semantic outputs; profiles with holes,
extrusion/revolve/sweep/loft; primitive constructors; local and quad edits, bevels and
shading; component mirror/arrays; bounded convex-input Booleans; and Catmull–Clark
refinement. Public JSONL workflows, OBJ interchange and an HTML viewer exercise these
capabilities. The [modeling primitives](modeling-primitives.md) add rounded/slot/regular-polygon
profiles, convex offsets, hollow extrusion, connected oblique chamfers, closed sweeps
and bend/taper/twist. See the root README for current verification evidence.

The [game asset milestone](game-assets.md) adds sampled surfaces, explicit welding
and atomic stitching, open-surface thickness, local deformation, UV/color tools,
GLB export and conservative LOD/collision derivation. Planar face-chart unwrap,
midpoint collapse and component AABBs are bounded first implementations. Optimization
remains paused; CPU planning and final GPU recipes remain explicit.

The [angled modeling milestone](angled-modeling.md) adds orientation-certified concave
Boolean operands, plane cut/bisect with holed caps, face-local features and bounded
partial orthogonal fillet chains. Exact clipping and f32 representability remain
explicit bounds; the combined acceptance fixture uses coarse polygonal features.

The [mechanical modeling milestone](mechanical-modeling.md) adds holed/concave region
inset/extrusion, counterbores/countersinks/hollow bosses, complete orthogonal rounded
fillets, exact same-face Boolean reconstruction and generated API input schemas.

Useful modeling contracts are deliberately advancing before M1's performance gate
closes. CPU topology planning, Boolean clipping/scratch operands, full readback
validation, snapshot history and one tested GPU backend remain explicit limits.
The final device storage layout has not been selected. Milestones M2–M8 have bounded
vertical slices; that does not make their full acceptance gates complete.

[Composable solids](composable-solids.md) now support repeated Booleans on validated
concave sources with concave or convex named operands. Remaining modeling work includes
smooth rolling-ball nonorthogonal/concave junctions beyond sampled cylindrical strips
and generalized radial connected transitions, general topology-changing offsets beyond the bounded orthogonal miter arrangement,
additional correspondence policies,
limit-surface subdivision, and stronger assembly/edit composition. These need their
own contracts and adversarial fixtures. No new optimization work is scheduled here.

## Articulated game asset status

[Articulated tools](articulated-game-assets.md) add attributed region extraction,
duplication and separation, conforming regional plane cuts, corner connections,
and multiple circular profile fillets on convex prisms. Seam-bounded harmonic disk
UVs handle connected curved charts; diagnostics expose overlap, stretch and density.
The supported bounds are explicit in the generated schemas and semantic contracts.

Portable rig manifests reference named assembly instances. Rigid parent hierarchies,
hinge/slider limits, sampled scalar clips and attached explicit collision are
read-only derived assets. GLB exports reusable meshes, hierarchy and pivot-correct
TRS animation. Rig/assembly manifests remain separate from native document history;
collision is returned through the pose API, not embedded as a glTF physics extension.
No skinning, dynamics, contact prevention or implicit collider fitting is provided.
Topology and UV solving remain CPU planning followed by configured recipe execution;
pose, diagnostics and export remain CPU utilities. Optimization is still paused.

## Modular game asset status

The [modular game asset tools](modular-game-assets.md) add segmented quad bridges,
rectangular Coons fills, sampled cubic elliptic cables, connected coplanar UV
charts, density controls, MikkTSpace/external texture export and explicit bounded
UV1/color transfer through extrusion, subdivision, bevel and Boolean descendants.
Separate assembly manifests resolve named document selections at the current
revision into reusable local-pivot parts, proper rigid sockets and ordered snapped
instances. Assembly resolution/export is read-only and is not document history.
Explicit convex collision compounds preserve user-authored apertures; automatic
fitting/decomposition and physics simulation are outside this milestone.

Topology, curve/frame sampling and attribute planning remain on the CPU; modeling
publication uses GPU recipes and full readback validation. Assembly, collision and
export remain CPU utilities. Curve checks certify the represented sampled mesh,
not unsampled curve behavior. Optimization remains paused. The [anatomy modeling plan](anatomy-modeling-plan.md)
adds authored surface paths, curve brushes, ARAP handles and quad pole templates. The
modular verification record (`artifacts/modular-game-assets/verification.md`, archived)
contains final execution evidence; no performance gate is claimed here.

## Prior experiments and release gates

This section records the sequence of completed experiments. Test counts and “next”
recommendations belong to those historical checkpoints; they do not override the
current optimization pause. The latest results are in the reuse/profiling report.

Implement the [GPU-first architecture](architecture.md) in testable slices. Start with a Rust GPU topology prototype, establish its storage and transaction behavior, then expand modeling and measure AI editing performance. The [research notes](research-notes.md) explain which paper ideas inform those choices.

A triangular GPU slice and [scaling experiment](scaling-benchmark.md) now exist. Implemented pieces include independent CPU reference splitting and exact orientation, device edge splitting, static half-edge/patch connectivity queries, shared-base/private-face-patch candidates, batched dependent branches, a prepared CPU baseline, JSON benchmark runners, and real Metal integration tests. M0 and M1 remain incomplete: the fixture corpus, certified numerical policy, mutation-level comparison of full connectivity layouts, fully resident triangle-prototype flip/polygon splitting, and the complete scaling gate remain open. Bounded flip and polygon split are implemented separately in the logical modeling path. Shared face-patch candidates and static patch connectivity are separate prototypes; neither establishes the final production layout.

The [winner-only experiment](winner-benchmark.md) adds device scoring and reduction, compact selection readback, and a single materialization/full validation. The CPU baseline uses the same policy and bounded overlays for losing candidates. Rejected winners do not trigger fallback. Comparing this policy against the older validate-all benchmark measures policy savings; the same-policy CPU comparison determines whether GPU execution itself offers an advantage.

The reviewed winner-only M5 Pro measurements demonstrate lower GPU memory demand and successful shared evaluation of 128 candidates on 131,072 faces, but no repeatable end-to-end win over the same-policy CPU. The subsequent [incidence lookup experiment](incidence-benchmark.md) replaces whole-face GPU edge searches with resident incidence lookup and maintains candidate adjacency across dependent edits. It retains explicit scan and indexed controls in the same runner, with the same CPU baseline. Keep the M1 performance gate open until a repeatable total-time win is demonstrated. A subsequent useful whole-surface scoring workload and incremental validation experiment must each retain an equivalent CPU policy and independent correctness checks.

Indexed incidence passes the full correctness suite and reduces the repeated large-case GPU total from 91.369 to 73.072 ms versus the scan control; CPU is 71.126 ms. Its synchronized candidate/selection stage falls from 19.144 to 1.049 ms. Keep the indexed path as default. Subsequent [stage profiling](validation-benchmark.md) separates assembly, readback, decoding and validation, identifying full validation as the dominant cost. An optimized full validator now uses sorted incidence, per-corner connectivity, and a certified scalar CPU orientation filter with unchanged exact fallback. Both backends receive the same implementation, while the original exact validator remains a selectable control and independent oracle. Prove any future incremental validation against full validation before changing the timed policy on either backend. The 128-candidate/four-edit bounds and single-thread CPU comparison remain explicit limits of this experiment.

The repeated same-run validator comparison at 131,072 faces / 128 candidates reduces shared indexed GPU p50 from 86.250 to 18.523 ms and CPU from 85.299 to 16.301 ms. GPU remains 13.6% slower. Separated optimized validation still takes about 13.554 ms versus 1.364 ms readback and 0.624 ms assembly submission/completion wait. Prioritize a proven equivalent changed-region validation experiment on both backends; do not claim the GPU adoption gate from this shared CPU-side improvement. The full matrix and repeat show desktop timing variation and are both retained in the profiling report.

That follow-up now exists as the opt-in [changed-region experiment](changed-region-benchmark.md), with actual output discovery, complete affected-fan checks and conservative full fallback. The independent review and 57-test suite pass. Repeated normal totals at 131,072 faces / 128 candidates are 17.235 → 4.074 ms GPU and 13.823 → 0.861 ms CPU when switching optimized full validation to changed-region validation. Both use the same policy; GPU remains about 4.73× slower. The cache is prepared once, and discovery still scans the mesh. Keep optimized full validation as the API default while extending the adversarial corpus. Next measure a useful whole-surface scoring workload or a separately specified resident-output contract; retain matched CPU controls and report export cost. Further local validator optimization alone will not establish GPU scaling for the current cheap candidate score.

The [whole-surface scoring experiment](surface-scoring-benchmark.md) now implements opt-in radial brush-field fitting over actual candidate faces, cached base centroids, GPU tile/branch reductions, and serial and parallel CPU sparse-overlay scoring. Only the winner is materialized and validated. Review removed a serial GPU partial-sum bottleneck, amortized immutable branch metadata per workgroup, and replaced the primary zero-score fixture with an offset target. The final suite has 70 passing tests; three offset reports retain 1,188 accepted attempts with matching source fingerprints and no failures. At 131,072 faces / 128 candidates, repeated p50 totals are 34.407 ms CPU serial, 4.610 ms CPU with 18 workers and 7.236 ms GPU: a 4.75× serial speedup, but GPU remains 57% slower than parallel CPU. The broader M1 performance gate remains open.

The subsequent [reuse and device profiling experiment](reuse-profiling-benchmark.md) is implemented. Workspaces retain buffers, staging and bind groups; active-step scheduling separately skips unused mutation rounds. Fresh fixed, reused fixed and reused active paths share the unchanged shader and scoring policy. All 77 tests and 1,780 final benchmark attempts pass. Device samples identify tile scoring as about 78–79% of measured candidate compute-pass time, but missing/stale Metal assembly timestamps prevent complete device-time claims. The profiler now rejects those samples explicitly.

Normal matrix and ten-trial repeat medians cross below parallel CPU at the largest case, but a twenty-trial confirmation does not sustain the lead: CPU parallel 4.883 ms, fresh GPU 5.617 ms, reused fixed GPU 6.129 ms and reused active GPU 5.148 ms. Active GPU wins only 7/20 paired CPU comparisons and has worse p95. Retain these options and the fresh control; keep M1's performance gate open. Next add a persistent CPU worker pool before a stronger GPU-over-CPU claim, then evaluate tile scoring and synchronization/publication with matched contracts. Resolve the Metal sampling issue before relying on assembly timestamps. Do not promote an execution default based on the fastest observed run.

Extend performance fixtures beyond flat grids before generalizing brush placement to modeling workloads. Treat any resident-output contract as a separate comparison with equivalent CPU output semantics and separately reported export cost; do not silently exclude publication from the present comparison.

Milestone gates below remain acceptance criteria, not claims of completion. Sequence follows dependencies rather than calendar estimates; the numerical and operation-design spikes should determine subsequent estimates.

## Release outcomes

| Outcome | Required capability | Deliberately separate work |
| --- | --- | --- |
| GPU topology prototype | Rust host/WGSL execution, owned device connectivity, concurrent mutation, independent CPU checks, candidate branching, measured costs | Full document system and broad modeling vocabulary |
| Foundation | Chosen GPU representation, precision contracts, transactional edits, save/load, command runner | Broad modeling vocabulary |
| Modeling alpha | Useful local edits, profiles, limited bevels, program parameters, inspection and render feedback | General booleans and arbitrary non-manifold editing |
| AI editing release | Controlled repeated-edit benchmark, recovery, persistence, documented contracts | Training a shape-reconstruction model |
| Solid modeling extension | Owned boolean pipeline with tested degeneracies and output conversion | Universal claims for pathological input |
| Scale extension | Larger resident meshes, better scheduling, bounded branching memory, measured bulk processing | Multi-GPU and distributed execution |

## M0 Establish contracts and experiments

**Deliverables**

- Cargo workspace beginning with `mesh-core`, `mesh-gpu`, `mesh-reference`, and a prototype runner; pinned toolchain, wgpu version, shaders, and lockfile. Add operations/document/protocol boundaries as their milestones need them.
- Domain contracts for oriented surface meshes, coordinates, units, IDs, attribute transfer, and validation coverage.
- A small fixture corpus: closed box, open quad grid, cylinder, concave planar polygon, UV seam, disconnected components, bow-tie vertex, reversed face, duplicate face, and non-finite coordinates.
- Benchmark manifest recording CPU/GPU, adapter/backend, driver, device limits, compiler, shader versions, build mode, fixture hash, seeds, precision profile, and validation policy.
- An exact orientation reference for finite binary input coordinates, plus the filtered implementation interface.

Use `#![forbid(unsafe_code)]` in our initial core and operation crates. Keep device submission and buffer packing behind checked interfaces; verify Rust/shader layouts, sizes, and alignment. Dependencies and device shaders do not inherit Rust's memory-safety guarantee.

**Experiments**

1. Bring up native wgpu compute from Rust, report capabilities, round-trip a structured buffer, and check shader layouts and dispatch bounds. Use Metal on a compatible Mac and a second available target backend for portability validation; record unavailable hardware rather than inventing results.
2. Define the portable bounded-local-`f32` profile, checked input conversion, and independent CPU exact predicate path. Pin arithmetic assumptions before enabling certified GPU filters.
3. Specify edge split/flip and polygon face split with corner attributes, IDs, read/write footprints, and failure outcomes.
4. Freeze benchmark workloads and measurement scripts before comparing layouts.

**Exit gate:** real GPU compute works on the primary target, buffer checks pass, supported ranges and policies are written, and the CPU reference distinguishes positive, negative, and exactly zero predicate cases. A missing adapter is an unmet GPU gate, not a passing CPU substitute.

**Depends on:** no prior implementation.

## M1 Prove GPU topology mutation in Rust

Build two narrow storage experiments: packed half-edge structure-of-arrays and patch-local oriented face/edge/vertex connectivity. Start from CPU-generated fixtures uploaded once, then perform topology mutation and attribute transfer on the GPU. The host may plan/schedule work; downloading connectivity to perform the edit on the CPU does not satisfy this milestone.

Implement triangle edge split and interior edge flip, then one bounded planar polygon face-split variant. Define boundary handling and supported valences explicitly. Use separate dispatches for conflict selection, output counting, prefix-sum reservations, construction, connectivity repair, and validation. Include patch-boundary edits, ownership/halo updates, and corner seams.

Implement an independent small CPU reference for these operations and full structural validation. Compare canonical topology, represented coordinates, corner attributes, IDs/provenance, and unchanged regions. CPU readback checks are acceptable for this prototype, but report their entire cost and keep mutation device-side.

**Required workloads**

| Workload | Experiment |
| --- | --- |
| Local latency | One bounded edit on approximately 1K, 100K, and 1M-face meshes; include a clustered region with little parallelism |
| Parallel topology | Thousands of independent splits/flips plus deliberately conflicting edits; vary patch boundaries and contention |
| AI candidate search | 1, 8, and 32 candidate edit sequences from one base revision; validate, score, select, and discard others |

Run within reported memory limits; an out-of-budget size is a result, not an omitted failure. Compare CPU reference execution, GPU with private full-buffer copies, and GPU shared-base/private-patch candidates. Each candidate sequence must contain dependent edits, not just independent copies of one dispatch. Use geometric scores such as target dimensions and invalid-element counts; make no claim that these measure aesthetic quality.

**Exit gate**

- All supported fixtures agree with independent reference checks; malformed candidates never publish.
- Inject capacity exhaustion, stale IDs, invalid selections, cancellation, and simulated device failure; published state and other branches remain unchanged.
- Allocation, halo/patch updates, conflict deferral, and reclaiming rejected branches have bounded behavior. No lost operations or allocation overlap.
- The combined candidate passes topology checks, including cross-patch adjacency and vertex fans; seam attributes and provenance survive.
- Repeat runs and vary legal dispatch partitioning to test canonical reproducibility. Record any unsupported determinism guarantee.
- Report median/p95 end-to-end latency, throughput, peak device/host memory, transferred bytes, fallback counts, and setup costs. Include correctness readback separately and in total.
- Demonstrate a repeatable end-to-end benefit over the CPU reference on at least one bulk or candidate workload, with identical validation coverage; this baseline is not a claim of superiority over optimized third-party CPU kernels. Report local-edit regressions.
- Select a layout and candidate-storage policy from the evidence, or document a bounded redesign experiment before proceeding to M2. If the scaling gate fails, keep the GPU-first objective and revisit representation/backend/scheduling rather than declaring the experiment successful.

Deliver a runnable Rust benchmark, shader sources, fixtures, raw results, and a short decision record. No broad modeling API or full editor is needed to answer this question.

**Depends on:** M0.

## M2 Establish production storage and GPU transactions

Implement the chosen device layout, slot/generation and persistent ID mappings, explicit boundaries, typed attributes, ordered traversal, incidence caches, connected components, and deterministic simple-polygon triangulation. Separate logical polygon faces from derived render triangles. Supply plane, box, and cylinder generation and `MeshSoup` diagnostics; never repair inputs implicitly.

Implement `AttributeChange`, `RegionReplacement`, and `MeshReplacement` using private GPU candidates and the M1-selected sharing policy. Add compact change reports, named outputs, many-to-many provenance, snapshot retention, and inverse/checkpoint data sufficient for undo. Keep one document publisher while preparation can process many independent edits or branches.

Integrate the M1 split/flip operations through this interface. Add selection types for unordered sets and oriented loops. GPU resource handles must not escape as portable component IDs.

**Exit gate**

- Inject a recoverable failure after each preparation stage: published topology, attributes, IDs, history, and revision remain unchanged.
- Apply/undo/redo restores mesh content and attribute domains while advancing revisions monotonically.
- Boundary and interior variants satisfy documented contracts.
- A stale selection fails even if a deleted arena slot has been reused.
- In a composite batch, a failure after an earlier successful suboperation discards the entire candidate.
- Provenance correctly reports split, preserved, generated, and deleted entities.
- Invalid construction/import never publishes partial state; connected fans, boundary cycles, planar face simplicity, and complete corner attributes are checked.
- Concave triangulation matches analytic area and covers the intended polygon without exterior triangles; UV seams survive.
- Device compaction and patch migration preserve identity. Neighbor queries include cache-maintenance cost and do not require scanning the entire mesh.
- GPU completion, validation status, publication, and resource reclamation are ordered correctly. Cancellation cannot release in-flight buffers prematurely.

Full-buffer clones remain a comparison mode. Shared-patch candidates must pass the same tests and enforce immutable bases. Track live snapshot/undo memory and explicit eviction budgets.

**Depends on:** M1.

## M3 Add documents and a headless command loop

Create versioned operation definitions, a typed command tree, named node outputs, parameters, source assets, document revisions, checkpoints, and replay. Implement the JSON CLI with inspection, query, apply, prepare/commit, and history commands.

Add native save/load, canonical result hashes, atomic file replacement, and persistent request outcomes. Commands log diagnostics to stderr; stdout contains only protocol responses. No embedded Python or arbitrary Rust compilation is needed.

**Exit gate**

- A saved construction program reopens and reproduces the same canonical result on the pinned build.
- Repeated request IDs cannot duplicate geometry; different payloads with the same ID fail.
- Stale prepared candidates cannot commit.
- Upstream edits with invalid downstream references leave the committed document usable.
- Unknown operation versions have a clear migration or inspection-only path.
- Simulated interrupted saves leave either the previous valid document or the complete new document.
- Resource-limit and cancellation failures leave no partial publication.
- Branch candidates share a base revision; committing one invalidates incompatible siblings. Request retries cannot publish a second branch accidentally.
- Checkpoint readback preserves logical IDs and precision policy. Device loss/restart restores the last acknowledged durable state.
- Async device work never blocks cancellation handling or leaks incomplete reports into protocol responses.

**Depends on:** M2.

## M4 Deliver a small complete modeling loop

Implement region extrusion with a common displacement vector, single convex-face inset, equal-count boundary bridging with explicit pairing, transforms, face deletion under surface rules, and named selections. Add targeted program-parameter editing.

Begin extrusion with a connected disk-like face region. Extend to multiple boundary loops only after dedicated fixtures cover holes and orientation. An unsupported region returns an error rather than being decomposed silently.

For extrusion, extract the oriented region boundary, construct the translated cap and boundary side faces, and reconnect the interface through the transaction builder. For convex inset, project to a local plane, offset edge lines, intersect consecutive offsets, and validate the inner polygon and rim. Reject collapsed or reversed offsets. For bridging, use the supplied seam and orientation to pair loop vertices, then validate the connecting strip.

Provide a basic viewer with fixed cameras, wireframe, selection highlights, and triangle-to-entity picking. Implement simple OBJ import/export for diagnostics. Add GLB export when corner-attribute and transform behavior can be verified.

Implement modeling construction and routine validation through resident GPU execution plans, with bounded CPU numerical fallback queues. Extract only needed control data and reports; full host editing followed by re-upload is not the production path. The viewer consumes completed device snapshots directly. Compare end-to-end local-edit latency against the M1 baseline as operations become richer.

**Demonstration:** construct a recessed tray, widen it, deepen the recess, change its rim width, then undo and reload. Also perform a local edit on an imported mesh without reconstructing its procedural history.

**Exit gate**

- Numeric dimensions and affected regions match each requested edit.
- Upstream width changes preserve downstream use of the inset's named inner-face output.
- Ambiguous imported selections fail with useful candidate information.
- Materials and UV seams persist according to operation policy.
- Exported geometry matches the canonical triangulated view, with explicit units and orientation.
- Validation reports distinguish the implemented exact polygon surface-contact checks from checks unavailable in other execution paths; do not infer validity from an unfinished milestone number.

**Depends on:** M3.

## M5 Establish geometric validity checks

Implement the owned AABB/BVH structure, ray and nearest-point queries, robust triangle-intersection classification, duplicate detection, and incremental changed-region checking. Add solid eligibility checks and explicit shell interpretation.

Keep GPU broad-phase queries and routine validation resident. Use the independent CPU full validator as a correctness reference, then compare GPU full and incremental checks against it. Resolve uncertain predicates through the bounded exact fallback queue before publication. Invalidate spatial data whenever relevant topology or positions change.

**Exit gate**

- Intersections between newly edited geometry and untouched regions are detected.
- Legal shared vertices/edges are distinguished from overlaps and foldovers.
- Open meshes cannot receive a solid-valid report.
- Nested and reversed shells are handled according to the documented material/void convention.
- Incremental results match full checks on generated edit sequences.
- Every requested check reports its actual coverage; no unavailable check becomes `passed`.
- Scale-varied and near-degenerate fixtures either pass correctly or return explicit numerical failure.
- GPU predicate filters have justified bounds for each enabled precision/backend profile; unsupported assumptions use reported fallback.
- Reports include fallback/overflow counts and transferred bytes. Combined parallel edits receive cross-region geometric checks.

**Depends on:** M2 for transaction integration; integrate fully after M4.

## M6 Expand modeling coverage

Implement sampled profiles, revolve, parallel-transport sweep with explicit initial frame and twist, and section loft with explicit correspondence. Add sphere, cone, and torus tessellation, linear/radial repetition, and a constrained convex-edge bevel.

Sweeps need policies for zero-length path segments, sharp reversals, frame transport, closed-path twist, caps, and self-intersection. Loft correspondence requires declared seam alignment; equal counts alone do not identify corresponding points.

Keep general concave inset and multi-edge bevel junctions out of this milestone. Those algorithms need separate corner-case specifications. Add boundary-pinned smoothing and simple subdivision only when their attribute and provenance rules are defined.

Before implementing bevels, select one supported endpoint configuration and specify the neighboring-face trimming, replacement strip, endpoint closure, and attribute rules. Prototype that configuration on analytic fixtures. If it cannot be made reliable within its stated scope, ship the other alpha operations and track bevel support as an explicit missing capability; do not hide failures behind automatic width clamping.

**Demonstrations**

- Tray with the supported bevel configuration.
- Bent pipe with a stable cross-section and explicit end caps.
- Louvered panel with editable repeated elements.
- Extruded arch profile, including concave profile triangulation.

**Exit gate:** demonstrations support at least five sequential revisions with validated output, unchanged-region preservation, named-output resolution, and reproducible replay. Invalid width, path, and correspondence requests fail atomically.

**Depends on:** M4 and M5.

## M7 Evaluate and package AI editing

Add a thin MCP adapter, concise capability discovery, batched commands, preview images, measured feedback, and resource budgets. Give the agent operation examples and the actual supported-domain descriptions.

Freeze a benchmark before tuning prompts. Proposed initial suite: 24 tasks with five requested edits each, spanning construction, imported-mesh editing, parameter revision, invalid-request recovery, selection ambiguity, and seam preservation. Include unseen shapes and parameter combinations.

Compare three conditions where feasible:

1. Current Blender MCP with normal scripting access.
2. Blender through an operation wrapper with comparable high-level vocabulary.
3. Our kernel through its command interface.

Use the same model version, tasks, token/tool budgets, and comparable camera feedback. Record unavailable features separately from failures. Report results both on shared capabilities and on the full proposed suite. The wrapper comparison helps separate API-design gains from kernel gains.

Run at least three independent attempts per condition and task initially; report uncertainty and failure categories. Paired task outcomes are more informative than a single aggregate score.

Add a controlled candidate-search comparison: single-candidate execution versus up to 32 GPU branches, with the same total model/token budget and explicit device-time budgets. Report both task success and compute cost; generating more alternatives is a hypothesis to test, not an assumed AI advantage.

**Primary measures:** complete edit-sequence success, unintended changes, invalid committed results, and required human intervention.

**Secondary measures:** successful recovery, correct reference resolution, tool calls, tokens, total time, operation latency, and geometric deviation. Use measured invariants for dimensions and unchanged regions; use renders for appearance. Visual similarity alone does not establish correctness.

**Proposed release gate:** at least 90% complete-sequence success on shared supported tasks, no invalid accepted results in the test suite, and no regression in preservation versus the strongest baseline. Publish all denominators. This is an engineering target, not a statistical guarantee or a result already achieved.

If the kernel is reliable but AI performance is poor, improve discovery, selection feedback, and operation composition before training a new model. If the comparable Blender wrapper performs equally well, report that result honestly and evaluate whether ownership, deployment, and determinism still justify the kernel.

**Depends on:** M6.

## M8 Implement owned mesh booleans

This is a separate research and engineering track. The three reviewed papers do not provide a complete implementation recipe. Before implementation, review exact arrangement, implicit construction, and topology-preserving output-conversion literature in depth.

Use a triangle arrangement workspace separate from the chosen editable device representation. Intermediate intersections may be non-manifold even when the final boundary is a valid manifold surface. Start with GPU candidate pairing and batched classification; exact constructions may use a reported CPU service. Profile transfer/fallback volume before promising GPU boolean throughput.

Implement and gate these steps independently:

1. BVH candidate pairing and exact intersection classification.
2. Consistent intersection-point representation and deduplication.
3. Coplanar overlap handling and constrained face subdivision.
4. Region classification with a declared solid-membership convention.
5. Boundary extraction with orientation and shell validation.
6. Provenance and corner-attribute transfer across split surfaces.
7. Conversion into editable floating-point meshes with post-conversion validation.

Start with closed, oriented, self-intersection-free operands. Define regularized solid behavior for touching faces, edges, and points. If a result cannot be represented under our manifold contract, return a structured unsupported result; do not silently drop components.

Use exact predicates with consistently constructed intersections. Plan explicit handling for coincident geometry, tangencies, thin slivers, nested shells, empty results, large coordinate ranges, and repeated boolean composition.

**Exit gate:** no crashes or silent invalid results on the declared corpus; agreed behavior for every degeneracy class; consistency under operand ordering where the operation permits it; validated output after conversion; reported failures and throughput. External kernels aid differential testing, but analytic fixtures and invariants resolve disagreements.

**Depends on:** M5 and stable operation/document contracts. M7 may ship before this milestone.

## M9 Scale the GPU execution system

Profile selection, patch scheduling, candidate allocation, triangulation, validation, fallback, persistence, and rendering separately. Improve patch sizing, halo reuse, compaction, resident derived views, and shared-base branching from measured workloads.

Extend bulk processing with constrained remeshing, simplification, smoothing, and subdivision when their operation and attribute contracts are defined. Compare throughput and quality against the reference on matched inputs. Add finer scheduling and optional subgroup features only when they preserve validated behavior.

Test prolonged edit/undo/branch sessions for fragmentation, memory retention, and compaction stalls. Increase mesh and branch sizes until the declared device budget is reached; reject or schedule in chunks predictably. Multi-GPU, distributed execution, and out-of-core topology are separate future designs, not consequences of having a GPU backend.

**Exit gate:** identical required behavior, bounded memory, reproducible measurements, and a useful improvement on a named workload. A throughput win on large meshes must not silently worsen small-edit latency.

**Depends on:** M1's GPU adoption gate and measured workloads after M6. GPU execution already exists; this milestone expands its useful scale.

## Test strategy

Geometry needs tests that can expose errors independent of the implementation.

| Test class | Evidence |
| --- | --- |
| Analytic fixtures | Dimensions, areas, simple volumes, and intersections with known answers |
| Generated topology sequences | Accepted operations preserve invariants; invalid candidates leave state unchanged |
| Attribute fixtures | UV discontinuities, material boundaries, and crease rules survive edits |
| Numerical adversaries | Exact zero, near-collinearity/coplanarity, thin geometry, extreme supported scales |
| Metamorphic tests | Rigid-transform equivariance, appropriate scaling, replay, undo/redo, reorder properties where valid |
| Protocol failures | Stale revision, missing IDs, malformed types, oversized requests, duplicate IDs |
| Persistence failures | Truncated/corrupt input, interrupted writes, version mismatch, restart deduplication |
| Differential checks | Compare independent arithmetic and geometry implementations without assuming either is universally correct |
| GPU scheduling and memory | Conflicting edits, patch boundaries, capacity overflow, dispatch partitions, branch isolation, cancellation, device loss |
| Precision profiles | Checked import conversion, represented-input agreement, filter bounds, unresolved queues, declared scale limits |
| Visual checks | Fixed camera views for winding, shading, seams, and unexpected changes |

Require `cargo fmt --check`, `cargo clippy`, shader validation, and the relevant tests for each slice. Run GPU integration tests on a recorded real adapter; CPU-only CI must mark GPU tests unexecuted, never passed. Add a second backend check before claiming portability. Persist minimized failing seeds. Add fuzz targets for topology import, mutation sequences, and protocol decoding. Run longer fuzz campaigns at milestone boundaries; do not replace specific acceptance fixtures with undirected fuzzing.

## Performance targets

Choose and record a reference development machine in M0. The provisional targets below apply to release builds, warm caches where stated, and declared validation policies. They are targets to evaluate, not measured claims.

| Workload | Initial target |
| --- | --- |
| One-ring traversal | Cost proportional to local valence, without a whole-mesh scan |
| Bounded selector on a 100K-face mesh | p95 below 50 ms after required index construction |
| Local edit affecting at most 1K faces in a 100K-face mesh | p95 below 250 ms including declared incremental validation, excluding rendering and durable disk flush |
| Undo of that edit | p95 below 100 ms, with content restoration verified |
| Bulk independent mutation | Repeatable total-time win over the matched CPU reference on a declared workload; measure crossover size |
| Candidate search | Compare 1/8/32 branches, total time and memory against CPU sequential evaluation and GPU full-copy candidates |
| Inspection response | Bounded summary payload; component details paginated |

Report cold/warm behavior, upload/partitioning, dispatch, synchronization, validation, fallback, readback, peak memory, and full end-to-end latency separately. Count unified-memory synchronization and CPU access even when no explicit bus upload occurs. Report all trials, distributions, and workload sizes; do not select only the fastest run. Durable service latency includes checkpoint readback and flush. Avoid optimizing towards a microbenchmark that excludes dominant costs.

## Original first implementation slice (historical plan)

The runnable prototype and modeling slices now exceed this initial bootstrap plan.
Retain it as design context; use the current README and prototype usage guide for commands.

Implement M0 and the smallest vertical section of M1 first:

1. Create a triangulated grid and a bounded polygon fixture with per-corner seam attributes in the Rust runner; upload once.
2. Split selected edges on the GPU into private candidate buffers and validate against the independent CPU reference.
3. Add an interior flip and polygon face split; verify adjacency, attributes, identity mappings, and unchanged regions.
4. Schedule independent and deliberately conflicting edits, including edits crossing a patch boundary.
5. Inject an invalid/capacity-exhausted edit and verify no published or sibling state changes.
6. Run 1/8/32 candidate branches with dependent edits; compare full-copy and shared-patch storage.
7. Record full workload timings, memory, transfers, and validation costs; write the storage/backend decision.

Initial modules should establish `ids`, `contracts`, `attributes`, and `precision` in core; `device`, `buffers`, `layouts`, `dispatch`, `allocation`, `conflicts`, `candidates`, and shaders in the GPU crate; independent topology/predicates/validation in the reference crate; and a reproducible benchmark runner. Suggested first command shape: `cargo run --release -p mesh-prototype -- --workload local|bulk|branches --seed <seed>`; this is a proposed interface, not an existing executable.

The deliverable is actual GPU topology mutation driven by Rust, independent correctness evidence, and a measured layout decision. Full document persistence, MCP, broad operations, and an editor follow after the prototype gate. The next vertical slice in M2–M3 restores the box → named selection → edit → rejected edit → undo/save/reopen scenario on the chosen device representation.

## Decisions to revisit after evidence

- Choose the production device layout only after M1 compares packed half-edges with patch connectivity and tests polygon editing.
- Revisit wgpu/WGSL if measured limitations prevent the GPU gate; record the hardware coverage and maintenance cost of a specialized backend.
- Expand coordinate precision only with explicit conversion/error contracts and backend-specific tests.
- Expand non-manifold support only with a concrete modeling use case and corresponding topology contract.
- Add a textual DSL only after comparing agent performance and payload size against typed JSON.
- Add automatic differentiation when an identified deformation or optimization task needs it.
- Add learned shape-to-program reconstruction after the operation language and synthetic generation are stable.
- Set delivery dates after the first vertical slice and the bevel/boolean risk spikes; do not treat general boolean robustness as a routine final integration task.
