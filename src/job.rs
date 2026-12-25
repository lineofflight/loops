//! A Claude Code session moved to the background (`←`, `/background`,
//! `claude --bg`): a job under Claude Code's daemon, which carries on in
//! a new process while the terminal it left is free, or shows it through
//! the process that parked it, its viewer. The job inherits the daemon's
//! `HC_TERMINAL_ID`, the terminal the daemon happened to be started in,
//! where some other agent may run. So in a job that variable is not
//! believed: the job's loops show in the terminal its viewer runs in,
//! and in none while nobody parked it or the viewer has gone.
//!
//! Claude Code documents none of what this reads, so anything missing
//! or of another shape means no terminal, the file alone, silently:
//!
//! - `CLAUDE_JOB_DIR`, `<config>/jobs/<job>`, in the environment of the
//!   job's MCP servers and shell commands, and of whatever they start.
//! - `<config>/sessions/<pid>.json`, a record of each running process:
//!   its `pid`, and in `procStart` when it started, by which a record
//!   that outlived its process, whose id went to another since, is
//!   told. The job's own holds `"jobId":"<job>"`. The viewer's holds
//!   `"parkedJobId":"<job>"`, and in `sessionId` the session that was
//!   moved, the original. The `*.key` files beside them are
//!   credentials, and never opened.
//! - `<config>/jobs/<job>/state.json`, whose `movedFromSessionId` names
//!   the original too, until the job's first turn rewrites the file,
//!   and whose `sessionId` and `resumeSessionId` name the job's own.
//!
//! The job is a copy of the original under a new session id, and from
//! then on the conversation: its viewer shows the job, and reopens it
//! once stopped, never the original again. So the job takes on the
//! original's open loops, as `Store::load` has it.

use crate::ledger::normalize;
use crate::store::hc;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The background job this process runs in or under.
struct Job {
    /// Its id, as `claude attach` takes it.
    id: String,
    /// Its directory, `<config>/jobs/<id>`.
    dir: PathBuf,
}

/// The process that parked a job, and the session it had been.
struct Viewer {
    pid: u32,
    session: Option<String>,
}

/// The JSON in `file`, null when there is none to read.
fn read(file: &Path) -> Value {
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

impl Job {
    fn from_env() -> Option<Job> {
        let dir = std::env::var_os("CLAUDE_JOB_DIR").filter(|dir| !dir.is_empty())?;
        let dir = PathBuf::from(dir);
        Some(Job {
            id: dir.file_name()?.to_str()?.to_string(),
            dir,
        })
    }

    /// The process that runs the job, and the one that parked it.
    fn processes(&self) -> (Option<u32>, Option<Viewer>) {
        let sessions = self.dir.parent().and_then(Path::parent);
        let records = sessions.and_then(|config| fs::read_dir(config.join("sessions")).ok());
        let records: Vec<PathBuf> = records
            .map(|records| records.flatten().map(|record| record.path()).collect())
            .unwrap_or_default();
        let named = |key| records.iter().find_map(|record| self.named(record, key));
        let viewer = named("parkedJobId").map(|(pid, record)| Viewer {
            pid,
            session: record["sessionId"].as_str().map(String::from),
        });
        (named("jobId").map(|(pid, _)| pid), viewer)
    }

    /// The process `record` is of, and the record, if it names the job
    /// under `key` and that process still runs.
    fn named(&self, record: &Path, key: &str) -> Option<(u32, Value)> {
        let name = record.file_name()?.to_str()?.strip_suffix(".json")?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let record = read(record);
        if record[key].as_str() != Some(&self.id) {
            return None;
        }
        let pid = u32::try_from(record["pid"].as_u64()?).ok()?;
        let since = normalize(record["procStart"].as_str()?);
        (started(pid)? == since).then_some((pid, record))
    }

    /// The session `session`, the job's own, was moved from: the one
    /// its viewer had been, else the one the job's state names, which it
    /// does until the job's first turn. None for any other session run
    /// under the job, an agent's it started.
    ///
    /// The job's session has an id that opens with the job's, until
    /// `/clear` and a restart give it another, which the state names.
    fn origin(&self, session: &str, viewer: Option<&Viewer>) -> Option<String> {
        let state = read(&self.dir.join("state.json"));
        let named = |key: &str| state[key].as_str().map(String::from);
        let own = session
            .strip_prefix(&self.id)
            .is_some_and(|rest| rest.starts_with('-'))
            || [named("sessionId"), named("resumeSessionId")].contains(&Some(session.into()));
        let origin = viewer.and_then(|viewer| viewer.session.clone());
        origin
            .or_else(|| named("movedFromSessionId"))
            .filter(|origin| own && origin != session)
    }
}

/// When the process `pid` started, as Claude Code 2.1.358 writes it in
/// `procStart`: on Linux its start time in `/proc/<pid>/stat`, in clock
/// ticks since boot, elsewhere what `ps -o lstart=` prints in UTC. None
/// when no such process runs.
fn started(pid: u32) -> Option<String> {
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        // The 22nd field, counted past the name, which may hold spaces.
        let fields = stat.rsplit_once(") ")?.1;
        return fields.split(' ').nth(19).map(String::from);
    }
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    Some(normalize(&String::from_utf8_lossy(&out.stdout))).filter(|at| !at.is_empty())
}

/// Every running process's parent.
fn parents() -> HashMap<u32, u32> {
    let out = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .output();
    let Ok(out) = out else {
        return HashMap::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut ids = line.split_whitespace().map(str::parse);
            Some((ids.next()?.ok()?, ids.next()?.ok()?))
        })
        .collect()
}

/// Whether the process `pid` is `root`, or started by it, however far
/// down.
fn under(root: u32, pid: u32, parents: &HashMap<u32, u32>) -> bool {
    // As deep as a process tree gets, and no deeper should it loop.
    let mut pid = Some(pid);
    for _ in 0..64 {
        match pid {
            Some(pid) if pid == root => return true,
            Some(child) => pid = parents.get(&child).copied().filter(|up| *up != child),
            None => return false,
        }
    }
    false
}

/// Whether the process `pid` runs in `terminal`: under the process
/// Herdr runs there. A terminal on another machine has other processes
/// behind the same ids, and runs none of this one's.
fn runs(terminal: &str, pid: u32, parents: &HashMap<u32, u32>) -> bool {
    if terminal.contains('/') {
        return false;
    }
    let shown = hc(&["get", "--json", terminal])
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| serde_json::from_slice::<Value>(&out.stdout).ok());
    let root = shown.and_then(|shown| u32::try_from(shown["pid"].as_u64()?).ok());
    root.is_some_and(|root| under(root, pid, parents))
}

/// The terminals on this machine.
fn terminals() -> Vec<String> {
    let listed = hc(&["ls", "--json"])
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| serde_json::from_slice::<Value>(&out.stdout).ok());
    let Some(Value::Array(terminals)) = listed.map(|mut listed| listed["terminals"].take()) else {
        return Vec::new();
    };
    terminals
        .iter()
        .filter_map(|terminal| terminal["address"].as_str().map(String::from))
        .collect()
}

/// Where a session shows its loops, and what it takes on.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The terminal its ledger is mirrored to.
    pub terminal: Option<String>,
    /// The session it was moved from, whose loops it takes on.
    pub origin: Option<String>,
}

/// The place of `session`, where `own` is the terminal the environment
/// names. Outside a background job that is `own`.
///
/// Under a job's directory, what counts is whether the job's process
/// started this one:
///
/// - If so, this is the job, or runs in its shell with the terminal it
///   inherited: its place is the terminal the job's viewer runs in, none
///   without one, and it takes on the original's loops.
/// - If not, it is an agent started from the job's shell in a terminal
///   of its own, as `hc run` starts one, with the job's directory still
///   in its environment. It keeps `own`, if that terminal's process did
///   start it, and takes on nothing.
/// - With no record of the job's process there is no telling, so it
///   keeps to its file.
///
/// That the terminal's process is above this one would not do alone:
/// the daemon is the child of whichever Claude Code started it, for as
/// long as that one runs, and every job is under the daemon.
pub fn place(session: Option<&str>, own: Option<String>) -> Place {
    let Some(job) = Job::from_env() else {
        return Place {
            terminal: own,
            origin: None,
        };
    };
    let (Some(process), viewer) = job.processes() else {
        return Place::default();
    };
    let parents = parents();
    let me = std::process::id();
    if !under(process, me, &parents) {
        return Place {
            terminal: own.filter(|own| runs(own, me, &parents)),
            origin: None,
        };
    }
    let origin = session.and_then(|session| job.origin(session, viewer.as_ref()));
    let terminal = viewer.and_then(|viewer| {
        terminals()
            .into_iter()
            .find(|terminal| runs(terminal, viewer.pid, &parents))
    });
    Place { terminal, origin }
}
