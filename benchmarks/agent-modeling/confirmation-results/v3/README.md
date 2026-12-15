# Third held-out game-modeling comparison

The kernel was faster on two of six paired workflows. Median paired build-plus-edit time was 8.7% higher than native Blender. The agents passed 24/24 timed stages and 12/12 retained source edits.

| Game model | Kernel build | Blender build | Kernel edit | Blender edit | Kernel total | Blender total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Asymmetric loading ramp | 47.6 s | 52.9 s | 47.4 s | 33.5 s | 95.0 s | 86.4 s |
| Crenellated parapet | 57.2 s | 95.7 s | 46.5 s | 40.2 s | 103.8 s | 135.9 s |
| Open utility shelf | 70.7 s | 58.1 s | 42.7 s | 38.9 s | 113.4 s | 97.0 s |
| Flat fork key | 58.9 s | 72.6 s | 34.4 s | 69.1 s | 93.4 s | 141.8 s |
| Octagonal energy crystal | 55.8 s | 54.6 s | 42.8 s | 37.1 s | 98.6 s | 91.7 s |
| Cross bored junction block | 89.1 s | 79.1 s | 63.1 s | 53.8 s | 152.2 s | 132.9 s |

The modular wall was the original development baseline. This third confirmation used six new briefs across five families, one fresh Sol 6.1 medium agent per tool and brief, the explicit reference kernel and headless Blender 5.1.1 on the same Mac. Tool assignment order was balanced. All six pairs used the same time caps, delivery requirements and geometry checks. Agents selected their own construction and checks. External grading and inter-stage waits were excluded. Supervisor native reviews and other local tasks shared the host. Isolation relied on separate instructed directories. Surface and occupancy checks sample the exported mesh at finite points.

Confirmation v1 produced zero kernel wins and three failed kernel edits. V2 produced two wins and a 9.2% longer median at equal acceptance. The batches used different tasks and candidates. The decision rule requires six wins and at least a 25% lower median at equal quality. These three looks limit statistical interpretation.

[Timing and acceptance](scorecard.json) · [Native source reviews](independent-native-review.json) · [Frozen run plan](plan.json) · [Curator controls](../../confirmation-v3/control-summary.json)
