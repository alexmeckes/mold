# Protected attributes and visual quality

This pass adds the reusable audit and pre-commit guard. It does not change the
reducer or make a speed claim. The review uses the immutable archived 75% LODs
for the curved pod and chamfered housing, with full source/member hashes in
[summary.json](summary.json).

Open [the paired viewers](index.html), or inspect [clay](clay.jpg),
[normals](normals.jpg) and [UV checker](uv.jpg) captures. Each pair uses one fixed
source-derived camera and the same lighting, viewport dimensions and display mode.
[Visual findings](visual-review.json) remain separate from numeric acceptance.

| Recorded candidate | Triangles | Protected vertices / edges | Exact audit | Deliberate UV damage |
| --- | ---: | ---: | --- | --- |
| Curved pod | 240 → 180 | 12 / 11 | Pass | Rejected: 1 vertex witness |
| Chamfered housing | 432 → 324 | 120 / 144 | Pass | Rejected: 1 vertex and 2 edge witnesses |

Native intake/reopen preserves declared f32 fields by exact IEEE bits and every
other field by exact type/value. JSON's shortest f32 decimal representation can
differ from the widened f64 spelling returned by `get_mesh`; the comparison uses
the declared ordinary-mesh representation, never a tolerance. A one-ULP change,
signed-zero change or ID change still fails. Source inputs remain unchanged.

Both candidates pass the newly declared bounded quality screen in the summary.
The pod still has 45.6 mm maximum sampled surface error and 40.9° sampled geometric
normal deviation. Its clay silhouette is more angular and its UV checker cells
are more skewed near the lower flank and tip. The housing shows no obvious
regression from this camera, with sampled distance about 3.93e-8 model units.
These are fixed-view observations and sampled measurements, not production
approval, full-surface guarantees or texture/deformation certification.

Complete assessments:

- Pod: [protected fields](curved_pod/attribute-assessment.json),
  [sampled quality](curved_pod/quality-assessment.json),
  [intentional damage](curved_pod/intentional-damage-assessment.json).
- Housing: [protected fields](hard_surface_housing/attribute-assessment.json),
  [sampled quality](hard_surface_housing/quality-assessment.json),
  [intentional damage](hard_surface_housing/intentional-damage-assessment.json).
- [Protocol/guard report](protocol-report.json): current/provided/prepared routes,
  discovery, stale revisions, invalid/conflicting/discarded tokens, stale prepared
  bases, empty references, precise-session rejection and unchanged live state on
  failed audits. A passing prepared token commits the exact checked candidate.

Root ran the actual CLI workflow and in-app browser review. Sol 6.1 agents
implemented the layers and ran focused tests: 10 Rust model tests, 6 SDK audit
tests, 11 existing SDK quality tests and 4 typed-roundtrip tests. Root repeated
the 6 SDK tests and reviewed the changes. Rust checks/build used the pinned
toolchain, Cargo.lock and `CARGO_PROFILE_RELEASE_LTO=off`. Native checks use CPU
reference execution; browser captures use WebGL 2. No new GPU construction test,
full workspace suite, reducer run or performance benchmark was run.

Two driver assumptions were corrected before the successful fresh run: raw JSON
decimal equality was replaced with exact declared-f32 comparison, and the LOD
result envelope's `mesh` field was selected for intake. No geometry or quality
limit changed. One unattributed browser MutationObserver console event is recorded
in the visual report; all viewer error panels were empty and all views rendered.

Reproduce with [the workflow guide](../../docs/attribute-quality-review.md).
Disposable checkpoints and extracted fixtures stay under `artifacts/local/`;
this folder retains reports, standalone viewers and screenshots only.
