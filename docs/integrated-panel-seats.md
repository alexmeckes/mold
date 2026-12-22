# Panel seats cut into an existing housing

`integrated_panel_seat` cuts a stepped panel opening directly into a selected
planar face of an existing closed solid. A blind outer recess leaves a real
supporting lip; a smaller, inset aperture continues through the remaining wall
to an explicitly selected parallel, oppositely oriented exit face. The modified
body, matching closed cover and optional closed gasket remain separately
selectable. The standalone [`panel_seat`](panel-seats.md) constructor remains
available for isolated receiver frames.

## Placement, dimensions and bounded geometry

`anchor` is projected onto the support plane. `tangent` supplies the normalized
in-plane X direction; Y is the outward support normal crossed with X. The supplied
`ProfileShape` uses this frame and its ordinary bounded sampling rules, including
concave polygons, slots and rounded rectangles with 3–64 sampled corners. The
operation reuses the existing-solid profile-pocket planner for both cuts. The
outer footprint must lie strictly within the support face and outside its existing
holes. The smaller aperture must lie strictly within the recess floor and within
the exit face, outside any existing exit holes. Touching, crossing, branching,
intervening surfaces and unsupported offset topology reject.

Let `T` be the perpendicular distance from support to exit. Require:

- All requested dimensions are finite, positive and at most 1,000,000.
- `cover_thickness + gasket.thickness <= recess_depth < T`; absent gasket means zero thickness.
- `gap < lip_width`, and, with a gasket, `gap + gasket.width < lip_width`.
- `part_spacing > T`.

The recess floor lies `recess_depth` inward from the support. Its aperture is the
outer footprint miter-offset inward by `lip_width`. The cover is offset inward by
`gap`; its assembled bottom rests `gasket.thickness` above the floor. Its thickness
and the floor depth are independent inputs. The gasket outside follows the cover;
its inside is offset a further `gasket.width`. These inequalities give the cover
positive support and keep the gasket entirely on the lip. A flush assembled cover
top is supported. Miter offsets are polygonal fits and reject crossings, touching,
corner collapse, near-parallel ambiguity and topology changes.

Every planning stage uses the pocket budgets of at most 4096 source faces and
16384 source triangles, including unrelated components. Ordinary planar support
and exit faces may already contain holes; face limits of 1024 corners and 16 named
holes still apply. Final closed-shell certification permits at most 32 shells,
including the cover and optional gasket. Unsupported orientations, insufficient
remaining wall thickness, non-affine charts and unrepresentable fits reject.

Local offset residuals and projected world-space fit bands must preserve the gap,
support width, gasket width and remaining support width within `1e-5` of each
requested residual. Part placement, cover/gasket thickness, assembled contact
planes and positive cover-top recess have separate represented-f32 audits. Large
coordinates or tiny residuals that round away reject. The complete authoring mesh,
including unrelated components, passes intersection and closed-shell orientation
validation before publication. Model planning leaves the source and allocator
unchanged on success or failure; document transactions publish atomically.

## Separate authoring and assembly placement

Let `n` be the normalized outward support normal. The cover is authored with
`+n * part_spacing` and the gasket with `+n * 2 * part_spacing`. To assemble them,
apply these translations, together with any common housing placement transform:

| Part | Assembly translation from its authored geometry |
| --- | --- |
| Body | `[0, 0, 0]` |
| Cover | `-n * part_spacing` |
| Gasket | `-n * 2 * part_spacing` |

The authored parts are separate closed components. Assembly intentionally places
the contact surfaces together. It does not create a union, fasteners, gasket
compression or a removal-motion guarantee. Authoring offsets are along the
selected normal, including tilted supports.

## Roles and attributes

| Face role | Meaning |
| --- | --- |
| `body` | Complete final connected component containing the support, including any interior cavity shell joined by the aperture; excludes unrelated components |
| `rim` | Retained support face surrounding the recess mouth |
| `recess_walls` | Walls from the mouth to the lip plane |
| `lip` | Recess floor surrounding the smaller through aperture |
| `aperture_walls` | Walls from the lip plane to the exit |
| `exit_rim` | Retained exit face surrounding the aperture |
| `cover` | Complete closed cover |
| `gasket` | Complete closed gasket, or an empty role when omitted |
| `faces` | All changed or created faces, without duplicates |

The support and exit retain their IDs, original boundary corners, materials,
shading and corner attributes. New hole corners sample the corresponding face's
affine UV0, optional UV1 and color fields. Non-affine source fields reject because
changing the hole triangulation would otherwise change the existing surface
field. Each generated attribute sample also passes the pocket planner’s f64
field-residual audit; repeated edits can accumulate bounded transfer error. Existing edge attributes and unrelated components survive.

`material` applies to the recess walls, lip and aperture walls. The cover retains
the support material; the gasket uses its explicit material. Cover cap UV0 and
optional UV1 sample the support field at their actual inset footprint coordinates;
all cover/gasket colors sample that same spatial field. Generated strips have
fresh edge-length/cross-section UV0 charts and matching UV1 charts when UV1 exists.
Absent optional channels stay absent. Cover/gasket shading follows the support,
and all their generated edges are seams with crease 1, giving hard part edges.
Pocket-generated edges follow the [profile-pocket policy](profile-pockets.md).
Generated face provenance resolves to the original support face; the retained
exit rim keeps its own provenance.

Internal hole names begin with `panel_recess` and `panel_aperture`, with the first
unused suffix selected when necessary. These topology labels do not replace the
operation's semantic output roles. Use named roles or count-checked program
targets for later edits.

## API and replayable program

The direct operation is `{"kind":"integrated_panel_seat","parameters":{"face":FACE,"params":PARAMS}}`.
A selection operation uses `{"kind":"integrated_panel_seat","params":PARAMS}`
and requires exactly one support face; its `params.exit_face` is a revision-scoped
u64 face ID. Clients must resolve and count-check that exit at the current revision
and preserve u64 IDs losslessly. Request `describe_operation` or `schema` for the
authoritative direct/selection schemas.

Programs replace `params.exit_face` with a count-checked semantic `params.exit`
target. Dimensions, profile coordinates, anchor and tangent accept bounded Scalar
parameters. This complete program builds an existing box wall, then cuts the panel:

```json
{
  "version": 1,
  "parameters": {},
  "steps": [
    {"name":"housing","action":{"kind":"box","size":[6,4,1]}},
    {
      "name":"panel",
      "action": {
        "kind":"edit",
        "target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},
        "operation": {
          "kind":"integrated_panel_seat",
          "params": {
            "anchor":[0,0,0.5],
            "tangent":[1,0,0],
            "profile":{"kind":"rectangle","center":[0,0],"size":[3,2]},
            "exit":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,-1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},
            "recess_depth":0.25,
            "lip_width":0.2,
            "gap":0.05,
            "cover_thickness":0.125,
            "part_spacing":2,
            "material":2,
            "gasket":{"width":0.075,"thickness":0.03125,"material":3}
          }
        }
      }
    }
  ]
}
```

Pass it to `define_program` inside an `apply` or `prepare` request as described in
the [program guide](parameterized-modeling.md). Subsequent edits can use
`panel.lip`, `panel.cover`, `panel.gasket` and the other roles. In this example,
cover and gasket assembly translations are `[0,0,-2]` and `[0,0,-4]`. The body
volume is `24 - 6*0.25 - (2.6*1.6)*0.75 = 19.38`; the authored cover volume is
`(2.9*1.9)*0.125 = 0.68875`.

Model, selection, program and JSONL surfaces share the same geometry planner.
Native documents require `integrated_pockets_v1`, including retained history and
request receipts. GPU recipes materialize the planned geometry and validate
readback; reference execution is an explicit CPU diagnostic choice. Optimization
remains paused.

The hollow enclosure acceptance (`artifacts/integrated-pockets-panels/verification.md`, archived)
combines attributed region edits, a slot pocket and the integrated seat, then checks
parameter replay, GPU/reference equality, independent fit/attribute/volume audits,
GLB export and Godot import. It records the exact build, limits and results.
