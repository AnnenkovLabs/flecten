use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use fl_base::strings::trim;
use fl_base::testing::temp_dir;
use fl_base::watch::watch_path;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn assets_come_from_the_repository() {
    let file = std::fs::read_to_string(repository().join("prompts/connectors-off.md")).unwrap();
    assert_eq!(fl_base::prompt!("connectors-off.md"), file);
    assert_eq!(fl_base::prompt!("connectors-off.md", trim), trim(&file));
}

/// A debug build finds a missing asset only when it is used; this finds it at once.
#[test]
fn every_named_asset_exists() {
    let mut folders = vec![repository().join("crates")];
    let mut missing = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap_or_default();
                for (call, folder) in [("prompt!(\"", "prompts"), ("schema!(\"", "schemas")] {
                    let code = source
                        .lines()
                        .filter(|line| !line.trim_start().starts_with("//"));
                    let names = code.flat_map(|line| line.split(call).skip(1));
                    let names = names.filter_map(|rest| rest.split('"').next());
                    let lost = names.filter(|name| {
                        name.contains('.') && !repository().join(folder).join(name).is_file()
                    });
                    missing.extend(lost.map(|name| format!("{}: {folder}/{name}", path.display())));
                }
            }
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn a_watch_names_what_changed_below_it() {
    let dir = temp_dir();
    std::fs::create_dir(dir.join("deep")).unwrap();
    assert!(watch_path(&dir.join("missing"), false, Box::new(|_| {})).is_none());
    let (send, changes) = mpsc::channel();
    let watcher = watch_path(&dir, true, Box::new(move |name| drop(send.send(name))));
    // A system without free watches works without them.
    let Some(_watcher) = watcher else { return };
    std::fs::write(dir.join("deep/page.md"), "text").unwrap();
    let seen = std::iter::from_fn(|| changes.recv_timeout(Duration::from_secs(5)).ok())
        .find(|name| name.as_deref() == Some("deep/page.md"));
    assert!(seen.is_some());
    // Made in one go: the inner ones exist before anything can follow the outer one.
    for n in 0..20 {
        let inner = format!("new-{n}/a/b");
        std::fs::create_dir_all(dir.join(&inner)).unwrap();
        let seen = std::iter::from_fn(|| changes.recv_timeout(Duration::from_secs(5)).ok())
            .find(|name| name.as_ref() == Some(&inner));
        assert!(seen.is_some(), "{inner}");
    }
}

#[test]
fn scripts_run_in_the_javascript_helper() {
    // The checkout has its helper or the message says what to do; nothing in between.
    let script = fl_base::testing::absolute("/work/script.ts");
    match fl_base::js::script_command(Path::new(&script)) {
        Ok(command) => assert_eq!(
            command.args[command.args.len() - 2..],
            ["--script-host", script.as_str()]
        ),
        Err(error) => assert!(error.message.contains("flecten-js is missing")),
    }
}
