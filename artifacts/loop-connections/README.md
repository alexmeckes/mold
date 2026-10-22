# Editable intake and cylindrical grille acceptance fixture

`program.json` constructs one connected open panel/intake duct and a separate
upstream protective grille using all four loop-connection primitives. Optimization
is paused. This is bounded geometry, attribute and transaction verification;
it makes no performance claim.

The size-four front panel is inset to establish a two-by-two aperture outline.
`offset_internal_edge_loop` splits the explicitly selected surrounding collar at a
physical distance of 0.25. The panel's center is deleted, leaving an actual opening.
Its aperture boundary extrudes to Z=1, where `resample_boundary` increases the
four-edge mouth to eight edges while pinning all four original corners. The fixed
opposite loop remains attached to the panel. A second eight-edge socket starts at
Z=5 and extends to its open outlet at Z=5.5. `curved_bridge` connects those existing
mouths with four explicit cubic sampling intervals. Both loops are anchored at
X=Y=-1; generated rings follow the declared cubic centerline and bulge envelope.

This panel and duct form one connected open annulus. Its boundaries are the four
outer panel edges and eight outlet edges. It has 60 vertices, 120 edges, 60 faces
and Euler characteristic zero. The two-by-two intake opening has no center face;
the remaining planar panel area is 12. It is a surface model, with no claim of
solid wall thickness or enclosed volume for the panel/duct.

The protective grille begins as the eight lateral quads of a regular octagonal
cylinder of radius 1.5, spanning Z=-1.25..-0.25. `surface_wireframe` creates one
radial aperture per facet with width 0.25 and face-normal thickness 0.25. The grille
is a separate closed component with a 0.25 axial gap to the panel. Its 96 vertices,
224 edges and 112 quad faces give Euler characteristic -16: genus nine accounts
for eight facet apertures plus the central axial bore. It does not claim attachment
or a Boolean union with the panel.

| Control | Default | Regenerated |
| --- | ---: | ---: |
| Internal support distance | 0.25 | 0.375 |
| Cubic control X coordinates | 0.5 | 0.75 |
| Bridge bulge scale | 1 | 1.125 |
| Grille width | 0.25 | 0.3125 |

Grille thickness remains 0.25. The cubic path has endpoints [0,0,1] and [0,0,5]
and controls [bend,0,2], [bend,0,4]. Its center at sample `t` is
`[3*bend*t*(1-t), 0, 1+3*t+3*t²-2*t³]`; each matched square profile scales by
`1+(bulge-1)*sin(π*t)`. Three generated eight-vertex rings occur at t=0.25, 0.5
and 0.75. Parameters are bounded, but individual operations can reject unsupported
combinations within those parameter bounds.

UV1 and uniform per-part colors are authored before the new operations, so the
fixture exercises transfer through offsets, resampling, bridging and grille
construction. The resulting 172 faces carry UV0, independent UV1 and colors.
Every dependency uses named outputs or count-checked semantic targets; no generated
numeric entity ID is used as a program input.

Run the standard-library driver against a current pinned-toolchain release build:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/loop-connections/verify.py --out artifacts/local/my-loop-connections-check
```

`--out` must be new; existing evidence is never overwritten. `--reference-only`
performs CPU debugging and makes no GPU coverage claim. Normal execution runs
explicit reference and actual GPU without fallback, records the actual adapter,
and requires complete attributed meshes to match exactly between executors.

Independent checks cover all intake and grille vertex positions, cubic center and
bulge samples, original resampling pins and uniform boundary edge lengths, physical
support distance, unchanged panel area, every face's UV0/UV1 chart expectations and uniform colors, source-rail
support samples, source-facet grille samples, closed grille incidence and analytic volume, eight real grille apertures, thickness,
component Euler characteristics and the physical gap. Transaction checks cover
private preview, exact request replay, stale revisions, regenerated geometry, four
atomic parameter failures, a secondary pin-target count failure, undo/redo,
native save/load and attributed-graph continuation. The driver exports native
state, attributed GLB, standalone viewer, snapshots, full protocol log and a report
under the requested output directory. Native state must remain below the supported
64 MiB load limit.

The retained [verification record](verification.md) describes review, results and
limits. Its [workflow report](verified/report.json) and
[Metal viewer](verified/gpu/viewer.html) capture this milestone; use a fresh local
output directory for subsequent runs.
