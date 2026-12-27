//! The kinds of subagents of a workspace.

use std::collections::HashMap;
use std::sync::Arc;

use fl_base::strings::trim;
use fl_base::{Error, Result};
use fl_events::subagent::SubagentSpec;
use indexmap::IndexMap;

use super::definitions::BrokenDefinition;

/// Kinds by id, in the order they were added.
#[derive(Debug, Clone, Default)]
pub struct SubagentRegistry {
    specs: IndexMap<String, Arc<SubagentSpec>>,
    /// The files that define no kind.
    pub broken: Vec<BrokenDefinition>,
}

impl SubagentRegistry {
    pub fn new(specs: Vec<SubagentSpec>) -> Result<Self> {
        let mut registry = Self::default();
        for spec in specs {
            registry.register(spec)?;
        }
        Ok(registry)
    }

    /// Adds a kind; its id has to be free.
    pub fn register(&mut self, spec: SubagentSpec) -> Result<()> {
        if self.specs.contains_key(&spec.id) {
            return Err(already_registered(&spec.id));
        }
        self.specs.insert(spec.id.clone(), Arc::new(spec));
        Ok(())
    }

    /// A kind by its id as a model writes it: white space and capitals do not matter.
    pub fn get(&self, id: &str) -> Option<&Arc<SubagentSpec>> {
        self.specs
            .get(id)
            .or_else(|| self.specs.get(&trim(id).to_lowercase()))
    }

    pub fn list(&self) -> Vec<Arc<SubagentSpec>> {
        self.specs.values().cloned().collect()
    }
}

/// Built-in kinds with definitions over them: one with the same id replaces the built-in kind in
/// its place, but two definitions may not share an id.
pub fn merge_subagent_specs(
    builtins: Vec<SubagentSpec>,
    definitions: Vec<SubagentSpec>,
) -> Result<Vec<SubagentSpec>> {
    let mut merged = IndexMap::new();
    for spec in builtins {
        if let Some(twice) = merged.insert(spec.id.clone(), spec) {
            return Err(already_registered(&twice.id));
        }
    }
    let mut files = HashMap::new();
    for spec in definitions {
        let file = spec.source_path.clone().unwrap_or_else(|| spec.id.clone());
        if let Some(previous) = files.insert(spec.id.clone(), file.clone()) {
            return Err(duplicate_definition(&spec.id, &previous, &file));
        }
        merged.insert(spec.id.clone(), spec);
    }
    Ok(merged.into_values().collect())
}

fn already_registered(id: &str) -> Error {
    Error::invalid(format!("subagent already registered: {id}"))
}

pub(super) fn duplicate_definition(id: &str, first: &str, second: &str) -> Error {
    Error::invalid(format!(
        "duplicate subagent definition: {id} ({first}, {second})"
    ))
}
