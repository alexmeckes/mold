# Rejected narrow-border fixture

Both explicit-reference and Apple M5 Pro / Metal runs rejected the final subdivision
with `subdivision stencil exceeds source-edge-relative f32 error bound 1e-5`.
The preceding shell and its original recovery checks passed. This attempt is not a
passing final workflow. `shell.mesh.json.gz` preserves its source cage.

The independent Python stencil diagnostic finds 146 failing smooth-vertex stencils;
face and edge stencils pass. The minimum source edge is 0.015625, giving absolute
rounding tolerance 1.5625e-7. The largest failing rounding error is approximately
2.119276e-7. The later fixture widens authored border bands; no engine tolerance,
algorithm or resource budget was relaxed. The final workflow evidence records
whether the revised fixture and its strengthened recovery checks pass.

Compressed files are byte-exact originals after gzip decompression; hashes are in
`manifest.json`. This diagnostic is finite floating-point evidence, not a changed
subdivision implementation. The saved driver predates the strengthened ID-independent
regeneration and complete native rollback assertions in the current driver.

`direct.rs` invokes the actual mesh-model subdivision planner, explicit CPU
reference execution and final mesh validation. `attempt-3-direct.log` records the
revised cage passing: 1,930 → 7,720 quads, 7,722 vertices. The revised source and
program are retained separately. The narrowest revised edge is the unchanged
outlet cap at approximately 0.0236403, giving tolerance 2.36403e-7. This focused
probe uses the preceding Cargo-built model library; the complete revised workflow
runs against the subsequently rebuilt final CLI and is the acceptance evidence.
