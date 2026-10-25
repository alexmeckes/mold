# Independent API review

Root used explicit-reference discovery on the frozen acceptance CLI and final CLI.
The three legacy operation descriptions, including their complete contracts and
focused schemas, match the prior milestone exactly. The new operation's focused
schemas pass Draft 2020-12 schema checks and its direct example validates.

Final review corrected exactly three constraint descriptions: the branch endpoint
may share a circuit node; `turn_segments` produces one more sample than segments;
and the maximum fillet angle is inclusive. The schemas and direct example remain
identical. See `contract-prose-diff.json` and `final-discovery-validation.json`.

The geometry workflow uses CLI `3d208b4a28fc23d23685f34bc0ab31e9a294ab6d1af2f417aab6bd89733b8b0b`.
Final discovery uses `653b35830a7854406a5c7f86460ef59b874cc19d85d98db5eb3d0cad820c9a72`.
The source audit found no production Rust, WGSL, schema-source, Cargo or toolchain
change between them. Only contract prose and additional model tests changed.
The earlier legacy baseline came from CLI
`a36c0256b0d526cdae1f5a179b9721f61673cf566e8fca207082ed136328c2f3`.

`retention.json` records original paths and hashes. Large JSON files, if present,
are stored with lossless gzip; hashes describe both the original and retained bytes.
