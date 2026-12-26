//! Permission requests and their answers as records for a client.

use fl_events::approval::PermissionRequest;
use fl_ports::{ApprovalDecision, PendingApproval};
use serde_json::{Map, Value, json};

type Record = Map<String, Value>;

fn put(record: &mut Record, name: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        record.insert(name.to_owned(), value.into());
    }
}

fn request(request: &PermissionRequest) -> Record {
    let mut record = Record::new();
    put(
        &mut record,
        "saysReadOnly",
        request.says_read_only.then_some(true),
    );
    put(&mut record, "humanOnly", request.human_only.then_some(true));
    put(&mut record, "action", Some(request.action.as_str()));
    put(&mut record, "tool", Some(request.tool.as_str()));
    put(&mut record, "target", request.target.as_deref());
    put(&mut record, "path", request.path.as_deref());
    put(&mut record, "cwd", Some(request.cwd.as_str()));
    put(&mut record, "args", request.args.clone());
    put(&mut record, "reason", request.reason.as_deref());
    let risks = (!request.risks.is_empty()).then(|| json!(request.risks));
    put(&mut record, "risks", risks);
    put(&mut record, "sessionId", request.session_id.as_deref());
    put(
        &mut record,
        "safety",
        request.safety.map(|safety| safety.as_str()),
    );
    let paths = (!request.paths.is_empty()).then(|| json!(request.paths));
    put(&mut record, "paths", paths);
    put(&mut record, "actor", request.actor.as_deref());
    record
}

/// An answered request.
pub(crate) fn decision_record(decision: &ApprovalDecision) -> Value {
    let mut record = Record::new();
    put(&mut record, "id", Some(decision.id.as_str()));
    put(&mut record, "request", Some(request(&decision.request)));
    put(&mut record, "choice", Some(decision.choice.as_str()));
    put(&mut record, "createdAt", Some(decision.created_at));
    put(&mut record, "resolvedAt", Some(decision.resolved_at));
    put(&mut record, "stale", Some(decision.stale));
    put(&mut record, "feedback", decision.feedback.as_deref());
    record.into()
}

/// A request that waits.
pub(crate) fn pending_record(pending: &PendingApproval) -> Value {
    let mut record = Record::new();
    put(&mut record, "id", Some(pending.id.as_str()));
    put(&mut record, "createdAt", Some(pending.created_at));
    put(&mut record, "request", Some(request(&pending.request)));
    put(&mut record, "askedRisks", Some(pending.asked_risks.clone()));
    put(&mut record, "askedAction", Some(pending.asked_action));
    put(&mut record, "reason", pending.reason.as_deref());
    put(&mut record, "humanOnly", pending.human_only.then_some(true));
    record.into()
}
