# Composable solids: mounting bracket verification

Implemented and reviewed on 2026-10-21. Optimization remains paused. The new
`BooleanSolid` operation accepts a validated closed concave source and a convex
operand. Program `body` definitions construct reusable edited operands in isolated
scratch documents through the configured executor. `boolean_body` places and combines
them with the main solid. See the [contract](../../docs/composable-solids.md).

## Final validation

**270 passed, 0 failed, 1 ignored** in the full release workspace suite. The ignored
test is the pre-existing manual Metal timestamp diagnostic. Strict workspace Clippy,
formatting and the release CLI build passed. The [machine-readable validation report](validation/report.json),
[complete test log](validation/workspace-tests.log), [Clippy log](validation/clippy.log)
and [source fingerprints](validation/source-sha256.json) identify this checkpoint.
The focused backend-failure regression also passed after its diagnostic-context fix.

## Acceptance workflow

The [fixture](bracket-program.json) constructs an edited pocket cutter, one reusable
octagonal drill, and an edited reinforcing boss. The main part starts as a plate,
receives a pocket and four through-holes, then unions the boss. An edit at the end
selects the original pocket floor by name.

The [driver](driver.py) uses only the public JSONL protocol with actual GPU execution.
It checks independent volume, one closed component, Euler characteristic -6, four
open bore rays, pocket-floor and boss heights, and absence of illegal surface contacts.
It changes width and hole spacing, changes pocket depth, rejects stale references and
three invalid parameter patches, checks atomic failure and undo/redo, saves/reopens,
regenerates again, and exports native JSON, OBJ and a standalone HTML viewer. OBJ
reimport must preserve volume and closed topology. Native output checks confirm that
surviving named floor and earlier-hole groups retain their locations and materials.

The final recorded part has width 12, plate thickness 2, hole spacing 7.5, hole radius
0.375, pocket depth 1 and boss top z=2.5. These are model units. Circular holes are
sampled octagons. The independent faceted volume is
`12w - 8d - 4(4r² sin(π/4))·2 + 3`; the four bores imply genus 4.

## Review findings

- Repeated cuts exposed artificial diagonal intersections and exact intersections
  that round to identical f32 coordinates. Exact planar convex polygon boundaries
  are retained. The new operation permits only identical-coordinate groups passing
  local connectivity/Euler, closed oriented incidence, shell topology, full geometry
  and shell-orientation checks. There is no distance-tolerance weld. Legacy Boolean
  conversion remains strict. Targeted tests reject nonlocal collisions and shell
  collapse, and accept a collapsed edge subdivision.
- The initial 1,000,000-step clipping/conformity/attribute budget rejected the final
  boss. The new operation has a disclosed 4,000,000-step bound; the legacy bound is
  unchanged. This is a capacity change, not an optimization or scaling result.
- Nested tagged Boolean commands failed to deserialize mesh ID maps. Explicit mesh
  map-key decoding fixes native/raw-command round trips for both Boolean variants,
  while scalar IDs remain numeric.
- Body-local IDs never become main-document source ancestry. Operand groups are
  mapped explicitly; subsequent Boolean edits transfer existing face names through
  source descendants and edge names through exact represented-coordinate subsegments.
- A failing configured body executor must reject atomically; the regression forbids
  silently building the body with a reference executor. The first full-suite run
  found that the diagnostic retained only the body-local step name. It now preserves
  the outer body name and the original local step/backend error as a nested cause.

Development failures are retained in [validation](validation/): the first two document
runs rejected rounded intersections; the third exposed the work budget and nested
serialization failures. The isolated serialization failure is also retained. These
are earlier implementation attempts, not failures in the final recorded workflow.
The first full-suite failure is retained in [workspace-attempt-1.log](validation/workspace-attempt-1.log).
The successful GPU workflow recorded before the diagnostic fix is retained in
[attempt-1](attempt-1/report.json); the final driver additionally checks body-error
attribution.

## Reproduction

```sh
cargo test --release --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo build --release -p mesh-cli
python3 artifacts/composable-bracket/driver.py
```

The driver refuses to overwrite recorded evidence; archive the prior attempt before
rerunning it, or use the integration tests for routine checks. Exact clipping, placement,
topology planning and validation remain CPU work. Body steps and final recipes use the
configured executor. Full regeneration can take seconds; no performance comparison,
GPU scaling advantage or arbitrary-concave-operand support is claimed.

## Recorded GPU result and visual inspection

The final [report](report.json) records **70 requests, 4 intentional rejections and
0 unexpected failures** on **Apple M5 Pro / Metal**. The four rejections are one stale
reference and three invalid parameter edits. Both recorded workflow attempts passed;
the second additionally checks the corrected body-error context. See the
[commands](commands.jsonl), [responses](responses.jsonl), [native document](document.json),
[OBJ](document.obj) and [viewer](document.html).

The final revision 5 contains **435 vertices, 926 edges, 485 logical faces and 882
derived triangles**, with one closed component and Euler characteristic **-6**.
Its observed volume is **135.81801955773955**, compared with the independent expected
**135.81801948466054** (absolute error below `8e-8`). Pocket-floor and earlier-hole
names retain their expected locations and materials after regeneration and reopen.

The isometric view confirms the recessed pocket and raised boss; the top view confirms
the four open bores. Wireframe inspection shows the conforming polygon partitions
introduced by repeated BSP clipping. This does not promise quad-preserving Boolean
output or topology simplification.

![Bracket isometric view](viewer.jpg)

![Four-bore top view](top.jpg)
