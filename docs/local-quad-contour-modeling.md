# Local quad contour and density editing

This milestone extends bounded cage editing while optimization remains paused:

- [`fit_edge_chain`](fit-edge-chain.md) fits an open chain to an authored polyline,
  with exact pinned endpoints, landmarks and an optional explicit ARAP region.
- [`solved_quad_junction`](quad-junction.md#solved-preset-placement) places nine
  interior vertices for either supported pole-quartet layout. Its boundary stays
  fixed; optional reference projection and final represented residual certification
  bound the solve. It does not infer anatomical topology.
- [`partial_quad_strip_remove`](partial-quad-strip-removal.md) removes a local
  support row using explicit all-quad endpoint transitions. The replacement retains
  the selected disk boundary and must reduce the face count. The represented
  surface-distance certificate includes the transition patches.

Each exposes direct Rust operations, named document selections, scalar construction
programs, JSONL discovery and append-only native capability guards. Existing
precision, attribute, contact and resource limits still apply. Invalid input or an
unsatisfied solver/certificate bound rejects without partial publication.

## Combined acceptance

The face-cage workflow redirects mouth-corner flow, removes a cheek support row,
fits an upper lip arc with pinned endpoints and a deforming neighborhood, and builds
recessed eye sockets and a capped mouth cavity. It then reopens the native cage,
opens the jaw and applies Catmull–Clark subdivision.

Independent checks cover closed opposite edge incidence, connectedness, Euler
characteristic, positive signed volume, pole valence, retained boundaries and
outside fields, lip targets and pins, free-neighbor movement, rollback, and
subdivision stencils. Actual GPU recipe execution and explicit CPU reference
execution use the same commands and compare complete snapshots and GLBs.
Topology planning, the new solves and publication validation remain CPU work;
this milestone makes no performance claim.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_local_quad_contours.py --mode both \
  --out artifacts/local/local-quad-contours-new
```

The driver refuses existing output directories. The editable native cage is
replayed as one transaction and compared exactly; that produces a new history,
not lossless history compaction. Derived subdivided geometry is exported as
snapshots, HTML and GLB under the existing native checkpoint size bound.

See the recorded verification (`artifacts/local-quad-contours/verification.md`, archived)
for the actual CPU/Metal comparisons, test results and reviewed exports.

[Local support-row insertion](partial-quad-strip-insertion.md) adds a bounded open
row to two adjacent quads with solved endpoint transitions and a full surface-distance bound.
