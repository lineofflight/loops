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
//! or of another shape means no viewer, and no terminal, silently:
//!
//! - `CLAUDE_JOB_DIR`, `<config>/jobs/<job>`, in the environment of the
//!   job's MCP servers and shell commands, and of whatever they start.
//! - `<config>/sessions/<pid>.json`, a record of each running process.
//!   The viewer's holds `"parkedJobId":"<job>"`, its `pid`, and in
//!   `procStart` when that process started, by which a record that
//!   outlived its process, whose id went to another since, is told.
//!   The `*.key` files beside them are credentials, and never opened.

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
    /// Claude Code's config directory, `~/.claude` unless moved.
    config: PathBuf,
}

impl Job {
    fn from_env() -> Option<Job> {
        let dir = std::env::var_os("CLAUDE_JOB_DIR").filter(|dir| !dir.is_empty())?;
        let dir = Path::new(&dir);
        Some(Job {
            id: dir.file_name()?.to_str()?.to_string(),
            config: dir.parent()?.parent()?.to_path_buf(),
        })
    }

    /// The process that parked the job and still runs.
    fn viewer(&self) -> Option<u32> {
        let records = fs::read_dir(self.config.join("sessions")).ok()?;
        records
            .flatten()
            .find_map(|record| self.parked_by(&record.path()))
    }

    /// The process `record` is of, if it parked the job and still runs.
    fn parked_by(&self, record: &Path) -> Option<u32> {
        let name = record.file_name()?.to_str()?.strip_suffix(".json")?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let record: Value = serde_json::from_str(&fs::read_to_string(record).ok()?).ok()?;
        if record["parkedJobId"].as_str() != Some(&self.id) {
            return None;
        }
        let pid = u32::try_from(record["pid"].as_u64()?).ok()?;
        let since = normalize(record["procStart"].as_str()?);
        (started(pid)? == since).then_some(pid)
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

/// Whether the process `pid` runs in `terminal`: is the process Herdr
/// runs there, or started by it, however far down. A terminal on
/// another machine has other processes behind the same ids, and runs
/// none of this one's.
fn runs(terminal: &str, pid: u32, parents: &HashMap<u32, u32>) -> bool {
    if terminal.contains('/') {
        return false;
    }
    let shown = hc(&["get", "--json", terminal])
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| serde_json::from_slice::<Value>(&out.stdout).ok());
    let Some(root) = shown.and_then(|shown| shown["pid"].as_u64()) else {
        return false;
    };
    // As deep as a process tree gets, and no deeper should it loop.
    let mut pid = Some(pid);
    for _ in 0..64 {
        match pid {
            Some(pid) if u64::from(pid) == root => return true,
            Some(child) => {
                pid = parents
                    .get(&child)
                    .copied()
                    .filter(|parent| *parent != child)
            }
            None => return false,
        }
    }
    false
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

/// The terminal a command shows its loops in, where `own` is the one
/// its environment names. Outside a background job that is `own`. In or
/// under one, `own` only if this process does run there, as an agent
/// started in a terminal of its own from the job's shell does; else
/// the terminal the job's viewer runs in, and none without one.
pub fn terminal(own: Option<String>) -> Option<String> {
    let Some(job) = Job::from_env() else {
        return own;
    };
    let parents = parents();
    if let Some(own) = own.filter(|own| runs(own, std::process::id(), &parents)) {
        return Some(own);
    }
    let viewer = job.viewer()?;
    terminals()
        .into_iter()
        .find(|terminal| runs(terminal, viewer, &parents))
}
