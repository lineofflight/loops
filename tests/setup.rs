//! `loops setup`, and `loops setup --refresh`, run with its own home, no `XDG_*` variables, and mock
//! agent CLIs on PATH that keep what they're told in that home, the way
//! the real ones do theirs, so nothing of the user's agents, Herdr or
//! ledgers is read or written.

use loops::setup::{AGY_FILES, CODEX_TABLE};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// The plugin in this checkout.
const AGY_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/integrations/agy");

/// The Herdr mod in this checkout.
const MOD_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/integrations/herdr/mods/loops");

const XDG: [&str; 6] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_BIN_HOME",
];

/// Where the agents keep their config, which `loops setup` must not
/// take from the user's environment.
const AGENT_HOMES: [&str; 4] = [
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "HERDR_APP_HOME",
    "HERDR_APP_BIN",
];

/// `claude mcp add`, refusing a name its user config has, as the real
/// one does.
const CLAUDE: &str = r#"
if [ "$*" != "mcp add --scope user loops -- loops mcp" ]; then
  echo "unexpected: $*" >&2
  exit 2
fi
if [ -e "$HOME/.claude.json" ]; then
  echo "MCP server loops already exists in user config" >&2
  exit 1
fi
echo '{"mcpServers":{"loops":{"command":"loops","args":["mcp"]}}}' >"$HOME/.claude.json"
echo "Added stdio MCP server loops with command: loops mcp to user config"
"#;

/// `codex mcp list --json`, reading the config as Codex does, enough to
/// fail on a table extending an inline one.
const CODEX: &str = r#"
config=${CODEX_HOME:-$HOME/.codex}/config.toml
if [ "$*" != "mcp list --json" ]; then
  echo "unexpected: $*" >&2
  exit 2
fi
if grep -q '^mcp_servers = {' "$config" 2>/dev/null &&
  grep -q '^\[mcp_servers\.' "$config"; then
  echo "Error: failed to load bootstrap configuration" >&2
  echo "Caused by: cannot extend value of type inline table with a dotted key" >&2
  exit 1
fi
if grep -qx '\[mcp_servers\.loops\]' "$config" 2>/dev/null; then
  echo '[{"name":"loops","enabled":true}]'
else
  echo '[]'
fi
"#;

/// `agy plugin`, copying a plugin into its own folder as the real one
/// does, enabled, and `agy mcp`, printing what agy 1.6.4 does but keeping
/// its servers a line each: name, status, command.
const AGY: &str = r#"
plugins=$HOME/.gemini/config/plugins
servers=$HOME/.gemini/config/mcp_servers
case "$1 $2" in
  "mcp list")
    if [ -s "$servers" ]; then
      echo "NAME   TYPE   STATUS    COMMAND/URL"
      while read -r name status command; do
        printf '%-5s  stdio  %-8s  %s\n' "$name" "$status" "$command"
      done <"$servers"
    else
      echo "No MCP servers configured."
    fi
    ;;
  "mcp add")
    shift 2
    name=$1
    shift
    mkdir -p "$HOME/.gemini/config"
    touch "$servers"
    kept=$(grep -v "^$name " "$servers")
    { [ -z "$kept" ] || echo "$kept"; echo "$name enabled $*"; } >"$servers"
    echo "Added MCP server \"$name\" (stdio)"
    ;;
  "mcp enable")
    changed=$(sed "s/^$3 disabled /$3 enabled /" "$servers")
    echo "$changed" >"$servers"
    echo "Enabled MCP server \"$3\""
    ;;
  "plugin list")
    if [ -d "$plugins/loops" ]; then
      enabled=false
      [ ! -e "$plugins/.loops-enabled" ] || enabled=true
      printf '[{"name":"loops","enabled":%s,"version":"0.1.0","path":"%s"}]\n' "$enabled" "$plugins/loops"
    else
      echo '[]'
    fi
    ;;
  "plugin install")
    [ -f "$3/plugin.json" ] || { echo "Error: no plugin.json in $3" >&2; exit 1; }
    mkdir -p "$plugins"
    rm -rf "$plugins/loops"
    cp -R "$3" "$plugins/loops"
    touch "$plugins/.loops-enabled"
    echo "  [ok]    loops"
    ;;
  "plugin enable")
    [ -d "$plugins/$3" ] || { echo "Error: plugin \"$3\" not found or invalid" >&2; exit 1; }
    touch "$plugins/.loops-enabled"
    ;;
  *)
    echo "unexpected: $*" >&2
    exit 2
    ;;
esac
"#;

struct Env {
    dir: TempDir,
}

impl Env {
    fn new() -> Env {
        let env = Env {
            dir: tempfile::tempdir().unwrap(),
        };
        for dir in ["home", "bin", "mocks", "tmp"] {
            fs::create_dir_all(env.path(dir)).unwrap();
        }
        env.mock("claude", CLAUDE);
        env.mock("codex", CODEX);
        env.mock("agy", AGY);
        env.mock("herdr-app", "");
        env.mock(
            "failing-claude",
            "echo 'Error: config is locked' >&2\nexit 1",
        );
        env.mock("hc", "exit 1");
        env
    }

    /// The same, with these mocks on PATH.
    fn with(names: &[&str]) -> Env {
        let env = Env::new();
        for name in names {
            env.put_on_path(name, name);
        }
        env
    }

    fn put_on_path(&self, mock: &str, name: &str) {
        fs::copy(self.path("mocks").join(mock), self.path("bin").join(name)).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn home(&self) -> PathBuf {
        self.path("home")
    }

    /// A mock that logs its calls, then runs `body`.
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

    fn codex_config(&self) -> PathBuf {
        self.home().join(".codex/config.toml")
    }

    fn agy_plugin(&self) -> PathBuf {
        self.home().join(".gemini/config/plugins/loops")
    }

    fn agy_servers(&self) -> PathBuf {
        self.home().join(".gemini/config/mcp_servers")
    }

    /// Antigravity with the plugin as it was when it brought the server,
    /// installed and enabled, and `servers` of its own.
    fn with_old_agy_plugin(servers: &str) -> Env {
        let env = Env::with(&["agy"]);
        fs::create_dir_all(env.agy_plugin().join("rules")).unwrap();
        for (name, text) in [
            ("plugin.json", "{\"version\":\"0.0.1\"}"),
            ("mcp_config.json", "{\"mcpServers\":{}}"),
            ("rules/AGENTS.md", "read the loops_loops server's\n"),
        ] {
            fs::write(env.agy_plugin().join(name), text).unwrap();
        }
        fs::write(env.agy_plugin().with_file_name(".loops-enabled"), "").unwrap();
        fs::write(env.agy_servers(), servers).unwrap();
        env
    }

    fn herdr_home(&self) -> PathBuf {
        self.home().join(".config/herdr-app")
    }

    fn mod_dir(&self) -> PathBuf {
        self.herdr_home().join("mods/loops")
    }

    /// `loops setup <args>`, with only the mocks and the system's tools
    /// on PATH.
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_loops"));
        cmd.arg("setup")
            .args(args)
            .current_dir(self.dir.path())
            .env("HOME", self.home())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("TMPDIR", self.path("tmp"))
            .env("HC_BIN", self.path("mocks").join("hc"))
            .env_remove("HC_TERMINAL_ID");
        for var in XDG
            .iter()
            .chain(&AGENT_HOMES)
            .chain(&loops::store::SESSION_VARS)
        {
            cmd.env_remove(var);
        }
        cmd
    }

    fn run(&self) -> Output {
        self.command(&[]).output().unwrap()
    }

    /// What `loops setup` printed, having succeeded.
    fn ok(&self) -> String {
        let out = self.run();
        assert!(
            out.status.success(),
            "loops setup failed: {}{}",
            String::from_utf8_lossy(&out.stdout),
            stderr(&out)
        );
        assert!(out.stderr.is_empty(), "{}", stderr(&out));
        String::from_utf8(out.stdout).unwrap()
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Every file and link under `dir`, with its contents or target.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(next) = dirs.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&path).unwrap();
                files.insert(path, target.into_os_string().into_encoded_bytes());
            } else if meta.is_dir() {
                dirs.push(path);
            } else {
                let contents = fs::read(&path).unwrap();
                files.insert(path, contents);
            }
        }
    }
    files
}

const HERDR_SET_UP: &str = r#"Herdr: set up; open it once on each layout you use: herdr-app do mod.open '{"name":"loops"}'"#;

/// The server as `loops setup` registers it, in the mock's file.
const AGY_SERVER: &str = "loops enabled loops mcp\n";

fn agy_servers(env: &Env) -> String {
    fs::read_to_string(env.agy_servers()).unwrap()
}

fn assert_agy_installed(env: &Env) {
    assert!(
        !env.agy_plugin().join("mcp_config.json").exists(),
        "the plugin brings a server of its own"
    );
    for (name, _) in AGY_FILES {
        assert_eq!(
            fs::read(env.agy_plugin().join(name)).unwrap(),
            fs::read(Path::new(AGY_SOURCE).join(name)).unwrap(),
            "{name} differs from the checkout's"
        );
    }
}

fn assert_mod_installed(env: &Env) {
    for (name, _) in loops::herdr::FILES {
        assert_eq!(
            fs::read(env.mod_dir().join(name)).unwrap(),
            fs::read(Path::new(MOD_SOURCE).join(name)).unwrap(),
            "{name} differs from the checkout's"
        );
    }
}

#[test]
fn the_built_in_plugin_files_are_the_plugin_s_files() {
    let mut on_disk = Vec::new();
    let mut dirs = vec![PathBuf::from(AGY_SOURCE)];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let name = path.strip_prefix(AGY_SOURCE).unwrap();
                on_disk.push(name.to_string_lossy().into_owned());
            }
        }
    }
    on_disk.retain(|name| name != "README.md");
    on_disk.sort();
    let mut built_in: Vec<String> = AGY_FILES.iter().map(|(name, _)| name.to_string()).collect();
    built_in.sort();
    assert_eq!(built_in, on_disk);
}

#[test]
fn nothing_found_changes_nothing() {
    let env = Env::new();
    assert_eq!(
        env.ok(),
        "Claude Code: not found\nCodex: not found\nAntigravity: not found\nHerdr: not found\n"
    );
    assert!(snapshot(&env.home()).is_empty());
    assert!(snapshot(&env.path("tmp")).is_empty());
}

#[test]
fn sets_up_each_agent_found_and_herdr() {
    let env = Env::with(&["claude", "codex", "agy", "herdr-app"]);
    assert_eq!(
        env.ok(),
        format!("Claude Code: set up\nCodex: set up\nAntigravity: set up\n{HERDR_SET_UP}\n")
    );
    assert_eq!(
        env.calls("claude"),
        ["mcp add --scope user loops -- loops mcp"]
    );
    assert_eq!(fs::read_to_string(env.codex_config()).unwrap(), CODEX_TABLE);
    assert_agy_installed(&env);
    let agy = env.calls("agy");
    assert_eq!(agy.len(), 5, "{agy:?}");
    assert_eq!(
        agy[..3],
        ["plugin list --json", "mcp list", "mcp add loops loops mcp"]
    );
    assert!(agy[3].starts_with("plugin install "), "{agy:?}");
    assert_eq!(agy[4], "plugin enable loops");
    assert_eq!(agy_servers(&env), AGY_SERVER);
    assert!(
        snapshot(&env.path("tmp")).is_empty(),
        "left the plugin it installed from behind"
    );
    assert_mod_installed(&env);
    assert_eq!(
        env.calls("herdr-app"),
        [format!("check {}", env.mod_dir().display())]
    );
}

#[test]
fn the_codex_table_is_the_readme_s() {
    let readme = include_str!("../README.md");
    assert!(
        readme.contains(CODEX_TABLE),
        "README.md lost the Codex table"
    );
}

#[test]
fn a_second_run_changes_nothing() {
    let env = Env::with(&["claude", "codex", "agy", "herdr-app"]);
    env.ok();
    let before = snapshot(&env.home());
    let calls = |env: &Env| ["agy", "codex", "herdr-app"].map(|name| env.calls(name).len());
    let called = calls(&env);
    assert_eq!(
        env.ok(),
        "Claude Code: already set up\nCodex: already set up\nAntigravity: already set up\nHerdr: already set up\n"
    );
    assert_eq!(snapshot(&env.home()), before);
    // agy's two lists, codex's one, and no check.
    assert_eq!(calls(&env), [called[0] + 2, called[1] + 1, called[2]]);
}

#[test]
fn codex_keeps_the_rest_of_its_config() {
    for (config, gap) in [
        (
            "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n",
            "\n",
        ),
        ("model = \"gpt-5\"", "\n\n"),
        ("", ""),
    ] {
        let env = Env::with(&["codex"]);
        fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
        fs::write(env.codex_config(), config).unwrap();
        env.ok();
        assert_eq!(
            fs::read_to_string(env.codex_config()).unwrap(),
            format!("{config}{gap}{CODEX_TABLE}")
        );
    }
}

#[test]
fn codex_leaves_a_loops_server_it_has_alone() {
    let env = Env::with(&["codex"]);
    let config = "[mcp_servers.loops]\ncommand = \"/opt/loops\"\nargs = [\"mcp\"]\n\n[mcp_servers.loops.tools.clear]\napproval_mode = \"prompt\"\n";
    fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
    fs::write(env.codex_config(), config).unwrap();
    assert!(env.ok().contains("Codex: already set up\n"));
    assert_eq!(fs::read_to_string(env.codex_config()).unwrap(), config);
}

#[test]
fn codex_goes_to_codex_home() {
    let env = Env::with(&["codex"]);
    let home = env.path("codex-home");
    fs::create_dir_all(&home).unwrap();
    let out = env.command(&[]).env("CODEX_HOME", &home).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        fs::read_to_string(home.join("config.toml")).unwrap(),
        CODEX_TABLE
    );
    assert!(!env.home().join(".codex").exists());
}

#[test]
fn codex_writes_through_a_linked_config() {
    let env = Env::with(&["codex"]);
    let dotfiles = env.path("dotfiles.toml");
    fs::write(&dotfiles, "model = \"gpt-5\"\n").unwrap();
    fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&dotfiles, env.codex_config()).unwrap();
    env.ok();
    assert_eq!(fs::read_link(env.codex_config()).unwrap(), dotfiles);
    assert_eq!(
        fs::read_to_string(&dotfiles).unwrap(),
        format!("model = \"gpt-5\"\n\n{CODEX_TABLE}")
    );
}

#[test]
fn codex_puts_back_a_config_it_cannot_read_after() {
    let env = Env::with(&["claude", "codex", "agy"]);
    let config = "mcp_servers = { other = { command = \"x\" } }\n";
    fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
    fs::write(env.codex_config(), config).unwrap();
    let out = env.run();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).starts_with("Codex: failed: codex mcp list --json failed: Error:"),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("inline table"), "{}", stderr(&out));
    assert_eq!(fs::read_to_string(env.codex_config()).unwrap(), config);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Claude Code: set up\nAntigravity: set up\nHerdr: not found\n"
    );
}

#[test]
fn a_target_that_fails_leaves_the_rest_set_up() {
    let env = Env::with(&["codex", "agy", "herdr-app"]);
    env.put_on_path("failing-claude", "claude");
    let out = env.run();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "Claude Code: failed: claude mcp add --scope user loops -- loops mcp failed: Error: config is locked\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("Codex: set up\nAntigravity: set up\n{HERDR_SET_UP}\n")
    );
}

#[test]
fn antigravity_updates_a_plugin_from_another_version() {
    let env = Env::with(&["agy"]);
    env.ok();
    fs::write(
        env.agy_plugin().join("plugin.json"),
        "{\"version\":\"0.0.1\"}",
    )
    .unwrap();
    assert!(env.ok().contains("Antigravity: set up\n"));
    assert_agy_installed(&env);
    assert_eq!(
        env.calls("agy")
            .iter()
            .filter(|call| call.starts_with("plugin install"))
            .count(),
        2
    );
}

#[test]
fn antigravity_enables_a_disabled_plugin_without_reinstalling_it() {
    let env = Env::with(&["agy"]);
    env.ok();
    fs::remove_file(env.agy_plugin().with_file_name(".loops-enabled")).unwrap();
    assert!(env.ok().contains("Antigravity: set up\n"));
    let agy = env.calls("agy");
    assert_eq!(
        agy[5..],
        ["plugin list --json", "mcp list", "plugin enable loops"]
    );
}

#[test]
fn antigravity_leaves_a_loops_server_it_has_alone() {
    let env = Env::with(&["agy"]);
    env.ok();
    let custom = "loops enabled /opt/loops mcp\n";
    fs::write(env.agy_servers(), custom).unwrap();
    assert!(env.ok().contains("Antigravity: already set up\n"));
    refresh(&env);
    assert_eq!(agy_servers(&env), custom);
}

#[test]
fn antigravity_enables_a_disabled_server_as_it_is() {
    let env = Env::with(&["agy"]);
    env.ok();
    fs::write(env.agy_servers(), "loops disabled /opt/loops mcp\n").unwrap();
    let called = env.calls("agy").len();
    assert!(env.ok().contains("Antigravity: set up\n"));
    assert_eq!(agy_servers(&env), "loops enabled /opt/loops mcp\n");
    assert_eq!(
        env.calls("agy")[called..],
        ["plugin list --json", "mcp list", "mcp enable loops"]
    );
}

#[test]
fn antigravity_goes_by_the_server_s_whole_name() {
    let env = Env::with(&["agy"]);
    let others = "loops_loops disabled\nother enabled loops mcp\n";
    fs::create_dir_all(env.agy_servers().parent().unwrap()).unwrap();
    fs::write(env.agy_servers(), others).unwrap();
    assert!(env.ok().contains("Antigravity: set up\n"));
    assert_eq!(agy_servers(&env), format!("{others}{AGY_SERVER}"));
}

#[test]
fn antigravity_moves_the_server_out_of_an_old_plugin() {
    for refreshing in [false, true] {
        let env = Env::with_old_agy_plugin("");
        if refreshing {
            refresh(&env);
        } else {
            assert!(env.ok().contains("Antigravity: set up\n"));
        }
        assert_agy_installed(&env);
        assert_eq!(agy_servers(&env), AGY_SERVER);
    }
}

#[test]
fn antigravity_replaces_a_plugin_for_a_leftover_server_config_alone() {
    for refreshing in [false, true] {
        let env = Env::with(&["agy"]);
        env.ok();
        fs::write(env.agy_plugin().join("mcp_config.json"), "{}").unwrap();
        if refreshing {
            refresh(&env);
        } else {
            assert!(env.ok().contains("Antigravity: set up\n"));
        }
        assert_agy_installed(&env);
        assert_eq!(agy_servers(&env), AGY_SERVER);
    }
}

#[test]
fn herdr_is_found_by_its_home_alone() {
    let env = Env::new();
    fs::create_dir_all(env.herdr_home()).unwrap();
    assert!(env.ok().ends_with(&format!("{HERDR_SET_UP}\n")));
    assert_mod_installed(&env);
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn herdr_leaves_a_linked_mod_alone() {
    let env = Env::with(&["herdr-app"]);
    let checkout = env.path("checkout");
    fs::create_dir_all(&checkout).unwrap();
    fs::write(checkout.join("main.js"), "the checkout's").unwrap();
    fs::create_dir_all(env.mod_dir().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&checkout, env.mod_dir()).unwrap();
    assert!(env.ok().ends_with("Herdr: already set up\n"));
    assert_eq!(fs::read_link(env.mod_dir()).unwrap(), checkout);
    assert_eq!(
        fs::read_to_string(checkout.join("main.js")).unwrap(),
        "the checkout's"
    );
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn herdr_reports_a_failed_check() {
    let env = Env::new();
    env.mock("herdr-app", "echo 'error: bad mod' >&2\nexit 1");
    env.put_on_path("herdr-app", "herdr-app");
    let out = env.run();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        format!(
            "Herdr: failed: herdr-app check failed for {}: error: bad mod\n",
            env.mod_dir().display()
        )
    );
}

/// `loops setup --refresh`, as `loops upgrade` runs it with the new
/// binary, having succeeded without a word.
fn refresh(env: &Env) {
    let out = env.command(&["--refresh"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        out.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
}

#[test]
fn a_refresh_adds_loops_nowhere() {
    let env = Env::with(&["claude", "codex", "agy", "herdr-app"]);
    fs::create_dir_all(env.herdr_home()).unwrap();
    refresh(&env);
    assert!(snapshot(&env.home()).is_empty());
    assert!(snapshot(&env.path("tmp")).is_empty());
    assert!(env.calls("claude").is_empty());
    assert!(env.calls("codex").is_empty());
    assert_eq!(env.calls("agy"), ["plugin list --json"]);
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn a_refresh_updates_the_installed_mod_and_plugin() {
    let env = Env::with(&["claude", "codex", "agy", "herdr-app"]);
    env.ok();
    fs::write(env.mod_dir().join("main.js"), "an older mod").unwrap();
    fs::write(
        env.agy_plugin().join("plugin.json"),
        "{\"version\":\"0.0.1\"}",
    )
    .unwrap();
    let calls = |env: &Env| ["claude", "codex", "agy", "herdr-app"].map(|name| env.calls(name));
    let before = calls(&env);
    refresh(&env);
    assert_mod_installed(&env);
    assert_agy_installed(&env);
    let [claude, codex, agy, herdr] = calls(&env);
    assert_eq!([&claude, &codex], [&before[0], &before[1]]);
    let agy = &agy[before[2].len()..];
    assert_eq!(agy.len(), 4, "{agy:?}");
    assert_eq!(agy[..2], ["plugin list --json", "mcp list"]);
    assert!(agy[2].starts_with("plugin install "), "{agy:?}");
    assert_eq!(agy[3], "plugin enable loops");
    assert_eq!(
        herdr[before[3].len()..],
        [format!("check {}", env.mod_dir().display())]
    );

    // Current, they're left as they are.
    let unchanged = snapshot(&env.home());
    refresh(&env);
    assert_eq!(snapshot(&env.home()), unchanged);
}

#[test]
fn a_refresh_leaves_a_disabled_server_off() {
    let disabled = "loops disabled loops mcp\n";
    let env = Env::with_old_agy_plugin(disabled);
    refresh(&env);
    assert_agy_installed(&env);
    assert_eq!(agy_servers(&env), disabled);
}

#[test]
fn a_refresh_leaves_a_disabled_plugin_and_a_linked_mod_alone() {
    let env = Env::with(&["agy", "herdr-app"]);
    env.ok();
    fs::remove_file(env.agy_plugin().with_file_name(".loops-enabled")).unwrap();
    fs::write(env.agy_plugin().join("plugin.json"), "an older plugin").unwrap();
    fs::remove_file(env.agy_servers()).unwrap();
    let checkout = env.path("checkout");
    fs::create_dir_all(&checkout).unwrap();
    fs::write(checkout.join("main.js"), "the checkout's").unwrap();
    fs::remove_dir_all(env.mod_dir()).unwrap();
    std::os::unix::fs::symlink(&checkout, env.mod_dir()).unwrap();
    let agy = env.calls("agy").len();
    let herdr = env.calls("herdr-app").len();
    refresh(&env);
    assert_eq!(
        fs::read_to_string(env.agy_plugin().join("plugin.json")).unwrap(),
        "an older plugin"
    );
    assert!(!env.agy_plugin().with_file_name(".loops-enabled").exists());
    assert!(!env.agy_servers().exists());
    assert_eq!(env.calls("agy")[agy..], ["plugin list --json"]);
    assert_eq!(fs::read_link(env.mod_dir()).unwrap(), checkout);
    assert_eq!(
        fs::read_to_string(checkout.join("main.js")).unwrap(),
        "the checkout's"
    );
    assert_eq!(env.calls("herdr-app").len(), herdr);
}

#[test]
fn a_refresh_says_what_failed() {
    let env = Env::new();
    env.mock("herdr-app", "echo 'error: bad mod' >&2\nexit 1");
    env.put_on_path("herdr-app", "herdr-app");
    fs::create_dir_all(env.mod_dir()).unwrap();
    let out = env.command(&["--refresh"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        format!(
            "Herdr: failed: herdr-app check failed for {}: error: bad mod\n",
            env.mod_dir().display()
        )
    );
    assert!(out.stdout.is_empty());
}

#[test]
fn setup_never_touches_ledgers_or_hc() {
    let env = Env::with(&["claude", "codex", "agy", "herdr-app"]);
    let out = env
        .command(&[])
        .env("HC_TERMINAL_ID", "t8k")
        .env("CLAUDE_CODE_SESSION_ID", "s1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(env.calls("hc").is_empty(), "{:?}", env.calls("hc"));
    assert!(!env.home().join(".local").exists());
}

#[test]
fn setup_takes_no_arguments() {
    let env = Env::with(&["claude"]);
    let out = env.command(&["extra"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("Usage: loops"), "{}", stderr(&out));
    assert!(stderr(&out).contains("setup"), "{}", stderr(&out));
    assert!(env.calls("claude").is_empty());
}
