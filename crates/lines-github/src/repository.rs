//! Branch rules, labels, files and open pull requests.

use crate::reports::or;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Result, strings, utf16};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::hub::Hub;
use crate::schemas::{CheckRuns, Label, Pull, who};
use crate::wake::fence;

const FILE_LIMIT: usize = 100_000;

#[derive(Deserialize)]
struct Rule {
    #[serde(rename = "type")]
    kind: String,
    parameters: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
struct Branch {
    protected: bool,
}

#[derive(Deserialize)]
struct Node {
    path: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Node>,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    content: String,
    encoding: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Contents {
    Folder(Vec<Entry>),
    File(Box<Entry>),
}

impl Hub {
    /// What guards a branch, how the repository merges, and which community files it has.
    pub(crate) async fn rules(&self, repo: &str, reference: Option<&str>) -> Result<String> {
        let branch = reference.map_or_else(|| self.default_branch(repo), str::to_owned);
        let name = strings::encode_uri_component(&branch);
        let path = format!("/repos/{repo}/rules/branches/{name}");
        let set: Vec<Rule> = self.list(repo, &path).await?;
        let path = format!("/repos/{repo}/branches/{name}");
        let info = self.get::<Branch>(repo, &path).await?;
        let methods = self.merge_methods(repo).await?;
        let path = format!("/repos/{repo}/git/trees/{name}?recursive=1");
        let tree = self.get::<Tree>(repo, &path).await?;
        let files: Vec<_> = tree
            .map_or_else(Vec::new, |t| t.tree)
            .into_iter()
            .filter(|f| {
                let depth = f.path.split('/').count();
                f.kind == "blob"
                    && (depth == 1
                        || f.path.starts_with(".github/")
                        || (depth == 2 && f.path.starts_with("docs/")))
            })
            .map(|f| f.path)
            .collect();
        let rules = set
            .iter()
            .map(|r| match &r.parameters {
                Some(p) => {
                    let text = Value::Object(p.clone()).to_string();
                    format!("- {}: {}", r.kind, utf16::head(&text, 500))
                }
                None => format!("- {}", r.kind),
            })
            .collect();
        let guard = match info.is_some_and(|i| i.protected) {
            true => "protected",
            false => "not protected",
        };
        Ok([
            format!("Branch {branch}: {guard}."),
            format!(
                "Merge methods allowed: {}; usual: {}.",
                methods.allowed.join(", "),
                methods.usual
            ),
            "Rules that apply:".to_owned(),
            or(rules, "None."),
            "Files at the root, in .github/ and in docs/:".to_owned(),
            fence(&files.join("\n")),
        ]
        .join("\n"))
    }

    pub(crate) async fn label_list(&self, repo: &str) -> Result<String> {
        let path = format!("/repos/{repo}/labels?per_page=100");
        let list: Vec<Label> = self.list(repo, &path).await?;
        let rows = list
            .iter()
            .map(|l| {
                format!(
                    "- {}: {}",
                    l.name,
                    l.description.as_deref().unwrap_or_default()
                )
            })
            .collect();
        Ok(fence(&or(rows, "No labels.")))
    }

    /// A file or a folder at a ref, through the API, without a checkout.
    pub(crate) async fn files(
        &self,
        repo: &str,
        path: &str,
        reference: Option<&str>,
    ) -> Result<String> {
        let at: Vec<_> = path
            .split('/')
            .filter(|part| !part.is_empty())
            .map(strings::encode_uri_component)
            .collect();
        let query = reference.map_or_else(String::new, |r| {
            format!("?ref={}", strings::encode_uri_component(r))
        });
        let path = format!("/repos/{repo}/contents/{}{query}", at.join("/"));
        Ok(match self.get::<Contents>(repo, &path).await? {
            None => "Not found.".to_owned(),
            Some(Contents::Folder(entries)) => entries
                .iter()
                .map(|e| match e.kind.as_str() {
                    "dir" => format!("- {}/", e.path),
                    _ => format!("- {} ({})", e.path, e.size),
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Some(Contents::File(file)) if file.encoding.as_deref() != Some("base64") => {
                format!("{} is too large to read here.", file.path)
            }
            Some(Contents::File(file)) => {
                let packed: String = file.content.split_whitespace().collect();
                let bytes = STANDARD.decode(packed).unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes);
                match utf16::len(&text) > FILE_LIMIT {
                    true => format!(
                        "{}\n[Cut at {FILE_LIMIT} characters.]",
                        fence(utf16::head(&text, FILE_LIMIT))
                    ),
                    false => fence(&text),
                }
            }
        })
    }

    /// Open pull requests with the state of their checks; all of one author in one answer.
    pub(crate) async fn open_pulls(&self, repo: &str, author: Option<&str>) -> Result<String> {
        let path = format!("/repos/{repo}/pulls?state=open&per_page=100");
        let list: Vec<Pull> = self.list(repo, &path).await?;
        let mine = list.iter().filter(|p| {
            author.is_none_or(|a| a.is_empty() || p.user.as_ref().is_some_and(|u| u.login == a))
        });
        let mut rows = Vec::new();
        for p in mine {
            let path = format!(
                "/repos/{repo}/commits/{}/check-runs?per_page=100",
                p.head.sha
            );
            let found = self.get::<CheckRuns>(repo, &path).await?;
            let runs = found.map_or_else(Vec::new, |f| f.check_runs);
            let failing: Vec<_> = runs
                .iter()
                .filter(|r| matches!(r.conclusion.as_deref(), Some("failure" | "timed_out")))
                .map(|r| format!("{} (job {})", r.name, r.id))
                .collect();
            let pending = runs.iter().filter(|r| r.status != "completed").count();
            let state = if !failing.is_empty() {
                format!("failing: {}", failing.join(", "))
            } else if pending > 0 {
                format!("{pending} still running")
            } else if !runs.is_empty() {
                format!("{} passed or skipped", runs.len())
            } else {
                "no checks".to_owned()
            };
            let draft = if p.draft == Some(true) { ", draft" } else { "" };
            rows.push(format!(
                "- #{} {} ({}, {} <- {}{draft}) checks: {state}",
                p.number,
                p.title,
                who(&p.user),
                p.base.name,
                p.head.name
            ));
        }
        Ok(match rows.is_empty() {
            true => "No open pull requests.".to_owned(),
            false => fence(&rows.join("\n")),
        })
    }
}
