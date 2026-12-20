# Composable solids and named bodies

This slice adds repeated union/difference/intersection on a closed, possibly concave
source with a concave or convex operand. It also adds isolated named-body definitions to programs,
operand face groups and selection transfer across subsequent Boolean edits. Optimization
remains paused. Exact clipping, topology planning and placement preflight run on the CPU;
the configured executor constructs body steps and the published result.

## Two explicit Boolean contracts

The existing `Operation::Boolean` / program `boolean` action retains its convex-input
contract. Existing programs and checkpoints continue to work.

The new low-level operation is:

```text
BooleanSolid {
  kind: Union | Difference | Intersection,
  operand: PolyMesh,
  operand_roles: Map<String, Vec<FaceId>>
}
```

In JSON it is `{"kind":"boolean_solid","parameters":{...}}`. The source can be
concave, disconnected, or contain cavity shells. Every input surface must be valid,
closed, consistently oriented and free of illegal contacts. Shell orientation must
alternate with nesting depth: outward exteriors, inward cavities, outward islands.
Signed shell volumes and inter-shell containment use exact arithmetic on represented
f32 coordinates. Containment tries at most 64 deterministic ray directions and rejects
if no unambiguous direction is found. Empty results are supported; subsequent calls
still require a nonempty source and operand.

The operand follows the same closed, oriented and nested-shell contract as the source.
Concave cutters are supported by the [angled modeling extension](angled-modeling.md). Ordinary planar faces are required; declared quad surfaces reject.
Imported or constructed bodies can be used if they meet these same conditions. This
is finite polygonal geometry, not an exact curved CAD representation.

Exact planar convex input polygons retain their boundaries rather than being split
across artificial diagonals. Other eligible faces use the existing triangulator.
The owned BSP classifies and clips with exact rational arithmetic, then conforms
shared boundaries before f32 reconstruction.

## Controlled f32 conversion

Repeated clipping exposes intersections closer together than the destination f32 grid.
The legacy operation rejects all distinct exact vertices with identical f32 output.
`BooleanSolid` additionally permits a bounded represented-coordinate quotient:

- Vertices merge only when all three rounded f32 coordinates are exactly identical.
  There is no distance tolerance or epsilon weld.
- Each merged group must be connected through existing exact boundary edges and
  have local vertex/edge/face Euler value one.
- Removing consecutive duplicate corners must not pinch a face. Closed oriented edge
  incidence, per-shell Euler characteristic, shell presence and connectivity must remain.
- The reconstructed mesh must pass the normal full manifold, triangulation and exact
  spatial validation, followed by the solid shell-orientation/nesting check.

Nonlocal collisions, collapsed shells, topology changes and invalid reconstructed
geometry reject. This is a checked conversion policy, not a claim that exact rational
intersection coordinates can always be represented in f32. It adds no displacement
beyond ordinary coordinate rounding. UV charts and surviving face provenance follow
their parent fragments; a removed zero-area fragment cannot retain a selectable face.

## Program bodies

A `body` step defines an isolated reusable operand from ordinary program steps. It
shares the outer parameter definitions, but has its own empty base, identities and
output namespace. Its steps execute using the configured executor, including actual
GPU execution in the default CLI. The body is not appended to the main mesh, so it
can overlap the part when later placed as a cutter.

```json
{
  "name": "pocket_tool",
  "action": {
    "kind": "body",
    "steps": [{"name": "blank", "action": {"kind": "box", "size": [4, 2, 2]}}],
    "outputs": {
      "floor": {
        "source": {"kind": "query", "query": {"kind": "normal", "direction": [0, 0, -1], "min_dot": 0.99}},
        "entity_kind": "face", "min_count": 1, "max_count": 1
      }
    }
  }
}
```

The optional `outputs` map names final body face groups using count-checked targets.
Normal step outputs such as `blank.faces` are also available. A definition can construct
and edit its geometry before use; it is not restricted to one primitive. Body definitions
cannot nest bodies or refer to outer bodies. The main program stores definitions and
rebuilds bodies during regeneration; evaluated scratch bodies are not document-level
assembly objects or separately published entities.

A later `boolean_body` action uses an earlier body:

```json
{
  "name": "pocket",
  "action": {
    "kind": "boolean_body", "mode": "difference", "body": "pocket_tool",
    "matrix": [[1, 0, 0], [0, 1, 0], [0, 0, 1]], "offset": [0, 0, 1]
  }
}
```

Matrix and offset entries accept bounded program scalars. Placement is a CPU preflight
transform; the final result is evaluated by the configured executor. Optional `material`
overrides all operand materials; omission preserves the edited body's materials.
Only earlier `body` definitions can be referenced. Forward references, nested definitions,
invalid groups, and ineligible solid operands reject without publishing any main-document
changes. Body execution errors identify the outer body step and retain the inner
step and backend/geometry failure as a nested cause. Full-program replay remains the evaluation strategy; this is not an incremental
assembly cache.

## Selections and ancestry

The new operation publishes `faces`, `source_surfaces`, `operand_surfaces`,
`cut_surfaces` (difference), and `operand.GROUP`. In the example, the pocket floor is
`pocket.operand.floor`; its original normal is reversed into the cavity during difference.
The `edges.intersection` role identifies edges between retained source and operand-origin
surfaces. It is not every newly introduced triangulation or coplanar partition edge.

Before publishing each `BooleanSolid`, existing document face selections/output names
are transferred to surviving source descendants. Existing edge names transfer to exact
represented-coordinate subsegments of their source edges. Completely removed groups become
empty; count-checked targets reject rather than selecting an unrelated replacement.
Vertex output names are cleared because these Booleans reconstruct vertex identities.
Edge transfer is conservative when rounding changes collinearity; it does not use proximity.

Operand-origin faces have no source-document ancestry, even if isolated-body IDs coincide
numerically with main-document IDs. They receive their semantic group names from the operand
mapping. On later edits they are normal source faces and their descendants retain those names.
Regeneration still allocates fresh main-document IDs; use semantic output names, not cached IDs.

## Bounds and persistence

- Source: at most 2048 vertices, faces and derived triangles; at most 32 shells.
- Operand: at most 2048 vertices, faces and derived triangles; at most 32 shells.
- BSP depth: 192; intermediate fragments: 8192; output polygons/vertices: 4096;
  boundary corners: 64; rational size: 4096 bits.
- Clipping/conformity/attribute work: 4,000,000 counted steps. Shell containment has
  a separate 1,000,000 triangle/ray-test budget. Named-edge transfer has a 4,000,000 pair budget.
- Program: 16 bodies, 32 explicit face groups per body, 128 total outer plus body steps.
  Final body storage also obeys the 2048 vertex/face operand capacity. Low-level operand roles
  are limited to 128 groups with 80-byte restricted names and 2048 face IDs each.

Other model, spatial and checkpoint bounds still apply. These are functional bounds,
not latency guarantees. Full replay and exact host processing can take seconds for a
multi-cut part; this milestone makes no throughput or GPU scaling claim.

`composable_solids_v1` guards new operations/program actions in current state, history
and request records, including abandoned branches. Old checkpoints migrate when they
contain no new feature data. Native save/load retains programs, names and ancestry;
OBJ and HTML remain derived exports. Mesh ID maps now deserialize correctly inside
nested tagged Boolean commands while scalar IDs remain numeric.

## Mounting bracket acceptance

The [program fixture](../artifacts/composable-bracket/bracket-program.json) defines an
edited pocket cutter, a reusable octagonal drill, and an edited reinforcing boss.
It constructs a plate, subtracts a pocket and four through-holes, unions the boss,
and targets the original pocket floor after all subsequent operations.

For width `w`, thickness 2, pocket depth `d`, and drill radius `r = 0.375`, its independent
volume is `12w - 8d - 4(4r² sin(π/4))·2 + 3`. The four through-holes give Euler
characteristic `2 - 2·4 = -6` for the one closed boundary component. Rays check every
bore, the pocket floor and boss height. Tests change width, hole spacing and pocket depth,
reject degenerate and tangent cutters atomically, check stale references, undo/redo,
request replay, save/reopen/edit and exports. CPU model tests also cover cavity opening,
refilling, nonconvex intersections and incorrect shell nesting.

The recorded acceptance report (`artifacts/composable-bracket/verification.md`, archived)
describes the workflow, review fixes, reproduction commands and retained evidence.
