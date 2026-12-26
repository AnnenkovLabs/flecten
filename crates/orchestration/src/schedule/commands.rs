//! The `schedules.*` commands.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{CommandInput, CommandTable, Reply, reply};
use serde_json::json;

use super::ScheduleService;

/// Commands over the schedules of a runtime; without them every command says so.
pub fn schedule_commands(schedules: Option<Arc<ScheduleService>>) -> CommandTable {
    type Answer = fn(Arc<ScheduleService>, CommandInput) -> BoxFuture<'static, Result<Reply>>;
    let answers: [(&'static str, Answer); 4] = [
        ("schedules.delete", |service, input| {
            Box::pin(async move {
                service.delete(input.required("id")?).await?;
                reply(json!({}))
            })
        }),
        ("schedules.list", |service, _| {
            Box::pin(async move { reply(json!({ "schedules": service.list().await? })) })
        }),
        ("schedules.run", |service, input| {
            Box::pin(async move {
                service.run(input.required("id")?).await?;
                reply(json!({}))
            })
        }),
        ("schedules.save", |service, input| {
            Box::pin(async move {
                reply(json!({ "schedule": service.save(input.into_value()).await? }))
            })
        }),
    ];
    let mut table = CommandTable::new();
    for (name, answer) in answers {
        let schedules = schedules.clone();
        let handler = move |input| -> BoxFuture<'static, Result<Reply>> {
            match &schedules {
                Some(service) => answer(Arc::clone(service), input),
                None => Box::pin(async {
                    Err(Error::internal(
                        "Schedules are unavailable in this runtime.",
                    ))
                }),
            }
        };
        table.on(name, Arc::new(handler));
    }
    table
}
