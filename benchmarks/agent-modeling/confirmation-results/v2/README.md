# Second held-out game-modeling comparison

The kernel and Blender each passed all six builds, all six withheld edits and
all independent native reopens. Blender was faster on four pairs. The kernel
was faster on the ventilation elbow and roadside barrier. The median paired
kernel time was **9.2% longer**. The preregistered target required six kernel
wins and at least 25% less median paired time.

| Brief | Kernel build + edit (s) | Blender build + edit (s) |
| --- | ---: | ---: |
| Faceted guard shield | 212.0 | 120.8 |
| Wall-mounted machine support | 179.0 | 167.3 |
| Chamfered service doorway | 176.3 | 139.4 |
| Square ventilation elbow | 153.9 | 174.3 |
| Cast roadside barrier | 143.9 | 161.4 |
| Three-rise loading stair | 199.8 | 179.3 |

Trials compared fresh Sol 6.1 medium agents on a shared Mac, using the explicit
CPU reference kernel and headless Blender 5.1.1. Each agent started with one
brief and received the revision only after both original models, exports and
stage traces were frozen. Time includes discovery, self-checks and delivery.
There was one run per tool and brief. The two confirmation batches use different
tasks and kernel versions. The first batch produced zero kernel time wins and
three missed kernel edit deadlines. Both confirmations remain in the record.

The [scorecard](scorecard.json) has separate stage costs and acceptance. The
[run plan](plan.json) pins the executable, interface, order and earlier look.
The [independent source review](independent-native-review.json) records the
actual edits, identities and independent reopen checks for all twelve native
models. Each arm's JSON and archive retain source, export, grades, elapsed time
and trace digests. The full contestant traces are private local evidence. The
[supervisor scripts](supervisor-scripts.tar.gz) reproduce the scoring and archive
checks from the original run. All 48 submitted native/OBJ archive hashes and
all 24 stage timing summaries were checked.

[Quality gates](../../confirmation-v2/protocol.md) ·
[Frozen candidate interface](candidate-interface.tar.gz) ·
[First held-out run](../v1/scorecard.json)
