use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::{Abort, BoxFuture, Result};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_hooks::{service_model_stream, services};
use fl_ports::{
    ModelProvider, ModelStream, ModuleLayer, OnRateLimit, ServiceCall, ServiceHandler,
    ServiceLayer, ServiceLive, ServiceNext, ServiceRegistration, ServiceReply, Services,
};
use fl_proto::modules::ModuleServiceMode;
use futures_util::StreamExt;
use serde_json::{Value, json};

type Run = dyn Fn(ServiceCall, Option<ServiceNext>) -> BoxFuture<'static, Result<ServiceReply>>
    + Send
    + Sync;

struct Handler(Box<Run>);

impl ServiceHandler for Handler {
    fn call(
        &self,
        call: ServiceCall,
        next: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        (self.0)(call, next)
    }
}

fn layer(owner: &str, unloaded: &Arc<AtomicUsize>) -> ModuleLayer {
    let unloaded = Arc::clone(unloaded);
    ModuleLayer::new(
        owner.into(),
        Box::new(move || {
            unloaded.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }),
        None,
    )
}

fn add(layer: &ModuleLayer, id: &str, mode: ModuleServiceMode, run: Box<Run>) {
    layer
        .register(ServiceRegistration {
            id: id.into(),
            signature: id.into(),
            mode,
            handler: Arc::new(Handler(run)),
        })
        .unwrap();
}

fn answer(text: &'static str) -> Box<Run> {
    Box::new(move |_, _| Box::pin(async move { Ok(ServiceReply::Value(json!(text))) }))
}

fn request(id: &str) -> ServiceCall {
    ServiceCall {
        service: id.into(),
        input: Value::Null,
        signal: Abort::new(),
        live: ServiceLive::default(),
    }
}

fn of(layers: &Arc<Mutex<Vec<ModuleLayer>>>) -> Arc<dyn Services> {
    let layers = Arc::clone(layers);
    services(Arc::new(move || {
        let layers = layers.lock().unwrap();
        layers
            .iter()
            .map(|l| Arc::new(l.clone()) as Arc<dyn ServiceLayer>)
            .collect()
    }))
}

#[tokio::test]
async fn a_call_keeps_its_modules_and_a_later_one_takes_the_new() {
    let unloaded = Arc::new(AtomicUsize::new(0));
    let old = layer("old", &unloaded);
    let kept: Arc<Mutex<Option<Arc<dyn Services>>>> = Arc::default();
    let slot = Arc::clone(&kept);
    add(&old, "value", ModuleServiceMode::Provide, answer("old"));
    add(
        &old,
        "driver",
        ModuleServiceMode::Provide,
        Box::new(move |call, _| {
            *slot.lock().unwrap() = call.live.services;
            Box::pin(async { Ok(ServiceReply::Value(Value::Null)) })
        }),
    );
    let layers = Arc::new(Mutex::new(vec![old.clone()]));
    let all = of(&layers);
    all.invoke(request("driver"), None).await.unwrap();
    let next = layer("new", &unloaded);
    add(&next, "value", ModuleServiceMode::Provide, answer("new"));
    *layers.lock().unwrap() = vec![next];
    old.retire().await;
    assert_eq!(unloaded.load(Ordering::SeqCst), 1);
    let later = kept.lock().unwrap().take().unwrap();
    let reply = later.invoke(request("value"), None).await.unwrap();
    assert_eq!(reply.into_value().unwrap(), "new");
    assert!(old.acquire(false).is_err());
}

#[tokio::test]
async fn wrappers_stack_and_layers_are_checked() {
    let unloaded = Arc::new(AtomicUsize::new(0));
    let wrapper = layer("wrapper", &unloaded);
    add(
        &wrapper,
        "value",
        ModuleServiceMode::Wrap,
        Box::new(|call, next| {
            Box::pin(async move {
                let below = next.unwrap()(call).await?.into_value()?;
                Ok(ServiceReply::Value(json!([below])))
            })
        }),
    );
    let layers = Arc::new(Mutex::new(vec![wrapper.clone()]));
    let all = of(&layers);
    assert!(all.invoke(request("value"), None).await.is_err());
    assert!(all.validate(&[]).is_err());
    let base = layer("base", &unloaded);
    add(&base, "value", ModuleServiceMode::Provide, answer("base"));
    layers.lock().unwrap().insert(0, base);
    all.validate(&[]).unwrap();
    let reply = all.invoke(request("value"), None).await.unwrap();
    assert_eq!(reply.into_value().unwrap(), json!(["base"]));
    wrapper.require("other".into(), "other".into());
    assert!(all.validate(&[]).is_err());
}

struct Model;

impl ModelProvider for Model {
    fn id(&self) -> &str {
        "test"
    }

    fn model(&self) -> &str {
        "test"
    }

    fn stream(&self, _: ModelRequest, _: Abort, _: Option<OnRateLimit>) -> ModelStream {
        let done = ModelEvent::Done {
            reason: StopReason::End,
            response: None,
        };
        futures_util::stream::iter([Ok(done)]).boxed()
    }
}

#[tokio::test]
async fn a_model_service_keeps_the_cached_prefix_and_its_module_until_the_end() {
    for (system, passes) in [("same", true), ("changed", false)] {
        let unloaded = Arc::new(AtomicUsize::new(0));
        let module = layer("module", &unloaded);
        add(
            &module,
            "harness.model@1",
            ModuleServiceMode::Wrap,
            Box::new(move |mut call, next| {
                call.input["request"]["system"] = json!(system);
                next.unwrap()(call)
            }),
        );
        let all = of(&Arc::new(Mutex::new(vec![module.clone()])));
        let request = ModelRequest {
            system: "same".into(),
            ..ModelRequest::default()
        };
        let mut events =
            service_model_stream(Arc::new(Model), request, Abort::new(), Some(all), None);
        let first = events.next().await.unwrap();
        assert_eq!(first.is_ok(), passes, "{first:?}");
        if passes {
            module.retire().await;
            assert_eq!(unloaded.load(Ordering::SeqCst), 0);
        }
        assert!(events.next().await.is_none());
        module.retire().await;
        assert_eq!(unloaded.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn an_invalid_event_of_a_module_stops_the_stream() {
    let module = layer("module", &Arc::default());
    add(
        &module,
        "harness.model@1",
        ModuleServiceMode::Replace,
        Box::new(|_, _| {
            let bad = json!({ "type": "usage", "input": "bad", "output": 0, "cached": 0 });
            let events = futures_util::stream::iter([Ok(bad)]).boxed();
            Box::pin(async move { Ok(ServiceReply::Stream(events)) })
        }),
    );
    let all = of(&Arc::new(Mutex::new(vec![module])));
    let request = ModelRequest::default();
    let mut events = service_model_stream(Arc::new(Model), request, Abort::new(), Some(all), None);
    let error = events.next().await.unwrap().unwrap_err();
    assert!(error.message.contains("invalid event"), "{}", error.message);
    assert!(events.next().await.is_none());
}
