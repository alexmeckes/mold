# Three-arm agent trial

Fresh Sol 6.1 medium agents, separate initial contexts. Each gets brief.md,
10 minutes initial build and 6 minutes for a withheld revision. No feedback,
no external help, no token cap. Freeze all initial submissions before releasing
revision.md. Agents may use standard Python glue and their modeling backend's
public API and generic documentation. No benchmark, repository recipes,
previous solutions, or source inspection. Separate directories by instruction.
Baseline uses the preceding enclosure pilot's CPU reference binary and a copy
of the pre-change docs. Updated uses the newly built CPU reference CLI. Blender
uses headless native Python. The three arms are staggered on one machine.

Primary outcome: both accepted stages within budget without assistance.
Secondary: elapsed time, tool calls, tokens, time spent in tools, submitted
triangle counts, and actual discovery/export route. Reopen native sources and
compare each export. Freeze the grader before examining OBJs. One observation
per arm. Comparisons are descriptive. Include failures and timeouts.
