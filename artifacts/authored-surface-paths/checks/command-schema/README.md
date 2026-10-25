# Complete command schema review

Root discovered `describe_command` for `apply` from the final frozen CLI and used
Python jsonschema's Draft 2020-12 validator. The complete authored program request
and direct operation both validate. Scalar objects reject in direct numeric
fields, and unknown parameter fields reject. This confirms that the combined
command schema keeps the f64 and Scalar generic definitions distinct.

This is schema validation, not a geometry execution claim. The focused operation
and legacy contract review is in [discovery-review](../discovery-review/README.md).
[summary.json](summary.json) records actual inputs and checks. The complete
schema is retained as lossless gzip with original and compressed SHA-256 hashes.
