//! The Herdr mod, built into the binary: `loops herdr install` writes its
//! runtime files to Herdr's home and checks them with `herdr-app`, and
//! `loops herdr uninstall` removes them. `loops setup` installs it the
//! same way when Herdr is here, and `loops setup --refresh` updates it
//! when installed. None reads a ledger or calls `hc`.

use crate::setup::{Mode, Outcome, on_path, same_files, say};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

macro_rules! mod_file {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../integrations/herdr/mods/loops/", $name)),
        )
    };
}

/// The mod's runtime files, as `integrations/herdr/mods/loops/` has them.
pub const FILES: [(&str, &str); 8] = [
    mod_file!("main.js"),
    mod_file!("logic.js"),
    mod_file!("mod.json"),
    mod_file!("loops.svg"),
    mod_file!("arc-1.svg"),
    mod_file!("arc-2.svg"),
    mod_file!("arc-3.svg"),
    mod_file!("arc-4.svg"),
];

/// Herdr's home: `$HERDR_APP_HOME`, else `~/.config/herdr-app`.
fn home() -> Result<PathBuf, String> {
    env::var_os("HERDR_APP_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".config").join("herdr-app")))
        .ok_or_else(|| "no home directory to find Herdr's in".into())
}

/// Where the mod goes: `mods/loops` in Herdr's home.
fn mod_dir() -> Result<PathBuf, String> {
    Ok(home()?.join("mods").join("loops"))
}

/// `$HERDR_APP_BIN`, else the `herdr-app` on PATH.
fn herdr_app() -> Option<PathBuf> {
    env::var_os("HERDR_APP_BIN")
        .filter(|bin| !bin.is_empty())
        .map(PathBuf::from)
        .or_else(|| on_path("herdr-app"))
}

/// A symlink in the mod's place is most likely a checkout linked in for
/// development: writing through it, or removing it, would touch the
/// checkout's own files.
fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

pub fn install() -> Result<(), String> {
    let dir = mod_dir()?;
    put(&dir)?;
    if !check(&dir)? {
        say("herdr-app not found, so the mod was not checked.");
    }
    say(&format!("Installed the Loops mod to {}.", dir.display()));
    say(r#"Open it once on each layout you use: herdr-app do mod.open '{"name":"loops"}'"#);
    say(
        "(or Loops in the command palette, Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). It comes back with that layout from then on.",
    );
    Ok(())
}

/// For `loops setup`: the mod installed when `herdr-app` is on PATH or
/// Herdr's home exists, or for a refresh, when it's there already, unless
/// the mod there is already this one or a link, which is left alone.
pub fn setup(mode: Mode) -> Result<Outcome, String> {
    let home = home()?;
    let dir = home.join("mods").join("loops");
    let found = match mode {
        Mode::Setup => home.exists() || herdr_app().is_some(),
        Mode::Refresh => fs::symlink_metadata(&dir).is_ok(),
    };
    if !found {
        return Ok(Outcome::NotFound);
    }
    if is_symlink(&dir) || same_files(&dir, &FILES) {
        return Ok(Outcome::AlreadySetUp);
    }
    put(&dir)?;
    check(&dir)?;
    Ok(Outcome::SetUp)
}

/// Writes the mod's files to `dir`, refusing a link there.
fn put(dir: &Path) -> Result<(), String> {
    if is_symlink(dir) {
        return Err(format!(
            "{} is a symlink, so it is left alone. Remove it to install a copy.",
            dir.display()
        ));
    }
    fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    for (name, text) in FILES {
        write(dir, name, text)
            .map_err(|e| format!("can't write {}: {e}", dir.join(name).display()))?;
    }
    Ok(())
}

/// Writes `name` in `dir` by way of a file beside it renamed into place,
/// so Herdr never reads half of one, and a link there is replaced rather
/// than written through.
fn write(dir: &Path, name: &str, text: &str) -> std::io::Result<()> {
    let staged = dir.join(format!(".{name}.loops"));
    fs::write(&staged, text)
        .and_then(|()| fs::rename(&staged, dir.join(name)))
        .inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
}

/// Checks the mod with `herdr-app check`: false if there is no
/// `herdr-app` to check it with.
fn check(dir: &Path) -> Result<bool, String> {
    let Some(bin) = herdr_app() else {
        return Ok(false);
    };
    let out = Command::new(&bin)
        .arg("check")
        .arg(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run {}: {e}", bin.display()))?;
    if out.status.success() {
        return Ok(true);
    }
    let said = String::from_utf8_lossy(&out.stderr)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Err(format!(
        "herdr-app check failed for {}: {said}",
        dir.display()
    ))
}

pub fn uninstall() -> Result<(), String> {
    let dir = mod_dir()?;
    let meta = match fs::symlink_metadata(&dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            say(&format!(
                "The Loops mod is not installed at {}.",
                dir.display()
            ));
            return Ok(());
        }
        Err(e) => return Err(format!("can't read {}: {e}", dir.display())),
    };
    if meta.file_type().is_symlink() {
        return Err(format!(
            "{} is a symlink, so it is left alone. Remove the link yourself.",
            dir.display()
        ));
    }
    let removed = if meta.is_dir() {
        fs::remove_dir_all(&dir)
    } else {
        fs::remove_file(&dir)
    };
    removed.map_err(|e| format!("can't remove {}: {e}", dir.display()))?;
    say(&format!("Removed the Loops mod from {}.", dir.display()));
    Ok(())
}
