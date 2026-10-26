# Coupled buildings and assembly clearance

Accepted baseline, resized and sloped cottage workflows on explicit CPU and
Apple M5 Pro/Metal. Source meshes, reports and all six GLBs agree exactly.
Optimization remains paused.

- [Interactive comparison](viewer.html): three cases, closed and open doors.
- [Controls and API guide](../../docs/environment-building.md).
- [Exact verification and limits](verification.md), [machine-readable results](summary.json).
- [Frozen controls](authored-controls.json); authored programs in [authored/](authored/).
- Final GPU assets, manifests and compressed native checkpoints under [gpu/](gpu/).
- Read-only Rust [assembly clearance contract](../../docs/assembly-clearance.md).

Serve this folder from the repository root:

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory artifacts/environment-building
```

Then open `http://127.0.0.1:8000/viewer.html`.
The preview renders kernel-derived geometry; no independent GLB importer or
external game engine was used. Clearances cover explicit pairs and two door poses,
not the entire scene or a swept door motion. Building controls are a Python
recipe layer over native programs; clearance inspection is a CPU Rust API.

![Accepted sloped cottage](preview.png)
