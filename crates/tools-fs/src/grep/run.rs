//! A search from its arguments to the files the model may see the matches of.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{Result, task};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::{SearchContext, can_read_search_path, display_path, resolve_tool_path};

use super::file::{FileOptions, left_out, search_file};
use super::noise::NOISY_GLOBS;
use super::pattern::{Pattern, PatternOptions};
use super::tree::{FileHits, search_tree};
use super::{GrepArgs, output, related};
use crate::support::{Cancel, Target, failed, target};
use crate::walk::{SECRET_GLOBS, WalkOptions};

pub(super) const DEFAULT_LIMIT: usize = 200;
pub(super) const ABORTED: &str = "Search aborted";
/// Private copies of the keys, which the general rules would miss inside these folders.
const KEY_GLOBS: &[&str] = &["!**/.flecten/secrets.json", "!**/.liquid/secrets.json"];

/// What a search covers, which the related-word search shares.
#[derive(Clone)]
pub(super) struct Scope {
    pub root: PathBuf,
    pub is_file: bool,
    pub args: Arc<GrepArgs>,
}

impl Scope {
    /// The folder that relative result paths start at.
    pub fn folder(&self) -> &Path {
        match self.root.parent() {
            Some(parent) if self.is_file => parent,
            _ => &self.root,
        }
    }

    /// Every match of `pattern`, in path order, and whether the size limit cut some.
    pub async fn search(
        &self,
        pattern: Pattern,
        options: FileOptions,
        context: &ToolContext,
    ) -> Result<(Vec<FileHits>, bool, Vec<String>)> {
        let cancel = Cancel::of(&context.signal);
        let signal = cancel.0.clone();
        let scope = self.clone();
        task::blocking(
            "grep",
            Box::new(move || {
                let args = &scope.args;
                if scope.is_file {
                    let options = FileOptions {
                        walked: false,
                        ..options
                    };
                    let records = search_file(&pattern, &scope.root, options)?;
                    let relative = scope
                        .root
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let large = left_out(&pattern, &scope.root).then(|| relative.clone());
                    let hits = (!records.is_empty()).then(|| FileHits {
                        relative,
                        path: scope.root.clone(),
                        records,
                    });
                    return Ok((
                        hits.into_iter().collect(),
                        false,
                        large.into_iter().collect(),
                    ));
                }
                let mut excludes: Vec<String> = SECRET_GLOBS
                    .iter()
                    .chain(KEY_GLOBS)
                    .map(|glob| (*glob).to_owned())
                    .collect();
                if args.glob.is_none() {
                    excludes.extend(NOISY_GLOBS.iter().map(|glob| (*glob).to_owned()));
                }
                let walk = WalkOptions {
                    hidden: args.hidden,
                    glob: args.glob.as_deref(),
                    excludes,
                    file_type: args.file_type.as_deref(),
                };
                search_tree(&scope.root, &walk, &pattern, options, &signal)
            }),
        )
        .await
    }
}

pub(super) async fn run(args: GrepArgs, context: ToolContext) -> Result<ToolResult> {
    let label = args.path.clone().unwrap_or_else(|| ".".into());
    let root = resolve_tool_path(&context.cwd, &label);
    let is_file = match target(&root) {
        Target::File => true,
        Target::Directory => false,
        Target::Other => return Ok(failed(format!("Not a regular file or directory: {label}"))),
        Target::Missing => return Ok(failed(format!("Path not found: {label}"))),
    };
    let search = SearchContext::from(&context);
    if is_file
        && (search.permissions.is_some() || search.sandbox.is_some())
        && !can_read_search_path(&search, &root, "grep").await
    {
        return Ok(failed("Search path is denied by the active permissions"));
    }

    let pattern = Pattern::new(
        &args.pattern,
        &PatternOptions {
            literal: args.literal,
            case_insensitive: args.case_sensitive == Some(false),
            multiline: args.multiline,
        },
    )?;
    let limit = args.max_results.unwrap_or(DEFAULT_LIMIT);
    let listing = args.files_with_matches || args.count;
    let surrounding = args.context.unwrap_or(0);
    let options = FileOptions {
        before: if listing {
            0
        } else {
            args.before_context.unwrap_or(surrounding)
        },
        after: if listing {
            0
        } else {
            args.after_context.unwrap_or(surrounding)
        },
        // One match more than shown, to tell that a single file holds too many.
        max_count: if args.files_with_matches {
            Some(1)
        } else if args.count {
            None
        } else {
            Some(
                args.offset
                    .unwrap_or(0)
                    .saturating_add(limit)
                    .saturating_add(1),
            )
        },
        multiline: args.multiline,
        walked: true,
    };
    let scope = Scope {
        root,
        is_file,
        args: Arc::new(args),
    };
    let (mut hits, capped, large) = scope.search(pattern, options, &context).await?;
    allow(&mut hits, &context).await;
    if context.signal.is_aborted() {
        return Ok(failed(ABORTED));
    }
    let args = &scope.args;
    if hits.is_empty()
        && !args.literal
        && !listing
        && let Some(found) = related::search(&scope, &context).await?
    {
        return Ok(found);
    }
    let mut answer = output::result(&scope, hits, capped, &context);
    if !large.is_empty() {
        let names = large
            .iter()
            .take(10)
            .map(String::as_str)
            .collect::<Vec<_>>();
        answer.output.push_str(&format!(
            "\n[Not searched: {} file(s) over 1 MB, which a look-around or backreference pattern leaves out: {}]",
            large.len(),
            names.join(", ")
        ));
    }
    Ok(answer)
}

/// Drops the files that the permissions or the sandbox keep from the model.
pub(super) async fn allow(hits: &mut Vec<FileHits>, context: &ToolContext) {
    let search = SearchContext::from(context);
    if search.permissions.is_none() && search.sandbox.is_none() {
        return;
    }
    let mut allowed = Vec::with_capacity(hits.len());
    for hit in hits.drain(..) {
        if can_read_search_path(&search, &hit.path, "grep").await {
            allowed.push(hit);
        }
    }
    *hits = allowed;
}

/// The path of a file below the searched folder, as the model sees it.
pub(super) fn shown_path(scope: &Scope, relative: &str, context: &ToolContext) -> String {
    let prefix = display_path(&context.cwd, scope.folder());
    if prefix == "." {
        relative.to_owned()
    } else {
        format!("{prefix}/{relative}")
    }
}
