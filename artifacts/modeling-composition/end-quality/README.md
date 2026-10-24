# Structured end-cap quality verification

Recorded October 24, 2026. Explicit CPU reference evaluation constructs both cages and **one actual kernel Catmull–Clark pass**, with all production f32, topology and fold bounds unchanged. This is geometry validation, not performance optimization. Source hashes were captured before execution and required to match afterward; the recorded sources also match the curated checkout. Raw mesh JSON is deterministically gzip-compressed without changing its uncompressed bytes.

The comparison preserves authored floor/outer half-widths 0.25/0.3125, magnitude 0.25, taper length 0.25, one wall knot offset/depth 0.03125/0.1875, zero Hermite endpoint slopes, floor/shoulder collars 0.09375/0.03125, and control 0.375. Both rib and channel signs and both ends are measured. Every variant is compared to the same physical transverse profile multiplied by the same Hermite longitudinal fade. No alignment, surface fitting or tolerance adjustment occurs.

The legacy operation is tested with zero and one annular row. The new operation uses zero annular rows, one additional coarse station on each longitudinal leaf rail shared through every profile band, and a five-by-two quad core with four regular interior controls. Those controls use bounded dyadic column placement with the authored pole control warping longitudinal spacing. The exact source boundary and outside fields are preserved. The shoulder accepts different even inner and outer sample counts without changing existing equal-count behavior.

Lower rib measurements against the **legacy one-row** baseline follow; complete zero-row/one-row/new reports, both signs and both ends are in [report.json](report.json).

| Physical sample region | Old → new RMS/max normal error, degrees | Old → new RMS/max height error |
| --- | --- | --- |
| lower_retained_floor (25×25) | 8.02544/26.66455 → 5.44258/21.31556 | 0.01426325/0.03539440 → 0.01048560/0.02319252 |
| lower_whole_floor (41×41) | 10.11081/32.04192 → 7.21617/25.42186 | 0.01601960/0.04488626 → 0.01101337/0.02355355 |
| lower_walls_and_floor (41×41) | 11.97714/39.03604 → 8.24571/34.92665 | 0.01880709/0.05153807 → 0.01253804/0.02994230 |
| lower_root_band (41×41) | 14.60155/39.51442 → 10.02175/35.53979 | 0.02063703/0.05160511 → 0.01052968/0.02993618 |

## Accepted result and limitations

RMS and maximum height and normal errors improve on the retained 25×25 floor region and the broader 41×41 floor, wall and root regions. **Raw normal variation does not uniformly improve.** On the retained floor grid, RMS variation rises 6.68280→6.91849 radians/unit and maximum variation rises 35.08504→49.15785. On the whole-floor grid RMS improves 9.06813→8.47101 but maximum worsens 61.09398→68.72873. Root-band RMS/maximum variation also worsen 13.21388/120.30565→14.30347/130.47360. The result supports better finite shape fit, not uniformly smoother shading, analytic continuity, continuous extrema, a limit-surface guarantee, or production-quality transitions in all cases. Visible pinching may remain. No shell/bend or GPU claim follows from this CPU report.

The initial core-only six-face structured template was rejected as a sufficient quality improvement: removing the annulus improved peak normal error only 26.66462→26.37174 degrees while worsening RMS normal error 8.02543→8.27378 and maximum raw variation. The accepted policy therefore adds conforming longitudinal samples through the surrounding cap collar, walls and shoulder collar, where the previous peak occurred. Rotated six-face layouts also failed to improve both RMS and maximum error. Those exploratory measurements remain disposable local work and are not substituted for the retained actual-kernel report.

One optional annular row at 0.5 still builds valid all-quad cages with 28 row and 20 core faces across two ends. On this small translated fixture, its subsequent subdivision correctly rejects the existing source-edge-relative f32 error bound. The focused regression tests preserve both the valid cage and this rejection; no precision bound is relaxed. Zero-row cages subdivide successfully for both depth signs. This is a fixture-specific rejection, not a claim that every row layout must fail.

## Reproduce

Run from the workspace root with the pinned toolchain, committed lockfile, and a fresh ignored directory:

```sh
python3 scripts/verify_blended_end_quality.py --out artifacts/local/my-blended-end-quality
```

The driver sets `CARGO_PROFILE_RELEASE_LTO=off`, invokes the two focused `mesh-model` review tests, retains the actual evaluated JSON meshes, and records its command, sources and input hashes. [kernel-tests.log](kernel-tests.log) records the two passing tests. [source-and-input-hashes.json](source-and-input-hashes.json) records uncompressed source/input hashes; [compressed-input-manifest.json](compressed-input-manifest.json) records retained gzip hashes and corresponding uncompressed hashes.
