# Fourth held-out game-modeling comparison

Kernel agents finished all six build-and-edit workflows faster than Blender agents. **Median paired time fell 18.0%.** Both tools passed all six initial builds and all six withheld edits, including independent fresh native reopens. The predeclared target requires at least 25% lower median time alongside six wins and full acceptance. [Exact scores](scorecard.json) · [Decision rule](../../effectiveness-target.md)

| Workflow | Kernel build | Kernel edit | Blender build | Blender edit | Total time saved |
| --- | ---: | ---: | ---: | ---: | ---: |
| Integral hatchet | 48.9 s | 31.9 s | 54.9 s | 39.4 s | 14.3% |
| Spacecraft stabilizer foot | 35.0 s | 53.9 s | 50.2 s | 45.6 s | 7.2% |
| Triple-slot drainage grate | 60.6 s | 39.1 s | 65.4 s | 45.4 s | 10.0% |
| Four-leg tavern chair | 50.6 s | 25.4 s | 77.1 s | 51.9 s | 41.1% |
| Trail direction marker | 43.7 s | 28.1 s | 53.4 s | 38.9 s | 22.2% |
| Octagonal courtyard planter | 40.6 s | 32.4 s | 53.3 s | 40.0 s | 21.7% |

One fresh Sol 6.1 medium agent used each tool on each brief. They worked on the same Mac with the explicit CPU reference kernel or headless Blender 5.1.1. Timing included discovery, modeling, export, self-checks and the completion response. The original native files were frozen before the hidden edits. Waiting between stages and external grading were excluded. The 720-second build and 360-second edit limits applied to both arms. All six pairs ran in the frozen order. [Run plan and interface hashes](plan.json) · [Protocol](../../confirmation-v4/protocol.md) · [144 grader controls](../../confirmation-v4/control-summary.json)

The independent reviewer checked original-file identity, substantive edits and the submitted and freshly exported triangle coordinates. All 24 native reopens reproduced the submitted triangle multisets. Quality checks covered topology, physical dimensions and finite surface and occupancy samples. Agents shared a host and followed directory isolation by instruction. Each case has one pair of timings. The hatchet, stabilizer foot and direction marker share a silhouette-extrusion construction despite belonging to different game-asset families. [Independent audit](independent-summary.md) · [Native and artifact checks](independent-final-audit.json)

The chair agent used fused boxes and checked every exposed grid panel. The grate agent wrote independent cap and opening checks for each stage. On the foot, the kernel build saved 15.3 seconds, but the edit took 8.4 seconds longer than Blender. The agent wrote a separate script to prove its guarded source edit and deliver the second-process export. [Chair evidence](c02-kernel.tar.gz) · [Grate evidence](c05-kernel.tar.gz) · [Foot evidence](c06-kernel.tar.gz)

Earlier batches used different briefs and candidate interfaces. V1 had zero kernel wins and three failed kernel edits. V2 had two wins with a median 9.2% longer time. V3 also had two wins and took 8.7% longer at the median. This fourth look and the limited construction diversity constrain any broader inference. The original modular wall and other disclosed development repeats are excluded from this score. [Earlier comparison](../v3/README.md) · [Development trials](../../../../docs/agent-modeling-benchmark.md)
