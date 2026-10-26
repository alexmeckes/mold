# Concave profile offsets

`ProfileOffsetMiter { face, distance }` / JSONL `profile_offset_miter` moves one
isolated ordinary XY profile face at z=0 using straight miter intersections. It
accepts a simple CCW concave outline with up to 16 named CW holes, with 3..64
corners per boundary. Positive distance expands material: the outline grows and
holes shrink. Negative distance shrinks material. The original face/vertex/edge
IDs, hole names and order, materials, shading, edge attributes and corner
UV/color data survive. UVs retain their authored coordinates as geometry moves.
The `faces` output names the original face.

The construction preserves the number and order of every boundary corner.
Collinear or nearly parallel corners (absolute unit-normal determinant below
1e-8) are unsupported, including for zero distance. Edge collapse/reversal,
corner reversal, self-intersection, splitting, disappearing holes, hole mergers
and contact with the outline reject the entire operation. No repair, bevel/round
join, trimming, resampling, union or topology change is performed. Reconstruction
requires finite f32 positions with error at most 2e-6 times the smaller of the
requested nonzero distance and minimum source edge length; nonzero distance also
requires absolute coordinates within 1e8 times that distance.

Exact rational quadratic Bernstein bounds check the entire linear motion from
source to rounded output. Disjoint swept coordinate bounds skip distant pairs;
remaining nonadjacent edge pairs must be separable on every audited interval.
An unresolved interval after 24 subdivisions or 4096 visits per pair rejects
conservatively. This can reject close or collinear motion even when an alternate
algorithm could accept it. Rounded output also undergoes exact represented-f32
boundary checks. Planning is bounded host work; published positions use GPU
literal recipes and full mesh validation before atomic document publication.
A failed program replay preserves revision, mesh, history and request receipts;
its provisional IDs remain reserved under the standard monotonic allocator contract.

Legacy `ProfileOffset` / `profile_offset` retains its original isolated strictly
convex, no-hole contract. The new operation is separately discoverable in raw,
selection and construction-program schemas and requires native capability
`concave_profile_offsets_v1`, including active programs, history and abandoned
request receipts. Clean older documents upgrade automatically.

The reusable pure Rust helper is
`mesh_model::offset_profile_loops(&[Vec<[f32; 2]>], distance)`. It uses the same
orientation, rejection and precision contract and preserves loop/corner order.
It allocates no mesh IDs. Callers must separately enforce application-specific
bounds, names, attributes and final mesh validation.

The executable construction program is
[`offset-program.json`](../artifacts/concave-offsets/offset-program.json). It
builds an L outline with a named rectangular bore, offsets both boundaries and
extrudes the resulting profile. Changing `distance` to 1 must fail atomically
because the bore collapses.

For new join choices and bounded topology changes, see
[joined planar offsets and trim bands](planar-offset-modeling.md). The
`profile_offset_miter` identity-preserving contract above remains unchanged.
