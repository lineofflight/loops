//! A session Claude Code moved to the background: a job under its
//! daemon, which gives it the terminal the daemon was started in, some
//! other agent's. Its loops show where the process that parked it still
//! shows it, or nowhere.
//!
//! The daemon is started by whichever Claude Code first needs it, and
//! is that one's child for as long as it runs. So here the daemon's
//! terminal runs this test, which starts every job.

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
    env.set_pid("t8k", std::process::id());
    env.session("theirs", DAEMON, &["add", "Theirs"]);
    env
}

/// `loops` as the job's shell runs it for the session `session`, with
/// the daemon's terminal.
fn job_as(env: &Env, session: &str, args: &[&str]) -> Output {
    env.job_command(JOB, DAEMON, &env.work())
        .env("CLAUDE_CODE_SESSION_ID", session)
        .args(args)
        .output()
        .unwrap()
}

/// `loops` as the job's shell runs it.
fn job(env: &Env, args: &[&str]) -> Output {
    job_as(env, J, args)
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
        .job_command(JOB, Some("gone"), &env.work())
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
    // The job runs elsewhere. Its directory is inherited, and the id of
    // its session, but `t4q` runs this very test, which runs the agent.
    let elsewhere = Process::start();
    let record = json!({
        "pid": elsewhere.pid(),
        "procStart": proc_start(elsewhere.pid()),
        "kind": "bg",
        "jobId": JOB,
    });
    env.set_record(elsewhere.pid(), &record);
    env.set_pid("t4q", std::process::id());
    let agent = |session: &str, var: &str, args: &[&str]| {
        let out = env
            .command(Some("t4q"), &env.work())
            .env("CLAUDE_JOB_DIR", env.job_dir(JOB))
            .env(var, session)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        agent("codex-1", "CODEX_THREAD_ID", &["add", "Its own"]),
        "1. Its own\n"
    );
    assert_eq!(env.label_texts("t4q"), ["Its own"]);
    assert_eq!(env.mirror("t4q").unwrap()["session"], "codex-1");
    assert_eq!(env.label("t9v"), None);

    // Nor does the job's session, named from there, take on the
    // original's loops: only the job itself reads them as they are now.
    original(&env, Some("t9v"), &["add", "Alpha"]);
    assert_eq!(agent(J, "CLAUDE_CODE_SESSION_ID", &["list"]), "");
    assert_eq!(env.session_file(O).unwrap()["loops"][0]["t"], "Alpha");

    // With no record of the job's process nothing tells the agent from
    // the job, so it keeps to its file, and takes no terminal.
    let record = env
        .claude()
        .join("sessions")
        .join(format!("{}.json", elsewhere.pid()));
    fs::write(record, "{}").unwrap();
    let label = env.label("t4q");
    assert_eq!(
        agent("codex-1", "CODEX_THREAD_ID", &["add", "More"]),
        "1. Its own\n2. More\n"
    );
    assert_eq!(env.label("t4q"), label);
    assert_eq!(env.label_texts("t9v"), ["Alpha"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], O);
}

#[test]
fn a_job_with_no_record_of_its_own_process_keeps_its_file_alone() {
    let env = env();
    let process = Process::start();
    park(&env, &process, "t9v");
    original(&env, Some("t9v"), &["add", "Alpha"]);
    // It could as well be an agent the job started, in the daemon's
    // terminal or its viewer's: neither is taken, nor the original's
    // loops.
    let out = env
        .command(DAEMON, &env.work())
        .env("CLAUDE_JOB_DIR", env.job_dir(JOB))
        .env("CLAUDE_CODE_SESSION_ID", J)
        .args(["add", "Pick A or B"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1. Pick A or B\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert!(env.session_file(J).unwrap().get("terminal").is_none());
    assert_eq!(env.label_texts("t9v"), ["Alpha"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], O);
    assert_eq!(env.session_file(O).unwrap()["loops"][0]["t"], "Alpha");
    assert_daemon_s_terminal_untouched(&env);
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

/// The original session, in `terminal`.
fn original(env: &Env, terminal: Option<&str>, args: &[&str]) -> String {
    env.session(O, terminal, args)
}

/// The original session with four loops in `t9v`, two of them dismissed
/// there since it last looked, and the process that parked it.
fn parked(env: &Env) -> Process {
    original(
        env,
        Some("t9v"),
        &["add", "Alpha", "Beta", "Gamma", "Delta"],
    );
    env.dismiss_all_but("t9v", &["Beta", "Delta"]);
    let process = Process::start();
    park(env, &process, "t9v");
    process
}

#[test]
fn a_job_takes_on_what_the_label_left_of_the_original_s_loops() {
    let env = env();
    let _viewer = parked(&env);
    // The original's file is behind its label: it has not read it since.
    assert_eq!(
        env.session_file(O).unwrap()["loops"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    assert_eq!(job_ok(&env, &["list"]), "1. Beta\n2. Delta\n");
    assert_eq!(env.label_texts("t9v"), ["Beta", "Delta"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], J);
    let file = env.session_file(J).unwrap();
    assert_eq!(file["adopted"], O);
    assert_eq!(file["loops"].as_array().unwrap().len(), 2);
    // They moved: the original keeps none.
    assert_eq!(env.session_file(O), None);
    assert_daemon_s_terminal_untouched(&env);
}

/// The job's state before its first turn, which names the original.
fn moved(env: &Env) {
    let state = json!({ "sessionId": J, "resumeSessionId": J, "movedFromSessionId": O });
    fs::write(env.job_dir(JOB).join("state.json"), state.to_string()).unwrap();
}

#[test]
fn a_job_not_yet_seen_to_be_shown_takes_on_what_the_label_left_too() {
    let env = env();
    // The original's four in `t9v`, two dismissed there since, and no
    // record yet of who parked the job: only its state names the
    // original, whose file names the terminal.
    original(
        &env,
        Some("t9v"),
        &["add", "Alpha", "Beta", "Gamma", "Delta"],
    );
    env.dismiss_all_but("t9v", &["Beta", "Delta"]);
    moved(&env);

    assert_eq!(job_ok(&env, &["list"]), "1. Beta\n2. Delta\n");
    let file = env.session_file(J).unwrap();
    assert_eq!(file["adopted"], O);
    assert!(file.get("terminal").is_none());
    assert_eq!(env.session_file(O), None);
    // The terminal is not the job's yet, and stays as the original left
    // it.
    assert_eq!(env.label_texts("t9v"), ["Beta", "Delta"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], O);
    assert_daemon_s_terminal_untouched(&env);

    // What is dismissed there before the job is seen there stays
    // dropped as well.
    env.dismiss_all_but("t9v", &["Beta"]);
    let process = Process::start();
    park(&env, &process, "t9v");
    assert_eq!(job_ok(&env, &["list"]), "1. Beta\n");
    assert_eq!(env.label_texts("t9v"), ["Beta"]);
    assert_eq!(env.mirror("t9v").unwrap()["session"], J);
}

#[test]
fn a_job_takes_on_the_original_s_file_where_its_terminal_can_t_be_read() {
    let env = env();
    original(&env, Some("t9v"), &["add", "Alpha", "Beta"]);
    // The terminal closed since.
    let mut state = env.state();
    state.as_object_mut().unwrap().remove("t9v");
    env.set_state(&state);
    moved(&env);

    assert_eq!(job_ok(&env, &["list"]), "1. Alpha\n2. Beta\n");
    assert_eq!(env.session_file(J).unwrap()["adopted"], O);
    assert_eq!(env.session_file(O), None);
}

#[test]
fn clearing_a_job_s_loops_clears_what_it_had_yet_to_take_on() {
    let env = env();
    let _viewer = parked(&env);
    assert_eq!(job_ok(&env, &["clear"]), "");
    assert_eq!(job_ok(&env, &["list"]), "");
    assert_eq!(env.session_file(J).unwrap()["adopted"], O);
    assert_eq!(env.session_file(O), None);
    assert_eq!(env.label("t9v"), None);
}

#[test]
fn a_job_with_loops_already_takes_on_the_original_s_beside_them() {
    let env = env();
    // A job from before it took anything on, its own loops in its file.
    assert_eq!(
        job_ok(&env, &["add", "Mine", "delta"]),
        "1. Mine\n2. delta\n"
    );
    assert!(env.session_file(J).unwrap().get("adopted").is_none());
    let _viewer = parked(&env);
    // And one handed to the original's terminal since.
    env.ok(Some("t9v"), &["add", "Call Hans"]);

    assert_eq!(
        job_ok(&env, &["list"]),
        "1. Mine\n2. delta\n3. Beta\n4. Call Hans\n"
    );
    assert_eq!(
        env.label_texts("t9v"),
        ["Mine", "delta", "Beta", "Call Hans"]
    );
    assert_eq!(env.session_file(J).unwrap()["adopted"], O);
    assert_eq!(env.session_file(O), None);
}

#[test]
fn what_a_job_took_on_and_closed_is_never_taken_on_again() {
    let env = env();
    let _viewer = parked(&env);
    assert_eq!(job_ok(&env, &["done", "beta", "delta"]), "");
    assert_eq!(env.label("t9v"), None);
    // With nothing open, its file still says what it took on.
    let file = env.session_file(J).unwrap();
    assert_eq!(file["adopted"], O);
    assert_eq!(file["loops"], json!([]));

    // The original, resumed elsewhere, is a session of its own again.
    assert_eq!(original(&env, Some("t4q"), &["list"]), "");
    assert_eq!(original(&env, Some("t4q"), &["add", "Later"]), "1. Later\n");
    assert_eq!(job_ok(&env, &["list"]), "");
    assert_eq!(job_ok(&env, &["add", "Mine"]), "1. Mine\n");
    assert_eq!(original(&env, Some("t4q"), &["list"]), "1. Later\n");
    assert_eq!(env.label_texts("t4q"), ["Later"]);
    assert_eq!(env.label_texts("t9v"), ["Mine"]);
}

#[test]
fn the_original_resumed_brings_back_nothing_the_job_closed_or_kept() {
    let env = env();
    let mut viewer = parked(&env);
    assert_eq!(job_ok(&env, &["done", "beta"]), "1. Delta\n");
    // The viewer exits, and the original session is resumed there.
    viewer.end();
    assert_eq!(original(&env, Some("t9v"), &["list"]), "");
    // The job keeps what is open, in its file, for whoever opens it next.
    assert_eq!(job_ok(&env, &["list"]), "1. Delta\n");
    assert_eq!(env.label("t9v"), None);
}

#[test]
fn a_job_whose_terminal_was_freed_takes_on_the_original_s_file() {
    let env = env();
    // `/background` ends the process: its server took the loops off the
    // terminal, and the job's state names the session it came from.
    original(&env, None, &["add", "Alpha", "Beta"]);
    let state = json!({ "sessionId": J, "resumeSessionId": J, "movedFromSessionId": O });
    fs::write(env.job_dir(JOB).join("state.json"), state.to_string()).unwrap();

    assert_eq!(job_ok(&env, &["list"]), "1. Alpha\n2. Beta\n");
    let file = env.session_file(J).unwrap();
    assert_eq!(file["adopted"], O);
    assert!(file.get("terminal").is_none());
    assert_eq!(env.session_file(O), None);
    assert_daemon_s_terminal_untouched(&env);
}

#[test]
fn only_the_job_s_own_session_takes_the_original_s_loops() {
    let env = env();
    let _viewer = parked(&env);
    let run = |session: &str| {
        let out = job_as(&env, session, &["add", session]);
        String::from_utf8(out.stdout).unwrap()
    };
    // A `claude -p` the job ran from its shell, say, shows its loops
    // where the job does, and takes none of the original's.
    let inner = "1e55e12a-0000-4000-8000-000000000001";
    assert_eq!(run(inner), format!("1. {inner}\n"));
    assert_eq!(env.label_texts("t9v"), [inner]);
    assert_eq!(
        env.session_file(O).unwrap()["loops"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    // The job after `/clear` and a restart is under a new id, which its
    // state names: it takes them, all four now, their label gone to the
    // session before it.
    let cleared = "c1ea4ed0-0000-4000-8000-000000000002";
    let state = json!({ "sessionId": J, "resumeSessionId": cleared });
    fs::write(env.job_dir(JOB).join("state.json"), state.to_string()).unwrap();
    assert_eq!(
        run(cleared),
        format!("1. Alpha\n2. Beta\n3. Gamma\n4. Delta\n5. {cleared}\n")
    );
    assert_eq!(env.session_file(cleared).unwrap()["adopted"], O);
    assert_eq!(env.session_file(O), None);
}
