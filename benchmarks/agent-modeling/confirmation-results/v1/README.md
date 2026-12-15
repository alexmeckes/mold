# First held-out confirmation

[Summary](scorecard.json) records the original twelve contestant sessions. Each
case has a kernel and a Blender report with stage timings, token counts, geometry
grades, native file checks and file hashes. The matching gzip archive contains
the native source, triangulated export and contestant scripts for each delivered
stage. Failed revisions retain their attempted scripts. See the
[frozen protocol](../../confirmation-v1/protocol.md) for acceptance and budgets.

The [candidate archive](candidate-interface.tar.gz) contains the exact generic
Python modules, documentation and Blender handout used in the trials.
[The plan](plan.json) includes their SHA-256 hashes and the kernel release hash.
The [supervisor scripts](supervisor-scripts.tar.gz) record how the original
workspace runs were frozen, timed, reopened, graded and aggregated. Their timing
reader requires local Codex session data. Private transcripts are excluded.

To reproduce a geometry grade, extract an arm archive to a fresh directory and
run the protocol's grade.py on its initial/model.obj or edit/revised.obj. Each
report also records the results of exporting the independently reopened native
file. Byte-identical re-exports reuse the deterministic geometry grade. Native
reviews compare the original frozen source with the edit input and inspect source
geometry across revisions. The three missed revision deadlines produced no
accepted revised artifacts.
