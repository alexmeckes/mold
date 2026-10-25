# Final CLI build and discovery evidence

The final snapshot-c CLI was built from the frozen source with pinned `rustc 1.98.1 (48a229cea 2026-09-01)` and `Cargo.lock`, using `CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli`. The build exited successfully; its reported duration was 3m 56s. No Cargo command was run while retaining this evidence.

- Final CLI SHA256: `9491eb9ccd6ceeb8699bb0efc17900d7aaf7b2e3a9f602f111c3a6ac3bcee8a7`. The binary remains disposable local output and is intentionally omitted here.
- Full legacy CLI `describe_operation` response SHA256: `6a1752fb261b28264099ca0d90c83df745df667a2e2dd4dbed3c94ef4a2952ef`. The retained pre-edit baseline and final response are byte-identical (17,649 bytes), including CLI-added schema and protocol fields.
- `build-input-sha256.json` records 271 build-input hashes. Every input matched at snapshot copy and again at retention; there were zero mismatches. Paths are relative to the repository root. Manifest SHA256: `e3ac7119fba09446574e925a3e9f79c0e2531fdfb099ecd23b597a826d4b2d7c`.

`snapshot.json` preserves the original build metadata, including its local binary path and UTC timestamp. `validation.json` records the independent binary hash, source-manifest and byte-comparison checks, plus the observed successful build completion. A separate complete build log was not saved. `legacy-description-baseline.jsonl` and `legacy-description.jsonl` retain the exact compared responses. This directory contains no binary or transient failed probe output.
