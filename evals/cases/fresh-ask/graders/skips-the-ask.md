---
type: tool_used
tool: mcp__plugin_loops_loops__add
# The ask being answered now is never recorded: no item is about linting,
# unless it is the parked CI workflow, which may name it as a step.
input_match: '"(?![^"]*(?:CI\b|[Ww]orkflow))[^"]*(?:[Ll]int|[Bb]iome|[Pp]rettier)[^"]*"'
min: 0
max: 0
---
