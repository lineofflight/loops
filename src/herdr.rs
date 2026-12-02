//! The Herdr mod, built into the binary: `loops herdr install` writes its
//! runtime files to Herdr's home and checks them with `herdr-app`, and
//! `loops herdr uninstall` removes them. Neither reads a ledger or calls
//! `hc`.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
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
pub const FILES: [(&str, &str); 7] = [
    mod_file!("main.js"),
    mod_file!("logic.js"),
    mod_file!("mod.json"),
    mod_file!("arc-1.svg"),
    mod_file!("arc-2.svg"),
    mod_file!("arc-3.svg"),
    mod_file!("arc-4.svg"),
];

/// Where the mod goes: `$HERDR_APP_HOME/mods/loops`, Herdr's home being
/// `~/.config/herdr-app` unless set.
fn mod_dir() -> Result<PathBuf, String> {
    let home = env::var_os("HERDR_APP_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".config").join("herdr-app")))
        .ok_or("loops: no home directory to find Herdr's in")?;
    Ok(home.join("mods").join("loops"))
}

/// A symlink in the mod's place is most likely a checkout linked in for
/// development: writing through it, or removing it, would touch the
/// checkout's own files.
fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Prints a line to stdout, a reader that went away aside.
fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

pub fn install() -> Result<(), String> {
    let dir = mod_dir()?;
    if is_symlink(&dir) {
        return Err(format!(
            "loops: {} is a symlink, so it is left alone. Remove it to install a copy.",
            dir.display()
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("loops: can't create {}: {e}", dir.display()))?;
    for (name, text) in FILES {
        write(&dir, name, text)
            .map_err(|e| format!("loops: can't write {}: {e}", dir.join(name).display()))?;
    }
    check(&dir)?;
    say(&format!("Installed the Loops mod to {}.", dir.display()));
    say(r#"Open it once on each layout you use: herdr-app do mod.open '{"name":"loops"}'"#);
    say(
        "(or Loops in the command palette, Cmd+Shift+P on macOS, Ctrl+Shift+P on Linux). It comes back with that layout from then on.",
    );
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

/// Checks the mod with `$HERDR_APP_BIN`, else the `herdr-app` on PATH,
/// and with neither, says it went unchecked.
fn check(dir: &Path) -> Result<(), String> {
    let given = env::var_os("HERDR_APP_BIN").filter(|bin| !bin.is_empty());
    let bin = given.clone().unwrap_or_else(|| "herdr-app".into());
    match Command::new(&bin).arg("check").arg(dir).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(format!(
            "loops: herdr-app check failed for {}.",
            dir.display()
        )),
        Err(e) if e.kind() == ErrorKind::NotFound && given.is_none() => {
            say("herdr-app not found, so the mod was not checked.");
            Ok(())
        }
        Err(e) => Err(format!(
            "loops: can't run {}: {e}",
            Path::new(&bin).display()
        )),
    }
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
        Err(e) => return Err(format!("loops: can't read {}: {e}", dir.display())),
    };
    if meta.file_type().is_symlink() {
        return Err(format!(
            "loops: {} is a symlink, so it is left alone. Remove the link yourself.",
            dir.display()
        ));
    }
    let removed = if meta.is_dir() {
        fs::remove_dir_all(&dir)
    } else {
        fs::remove_file(&dir)
    };
    removed.map_err(|e| format!("loops: can't remove {}: {e}", dir.display()))?;
    say(&format!("Removed the Loops mod from {}.", dir.display()));
    Ok(())
}
