//! The helper and its Chrome as processes of the system.

use std::time::Duration;

use fl_browser::{BrowserEvent, BrowserLimits, Control, Status};
use serde_json::json;

use crate::common::{Bench, bench_alone, until};

const PAGES: [(&str, &str); 2] = [
    ("/", "<title>List</title><h1>List</h1>"),
    ("/two", "<title>Two</title><h1>Second page</h1>"),
];

/// Every process of this computer: its id, that of its parent, its state and its command line.
fn processes() -> Vec<(u32, u32, String, String)> {
    let list = std::process::Command::new("ps")
        .args(["-A", "-ww", "-o", "pid=,ppid=,stat=,args="])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&list.stdout);
    let entry = |line: &str| {
        let mut words = line.split_whitespace();
        let (pid, parent) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
        let state = words.next()?.to_owned();
        Some((pid, parent, state, words.collect::<Vec<_>>().join(" ")))
    };
    text.lines().filter_map(entry).collect()
}

/// The helper of a test that runs alone, then every process below it.
fn helper_processes() -> Vec<u32> {
    let all = processes();
    let own = std::process::id();
    let helper = |(_, parent, _, line): &&(u32, u32, String, String)| {
        *parent == own && line.contains("--browser-host")
    };
    let mut found: Vec<u32> = all.iter().filter(helper).map(|entry| entry.0).collect();
    let mut at = 0;
    while at < found.len() {
        let below = all.iter().filter(|entry| entry.1 == found[at]);
        found.extend(below.map(|entry| entry.0).collect::<Vec<_>>());
        at += 1;
    }
    found
}

fn is_running(pid: u32) -> bool {
    processes()
        .into_iter()
        .any(|(id, _, state, _)| id == pid && !state.starts_with('Z'))
}

async fn gone(ended: &[u32]) {
    let left = || -> Vec<_> {
        let all = processes().into_iter();
        all.filter(|entry| ended.contains(&entry.0) && !entry.2.starts_with('Z'))
            .collect()
    };
    for _ in 0..300 {
        if left().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("still there: {:#?}", left());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dead_helper_fails_its_browsers_and_the_next_open_starts_another() {
    let Some(bench) = bench_alone(&PAGES, |_| {}).await else {
        return;
    };
    bench.open("a", bench.url("/two")).await;
    let processes = helper_processes();
    assert!(processes.len() > 2, "the helper and its Chrome");
    let steps = json!({ "steps": [{ "do": "wait", "text": "never shown" }] });
    let running = bench.call("a", "act", steps);
    let kill = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let helper = processes[0].to_string();
        std::process::Command::new("kill")
            .args(["-9", &helper])
            .status()
            .unwrap();
    };
    let (ended, ()) = tokio::join!(running, kill);
    assert_eq!(ended.unwrap_err().message, "The browser stopped.");
    until("the failed state", || {
        bench.view("a").status == Status::Failed
    })
    .await;
    assert_eq!(bench.state("a")["error"], "The browser stopped.");
    gone(&processes).await;

    let none = bench.call("a", "look", json!({})).await.unwrap();
    assert_eq!(
        none.error.as_deref(),
        Some("No browser is open. Call browser_open.")
    );
    bench.open("a", bench.url("/")).await;
    assert_eq!(bench.view("a").control, Control::Agent);
    assert!(bench.look("a").await.contains("heading \"List\""));

    // The core is gone without a word: its end of the pipes closes.
    let processes = helper_processes();
    let Bench { service, dir, .. } = bench;
    drop(service);
    gone(&processes).await;
    drop(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn unused_browsers_close_and_then_the_helper_ends() {
    let quick = |options: &mut fl_browser::BrowserOptions| {
        options.limits = BrowserLimits {
            chat: Duration::from_secs(2),
            helper: Duration::from_secs(1),
        };
    };
    let Some(bench) = bench_alone(&PAGES, quick).await else {
        return;
    };
    bench.open("a", bench.url("/")).await;
    let processes = helper_processes();
    let closed = |event: &BrowserEvent| match event {
        BrowserEvent::State { state } => state["status"] == "closed",
        BrowserEvent::Frame { .. } => false,
    };
    until("the idle end", || {
        bench.events.lock().unwrap().iter().any(closed)
    })
    .await;
    assert!(
        is_running(processes[0]),
        "the helper waits for another browser"
    );
    gone(&processes).await;
    bench.open("a", bench.url("/two")).await;
    let processes = helper_processes();
    bench.dispose().await;
    assert!(!is_running(processes[0]));
    gone(&processes).await;
}
