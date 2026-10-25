# Final workspace gate

The [summary](summary.json) records a passed full workspace/GPU gate using pinned
Rust 1.98.1 and the committed Cargo.lock, with `CARGO_PROFILE_RELEASE_LTO=off`.

```sh
python3 scripts/check.py gpu --out artifacts/local/my-surface-profile-gate
```

The retained run passed formatting, strict workspace/all-targets Clippy, the
release CLI build, **1,724 Rust tests** and explicit reference/actual Metal
protocol smoke with exact mesh agreement. One existing manual GPU diagnostic
remained ignored; no tests failed. The gate's initial Python invocation passed
59 tests. After the final workflow-oracle test was added, the separately retained
[final Python log](../final-python-tests.log) records **60 passing tests**.

The [retention manifest](retention.json) records raw and stored file hashes.
GPU recipe execution used Apple M5 Pro / Metal; logical planning, publication
validation and spatial queries remain CPU work. Optimization remains paused.
