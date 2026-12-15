# Three reusable hatch modules on a wall

[wall.json](wall.json) is a standalone fixture for
[reusable subassemblies](../../subassemblies.md). The hatch geometry comes from
the earlier closed-loop fixture: a filled 32-gon plate, swept cubic seal and
reusable box clip. A separate unperforated wall sits behind them.

The `hatch` group references the plate/seal prototype instances and the entire
`clips` pattern. Its origin is at z=0.28. A `module` group nests that hatch at
z=0.28, preserving the original geometry coordinates, and exposes a mounting
socket. A linear group pattern places two modules at x=-4 and x=0. A third
`service` module snaps to the wall's x=4 socket.

One atomic edit changes width 2.4→3.0, height 1.6→2.0, clip count 8→12 and
physical clip offset 0.10→0.25 for every copy. The service module independently
moves y=0.25, z=0.12 and rotates 12 degrees through its snap offset. The two
patterned module origins remain fixed. There are 31→43 visible leaf instances,
with 24→36 clip instances sharing one source mesh. The four part documents are
never duplicated for group copies.

```sh
python3 scripts/verify_subassemblies.py --out artifacts/local/my-subassemblies
```

Build the current CLI separately. The driver refuses an existing output directory
and uses explicit CPU reference construction. Independent cubic samples, plate
and seal volume formulas, box corners and rigid transforms check every source
and placed vertex. Frozen tolerances are 1e-5 for positions/frames/clearance,
1e-12 for group arithmetic, and 1e-6 for volume. Group tolerance is a frame-component
conversion bound; the workflow separately measures world-coordinate error.

Preview checks twelve added clip paths, twenty-six moved existing leaf paths,
no removed paths, candidate source identities and no publication. The driver
checks shared GLB source buffers, parent-child paths, local matrices and sockets,
then one undo/redo and one baseline-native reopen with the same edit.

Selected static pairs are the first patterned hatch's closing clip pair (minimum
0.45) and wall/service plate (minimum 0.15; expected 0.18→0.30). The wall has no
openings and the parts have deliberate stand-off. This fixture demonstrates
shared modeling and placement, not finished mechanical fit, welding, all-pairs
collision certification or motion clearance. The driver makes no GPU or
performance claim. Optimization remains paused.
