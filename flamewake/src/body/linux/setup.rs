//! What the system must allow before the body works: the Hyprland plugin.

use super::plugin::Plugin;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const SOURCE: &str = include_str!("../../../plugin/hyprland/flamewake.cpp");
const BUILD_SCRIPT: &str = include_str!("../../../plugin/hyprland/build.sh");
const INSTALL_TOOLS: &str = "sudo pacman -S --needed base-devel hyprland";

/// What the system must still allow before `Body::start` can work. Hyprland forgets the plugin when it restarts, a built one comes back here.
/// After an update the user has already allowed the plugin, so the new one takes the place of the old one without asking.
pub fn needs() -> Vec<(&'static str, bool)> {
    vec![("plugin", Plugin::locate().is_ok_and(|p| p.is_loaded() || load_built(&p) || p.is_older() && fix("plugin").is_ok()))]
}

pub fn fix(need: &str) -> Result<(), String> {
    if need != "plugin" {
        return Err(format!("Nothing to set up for {need} on Linux."));
    }
    let plugin = Plugin::locate()?;
    if plugin.is_loaded() {
        return Ok(());
    }
    let dir = plugin_dir()?;
    let built = built_file(&plugin, &dir);
    if !built.exists() {
        build(&dir, &built)?;
    }
    load(&plugin, &dir, &built)
}

/// Loads a plugin that was built before for exactly this Hyprland and this source. Never starts a compiler.
pub fn load_built(plugin: &Plugin) -> bool {
    let Ok(dir) = plugin_dir() else { return false };
    let built = built_file(plugin, &dir);
    built.exists() && load(plugin, &dir, &built).is_ok()
}

fn plugin_dir() -> Result<PathBuf, String> {
    let dir = crate::settings::data().join("plugin");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
    Ok(dir)
}

/// The file name carries a hash of the running Hyprland and of the plugin source.
fn built_file(plugin: &Plugin, dir: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    plugin.raw("version").unwrap_or_default().hash(&mut hasher);
    SOURCE.hash(&mut hasher);
    dir.join(format!("built-{:016x}.so", hasher.finish()))
}

fn build(dir: &Path, built: &Path) -> Result<(), String> {
    let missing = || format!("The plugin needs a compiler and the Hyprland headers. Install them with: {INSTALL_TOOLS}");
    let works = |program: &str, args: &[&str]| Command::new(program).args(args).output().is_ok_and(|o| o.status.success());
    if !works("g++", &["--version"]) || !works("pkg-config", &["--exists", "hyprland", "glib-2.0", "xkbcommon"]) {
        return Err(missing());
    }
    let script = dir.join("build.sh");
    std::fs::write(dir.join("flamewake.cpp"), SOURCE).and_then(|()| std::fs::write(&script, BUILD_SCRIPT)).map_err(|e| e.to_string())?;
    let out = Command::new("sh").arg(&script).output().map_err(|e| format!("Cannot run the plugin build: {e}"))?;
    if !out.status.success() {
        let errors = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = errors.lines().rev().take(12).collect();
        return Err(format!("The plugin did not build:\n{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n")));
    }
    // Other builds of ours are of no use any more.
    for old in files(dir, "built-") {
        let _ = std::fs::remove_file(old);
    }
    std::fs::rename(dir.join("flamewake.so"), built).map_err(|e| e.to_string())
}

fn files(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix))).collect()
}

/// Hyprland remembers a plugin by its path, so every load gets a file name of its own.
fn load(plugin: &Plugin, dir: &Path, built: &Path) -> Result<(), String> {
    // The install script keeps its loaded files one folder up.
    let older = files(dir, "plugin-").into_iter().chain(dir.parent().map(|d| files(d, "plugin-")).unwrap_or_default());
    for old in older {
        let _ = plugin.raw(&format!("plugin unload {}", old.display()));
        let _ = std::fs::remove_file(old);
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("plugin-{now}.so"));
    std::fs::copy(built, &path).map_err(|e| e.to_string())?;
    let answer = plugin.raw(&format!("plugin load {}", path.display())).map_err(|e| e.to_string())?;
    if answer.trim() != "ok" || !plugin.is_loaded() {
        return Err(format!("Hyprland did not load the plugin: {}", answer.trim()));
    }
    Ok(())
}
