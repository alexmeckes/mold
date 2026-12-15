# Rust quality-gated LOD pipeline — 2026-11-13

One `derive_quality_lod` request now owns repair, reduction and final acceptance
in Rust. It accepts both frozen assets under the existing five-part screen.
Python transports requests and checks independently returned reports; it does
not decide pipeline acceptance.

| Asset | Original triangles | After repair | Final target | Rust acceptance |
| --- | ---: | ---: | ---: | --- |
| Curved pod | 240 | 240 (exact repair no-op) | 180 | Accepted |
| Hard-surface housing | 432 | 376 | 324 | Accepted |

The housing's final minimum angle is 7.932031°, with maximum sampled distance
3.933706e-8 from the original. The pod's corresponding values are 8.189087° and
0.042296. All supplied shape, angle, edge-ratio, sampled distance and sampled
normal limits pass. Protected attributes pass against original source IDs.

[comparison.json](comparison.json) retains exact options, source/archive and
executable hashes, stage reports without duplicated meshes, acceptance outcomes
and verification commands. Full responses, source files and native checkpoints
remain in ignored `artifacts/local/quality-lod-pipeline-6oqrqiq4`.

## Acceptance and scope

The command requires a matching ordinary revision and leaves the source mesh,
history and revision unchanged. Acceptance requires successful repair, an exact
triangle count, final original-reference quality and protected attributes. A
valid but rejected result retains its candidate and separate gate outcomes;
invalid inputs and resource/preflight errors remain errors. Nothing is published.

Each stage receives the same limits and its own 128-candidate-quality-evaluation
budget in this run. Sampling remains 4096 per direction, with 2,000,000 triangle
tests and 16 hotspots. Source coordinates, targets and quality thresholds are
unchanged from the [earlier repair workflow](../quality-repair/README.md).

Reduction starts fresh clusters and local correspondence on the repaired mesh.
The final original-reference check prevents accepting accumulated sampled drift,
but does not establish a combined original-cluster displacement bound. These
are sampled geometry checks, not certified Hausdorff or visual acceptance.

## Verification

Sol 6.1 agents implemented the core, CLI and thin Python workflow; the parent
reviewed and ran the focused checks:

- **23 model tests:** two pipeline unit tests, four pipeline integration tests,
  seven source-repair tests and ten existing surface-guard tests.
- **One CLI test:** discovery/schema, exact and stale revision handling,
  successful acceptance, target miss, failed repair, unchanged source/history,
  and precise-session rejection.
- **Three Python transport tests:** lossless u64 revisions, immutable caller
  options, authoritative Rust failure and rejection of publishing envelopes.
- Pinned, locked release build with `CARGO_PROFILE_RELEASE_LTO=off` passed.
- Both final quality and protected-attribute reports exactly equal independent
  Rust inspections after native roundtrips. Sources remain unchanged; native
  mesh fields are exact in their declared representation.
- Scoped Rust formatting, Python syntax, documentation links/JSON examples and
  `git diff --check` passed.

The controlled finalization regression uses two individually distance-bounded
translations whose combined drift exceeds the original-reference limit. It
tests the final gate independently of reducer candidate ordering. Additional
controlled cases reject changed material labels and a non-exact triangle count,
even if a legacy target flag claims success.

GPU, visual, full-workspace and Clippy checks were not run. No performance claim
is made. Raw check logs are in
`artifacts/local/quality-lod-validation-u25hmds0`.

## Reproduce

With the release CLI and `attribute_review_import` example available:

```sh
python3 scripts/review_quality_lod_pipeline.py
```

The driver creates a fresh ignored output directory. Inspect `accepted` in its
summary; process success only means reports were produced. See the
[API guide](../../docs/quality-lod-pipeline.md) for request and result semantics.
