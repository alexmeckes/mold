# Exact protected attribute preservation

`inspect_attribute_preservation` is an ordinary-session read-only CPU diagnostic.
It compares an explicit immutable `reference` PolyMesh with either the current
ordinary document, a retained prepared mesh selected by `token`, or an explicitly
supplied immutable `candidate` PolyMesh:

```json
{"command":"inspect_attribute_preservation","expected_revision":1,"reference":{"vertices":{},"edges":{},"faces":{},"next_id":1},"options":{"hotspot_limit":16}}
```

The empty reference above illustrates the envelope only; use the nonempty exact
`mesh` returned by `get_mesh` as a real baseline. Discover complete input and
report types with `describe_command` and `schema`. `capabilities.attribute_preservation`
records the execution boundary. All candidate routes require the current ordinary
revision; active precise and asset sessions reject this command. No capability,
model edit, history entry, automatic optimization or publication is introduced.
The response declares `executor: cpu_diagnostic`, `read_only: true`,
`published: false` and `candidate_scope: prepared`, `provided` or `current_document`. A prepared request
echoes its `token` and checks its base revision as well as `expected_revision`.
`candidate` and `token` are mutually exclusive; unknown/stale tokens reject.

The comparison uses persistent numeric vertex IDs as correspondence. It does not
register meshes spatially or match unrelated imported IDs. Numeric face and edge
IDs can change. Keep full u64 values losslessly and supply meshes from the same
identity domain. Attributes compare represented binary32 bit patterns, including
signed zero; this diagnostic does not round coordinates or relax a guard.

Protected source edges are boundaries, seams, positive creases and edges whose
incident corner/material/shading classes differ. Their endpoints, and vertices
with multiple distinct incident corner classes, are protected source vertices.
The audit checks their positions and distinct UV0, optional UV1/RGBA, material
and shading classes. It also checks protected edge segments, seam/crease metadata
and distinct incident edge-side classes. Incident multiplicity can change. The
set of face channel-availability combinations and material/shading labels must
remain exact. An absent optional channel is allowed; inventing or dropping one
changes the availability set. Unprotected interior geometry can change.

`report.passed` is true only when all checks pass. Counts cover the complete
protected domain. `total_failures` counts failed vertices, failed edges and global
failures; it does not count individual reasons. Vertex and edge hotspot arrays
contain deterministic bounded failure witnesses, each limited by `hotspot_limit`
(default 16, accepted range 1–64). Class/side witnesses retain only the first
missing and extra distinct class/side. Numeric IDs and witnesses belong to their
input mesh identity domain and revision.

Input validation shares the [mesh-quality bounds](mesh-quality.md#bounds-and-rejection):
represented topology, attributes and triangulation are checked before comparison.
Invalid or over-budget inputs reject instead of producing an acceptance report.
A passing protected-feature audit does not establish whole-surface appearance,
interpolation, deformation, geometric fidelity, topology equivalence or finished
asset quality. Keep [triangle/sampled quality](mesh-quality.md), validity and
visual acceptance checks separate.

For a prepared edit, pass its `token` to inspect the exact retained preview mesh,
then commit the same token. The response echoes the token, and both inspection
and commit guard its original base revision. No complete preview PolyMesh needs
to be fetched or reconstructed. A direct `candidate` mesh remains useful when the
caller already owns the complete geometry, but does not bind a prepared token.
The diagnostic does not commit geometry. Handle stale revisions through the
[transaction recovery API](agent-guide.md#revisions-previews-and-recovery).
Auditing after a live edit cannot roll back a failed edit automatically.
See the [concrete Python prepare/guard/commit example](../sdk/python/attribute-preservation.md).
