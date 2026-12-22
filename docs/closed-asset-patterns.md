# Closed-loop asset instance patterns

[Local asset patterns](asset-patterns.md) support a separate `closed_path` variant
for rigid instances distributed around a named closed cubic resource. Cyclic
sampled distances include the closing chord; no duplicate endpoint member is
created. Source parts remain independent and reused. The existing
[open-path contract](curve-asset-patterns.md) keeps its margins, endpoint rules
and open-source requirement. Optimization remains paused.

Use `describe_command` for `asset_apply`, `asset_preview` and
`asset_inspect_closed_path_pattern`; `schema` includes their complete typed
envelopes. This feature uses ordinary local assets, separate from precise sessions
and feature stacks.

## Definition and source domain

`set_patterns` replaces the complete retained list. A closed pattern retains the
common `name`, instanced `part`, immutable `base_frame`, optional common
`rotation`/`translation`, and explicit conversion `tolerance`. Its `pattern` has:

| Field | Contract |
| --- | --- |
| `kind` | `"closed_path"` |
| `resource` | `{part, name, kind:"curve", frame}` naming a closed cubic in an explicit ordinary part program |
| `distribution` | `{kind:"count", count:Expression}` or `{kind:"spacing", spacing:Expression, closing_gap:Policy}` |
| `offset` | Finite signed physical-distance expression, wrapped modulo sampled length |
| `anchor` | Finite f64 source alignment point |
| `source_forward`, `source_up` | Finite f64 source alignment directions |
| `target_up` | Finite f64 direction in assembly coordinates |
| `orientation` | `"fixed_up"` or `"transported"` |
| `roll` | Finite expression in radians |
| `seam` | `{kind:"distribute"}` or `{kind:"require_closure", tolerance:f64}` |

`resource.kind` must be `"curve"`, and the named resource must inspect as closed.
Open curves and sampled `path` resources reject. The resolved cyclic samples must
contain **3..256 distinct points**, with no repeated seam endpoint. Sampling uses
the cubic's authored intervals; this consumer never implicitly resamples. Existing
finite-coordinate, collapsed-segment and contact guards apply to all chords,
including the closing chord and cyclic corners. Self-contact, closing-edge
intersections and reversing cyclic tangents reject.

`resource.frame` is an ordinary rigid frame, defaulting to identity, mapping
resource-local samples into assembly coordinates. It is explicit and independent
of every assembly instance. Moving or snapping a resource-part instance does not
move the pattern. Resource resolution occurs after all candidate part edits, so
same-batch definitions and source-parameter updates feed the final candidate.

Generated members are named `NAME[0]`, `NAME[1]`, and so on in recipe order.
Structured `pattern_membership` exposes their indices. Names remain stable for
surviving indices when counts change; names do not imply persistent mesh IDs.
Direct bindings to generated members reject.

## Cyclic distances, counts and spacing

Let `L` be the sum of all f64 sampled chord lengths, including the last-to-first
chord. These are polyline distances, not analytic cubic arclength. For finite
authored offset `o`, let `w` be its canonical modulo-`L` value in `[0,L)`.
Positive and negative offsets move the whole layout cyclically; the source
samples and original frame seam remain fixed.

| Distribution | Members and gaps |
| --- | --- |
| Count `0` | No members and no cyclic gaps; source, axes and seam controls still validate |
| Count `1` | One member at `w`; its cyclic gap is `L` |
| Count `N >= 2` | Base distances `i*L/N`, wrapped after adding `w`; no endpoint duplicate |
| Spacing `s`, `closing_gap:"keep_spacing"` | `ceil(L/s)` members, or one if `s >= L`; base distances `i*s < L`; the final gap is `L-(N-1)*s` |
| Spacing `s`, `closing_gap:"require_exact"` | The represented f64 quotient `L/s` must be an exact integer in `1..1024`; no fitting or rounding |

Count expressions must evaluate to exact finite integers in `0..1024`. Spacing
must be finite and positive. Every cyclic gap must remain finite and positive;
collapsed gaps or a member outside the strict base interval reject. There is no
clamp, retry or tolerance adjustment to force a layout to fit.
Wrapped station distances must also remain finite, distinct and inside `[0,L)`;
rounding to `L` or another station rejects instead of being repaired at the seam.

`station.distance` is the canonical wrapped source distance, so distances can
decrease when recipe order crosses the seam. `cyclic_gaps` remains in generated
index order and includes the last-to-first gap. Gaps describe forward cyclic
distance and retain the distribution's pre-offset values. The report's `spacing`
is `L/N` for a nonempty count distribution, the requested `s` for spacing, and
null for count zero.

## Tangents, frame transport and seam closure

Every knot uses its incoming chord tangent, including distance zero, which uses
the closing chord. A station strictly inside a chord uses that chord's constant
tangent. The seam can therefore have a nonzero sampled tangent corner even when
the authored cubic has aligned endpoint derivatives. `tangent_seam_angle` reports
the angle between last and first chords in radians; it is separate from frame
transport closure and does not certify analytic continuity.

Source forward is normalized and source up is projected perpendicular to it and
normalized, matching open-path alignment. Collapsed or parallel directions reject
under the existing `1e-12` length guard. `fixed_up` projects `target_up` against
every chord tangent; an unusable projection rejects even on an unoccupied chord.
Its seam residual and closure-error reports are null. Both seam policy shapes
are accepted with their normal control validation, but no transported-frame
correction or closure test applies to fixed-up frames.

`transported` seeds up by projection onto the first chord and applies minimal
rotations through every chord and the last-to-first corner, including chords
without a member. Consecutive tangents with dot product at most `-1 + 1e-10`
reject. The signed right-handed angle from initial up to returned up about the
first tangent is `raw_residual_roll`, in radians.

`seam.kind:"distribute"` applies right-handed correction
`-raw_residual_roll*d/L` about the station tangent, anchored to the original
source seam. At canonical distance zero, the incoming seam frame evaluates this
correction at `d=L`. Changing layout offset does not change the correction's
origin. `seam.kind:"require_closure"` supplies no distributed correction; it
rejects when the absolute raw residual exceeds the explicit finite nonnegative
tolerance in radians. `corrected_closure_error` is the absolute angular residual after
the full cyclic return transport and any correction, also in radians.

Authored `roll` is then applied once per station with the existing path sign:
for forward `f` and corrected up `u`, positive roll `r` gives
`u' = cos(r)*u + sin(r)*cross(u,f)`. This differs from the sign convention used
to describe right-handed seam correction. Roll does not accumulate around the
loop.

Alignment maps the source basis to the target basis and its `anchor` to the
station point. The evaluated common source-local base adjustment composes after
alignment. As with open paths, resource sampling, expressions, distances, frames,
roll and composition retain authored f64 arithmetic before one checked conversion
to an ordinary f32 rigid frame under explicit `tolerance`. Resource and base
frames are already ordinary represented frames. Finite/range, nonzero-underflow,
proper-rotation and placed-geometry guards remain in force.

## Complete reference example

This fresh `target/release/mesh-cli run --reference` session defines a four-span
rounded planar loop and one reusable box source. Four members lie at the four
axis endpoints; their spacing is measured along the sampled cyclic polyline.

```jsonl
{"command":"asset_begin","expected_revision":0}
{"command":"asset_apply","expected_revision":0,"request_id":"closed-loop","commands":[{"command":"define_part","name":"track","program":{"version":1,"parameters":{},"steps":[{"name":"loop","action":{"kind":"define_closed_curve","spans":[{"control_points":[[2,0,0],[2,1,0],[1,2,0],[0,2,0]],"segments":8},{"control_points":[[0,2,0],[-1,2,0],[-2,1,0],[-2,0,0]],"segments":8},{"control_points":[[-2,0,0],[-2,-1,0],[-1,-2,0],[0,-2,0]],"segments":8},{"control_points":[[0,-2,0],[1,-2,0],[2,-1,0],[2,0,0]],"segments":8}]}},{"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}]}},{"command":"define_part","name":"unit","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.2,0.2,0.2]}}]}},{"command":"set_patterns","patterns":[{"name":"ring","part":"unit","base_frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":1e-05,"pattern":{"kind":"closed_path","resource":{"part":"track","name":"loop","kind":"curve","frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}},"distribution":{"kind":"count","count":{"kind":"literal","value":4}},"offset":{"kind":"literal","value":0},"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"transported","roll":{"kind":"literal","value":0},"seam":{"kind":"distribute"}}}]}]}
{"command":"asset_inspect_closed_path_pattern","expected_revision":1,"pattern":"ring"}
```

For a spacing layout, replace `distribution` with
`{"kind":"spacing","spacing":{"kind":"literal","value":1},"closing_gap":"keep_spacing"}`.
The remaining closing gap is retained explicitly rather than fitting that final
gap to the requested spacing.

## Inspection, preview and persistence

`asset_inspect_closed_path_pattern` requires current `expected_revision` and
retained `pattern` name. Its complete report appears directly inside JSONL
`result`, with `entity_scope:"published_asset"`, asset identity/revision,
resource definition and resource-part `source_document_id`/`source_revision`,
plus `instance_part`, `instance_document_id` and `instance_revision` for reused
geometry. It reports `length`, `authored_offset`, `wrapped_offset`, effective
`spacing`, `cyclic_gaps`, `seam`, and `stations`. Stations contain `index`,
`instance`, canonical `distance`, f64 assembly-coordinate `position` and
`tangent`, and final ordinary `frame`. The seam report retains its policy and the
three angular diagnostics described above.
The report's `coordinate_space` is `"asset"`.

Inspection is read-only CPU diagnostic work, including in GPU construction
sessions. Stale requests return no station report. `asset_inspect` also exposes
`closed_path_patterns` keyed by pattern name. Recipe indices are not mesh IDs;
any mesh reference requires current asset identity/revision and the relevant
part document identity/revision, with lossless u64 handling.

`asset_preview.changes.closed_path_patterns` supplies candidate station/gap/seam
reports with `entity_scope:"unpublished_asset_candidate"`, candidate asset
revision and candidate source identities/revisions. These describe discarded
private state and must not be treated as current published references. Preview
also reports affected parts, moved members and membership additions/removals.
Invalid sources, layout/closure failures or stale previews return `valid:false`,
no changes and a diagnostic. Published geometry, placements, history and request
ledger remain unchanged. Preview supplies no commit token; apply the same
commands with current revision and request ID to publish atomically.

Closed patterns share the existing limits of 128 patterns, 1,024 authored plus
generated instances, and 4,096 expression nodes with depth at most 32. Source,
name, command and native-file bounds remain those of local assets. The native
`closed_asset_patterns_v1` capability is required wherever closed definitions
occur in retained current state, snapshots or commands, including undone
history. Recovery re-evaluates source-dependent cyclic frames against retained
placements and verifies transaction recipes. Earlier open-path and other asset
checkpoints retain their existing requirements.

The [adjustable hatch fixture](examples/closed-asset-patterns/hatch.json) shares
one closed cubic with a seal sweep and repeated clips, retaining one unchanged
clip source. Its [workflow guide](examples/closed-asset-patterns/README.md)
describes the independent cyclic arithmetic, atomic width/height/count/offset
edit, selected static clearance checks and native recovery procedure. Run the
driver with a separately built current CLI and a fresh output directory:

```sh
python3 scripts/verify_closed_asset_patterns.py --out artifacts/local/my-closed-asset-patterns
```

These are independent rigid instances. Valid cyclic layout does not weld parts,
certify continuous or all-pairs clearance, or validate clearance during motion.
Selected static pairs remain available through the optional
[`asset_inspect_clearance` contract](assembly-clearance.md). The recorded hatch acceptance (`artifacts/closed-asset-patterns/README.md`, archived)
contains focused CPU tests, the reference workflow and exact limitations. No
actual GPU or performance result is claimed.
