//! The scanned content of one space: its tree, links and searchable text.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::git::{GitCall, git_base_environment, run_git};
use fl_base::{Abort, abortable, time};
use fl_proto_services::atlas::{
    AtlasBacklink, AtlasEntry, AtlasFrontmatter, AtlasKind, AtlasSearchHit, AtlasSpace, AtlasTree,
};
use futures_util::future::join_all;
use indexmap::IndexMap;
use tokio::time::Instant;

use crate::links::{PageLinks, wiki_names};

/// One space as last read from disk.
pub struct Catalog {
    pub space: AtlasSpace,
    pub root: String,
    pub exists: bool,
    pub entries: Vec<AtlasEntry>,
    pub(crate) pages: IndexMap<String, PageLinks>,
    /// The page a lowercased path or title leads to; the first one holds a name taken twice, as in
    /// the window.
    pub(crate) names: HashMap<String, String>,
    pub(crate) documents: HashMap<String, Arc<str>>,
}

pub(crate) fn page_names(entry: &AtlasEntry) -> [String; 3] {
    let stem = entry.path.strip_suffix(".md").unwrap_or(&entry.path);
    [stem.to_owned(), entry.title.clone(), entry.path.clone()]
}

impl Catalog {
    /// The tree as the window gets it.
    pub fn tree(&self) -> AtlasTree {
        AtlasTree {
            space: self.space,
            root: self.root.clone(),
            exists: self.exists,
            entries: self.entries.clone(),
        }
    }

    /// The page that the inside of `[[..]]` leads to, and the start of it that names the page.
    pub fn resolve<'a>(&self, inside: &'a str) -> Option<(&str, &'a str)> {
        wiki_names(inside).into_iter().find_map(|name| {
            let path = self.names.get(&name.to_lowercase())?;
            Some((path.as_str(), name))
        })
    }

    /// The pages that link to `path`.
    pub fn backlinks(&self, path: &str) -> Vec<AtlasBacklink> {
        self.entries
            .iter()
            .filter(|entry| entry.path != path)
            .filter(|entry| {
                self.pages.get(&entry.path).is_some_and(|links| {
                    links.paths.contains(path)
                        || (links.wiki.iter())
                            .any(|name| self.resolve(name).is_some_and(|(to, _)| to == path))
                })
            })
            .map(|entry| AtlasBacklink {
                path: entry.path.clone(),
                title: entry.title.clone(),
            })
            .collect()
    }

    /// Up to `limit` hits, in titles or in text.
    pub fn search(&self, query: &str, titles: bool, limit: usize) -> Vec<AtlasSearchHit> {
        let mut hits = Vec::new();
        let needle = query.to_lowercase();
        let entries = self
            .entries
            .iter()
            .filter(|entry| entry.kind != AtlasKind::Folder);
        for entry in entries {
            if hits.len() >= limit {
                break;
            }
            let hit = |line: u64, excerpt: &str| AtlasSearchHit {
                space: self.space,
                path: entry.path.clone(),
                title: entry.title.clone(),
                line,
                excerpt: excerpt.to_owned(),
            };
            if titles {
                if entry.title.to_lowercase().contains(&needle) {
                    hits.push(hit(0, &entry.title));
                }
                continue;
            }
            let Some(text) = self
                .documents
                .get(&entry.path)
                .filter(|text| !text.is_empty())
            else {
                continue;
            };
            for (line, content) in (1..).zip(text.split('\n')) {
                if content.to_lowercase().contains(&needle) {
                    hits.push(hit(line, content));
                }
                if hits.len() >= limit {
                    break;
                }
            }
        }
        hits
    }
}

/// The `sources` of a page that git changed after the page was updated.
pub(crate) async fn outdated(
    project: Option<&Path>,
    meta: &AtlasFrontmatter,
    signal: &Abort,
) -> fl_base::Result<Vec<String>> {
    let (Some(project), Some(sources)) = (project, &meta.sources) else {
        return Ok(Vec::new());
    };
    let updated = time::parse_iso(&meta.updated);
    let environment = git_base_environment();
    let checks = sources.iter().map(|source| {
        let environment = &environment;
        async move {
            let args = ["log", "-1", "--format=%cI", "--", source.as_str()];
            let call = GitCall {
                deadline: Some(Instant::now() + Duration::from_secs(5)),
                ..GitCall::default()
            };
            let run = run_git(OsStr::new("git"), &args, project, environment, call);
            let Ok(output) = abortable(run, signal).await else {
                return false;
            };
            let changed = time::parse_iso(output.text().trim());
            output.code == 0 && changed.zip(updated).is_some_and(|(a, b)| a > b)
        }
    });
    let changed = join_all(checks).await;
    signal.check()?;
    Ok(sources
        .iter()
        .zip(changed)
        .filter(|&(_, changed)| changed)
        .map(|(source, _)| source.clone())
        .collect())
}
