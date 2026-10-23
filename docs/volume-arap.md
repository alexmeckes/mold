# Volume-preserving handle deformation

`volume_arap` preserves explicitly selected closed-component signed volumes while
solving [hard-handle ARAP](arap-deform.md). It supports bounded cage deformation such
as jaw or cheek motion. It does not infer facial anatomy, rigging, tissue physics,
or a globally optimal deformation.

Direct `Operation::VolumeArap` takes selected `vertices`, disjoint `pins` and
`handles`, and `VolumeParams`: `iterations`, `tolerance`, `volume_tolerance`, and
`components`. Each component is an explicit distinct vertex group covering exactly
one whole touched connected component. Components may include naturally fixed
unselected vertices. Groups cannot overlap, be partial, or span disconnected bodies.
Each constrained component must be closed and consistently oriented and have nonzero
well-conditioned signed volume. Its target is its initial signed enclosed volume;
independently constrained bodies cannot exchange volume. Other touched components
can deform without a volume constraint.

Selection wrappers name the component vertex selections; program wrappers use
independently count-checked vertex targets. Resolve those targets again on
regeneration. Discover the precise interfaces with `describe_operation` for
`volume_arap` and the [facial modeling example](examples/facial-modeling.jsonl).

The objective remains directed uniform-weight vertex-spokes ARAP with proper local
rotations. Every global step solves the linearized volume equality together with
the Laplacian equations using the same factored Laplacian metric. Up to 64 bounded
inner sequential equality solves enforce the nonlinear signed-volume equation.
Corrections act only on free vertices. Handles, pins, and naturally fixed surrounding
vertices stay hard constrained throughout; there is no final whole-body scaling.

The final stationarity audit fits a component Lagrange multiplier to the volume
gradient and measures the remaining free-vertex ARAP equation residual, divided by
vertex degree and cage extent. This is the constrained KKT stationarity residual.
It is not the unconstrained ARAP gradient, which generally remains nonzero when
volume is actively constrained. `arap.linear_residual` measures the corresponding
frozen-rotation KKT residual of the last global solve. Both `stationarity_residual`
and `represented_stationarity_residual` in this operation's report use the
constrained definition. Energy remains the ordinary directed ARAP energy in squared
world units. `initial_energy` can describe an initialization that violates the
volume equality, so a constrained solution need not have lower energy.

Bounds inherit ARAP: 4096 source vertices, 8192 source edges, 4096 source faces,
16384 triangulated graph edges, 512 free vertices, 256 disjoint handle groups,
1..256 outer iterations, relative displacement/stationarity tolerance `1e-7..1e-2`,
and three noncollinear hard constraints per touched component. Affected faces must
be triangles or explicit-diagonal quads without holes. There are 1..32 explicit
volume groups. `volume_tolerance` is a finite relative signed-volume error in
`1e-7..1e-3`. Nonzero-volume conditioning requires
`abs(volume) > component_extent^3 * 1e-10`.

`character_surface` inspection `inspect_volume_arap` returns a CPU-derived
`VolumeReport` without publication. Its `arap` report is joined by a report for each
component: vertices, initial volume, solved volume, represented f32 volume, and both
relative errors. The solver requires converged outer displacement and constrained
stationarity, audits volume in f64, then recomputes volume and best rotations from
the exact f32 positions that would be published. Represented volume must meet the
requested tolerance. Represented stationarity permits the ARAP precision allowance
of `tolerance + 2e-6`; it does not enlarge the volume tolerance.

Conflicting all-hard targets, singular free volume gradients, conditioning failures,
exhausted inner or outer solves, or unrepresentable volume preservation reject
atomically. A nonlinear solve failure can reflect infeasibility or failure of this
bounded local solver; it is not a proof of global infeasibility. No partially solved
result is published. Full mesh validation still rejects collapsed, intersecting,
or otherwise invalid candidate geometry. Topology and all mesh fields are retained.
Output roles are `faces`, `vertices.selected`, `vertices.moved`, `vertices.pinned`,
`vertices.handles`, and `vertices.fixed_surrounding`.

Planning and inspection run on the CPU. Successful actual GPU recipe execution
must be established separately through its receipt. The existing unconstrained
`arap_deform` behavior and serialization are preserved.
