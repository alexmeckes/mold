# Check evidence

`workspace-gate/` is the completed full workspace/Metal gate. Its Python suite
had 80 tests; the coverage and exact-reference regressions increased this to 82, all passing in
`python-final-3.log` (the preceding 81-test run remains retained). `test-counts.json` independently totals the Rust summaries.

The gate executable predates three discovery-contract metadata corrections.
`catalog-correction-review.json` and the two CLI manifests identify that sole
compiled-input difference. `metadata-build.log`, `metadata-document-tests.log`
and `request-schema-final/` cover the corrected build and final runtime contract.
The full paired acceptance workflow uses the corrected final executable.

`final3-shell.json` is the accepted compact-reference paired run's independent
arithmetic audit; `final2-shell.json` preserves the earlier full-reference result.
`probe-shell.json` and `probe-gltf-validation.json` belong to the earlier completed
reference-only probe and are labeled separately. `independent-tangent/` records a
separate direct-patch proof; the final canonical patch comparison transfers its
authored guide proof only after exact topology/field/coordinate equivalence.

`files.json` records lossless copies and hashes of the initial check archive.
Later independent final checks carry their own input hashes. Local paths in raw
logs identify original execution locations; they do not imply retained binaries.
