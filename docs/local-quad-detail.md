# Local quad detail and flow editing

These modeling primitives add and redirect local cage detail. Optimization remains
paused; topology planning, harmonic placement and validation run on the CPU, while
the configured executor constructs the explicit geometry recipes.

| Operation | Supported edit |
| --- | --- |
| `solved_partial_quad_strip_insert` | Two neighboring quads become four, with two solved interior vertices and two one-quad endpoint transitions. Every source vertex stays fixed. |
| `partial_quad_strip_insert` | Authored denser quad-disk replacement with an explicit open row, regular paired core faces and validated endpoint disks. |
| `solved_partial_quad_strip_remove` | A matching five-by-four grid becomes eighteen quads; six transition positions are solved with the boundary and four core corners fixed. |
| `quad_pole_relocate` | One explicit diagonal rotation moves a supported 3/5-valence pole pair without changing vertex positions or face count. |

The [insertion guide](partial-quad-strip-insertion.md),
[termination guide](partial-quad-strip-removal.md#generated-and-solved-five-by-four-template)
and [pole guide](quad-pole-relocate.md) define geometry, attribute and resource
contracts. Each edit retains its patch boundary and outside fields and certifies a
conservative bidirectional distance bound between represented triangle surfaces.
This does not certify subdivision limit-surface distance or deformation quality.

These are bounded local operations. The generated insertion is a short two-face
template, not arbitrary-length strip propagation. Removal requires the documented
grid adjacency and orientation. Relocation needs the supported interior pole motif
and a geometrically valid alternate diagonal. They do not infer anatomy or perform
general automatic retopology.

All four are available through direct Rust operations, named face/edge selections,
scalar construction programs and JSONL `describe_operation`/`schema`. Native guards
cover current programs, history and retained replay receipts. Consume named outputs
after each topology change, and resolve count-checked targets on regeneration.

## Connected acceptance workflow

`scripts/verify_local_quad_detail.py` constructs one closed face cage, redirects
mouth-corner flow, generates a cheek strip termination and inserts a short row
above the right eye. Existing contour, inset and extrusion tools form the eyes,
nose and mouth. The driver saves and reopens the editable native cage, applies
separate authored partial-blink and smile masks, and subdivides each pose.

Independent checks cover pole valence, harmonic insertion stencils, exact fixed
vertices, outside fields, closed oriented incidence, connectedness, Euler
characteristic, positive volume, atomic rejection, pose displacement and retained
Catmull–Clark stencils. The driver compares complete CPU/GPU snapshots and GLBs.
It is an engineering fixture, not a finished character or an automatic facial rig.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_local_quad_detail.py --mode both \
  --out artifacts/local/local-quad-detail-new
```

Output directories must be new. Editable cage persistence uses an independently
checked single-transaction replay of the same commands; that has distinct history,
not lossless history compaction. Derived poses and subdivision are exported as
snapshots, HTML and GLB under the unchanged native resource bounds.

See the recorded verification (`artifacts/local-quad-detail/verification.md`, archived)
for executor details, test results, pose checks and reviewed exports.
