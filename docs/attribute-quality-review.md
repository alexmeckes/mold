# Bounded attribute and appearance review

The [review driver](../scripts/review_attribute_quality.py) reuses the frozen
curved pod and chamfered housing from
the retained two-asset archive (`benchmarks/mesh-deep-lod-assets-2026-10-31-evidence.tar.gz`, archived).
It reads exactly `measured/{curved_pod,hard_surface_housing}/source.json` and
`lod-75.json`, plus their existing policy and sampled-quality reports. The
representative candidates have 180 and 324 represented triangles, respectively.
Each `lod-75.json` is a result envelope; the driver retains it and extracts its
`mesh` field for native intake, without changing the represented values.
It does not execute a reducer, a full LOD chain, or any speed benchmark.

Build from the workspace root with the pinned toolchain and committed lockfile:

```sh
cargo build --locked --release -p mesh-document --example attribute_review_import
cargo build --locked --release -p mesh-cli
python3 scripts/review_attribute_quality.py --out artifacts/local/attribute-review-new
```

The output directory must be new and under `artifacts/local/`. The driver hashes
the archive, selected members and executables. The tiny
[checkpoint intake example](../crates/mesh-document/examples/attribute_review_import.rs)
validates each complete archived `PolyMesh` with `Document::new` and saves an
ordinary checkpoint. Loading and inspecting those checkpoints preserves UV1,
vertex colors, seams, creases, materials and shading. No OBJ conversion, vertex
welding, UV generation, geometry repair or attribute reconstruction occurs.
After each load, the driver retains `get_mesh` as `source-reopened.json` or
`candidate-reopened.json` and compares every field with the archived mesh.
Declared represented f32 fields (XYZ, crease, UV0, UV1 and RGBA) must have
identical IEEE-754 f32 bits; their JSON decimal spellings may differ. IDs,
topology and all other metadata require exact types and values. Shapes and corner
cardinalities are checked before f32 conversion. The summary retains comparison
counts and the original byte hash. A mismatch fails without numeric tolerances,
attribute reconstruction or changes to authored f64 domains.

The outputs establish three independent outcomes:

- `attribute-assessment.json` retains the current exact protected-field audit
  against the immutable source. The SDK guard also evaluates the real candidate.
  This is identity-based protected correspondence, not texture interpolation or
  visual acceptance. The driver audits a separate intentional UV0 damage clone
  and requires the guard to reject it. That clone retains valid geometry; the
  archived source and reduced candidate remain byte-for-byte unchanged.
- `quality-assessment.json` retains current represented triangle metrics and
  bidirectional finite sampled fidelity, using 4096 samples per direction and
  at most 2,000,000 triangle tests. The new explicit review screen requires shape
  at least 0.2, minimum angle at least 7 degrees, edge ratio at most 8, sampled
  distance at most 0.05 metres and sampled normal deviation at most 45 degrees.
  These declared review limits are separate from the original archived
  displacement budget; they do not rewrite historical acceptance. Finite sampled
  distances do not certify Hausdorff distance or analytic continuity.
- `visual-review.json` starts pending. A person or browser-review agent must
  independently observe the clay, normals and UV checker pairs and record
  findings. Successful numeric guards leave visual review pending.

Open `index.html` in a WebGL 2 browser through a local HTTP server. Its three
buttons switch all four immutable viewers together. The adapter appended to each
export uses the source's world-space bounds to fix one camera for both versions:
source AABB center, distance 3.4 times the source half-diagonal, yaw -0.9 radians,
pitch 0.55 radians and the unchanged viewer's 45-degree vertical field of view.
The source world camera is converted into each snapshot's normalized coordinates;
per-candidate auto-fit is disabled. Keep the paired iframe sizes identical.
The unchanged studio lighting and mode materials apply to both; topology overlays
start off. Avoid orbit, zoom, Fit or camera preset changes during a fixed comparison.
Reapply the selected review mode to restore the frozen camera after exploration.

For browser automation, the index exposes
`window.setReviewMode('clay' | 'normals' | 'uv')`. Each iframe exposes
`window.attributeReviewState` with its source preset and normalized camera, and
retains the existing `window.meshViewer.snapshot`. The exporter and renderer are
unchanged; the review adapter only invokes existing draw/mode behavior and sets
camera state. UV checker displays authored UV0 only. UV1 and colors remain in the
checkpoints/raw meshes and exact audit, but this visual pass does not render
those channels. Normals view shows shading directions, while sampled normal
fidelity measures represented triangle normals; the two observations differ.

The driver executes `mesh-cli run --reference`; quality and attribute inspections
are CPU diagnostics. It makes no GPU validation, texture/deformation certification,
new performance claim, or blanket asset acceptance claim.
