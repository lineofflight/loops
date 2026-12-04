//! `loops upgrade`, and the one `loops mcp` starts each day, run from a
//! copy of the binary in a temporary folder, with its own home, no `XDG_*`
//! variables, and a mock `curl` that answers the latest-release lookup
//! from a file and fetches nothing but `file://` URLs: the releases made
//! here, laid out as the release workflow lays them out. Nothing reaches
//! the network, the user's home or the binary under test.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The binary under test, which is copied, never run to upgrade itself.
const BUILT: &str = env!("CARGO_BIN_EXE_loops");

/// The Herdr mod in this checkout.
const MOD_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/integrations/herdr/mods/loops");

const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-musl",
    "x86_64-unknown-linux-musl",
];

/// What would move or reveal the user's files, agents or Herdr, or say
/// where or what to install.
const CLEARED: [&str; 14] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_BIN_HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "HERDR_APP_HOME",
    "HERDR_APP_BIN",
    "HC_TERMINAL_ID",
    "LOOPS_NO_UPDATE",
    "LOOPS_VERSION",
    "LOOPS_INSTALL_DIR",
];

const DAY: u64 = 24 * 60 * 60;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

struct Env {
    dir: TempDir,
}

impl Env {
    /// `bin/loops`, a copy of the binary under test, and the mocks.
    fn new() -> Env {
        let env = Env {
            dir: tempfile::tempdir().unwrap(),
        };
        for dir in ["home", "bin", "mocks", "release", "tmp"] {
            fs::create_dir_all(env.path(dir)).unwrap();
        }
        fs::copy(BUILT, env.loops()).unwrap();
        env.mock(
            "curl",
            &format!(
                r#"case "$*" in
  *https://api.github.com/repos/lineofflight/loops/releases/latest*) exec cat '{}' ;;
  *file://*) exec /usr/bin/curl "$@" ;;
esac
echo "curl: unexpected: $*" >&2
exit 2"#,
                env.path("latest.json").display()
            ),
        );
        env.mock("hc", "exit 1");
        env
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn loops(&self) -> PathBuf {
        self.path("bin/loops")
    }

    fn mod_dir(&self) -> PathBuf {
        self.path("home/.config/herdr-app/mods/loops")
    }

    /// A mock on PATH that logs its calls, then runs `body`.
    fn mock(&self, name: &str, body: &str) {
        let path = self.path("mocks").join(name);
        let log = self.path(&format!("{name}.log"));
        fs::write(
            &path,
            format!("#!/bin/sh\necho \"$*\" >>'{}'\n{body}\n", log.display()),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The lines a mock was called with.
    fn calls(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.path(&format!("{name}.log")))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    /// Waits for `name` to have been called `n` times.
    fn wait_for_calls(&self, name: &str, n: usize) {
        let start = Instant::now();
        while self.calls(name).len() < n {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{name} was called {:?}",
                self.calls(name)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(self.calls(name).len(), n, "{:?}", self.calls(name));
    }

    /// GitHub names `tag` the latest release.
    fn latest(&self, tag: &str) {
        let release = json!({ "tag_name": tag, "name": tag, "prerelease": false });
        fs::write(self.path("latest.json"), release.to_string()).unwrap();
    }

    /// The release `tag`, of every target: a `loops` that logs how it's
    /// called, then runs the binary under test. Returns that `loops`.
    fn release(&self, tag: &str) -> String {
        let stage = self.path("stage");
        fs::create_dir_all(&stage).unwrap();
        let binary = format!(
            "#!/bin/sh\necho \"$*\" >>'{}'\nexec '{BUILT}' \"$@\"\n",
            self.path("new-loops.log").display()
        );
        fs::write(stage.join("loops"), &binary).unwrap();
        fs::set_permissions(stage.join("loops"), fs::Permissions::from_mode(0o755)).unwrap();
        let dir = self.path("release").join(tag);
        fs::create_dir_all(&dir).unwrap();
        for target in TARGETS {
            let tarball = dir.join(format!("loops-{tag}-{target}.tar.gz"));
            let tar = Command::new("tar")
                .arg("-czf")
                .arg(&tarball)
                .arg("-C")
                .arg(&stage)
                .arg("loops")
                .status()
                .unwrap();
            assert!(tar.success());
        }
        let sums = Command::new("sh")
            .arg("-c")
            .arg(
                r#"cd "$1" && for f in loops-*.tar.gz; do
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$f"; else shasum -a 256 "$f"; fi
done >SHA256SUMS"#,
            )
            .arg("sh")
            .arg(&dir)
            .status()
            .unwrap();
        assert!(sums.success());
        binary
    }

    /// `exe <args>`, with only the mocks and the system's tools on PATH,
    /// and the releases made here.
    fn command(&self, exe: &Path, args: &[&str]) -> Command {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(self.dir.path())
            .env("HOME", self.path("home"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("mocks").display()),
            )
            .env("TMPDIR", self.path("tmp"))
            .env(
                "LOOPS_RELEASE_BASE_URL",
                format!("file://{}", self.path("release").display()),
            )
            .env("HC_BIN", self.path("mocks/hc"));
        for var in CLEARED.iter().chain(&loops::store::SESSION_VARS) {
            cmd.env_remove(var);
        }
        cmd
    }

    fn upgrade(&self) -> Output {
        self.command(&self.loops(), &["upgrade"]).output().unwrap()
    }

    /// The binary's inode, which a new install changes.
    fn inode(&self) -> u64 {
        fs::metadata(self.loops()).unwrap().ino()
    }

    /// The names in `dir`.
    fn names(&self, dir: &str) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.path(dir))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// `loops mcp` from `exe`, with `vars` set, initialized and hung up
    /// on: every message it printed.
    fn serve(&self, exe: &Path, vars: &[(&str, &str)]) -> Vec<Value> {
        let mut child = self
            .command(exe, &["mcp"])
            .envs(vars.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" },
            },
        });
        writeln!(stdin, "{initialize}").unwrap();
        stdin.flush().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut printed = String::new();
        stdout.read_line(&mut printed).unwrap();
        drop(stdin);
        // To the end: every process holding the server's stdout gone.
        stdout.read_to_string(&mut printed).unwrap();
        child.wait().unwrap();
        printed
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn checked_file(&self) -> PathBuf {
        self.path("home/.local/state/loops/upgrade-checked")
    }

    /// When `loops mcp` last started an upgrade.
    fn checked(&self) -> Option<u64> {
        let text = fs::read_to_string(self.checked_file()).ok()?;
        Some(text.trim().parse().unwrap())
    }

    fn set_checked(&self, at: u64) {
        fs::create_dir_all(self.checked_file().parent().unwrap()).unwrap();
        fs::write(self.checked_file(), format!("{at}\n")).unwrap();
    }

    /// A copy of the binary in a Cellar, as Homebrew installs it, and the
    /// link to it Homebrew puts on PATH.
    fn homebrew(&self) -> (PathBuf, PathBuf) {
        let cellar = self.path("brew/Cellar/loops/0.1.0/bin");
        fs::create_dir_all(&cellar).unwrap();
        fs::copy(BUILT, cellar.join("loops")).unwrap();
        fs::create_dir_all(self.path("brew/bin")).unwrap();
        let linked = self.path("brew/bin/loops");
        std::os::unix::fs::symlink("../Cellar/loops/0.1.0/bin/loops", &linked).unwrap();
        (cellar.join("loops"), linked)
    }
}

#[test]
fn up_to_date_or_ahead_it_changes_nothing() {
    for latest in [format!("v{VERSION}"), VERSION.to_string(), "v0.0.1".into()] {
        let env = Env::new();
        env.latest(&latest);
        env.release(&latest);
        let inode = env.inode();
        let out = env.upgrade();
        assert!(out.status.success(), "{latest}: {}", stderr(&out));
        assert_eq!(stdout(&out), format!("loops v{VERSION} is up to date\n"));
        assert!(out.stderr.is_empty(), "{}", stderr(&out));
        assert_eq!(env.inode(), inode, "{latest} replaced the binary");
        assert_eq!(env.calls("curl").len(), 1, "{:?}", env.calls("curl"));
        assert!(env.calls("new-loops").is_empty());
    }
}

#[test]
fn a_newer_release_is_installed_and_refreshes_the_mod() {
    let env = Env::new();
    env.mock("herdr-app", "");
    fs::create_dir_all(env.mod_dir()).unwrap();
    fs::write(env.mod_dir().join("main.js"), "an older mod").unwrap();
    env.latest("v999.0.0");
    let binary = env.release("v999.0.0");
    let out = env.upgrade();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        format!("Upgraded loops v{VERSION} to v999.0.0\n")
    );
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
    assert_eq!(fs::read_to_string(env.loops()).unwrap(), binary);
    assert_eq!(env.names("bin"), ["loops"], "left a staged file");
    assert!(env.names("tmp").is_empty(), "left the download");
    // The new binary updated the mod it has built in.
    assert_eq!(env.calls("new-loops"), ["setup --refresh"]);
    for (name, _) in loops::herdr::FILES {
        assert_eq!(
            fs::read(env.mod_dir().join(name)).unwrap(),
            fs::read(Path::new(MOD_SOURCE).join(name)).unwrap(),
            "{name} differs from the checkout's"
        );
    }
    assert_eq!(
        env.calls("herdr-app"),
        [format!("check {}", env.mod_dir().display())]
    );
}

#[test]
fn a_newer_release_adds_no_mod() {
    let env = Env::new();
    env.mock("herdr-app", "");
    fs::create_dir_all(env.path("home/.config/herdr-app")).unwrap();
    env.latest("v999.0.0");
    env.release("v999.0.0");
    let out = env.upgrade();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(env.calls("new-loops"), ["setup --refresh"]);
    assert!(!env.mod_dir().exists());
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn a_failed_install_leaves_the_binary() {
    let env = Env::new();
    env.latest("v999.0.0");
    let inode = env.inode();
    let out = env.upgrade();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).ends_with("loops: could not install v999.0.0\n"),
        "{}",
        stderr(&out)
    );
    assert!(stdout(&out).is_empty(), "{}", stdout(&out));
    assert_eq!(env.inode(), inode);
    assert_eq!(env.names("bin"), ["loops"], "left a staged file");
}

#[test]
fn a_failed_lookup_says_so() {
    let env = Env::new();
    let inode = env.inode();
    let out = env.upgrade();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).starts_with("loops: could not find the latest release: "),
        "{}",
        stderr(&out)
    );
    assert_eq!(env.inode(), inode);
}

#[test]
fn homebrew_s_binary_is_left_to_homebrew() {
    let env = Env::new();
    env.latest("v999.0.0");
    env.release("v999.0.0");
    let (cellar, linked) = env.homebrew();
    let inode = fs::metadata(&cellar).unwrap().ino();
    let out = env.command(&linked, &["upgrade"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "Homebrew installed loops, so upgrade it with: brew upgrade loops\n"
    );
    assert!(env.calls("curl").is_empty());
    assert_eq!(fs::metadata(&cellar).unwrap().ino(), inode);
    assert_eq!(env.names("brew/bin"), ["loops"]);
}

#[test]
fn upgrade_takes_no_arguments() {
    let env = Env::new();
    let out = env
        .command(&env.loops(), &["upgrade", "now"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("Usage: loops"), "{}", stderr(&out));
    assert!(env.calls("curl").is_empty());
}

#[test]
fn the_server_starts_an_upgrade_at_most_once_a_day() {
    let env = Env::new();
    env.latest(&format!("v{VERSION}"));
    let start = now();
    let printed = env.serve(&env.loops(), &[]);
    // Nothing but the answer to initialize, where the agent reads.
    assert_eq!(printed.len(), 1, "{printed:?}");
    assert_eq!(printed[0]["id"], 1);
    let checked = env.checked().unwrap();
    assert!((start..=now()).contains(&checked), "{checked}");
    // The upgrade runs on its own, and looks up the latest release.
    env.wait_for_calls("curl", 1);

    // Later that day, none.
    let earlier = now() - DAY + 600;
    env.set_checked(earlier);
    assert_eq!(env.serve(&env.loops(), &[]).len(), 1);
    assert_eq!(env.checked(), Some(earlier));

    // A day on, another.
    env.set_checked(now() - DAY - 1);
    let start = now();
    env.serve(&env.loops(), &[]);
    assert!(env.checked().unwrap() >= start);
    env.wait_for_calls("curl", 2);
}

#[test]
fn the_server_starts_no_upgrade_when_told_or_under_homebrew() {
    let env = Env::new();
    env.latest(&format!("v{VERSION}"));
    assert_eq!(
        env.serve(&env.loops(), &[("LOOPS_NO_UPDATE", "1")]).len(),
        1
    );
    assert_eq!(env.checked(), None);

    let (_, linked) = env.homebrew();
    assert_eq!(env.serve(&linked, &[]).len(), 1);
    assert_eq!(env.checked(), None);
    assert!(env.calls("curl").is_empty());

    // Set but empty, it says nothing.
    env.serve(&env.loops(), &[("LOOPS_NO_UPDATE", "")]);
    assert!(env.checked().is_some());
    env.wait_for_calls("curl", 1);
}
