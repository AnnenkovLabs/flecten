use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use crate::utf16;

/// Shorter values would mask ordinary text.
const MIN_SECRET: usize = 4;

/// The registered secrets with the number of their owners, and the list that readers share.
#[derive(Default)]
struct Registry {
    owners: BTreeMap<String, usize>,
    list: Arc<[String]>,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Masks `secret` everywhere in this process while the guard lives. Several owners can hold the
/// same secret.
pub fn register_secret(secret: &str) -> SecretGuard {
    let mut registry = registry();
    *registry.owners.entry(secret.to_owned()).or_default() += 1;
    registry.list = longest_first(registry.owners.keys());
    SecretGuard(secret.to_owned())
}

/// Ends the registration when dropped.
#[must_use = "the secret is masked only while the guard lives"]
pub struct SecretGuard(String);

impl Drop for SecretGuard {
    fn drop(&mut self) {
        let mut registry = registry();
        if let Some(owners) = registry.owners.get_mut(&self.0) {
            *owners -= 1;
            if *owners == 0 {
                registry.owners.remove(&self.0);
            }
        }
        registry.list = longest_first(registry.owners.keys());
    }
}

/// The registered secrets; the same allocation until they change.
pub(super) fn registered() -> Arc<[String]> {
    Arc::clone(&registry().list)
}

/// The registered secrets and `known`, the longest first.
pub(super) fn with(known: &[String]) -> Arc<[String]> {
    let registered = registered();
    if known.is_empty() {
        registered
    } else {
        longest_first(registered.iter().chain(known))
    }
}

fn longest_first<'a>(secrets: impl Iterator<Item = &'a String>) -> Arc<[String]> {
    let mut list: Vec<String> = secrets
        .filter(|secret| utf16::len(secret) >= MIN_SECRET)
        .cloned()
        .collect();
    list.sort_by(|left, right| right.len().cmp(&left.len()).then_with(|| left.cmp(right)));
    list.dedup();
    list.into()
}
