# Local quad pole relocation

`quad_pole_relocate` moves one selected valence-three/valence-five pair by
rotating an explicitly selected shared quad diagonal. It supports a bounded
one-step motif: the old diagonal's endpoints must have valences five and four;
the chosen new diagonal's endpoints must have valences three and four. The old
poles become regular, and the other two vertices become the new three/five pair.
This changes connectivity while keeping every vertex position and the two-quad
patch's outer boundary exact. It can move a pinching pole away from an authored
silhouette or bend when that motif is present; it does not choose a destination.

Discover the complete input with
`{"command":"describe_operation","operation":"quad_pole_relocate"}`.
Direct operations take `edge`, `rotation` (1 or 2, using the same oriented
hexagon convention as `quad_rotate_edge`), and `max_distance`. Selection edits
consume exactly one named edge. Program edits require an exactly-one-edge
count-checked target and accept a scalar `max_distance`.

All four affected vertices require interior, consistently oriented manifold
quad stars. Seams and creases anywhere in these stars reject. The two edited
faces must share material, shading and continuous vertex corner channels.
Outside faces, vertex fields and boundary edge fields remain exact. New quads
retain source corner samples with deterministic valid represented diagonals.
Folds, straight corners, diagonal collisions and incompatible fields reject.

`max_distance` must be finite in `(0, 1e6]`. A conservative, bidirectional audit
bounds the represented source and candidate triangle surfaces. The audit uses
exact rational predicates and fixed subdivision/work budgets; an uncertifiable
bound rejects atomically. This bounds the polygon surface, not a subdivision
limit surface. GPU execution uses ordinary explicit recipes; planning and this
audit run on the CPU.

Outputs are `patch` (also `faces`), `vertices.pole_3`, `vertices.pole_5`,
`vertices.previous_poles` (old three/five vertices, now regular), and
`edges.relocated` (also `edges.rotated`). Resolve these roles after publication;
references to the removed diagonal are stale. Native recovery requires
`quad_pole_relocate_v1` across programs, history and replay receipts.

The [runnable example](examples/pole-relocate.jsonl) imports a
[collared quartet fixture](examples/pole-relocate-source.obj), selects one edge
with geometric bounds, moves the pair and regenerates its scalar distance bound:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/pole-relocate.jsonl
```

The fixture uses a horizontal pole quartet, one regular surrounding collar,
and an authored rim point at `[-0.15,1,0]` to keep both diagonal layouts strictly
convex. An isolated square quartet without this collar has no supported fully
interior relocation motif. The example keeps every request revision explicit.
