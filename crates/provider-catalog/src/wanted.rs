//! What a lookup asks for. A catalog holds thousands of models; reading it for one of them keeps
//! only the entries that can be the answer.

use std::collections::HashSet;

use fl_proto::model_identity::{base_identity, model_identity, model_leaf, version_order_key};

/// Every spelling under which `ModelIndex` would accept an entry for the asked models.
#[derive(Default)]
pub(crate) struct Wanted {
    keys: HashSet<String>,
    bases: HashSet<String>,
    orders: HashSet<String>,
}

impl Wanted {
    pub(crate) fn new<'a>(ids: impl Iterator<Item = &'a str>) -> Self {
        let mut wanted = Self::default();
        for id in ids {
            let key = model_identity(id);
            wanted.orders.extend(version_order_key(&model_leaf(&key)));
            wanted.bases.insert(base_identity(id));
            wanted.keys.insert(key);
        }
        wanted.bases.remove("");
        wanted
    }

    fn names(&self, id: &str) -> bool {
        let key = model_identity(id);
        self.keys.contains(&key)
            || self.bases.contains(&base_identity(id))
            || version_order_key(&model_leaf(&key))
                .is_some_and(|order| self.orders.contains(&order))
    }

    /// Whether an entry with this id can be the answer.
    pub(crate) fn covers(&self, id: &str, canonical: Option<&str>) -> bool {
        self.names(id) || canonical.is_some_and(|canonical| self.names(canonical))
    }
}
