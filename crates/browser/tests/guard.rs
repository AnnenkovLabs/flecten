use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::{Error, Result};
use fl_browser::{BrowserReply, Work};
use fl_events::ToolResult;
use serde_json::{Value, json};

use crate::common::{Bench, bench, element, until};

const LIST: &str = r#"<title>List</title><h1>List</h1><label>Item <input id="item"></label>
<button>Add</button>"#;
const TWO: &str = "<title>Two</title><h1>Second page</h1>";
const PAGES: [(&str, &str); 2] = [("/", LIST), ("/two", TWO)];

fn result(reply: BrowserReply) -> ToolResult {
    ToolResult {
        ok: reply.ok,
        notice: Some(reply.notes.join("\n")),
        data: reply.taken.map(|taken| json!({ "taken": taken })),
        ..ToolResult::ok(reply.text)
    }
}

fn tool(bench: &Bench, name: &'static str, args: Value) -> Work {
    let (service, options) = (Arc::clone(&bench.service), bench.options());
    Box::new(move |signal| {
        Box::pin(async move {
            let reply = service.call("a", name, args, &signal, options);
            reply.await.map(result)
        })
    })
}

fn says(text: Result<&'static str>) -> Work {
    Box::new(move |_| Box::pin(async move { text.map(|text| ToolResult::ok(text.into())) }))
}

async fn control(bench: &Bench, holder: &str) {
    let command = json!({ "action": "control", "holder": holder });
    bench.pane("a", command).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn waits_while_the_person_has_control_and_tells_what_changed() {
    let Some(bench) = bench(&PAGES).await else {
        return;
    };
    bench.open("a", bench.url("/")).await;
    let looked = bench.look("a").await;

    control(&bench, "person").await;
    let ran = Arc::new(AtomicBool::new(false));
    let work: Work = {
        let ran = Arc::clone(&ran);
        Box::new(move |_| {
            ran.store(true, Ordering::Relaxed);
            Box::pin(async { Ok(ToolResult::ok(String::new())) })
        })
    };
    let steps = json!({ "steps": [{ "do": "back" }, { "do": "back" }] });
    let held = bench.guarded("a", "browser_act", steps);
    let held = bench.service.guarded(held, work);
    let person = async {
        until("the wait", || bench.state("a")["agentWaits"] == true).await;
        let url = bench.url("/two");
        bench
            .pane(
                "a",
                json!({ "action": "navigate", "to": "url", "url": url }),
            )
            .await;
        control(&bench, "agent").await;
    };
    let (held, ()) = tokio::join!(held, person);
    let held = held.unwrap();
    let notice = held.notice.unwrap();
    assert!(!ran.load(Ordering::Relaxed));
    assert!(
        notice.starts_with("The person had control of the browser for "),
        "{notice}"
    );
    let end = "seconds. Your call was not run. None of your 2 steps ran. Go on from the page as it is now.";
    assert!(notice.ends_with(end), "{notice}");
    let moved = format!(
        "Address before: {}\nAddress now: {}",
        bench.url("/"),
        bench.url("/two")
    );
    assert!(held.output.starts_with(&moved), "{}", held.output);
    assert!(held.output.contains("Second page"));
    assert_eq!(held.provenance.unwrap().reference, Some(bench.url("/two")));

    // A call that is running stops between two steps.
    bench.go("a", bench.url("/")).await;
    let steps = json!({ "steps": [
        { "do": "fill", "ref": element(&looked, "textbox \"Item\""), "text": "Bread" },
        { "do": "wait", "text": "never shown" },
        { "do": "back" },
    ] });
    bench.look("a").await;
    let call = bench.guarded("a", "browser_act", steps.clone());
    let acting = bench.service.guarded(call, tool(&bench, "act", steps));
    let person = async {
        until("the second step", || {
            bench.state("a")["step"]["do"] == "wait"
        })
        .await;
        control(&bench, "person").await;
        until("the wait", || bench.state("a")["agentWaits"] == true).await;
        control(&bench, "agent").await;
    };
    let (acted, ()) = tokio::join!(acting, person);
    let notice = acted.unwrap().notice.unwrap();
    let end = "Your call stopped after step 1 of 3; steps 2 to 3 were not done.";
    assert!(notice.ends_with(end), "{notice}");

    // A tool that only looks runs after the hold, and a cancelled one leaves the queue.
    control(&bench, "person").await;
    let cancelled = bench.guarded("a", "browser_look", json!({}));
    let signal = cancelled.signal.clone();
    let cancelled = bench.service.guarded(cancelled, says(Ok("never")));
    let look = bench.guarded("a", "browser_look", json!({}));
    let look = bench.service.guarded(look, says(Ok("The outline.")));
    let person = async {
        until("the wait", || bench.state("a")["agentWaits"] == true).await;
        signal.abort(Error::cancelled());
        control(&bench, "agent").await;
    };
    let (cancelled, look, ()) = tokio::join!(cancelled, look, person);
    assert_eq!(cancelled.unwrap_err().message, "cancelled");
    assert!(look.unwrap().output.ends_with("The outline."));
    bench.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hands_over_a_drawing_and_shows_the_step() {
    let Some(bench) = bench(&PAGES).await else {
        return;
    };
    bench.open("a", bench.url("/")).await;
    let paused = bench.pane("a", json!({ "action": "pause" })).await;
    assert!(paused["picture"].as_str().unwrap().len() > 1_000);
    let call = bench.guarded("a", "browser_console", json!({ "url": "x".repeat(300) }));
    let held = bench.service.guarded(call, says(Ok("No messages.")));
    let marks = json!([{
        "kind": "box", "colour": "red", "text": "this one",
        "points": [{ "x": 0, "y": 0 }, { "x": 1200, "y": 700 }],
    }]);
    let drawing = json!({ "picture": "AAAA", "marks": marks, "text": " Make it green " });
    let person = async {
        until("the wait", || bench.state("a")["agentWaits"] == true).await;
        bench
            .pane("a", json!({ "action": "resume", "drawing": drawing }))
            .await;
    };
    let (held, ()) = tokio::join!(held, person);
    let held = held.unwrap();
    let notice = held.notice.unwrap();
    let words = "The person drew on a picture of the page; it is attached.\nThe person wrote: \"Make it green\"\nAt mark 1: \"this one\"";
    assert!(notice.ends_with(words), "{notice}");
    assert!(
        held.output.contains("No messages.\nMarked on the page:\n"),
        "{}",
        held.output
    );
    assert_eq!(held.trailer.as_deref(), Some("picture of 3 bytes"));
    let events = bench.events.lock().unwrap().clone();
    let events: Vec<Value> = events.iter().map(|event| json!(event)).collect();
    let step = json!({ "do": "console", "subject": "x".repeat(200) });
    assert!(events.iter().any(|event| event["state"]["step"] == step));
    assert!(bench.state("a").get("step").is_none());
    bench.dispose().await;
}

const FORM: &str = r#"<title>Sign in</title><form onsubmit="return false">
<label>User <input name="user" autocomplete="username"></label>
<label>Password <input name="password" type="password"></label><button>Sign in</button></form>"#;

#[tokio::test(flavor = "multi_thread")]
async fn keeps_a_used_password_out_of_results_and_files() {
    let Some(bench) = bench(&[("/", FORM)]).await else {
        return;
    };
    let word = "Tr0ub4dor+3/x";
    bench
        .save("127.0.0.1", "always", json!({ "password": word }))
        .await;
    bench.open("a", bench.url("/")).await;
    let reply = bench
        .call("a", "login", json!({ "submit": false }))
        .await
        .unwrap();
    assert!(reply.ok, "{reply:?}");
    let code = "document.querySelector('[type=password]').value";
    assert!(
        bench.script("a", code).await.contains(word),
        "it is in the page"
    );

    let folder = bench.dir.join("files");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("log.txt");
    let mut call = bench.guarded("a", "browser_network", json!({}));
    call.save_to = Some(file.clone());
    let written = file.clone();
    let work: Work = Box::new(move |_| {
        fs::write(written, format!("body: {word}")).unwrap();
        let data = json!({ "note": format!("typed {word}"), "kept": word });
        let result = ToolResult {
            data: Some(data),
            ..ToolResult::ok(format!("password={word}"))
        };
        Box::pin(async move { Ok(result) })
    });
    let result = bench.service.guarded(call, work).await.unwrap();
    assert!(!result.output.contains(word), "{}", result.output);
    let data = result.data.unwrap();
    assert!(!data["note"].as_str().unwrap().contains(word));
    assert_eq!(data["kept"], word);
    assert!(!fs::read_to_string(&file).unwrap().contains(word));

    // Whatever a call that fails has written is cleaned too.
    let mut call = bench.guarded("a", "browser_network", json!({}));
    call.save_to = Some(file.clone());
    let written = file.clone();
    let work: Work = Box::new(move |_| {
        fs::write(written, word).unwrap();
        Box::pin(async { Err(Error::invalid("It broke.")) })
    });
    let failed = bench.service.guarded(call, work).await;
    assert_eq!(failed.unwrap_err().message, "It broke.");
    assert!(!fs::read_to_string(&file).unwrap().contains(word));
    bench.dispose().await;
}
