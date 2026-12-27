//! Reading, installing and finding modules.

use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_config::ModulesConfig;
use fl_modules::{ModuleCatalog, ModuleFolderReader, install_module, read_module, resolve_modules};
use fl_ports::{LinesModules, ModuleFolders};
use serde_json::json;

use crate::support::{pack, write};

fn development(folders: &[&std::path::Path]) -> ModulesConfig {
    let development = folders
        .iter()
        .map(|path| fl_base::paths::resolve(path).to_string_lossy().into_owned())
        .collect();
    ModulesConfig {
        development,
        ..ModulesConfig::default()
    }
}

#[test]
fn installing_copies_the_reviewed_bytes_and_refuses_links_and_paths_that_escape() {
    let (cwd, source) = (temp_dir(), temp_dir());
    let guide = json!({ "instructions": ["instructions.md"] });
    pack(
        &source,
        "example",
        guide.clone(),
        &[("instructions.md", "reviewed")],
    );
    let reviewed = read_module(&source).unwrap().revision;
    let installed = install_module(&cwd, &source).unwrap().folder;
    assert_eq!(installed, cwd.join(".flecten/modules/example"));
    assert_eq!(read_module(&installed).unwrap().revision, reviewed);

    write(&installed.join("instructions.md"), "changed here");
    write(&source.join("instructions.md"), "a new version");
    install_module(&cwd, &source).unwrap();
    let text = |folder: &str| {
        let folder = cwd.join(".flecten").join(folder);
        std::fs::read_to_string(folder.join("example/instructions.md")).unwrap()
    };
    assert_eq!(text("modules"), "a new version");
    assert_eq!(text("modules-removed"), "changed here");

    let escape = json!([{ "id": "escape", "path": "../secret", "description": "Escape" }]);
    pack(&source, "example", json!({ "resources": escape }), &[]);
    assert!(
        read_module(&source)
            .unwrap_err()
            .message
            .contains("relative path")
    );
    pack(
        &source,
        "example",
        json!({ "instruction": ["typo.md"] }),
        &[],
    );
    assert!(
        read_module(&source)
            .unwrap_err()
            .message
            .contains("instruction")
    );
    pack(
        &source,
        "example",
        json!({ "daemon": { "entry": "gone.mjs" } }),
        &[],
    );
    let error = read_module(&source).unwrap_err();
    assert_eq!(error.message, "Missing module resource: gone.mjs");

    #[cfg(unix)]
    {
        pack(&source, "example", json!({}), &[]);
        std::os::unix::fs::symlink(&installed, source.join("link")).unwrap();
        assert!(
            read_module(&source)
                .unwrap_err()
                .message
                .contains("regular files")
        );
    }
}

#[test]
fn a_module_is_found_through_its_manifest_and_the_folder_an_archive_unpacks_to() {
    let (cwd, source) = (temp_dir(), temp_dir());
    let nested = source.join("unpacked");
    pack(&nested, "nested", json!({}), &[]);
    write(&source.join(".DS_Store"), "");
    let installed = install_module(&cwd, &source).unwrap().folder;
    assert!(installed.ends_with("nested"));
    pack(&nested, "by-manifest", json!({}), &[]);
    let manifest = nested.join(".flecten-module/module.json");
    assert!(
        install_module(&cwd, &manifest)
            .unwrap()
            .folder
            .ends_with("by-manifest")
    );
    let error = install_module(&cwd, &source.join(".DS_Store")).unwrap_err();
    assert_eq!(
        error.message,
        "Select a module folder containing .flecten-module/module.json"
    );
}

#[test]
fn a_revision_is_the_hash_of_names_and_bytes_in_the_known_order() {
    let source = temp_dir();
    write(&source.join("b.txt"), "B");
    write(&source.join("a/c.txt"), "C");
    write(&source.join(".flecten-module/module.json"), "{}");
    let manifest = r#"{"schemaVersion":1,"name":"m","version":"1","description":"d"}"#;
    write(&source.join(".flecten-module/module.json"), manifest);
    let all = format!(".flecten-module/module.json\0{manifest}\0a/c.txt\0C\0b.txt\0B\0");
    let expected = fl_base::hash::sha256_hex(all.as_bytes());
    assert_eq!(read_module(&source).unwrap().revision, expected);
}

#[tokio::test]
async fn cycles_and_names_that_two_folders_share_are_refused() {
    let cwd = temp_dir();
    let (a, b) = (cwd.join(".agents/modules/a"), cwd.join(".agents/modules/b"));
    pack(&a, "a", json!({ "requires": ["b"] }), &[]);
    pack(&b, "b", json!({ "requires": ["a"] }), &[]);
    let config = development(&[&a, &b]);
    let catalog = ModuleCatalog::new(cwd.to_path_buf(), Arc::new(move || config.clone()));
    let read = catalog.refresh(false).await.unwrap();
    let error = resolve_modules(&read.modules, &read.config, &["a".into()]).unwrap_err();
    assert_eq!(error.message, "Module dependency cycle: a -> b -> a");

    pack(&b, "a", json!({}), &[]);
    let read = catalog.refresh(true).await.unwrap();
    assert!(read.modules.is_empty());
    assert_eq!(read.errors[0].message, "Duplicate module name: a");
    catalog.close();
    assert_eq!(
        catalog.refresh(true).await.unwrap_err().message,
        "Module catalog is closed"
    );
}

#[tokio::test]
async fn new_modules_and_changed_files_are_noticed() {
    let cwd = temp_dir();
    let catalog = ModuleCatalog::new(cwd.to_path_buf(), Arc::new(ModulesConfig::default));
    assert!(catalog.refresh(false).await.unwrap().modules.is_empty());
    let root = cwd.join(".agents/modules/watched");
    pack(&root, "watched", json!({}), &[]);
    let mut seen = Vec::new();
    for change in ["", "new bytes"] {
        if !change.is_empty() {
            write(&root.join("new.md"), change);
        }
        let revision = read_module(&root).unwrap().revision;
        loop {
            let read = catalog.refresh(false).await.unwrap();
            let found = read.modules.get("watched");
            if found.is_some_and(|module| module.package.revision == revision) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        seen.push(revision);
    }
    assert_ne!(seen[0], seen[1]);
    catalog.close();
}

#[tokio::test]
async fn lines_gets_a_private_copy_of_the_revision_it_saw() {
    let cwd = temp_dir();
    let root = cwd.join(".agents/modules/bot");
    let daemon = json!({
        "entry": "daemon.mjs", "channels": [{ "id": "chat", "title": "Chat" }],
    });
    pack(
        &root,
        "bot",
        json!({ "daemon": daemon }),
        &[("daemon.mjs", "// V1")],
    );
    let config = development(&[&root]);
    let catalog = ModuleCatalog::new(cwd.to_path_buf(), Arc::new(move || config.clone()));
    let modules = LinesModules::refresh(&catalog).await.unwrap();
    let daemon = modules[0].daemon.clone().unwrap();
    assert!(modules[0].enabled && modules[0].trusted);
    assert_eq!(
        (daemon.entry.as_str(), daemon.channels[0].id.as_str()),
        ("daemon.mjs", "chat")
    );

    write(&root.join("daemon.mjs"), "// V2");
    let home = temp_dir();
    let copy = catalog
        .copy("bot", &modules[0].revision, home.to_path_buf())
        .await
        .unwrap();
    assert!(
        copy.root()
            .starts_with(home.join(".flecten/module-runtime"))
    );
    assert_eq!(
        std::fs::read_to_string(copy.root().join("daemon.mjs")).unwrap(),
        "// V1"
    );
    copy.close().await.unwrap();
    assert!(!copy.root().exists());
    assert!(
        catalog
            .copy("bot", "gone", home.to_path_buf())
            .await
            .is_err()
    );
    assert_eq!(ModuleFolderReader.module_name(&root).await.unwrap(), "bot");
}

#[test]
fn a_manifest_with_a_byte_order_mark_is_read() {
    let source = temp_dir();
    pack(&source, "marked", json!({}), &[]);
    let manifest = source.join(".flecten-module/module.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    write(&manifest, &format!("\u{feff}{text}"));
    assert_eq!(read_module(&source).unwrap().manifest.name, "marked");
}

#[test]
fn what_a_killed_process_left_does_not_stay_or_block_an_installation() {
    let (cwd, source) = (temp_dir(), temp_dir());
    pack(&source, "example", json!({}), &[]);
    let runtime = cwd.join(".flecten/module-runtime");
    // No process has an id that large.
    let gone = runtime.join(u32::MAX.to_string()).join("install-1/half");
    let unmarked = runtime.join("example-1234abcd/copy");
    write(&gone, "half");
    write(&unmarked, "old");
    install_module(&cwd, &source).unwrap();
    assert!(!gone.exists() && !unmarked.exists());
    let own = runtime.join(std::process::id().to_string());
    assert_eq!(std::fs::read_dir(own).unwrap().count(), 0);
}
