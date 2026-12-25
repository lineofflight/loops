# loops for Antigravity (agy)

Two parts: loops' MCP server, registered with agy under its own name, and
this plugin, which carries the one rule agy needs to see the server's
instructions.

- `rules/AGENTS.md`: a one-line rule telling the model to read the
  server's instructions before its first reply and again after compaction.
  agy writes MCP server instructions to a file rather than into the prompt,
  so without the rule the model may never see them, and once compaction
  drops the file from context, the rule is all that's left. The
  instructions themselves stay in loops.

## Install

Install `loops` on your `PATH` first (see the [main README](../../README.md)).
Then `loops setup` does both parts, or, from a loops checkout:

```sh
agy mcp add loops loops mcp
agy plugin install ./integrations/agy
agy plugin enable loops
```

agy copies the plugin into `~/.gemini/config/plugins/loops/`, so reinstall
after changing it. Restart agy to pick it up. The server goes in
`~/.gemini/config/mcp_config.json`.

The rule can be project-scoped instead: place this plugin's contents under
`.agents/plugins/loops` in a repository and agy loads it there without
`plugin install` or `enable`.

## Test

```sh
agy plugin validate integrations/agy
```
