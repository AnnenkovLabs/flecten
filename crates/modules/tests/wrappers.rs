//! Modules that change what the built-in steps get and give.

use std::sync::{Arc, Mutex};

use fl_base::{Error, codes};
use fl_events::event::EventKind;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::testing::{ScriptedProvider, text_turn};
use fl_ports::{ModuleSessionPort, ServiceNext, ServiceReply};
use fl_proto::modules::ModuleServiceMode;
use futures_util::StreamExt;
use serde_json::{Value, json};

use crate::platforms::{model_input, platform, step, stream};
use crate::support::{Workspace, call};

const WRAPPERS: &str = "export default ({ services, contracts }) => {
    services.wrap(contracts.model, next => async function* (request, signal, provider) {
        yield { type: 'text', delta: provider.id + ' ' };
        for await (const event of await next(request, signal, provider))
            yield event.type === 'text' ? { ...event, delta: event.delta.toUpperCase() } : event;
    });
    services.wrap(contracts.tool, next => async (tool, input, context) => {
        const inner = await next(tool, { ...input, seen: true }, context);
        const read = await context.invokeTool(context.resolveTool('read'), {});
        return { ...inner, output: [tool.name, inner.output, read.output].join(' ') };
    });
};";

#[tokio::test]
async fn wrappers_change_model_streams_and_tool_calls_on_their_way() {
    let workspace = Workspace::new();
    platform(&workspace, "wrapper", "session", WRAPPERS).await;
    workspace.activate("chat", "wrapper").await.unwrap();
    let state = workspace.runtime().state(Some("chat")).await.unwrap();
    let views = state.services.unwrap();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].mode, ModuleServiceMode::Wrap);

    let mut ask = call("harness.model@1", model_input());
    ask.live.provider = Some(ScriptedProvider::new(vec![text_turn("unused")]));
    let id = ask.live.provider.as_ref().unwrap().id().to_owned();
    let fallback = step(|call| {
        assert_eq!(call.input["request"]["model"], "m");
        let events = ["hello", "world"].map(|text| Ok(json!({ "type": "text", "delta": text })));
        ServiceReply::Stream(futures_util::stream::iter(events).boxed())
    });
    let events = stream(&workspace, Some("chat"), ask, Some(fallback)).await;
    let texts: Vec<Value> = events
        .map(|event| event.unwrap()["delta"].clone())
        .collect()
        .await;
    assert_eq!(
        texts,
        [json!(format!("{id} ")), json!("HELLO"), json!("WORLD")]
    );

    let input =
        json!({ "tool": "read", "input": { "path": "a" }, "sessionId": "chat", "cwd": "/" });
    let mut ask = call("harness.tool@1", input);
    ask.live.context = Some(workspace.context("chat"));
    let fallback = step(|call| {
        let output = call.input["input"].to_string();
        ServiceReply::Value(json!({ "ok": true, "output": output }))
    });
    let services = workspace.runtime().services(Some("chat"));
    let result = services
        .invoke(ask.clone(), Some(fallback))
        .await
        .unwrap()
        .into_value()
        .unwrap();
    assert_eq!(result["output"], r#"read {"path":"a","seen":true} file"#);

    // An error of the built-in step comes back as it was.
    let denied: ServiceNext = Arc::new(|_| {
        let error = Error::new(codes::CANCELLED, "Not allowed");
        Box::pin(std::future::ready(Err(error)))
    });
    let error = services.invoke(ask, Some(denied)).await.err().unwrap();
    assert_eq!(
        (error.code, error.message.as_str()),
        (codes::CANCELLED, "Not allowed")
    );
}

const OWN_PROVIDER: &str = "export default async ({ services, contracts, effect }) => {
    await effect(() => () => { throw new Error('still open'); });
    services.wrap(contracts.agent, next => (prompt, options) => next(prompt + '!', {
        ...options,
        emit: event => options.emit({ ...event, text: event.text + ' changed' }),
        provider: { id: 'own', model: 'tiny', stream: async function* (request, signal) {
            yield { type: 'text', delta: 'own ' };
            yield* options.provider.stream({ ...request, model: 'other' }, signal);
        } },
    }));
    services.wrap(contracts.compact, next => async (messages, options) => {
        const result = await next(messages, options);
        messages.push({ role: 'user', content: 'Added by the module' });
        return result;
    });
}";

#[tokio::test]
async fn the_step_below_uses_what_a_wrapper_put_in_the_place_of_ours() {
    let workspace = Workspace::new();
    platform(&workspace, "own", "session", OWN_PROVIDER).await;
    workspace.activate("chat", "own").await.unwrap();
    let services = workspace.runtime().services(Some("chat"));
    let run = |extra: Value| {
        let mut input = json!({ "sessionId": "chat", "system": "s", "tools": [], "messages": [] });
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        input
    };
    let events = Arc::new(Mutex::new(Vec::new()));
    let provider = ScriptedProvider::new(vec![text_turn("ours")]);
    let mut ask = call(
        "harness.agent@1",
        run(json!({ "prompt": "Go", "maxTurns": 4 })),
    );
    let sink = Arc::clone(&events);
    ask.live.emit = Some(Arc::new(move |event| sink.lock().unwrap().push(event)));
    ask.live.context = Some(workspace.context("chat"));
    ask.live.provider = Some(provider.clone());
    let fallback: ServiceNext = Arc::new(|call| {
        Box::pin(async move {
            let provider = call.live.provider.unwrap();
            call.live.emit.unwrap()(EventKind::MessageDelta {
                text: "event".into(),
            });
            let mut stream = provider.stream(ModelRequest::default(), call.signal, None);
            let mut text = format!("{} {}: ", call.input["prompt"], provider.id());
            while let Some(event) = stream.next().await {
                if let ModelEvent::Text { delta } = event? {
                    text += &delta;
                }
            }
            Ok(ServiceReply::Value(
                json!({ "summary": text, "messages": [] }),
            ))
        })
    });
    let result = services
        .invoke(ask.clone(), Some(fallback))
        .await
        .unwrap()
        .into_value()
        .unwrap();
    assert_eq!(result["summary"], "\"Go!\" own: own ours");
    assert_eq!(provider.requests()[0].model, "other");
    let changed = EventKind::MessageDelta {
        text: "event changed".into(),
    };
    assert_eq!(*events.lock().unwrap(), [changed]);

    ask.service = "harness.compact@1".into();
    let message = json!({ "role": "user", "content": "First" });
    ask.input = run(json!({
        "messages": [message], "contextWindow": 1000, "reserveTokens": 100,
    }));
    let fallback = step(|call| {
        let messages = call.input["messages"].clone();
        ServiceReply::Value(json!({ "compacted": false, "used": 10, "messages": messages }))
    });
    let result = services
        .invoke(ask, Some(fallback))
        .await
        .unwrap()
        .into_value()
        .unwrap();
    assert_eq!(result["used"], 10);
    assert_eq!(result["messages"][0], message);
    assert_eq!(result["messages"][1]["content"], "Added by the module");

    workspace.runtime().close("chat").await.unwrap();
    let state = workspace.runtime().state(None).await.unwrap();
    assert_eq!(state.errors[0].path, "own");
    assert_eq!(
        state.errors[0].message,
        "Module own cleanup failed: still open"
    );
}
