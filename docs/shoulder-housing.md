# Editable shoulder housing

The shoulder program (`artifacts/shoulder-primitives/program.json`, archived) combines
variable profile bevels, surface-matched bridging and filling, a three-loop
branch, and quad-preserving shells in a small mechanical assembly. Optimization
is paused. The housing and raised access cover are two separate components;
the cover is displayed above the housing as an exploded part.

The housing starts as one box collar. Its chamfered front rim has width 0.125
on one side and 0.1875 on the other. This bounded convex bevel runs before the
other ports are appended, preserving its global supporting-plane contract. Both
caps are removed, and the open collar is placed along the positive x axis.
Two polygonal ports enter from the upper-left and lower-left. Three authored
junction paths attach all three ports as one quad branch surface. A sampled
surface-matched bridge extends the bevelled collar to a smaller outlet. The
complete connected open housing then receives an outward quad shell.

The exploded cover starts as a quad apron with a square opening. Explicit quad
diagonals retain its represented surface when the opening rim is raised. A
surface-matched fill closes the opening with a raised quad patch, and a separate
inward quad shell gives the complete cover thickness. The lid is a distinct
part; it has no implicit attachment or Boolean union with the housing.

All geometric selections use count-checked queries or named outputs. The
initial collar has four generated bevel quads; the branch adds 12 quads and the
outlet bridge adds eight. `housing_shell` consumes 40 quads. The access cover has
48 apron quads and 16 fill quads; `cover_shell` consumes 64 quads. Generated bands
and patches retain explicit stored diagonals where needed, so the editable
surfaces remain quads. The final assembly has 252 quads, represented by 504
triangles: 92 housing faces and 160 cover faces. Both components are closed and
consistently oriented, with positive signed volume at both tested parameter
settings.

The seven scalar controls are `ledge_narrow`, `ledge_wide`, `junction_height`,
`blend_strength`, `housing_thickness`, `cover_match`, and `cover_thickness`.
Regenerated values (`artifacts/shoulder-primitives/regenerated-values.json`, archived)
exercise every control. The example uses uniform positive thickness within each
part; vertex-group thickness weights remain available through the
[quad shell](quad-shell.md) operation.

Useful continuation roles include `tapered_ledge.bevel_faces`,
`tapered_ledge.profile_band_0`, `shoulder_branch.faces`,
`shoulder_branch.edges.seam.0`, `shoulder_blend.bridge`,
`shoulder_blend.vertices.ring_1`, `matched_cover.fill`,
`matched_cover.vertices.interior`, and each shell's `front`, `back`, and `rim`.
References to source faces removed or replaced by a later shell are historical
step outputs; consume final shell roles when making a new edit. Resolve live
queries and secondary targets again on regeneration, and handle u64 entity IDs
losslessly.

Surface matching derives controls from adjacent represented triangles and
checks the actual sampled boundary angle. Its strength controls and sampling
are explicit; the result does not promise smooth C1/G1 continuity at arbitrary
corners. The assembly permits at most 0.65 radians at the collar bridge and 0.16
radians at the cover. Independent measurements across the two parameter cases
are 0.600–0.612 radians (34.4–35.1 degrees) at the coarse two-span bridge and
0–0.142 radians (0–8.2 degrees) at the cover. The bridge remains visibly faceted;
the separate blend tests verify tighter 0.3-radian bridge and 0.01-radian fill
cases. No operation silently substitutes a different kernel or clamps geometry.

See [variable profile bevel](variable-profile-bevel.md),
[surface matching](surface-blends.md), [branch surface](branch-surface.md)
and [quad shell](quad-shell.md) for exact geometry, field, numerical and resource
contracts. This fixture is geometry and replay evidence, not a production-ready
robot rig or a performance benchmark.
