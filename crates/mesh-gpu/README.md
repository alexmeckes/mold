# mesh-gpu: modeling execution and triangle experiments

This crate has two paths. `modeling` executes polygon position/corner recipes from
`mesh-model` and returns validated readback snapshots, including IDs and attributes.
The [modeling guide](../../docs/modeling-foundation.md) describes that path; topology,
triangulation, Boolean clipping and publication validation remain CPU work.

The remainder of this page describes the separate indexed-triangle prototype.
It executes real topology generation in WGSL using wgpu 30.0.1. The original `GpuContext::split_edges` baseline is described below. New experiments are documented in [parallel branches](BRANCHES.md) and [static connectivity layouts](LAYOUTS.md). The complete M1 milestone remains open.

`GpuContext` owns a device and its pipelines. `GpuMesh` owns opaque position, triangle, and corner-UV storage buffers. Public handles expose counts and allocated resident bytes, never mutable buffers. Upload performs independent CPU mesh validation; dependent splits consume only device geometry. Context ownership is checked before commands. Empty batches clone immutable handles without compute or readback.

Each nonempty split allocates private candidate buffers and temporary device selection/prefix/status storage. Device copies preserve all old positions and unmodified faces/attributes bit for bit, including signed zeros/subnormals. Four distinct dispatches perform:

1. Per-face edge matching and incidence/conflict counting.
2. Deterministic source-face-order exclusive prefix scan.
3. New vertex positions, child triangle indices, and per-face UV interpolation.
4. Provisional finite-value and degeneracy screening.

Only eight status/count bytes return to the host during a split. The host rejects duplicate, out-of-range, equal-endpoint, or nonfinite/out-of-range-t requests. Device status rejects missing edges, overlapping incident faces, and incidence greater than two. Rejecting a candidate drops private allocations and preserves every source/sibling handle. A distinct explicit `download` copies complete logical geometry and synchronizes three buffers; callers must include that independent exact CPU validation cost in measurements. Device completion is observed through status mapping; no source geometry is read back to plan or perform mutation.

The numerical shader check is a provisional conservative floating-point filter with a magnitude-based error envelope. It rejects uncertain/near-collinear, underflow-scale, overflowing, nonfinite, and rounded-degenerate outputs. The error envelope has not been formally certified. This is **not** an exact GPU predicate implementation: exact CPU validation after download remains the publication gate. Arithmetic can differ from the CPU by f32 rounding/FMA; integration comparisons use a small tolerance for generated values and exact bits for unchanged storage. UV seams use each incident face's own corner UVs, with operands ordered by request endpoints and original t.

Layout is explicitly flat: positions 3 f32 words (12 bytes), triangles 3 u32 words (12 bytes), per-face corner UVs 6 f32 words (24 bytes). Request storage has four header u32 words and four words per request, including bitcast f32 t; selections have two u32 words per face. Status begins with flags and appended-face count, then one atomic u32 incidence count per request. No host vec3 padding is assumed.

Limits: at most 4096 requests and 100 million face/request comparisons per batch, checked buffer byte sizes, u32 index counts, and device dispatch limits. Matching is O(faces × requests); scan is a single invocation O(faces), not a production parallel scan. Work limits bound the scan as well. The candidate reserves up to two extra faces per request and retains unused capacity (reported in `resident_bytes`). Initialization uses device buffers plus queue writes; validation/internal/OOM error scopes cover creation, allocation, commands, and readback. No CPU mutation fallback exists.

The original API does not use the new layouts or shared-patch engine. In the resident triangle mutation prototype, flips, polygon splitting, persistent document IDs/provenance and global surface-contact checks remain unimplemented. The separate polygon recipe path supports bounded flip/split operations, IDs/provenance and CPU exact spatial validation. Cancellation/device-loss injection and cross-backend proof remain open. The new branch engine budgets simultaneous candidate buffers, output and staging; it does not measure driver or host peak memory. Ten storage bindings are required to initialize `GpuContext`; devices with lower support return an initialization error. Hardware failure injection is not claimed. This Metal implementation is tested on an actual Apple M5 Pro; unavailable GPU tests fail with an explicit diagnostic instead of passing a CPU substitute.
