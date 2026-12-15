# Fifth held-out game-modeling comparison

Both tools passed all twelve timed stages and independent native checks. The kernel was faster on three of the six build-and-edit workflows. Its median paired time was 2.75% longer. The frozen target requires six wins and a median reduction of at least 25%. [Scorecard](scorecard.json) · [Decision rule](../../effectiveness-target.md)

| Game asset | Kernel build + edit | Blender build + edit | Kernel time saved |
| --- | ---: | ---: | ---: |
| Bent eight-sided tree trunk | 41.1 + 26.5 s | 51.0 + 42.0 s | +27.3% |
| Tapered cargo-pod hull | 51.8 + 26.7 s | 44.5 + 37.9 s | +4.7% |
| Faceted padded kneeling mat | 61.5 + 51.6 s | 62.4 + 40.2 s | -10.2% |
| Notched docking cradle | 46.5 + 30.9 s | 62.1 + 41.3 s | +25.2% |
| Lightning rune pickup | 48.1 + 40.0 s | 26.8 + 30.1 s | -55.2% |
| Chamfered puzzle block | 63.2 + 42.5 s | 56.7 + 39.2 s | -10.2% |

The lightning rune had the largest time gap. The kernel agent spent 48.1 seconds building a 28-triangle extrusion and 40.0 seconds revising one outline coordinate. It discovered multiple APIs, wrote separate checks, and repeated the outline on edit. The Blender agent built and edited the same geometry in 26.8 and 30.1 seconds. On the kneeling mat, a change to one ridge required five retained height edits and a newly authored check for the revised surface. [Rune construction and edit](c04-kernel.tar.gz) · [Mat construction and edit](c03-kernel.tar.gz)

Each workflow used fresh Sol 6.1 medium contestants on the same Mac, explicit CPU reference versus native headless Blender 5.1.1, one pair of timings per brief. Both tools had identical deadlines and physical tolerances. The six families include just one simple silhouette extrusion. The frozen interface matched the one that cleared the three-case development gate. Independent review checked native identity, meaningful local edits, geometry, and the fresh reopened outputs. All 24 stage reopens and timed outputs passed. [Plan](plan.json) · [Signed native reviews](independent-evidence.tar.gz) · [Independent scorecard](independent-scorecard.json)

This was the fifth held-out batch. Earlier batches used other candidates and briefs, with 0/6, 2/6, 2/6 and 6/6 kernel wins respectively. The fourth batch had a median reduction of 18.0%. The three disclosed development wins are reported separately. [Previous held-out batch](../v4/README.md) · [Development gate result](../../dimension-transfer/scorecard.json)
