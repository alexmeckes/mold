# Editable oval hatch with a closed clip pattern

[hatch.json](hatch.json) retains three independent ordinary sources: a swept
closed seal, a filled 32-sided hatch plate and one box clip proxy. The seal's
named `oval` closed cubic resource supplies both the seal sweep and the closed
instance pattern. Resource placement and the seal/plate instance frames are
identity, with zero source pivots and no staging translations. Optimization
remains paused.

The oval uses four cubic spans with control factor `0.5522847498307936` and eight
fixed intervals per span: 32 distinct stations around the loop. Width and height
set its two diameters; every point has Z `0.4`. The seal sweeps a `0.08 × 0.08` m
square using `closed_sweep_resources`, initial profile up along Z and zero twist
turns. Its rings use averaged neighboring unit-chord tangents, and its final
interval reuses the first ring's vertices.

The plate is an explicitly separate 32-sided ellipse-shaped polygon with radii
`width/2 - 0.14` and `height/2 - 0.14`, swept along a straight Z path from `0.28`
to `0.34`. Its shape is defined by trigonometric polygon samples; it is not the
same boundary as the sampled cubic seal. Shared width and height parameters
regenerate both ordinary programs. There is no inferred contact or weld between
these independent parts.

Each clip source is an unchanged `0.10 × 0.12 × 0.10` m box centered at local
`(0,0,0.14)`. Local X follows the incoming sampled chord, local Z stays upright,
and roll is zero. Clips span Z `0.49..0.59`; seal tops are at `0.44`, leaving an
intentional 0.05 m vertical gap. The boxes are clip proxies, without a finished
mechanical latch or mechanical-fit claim.

One atomic parameter edit changes width `2.4 → 3.0` m, height `1.6 → 2.0` m,
clip count `8 → 12` and physical start offset `0.10 → 0.25` m. Count distribution
places `N` stations at equal cyclic distances `L/N` with no duplicate endpoint.
The offset is a distance modulo sampled length, not an angle. The inspector
reports all cyclic gaps including last-to-first. An explicit `distribute` seam
policy is retained; this fixture's `fixed_up` frames report no transported roll
residual or correction. Their tangent seam angle still describes the polyline's
closing turn. Nonplanar transported seams belong to focused core tests.

Run from the workspace root after building the current CLI separately:

```sh
python3 scripts/verify_closed_asset_patterns.py --out artifacts/local/my-closed-asset-patterns
```

The driver uses CPU reference construction, never builds the executable and
refuses an existing output directory. It freezes the fixture, binary hash and
comparison gates before modeling and retains any failure transcript/report.
Outputs include baseline/edited source meshes, station reports, assemblies,
standalone HTML viewers, GLBs, a baseline native checkpoint, final inspection,
the JSONL transcript and `report.json`.

Independent Python arithmetic evaluates each authored cubic and the closed
polyline lengths. It checks every station position, incoming chord, physical
offset, full orientation matrix and all cyclic gaps against the current report.
It independently constructs every seal ring and plate vertex, integrates the
polygonal annular seal volume and the 32-gon plate area times thickness, and
checks closed oriented source incidence (seal genus one, plate/clip genus zero).
Clip corners, source geometry and overall assembly bounds use a fixed `1e-5`
coordinate/frame gate; f64 station and cyclic-gap comparisons use `1e-12`, and
source volumes use `1e-6` m³. Unit axes are not compared by exact floating-point
arithmetic.

The independent sampled loop lengths are approximately `6.3368249920` and
`7.9210312400` m. Cyclic pitches are approximately `0.7921031240` and
`0.6600859367` m. Independent rectangle distances predict closing clip-pair gaps
of approximately `0.5991326942` and `0.4952365456` m. Selected clearance inspection
requires the last/first clip pair to exceed `0.45` m and `clips[0]`/seal to exceed
`0.04` m, with the latter's authored expected distance `0.05` m. All cyclic
station gaps are inspected; these two physical clearance checks do not certify
all-pairs clearance or swept motion.

The driver decodes exported POSITION streams and node matrices and requires all
clip nodes to share one source mesh. A private preview must report the changed
seal/plate, changed clip placements and four added members while leaving current
inspection, source meshes, assembly and station reports exact. Clip source mesh
content, IDs, attributes, document identity and revision remain exact after the
edit. One undo/redo cycle and one native reopen followed by the same parameter
edit must recover exact source meshes, retained definitions, assemblies and
current station/seam observations.

The plate lowers overall minimum Z to `0.28`; maximum Z is `0.59`. Independent
preflight bounds and every cyclic rectangle separation are retained with the
workflow evidence. This is sampled polygon modeling, not analytic ellipse
geometry or analytic arclength. CPU diagnostics surround CPU reference
construction here; no actual GPU, performance or visual acceptance is implied.
See [asset patterns](../../asset-patterns.md),
[closed curve consumers](../../curve-driven-modeling.md),
[local parts](../../local-parts.md) and
[shared parameters](../../parametric-assets.md) for the surrounding contracts.
