//! Catalogs of modules to install.

use std::collections::HashSet;
use std::sync::Mutex;

use fl_base::{BoxFuture, Error, Result, json, schema};
use fl_proto::check::{ensure, join, len};
use fl_proto::hooks::HookName;
use fl_proto::module_marketplace::{
    MarketplaceCategory, MarketplaceEntry, MarketplaceError, MarketplaceSource, MarketplaceState,
    marketplace_url, module_revision,
};
use fl_proto::{Issue, Validate};
use futures_util::future::join_all;
use indexmap::{IndexMap, IndexSet};
use serde::Deserialize;
use serde_json::Value;

use crate::download::{download_module, fetch_catalog};
use crate::lock;
use crate::manifest::ModuleManifest;
use crate::package::ModulePackage;

/// Id of the catalog that comes with the program.
const BUNDLED: &str = "bundled";
const MAX_LISTED: usize = 200;
/// Modules of one installation.
const MAX_AT_ONCE: usize = 32;
/// Bytes of one installation.
const MAX_INSTALL_BYTES: usize = 128 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct CatalogFile {
    schema_version: u64,
    name: String,
    modules: Vec<Listing>,
}

/// A module as a catalog offers it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Listing {
    title: String,
    publisher: String,
    category: MarketplaceCategory,
    manifest: ModuleManifest,
    revision: String,
    package_url: String,
}

#[derive(Debug, Clone)]
struct Catalog {
    name: String,
    listings: Vec<Listing>,
}

impl Validate for CatalogFile {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.schema_version == 1,
            path,
            "schemaVersion",
            "Expected 1",
        )?;
        len(&self.name, 1, 100, path, "name")?;
        ensure(
            self.modules.len() <= MAX_LISTED,
            path,
            "modules",
            "At most 200 modules",
        )?;
        self.modules.validate(&join(path, "modules"))
    }
}

impl Validate for Listing {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.title, 1, 100, path, "title")?;
        len(&self.publisher, 1, 100, path, "publisher")?;
        self.manifest.validate(&join(path, "manifest"))?;
        module_revision(&self.revision, path, "revision")?;
        marketplace_url(&mut self.package_url, path, "packageUrl")
    }
}

impl Listing {
    fn entry(&self, source: &str) -> MarketplaceEntry {
        let manifest = &self.manifest;
        let hooks = HookName::ALL
            .iter()
            .any(|&event| !manifest.hooks.get(event).is_empty());
        let placed = manifest
            .surfaces
            .iter()
            .any(|surface| surface.placement.is_some());
        MarketplaceEntry {
            source: source.to_owned(),
            name: manifest.name.clone(),
            title: self.title.clone(),
            publisher: self.publisher.clone(),
            category: self.category,
            description: manifest.description.clone(),
            version: manifest.version.clone(),
            revision: self.revision.clone(),
            requires: manifest.requires.clone(),
            capabilities: manifest.capabilities.clone(),
            native: manifest.server_count() > 0 || manifest.platform.is_some() || hooks,
            interface: !manifest.styles.is_empty() || placed,
            platform_scope: manifest.platform.as_ref().map(|platform| platform.scope),
        }
    }
}

/// The catalogs that were loaded, by source.
#[derive(Default)]
pub struct ModuleMarketplace {
    catalogs: Mutex<IndexMap<String, Catalog>>,
}

impl ModuleMarketplace {
    /// Loads a catalog, so that only one that works is added to the settings.
    pub async fn validate_source(&self, source: &str) -> Result<()> {
        let catalog = load(source).await?;
        lock(&self.catalogs).insert(source.to_owned(), catalog);
        Ok(())
    }

    /// What the catalogs offer. Loaded ones answer from memory unless `refresh` is set.
    pub async fn list(&self, urls: &[String], refresh: bool) -> MarketplaceState {
        let sources: IndexSet<&str> = [BUNDLED]
            .into_iter()
            .chain(urls.iter().map(String::as_str))
            .collect();
        let known = lock(&self.catalogs).clone();
        let loads = sources
            .iter()
            .map(|&source| -> BoxFuture<'_, Result<Catalog>> {
                match known.get(source).filter(|_| !refresh) {
                    Some(catalog) => Box::pin(std::future::ready(Ok(catalog.clone()))),
                    None => Box::pin(load(source)),
                }
            });
        let loaded = join_all(loads).await;
        let mut state = MarketplaceState::default();
        let mut catalogs = IndexMap::new();
        for (&source, result) in sources.iter().zip(loaded) {
            let name = match result {
                Ok(catalog) => {
                    state
                        .entries
                        .extend(catalog.listings.iter().map(|it| it.entry(source)));
                    let name = catalog.name.clone();
                    catalogs.insert(source.to_owned(), catalog);
                    name
                }
                Err(error) => {
                    let (source, message) = (source.to_owned(), error.message);
                    state.errors.push(MarketplaceError {
                        source: source.clone(),
                        message,
                    });
                    source
                }
            };
            let bundled = source == BUNDLED;
            state.sources.push(MarketplaceSource {
                id: source.to_owned(),
                name,
                bundled,
            });
        }
        *lock(&self.catalogs) = catalogs;
        state
    }

    /// Downloads a module with what it requires from the same catalog, dependencies first. All of
    /// them are checked before any is given.
    pub async fn packages(
        &self,
        source: &str,
        name: &str,
        revision: &str,
        installed: &HashSet<String>,
    ) -> Result<Vec<ModulePackage>> {
        let catalog = lock(&self.catalogs).get(source).cloned();
        let catalog = catalog
            .ok_or_else(|| Error::invalid("Reload the marketplace before installing a module."))?;
        let (mut packages, mut total) = (Vec::new(), 0);
        for listing in plan(&catalog.listings, name, revision, installed)? {
            let module = download_module(&listing.package_url).await?;
            total += module.files.values().map(Vec::len).sum::<usize>();
            if total > MAX_INSTALL_BYTES {
                let text = "Installation exceeds 128 MiB. Install dependencies separately.";
                return Err(Error::invalid(text));
            }
            if module.revision != listing.revision || module.manifest != listing.manifest {
                let text = "Package does not match the reviewed catalog version. Reload the catalog or contact its publisher.";
                return Err(Error::invalid(text));
            }
            packages.push(module);
        }
        Ok(packages)
    }
}

async fn load(source: &str) -> Result<Catalog> {
    // The built-in catalog belongs to this release: an older one from the web could bring back
    // modules that were removed.
    let value = match source {
        BUNDLED => json::parse(&schema!("marketplace.json"))?,
        url => fetch_catalog(url).await?,
    };
    parse(value)
}

fn parse(value: Value) -> Result<Catalog> {
    let mut file: CatalogFile = fl_base::json::read(value)?;
    file.validate("")?;
    let names: HashSet<&str> = file
        .modules
        .iter()
        .map(|listing| listing.manifest.name.as_str())
        .collect();
    if names.len() != file.modules.len() {
        let text = "Duplicate module name in catalog. Ask the publisher to fix the catalog.";
        return Err(Error::invalid(text));
    }
    Ok(Catalog {
        name: file.name,
        listings: file.modules,
    })
}

/// The listings to download for `name`, dependencies first.
fn plan<'a>(
    listings: &'a [Listing],
    name: &str,
    revision: &str,
    installed: &HashSet<String>,
) -> Result<Vec<&'a Listing>> {
    let listings: IndexMap<&str, &Listing> = listings
        .iter()
        .map(|listing| (listing.manifest.name.as_str(), listing))
        .collect();
    if !listings
        .get(name)
        .is_some_and(|listing| listing.revision == revision)
    {
        return Err(Error::invalid(
            "Catalog changed. Reload and review this module again.",
        ));
    }
    if installed.contains(name) {
        return Err(Error::invalid(
            "Module is already installed. Manage it in Installed.",
        ));
    }
    let mut plan = Plan {
        listings,
        installed,
        ordered: IndexMap::new(),
        visiting: Vec::new(),
    };
    plan.visit(name)?;
    if plan.ordered.len() > MAX_AT_ONCE {
        let text = "Install at most 32 modules at once. Install dependencies separately.";
        return Err(Error::invalid(text));
    }
    Ok(plan.ordered.into_values().collect())
}

struct Plan<'a, 'b> {
    listings: IndexMap<&'a str, &'a Listing>,
    installed: &'b HashSet<String>,
    ordered: IndexMap<&'a str, &'a Listing>,
    visiting: Vec<&'a str>,
}

impl Plan<'_, '_> {
    fn visit(&mut self, name: &str) -> Result<()> {
        if self.visiting.contains(&name) {
            let text = "Module dependency cycle. Ask the publisher to fix the catalog.";
            return Err(Error::invalid(text));
        }
        if self.installed.contains(name) || self.ordered.contains_key(name) {
            return Ok(());
        }
        let listing = *self.listings.get(name).ok_or_else(|| {
            let text =
                format!("Missing dependency: {name}. Add its catalog or install it from a folder.");
            Error::invalid(text)
        })?;
        self.visiting.push(&listing.manifest.name);
        for dependency in &listing.manifest.requires {
            self.visit(dependency)?;
        }
        self.visiting.pop();
        self.ordered.insert(&listing.manifest.name, listing);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn listing(name: &str, requires: &[&str]) -> Value {
        json!({
            "title": name, "publisher": "Someone", "category": "workflow",
            "manifest": {
                "schemaVersion": 1, "name": name, "version": "1", "description": name,
                "requires": requires,
            },
            "revision": "a".repeat(64), "packageUrl": format!("https://modules.example/{name}"),
        })
    }

    fn catalog(modules: &[Value]) -> Result<Catalog> {
        parse(json!({ "schemaVersion": 1, "name": "Catalog", "modules": modules }))
    }

    #[test]
    fn a_catalog_is_checked_and_shows_what_a_module_can_do() {
        let mut style = listing("theme", &[]);
        style["manifest"]["styles"] = json!(["theme.css"]);
        style["manifest"]["platform"] = json!({ "entry": "platform.mjs" });
        let entry = catalog(&[style]).unwrap().listings[0].entry("https://catalog.example/");
        assert!(entry.interface && entry.native && entry.platform_scope.is_some());
        let twice = [listing("same", &[]), listing("same", &[])];
        assert!(
            catalog(&twice)
                .unwrap_err()
                .message
                .starts_with("Duplicate module name")
        );
        let mut plain = listing("plain", &[]);
        plain["packageUrl"] = json!("http://modules.example/plain");
        assert!(catalog(&[plain]).unwrap_err().message.contains("HTTPS"));
        let mut extra = listing("extra", &[]);
        extra["note"] = json!("unknown");
        assert!(catalog(&[extra]).is_err());
    }

    #[test]
    fn dependencies_come_first_and_installed_ones_are_left_out() {
        let modules = [
            listing("a", &["b", "c"]),
            listing("b", &["c"]),
            listing("c", &[]),
        ];
        let listings = catalog(&modules).unwrap().listings;
        let revision = "a".repeat(64);
        let names = |name: &str, revision: &str, installed: &[&str]| {
            let installed = installed.iter().map(|&name| name.to_owned()).collect();
            let plan = plan(&listings, name, revision, &installed);
            plan.map(|plan| {
                plan.iter()
                    .map(|it| it.manifest.name.clone())
                    .collect::<Vec<_>>()
            })
            .map_err(|error| error.message)
        };
        assert_eq!(names("a", &revision, &[]).unwrap(), ["c", "b", "a"]);
        assert_eq!(names("a", &revision, &["b"]).unwrap(), ["c", "a"]);
        assert!(
            names("a", "old", &[])
                .unwrap_err()
                .starts_with("Catalog changed.")
        );
        assert!(
            names("a", &revision, &["a"])
                .unwrap_err()
                .contains("already installed")
        );

        let broken = [
            listing("a", &["b"]),
            listing("b", &["a"]),
            listing("c", &["gone"]),
        ];
        let listings = catalog(&broken).unwrap().listings;
        let failed = |name| {
            plan(&listings, name, &revision, &HashSet::new())
                .unwrap_err()
                .message
        };
        assert!(failed("a").starts_with("Module dependency cycle."));
        assert!(failed("c").starts_with("Missing dependency: gone."));
    }
}
