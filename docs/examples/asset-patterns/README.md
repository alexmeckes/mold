# Adjustable vent fixture

[vent.json](vent.json) retains six independent ordinary source documents: four
housing rails, one reusable louver and one reusable mounting tab. Four fixed tab
instances and four housing instances surround a linear louver pattern. Width,
integer louver count and tilt in radians are shared controls. Optimization is paused.

Dimensions are in meters. The baseline is 1.40 wide and 1.40 high; the combined edit
sets width 1.80, count 7 instead of 5, and tilt 0.45 instead of 0.20 radians about
each louver's local X axis. The opening height remains 1.16. Louver center pitch is
`1.16 / (count + 1)`, starting at `-0.58 + pitch`. Louver depth is 0.16, thickness
0.025, and width is `width - 0.28`, leaving a 0.02 end gap at each upright.
Mounting source geometry and all four mounting placements remain exact.

The [driver](../../../scripts/verify_asset_patterns.py) consumes an already-built
CLI and refuses existing output directories:

```sh
python3 scripts/verify_asset_patterns.py --out artifacts/local/my-adjustable-vent
```

Default construction uses explicit CPU reference execution. `--gpu` selects the
actual configured GPU without fallback. The driver records the binary hash,
executor, exact JSONL traffic, baseline and edited standalone HTML viewers, GLBs,
snapshots, one native checkpoint and a machine-readable report. It never builds.

Independent authored arithmetic checks source box corners, closedness, orientation,
volume, world corners, count, center spacing and tilt under the fixed `1e-5`
position tolerance. The actual exported GLB position streams and matrices are
decoded; every louver node must share one mesh. Growth and shrink previews must
leave the complete published state unchanged. The published combined edit has one
undo/redo pair and one native reopen followed by the same edit.

Read-only CPU clearance checks select the first adjacent louver pair with a 0.07
minimum and the first louver/left upright pair with a 0.01 minimum. The independent
adjacent-gap expectation is `pitch * cos(tilt) - 0.025`; projected depth intervals
overlap for both authored states. The upright gap is 0.02. Requesting 0.03 for the
same upright pair must return a separated pair that fails the requested threshold.
Housing overlaps are intentional independent pieces and are excluded from these
selected checks. This example does not certify every pair or motion between poses.
