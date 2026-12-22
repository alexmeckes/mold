# Shaped openings and matching panel seats

This milestone adds topology-preserving offsets for concave profiles with holes,
polygonal opening rims, and a shared-outline constructor for a recessed seat,
cover and optional gasket. The three edits are exposed through Rust, JSONL, semantic
selections and parameterized programs. An explicit append-profile constructor
lets a program build several independent profiles in one document. Optimization
remains paused: the CPU plans topology and audits construction, the configured
executor materializes recipes,
and validation runs before publication.

## Modeling contracts

- [Concave profile offsets](concave-profile-offsets.md) move the outer outline
  and named holes with straight miter corners. Positive distance expands material;
  negative distance contracts it. Boundary counts and correspondence remain
  unchanged. Collapses, splits, hole mergers and unresolved precision reject.
- [Shaped opening rims](shaped-opening-rims.md) finish a named polygonal aperture
  in a prismatic cap. Sampled circles, slots and concave ports are supported within
  the operation's bounds. A cap may contain several holes; sequential edits can
  finish them independently. Corners are explicit miters, not spherical blends.
- [Panel seats](panel-seats.md) derive a stepped annular support, inset cover and
  optional gasket from one simple concave outline. Gap, recess depth, lip width,
  outer wall width and component thicknesses are explicit. Named outputs expose
  `seat`, `lip`, `cover`, `gasket` and the complete set of generated faces.

[Append profiles](append-profiles.md) creates a fresh profile alongside existing
geometry, preserving existing IDs and channels and rejecting intersections. It
is a raw operation/program constructor and does not require a selected face.

These are new operations. The existing convex `profile_offset` and rectangular
`opening_rim` contracts remain available with their original behavior.

## Matching parts and assembly

The panel-seat constructor consumes one isolated XY outline. It places the seat,
cover and gasket in separate authoring locations along Z so whole-document
intersection validation can run on each edit. Assembly pivots remove those offsets
and restore the intended support contact. A seat is a separate closed component;
the constructor does not automatically cut or Boolean-union an existing housing.

The cover gap is a planar miter offset, and component thicknesses follow the profile
normal. This operation does not fit curved target surfaces; use `fitted_panel` for
that contract. No compression, collision-free removal motion, or physical gasket
behavior is implied by the assembled contact.

## Equipment enclosure workflow

The acceptance fixture (`artifacts/shaped-openings-panel-seats/README.md`, archived) builds
a housing with a concave access opening and three rounded slot vents, a matching
cover/seat/gasket, a separately offset concave trim ring with a hole, and four
instanced fasteners. Changing parameters rebuilds the mesh and a corresponding
assembly manifest places the parts at the updated housing depth.

Acceptance checks the actual GPU and reference paths, boundary-line distances,
component volumes, support heights, rim sections, open bores, attributes, atomic
rejection, undo/redo, native continuation and exported game-engine geometry.
See the verification record (`artifacts/shaped-openings-panel-seats/verification.md`, archived)
for measured results and limitations.
