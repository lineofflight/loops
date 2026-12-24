//! `loops mcp`: the ledger as an MCP server over stdio, its tools the
//! command line's own, and the instructions that teach an agent when to
//! use them, sent once, in `initialize`. Run by the agent, it inherits the
//! agent's session id, `HC_TERMINAL_ID` and working directory, so it finds
//! the same ledger the command line would there. An agent that names the
//! session in each call instead, as Codex and Antigravity do in `_meta`,
//! gets that session's.
//!
//! Inside Herdr the terminal's label shows a session's loops only while
//! its agent runs there: as the server ends, with the agent, it takes
//! them off the label, and started by Claude Code it puts its session's
//! there at once, without waiting for a call.

use crate::ledger::{self, Entry};
use crate::store::{Error, Store};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::*;
use rmcp::service::RequestContext;
use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt, schemars, tool, tool_handler,
    tool_router,
};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::signal::unix::{SignalKind, signal};

/// How to keep the ledger, sent to every agent as it connects.
pub const INSTRUCTIONS: &str = "\
Keep a ledger of open loops with this server's tools: questions the user hasn't answered, asks you parked or couldn't finish, and things waiting on the user or a background job. The ledger is where the user sees them, so never write an open loops footer or list (\"Still open\", \"Carried\" or the like) in your replies, even if earlier replies had one; move its items into the ledger instead.

When a turn calls for recording something, that comes first, on its own: if these tools must be loaded, load them on their own, not alongside another tool, then `list`, then `add`, and only then start on the user's message, with no file search or read, and no text, before.

- Never add an ask you're working on now, or anything the user first hears of in your reply (a question it asks, what an agent's message just brought, a decision on that): those wait for the next turn.
- An idea or tangent parked for later in this turn, by the user (\"at some point\", \"let's park that\") or by you in your reply, goes in that same turn: `list`, then `add`, before you reply. Leave out what the user keeps for themselves (\"I'll say when\").
- At the start of each new turn, look back to your last reply to the user, past any agent or background messages since (an `<hc>` message, a task notification), and at your answers to those. If any of them left an unanswered question, pending choice, parked idea, or follow-up you put off, and this turn moves past it, with the user's message on something else or an agent or background message arriving before the user replied, record it immediately: `list`, then `add`, before any other tool call or any text.
- Treat a task you handed the user to do outside the chat (a message to send, a booking to fix, a draft or link to read) like an unanswered question, even with no question asked: until the user says they're on it, done with it, or dropping it, they may have missed it, so record it the same way.
- Check current loops with `list` before updating, so items dismissed in the UI stay dropped. Also call `list` first in every turn that follows one which left loops in the ledger, even if you don't mean to change it. A loop you recorded that `list` no longer shows was dismissed: never add it back or ask about it again.
- Name each item in a few words; don't re-ask it in full.
- Leave out work already in hand (a running job, another agent on it, your next step once it reports) until it has been going for more than two hours; then record it once.
- Leave out waits on a third party, however long (a support ticket, an email reply, a vendor's or partner's approval): nobody here can act on them yet.
- Close an item with `done` once it's answered, done, or the user says to drop it. Close or update a background job's item in the turn its result lands.
- A loop the user names, or one you finish, that `list` doesn't show is on their tab from elsewhere, out of `done`'s reach: close it there yourself in a shell, `loops --terminal \"$HC_TERMINAL_ID\" done '<a few plain words of it>'`, rather than asking them to dismiss it. In a background job (`$CLAUDE_JOB_DIR` is set) that variable names another tab: use the id from `hc ls` whose `loops --terminal <id> list` shows the loop.
- Carry open items through compaction summaries and handoffs.";

/// What `done` says after naming what matched no open loop: an agent
/// told so tends to stop there, with the loop still on the user's tab.
const ELSEWHERE: &str = "One the user's tab still shows is closed there from a shell, as this server's instructions say.\n";

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct AddArgs {
    /// Each open loop, in a few words.
    #[schemars(length(min = 1))]
    pub items: Vec<String>,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct DoneArgs {
    /// Each loop to close: its number in `list`, or text found in it,
    /// whatever its case.
    #[schemars(length(min = 1))]
    pub items: Vec<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// The ledger as the agent reads it after a call, or what went wrong.
fn reply(result: Result<Vec<Entry>, Error>) -> CallToolResult {
    reply_after("", result)
}

/// `reply`, with `note` ahead of the ledger: what a call has to say
/// besides.
fn reply_after(note: &str, result: Result<Vec<Entry>, Error>) -> CallToolResult {
    match result {
        Ok(entries) if entries.is_empty() => {
            CallToolResult::success(vec![ContentBlock::text(format!("{note}No open loops."))])
        }
        Ok(entries) => {
            let ledger = ledger::numbered(&entries);
            CallToolResult::success(vec![ContentBlock::text(format!("{note}{ledger}"))])
        }
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e.message)]),
    }
}

/// Where agents that give their MCP servers no session id in the
/// environment name the session beside each call, in `_meta`: Codex its
/// thread, Antigravity the conversation the user started, which a
/// subagent's call names too.
const SESSION_META: [&str; 2] = ["threadId", "antigravity.google/root_conversation_id"];

/// What Claude Code calls itself, in `initialize` or beside
/// `server/discover`.
const CLAUDE_CODE: &str = "claude-code";

/// How long the server's end waits for its sessions' loops to leave
/// their terminals: the work of milliseconds, unless `hc` hangs.
const LEAVE: Duration = Duration::from_secs(2);

/// Finds the ledger of a session, the server's own when none is named.
pub type Open = dyn Fn(Option<String>) -> Result<Store, Error> + Send + Sync;

#[derive(Clone)]
pub struct Loops {
    open: Arc<Open>,
    /// The ledgers it was asked for, to leave their terminals as it ends.
    served: Arc<Mutex<Vec<Store>>>,
    /// Whether Claude Code has said it is the agent.
    met: Arc<AtomicBool>,
    tool_router: ToolRouter<Loops>,
}

#[tool_router]
impl Loops {
    pub fn new(open: Arc<Open>) -> Self {
        Self {
            open,
            served: Arc::default(),
            met: Arc::default(),
            tool_router: Self::tool_router(),
        }
    }

    /// The ledger of `session`, the server's own when none is named. A
    /// session served in another terminal until now, a background job
    /// whose viewer left or changed, leaves that one first.
    fn ledger(&self, session: Option<String>) -> Result<Store, Error> {
        let store = (self.open)(session)?;
        if let Ok(mut served) = self.served.lock()
            && !served.contains(&store)
        {
            served.retain(|old| {
                let moved = old.moved_to(&store);
                if moved {
                    let _ = old.leave();
                }
                !moved
            });
            served.push(store.clone());
        }
        Ok(store)
    }

    /// The ledger of the session a call is made in.
    fn store(&self, context: &RequestContext<RoleServer>) -> Result<Store, Error> {
        let session = SESSION_META
            .iter()
            .find_map(|name| context.meta.get(*name).and_then(|id| id.as_str()));
        self.ledger(session.map(String::from))
    }

    /// The agent said it is `client`. Claude Code's server has its
    /// session in the environment, so it loads that session's ledger now,
    /// once, as its first call would: a resumed session's loops show in
    /// its terminal at once, and what another session left there goes.
    /// In a task of its own, so the agent's answer doesn't wait for it.
    ///
    /// Any other agent names its session only in a call. One started from
    /// Claude Code's shell inherits that session's id, and loading its
    /// ledger here would take its label from its own terminal.
    fn meet(&self, client: &str) {
        if client != CLAUDE_CODE || self.met.swap(true, Ordering::Relaxed) {
            return;
        }
        let loops = self.clone();
        tokio::spawn(async move {
            let _ = loops.ledger(None).and_then(|store| store.load());
        });
    }

    #[tool(
        name = "list",
        description = "This session's open loops, numbered. Call it first in a turn, before any other tool call or reply, whenever this turn, the user's message or an agent or background one, moves past something your last reply to the user left open, or the ledger may hold loops, so loops the user dismissed stay dropped."
    )]
    async fn list(&self, context: RequestContext<RoleServer>) -> Result<CallToolResult, McpError> {
        Ok(reply(self.store(&context).and_then(|store| store.load())))
    }

    #[tool(
        name = "add",
        description = "Record open loops, a few words each: a question, pending choice, parked idea or follow-up you put off, from your last reply to the user or your answers to agent messages since, that this turn moves past, whether the user's message is on something else or an agent or background message (an `<hc>` message, a task notification) came first, an idea parked for later in this turn, by the user or by you, or a task an earlier reply handed the user that they haven't confirmed. Never the ask you're working on now, anything the user first hears of in this turn's reply (a question it asks, what an agent's message just brought, a decision on that), what the user keeps for themselves (\"I'll say when\"), work in hand (a job or another agent on it, your next step once it reports) for under two hours, or a wait on a third party, such as a support ticket or an email reply. Ones already there are skipped. Returns the ledger."
    )]
    async fn add(
        &self,
        Parameters(AddArgs { items }): Parameters<AddArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        Ok(reply(self.store(&context).and_then(|store| {
            let mut entries = store.load()?;
            if ledger::add(&mut entries, &items, now()) {
                store.save(&entries)?;
            }
            Ok(entries)
        })))
    }

    #[tool(
        name = "done",
        description = "Close open loops once answered, done or dropped, each by its number in `list` or by text found in it. Returns the ledger, after a line for each that matched no open loop."
    )]
    async fn done(
        &self,
        Parameters(DoneArgs { items }): Parameters<DoneArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let mut missed = Vec::new();
        let result = self.store(&context).and_then(|store| {
            let entries = store.load()?;
            let left;
            (left, missed) = ledger::done(&entries, &items);
            if left != entries {
                store.save(&left)?;
            }
            Ok(left)
        });
        let mut note: String = missed
            .iter()
            .map(|token| format!("No open loop matches {token:?}.\n"))
            .collect();
        if !note.is_empty() {
            note.push_str(ELSEWHERE);
        }
        Ok(reply_after(&note, result))
    }

    #[tool(
        name = "clear",
        description = "Close every open loop. Only when the user asks to clear them all."
    )]
    async fn clear(&self, context: RequestContext<RoleServer>) -> Result<CallToolResult, McpError> {
        Ok(reply(
            self.store(&context)
                .and_then(|store| store.save(&[]))
                .map(|()| Vec::new()),
        ))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Loops {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("loops", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    // The two ways an agent starts a server, each as rmcp answers it,
    // but for meeting the agent.

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, McpError> {
        self.meet(&request.client_info.name);
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    async fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> Result<DiscoverResult, McpError> {
        if let Some(client) = context.meta.client_info() {
            self.meet(&client.name);
        }
        Ok(DiscoverResult::from_server_info(
            self.supported_protocol_versions().into_owned(),
            self.get_info(),
        ))
    }
}

/// Takes the sessions of `served` off their terminals' labels, as
/// `Store::leave` does. Failures are silent, and one that hangs is left
/// behind after `LEAVE`.
fn leave(served: &Mutex<Vec<Store>>) {
    let Ok(served) = served.lock().map(|mut served| std::mem::take(&mut *served)) else {
        return;
    };
    let (done, left) = mpsc::channel();
    thread::spawn(move || {
        for store in served {
            let _ = store.leave();
        }
        let _ = done.send(());
    });
    let _ = left.recv_timeout(LEAVE);
}

/// Serves the ledgers `open` finds over stdin and stdout until the agent
/// hangs up or signals it to stop, then takes the sessions it served off
/// their terminals. Agents stop a server either way: Claude Code with
/// SIGINT, then SIGTERM, then a kill within half a second, its stdin
/// left open; Codex and Antigravity by closing stdin, with SIGTERM
/// beside or after.
pub fn serve(
    open: impl Fn(Option<String>) -> Result<Store, Error> + Send + Sync + 'static,
) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let loops = Loops::new(Arc::new(open));
    let served = loops.served.clone();
    let result = runtime.block_on(async {
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        let mut hangup = signal(SignalKind::hangup())?;
        let hung_up = async {
            let service = loops
                .serve(rmcp::transport::stdio())
                .await
                .map_err(io::Error::other)?;
            service.waiting().await.map_err(io::Error::other)?;
            Ok(())
        };
        tokio::select! {
            result = hung_up => result,
            _ = interrupt.recv() => Ok(()),
            _ = terminate.recv() => Ok(()),
            _ = hangup.recv() => Ok(()),
        }
    });
    // The signals stay caught, so one that follows doesn't cut this short.
    leave(&served);
    // After a signal a read of stdin is still waiting, and dropping the
    // runtime would wait for it.
    runtime.shutdown_background();
    result
}
