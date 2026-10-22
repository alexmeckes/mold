# Variable-thickness shells

`variable_shell` replaces complete open sheet components with closed, oriented
triangle shells. Each selected vertex gets a thickness equal to positive base
`thickness` times its positive weight; omitted weights are `1`. Choose `inward`,
`outward`, or `centered` placement explicitly. Flat polygons, faceted sheets,
logical polygons with named holes, and explicit bounded warped quads are supported
when the completed shell passes the geometry audits. Optimization is paused.

Discover the schemas and semantic contract using `describe_operation` or `schema`.
The [agent guide](agent-guide.md) explains direct IDs, named selections, and
count-checked program targets. IDs are revision scoped u64 values; clients must
handle them losslessly. The three interfaces are intentionally different:

For direct Rust use, `selected_faces` and `selected_vertex` below are already
resolved against the current mesh:

```rust
use mesh_model::Operation;
use mesh_model::variable_shell::{ShellPlacement, VariableShellParams, VertexThicknessWeight};

let operation = Operation::VariableShell {
    faces: selected_faces,
    params: VariableShellParams {
        thickness: 0.1,
        placement: ShellPlacement::Centered,
        weights: vec![VertexThicknessWeight { vertex: selected_vertex, weight: 1.5 }],
    },
};
```

Document selection operations accept `thickness`, `placement`, and `weights`
groups shaped as `{"selection":"name","weight":2}`. Each named group must resolve
to a nonempty vertex selection. Programs use
`{"kind":"variable_shell","thickness":0.1,"placement":"inward","weights":[]}`;
each optional group has a count-checked vertex `target` and a scalar `weight`.
Base thickness and group weights can reference bounded parameters. Group targets
resolve again on every regeneration. Groups may not overlap, even if their weights
match, and may not include vertices outside the selected sheets.

## Placement and sampling

Normals are the normalized sum of oriented source triangle area vectors incident
to each vertex. The source's deterministic triangulation supplies these triangles;
an explicit quad retains its stored diagonal. Normal sums must be sufficiently
conditioned and point strictly into the positive hemisphere of every incident
triangle normal. This rejects cancelling folds and tangential offset directions.

If source position is `p`, normal is `n`, and sampled thickness is `t`, positions
are:

| Placement | Front | Back |
| --- | --- | --- |
| `inward` | `p` | `p - t*n` |
| `outward` | `p + t*n` | `p` |
| `centered` | `p + 0.5*t*n` | `p - 0.5*t*n` |

Thickness is the Euclidean separation of the paired sample vertices, within the
published rounding bound. It is not a promise of constant normal distance,
minimum clearance, or exact physical thickness between those vertices. On a
faceted sheet, area weighting and the source diagonal affect sampled normals.
No new samples are inserted and no general modifier stack is introduced.

Both skins always publish the source's existing deterministic triangles, even
when a uniform flat input could remain a polygon. This fixed policy supports
nonuniform offsets of holed and nontriangular faces without publishing warped
ordinary polygons or choosing a new diagonal. Source holes remain open apertures,
with a rim around every inner boundary. The new triangles no longer carry
per-face hole descriptors; named hole outputs retain their boundary meaning.

Each boundary edge generates two rim triangles using the fixed diagonal of
`[front(b), front(a), back(a), back(b)]`. No alternative diagonal is retried.
All resulting triangles must retain orientation and nonzero altitude after f32
representation. The operation rejects a result that would need a different
sampling or diagonal to become valid.

## Fields, topology and outputs

Every skin triangle copies its source corner UV0, optional UV1 and optional RGBA
samples exactly. The back reverses corner order and winding. Skins retain source
material and flat/smooth shading. This retains discontinuities between charts
without blending values. Rims use their boundary-owning source material and flat
shading. Each edge owns a new physical UV0 chart: horizontal distance is the
original edge length, vertical distance is each endpoint's sampled thickness.
UV1 uses that chart only if the owning source face has UV1. Rim colors repeat the
owning source edge endpoint colors across thickness.

Original skin boundary seam and crease values survive on both skins; generated
triangulation diagonals start with seam `false` and crease `0`. Every edge incident
to a rim triangle is a seam, including rim diagonals. A source crease on a skin
boundary is retained; other fresh rim edges have crease `0`. Unrelated components
retain their positions, faces, channels and edge policies. Front vertices retain
the source IDs; both skins receive new face IDs.

| Named output | Meaning |
| --- | --- |
| `front`, `back`, `rim`, `faces` | Triangle faces on each skin, all boundary walls, and their union |
| `source.<index>.front`, `.back`, `.rim`, `.faces` | Descendants of one selected source face, ordered by ascending source FaceId |
| `vertices.front`, `vertices.back` | Corresponding skin vertices in source vertex ID order |
| `hole.<name>.rim` | Rim triangles around source holes bearing this name |
| `edges.hole.<name>.front`, `.back` | Front/back boundary edges of source holes bearing this name |

Source-index roles are revision scoped; regenerate semantic dependencies rather
than persisting indices against edited selections. Every generated face records
exactly one originating source face in provenance. Hole roles aggregate matching
names across the selected faces.

Selected faces must form complete, consistently oriented, edge-manifold
components, each with an open boundary. Boundary loops cannot branch and vertex
fans must be connected. Closed source components, partial component selections,
zero/negative/nonfinite weights, duplicate weight IDs, and overlapping semantic
weight groups are rejected. Closed oriented edge incidence is checked on the
completed shell. The entire source and candidate receive structural,
triangulation and exact represented-triangle contact validation, including
contacts with unrelated components. Rejections publish no candidate.

## Numerical and resource bounds

Resource preflight precedes expensive source triangulation/contact validation:
source meshes allow at most 4,096 faces, 16,384 vertices, 32,768 edges and 16,384
derived triangles. Select 1–1,024 distinct faces. Direct weights allow at most
16,384 entries; document/program forms allow at most 256 groups and 16,384 total
weighted vertices. Rings retain the standard bounds of 3–64 corners per ring,
at most 16 holes, and 1,024 total corners per face. Preflight limits the candidate
to 32,768 faces, 32,768 vertices, and 98,304 face-edge incidences.

Construction uses f64 before f32 publication. Each moving vertex uses the minimum
of its sampled thickness, incident source triangle altitudes, and incident final
skin/rim triangle altitudes as its local feature. Original world coordinates,
base thickness and effective sampled thickness must be at most `1e8` times that
feature. Target rounding error per coordinate must be at most `2e-6` times that
feature. Both original operands and targets are checked, so cancellation cannot
hide a badly conditioned construction. Normal accumulation reserves a `1e-6`
relative numerical budget, with a minimum resultant/total-area ratio of `1e-8`.

Every paired sample must remain distinct, and every moved sample must resolve its
motion in f32. Thickness residual is bounded by `8e-6` times its local feature.
Skin normals must preserve positive cosine above `1e-8` with the original source
triangle. Every represented skin and rim triangle must also preserve positive
cosine above `1e-8` with its f64 construction and retain altitude within `1e-4`
relative error. Full topology and spatial validation remains authoritative.

Topology planning and validation run on CPU; the configured executor evaluates
explicit construction recipes. GPU execution does not silently fall back to CPU.
Use normal [transaction and native persistence rules](modeling-foundation.md).

## Editable example and focused checks

The [JSONL example](examples/variable-shell.jsonl) creates a plane and thickens its
right-hand vertices more than its left-hand vertices using a separate exact-two
vertex query. Changing both the base thickness and weight regenerates the shell
and re-resolves the weight targets. Run from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/variable-shell.jsonl
CARGO_PROFILE_RELEASE_LTO=off cargo test --release --locked -p mesh-model --test variable_shell
```

Every example response should report `ok:true`. The model tests use the explicit
CPU reference executor and independent analytic positions, volumes, aperture and
thickness checks; their success does not establish GPU validation.
