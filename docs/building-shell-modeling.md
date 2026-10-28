# Building shell modeling

Three native constructors provide four capabilities: joined wall paths, embedded
wall openings, footprint-driven roofs and multi-flight stairs. Each has a direct
`Operation` and an independent `program::Action` with f64 `Scalar` controls. They
append geometry; no same-named face-selection edit is exposed.

- [Wall paths and openings](building-walls.md): connected orthogonal open/closed/T
  layouts, directed segment positions, through-openings and named reveals.
- [Roof solids](building-roofs.md): rectangular shed/gable/hip and two explicitly
  joined perpendicular gable wings, including named ridge and valley edges.
- [Two-flight stairs](stair-flights.md): left/right L/U layouts with common risers
  and a level intermediate landing.

Use `describe_operation` for `wall_path`, `building_roof` or `stair_flights` to
retrieve current typed direct/program inputs and limits. A program action is
`{"kind":"wall_path","params":...}`; a direct operation uses
`{"kind":"wall_path","parameters":{"params":...}}`. Named roles are published
under the program step name. Opening segment indices refer to the authored graph,
not generated mesh IDs. Fractional opening positions move with the wall length;
distance positions retain their authored distance from the directed segment start.
Change parameters or replace the program to regenerate openings.

The native `building_shell_v1` capability covers current programs, nested bodies,
undo/redo content and retained abandoned requests. Source controls remain f64;
ordinary published geometry remains f32. Strict collapse, topology, planarity and
intersection guards reject unsupported requests. Existing source coordinates,
materials and attributes are preserved. New faces have planar UV0 and explicit
materials; these charts are not an automatically packed building texture atlas.

Topology planning and validation run on the CPU. Actual GPU sessions construct
through the configured recipe executor; there is no silent reference fallback.
Optimization is paused.

See the [building workflow](environment-building-shell.md) for a reproducible
house with changed dimensions and its independent acceptance checks.
