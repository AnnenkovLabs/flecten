use std::time::{Duration, Instant};

use fl_base::{Abort, Error, codes};
use fl_browser::{BrowserEvent, BrowserLimits, Control, Status};
use fl_browser_vault::VisitQuery;
use fl_proto_services::browser_extensions::BrowserMode;
use serde_json::json;

use crate::common::{
    Bench, bench, bench_alone, element, helper_processes, is_running, request, until,
};

const LIST: &str = r#"<title>List</title><h1>List</h1><label>Item <input id="item"></label>
<button onclick="document.querySelector('ul').insertAdjacentHTML('beforeend',
  '<li>' + document.querySelector('#item').value + '</li>')">Add</button><ul></ul>"#;
const TWO: &str = "<title>Two</title><h1>Second page</h1><p>The answer is forty two.</p>";
const PAGES: [(&str, &str); 2] = [("/", LIST), ("/two", TWO)];

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_has_one_browser_that_acts_and_reads() {
    let Some(bench) = bench(&PAGES).await else {
        return;
    };
    let none = bench.call("a", "look", json!({})).await.unwrap();
    assert_eq!(
        none.error.as_deref(),
        Some("No browser is open. Call browser_open.")
    );
    assert!(bench.service.first_open("a", BrowserMode::Devtools));
    assert!(!bench.service.first_open("a", BrowserMode::Devtools));

    let opened = bench.open("a", bench.url("/")).await;
    assert_eq!((opened.ok, opened.notes), (true, Vec::<String>::new()));
    let looked = bench.look("a").await;
    let steps = json!([
        { "do": "fill", "ref": element(&looked, "textbox \"Item\""), "text": "Milk" },
        { "do": "click", "ref": element(&looked, "button \"Add\"") },
        { "do": "wait", "text": "Milk" },
    ]);
    let acted = bench
        .call("a", "act", json!({ "steps": steps }))
        .await
        .unwrap();
    assert!(
        acted.notes.contains(&"Done: 3 of 3 steps.".to_owned()),
        "{acted:?}"
    );
    assert!(acted.text.contains("Milk"));

    // Opening again in the same way keeps the browser and what is on the page.
    let kept = bench.open_with("a", request(None)).await.unwrap();
    assert_eq!(kept.url, bench.url("/"));
    assert!(bench.look("a").await.contains("Milk"));

    bench.go("a", bench.url("/two")).await;
    let read = bench.call("a", "read", json!({})).await.unwrap();
    assert!(
        read.texts.unwrap()[0]
            .text
            .contains("The answer is forty two.")
    );
    let shot = bench.call("a", "shot", json!({})).await.unwrap();
    assert_eq!(shot.images[0].bytes[..2], [0xff, 0xd8]);
    assert_eq!(bench.script("a", "document.title").await, "\"Two\"");
    assert_eq!(bench.view("a").url, Some(bench.url("/two")));

    // Another mode opens a new browser at the same address.
    let clean = fl_browser::OpenRequest {
        extensions: false,
        ..request(None)
    };
    let reply = bench.open_with("a", clean).await.unwrap();
    assert_eq!(reply.url, bench.url("/two"));
    assert_eq!(bench.state("a")["extensions"], false);

    bench.open("b", bench.url("/")).await;
    assert!(bench.look("b").await.contains("heading \"List\""));
    assert!(bench.look("a").await.contains("Second page"));
    let closed = bench.service.close_reply("b").await;
    assert_eq!(closed.notes, ["The browser is closed."]);
    let closed = bench.service.close_reply("b").await;
    assert_eq!(closed.notes, ["No browser was open."]);
    assert!(bench.service.state("b").is_none());

    let visits = bench
        .service
        .history
        .list(VisitQuery::default())
        .await
        .unwrap();
    assert!(
        visits
            .iter()
            .any(|visit| visit.title == "Two" && visit.session_id == "a")
    );
    let first = serde_json::to_value(&bench.events.lock().unwrap()[0]).unwrap();
    assert_eq!(
        (&first["kind"], &first["state"]["status"]),
        (&json!("state"), &json!("starting"))
    );
    bench.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_call_ends_at_once_and_so_does_a_stuck_script() {
    let Some(bench) = bench(&PAGES).await else {
        return;
    };
    bench.open("a", bench.url("/")).await;
    let signal = Abort::new();
    let steps = json!({ "steps": [{ "do": "wait", "text": "never shown" }] });
    let waiting = bench
        .service
        .call("a", "act", steps, &signal, bench.options());
    let stop = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        signal.abort(Error::new(codes::CANCELLED, "Stopped by the person"));
        Instant::now()
    };
    let (ended, stopped) = tokio::join!(waiting, stop);
    assert_eq!(ended.unwrap_err().message, "Stopped by the person");
    assert!(stopped.elapsed() < Duration::from_secs(3));

    let limit = Abort::timeout(Duration::from_secs(1));
    let code = json!({ "code": "await new Promise(() => {})" });
    let stuck = bench
        .service
        .devtools("a", "script", code, &limit, bench.options());
    assert_eq!(stuck.await.unwrap_err().code, codes::TIMEOUT);
    assert!(bench.look("a").await.contains("heading \"List\""));

    // Closing interrupts an opening.
    let opening = bench
        .service
        .open("b", request(Some(bench.url("/"))), &Abort::new());
    let close = async {
        until("the start", || bench.service.state("b").is_some()).await;
        bench.service.close("b").await
    };
    let (opened, closed) = tokio::join!(opening, close);
    assert!(closed);
    // It may have been open already; either way nothing of it is left.
    if let Err(error) = opened {
        assert_eq!(error.message, "The browser was closed.");
    }
    assert!(bench.service.state("b").is_none());
    bench.dispose().await;
}

async fn gone(processes: &[u32]) {
    for _ in 0..300 {
        if !processes.iter().any(|pid| is_running(*pid)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let list = std::process::Command::new("ps").args(["-A", "-ww", "-o", "pid=,ppid=,stat=,args="]).output().unwrap();
    let text = String::from_utf8_lossy(&list.stdout).into_owned();
    let left: Vec<_> = text.lines().filter(|l| processes.iter().any(|p| l.trim().starts_with(&format!("{p} ")))).map(|l| l.chars().take(400).collect::<String>()).collect();
    panic!("still there: {left:#?}");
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
