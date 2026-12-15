# Overnight engine comparison

The original and final Rust releases used the same assets, edit sequences and quality policies. The table reports medians. A ratio above 1 means the final release took less time or used less memory.

Geometry planning, exact predicates and spatial reads ran on the CPU. The wgpu rows also executed modeling recipes on the GPU. Individual reports identify the adapter where available.

| Workload | Executor | Original | Final | Ratio | Samples per release |
|---|---|---:|---:|---:|---:|
| four-hole resize | CPU reference | 1967.7 ms | 107.93 ms | 18.2× | 8 |
| forearm · mesh quality | CPU diagnostic | 1.2118 ms | 0.4595 ms | 2.64× | 7 |
| forearm · full contact check | CPU diagnostic | 4.0999 ms | 0.44433 ms | 9.23× | 7 |
| forearm · load with retained history | CPU diagnostic | 180.86 ms | 15.567 ms | 11.6× | 7 |
| head · mesh quality | CPU diagnostic | 1.0294 ms | 0.38404 ms | 2.68× | 7 |
| head · full contact check | CPU diagnostic | 1.8307 ms | 0.13667 ms | 13.4× | 7 |
| head · load with retained history | CPU diagnostic | 516.07 ms | 44.162 ms | 11.7× | 7 |
| doorway · mesh quality | CPU diagnostic | 1.8605 ms | 0.61471 ms | 3.03× | 7 |
| doorway · full contact check | CPU diagnostic | 3.8227 ms | 0.28942 ms | 13.2× | 7 |
| doorway · load with retained history | CPU diagnostic | 270.46 ms | 23.752 ms | 11.4× | 7 |
| 1,376-face head · mesh quality | CPU diagnostic | 14.51 ms | 4.4764 ms | 3.24× | 7 |
| 1,376-face head · full contact check | CPU diagnostic | 22.928 ms | 1.8015 ms | 12.7× | 7 |
| 1,376-face head · load with retained history | CPU diagnostic | 1706.5 ms | 107.76 ms | 15.8× | 7 |
| archived solid · load | CPU reference | 1715.9 ms | 64.439 ms | 26.6× | 7 |
| archived solid · save | CPU reference | 1775.1 ms | 91.282 ms | 19.4× | 7 |
| canopy · load | CPU reference | 2731.2 ms | 81.865 ms | 33.4× | 7 |
| canopy · save | CPU reference | 2751.4 ms | 97.136 ms | 28.3× | 7 |
| shell first edit | CPU reference | 16.428 ms | 1.0135 ms | 16.2× | 7 |
| shell subsequent edits | CPU reference | 16.6 ms | 0.84233 ms | 19.7× | 77 |
| shell first edit | wgpu recipe + CPU planning | 22.831 ms | 4.7388 ms | 4.82× | 7 |
| shell subsequent edits | wgpu recipe + CPU planning | 20.478 ms | 1.5785 ms | 13× | 77 |
| 62-module hatch first edit | CPU reference | 93.501 ms | 13.333 ms | 7.01× | 7 |
| 62-module hatch last four | CPU reference | 94.797 ms | 13.59 ms | 6.98× | 28 |
| 62-module hatch final live RSS | CPU reference | 148.33 MiB | 98.469 MiB | 1.51× | 7 |
| 62-module hatch first edit | wgpu recipe + CPU planning | 99.666 ms | 17.642 ms | 5.65× | 7 |
| 62-module hatch last four | wgpu recipe + CPU planning | 97.337 ms | 15.036 ms | 6.47× | 28 |
| 62-module hatch final live RSS | wgpu recipe + CPU planning | 169.42 MiB | 117.19 MiB | 1.45× | 7 |
| forearm · first nearest-point query | CPU reference | 1.3605 ms | 0.57521 ms | 2.37× | 7 |
| forearm · 33 warm spatial requests | CPU reference | 35.53 ms | 0.88046 ms | 40.4× | 7 |
| forearm · 32 probes in one measurement | CPU reference | 33.846 ms | 0.7495 ms | 45.2× | 7 |
| forearm · resident memory before reads | CPU reference | 24.844 MiB | 25.141 MiB | 0.988× | 7 |
| forearm · resident memory after reads | CPU reference | 24.984 MiB | 25.344 MiB | 0.986× | 7 |
| 1,376-face head · first nearest-point query | CPU reference | 14.993 ms | 4.5048 ms | 3.33× | 7 |
| 1,376-face head · 33 warm spatial requests | CPU reference | 486.9 ms | 0.90417 ms | 539× | 7 |
| 1,376-face head · 32 probes in one measurement | CPU reference | 470.27 ms | 3.251 ms | 145× | 7 |
| 1,376-face head · resident memory before reads | CPU reference | 69.062 MiB | 71.297 MiB | 0.969× | 7 |
| 1,376-face head · resident memory after reads | CPU reference | 69.344 MiB | 71.484 MiB | 0.97× | 7 |
| six-port sweep construct | CPU reference | 338.76 ms | 17.635 ms | 19.2× | 7 |
| six-port sweep edit | CPU reference | 340.06 ms | 17.18 ms | 19.8× | 7 |
| six-port sweep construct | wgpu recipe + CPU planning | 384.89 ms | 22.869 ms | 16.8× | 7 |
| six-port sweep edit | wgpu recipe + CPU planning | 377.72 ms | 20.479 ms | 18.4× | 7 |

## Evidence

- [plate samples](samples/plate.json)
- [four-assets samples](samples/four-assets.json)
- [precise-native samples](samples/precise-native.json)
- [precise-shell samples](samples/precise-shell.json)
- [hatch-history samples](samples/hatch-history.json)
- [spatial-reads samples](samples/spatial-reads.json)
- [six-port-sweep samples](samples/six-port-sweep.json)

The shell workload records the first edit separately and pools subsequent edits. The other timing drivers exclude one warmup. Memory figures measure live resident size at the recorded checkpoint.

[Machine-readable comparison](comparison.json)
