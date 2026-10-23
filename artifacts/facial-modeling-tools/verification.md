# Facial modeling verification

Optimization remains paused. GPT-6.1 Sol agents implemented the geometry modules;
the orchestrator integrated and reviewed the direct Rust, selection, scalar-program,
JSONL discovery/inspection, native recovery and documentation layers. All four
operations require `facial_modeling_tools_v1` in current programs, history and
abandoned request records.

- `surface_offset_band`: closed mitered physical parallels on a consistently
  developable triangle patch, retaining the original faceted surface.
- `irregular_quad_fill`: an attached even boundary with authored quad connectivity,
  interior guides and validated three/five-valence poles.
- `remesh_density`: an authored positive vertex target-length field, interpolated
  during topology edits, with protected boundaries and per-edge violation reports.
- `volume_arap`: independently constrained signed volumes for explicit closed
  components, hard handles/pins, and a bounded local/global constrained solve.

The [facial plan](../../docs/facial-modeling-plan.md) links precise contracts.
Every secondary route, handle, density group and volume component resolves against
the current revision; scalar-program regeneration does not store generated IDs.
Derived solver reports are CPU-only. Published edits use the configured recipe
executor after CPU planning and preflight, then validate its actual output.

## Review and independent checks

Tests cover physical loop bounds and analytical band area on planar and folded
patches; disk Euler characteristic, area and pole valence for unequal-side quad
fills; affine target-field interpolation and uniform-remesh equivalence; exact
hard constraints, analytical octahedron volume/height, rigid-motion energy,
coupled free vertices and independently constrained disconnected bodies.
Boundary fields, UV0/UV1/colors, materials, shading, edge policies and native replay
have dedicated checks. Failed edits publish no content or revision; the existing
monotonic allocator may still consume reserved IDs during failed composite work.

Review corrected volume diagnostics so the frozen-rotation global KKT residual is
audited before the subsequent local rotation step. Final and represented stationarity
are measured separately. Initial ARAP energy may describe an infeasible volume
initialization; it is not used to promise a constrained energy reduction.

Head preflights correctly rejected thin slivers under the existing feature-relative
f32 bounds. The authored front supports were coarsened and curve controls adjusted;
no numerical guard was loosened. Review also replaced vertex-centroid cap selection
with all-vertex containment: concave band cells can have vertex averages inside an
opening. Acceptance asserts that recessed caps are disjoint from the named bands.
Disposable preflights remain under ignored `artifacts/local/`.

## Connected head

The [head acceptance](head-final/report.json) passes on explicit CPU reference and
actual Apple M5 Pro/Metal with exact mesh and GLB equality. The resulting closed,
connected cage has 133 vertices, 257 edges and 126 logical faces, Euler characteristic
two, two eyelid bands/sockets, a lip band/capped mouth cavity, a projecting nose and
an authored temple patch with a valence-three pole. Each band has physical half-width
0.08 in fixture units, independently measured against its requested loop bounds.
Native reopen, named-output continuation and request replay pass.

This is a coarse angular head for modeling acceptance, not finished character art.
The [GPU front review](head-final/gpu/review-front.png) and
[isometric review](head-final/gpu/review-isometric.png) capture the actual standalone
viewer. Additional `head-front.png` and `head-three-quarter.png` images are labeled
CPU rasterizations of the exported GLB triangle stream. The browser viewer shows
logical topology; native/GLB/mesh JSON retain attributes, while OBJ is explicitly a
derived geometry/UV0 preview.

## Deformation, density and subdivision boundary

The combined head continuation preserves volume while moving separate jaw and left/
right cheek handle groups. Its 133-vertex triangulated cage has 80 fixed pins,
including 44 vertices incident to an edge or triangle altitude below 0.06 fixture
units. Fourteen jaw vertices, three left-cheek vertices and two right-cheek vertices
are hard handles, leaving 34 free vertices. These explicit support pins retain
thin features under the existing f32 placement contract.

The [retained deformation report](deformation-final/report.json) records seven
outer iterations, a frozen-rotation global KKT residual of `7.44e-14` and a
represented relative volume error of `1.26e-8`. The final remesh makes 32 splits
and leaves 38 long and 220 short edges at the edit cap, with 108 protected edges;
`converged` is explicitly false. The [final GPU viewer capture](deformation-final/gpu-head/review-isometric.png)
shows the resulting 165-vertex, 326-triangle head.

Smooth Catmull–Clark inspection of the original cut head rejects valence-two interior
fans. The triangulated deformed head also rejects invalid folded/crossing quads under
four independently tested crease policies: uncreased, thin incident edges, front
feature edges, and thin-feature one-ring support. Each diagnostic starts from the
same native checkpoint and publishes no subdivision result on failure.

The head's successful subdivision preview explicitly marks every triangulated edge
sharp, producing 786 quads while retaining the original cage vertices. This is
faceted refinement, not successful smooth evaluation of the detailed head. A separate
62-vertex rounded fixture successfully exercises smooth Catmull–Clark evaluation,
producing 360 quads. For both previews, CPU-derived evaluation is compared with the
configured executor's published refinement. The original modeling document remains
unchanged by the preview.

Density acceptance uses authored fine eye/lip and coarse surrounding vertex groups,
preserves protected boundaries, and reports remaining target violations at the edit
cap. Neither the fixture nor the detailed head claims complete density convergence.
Inspection-created vertex IDs belong to the private candidate; continuation resolves
actual published meshes and outputs.

## Final checks

The [workspace check](checks-complete/summary.json) passes **1,224 Rust tests,
zero failures and one existing ignored manual diagnostic**, formatting, strict
workspace Clippy and 24 Python runner checks. Reference and actual Apple M5 Pro/
Metal protocol smoke both pass with exact mesh agreement. The orchestrator ran
these checks locally with the pinned toolchain; the Sol agent ran the retained
deformation acceptance with the same frozen executable.

The [schema and documentation audit](schema-reviewed/report.json) validates all
33 schemas, 136 operation contracts and 321 example requests. The
[combined workflow audit](workflow-report.json) checks ten exact CPU/Metal mesh
pairs, eight byte-identical GLB pairs and native continuation provenance. All
16 [validated GLBs](gltf-validation.json) have zero errors and zero warnings.
These comparisons verify executor agreement, not a GPU performance advantage.

## Reproduction

Use the pinned Rust toolchain, existing `Cargo.lock` and
`CARGO_PROFILE_RELEASE_LTO=off`. The frozen binary SHA-256 is
`1415ad271f0b2802decf5ac2936d83c09ae7a05e00dc6744b854111f71482969`.
The [source manifest](source-manifest.json) records changed crate files. No source
or dependency version was changed after the final build freeze.

All recorded drivers require fresh output paths. Reproduce under a new directory
in `artifacts/local/`; do not overwrite the retained evidence:

```sh
python3 scripts/check.py gpu --out artifacts/local/facial-check-new
python3 artifacts/facial-modeling-tools/verify-head.py \
  --binary target/release/mesh-cli --out artifacts/local/facial-head-new
python3 artifacts/facial-modeling-tools/verify-deformation.py \
  --binary target/release/mesh-cli --out artifacts/local/facial-deformation-new \
  --head-reference artifacts/local/facial-head-new/reference/head.native.json \
  --head-gpu artifacts/local/facial-head-new/gpu/head.native.json
```

The bounded contracts do not imply general geodesic offsets, automatic quad
retopology, guaranteed density convergence, global ARAP optimality, automatic
anatomical inference or general GPU speedups. Optimization and performance
comparisons remain on hold.
