# Editable robot elbow housing

The construction program (`artifacts/elbow-primitives/program.json`, archived) combines
four modeling primitives in one connected armor housing. It uses semantic queries,
count-checked secondary targets and named outputs throughout; generated IDs are
never authored into the program. Optimization is paused.

1. Shear a box and author UV1/colors. Apply an [angled stepped bevel](angled-profile-bevel.md)
   to its top rim while the source still has a convex trivalent neighborhood.
2. Open and subdivide the top boundary, lift one corner and create a
   [nonplanar quad cover](nonplanar-quad-fill.md). Its boundary stays attached.
3. Open the lower boundary and [loft through two guide sections](attached-loft.md)
   to a narrower wrist loop. Endpoint vertices are reused, then the temporary
   wrist cap is removed.
4. Publish the existing triangulation and apply a [variable shell](variable-shell.md)
   to the whole open component. Centered placement reinforces the cover center
   and wrist boundary with separate semantic vertex groups.

Four parameters control bevel width, cover bulge, guide width and wall thickness.
The stored default uses thickness 0.12 with cover weight 1.2 and wrist weight 1.5;
the regeneration case uses thickness 0.13. Dimensions are kernel units. The
profile spacing and thickness were chosen within the unchanged final-feature
precision bounds. Very thin walls or small ledges can reject at these world
coordinates; the operation never silently clamps them.

The final shell has 154 vertices and 304 triangles, one connected component,
closed opposite edge incidence and Euler characteristic 2. The shell explicitly
triangulates its skins. Before shelling, the loft has 48 attached quads and the
spatial cover has four quads. UV0, UV1, colors, material and shading survive through
the documented operation policies. The exported asset includes the cavity and
its wrist rim as shared topology.

## Reproduce and inspect

From the repository root, build with the pinned toolchain, then choose a fresh
ignored output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/elbow-primitives/verify.py --out artifacts/local/elbow-acceptance
```

The driver defaults to both explicit CPU reference execution and actual GPU
execution. GPU initialization failure is a failure, never a fallback. Use
`--reference-only` for diagnostic CPU checks. Avoid rebuilding the executable
during a run: the driver freezes and rechecks binary, program and driver hashes.
Use `--binary PATH` to supply a frozen executable copy.

The retained report (`artifacts/elbow-primitives/verified/report.json`, archived) records
independent profile-plane, Coons, cubic guide, sampled normal/thickness, attributed
skin, topology and export checks. Eighteen full attributed mesh snapshots per
backend cover source/result stages and both parameter cases. Preview isolation,
request replay, actual geometric rejection during program replacement, rollback,
undo/redo, native reopening and continued regeneration are also checked.

The GPU viewer (`artifacts/elbow-primitives/verified/gpu/viewer.html`, archived),
GLB (`artifacts/elbow-primitives/verified/gpu/elbow.glb`, archived) and
native editable checkpoint (`artifacts/elbow-primitives/verified/gpu/document.json`, archived)
are the default model. Run the driver to create fresh alternatives. Full workspace
and schema checks are linked from the evidence guide (`artifacts/elbow-primitives/README.md`, archived).
This is bounded modeling correctness evidence; it establishes neither GPU speedup
nor additional native Blender parity.
