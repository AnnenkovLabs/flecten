//! Terminals between two handles of one session: a server that runs in one outlives a change of the
//! history, which closes the handle and opens another.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use fl_ports::Terminals;

use crate::runtime::lock;

static KEPT: LazyLock<Mutex<HashMap<String, Arc<dyn Terminals>>>> = LazyLock::new(Mutex::default);

pub(crate) fn keep(session_id: String, terminals: Arc<dyn Terminals>) {
    lock(&KEPT).insert(session_id, terminals);
}

pub(crate) fn take(session_id: &str) -> Option<Arc<dyn Terminals>> {
    lock(&KEPT).remove(session_id)
}
