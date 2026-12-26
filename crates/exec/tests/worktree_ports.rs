use std::net::TcpListener;
use std::path::Path;

use fl_base::testing::temp_dir;
use fl_exec::sandbox::{PORT_BLOCK, block_usable, lease_ports, release_ports};

async fn lease(dir: &Path, owner: &str) -> u16 {
    lease_ports(dir, owner).await.unwrap()
}

#[test]
fn a_block_never_holds_a_port_that_browsers_refuse() {
    assert!(block_usable(4000));
    for blocked in [4045, 6000, 6667, 6697, 10_080] {
        assert!(!block_usable(blocked - blocked % PORT_BLOCK));
    }
}

#[tokio::test]
async fn owners_never_share_a_block_and_an_owner_keeps_its_own() {
    let dir = temp_dir();
    let (first, second) = (
        lease(&dir, "sb_first").await,
        lease(&dir, "sb_second").await,
    );
    assert_ne!(first, second);
    assert_eq!(first % PORT_BLOCK, 0);
    assert_eq!(lease(&dir, "sb_first").await, first);
    release_ports(&dir, first, "sb_second");
    assert!(dir.join(first.to_string()).exists());
    release_ports(&dir, first, "sb_first");
    assert!(!dir.join(first.to_string()).exists());
    assert!(dir.join(second.to_string()).exists());
}

#[tokio::test]
async fn a_block_with_a_busy_port_is_passed_over() {
    let dir = temp_dir();
    let wanted = lease(&dir, "sb_busy").await;
    release_ports(&dir, wanted, "sb_busy");
    let _server = TcpListener::bind(("127.0.0.1", wanted + 3)).unwrap();
    assert_ne!(lease(&dir, "sb_busy").await, wanted);
    assert!(!dir.join(wanted.to_string()).exists());
}

#[tokio::test]
async fn only_the_lease_of_a_process_that_is_gone_is_free() {
    let dir = temp_dir();
    let wanted = lease(&dir, "sb_stale").await;
    let file = dir.join(wanted.to_string());
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let gone = child.id();
    child.wait().unwrap();

    let held = |pid: u32| format!(r#"{{"owner":"sb_other","pid":{pid}}}"#);
    std::fs::write(&file, held(gone)).unwrap();
    assert_eq!(lease(&dir, "sb_stale").await, wanted);
    std::fs::write(&file, held(std::process::id())).unwrap();
    assert_ne!(lease(&dir, "sb_stale").await, wanted);
    // Another process has just created it and is about to write.
    std::fs::write(&file, "").unwrap();
    let late = temp_dir();
    std::fs::write(late.join(wanted.to_string()), "").unwrap();
    assert_ne!(lease(&late, "sb_stale").await, wanted);
}
