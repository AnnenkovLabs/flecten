//! Which modules an activation needs, in the order they load.

use std::collections::HashSet;

use fl_base::{Error, Result};
use fl_config::ModulesConfig;
use indexmap::IndexMap;

use crate::catalog::{CatalogModule, CatalogSnapshot};

/// Modules by name.
pub type ModuleMap = IndexMap<String, CatalogModule>;

/// `roots` with everything they require, dependencies first.
pub fn resolve_modules(
    modules: &ModuleMap,
    config: &ModulesConfig,
    roots: &[String],
) -> Result<Vec<CatalogModule>> {
    let mut plan = Plan {
        modules,
        ordered: IndexMap::new(),
        visiting: Vec::new(),
    };
    for root in roots {
        plan.visit(root)?;
    }
    let ordered = plan.ordered;
    if ordered.len() as u64 > config.max_active {
        let text = format!("At most {} active modules per session", config.max_active);
        return Err(Error::invalid(text));
    }
    for module in ordered.values() {
        let manifest = &module.package.manifest;
        if let Some(conflict) = manifest
            .conflicts
            .iter()
            .find(|name| ordered.contains_key(name.as_str()))
        {
            let text = format!("Module conflict: {} and {conflict}", manifest.name);
            return Err(Error::invalid(text));
        }
    }
    Ok(ordered.into_values().cloned().collect())
}

/// Adds the names one by one and leaves out those that do not resolve; gives the reasons too.
pub(crate) fn resolvable(
    modules: &ModuleMap,
    config: &ModulesConfig,
    names: &[String],
) -> (Vec<String>, Vec<String>) {
    let (mut kept, mut warnings) = (Vec::new(), Vec::new());
    for name in names {
        kept.push(name.clone());
        if let Err(error) = resolve_modules(modules, config, &kept) {
            kept.pop();
            warnings.push(error.message);
        }
    }
    (kept, warnings)
}

/// Loaded modules whose folder may still run: unchanged, or under development. Revoked trust wins
/// over keeping them.
pub(crate) fn still_trusted<'a>(
    loaded: impl Iterator<Item = &'a CatalogModule>,
    catalog: &CatalogSnapshot,
) -> ModuleMap {
    let trusted = loaded.filter(|module| {
        let current = catalog.modules.get(&module.package.manifest.name);
        current.is_some_and(|current| {
            let same = current.package.revision == module.package.revision;
            current.view.enabled && (current.view.development || same)
        })
    });
    trusted
        .map(|module| (module.package.manifest.name.clone(), module.clone()))
        .collect()
}

/// Names of the `safe` modules to keep: those of `roots` that still resolve, with what they need.
pub(crate) fn kept(
    safe: &ModuleMap,
    catalog: &CatalogSnapshot,
    roots: &[String],
) -> Result<HashSet<String>> {
    let (retained, _) = resolvable(safe, &catalog.config, roots);
    let plan = resolve_modules(safe, &catalog.config, &retained)?;
    Ok(plan
        .into_iter()
        .map(|module| module.package.manifest.name)
        .collect())
}

struct Plan<'a> {
    modules: &'a ModuleMap,
    ordered: IndexMap<&'a str, &'a CatalogModule>,
    visiting: Vec<&'a str>,
}

impl<'a> Plan<'a> {
    fn visit(&mut self, name: &str) -> Result<()> {
        if self.visiting.contains(&name) {
            let path = [&self.visiting[..], &[name]].concat().join(" -> ");
            return Err(Error::invalid(format!("Module dependency cycle: {path}")));
        }
        if self.ordered.contains_key(name) {
            return Ok(());
        }
        let found = self.modules.get_key_value(name);
        let Some((name, module)) = found.filter(|(_, module)| module.view.enabled) else {
            let text = format!("Module {name} is unavailable, disabled or needs trust review");
            return Err(Error::invalid(text));
        };
        self.visiting.push(name);
        for dependency in &module.package.manifest.requires {
            self.visit(dependency)?;
        }
        self.visiting.pop();
        self.ordered.insert(name, module);
        Ok(())
    }
}
