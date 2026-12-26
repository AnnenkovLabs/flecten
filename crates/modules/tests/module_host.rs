//! The process that serves `runtime.entry` of a module.

use std::process::Stdio;

use fl_base::testing::temp_dir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::support::write;

const ENTRY: &str = "export default () => {
    let calls = 0;
    return async () => {
        calls++;
        await Bun.sleep(50);
        await Bun.write(process.env.FLECTEN_WORKSPACE + '/cleaned', String(calls));
    };
};";

#[tokio::test]
async fn a_module_cleans_up_once_when_its_pipe_closes_or_it_is_told_to_end() {
    let root = temp_dir();
    let entry = root.join("runtime.mjs");
    write(&entry, ENTRY);
    let command = fl_base::js::module_host_command(&entry).unwrap();
    let signals: &[Option<&str>] = if cfg!(unix) {
        &[None, Some("TERM"), Some("INT")]
    } else {
        &[None]
    };
    for signal in signals {
        let mut host = Command::new(&command.program)
            .args(&command.args)
            .env("FLECTEN_MODULE_NAME", "cleanup")
            .env("FLECTEN_MODULE_VERSION", "1.0.0")
            .env("FLECTEN_WORKSPACE", &*root)
            .env("FLECTEN_MODULE_ROOT", &*root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut input = host.stdin.take().unwrap();
        let hello = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"#,
            r#""2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
            "\n"
        );
        input.write_all(hello.as_bytes()).await.unwrap();
        // The answer shows that the host is ready to be told to end.
        let mut lines = BufReader::new(host.stdout.take().unwrap()).lines();
        let answer = lines.next_line().await.unwrap().unwrap();
        assert!(
            answer.contains("\"id\":1") && answer.contains("cleanup"),
            "{answer}"
        );
        match signal {
            None => drop(input),
            Some(name) => {
                let id = host.id().unwrap().to_string();
                let sent = Command::new("kill").args(["-s", name, &id]).status().await;
                assert!(sent.unwrap().success());
            }
        }
        assert!(host.wait().await.unwrap().success());
        assert_eq!(std::fs::read_to_string(root.join("cleaned")).unwrap(), "1");
        std::fs::remove_file(root.join("cleaned")).unwrap();
    }
}
