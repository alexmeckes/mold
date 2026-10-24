# Branching quad detail junctions — verification

Recorded October 24, 2026, from baseline `880bd833c3544c18480285ee16d079b4833d1a0b`.
Three Sol 6.1 agents implemented model geometry, document/API integration and
acceptance checks. The root reviewed the code, corrected output-role ancestry,
reviewed the workflow visually, and ran the final workspace and export checks.
Runtime optimization remains paused.

## Implemented scope

`quad_detail_graph` creates shared T/Y/X relief on one bounded planar quad disk,
including signed recessed-channel to raised-rib transitions and nodal width controls.
It uniformly refines the whole component and blends compact influence fields along
the source normal. It does not construct analytic fillets or arbitrary curved bevel
networks. The exterior boundary geometry is fixed; its topology receives refinement.
See the [contract](../../docs/quad-detail-junctions.md) and
[editable forearm program](../../docs/examples/branching-forearm.jsonl).

Rust operations, named selections, lossless f64 Scalar programs, JSONL discovery,
count-checked semantic node targets, named outputs and native recovery are covered.
Capability `quad_detail_junctions_v1` guards all retained ledgers, including abandoned
replay records. Source UV0/UV1, color, material, shading, seam and crease transfer
has focused independent coverage.

Review added conservative continuous support clearance against boundary segments,
including signed cancellation cases. Review also replaced distance-based graph-role
inference with exact source-edge refinement ancestry. A valid dyadic grid with an
adjacent row only `2^-20` units away verifies that each graph role contains precisely
its own four refined edges and its original endpoint IDs. Field arithmetic was
unchanged by that correction.

## Forearm workflow

The complete acceptance driver ran with the explicit CPU reference executor and
**Apple M5 Pro / Metal**, without fallback. The same sheet contains an interior
raised rectangular rim, a recessed X and a channel attached to the rim at a T.
Independent graph incidence checks verify junction degrees three and four. Separate
model and actual-GPU tests cover a genuine 120-degree Y on a valence-three quad star.

The forearm has **1,024 cage quads → 2,176 closed shell quads → 8,704 subdivision
quads**. The source is bent 100 degrees before inward shelling at thickness 0.125.
Independent checks cover Euler characteristics, incidence, unchanged cage connectivity
after bending, shell offsets, all-quad subdivision and positive/negative relief.
The relief edit preserves original boundary geometry; bending subsequently transforms
the whole cage. All A/B perimeter samples remain fixed.

Initial stage mesh, viewer and GLB files are captured at the same revision, before
history mutations. Full-workflow parameter regeneration and undo/redo pass; restoring
the original parameters reproduces canonical geometry. The smaller flat graph
checkpoint saves, reopens and continues editing successfully. The full subdivided
history exceeds the existing **64 MiB native checkpoint bound**; its expected save
rejection leaves the mesh and revision unchanged. That limit was retained.

See the [workflow summary](summary.json), [reference report](reference/report.json),
[Metal report](gpu/report.json) and [retained-file manifest](retained-manifest.json).
Large workflow protocol/native ledgers and binary snapshots remain in ignored local
output. The gate's small smoke ledgers are retained compressed, with hashes in the
[compression manifest](check/compressed-manifest.json).
The [review manifest](review-manifest.json) fingerprints the changed source and docs.

Visual review confirms a continuous closed surface with soft ribs and channels.
Curvature variation remains, and this sampled relief does not produce sharp analytic
rails. The image below is the actual GPU stage snapshot.

![Reviewed Metal forearm](screenshots/forearm-metal.png)

## Measured transition quality

The A/B comparison keeps the source graph, width, refinement, topology, UV/material
fields, represented endpoint heights and boundary fixed. It changes two intermediate
signed depth controls from `(+0.2, -0.2)` to `(+0.1, -0.1)`. Maximum cage displacement
between variants is 0.100000002 model units; maximum finite subdivided displacement
is 0.09362844. This is an authored transition comparison, not automatic fairing.

The explicit attachment region contains 288 finite subdivision quads and 828 shared
triangle edges. Primary measurements use actual geometric triangle normals, including
stored quad diagonals. Secondary area-averaged quad normals are reported separately.
Known flat, 45-degree-fold and diagonal-warp controls check the measurement code.

| Finite sampled measure | Abrupt controls | Distributed controls |
| --- | ---: | ---: |
| Triangle-normal turn RMS, radians | 0.095956 | 0.068937 |
| Maximum triangle-normal turn, radians | 0.249218 | 0.243059 |
| Maximum within-quad normal jump, radians | 0.249218 | 0.129279 |
| Curvature-proxy RMS, per model unit | 1.226775 | 0.865905 |
| Maximum curvature proxy, per model unit | 4.183515 | 2.754273 |

Triangle-normal RMS improves **28.16%** in this region; maxima are reported so the
average cannot hide a worse peak. The finite geometric measurements are not analytic
limit-surface, global fairness or universal absence-of-pinching guarantees. They do
not compare the new uniform grid against the earlier route template with different
topology. Full precision values and correspondence audits are in the
[quality report](gpu/quality/report.json).

## Checks and provenance

The root's [final workspace gate](check/summary.json) passes **1,582 Rust tests,
zero failures and one existing ignored manual diagnostic**, strict workspace Clippy,
formatting, **31 Python tests**, release CLI build and reference/actual-Metal smoke.
The final gate and workflow binary hashes agree. The initial gate was superseded
while compiling after review found the graph-role issue; only final-source gate
results are counted here.

Focused agent checks passed eight model graph tests and six existing subdivision
tests with CPU reference execution, six document tests with its test-reference
executor, the reference JSONL example/rejection-recovery test, native capability order
and all historical-prefix migrations. Two actual Metal tests cover T/X shell and
subdivision plus the genuine Y. The full final-source gate repeats integration
coverage after review.

All eight retained CPU/Metal mesh pairs match exactly and all six GLB pairs are byte-identical.
All **12 GLB exports** pass glTF Validator 2.0.0-dev.3.10 with zero errors and warnings;
see the [export validation](gltf-validation.json) and
[executor comparisons](executor-comparison.json). Local documentation links and JSONL
syntax were checked. Both examples execute through focused tests or the complete
workflow driver; JSONL requests are checked individually, not only by process exit.

Rust 1.98.1 and the committed Cargo.lock were used. Release checks set
`CARGO_PROFILE_RELEASE_LTO=off`; Cargo profiles and runtime optimization were unchanged.
GPU results still include CPU planning and validation; no scaling or latency claim
is made, and no new Blender comparison is claimed.

## Reproduce

Use fresh output paths from the workspace root:

```sh
python3 scripts/check.py gpu --out artifacts/local/my-junction-gate
python3 scripts/verify_quad_detail_junctions.py --mode both --out artifacts/local/my-junction-workflow
```

The complete workflow can take several minutes because it validates regenerated
meshes and history on both executors. Retained evidence is never a scratch directory.
