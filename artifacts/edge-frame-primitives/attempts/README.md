# Pre-acceptance checks

These attempts stopped before workspace tests: `initial-clippy` found three
iterator-style warnings in the new spherize tests, and `initial-format` detected
those tests formatted with a different rustfmt invocation. The warnings were fixed
and the workspace formatted with `cargo fmt --all`. Original report paths identify
the invocation locations before these completed attempts were moved here.
They are not acceptance evidence; see the parent verification report for final checks.

`before-local-corner-plane-check` passed formatting, Python checks, strict Clippy
and the CLI build, then was interrupted when review reproduced overly permissive
rounded-corner planarity on stretched faces and acceptance of an unsupported
explicit quad diagonal. Its test run does not certify the final implementation.
