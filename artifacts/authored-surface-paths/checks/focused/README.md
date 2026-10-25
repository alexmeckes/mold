# Focused checks

These actual candidate runs supplement the final full gate; their test counts overlap the full workspace run. Commands and unmodified process logs are retained per directory.

| Run | Result | Executor and scope |
| --- | --- | --- |
| [Document](document/tests.log) | 13 passed | CPU `test-reference` geometry plus schema/native checks; 7 new-feature checks and 6 existing filtered checks. Preview, replay, native reopening, exact endpoint/width witnesses, regeneration, wrong-kind/malformed rejection, undo/redo and abandoned-request capability guard. |
| [Model contracts](model/tests.log) | 4 passed | CPU reference evaluator; true oblique tangent/depth witnesses, exact attached exterior/perimeter fields, marked interior rejection, source angle/deviation rejection. |
| [GPU](gpu/tests.log) | 1 passed, 2 depth-sign cases | Actual Apple M5 Pro / Metal; complete mesh equality against reference on curved source, station controls, UV0/UV1/colors/material/shading and retained perimeter. |
| [CLI](cli/tests.log) | 1 passed | Explicit reference JSONL; discovery, unknown fields, invalid edit and continued recovery. |

These runs precede the three final contract prose corrections; operation schemas/examples and production geometry code did not change for those corrections. The final full gate independently reran the complete final Rust suite. No reference run is labeled GPU execution.
