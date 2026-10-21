# Modeling foundation verification

Reviewed on October 20, 2026 on Apple M5 Pro / Metal.

- `cargo test --workspace`: **108 passed, 0 failed, 1 ignored**. The ignored test is the existing manual Metal timestamp diagnostic, not a modeling correctness test. Full output: [test.log](test.log).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed. Output: [clippy.log](clippy.log).
- `cargo fmt --all -- --check`: passed.
- Actual GPU demo: box → top selection → composite extrusion/inset → rejected oversized inset → undo/redo → checkpoint/reopen → OBJ and HTML export. See [report.json](report.json).
- Final mesh: 16 vertices, 28 edges, 14 logical polygon faces, 28 derived triangles, one closed component, Euler characteristic 2, positive signed volume 12.
- Documentation JSONL example: all eight requests succeeded. The selected viewer face's revision-qualified reference was accepted against the reopened checkpoint.
- Browser inspection: isometric and top views render correctly; the inset cap is selectable; the inspector shows persistent face ID, document identity and revision. Final screenshot: [viewer.jpg](viewer.jpg). The viewer draws logical polygon boundaries and preserves 64-bit identity values without JavaScript number rounding.

Review added regressions for malformed plan coverage, protected collapse neighborhoods, concave edge flips, face-split identity retirement, collapse-induced triangle inversion, strict JSON fields, stale preview publication and persistent normal-query retries.

This is a bounded modeling foundation. CPU planning/triangulation and full readback validation remain part of execution; history uses complete snapshots. Global surface self-intersection, production storage/compaction, general mesh import, booleans, and complete device-resident document evaluation remain outside this milestone. No performance benchmark or scaling claim was added.
