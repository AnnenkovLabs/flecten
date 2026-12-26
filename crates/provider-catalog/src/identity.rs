//! Finds the catalog entry that describes a model id, however a relay spells it.

use fl_config::ModelConfig;
use fl_proto::model_identity::{base_identity, model_identity, model_leaf, version_order_key};
use indexmap::IndexMap;

use crate::identity_entry::{Entry, Provider, endpoint_of};
use crate::models_dev::CatalogProvider;

const FIRST_PARTY_PROVIDERS: [&str; 10] = [
    "openai",
    "anthropic",
    "google",
    "deepseek",
    "moonshotai",
    "zai",
    "alibaba",
    "mistral",
    "xai",
    "meta",
];

fn first_party(name: &str) -> bool {
    FIRST_PARTY_PROVIDERS.contains(&name)
}

/// Entries prepared once for any number of lookups.
pub(crate) struct ModelIndex<'a> {
    entries: Vec<Entry<'a>>,
    providers: Vec<Provider>,
}

fn same_facts(left: &ModelConfig, right: &ModelConfig) -> bool {
    let facts = |model: &ModelConfig| ModelConfig {
        name: None,
        protocol: None,
        ..model.clone()
    };
    facts(left) == facts(right)
}

/// The model all candidates agree on, apart from name and protocol.
fn agreed<'a>(entries: &[&Entry<'a>], target: &str) -> Option<&'a ModelConfig> {
    let target_base = base_identity(target);
    let named = entries.iter().find(|entry| {
        let name = entry.model.name.as_deref().filter(|name| !name.is_empty());
        name.is_some_and(|name| base_identity(name) == target_base)
    });
    let first = named.or_else(|| entries.first())?.model;
    entries
        .iter()
        .all(|entry| same_facts(entry.model, first))
        .then_some(first)
}

impl<'a> ModelIndex<'a> {
    pub(crate) fn of_catalog(catalog: &'a IndexMap<String, CatalogProvider>) -> Self {
        let mut entries = Vec::new();
        let mut providers = Vec::new();
        for (index, provider) in catalog.values().enumerate() {
            let own = provider.protocol_base_urls.as_ref();
            let others = own.into_iter().flat_map(|urls| {
                [
                    &urls.openai_chat,
                    &urls.openai_responses,
                    &urls.anthropic_messages,
                    &urls.gemini,
                ]
                .into_iter()
                .flatten()
            });
            providers.push(Provider {
                identity: model_identity(&provider.id),
                endpoints: std::iter::once(&provider.base_url)
                    .chain(others)
                    .map(|url| endpoint_of(url))
                    .collect(),
            });
            for (id, model) in &provider.models {
                entries.push(Entry::new(id, model, Some(index)));
            }
        }
        Self { entries, providers }
    }

    pub(crate) fn of_models(models: &'a IndexMap<String, ModelConfig>) -> Self {
        let entries = models
            .iter()
            .map(|(id, model)| Entry::new(id, model, None))
            .collect();
        Self {
            entries,
            providers: Vec::new(),
        }
    }

    fn original_provider(&self, entry: &Entry<'_>) -> bool {
        let Some(provider) = entry.provider.and_then(|at| self.providers.get(at)) else {
            return false;
        };
        match entry.model.canonical_id.as_deref() {
            Some(canonical) if canonical.contains('/') => {
                model_identity(canonical).split('/').next() == Some(&provider.identity)
            }
            _ => !entry.id.contains('/') && first_party(&provider.identity),
        }
    }

    /// The last tier: the version written on the other side of the tier name.
    fn reordered<'s>(&'s self, target: &str) -> Vec<&'s Entry<'a>> {
        let target_key = model_identity(target);
        let Some(order) = version_order_key(&model_leaf(&target_key)) else {
            return Vec::new();
        };
        let family = order.split('/').next().unwrap_or_default();
        let namespace = target_key.rsplit('/').nth(1);
        let same = |key: &str| version_order_key(&model_leaf(key)).as_deref() == Some(&order);
        let matches = |entry: &&Entry<'a>| {
            if !entry.base_key.starts_with(family)
                && !entry
                    .canonical_base_key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(family))
            {
                return false;
            }
            let owner = entry
                .canonical_key
                .as_deref()
                .and_then(|key| key.rsplit('/').nth(1))
                .or_else(|| entry.id_key.rsplit('/').nth(1))
                .or_else(|| {
                    let provider = entry.provider.filter(|_| self.original_provider(entry))?;
                    self.providers.get(provider).map(|p| p.identity.as_str())
                });
            // A relay can add its own namespace to a first-party id, not substitute another lab.
            if let (Some(namespace), Some(owner)) = (namespace, owner)
                && !namespace.is_empty()
                && !owner.is_empty()
                && namespace != owner
                && (first_party(namespace) || !first_party(owner))
            {
                return false;
            }
            same(&entry.id_key) || entry.canonical_key.as_deref().is_some_and(same)
        };
        self.entries.iter().filter(matches).collect()
    }

    /// Tiers: the exact id, the canonical id, the base identity. None means "no entry matched",
    /// Some(None) means the matches disagree, which is no license to try a weaker alias.
    fn direct(
        &self,
        entries: &[&Entry<'a>],
        target: &str,
        prefer_original: bool,
    ) -> Option<Option<&'a ModelConfig>> {
        let target_key = model_identity(target);
        let target_base = base_identity(target);
        let matches: Vec<(u8, &Entry<'a>)> = entries
            .iter()
            .filter_map(|&entry| {
                let tier = if entry.id_key == target_key {
                    0
                } else if entry.canonical_key.as_ref() == Some(&target_key) {
                    1
                } else if !target_base.is_empty()
                    && (entry.base_key == target_base
                        || entry.canonical_base_key.as_ref() == Some(&target_base))
                {
                    2
                } else {
                    return None;
                };
                Some((tier, entry))
            })
            .collect();
        let best = matches.iter().map(|(tier, _)| *tier).min()?;
        if prefer_original {
            let originals: Vec<&Entry<'a>> = matches
                .iter()
                .map(|(_, entry)| *entry)
                .filter(|entry| self.original_provider(entry))
                .collect();
            if let Some(model) = agreed(&originals, target) {
                return Some(Some(model));
            }
        }
        let tier: Vec<&Entry<'a>> = matches
            .iter()
            .filter(|(tier, _)| *tier == best)
            .map(|(_, entry)| *entry)
            .collect();
        Some(agreed(&tier, target))
    }

    pub(crate) fn find(&self, model_id: &str, base_url: Option<&str>) -> Option<ModelConfig> {
        let endpoint = base_url.filter(|url| !url.is_empty()).map(endpoint_of);
        let connected = |entry: &Entry<'_>| {
            let provider = entry.provider.and_then(|at| self.providers.get(at));
            endpoint
                .as_ref()
                .zip(provider)
                .is_some_and(|(wanted, provider)| provider.endpoints.contains(wanted))
        };
        let own: Vec<&Entry<'a>> = self.entries.iter().filter(|e| connected(e)).collect();
        if let Some(Some(model)) = self.direct(&own, model_id, false) {
            return Some(model.clone());
        }
        let all: Vec<&Entry<'a>> = self.entries.iter().collect();
        let found = self.direct(&all, model_id, true).unwrap_or_else(|| {
            let reordered = self.reordered(model_id);
            let scoped: Vec<_> = reordered.iter().copied().filter(|e| connected(e)).collect();
            if !scoped.is_empty() {
                return agreed(&scoped, model_id);
            }
            let originals: Vec<_> = reordered
                .iter()
                .copied()
                .filter(|e| self.original_provider(e))
                .collect();
            agreed(
                if originals.is_empty() {
                    &reordered
                } else {
                    &originals
                },
                model_id,
            )
        })?;
        // A protocol of some other gateway says nothing about this one.
        Some(ModelConfig {
            protocol: None,
            ..found.clone()
        })
    }

    pub(crate) fn find_fallback(&self, model_id: &str) -> Option<ModelConfig> {
        let all: Vec<&Entry<'a>> = self.entries.iter().collect();
        self.direct(&all, model_id, false)
            .unwrap_or_else(|| agreed(&self.reordered(model_id), model_id))
            .cloned()
    }
}

/// What the providers of a catalog know about a model, preferring the one at `base_url`.
pub fn find_model(
    catalog: &IndexMap<String, CatalogProvider>,
    model_id: &str,
    base_url: Option<&str>,
) -> Option<ModelConfig> {
    ModelIndex::of_catalog(catalog).find(model_id, base_url)
}

/// The same lookup in a flat list of models.
pub fn find_fallback_model(
    models: &IndexMap<String, ModelConfig>,
    model_id: &str,
) -> Option<ModelConfig> {
    ModelIndex::of_models(models).find_fallback(model_id)
}
