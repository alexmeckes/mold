# Mechanical modeling verification

Date: October 21, 2026. Branch: `codex/mechanical-modeling`. Baseline: `f063864`.
Optimization remained paused. This milestone makes no GPU scaling or latency claim.

## Implemented scope

- Exact Boolean fragment reconstruction on rejected representations, with the
  original representation retained whenever it passes complete validation.
- Connected coplanar region inset/extrusion, including concave caps and named holes.
- Explicit axial counterbores, countersinks and hollow bosses.
- Complete orthogonal convex trivalent rounded fillet networks, with shared edge
  samples and spherical triangle corner patches.
- Rust/selection/program/JSONL integration; native `mechanical_modeling_v1` guard;
  generated draft 2020-12 input schemas and a semantic catalogue for every operation.

[Contracts and limitations](../../docs/mechanical-modeling.md) specify exact support.
All geometry algorithms remain owned Rust code. Schemars is an API-schema dependency.
GPU execution constructs final recipes; topology/clipping/scratch composition and
validation remain CPU work. There is no implicit backend fallback.

## Recorded GPU acceptance

The final [driver report](verified/report.json) records **111 requests**, two intended
invalid-radius rejections, and no unexpected failures. Adapter: **Apple M5 Pro / Metal**.
Each part was defined, resized from width 10 to 11, rejected an invalid bore radius
without changing published state, undone/redone, saved/reopened, regenerated back to
width 10, and exported as native JSON, OBJ and standalone HTML.

| Final part | Vertices | Logical faces | Triangles | Boundary edges | Euler | Signed volume |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Enclosure | 397 | 421 | 790 | 0 | 2 | 68.7470300824 |
| Lid | 227 | 168 | 458 | 0 | -2 | 31.7830721555 |

Both have one connected component and no detected surface intersections. The driver
checks independent faceted volume formulas, boss/bore heights, the lid lip, through
holes, exterior bounds and named face groups. The fixture dimensions give 0.125 lip
clearance per side. Parts remain separate editable programs, with placement documented.
Permanent CLI tests additionally export/reimport OBJ and recheck closure, Euler and volume.

Visual review used the generated HTML viewer on these final exports. Reviewed the
rounded enclosure and hollow bosses, the lid alignment lip and holes, and the opposite
face's counterbores. Shaded and wireframe captures retain the actual faceted geometry.

- [Enclosure preview](verified/enclosure/isometric.png), [wireframe](verified/enclosure/wireframe.png), [native](verified/enclosure/document.json), [OBJ](verified/enclosure/document.obj), [viewer](verified/enclosure/document.html).
- [Lid preview](verified/lid/isometric.png), [wireframe](verified/lid/wireframe.png), [counterbores](verified/lid/counterbores.png), [native](verified/lid/document.json), [OBJ](verified/lid/document.obj), [viewer](verified/lid/document.html).

## Independent and regression checks

Core tests compare concave/holed region edits and all three mechanical feature volumes
with analytical expectations. Inward extrusion has a separate volume check. Fillet
samples share manifold topology, remain at the prescribed radius, and converge in
volume toward the smooth rounded solid. Metadata/protected-edge and invalid-parameter
cases reject. Actual GPU tests cover region holes, connected fillets and all six tool
axes, comparing output with the reference recipe oracle.

Document tests check regeneration, descendant names, atomic errors, undo/redo and
native reopening. Capability migration tests cover new operations in live history
and retained requests after undo/branch. Two denser curved enclosure programs retained
as rejected artifacts in the previous milestone now pass unchanged as regression fixtures.

The catalogue coverage test deserializes an example for every operation variant.
Python `jsonschema==4.25.1` validated **189 recorded requests and operation examples**,
all eight schema documents, construction programs and deliberately malformed inputs.
[Schema validation log](validation/schema-validation-final.log).

The clean final workspace run passed **302 tests, 0 failed, 1 ignored**. The ignored
test is the pre-existing manual Metal timestamp diagnostic. Strict Clippy, formatting
and the release build pass. Documentation links resolve.
[Workspace log](validation/workspace-final.log) · [Clippy](validation/clippy-final.log) ·
[formatting](validation/fmt-final.log) · [release build](validation/build-final.log).

## Review corrections and retained evidence

Unconditional merging admitted the denser fixtures but regressed an older repeated-cut
mounting bracket. Local merge tests were insufficient to protect subsequent operations.
The final policy retains valid original fragments and permits one exact reconstruction
only on rejection; both representations use the same work budget and full validation.
Protected seam/crease endpoints and authored face origins survive reconstruction.
The old bracket and both denser fixtures pass the targeted regression run.

Review also fixed source-name transfer across composed mechanical features and region
inset, bounded fillet selection before corner work, and checked axial placement arithmetic
before f32 conversion. Tool cap UVs use local coordinates for all six axes. A malformed
loft catalogue example was corrected and independently retested; no geometry behavior
changed for that correction.

Earlier attempts and failing logs remain in `attempt-1`, `attempt-2`, `attempt-3` and
`validation`. Attempt 3 passed the new-part driver before the broader Boolean policy
review; `verified` is the final recording. Drivers refuse to overwrite prior evidence.
