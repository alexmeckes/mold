# Authored paths on curved panels

Optimization remains paused. `surface_profile_paths` projects authored world-space
nodes onto an already curved source patch and constructs integrated quad ribs or
grooves. The paths do not need to follow source mesh edges. A bounded circular
fillet samples each authored rounded turn before construction. A closed path can
be concave, and an open branch can join it through one explicitly shared node
that is an endpoint of the branch.
The branch and border share indexed centerline topology in one connected sheet.

The [helmet panel example](examples/authored-surface-paths.jsonl) curves its grid
first, adds a raised concave border with a connected reinforcement branch, and
adds a separate straight recessed groove in an adjacent patch. It then derives a
directional shell and one finite Catmull–Clark pass. Geometry planning and
publication validation run on the CPU; the configured executor constructs the
recipe. Actual GPU runs require an adapter and never fall back to reference mode.

Discover `surface_profile_paths` through `describe_operation`; use `schema` for
the program and selection wrappers. The direct JSON wire shape is schematically
`{"kind":"surface_profile_paths","parameters":{"faces":...,"params":...}}`.
Selection operations and program edits instead put `params` beside `kind`:
`{"kind":"surface_profile_paths","params":...}`. Program edits use a count-checked
face target. There is no source-edge target.
Each node has `position`, `radius` and optional `width`, `floor_width`, `depth`.
Each path has authored node indices and `closed`. Sharing an index declares a
junction; merely placing two nodes at the same position does not declare one.
Node indices belong to this authored array and are independent of generated mesh
IDs. All physical controls support program scalars. Keep lossless u64 handling
for mesh references and preserve f64 controls when storing recipes.

The parameters contain `nodes`, `paths`, `section`, `turn_segments`, `direction`,
`max_normal_angle_degrees` and `max_source_deviation`. The section has `width`,
`floor_width`, signed `depth`, `wall_profile`, `floor_collar`,
`shoulder_collar` and `max_displacement`. Widths are half widths in the projected
chart; collars are physical chart distances. Positive depth raises a rib and
negative depth cuts a groove. Nodes with omitted section fields inherit the
section defaults. Circular samples inherit their authored corner's section;
straight runs interpolate between the expanded samples.
Wall knots specify fractions through
`knot.offset/(section.width-section.floor_width)` and
`knot.depth/section.depth` in the default section; the operation applies these fractions
to each station's local width gap and depth. Floor and shoulder collars retain
their authored physical distances.
Connected stations must retain the same depth sign. Independent patches may use
opposite signs.

Projection ignores the component of node position along `direction`. Positions,
widths and turn radii describe a directional planar chart, rather than geodesic
distances or a curve intrinsic to the surface. `radius: 0` makes an unrounded
node. Positive radius replaces a degree-two corner with a tangent circular arc;
the absolute turn angle must be at most pi−0.35 radians. `turn_segments`
produces `turn_segments+1` finite circular stations. Adjacent fillets and section
footprints must fit without overlap. A branch attachment has radius zero. Leaf
ends use square caps, without the extended edge-network operation's taper or
end-pole controls.

The selected source must be a consistently oriented quad disk with supported
fields and the operation's bounded, alternating corner/midpoint perimeter. The
supported authored layouts are one open path, one closed path, or one closed path
with one open branch joined at a cycle node. The node budget is 2–32 and finite
turn sampling is 2–8 segments, with at most 128 expanded graph stations. Face
selection is bounded to 1–256 source quads.
The closed path must be simple; concavity is permitted when its offset sections
remain representable. This is bounded construction, without arbitrary graph
intersection repair or general quad retopology.
Arm sectors must be at least 0.35 radians; degree-three junction sectors must be
at most pi, within the contract's floating tolerance. Miter reach is bounded to
eight local half widths. A perpendicular branch on a straight cycle station
satisfies this angular template; arbitrary angular attachments remain bounded
by the same checks.

Generated points sample the original represented triangles and move along their
interpolated area-weighted vertex normals. Radius witnesses therefore belong to
the chart **before** normal displacement: a raised circular turn need not remain
an exact circle in final world XY. The normal-angle and source-deviation bounds
limit the source chart and zero-depth remeshing separately from intentional
profile depth. The construction is a finite represented surface, with the model's
independent f32 precision and warped-quad fold bounds.

The original selected perimeter and unselected exterior remain exact. The entire
disk interior is remeshed, including the region inside a closed border; original
interior island IDs are not retained. Supported UVs, colors and materials transfer
through the source correspondence. Named outputs include floor, walls,
shoulders, caps, junctions, turns and section collars. Vertex and edge outputs use
the document's `vertices.` and `edges.` prefixes; `edges.centerline` supports
inspection of the connected path graph. `vertices.path_samples` contains expanded
authored graph stations, while
`vertices.centerline` also includes longitudinal midpoint vertices.
`vertices.turns` contains the positive-radius samples. With N wall knots,
face `profile_0` through `profile_N` identify strips; vertex and edge
`profile_0` through `profile_{N+1}` identify the corresponding rings.
A face role does not imply an edge selection. Use the discovered contract
for complete current roles and numerical budgets.

Invalid overlapping radii, unsupported layouts, unsuitable projection, unsupported
fields or exhausted geometry bounds reject atomically. A program parameter range
does not guarantee that every parameter combination fits. Prepare changes before
publication and resolve semantic outputs again after the revision changes. Native
recipes require `surface_profile_paths_v1`.
Narrow or distant rounded features can exceed the global feature-relative f32
placement bound even when their individual parameter ranges fit. The integrated
panel uses a straight upper groove; its rounded concavity and variable rounded
stations belong to the raised border.

Run the acceptance driver against an already built CLI from the workspace root:

```sh
python3 scripts/verify_authored_surface_paths.py --mode both \
  --out artifacts/local/my-authored-surface-paths
python3 -m unittest discover -s scripts -p test_authored_paths.py
```

The output directory must be new. The driver records the actual backend, compares
complete CPU/GPU meshes and GLB bytes, and independently checks source curvature,
off-edge authored coordinates, tangent-circle samples, station dimensions,
concavity, oriented incidence, a connected centerline cycle with one branch,
exact exterior fields and perimeter, intersections, shell volume and subdivision.
It tests private preview/discard, replay, undo/redo and failure atomicity against
the complete native payload apart from the allocator watermark.

Save the authoring cage and full recipe together. The driver reopens both baseline
and changed native cages, restores their saved parameter maps into the full recipe,
and derives shell, subdivision and GLB exports. The 678-face authoring cage stays
within the directional shell's independent 1,024-face source bound. A centered
0.0625-thickness shell has 1,436 faces; its finite subdivided finish has 5,744.
Finished geometry remains
a derived asset; checkpoint bounds are unchanged.

Quality measurements use one actual finite subdivision of the open authoring cage
against the same represented authored cage at fixed physical XY grids. The sampled
regions cover floor and walls, convex and concave rounded turns, the shared branch
junction and the separate straight groove floor and walls. Mean, RMS and worst
height and normal errors remain visible. These are shape-deviation measurements, without a promise that
adding rows or changing controls improves every metric. Finite samples do not
establish continuous extrema, analytic tangent continuity, limit-surface quality,
geodesic accuracy or a performance advantage.
The five 17-by-17 grids measure a worst height deviation of 0.184719 and a worst
normal deviation of 33.3176 degrees at the shared branch junction. These retained
deviations make the finite shape loss visible; the construction carries no smooth
quality guarantee.

The verification report (`artifacts/authored-surface-paths/verification.md`, archived)
records executor details, native recovery, finite measurements and visual review.
