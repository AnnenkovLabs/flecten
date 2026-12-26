//! The steps of an import, as its window shows them.

use std::sync::Arc;

use fl_base::utf16::head;
use fl_proto_services::twin::{TwinTraceKind, TwinTraceStatus, TwinTraceStep};

/// Shows a step; a step with a known id replaces it.
pub(crate) type Trace = Arc<dyn Fn(TwinTraceStep) + Send + Sync>;

/// A step within the limits of the window. Ids and names of a model can be of any length.
pub(crate) fn step(
    kind: TwinTraceKind,
    id: &str,
    label: &str,
    detail: Option<String>,
    status: TwinTraceStatus,
) -> TwinTraceStep {
    TwinTraceStep {
        id: head(id, 100).to_owned(),
        kind,
        label: head(label, 300).to_owned(),
        detail: detail.map(|text| head(&text, 500).to_owned()),
        status,
    }
}
