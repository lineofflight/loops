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

## Adding it to an agent

Claude Code:

```
claude mcp add --scope user loops -- loops mcp
```

Other agents that run stdio MCP servers take the same command, `loops mcp`. The server tells the agent when to use it, so there's nothing to add to your `AGENTS.md`.

Codex also needs the Herdr terminal passed on and the tools approved, in `~/.codex/config.toml`:

```toml
[mcp_servers.loops]
command = "loops"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID"]
default_tools_approval_mode = "approve"
```

Antigravity takes a plugin, installed from a clone of this repository (see [its README](integrations/agy/README.md)):

```
agy plugin install ./integrations/agy
agy plugin enable loops
```

## Herdr

```
loops herdr install
herdr-app do mod.open '{"name":"loops"}'
```

Or open `Loops` from the command palette (Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). Open it once on each layout you use. Run `loops herdr install` again after upgrading loops, and `loops herdr uninstall` to remove it.

The status bar shows `<n> loops` for the focused session. Click it for a searchable list: Enter pastes a loop into the prompt without sending it, and Cmd+Backspace or its `×` dismisses it. Each loop's ring fills as it waits, turning amber after a day and coral after three. Bind `loops.toggle` to a key to open the list from the keyboard.

## How it works

The agent records a loop when the conversation moves past a question or idea, and closes it once it's settled. Each agent session has its own ledger: resume the session, in Herdr or out, and its loops come back. A new session starts empty. Ledgers live under `~/.local/state/loops`, or `$XDG_STATE_HOME/loops` if set.

Known gaps:

- After `/clear` in Claude Code, loops stay with the old session until Claude Code restarts.
- Without the `env_vars` line above, Codex doesn't show its loops in Herdr.

## Development

```
cargo test
cargo clippy --all-targets -- -D warnings
node --test tests/test_herdr_logic.mjs
```

See [AGENTS.md](AGENTS.md) for CI, releases and evals.

## License

MIT
