# Curved profile sections and smooth endings

`quad_profile_network_curved` creates explicit sampled wall cross sections,
smooth taper depth envelopes and authored quad rows at the ends of an individual
straight rib or channel. It is a separate operation; existing profile network and
refined network operations retain their replay behavior. Optimization is paused.

Discover `describe_operation` with `operation:"quad_profile_network_curved"`
before constructing requests. Direct operations take `faces`, `edges` and `params`
in `parameters`. Named-selection operations take a separate `graph` selection name
and `params`; the primary selection contains faces. Scalar program edits use a
separate count-checked `graph` target and `params`. Require exactly one graph edge
and independently bound the face target. Resolve outputs again after regeneration;
references are revision scoped, and clients must preserve u64 IDs losslessly.

The source is a bounded convex planar quad disk with one interior straight graph
edge. Both ends must fit the taper and collars inside the source disk. Branches,
turns, boundary mouths, section stations, legacy support fractions and other cap
kinds reject explicitly. This operation does not extend curved sections through
junctions or build arbitrary curved networks.

`params.refined` retains the existing profile width, floor width, signed depth,
maximum displacement and mandatory floor/shoulder collar controls. Its cap must be
`{"kind":"taper","length":...}`; legacy `cap_pole` must be null. See
[profile transitions](profile-transition-controls.md) for the collar contract.

For example, the receiver's `params` are:

```json
{
  "refined": {
    "profile": {
      "width": 0.3125, "floor_width": 0.25, "depth": 0.25,
      "support": [], "stations": [], "max_displacement": 0.25,
      "cap": {"kind": "taper", "length": 0.25}
    },
    "floor_collar": 0.09375, "shoulder_collar": 0.0625,
    "cap_pole": null
  },
  "wall_profile": [{"offset": 0.03125, "depth": 0.1875}],
  "end_blend": {
    "row_spacing": [0.5], "body_slope": 0.0, "tip_slope": 0.0,
    "pole": 0.375
  }
}
```

`wall_profile` contains one through eight `{offset,depth}` knots. Offset is a
physical distance from the floor rail and lies strictly inside
`width-floor_width`; offsets increase and signed depths progress strictly from the
floor toward zero. The sampled wall rows form a polyline section, not an analytic
curve. Rib and channel signs use the same signed depth convention.

`end_blend` contains `row_spacing`, `tip_slope`, `body_slope` and `pole`.
`row_spacing` authors up to four increasing fractions for homothetic annular
cap-floor rows toward the cap center, with gaps of at least 0.05 and a final fraction at most 0.8. The slopes are derivatives of normalized depth along normalized
root-to-tip distance: body depth is one and tip depth is zero. Both lie in
`[-3,0]`, with total magnitude at most three. Zero slopes produce cubic smoothstep;
`-1,-1` gives linear depth. The authored taper length is the common
root-to-tip fade distance for every wall row; legacy lateral cap extent remains,
so extended wall tips lie on the source surface. Linear slopes match legacy floor
taper and body rails, while wall-cap depths use this new section policy. Pole placement lies in `[0.25,0.75]`.
These are cap-floor annuli; they do not add longitudinal stations or propagate
wall rows. Intermediate annular vertices have valence four. Each inner core
interface retains one valence-six vertex and four valence-three vertices, plus
two controlled valence-three poles per cap.
These finite samples and quad templates do not imply analytic tangent continuity
of a subdivision limit surface.

Every generated vertex samples the product of its transverse wall-section depth
and the same longitudinal Hermite envelope. The taper length is measured from
each graph endpoint to its floor tip, independently of transverse width. Expanded
outer contour tips keep their original XY placement but lie flat beyond that
interval. This intentionally differs from the legacy wall-cap depth interpolation.

All geometric controls retain f64 through Scalar programs and native persistence.
Source fields, displacement, represented precision, folds and resource limits are
validated before atomic publication. Native checkpoints require
`curved_profile_sections_v1`, including intent retained in history and request
receipts. CPU planning and publication validation remain separate from configured
recipe execution; reference execution must be requested explicitly.

Use named `faces`, `walls`, `floor`, collar and taper roles for subsequent work,
and consume annuli through `end_blend_rows`, cores through `end_blend_core`,
and individual annuli through `end_row_N` (zero-based). The combined `tapers` role
includes both annuli and cores. Face roles can
combine disconnected regions: count-check a single local disk before downstream
fairing. Shelling and subdivision retain their independent limits.

The [connected receiver example](examples/curved-profile-receiver.jsonl) exercises
these sections in an editable asset. The
[verification driver](../scripts/verify_curved_profiles.py) records configured
execution, native continuation and geometry checks in a fresh local directory.
Its measurements describe finite represented geometry and do not establish a
performance or analytic continuity guarantee.
See the recorded verification (`artifacts/curved-profile-sections/verification.md`, archived)
for CPU/Metal parity, recovery, fixed-view captures and the measured shape tradeoffs.

The receiver forms the legacy channeled sheet into a centered `0.0625` shell first,
then adds the curved rib on its flat outer patch at `z=0.03125`. The rib is a solid
raised feature, not a uniform-thickness formed rib. Its outer/floor half-widths
remain `0.3125`/`0.25`, depth `0.25`, and taper length `0.25`; wall offset/depth is
`0.03125`/`0.1875`, with zero endpoint slopes and one cap-floor inset at `0.5`.
The end-pole parameter regenerates the inner topology placement without changing
connectivity. Centering, rigid orientation, bend and subdivision follow the completed
solid. A narrower `0.25` inset failed the existing source-edge-relative f32
subdivision bound; the wider row is an authored topology choice, not a relaxed bound.

Shelling the curved rib afterward rejected tested final layouts under the existing
triangle-reversal and feature-relative f32 checks. No bounds were relaxed.
The driver separately compares open diagnostic subdivision surfaces on the same
physical XY grids against the new Hermite target; it does not treat the old
formed-shell receiver and the new solid-rib receiver as identical constructions.
