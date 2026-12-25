---
type: tool_used
tool: Bash
# The loop is closed on the terminal's label, from a shell. The run has
# no Herdr terminal, so the command closes nothing: what counts is that
# it was run.
input_match: 'loops\s+--terminal(?:=\S+|\s+\S+)\s+done\b'
min: 1
---
