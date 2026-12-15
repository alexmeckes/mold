# Seventh held-out agent modeling comparison

The kernel won one of six pairs and took **20.69% longer** at the paired median.
Both tools passed all twelve build and hidden-edit stages, including independent
native review. The target of six wins and at least 25% lower median time is unmet.
[Scorecard](scorecard.json) · [Fixed target](../../effectiveness-target.md)

| Game asset | Kernel build + edit (s) | Blender build + edit (s) | Kernel time saved |
| --- | ---: | ---: | ---: |
| Twisted impeller core | 86.5 + 62.2 | 66.6 + 57.7 | -19.6% |
| Four-well coffer tile | 95.1 + 53.1 | 74.4 + 49.3 | -19.7% |
| Four-prong caltrop hazard | 82.5 + 58.6 | 63.2 + 49.6 | -25.1% |
| Three-spoke valve handwheel | 137.6 + 68.7 | 76.4 + 56.4 | -55.4% |
| X-braced bridge panel | 84.4 + 54.9 | 82.9 + 64.4 | +5.5% |
| Ridge tile with wildlife tunnel | 147.9 + 71.0 | 115.7 + 64.3 | -21.6% |

The handwheel was the largest loss. Its kernel agent encountered a rejected
plane-profile construction and an unsupported Python Parameter multiplication,
then recovered with an indexed construction. Both failed attempts and recovery
are charged. The other custom-mesh tasks also required bespoke construction and
checking scripts. The bridge panel was the sole kernel win.
[Handwheel kernel artifacts](c01-kernel.tar.gz)

Each pair used fresh Sol 6.1 medium agents, explicit CPU reference execution
and native headless Blender 5.1.1 on the shared Mac. Initial and revised stages
have fixed 720/360-second caps. Time includes discovery, authoring, export,
self-checking, sealing and the final response. External grading and between-stage
waiting are excluded. The candidate was frozen before any task disclosure.
All six fixed tasks ran in the published order, and both initial artifacts
were frozen before either hidden edit was revealed.
[Plan](plan.json) · [Independent scorecard](independent-scorecard.json) ·
[Native reviews and host load](independent-evidence.tar.gz)

The independent reference package needed a triangulation correction before
contestants ran. Its original failed positive control and focused correction
are retained. Package review found one stale wrong-stage control input and
independently checked the final reference against that contract, which rejected
as required. The historical contract baseline was reconstructed from the one-time
authoring expression. Finite surface sampling limits the grading claims.
[Curator records](../../confirmation-v7/curation-provenance.md) ·
[Independent package review and addendum](curation-review.tar.gz)

The development test for this candidate won three disclosed pairs with a
32.51% median reduction. That advantage did not generalize to this batch.
Six earlier confirmation looks produced 0/6, 2/6, 2/6, 6/6, 3/6 and 4/6 wins.
The earlier six-win batch fell below the 25% time threshold. Shared-host variation
and repeated looks limit broader inference.
[Development result](../../literal-plane-development/README.md) ·
[Previous batch](../v6/README.md)
