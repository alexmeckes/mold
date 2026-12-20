# Cottage environment workflow

This is a small stylized environment built with existing modeling and assembly
APIs: a timber cottage with real door/window apertures, a hinged door in two
placements, pitched roof, chimney, fence, stepping stones, rocks, grass and a
branching tree. Optimization remains paused; no kernel algorithms were changed.

For new work, use the [coupled building workflow](environment-building.md), which
adds dimensional controls, sloped support and native assembly clearance checks.
Those checks found contact between this original door and its jamb in the open
pose; the successor recipe corrects the leaf width and hinge placement. The
original finite doorway probes did not certify leaf-to-jamb clearance. Its recipe
and retained evidence remain unchanged for reproducibility.

The scene contains **43 reusable parts, 156 instances and 4,574 rendered
triangles**. Materials are simple opaque colors. Window panes are blue solid
inserts, canopy foliage is faceted solid clusters, and the ground is a clipped
lofted slab rather than a heightfield. The cottage has no furnished interior.

## Build and inspect

From the workspace root, use the pinned toolchain and a fresh output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_environment_cottage.py --mode both --out artifacts/local/my-cottage
python3 -m http.server 8000 --bind 127.0.0.1 --directory artifacts/local/my-cottage
```

Open `http://127.0.0.1:8000/viewer.html`. Drag to orbit, scroll to zoom and use
**Open door / Close door** to switch between two exported placements. This is
not an animation clip or continuous collision-tested door swing. Use
`--mode reference` for explicit CPU execution; `gpu` requires an actual adapter
and never silently falls back.

`recipe.json` contains the construction program, assembly manifest, material
table and authored checks. Each executor directory contains the editable native
document, GLBs, closed/open manifests, source mesh, viewer and protocol records.
To replay a saved recipe, add `--recipe /absolute/path/to/recipe.json` and choose
a new `--out` directory. This driver has checks specific to the cottage's door,
fence and roof dimensions; revise those expectations explicitly if changing
those dimensions.

The authored recipe modules are:

- [Cottage](../scripts/environment_cottage.py): segmented boxes and wedges, with
  wall components arranged around actual openings and a door pivot at its hinge.
- [Tree](../scripts/environment_tree.py): tapered cubic sweeps, triangulated
  before staging, and three reusable crown shapes. Branches and foliage overlap
  as separate closed meshes; the tree is not a fused botanical surface.
- [Yard](../scripts/environment_set.py): lofted ground, fence pieces, stones,
  rocks and grass. Rails overlap their posts intentionally.

## API and editing

The program uses named outputs and count-checked targets. It constructs unique
parts in disjoint staging slots, then the assembly applies local pivots and rigid
placements. Tree and yard pieces first construct near the origin and move to
their staging slots; the cottage occupies slot zero and therefore constructs
last. This order avoids intersections during intermediate construction.

Use `define_program` or `replace_program` for the `program` field, `assemble`
for the `assembly` field, and `export_assembly_glb` with
`options: {"materials": ...}` for the material table. Discover exact shapes with
`schema` before editing. The program has literal authored dimensions; it does not
yet expose a coupled house-width or tree-species parameter system. Edit its
named steps or regenerate it from the Python recipe. Assembly manifests are
separate assets and must be retained alongside the native document.

The viewer expands the kernel's triangulated source snapshot using resolved
assembly frames. It does not publish a combined mesh. Selection labels identify
instances and parts rather than new document entity IDs. The GLB reuses a mesh
per part and applies the engine's Z-up to Y-up root conversion.

## Acceptance and limits

The retained report (`artifacts/environment-cottage/verification.md`, archived) records
CPU/Metal construction, exact source/assembly/GLB comparison, positive closed
part audits, nine doorway probes, six fence-opening probes, bounded tree-edge
versus roof-plane checks, request replay and native reopening. Export checks
cover GLB structure, named instance presence and mesh reuse; they are not a
Khronos-validator or game-engine import certification. The preview was visually
reviewed separately.

This demonstrates environment **asset composition**, not terrain generation,
automatic vegetation scattering, wind, lighting/baking, physics or world
streaming. Inter-instance overlaps are allowed by the assembly API. The focused
doorway and roof probes do not certify all scene contacts. No new performance or
large-world precision claim follows from this scene.

The main gaps exposed were authoring convenience: staged-source management,
coupled building dimensions, species/branch recipes and placement clearance
tools. The existing primitive set was sufficient for this bounded scene.
