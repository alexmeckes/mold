# Final discovery and complete-example audit

The latest CLI SHA256 is
`4ddb36baf7bb4b347d614c62166680eee2882719ad8d41774caea3edbde5b887`.
It adds the missing `mouths` and `support_N` discovery entries for vertex and edge
roles; their underlying geometry/publication behavior was already implemented.
`summary.json` records the exact input hashes and executors. The audit rebuilt the
complete documented program on explicit reference and actual Apple M5 Pro / Metal,
then compared each complete mesh and GLB byte-for-byte with the staged baseline.
All comparisons pass. The GPU result additionally passes the CPU spatial query
with zero intersections. No high-detail native save is claimed by this audit.

`executed-audit.py` is the exact root-executed driver. Large mesh/protocol records
are deterministic gzip; `retention.json` records their uncompressed hashes. This
late discovery-only verification is separate from the native authoring-cage
recovery audit and from the frozen geometry comparison in `blender-final/`.
