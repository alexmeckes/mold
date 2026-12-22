# Editing and detailing finished game assets

These tools extend the owned mesh stack for refining curved covers and nonconvex
housings. They use host topology/projection planning, GPU position/UV0 materialization,
and full output validation. Optimization remains paused.

## Local convex and concave bevels

`prismatic_bevel` accepts 1–32 edges with disjoint endpoints. It trims convex
corners and fills concave corners in nonconvex parts, including the longitudinal
corners of an extruded opening. Each endpoint must have three incident faces,
with matching cross-sections and a perpendicular planar end cap. Caps may have
named holes. This is not a general opening-rim bevel or a connected corner blend.

Width is tangent travel, not radius. The selected neighborhoods must have no
protected seams or creases; overlapping edits, unsupported angles and excessive
width reject atomically. Existing convex `local_bevel` and `bevel_profile` retain
their prior contracts. See the full [prismatic bevel contract](curved-hard-surface.md#bounded-bevels-on-nonconvex-prismatic-neighborhoods)
and [executable cuff example](examples/prismatic-bevel.jsonl).

Retained faces transfer their own corner channels. New multi-parent bevel strips
require compatible constant optional UV1/color values on their side parents;
conflicting charts reject. Authoring final cuff UV1 after beveling is supported
and is used in the forearm example.

## Curved quad support editing

`curved_loop_cut_reprofile` cuts a bounded strip using actual source-edge
interpolation and creates explicitly triangulated child quads. Its name is
intentional: new child diagonals can change the represented interior surface.
It does not promise exact preservation of a mathematical smooth patch or the
original triangle surface. UV0/UV1/colors follow source edge weights, and split
seam/crease policies survive. Repeated cuts create support loops.

`curved_edge_slide` moves selected vertices along explicit neighboring rails.
Semantic/program versions resolve each rail from a direction and alignment
threshold. Corner attributes and existing diagonals stay fixed; geometry and UV
stretch can change. Both tools enforce bounded folds, orientation and global
intersection validation. See [quad editing](quad-and-hard-surface-modeling.md).

## Reprojected surface attachments

`surface_attach` makes rigid attributed copies from 1–16 explicit sample origins
onto an independently selected target surface. Replaying a parameterized program
recomputes hits and frames. Directional or nearest projection, normal policy,
source anchor, tangent direction, maximum distance and normal offset are explicit.

The read API `inspect_surface_attachments` reports actual triangle contacts,
barycentrics, normals, ambiguity and offset anchors. Source components remain
separate topology. Existing exact intersection checks reject touching as well
as penetration, so an appropriate positive clearance is required. Anchor contact
is not a guarantee that an entire curved mounting footprint conforms. See the
[attachment contract](surface-attachments.md).

## Robot forearm acceptance

The reproducible workflow (`artifacts/finished-asset-editing/README.md`, archived) combines
a twisted cover, reprofiled support cuts and slide, a recessed access panel,
profiled shell rims, concave rounded cuff openings and six reprojected fasteners.
A cuff is reused as two assembly instances. Authoring meshes are separate;
assembled components are not Boolean-unioned.

All operations are available through Rust, JSONL, semantic selection edits and
parameterized programs. New native capabilities are `surface_attachments_v1`,
`prismatic_bevel_v1` and `curved_quad_editing_v1`. Loading older content upgrades
only after checking current content, history and retained request receipts for
operations requiring the absent capability. Unsupported edits leave the document
unchanged; ordinary undo/redo and native save/reopen apply.
