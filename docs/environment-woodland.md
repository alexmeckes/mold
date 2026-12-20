# Woodland modeling workflow

The [recipe](../scripts/environment_woodland.py) extends the existing baseline
[L-house](environment-building-shell.md) with five reusable vegetation parts:
a joined Y branch network, capped root flare, rounded leaf, pointed grass blade
and joined frond. Seventeen source parts become 40 instances in 34 native steps.
The vegetation view omits the house and terrain and shifts plant placements for
inspection; it does not edit source meshes.

[Frozen controls](examples/woodland/controls.json) define baseline and changed
branch angles/radii, root buttresses, leaf widths/camber/twist and frond arrangement.
Both cases retain the same house controls and authored plant placement policy.
The tree's trunk and root flare have matching collar plane/radius and intentional
capped contact. Eight leaves anchor at the two actual branch terminal cap centers.
Three fronds form a fern; five clumps each reuse three grass blades.

```sh
python3 scripts/verify_woodland.py --mode both --out artifacts/local/my-woodland
```

Independent checks validate connected branch topology, authored station rings,
strip correspondence, cap areas/normals and a shared three-port junction core;
root-flare rings, volume, cap areas and UV seams; complete leaf/frond authored point
sets, UV charts and connected open-disk topology; and actual leaf/collar attachment.
The house retains its previous roof/foundation/opening/stair gates and must remain
exactly unchanged across the vegetation edit, after checking the uniform fresh-ID
allocation offset produced by program replacement. Vertex/face/edge connectivity,
attributes and placements compare exactly; IDs remain revision-scoped. Position and UV matching tolerance
is 0.0002. Root area/volume tolerances are 0.0002; the retained building checks keep
their existing tolerances. No bound is fitted to a resulting mesh.

Assembly frames use the existing f32 API. Exact nearest-even checks compare every
resolved frame component to its untouched authored f64 value; translation and
attachment geometry must also meet the original position tolerance. Authored
rotations satisfy 1e-12 orthogonality; represented rotations retain the engine
Frame contract of 1e-5. These are distinct checks, not an exact f64 frame promise.

The driver freezes source/configuration and executable hashes before requests,
then checks preview/commit/replay, regeneration, live undo/redo, current-state
checkpoint/reopening and retired request rejection. CPU and actual GPU sessions
must produce identical source meshes, IDs, resolved assemblies and full/vegetation
GLBs. Native checkpoints store document content; assembly manifests are external.

These are separate editable scene assets. Root bottoms are deliberately embedded
0.08 m below the sampled center-ground height; root geometry does not conform to
terrain. Foliage is anchored at sampled ground centers. Leaves may meet their stem
or each other in assembly; this is not a global collision-free vegetation system.
No smooth botanical growth, wind animation or packed foliage texture atlas is
implied. Optimization remains paused. Both cases pass on explicit CPU reference and
Apple M5 Pro / Metal with exact meshes, IDs, assemblies and paired GLBs; see
retained verification (`artifacts/vegetation-modeling/verification.md`, archived) for
checks, visual review and the two corrected verifier assumptions.
