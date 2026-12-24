# Documentation guide

Start with the root [README](../README.md) to build and run the CLI, or the
[agent guide](agent-guide.md) to choose a request layer and recover edits.
Use the task groups below to find a feature, then discover its exact request with
`describe_operation`; use `describe_command` for command envelopes and `schema` for
the full bundle. Guides explain bounded semantics; runtime schemas define
the current typed shapes. [Current acceptance status](current-status.md) separates
incomplete workflows from supported controls; the [implementation plan](implementation-plan.md)
tracks remaining work. [Verification history](verification-history.md) links evidence
for recorded revisions; architecture and research documents also
contain proposals.

For a task in progress, jump to [construction](#construction-and-solid-operations),
[topology](#topology-and-shaping), [boundaries and shells](#boundaries-patches-and-shells),
[bevels](#bevels-and-support-loops), [mechanical details](#openings-panels-and-integrated-details),
[characters](#characters), or [asset finishing](#game-assets-and-finishing).

## Build and use the engine

- [Visual Showcase & Benchmark Summary](showcase/README.md): 5 deterministic PBR showcase renders (smooth `HeroBiped` turnaround, `v0.4.0` procedural foliage grove, `MaterialGraph` stone archway, exact Boolean flange with callouts, compiled `ribstone_reach` zone), 20/20 blind benchmark highlights, and `mold lookdev` concept-art alignment guide.
- [Mold Constitution](../CONSTITUTION.md): mission, hard engineering invariants, crate layering, and evidence standards.
- [Agent Handbook](../AGENTS.md): 12-crate architecture, 53-tool MCP & CLI command reference, and agent build/verification hygiene.
- [Changelog](../CHANGELOG.md): `v0.1.0`–`v0.4.1` releases and Phase 1–33 capability history.
- [Kiln, Bevy & WASM Runtime Integration Guide](kiln-wasm-integration.md): embed `mold-runtime` (`wasm32-unknown-unknown` & native) with HTTP `Range` streaming, frustum/instance batching, `TrimeshBvh`, `NavMesh`, and `CharacterAnimator`.
- [MCP Daily-Driver Setup Guide](mcp-setup.md): connect `mold mcp` + `Mold • Studio 4.1` (`--live-port`) to Antigravity, Claude Desktop, Cursor, VS Code, or Python.
- [Agent and client guide](agent-guide.md): choose an API layer, discover one operation, make semantic selections and recover transactions.
- [Agent workflow](agent-workflow.md): ordinary-session count-checked targets, preflight diagnostics, goal-checked previews, candidate overlays and Python client.
- [Contributing and verification](../CONTRIBUTING.md): setup, checks, evidence, and safe reruns.
- [Practical asset trials](asset-modeling-trials.md): housing, building and organic composition results, blockers and assembly routing.
- [Agent modeling benchmark](agent-modeling-benchmark.md) — enclosure and sensor plate build/revision trials, plus time to first edit on an index key.
- [Verification scripts](../scripts/README.md): choose a current driver, diagnostic or transport test by scope.
- [Modeling foundation and JSONL protocol](modeling-foundation.md): execution, transactions, selections, persistence and demo.
- [Parameterized programs](parameterized-modeling.md): bounded scalars, named dependencies, regeneration and bake.
- [Local parts and persistent assemblies](local-parts.md): independent local documents, named part edits, shared instances and one native asset checkpoint.
- [Reusable subassemblies](subassemblies.md): shared multi-part groups, origins, sockets, nested copies, stable leaf paths and hierarchical GLB export.
- [Shared asset parameters and previews](parametric-assets.md): bounded dependency expressions, part/placement/socket bindings and private validated change reports.
- [Local asset patterns and rotations](asset-patterns.md): shared linear/grid/radial instances, pivoted rotations, count-change previews and scoped clearance queries.
- [Curve-following asset patterns](curve-asset-patterns.md): named open curve/path resources, distance-based stations, fixed-up or transported frames and shared source instances.
- [Closed-loop asset patterns](closed-asset-patterns.md): named closed cubic resources, cyclic count or spacing, physical offsets and explicit transported-frame seam policies.
- [Surface-driven asset instances and sockets](surface-asset-attachments.md): selected target projection, reusable detail meshes, geometry-derived local sockets and scoped contact witnesses.
- [Precise modeling](precise-modeling.md): opt-in f64 documents, explicit transaction/recovery commands and bounded fitting diagnostics.
- [Editable precise feature stacks](precise-feature-stack.md): immutable-source profile/detail/rim/shell/placement regeneration and revision-guarded parameter inspection.
- [Live component selections](live-component-selections.md): count-checked semantic seeds expanded against current topology.
- [Enclosure workflow](enclosure-workflow.md): semantic queries, attributes, spatial rejection and OBJ import.

## Modeling contracts

Choose a task below, then discover its exact typed contract with `describe_operation`
or `schema`. These guides document supported inputs and rejection bounds.

### Construction and solid operations

- [Curve-driven modeling](curve-driven-modeling.md): derived and closed curves, shared-path repetition and named-section lofts.
- [Rail-guided surfaces](rail-guided-surfaces.md): explicit profile correspondence, path lofts, two-rail sheets and open-section sweeps.
- [Connected surface modeling](connected-surface-modeling.md): quad sheets, variable open sections and welded open-chain lofts; ordinary-f32 shelling remains limited.
- [Precise surface solids](precise-surface-solids.md): explicit f64 quad shelling, rigid placement and audited local-coordinate GLB export.
- [Precise convex solid union](precise-solid-union.md): transverse union of two attributed convex solids with private rigid tool placement and editable stack dependencies.
- [Editable precise feature stacks](precise-feature-stack.md): persistent profile-solid/detail/rim/shell/placement parameters, immutable sources and atomic dependent regeneration.
- [Precise solid detailing](precise-solid-detailing.md): planar pockets, through openings, integrated pads and physical rim/detail chamfers with editable f64 footprints.
- [Precise rounded detailing](precise-rounded-detailing.md): rounded rectangular/capsule details, segmented convex and concave fillets and bounded miter-joined rims.
- [Sampled path shaping](path-shaping.md) covers clothoid track transitions, catenaries, helices, path simplification, physical-distance trims, offsets and mesh deformation.

- [Reusable curves and profiles](reusable-curves-profiles.md): named program definitions, sweep/profile consumers and f64 sample inspection.

- [Profiles, holes and extrusion](profiles-and-holes.md)
- [Revolve](revolve.md)
- [Primitive constructors and sweep](sweep-and-constructors.md)
- [Rounded profiles, hollow bodies, closed sweeps, chamfers and deformations](modeling-primitives.md)
- [Append profiles](append-profiles.md): independent profile construction in an existing document.
- [Concave profile offsets](concave-profile-offsets.md): topology-preserving miters with named holes.
- [Loft, repetition, Booleans and subdivision](solid-modeling.md)
- [Composable solids and named bodies](composable-solids.md)

### Topology and shaping

- [Seam-aware bevel and mixed surface inset](seam-bevel-mixed-inset.md): bounded everyday edit chains with attribute seams.

- [Edge subdivision and vertex welds](edge-split-merge.md): shared polygon boundary cuts and explicit target/position merges.
- [Face conversion](face-conversion.md): deterministic polygon triangulation and explicit triangle-pair quads preserving the source diagonal.
- [Selective face subdivision](face-subdivision.md): triangle lattices, planar quad grids and opt-in physical-triangle refinement of explicit quad surfaces.
- [Individual face inset and extrusion](individual-faces.md): independent planar panels using their own normals and area-centroid scaling.
- [Dissolve](dissolve.md): field-preserving redundant vertex removal and coplanar edge/face region merging.
- [Surface-space knife paths](knife-path.md): bounded planar-face polyline cuts, exact existing-vertex paths, ordered semantic vertex connections and closed islands.
- [Physical surface cuts](surface-triangle-cutting.md): conforming edge splits, authored paths across stored folds and classified internal loops.
- [Targeted local cleanup](local-topology-cleanup.md): explicit endpoint/position edge contraction and bounded rotation of curved triangle pairs.
- [Armor panel workflow](armor-plate-modeling.md): compose ordered vertex connections, exact-vertex cuts and physical surface refinement with inset and extrusion.
- [Vertex slide](vertex-slide.md): simultaneous vertex motion on explicit or uniquely resolved adjacent edge rails.
- [Local edge and vertex rip](rip.md): displaced fan separation with a separate count-checked side-face target.
- [Vertex bevel](vertex-bevel.md): convex corner truncation with editable planar cap rings.
- [Extrusion primitives](extrusion-primitives.md): connected boundary strips and segmented region scale/twist/translation.
- [Shrink/fatten](shrink-fatten.md): signed vertex offsets with explicit source-normal weighting and retained topology.
- [Spherize](spherize.md): explicit sphere/ellipsoid projection with blend strength and retained topology.
- [Local quad contours](local-quad-contour-modeling.md): pinned open-chain fitting, solved pole layouts and authored partial-row transitions.
- [Local quad detail](local-quad-detail.md): short support-row insertion, generated strip termination and one-step pole-pair relocation.
- [Local quad shape control](quad-shape-control.md): combine bounded pole routes, longer generated support rows, physical spacing profiles and finite subdivision fairing.
- [Subdivision surface controls](subdivision-surface-control.md): move evaluated surface handles and fit sampled contours or reference patches through a pinned cage solve.
- [Finite subdivision form controls](subdivision-form-controls.md): directional motion, sampled normal/tangent frames and explicit orthographic contour correspondences.
- [Constrained subdivision modeling](constrained-subdivision-modeling.md): joint multi-view fitting, landmark-constrained fairing, curve brushes and paired contour spacing.
- [Atomic pole routes](quad-pole-route.md): authored multi-step 3/5-pair corridors with one final publication.
- [Generated support strips and physical row profiles](quad-support-rows.md): longer local rows, pinned landmarks and physical arclength taper.
- [Finite subdivision patch fairing](subdivision-patch-fairing.md): measured one-pass Catmull–Clark bending and fidelity objectives with fixed boundary and pins.
- [Loop shaping](loop-shaping.md): circle/ellipse projection and pinned arc-length spacing of existing loops and chains.
- [Spin/screw extrusion](spin-extrude.md): attached segmented boundary rotation with optional axial travel and named frontier edges.
- [Quad editing, bevels and shading](quad-and-hard-surface-modeling.md)

### Boundaries, patches and shells

- [Attached curve extrusion](attached-curve-extrude.md): existing planar boundaries transported through explicit cubic spans with scale/twist controls.
- [Open-chain boundary offsets](open-edge-offset.md): attached physical-distance mitered strips with explicit butt or tangent-extension endpoints.
- [Boundary edge offsets](edge-offset.md): physical-distance mitered strips attached to existing planar loops.
- [Internal support offsets](internal-edge-offset.md): planar quad collars with a separate side-face target.
- [Boundary resampling and curved bridges](loop-connections.md): pinned mouth sampling and anchored loop correspondence.
- [Flexible quad connections](flexible-quad-connections.md): same-parity unequal-loop bridges and generated three-to-five-spoke fills with guided placement.
- [Unequal quad bridges](quad-transition-bridge.md): explicit 2:1 transition patterns retaining endpoint loops.
- [Quad collar resampling](quad-resample-boundary.md): pinned mouth sampling with a fixed opposite ring.
- [Attached multi-section lofts](attached-loft.md): reuse two endpoint loops through authored intermediate cross-sections.
- [Guided quad patch fill](guided-quad-fill.md): four anchored sides, additive side tangents and independent center bulge with the full boundary retained.
- [Nonplanar quad patches](nonplanar-quad-fill.md): spatial boundary grids with explicit projection, side controls and center bulge.
- [Surface-matched bridges and fills](surface-blends.md): adjacent-face slope controls with a sampled join-angle acceptance bound.
- [Three-port branch surfaces](branch-surface.md): shared topology through three authored junction paths.
- [Variable shells](variable-shell.md): vertex thickness weights, three placement modes and logical polygon holes.
- [Quad shells](quad-shell.md): weighted thickness retaining logical quad skins and boundary walls.
- [Wireframes](wireframe.md): connected planar bars and apertures with independently controlled width and thickness.
- [Surface wireframes](surface-wireframe.md): developable faceted cages with bounded junction angles.
- [Shell finishing: attributed thickness, profiled rims, hollow sweeps and curve repetition](shell-finishing.md)

### Bevels and support loops

- [Curved quad-chain bevels](curved-modeling.md#quad-chain-bevel): physical transverse-rail width, authored profiles, valence-four collars and tapered open tips.
- [Controlled curved bevels](controlled-curved-bevels.md): physical width stations, authored taper lengths, quad endings and bounded two-edge miter/patch corners.
- [Connected curved bevels](connected-curved-bevels.md): longer two-arm junctions, conforming interior station cuts and multi-row quad endings with authored pole placement.
- [All-quad bevel routes](quad-bevel-routes.md): bounded multiple-turn paths and closed loops, local quad corner patches, support rings and composed progressive endings.
- [Branching quad detail graphs](quad-detail-junctions.md): sampled shared T/Y/X relief and signed channel-to-rib transitions on a uniformly refined planar quad disk.
- [Connected explicit profile networks](quad-profile-networks.md): multi-segment planar trees, local quad floors, section stations and controlled endings.
- [Connected curved profiles and directional shells](modeling-composition.md): bounded turning/branching wall sections, denser quad endings and detail-first directional shell construction.
- [Extended profile networks](extended-profiles.md): station-scaled curved sections, oblique branches, true outlets, shoulder rows and closed circuits on selected annuli.
- [Surface-following profile networks](surface-profiles.md): bounded curved patches, local-normal depth, projected profile widths and checked surrounding-surface deviation.
- [Authored surface paths](authored-surface-paths.md): off-grid profile strips, sampled radius turns, concave borders and shared branch junctions.
- [Authored path finishing](authored-path-finishing.md): guided interior rows, bounded junction blends, shaped endings and shared boundary outlets.
- [Surface topology transitions](surface-topology-transitions.md): generated pole patches, ordered shoulder strips and tangent-controlled junction patches.
- [Full-profile junctions](full-profile-junctions.md): bounded junction-core redistribution, connected joining-row controls and composition with constrained finishing.
- [Dimensional junction modeling](dimensional-junction-modeling.md): bounded T/Y/X section shaping, generated cores, physical blending rows and explicit workflow acceptance gates.
- [Precise modeling boundary](precise-modeling.md): opt-in f64 polygons, anchored GPU recipes, bounded reference-guided fitting, influence inspection and separate transactional/native recovery.
- [Curved profile sections](curved-profile-sections.md): sampled wall cross sections, Hermite taper depth and bounded quad end rows for individual ribs and channels.
- [Profile transition controls](profile-transition-controls.md): structured physical collars, explicit taper poles and crease-aware finite patch fairing.
- [Local profiled quad junctions](quad-profile-graphs.md): explicit floors, linear walls, shoulders, square caps and boundary mouths on bounded planar T/Y/X patches.
- [Tapered bevel tips](tapered-profile-bevel.md): open convex rim bevels ending at shared zero-width tips.
- [Variable-width profile bevels](variable-profile-bevel.md): explicit endpoint widths on connected convex reference rims.
- [Custom profile bevels](custom-profile-bevel.md): authored monotone stepped bands on convex planar reference-face rims.
- [Angled profile bevels](angled-profile-bevel.md): stepped profiles measured from unequal adjoining face planes.
- [Rounded vertex bevels](rounded-vertex-bevel.md): sampled quadratic patches at isolated convex trihedral corners.
- [Faceted physical support loops](surface-support-loop.md): intrinsic cuts preserving source triangle surfaces.
- [Connected bevel](connected-bevel.md): straight chamfer networks on convex/reentrant planar neighborhoods.
- [Connected edge finishing](connected-edge-finishing.md): connected chamfer junctions, terminations and edited bore rims.
- [Rounded connected bevels](rounded-connected-bevels.md): sampled circular convex/reentrant networks and equipment housing acceptance.

### Openings, panels and integrated details

- [Attributed planar regions](attributed-planar-regions.md): explicit transfer for inset and extrusion on finished meshes.
- [Profile pockets](profile-pockets.md): face-local blind recesses and paired-face through-openings.
- [Pocket and lip finishing](pocket-finishing.md): complete mitered mouth, floor and support-lip edge profiles.
- [Integrated raised profiles](raised-profiles.md): strictly contained planar pads, ribs and tabs.
- [Planar path features](path-features.md): open-polyline grooves and ribs with explicit miter joins and butt caps.
- [Closed path features](closed-path-features.md): constant-width cyclic grooves/ribs and retained editable islands.
- [Attached edge flanges](edge-flanges.md): bounded mounting ears beyond the body outline with shared topology.
- [Integrated feature patterns](feature-patterns.md): atomic linear, radial or explicit repetitions of face-local edits.
- [Integrated panel seats](integrated-panel-seats.md): cut-in support lips, matching covers and optional gaskets.
- [Complete rectangular opening rims](opening-rims.md): connected mitered mouth finishing.
- [Shaped opening rims](shaped-opening-rims.md): polygonal ports and independent rims on multi-hole caps.
- [Edited opening rims](edited-opening-rims.md): segmented bore walls and asymmetric finishing of both mouths.
- [Matching panel seats](panel-seats.md): shared-outline support, cover and gasket construction.
- [Fitted curved panels](fitted-panels.md): sampled offsets, full triangle clearance and inspection.
- [Surface attachment API and contact diagnostics](surface-attachments.md)

### Characters

- [Surface-following regions](surface-following-modeling-plan.md): signed local-normal extrusion, width-driven projected insets and boundary-driven patch deformation.
- [Normal region extrusion](extrude-normal-region.md): frozen source normal fields, taper and segmented walls.
- [Width-driven curved inset](inset-curved-region.md): chart widths, source-triangle lifting and interior redistribution.
- [Face-region copy](copy-face-region.md): derive a detached translated skin with exact source fields, then reuse existing shell tools.
- [Attributed solid Booleans](attributed-boolean-solid.md): whole-body Scalar cutter placement with exact per-origin affine UV1/RGBA transfer.
- [Perforated surface-region insets](inset-perforated-surface-region.md): intrinsic traced bands around explicit inner rims on a curved patch.
- [Local surface-region insets](curved-modeling.md#surface-region-inset): tangent miters and bounded triangle traces on curved or concave quad disks.
- [Boundary-driven patch fitting](fit-patch-boundary.md): polyline targets and pinned ARAP interior deformation.

- [Curved character regions](curved-character-modeling-plan.md): attached curved extrusion, authored multi-face inset rings and landmark-based contour fitting.
- [Curved region extrusion](curved-region-extrude.md): triangle/quad-disk cap transforms in an authored frame, with segmented quad walls.
- [Multi-face quad insets](quad-region-inset.md): explicit spatial rings retaining source cap connectivity.
- [Authored contour fitting](fit-loop-curve.md): closed polylines, exact source landmarks, pins and arc-length spacing.
- [Subdivision-ready topology](subdivision-topology-plan.md): mixed-face quad replacement, curved inset bands and bounded strip removal.

- [Character API and state](character-api.md): editable mesh operations, derived surfaces, skinning and explicit saved definitions.
- [Organic shaping and sculpt strokes](character-shaping.md): connected falloff, masks/pins, volume relaxation and replayable symmetry.
- [Character topology and detail](character-topology.md): quad flow, explicit-surface retopology, coarse cages and multiresolution.
- [Connected character retopology](character-retopology.md): projected strips, bridges and four-sided fills.
- [Local triangle remeshing](character-remesh.md): protected patches and truthful convergence reports.
- [Deforming characters](character-skinning.md): skeletons, weights, morphs, pose inspection and real skin/morph export.
- [Surface paths](surface-trace.md): authored ordered triangle corridors.
- [Curve brushes](curve-sculpt.md): path-guided pinch, flatten and clay with explicit pins/masks.
- [ARAP handles](arap-deform.md): disjoint hard handles and pins with solver inspection.
- [Quad junctions](quad-junction.md): bounded authored quad connectivity and interior guides.
- [Physical surface bands](surface-offset-band.md): signed offsets on developable triangle patches.
- [Irregular quad fills](irregular-quad-fill.md): even boundaries with authored quads and guides.
- [Density fields](variable-density-remesh.md): disjoint vertex groups with explicit target lengths.
- [Volume-preserving handles](volume-arap.md): complete closed components and constrained volume reports.

### Game assets and finishing

- [Heightfields, terrain-following strips and rigid surface support](terrain-modeling.md)
- [Terrain grading, footprint solids and profiled networks](terrain-site-modeling.md)
- [Building shells](building-shell-modeling.md): joined walls/openings, footprint roofs and L/U stairs.
- [L-shaped two-story house workflow](environment-building-shell.md).
- [Site access modeling](site-access-modeling.md): absolute-elevation corridors, cut/fill, retaining walls and stairs.
- [Hillside entrance workflow](environment-access.md): connected approach/landings and excavated channel.
- [Graded hillside courtyard](environment-courtyard.md): edited terrain, irregular footing, curved approach, shared Y channel and current-state recovery.
- [Current-state checkpoints](current-state-checkpoints.md): exact current content with explicit saved-copy history retirement.
- [Uneven hillside cottage, conforming paths and three tree variants](environment-hillside.md)
- [Native vegetation constructors](vegetation-modeling.md): joined Y networks, leaves, fronds and root flares.
- [Composable plant primitives](composable-plants.md): 3D branch graphs/open collars, shaped leaf outlines and connected rosettes.
- [Connected tree, shrub and grass workflow](environment-composable-plants.md).
- [Woodland workflow](environment-woodland.md): changed plants beside an unchanged house.
- [Parameterized stylized trees](tree-controls.md)
- [Coupled building controls, sloped foundations and placement checks](environment-building.md)

- [Cottage environment: house, tree and yard assembled from existing primitives](environment-cottage.md)

- [Incremental prototype-pattern parameters](incremental-patterns.md): immutable source reuse for six prototype pattern kinds in warm grouped parameter-only edits, with selective frame generation and full hierarchy recomposition.
- [Incremental instance/socket bindings](incremental-bindings.md): immutable source reuse for warm grouped translation, rotation and socket parameter edits, with full hierarchy recomposition.
- [Incremental group-pattern parameters](incremental-parameters.md): dependency-based placement/count updates with conservative source fallback.
- [Incremental subassembly placement](incremental-placement.md): current-only preparation and affected-root regeneration for group placement edits.
- [Deeper runtime preparation](deep-runtime-performance.md): validated native-load preparation retention, indexed hierarchy/preview lookups, normalized JSON value moves and same-call assembly proof reuse.
- [Mesh runtime performance](mesh-runtime-performance.md): paired preview, export and exact-predicate measurements with unchanged inputs and output hashes.
- [Mesh-processing performance](mesh-processing-performance.md): measured remeshing and reduction improvements with unchanged quality policies.
- [Deeper game-asset LODs](deep-lod-assets.md): frozen curved and hard-surface fixtures, protected-feature limits, sampled quality and CPU profiling.
- [LOD diagnostics](lod-diagnostics.md): read-only protected-feature preflight, first-rejection counters and explicit sampled-quality assessment.
- [Quality-gated GLB export](quality-lod-export.md): original-reference LOD acceptance, encoded geometry checks and atomic publication to a new file, with the source document unchanged.
- [Quality-gated LOD pipeline](quality-lod-pipeline.md): one revision-checked derivation with separate repair, target, original-reference quality and protected-attribute outcomes.
- [Count-preserving triangle repair](triangle-quality-repair.md): bounded planar edge flips with fixed positions/counts and exact affine UV/color gates.
- [Source quality repair](quality-repair.md): read-only, revision-checked repair with bounded atomic quad strips and original-reference quality reports.
- [LOD collapse fidelity](lod-fidelity.md): opt-in normal/UV ranking, whole-surface limits and explicit reduction work bounds.
- [Explicit UV quality policies](uv-quality.md): read-only Rust assessment with caller-authored anisotropy, density, overlap and chart limits.
- [Mesh quality diagnostics](mesh-quality.md): shape distributions, hotspots and explicitly sampled reference distances.
- [Game surfaces, joining, UVs, colors, GLB, LODs and collision proxies](game-assets.md): optional QEM and quad-aware reduction.
- [Modular game assets: quads, cables, finishing, transfer, parts/sockets and compound collision](modular-game-assets.md)
- [Articulated game assets: regions, prismatic fillets, curved UVs, rigid joints and clips](articulated-game-assets.md)
- [Finishing attributes](finishing-attributes.md): retained charts and explicit new bevel charts.
- [Finished-asset editing: nonconvex bevels, curved quad support edits and surface attachments](finished-asset-editing.md)
- [Curved hard surfaces: fractional creases, lattice FFD, conforming, convex bevels and pinned UVs](curved-hard-surface.md)
- [Curved surface detailing: regions, conform policies, projected cuts and multi-span sweeps](curved-surface-detailing.md)
- [Drafted, stepped and hollow profile solids](profile-solid-construction.md): concave housings with through-holes, wall offsets and lid seats.
- [Precise profile solids](precise-profile-solids.md): authored f64 profiles and editable draft, station, wall and floor parameters without ordinary f32 conversion.
- [Precise solid detailing](precise-solid-detailing.md): count-checked planar source disks, integrated pockets/openings/pads and physical chamfers in precise stacks.
- [Precise rounded detailing](precise-rounded-detailing.md): sampled profile corners and normal-section fillets with fixed source targets and editable sample counts.
- [Precise constructors](precise-constructors.md): authored f64 revolutions, hollow sweeps, matched multi-section lofts, open-section rails and an explicitly separated bent intake workflow.
- [Precise boundary connections](precise-connections.md): exact anchored opening/capping, corner-preserving refinement, paired hollow bridges and explicit seam stitching; original joined-intake edit/recovery cycle accepted on CPU reference and Metal.
- [Precise cutting and reusable sections](precise-cutting.md): complete-component plane trims, separated named bisect halves, convex prismatic cuts and read-only ordered section profiles; small-fixture recovery and partial original-intake evidence.
- [Joined planar offsets and trim bands](planar-offset-modeling.md): corner joins, orthogonal topology events and attributed profile extrusion.
- [Rounded-edge modeling](rounded-edge-modeling.md): attributed fillets, bounded crease transfer and enclosure continuation.
- [Angled cuts, concave operands, face-local features and partial fillets](angled-modeling.md)
- [Mechanical features, region edits, connected fillets and API schemas](mechanical-modeling.md)

### Combined workflows

- [Editable precise enclosure details](precise-solid-detailing.md): original combined wall/height/draft cycle with integrated openings, pads and chamfers, batched controls and bounded native recovery on CPU/Metal.
- [Editable vent housing](edge-offset.md): edge offsets, rounded corners, a connected grille and ellipsoid shaping.
- [Editable intake and cylindrical grille](loop-connections.md): pinned mouths, a curved duct and eight grille apertures.
- [Robot wrist housing](wrist-housing.md): editable combined topology-transition workflow.
- [Robot shoulder housing](shoulder-housing.md): combined editable workflow and verification.
- [Editable robot elbow housing](elbow-housing.md): all four spatial modeling tools, weighted shell, regeneration and native continuation.
- [Editable grip, guard and socket](mesh-shaping-workflow.md): combined shaping, thickness, independent geometric checks and native continuation.
- [Editable armor panel](armor-panel.md): all five topology edits combined with raised panels, analytic area checks and native continuation.
- [Shaped openings and matching panel seats](shaped-openings-panel-seats.md): equipment enclosure workflow.
- [Openings and fitted panels](openings-fitted-panels.md): receiver acceptance workflow and bounded contracts.
- [Stylized character workflow](character-workflow.md): editable head/shoulder shaping, eye/mouth retopology and posed export.

### Character milestone scope

- [Character milestone scope](character-foundations-plan.md): implementation and acceptance criteria.
- [Organic character milestone](organic-character-plan.md): implementation and acceptance scope.
- [Anatomy modeling](anatomy-modeling-plan.md): [surface paths](surface-trace.md), [curve brushes](curve-sculpt.md), [ARAP handles](arap-deform.md), and [quad junctions](quad-junction.md).
- [Facial modeling](facial-modeling-plan.md): [physical surface bands](surface-offset-band.md), [irregular quad fills](irregular-quad-fill.md), [density fields](variable-density-remesh.md), and [volume-preserving handles](volume-arap.md).

The [model crate](../crates/mesh-model/README.md) explains identity, recipes and
validation; the [document crate](../crates/mesh-document/README.md) explains atomicity
and persistence. Protocol capabilities come from `mesh-cli run`, not from the target
architecture's illustrative API signatures. For focused discovery, send
`{"command":"describe_operation","operation":"extrude"}`; `schema` returns the
full bundle. Add `--reference` for discovery without a GPU.

## Architecture and plans

- [Architecture](architecture.md): implemented boundary versus intended GPU-first design.
- [Implementation plan](implementation-plan.md): current focus, milestone gates and remaining work.
- [Research notes](research-notes.md): the three papers and the limits of their relevance.

## Recorded verification

- [Facial modeling workflow](facial-modeling-plan.md): connected head, volume deformation, density remeshing and explicit subdivision limits.
- [Blender comparison suite](blender-comparison.md): bounded native BMesh geometry/field comparisons, explicit policy differences and coverage limits.

The [modeling verification history](verification-history.md) indexes retained workflow
reports, exact test counts and engine-import evidence by milestone. These are results
for their recorded revisions; use [contributing](../CONTRIBUTING.md) for current checks.

## Historical GPU experiments

These reports concern the separate triangle/candidate prototype. Their measurements
do not establish performance for polygon modeling operations.

1. [Runner usage and baseline](prototype-usage.md)
2. [Storage and parallel branches](scaling-benchmark.md)
3. [Resident scoring and winner-only publication](winner-benchmark.md)
4. [GPU incidence lookup](incidence-benchmark.md)
5. [Validation cost separation](validation-benchmark.md)
6. [Changed-region validation](changed-region-benchmark.md)
7. [Whole-surface scoring](surface-scoring-benchmark.md)
8. [Device profiling and allocation/dispatch reuse](reuse-profiling-benchmark.md)

Raw trials live in [`benchmarks/`](../benchmarks/). Workflow fixtures, native files,
exports, logs and verification reports live in [`artifacts/`](../artifacts/).
Absolute paths in historical recordings identify the original machine; live tests
and drivers resolve their checkout or temporary output directories at runtime.

- [Local quad pole relocation](quad-pole-relocate.md): explicit one-step 3/5 pair movement.

Assembly diagnostics: [read-only named instance clearance](assembly-clearance.md).

- [Exact protected attribute preservation](attribute-preservation.md): read-only
  revision-guarded comparison and explicit pre-publication Python guard.

- [Rust geometry checks](rust-geometry-checks.md): production export validation, measurement gates, and thin Python transport.

- [Planar multiport caps](cap-boundary-region.md): one source-preserving polygon with named port holes and an editable two-port housing.

- [Anchored boundary stitches](stitch-boundary-loops.md): join retained open rims onto a fixed primary seam, with exact f64 motion bounds and an editable fine-collar attachment.

- [Read-only ordinary sections](inspect-section.md): query published or prepared live programs and reuse a hole-aware profile for an editable gasket.

- [Selected attributed plane trim](plane-trim.md): authored f64 planes, bounded binary32 publication and an editable declared-quad through-port housing.
- [Curved perforated-region extrusion](extrude-perforated-region.md): raise a warped annular vent bezel using explicit exactly count-checked inner rims and protected source corner fields.
- [Physical-width parting cuts](parting-cut.md): retain both attributed capped halves, associative width/source edits and proven two-sided named descendants.
- [Logical holed sheet shells](shell-holed-sheet.md): inward thickness and profiled rims while preserving logical named holes and per-ring source corner fields.
- [Associative section extrusion](extrude-section.md): detached world-space mating plates with holes, authored plane/offset/thickness and source parameter regeneration.
- [Protected polygon components](plane-trim-mixed.md): trim or inspect one closed triangle/quad housing while retaining a separate holed gland exactly.

## Additional feature & historical reference guides

- [Documentation index](index.md): quick topic cross-reference.
- [Viewer interaction performance](viewer-performance.md): measured WebGL picking and orbit costs.
- [Attribute quality review](attribute-quality-review.md): distinction between preserved attributes and rendered surface quality.
- [Core primitive composition](core-primitive-composition.md): planar, concave, curved, and mixed-face edit chains.
- [Coordinate precision prototype](coordinate-precision-prototype.md): historical f64 precision exploration notes.
- [Indexed surfaces](indexed-surfaces.md) · [Plane-capped profiles](plane-capped-profiles.md) · [Mirror and weld](mirror-weld.md) · [Edge-path sweep](edge-path-sweep.md) · [Curved bridge](curved-bridge.md) · [Fit edge chain](fit-edge-chain.md).
- [Quad inset band](quad-inset-band.md) · [Quad patch replace](quad-patch-replace.md) · [Quad strip remove](quad-strip-remove.md) · [Partial quad-strip insertion](partial-quad-strip-insertion.md) · [Partial quad-strip removal](partial-quad-strip-removal.md).
- [Building walls](building-walls.md) · [Building roofs](building-roofs.md) · [Stair flights](stair-flights.md).
- [Branch graph](branch-graph.md) · [Branch network](branch-network.md) · [Root flare](root-flare.md) · [Plant rosette](plant-rosette.md) · [Shaped leaves](shaped-leaves.md) · [Vegetation leaves](vegetation-leaves.md).
