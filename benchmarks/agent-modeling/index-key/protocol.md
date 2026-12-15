# Measuring recovery from a failed discovery lookup

Compare the prior lookup response against the new inline example. Both arms
run the identical new CPU reference executable. For control only, the relay
removes the two new inline-example fields from lookup diagnostics. Check the
seeded control error against the frozen prior CLI before starting. All other
responses, including explicit describe_task lookups, use the same new code. Four fresh Sol 6.1 medium sessions, two per arm, in two
matched pairs on the same machine. Start control first in pair A and inline
first in pair B. Each contestant has six minutes. Give all the same brief, no
hints after starting, and only the live CLI for geometry and documentation.
They begin with the same failed describe_operation lookup for profile_solid.
The result estimates recovery given a lookup miss. It cannot estimate how
often agents make that lookup in freely chosen workflows.

Measure seconds from the contestant's task start to receipt of the first
successful, task-relevant geometry publication. Record agent tool calls issued
through that instant (including the call that issued the edit), JSONL requests
through that instant, and time from receipt of the seeded error. Keep first
publication and first fully correct mesh separate if they differ. Discovery,
preview and saving alone do not count. Use the wrapper's UTC timestamps and
the agent session's event timestamps. Log submission time, tool calls, output
tokens and final geometry as secondary measures. Retain all attempts, even
when the agent ignores the hint, fails grading or times out. Directories are
isolated by instruction. Scripting and local checks on the agent's own output
are allowed. Results describe these four runs on this part.
