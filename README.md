# loops

An open loops ledger for coding agents.

Conversations with agents pivot all the time. loops keeps unanswered questions, pending choices and parked ideas from getting buried when they do. It works with any agent that runs MCP servers, and shows your open loops in Herdr.

## Install

```
curl -fsSL https://lineofflight.dev/loops/install.sh | sh
```

Or with Homebrew:

```
brew install lineofflight/tap/loops
```

Or from source, with Rust 1.92 or later:

```
cargo install --git https://github.com/lineofflight/loops
```

`loops --help` lists the commands.

loops updates itself: `loops mcp` looks for a new release once a day, and `loops upgrade` looks now. Set `LOOPS_NO_UPDATE=1` to turn the daily check off. Homebrew's copy is left to `brew upgrade loops`.

## Adding it to an agent

```
loops setup
```

This adds loops to Claude Code, Codex and Antigravity, whichever are on your `PATH`, and installs the Herdr mod if you have Herdr. Run again, it leaves alone what's already set up. An upgrade updates the mod and the Antigravity plugin with it; after `brew upgrade loops`, run `loops setup` for that.

Other agents that run stdio MCP servers take the same command, `loops mcp`. The server tells the agent when to use it, so there's nothing to add to your `AGENTS.md`.

By hand, Claude Code:

```
claude mcp add --scope user loops -- loops mcp
```

Codex, in `~/.codex/config.toml`, with the Herdr terminal passed on and the tools approved:

```toml
[mcp_servers.loops]
command = "loops"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID"]
default_tools_approval_mode = "approve"
```

Antigravity, from a clone of this repository (see [the plugin's README](integrations/agy/README.md)): `agy mcp add loops loops mcp`, then `agy plugin install ./integrations/agy` and `agy plugin enable loops`.

## Herdr

`loops setup` installs the mod when it finds Herdr, and `loops herdr install` installs it alone. Then open it once on each layout you use:

```
herdr-app do mod.open '{"name":"loops"}'
```

Or open `Loops` from the command palette (Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). Run either command again after upgrading loops, and `loops herdr uninstall` to remove the mod.

A `<n> loops` button at the top right, beside Files and Changes, counts the focused session's open loops. Click it for a searchable list: Enter pastes a loop into the prompt without sending it, and Cmd+Backspace or its `×` dismisses it. Each loop's ring fills as it waits, turning amber after a day and coral after three. Bind `loops.toggle` to a key to open the list from the keyboard.

## How it works

The agent records a loop when the conversation moves past a question or idea, and closes it once it's settled. Each agent session has its own ledger: resume the session, in Herdr or out, and its loops come back. A new session starts empty. A Claude Code session moved to the background takes its loops along, and shows them in the tab you watch it from. Ledgers live under `~/.local/state/loops`, or `$XDG_STATE_HOME/loops` if set.

Known gaps:

- After `/clear` in Claude Code, loops stay with the old session until Claude Code restarts.
- Without the `env_vars` line above, Codex doesn't show its loops in Herdr.
- A Claude Code background job opened with `claude attach` shows its loops in no tab.

## Development

```
cargo test
cargo clippy --all-targets -- -D warnings
node --test tests/test_herdr_logic.mjs
```

See [AGENTS.md](AGENTS.md) for CI, releases and evals.

## License

MIT
