# Precise solid detailing

Optimization is paused. This opt-in precise path adds bounded planar blind
pockets, through openings, integrated pads and physical chamfers to existing
closed solids. Geometry remains in authored f64 coordinates through planning,
recipe execution and publication validation. These features belong to precise
stacks and are separate from ordinary Scalar programs.

For sampled rounded profiles, segmented rim/top fillets and concave base/floor
fillets, use the separate [rounded detailing contract](precise-rounded-detailing.md).

Enter a precise document with `precise_begin`. Discover `precise_solid_detail`
and `precise_rim_chamfer` with `describe_operation`; use `describe_command` for
`precise_apply` or `precise_prepare`, and `schema` for the complete typed bundle.
The [editable example](examples/precise-solid-detailing.jsonl) constructs a
chamfered pad over a two-triangle cap:

```sh
target/release/mesh-cli run --reference < docs/examples/precise-solid-detailing.jsonl
```

A detail feature has a count-checked planar face `target`, a world-space
`profile.points` boundary and complete `params`. Select 1–64 faces forming a connected disk of
triangles/quads with one simple boundary. Its boundary has at most 64 corners. The 3–32-corner authored footprint lies strictly
inside that disk and can span its internal edges. It does not require a
pre-existing polygon face or preserve the selected interior triangulation.
The source disk boundary stays fixed; the resulting annulus and feature walls
are part of the same solid. A pad attaches through its source footprint; it is
not a separate overlapping component.

Parameter kinds are `pocket` with positive `depth`, `through`, and `pad` with
positive `height`; each has a `chamfer` width, including zero. Through openings
also require a separate count-checked `exit` disk on an oppositely oriented
parallel plane. Their depth derives from those planes. A blind pocket must leave
material before the opposite surface. Pocket/pad features reject an exit target.
The selected source and exit targets remain explicit; this operation does not
search the whole document for a suitable face.

The source mouth of a pocket/opening is the authored boundary offset outward by
its chamfer width. Its 45 degree bevel reaches the authored wall footprint one
width below the source plane, then straight walls continue to the terminal
plane. A through exit remains sharp. A pad keeps the authored source footprint,
rises vertically to one width below its top, then bevels inward to the top cap.
Depth/height is positive and at most `1e6`; chamfer width is nonnegative
and strictly less than depth/height. The width must fit the footprint, source
boundary clearance and remaining material. Source-plane deviations are limited
to `1e-10` times the selected feature scale; generated recipe errors are bounded
by `2e-6` times the smaller construction/global feature scale. Coordinates must
fit the `1e8` feature-relative range. Full-document resource/precision validation
still applies. Closed source and candidate shells also undergo exact f64
outwardness and alternating-nesting checks, bounded to 32 shells and one million
ray-work units. These checks cover both planned geometry and actual decoded
publication. Crossing/touching boundaries, unsupported surfaces,
nonparallel exits, self-intersections, thin walls and excessive widths reject;
no tolerance is relaxed to accept them. These are bounded planar constructions,
not general curved-face Booleans or a rolling-ball fillet system.

New detail faces inherit uniform source material/shading and interpolate source
corner colors/UV1 where present; generated charts must remain valid. An erased
internal crease or incompatible corner field rejects. Shared internal seams may
be erased only when shared UV0/UV1/colors agree exactly and material/shading are
uniform. Each selected region must also have one globally affine UV0/UV1/color
chart within the existing `2e-6` field-relative residual; a meaningful
piecewise-affine gradient rejects. Surviving exterior edges retain their stored
attributes. Unrelated source
topology/fields remain exact. Named face roles are `faces`, `surface`,
`exit_surface`, `walls`, `floor`, `top` and `chamfer`; inapplicable roles are empty.
Boundary roles are `vertices.opening`, `vertices.terminal`, `edges.opening` and
`edges.terminal`.

A standalone `rim_chamfer` feature has `params` containing `width` and
`boundary: "outer"` or `"inner"`. It takes a planar disk or supported annulus
with adjacent straight normal-extruded side quads. It lowers the selected source
perimeter by the physical width, adds an inset ring at the original top plane
and joins the rings with bevel faces. The remainder of the top region retains
its identities and attributes. Width is positive and at most `1e6` and must fit the adjacent walls and region.
It publishes `faces`, `surface`, `walls`, `chamfer` and lower/upper vertex/edge
loop roles.
Apply this feature before details that remesh those adjacent side quads. A
remeshed adjacent side annulus is outside the rim operation's supported input.

For an authored profile constructor, set `profile.detail_roles: true` to request
additional stable detail targets. Existing constructors omit this flag and keep
their historical output contract. New roles include
`outer_walls.station_I.segment_J`, `inner_walls.station_I.segment_J`,
`floor.triangle_N`, `top.triangle_N`, `bottom.triangle_N` and `rim.ring_N`.
Wall/rim indices address the constructor's normalized source layout. Cap triangle
numbers are sparse combinatorial ranks of their sorted normalized source corner
indices, independent of triangulation emission order and generated IDs. Discover
the actual output names; do not assume consecutive triangle numbers. A changed
diagonal that removes a particular corner triple legitimately invalidates that
target instead of silently assigning it to another triangle.
Resolve and count-check these names on every regeneration; a parameter edit that
invalidates a downstream footprint or count rejects the complete edit.

A stack feature uses `operation: "solid_detail"` with `profile`, `params` and
optional `exit`; its separate `target` chooses the entry disk. Update it with:

```json
{"command":"precise_feature_stack","action":{"action":"edit_solid_detail","name":"boss","profile":{"points":[[4.025,4,4],[6.075,4,4],[6.075,6,4],[4.025,6,4]]},"params":{"kind":"pad","height":1,"chamfer":0.2}}}
```

The optional complete `profile` changes dimensions/placement with the retained
corner-count contract; omitting it retains the profile. Complete parameters keep
the same operation kind. Entry/exit targets remain fixed. The captured precise
source and upstream authored profile boundaries remain immutable. A rim uses
`operation: "rim_chamfer"`; `edit_rim_chamfer` takes its name and complete
`params`, retaining its boundary mode. Read retained definitions through
`precise_inspect_features` with `expected_revision`.

A live stack accepts its parameter edits as modeling commands. Use explicit
precise prepare/commit/discard, request replay, undo/redo and native save/load for
recovery. Regeneration starts from the immutable source, executes through the
configured executor and publishes the full valid sequence atomically. Native
recovery requires `precise_solid_detailing_v1` when details, rim features or the
opt-in constructor roles occur in current or retained content.

The [acceptance driver](../scripts/verify_precise_solid_detailing.py) retains the
original [enclosure fixtures and manifests](examples/profile-solid-construction/manifest.json)
and their `2e-6` position/volume gates. It binds two fixed authored mounting-boss
footprints to separate named source floor triangles, constructs a connector
opening, recessed label panel and outer rim chamfer, then changes the original
wall/height/draft controls together with detail dimensions, placement and chamfer
parameters before returning to baseline. Source coordinates, footprint targets
and tolerance domains are frozen across this cycle.
The combined parameter edit uses one typed `edit_batch` containing the original
source, four detail and rim edit objects. All six authored updates are retained;
the complete updated stack regenerates once. This avoids retaining six separate
full regeneration sequences in one transaction. The earlier sequential envelope
restored baseline geometry but exceeded the unchanged 64 MiB checkpoint limit
when saving the returned state. Batching changes the API envelope, without
pruning history, changing geometry controls or increasing that limit.
Separate source-only private previews independently verify that those same bound
names address the original normalized corner triples at both parameter sets;
their publication is discarded before defining the full stack.

```sh
python3 scripts/verify_precise_solid_detailing.py --mode both --out artifacts/local/my-precise-solid-details
```

Independent checks integrate exact rectangular prism/frustum volumes and the
L-shaped outer rim band; compare expected authored/offset coordinates; inspect
closed oriented edge incidence, connected vertex fans, Euler characteristic,
attributes and named outputs; and decode actual GLB triangles. Separate controls
exercise a two-triangle cap and a quad wall. Recovery assertions include preview
privacy, discard, replay, invalid-edit atomicity, changed-state reopening,
continued regeneration and undo/redo. Hashes bind the executable, source files
and original fixture manifests before and after execution.
Every retained stage checkpoint must stay within 64 MiB; the returned checkpoint
is also reopened and saved with byte-identical contents.

CPU/reference and actual GPU construction agreement is a separate gate. Exported
f32 coordinates retain the original position tolerance; exported volume is a
diagnostic separate from canonical f64 volume acceptance. Exact executed reports
establish acceptance for their source revision and actual adapter. This guide
does not establish a performance, cross-backend or earlier surface-quality claim.

The retained acceptance (`artifacts/precise-solid-detailing/README.md`, archived) passes all
five cases on explicit reference and Apple M5 Pro / Metal, with exact paired meshes,
attributes, named roles, source snapshots, GLBs and normalized requests. Worst
canonical volume error is 1.7053025658242404e-13 and decoded GLB position error is
3.725290298461914e-7 under the unchanged 2e-6 gates. The largest checkpoint is
25,092,680 bytes; returned states reopen and save byte-identically. The report
retains the earlier winding, role-order, verifier and sequential-resource failures.
Verification includes 56 focused Rust tests, 363 Python tests, strict Clippy and
CPU/Metal smoke; the full workspace runtime suite was not rerun. The decoded static
preview was reviewed separately. Browser visual acceptance remains unexecuted.
