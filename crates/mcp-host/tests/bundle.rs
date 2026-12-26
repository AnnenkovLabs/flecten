use std::io::Write;

use fl_base::testing::temp_dir;
use fl_mcp_host::setup::open_bundle;
use fl_proto::mcp::McpDraftServer;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use serde_json::json;

/// A ZIP of deflated files, as an extension file.
fn zip(files: &[(&str, &str, u32)]) -> Vec<u8> {
    let (mut locals, mut directory) = (Vec::new(), Vec::new());
    for &(name, text, mode) in files {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(text.as_bytes()).expect("deflate");
        let packed = encoder.finish().expect("deflate");
        let offset = locals.len() as u32;
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(&0x0403_4b50u32.to_le_bytes());
        local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        locals.extend_from_slice(&local);
        locals.extend_from_slice(name.as_bytes());
        locals.extend_from_slice(&packed);
        let mut central = [0u8; 46];
        central[..4].copy_from_slice(&0x0201_4b50u32.to_le_bytes());
        central[10] = 8;
        central[20..24].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        central[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        central[38..42].copy_from_slice(&(mode << 16).to_le_bytes());
        central[42..46].copy_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(&central);
        directory.extend_from_slice(name.as_bytes());
    }
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(&0x0605_4b50u32.to_le_bytes());
    end[10..12].copy_from_slice(&(files.len() as u16).to_le_bytes());
    end[16..20].copy_from_slice(&(locals.len() as u32).to_le_bytes());
    [locals, directory, end.to_vec()].concat()
}

#[tokio::test]
async fn an_extension_is_unpacked_and_asks_for_its_values() {
    let root = temp_dir();
    let manifest = json!({
        "manifest_version": "0.3", "name": "files", "display_name": "Files", "version": "1.0.0",
        "description": "Files", "author": { "name": "Someone" },
        "server": { "type": "binary", "entry_point": "server/run", "mcp_config": {
            "command": "server/run",
            "args": ["--root", "${user_config.dir}", "${__dirname}/data"],
            "env": { "KEY": "${user_config.key}" },
        } },
        "user_config": {
            "dir": { "type": "directory", "title": "Folder", "multiple": true, "default": ["${HOME}/x"] },
            "key": { "type": "string", "sensitive": true, "required": true },
        },
    })
    .to_string();
    let path = root.join("").join("a.mcpb");
    let files = [
        ("manifest.json", manifest.as_str(), 0o100_644),
        ("server/run", "#!/bin/sh\n", 0o100_755),
    ];
    std::fs::write(&path, zip(&files)).expect("bundle");
    let draft = open_bundle(&path, &root.join("").join("out"))
        .await
        .expect("draft");
    let McpDraftServer::Local {
        command, args, cwd, ..
    } = &draft.server
    else {
        panic!("not local");
    };
    let folder = cwd.as_deref().expect("folder");
    assert_eq!(
        std::path::Path::new(command),
        std::path::Path::new(folder).join("server/run")
    );
    assert_eq!(
        args,
        &[
            "--root".to_owned(),
            "${dir}".into(),
            format!("{folder}/data")
        ]
    );
    assert_eq!(
        (draft.id.as_str(), draft.publisher.as_deref()),
        ("files", Some("Someone"))
    );
    assert!(
        draft.fields[0]
            .value
            .as_deref()
            .is_some_and(|v| v.ends_with("/x"))
    );
    assert!(draft.fields[1].secret && draft.fields[1].required);
    assert_eq!(
        std::fs::read_to_string(command).expect("program"),
        "#!/bin/sh\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(command)
            .expect("program")
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0);
    }
    let again = open_bundle(&path, &root.join("").join("out"))
        .await
        .expect("draft");
    assert_eq!(again, draft);
}

#[tokio::test]
async fn a_path_that_leaves_the_folder_is_refused() {
    let root = temp_dir();
    let path = root.join("").join("bad.mcpb");
    std::fs::write(&path, zip(&[("../x", "x", 0o100_644)])).expect("bundle");
    let error = open_bundle(&path, &root.join("").join("out"))
        .await
        .expect_err("refused");
    assert!(error.message.contains("unsafe path"), "{}", error.message);
}
