# Connected tree, shrub and grass workflow

The [recipe](../scripts/environment_plants.py) extends the unchanged baseline
[building-shell house](environment-building-shell.md) with a connected tree,
a quarter-scale shrub, asymmetric lobed/serrated leaves, five grass tufts and a
broad rosette. Eighteen reusable parts become 41 instances through 42 native steps.
The plants-only view filters the same assembly without changing source geometry
or instance placement.

[Frozen controls](examples/composable-plants/controls.json) contain baseline and
changed variants. Both branch graphs have two forks in different planes and three
capped foliage terminals. The root terminal is open. An open root flare ends at
Z=0.25, leaving a finite span to the tree's open collar at Z=0.5. A two-span
`curved_bridge` targets `edges.collar` and `edges.node.root.collar` and reuses
both eight-vertex loops; a live component selection then
includes graph, flare and bridge for staging and export. The shrub uses exactly
one-quarter scaling of authored positions/radii, with frame guides unchanged.

The changed case increases trunk/root dimensions, moves one branch terminal,
changes leaf margins/camber/twist and alters grass height/width. Derived foliage
frames follow the edited terminal. House geometry, connectivity, attributes and
placement must remain exactly unchanged under the fresh uniform allocation-ID
offset caused by program replacement. CPU and GPU IDs must still agree exactly
within each variant.

```sh
python3 scripts/verify_composable_plants.py --mode both --out artifacts/local/my-connected-plants
```

The driver freezes source/configuration and executable hashes before requests.
It checks private preview isolation, commit, replay, replacement-program
regeneration, live undo/redo, current-state checkpoint reopening, retired-request
rejection and both GLB views. Saved checkpoints retain editable document content;
assembly manifests remain external. Saving a current-state copy retires old replay
in that copy, while the live session keeps its history.

Independent geometry checks cover authored graph section rings and cap areas,
separate shared three-port fork cores, exact open-collar identities, root rings,
areas/volume/UV seam, and closed connected root-to-trunk topology. The collar oracle
checks its octagonal cylinder samples, area and volume, plus actual opposite edge
incidence shared with both neighboring surfaces. Leaf checks cover authored margin
points and UVs; rosette checks cover connected base/blade topology, exact strip
correspondence, tips, root attachments and oriented UV triangles. Existing house
roof, foundation, opening and stair checks remain active.

Position and UV bounds remain 0.0002; root/collar area and volume bounds are 0.0002.
These bounds are independent of CPU/GPU agreement. Frames are checked against
untouched authored f64 controls using exact nearest-even f32 identity plus the
existing position and Frame contracts. No targets are rounded or controls fitted
to resulting meshes.

Foliage remains separately instanced open sheets anchored at actual terminal cap
centers; it is not welded to the branch surface. Tree/shrub bases are deliberately
embedded below sampled ground centers, not terrain conforming. Tufts and the broad
rosette have shared sheet bases but no thickness. Assembly-wide foliage collision
freedom and dense canopy quality are outside this primitive-composition fixture.
Optimization remains paused. The retained verification (`artifacts/composable-plants/README.md`, archived)
records passing baseline/changed CPU-reference and actual Apple M5 Pro / Metal
runs, exact executor agreement, focused checks and the initial rejected collar
target. The full workspace runtime suite was not rerun. Visual review remains
unavailable because local browser use is disabled in Work settings; retained
viewers and GLBs are provided without claiming visual acceptance.
