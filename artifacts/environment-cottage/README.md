# Cottage environment evidence

The [workflow guide](../../docs/environment-cottage.md) explains construction and
reproduction. [Verification](verification.md) states the exact acceptance scope.

- [Preview](viewer.html), [reviewed screenshot](preview.png).
- [Closed-door GLB](gpu/closed.glb), [open-door GLB](gpu/open.glb).
- [Editable recipe](recipe.json), [summary](summary.json).
- [CPU report](reference/report.json), [Metal report](gpu/report.json).
- [Hashes and compressed-evidence inventory](manifest.json).

Serve this directory with `python3 -m http.server 8000 --bind 127.0.0.1
--directory artifacts/environment-cottage` from the workspace root, then open
`http://127.0.0.1:8000/viewer.html`. The viewer has no remote dependencies.

Protocol JSONL, exact source meshes and native documents are gzip-compressed
without changing their content. Decompress to a fresh local directory before
loading a native document. The material table and assembly manifests are separate
from that document; retain them for export. CPU GLB bytes exactly matched the
retained Metal GLBs, so only one copy of each pose is stored.

These files record the accepted final scene. Do not run the driver over them;
use a new directory under `artifacts/local/`.
