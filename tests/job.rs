//! A session Claude Code moved to the background: a job under its
//! daemon, which gives it the terminal the daemon was started in, some
//! other agent's. Its loops show where the process that parked it still
//! shows it, or nowhere.

mod common;

use common::{Env, Process, proc_start};
use serde_json::{Value, json};
use std::fs;
use std::process::Output;

/// The job, as Claude Code names it, and its session.
const JOB: &str = "0b5e55ed";
const J: &str = "0b5e55ed-4c1d-4e0a-9b7e-2f6d3a1c8e55";
/// The session it was moved from, still parked in the viewer.
const O: &str = "0919a1ed-7a3b-4f2c-8d6e-5b4c3a2f1e0d";

/// The terminal the daemon was started in, which every job inherits.
const DAEMON: Option<&str> = Some("t8k");

/// Terminals `t9v` and `t4q` beside the usual ones, and in the daemon's
/// an agent of its own, `theirs`, with a loop.
fn env() -> Env {
    let env = Env::new();
    let mut state = env.state();
    state["t9v"] = json!({});
    state["t4q"] = json!({});
    env.set_state(&state);
    env.session("theirs", DAEMON, &["add", "Theirs"]);
    env
}

/// `loops` as the job's shell runs it, in the daemon's terminal.
fn job(env: &Env, args: &[&str]) -> Output {
    env.command(DAEMON, &env.work())
        .env("CLAUDE_JOB_DIR", env.job_dir(JOB))
        .env("CLAUDE_CODE_SESSION_ID", J)
        .args(args)
        .output()
        .unwrap()
}

/// stdout of `job`, which must succeed and say nothing else.
fn job_ok(env: &Env, args: &[&str]) -> String {
    let out = job(env, args);
    assert!(out.status.success(), "loops {args:?} failed");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "", "loops {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The record of the process that parked the job and still shows it.
fn viewer(process: &Process) -> Value {
    json!({
        "pid": process.pid(),
        "sessionId": O,
        "procStart": proc_start(process.pid()),
        "kind": "interactive",
        "parkedJobId": JOB,
    })
}

/// `process` parked the job, and runs in `terminal`.
fn park(env: &Env, process: &Process, terminal: &str) {
    env.set_pid(terminal, process.pid());
    env.set_record(process.pid(), &viewer(process));
}

/// The daemon's terminal is as its own agent left it.
fn assert_daemon_s_terminal_untouched(env: &Env) {
    assert_eq!(env.label_texts("t8k"), ["Theirs"]);
    assert_eq!(env.mirror("t8k").unwrap()["session"], "theirs");
}

#[test]
fn a_job_s_loops_show_where_its_viewer_runs_not_where_the_daemon_started() {
    let env = env();
    let in_daemon_s = Process::start();
    env.set_pid("t8k", in_daemon_s.pid());
    let process = Process::start();
    park(&env, &process, "t9v");

    assert_eq!(job_ok(&env, &["add", "Pick A or B"]), "1. Pick A or B\n");
    assert_eq!(env.label_texts("t9v"), ["Pick A or B"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], J);
    assert_eq!(env.session_file(J).unwrap()["terminal"], "t9v");
    assert_daemon_s_terminal_untouched(&env);

    // Dismissed in the viewer's terminal, it is gone from the job's.
    env.dismiss_all_but("t9v", &[]);
    assert_eq!(job_ok(&env, &["list"]), "");
}

#[test]
fn a_job_nobody_shows_keeps_its_file_alone() {
    let env = env();
    assert_eq!(job_ok(&env, &["add", "Pick A or B"]), "1. Pick A or B\n");
    assert_eq!(job_ok(&env, &["list"]), "1. Pick A or B\n");
    let file = env.session_file(J).unwrap();
    assert_eq!(file["loops"][0]["t"], "Pick A or B");
    assert!(file.get("terminal").is_none());
    assert_daemon_s_terminal_untouched(&env);
    assert_eq!(env.label("t9v"), None);

    // Nor does it matter that the daemon's terminal is gone.
    let out = env
        .command(Some("gone"), &env.work())
        .env("CLAUDE_JOB_DIR", env.job_dir(JOB))
        .env("CLAUDE_CODE_SESSION_ID", J)
        .arg("list")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1. Pick A or B\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
}

#[test]
fn a_record_that_outlived_its_process_names_no_viewer() {
    let env = env();
    let mut process = Process::start();
    park(&env, &process, "t9v");
    process.end();
    assert_eq!(job_ok(&env, &["add", "Pick A or B"]), "1. Pick A or B\n");
    assert_eq!(env.label("t9v"), None);

    // Nor one whose process id went to another process since.
    let reused = Process::start();
    let mut record = viewer(&reused);
    record["procStart"] = json!("Thu Jan  1 00:00:00 1970");
    env.set_pid("t9v", reused.pid());
    env.set_record(reused.pid(), &record);
    assert_eq!(job_ok(&env, &["list"]), "1. Pick A or B\n");
    assert_eq!(env.label("t9v"), None);
    assert_daemon_s_terminal_untouched(&env);
}

#[test]
fn records_of_another_shape_are_passed_over() {
    let env = env();
    let process = Process::start();
    let pid = process.pid();
    env.set_pid("t9v", pid);
    let whole = viewer(&process);
    let sessions = env.claude().join("sessions");
    for (name, broken) in [
        ("no-start", json!({ "pid": pid, "parkedJobId": JOB })),
        (
            "text-pid",
            json!({ "pid": pid.to_string(), "procStart": whole["procStart"], "parkedJobId": JOB }),
        ),
        (
            "another-job",
            json!({ "pid": pid, "procStart": whole["procStart"], "parkedJobId": "5ca1ab1e" }),
        ),
        (
            "nested",
            json!({ "pid": pid, "procStart": whole["procStart"], "parkedJobId": [JOB] }),
        ),
        ("a-list", json!([whole])),
    ] {
        env.set_record(pid, &broken);
        job_ok(&env, &["add", name]);
        assert_eq!(env.label("t9v"), None, "{name}");
    }
    fs::write(sessions.join(format!("{pid}.json")), "{not-valid-json").unwrap();
    job_ok(&env, &["add", "corrupt"]);
    assert_eq!(env.label("t9v"), None);
    assert_daemon_s_terminal_untouched(&env);

    // Whole again, among files that are no record, it is found.
    fs::write(sessions.join(format!("{pid}.0f.key")), "secret").unwrap();
    fs::write(sessions.join("notes.json"), whole.to_string()).unwrap();
    env.set_record(pid, &whole);
    job_ok(&env, &["list"]);
    assert_eq!(env.label_texts("t9v").len(), 6);
}

#[test]
fn a_viewer_in_no_terminal_here_leaves_the_file_alone() {
    let env = env();
    let process = Process::start();
    // Its record is whole, but no terminal runs it.
    env.set_record(process.pid(), &viewer(&process));
    let elsewhere = Process::start();
    env.set_pid("t9v", elsewhere.pid());
    // Not even one on another machine with a process of the same id.
    env.set_pid("rig/t3", process.pid());
    assert_eq!(job_ok(&env, &["add", "Pick A or B"]), "1. Pick A or B\n");
    for terminal in ["t9v", "t4q", "rig/t3"] {
        assert_eq!(env.label(terminal), None, "{terminal}");
    }
    assert_daemon_s_terminal_untouched(&env);
}

#[test]
fn an_agent_started_in_a_terminal_of_its_own_from_a_job_s_shell_keeps_it() {
    let env = env();
    let process = Process::start();
    park(&env, &process, "t9v");
    // It inherits the job's directory, but `t4q` runs this very test,
    // which runs it.
    env.set_pid("t4q", std::process::id());
    let out = env
        .command(Some("t4q"), &env.work())
        .env("CLAUDE_JOB_DIR", env.job_dir(JOB))
        .env("CODEX_THREAD_ID", "codex-1")
        .args(["add", "Its own"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1. Its own\n");
    assert_eq!(env.label_texts("t4q"), ["Its own"]);
    assert_eq!(env.mirror("t4q").unwrap()["session"], "codex-1");
    assert_eq!(env.label("t9v"), None);
}

#[test]
fn a_terminal_given_outright_is_used_in_a_job_too() {
    let env = env();
    assert_eq!(
        job_ok(&env, &["--terminal", "t4q", "add", "Handed over"]),
        "1. Handed over\n"
    );
    assert_eq!(env.label_texts("t4q"), ["Handed over"]);
    assert_eq!(env.session_file(J), None);
}
