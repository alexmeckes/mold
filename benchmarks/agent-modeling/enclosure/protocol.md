# Paired enclosure pilot

One independent Sol 6.1 medium-reasoning agent per interface starts with the
same dimensional brief. Give each agent a fresh context and its own working
directory. Allow the released modeling API, generic documentation, scripting,
inspection and format-only export. Exclude asset-specific examples, old
assets, the referee, the other submission and external services. The refereeing
and orchestration work is outside the contestant budgets.

Use CPU-reference JSONL for the geometry arm and local headless Blender with
Python/BMesh for the Blender arm. Give each ten minutes for the build and six
minutes for a subsequent change, with the same model context limit. Record
actual usage. This pilot has no separately enforced cumulative token cap.
Stop a stage when the agent submits or reaches the limit; retain its output
even if incomplete. Freeze initial source and exports before revealing the
edit to either contestant. Each agent continues its own session, reopens the
submitted native file in a fresh tool process, edits and exports to a new
directory. Withhold scores, referee diagnostics and human modeling help.

A stage passes when the submitted geometry passes the independent OBJ checks,
editable native source is present, the attempt is within budget, and (for the
revision) the agent started from the frozen source. Count autonomous completion
only when both stages pass. Report marginal build and revision results, wall
time from task start to submission, emitted tokens, input/cached tokens, tool
calls and observed failures. Tool-call wall time includes orchestration and shell
activity; it is distinct from geometry compute. Separate self-checks from
referee results. Keep reviewer opinions separate from geometric acceptance.

Use matched neutral orthographic views of the actual exported triangles for
visual inspection, including the tray and lid separately. For future runs
author a new hidden revision and new brief variants. This particular revision
is public after the pilot.
