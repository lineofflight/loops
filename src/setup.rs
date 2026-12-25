//! `loops setup`: adds loops to each agent on PATH, Claude Code, Codex
//! and Antigravity, and the Herdr mod when Herdr is here, one line each.
//! Run again, it changes nothing. A target that fails says why, and the
//! rest still run. `loops setup --refresh`, which `loops upgrade` runs
//! with the new binary, updates only the mod and the Antigravity plugin,
//! where they're installed.

use crate::herdr;
use serde_json::Value;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

pub enum Outcome {
    SetUp,
    AlreadySetUp,
    NotFound,
}

/// What a target is asked to do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Add loops, unless it's there.
    Setup,
    /// After an upgrade, update what is installed, never adding loops
    /// where it isn't: someone who removed it keeps it removed.
    Refresh,
}

macro_rules! agy_file {
    ($name:literal) => {
        ($name, include_str!(concat!("../integrations/agy/", $name)))
    };
}

/// The Antigravity plugin's files, as `integrations/agy/` has them, but
/// for its README: a rule alone, as the server is registered beside it.
pub const AGY_FILES: [(&str, &str); 2] = [agy_file!("plugin.json"), agy_file!("rules/AGENTS.md")];

/// The server in Codex's config: the Herdr terminal passed on, so the
/// mirror works, and the tools approved, which `codex exec` otherwise
/// refuses to call.
pub const CODEX_TABLE: &str = r#"[mcp_servers.loops]
command = "loops"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID"]
default_tools_approval_mode = "approve"
"#;

type Target = (&'static str, fn() -> Result<Outcome, String>, &'static str);

const TARGETS: [Target; 4] = [
    ("Claude Code", claude, ""),
    ("Codex", codex, ""),
    ("Antigravity", || agy(Mode::Setup), ""),
    (
        "Herdr",
        || herdr::setup(Mode::Setup),
        r#"; open it once on each layout you use: herdr-app do mod.open '{"name":"loops"}'"#,
    ),
];

/// Sets up every target, a line each; false if any failed.
pub fn run() -> bool {
    let mut ok = true;
    for (name, set_up, next) in TARGETS {
        match set_up() {
            Ok(Outcome::SetUp) => say(&format!("{name}: set up{next}")),
            Ok(Outcome::AlreadySetUp) => say(&format!("{name}: already set up")),
            Ok(Outcome::NotFound) => say(&format!("{name}: not found")),
            Err(e) => {
                ok = false;
                eprintln!("{name}: failed: {e}");
            }
        }
    }
    ok
}

/// Updates the Antigravity plugin and the Herdr mod where they're
/// installed, to this binary's, saying nothing but what failed; false if
/// either did. Claude Code and Codex only point at `loops mcp`, so they
/// need nothing. The live mod isn't reloaded: Herdr loads the new files
/// the next time it opens it.
pub fn refresh() -> bool {
    let agy = agy(Mode::Refresh).map_err(|e| eprintln!("Antigravity: failed: {e}"));
    let herdr = herdr::setup(Mode::Refresh).map_err(|e| eprintln!("Herdr: failed: {e}"));
    agy.is_ok() && herdr.is_ok()
}

/// Prints a line to stdout, a reader that went away aside.
pub(crate) fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

/// The executable `name` on PATH, as a shell would find it.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|file| {
            fs::metadata(file)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

/// Runs `bin` with `args`, for its stdout, or, when it fails, what it
/// said, on one line.
fn run_cli(bin: &Path, args: &[&str]) -> Result<String, String> {
    let name = bin.file_name().unwrap_or(bin.as_os_str()).to_string_lossy();
    let out = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run {}: {e}", bin.display()))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let said = [&out.stderr, &out.stdout]
        .into_iter()
        .map(|text| {
            String::from_utf8_lossy(text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| out.status.to_string());
    Err(format!("{name} {} failed: {said}", args.join(" ")))
}

/// Claude Code: `loops mcp` registered user-wide. `claude mcp add`
/// refuses a name its user config already has, which leaves that alone.
fn claude() -> Result<Outcome, String> {
    let Some(bin) = on_path("claude") else {
        return Ok(Outcome::NotFound);
    };
    let args = [
        "mcp", "add", "--scope", "user", "loops", "--", "loops", "mcp",
    ];
    match run_cli(&bin, &args) {
        Ok(_) => Ok(Outcome::SetUp),
        Err(e) if e.contains("already exists") => Ok(Outcome::AlreadySetUp),
        Err(e) => Err(e),
    }
}

/// Codex: `CODEX_TABLE` appended to its config, as `codex mcp add` can't
/// say either of its last two lines, unless Codex has a `loops` server
/// already. If Codex can't read the config after, it is put back.
fn codex() -> Result<Outcome, String> {
    let Some(bin) = on_path("codex") else {
        return Ok(Outcome::NotFound);
    };
    if codex_has_loops(&bin)? {
        return Ok(Outcome::AlreadySetUp);
    }
    let home = env::var_os("CODEX_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".codex")))
        .ok_or("no home directory to find Codex's in")?;
    let file = home.join("config.toml");
    let before = match fs::read(&file) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(format!("can't read {}: {e}", file.display())),
    };
    let mut text = String::new();
    if let Some(before) = before.as_deref().filter(|text| !text.is_empty()) {
        if !before.ends_with(b"\n") {
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str(CODEX_TABLE);
    // Appended in place, so a config linked in from elsewhere stays linked.
    fs::create_dir_all(&home)
        .and_then(|()| fs::OpenOptions::new().create(true).append(true).open(&file))
        .and_then(|mut config| config.write_all(text.as_bytes()))
        .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    let read = codex_has_loops(&bin).and_then(|has| {
        has.then_some(Outcome::SetUp)
            .ok_or_else(|| format!("Codex did not find the server added to {}", file.display()))
    });
    if read.is_err() {
        let put_back = match &before {
            Some(before) => fs::OpenOptions::new()
                .write(true)
                .open(&file)
                .and_then(|config| config.set_len(before.len() as u64)),
            None => fs::remove_file(&file),
        };
        put_back.map_err(|e| format!("can't put back {}: {e}", file.display()))?;
    }
    read
}

fn codex_has_loops(bin: &Path) -> Result<bool, String> {
    let listed = run_cli(bin, &["mcp", "list", "--json"])?;
    let servers: Value = serde_json::from_str(&listed)
        .map_err(|e| format!("can't read what codex mcp list --json printed: {e}"))?;
    Ok(servers
        .as_array()
        .is_some_and(|servers| servers.iter().any(|server| server["name"] == "loops")))
}

/// Antigravity: `loops mcp` registered as a server of its own, and the
/// plugin built in, installed and enabled, unless the installed one is the
/// same and enabled already. A server there already keeps its settings,
/// and setup only turns it on. A refresh updates only an enabled plugin, as
/// installing would enable one turned off, and adds the server only if
/// there is none: the plugin brought its own once, which goes with the
/// update.
fn agy(mode: Mode) -> Result<Outcome, String> {
    let Some(bin) = on_path("agy") else {
        return Ok(Outcome::NotFound);
    };
    let listed = run_cli(&bin, &["plugin", "list", "--json"])?;
    let plugins: Value = serde_json::from_str(&listed)
        .map_err(|e| format!("can't read what agy plugin list --json printed: {e}"))?;
    let plugin = plugins
        .as_array()
        .and_then(|plugins| plugins.iter().find(|plugin| plugin["name"] == "loops"));
    let enabled = plugin.is_some_and(|plugin| plugin["enabled"] == true);
    if mode == Mode::Refresh && !enabled {
        return Ok(Outcome::NotFound);
    }
    let current = plugin
        .and_then(|plugin| plugin["path"].as_str())
        .map(Path::new)
        .is_some_and(|dir| same_files(dir, &AGY_FILES) && !dir.join("mcp_config.json").exists());
    // The server first: should it fail, an old plugin still brings its own.
    let server_changed = match agy_server(&bin)? {
        None => {
            run_cli(&bin, &["mcp", "add", "loops", "loops", "mcp"])?;
            true
        }
        Some(false) if mode == Mode::Setup => {
            run_cli(&bin, &["mcp", "enable", "loops"])?;
            true
        }
        Some(_) => false,
    };
    if current && enabled {
        return Ok(if server_changed {
            Outcome::SetUp
        } else {
            Outcome::AlreadySetUp
        });
    }
    if !current {
        install_agy(&bin)?;
    }
    run_cli(&bin, &["plugin", "enable", "loops"])?;
    Ok(Outcome::SetUp)
}

/// Whether Antigravity's `loops` server is enabled, `None` without one.
/// `agy mcp list` has no `--json`, only a table: name, type, status,
/// command.
fn agy_server(bin: &Path) -> Result<Option<bool>, String> {
    let listed = run_cli(bin, &["mcp", "list"])?;
    Ok(listed.lines().find_map(|line| {
        let mut columns = line.split_whitespace();
        (columns.next() == Some("loops")).then(|| columns.nth(1) != Some("disabled"))
    }))
}

/// Whether `dir` has each of `files` as it is.
pub(crate) fn same_files(dir: &Path, files: &[(&str, &str)]) -> bool {
    files.iter().all(|(name, text)| {
        fs::read(dir.join(name)).is_ok_and(|on_disk| on_disk == text.as_bytes())
    })
}

/// `agy plugin install` from a copy of the plugin in a temporary folder,
/// which agy copies into its own. The folder is made fresh, with a random
/// name, for this user alone, so nothing planted in a shared temporary
/// folder is written through or installed; it goes when this returns.
fn install_agy(bin: &Path) -> Result<(), String> {
    let staged = tempfile::Builder::new()
        .prefix("loops-setup-")
        .tempdir()
        .map_err(|e| format!("can't make a temporary folder: {e}"))?;
    let plugin = staged.path().join("loops");
    for (name, text) in AGY_FILES {
        let file = plugin.join(name);
        fs::create_dir_all(file.parent().unwrap_or(&plugin))
            .and_then(|()| fs::write(&file, text))
            .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    }
    let plugin = plugin.to_string_lossy();
    run_cli(bin, &["plugin", "install", &plugin]).map(drop)
}
