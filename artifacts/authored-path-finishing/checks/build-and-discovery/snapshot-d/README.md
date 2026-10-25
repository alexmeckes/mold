# Final snapshot-d build and discovery evidence

Snapshot-d supersedes snapshot-c after the generated-section validation fix. Every finished generated section now passes the existing section predicate before contour construction, rejecting same-sign depth overshoot and collar undershoot. The fade formula and API are unchanged. Original snapshot-c evidence remains intact one directory above; it is superseded for final acceptance.

Built from frozen source with pinned `rustc 1.98.1 (48a229cea 2026-09-01)` and `Cargo.lock`, using `CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli`. The build exited successfully in the reported 3m 42s; `build.log` contains the complete captured stdout/stderr.

- Final CLI SHA256: `dc69f1cd424c909060bda385a60e48916e3462b8e6ff233fd5702038a0c2f903`. The binary is intentionally omitted from retained evidence.
- Full legacy CLI `describe_operation` response SHA256: `6a1752fb261b28264099ca0d90c83df745df667a2e2dd4dbed3c94ef4a2952ef`. The pre-edit baseline and final response are byte-identical (17,649 bytes), including CLI-added schema and protocol fields.
- All 271 repository-relative inputs in `build-input-sha256.json` matched at snapshot copy and retention, with zero mismatches. Manifest SHA256: `3fde298da4cce37d785f5b4c06e2b2e3539ce6c293717ca205fef109d54d1ba5`.

`snapshot.json` preserves build metadata and the disposable local binary path. `validation.json` records binary, build-log, source-manifest and byte-comparison checks. Exact baseline and final responses are retained separately. No binary or failed probe output is included.
