# Code cleanup and agent-facing workflow

This pass separates CLI protocol/discovery and native persistence from their large
entry modules, adds focused operation discovery, and documents how agents should
choose API layers and recover from rejected requests. Geometry algorithms, native
wire formats and operation contracts are unchanged. Optimization remains paused.

## Reproduce

From the repository root, using Python 3 and the pinned Rust toolchain:

```sh
python3 scripts/check.py quick --dry-run
python3 scripts/check.py gpu --out artifacts/local/cleanup-check-new
```

The runner requires a new output directory, retains logs and `summary.json`, and
returns nonzero on any failed check. `quick` runs formatting, runner failure-path
tests, strict Clippy, a release build and reference protocol smoke. `reference`
adds CPU crate tests. `gpu` adds the full workspace suite and actual GPU smoke
compared with reference; unavailable adapters fail. The runner defaults release
LTO to off only when unset and records that environment choice.

For a differential compatibility check, supply a binary built from pre-cleanup
commit `33e6d020a16f6c908a1756614c043ac0532ca4c5`:

```sh
python3 artifacts/agent-cleanup/verify-compatibility.py \
  --before /path/to/pre-cleanup/mesh-cli \
  --out artifacts/local/cleanup-compatibility-new
```

This standard-library-only driver compares existing capabilities and all schema/
contract payloads, allowing only the new `describe_operation` request and its
capability hint. It loads four retained checkpoints with both binaries and checks
exact mesh/history equality and identical saved file bytes. Temporary saved files
are isolated; retained fixtures are read only.

See [verification](verification.md), the [agent guide](../../docs/agent-guide.md)
and [contributing](../../CONTRIBUTING.md). Existing recorded output directories
are immutable; use fresh directories for another run.
