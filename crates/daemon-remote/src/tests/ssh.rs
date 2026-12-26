//! A computer added over SSH, with a program that only forwards in place of `ssh`.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_computers::Network;
use serde_json::json;

use super::hub::hub;
use super::support::{free_port, remote_at, until};

/// Says where the other computer listens, and with `-N` forwards to it until it is killed.
const SSH: &str = r#"#!/usr/bin/env python3
import os, socket, sys, threading
here = os.path.dirname(os.path.abspath(__file__))
with open(here + "/ssh.log", "a") as log: log.write(" ".join(sys.argv[1:]) + "\n")
if "-N" not in sys.argv:
    sys.stdin.read()
    print("flecten step pairing", flush=True)
    print("flecten ready " + open(here + "/ready").read(), flush=True)
    sys.exit(0)
_, local, _, remote = sys.argv[sys.argv.index("-L") + 1].split(":")
server = socket.create_server(("127.0.0.1", int(local)))
with open(here + "/pid", "w") as file: file.write(str(os.getpid()))
def pipe(a, b):
    try:
        while data := a.recv(65536): b.sendall(data)
    except OSError: pass
    for end in (a, b):
        try: end.shutdown(socket.SHUT_RDWR)
        except OSError: pass
while True:
    client, _ = server.accept()
    target = socket.create_connection(("127.0.0.1", int(remote)))
    for pair in ((client, target), (target, client)):
        threading.Thread(target=pipe, args=pair, daemon=True).start()
"#;

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// The forwarding that runs now, once it is another one than `not`.
async fn forwarding(dir: &Path, not: &str) -> String {
    let read = || std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
    until("a tunnel is open", || {
        !read().is_empty() && read() != not && alive(&read())
    })
    .await;
    read()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_tunnel_is_opened_again_and_a_removed_computer_leaves_none() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("skipped: this system has no python3");
        return;
    }
    let (dir, profile, port) = (temp_dir(), temp_dir(), free_port());
    let ssh = dir.join("ssh");
    std::fs::write(&ssh, SSH).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let peer = remote_at(&profile, false, port, Vec::new()).await;
    let ready = json!({ "port": port, "code": peer.code().await, "version": "x" });
    std::fs::write(dir.join("ready"), ready.to_string()).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let hub = hub(
        Network::default(),
        Arc::new([("PATH".into(), path.into())].into()),
    );

    let add = json!({ "type": "computers.ssh", "host": "studio.invalid" });
    let added = hub.ask(add.clone()).await;
    let computer = &added["computer"];
    assert_eq!(
        (&computer["route"], &computer["status"]),
        (&json!("ssh"), &json!("online")),
        "{added:?}"
    );
    assert_eq!(hub.ask(add).await["code"], "known");
    let asked = std::fs::read_to_string(dir.join("ssh.log")).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let options =
        "-o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=3";
    assert!(
        asked.contains(&format!(
            "{options} -- studio.invalid sh -s -- {version} 0 1"
        )),
        "{asked}"
    );
    assert!(asked.contains("-N -o ExitOnForwardFailure=yes"), "{asked}");

    let first = forwarding(&dir, "").await;
    Command::new("kill").args(["-9", &first]).status().unwrap();
    let second = forwarding(&dir, &first).await;
    while hub.listed().await["status"] != "online" {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let remove = json!({ "type": "computers.remove", "id": computer["id"] });
    assert_eq!(hub.ask(remove).await["ok"], true);
    until("the tunnel is closed", || !alive(&second)).await;
    hub.computers.stop().await;
    peer.control.stop().await;
}
