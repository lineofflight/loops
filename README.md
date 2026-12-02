# loops

Open loops ledger for coding agents, with optional UI integrations (starting with Herdr).

Keeps unanswered questions, pending choices, and parked ideas from getting buried when a conversation pivots.

## Install

```
brew install lineofflight/tap/loops
```

Or the release binary for macOS or Linux, checked against its SHA-256, into `~/.local/bin`:

```
curl -fsSL https://lineofflight.dev/loops/install.sh | sh
```

`LOOPS_VERSION` picks a release, like `v0.1.0`, instead of the latest, and `LOOPS_INSTALL_DIR` another folder. From source, with Rust 1.92 or later:

```
cargo install --git https://github.com/lineofflight/loops
```

## Usage

```
loops [--terminal <id>] [list [--json] | add <text>... | done <idx-or-match>... | clear | mcp | herdr install | herdr uninstall]
```

- `loops` or `loops list` prints the open loops, numbered. `--json` prints their texts as a JSON array.
- `loops add <text>...` records each text on one line, skipping blanks and ones already there whatever their case.
- `loops done <idx-or-match>...` closes loops by their number, or every loop containing the text, whatever its case.
- `loops clear` closes them all.
- `loops mcp` serves the same operations as MCP tools (`list`, `add`, `done`, `clear`) over stdio, and sends the open loops instructions in `initialize`, so an agent learns when to use them without edits to its `AGENTS.md`.
- `loops herdr install` installs the Herdr mod, which comes built into the binary, and `loops herdr uninstall` removes it. See [Herdr UI](#herdr-ui).

## Where open loops live

A ledger belongs to the agent session. Exit a session and resume it in the same Herdr terminal, in another one, or outside Herdr, and it has the same open loops. A new session starts with none, whatever the last one in its terminal left.

The session's ledger is one small file, `sessions/<session id>.json` under `$XDG_STATE_HOME/loops`, else `~/.local/state/loops`, used the same way by the command line and `loops mcp`, inside Herdr and out. The id is the one the agent gives the commands it runs: `CLAUDE_CODE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID` or `CODEX_THREAD_ID`. `loops mcp` inherits it from the agent that starts it, as Claude Code's does, or reads it beside each call, in `_meta`, as Codex (`threadId`) and Antigravity (`antigravity.google/root_conversation_id`) send it.

Inside Herdr (`$HC_TERMINAL_ID` set) the file is mirrored to the terminal's `herdr.loops` label through `hc label`, as `[{"t":"<text>","at":<unix_sec>}]`, which the Herdr mod shows. Plain strings still read. The mod dismisses a loop by rewriting the label, and another session hands one over with `loops --terminal <id> add`, which writes that terminal's label itself, whoever runs it. So a session writes a second label beside it, `herdr.loops.mirror`, as `{"session":"<id>","loops":[...]}`: whose ledger the label mirrors and the loops as that session left them. Every read applies what changed on the label since:

- The session's own mirror: what left the label leaves the ledger, and what joined it joins.
- Another session's mirror: a fresh session starts empty. What the earlier session left is dropped from the label, not from that session's file, so resuming it brings its loops back. Only what was added since, a hand-off, joins the ledger.
- No mirror: all of the label was handed over, and is adopted. A hand-off made before a session's first call survives this way.
- Another terminal than last time: the file and what was handed over there are joined, without duplicates, and mirrored. The old terminal's label is cleared if it is still the session's and as it left it.
- Outside Herdr: the file alone. What changes there holds when the session is back in a terminal.

With no session id, a person in a plain shell or an agent that gives none, the ledger is the terminal's label itself inside Herdr. Outside Herdr it is a local file for the workspace, the nearest folder up holding `.git`, else the current one, beside the `sessions` folder.

A file goes when its ledger empties. One left by a session that ended with loops open goes once unused for 30 days, reads counting as use: each time a session writes its file, the stale ones beside it are removed.

Known gaps:

- Claude Code's `/clear` starts a new session id without restarting its MCP servers, so `loops mcp` stays on the earlier session's ledger until Claude Code is next started.
- Codex gives its MCP servers no `HC_TERMINAL_ID` unless configured to pass it on, so under it `loops mcp` keeps the session's file without mirroring it. See below.

`HC_BIN` points at another `hc`, for tests.

## Adding it to an agent

```
claude mcp add loops -- loops mcp
```

Any agent that runs stdio MCP servers takes the same command, `loops mcp`. Codex needs two more lines in `~/.codex/config.toml`, one to pass the Herdr terminal on to the server, one to approve its tools, which `codex exec` otherwise refuses to call:

```toml
[mcp_servers.loops]
command = "loops"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID"]
default_tools_approval_mode = "approve"
```

Antigravity (`agy`) takes a plugin, in `integrations/agy/`, which registers the server and adds the one rule agy needs to read its instructions, since agy writes MCP server instructions to a file rather than into the prompt. From a clone of this repository:

```
agy plugin install ./integrations/agy
agy plugin enable loops
```

Or place its contents under `.agents/plugins/loops` in a repository to scope it there. See [`integrations/agy/README.md`](integrations/agy/README.md).

## Herdr UI

Loops comes as a Herdr mod that works on any layout, stock `main` included, with no layout of its own. It's built into the binary:

```
loops herdr install
herdr-app do mod.open '{"name":"loops"}'
```

Or open `Loops` from the command palette (Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). Open it once on each layout you use; it comes back with that layout and on each start. Run `loops herdr install` again after upgrading loops to update the mod, and `loops herdr uninstall` to remove it.

While the focused session has open loops, the status bar shows `<n> loops`, and nothing at all when it has none. Click it for a list that opens where the command palette does, with a search box that filters as you type. Up and Down move the selection. Enter, or a click on a row, pastes that loop into the terminal's prompt without sending it, by way of the clipboard. Cmd+Backspace (Ctrl+Backspace elsewhere), or the `×` that replaces a row's age under the pointer, dismisses a loop. Esc or a click outside closes the list. Each ring fills as its loop waits, amber after a day and coral after three. `loops.toggle` opens and closes the list too, for a key binding in Herdr's `keys.json`.

`loops herdr install` writes the mod's files to `~/.config/herdr-app/mods/loops` (`HERDR_APP_HOME` picks another home), updating a copy already there, then checks the mod with `herdr-app check` (`HERDR_APP_BIN` picks another `herdr-app`; with none on PATH, the check is skipped). Both commands refuse a symlink there, such as a checkout linked in for development, and leave it alone. From a clone of this repository, `integrations/herdr/install.sh` installs the checkout's copy the same way. By hand, copy `main.js`, `logic.js`, `mod.json` and the `.svg` files from `integrations/herdr/mods/loops/` to that folder, then open it as above.

## Development

```
cargo test
cargo clippy --all-targets -- -D warnings
node --test tests/test_herdr_logic.mjs
```

`cargo test` also runs the prototype's `prototype/test_loops.sh` against the binary, unchanged but for its first case: outside Herdr the prototype exited 2. And `tests/packaging.sh`, which runs both install scripts and renders the formula, offline.

`.github/workflows/check.yml` runs these on Linux and macOS for every pull request and push to main.

Pushing a `v*` tag that matches `Cargo.toml`'s version releases it: `.github/workflows/release.yml` checks, builds the four tarballs (macOS and Linux, arm and Intel), publishes them on GitHub with `SHA256SUMS` and the formula, and commits the formula to `lineofflight/homebrew-tap` when the `HOMEBREW_TAP_TOKEN` secret is set. Run by hand, it checks and builds without publishing.

`scripts/eval.sh` runs the multi-turn evals of the open loops instructions through `claude plugin eval`. They are real Claude Code sessions and spend tokens; `scripts/eval.sh --case question-pivot --runs 1` runs one case once. `.github/workflows/evals.yml` runs them on pull requests that change the instructions or the evals, with the lineofflight organization's `ANTHROPIC_API_KEY` secret, and skips them when it is unavailable, as on a pull request from a fork.

## Layout

- `src/`: the `loops` binary. `ledger.rs` is the entries and what `add` and `done` do to them, `store.rs` where they live, `mcp.rs` the MCP server and its instructions, `herdr.rs` the Herdr mod built in and `loops herdr`, `main.rs` the command line.
- `tests/`: the command line (`cli.rs`, the prototype's cases ported), a session's ledger as it moves between terminals and out of Herdr (`session.rs`), the MCP server over real stdio (`mcp.rs`), `loops herdr install` and `uninstall` (`herdr.rs`), the prototype's own script (`prototype.rs`), the install scripts and the formula (`packaging.sh`, run by `packaging.rs`), and Node unit tests for the Herdr mod logic (`test_herdr_logic.mjs`).
- `evals/`: the eval cases (`cases/`), each a resumed session's history, the next turn and its graders, and `histories.py`, which writes the histories.
- `scripts/eval.sh`: runs the evals against this binary.
- `scripts/render-formula.sh`: renders a release's Homebrew formula from `packaging/homebrew/loops.rb` and its `SHA256SUMS`.
- `.github/workflows/`: the checks on every pull request (`check.yml`), the evals on pull requests that touch them (`evals.yml`), and the release, on a `v*` tag (`release.yml`).
- `integrations/herdr/`: the Herdr mod (`mods/loops/`), which puts `<n> loops` in the status bar of any layout and opens a palette-style list to search, paste and dismiss loops, with 4-stage closing age rings and the resting age swapping to `×` under the pointer, and `install.sh`, which copies this checkout's copy into Herdr. The binary builds in the same files for `loops herdr install`.
- `integrations/agy/`: the Antigravity plugin: the server (`mcp_config.json`), a one-line rule to read its instructions (`rules/AGENTS.md`) and `plugin.json`, its version kept with `Cargo.toml`'s.
- `docs/`: the one-page site at <https://lineofflight.dev/loops/>, served by GitHub Pages, with its iA Writer fonts (`fonts/`), and `install.sh`, the release installer it serves.
- `packaging/homebrew/loops.rb`: the formula's template.
- `prototype/`: the Python prototype CLI (`loops`) and shell test suite (`test_loops.sh`) from `dotfiles`, the reference for the binary's behavior.

## License

MIT
