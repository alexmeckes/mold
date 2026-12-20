# A reproducible stylized bust workflow

The authored bust program (`artifacts/character-foundations/program.json`, archived) uses a
closed sixteen-sample loft through torso, shoulders, neck, jaw, cheeks and cranium.
A count-checked head selection receives a replayable grab stroke with an explicit
X symmetry plane. The neck ring stays pinned and a separate jaw group has a 0.2
editable weight. A complete-component relaxation step preserves enclosed volume; zero-weight end-cap
rings keep its ordinary polygon caps planar while the remaining vertices move.
The program's bounded `nose_strength` parameter regenerates the same intent through
semantic targets instead of storing generated numeric mesh IDs.

Run the compact [JSONL example](examples/character-modeling.jsonl) from the workspace
root with the pinned toolchain and lockfile:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli --locked
./target/release/mesh-cli run --reference < docs/examples/character-modeling.jsonl
```

Every response must have `ok:true`; a JSONL process can continue after a rejected
request, so its exit status alone does not prove success. This example is an
explicit CPU reference session. Its subdivision request returns a derived mesh
and unchanged cage, without replacing the document's editable coarse mesh.

The acceptance driver (`artifacts/character-foundations/driver.py`, archived) runs a broader
workflow with a frozen CLI executable, checks its SHA-256 before and after, and
refuses an existing output directory. The default runs both explicit reference and
actual GPU recipe execution; a GPU failure remains a failure. Choose a fresh path
under ignored `artifacts/local/` for disposable runs:

```sh
python3 artifacts/character-foundations/driver.py \
  --binary target/release/mesh-cli \
  --out artifacts/local/character-foundations-my-run
```

`--reference-only` deliberately omits GPU execution. The driver records the actual
backend and adapter, commands/responses, independent checks and viewer/native/OBJ
exports separately for each executor. Read its `report.json` and per-session
`evidence.json` before drawing conclusions. The source fixture and driver are not
performance measurements.

The workflow exercises these separate construction stages:

- The closed bust checks an independent closed-form volume from its authored
  elliptical sections, symmetric sculpting, pinned body positions, volume
  preservation, parameter regeneration, failed parameter atomicity, stale
  references and native reopening.
- Three annular sixteen-quad eye/mouth sheets start from explicit ring constructors,
  orient with an exact signed-axis permutation, use audited masked-transform
  placement for their scale/translation, and apply projected tangential relaxation against only
  an immutable head-face reference selection. Six closed boundaries verify that
  their intended holes remain open. These sheets are separate retopology cages;
  they do not implicitly weld to the source head or fill the entire face.
- A forehead sheet demonstrates four-point projected quad drawing and an attached
  boundary extension. The continuation consumes a named frontier edge role.
- A planar local-density construction checks a nine-quad grid and exact extents.
  A curved upper-arm tangent disk demonstrates one local quad-flow rotation,
  revision-scoped output inspection, receipt replay and derived subdivision. It
  is a local flow fixture, not an automatic shoulder remesher.
- Finite subdivision and serialized multiresolution residuals retain the coarse
  cage. A direct residual and a bounded brush at an evaluated level compose into
  detail state, which is saved, reopened and evaluated explicitly.

Reference target meshes are embedded immutable snapshots. Face membership is
explicit and projection misses reject. Only construction vertices are constrained
to sampled reference triangles; patch interiors can depart between samples. Whole
character retopology, automatic anatomical loops, brush stroke capture and
continuous limit-surface sculpting remain outside these bounded operations. See
[character topology](character-topology.md), [shaping](character-shaping.md),
[character API](character-api.md) and [skinning](character-skinning.md) for contracts
and persistent derived-state behavior.

The original retained driver (`artifacts/character-foundations/driver-initial.py`, archived)
observed one f32 ULP of executor variation from ordinary affine placement upstream
of retopology projection; its original report remains failed and unchanged. The
revised placement uses the existing character masked-transform planner to publish
the same audited represented coordinates before projection. The focused
retopology verifier (`artifacts/character-foundations/verify-retopo.py`, archived) accepts
the final GPU bust mesh snapshot (which matches its native checkpoint payload)
and reruns only the corrected ring recipe against the same frozen executable:

```sh
python3 artifacts/character-foundations/verify-retopo.py \
  --binary artifacts/local/character-frozen-final/mesh-cli \
  --cage artifacts/character-foundations/verified/gpu/bust/regenerated-mesh.json \
  --out artifacts/local/character-retopo-my-run
```

The retained focused report records exact full-mesh equality and byte-identical
GLBs separately from the unchanged stages in the original run. No comparison
tolerance was increased.
