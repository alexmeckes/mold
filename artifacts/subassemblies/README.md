# Reusable subassemblies: recorded acceptance

Named groups retain shared prototype instances, whole part patterns, local origins,
mounting sockets and nested group instances. Group copies share source documents
and export meshes. See the [API guide](../../docs/subassemblies.md),
[comparison gallery](index.html), [summary](summary.json) and
[workflow report](workflow-report.json).

## Recorded checks

- **79 focused Rust tests pass:** 20 CLI, 41 document and 18 model tests,
  including 14 new subassembly tests. Coverage includes authored f64 composition,
  nonzero origins, nested frames/sockets, stable structured paths, empty staging,
  zero counts, precision/resource bounds, cycle rejection, private preview,
  native capability and semantic replay checks, and unchanged flat export behavior.
- **One first-attempt CPU reference wall workflow passes 69 requests.**
  Three nested hatch modules share four source meshes. Two copies use a linear
  group pattern; the service copy snaps to a wall socket.
- One atomic edit changes hatch width 2.4→3.0, height 1.6→2.0, clips per hatch
  8→12 and physical clip offset 0.10→0.25. The service copy also moves y=0.25,
  z=0.12 and rotates 12 degrees through its snap offset. The other two module
  origins stay exact. Total visible leaf instances change 31→43; clip instances
  change 24→36. Clip and wall source meshes, IDs, attributes, identities and part
  revisions remain exact. Plate and seal regenerate once as shared sources.
- Independent cubic samples, seal/plate volume formulas, box corners and rigid
  transforms check all source and placed vertices. Frozen gates are 1e-5 for
  coordinates/frames/clearance, 1e-12 for group arithmetic and 1e-6 for volume.
  Exact maximum errors are retained in [the summary](summary.json).
- Preview identifies twelve added clip paths, twenty-six moved existing paths,
  no removed paths, candidate source revisions and no publication. One undo/redo
  and one baseline-native reopen followed by the same edit recover exact sources,
  definitions and resolved hierarchy.
- GLBs retain six group nodes, proper parent-child local transforms and mounting
  socket nodes. Four source meshes are emitted once; every clip reuses one mesh.
  Decoded mesh buffers, hierarchy paths and world bounds pass.
- Two selected static clearance pairs pass per state: the first hatch's closing
  clip pair is approximately 0.59913→0.49524 against a 0.45 requirement, and
  wall/service plate is 0.18→0.30 against 0.15. No all-pairs or motion certificate
  is implied.
- A real earlier closed-pattern checkpoint loads/resaves byte-exactly. The
  guide's six-request reference example also passes; see
  [legacy recovery](legacy-recovery-report.json) and [example result](guide-example-report.json).

Root review caught empty-staging and legacy flat-export compatibility issues before
the build. They were fixed and covered by focused tests. All executed tests and
the workflow passed on their first attempt. One CLI test file received rustfmt-only
formatting after execution; its executed source and original formatting-check
output are retained. Engine source, fixture and numeric gates stayed unchanged.

Root inspected actual exported GLB geometry at one shared camera and scale;
[render metadata](render-report.json) records the settings and hashes. The wall is
unperforated, and the hatch parts are deliberately separate: filled faceted plates,
swept seals and box clip proxies. This demonstrates shared modeling and placement,
not finished mechanical fit or welding. Exported base colors use simplified shading; the renders do not establish PBR
or UV quality. Serialized f64 hierarchy evaluation does not certify a particular
game engine's GPU transform precision.

[Compressed evidence](evidence.tar.gz) retains test/protocol logs, native files,
source snapshots/hashes, independent preflight and driver inputs, without compiled
binaries. [File hashes](files.json) identify retained outputs. Disposable raw output
was removed after archive verification. No actual GPU, full-workspace or performance
suite ran. Optimization remains paused.
