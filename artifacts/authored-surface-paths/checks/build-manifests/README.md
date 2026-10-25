# Binary and source records

The geometry acceptance workflow used immutable CLI SHA-256 `3d208b4a28fc23d23685f34bc0ab31e9a294ab6d1af2f417aab6bd89733b8b0b`. Final CLI SHA-256 is `653b35830a7854406a5c7f86460ef59b874cc19d85d98db5eb3d0cad820c9a72`; the final full GPU gate used that exact final binary.

Each build record includes actual commands/logs, a subsequent fresh Cargo build with no compilation, SHA-256 and a source manifest. No executable is retained. [The comparison](comparison.json) records unchanged production Rust/WGSL, final model-test additions and exactly three contract text corrections: branch endpoint wording, arc segments versus samples, and the inclusive maximum turn angle. Schemas/examples remained identical. Root's independent [discovery review](../discovery-review/README.md) validates the complete responses.

The binaries are not byte-identical. Geometry acceptance was not repeated solely for these prose changes; unchanged implementation hashes and the final full gate establish the stated scope. Source-manifest JSON files are losslessly gzip-compressed when large; recorded manifest hashes refer to their uncompressed original bytes.
