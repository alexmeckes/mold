# Bounded ARAP handle deformation

`arap_deform` performs a position-only as-rigid-as-possible edit on an authored
triangle or explicit-diagonal quad cage. It keeps vertex, edge and face identities,
stored quad diagonals, material/shading flags, crease/seam values, corner UVs,
UV1 and colors. It creates no topology or automatic anatomical correspondence.
See the [character guide](character-api.md), [agent guide](agent-guide.md) and
[shaping workflow](mesh-shaping-workflow.md) for adjacent modeling and execution contracts.

The direct Rust entry points are
`mesh_model::arap_deform::build(source, vertices, pins, handles, params)` and
`build_with_report` with the same arguments. The latter returns an
`(OperationPlan, Report)` pair. `Handle` contains `vertices`, `center`, `matrix`
and `offset`; its hard target is `center + matrix * (position - center) + offset`.
`Params` contains `iterations` and `tolerance`. These serializable types reject
unknown fields. Direct entity IDs are revision scoped; clients must preserve u64
values losslessly. Document/program adapters must resolve the selected vertices,
pins and each independent handle vertex group from named/count-checked targets
again on every regeneration, as described in the [program guide](parameterized-modeling.md).

Pins are distinct selected vertices and remain exactly at their represented
source positions. Every handle group is nonempty, belongs to the selection and
is disjoint from pins and all other handles. Handles have exact hard affine
targets subject to the documented f32 representation bound. There must be at
least one handle. Unselected vertices in every touched connected surface
component remain hard fixed. Each such component needs at least three hard
constraints whose source and target positions are noncollinear. This explicitly
rejects underconstrained rigid orientation; a single point handle on an otherwise
unconstrained component is insufficient.

The solver uses the unique undirected edges of the source triangulation with
uniform positive weight 1. An explicit quad contributes its stored diagonal once;
the solver never chooses another diagonal. It minimizes the directed
vertex-spokes energy

```text
E(q, R) = sum_i sum_(j adjacent i) ||(q_i - q_j) - R_i (p_i - p_j)||²
```

Local steps fit proper rotations using the largest eigenvector of Horn's 4×4
quaternion matrix with a deterministic bounded Jacobi eigensolve. Planar rank-two
neighborhoods are supported, including half-turn and out-of-plane rotations.
Ambiguous rank-one or singular fits reject. Global steps solve the uniform graph
Laplacian with symmetric average rotations `(R_i + R_j) / 2`, eliminating hard
constraints and factoring the free system once by Cholesky. This is an ARAP
local/global solve; it does not use Laplacian smoothing or lattice FFD. An initial
rigid fit of each component's hard constraints makes exact rigid motions exact
zero-energy solutions even when many vertices are free.

The current explicit limits are:

| Input or audit | Limit |
| --- | --- |
| Source mesh | 4096 vertices, 8192 stored edges, 4096 faces |
| Triangulated graph | 16384 unique edges; source validation also bounds derived triangles |
| Selected vertices | 1–4096 distinct live vertices, all incident to faces |
| Free vertices | At most 512, after eliminating pins, handles and surrounding vertices |
| Handle groups | 1–256 disjoint nonempty groups |
| Iterations | 1–256 local/global steps; exhaustion rejects atomically |
| Relative tolerance | Finite `1e-7` through `1e-2` |
| Handle matrices | Finite entries, maximum absolute entry at most `1e4`, positive determinant greater than `max_entry³ × 1e-10` |
| Anchor spread | At least one anchor triangle with altitude/base ratio greater than `1e-8` |
| Local rotation | Normalized quaternion eigengap greater than `1e-12` |
| Global solve | Cholesky squared pivots above `1e-10`, maximum/minimum ratio at most `1e8`; normalized equation residual at most `1e-9` |
| Surface features | Source, desired and represented edge lengths/triangle altitudes greater than active extent × `1e-10` |
| f32 representation | Error at most local feature × `2e-6`; absolute coordinates at most local feature × `1e8` |
| Affine center/offset controls | Absolute values at most the smallest incident handle feature × `1e8` |

The extent is the maximum distance from the first active source vertex to any
vertex in the touched components. Very different scales or widely separated
components can therefore reject conditioning checks; solve them separately.
Affected faces must be hole-free triangles or quads with an explicit diagonal.
Ordinary quads and larger affected polygons must be converted before deformation.
Large rigid rotations are allowed; there is no comparison against original
world-space triangle normals. The complete final mesh passes standard topology,
quad-fold, field and spatial intersection validation, including contacts with
untouched components. No collision avoidance is incorporated into the solve.
If the fitted result fails validation, the operation fails without changing the
source. Reflected/singular handles and collapsed features reject. Hard-handle
motions larger than the local feature × `1e-10` that disappear under f32
quantization also reject.

`Report` contains the iteration count, convergence flag, initial and solved energy,
maximum last free-vertex displacement, global linear residual and nonlinear
stationarity residual. Displacement and residuals are divided by the active
extent; residuals are also divided by vertex degree. Convergence requires both
the last displacement and the nonlinear stationary residual to meet `tolerance`,
plus the independent `1e-9` linear residual audit. Reports are returned only for
converged, validated candidates. `represented_energy` and
`represented_stationarity_residual` recompute the objective after f32 conversion;
the latter must remain within `tolerance + 2e-6`. Energies are in squared world
units. Reports describe CPU planning; they are not executor receipts or global
optimality certificates. ARAP is a bounded local optimization and can reject a
valid desired shape when its iteration budget is exhausted.

Named face output `faces` contains faces incident to the selected vertices.
Vertex outputs are `selected`, `moved`, `pinned`, `handles` and
`fixed_surrounding`; each is deduplicated and ordered by current vertex ID.
Unchanged IDs and attributes do not make these references portable across
document revisions.

The focused CPU/reference test is:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-model --test arap_deform
```

It includes rigid-motion and change-of-frame expectations, an independent planar
fan energy oracle, a bent segmented three-dimensional finger cage, hard pins and
surrounding vertices, field retention, deterministic replay and rejection cases.
GPU execution requires a separate test with an actual adapter; CPU planning and
reference evaluation alone provide no GPU execution evidence.
