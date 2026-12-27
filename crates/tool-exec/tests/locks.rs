//! Changes of the same file wait for each other, changes of different files do not.

use std::sync::{Arc, Mutex};

use fl_ports::ToolCalls;
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::support::{Chat, error, mutating, ok, recording, tool};

/// Whether two parallel calls were ever inside the tool together.
async fn overlap(prepare: impl Fn(&Chat), name: &str, calls: [Value; 2]) -> bool {
    let state = Arc::new(Mutex::new((0, false)));
    let shared = state.clone();
    let edit = tool(name, move |_, _| {
        let state = shared.clone();
        async move {
            {
                let mut state = state.lock().unwrap();
                state.0 += 1;
                state.1 |= state.0 > 1;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            state.lock().unwrap().0 -= 1;
            ok("done")
        }
    });
    let mut chat = Chat::new(vec![mutating(edit)]);
    chat.execution.parallel_tools = true;
    prepare(&chat);
    let [first, second] = calls;
    let results = chat.run(&[(name, first), (name, second)]).await;
    assert!(results.iter().all(|call| call.result.ok));
    state.lock().unwrap().1
}

fn path(path: &str) -> Value {
    json!({ "path": path })
}

#[tokio::test]
async fn changes_wait_only_for_the_same_file() {
    let nothing = |_: &Chat| {};
    assert!(overlap(nothing, "edit", [path("a.txt"), path("b.txt")]).await);
    assert!(!overlap(nothing, "edit", [path("a.txt"), path("./sub/../a.txt")]).await);
    // A command may change anything.
    let command = json!({ "command": "true" });
    assert!(!overlap(nothing, "bash", [command.clone(), command]).await);
    let patch = |file: &str| json!({ "patch": format!("*** Begin Patch\n*** Delete File: {file}\n*** End Patch") });
    assert!(!overlap(nothing, "apply_patch", [patch("a.txt"), patch("a.txt")]).await);
    assert!(overlap(nothing, "apply_patch", [patch("a.txt"), patch("b.txt")]).await);
}

#[cfg(unix)]
#[tokio::test]
async fn two_names_of_one_file_are_one_file() {
    let link = |chat: &Chat| {
        std::fs::write(chat.root.join("a.txt"), "a").unwrap();
        std::os::unix::fs::symlink(chat.root.join("a.txt"), chat.root.join("b.txt")).unwrap();
    };
    assert!(!overlap(link, "edit", [path("a.txt"), path("b.txt")]).await);
}

#[tokio::test]
async fn two_chats_wait_for_each_other_only_at_the_same_file() {
    let state = Arc::new(Mutex::new((0, 0)));
    let edits = async |names: [&str; 2]| {
        let edit = || {
            let state = state.clone();
            mutating(tool("edit", move |_, _| {
                let state = state.clone();
                async move {
                    {
                        let mut state = state.lock().unwrap();
                        state.0 += 1;
                        state.1 = state.1.max(state.0);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    state.lock().unwrap().0 -= 1;
                    ok("done")
                }
            }))
        };
        let (one, two) = (Chat::new(vec![edit()]), Chat::new(vec![edit()]));
        let [first, second] = names.map(|name| path(one.root.join(name).to_str().unwrap()));
        let runs = [
            one.start(&[("edit", first)]),
            two.start(&[("edit", second)]),
        ];
        for run in runs {
            assert!(run.await.unwrap()[0].result.ok);
        }
        std::mem::take(&mut *state.lock().unwrap()).1
    };
    assert_eq!(edits(["a.txt", "a.txt"]).await, 1);
    assert_eq!(edits(["a.txt", "b.txt"]).await, 2);
}

#[tokio::test]
async fn a_command_runs_after_every_edit_it_was_sent_with() {
    let order = Arc::<Mutex<Vec<&str>>>::default();
    let named = |name: &'static str, step: &'static str| {
        let order = order.clone();
        mutating(tool(name, move |_, _| {
            order.lock().unwrap().push(step);
            async {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                ok("done")
            }
        }))
    };
    let tools = vec![
        named("write", "first edit"),
        named("edit", "second edit"),
        named("bash", "test"),
        named("notebook_edit", "later edit"),
    ];
    let mut chat = Chat::new(tools);
    chat.execution.parallel_tools = true;
    let test = json!({ "command": "bun test" });
    chat.run(&[
        ("write", path("a.txt")),
        ("edit", path("a.txt")),
        ("bash", test),
        ("notebook_edit", path("b.txt")),
    ])
    .await;
    let order = order.lock().unwrap();
    assert_eq!(*order, ["first edit", "second edit", "test", "later edit"]);
}

#[tokio::test]
async fn a_call_that_waits_for_a_file_can_be_cancelled() {
    let (entered, leave) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (arrived, wait) = (entered.clone(), leave.clone());
    let write = tool("write", move |_, _| {
        let (arrived, wait) = (arrived.clone(), wait.clone());
        async move {
            arrived.notify_one();
            wait.notified().await;
            ok("written")
        }
    });
    let (edit, ran) = recording("edit");
    let mut chat = Chat::new(vec![mutating(write), mutating(edit)]);
    chat.execution.parallel_tools = true;
    let calls = ToolCalls::default();
    chat.execution.calls = Some(calls.clone());
    let run = chat.start(&[("write", path("a.txt")), ("edit", path("a.txt"))]);
    entered.notified().await;
    assert!(calls.cancel("call_2"));
    while chat.finished().is_empty() {
        tokio::task::yield_now().await;
    }
    leave.notify_one();
    let results = run.await.unwrap();
    assert!(results[0].result.ok);
    assert!(error(&results[1].result).starts_with("User canceled this tool call"));
    assert!(ran.lock().unwrap().is_empty());
}
