//! The pages the agent browser visited: one line per visit, shared by the runtimes of a profile.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::fs::{AppendFile, create_dir_durable, write_atomic_sync};
use fl_base::time::now_ms;
use fl_base::{BoxFuture, Error, Result, task, utf16};
use fl_proto_services::browser::{Visit, VisitBy};
use url::{Url, form_urlencoded};

const DAY_MS: i64 = 86_400_000;
/// The same page of a chat within this time is a reload.
const AGAIN_MS: i64 = 5_000;
const HIDDEN: &str = "hidden";
const SECRETS: [&str; 9] = [
    "code",
    "token",
    "access_token",
    "id_token",
    "password",
    "key",
    "sig",
    "signature",
    "session",
];

/// Reads how many days visits are kept; 0 keeps none.
pub type HistoryDays = Arc<dyn Fn() -> BoxFuture<'static, Result<u32>> + Send + Sync>;

#[derive(Debug, Clone, Default)]
pub struct VisitQuery {
    /// Words of the title or the address.
    pub find: Option<String>,
    /// Only visits before this moment.
    pub before: Option<i64>,
    /// 500 when absent.
    pub limit: Option<usize>,
    /// Only the last so many days.
    pub days: Option<u32>,
}

#[derive(Clone)]
pub struct History {
    file: Arc<File>,
    days: HistoryDays,
}

struct File {
    path: PathBuf,
    /// The last page of each chat. Held during a change, so that no line of this process is lost.
    last: Mutex<HashMap<String, (String, i64)>>,
}

/// The parameters with the values of secrets hidden; nothing when there are none.
fn hide(params: &str) -> Option<String> {
    let mut seen = HashSet::new();
    let mut found = false;
    let mut out = form_urlencoded::Serializer::new(String::new());
    for (name, value) in form_urlencoded::parse(params.as_bytes()) {
        if !SECRETS.contains(&name.to_lowercase().as_str()) {
            out.append_pair(&name, &value);
        } else if seen.insert(name.clone()) {
            out.append_pair(&name, HIDDEN);
            found = true;
        }
    }
    found.then(|| out.finish())
}

/// The address as it is kept, or nothing for pages that are not worth keeping.
fn kept_url(address: &str) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https" | "file") {
        return None;
    }
    // A `file:` address has no person in it, which is an error here.
    let _ = url.set_username("");
    let _ = url.set_password(None);
    if let Some(query) = url.query().and_then(hide) {
        url.set_query(Some(&query));
    }
    // Sign-in answers also come after the `#`.
    let fragment = url
        .fragment()
        .map(|fragment| fragment.strip_prefix('?').unwrap_or(fragment));
    if let Some(fragment) = fragment.and_then(hide) {
        url.set_fragment(Some(&fragment));
    }
    Some(url.into())
}

impl File {
    /// A line cut off by a crash loses only itself.
    fn read(&self) -> Result<Vec<Visit>> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(Error::file("read", &self.path, error)),
        };
        let lines = bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty());
        Ok(lines
            .filter_map(|line| Visit::parse(serde_json::from_slice(line).ok()?).ok())
            .collect())
    }

    /// ponytail: a line another runtime appends during a rewrite is lost; lock the file if the
    /// history ever has to be exact.
    fn keep(&self, forget_last: bool, is_wanted: &dyn Fn(&Visit) -> bool) -> Result<()> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if forget_last {
            last.clear();
        }
        let mut visits = self.read()?;
        let before = visits.len();
        visits.retain(is_wanted);
        if visits.len() == before {
            return Ok(());
        }
        if visits.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    Err(Error::file("remove", &self.path, error))
                }
                _ => Ok(()),
            };
        }
        let mut text = Vec::new();
        for visit in &visits {
            serde_json::to_writer(&mut text, visit)?;
            text.push(b'\n');
        }
        write_atomic_sync(&self.path, &text, Some(0o600))
    }

    fn add(&self, visit: Visit) -> Result<()> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let before = last.insert(visit.session_id.clone(), (visit.url.clone(), visit.at));
        if before.is_some_and(|(url, at)| url == visit.url && visit.at - at < AGAIN_MS) {
            return Ok(());
        }
        if let Some(folder) = self.path.parent() {
            create_dir_durable(folder, None)?;
        }
        let line = serde_json::to_string(&visit)? + "\n";
        AppendFile::open(&self.path, Some(0o600))?.append(line.as_bytes(), false)
    }
}

impl History {
    pub fn new(dir: &Path, days: HistoryDays) -> Self {
        let path = dir.join("history.jsonl");
        Self {
            file: Arc::new(File {
                path,
                last: Mutex::default(),
            }),
            days,
        }
    }

    fn change(
        &self,
        work: impl FnOnce(&File) -> Result<()> + Send + 'static,
    ) -> BoxFuture<'static, Result<()>> {
        let file = Arc::clone(&self.file);
        task::blocking("browser history", Box::new(move || work(&file)))
    }

    /// Notes a visit, without the secrets in its address.
    pub fn add(
        &self,
        url: &str,
        title: &str,
        session_id: &str,
        by: VisitBy,
    ) -> BoxFuture<'static, Result<()>> {
        let history = self.clone();
        let visit = kept_url(url).map(|url| Visit {
            id: fl_base::hash::uuid(),
            at: now_ms(),
            url,
            title: utf16::head(title, 500).to_owned(),
            session_id: session_id.to_owned(),
            by,
        });
        Box::pin(async move {
            match visit {
                Some(visit) if (history.days)().await? > 0 => {
                    history.change(|file| file.add(visit)).await
                }
                _ => Ok(()),
            }
        })
    }

    /// Newest first.
    pub fn list(&self, query: VisitQuery) -> BoxFuture<'static, Result<Vec<Visit>>> {
        let history = self.clone();
        Box::pin(async move {
            let kept = (history.days)().await?;
            let days = query.days.map_or(kept, |days| days.min(kept));
            if days == 0 {
                return Ok(Vec::new());
            }
            let since = now_ms() - i64::from(days) * DAY_MS;
            let find = query.find.unwrap_or_default().to_lowercase();
            let is_wanted = move |visit: &Visit| {
                visit.at >= since
                    && query.before.is_none_or(|before| visit.at < before)
                    && (find.is_empty()
                        || format!("{}\n{}", visit.title, visit.url)
                            .to_lowercase()
                            .contains(&find))
            };
            let read = move || {
                let mut visits = history.file.read()?;
                visits.retain(is_wanted);
                // Later lines first, so that visits of one millisecond stay newest first.
                visits.reverse();
                visits.sort_by_key(|visit| std::cmp::Reverse(visit.at));
                visits.truncate(query.limit.unwrap_or(500));
                Ok(visits)
            };
            task::blocking("browser history", Box::new(read)).await
        })
    }

    pub fn remove(&self, ids: Vec<String>) -> BoxFuture<'static, Result<()>> {
        let ids: HashSet<String> = ids.into_iter().collect();
        self.change(move |file| file.keep(false, &|visit| !ids.contains(&visit.id)))
    }

    /// Removes everything visited at or after `since`.
    pub fn clear(&self, since: i64) -> BoxFuture<'static, Result<()>> {
        self.change(move |file| file.keep(true, &|visit| visit.at < since))
    }

    /// Drops what is older than the setting allows.
    pub fn prune(&self) -> BoxFuture<'static, Result<()>> {
        let history = self.clone();
        Box::pin(async move {
            let days = (history.days)().await?;
            let since = now_ms() - i64::from(days) * DAY_MS;
            history
                .change(move |file| file.keep(false, &|visit| days > 0 && visit.at >= since))
                .await
        })
    }
}
