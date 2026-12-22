//! Desktop shortcuts for the head, one line each, with what they really do.

use super::keys;
use super::plugin::{Bind, Plugin};
use std::collections::HashMap;

const LINES: usize = 160;
const CHARS: usize = 160;
/// Names of keys in Hyprland, in lower case, and what the head calls them.
const KEYS: &[(&str, &str)] = &[
    ("return", "Enter"), ("print", "PrintScreen"), ("prior", "PageUp"), ("next", "PageDown"), ("page_up", "PageUp"), ("page_down", "PageDown"),
    ("left", "ArrowLeft"), ("right", "ArrowRight"), ("up", "ArrowUp"), ("down", "ArrowDown"), ("equal", "="), ("minus", "-"), ("comma", ","),
    ("period", "."), ("slash", "/"), ("backslash", "\\"), ("semicolon", ";"), ("apostrophe", "'"), ("grave", "`"), ("bracketleft", "["), ("bracketright", "]"),
];

pub fn text(plugin: &Plugin) -> String {
    let binds: Vec<Bind> = plugin.json("binds").unwrap_or_default();
    lines(&binds, &behind(plugin).unwrap_or_default())
}

/// The functions of a Lua configuration by their number. Empty when the configuration is not Lua.
fn behind(plugin: &Plugin) -> Option<HashMap<String, String>> {
    let file = std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?).join("flamewake-shortcuts");
    let _ = std::fs::remove_file(&file);
    plugin.raw(&format!("/eval {}", include_str!("shortcuts.lua"))).ok()?;
    let text = std::fs::read_to_string(&file).ok()?;
    let _ = std::fs::remove_file(&file);
    Some(text.lines().filter_map(|l| l.split_once('\t')).map(|(n, t)| (n.into(), t.into())).collect())
}

fn alone(b: &Bind) -> bool { b.key.to_lowercase().starts_with("super_") && b.modmask & !(keys::META as u32) == 0 }

fn what(b: &Bind, behind: &HashMap<String, String>) -> String {
    // Lua: "HL.Dispatcher(exec_cmd)" or "function: 0x55...", and the argument is the number.
    let lua = b.dispatcher.strip_prefix("HL.Dispatcher(").map(|n| n.trim_end_matches(')'));
    let name = lua.unwrap_or(if b.dispatcher.starts_with("function") { "" } else { &b.dispatcher });
    let arg = behind.get(&b.arg).map_or(if lua.is_some() || name.is_empty() { "" } else { b.arg.as_str() }, String::as_str);
    let what = if b.description.is_empty() { format!("{name} {arg}") } else { b.description.clone() };
    what.trim().chars().take(CHARS).collect()
}

fn lines(binds: &[Bind], behind: &HashMap<String, String>) -> String {
    let names = [(keys::META, "Meta"), (keys::CONTROL, "Control"), (keys::ALT, "Alt"), (keys::SHIFT, "Shift")];
    let mut lines: Vec<String> = binds
        .iter()
        // The agent's keys reach the desktop only while it holds Meta.
        .filter(|b| !b.mouse && !b.catch_all && !b.key.starts_with("mouse") && (b.modmask & keys::META as u32 != 0 || alone(b)))
        .map(|b| {
            if alone(b) { return format!("Meta alone, down and up: {}", what(b, behind)) }
            let mut chord: Vec<&str> = names.iter().filter(|(bit, _)| b.modmask & *bit as u32 != 0).map(|(_, n)| *n).collect();
            chord.push(KEYS.iter().find(|(n, _)| b.key.eq_ignore_ascii_case(n)).map_or(b.key.as_str(), |(_, n)| *n));
            format!("{}: {}", chord.join("+"), what(b, behind))
        })
        .collect();
    lines.truncate(LINES);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_says_what_it_opens() {
        let bind = |key: &str, dispatcher: &str, arg: &str| Bind { mouse: false, catch_all: false,
            modmask: 64, key: key.into(), description: String::new(), dispatcher: dispatcher.into(), arg: arg.into() };
        let binds = [bind("T", "HL.Dispatcher(exec_cmd)", "7"), bind("Q", "exec", "kitty"), bind("U", "function: 0x5", "8"), bind("Equal", "HL.Dispatcher(close)", "9"), bind("SUPER_L", "global", "shell:menu")];
        let behind = HashMap::from([("7".to_string(), "foot".to_string()), ("8".into(), "go(1)".into())]);
        assert_eq!(lines(&binds, &behind), "Meta+T: exec_cmd foot\nMeta+Q: exec kitty\nMeta+U: go(1)\nMeta+=: close\nMeta alone, down and up: global shell:menu");
    }
}
