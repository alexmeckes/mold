# Standalone viewer performance

The benchmark drives the offline WebGL 2 viewer with a 320-triangle textured
doorway assembly and a 6,592-triangle forearm. It uses the same snapshots,
viewport, display modes and interaction coordinates for each template.

| Scene | CPU dispatch, before → after | Synchronized completion, before → after |
| --- | ---: | ---: |
| Doorway | 5.0 → 2.1 ms | 166.4 → 137.1 ms |
| Forearm | 23.0 → 4.4 ms | 1,124.8 → 898.1 ms |

Each cell is the median of five rounds. A round sums the timed portions of
11 picks, selection changes and display-mode interactions. Setup is excluded.
Completion includes dispatch, a WebGL finish and a one-pixel readback. The
executor was headless Chrome 156 with ANGLE SwiftShader at 1000 × 700, DPR 1.
Software-renderer timings varied across rounds. All 110 paired interactions
matched on the full framebuffer, selected ID and inspector text.

For a foreground material pick on the forearm, the viewer updated 144 bytes
of appearance data, down from 474,624. It uploads the changed face or
instance ranges and skips drawing when the selection has no visible effect.
In a separate doorway test, six camera steps in Normals mode went from six
shadow passes to zero. The final Normals image and the following Material
image matched their respective baselines. Geometry attribute buffer storage
for that doorway went from 76,224 to 61,248 bytes.

## Repeat the paired run

From the repository root, with Chrome installed and the Playwright module
available to Node (or set `PLAYWRIGHT` to its installed module directory):

```sh
mkdir -p artifacts/local
work=$(mktemp -d artifacts/local/viewer-bench-XXXXXX)
tar -xzf benchmarks/mesh-viewer-efficiency-2026-11-05-evidence.tar.gz -C "$work"
node scripts/benchmark_viewer.cjs \
  --baseline "$work/baseline.html" --candidate "$work/published-template.html" \
  --assets "$work/doorway-snapshot.html,$work/forearm-snapshot.html" \
  --samples 5 --out "$work/repeat.json"
```

To measure a subsequent change, use `crates/mesh-cli/assets/viewer.html` as
the candidate. The summary and round totals (`benchmarks/mesh-viewer-efficiency-2026-11-05.json`, archived)
and compressed evidence (`benchmarks/mesh-viewer-efficiency-2026-11-05-evidence.tar.gz`, archived)
contain the frozen inputs, per-action measurements and checks for orbit,
overlays and ray picking.

## Camera input, startup and framing on Apple M5 Pro

A second pass compared the published viewer above with the revised viewer in
headless Chrome 156 using native ANGLE Metal on an Apple M5 Pro. Opening the
textured doorway took two scene draws instead of three. Opening the forearm
took one instead of two. Each subsequent resize still drew once. Drag events
with zero movement and wheel events at the zoom limit now submit zero draws.

Orbit, pan and zoom still draw immediately when the camera changes. A trial
that deferred drawing until the next animation callback reduced four orbit
draws to one, but increased median single-event forearm completion from
2.4 to 17.9 ms when input arrived inside an animation callback. We dropped
that trial. In the separate final comparison, moving-camera timings were mixed.
All 90 paired camera cases matched on camera state and full-frame pixels.

The framing code reuses the selected face or instance's triangle list and fits
its vertices without allocating a temporary vector per point. In an isolated
Node 24 CPU test on the forearm, median time to frame one face fell from 17.8
to 1.15 microseconds. An uncached fit of the whole forearm fell from 243 to
12.4 microseconds. Ordered vertices, bounds and fit distances matched across
all 3,448 face selections in the two fixtures.

To repeat the Metal comparison, first extract the original fixture archive
into a fresh directory as above. Then run the following from the workspace root:

```sh
tar -xzf benchmarks/mesh-viewer-camera-2026-11-05-evidence.tar.gz -C "$work"
node scripts/benchmark_viewer_camera.cjs --angle metal --rounds 5 \
  --baseline "$work/published-template.html" --candidate "$work/shipped.html" \
  --assets "$work/doorway-snapshot.html,$work/forearm-snapshot.html" \
  --out "$work/camera-repeat.json"
```

The camera results (`benchmarks/mesh-viewer-camera-2026-11-05.json`, archived) include
the per-case medians. The evidence archive (`benchmarks/mesh-viewer-camera-2026-11-05-evidence.tar.gz`, archived)
includes both trial templates, raw samples and the standalone startup and
framing checks. Shader settings, viewport and camera inputs were identical
within each paired comparison.

## Time to open a standalone preview

Ordinary `view` and `view_preview` exports now reuse one triangulation for
positions, UVs and shading normals. The default embedded JSON contains a normal
vector at each corner. Pass `"compact_normals":true` to store bit-identical
normal vectors once when a dictionary takes fewer bytes. The browser restores
ordinary, independently mutable XYZ arrays before exposing the public snapshot.

| CLI export | Previous / current default / compact export, ms | Previous / compact HTML, bytes | Previous / compact first rendered frame, ms |
| --- | ---: | ---: | ---: |
| Textured doorway source, 308 triangles | 5.55 / 3.64 / 3.49 | 144,640 / 113,821 | 40.0 / 39.9 |
| Metallic forearm, 6,592 triangles | 93.00 / 59.23 / 55.96 | 2,257,407 / 1,359,486 | 65.2 / 59.9 |

Export and opening were timed separately. Export covers a JSONL request through
file creation and the response on an already-loaded CPU reference session.
Opening covers fresh local-file navigation through a synchronous pixel readback
of the first frame with all expected textures loaded. The doorway has one
embedded PNG; the metallic forearm has none. The table shows medians from nine
samples after warmup. Chrome used native ANGLE Metal on an Apple M5 Pro at an
800 × 600 viewport and DPR 1. File and driver caches can be warm.

For both CLI fixtures, public snapshots and full framebuffers matched in every
paired browser trial. The default export also reproduced the previous embedded
JSON bytes. A separate comparison using the earlier 320-triangle assembled
doorway and the older forearm snapshot exercises those inputs independently
of the Rust export timer. That forearm opened in 63.2 versus 69.3 ms, while the
assembled doorway opened in 44.3 versus 41.8 ms. Compact normals saved file
space on both doorways; only the forearms showed a consistent opening gain.

The report (`benchmarks/mesh-viewer-loading-2026-11-05.json`, archived) separates CLI
results from historical inputs. The evidence archive (`benchmarks/mesh-viewer-loading-2026-11-05-evidence.tar.gz`, archived)
contains the exact CLI-exported pages, paired samples and export driver. To
repeat opening with Chrome and Playwright installed:

```sh
mkdir -p artifacts/local
work=$(mktemp -d artifacts/local/viewer-open-XXXXXX)
tar -xzf benchmarks/mesh-viewer-loading-2026-11-05-evidence.tar.gz -C "$work"
node scripts/benchmark_viewer_load.cjs --angle metal --png-counts 1,0 \
  --baseline "$work/pages/doorway-baseline.html,$work/pages/forearm-baseline.html" \
  --candidate "$work/pages/doorway-compact.html,$work/pages/forearm-compact.html" \
  --out "$work/repeat.json"
```
