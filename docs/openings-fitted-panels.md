# Openings and fitted game panels

This milestone adds complete rectangular opening rims, fitted curved panels, and
explicit generated-chart policies for editing attributed bevels. All modeling
operations are exposed through Rust, JSONL, semantic selections and parameterized
programs. Optimization remains paused: topology/projection and attribute planning
run on the CPU, configured GPU recipes materialize output, and validation precedes
publication.

## Contracts

- [Opening rims](opening-rims.md): round or chamfer an entire rectangular named
  aperture on an aligned rectangular prismatic housing, including shared mitered
  corners. The bore below the rim stays open. Arbitrary shaped ports, spherical
  corner blends and subdivided bore neighborhoods are outside this contract.
- [Fitted panels](fitted-panels.md): project a complete open source sheet onto a
  separate selected target, produce two skins with boundary walls, and check all
  represented panel triangles. `clearance` sets sampled normal offsets;
  `minimum_separation` separately requires a conservative triangle-distance bound.
  Read-only inspection exposes contacts, offsets and bounds before committing.
- [Finishing attributes](finishing-attributes.md): explicit `generated_charts`
  policy for prismatic/profile bevels preserves each retained face's own chart,
  creates UV1 charts for new strips and uses one documented source chart for
  colors. Omitted policy retains legacy behavior. No blending of unrelated UV
  charts is inferred.

Fitted geometry follows the sampled target mesh, not an underlying mathematical
smooth surface. Minimum separation covers selected target triangles; whole-document
intersection validation also checks unselected geometry. Thickness is a distance
along the sampled target normals, not a guarantee of uniform continuous thickness.
Unsupported topology, precision, folds, insufficient gaps and incompatible channel
presence reject atomically.

## Cosmetic receiver workflow

The acceptance fixture (`artifacts/openings-fitted-panels/README.md`, archived) constructs a
fictional sci-fi receiver with a complete rounded rectangular port, a removable
curved side panel, a fitted grip pad, four projected fasteners and an attributed
rounded rail. It is a game prop in arbitrary model units with no working mechanism.
Independent authoring spaces keep modeling validation separate from intentional
assembly overlaps. Parts remain separate components; assembly does not Boolean-union
them.

Parameter replay changes body length/depth, rim width and panel clearance. Acceptance
checks GPU/reference meshes under the existing tolerance, panel/target distances,
channel preservation, open port, atomic failure, undo/redo, native continuation,
exported corner associations and engine import. See the verification record (`artifacts/openings-fitted-panels/verification.md`, archived)
for measured results and artifact provenance.
