//! `loops upgrade`: the latest release, when it is newer than this
//! binary, installed over it by the installer built in, `docs/install.sh`,
//! and the new binary's `loops setup --refresh` then run to update the
//! Herdr mod and the Antigravity plugin where they're installed. A binary
//! Homebrew installed is left to Homebrew. `loops mcp` starts it in the
//! background at most once a day. The network is reached only through
//! `curl`, as the installer does.

use crate::setup::say;
use crate::store;
use serde_json::Value;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

/// The installer, which downloads a release, checks it against the
/// release's checksums and puts it beside the binary before renaming it
/// over it, so a process running the old one keeps its file.
const INSTALL_SH: &str = include_str!("../docs/install.sh");

/// Where GitHub names the latest release, which the installer asks too.
const LATEST: &str = "https://api.github.com/repos/lineofflight/loops/releases/latest";

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The file in the state directory saying when `loops mcp` last started
/// an upgrade, in seconds since the epoch.
const CHECKED: &str = "upgrade-checked";

const DAY: u64 = 24 * 60 * 60;

/// Upgrades to the latest release, if newer, and says so in a line;
/// false if it failed.
pub fn run() -> bool {
    upgrade().unwrap_or_else(|e| {
        eprintln!("loops: {e}");
        false
    })
}

fn upgrade() -> Result<bool, String> {
    let exe = exe().map_err(|e| format!("can't find this binary: {e}"))?;
    if homebrew(&exe) {
        say("Homebrew installed loops, so upgrade it with: brew upgrade loops");
        return Ok(true);
    }
    let latest = latest()?;
    if !newer(&latest, VERSION) {
        say(&format!("loops v{VERSION} is up to date"));
        return Ok(true);
    }
    let dir = exe.parent().ok_or("this binary is in no directory")?;
    install(dir, &latest)?;
    // The new binary has the new mod and plugin built in. It says what
    // failed itself.
    let refreshed = Command::new(dir.join("loops"))
        .args(["setup", "--refresh"])
        .stdin(Stdio::null())
        .status();
    say(&format!(
        "Upgraded loops v{VERSION} to v{}",
        latest.trim_start_matches('v')
    ));
    match refreshed {
        Ok(status) => Ok(status.success()),
        Err(e) => Err(format!("can't run the new loops: {e}")),
    }
}

/// This binary, its links resolved: where Homebrew keeps it, and where
/// the new one goes.
fn exe() -> std::io::Result<PathBuf> {
    env::current_exe()?.canonicalize()
}

/// Whether Homebrew installed `exe`, which it keeps in its Cellar.
fn homebrew(exe: &Path) -> bool {
    exe.components().any(|part| part.as_os_str() == "Cellar")
}

/// The latest release's tag, like `v0.2.0`.
fn latest() -> Result<String, String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "60", LATEST])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run curl: {e}"))?;
    let release: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    match release["tag_name"].as_str() {
        Some(tag) if out.status.success() && parse(tag).is_some() => Ok(tag.to_string()),
        _ => {
            let said = String::from_utf8_lossy(&out.stderr)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let failed = "could not find the latest release";
            Err(if said.is_empty() {
                failed.into()
            } else {
                format!("{failed}: {said}")
            })
        }
    }
}

/// A version's numbers, and whether it's a pre-release, which comes
/// before the release of the same numbers. Anything else, build metadata
/// included, isn't a version here.
fn parse(version: &str) -> Option<([u64; 3], bool)> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let identifiers = |pre: &str| {
        !pre.is_empty()
            && pre
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
    };
    if !pre.is_none_or(identifiers) {
        return None;
    }
    let mut parts = core.split('.').map(|part| {
        part.parse()
            .ok()
            .filter(|_| part.bytes().all(|b| b.is_ascii_digit()))
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((numbers, pre.is_some()))
}

/// Whether `latest` is a later version than `current`: never merely a
/// different one, so a build from main isn't swapped for the release it
/// came after.
fn newer(latest: &str, current: &str) -> bool {
    match (parse(latest), parse(current)) {
        (Some((latest, latest_pre)), Some((current, current_pre))) => {
            latest > current || (latest == current && current_pre && !latest_pre)
        }
        _ => false,
    }
}

/// Installs the release `tag` into `dir` with the installer built in,
/// which says why if it fails.
fn install(dir: &Path, tag: &str) -> Result<(), String> {
    let failed = || format!("could not install {tag}");
    let mut sh = Command::new("sh")
        .env("LOOPS_VERSION", tag)
        .env("LOOPS_INSTALL_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("can't run sh: {e}"))?;
    if let Some(mut script) = sh.stdin.take() {
        // Should sh go early, its status says so.
        let _ = script.write_all(INSTALL_SH.as_bytes());
    }
    let status = sh.wait().map_err(|e| format!("{}: {e}", failed()))?;
    if status.success() {
        Ok(())
    } else {
        Err(failed())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// For `loops mcp`: `loops upgrade`, at most once a day, started on its
/// own and left to finish after the server, without a word on the
/// server's stdout, where the agent reads it. One that fails is tried
/// again the next day. Not when `LOOPS_NO_UPDATE` is set, nor for
/// Homebrew's binary.
pub fn check_daily() {
    if env::var_os("LOOPS_NO_UPDATE").is_some_and(|off| !off.is_empty()) {
        return;
    }
    let Ok(exe) = exe() else { return };
    if homebrew(&exe) {
        return;
    }
    let Some(file) = store::state_dir().map(|dir| dir.join(CHECKED)) else {
        return;
    };
    let now = now();
    let last = fs::read_to_string(&file)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    if last.is_some_and(|last| now.checked_sub(last).is_some_and(|age| age < DAY)) {
        return;
    }
    // Written first, so servers starting together start one upgrade.
    let written = file
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&file, format!("{now}\n")));
    if written.is_err() {
        return;
    }
    let started = Command::new(&exe)
        .arg("upgrade")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Ok(mut upgrade) = started {
        // Reaped when it ends, should the server still be running.
        thread::spawn(move || upgrade.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_version_is_newer() {
        for (latest, current) in [
            ("v0.2.0", "0.1.0"),
            ("v0.1.1", "0.1.0"),
            ("v1.0.0", "0.9.9"),
            ("v0.10.0", "0.9.0"),
            ("0.2.0", "0.1.0"),
            ("v0.2.0", "0.2.0-beta.1"),
            ("v0.2.0-beta.1", "0.1.0"),
        ] {
            assert!(newer(latest, current), "{latest} over {current}");
        }
        for (latest, current) in [
            ("v0.1.0", "0.1.0"),
            ("v0.1.0", "0.2.0"),
            ("v0.9.0", "0.10.0"),
            ("v0.2.0-beta.1", "0.2.0"),
            ("v0.2", "0.1.0"),
            ("v0.2.0.1", "0.1.0"),
            ("v+1.0.0", "0.1.0"),
            ("v1.0.0+build", "0.1.0"),
            ("v1.0.0-", "0.1.0"),
            ("v1.0.0-a/b", "0.1.0"),
            ("latest", "0.1.0"),
            ("", "0.1.0"),
        ] {
            assert!(!newer(latest, current), "{latest} over {current}");
        }
    }

    #[test]
    fn homebrew_s_binary_is_in_its_cellar() {
        assert!(homebrew(Path::new(
            "/opt/homebrew/Cellar/loops/0.1.0/bin/loops"
        )));
        assert!(homebrew(Path::new(
            "/home/linuxbrew/.linuxbrew/Cellar/loops/0.1.0/bin/loops"
        )));
        assert!(!homebrew(Path::new("/Users/me/.local/bin/loops")));
        assert!(!homebrew(Path::new("/Users/me/Cellars/loops")));
    }
}
