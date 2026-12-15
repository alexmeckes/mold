# Sixth held-out agent modeling comparison

Fresh agents using the kernel won four of six build-plus-edit workflows and
used 17.2% less time at the paired median. Both tools passed all twelve stages.
The target requires six wins and at least 25% lower median paired time.
[Scorecard](scorecard.json) · [Decision rule](../../effectiveness-target.md)

| Game asset | Kernel build + edit (s) | Blender build + edit (s) | Kernel time saved |
| --- | ---: | ---: | ---: |
| Crescent quest token | 38.1 + 31.2 | 50.1 + 44.4 | +26.7% |
| Faceted mushroom | 50.1 + 32.5 | 61.8 + 40.4 | +19.2% |
| Gabled roof with integral chimney | 52.5 + 37.6 | 67.6 + 38.6 | +15.1% |
| Three-toed robot foot | 76.7 + 41.8 | 63.5 + 36.4 | -18.5% |
| Wedge-depth oval mooring link | 52.3 + 38.8 | 49.0 + 35.9 | -7.3% |
| Angular field boulder | 44.4 + 38.9 | 71.4 + 61.9 | +37.5% |

The largest kernel win was the boulder. Its agent edited a single retained
summit coordinate. The largest loss was the robot foot. Its agent read several
SDK guides, authored the box dimensions twice in separate construction and
checking scripts, and wrote additional receipt and hash checks. The mooring
link agent patched three affine offsets to move one edge on the inclined face.
[Foot build and revision](c05-kernel.tar.gz) · [Link build and revision](c03-kernel.tar.gz)

Each pair used fresh Sol 6.1 medium contestants, explicit CPU reference and
native headless Blender 5.1.1 on the same busy Mac. The time includes agent
discovery, construction, local checking and the withheld revision. Both original
and revised exports also passed an external geometry grader and independent
native review. The two status messages from the Blender token agent received
no reply or modeling guidance. There was one run per tool per brief.
[Fixed plan](plan.json) · [Independent scorecard](independent-scorecard.json) ·
[Native reviews and host load](independent-evidence.tar.gz)

Earlier held-out batches used other briefs and candidates. The kernel won
0/6, 2/6, 2/6, 6/6, and 3/6 respectively. The disclosed development comparison
for this candidate had three wins and a 26.6% median reduction. The development
runs are excluded from this score. [Development results](../../relief-hull-development/scorecard.json) ·
[Previous held-out batch](../v5/README.md)
