//! The `review.*` commands.

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{CommandInput, CommandTable, Reply, reply};
use fl_proto_services::review::{
    ReviewReply, ReviewRunRefInput, ReviewStartInput, ReviewSuggestInput, ReviewTriageInput,
};
use std::sync::Arc;

use crate::service::ReviewService;

const COMMANDS: [&str; 10] = [
    "review.overview",
    "review.suggest",
    "review.start",
    "review.get",
    "review.stop",
    "review.list",
    "review.triage",
    "review.delete",
    "review.forget",
    "review.unsuggest",
];

async fn answer(service: ReviewService, input: CommandInput) -> Result<ReviewReply> {
    let value = input.to_value();
    let id = || ReviewRunRefInput::parse(value.clone()).map(|input| input.id);
    match input.kind() {
        "review.overview" => service.overview().await,
        "review.suggest" => service.suggest(ReviewSuggestInput::parse(value)?).await,
        "review.start" => service.start(ReviewStartInput::parse(value)?).await,
        "review.get" => service.get(&id()?).await,
        "review.stop" => service.stop(&id()?).await,
        "review.list" => service.list().await,
        "review.triage" => service.triage(ReviewTriageInput::parse(value)?).await,
        "review.delete" => service.delete(&id()?).await,
        "review.forget" => {
            let entry =
                serde_json::from_value(value.clone()).map_err(|e| Error::invalid(e.to_string()))?;
            service.forget(entry).await
        }
        "review.unsuggest" => service.unsuggest().await,
        other => Err(Error::invalid(format!("unknown command: {other}"))),
    }
}

/// The handlers of every `review.*` command.
pub fn commands(service: ReviewService) -> CommandTable {
    let mut table = CommandTable::new();
    for name in COMMANDS {
        let service = service.clone();
        let handler = move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
            let service = service.clone();
            Box::pin(async move {
                let review = answer(service, input).await?;
                reply(serde_json::json!({ "review": review }))
            })
        };
        table.on(name, Arc::new(handler));
    }
    table
}
