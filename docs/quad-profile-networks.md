# Connected explicit profile networks

`quad_profile_network` builds connected channels or ribs from an explicitly
selected planar source-edge tree. It extends the modeling vocabulary beyond
[one local T/Y/X junction](quad-profile-graphs.md): runs can contain multiple
segments, turn corners and join several branch nodes in one replacement patch.
Positive depth raises a rib; negative depth cuts a channel into the sheet.

This is an explicit floor/wall/shoulder construction. It is separate from
[sampled branching relief](quad-detail-junctions.md), whose widths describe an
influence field, and from [nonbranching bevel routes](quad-bevel-routes.md).
Optimization remains paused. Topology planning and publication validation run on
the CPU; construction uses the configured reference or GPU recipe executor.
There is no silent execution fallback.

## API and controls

Discover the actual typed contracts with
`{"command":"describe_operation","operation":"quad_profile_network"}`.
The direct operation takes `faces`, `edges` and `params`. A named-selection edit
consumes the primary face selection and a separate `graph` edge selection.
Editable programs use independently count-checked face and graph targets.

Controls retain authored f64 precision through Scalar program expressions:

- `width` and `floor_width` are positive physical half-widths, with floor width
  smaller than outer width.
- `depth` is signed displacement along the source plane normal.
- `support` adds increasing fractions between floor and shoulder to the linear
  wall profile; these samples do not turn it into an analytic fillet.
- `max_displacement` bounds the normal displacement.
- `stations` override width, floor width and depth at selected graph vertices.
  Direct operations use vertex IDs. Selection edits use named vertex selections;
  programs use exactly-one-vertex targets that resolve again on regeneration.
  Unspecified graph nodes use the global defaults; intermediate graph nodes do
  not infer values from distant overrides.
- `cap` selects the supported endpoint construction. Rounded caps are finite
  polygonal samples, not analytic arcs.

Use semantic graph and station targets instead of generated numeric IDs. Resolve
references at the current revision and preserve u64 IDs losslessly in clients.
Native recovery requires `quad_profile_networks_v1`; the original
`quad_profile_graphs_v1` operation retains its separate replay contract.

## Supported source and bounds

Select 1–256 distinct, ordinary, consistently oriented convex quads forming one
planar disk. The graph is a connected acyclic tree of 1–32 distinct source edges,
with node degrees 1–4. Nodes and edges belong to the selected patch; only the
supported leaf outlet may touch its boundary. Cyclic networks and overlapping
branches are outside this contract.

At most 33 distinct node stations and eight increasing support fractions in
`(0,1)` are supported. All section widths are finite and positive with
`floor_width < width`; depth is finite, nonzero and within `max_displacement`.
Adjacent source nodes are at least three times the larger incident outer
half-width apart. Miter sectors and source collar clearance have additional
geometric bounds, so passing these counts does not ensure a valid construction.

The source boundary has even parity and at most 256 vertices. The current
coarse/fine correspondence also needs at least twice the generated contour-corner
count; a mouth adds two correspondence slots. Unused perimeter detail does not
permit arbitrary interior crossings or insufficient clearance.

Source budgets remain 4,096 faces, 16,384 vertices, 32,768 edges and 16,384
triangles. Conservative generated-output bounds are 8,192 faces and 32,768
vertices/triangles. Publication still runs complete surface validation. Sparse,
wide source cells and compact coordinates are useful when tiny generated cells
would otherwise exceed feature-relative f32 placement bounds.

## Endings and boundary outlets

A single `cap` setting applies to closed leaves in that invocation:

- `square` extends each contour by its half-width beyond the source leaf.
- `chamfer` uses a finite clipped footprint.
- `rounded` samples a semicircular footprint with 2–8 segments. Normalized
  sine/cosine coefficients use the nearest 1/1024 sample, with exact axis
  endpoints. The distance from an ideal angular sample is at most
  `sqrt(2) / 2048 * half_width` (about 0.0691% of that half-width), before the
  separate represented-position audit. Straight chords add the usual finite
  polygon approximation between samples; this is not an analytic circular cap.
- `taper` brings the floor back to the source plane over its authored `length`
  beyond the leaf. The outside footprint extends farther to keep a finite flat
  transition band. It tapers depth; it does not collapse the floor width to zero.

A leaf on the true sheet boundary instead requests an open outlet. At most one
outlet is supported. Its two neighboring source boundary segments must be
straight and transverse, with clearance for the outer half-width. No outside
face may use the retiring leaf, and its two retiring boundary edges must be
unmarked. Other source boundary vertices remain fixed. Selecting an interior
patch edge does not create an opening through the sheet.

## Floor topology and locality

The planner constructs local half-run cells on either side of each source edge.
Neighboring runs share their centerline and junction-sector vertices. Each cell
is divided into local quads using a bounded interior point and shared edge
midpoints. This avoids a single floor fan stretching
across the complete network and keeps station depths local to incident runs.
It does not provide automatic optimal edge flow or user-authored pole placement.

A taper cap with no extra contour stations uses two shared half-rectangle patches
with balanced valence-three interior vertices (six quads). If shoulder
correspondence adds contour stations along cap edges, the conforming local fan
remains the bounded fallback. This improves the tested short cap's cell shape;
it does not guarantee a minimum feature size or successful shelling for all inputs.
An unsplit two-segment rounded cap similarly uses three quads across its triangular
half-diamond footprint, reusing its front and contour samples without an interior
fan point. Other rounded segment counts and caps with extra samples retain the
general local fan. Both templates require weak convexity in authored f64 and
represented f32 coordinates; if either check fails, that cap deterministically
uses its original conforming fan. Orientation or control changes can therefore
change output counts during regeneration. All final precision and surface audits
still apply.

Profile contours share the same sampling correspondence. Their positions follow
the authored floor-to-shoulder section. Shoulders connect the outside contour to
the retained source patch boundary using a coarse annulus triangulation and quad
subdivision. Alternating original boundary vertices supply its coarse corners and
retained intermediate samples. Up to 256 deterministic interior edge flips improve
the minimum triangle shape quality before subdivision; exterior and contour edges
stay fixed. This reduces thin shoulder cells but does not guarantee suitability
for every downstream bend or shell. An unsupported boundary layout can reject rather
than moving or deleting surrounding geometry. The planner does not expand the
selected patch automatically.

The source patch must have coherent UV0 and optional UV1/color fields, uniform
material and shading, and no marked edges that the operation would retire.
Generated corner fields sample the original source chart. Outside face records,
attached vertices and surviving boundary edge policies retain their identities.
The existing precision, fold and contact checks apply before publication.

## Named results and recovery

`faces` contains the replacement patch, not the whole body. `floor`, `walls` and
`shoulders` separate its major regions. `runs`, `caps` and `tapers` identify floor
cells by construction ancestry. `junctions` and `turns` select floor faces incident
to the corresponding graph-node center; straight degree-two nodes are not turns.
`mouths` selects replacement faces incident to the new boundary-opening chain.

Vertex roles `junctions` and `turns` identify those center vertices. Vertex/edge
`profile_0` is the floor contour; subsequent profiles follow support fractions and
end at the outer shoulder. Intermediate contours also have zero-based
`support_N` aliases. Face `profile_N` roles instead identify wall bands. Vertex/edge
`boundary` records the actual replacement perimeter; `mouths` isolates its newly
constructed opening chain. Empty roles represent absent features.

Document results prefix vertex and edge roles with `vertices.` and `edges.`.
Consume these named results before an operation that retires them. Use a live
component or count-checked whole-body query for bend, shell and subdivision,
rather than assuming the network's `faces` includes untouched source faces.

Preview/discard, atomic rejection, replay, undo/redo and native continuation follow
the normal document contract. Native capability detection covers current content,
retained history and abandoned replay receipts. Full native history retains the
existing 64 MiB bound; a large finished mesh with repeated regenerations may need
a baseline editable checkpoint instead of a checkpoint of every retained edit.

## Verification

The [receiver construction program](examples/profiled-receiver.jsonl) keeps the
network editable. It combines two connected junctions, a right-angle channel
turn and a true boundary outlet with a separate taper-ended raised rib. The rib
height is 0.25; a centered shell of total thickness 0.0625 is applied before rigid
orientation, bending and one finite subdivision. The compact placement and
authored section sizes respect the existing feature-relative precision bounds.
The acceptance driver writes fresh output and compares explicit CPU reference
execution with actual GPU construction:

```sh
python3 scripts/verify_quad_profile_network.py --out artifacts/local/my-profiled-receiver
```

See the recorded verification (`artifacts/quad-profile-networks/verification.md`, archived)
for executor details, independent checks and retained receiver artifacts.

Bending, shelling and subdivision retain their own input, precision and contact
bounds. A successful flat profile does not guarantee every subsequent thickness,
bend angle or subdivision combination succeeds. Shaded inspection of the receiver
shows remaining pinching around the tapered rib cap/shoulder transitions after
one subdivision; this does not establish production retopology quality.
