# Surface-driven asset instances and sockets: recorded acceptance

Surface patterns place reusable part instances on selected target geometry.
Geometry-derived part-local sockets drive existing snapped instances. The
[API guide](../../docs/surface-asset-attachments.md), [gallery](index.html),
[workflow report](workflow-report.json) and [summary](summary.json) document the
implemented contract and recorded scope.

## Results

- **52 unique focused Rust tests pass:** 14 CLI, 29 document and 9 model tests,
  including 13 new surface-attachment tests. Coverage includes explicit target
  frames, source anchor/base/roll composition, nonorthogonal source directions,
  projection misses and ambiguous edges, source witness triples, socket conflicts
  and removal, shared resource budgets, private previews and native recovery.
- **One first-attempt CPU reference cover workflow passes all 90 requests.**
  Changing bow control 0.6→1.0 regenerates the cover and updates six fastener
  placements and a socket-mounted bracket. Fastener and bracket meshes, IDs,
  attributes, document identities and part revisions remain exact.
- Independent cubic/ring/facet arithmetic checks every source vertex, projected
  contact, normal, attachment frame, transformed corner and bounds. Maximum source
  coordinate error is `1.123e-7` and world-corner error is `6.838e-8`, both under
  the frozen `1e-5` gate. Maximum volume error is `4.481e-8` under `1e-6`.
  Contact barycentrics reconstruct represented points within `3.220e-15`, under
  the `1e-12` arithmetic gate. Witness checks use explicit source vertex triples,
  not selected-domain triangle indices into the full source mesh.
- Both exports contain three source meshes; all six fastener nodes share one
  mesh. Decoded GLB source positions match source meshes exactly. Preview leaves
  published state unchanged, and one undo/redo plus one native reopen followed
  by the same edit recover exact sources, placements and definitions.
- Two selected clearance pairs pass in each state: cover/fastener is about
  0.06 m against a 0.05 m requirement; cover/bracket is about 0.10 m against
  0.09 m. These are selected static checks, not an all-pairs or motion certificate.
- An actual earlier curve-pattern checkpoint loads and resaves byte-exactly;
  see [legacy recovery](legacy-recovery-report.json). The guide's complete
  four-request JSONL example also passes on explicit CPU reference.

The first focused run stopped at a CLI test assertion comparing the enclosing
asset revision across a successful edit. The source mesh and part revision were
already exact. The corrected test explicitly checks asset revision advancement,
unchanged part revision, and exact equality of all remaining source fields;
preview still requires the full response to remain exact at the same revision.
Only the test changed. Initial and corrected logs and test sources are retained;
engine code, binary, authored fixture and numeric gates were unchanged.

Root inspected actual exported geometry in both states at one shared camera and
scale. The faceted cover and seven detail placements are visible; selected gaps
are established by the numerical checks. [Render metadata](render-report.json)
records settings and GLB hashes. Neutral shading does not establish material or
UV appearance. Fasteners and bracket are simple box fixtures with intentional
stand-off, not joined geometry or a finished mechanical fit.

The [compressed evidence](evidence.tar.gz) retains protocol logs, native files,
focused tests, the original failed assertion, source snapshots and independent
preflight calculations. It excludes compiled binaries. [File hashes](files.json)
identify retained outputs. The workflow uses directional projection, hit-triangle
normals and zero roll; focused tests cover other stated frame/ambiguity cases.
No actual GPU, full-workspace or performance suite ran. Optimization remains
paused; previous retained evidence was not modified.
