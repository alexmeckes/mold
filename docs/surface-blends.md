# Surface matched bridges and fills

`surface_matched_bridge` and `surface_matched_fill` derive boundary controls from
triangles of the existing adjacent mesh. They reuse every selected boundary vertex
and edge exactly and add a sampled quad surface. The result is a polygon mesh,
with an explicit diagonal on every generated quad. Neither operation evaluates a
subdivision limit surface or promises continuous surface derivatives.

The direct model operation, document selection edit and scalar program edit are
available for both operations. Discover their exact shapes with
`describe_operation`. Programs resolve all targets on every regeneration; consume
named outputs or count-checked semantic queries, since generated IDs change.
See the [agent guide](agent-guide.md) for revisions and atomic recovery.

## Matching and acceptance

`strength` ranges from 0 to 2. Zero retains the unadjusted baseline; one applies the
full derived correction. Intermediate strengths blend the correction, and values
above one exaggerate it. The bridge has independent strengths for its two ends.
Normals come from the actual source triangle containing each selected edge,
including the stored diagonal of a warped quad. Vertex controls use normalized
sums of their incident selected-edge triangle normals; cancelling sums reject.

Every selected edge must have exactly one source owner. After construction, the
normal of the generated triangle sharing that edge is compared with the owner
triangle normal. `max_boundary_angle_radians` must be positive and at most pi/2.
Any measured disagreement beyond that allowance rejects the entire operation.
This is a check on the represented, sampled triangles; it is not a continuous
smoothness guarantee. Tight allowances can require more samples, compatible
source planes, different correspondence or a different strength. A failed edit
leaves the original mesh and document unchanged.

## Bridge

Two disjoint, oriented closed boundary loops must contain the same number of
edges, from 3 to 64. Each geometric anchor uniquely identifies a loop vertex
within positive `anchor_tolerance`. Correspondence starts at the anchors and
opposes source winding on the second loop. Input edge list order is irrelevant.

Each paired boundary vertex defines a cubic Hermite rail. Its baseline derivative
is the endpoint chord. The correction subtracts the chord's component along the
averaged adjacent source normal, multiplied by the endpoint strength. At strength
one, the derivative lies in that derived tangent plane. `segments` samples every
rail in 2 to 64 intervals. The finite polygon triangles still have to pass the
boundary-angle check.

Generated quads inherit material and shading from the corresponding first-loop
owner. They receive separate unit UV0 charts, optional matching UV1 charts and
linearly interpolated owner endpoint colors. Corresponding owners must have the
same optional-channel presence. Existing fields remain exact. New edges are seams;
interior circumferential edges receive the larger of the paired boundary creases.
Other new creases are zero. Provenance records the paired source owners.

Outputs are faces `faces` and `bridge`; vertices `first`, `second`, `inserted` and
`ring_<index>` for interior sampled rings; edges `first` and `second`.

The [runnable bridge program](examples/surface-matched-bridge.jsonl) creates two
sloped collars, removes their facing caps, joins their boundaries and regenerates
the matching strength. Run it with explicit CPU reference execution:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/surface-matched-bridge.jsonl
```

## Fill

One simple closed boundary must have four distinct geometric corner anchors in
fill winding. Opposite side edge counts must match, with 2 to 64 intervals on
each side and 8 to 256 selected edges overall. `projection_normal` must be a
positive unit normal consistent with corner winding. All generated triangles
must remain positive in that projection, rejecting local projected folds and
collapsed triangles.

A piecewise-linear Coons grid supplies the baseline. Side controls derive height
corrections from the baseline's one-sided first-cell derivative and adjacent
boundary-owner normals. Hermite functions spread these corrections into the
interior while preserving the complete boundary. The first interior collar is
then projected toward the actual adjacent source triangle planes; multiple plane
targets at one vertex are averaged. Strength blends these targets with the
baseline. Incompatible targets are exposed by the final sampled-angle check.
Corner diagonals connect the boundary corner to the interior, allowing its
adjacent sampled triangles to use the collar controls.

Adjacent normals must describe positive nonvertical graphs in the projection:
their dot product with `projection_normal` must be at least 1e-4. This excludes
vertical wall-to-cap constructions. Such a transition needs an intermediate
surface or different authored geometry. The fill preserves the sampled boundary;
it cannot freely change source corner tangents.

The patch receives explicit `material`, flat shading, normalized grid UV0 charts,
optional matching UV1 charts and opaque white optional corner colors. Boundary
owners must uniformly provide or omit each optional channel. All source fields
remain exact. Provenance records all boundary owners. Outputs are faces `fill`,
vertices `interior` and edges `boundary`.

The [runnable fill program](examples/surface-matched-fill.jsonl) creates a raised
opening in an apron, fills it from the surrounding source triangles and regenerates
its strength:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/surface-matched-fill.jsonl
```

## Numerical and resource limits

Both operations bound the source to 32,768 edges and the result to 16,384 faces and
65,536 vertices, in addition to the common source topology and attribute budgets.
The fill reserves its maximum grid budget before expensive validation. Planning
uses f64 coordinates and audits f32 representation against the final sampled edge
and triangle-altitude scale. Unresolved features, excessive operand conditioning,
invalid geometry, mixed channels and resource overflow reject atomically.

The source topology and explicit polygon sampling remain part of the contract.
Geometry planning and publication validation run on the CPU for either executor;
recipe execution uses the configured reference or GPU executor. CPU tests alone
do not establish GPU validation or performance claims. Optimization is paused.
