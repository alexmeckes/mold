# Topology editing primitives and armor panel

This milestone adds `triangulate_faces`, `triangles_to_quads`, `vertex_slide`,
`rip_edges` and `rip_vertices` through direct Rust operations, named document
selections, editable programs and JSONL discovery. Optimization remains paused.

## Contracts and review

Triangle conversion publishes the existing represented triangles, including stored
quad diagonals and holed polygon triangulations. Joining compatible triangle pairs
retains the original diagonal even when the quad is planar, preserving non-affine
corner fields. Protected seams, creases and discontinuous fields reject. Named holes
become named boundary-edge roles when their logical face is replaced with triangles.

Slides move selected vertices along explicit adjacent unselected source rails;
document/program directions must resolve exactly one rail per vertex. Stored quad
diagonals survive; ordinary affected polygons must remain planar. Rips duplicate
only the selected side's vertex fans and require nonzero separation. Both old and
new fans must remain manifold. They open boundaries without generating closing walls.

Programs count-check and re-resolve both rip targets on regeneration. The appended
`topology_editing_v1` native capability independently guards each operation in current
content, undo history and retained requests, including after undo and branching.
CPU planning and validation still surround configured GPU recipe execution.

## Reproduce

Run from the workspace root with the pinned Rust toolchain and lockfile. Use fresh
output directories; do not overwrite retained evidence.

```sh
python3 scripts/check.py gpu --out artifacts/local/my-topology-check
python3 artifacts/topology-editing/verify.py --out artifacts/local/my-armor-workflow
python3 scripts/blender_compare.py --fixtures artifacts/topology-editing/blender-fixtures.json --out artifacts/local/my-topology-blender
/tmp/geometry-schema-venv/bin/python artifacts/topology-editing/verify-schema.py --out artifacts/local/my-topology-schema
```

The workflow driver uses the Python standard library; the schema audit requires
`jsonschema` (the command names the local verification venv). GPU checks require an
actual adapter. Blender comparisons run an isolated
background process with factory startup and do not use the interactive scene.

## Evidence

The full workspace check passed **831 tests, zero failures and one existing ignored
manual diagnostic**, across 228 test groups.

- [Full check](full-check/summary.json): formatting, all 21 Python tests, strict
  workspace Clippy, release build, the complete workspace suite, and both reference
  and actual-GPU smoke passed. The smoke compares full reference/GPU meshes exactly.
- [Armor workflow](verified/report.json): all five operations compose through the
  public JSONL API. Raw and finished meshes match exactly between CPU reference
  and **Apple M5 Pro / Metal**, for default and regenerated parameters. Private
  preview, exact request replay, rollback, history and native continuation pass.
- [Schema and documentation audit](schema-audit/report.json): all 20 schemas,
  90 direct-operation contract examples, 123 documented requests and 511 local
  links across 74 Markdown files pass.
- [Independent review](review-independent.json): separate offset-line intersections
  confirm the analytic cap area and perimeter used by the integration tests.
- [Blender comparison](blender-comparison/summary.json): **18/18 classified cases
  pass** on Blender **5.1.1**, build `b70da489d7f4`. Eleven direct matches, two UV/seam
  policy differences, one quad representation difference and four deliberate
  support differences. The original eleven fixtures are retained unchanged.
- [GLB validation](verified/gpu/mesh.glb.validation.json): zero errors, zero warnings,
  six informational findings. [GLB](verified/gpu/mesh.glb) and
  [standalone viewer](verified/gpu/viewer.html) come from the actual GPU workflow.
- Visual review of [isometric](verified/armor-isometric.png) and
  [top](verified/armor-top.png) screenshots confirms four raised panels, tapered
  top corners and an open center channel. This is an open two-piece surface, with
  twelve boundary edges, not a watertight armor solid.
- Protocol manifests for [armor](verified/protocol-archives.json) and
  [Blender](blender-comparison/protocol-archives.json) verify lossless gzip archives
  with byte counts, hashes and exact decompression. Raw backups remain ignored.

The frozen release binary SHA-256 is
`cc232c7c4625fd243b78646225b90a3845bc9386c48905e4963500a66a2eaaa2`.
Both final drivers verify the binary hash before and after execution.
`CARGO_PROFILE_RELEASE_LTO=off` is a verification build setting; Cargo profiles and
engine algorithms are unchanged.

## Combined modeling result

The [program](program.json) makes four quad cells, explicitly triangulates and
rejoins them, slides the two outer top corners, opens an upper edge slit and
completes the split with a second vertex-fan rip. Each face-side dependency is
separately count checked. Before clearing the stored diagonals, the program
intentionally reauthors planar UV0/UV1 and constant colors. Individual insets and
extrusions create four raised panels on two separated plate sections.

Both finished variants have **44 vertices, 78 edges, 36 logical faces and 72 triangles**,
two connected components, twelve boundary edges and Euler characteristic two.
Projected area is **10.875** by default and **10.265625** after regeneration.
Independent polygon and miter-offset formulas predict surface areas
**16.5270462767** and **21.2278428283**, respectively, within the recorded tolerances.
Aperture samples, cap heights/materials, winding, optional channel coverage and
intersection checks pass. See the [workflow guide](../../docs/armor-panel.md).

## Review fixes and comparison scope

The combined workflow exposed an overly restrictive optional-attribute guard on
`set_quad_diagonal`. It now retains exact UV1/color corner arrays, alongside UV0,
when setting or clearing the diagonal. A regression checks both diagonal choices,
non-affine attached samples, and atomic rejection when clearing a warped quad.
Explicitly changing the diagonal can change the interior field or represented
surface; only corner samples are guaranteed unchanged by that operation.

A dedicated rip regression rejects a valid selected fan whose unsplit boundary tips
would leave disconnected fans in neighboring faces. This guards against validating
only the moved side. The armor sequence likewise duplicates the shared center when
finishing its full slit so it does not leave a pinched vertex.

Native Blender comparisons use explicit triangulation methods, `join_triangles`,
explicit-rail translation, and native edge/vertex separation followed by translation.
The latter sequences are not claims about Blender's interactive Slide/Rip UI.
Polygon matching and derived triangle matching are reported separately; joined-quad
parity is bounded to planar affine-field fixtures. Protected-seam removal is an
explicit support difference. See the [comparison guide](../../docs/blender-comparison.md).
No general Blender parity, MCP/agent-success or performance claim is made.
