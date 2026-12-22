# Live component selections

`define_component` names the entire edge-connected face component containing a
semantic seed. Each `resolve`, program target and assembly export evaluates the
seed and connectivity against the current mesh. New groove walls, islands,
pattern cuts and flange faces join the selection automatically. Definitions are
readable in `inspect.components`, native content and the active program.
Optimization remains paused; this feature has no performance claim.

A program can define a component immediately after its body constructor:

```json
{"version":1,"parameters":{},"steps":[
  {"name":"body","action":{"kind":"box","size":[8,6,3]}},
  {"name":"power_body","action":{"kind":"define_component","selection":{
    "seed":{"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":1,"max_count":64},
    "min_count":6,"max_count":4096
  }}}
]}
```

Later edits use a count-checked target whose source is
`{"kind":"component","name":"power_body"}` and entity kind is `face`.
An assembly part uses `"selection":"power_body"`; the existing `resolve` request
returns revision-scoped face references. Ordinary static selections and output
roles keep their existing snapshot/pruning semantics. Rust callers use
`Document::resolve_faces` or `resolve_selection`; `selection` reads static
selections only.

For direct command workflows, put
`{"command":"define_component","name":"power_body","selection":...}` in an
`apply.commands` transaction. Explicitly remove an obsolete definition with
`{"command":"remove_component","name":"power_body"}` before an edit that
would invalidate its seed. Active programs must be revised or baked before
ordinary commands, as with other document edits.

## Contract and failure behavior

- Seed sources are a face output or a semantic face query. Persistent-ID seed
  queries, projected edge/vertex sources and recursive components are rejected.
- The seed has its own count bounds; every seed face must resolve into the same
  edge-connected component. Materials do not block connectivity. Coincident but
  disconnected solids are separate components.
- Component count bounds satisfy `1 <= min_count <= max_count <= 100000`.
  At most 128 live definitions are allowed. Names cannot collide with selections
  or output roles. Component names in programs refer to earlier definitions.
- Validation rejects missing/empty seeds, seeds spanning disconnected components,
  cardinality violations and ambiguous names atomically. A split is rejected if
  it separates surviving seed faces; with one surviving seed, the definition
  follows that seed's component. This is a connectivity selection, not a
  persistent identity for a solid across arbitrary splitting or replacement.
- Preview, commit, replay, undo/redo, parameter regeneration and native save/load
  preserve definitions. Assembly resolution remains read-only. Current content,
  history and abandoned request ledgers require `closed_features_v1` when they
  use these definitions.

See [closed path features](closed-path-features.md), [edge flanges](edge-flanges.md),
[feature patterns](feature-patterns.md), [agent guide](agent-guide.md) and the
power-unit workflow (`artifacts/closed-features/README.md`, archived).
